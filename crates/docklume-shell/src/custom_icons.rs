//! Custom app icons picked in Settings: PNG or ICNS files copied into
//! `%APPDATA%\Docklume\icons` and drawn instead of the shell's icon.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use docklume_imaging::{Format, ImageError, custom_icon_from_bytes, icon_from_bytes, sniff};
use thiserror::Error;

use crate::icons::IconImage;

/// Larger files are refused: a 1024 px ICNS with every size is about 2 MB.
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum CustomIconError {
    #[error("could not read or write the icon file: {0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Image(#[from] ImageError),
    #[error("the file is too large (the limit is 16 MB)")]
    TooLarge,
}

/// Loads `path` (PNG or ICNS) as a `side`×`side` premultiplied BGRA icon,
/// from the image in the file that best fits that size.
pub fn load(path: &Path, side: u32) -> Result<IconImage, CustomIconError> {
    let bytes = fs::read(path)?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(CustomIconError::TooLarge);
    }
    let icon = custom_icon_from_bytes(&bytes, side)?;
    Ok(IconImage {
        width: icon.width,
        height: icon.height,
        bgra: icon.bgra,
    })
}

/// Checks that `bytes` is a usable PNG or ICNS file and stores a copy in
/// `folder`, named after `app_id`. Returns the stored file's path.
pub fn import(folder: &Path, app_id: &str, bytes: &[u8]) -> Result<PathBuf, CustomIconError> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(CustomIconError::TooLarge);
    }
    let extension = match sniff(bytes) {
        Some(Format::Png) => "png",
        Some(Format::Icns) => "icns",
        None => return Err(ImageError::Unsupported.into()),
    };
    // Decoding now refuses a damaged file before the dock ever sees it.
    icon_from_bytes(bytes, 64)?;
    let mut hasher = DefaultHasher::new();
    app_id.hash(&mut hasher);
    // A new name each time, so the dock never draws a stale cached copy.
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    fs::create_dir_all(folder)?;
    let path = folder.join(format!("{:016x}-{stamp}.{extension}", hasher.finish()));
    fs::write(&path, bytes)?;
    Ok(path)
}

/// Deletes a stored icon, but only one inside `folder`; anything else
/// (a hand-edited path) is left alone.
pub fn remove(folder: &Path, file: &Path) {
    let inside = match (folder.canonicalize(), file.canonicalize()) {
        (Ok(folder), Ok(file)) => file.starts_with(folder),
        _ => false,
    };
    if inside {
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn png(side: u32) -> Vec<u8> {
        let image = docklume_imaging::Bgra {
            width: side,
            height: side,
            bgra: vec![255; (side * side * 4) as usize],
        };
        docklume_imaging::encode_png(&image).unwrap()
    }

    #[test]
    fn import_then_load_then_remove() {
        let folder = std::env::temp_dir().join(format!("docklume-icons-{}", std::process::id()));
        let path = import(&folder, "C:\\app.exe", &png(40)).unwrap();
        assert_eq!(path.extension().unwrap(), "png");
        let icon = load(&path, 32).unwrap();
        assert_eq!((icon.width, icon.height), (32, 32));
        remove(&folder, &path);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn import_should_refuse_other_files() {
        let folder =
            std::env::temp_dir().join(format!("docklume-icons-bad-{}", std::process::id()));
        assert!(import(&folder, "x", b"not an image").is_err());
        assert!(import(&folder, "x", b"icns\0\0\0\x08").is_err());
    }
}
