//! Dock visual tree: shadow, glass, specular border, dividers, icons, indicators,
//! and labels. It is built once per configuration; only its elements move per frame.

use anyhow::Result;
use docklume_core::{
    layout::{ItemKind, Layout, Rect},
    magnify::Magnified,
};
use windows::{
    UI::{
        Color,
        Composition::{
            AnimationIterationBehavior, CompositionBrush, CompositionColorSpace,
            CompositionRoundedRectangleGeometry, CompositionSurfaceBrush, ContainerVisual,
            ScalarKeyFrameAnimation, ShapeVisual, SpriteVisual, Visual,
        },
    },
    Foundation::TimeSpan,
    core::{HSTRING, Interface},
};
use windows_numerics::{Vector2, Vector3};

use crate::gfx::{Gfx, LabelBrush};

#[derive(Clone, Copy)]
pub struct Theme {
    pub light: bool,
    /// Whether the dock's own surface is light, so line art drawn straight
    /// on it (the tray icons) needs dark ink. Follows `light` unless a
    /// colour of its own (a palette background or a tint) sets the surface.
    pub surface_light: bool,
    roundness: f32,
    /// Blur what is behind the dock; without it the tint is drawn opaque.
    glass: bool,
    tint: Color,
    separator: Color,
    shadow: Color,
    indicator: Color,
    sheen: bool,
    /// Blur behind the dock; only applies while `glass` is on.
    blur: bool,
    border: docklume_config::BorderStyle,
    border_color: Color,
    /// Border thickness in logical pixels.
    border_width: f32,
    indicator_style: docklume_config::IndicatorStyle,
    /// A thin ring of the opposite shade around the indicator, so it shows on
    /// a see-through dock over any wallpaper and on any custom colour.
    indicator_halo: Option<Color>,
}

/// Relative luminance, 0 (black) to 1 (white), of an sRGB colour.
#[allow(dead_code)]
fn luminance(c: Color) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(c.R) + 0.7152 * channel(c.G) + 0.0722 * channel(c.B)
}

/// WCAG contrast ratio of two colours, 1 to 21.
#[allow(dead_code)]
fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

impl Theme {
    /// The dock's fill as straight RGBA, for the bar behind it.
    pub fn bar_rgba(&self) -> (u8, u8, u8, u8) {
        (self.tint.R, self.tint.G, self.tint.B, self.tint.A)
    }

    /// `glass` is false while Windows has transparency off (or energy saver
    /// on): the dock is then solid gray, as macOS draws it with "Reduce
    /// transparency".
    pub fn configured(
        light: bool,
        glass: bool,
        a: docklume_config::Appearance,
        style: &docklume_config::DockStyle,
    ) -> Self {
        use docklume_config::Palette;
        let light = match a.palette {
            Palette::System => light,
            Palette::Light | Palette::Porcelain => true,
            _ => false,
        };
        let mut theme = Self::for_system(light, glass && a.transparency);
        if a.palette == Palette::Midnight {
            theme.tint = rgba(18, 27, 48, 255);
        }
        if let Some((r,g,b))=a.palette.background() {theme.tint=rgba(r,g,b,255);}
        if let Some((r, g, b, _)) = style.tint_color.as_deref().and_then(docklume_config::parse_color) {
            theme.tint = rgba(r, g, b, 255);
        }
        let custom_surface = a.palette.background().is_some()
            || a.palette == Palette::Midnight
            || style.tint_color.as_deref().and_then(docklume_config::parse_color).is_some();
        if custom_surface {
            let luma = 0.2126 * f32::from(theme.tint.R)
                + 0.7152 * f32::from(theme.tint.G)
                + 0.0722 * f32::from(theme.tint.B);
            theme.surface_light = luma > 150.0;
            theme.separator = if theme.surface_light {
                rgba(0, 0, 0, 56)
            } else {
                rgba(255, 255, 255, 64)
            };
        }
        theme.tint.A = if theme.glass {
            (a.opacity * 255 / 100) as u8
        } else {
            255
        };
        theme.roundness = a.roundness as f32 / 100.0;
        if !a.shadow {
            theme.shadow.A = 0;
        }
        theme.sheen = style.sheen;
        theme.blur = style.blur;
        theme.border = style.border;
        if let Some((r, g, b, alpha)) = docklume_config::parse_color(&style.border_color) {
            theme.border_color = rgba(r, g, b, alpha);
        }
        theme.border_width = style.border_width as f32;
        theme.indicator_style = style.indicator;
        theme.settle_indicator(style.indicator_color.as_deref().and_then(docklume_config::parse_color));
        let opacity = style.indicator_opacity.clamp(10, 100) as f32 / 100.0;
        theme.indicator.A = (255.0 * opacity).round() as u8;
        theme
    }

    /// Picks the open-app indicator's colour: one solid colour, no halo,
    /// outline or second tone. A colour from the theme or the editor is used
    /// as it is (made opaque); otherwise dark grey on a light dock and near
    /// white on a dark one.
    fn settle_indicator(&mut self, custom: Option<(u8, u8, u8, u8)>) {
        let auto = if self.surface_light { rgba(44, 44, 48, 255) } else { rgba(236, 236, 240, 255) };
        self.indicator = match custom {
            Some((r, g, b, _)) => rgba(r, g, b, 255),
            None => auto,
        };
        self.indicator_halo = None;
    }
    pub fn for_system(light: bool, glass: bool) -> Self {
        if light {
            Self {
                light,
                surface_light: light,
                roundness: 0.36,
                glass,
                tint: if glass {
                    rgba(255, 255, 255, 46)
                } else {
                    rgba(226, 226, 228, 255)
                },
                separator: rgba(0, 0, 0, 56),
                shadow: rgba(0, 0, 0, 56),
                indicator: rgba(44, 44, 48, 255),
                sheen: true,
                blur: true,
                border: docklume_config::BorderStyle::Glass,
                border_color: rgba(255, 255, 255, 64),
                border_width: 1.0,
                indicator_style: docklume_config::IndicatorStyle::Dot,
                indicator_halo: None,
            }
        } else {
            Self {
                light,
                surface_light: light,
                roundness: 0.36,
                glass,
                tint: if glass {
                    rgba(28, 28, 30, 82)
                } else {
                    rgba(44, 44, 46, 255)
                },
                separator: rgba(255, 255, 255, 64),
                shadow: rgba(0, 0, 0, 96),
                indicator: rgba(236, 236, 240, 255),
                sheen: true,
                blur: true,
                border: docklume_config::BorderStyle::Glass,
                border_color: rgba(255, 255, 255, 64),
                border_width: 1.0,
                indicator_style: docklume_config::IndicatorStyle::Dot,
                indicator_halo: None,
            }
        }
    }
}

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

#[derive(Clone, Copy, Default)]
pub struct SlotContent<'a> {
    pub icon: Option<&'a CompositionSurfaceBrush>,
    pub label: Option<&'a LabelBrush>,
    pub running: bool,
    /// App icon shown in the corner of a minimized-window thumbnail.
    pub badge: Option<&'a CompositionSurfaceBrush>,
    /// Unseen notifications: a soft glow breathes behind the icon.
    pub flash: bool,
}

pub struct SceneInput<'a> {
    pub position: docklume_config::DockPosition,
    pub layout: &'a Layout,
    pub contents: &'a [SlotContent<'a>],
    pub theme: Theme,
    pub scale: f32,
    pub origin: (f32, f32),
    /// Shown above an icon dragged out of the dock.
    pub remove_label: Option<&'a LabelBrush>,
    /// Reduced motion: the notification glow fades once instead of pulsing.
    pub steady_glow: bool,
}

/// The whole notification glow (two soft pulses), in seconds: short on purpose.
const GLOW_SPAN: f32 = 1.4;
/// Glow side relative to the icon.
const GLOW_SIZE: f32 = 1.75;

/// App badge on a minimized-window thumbnail: side relative to the slot, and
/// how much of it lies inside the slot.
pub const BADGE_SIZE: f32 = 0.42;
pub const BADGE_INSIDE: f32 = 0.85;

/// An icon following the cursor while it is dragged.
#[derive(Clone, Copy)]
pub struct Drag {
    pub index: usize,
    /// Icon center, relative to the resting dock origin.
    pub center: (f32, f32),
    /// Released here, the icon would leave the dock.
    pub removing: bool,
}

/// Everything that changes from one frame to the next.
pub struct Frame<'a> {
    pub state: &'a Magnified,
    pub hovered: Option<usize>,
    pub lifts: &'a [f32],
    pub drag: Option<Drag>,
    /// Vertical offset of the whole dock (auto-hide), in pixels.
    pub slide: f32,
    /// Align to whole pixels; only at rest, where sharpness matters.
    pub snap: bool,
}

struct Label {
    visual: SpriteVisual,
    width: f32,
    height: f32,
}

impl Label {
    fn new(c: &windows::UI::Composition::Compositor, brush: &LabelBrush) -> Result<Self> {
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(brush.width, brush.height))?;
        visual.SetBrush(&brush.brush)?;
        visual.SetIsVisible(false)?;
        Ok(Self {
            visual,
            width: brush.width,
            height: brush.height,
        })
    }
}

pub struct Scene {
    position: docklume_config::DockPosition,
    pub root: ContainerVisual,
    origin: (f32, f32),
    height: f32,
    stroke: f32,
    label_gap: f32,
    /// Indicator size along and across the dock.
    indicator_size: (f32, f32),
    /// Width of the indicator's halo, 0 without one.
    indicator_halo: f32,
    indicator_y: f32,
    frames: [Visual; 3],
    outline: CompositionRoundedRectangleGeometry,
    rim_geometry: CompositionRoundedRectangleGeometry,
    slots: Vec<SpriteVisual>,
    /// The notification glow behind each icon that has one.
    glows: Vec<Option<SpriteVisual>>,
    badges: Vec<Option<SpriteVisual>>,
    indicators: Vec<Option<ShapeVisual>>,
    labels: Vec<Option<Label>>,
    remove_label: Option<Label>,
}

impl Scene {
    pub fn build(gfx: &Gfx, input: &SceneInput<'_>) -> Result<Self> {
        let c = &gfx.compositor;
        let SceneInput {
            layout,
            theme,
            scale,
            origin,
            ..
        } = *input;
        let radius = layout.height * theme.roundness;

        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        let layers = root.Children()?;

        let shadow = c.CreateDropShadow()?;
        let mask = c.CreateNineGridBrush()?;
        mask.SetSource(&gfx.rounded_mask(radius)?)?;
        mask.SetInsets(radius.ceil() + 1.0)?;
        shadow.SetMask(&mask)?;
        shadow.SetBlurRadius(22.0 * scale)?;
        shadow.SetOffset(v3(0.0, 8.0 * scale))?;
        shadow.SetColor(theme.shadow)?;
        let shadow_host = c.CreateSpriteVisual()?;
        shadow_host.SetShadow(&shadow)?;
        layers.InsertAtTop(&shadow_host)?;

        let glass = c.CreateContainerVisual()?;
        let outline = c.CreateRoundedRectangleGeometry()?;
        outline.SetCornerRadius(v2(radius, radius))?;
        glass.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;

        let sheen = c.CreateLinearGradientBrush()?;
        sheen.SetStartPoint(v2(0.0, 0.0))?;
        sheen.SetEndPoint(v2(0.0, 1.0))?;
        let stops = sheen.ColorStops()?;
        stops
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, rgba(255, 255, 255, 38))?)?;
        stops
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(0.55, rgba(255, 255, 255, 0))?)?;

        let backdrop: Option<CompositionBrush> = if theme.glass && theme.blur {
            Some(c.CreateHostBackdropBrush()?.cast()?)
        } else {
            None
        };
        let mut fills: Vec<CompositionBrush> = vec![c.CreateColorBrushWithColor(theme.tint)?.cast()?];
        if theme.sheen {
            fills.push(sheen.cast()?);
        }
        for brush in backdrop.iter().chain(&fills) {
            let fill = c.CreateSpriteVisual()?;
            fill.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            fill.SetBrush(brush)?;
            glass.Children()?.InsertAtTop(&fill)?;
        }
        layers.InsertAtTop(&glass)?;

        use docklume_config::BorderStyle;
        let stroke = match theme.border {
            BorderStyle::Glass => scale.max(1.0),
            BorderStyle::Solid => (theme.border_width * scale).round().max(1.0),
            BorderStyle::None => 0.0,
        };
        let rim_brush = c.CreateLinearGradientBrush()?;
        rim_brush.SetStartPoint(v2(0.0, 0.0))?;
        rim_brush.SetEndPoint(v2(1.0, 1.0))?;
        rim_brush.SetInterpolationSpace(CompositionColorSpace::RgbLinear)?;
        let stops = rim_brush.ColorStops()?;
        for (at, alpha) in [(0.0, 150), (0.35, 40), (0.65, 30), (1.0, 105)] {
            stops.Append(
                &c.CreateColorGradientStopWithOffsetAndColor(at, rgba(255, 255, 255, alpha))?,
            )?;
        }
        let rim_geometry = c.CreateRoundedRectangleGeometry()?;
        rim_geometry.SetOffset(v2(stroke / 2.0, stroke / 2.0))?;
        rim_geometry.SetCornerRadius(v2(
            (radius - stroke / 2.0).max(0.0),
            (radius - stroke / 2.0).max(0.0),
        ))?;
        let rim_shape = c.CreateSpriteShapeWithGeometry(&rim_geometry)?;
        match theme.border {
            BorderStyle::Glass => rim_shape.SetStrokeBrush(&rim_brush)?,
            BorderStyle::Solid => {
                rim_shape.SetStrokeBrush(&c.CreateColorBrushWithColor(theme.border_color)?)?;
            }
            BorderStyle::None => {}
        }
        rim_shape.SetStrokeThickness(stroke)?;
        let rim = c.CreateShapeVisual()?;
        rim.Shapes()?.Append(&rim_shape)?;
        layers.InsertAtTop(&rim)?;

        let content = c.CreateContainerVisual()?;
        content.SetOffset(v3(origin.0, origin.1))?;
        let children = content.Children()?;
        use docklume_config::IndicatorStyle;
        let icon_side = layout
            .slots
            .iter()
            .find(|slot| slot.kind == ItemKind::Icon)
            .map_or(48.0 * scale, |slot| slot.rect.width);
        // Along and across the dock edge.
        let indicator_size = match theme.indicator_style {
            IndicatorStyle::Dot => ((4.0 * scale).round(), (4.0 * scale).round()),
            IndicatorStyle::Bar => ((14.0 * scale).round(), (3.0 * scale).round()),
            IndicatorStyle::Line => ((icon_side * 0.7).round(), (3.0 * scale).round()),
        };
        let vertical = input.position.vertical();
        let indicator_box = if vertical {
            v2(indicator_size.1, indicator_size.0)
        } else {
            v2(indicator_size.0, indicator_size.1)
        };
        let dot = c.CreateRoundedRectangleGeometry()?;
        dot.SetSize(indicator_box)?;
        let corner = indicator_size.1 / 2.0;
        dot.SetCornerRadius(v2(corner, corner))?;
        let dot_brush = c.CreateColorBrushWithColor(theme.indicator)?;
        // The halo is the same shape grown by `halo` on every side, under it.
        let halo = if theme.indicator_halo.is_some() { scale.max(1.0).round() } else { 0.0 };
        let halo_shape = match theme.indicator_halo {
            Some(color) => {
                let ring = c.CreateRoundedRectangleGeometry()?;
                ring.SetSize(v2(indicator_box.X + 2.0 * halo, indicator_box.Y + 2.0 * halo))?;
                ring.SetCornerRadius(v2(corner + halo, corner + halo))?;
                dot.SetOffset(v2(halo, halo))?;
                Some((ring, c.CreateColorBrushWithColor(color)?))
            }
            None => None,
        };
        let indicator_visual_box = v2(indicator_box.X + 2.0 * halo, indicator_box.Y + 2.0 * halo);

        let mut slots = Vec::with_capacity(layout.slots.len());
        let mut glows = Vec::with_capacity(layout.slots.len());
        let glow_setup = if input.contents.iter().any(|item| item.flash) {
            Some(glow_parts(c, theme, input.steady_glow)?)
        } else {
            None
        };
        let mut badges = Vec::with_capacity(layout.slots.len());
        let mut indicators = Vec::with_capacity(layout.slots.len());
        let mut labels = Vec::with_capacity(layout.slots.len());
        for (slot, item) in layout.slots.iter().zip(input.contents) {
            // Under the icon, so the icon itself stays crisp.
            glows.push(match (&glow_setup, slot.kind, item.flash) {
                (Some((brush, pulse)), ItemKind::Icon, true) => {
                    let glow = c.CreateSpriteVisual()?;
                    glow.SetBrush(brush)?;
                    children.InsertAtTop(&glow)?;
                    glow.SetOpacity(0.0)?;
                    if let Some(pulse) = pulse {
                        glow.StartAnimation(&HSTRING::from("Opacity"), pulse)?;
                    }
                    Some(glow)
                }
                _ => None,
            });
            let visual = c.CreateSpriteVisual()?;
            match (slot.kind, item.icon) {
                (ItemKind::Separator, _) => {
                    visual.SetBrush(&c.CreateColorBrushWithColor(theme.separator)?)?;
                }
                (ItemKind::Icon, Some(icon)) => visual.SetBrush(icon)?,
                (ItemKind::Icon, None) => {}
            }
            children.InsertAtTop(&visual)?;
            slots.push(visual);
            badges.push(match item.badge {
                Some(brush) => {
                    let badge = c.CreateSpriteVisual()?;
                    badge.SetBrush(brush)?;
                    children.InsertAtTop(&badge)?;
                    Some(badge)
                }
                None => None,
            });

            indicators.push(if item.running {
                let visual = c.CreateShapeVisual()?;
                visual.SetSize(indicator_visual_box)?;
                if let Some((ring, brush)) = &halo_shape {
                    let under = c.CreateSpriteShapeWithGeometry(ring)?;
                    under.SetFillBrush(brush)?;
                    visual.Shapes()?.Append(&under)?;
                }
                let shape = c.CreateSpriteShapeWithGeometry(&dot)?;
                shape.SetFillBrush(&dot_brush)?;
                visual.Shapes()?.Append(&shape)?;
                children.InsertAtTop(&visual)?;
                Some(visual)
            } else {
                None
            });

            labels.push(item.label.map(|label| Label::new(c, label)).transpose()?);
        }

        let remove_label = input
            .remove_label
            .map(|label| Label::new(c, label))
            .transpose()?;
        for label in labels.iter().flatten().chain(&remove_label) {
            children.InsertAtTop(&label.visual)?;
        }
        layers.InsertAtTop(&content)?;

        Ok(Self {
            position: input.position,
            root,
            origin,
            height: layout.height,
            stroke,
            label_gap: 8.0 * scale,
            indicator_size,
            indicator_halo: halo,
            indicator_y: layout.height - indicator_size.1 - (2.0 * scale).round(),
            frames: [shadow_host.cast()?, glass.cast()?, rim.cast()?],
            outline,
            rim_geometry,
            slots,
            glows,
            badges,
            indicators,
            labels,
            remove_label,
        })
    }

    /// - `lifts`: how far each slot rises above its resting position (bounce).
    /// - `snap`: whether to align to pixels. Used at rest for sharpness; fractional
    ///   positions are retained during movement for smooth animation.
    pub fn apply(&self, frame: &Frame<'_>) -> Result<()> {
        let Frame {
            state,
            hovered,
            lifts,
            drag,
            slide,
            snap,
        } = *frame;
        let fit = |value: f32| if snap { value.round() } else { value };
        let (sx, sy) = self.position.point(0.0, slide, 0.0);
        self.root.SetOffset(v3(sx, sy))?;

        let (fx, fy, fw, fh) = self.position.rect(
            fit(state.left),
            0.0,
            fit(state.right - state.left),
            self.height,
            self.height,
        );
        let size = v2(fw, fh);
        let offset = v3(self.origin.0 + fx, self.origin.1 + fy);
        for frame in &self.frames {
            frame.SetSize(size)?;
            frame.SetOffset(offset)?;
        }
        self.outline.SetSize(size)?;
        self.rim_geometry
            .SetSize(v2(size.X - self.stroke, size.Y - self.stroke))?;

        for (index, rect) in state.rects.iter().enumerate() {
            let Rect {
                x,
                y,
                width,
                height,
            } = *rect;
            let dragged = drag.filter(|drag| drag.index == index);
            let (x, y) = match dragged {
                Some(drag) => (drag.center.0 - width / 2.0, drag.center.1 - height / 2.0),
                None => (x, y - lifts.get(index).copied().unwrap_or(0.0)),
            };

            if let Some(visual) = self.slots.get(index) {
                let (x, y, w, h) = self.position.rect(x, y, width, height, self.height);
                visual.SetOffset(v3(fit(x), fit(y)))?;
                visual.SetSize(v2(fit(w), fit(h)))?;
                let removing = dragged.is_some_and(|drag| drag.removing);
                visual.SetOpacity(if removing { 0.55 } else { 1.0 })?;
            }
            if let Some(Some(glow)) = self.glows.get(index) {
                let (gx, gy, gw, gh) = self.position.rect(x, y, width, height, self.height);
                let side = gw.max(gh) * GLOW_SIZE;
                glow.SetSize(v2(side, side))?;
                glow.SetOffset(v3(gx + gw / 2.0 - side / 2.0, gy + gh / 2.0 - side / 2.0))?;
                glow.SetIsVisible(dragged.is_none())?;
            }
            if let Some(Some(badge)) = self.badges.get(index) {
                let side = width * BADGE_SIZE;
                badge.SetSize(v2(fit(side), fit(side)))?;
                let (bx, by, _, _) = self.position.rect(
                    x + width - side * BADGE_INSIDE,
                    y + height - side * BADGE_INSIDE,
                    side,
                    side,
                    self.height,
                );
                badge.SetOffset(v3(fit(bx), fit(by)))?;
            }
            if let Some(Some(indicator)) = self.indicators.get(index) {
                indicator.SetIsVisible(dragged.is_none())?;
                let (ix, iy, _, _) = self.position.rect(
                    x + (width - self.indicator_size.0) / 2.0,
                    self.indicator_y,
                    self.indicator_size.0,
                    self.indicator_size.1,
                    self.height,
                );
                indicator.SetOffset(v3(fit(ix) - self.indicator_halo, fit(iy) - self.indicator_halo))?;
            }
            if let Some(Some(label)) = self.labels.get(index) {
                let shown = hovered == Some(index) && drag.is_none();
                label.visual.SetIsVisible(shown)?;
                if shown {
                    self.place_label(label, x, y, width)?;
                }
            }
            if let (Some(label), Some(drag)) = (&self.remove_label, dragged) {
                label.visual.SetIsVisible(drag.removing)?;
                if drag.removing {
                    self.place_label(label, x, y, width)?;
                }
            }
        }
        if drag.is_none()
            && let Some(label) = &self.remove_label
        {
            label.visual.SetIsVisible(false)?;
        }
        Ok(())
    }

    fn place_label(&self, label: &Label, x: f32, y: f32, width: f32) -> Result<()> {
        use docklume_config::DockPosition;
        let (cx, cy) = self.position.point(x + width / 2.0, y, self.height);
        let (lx, ly) = match self.position {
            DockPosition::Bottom => (cx - label.width / 2.0, cy - self.label_gap - label.height),
            DockPosition::Top => (cx - label.width / 2.0, cy + self.label_gap),
            DockPosition::Left => (cx + self.label_gap, cy - label.height / 2.0),
            DockPosition::Right => (cx - self.label_gap - label.width, cy - label.height / 2.0),
        };
        label.visual.SetOffset(v3(lx.round(), ly.round()))?;
        Ok(())
    }
}

/// The notification glow: a soft round light in the dock's indicator tone
/// (white on dark docks, Windows blue on light ones), fading to nothing at
/// its edge, and the slow ease-in-out "breath" its opacity follows. Without
/// motion, no animation: the glow just stays on.
fn glow_parts(
    c: &windows::UI::Composition::Compositor,
    theme: Theme,
    steady: bool,
) -> Result<(CompositionBrush, Option<ScalarKeyFrameAnimation>)> {
    // A soft accent halo, never a white flash.
    let tone = if theme.surface_light { rgba(0, 120, 212, 255) } else { rgba(110, 165, 255, 255) };
    let with = |alpha: u8| Color { A: alpha, ..tone };
    let brush = c.CreateRadialGradientBrush()?;
    brush.SetEllipseCenter(v2(0.5, 0.5))?;
    brush.SetEllipseRadius(v2(0.5, 0.5))?;
    let stops = brush.ColorStops()?;
    for (at, alpha) in [(0.0, 150), (0.5, 130), (0.62, 95), (0.8, 40), (1.0, 0)] {
        stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, with(alpha))?)?;
    }
    let ease = c.CreateCubicBezierEasingFunction(v2(0.42, 0.0), v2(0.58, 1.0))?;
    let pulse = c.CreateScalarKeyFrameAnimation()?;
    pulse.InsertKeyFrame(0.0, 0.0)?;
    if steady {
        // Reduced motion: one slow fade in and out.
        pulse.InsertKeyFrameWithEasingFunction(0.5, 0.6, &ease)?;
        pulse.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
        pulse.SetIterationCount(1)?;
        pulse.SetDuration(TimeSpan { Duration: (GLOW_SPAN * 10_000_000.0) as i64 })?;
    } else {
        // Two smooth pulses, then it stays out.
        pulse.InsertKeyFrameWithEasingFunction(0.5, 0.8, &ease)?;
        pulse.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
        pulse.SetIterationCount(2)?;
        pulse.SetDuration(TimeSpan { Duration: (GLOW_SPAN / 2.0 * 10_000_000.0) as i64 })?;
    }
    pulse.SetIterationBehavior(AnimationIterationBehavior::Count)?;
    Ok((brush.cast()?, Some(pulse)))
}
