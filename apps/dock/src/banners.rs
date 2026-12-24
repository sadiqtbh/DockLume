//! Turns off Windows' own notification pop-ups (banners) while Docklume shows notifications on the Dynamic Island, so each one appears
//! once, the Docklume way. Notifications still go to Windows' notification
//! center, which is where Docklume reads them from.
//!
//! It uses the same per-app switch as Settings › System › Notifications ›
//! <app> › "Show notification banners": the `ShowBanner` value under
//! `HKCU\…\Notifications\Settings\<app id>`. Every value is saved before it
//! is changed, in `%APPDATA%\Docklume\windows-banners.json`, and put back
//! when the option is turned off, when the dock quits, and by the watchdog
//! if the dock stops unexpectedly. Windows' own alerts (security, system,
//! updates) are never touched.

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, WAIT_OBJECT_0},
        System::{
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_NOTIFY_CHANGE_LAST_SET,
                REG_NOTIFY_CHANGE_NAME,
                REG_OPTION_NON_VOLATILE, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW,
                RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
            },
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{HSTRING, PWSTR, w},
};

const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";

/// Apps whose pop-ups always stay Windows' own: security and system alerts
/// must never depend on Docklume running.
const PROTECTED_PREFIXES: &[&str] = &[
    "windows.systemtoast.",
    "microsoft.windows.sechealthui",
    "microsoft.sechealthui",
    "windows.defender",
    "microsoft.windows.defender",
    "microsoft.windows.shellexperiencehost",
    "microsoft.windows.cortana",
    "windows.immersivecontrolpanel",
];

/// Whether hiding is in effect right now.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The saved values, keyed by app id: `None` means the value did not exist.
static SAVED: Mutex<Option<BTreeMap<String, Option<u32>>>> = Mutex::new(None);

fn backup_path() -> PathBuf {
    docklume_config::default_path().with_file_name("windows-banners.json")
}

fn load_backup() -> BTreeMap<String, Option<u32>> {
    fs::read_to_string(backup_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_backup(saved: &BTreeMap<String, Option<u32>>) {
    let path = backup_path();
    if saved.is_empty() {
        let _ = fs::remove_file(path);
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(saved) {
        let temp = path.with_extension("json.tmp");
        if fs::write(&temp, text).is_ok() {
            let _ = fs::rename(&temp, &path);
        }
    }
}

fn protected(app: &str) -> bool {
    let lower = app.to_ascii_lowercase();
    app.is_empty() || PROTECTED_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
}

fn key_path(app: &str) -> HSTRING {
    HSTRING::from(format!("{SETTINGS}\\{app}"))
}

/// The current `ShowBanner` of `app`, `None` when it is not set (Windows
/// then shows banners).
fn read_banner(app: &str) -> Option<u32> {
    // SAFETY: The key is opened for reading and closed before returning; the
    // value is read into a local of the size passed.
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &key_path(app), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return None;
        }
        let mut value = 0u32;
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = size_of::<u32>() as u32;
        let read = RegQueryValueExW(
            key,
            w!("ShowBanner"),
            None,
            Some(&mut kind),
            Some((&raw mut value).cast()),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        (read == ERROR_SUCCESS && kind == REG_DWORD && size == 4).then_some(value)
    }
}

/// Sets (`Some`) or removes (`None`) the `ShowBanner` value of `app`.
fn write_banner(app: &str, value: Option<u32>) -> bool {
    // SAFETY: The key is created or opened for setting values and closed
    // before returning; the data pointer covers the 4 bytes passed.
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &key_path(app),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let done = match value {
            Some(value) => {
                RegSetValueExW(key, w!("ShowBanner"), None, REG_DWORD, Some(&value.to_le_bytes()))
                    == ERROR_SUCCESS
            }
            None => {
                let result = RegDeleteValueW(key, w!("ShowBanner"));
                result == ERROR_SUCCESS || result.0 == 2 // ERROR_FILE_NOT_FOUND: already gone
            }
        };
        let _ = RegCloseKey(key);
        done
    }
}

/// The apps Windows already keeps notification settings for.
fn known_apps() -> Vec<String> {
    let mut apps = Vec::new();
    // SAFETY: The key is opened for reading and closed before returning; each
    // name is read into a buffer of the length passed.
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(SETTINGS), None, KEY_READ, &mut key)
            != ERROR_SUCCESS
        {
            return apps;
        }
        for index in 0u32.. {
            let mut buffer = [0u16; 512];
            let mut length = buffer.len() as u32;
            if RegEnumKeyExW(key, index, Some(PWSTR(buffer.as_mut_ptr())), &mut length, None, None, None, None)
                != ERROR_SUCCESS
            {
                break;
            }
            apps.push(String::from_utf16_lossy(&buffer[..length as usize]));
            if index > 4096 {
                break;
            }
        }
        let _ = RegCloseKey(key);
    }
    apps
}

/// Turns Windows' banner off for `app`, remembering its setting first.
fn hide_one(saved: &mut BTreeMap<String, Option<u32>>, app: &str) -> bool {
    if protected(app) || saved.contains_key(app) {
        return false;
    }
    let before = read_banner(app);
    if before == Some(0) {
        // The user already turned it off themselves: nothing to undo later.
        return false;
    }
    saved.insert(app.to_owned(), before);
    if write_banner(app, Some(0)) {
        true
    } else {
        saved.remove(app);
        false
    }
}

/// Turns hiding on or off. On: every app Windows knows gets its banner turned
/// off. Off: every saved setting is put back.
pub fn set_enabled(enabled: bool) {
    let Ok(mut guard) = SAVED.lock() else { return };
    let saved = guard.get_or_insert_with(load_backup);
    if enabled {
        ACTIVE.store(true, Ordering::Relaxed);
        let mut changed = false;
        for app in known_apps() {
            changed |= hide_one(saved, &app);
        }
        if changed {
            save_backup(saved);
        }
    } else {
        ACTIVE.store(false, Ordering::Relaxed);
        restore_into(saved);
    }
}

/// Whether hiding is in effect right now.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Hides the pop-ups of apps Windows got to know since hiding was turned on.
/// Apps already handled are left alone, also when the user turned one back on.
pub fn refresh() {
    let Ok(mut guard) = SAVED.lock() else { return };
    if !active() {
        return;
    }
    let saved = guard.get_or_insert_with(load_backup);
    let mut changed = false;
    for app in known_apps() {
        changed |= hide_one(saved, &app);
    }
    if changed {
        save_backup(saved);
    }
}

/// Calls `tick` when an app sends a notification (Windows notes the time of
/// each app's last one in its settings) or registers for them, and once a
/// second in between, until it says to stop. `tick` gets whether anything
/// changed.
pub fn watch_apps(mut tick: impl FnMut(bool) -> bool) {
    // SAFETY: The key and the event belong to this thread and are closed
    // before it returns; the event outlives every request made with it.
    unsafe {
        let mut key = HKEY::default();
        let opened = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(SETTINGS),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_NOTIFY,
            None,
            &mut key,
            None,
        ) == ERROR_SUCCESS;
        let event = CreateEventW(None, false, false, None).ok();
        let arm = || {
            if let (true, Some(event)) = (opened, event) {
                let _ = RegNotifyChangeKeyValue(key, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(event), true);
            }
        };
        arm();
        loop {
            let changed = match event {
                Some(event) => WaitForSingleObject(event, 1000) == WAIT_OBJECT_0,
                None => {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    false
                }
            };
            if changed {
                arm();
            }
            if !tick(changed) {
                break;
            }
        }
        if let Some(event) = event {
            let _ = CloseHandle(event);
        }
        if opened {
            let _ = RegCloseKey(key);
        }
    }
}

/// An app just sent a notification: from now on its banners are hidden too.
pub fn seen_app(app: &str) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut guard) = SAVED.lock() else { return };
    let saved = guard.get_or_insert_with(load_backup);
    if hide_one(saved, app) {
        save_backup(saved);
    }
}

fn restore_into(saved: &mut BTreeMap<String, Option<u32>>) {
    if saved.is_empty() {
        return;
    }
    saved.retain(|app, before| {
        // Only undo what Docklume did: if the user changed it since, keep theirs.
        if read_banner(app) == Some(0) {
            !write_banner(app, *before)
        } else {
            false
        }
    });
    save_backup(saved);
}

/// Puts every saved banner setting back. Called when the dock quits, by the
/// watchdog after the dock stopped, and by `docklume --restore`.
pub fn restore_all() {
    ACTIVE.store(false, Ordering::Relaxed);
    match SAVED.lock() {
        Ok(mut guard) => {
            let saved = guard.get_or_insert_with(load_backup);
            restore_into(saved);
        }
        Err(_) => restore_into(&mut load_backup()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteKeyW;

    const APP: &str = "Docklume.Test.Banners";

    /// The whole round trip on the real registry of the test machine: hidden
    /// while on, an app that appears later too, a value the user changed is
    /// kept, and everything else is put back.
    #[test]
    fn pop_ups_are_hidden_and_put_back() {
        let late = format!("{APP}.Late");
        let own = format!("{APP}.Own");
        let clean = || {
            for app in [APP, &late, &own] {
                // SAFETY: Deletes this test's own keys.
                unsafe { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &key_path(app)); }
            }
        };
        restore_all();
        clean();
        assert!(write_banner(APP, None) && write_banner(&own, Some(1)));
        set_enabled(true);
        assert_eq!((read_banner(APP), read_banner(&own)), (Some(0), Some(0)));
        // An app Windows only now gets to know.
        assert!(write_banner(&late, None));
        refresh();
        assert_eq!(read_banner(&late), Some(0));
        // The user turns one back on in Windows: it stays on.
        assert!(write_banner(&late, Some(1)));
        refresh();
        assert_eq!(read_banner(&late), Some(1));
        // Off, on and off again, in one go.
        set_enabled(false);
        assert_eq!((read_banner(APP), read_banner(&own), read_banner(&late)), (None, Some(1), Some(1)));
        refresh();
        assert_eq!(read_banner(APP), None);
        set_enabled(true);
        assert_eq!(read_banner(APP), Some(0));
        restore_all();
        assert_eq!((read_banner(APP), read_banner(&own)), (None, Some(1)));
        clean();
    }

    #[test]
    fn windows_alerts_are_never_hidden() {
        assert!(protected("Windows.SystemToast.SecurityAndMaintenance"));
        assert!(protected("Microsoft.Windows.SecHealthUI_cw5n1h2txyewy!SecHealthUI"));
        assert!(protected(""));
        assert!(!protected("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!protected("Microsoft.Office.OUTLOOK.EXE.15"));
    }
}
