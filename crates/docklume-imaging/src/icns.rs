//! Apple Icon Image (`.icns`) container: a big-endian list of typed entries.
//! Supported entries are PNG ones (`ic07`–`ic14`, `icp4`–`icp6`, and any
//! entry whose data is a PNG), the ARGB ones (`ic04`, `ic05`, `icsb`), and the
//! legacy RLE RGB ones (`is32`, `il32`, `ih32`, `it32`) with their 8-bit masks.
//! JPEG 2000 entries (old `ic08`–`ic10`) are skipped.

use crate::{ImageError, MAX_SIDE, PNG_SIGNATURE, Rgba, decode_png};

struct Entry<'a> {
    kind: [u8; 4],
    data: &'a [u8],
}

fn entries(bytes: &[u8]) -> Result<Vec<Entry<'_>>, ImageError> {
    let header = bytes.get(..8).ok_or(ImageError::Icns)?;
    if &header[..4] != b"icns" {
        return Err(ImageError::Icns);
    }
    let declared = u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize;
    // Some writers get the total wrong; never read past the real end.
    let end = declared.clamp(8, bytes.len());
    let mut at = 8;
    let mut found = Vec::new();
    while at + 8 <= end {
        let kind = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        let len = u32::from_be_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        if len < 8 || at + len > end {
            break;
        }
        found.push(Entry {
            kind,
            data: &bytes[at + 8..at + len],
        });
        at += len;
    }
    Ok(found)
}

/// Decodes the PackBits-like RLE used by ICNS for `count` bytes.
fn unpack(data: &[u8], count: usize) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::with_capacity(count);
    let mut at = 0;
    while out.len() < count {
        let control = *data.get(at)?;
        at += 1;
        if control & 0x80 != 0 {
            let run = usize::from(control) - 125;
            let value = *data.get(at)?;
            at += 1;
            out.extend(std::iter::repeat_n(value, run));
        } else {
            let run = usize::from(control) + 1;
            out.extend_from_slice(data.get(at..at + run)?);
            at += run;
        }
    }
    out.truncate(count);
    Some((out, at))
}

/// Separate R, G, B (and optionally A first) channel planes, RLE-compressed
/// one after the other, or raw interleaved ARGB.
fn planar(data: &[u8], side: usize, with_alpha: bool) -> Option<Rgba> {
    let count = side * side;
    let mut pixels = vec![255u8; count * 4];
    if data.len() == count * 4 {
        for (i, px) in data.as_chunks::<4>().0.iter().enumerate() {
            pixels[i * 4..][..4].copy_from_slice(&[
                px[1],
                px[2],
                px[3],
                if with_alpha { px[0] } else { 255 },
            ]);
        }
    } else {
        let order: &[usize] = if with_alpha {
            &[3, 0, 1, 2]
        } else {
            &[0, 1, 2]
        };
        let mut rest = data;
        for &channel in order {
            let (plane, used) = unpack(rest, count)?;
            rest = rest.get(used..)?;
            for (i, value) in plane.into_iter().enumerate() {
                pixels[i * 4 + channel] = value;
            }
        }
    }
    Some(Rgba {
        width: side as u32,
        height: side as u32,
        pixels,
    })
}

fn legacy_side(kind: &[u8; 4]) -> Option<(usize, &'static [u8; 4])> {
    Some(match kind {
        b"is32" => (16, b"s8mk"),
        b"il32" => (32, b"l8mk"),
        b"ih32" => (48, b"h8mk"),
        b"it32" => (128, b"t8mk"),
        _ => return None,
    })
}

fn argb_side(kind: &[u8; 4]) -> Option<usize> {
    Some(match kind {
        b"ic04" => 16,
        b"ic05" => 32,
        b"icsb" => 18,
        _ => return None,
    })
}

/// Every image the file holds that can be decoded.
pub fn decode_icns(bytes: &[u8]) -> Result<Vec<Rgba>, ImageError> {
    let list = entries(bytes)?;
    let mut images = Vec::new();
    for entry in &list {
        if entry.data.starts_with(PNG_SIGNATURE) {
            if let Ok(image) = decode_png(entry.data)
                && image.width <= MAX_SIDE
            {
                images.push(image);
            }
        } else if let Some(side) = argb_side(&entry.kind) {
            if let Some(rest) = entry.data.strip_prefix(b"ARGB")
                && let Some(image) = planar(rest, side, true)
            {
                images.push(image);
            }
        } else if let Some((side, mask_kind)) = legacy_side(&entry.kind) {
            // `it32` data starts with four zero bytes.
            let data = if &entry.kind == b"it32" {
                entry.data.get(4..).unwrap_or_default()
            } else {
                entry.data
            };
            if let Some(mut image) = planar(data, side, false) {
                if let Some(mask) = list
                    .iter()
                    .find(|other| &other.kind == mask_kind)
                    .filter(|mask| mask.data.len() == side * side)
                {
                    for (i, &alpha) in mask.data.iter().enumerate() {
                        image.pixels[i * 4 + 3] = alpha;
                    }
                }
                images.push(image);
            }
        }
    }
    if images.is_empty() {
        Err(ImageError::Icns)
    } else {
        Ok(images)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tests::{png_bytes, solid};
    use crate::{icon_from_bytes, pick_best};

    fn container(parts: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, data) in parts {
            body.extend_from_slice(*kind);
            body.extend_from_slice(&((data.len() + 8) as u32).to_be_bytes());
            body.extend_from_slice(data);
        }
        let mut out = b"icns".to_vec();
        out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
        out.extend(body);
        out
    }

    /// RLE-encodes `value` repeated `count` times.
    fn run(value: u8, mut count: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while count > 0 {
            let n = count.min(130);
            if n >= 3 {
                out.extend_from_slice(&[(n + 125) as u8, value]);
                count -= n;
            } else {
                out.push((n - 1) as u8);
                out.extend(std::iter::repeat_n(value, n));
                count -= n;
            }
        }
        out
    }

    #[test]
    fn png_entries_should_decode_and_the_best_should_win() {
        let file = container(&[
            (b"ic07", png_bytes(&solid(128, 128, [1, 2, 3, 255]))),
            (b"ic08", png_bytes(&solid(256, 256, [4, 5, 6, 255]))),
            (b"icp4", png_bytes(&solid(16, 16, [7, 8, 9, 255]))),
            (b"TOC ", vec![0; 16]),
        ]);
        let images = decode_icns(&file).unwrap();
        assert_eq!(images.len(), 3);
        assert_eq!(pick_best(&images, 100).unwrap().width, 128);
        assert_eq!(pick_best(&images, 200).unwrap().width, 256);
        let icon = icon_from_bytes(&file, 64).unwrap();
        assert_eq!(&icon.bgra[..4], &[3, 2, 1, 255]);
    }

    #[test]
    fn legacy_rle_entries_should_use_their_mask() {
        let side = 16;
        let mut rgb = run(200, side * side);
        rgb.extend(run(100, side * side));
        rgb.extend(run(50, side * side));
        let file = container(&[(b"is32", rgb), (b"s8mk", vec![128; side * side])]);
        let images = decode_icns(&file).unwrap();
        assert_eq!(images[0].width, 16);
        assert_eq!(&images[0].pixels[..4], &[200, 100, 50, 128]);
    }

    #[test]
    fn it32_should_skip_its_zero_prefix() {
        let side = 128;
        let mut data = vec![0, 0, 0, 0];
        for value in [10, 20, 30] {
            data.extend(run(value, side * side));
        }
        let images = decode_icns(&container(&[(b"it32", data)])).unwrap();
        assert_eq!(&images[0].pixels[..4], &[10, 20, 30, 255]);
    }

    #[test]
    fn argb_entries_should_decode() {
        let side = 16;
        let mut data = b"ARGB".to_vec();
        for value in [255, 1, 2, 3] {
            data.extend(run(value, side * side));
        }
        let images = decode_icns(&container(&[(b"ic04", data)])).unwrap();
        assert_eq!(&images[0].pixels[..4], &[1, 2, 3, 255]);
    }

    #[test]
    fn damaged_files_should_fail_cleanly() {
        assert!(decode_icns(b"icns").is_err());
        assert!(decode_icns(b"icns\0\0\0\x10ic07\0\0\xff\xff").is_err());
        assert!(decode_icns(&container(&[(b"il32", vec![0x85])])).is_err());
        assert!(decode_icns(&container(&[(b"ic10", b"\0\0\0\x0cjP  ".to_vec())])).is_err());
    }
}
