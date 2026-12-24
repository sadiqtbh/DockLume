//! The island's clock and lyric styles. The island keeps these itself (its
//! right-click menu writes them), so the app reads and writes the same file.

use serde::{Deserialize, Serialize};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, LPARAM, WPARAM},
        Globalization::{GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, LOCALE_IFIRSTDAYOFWEEK, TIME_NOSECONDS},
        System::{
            Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE},
            WindowsProgramming::{GetPrivateProfileIntW, WritePrivateProfileStringW},
        },
        UI::WindowsAndMessaging::{FindWindowW, GetPropW, PostMessageW, RegisterWindowMessageW},
    },
};

/// The last style of each list, as in the island's `clock_styles.h` and
/// `lyric_styles.h`.
const LAST_CLOCK: u32 = 12;
const LAST_LYRIC: u32 = 19;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IslandLook {
    clock_style: u32,
    lyric_style: u32,
    lyrics: bool,
    hide_time_with_music: bool,
    /// The island's colours right now, `0xRRGGBB`; written by the island only.
    #[serde(default)]
    pill: u32,
    #[serde(default)]
    ink: u32,
}

/// Everything the island's right-click menu keeps for itself, for "Restore
/// defaults" and the island page's reset.
const MENU_CHOICES: [PCWSTR; 16] = [
    w!("ClockStyle"), w!("LyricStyle"), w!("CollapsedLyrics"), w!("HideTimeWithMusic"), w!("ColorThemeV2"),
    w!("PillOpacityOverride"), w!("W11StyleOverride"), w!("NotchStyleOverride"), w!("StripModeOverride"),
    w!("StripModeOverrideBase"), w!("MediaTabLyricsOverride"), w!("MediaTabLyricsOverrideBase"),
    w!("LyricsPinnedFirst"), w!("ExpandOnHoverOverride"), w!("GameOverlayPinned"), w!("ManuallyHidden"),
];

/// The time as the island writes it, with the words its clock styles use.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IslandTime {
    time: String,
    day: String,
    weekday: String,
    /// 0 is Monday, as in `LOCALE_IFIRSTDAYOFWEEK`.
    first_day: u32,
}

fn state_file() -> Option<HSTRING> {
    let folder = docklume_config::default_path().parent()?.to_owned();
    std::fs::create_dir_all(&folder).ok()?;
    Some(HSTRING::from(folder.join("island-state.ini").as_os_str()))
}

#[tauri::command]
pub fn get_island_look() -> IslandLook {
    let file = state_file().unwrap_or_default();
    let read = |key: PCWSTR, fallback: i32| unsafe { GetPrivateProfileIntW(w!("State"), key, fallback, &file) }.max(0) as u32;
    IslandLook {
        clock_style: read(w!("ClockStyle"), 0).min(LAST_CLOCK),
        lyric_style: read(w!("LyricStyle"), 0).min(LAST_LYRIC),
        lyrics: read(w!("CollapsedLyrics"), 1) != 0,
        hide_time_with_music: read(w!("HideTimeWithMusic"), 0) != 0,
        pill: read(w!("PillColor"), 0x08080a),
        ink: read(w!("InkColor"), 0xffffff),
    }
}

#[tauri::command]
pub fn island_time() -> IslandTime {
    let mut buffer = [0u16; 96];
    let text = |buffer: &[u16], length: i32| String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize]);
    let date = |pattern: PCWSTR, buffer: &mut [u16; 96]| {
        let length = unsafe { GetDateFormatEx(PCWSTR::null(), Default::default(), None, pattern, Some(buffer), PCWSTR::null()) };
        text(buffer, length)
    };
    let day = date(w!("ddd"), &mut buffer).to_uppercase();
    let weekday = date(w!("dddd"), &mut buffer);
    let length = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut buffer)) };
    let time = text(&buffer, length);
    let length = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut buffer)) };
    let first_day = text(&buffer, length).parse().unwrap_or(6);
    IslandTime { time, day, weekday, first_day }
}

#[tauri::command]
pub fn reset_island_look() -> Result<(), String> {
    let file = state_file().ok_or("The settings folder is not available.")?;
    for key in MENU_CHOICES {
        // No value: the entry is removed.
        unsafe { WritePrivateProfileStringW(w!("State"), key, PCWSTR::null(), &file) }.map_err(|error| error.to_string())?;
    }
    signal_island();
    Ok(())
}

#[tauri::command]
pub fn set_island_look(look: IslandLook) -> Result<(), String> {
    let file = state_file().ok_or("The settings folder is not available.")?;
    for (key, value) in [
        (w!("ClockStyle"), look.clock_style.min(LAST_CLOCK)),
        (w!("LyricStyle"), look.lyric_style.min(LAST_LYRIC)),
        (w!("CollapsedLyrics"), u32::from(look.lyrics)),
        (w!("HideTimeWithMusic"), u32::from(look.hide_time_with_music)),
    ] {
        unsafe { WritePrivateProfileStringW(w!("State"), key, &HSTRING::from(value.to_string()), &file) }
            .map_err(|error| error.to_string())?;
    }
    signal_island();
    Ok(())
}

/// Has the island show its sample email now, Do not disturb or not. "contents"
/// and "seconds" are the page's choices, which may not be saved yet.
#[tauri::command]
pub fn test_island_notice(contents: bool, seconds: u32) -> Result<(), String> {
    // SAFETY: Looks up a window, reads a property of it and posts a message
    // without associated data.
    unsafe {
        let island = FindWindowW(w!("Docklume.NativeIsland"), None)
            .map_err(|_| "The island is not running. Turn it on, wait a moment and try again.")?;
        if !GetPropW(island, w!("Docklume.Hidden")).is_invalid() {
            return Err("The island is hidden right now. Show it again and try once more.".into());
        }
        let message = RegisterWindowMessageW(w!("Docklume.SampleNotice"));
        PostMessageW(Some(island), message, WPARAM(0), LPARAM((seconds.clamp(3, 15) | if contents { 0 } else { 0x100 }) as isize))
            .map_err(|error| error.to_string())
    }
}

/// Tells a running island to read its files again.
fn signal_island() {
    unsafe {
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\Docklume.Island.Reload")) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quoted names between `start` and the next `end`.
    fn names<'a>(source: &'a str, start: &str, end: &str) -> Vec<&'a str> {
        let list = source.split_once(start).map_or("", |(_, rest)| rest);
        let list = list.split_once(end).map_or("", |(list, _)| list);
        list.split('"').skip(1).step_by(2).collect()
    }

    #[test]
    fn island_and_settings_should_offer_the_same_clock_styles() {
        let island = names(include_str!("../../../island/clock_styles.h"), "names[] = {", "};");
        let settings: Vec<String> = names(include_str!("../../src/island-look.tsx"), "const CLOCKS = [", "];")
            .iter()
            .map(|name| name.replace('&', "and"))
            .collect();
        assert_eq!(island, settings);
        assert_eq!(island.len(), LAST_CLOCK as usize + 1);
    }

    #[test]
    fn resetting_should_know_every_choice_the_island_keeps() {
        let island = include_str!("../../../island/island.cpp");
        for key in MENU_CHOICES {
            let key = unsafe { key.to_string() }.unwrap_or_default();
            assert!(island.contains(&format!("L\"{key}\"")), "{key}");
        }
    }

    #[test]
    fn island_menu_should_name_the_same_sizes_as_settings() {
        let island = include_str!("../../../island/island.cpp");
        let settings = include_str!("../../src/island-size.tsx");
        for (size, name) in [(85, "Compact"), (100, "Normal"), (130, "Large"), (160, "Extra large")] {
            assert!(island.contains(&format!("{{{size}, L\"{name}\"}}")), "{name}");
            assert!(settings.contains(&format!("{{ size: {size}, name: \"{name}\"")), "{name}");
        }
    }

    #[test]
    fn island_time_should_be_split_into_its_parts() {
        let now = island_time();
        assert!(now.time.chars().any(|c| c.is_ascii_digit()) && !now.day.is_empty() && !now.weekday.is_empty());
        assert!(now.first_day < 7);
    }

    #[test]
    fn island_menu_and_settings_should_allow_the_same_sizes() {
        let island = include_str!("../../../island/island.cpp");
        for (name, asked) in [("kIslandSizeMin", 0), ("kIslandSizeMax", u32::MAX)] {
            let config = docklume_config::Config { island_scale: asked, ..Default::default() }.sanitized();
            assert!(island.contains(&format!("{name} = {};", config.island_scale)), "{name}");
        }
    }

    #[test]
    fn island_and_settings_should_offer_the_same_lyric_styles() {
        let island = names(include_str!("../../../island/lyric_styles.h"), "kNames[] = {", "};");
        let settings = names(include_str!("../../src/island-look.tsx"), "const LYRICS = [", "];");
        assert_eq!(island, settings);
        assert_eq!(island.len(), LAST_LYRIC as usize + 1);
    }
}
