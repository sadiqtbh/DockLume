//! Copying a rectangle of the composed desktop.

use std::{ffi::c_void, mem::size_of};

use windows::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY,
        SelectObject,
    },
};

use crate::icons::IconImage;

/// Captures `rect` (screen coordinates) as opaque BGRA pixels, top row first.
#[must_use]
pub fn capture(rect: RECT) -> Option<IconImage> {
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    if width <= 0 || height <= 0 {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative height: top-down rows.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Every GDI object created here is released before returning, and
    // `bits` points to `width * height * 4` bytes owned by the DIB section
    // while it is alive.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let image = match bitmap {
            Ok(bitmap) if !bits.is_null() => {
                let previous = SelectObject(memory, bitmap.into());
                let copied = BitBlt(
                    memory,
                    0,
                    0,
                    width,
                    height,
                    Some(screen),
                    rect.left,
                    rect.top,
                    SRCCOPY | CAPTUREBLT,
                );
                let image = copied.is_ok().then(|| {
                    let len = (width * height * 4) as usize;
                    let mut bgra = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
                    // GDI leaves the alpha byte undefined.
                    bgra.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|pixel| pixel[3] = 255);
                    IconImage {
                        width: width as u32,
                        height: height as u32,
                        bgra,
                    }
                });
                SelectObject(memory, previous);
                let _ = DeleteObject(bitmap.into());
                image
            }
            _ => None,
        };
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        image
    }
}

/// Asks a window to draw itself, as DWM composes it, into BGRA pixels of
/// `width` × `height` (its window rectangle), top row first. Works while the
/// window is outside every screen. `None` if it fails or draws nothing.
#[must_use]
pub fn capture_window(hwnd: isize, width: i32, height: i32) -> Option<IconImage> {
    use windows::Win32::{
        Foundation::HWND,
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    };
    if width <= 0 || height <= 0 || width > 16384 || height > 16384 {
        return None;
    }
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
    // SAFETY: As in `capture`: every GDI object is released before
    // returning, and `bits` is read only while the DIB section is alive.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let image = match bitmap {
            Ok(bitmap) if !bits.is_null() => {
                let previous = SelectObject(memory, bitmap.into());
                // PW_RENDERFULLCONTENT: what DWM shows, also for windows
                // drawn with DirectX.
                let drawn = PrintWindow(HWND(hwnd as *mut _), memory, PRINT_WINDOW_FLAGS(2)).as_bool();
                let image = drawn.then(|| {
                    let len = (width * height * 4) as usize;
                    let mut bgra = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
                    bgra.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|pixel| pixel[3] = 255);
                    IconImage {
                        width: width as u32,
                        height: height as u32,
                        bgra,
                    }
                });
                SelectObject(memory, previous);
                let _ = DeleteObject(bitmap.into());
                image
            }
            _ => None,
        };
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        // A window that drew nothing (all one colour) is not worth flying.
        image.filter(|image| {
            let first = image.bgra.get(..3).map(<[u8]>::to_vec).unwrap_or_default();
            image.bgra.chunks_exact(4).step_by(97).any(|pixel| pixel[..3] != first[..])
        })
    }
}
