//! Context menu implemented with the native Windows menu API. It supports
//! screen readers and keyboard navigation, and exists only while open.

use std::sync::OnceLock;

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
            HBITMAP,
        },
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::HiDpi::GetDpiForSystem,
        UI::WindowsAndMessaging::{
            MENUITEMINFOW, MIIM_BITMAP, SetMenuItemInfoW,
            AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, MF_CHECKED, MF_GRAYED,
            MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_BOTTOMALIGN,
            TPM_CENTERALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
            WM_NULL,
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, w},
};

pub enum MenuItem {
    Action {
        command: u32,
        label: String,
        checked: bool,
        enabled: bool,
    },
    Separator,
}

impl MenuItem {
    pub fn action(command: u32, label: impl Into<String>) -> Self {
        Self::Action {
            command,
            label: label.into(),
            checked: false,
            enabled: true,
        }
    }
}

/// A menu picture: premultiplied BGRA squares of 16, 20, 24 and 32 pixels,
/// one after another (the same layered icons the settings window uses).
pub type Icon = &'static [u8];

macro_rules! icons {
    ($($name:ident = $file:literal),* $(,)?) => {
        $(pub const $name: Icon = include_bytes!(concat!("menu_icons/", $file, ".bgra"));)*
    };
}
pub mod icon {
    use super::Icon;
    icons! {
        OPEN = "open", PIN = "pin", SHIELD = "shield", FOLDER = "folder", CLOSE = "close",
        TASK = "task", MOVE = "move", WINDOWS = "windows", HISTORY = "history", HIDE = "hide",
        SCREEN = "screen", PLUS = "plus", SETTINGS = "system", INFO = "info",
        MESSAGE = "message", POWER = "power",
    }
}

const ICON_SIZES: [usize; 4] = [16, 20, 24, 32];

/// The pixels of the size nearest to `wanted`.
fn icon_pixels(icon: &[u8], wanted: usize) -> Option<(usize, &[u8])> {
    let mut start = 0;
    for size in ICON_SIZES {
        let end = start + size * size * 4;
        if wanted <= size || size == ICON_SIZES[ICON_SIZES.len() - 1] {
            return icon.get(start..end).map(|pixels| (size, pixels));
        }
        start = end;
    }
    None
}

/// A bitmap Windows can draw in a themed menu. The caller deletes it.
fn bitmap(icon: Icon, wanted: usize) -> Option<HBITMAP> {
    let (size, pixels) = icon_pixels(icon, wanted)?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: A top-down 32-bit section of `size` squared has exactly
    // `pixels.len()` writable bytes.
    unsafe {
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        Some(bitmap)
    }
}

/// Shows the menu with its bottom edge centered at `anchor` and returns the
/// selected command (`None` if dismissed).
///
/// Runs a modal loop that continues dispatching messages to dock windows.
/// The caller must not hold the app state while this function runs.
pub fn show(
    owner: HWND,
    items: &[MenuItem],
    anchor: POINT,
    dark: bool,
    icon_of: fn(u32) -> Option<Icon>,
) -> Option<u32> {
    apply_theme(dark);
    // SAFETY: The menu is destroyed before returning, and strings live through each call.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        // 16 px at 100% scaling.
        let wanted = (16 * GetDpiForSystem() as usize) / 96;
        let mut bitmaps = Vec::new();
        for (position, item) in items.iter().enumerate() {
            let _ = match item {
                MenuItem::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
                MenuItem::Action {
                    command,
                    label,
                    checked,
                    enabled,
                } => {
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    AppendMenuW(
                        menu,
                        flags,
                        *command as usize,
                        &HSTRING::from(label.as_str()),
                    )
                }
            };
            // A ticked item keeps the tick in that column.
            if let MenuItem::Action {
                command,
                checked: false,
                ..
            } = item
                && let Some(picture) = icon_of(*command).and_then(|icon| bitmap(icon, wanted))
            {
                let info = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_BITMAP,
                    hbmpItem: picture,
                    ..Default::default()
                };
                let _ = SetMenuItemInfoW(menu, position as u32, true, &info);
                bitmaps.push(picture);
            }
        }

        // Without making the window foreground, TrackPopupMenu does not dismiss
        // the menu when the user clicks outside it.
        let previous = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_CENTERALIGN).0,
            anchor.x,
            anchor.y,
            owner,
            None,
        );
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        for picture in bitmaps {
            let _ = DeleteObject(picture.into());
        }

        let chosen = u32::try_from(chosen.0).ok().filter(|&command| command != 0);
        if chosen.is_none() {
            // Dismissing without a selection restores the previous focus, as in macOS.
            let _ = SetForegroundWindow(previous);
        }
        chosen
    }
}

/// Windows has no public API for dark Win32 menus, so this uses `uxtheme.dll`
/// functions by ordinal, as Windows Terminal and Notepad++ do. If unavailable
/// on another Windows version, the menu remains light.
fn apply_theme(dark: bool) {
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;

    static FUNCTIONS: OnceLock<Option<(SetPreferredAppMode, FlushMenuThemes)>> = OnceLock::new();
    let functions = FUNCTIONS.get_or_init(|| {
        // SAFETY: Functions exported at these ordinals have these signatures
        // since Windows 10 1903, and the library is never unloaded.
        unsafe {
            let module = LoadLibraryW(w!("uxtheme.dll")).ok()?;
            let set = GetProcAddress(module, PCSTR(135 as *const u8))?;
            let flush = GetProcAddress(module, PCSTR(136 as *const u8))?;
            Some((
                std::mem::transmute::<unsafe extern "system" fn() -> isize, SetPreferredAppMode>(
                    set,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FlushMenuThemes>(flush),
            ))
        }
    });
    if let Some((set, flush)) = functions {
        // SAFETY: The function is resolved from the loaded module using its documented ordinal.
        unsafe {
            set(if dark { FORCE_DARK } else { FORCE_LIGHT });
            flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_all_sizes_and_picks_the_nearest() {
        let total: usize = ICON_SIZES.iter().map(|s| s * s * 4).sum();
        for icon in [icon::OPEN, icon::PIN, icon::POWER, icon::SETTINGS] {
            assert_eq!(icon.len(), total);
            assert_eq!(icon_pixels(icon, 16).map(|p| p.0), Some(16));
            assert_eq!(icon_pixels(icon, 28).map(|p| p.0), Some(32));
            assert_eq!(icon_pixels(icon, 64).map(|p| p.0), Some(32));
            assert!(bitmap(icon, 20).is_some());
        }
    }
}
