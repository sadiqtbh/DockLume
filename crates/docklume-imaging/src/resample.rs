//! Lanczos-3 resampling in premultiplied alpha, so transparent pixels do not
//! bleed dark fringes into icon edges.

use crate::{Bgra, Rgba};

const LOBES: f32 = 3.0;

fn sinc(x: f32) -> f32 {
    if x.abs() < 1e-6 {
        1.0
    } else {
        let a = std::f32::consts::PI * x;
        a.sin() / a
    }
}

fn lanczos(x: f32) -> f32 {
    if x.abs() < LOBES {
        sinc(x) * sinc(x / LOBES)
    } else {
        0.0
    }
}

/// Filter weights mapping `src` samples onto `dst` samples. When shrinking,
/// the kernel is widened by the scale factor so every source pixel counts.
fn weights(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f32 / dst as f32;
    let support = LOBES * scale.max(1.0);
    let stretch = scale.max(1.0);
    (0..dst)
        .map(|i| {
            let center = (i as f32 + 0.5) * scale;
            let first = ((center - support).floor().max(0.0)) as usize;
            let last = ((center + support).ceil() as usize).min(src);
            let mut row: Vec<f32> = (first..last)
                .map(|j| lanczos((j as f32 + 0.5 - center) / stretch))
                .collect();
            let sum: f32 = row.iter().sum();
            if sum.abs() > f32::EPSILON {
                row.iter_mut().for_each(|w| *w /= sum);
            }
            (first, row)
        })
        .collect()
}

/// Resizes premultiplied RGBA floats from `w`×`h` to `nw`×`nh`.
fn resize(data: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    let horizontal = weights(w, nw);
    let mut pass = vec![0.0f32; nw * h * 4];
    for y in 0..h {
        for (x, (first, row)) in horizontal.iter().enumerate() {
            let mut acc = [0.0f32; 4];
            for (k, weight) in row.iter().enumerate() {
                let at = (y * w + first + k) * 4;
                for c in 0..4 {
                    acc[c] += data[at + c] * weight;
                }
            }
            pass[(y * nw + x) * 4..][..4].copy_from_slice(&acc);
        }
    }
    let vertical = weights(h, nh);
    let mut out = vec![0.0f32; nw * nh * 4];
    for (y, (first, row)) in vertical.iter().enumerate() {
        for x in 0..nw {
            let mut acc = [0.0f32; 4];
            for (k, weight) in row.iter().enumerate() {
                let at = ((first + k) * nw + x) * 4;
                for c in 0..4 {
                    acc[c] += pass[at + c] * weight;
                }
            }
            out[(y * nw + x) * 4..][..4].copy_from_slice(&acc);
        }
    }
    out
}

/// Scales premultiplied BGRA (any size) to fit a `side`×`side` square,
/// keeping its aspect ratio and centering it.
#[must_use]
pub fn lanczos_square_premultiplied(width: u32, height: u32, bgra: &[u8], side: u32) -> Bgra {
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let data: Vec<f32> = bgra.iter().map(|&v| f32::from(v)).collect();
    finish(&data, w, h, side)
}

/// Like [`lanczos_square_premultiplied`] for a straight-alpha RGBA image.
#[must_use]
pub fn lanczos_square(image: &Rgba, side: u32) -> Bgra {
    let (w, h) = (image.width.max(1) as usize, image.height.max(1) as usize);
    let data: Vec<f32> = image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = f32::from(p[3]) / 255.0;
            [
                f32::from(p[2]) * a,
                f32::from(p[1]) * a,
                f32::from(p[0]) * a,
                f32::from(p[3]),
            ]
        })
        .collect();
    finish(&data, w, h, side)
}

fn finish(data: &[f32], w: usize, h: usize, side: u32) -> Bgra {
    let side_px = side.max(1) as usize;
    if data.len() != w * h * 4 {
        return Bgra {
            width: side,
            height: side,
            bgra: vec![0; side_px * side_px * 4],
        };
    }
    let fit = side_px as f32 / w.max(h) as f32;
    let nw = ((w as f32 * fit).round() as usize).clamp(1, side_px);
    let nh = ((h as f32 * fit).round() as usize).clamp(1, side_px);
    let scaled = if (nw, nh) == (w, h) {
        data.to_vec()
    } else {
        resize(data, w, h, nw, nh)
    };
    let (ox, oy) = ((side_px - nw) / 2, (side_px - nh) / 2);
    let mut bgra = vec![0u8; side_px * side_px * 4];
    for y in 0..nh {
        for x in 0..nw {
            let from = (y * nw + x) * 4;
            let to = ((y + oy) * side_px + x + ox) * 4;
            let alpha = scaled[from + 3].clamp(0.0, 255.0);
            for c in 0..3 {
                // Lanczos overshoots; a premultiplied color never exceeds alpha.
                bgra[to + c] = scaled[from + c].clamp(0.0, alpha).round() as u8;
            }
            bgra[to + 3] = alpha.round() as u8;
        }
    }
    Bgra {
        width: side,
        height: side,
        bgra,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tests::solid;

    #[test]
    fn a_solid_image_should_stay_solid_at_any_size() {
        for side in [1, 16, 48, 77, 256] {
            let out = lanczos_square(&solid(128, 128, [200, 100, 50, 255]), side);
            assert_eq!(out.bgra.len(), (side * side * 4) as usize);
            for px in out.bgra.as_chunks::<4>().0.iter() {
                assert_eq!(*px, [50, 100, 200, 255]);
            }
        }
    }

    #[test]
    fn transparent_pixels_should_not_darken_edges() {
        // Left half white opaque, right half fully transparent black.
        let mut image = solid(64, 64, [0, 0, 0, 0]);
        for y in 0..64 {
            for x in 0..32 {
                image.pixels[(y * 64 + x) * 4..][..4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let out = lanczos_square(&image, 16);
        for px in out.bgra.as_chunks::<4>().0.iter() {
            let a = px[3];
            if a > 0 {
                // Unpremultiplied color must stay white.
                assert!(u32::from(px[0]) * 255 / u32::from(a) >= 250, "{px:?}");
            }
        }
    }

    #[test]
    fn wide_images_should_be_centered() {
        let out = lanczos_square(&solid(64, 32, [255, 255, 255, 255]), 32);
        let alpha = |x: usize, y: usize| out.bgra[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(16, 0), 0);
        assert_eq!(alpha(16, 16), 255);
        assert_eq!(alpha(16, 31), 0);
    }

    #[test]
    fn premultiplied_input_should_match_straight_input() {
        let image = solid(10, 10, [255, 0, 0, 255]);
        let premul: Vec<u8> = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        assert_eq!(
            lanczos_square_premultiplied(10, 10, &premul, 4),
            lanczos_square(&image, 4)
        );
    }
}
