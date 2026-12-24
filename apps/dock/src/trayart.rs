//! Docklume's own line drawings for the tray and the Quick Settings panel:
//! the Wi-Fi fan, the wired network, no network, the speaker at each level,
//! the hidden-icons chevron and the Quick Settings switches. Each is drawn
//! with Direct2D paths on a 24 × 24 grid, in one ink, with round caps, so it
//! stays crisp at any size and follows the dock's theme.

use windows::Win32::Graphics::Direct2D::{
    Common::{
        D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
        D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
    },
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID,
    D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Factory, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows_numerics::Vector2;

/// A picture to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    /// The "^" of the hidden icons.
    Chevron,
    /// Wi-Fi with `bars` (1 to 4) of signal: the dot and up to three arcs.
    Wifi { bars: u8 },
    /// No connection: the fan dimmed and struck through.
    Offline,
    /// A wired connection, drawn like a full Wi-Fi signal.
    Ethernet,
    /// The speaker with `level` (0 to 3) waves, or crossed out when muted.
    Speaker { level: u8, muted: bool },
    /// A battery filled to `percent`, with a bolt while `charging`.
    Battery { percent: u8, charging: bool },
    /// Two switches, one on and one off.
    Quick,
    /// A bell; `dot` adds the red dot of unseen notifications.
    Bell { dot: bool },
}

/// How dim the parts that are not lit are (unreceived bars, quiet waves).
const DIM: f32 = 0.3;
/// Stroke width on the 24-unit grid.
const STROKE: f32 = 2.0;

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

struct Pen<'a> {
    target: &'a ID2D1RenderTarget,
    factory: ID2D1Factory,
    brush: ID2D1SolidColorBrush,
    style: Option<ID2D1StrokeStyle>,
    color: D2D1_COLOR_F,
    /// Grid unit to pixels, and the grid's origin.
    unit: f32,
    x: f32,
    y: f32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Vector2 {
        v(self.x + x * self.unit, self.y + y * self.unit)
    }

    fn ink(&self, opacity: f32) {
        let mut color = self.color;
        color.a *= opacity;
        // SAFETY: Plain setter on a live brush.
        unsafe { self.brush.SetColor(&color) };
    }

    fn path(&self, build: impl FnOnce(&Self, &windows::Win32::Graphics::Direct2D::ID2D1GeometrySink)) -> Option<ID2D1PathGeometry> {
        // SAFETY: The geometry is built and closed here.
        unsafe {
            let geometry = self.factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            build(self, &sink);
            sink.Close().ok()?;
            Some(geometry)
        }
    }

    fn stroke(&self, geometry: Option<ID2D1PathGeometry>, opacity: f32) {
        if let Some(geometry) = geometry {
            self.ink(opacity);
            // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
            unsafe {
                self.target
                    .DrawGeometry(&geometry, &self.brush, STROKE * self.unit, self.style.as_ref());
            }
        }
    }

    fn polyline(&self, points: &[(f32, f32)], closed: bool, opacity: f32) {
        let geometry = self.path(|pen, sink| {
            // SAFETY: Figures on an open sink.
            unsafe {
                sink.BeginFigure(pen.p(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
                for &(x, y) in &points[1..] {
                    sink.AddLine(pen.p(x, y));
                }
                sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            }
        });
        self.stroke(geometry, opacity);
    }

    /// An arc around (`cx`, `cy`) of `radius`, between two angles in degrees
    /// measured clockwise from straight up.
    fn arc(&self, cx: f32, cy: f32, radius: f32, from: f32, to: f32, opacity: f32) {
        let at = |angle: f32| {
            let r = angle.to_radians();
            (cx + radius * r.sin(), cy - radius * r.cos())
        };
        let (a, b) = (at(from), at(to));
        let geometry = self.path(|pen, sink| {
            // SAFETY: Figures on an open sink.
            unsafe {
                sink.BeginFigure(pen.p(a.0, a.1), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pen.p(b.0, b.1),
                    size: D2D_SIZE_F {
                        width: radius * pen.unit,
                        height: radius * pen.unit,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
        });
        self.stroke(geometry, opacity);
    }

    fn dot(&self, x: f32, y: f32, radius: f32, opacity: f32) {
        self.ink(opacity);
        // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
        unsafe {
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: self.p(x, y),
                    radiusX: radius * self.unit,
                    radiusY: radius * self.unit,
                },
                &self.brush,
            );
        }
    }

    /// A filled rounded box in its own colour.
    fn fill_box(&self, l: f32, t: f32, r: f32, b: f32, radius: f32, color: D2D1_COLOR_F) {
        let a = self.p(l, t);
        let z = self.p(r, b);
        let rect = D2D1_ROUNDED_RECT {
            rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                left: a.X,
                top: a.Y,
                right: z.X,
                bottom: z.Y,
            },
            radiusX: radius * self.unit,
            radiusY: radius * self.unit,
        };
        // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillRoundedRectangle(&rect, &self.brush);
            self.brush.SetColor(&self.color);
        }
    }

    fn round_box(&self, l: f32, t: f32, r: f32, b: f32, radius: f32, filled: bool, opacity: f32) {
        self.ink(opacity);
        let a = self.p(l, t);
        let z = self.p(r, b);
        let rect = D2D1_ROUNDED_RECT {
            rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                left: a.X,
                top: a.Y,
                right: z.X,
                bottom: z.Y,
            },
            radiusX: radius * self.unit,
            radiusY: radius * self.unit,
        };
        // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
        unsafe {
            if filled {
                self.target.FillRoundedRectangle(&rect, &self.brush);
            } else {
                self.target.DrawRoundedRectangle(&rect, &self.brush, STROKE * self.unit * 0.85, self.style.as_ref());
            }
        }
    }
}

/// Draws `art` in the square `size` pixels wide whose top left is (`x`, `y`).
pub fn paint(target: &ID2D1RenderTarget, art: Art, x: f32, y: f32, size: f32, color: D2D1_COLOR_F) {
    // SAFETY: Read-only queries and resource creation on a live target.
    let Some((factory, brush)) = (unsafe {
        let factory = target.GetFactory().ok();
        let brush = target.CreateSolidColorBrush(&color, None).ok();
        factory.zip(brush)
    }) else {
        return;
    };
    // SAFETY: Creates a stroke style from a filled-in description.
    let style = unsafe {
        factory
            .CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )
            .ok()
    };
    let pen = Pen {
        target,
        factory,
        brush,
        style,
        color,
        unit: size / 24.0,
        x,
        y,
    };
    match art {
        Art::Chevron => pen.polyline(&[(6.5, 15.0), (12.0, 9.5), (17.5, 15.0)], false, 1.0),
        Art::Wifi { bars } => fan(&pen, bars.clamp(1, 4), 1.0),
        Art::Offline => {
            fan(&pen, 0, DIM);
            pen.polyline(&[(4.5, 4.5), (19.5, 19.5)], false, 1.0);
        }
        Art::Ethernet => fan(&pen, 4, 1.0),
        Art::Speaker { level, muted } => {
            let body = pen.path(|pen, sink| {
                // SAFETY: Figures on an open sink.
                unsafe {
                    sink.BeginFigure(pen.p(2.5, 9.0), D2D1_FIGURE_BEGIN_FILLED);
                    for (x, y) in [(6.5, 9.0), (11.5, 4.5), (11.5, 19.5), (6.5, 15.0), (2.5, 15.0)] {
                        sink.AddLine(pen.p(x, y));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
            });
            if let Some(body) = body {
                pen.ink(1.0);
                // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
                unsafe {
                    pen.target.FillGeometry(&body, &pen.brush, None);
                    pen.target.DrawGeometry(&body, &pen.brush, 1.2 * pen.unit, pen.style.as_ref());
                }
            }
            if muted {
                pen.polyline(&[(15.0, 9.5), (20.5, 14.5)], false, 1.0);
                pen.polyline(&[(20.5, 9.5), (15.0, 14.5)], false, 1.0);
            } else {
                for (index, radius) in [3.6_f32, 6.9, 10.2].into_iter().enumerate() {
                    let lit = (index as u8) < level;
                    pen.arc(11.0, 12.0, radius, 48.0, 132.0, if lit { 1.0 } else { DIM * 0.8 });
                }
            }
        }
        Art::Bell { dot } => {
            let body = pen.path(|pen, sink| {
                // SAFETY: Figures on an open sink.
                unsafe {
                    sink.BeginFigure(pen.p(4.5, 17.0), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pen.p(6.25, 15.0));
                    sink.AddLine(pen.p(6.25, 10.75));
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pen.p(6.25, 7.2),
                        point2: pen.p(8.8, 4.75),
                        point3: pen.p(12.0, 4.75),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pen.p(15.2, 4.75),
                        point2: pen.p(17.75, 7.2),
                        point3: pen.p(17.75, 10.75),
                    });
                    sink.AddLine(pen.p(17.75, 15.0));
                    sink.AddLine(pen.p(19.5, 17.0));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
            });
            pen.stroke(body, 1.0);
            // The clapper under the rim.
            pen.arc(12.0, 17.6, 2.6, 110.0, 250.0, 1.0);
            if dot {
                // The badge: the theme's ink would hide it, so it is always red.
                let ink = pen.color;
                let red = D2D1_COLOR_F { r: 1.0, g: 0.27, b: 0.23, a: 1.0 };
                // SAFETY: Plain setter on a live brush.
                unsafe { pen.brush.SetColor(&red) };
                // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
                unsafe {
                    pen.target.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pen.p(18.5, 5.5),
                            radiusX: 3.6 * pen.unit,
                            radiusY: 3.6 * pen.unit,
                        },
                        &pen.brush,
                    );
                }
                // SAFETY: Plain setter on a live brush.
                unsafe { pen.brush.SetColor(&ink) };
            }
        }
        Art::Battery { percent, charging } => {
            // The case and its positive terminal.
            pen.round_box(1.5, 6.5, 19.5, 17.5, 3.0, false, 1.0);
            pen.polyline(&[(22.3, 10.2), (22.3, 13.8)], false, 1.0);
            let ink = pen.color;
            let fill = match (charging, percent) {
                (true, _) => D2D1_COLOR_F { r: 0.20, g: 0.78, b: 0.35, a: 1.0 },
                (false, 0..=20) => D2D1_COLOR_F { r: 1.0, g: 0.27, b: 0.23, a: 1.0 },
                _ => ink,
            };
            let width = 13.4 * f32::from(percent.min(100)) / 100.0;
            if width > 0.0 {
                pen.fill_box(3.8, 8.8, 3.8 + width.max(1.2), 15.2, 1.2, fill);
            }
            if charging {
                // A bolt over the middle, in the ink, so it reads on the green.
                let bolt = pen.path(|pen, sink| {
                    // SAFETY: Figures on an open sink.
                    unsafe {
                        sink.BeginFigure(pen.p(12.2, 3.5), D2D1_FIGURE_BEGIN_FILLED);
                        for (x, y) in [(7.2, 13.0), (10.4, 13.0), (8.8, 20.5), (14.0, 10.8), (10.8, 10.8)] {
                            sink.AddLine(pen.p(x, y));
                        }
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    }
                });
                if let Some(bolt) = bolt {
                    pen.ink(1.0);
                    // SAFETY: Drawing inside the caller's BeginDraw/EndDraw.
                    unsafe { pen.target.FillGeometry(&bolt, &pen.brush, None) };
                }
            }
        }
        Art::Quick => {
            pen.round_box(3.0, 4.0, 21.0, 10.5, 3.25, false, 1.0);
            pen.dot(17.75, 7.25, 1.9, 1.0);
            pen.round_box(3.0, 13.5, 21.0, 20.0, 3.25, false, 1.0);
            pen.dot(6.25, 16.75, 1.9, 1.0);
        }
    }
}

/// The Wi-Fi fan: the dot and three arcs, the first `lit` parts at full ink.
fn fan(pen: &Pen<'_>, lit: u8, opacity: f32) {
    let (cx, cy) = (12.0, 19.0);
    // With nothing lit (no connection) the whole fan is drawn at `opacity`.
    pen.dot(cx, cy, 1.7, opacity);
    for (index, radius) in [5.0_f32, 9.5, 14.0].into_iter().enumerate() {
        let on = lit as usize > index + 1;
        let alpha = if lit == 0 || on { opacity } else { DIM };
        pen.arc(cx, cy, radius, -45.0, 45.0, alpha);
    }
}
