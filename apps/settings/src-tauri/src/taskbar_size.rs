
/// Applies the Windows taskbar height chosen in Settings.
///
/// The values Windows had before Docklume first changed them are kept in
/// taskbar-size-before.txt next to the settings, so "Windows default" (and
/// uninstalling) puts them back exactly, even when Windows had no such value.
/// Older files hold only the TaskbarSi value; newer ones add `size=` for the
/// TaskbarSize value Windows 11 26H2 reads.
use std::path::PathBuf;

use docklume_config::TaskbarHeight;
use docklume_shell::system;

fn before_path() -> PathBuf {
    docklume_config::default_path().with_file_name("taskbar-size-before.txt")
}

fn parse(text: &str) -> Option<Option<u32>> {
    let text = text.trim();
    if text == "none" { Some(None) } else { text.parse().ok().map(Some) }
}

/// (TaskbarSi before, TaskbarSize before if it was recorded).
fn saved_before() -> Option<(Option<u32>, Option<Option<u32>>)> {
    let text = std::fs::read_to_string(before_path()).ok()?;
    let mut lines = text.lines();
    let si = parse(lines.next()?)?;
    let size = lines.next().and_then(|line| line.trim().strip_prefix("size=")).and_then(parse);
    Some((si, size))
}

/// Windows 11 22H2 or later, where the taskbar has a size setting.
pub fn supported() -> bool {
    system::taskbar_size_supported()
}

/// TaskbarSize on 26H2: 0 normal, 1 small.
fn new_value(height: TaskbarHeight) -> Option<u32> {
    match height {
        TaskbarHeight::Small => Some(1),
        _ => Some(0),
    }
}

/// Makes the taskbar match the chosen height. Returns whether the registry changed.
pub fn apply(height: TaskbarHeight) -> bool {
    if !supported() {
        return false;
    }
    let new_style = system::taskbar_size_uses_new_value();
    let current = system::taskbar_size();
    let current_new = system::taskbar_size_new();
    let changed = match height.si() {
        Some(si) => {
            if saved_before().is_none() {
                let text = current.map_or("none".to_owned(), |value| value.to_string());
                let size = current_new.map_or("none".to_owned(), |value| value.to_string());
                let _ = std::fs::write(before_path(), format!("{text}\nsize={size}\n"));
            }
            let mut changed = false;
            if new_style && height != TaskbarHeight::Large {
                let want = new_value(height);
                if current_new != want {
                    changed |= system::set_taskbar_size_new(want);
                }
            } else if current != Some(si) {
                changed |= system::set_taskbar_size(Some(si));
            }
            changed
        }
        None => {
            let Some((before, before_new)) = saved_before() else {
                return false;
            };
            let mut changed = current != before && system::set_taskbar_size(before);
            if let Some(before_new) = before_new {
                if current_new != before_new {
                    changed |= system::set_taskbar_size_new(before_new);
                }
            }
            let _ = std::fs::remove_file(before_path());
            changed
        }
    };
    if changed {
        system::broadcast_tray_settings();
    }
    changed
}
