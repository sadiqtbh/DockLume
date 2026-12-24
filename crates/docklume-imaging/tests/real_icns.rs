//! Decodes an ICNS file written by an independent encoder (Pillow).
#![allow(clippy::expect_used)]

use docklume_imaging::{Format, decode_all, icon_from_bytes, sniff};

const SAMPLE: &[u8] = include_bytes!("fixtures/sample.icns");

#[test]
fn should_decode_every_image_of_a_real_icns_file() {
    assert_eq!(sniff(SAMPLE), Some(Format::Icns));
    let images = decode_all(SAMPLE).expect("sample decodes");
    assert!(images.len() >= 5, "only {} images", images.len());
    let mut sides: Vec<u32> = images.iter().map(|image| image.width).collect();
    sides.sort_unstable();
    assert_eq!(sides.first(), Some(&32)); // ic11 (16 pt @2x) is the smallest Pillow writes
    assert!(sides.iter().any(|&side| side >= 512));
    for image in &images {
        assert_eq!(image.width, image.height);
        assert_eq!(
            image.pixels.len(),
            (image.width * image.height * 4) as usize
        );
    }
}

#[test]
fn should_produce_a_sharp_icon_at_the_requested_size() {
    let icon = icon_from_bytes(SAMPLE, 48).expect("icon");
    assert_eq!((icon.width, icon.height), (48, 48));
    let at = |x: u32, y: u32| {
        let i = ((y * 48 + x) * 4) as usize;
        [
            icon.bgra[i],
            icon.bgra[i + 1],
            icon.bgra[i + 2],
            icon.bgra[i + 3],
        ]
    };
    // Corner is transparent, the blue body is opaque blue (BGRA), the centre
    // carries the translucent white disc.
    assert_eq!(at(0, 0)[3], 0);
    let body = at(8, 24);
    assert_eq!(body[3], 255);
    assert!(body[0] > 200 && body[2] < 60, "body {body:?}");
    let centre = at(24, 24);
    assert!(centre[2] > 150, "centre {centre:?}");
}
