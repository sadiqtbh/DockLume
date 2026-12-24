//! Writes Windows `.ico` files, so a custom icon can be set on a shortcut.

use crate::Bgra;

/// Builds an `.ico` holding the given square images (sides of 1 to 256 px),
/// as 32-bit bitmaps with alpha, which every Windows shell reads.
#[must_use]
pub fn encode_ico(images: &[Bgra]) -> Vec<u8> {
    let images: Vec<&Bgra> = images
        .iter()
        .filter(|image| {
            image.width == image.height
                && (1..=256).contains(&image.width)
                && image.bgra.len() == (image.width * image.height * 4) as usize
        })
        .collect();
    let bitmaps: Vec<Vec<u8>> = images.iter().map(|image| bitmap(image)).collect();
    let mut out = Vec::new();
    // Reserved, type 1 (icon), count.
    for value in [0u16, 1, images.len() as u16] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len();
    for (image, data) in images.iter().zip(&bitmaps) {
        // 256 is written as 0.
        let side = (image.width % 256) as u8;
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for data in bitmaps {
        out.extend_from_slice(&data);
    }
    out
}

/// A `BITMAPINFOHEADER`, straight-alpha pixels bottom row first, and the
/// 1-bit transparency mask the format requires.
fn bitmap(image: &Bgra) -> Vec<u8> {
    let side = image.width as usize;
    let mask_row = side.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + side * side * 4 + mask_row * side);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&image.width.to_le_bytes());
    // The height counts the colour and the mask rows.
    out.extend_from_slice(&(image.width * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for row in image.bgra.chunks_exact(side * 4).rev() {
        for px in row.as_chunks::<4>().0 {
            let a = px[3];
            let straight = |c: u8| {
                if a == 0 {
                    0
                } else {
                    ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                }
            };
            out.extend_from_slice(&[straight(px[0]), straight(px[1]), straight(px[2]), a]);
        }
    }
    for row in image.bgra.chunks_exact(side * 4).rev() {
        let mut mask = vec![0u8; mask_row];
        for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
            if px[3] == 0 {
                mask[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&mask);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_should_point_at_each_image() {
        let image = |side: u32| Bgra { width: side, height: side, bgra: vec![0; (side * side * 4) as usize] };
        let ico = encode_ico(&[image(16), image(256)]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!((ico[6], ico[22]), (16, 0));
        let size = u32::from_le_bytes([ico[14], ico[15], ico[16], ico[17]]) as usize;
        let second = u32::from_le_bytes([ico[34], ico[35], ico[36], ico[37]]) as usize;
        assert_eq!(second, 6 + 32 + size);
        // 16 px: header, colours, and a 4-byte mask row each.
        assert_eq!(size, 40 + 16 * 16 * 4 + 4 * 16);
    }
}
