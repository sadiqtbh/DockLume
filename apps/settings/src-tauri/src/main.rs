//! Docklume settings: a separate process that exists only while its window is
//! open. It edits the configuration file and tells the dock to reload it.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod island_look;
mod taskbar_size;

use std::{env, io, path::PathBuf, process::Command};

use docklume_config::Config;
use docklume_shell::{autostart, dock_link};
use tauri::Manager;

// The dock owns the pinned and recent apps; this app never overwrites them
// with a stale copy.

/// The dock is installed next to this app.
fn dock_exe() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name("docklume.exe"))
}

#[tauri::command]
fn open_contact(kind: String) -> Result<(), String> {
    let target = match kind.as_str() {
        "website" => docklume_shell::links::WEBSITE,
        "email" => "mailto:hello@docklume.click",
        "feedback" => {
            let mail = docklume_shell::links::feedback_mailto(env!("CARGO_PKG_VERSION"));
            return docklume_shell::launcher::open(&mail).map_err(|e| e.to_string());
        }
        // Installed next to the app; a portable copy opens the published text.
        "license" => return open_document("LICENSE.txt", "https://www.gnu.org/licenses/gpl-3.0.html"),
        "notices" => return open_document("THIRD-PARTY-NOTICES.txt", "https://www.docklume.click"),
        _ => return Err("Unknown contact link".into()),
    };
    docklume_shell::launcher::open(target).map_err(|e| e.to_string())
}

/// Opens a document installed next to this app (the installer names it
/// `name`; the portable folder keeps it without `.txt`), or `fallback`.
fn open_document(name: &str, fallback: &str) -> Result<(), String> {
    let local = env::current_exe().ok().and_then(|exe| {
        [name, name.trim_end_matches(".txt")]
            .into_iter()
            .map(|candidate| exe.with_file_name(candidate))
            .find(|path| path.is_file())
    });
    match local {
        Some(path) => {
            docklume_shell::launcher::open(&path.to_string_lossy()).map_err(|e| e.to_string())
        }
        None => docklume_shell::launcher::open(fallback).map_err(|e| e.to_string()),
    }
}

#[tauri::command]
fn get_config() -> Config {
    docklume_config::load(&docklume_config::default_path())
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// The defaults live in `docklume-config`; the window asks for them to reset.
#[tauri::command]
fn default_config() -> Config {
    Config::default()
}

#[tauri::command]
fn set_config(config: Config) -> Result<Config, String> {
    let config = docklume_config::update(&docklume_config::default_path(), |disk| {
        // The clock's position changes by dragging it (and
        // `reset_clock_position`), never from this window's older copy.
        let mut desk_clock = config.desk_clock;
        desk_clock.x = disk.desk_clock.x;
        desk_clock.y = disk.desk_clock.y;
        let mut next = Config {
            desk_clock,
            pinned: disk.pinned,
            recent: disk.recent,
            taskbar_pins: disk.taskbar_pins,
            // Changed only by the App Icons commands below, never by a stale
            // copy of the whole configuration.
            icon_overrides: disk.icon_overrides,
            // The Side Dock's switch and edge come from here; its apps are
            // moved only by the commands below and by the docks themselves.
            second_dock: docklume_config::SecondDock {
                pinned: disk.second_dock.pinned,
                ..config.second_dock
            },
            ..config
        };
        // Turning the Side Dock off gives its apps back to the main dock, so
        // no pinned app disappears.
        if !next.second_dock.enabled {
            for id in std::mem::take(&mut next.second_dock.pinned) {
                docklume_config::move_to_main_dock(&mut next, &id);
            }
        }
        next
    })
    .map_err(|e| e.to_string())?;
    dock_link::notify_config_changed();
    taskbar_size::apply(config.windows_taskbar.height);
    Ok(config)
}

/// Whether the taskbar height can be chosen here, and the size Windows has now.
#[tauri::command]
fn taskbar_size_state() -> (bool, Option<u32>) {
    (taskbar_size::supported(), docklume_shell::system::taskbar_size())
}

/// Puts the desktop clock back in the top right corner.
#[tauri::command]
fn reset_clock_position() -> Result<(), String> {
    docklume_config::update(&docklume_config::default_path(), |mut disk| {
        disk.desk_clock.x = None;
        disk.desk_clock.y = None;
        disk
    })
    .map_err(|e| e.to_string())?;
    dock_link::notify_config_changed();
    Ok(())
}

/// An app shown in the App Icons list.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DockApp {
    id: String,
    name: String,
    /// `data:image/png;base64,...`, or empty when no icon could be read.
    icon: String,
    custom: bool,
}

const START_ID: &str = "docklume:start";
/// Side of the preview icons in Settings, in pixels (sharp at 200% scaling).
const PREVIEW_SIDE: u32 = 64;

fn explorer_id() -> String {
    docklume_shell::tracker::normalize_id(&format!(
        "{}\\explorer.exe",
        env::var("WINDIR").unwrap_or_default()
    ))
}

fn data_url(icon: &docklume_shell::icons::IconImage) -> String {
    let bitmap = docklume_imaging::Bgra {
        width: icon.width,
        height: icon.height,
        bgra: icon.bgra.clone(),
    };
    docklume_imaging::encode_png(&bitmap)
        .map(|png| format!("data:image/png;base64,{}", docklume_imaging::base64(&png)))
        .unwrap_or_default()
}

/// Runs `work` on a blocking thread with COM initialized, as the shell icon
/// calls need.
async fn with_com<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
        // SAFETY: Balanced below on the same thread.
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let result = work();
        if initialized {
            // SAFETY: Balances the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
        result
    })
    .await
    .map_err(|error| error.to_string())
}

fn describe(id: &str, config: &Config, cache: &docklume_shell::icon_cache::IconCache) -> DockApp {
    let custom = config.icon_overrides.get(id);
    let custom_icon = custom
        .and_then(|file| docklume_shell::custom_icons::load(std::path::Path::new(file), PREVIEW_SIDE).ok());
    let (name, shell_icon) = if id == START_ID {
        ("Start".to_owned(), None)
    } else {
        match cache.get(id, PREVIEW_SIDE) {
            Ok(visual) => (visual.name, Some(visual.icon)),
            Err(_) => (docklume_shell::names::display_name(id), None),
        }
    };
    let icon = custom_icon.as_ref().or(shell_icon.as_ref()).map(data_url).unwrap_or_default();
    DockApp {
        id: id.to_owned(),
        name: if name.is_empty() { id.to_owned() } else { name },
        icon,
        custom: custom.is_some(),
    }
}

/// Apps pinned to each dock, for the Side Dock section.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DockPins {
    main: Vec<DockApp>,
    side: Vec<DockApp>,
}

#[tauri::command]
async fn list_dock_pins() -> Result<DockPins, String> {
    with_com(|| {
        let config = get_config();
        let explorer = explorer_id();
        let cache = docklume_shell::icon_cache::IconCache::default();
        let main = config
            .pinned
            .iter()
            .filter(|id| !id.eq_ignore_ascii_case(&explorer))
            .map(|id| describe(id, &config, &cache))
            .collect();
        let side = config
            .second_dock
            .pinned
            .iter()
            .map(|id| describe(id, &config, &cache))
            .collect();
        DockPins { main, side }
    })
    .await
}

/// Moves a pinned app to the Side Dock (`side`) or back to the main dock.
#[tauri::command]
fn move_app(id: String, side: bool) -> Result<(), String> {
    if id.is_empty() || id == START_ID || id.eq_ignore_ascii_case(&explorer_id()) {
        return Err("This app always stays in the main dock.".into());
    }
    docklume_config::update(&docklume_config::default_path(), |mut config| {
        if side {
            docklume_config::move_to_side_dock(&mut config, &id);
        } else {
            docklume_config::move_to_main_dock(&mut config, &id);
        }
        config
    })
    .map_err(|e| e.to_string())?;
    dock_link::notify_config_changed();
    Ok(())
}

/// Every app in the dock: Start, File Explorer, pinned, running and recent
/// apps, and any app that still has a custom icon.
#[tauri::command]
async fn list_dock_apps() -> Result<Vec<DockApp>, String> {
    with_com(|| {
        let config = get_config();
        let explorer = explorer_id();
        let mut ids: Vec<String> = vec![START_ID.to_owned(), explorer.clone()];
        // Running apps appear in the dock even when not pinned.
        let running: Vec<String> = docklume_shell::tracker::WindowTracker::default()
            .list()
            .into_iter()
            .map(|window| window.app_id)
            .collect();
        // Apps pinned to the Windows taskbar, for custom icons there.
        let on_taskbar = docklume_shell::pins::taskbar_pins();
        for id in config
            .pinned
            .iter()
            .chain(&on_taskbar)
            .chain(&running)
            .chain(&config.recent)
            .chain(&config.second_dock.pinned)
            .chain(config.icon_overrides.keys())
        {
            if !ids.iter().any(|known| known.eq_ignore_ascii_case(id)) {
                ids.push(id.clone());
            }
        }
        let cache = docklume_shell::icon_cache::IconCache::default();
        ids.iter().map(|id| describe(id, &config, &cache)).collect()
    })
    .await
}

/// Stores `data` (a PNG or ICNS file, base64) as the icon of app `id`.
#[tauri::command]
async fn set_app_icon(id: String, data: String) -> Result<DockApp, String> {
    with_com(move || {
        let bytes = docklume_imaging::unbase64(&data).ok_or("The file could not be read.")?;
        let folder = docklume_config::icons_folder();
        let stored = docklume_shell::custom_icons::import(&folder, &id, &bytes)
            .map_err(|error| error.to_string())?;
        let mut previous = None;
        let config = docklume_config::update(&docklume_config::default_path(), |mut disk| {
            previous = disk
                .icon_overrides
                .insert(id.clone(), stored.to_string_lossy().into_owned());
            disk
        })
        .map_err(|error| error.to_string())?;
        if let Some(previous) = previous {
            docklume_shell::custom_icons::remove(&folder, std::path::Path::new(&previous));
        }
        dock_link::notify_config_changed();
        let cache = docklume_shell::icon_cache::IconCache::default();
        Ok(describe(&id, &config, &cache))
    })
    .await?
}

/// Goes back to the app's own icon.
#[tauri::command]
async fn reset_app_icon(id: String) -> Result<DockApp, String> {
    with_com(move || {
        let folder = docklume_config::icons_folder();
        let mut previous = None;
        let config = docklume_config::update(&docklume_config::default_path(), |mut disk| {
            previous = disk.icon_overrides.remove(&id);
            disk
        })
        .map_err(|error| error.to_string())?;
        if let Some(previous) = previous {
            docklume_shell::custom_icons::remove(&folder, std::path::Path::new(&previous));
        }
        dock_link::notify_config_changed();
        let cache = docklume_shell::icon_cache::IconCache::default();
        Ok(describe(&id, &config, &cache))
    })
    .await?
}

/// Async: registering the logon entry on the very first run takes a moment.
#[tauri::command]
async fn get_autostart() -> bool {
    tauri::async_runtime::spawn_blocking(|| {
        // On the first run the dock may still be turning it on.
        if let Ok(dock) = dock_exe() {
            autostart::ensure(&dock.to_string_lossy());
        }
        // In the Store package the user can also change this in Windows Settings.
        autostart::sync_with_system();
        autostart::is_enabled()
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<(), String> {
    let dock = dock_exe().map_err(|error| error.to_string())?;
    let target = enabled.then(|| dock.to_string_lossy().into_owned());
    autostart::set(target.as_deref()).map_err(|error| error.to_string())
}

/// What decides whether notifications show on the island now, for the
/// Notifications tab. Only looks; `notification_access` is what asks.
#[derive(serde::Serialize)]
struct NotificationState {
    /// Windows lets Docklume read notifications.
    allowed: bool,
    /// Do not disturb is on in Windows.
    quiet: bool,
}

#[tauri::command]
async fn notification_state() -> NotificationState {
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
    let status = UserNotificationListener::Current().and_then(|listener| listener.GetAccessStatus());
    NotificationState {
        allowed: status == Ok(UserNotificationListenerAccessStatus::Allowed),
        quiet: docklume_shell::system::do_not_disturb(),
    }
}

#[tauri::command]
async fn notification_access(app: tauri::AppHandle) -> Result<String, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let result = windows::UI::Notifications::Management::UserNotificationListener::Current()
            .and_then(|l| l.RequestAccessAsync());
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let operation=rx.recv().map_err(|e|e.to_string())?.map_err(|e|format!("Windows notification access is not available on this PC: {e}."))?;
        let status=operation.join().map_err(|e|e.to_string())?;
        if status==windows::UI::Notifications::Management::UserNotificationListenerAccessStatus::Allowed {
            dock_link::notify_config_changed();
            Ok("Access granted. New notifications show in the tray list and on the Dynamic Island.".into())
        } else {Ok("Access not granted. Turn on notification access in Windows Settings > Privacy & security > Notifications.".into())}
    }).await.map_err(|e|e.to_string())?
}

fn main() {
    docklume_config::migrate_legacy_folder();
    // The Start menu entry opens this app: it also brings back a dock the user quit.
    if !env::args().any(|a| a == "--settings-only")
        && !dock_link::is_running()
        && let Err(error) = dock_exe().and_then(|dock| Command::new(dock).spawn())
    {
        eprintln!("docklume-settings: no se pudo abrir el dock: {error}");
    }
    let result = tauri::Builder::default()
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                if let Some(monitor) = window.current_monitor()? {
                    let scale = monitor.scale_factor();
                    let width = (monitor.size().width as f64 / scale - 32.0).max(240.0);
                    let height = (monitor.size().height as f64 / scale - 80.0).max(240.0);
                    window.set_min_size(Some(tauri::LogicalSize::new(
                        360.0_f64.min(width),
                        360.0_f64.min(height),
                    )))?;
                    window.set_size(tauri::LogicalSize::new(
                        780.0_f64.min(width),
                        560.0_f64.min(height),
                    ))?;
                    window.center()?;
                }
                // The page shows the window once it has painted, so it never
                // opens as a blank white box; this does it anyway if the page
                // cannot.
                let fallback = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(2500));
                    let _ = fallback.show();
                });
            }
            Ok(())
        })
        // First, so a second launch exits before doing anything else.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .invoke_handler(tauri::generate_handler![
            reset_clock_position,
            open_contact,
            notification_access,
            notification_state,
            get_config,
            default_config,
            set_config,
            list_dock_apps,
            list_dock_pins,
            move_app,
            set_app_icon,
            reset_app_icon,
            get_autostart,
            set_autostart,
            island_look::get_island_look,
            island_look::set_island_look,
            island_look::reset_island_look,
            island_look::test_island_notice,
            taskbar_size_state,
            island_look::island_time
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("docklume-settings: {error}");
    }
}
