#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Icon,
    Separator,
}

/// Dock dimensions in caller-selected logical or physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub icon: f32,
    pub gap: f32,
    pub padding: f32,
    pub separator_width: f32,
    pub separator_margin: f32,
}

impl Metrics {
    pub const DEFAULT: Self = Self {
        icon: 48.0,
        // Windows icons fill their square; unlike macOS icons, they have no
        // built-in margin, so the dock provides the spacing.
        gap: 12.0,
        padding: 9.0,
        separator_width: 1.0,
        separator_margin: 7.0,
    };

    #[must_use]
    pub fn scaled(self, scale: f32) -> Self {
        Self {
            icon: self.icon * scale,
            gap: self.gap * scale,
            padding: self.padding * scale,
            // Keep the divider at least one pixel wide so it remains visible.
            separator_width: (self.separator_width * scale).max(1.0),
            separator_margin: self.separator_margin * scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub kind: ItemKind,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub slots: Vec<Slot>,
}

/// Fits the dock into a display, returning its metrics and the magnification
/// to use. The resting icons shrink only when the resting dock itself does not
/// fit; magnification never changes their size, and is limited instead.
/// `span` runs along the chosen edge; `cross` runs perpendicular to it.
#[must_use]
pub fn fit_metrics(
    items: &[ItemKind],
    metrics: Metrics,
    max_scale: f32,
    span: f32,
    cross: f32,
    dpi: f32,
) -> (Metrics, f32) {
    let along = (span - 24.0 * dpi).max(1.0);
    let across = (cross - 24.0 * dpi).max(1.0);
    let mut result = metrics;
    for _ in 0..4 {
        let natural = layout(items, &result);
        let ratio = (along / (natural.width + 88.0 * dpi))
            .min(across / (natural.height + result.icon + 64.0 * dpi))
            .min(1.0);
        if ratio >= 0.999 {
            break;
        }
        result = result.scaled(ratio);
    }
    let natural = layout(items, &result);
    // At full size the dock widens by three icons per unit of scale.
    let widest = 1.0 + (along - natural.width - 88.0 * dpi) / (3.0 * (result.icon + result.gap));
    let tallest = (across - natural.height - 64.0 * dpi) / result.icon;
    (result, max_scale.min(widest).min(tallest).max(1.0))
}

#[cfg(test)]
mod fitting_tests {
    use super::*;
    use crate::magnify::{Magnifier, magnify};
    #[test]
    fn magnification_never_resizes_the_resting_icons() {
        let items = vec![ItemKind::Icon; 20];
        for max_scale in [1.0, 1.5, 2.0, 2.7] {
            let (metrics, used) =
                fit_metrics(&items, Metrics::DEFAULT, max_scale, 1536.0, 864.0, 1.0);
            assert_eq!(metrics.icon, Metrics::DEFAULT.icon);
            assert!(used >= 1.0 && used <= max_scale);
        }
    }
    #[test]
    fn fitted_dock_and_hover_remain_inside_small_portrait_and_hidpi_displays() {
        for (width, height) in [
            (640., 480.),
            (800., 600.),
            (1024., 768.),
            (1920., 1080.),
            (1080., 1920.),
            (3840., 2160.),
        ] {
            for dpi in [1., 1.25, 1.5, 2., 3.] {
                for vertical in [false, true] {
                    for count in [3, 12, 30, 60] {
                        let (span, cross) = if vertical {
                            (height, width)
                        } else {
                            (width, height)
                        };
                        let items = vec![ItemKind::Icon; count];
                        let (metrics, max_scale) = fit_metrics(
                            &items,
                            Metrics {
                                icon: 96.,
                                ..Metrics::DEFAULT
                            }
                            .scaled(dpi),
                            160. / 96.,
                            span,
                            cross,
                            dpi,
                        );
                        let dock = layout(&items, &metrics);
                        let mag = Magnifier {
                            range: 3. * (metrics.icon + metrics.gap),
                            max_scale,
                        };
                        for x in [0., dock.width / 2., dock.width] {
                            let state = magnify(&dock, x, 1., &mag);
                            assert!(
                                state.right - state.left <= span,
                                "{width}x{height}, dpi={dpi}, count={count}, vertical={vertical}"
                            );
                            assert!(dock.height + metrics.icon * (mag.max_scale - 1.) < cross);
                        }
                    }
                }
            }
        }
    }
}

/// ```
/// use docklume_core::layout::{ItemKind, Metrics, layout};
/// let result = layout(&[ItemKind::Icon, ItemKind::Icon], &Metrics::DEFAULT);
/// assert_eq!(result.width, 9.0 + 48.0 + 12.0 + 48.0 + 9.0);
/// ```
#[must_use]
pub fn layout(items: &[ItemKind], metrics: &Metrics) -> Layout {
    let m = metrics;
    let mut x = m.padding;
    let slots: Vec<Slot> = items
        .iter()
        .map(|&kind| {
            let rect = match kind {
                ItemKind::Icon => Rect {
                    x,
                    y: m.padding,
                    width: m.icon,
                    height: m.icon,
                },
                ItemKind::Separator => Rect {
                    x: x + m.separator_margin,
                    y: m.padding + m.icon * 0.1,
                    width: m.separator_width,
                    height: m.icon * 0.8,
                },
            };
            x += match kind {
                ItemKind::Icon => m.icon,
                ItemKind::Separator => m.separator_width + 2.0 * m.separator_margin,
            } + m.gap;
            Slot { kind, rect }
        })
        .collect();

    let content_end = if slots.is_empty() { x } else { x - m.gap };
    Layout {
        width: content_end + m.padding,
        height: m.icon + 2.0 * m.padding,
        slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics::DEFAULT;

    #[test]
    fn layout_should_be_only_padding_when_empty() {
        let result = layout(&[], &M);
        assert_eq!(
            (result.width, result.height),
            (2.0 * M.padding, M.icon + 2.0 * M.padding)
        );
    }

    #[test]
    fn layout_should_not_add_trailing_gap_after_last_icon() {
        let result = layout(&[ItemKind::Icon; 3], &M);
        assert_eq!(result.width, 3.0 * M.icon + 2.0 * M.gap + 2.0 * M.padding);
    }

    #[test]
    fn layout_should_space_icons_by_icon_plus_gap() {
        let result = layout(&[ItemKind::Icon; 2], &M);
        assert_eq!(
            result.slots[1].rect.x - result.slots[0].rect.x,
            M.icon + M.gap
        );
    }

    #[test]
    fn layout_should_center_separator_line_in_its_slot() {
        let result = layout(&[ItemKind::Icon, ItemKind::Separator, ItemKind::Icon], &M);
        let (left, line, right) = (
            result.slots[0].rect,
            result.slots[1].rect,
            result.slots[2].rect,
        );
        assert_eq!(
            line.x - (left.x + left.width),
            right.x - (line.x + line.width)
        );
    }

    #[test]
    fn layout_should_keep_icons_inside_dock_height() {
        let result = layout(&[ItemKind::Icon], &M);
        let rect = result.slots[0].rect;
        assert_eq!(rect.y + rect.height + M.padding, result.height);
    }

    #[test]
    fn scaled_should_keep_separator_at_least_one_pixel() {
        assert_eq!(M.scaled(0.5).separator_width, 1.0);
    }
}
