//! Image files for custom dock icons: decoding PNG and Apple Icon Image
//! (`.icns`) files, picking the best size and resampling it with a Lanczos-3
//! filter in premultiplied alpha. Pure Rust so it is tested on any platform.

mod icns;
mod ico;
mod resample;

use std::io::Cursor;

use thiserror::Error;

pub use icns::decode_icns;
pub use ico::encode_ico;
pub use resample::{lanczos_square, lanczos_square_premultiplied};

/// Largest side accepted from an image file; ICNS stops at 1024.
pub const MAX_SIDE: u32 = 2048;
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, Error)]
pub enum ImageError {
    #[error("unsupported image format (use PNG or ICNS)")]
    Unsupported,
    #[error("the image is larger than {MAX_SIDE} pixels")]
    TooLarge,
    #[error("the PNG data is not valid: {0}")]
    Png(String),
    #[error("the ICNS file is damaged or has no usable images")]
    Icns,
}

/// Image with straight (not premultiplied) alpha, RGBA, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Square BGRA bitmap with premultiplied alpha, the layout the dock draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bgra {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Icns,
}

/// Recognizes a supported file by its first bytes, not by its name.
#[must_use]
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(PNG_SIGNATURE) {
        Some(Format::Png)
    } else if bytes.starts_with(b"icns") {
        Some(Format::Icns)
    } else {
        None
    }
}

/// Decodes every image in a PNG or ICNS file.
pub fn decode_all(bytes: &[u8]) -> Result<Vec<Rgba>, ImageError> {
    match sniff(bytes) {
        Some(Format::Png) => decode_png(bytes).map(|image| vec![image]),
        Some(Format::Icns) => decode_icns(bytes),
        None => Err(ImageError::Unsupported),
    }
}

/// Decodes a PNG of any color type and bit depth into 8-bit RGBA.
pub fn decode_png(bytes: &[u8]) -> Result<Rgba, ImageError> {
    let error = |e: png::DecodingError| ImageError::Png(e.to_string());
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(error)?;
    {
        let info = reader.info();
        if info.width > MAX_SIDE || info.height > MAX_SIDE {
            return Err(ImageError::TooLarge);
        }
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| ImageError::Png("image too large".into()))?;
    let mut buffer = vec![0; size];
    let frame = reader.next_frame(&mut buffer).map_err(error)?;
    let (width, height) = (frame.width, frame.height);
    let count = width as usize * height as usize;
    let data = &buffer[..frame.buffer_size()];
    let pixels: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        // `normalize_to_color8` expands palettes.
        png::ColorType::Indexed => return Err(ImageError::Png("unexpanded palette".into())),
    };
    if pixels.len() != count * 4 {
        return Err(ImageError::Png("unexpected pixel layout".into()));
    }
    Ok(Rgba {
        width,
        height,
        pixels,
    })
}

/// The image to draw at `side` pixels: the smallest one at least that big
/// (downscaling keeps detail), or the biggest one if none is.
#[must_use]
pub fn pick_best(images: &[Rgba], side: u32) -> Option<&Rgba> {
    let edge = |image: &Rgba| image.width.min(image.height);
    images
        .iter()
        .filter(|image| edge(image) >= side)
        .min_by_key(|image| edge(image))
        .or_else(|| images.iter().max_by_key(|image| edge(image)))
}

/// Decodes `bytes` (PNG or ICNS) and returns a `side`×`side` premultiplied
/// BGRA bitmap made from its best image.
pub fn icon_from_bytes(bytes: &[u8], side: u32) -> Result<Bgra, ImageError> {
    let images = decode_all(bytes)?;
    let best = pick_best(&images, side).ok_or(ImageError::Icns)?;
    Ok(lanczos_square(best, side.clamp(1, MAX_SIDE)))
}

/// Like [`icon_from_bytes`], for a custom dock icon: transparent space
/// around the artwork is trimmed and the artwork is centred with a small,
/// fixed margin, so every custom icon is drawn as big as the apps' own
/// icons. macOS-style icons (ICNS, and PNGs made for macOS) leave about 10 %
/// empty on every side, which made them look smaller than their neighbours.
pub fn custom_icon_from_bytes(bytes: &[u8], side: u32) -> Result<Bgra, ImageError> {
    let images = decode_all(bytes)?;
    let best = pick_best(&images, side).ok_or(ImageError::Icns)?;
    let fitted = fit_content(best, CUSTOM_ICON_MARGIN);
    Ok(lanczos_square(&fitted, side.clamp(1, MAX_SIDE)))
}

/// Empty space kept around a custom icon's artwork, as a share of its side.
pub const CUSTOM_ICON_MARGIN: f32 = 0.04;

/// Crops `image` to its visible pixels and centres them on a square canvas
/// whose side leaves `margin` (a share of the side) free on each edge. An
/// image with nothing visible is returned as it is.
#[must_use]
pub fn fit_content(image: &Rgba, margin: f32) -> Rgba {
    const VISIBLE: u8 = 8;
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || image.pixels.len() < w * h * 4 {
        return image.clone();
    }
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            if image.pixels[(y * w + x) * 4 + 3] > VISIBLE {
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return image.clone();
    }
    let (cw, ch) = (right - left, bottom - top);
    let content = cw.max(ch);
    let margin = margin.clamp(0.0, 0.3);
    let side = ((content as f32 / (1.0 - 2.0 * margin)).round() as usize).max(content).min(MAX_SIDE as usize * 2);
    let (ox, oy) = ((side - cw) / 2, (side - ch) / 2);
    let mut pixels = vec![0u8; side * side * 4];
    for y in 0..ch {
        let from = ((top + y) * w + left) * 4;
        let to = ((oy + y) * side + ox) * 4;
        pixels[to..to + cw * 4].copy_from_slice(&image.pixels[from..from + cw * 4]);
    }
    Rgba {
        width: side as u32,
        height: side as u32,
        pixels,
    }
}

/// Encodes a premultiplied BGRA bitmap as a PNG (for previews in Settings).
pub fn encode_png(image: &Bgra) -> Result<Vec<u8>, ImageError> {
    let mut rgba = Vec::with_capacity(image.bgra.len());
    for px in image.bgra.as_chunks::<4>().0.iter() {
        let a = px[3];
        let un = |c: u8| {
            if a == 0 {
                0
            } else {
                ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
            }
        };
        rgba.extend_from_slice(&[un(px[2]), un(px[1]), un(px[0]), a]);
    }
    let mut out = Vec::new();
    let error = |e: png::EncodingError| ImageError::Png(e.to_string());
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(error)?;
        writer.write_image_data(&rgba).map_err(error)?;
        writer.finish().map_err(error)?;
    }
    Ok(out)
}

/// Standard base64 with padding, for `data:` URLs.
#[must_use]
pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(TABLE[(n >> shift & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decodes standard base64 (padding optional, whitespace ignored).
#[must_use]
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let clean = clean
        .strip_suffix(b"==")
        .or_else(|| clean.strip_suffix(b"="))
        .unwrap_or(&clean);
    if clean.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= value(c)? << (18 - 6 * i);
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..chunk.len() - 1]);
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;

    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Rgba {
        Rgba {
            width,
            height,
            pixels: rgba
                .iter()
                .copied()
                .cycle()
                .take(width as usize * height as usize * 4)
                .collect(),
        }
    }

    pub fn png_bytes(image: &Rgba) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&image.pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn png_should_round_trip() {
        let image = solid(5, 3, [10, 20, 30, 255]);
        assert_eq!(decode_png(&png_bytes(&image)).unwrap(), image);
    }

    #[test]
    fn rgb_png_should_become_opaque_rgba() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 2, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[1, 2, 3, 4, 5, 6]).unwrap();
            writer.finish().unwrap();
        }
        assert_eq!(
            decode_png(&out).unwrap().pixels,
            vec![1, 2, 3, 255, 4, 5, 6, 255]
        );
    }

    #[test]
    fn sniff_should_reject_other_files() {
        assert!(matches!(
            decode_all(b"GIF89a...."),
            Err(ImageError::Unsupported)
        ));
        assert!(decode_png(b"\x89PNG\r\n\x1a\nbroken").is_err());
    }

    #[test]
    fn pick_best_should_prefer_the_smallest_big_enough_image() {
        let images = [
            solid(16, 16, [0; 4]),
            solid(256, 256, [0; 4]),
            solid(64, 64, [0; 4]),
        ];
        assert_eq!(pick_best(&images, 48).unwrap().width, 64);
        assert_eq!(pick_best(&images, 300).unwrap().width, 256);
        assert_eq!(pick_best(&images, 8).unwrap().width, 16);
        assert!(pick_best(&[], 8).is_none());
    }

    #[test]
    fn icon_from_png_should_have_the_requested_side() {
        let bytes = png_bytes(&solid(300, 300, [255, 0, 0, 255]));
        let icon = icon_from_bytes(&bytes, 77).unwrap();
        assert_eq!((icon.width, icon.height), (77, 77));
        // Red, opaque: BGRA = 0,0,255,255.
        assert_eq!(&icon.bgra[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn encode_png_should_unpremultiply() {
        let image = Bgra {
            width: 1,
            height: 1,
            bgra: vec![0, 0, 64, 128],
        };
        let decoded = decode_png(&encode_png(&image).unwrap()).unwrap();
        assert_eq!(decoded.pixels, vec![128, 0, 0, 128]);
    }

    #[test]
    fn base64_should_round_trip() {
        for text in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(unbase64(&base64(text)).unwrap(), text);
        }
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert!(unbase64("@@@@").is_none());
    }

    #[test]
    fn fit_content_should_trim_margins_and_centre() {
        // A 100×100 image with a 60×40 opaque block at (30, 20).
        let mut pixels = vec![0u8; 100 * 100 * 4];
        for y in 20..60 {
            for x in 30..90 {
                pixels[(y * 100 + x) * 4..(y * 100 + x) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let image = Rgba { width: 100, height: 100, pixels };
        let fitted = fit_content(&image, 0.04);
        // 60 px of content with 4 % margins each side: 60 / 0.92 ≈ 65.
        assert_eq!((fitted.width, fitted.height), (65, 65));
        let alpha = |x: usize, y: usize| fitted.pixels[(y * 65 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(32, 32), 255);
        assert_eq!(alpha(2, 32), 255); // content starts 2 px in
        assert_eq!(alpha(1, 32), 0);
    }

    #[test]
    fn fit_content_should_leave_empty_images_alone() {
        let image = Rgba { width: 4, height: 4, pixels: vec![0; 64] };
        assert_eq!(fit_content(&image, 0.04).width, 4);
    }
}
