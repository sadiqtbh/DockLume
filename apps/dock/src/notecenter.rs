//! The notification list behind the tray's bell and the Dynamic Island's
//! banners: Windows' own list of recent toast notifications, read through the
//! notification listener, newest first.
//!
//! One worker thread owns the listener. It waits for Windows' change event
//! where Windows delivers it, and otherwise looks at the list every couple
//! of seconds, which only compares numbers until something new arrives. The
//! UI thread reads a copy of the list; dismissing and clearing go back to
//! the worker, so the UI never waits on Windows.
//!
//! New notifications are handed to the Dynamic Island process (see
//! `apps/island`), and a click there comes back here to open the app, so
//! both show the same list: what is dismissed in one is gone from the other.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use docklume_config::Config;
use windows::{
    Foundation::{Size, TypedEventHandler},
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Storage::Streams::IRandomAccessStream,
    UI::Notifications::{
        KnownNotificationBindings, NotificationKinds, UserNotification,
        UserNotificationChangedEventArgs,
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus},
    },
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Storage::EnhancedStorage::PKEY_Link_TargetParsingPath,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            DataExchange::COPYDATASTRUCT,
            SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64},
        },
        UI::Shell::{
            IShellItem, IShellItem2, KF_FLAG_DEFAULT, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME,
            QUNS_RUNNING_D3D_FULL_SCREEN, SHCreateItemFromParsingName, SHGetKnownFolderPath,
            SHQueryUserNotificationState,
        },
        UI::WindowsAndMessaging::{
            FindWindowW, GetPropW, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_APP, WM_COPYDATA,
        },
    },
    core::{HSTRING, Interface, w},
};

/// Posted to the dock's window when the list or its unseen state changed.
pub const CHANGED: u32 = WM_APP + 40;

/// `COPYDATASTRUCT::dwData` of the messages to the island.
const ISLAND_SHOW: usize = 0x444C_4E01;
const ISLAND_DISMISS: usize = 0x444C_4E02;
/// Side of the app icons kept for the list and the island.
const ICON_SIDE: u32 = 48;
/// How often the list is read when Windows does not deliver its event. A
/// watcher on the time Windows notes for each app's last notification (see
/// `watch_banners`) wakes the worker the moment one arrives, so this finds
/// what was dismissed elsewhere and is a safety net.
const POLL: Duration = Duration::from_secs(4);
/// Once the event has proved to arrive, a slow safety read in case one was
/// missed.
const RESYNC: Duration = Duration::from_secs(30);
/// How long to wait before asking again when access is not granted.
const ACCESS_RETRY: Duration = Duration::from_secs(10);

/// Whether Windows lets Docklume read notifications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// Not asked yet (the first read is still on its way).
    #[default]
    Unknown,
    Allowed,
    /// Turned off in Windows' privacy settings.
    Denied,
    /// The listener is not available on this PC.
    Unavailable,
}

/// An app's icon as premultiplied BGRA pixels.
#[derive(Debug)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone)]
pub struct Note {
    pub id: u32,
    /// The app's name as Windows shows it.
    pub app: String,
    /// The app's id, to open it; empty when Windows does not say.
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// When it arrived, in 100 ns ticks since 1601 (UTC).
    pub time: i64,
    pub icon: Option<Arc<Icon>>,
    /// Dock ids this notification's app may have in the dock: its
    /// `shell:AppsFolder` id and, for desktop apps, its program's path
    /// (lowercase, as the dock keeps it).
    pub keys: Vec<String>,
}

#[derive(Default)]
struct Store {
    access: Access,
    /// Newest first.
    notes: Vec<Note>,
    unread: HashSet<u32>,
    /// Dismissed here: hidden even if Windows keeps them.
    hidden: HashSet<u32>,
    /// Apps whose dock icon glows briefly because a notification just
    /// arrived: the notification and when it came.
    flashes: Vec<(Note, Instant)>,
}

/// How long a dock icon glows for a new notification: two soft pulses.
pub const FLASH_SPAN: Duration = Duration::from_millis(1400);
/// A burst of notifications from one app glows once in this time.
const FLASH_GAP: Duration = Duration::from_secs(10);

enum Command {
    Dismiss(u32),
    ClearAll,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static COMMANDS: Mutex<VecDeque<Command>> = Mutex::new(VecDeque::new());
static WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static RUNNING: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static ISLAND: AtomicBool = AtomicBool::new(false);
static PREVIEW: AtomicBool = AtomicBool::new(true);
static FOCUS_PAUSE: AtomicBool = AtomicBool::new(true);
static SECONDS: AtomicU32 = AtomicU32::new(5);
static DOCK_FLASH: AtomicBool = AtomicBool::new(true);
/// Windows' own pop-ups are to be hidden (see `banners`); applied by the
/// worker once it knows Docklume may read notifications.
static HIDE_BANNERS: AtomicBool = AtomicBool::new(false);

fn with_store<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    let mut slot = STORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(slot.get_or_insert_with(Store::default))
}

fn wake() {
    let (flag, signal) = &WAKE;
    if let Ok(mut flag) = flag.lock() {
        *flag = true;
        signal.notify_all();
    }
}

fn sleep(timeout: Duration) {
    let (flag, signal) = &WAKE;
    let Ok(guard) = flag.lock() else {
        thread::sleep(timeout);
        return;
    };
    if let Ok((mut guard, _)) = signal.wait_timeout_while(guard, timeout, |woken| !*woken) {
        *guard = false;
    }
}

fn post_changed() {
    let target = TARGET.load(Ordering::Relaxed);
    if target != 0 {
        // SAFETY: Only posts a message; a window that is gone ignores it.
        unsafe {
            let _ = PostMessageW(Some(HWND(target as *mut _)), CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

/* ---------------------------------------------------------------- public */

/// Starts or stops the listener to match the settings. `window` is the
/// dock's own window, which gets [`CHANGED`].
pub fn configure(config: &Config, window: isize) {
    let wanted = !crate::side_mode()
        && (config.system_tray.notifications || config.island_notifications);
    TARGET.store(window, Ordering::Relaxed);
    ISLAND.store(config.island_notifications && config.island_enabled, Ordering::Relaxed);
    PREVIEW.store(config.notification_contents, Ordering::Relaxed);
    FOCUS_PAUSE.store(config.notification_focus, Ordering::Relaxed);
    SECONDS.store(config.notification_seconds.clamp(3, 15), Ordering::Relaxed);
    DOCK_FLASH.store(config.dock_notification_flash, Ordering::Relaxed);
    // Windows' pop-ups are hidden only while the island can show them instead.
    let hide = wanted && config.hide_windows_banners && config.island_notifications && config.island_enabled;
    if HIDE_BANNERS.swap(hide, Ordering::Relaxed) != hide {
        if !hide {
            crate::banners::set_enabled(false);
        }
        wake();
    }
    WANTED.store(wanted, Ordering::Relaxed);
    if wanted && !RUNNING.swap(true, Ordering::AcqRel) {
        thread::spawn(worker);
    } else if !wanted {
        wake();
    }
}

/// Whether Windows lets Docklume read notifications.
#[must_use]
pub fn access() -> Access {
    with_store(|store| store.access)
}

/// The notifications to show, newest first.
#[must_use]
pub fn notes() -> Vec<Note> {
    with_store(|store| store.notes.clone())
}

/// Whether notifications arrived that the list has not shown yet.
#[must_use]
pub fn unread() -> bool {
    with_store(|store| !store.unread.is_empty())
}

/// Whether the dock's notification bell glows now: only right after a
/// notification arrived, for [`FLASH_SPAN`] (bursts from one app glow once).
#[must_use]
pub fn bell_flashes() -> bool {
    if !DOCK_FLASH.load(Ordering::Relaxed) {
        return false;
    }
    with_store(|store| store.flashes.iter().any(|(_, at)| at.elapsed() < FLASH_SPAN))
}

/// The app `id` was opened from the dock: its notifications count as seen.
pub fn seen_app(id: &str) {
    let changed = with_store(|store| {
        let before = store.unread.len();
        let seen: Vec<u32> = store
            .notes
            .iter()
            .filter(|note| matches_app(note, id))
            .map(|note| note.id)
            .collect();
        for note in seen {
            store.unread.remove(&note);
        }
        store.flashes.retain(|(note, _)| !matches_app(note, id));
        before != store.unread.len()
    });
    if changed {
        post_changed();
    }
}

fn matches_app(note: &Note, id: &str) -> bool {
    if note.keys.iter().any(|key| key.eq_ignore_ascii_case(id)) {
        return true;
    }
    // Last resort for desktop apps whose notifications carry no program
    // path: the program's file name in the app's display name
    // ("telegram.exe" for "Telegram Desktop").
    let lower = id.to_lowercase();
    if lower.starts_with("shell:") || !lower.ends_with(".exe") {
        return false;
    }
    let stem = lower
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(".exe")
        .to_owned();
    let app: String = note.app.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    if stem.chars().count() < 4 {
        return false;
    }
    if app == stem {
        return true;
    }
    // Or as a whole word of the app's name or id ("explorer.exe" for
    // "File Explorer" / "Microsoft.Windows.Explorer").
    let word = |text: &str| {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|part| part == stem)
    };
    word(&note.app) || note.keys.iter().filter(|key| !key.contains(":\\")).any(|key| word(key))
}

/// The list is on screen: everything in it is seen.
pub fn mark_read() {
    let changed = with_store(|store| {
        let had = !store.unread.is_empty();
        store.unread.clear();
        had
    });
    if changed {
        post_changed();
    }
}

/// Removes one notification, here, from Windows' list and from the island.
pub fn dismiss(id: u32) {
    with_store(|store| {
        store.hidden.insert(id);
        store.unread.remove(&id);
        store.notes.retain(|note| note.id != id);
    });
    island_dismiss(id);
    if let Ok(mut commands) = COMMANDS.lock() {
        commands.push_back(Command::Dismiss(id));
    }
    wake();
    post_changed();
}

/// Removes every notification.
pub fn clear_all() {
    with_store(|store| {
        let ids: Vec<u32> = store.notes.iter().map(|note| note.id).collect();
        store.hidden.extend(ids);
        store.notes.clear();
        store.unread.clear();
    });
    island_dismiss(0);
    if let Ok(mut commands) = COMMANDS.lock() {
        commands.push_back(Command::ClearAll);
    }
    wake();
    post_changed();
}

/// Opens the app a notification came from, then removes it, as a click on a
/// notification does on Windows and macOS. Returns `false` when there is no
/// app to open.
pub fn open(id: u32) -> bool {
    let aumid = with_store(|store| {
        store
            .notes
            .iter()
            .find(|note| note.id == id)
            .map(|note| note.aumid.clone())
    });
    let Some(aumid) = aumid else {
        return false;
    };
    let target = format!("shell:AppsFolder\\{aumid}");
    // Only an app the Start menu knows can be opened this way; for others
    // the notification stays, and the caller shows the list instead.
    // SAFETY: Resolves a parsing name; the item is released when dropped.
    let known = !aumid.is_empty()
        && unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(&target), None) }.is_ok();
    if !known {
        return false;
    }
    dismiss(id);
    thread::spawn(move || {
        // SAFETY: COM for this short-lived thread only.
        let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        if let Err(error) = docklume_shell::launcher::open(&target) {
            eprintln!("docklume: could not open the notification's app: {error}");
        }
        if initialised {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
    });
    true
}

/// "now", "5m", "2h", "3d": how long ago `time` (ticks since 1601) was.
#[must_use]
pub fn ago(time: i64) -> String {
    // SAFETY: Fills a plain structure.
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = (i64::from(now.dwHighDateTime) << 32) | i64::from(now.dwLowDateTime);
    let minutes = ((now - time).max(0) / 10_000_000) / 60;
    match minutes {
        0 => crate::strings::text().now.to_owned(),
        1..=59 => format!("{minutes}m"),
        60..=1439 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/* ---------------------------------------------------------------- worker */

fn worker() {
    // SAFETY: COM for this thread, balanced below.
    let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    // Right after sign-in the notification platform may still be starting;
    // asking it too early can leave the listener broken for the session.
    // SAFETY: No arguments.
    let uptime = unsafe { GetTickCount64() };
    if uptime < 120_000 {
        sleep(Duration::from_millis(120_000 - uptime).min(Duration::from_secs(30)));
    }
    let mut known: HashMap<u32, Note> = HashMap::new();
    let mut icons: HashMap<String, Option<Arc<Icon>>> = HashMap::new();
    let mut first = true;
    while WANTED.load(Ordering::Relaxed) {
        let listener = match UserNotificationListener::Current() {
            Ok(listener) => listener,
            Err(_) => {
                set_access(Access::Unavailable);
                sleep(ACCESS_RETRY);
                continue;
            }
        };
        let mut status = listener.GetAccessStatus();
        if status != Ok(UserNotificationListenerAccessStatus::Allowed) {
            status = listener.RequestAccessAsync().and_then(|operation| operation.join());
        }
        match status {
            Ok(UserNotificationListenerAccessStatus::Allowed) => set_access(Access::Allowed),
            Ok(_) => {
                set_access(Access::Denied);
                sleep(ACCESS_RETRY);
                continue;
            }
            Err(_) => {
                set_access(Access::Unavailable);
                sleep(ACCESS_RETRY);
                continue;
            }
        }
        // Real-time: wake up as soon as Windows writes a notification (or its
        // removal) to its database, instead of waiting for the next poll.
        let watching = watch_database();
        watch_banners(&watching);
        // The installed app has no package identity: Windows lets it read the
        // list all the same, but may refuse this event or never deliver it.
        // Until one arrives, the list is read on a short timer.
        let events = Arc::new(AtomicBool::new(false));
        let heard = events.clone();
        let token = listener
            .NotificationChanged(&TypedEventHandler::<UserNotificationListener, UserNotificationChangedEventArgs>::new(
                move |_, _| {
                    heard.store(true, Ordering::Relaxed);
                    wake();
                    Ok(())
                },
            ))
            .ok();
        while WANTED.load(Ordering::Relaxed) {
            // Hidden only while the island can really show them instead.
            let hide = HIDE_BANNERS.load(Ordering::Relaxed) && island_ready();
            if hide != crate::banners::active() {
                crate::banners::set_enabled(hide);
            } else {
                crate::banners::refresh();
            }
            run_commands(&listener);
            if read(&listener, &mut known, &mut icons, first).is_err() {
                break;
            }
            first = false;
            sleep(if events.load(Ordering::Relaxed) { RESYNC } else { POLL });
        }
        if crate::banners::active() {
            crate::banners::set_enabled(false);
        }
        watching.store(false, Ordering::Relaxed);
        if let Some(token) = token {
            let _ = listener.RemoveNotificationChanged(token);
        }
        if WANTED.load(Ordering::Relaxed) {
            sleep(Duration::from_secs(3));
        }
    }
    with_store(|store| *store = Store::default());
    RUNNING.store(false, Ordering::Release);
    post_changed();
    if initialised {
        // SAFETY: Balances the call above.
        unsafe { CoUninitialize() };
    }
    // Settings may have switched it back on while it was stopping.
    if WANTED.load(Ordering::Relaxed) && !RUNNING.swap(true, Ordering::AcqRel) {
        thread::spawn(worker);
    }
}

/// Wakes the worker when an app sends a notification, also its first one, so
/// that it shows at once and its pop-ups are hidden too, and when the island
/// comes or goes, so they are handed back to Windows while it cannot show them.
fn watch_banners(running: &Arc<AtomicBool>) {
    let flag = running.clone();
    thread::spawn(move || {
        let mut ready = island_ready();
        crate::banners::watch_apps(|changed| {
            let now = island_ready();
            if changed || now != ready {
                ready = now;
                if changed {
                    // Windows may note the time just before the list has it.
                    thread::sleep(Duration::from_millis(120));
                    wake();
                    thread::sleep(Duration::from_millis(500));
                }
                wake();
            }
            flag.load(Ordering::Relaxed) && WANTED.load(Ordering::Relaxed)
        });
    });
}

/// Watches Windows' notification database folder and wakes the worker,
/// shortly after each write, so new and dismissed notifications show up in
/// Docklume at once. Returns the flag that stops the watcher.
fn watch_database() -> Arc<AtomicBool> {
    use windows::Win32::{
        Foundation::WAIT_OBJECT_0,
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        System::Threading::WaitForSingleObject,
    };
    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    let Some(folder) = std::env::var_os("LOCALAPPDATA")
        .map(|base| std::path::PathBuf::from(base).join(r"Microsoft\Windows\Notifications"))
        .filter(|folder| folder.is_dir())
    else {
        return running;
    };
    thread::spawn(move || {
        // SAFETY: The change handle is used only on this thread and closed
        // before it returns.
        unsafe {
            let Ok(handle) = FindFirstChangeNotificationW(
                &HSTRING::from(folder.as_os_str()),
                false,
                FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_FILE_NAME,
            ) else {
                return;
            };
            while flag.load(Ordering::Relaxed) && WANTED.load(Ordering::Relaxed) {
                // Wakes once a second to notice when it should stop.
                if WaitForSingleObject(handle, 1000) == WAIT_OBJECT_0 {
                    // Windows writes the database in a few steps; read once
                    // they are done instead of in the middle.
                    thread::sleep(Duration::from_millis(120));
                    wake();
                    if FindNextChangeNotification(handle).is_err() {
                        break;
                    }
                }
            }
            let _ = FindCloseChangeNotification(handle);
        }
    });
    running
}

fn set_access(access: Access) {
    let changed = with_store(|store| std::mem::replace(&mut store.access, access) != access);
    if changed {
        post_changed();
    }
}

fn run_commands(listener: &UserNotificationListener) {
    let commands: Vec<Command> = COMMANDS
        .lock()
        .map(|mut commands| commands.drain(..).collect())
        .unwrap_or_default();
    for command in commands {
        match command {
            Command::Dismiss(id) => {
                let _ = listener.RemoveNotification(id);
            }
            Command::ClearAll => {
                let _ = listener.ClearNotifications();
            }
        }
    }
}

/// Reads Windows' list; new notifications are read in full, go to the
/// island and count as unseen. `first` marks the read at start, whose
/// notifications are old news.
fn read(
    listener: &UserNotificationListener,
    known: &mut HashMap<u32, Note>,
    icons: &mut HashMap<String, Option<Arc<Icon>>>,
    first: bool,
) -> windows::core::Result<()> {
    let list = listener.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    let mut ids = HashSet::new();
    let mut fresh = Vec::new();
    for item in &list {
        let Ok(id) = item.Id() else { continue };
        ids.insert(id);
        if known.contains_key(&id) {
            continue;
        }
        if let Some(note) = parse(&item, id, icons) {
            if !first && HIDE_BANNERS.load(Ordering::Relaxed) {
                crate::banners::seen_app(&note.aumid);
            }
            known.insert(id, note.clone());
            fresh.push(note);
        }
    }
    let before = known.len();
    known.retain(|id, _| ids.contains(id));
    if fresh.is_empty() && before == known.len() {
        return Ok(());
    }
    let mut notes: Vec<Note> = known.values().cloned().collect();
    notes.sort_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
    let mut flashed = false;
    let shown: Vec<Note> = with_store(|store| {
        store.hidden.retain(|id| ids.contains(id));
        notes.retain(|note| !store.hidden.contains(&note.id));
        store.unread.retain(|id| ids.contains(id));
        let mut shown = Vec::new();
        if !first {
            let quiet = quiet_now();
            store.flashes.retain(|(_, at)| at.elapsed() < FLASH_GAP);
            for note in &fresh {
                if !store.hidden.contains(&note.id) {
                    store.unread.insert(note.id);
                    shown.push(note.clone());
                    // One short glow per app per burst; none while the user
                    // asked for quiet or a full-screen app runs.
                    let recent = store.flashes.iter().any(|(other, _)| other.app == note.app && other.keys == note.keys);
                    if DOCK_FLASH.load(Ordering::Relaxed) && !quiet && !recent {
                        store.flashes.push((note.clone(), Instant::now()));
                        flashed = true;
                    }
                }
            }
        }
        store.notes = notes;
        shown
    });
    post_changed();
    if flashed {
        // Redraw once the glow is over, so its layer goes away.
        thread::spawn(|| {
            thread::sleep(FLASH_SPAN + Duration::from_millis(100));
            post_changed();
        });
    }
    // Oldest first, so the newest stays on the island.
    let mut shown = shown;
    shown.sort_by_key(|note| note.time);
    for note in shown {
        island_show(&note);
    }
    Ok(())
}

fn parse(item: &UserNotification, id: u32, icons: &mut HashMap<String, Option<Arc<Icon>>>) -> Option<Note> {
    let info = item.AppInfo().ok();
    let display = info.as_ref().and_then(|info| info.DisplayInfo().ok());
    let app = display
        .as_ref()
        .and_then(|display| display.DisplayName().ok())
        .map(|name| name.to_string())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::strings::text().tray_notifications.to_owned());
    let aumid = info
        .as_ref()
        .and_then(|info| info.AppUserModelId().ok())
        .map(|id| id.to_string())
        .unwrap_or_default();
    let mut texts: Vec<String> = Vec::new();
    if let Ok(notification) = item.Notification()
        && let Ok(visual) = notification.Visual()
    {
        let binding = KnownNotificationBindings::ToastGeneric()
            .and_then(|name| visual.GetBinding(&name))
            .or_else(|_| visual.Bindings().and_then(|bindings| bindings.GetAt(0)));
        if let Ok(binding) = binding
            && let Ok(elements) = binding.GetTextElements()
        {
            for element in &elements {
                if let Ok(text) = element.Text() {
                    let text = text.to_string().replace(['\r', '\n', '\t'], " ");
                    let text = text.trim().to_owned();
                    if !text.is_empty() {
                        texts.push(text);
                    }
                }
            }
        }
    }
    let mut texts = texts.into_iter();
    let title = texts.next().unwrap_or_else(|| app.clone());
    let body = texts.collect::<Vec<_>>().join(" ");
    let time = item.CreationTime().map(|time| time.UniversalTime).unwrap_or_default();
    let key = if aumid.is_empty() { app.clone() } else { aumid.clone() };
    let keys = app_keys(&aumid);
    let icon = icons
        .entry(key)
        .or_insert_with(|| {
            // The app's own logo; else the icon Windows shows for the app in
            // Start; else its program's icon. With none, the island and the
            // list draw a plain bell.
            display
                .as_ref()
                .and_then(logo)
                .or_else(|| (!aumid.is_empty()).then(|| shell_icon(&format!("shell:AppsFolder\\{aumid}"))).flatten())
                .or_else(|| keys.iter().filter(|key| !key.starts_with("shell:")).find_map(|path| shell_icon(path)))
        })
        .clone();
    Some(Note {
        id,
        app,
        aumid,
        title,
        body,
        time,
        icon,
        keys,
    })
}

/// An icon through the shell (Start's app list or a program file), at the
/// list's icon size.
fn shell_icon(parsing_name: &str) -> Option<Arc<Icon>> {
    let image = docklume_shell::icons::load_icon(parsing_name, ICON_SIDE).ok()?;
    let (width, height) = (image.width, image.height);
    if width == 0 || height == 0 || width > 256 || height > 256 || image.bgra.len() != (width * height * 4) as usize {
        return None;
    }
    // An all-transparent image is the shell's way of saying "no icon".
    if image.bgra.chunks_exact(4).all(|px| px[3] == 0) {
        return None;
    }
    Some(Arc::new(Icon {
        width,
        height,
        pixels: image.bgra,
    }))
}

/// The dock ids an app with notification id `aumid` may have: its
/// `shell:AppsFolder` id, and the program a desktop app's Start entry opens.
fn app_keys(aumid: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if aumid.is_empty() {
        return keys;
    }
    let apps_folder = format!("shell:AppsFolder\\{aumid}");
    keys.push(apps_folder.clone());
    let mut push_path = |path: String| {
        let path = path.trim().to_lowercase();
        if path.ends_with(".exe") && !keys.contains(&path) {
            keys.push(path);
        }
    };
    // SAFETY: COM is initialised on the worker thread; the item and the
    // returned string are released before leaving.
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(&apps_folder), None)
            && let Ok(raw) = item.GetString(&PKEY_Link_TargetParsingPath)
        {
            let text = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));
            push_path(text);
        }
    }
    // "{known folder}\\rest\\program.exe", the id Windows gives desktop apps
    // without their own.
    if let Some(rest) = aumid.strip_prefix('{')
        && let Some((guid, tail)) = rest.split_once("}\\")
        && let Ok(guid) = windows::core::GUID::try_from(guid)
    {
        // SAFETY: The returned string is freed below.
        unsafe {
            if let Ok(raw) = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None) {
                let folder = raw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(raw.0 as *const _));
                push_path(format!("{folder}\\{tail}"));
            }
        }
    }
    if aumid.len() > 3 && aumid.as_bytes().get(1) == Some(&b':') {
        push_path(aumid.to_owned());
    }
    keys
}

fn logo(display: &windows::ApplicationModel::AppDisplayInfo) -> Option<Arc<Icon>> {
    let side = ICON_SIDE as f32;
    let reference = display.GetLogo(Size { Width: side, Height: side }).ok()?;
    let stream: IRandomAccessStream = reference.OpenReadAsync().ok()?.join().ok()?.cast().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(ICON_SIDE).ok()?;
    transform.SetScaledHeight(ICON_SIDE).ok()?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?
        .DetachPixelData()
        .ok()?;
    let pixels = pixels.to_vec();
    (pixels.len() == (ICON_SIDE * ICON_SIDE * 4) as usize).then(|| {
        Arc::new(Icon {
            width: ICON_SIDE,
            height: ICON_SIDE,
            pixels,
        })
    })
}

/* ---------------------------------------------------------------- island */

fn island_window() -> Option<HWND> {
    // SAFETY: Read-only window lookup.
    unsafe { FindWindowW(w!("Docklume.NativeIsland"), None).ok() }.filter(|window| !window.is_invalid())
}

/// Whether a notification sent to the island now would be seen: it runs (or
/// was there moments ago, while it restarts) and was not hidden by hand.
fn island_ready() -> bool {
    const RESTART: Duration = Duration::from_secs(15);
    static SEEN: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut seen) = SEEN.lock() else { return false };
    match island_window() {
        Some(window) => {
            *seen = Some(Instant::now());
            // SAFETY: Reads a property of a window; a window that is gone has none.
            unsafe { GetPropW(window, w!("Docklume.Hidden")) }.is_invalid()
        }
        None => seen.is_some_and(|at| at.elapsed() < RESTART),
    }
}

fn send(window: HWND, kind: usize, payload: &[u8]) {
    let data = COPYDATASTRUCT {
        dwData: kind,
        cbData: payload.len() as u32,
        lpData: payload.as_ptr() as *mut _,
    };
    // SAFETY: `data` and `payload` live for the duration of the call; a hung
    // island is skipped after the timeout.
    unsafe {
        let mut result = 0usize;
        // The island accepts banners only from the dock that started it, and
        // checks that through the sending window passed here.
        let _ = SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(crate::app::main_window().0 as usize),
            LPARAM(&data as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut result),
        );
    }
}

/// Do not disturb or Focus is on, or a full-screen app, game or
/// presentation is running: no glow then.
fn quiet_now() -> bool {
    // For testing on a PC that is in Do not disturb; never set normally.
    if std::env::var_os("DOCKLUME_TEST_GLOW_ANYWAY").is_some() {
        return false;
    }
    if crate::quick::focus() == Some(true) {
        return true;
    }
    // SAFETY: Reads the shell's notification state into a local.
    if let Ok(state) = unsafe { SHQueryUserNotificationState() }
        && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_QUIET_TIME)
    {
        return true;
    }
    docklume_shell::system::do_not_disturb()
}


fn island_show(note: &Note) {
    if !ISLAND.load(Ordering::Relaxed) {
        return;
    }
    if FOCUS_PAUSE.load(Ordering::Relaxed) && crate::quick::focus() == Some(true) {
        return;
    }
    let Some(window) = island_window() else {
        return;
    };
    let preview = PREVIEW.load(Ordering::Relaxed);
    let (title, body) = if preview {
        (note.title.clone(), note.body.clone())
    } else {
        (crate::strings::text().new_notification.to_owned(), String::new())
    };
    let short = |text: &str, limit: usize| -> String {
        if text.chars().count() > limit {
            let mut cut: String = text.chars().take(limit - 1).collect();
            cut.push('…');
            cut
        } else {
            text.to_owned()
        }
    };
    // Header: version, id, seconds, icon width, icon height, then the
    // texts as NUL-ended UTF-16 and the icon's pixels.
    let (iw, ih, pixels): (u32, u32, &[u8]) = match &note.icon {
        Some(icon) => (icon.width, icon.height, &icon.pixels),
        None => (0, 0, &[]),
    };
    let mut payload = Vec::with_capacity(64 + pixels.len());
    for value in [1u32, note.id, SECONDS.load(Ordering::Relaxed), iw, ih] {
        payload.extend_from_slice(&value.to_le_bytes());
    }
    for text in [short(&note.app, 60), short(&title, 120), short(&body, 200)] {
        for unit in text.encode_utf16().chain(std::iter::once(0)) {
            payload.extend_from_slice(&unit.to_le_bytes());
        }
    }
    payload.extend_from_slice(pixels);
    send(window, ISLAND_SHOW, &payload);
}

fn island_dismiss(id: u32) {
    if let Some(window) = island_window() {
        send(window, ISLAND_DISMISS, &id.to_le_bytes());
    }
}
