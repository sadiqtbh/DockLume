use std::mem::size_of;

use windows::{
    Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        System::Com::CoTaskMemFree,
        System::Registry::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
            WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW},
        },
    },
    core::{BOOL, PCWSTR, w},
};

/// Returns `true` if Windows uses the light theme for the taskbar and shell.
///
/// Assumes the dark theme on read failure (the Windows 11 shell default).
#[must_use]
pub fn uses_light_theme() -> bool {
    personalize(w!("SystemUsesLightTheme")).is_some_and(|value| value != 0)
}

/// Whether Windows' Do not disturb (quiet hours) is on, read from its WNF
/// state the way the Action Center does; `false` when it cannot be read.
#[must_use]
pub fn do_not_disturb() -> bool {
    use std::ffi::c_void;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type Query = unsafe extern "system" fn(*const u64, *const c_void, *const c_void, *mut u32, *mut c_void, *mut u32) -> i32;
    const QUIET_HOURS: u64 = 0x0D83_063E_A3BF_1C75;
    // SAFETY: ntdll is always loaded; the function has this signature and
    // writes at most `size` bytes into `value`.
    unsafe {
        let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else {
            return false;
        };
        let Some(query) = GetProcAddress(ntdll, windows::core::s!("NtQueryWnfStateData")) else {
            return false;
        };
        let query: Query = std::mem::transmute(query);
        let (mut stamp, mut value, mut size) = (0u32, 0i32, 4u32);
        let status = query(&QUIET_HOURS, std::ptr::null(), std::ptr::null(), &mut stamp, (&raw mut value).cast(), &mut size);
        status == 0 && size >= 4 && value != 0
    }
}

/// Returns `true` while Windows draws see-through surfaces: "Transparency
/// effects" is on and energy saver is off (it turns them off). Otherwise the
/// system backdrop brush stops blurring and shows up black, so glass has to
/// be drawn solid.
///
/// On Windows 10 there is no backdrop brush for desktop windows at all
/// (`DWMWA_USE_HOSTBACKDROPBRUSH` arrived with Windows 11), so it is always
/// `false` there.
#[must_use]
pub fn transparency_enabled() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    if !is_windows_11() {
        return false;
    }
    const SAVER_ON: u8 = 1;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid structure the call fills in.
    let saver = unsafe { GetSystemPowerStatus(&mut status) }.is_ok()
        && status.SystemStatusFlag & SAVER_ON != 0;
    // Missing means never changed, and the default is on.
    !saver && personalize(w!("EnableTransparency")) != Some(0)
}

/// The input language of the window in front as two capital letters
/// ("ES", "EN"), or `None` with a single language installed: the Windows
/// taskbar only shows its language indicator when there is a choice.
#[must_use]
pub fn input_language() -> Option<String> {
    use windows::Win32::{
        Globalization::LCIDToLocaleName,
        UI::{
            Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    };
    // SAFETY: Read-only queries; `name` is a valid buffer for the locale name.
    unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        // Each thread has its own layout: the one that matters is in front.
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let language = (GetKeyboardLayout(thread).0 as usize & 0xFFFF) as u32;
        let mut name = [0u16; 85];
        let len = usize::try_from(LCIDToLocaleName(language, Some(&mut name), 0)).ok()?;
        let tag = String::from_utf16_lossy(name.get(..len.checked_sub(1)?)?);
        let code = tag.split('-').next()?.to_uppercase();
        (!code.is_empty()).then_some(code)
    }
}

/// `true` on Windows 11 (build 22000 or later), `false` on Windows 10.
/// Read once: the version does not change while the dock runs.
#[must_use]
pub fn is_windows_11() -> bool {
    static WINDOWS_11: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WINDOWS_11.get_or_init(|| windows_build().is_none_or(|build| build >= 22000))
}

/// The Windows build number, e.g. 26100. Windows reports "10.0" for both
/// Windows 10 and 11; only the build tells them apart.
fn windows_build() -> Option<u32> {
    let mut buffer = [0u16; 16];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: `buffer` and `size` describe a valid buffer for the string.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).parse().ok()
}

/// A DWORD from the user's personalization settings.
fn personalize(name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

/// Monitor bounds, work area, and scale in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// Full-screen bounds.
    pub screen: RECT,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    /// 1.0 = 96 DPI (100%).
    pub scale: f32,
}

/// Primary monitor. `None` only if Windows cannot describe it.
#[must_use]
pub fn primary_monitor() -> Option<Monitor> {
    // SAFETY: Read-only queries using correctly sized structures.
    unsafe {
        let handle = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(handle, &mut info).as_bool() {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        // Fall back to 96 DPI.
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        Some(Monitor {
            screen: info.rcMonitor,
            work_left: info.rcWork.left,
            work_top: info.rcWork.top,
            work_right: info.rcWork.right,
            work_bottom: info.rcWork.bottom,
            scale: dpi_x as f32 / 96.0,
        })
    }
}

/// Path to the user's Downloads folder, which may be on another drive.
#[must_use]
pub fn downloads_folder() -> Option<String> {
    // SAFETY: The returned string is copied and freed with the allocator that created it.
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        path
    }
}

#[must_use]
pub fn ui_language_is_spanish() -> bool {
    const LANG_SPANISH: u16 = 0x0A;
    // SAFETY: Read-only query.
    let language = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    language & 0x3FF == LANG_SPANISH
}

/// `false` if the user turned off "Animation effects" in Windows settings.
#[must_use]
pub fn animations_enabled() -> bool {
    let mut enabled = BOOL::from(true);
    // SAFETY: `enabled` is a valid BOOL the call writes to.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        );
    }
    enabled.as_bool()
}

/// Enables or disables the DWM transitions (minimize, maximize, close
/// animations) of one window. It works across processes.
pub fn set_window_transitions(hwnd: isize, enabled: bool) {
    let disabled = BOOL::from(!enabled);
    // SAFETY: The value outlives the call; a window that has closed makes it fail harmlessly.
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            windows::Win32::Foundation::HWND(hwnd as *mut _),
            windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const disabled).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// 0..=100.
    pub percent: u8,
    pub charging: bool,
}

/// Battery state, or `None` on a computer without a battery.
#[must_use]
pub fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid structure the call fills in.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    (status.BatteryFlag & NO_BATTERY == 0
        && status.BatteryFlag != UNKNOWN
        && status.BatteryLifePercent <= 100)
        .then_some(Battery {
            percent: status.BatteryLifePercent,
            charging: status.ACLineStatus == 1,
        })
}

/// Current date and time in the regional format of the user, e.g. "vie 13 nov  19:42".
#[must_use]
pub fn clock_text() -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    let mut date = [0u16; 64];
    let mut time = [0u16; 32];
    // SAFETY: The buffers live for the calls, which return the length written
    // including the terminator (0 on failure).
    let (date_len, time_len) = unsafe {
        (
            GetDateFormatEx(
                None,
                Default::default(),
                None,
                w!("ddd d MMM"),
                Some(&mut date),
                None,
            ),
            GetTimeFormatEx(w!("en-US"), TIME_NOSECONDS, None, None, Some(&mut time)),
        )
    };
    let text =
        |buffer: &[u16], len: i32| String::from_utf16_lossy(&buffer[..(len - 1).max(0) as usize]);
    format!("{}  {}", text(&date, date_len), text(&time, time_len))
}

/// Windows 11 taskbar height: the `TaskbarSi` value (0 small, 1 normal,
/// 2 large) in Explorer's Advanced key. Windows 11 22H2 and later read it when
/// Explorer starts, so a change shows after the taskbar is refreshed.
mod taskbar_size {
    use super::*;
    use windows::Win32::System::Registry::{HKEY, REG_DWORD, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, KEY_READ, KEY_SET_VALUE};

    const ADVANCED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    const NAME: PCWSTR = w!("TaskbarSi");
    // Windows 11 26H2 (build 26300) ignores TaskbarSi and reads TaskbarSize
    // instead (0 normal, 1 small), and applies it live on a "TraySettings"
    // WM_SETTINGCHANGE broadcast.
    pub(super) const NEW_NAME: PCWSTR = w!("TaskbarSize");

    pub fn read_named(name: PCWSTR) -> Option<u32> {
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: The key and value names are static, and the buffer is a u32 of the given size.
        let status = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, ADVANCED, name, RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut size))
        };
        status.is_ok().then_some(value)
    }

    pub fn read() -> Option<u32> {
        read_named(NAME)
    }

    fn open(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<HKEY> {
        let mut key = HKEY::default();
        // SAFETY: The key name is static and `key` receives the handle.
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, ADVANCED, None, access, &mut key) }.is_err() {
            return None;
        }
        Some(key)
    }

    pub fn write(value: Option<u32>) -> bool {
        write_named(NAME, value)
    }

    pub fn write_named(name: PCWSTR, value: Option<u32>) -> bool {
        let Some(key) = open(KEY_READ | KEY_SET_VALUE) else {
            return false;
        };
        // SAFETY: `key` is open with write access and closed below.
        let ok = unsafe {
            match value {
                Some(value) => RegSetValueExW(key, name, None, REG_DWORD, Some(&value.to_le_bytes())).is_ok(),
                None => {
                    let status = RegDeleteValueW(key, name);
                    status.is_ok() || read_named(name).is_none()
                }
            }
        };
        // SAFETY: `key` was opened above and is not used afterwards.
        unsafe {
            let _ = RegCloseKey(key);
        }
        ok
    }

    /// Build number of Windows, from the registry (not shimmed by compatibility layers).
    pub fn build() -> u32 {
        let mut text = [0u16; 32];
        let mut size = (text.len() * 2) as u32;
        // SAFETY: The names are static and the buffer has the given size.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
                w!("CurrentBuildNumber"),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status.is_err() {
            return 0;
        }
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        String::from_utf16_lossy(&text[..end]).trim().parse().unwrap_or(0)
    }
}

/// Whether this Windows has the taskbar size setting (Windows 11 22H2, build 22621).
#[must_use]
pub fn taskbar_size_supported() -> bool {
    taskbar_size::build() >= 22621
}

/// The taskbar size Windows has now: `Some(None)` when the value is not set.
#[must_use]
pub fn taskbar_size() -> Option<u32> {
    // Report in TaskbarSi terms (0 small, 1 normal) on Windows that reads TaskbarSize.
    if taskbar_size_uses_new_value() {
        if let Some(size) = taskbar_size::read_named(taskbar_size::NEW_NAME) {
            return Some(if size == 1 { 0 } else { 1 });
        }
    }
    taskbar_size::read()
}

/// Sets the taskbar size, or removes the value when `None`. Returns success.
pub fn set_taskbar_size(value: Option<u32>) -> bool {
    taskbar_size::write(value)
}

/// Whether this Windows reads the newer `TaskbarSize` value (26H2 and later,
/// or any build where the value already exists).
#[must_use]
pub fn taskbar_size_uses_new_value() -> bool {
    taskbar_size::build() >= 26000 || taskbar_size::read_named(taskbar_size::NEW_NAME).is_some()
}

/// The newer `TaskbarSize` value, if set.
#[must_use]
pub fn taskbar_size_new() -> Option<u32> {
    taskbar_size::read_named(taskbar_size::NEW_NAME)
}

/// Sets the newer `TaskbarSize` value, or removes it when `None`.
pub fn set_taskbar_size_new(value: Option<u32>) -> bool {
    taskbar_size::write_named(taskbar_size::NEW_NAME, value)
}

/// Tells the taskbar to re-read its settings, so a size change shows at once.
pub fn broadcast_tray_settings() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
    let text: Vec<u16> = "TraySettings\0".encode_utf16().collect();
    // SAFETY: The broadcast copies the string during the call, which ends within 1 s.
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(text.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
}
