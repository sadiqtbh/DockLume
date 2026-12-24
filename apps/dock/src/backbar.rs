//! The bar behind the dock: a plain strip of the dock's colour along the whole
//! edge, as deep as the screen space the dock reserves. Without it the
//! reserved strip shows the wallpaper on both sides of the dock, so maximized
//! windows seem to stop short of the screen edge.
//!
//! One layered, click-through window just below the dock's own window. It is
//! repainted only when its size or colour changes.

use std::{cell::Cell, ffi::c_void, ptr};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
            ReleaseDC, SelectObject,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SWP_HIDEWINDOW,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow,
            WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::w,
};

/// Colour of the bar, straight (not premultiplied) RGBA.
pub type Rgba = (u8, u8, u8, u8);

unsafe extern "system" fn wndproc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Forwards the message unchanged.
    unsafe { DefWindowProcW(window, message, w, l) }
}

pub struct BackBar {
    window: HWND,
    painted: Cell<Option<(i32, i32, Rgba)>>,
    shown: Cell<bool>,
}

impl BackBar {
    pub fn new() -> Option<Self> {
        // SAFETY: Registers a class and creates a window for the dock's UI thread.
        let window = unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = w!("DocklumeBackBar");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                class,
                w!("Docklume"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .ok()?
        };
        Some(Self {
            window,
            painted: Cell::new(None),
            shown: Cell::new(false),
        })
    }

    /// Puts the bar over `area` (physical pixels) just below `dock`, or hides it.
    pub fn sync(&self, area: RECT, color: Rgba, visible: bool, dock: HWND) {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        if !visible || width <= 0 || height <= 0 {
            if self.shown.replace(false) {
                // SAFETY: `self.window` is our live window.
                unsafe {
                    let _ = SetWindowPos(
                        self.window,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_HIDEWINDOW | SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
                    );
                }
            }
            return;
        }
        // Never see-through: a translucent tint over a light wallpaper would
        // leave the band looking like bare wallpaper.
        let color = (color.0, color.1, color.2, color.3.max(236));
        let key = (width, height, color);
        if self.painted.get() != Some(key) {
            self.paint(area, width, height, color);
            self.painted.set(Some(key));
        }
        // SAFETY: Both windows are ours and live; the bar goes right under the dock.
        unsafe {
            let _ = SetWindowPos(
                self.window,
                Some(dock),
                area.left,
                area.top,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.shown.set(true);
    }

    fn paint(&self, area: RECT, width: i32, height: i32, color: Rgba) {
        // SAFETY: Plain GDI on a memory bitmap this function owns, handed to
        // `UpdateLayeredWindow` for our live window.
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels: *mut c_void = ptr::null_mut();
            if let Ok(bitmap) =
                CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut pixels, None, 0)
                && !pixels.is_null()
            {
                let old = SelectObject(memory, bitmap.into());
                let premultiply = |channel: u8, alpha: u8| ((channel as u32 * alpha as u32 + 127) / 255) as u32;
                let (r, g, b, a) = color;
                let fill = (a as u32) << 24
                    | premultiply(r, a) << 16
                    | premultiply(g, a) << 8
                    | premultiply(b, a);
                let buffer = std::slice::from_raw_parts_mut(pixels as *mut u32, (width * height) as usize);
                buffer.fill(fill);
                let _ = area;
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    self.window,
                    Some(screen),
                    None,
                    Some(&SIZE { cx: width, cy: height }),
                    Some(memory),
                    Some(&POINT { x: 0, y: 0 }),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(memory, old);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
        }
    }
}

impl Drop for BackBar {
    fn drop(&mut self) {
        // SAFETY: Destroys the window this value created.
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}
