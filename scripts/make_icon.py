"""Builds every Docklume icon and logo from one source logo image.

Each size is resampled separately from the source: colour with Lanczos in
premultiplied alpha, alpha with exact area coverage (no ringing, so every
pixel outside the logo stays fully transparent). Sizes of 32 px and below get
a light unsharp mask, and every semi-transparent edge pixel then takes the
colour of the nearest opaque pixel, so no background colour can fringe.

Writes:
  assets/brand/docklume-original.png   the source, as PNG
  assets/brand/docklume-1024.png       1024 x 1024 master
  assets/brand/docklume-preview.png    16-256 px on dark, light and checkerboard
  assets/brand/docklume.ico            16-256 px (dock, launcher EXE)
  apps/settings/src-tauri/icons/icon.ico   Settings window, tray and installer
  apps/settings/public/docklume.png    Settings sidebar and About page
  packaging/msix/Assets/*.png          MSIX logos at every scale/target size

Usage: python scripts/make_icon.py path/to/logo.png
The source should be a square-ish PNG whose background is already fully
transparent. Requires Pillow, NumPy and SciPy.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "assets" / "brand"
SETTINGS_ICON = ROOT / "apps" / "settings" / "src-tauri" / "icons" / "icon.ico"
SETTINGS_LOGO = ROOT / "apps" / "settings" / "public" / "docklume.png"
MSIX = ROOT / "packaging" / "msix" / "Assets"

ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)
SCALES = (100, 125, 150, 200, 400)
TARGET_SIZES = (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256)
PREVIEW_SIZES = (16, 24, 32, 48, 64, 128, 256)


def square(image: Image.Image) -> Image.Image:
    """Centers a non-square logo on a transparent square canvas."""
    image = image.convert("RGBA")
    side = max(image.size)
    if image.size == (side, side):
        return image
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.paste(image, ((side - image.width) // 2, (side - image.height) // 2))
    return canvas


def resample(source: Image.Image, width: int, height: int) -> Image.Image:
    """Colour: Lanczos in premultiplied alpha. Alpha: exact area coverage
    when shrinking (bilinear when enlarging), which never rings, so pixels
    outside the logo stay at alpha 0."""
    data = np.asarray(source.convert("RGBA")).astype(np.float32) / 255
    alpha = data[..., 3:4]
    premultiplied = np.dstack([data[..., :3] * alpha, alpha])
    channels = [
        np.asarray(Image.fromarray(premultiplied[..., c]).resize((width, height), Image.LANCZOS))
        for c in range(4)
    ]
    shrink = width <= source.width and height <= source.height
    coverage = Image.fromarray(data[..., 3]).resize(
        (width, height), Image.BOX if shrink else Image.BILINEAR
    )
    a = np.clip(np.asarray(coverage), 0, 1)[..., None]
    lanczos_alpha = np.maximum(channels[3], 1e-6)[..., None]
    colour = np.clip(np.dstack(channels[:3]) / lanczos_alpha, 0, 1)
    a8 = np.round(a * 255).astype(np.uint8)
    rgb8 = np.round(colour * 255).astype(np.uint8)
    return defringe(Image.fromarray(np.dstack([rgb8, a8]), "RGBA"))


def defringe(image: Image.Image) -> Image.Image:
    """Gives every pixel that is not fully opaque the colour of the nearest
    fully opaque pixel, so semi-transparent edges carry no background colour."""
    data = np.asarray(image).copy()
    opaque = data[..., 3] == 255
    if not opaque.any():
        opaque = data[..., 3] == data[..., 3].max()
    _, (iy, ix) = ndimage.distance_transform_edt(~opaque, return_indices=True)
    rest = ~opaque
    data[..., :3][rest] = data[..., :3][iy, ix][rest]
    return Image.fromarray(data, "RGBA")


def icon(source: Image.Image, size: int) -> Image.Image:
    small = resample(source, size, size)
    if size <= 32:
        rgb = small.convert("RGB").filter(ImageFilter.UnsharpMask(radius=0.6, percent=60, threshold=2))
        small = defringe(Image.merge("RGBA", (*rgb.split(), small.getchannel("A"))))
    return small


def save_ico(source: Image.Image, path: Path) -> None:
    frames = [icon(source, size) for size in ICO_SIZES]
    path.parent.mkdir(parents=True, exist_ok=True)
    frames[-1].save(
        path,
        format="ICO",
        sizes=[(s, s) for s in ICO_SIZES],
        append_images=frames[:-1],
        bitmap_format="png",
    )


def tile(source: Image.Image, width: int, height: int, fill: float) -> Image.Image:
    """The logo centered on a transparent `width` x `height` tile, `fill` of the height."""
    side = max(1, round(min(width, height) * fill))
    logo = icon(source, side)
    canvas = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    # A plain paste: the canvas is fully transparent, and pasting with the logo
    # as its own mask would square the edge alpha.
    canvas.paste(logo, ((width - side) // 2, (height - side) // 2))
    return canvas


def msix_assets(source: Image.Image) -> list[str]:
    MSIX.mkdir(parents=True, exist_ok=True)
    written = []

    def put(name: str, image: Image.Image) -> None:
        image.save(MSIX / name, optimize=True)
        written.append(name)

    # name, base width, base height, share of the tile the logo fills
    for name, width, height, fill in (
        ("Square44x44Logo", 44, 44, 1.0),
        ("Square71x71Logo", 71, 71, 0.78),
        ("Square150x150Logo", 150, 150, 0.66),
        ("Square310x310Logo", 310, 310, 0.6),
        ("Wide310x150Logo", 310, 150, 0.66),
        ("StoreLogo", 50, 50, 1.0),
        ("SplashScreen", 620, 300, 0.6),
    ):
        for scale in SCALES:
            w, h = round(width * scale / 100), round(height * scale / 100)
            put(f"{name}.scale-{scale}.png", tile(source, w, h, fill))
    for size in TARGET_SIZES:
        image = icon(source, size)
        put(f"Square44x44Logo.targetsize-{size}.png", image)
        put(f"Square44x44Logo.targetsize-{size}_altform-unplated.png", image)
        put(f"Square44x44Logo.targetsize-{size}_altform-lightunplated.png", image)
    return written


def checkerboard(width: int, height: int, cell: int = 8) -> Image.Image:
    y, x = np.indices((height, width))
    light = ((x // cell + y // cell) % 2) == 0
    data = np.where(light[..., None], 255, 204).repeat(3, axis=2).astype(np.uint8)
    return Image.fromarray(data, "RGB")


def preview(source: Image.Image) -> Image.Image:
    """Every preview size on dark, light and checkerboard rows."""
    gap = 24
    row = max(PREVIEW_SIZES) + 2 * gap
    width = sum(PREVIEW_SIZES) + gap * (len(PREVIEW_SIZES) + 1)
    sheet = Image.new("RGB", (width, row * 3))
    sheet.paste((20, 20, 24), (0, 0, width, row))
    sheet.paste((246, 246, 248), (0, row, width, 2 * row))
    sheet.paste(checkerboard(width, row), (0, 2 * row))
    icons = [icon(source, size) for size in PREVIEW_SIZES]
    for band in range(3):
        x = gap
        for size, image in zip(PREVIEW_SIZES, icons):
            sheet.paste(image, (x, band * row + (row - size) // 2), image)
            x += size + gap
    return sheet


def check_image(path: Path, image: Image.Image, reference: Image.Image) -> None:
    """Fails unless pixels outside the logo are alpha 0 (judged against the
    source's exact coverage at this size), the four corners are alpha 0, and
    no semi-transparent pixel is lighter or less saturated than the nearest
    opaque logo pixel."""
    data = np.asarray(image.convert("RGBA")).astype(np.int32)
    alpha = data[..., 3]
    outside = np.asarray(reference)[..., 3] == 0
    problems = []
    if outside.shape != alpha.shape:
        problems.append("reference size mismatch")
    elif (alpha[outside] != 0).any():
        problems.append(f"{int((alpha[outside] != 0).sum())} pixels outside the logo are not transparent")
    if any(alpha[y, x] for y in (0, -1) for x in (0, -1)):
        problems.append("a corner is not transparent")
    partial = (alpha > 0) & (alpha < 255)
    if partial.any():
        opaque = alpha == 255
        _, (iy, ix) = ndimage.distance_transform_edt(~opaque, return_indices=True)
        rgb = data[..., :3].astype(np.float64)
        near = rgb[iy, ix]
        lum = rgb @ [0.2126, 0.7152, 0.0722]
        near_lum = near @ [0.2126, 0.7152, 0.0722]
        sat = rgb.max(2) - rgb.min(2)
        near_sat = near.max(2) - near.min(2)
        if (lum[partial] > near_lum[partial] + 0.5).any():
            problems.append("an edge pixel is lighter than the logo next to it")
        if (sat[partial] < near_sat[partial] - 0.5).any():
            problems.append("an edge pixel is less saturated than the logo next to it")
    if problems:
        sys.exit(f"{path}: " + "; ".join(problems))


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    source = square(Image.open(sys.argv[1]))
    BRAND.mkdir(parents=True, exist_ok=True)
    source.save(BRAND / "docklume-original.png", optimize=True)
    master = resample(source, 1024, 1024)
    master.save(BRAND / "docklume-1024.png", optimize=True)
    preview(source).save(BRAND / "docklume-preview.png", optimize=True)
    save_ico(source, BRAND / "docklume.ico")
    save_ico(source, SETTINGS_ICON)
    SETTINGS_LOGO.parent.mkdir(parents=True, exist_ok=True)
    icon(source, 256).save(SETTINGS_LOGO, optimize=True)
    written = msix_assets(source)
    verify(source, written)
    print(f"wrote brand images, 2 icons and {len(written)} MSIX assets from {sys.argv[1]}")


def verify(source: Image.Image, msix: list[str]) -> None:
    """Reopens every written file and checks sizes, transparency and edges."""
    mask = Image.new("RGBA", source.size, (255, 255, 255, 0))
    mask.putalpha(source.getchannel("A").point(lambda a: 255 if a else 0))
    covered = lambda w, h: mask.getchannel("A").resize((w, h), Image.BOX)

    def reference(width: int, height: int, fill: float = 1.0) -> Image.Image:
        side = max(1, round(min(width, height) * fill))
        canvas = Image.new("LA", (width, height), (0, 0))
        canvas.paste(Image.merge("LA", (covered(side, side), covered(side, side))),
                     ((width - side) // 2, (height - side) // 2))
        return canvas.convert("RGBA")

    checked = 0
    for path in (BRAND / "docklume.ico", SETTINGS_ICON):
        with Image.open(path) as ico:
            sizes = sorted(ico.info["sizes"])
            if sizes != [(s, s) for s in ICO_SIZES]:
                sys.exit(f"{path}: unexpected sizes {sizes}")
            for size in sizes:
                ico.size = size
                ico.load()
                check_image(path, ico.copy(), reference(*size))
                checked += 1
    for path, side in ((BRAND / "docklume-1024.png", 1024), (SETTINGS_LOGO, 256)):
        with Image.open(path) as image:
            if image.size != (side, side) or image.mode != "RGBA":
                sys.exit(f"{path}: {image.size} {image.mode}")
            check_image(path, image, reference(side, side))
            checked += 1
    fills = {"Square71x71Logo": 0.78, "Square150x150Logo": 0.66, "Square310x310Logo": 0.6,
             "Wide310x150Logo": 0.66, "SplashScreen": 0.6}
    for name in msix:
        with Image.open(MSIX / name) as image:
            image.load()
            fill = fills.get(name.split(".")[0], 1.0)
            check_image(MSIX / name, image, reference(*image.size, fill))
            checked += 1
    print(f"verified {checked} images: sizes, alpha 0 outside the logo and at the corners, no light edge pixels")


if __name__ == "__main__":
    main()
