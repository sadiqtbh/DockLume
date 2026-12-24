//! Registering the dock as an *AppBar* reserves a bottom strip of the screen
//! so maximized windows end above the dock, and notifies the dock when an app
//! enters or exits full-screen mode.

use std::mem::size_of;

use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::Shell::{
        ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
        APPBARDATA, SHAppBarMessage,
    },
};

pub const ABN_FULLSCREENAPP: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

pub struct AppBar {
    hwnd: HWND,
    /// The strip last asked for, and whether the system granted it exactly.
    wanted: Option<RECT>,
    granted: bool,
    /// Times the request was put off because another bar still held the edge.
    deferrals: u32,
    /// `ABM_SETPOS` calls for this strip; each one makes Windows broadcast a
    /// work-area change, so they are capped to rule out a feedback loop.
    positions: u32,
}

/// What [`AppBar::reserve`] achieved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reservation {
    /// The strip is reserved flush against the screen edge.
    Granted,
    /// Another bar (the Windows taskbar, before its auto-hide takes effect)
    /// still holds the edge; call `reserve` again shortly.
    Retry,
    /// Gave up waiting and reserved the strip next to the other bar.
    /// `reserve` keeps checking, without changing anything, until the edge
    /// frees up.
    Stacked,
}

/// About 5 s of retries at the dock's 500 ms timer before stacking.
const MAX_DEFERRALS: u32 = 10;
const MAX_POSITIONS: u32 = 16;

impl AppBar {
    /// Registers `hwnd` as an AppBar. Notifications are sent to that window
    /// using `callback`, with the notification code in `wParam`.
    #[must_use]
    pub fn register(hwnd: HWND, callback: u32) -> Option<Self> {
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: callback,
            ..Default::default()
        };
        // SAFETY: `data` is a valid APPBARDATA with its size initialized.
        let registered = unsafe { SHAppBarMessage(ABM_NEW, &mut data) } != 0;
        registered.then_some(Self {
            hwnd,
            wanted: None,
            granted: false,
            deferrals: 0,
            positions: 0,
        })
    }

    /// Reserves a strip `thickness` pixels deep along `edge` of monitor
    /// `screen`. Calls the system to change the reservation only when the
    /// strip changes, because each reservation triggers a settings-change
    /// notification; repeating it would create a loop.
    ///
    /// 0.2.2 and earlier reserved whatever `ABM_QUERYPOS` returned right
    /// away. While the Windows taskbar still held the bottom edge (its
    /// auto-hide applies asynchronously after the dock starts), that put the
    /// dock's strip *on top of* the taskbar's, so maximized windows stopped a
    /// whole taskbar height above the dock, and nothing retried once the
    /// taskbar was gone. Now a pushed-in answer is put off and retried.
    pub fn reserve(&mut self, edge: Edge, screen: RECT, thickness: i32) -> Reservation {
        let wanted = strip(edge, screen, thickness);
        if self.wanted != Some(wanted) {
            self.wanted = Some(wanted);
            self.granted = false;
            self.deferrals = 0;
            self.positions = 0;
        }
        if self.granted {
            return Reservation::Granted;
        }
        if self.positions >= MAX_POSITIONS {
            return Reservation::Stacked;
        }

        let mut data = self.data(edge, wanted);
        // SAFETY: `data` has its size initialized and remains valid for the synchronous call.
        unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut data) };
        let pushed = data.rc != wanted;
        if pushed {
            if self.deferrals < MAX_DEFERRALS {
                self.deferrals += 1;
                return Reservation::Retry;
            }
            if self.deferrals > MAX_DEFERRALS {
                // Already stacked; the edge is still taken, so change nothing.
                return Reservation::Stacked;
            }
            self.deferrals += 1;
            // Keep the strip's thickness next to the other bar so maximized
            // windows still end above the dock.
            match edge {
                Edge::Top => data.rc.bottom = data.rc.top + thickness,
                Edge::Bottom => data.rc.top = data.rc.bottom - thickness,
                Edge::Left => data.rc.right = data.rc.left + thickness,
                Edge::Right => data.rc.left = data.rc.right - thickness,
            }
        }
        self.positions += 1;
        // SAFETY: Same as above.
        unsafe { SHAppBarMessage(ABM_SETPOS, &mut data) };
        self.granted = data.rc == wanted;
        if self.granted {
            Reservation::Granted
        } else {
            // Either stacked on purpose or adjusted by the system; checked
            // again only when the work area changes.
            self.deferrals = MAX_DEFERRALS + 1;
            Reservation::Stacked
        }
    }

    /// Whether the strip is reserved flush against the edge.
    #[must_use]
    pub fn granted(&self) -> bool {
        self.granted
    }

    fn data(&self, edge: Edge, rc: RECT) -> APPBARDATA {
        APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: match edge {
                Edge::Top => ABE_TOP,
                Edge::Bottom => ABE_BOTTOM,
                Edge::Left => ABE_LEFT,
                Edge::Right => ABE_RIGHT,
            },
            rc,
            ..Default::default()
        }
    }
}

/// The strip `thickness` pixels deep along `edge` of `screen`.
#[must_use]
pub fn strip(edge: Edge, screen: RECT, thickness: i32) -> RECT {
    match edge {
        Edge::Left => RECT {
            right: screen.left + thickness,
            ..screen
        },
        Edge::Right => RECT {
            left: screen.right - thickness,
            ..screen
        },
        Edge::Top => RECT {
            bottom: screen.top + thickness,
            ..screen
        },
        Edge::Bottom => RECT {
            top: screen.bottom - thickness,
            ..screen
        },
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            ..Default::default()
        };
        // SAFETY: `data` has its size initialized and remains valid for the synchronous call.
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data) };
    }
}
