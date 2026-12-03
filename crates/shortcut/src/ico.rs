//! Checking `.ico` files and wrapping a square PNG into one.
//!
//! An ICO is a six-byte header (reserved 0, type 1, image count) followed by one 16-byte
//! directory entry per image and then the images, each either a PNG or a BMP (DIB) bitmap.

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Larger icon files are refused: a shortcut icon is a few kilobytes.
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IcoError {
    #[error("the file is empty")]
    Empty,
    #[error("the file is larger than 2 MiB")]
    TooLarge,
    #[error("not an .ico file (the header is wrong)")]
    NotIco,
    #[error("the .ico file is damaged: {0}")]
    Damaged(String),
    #[error("not a usable PNG: {0}")]
    BadPng(String),
}

/// What an `.ico` holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcoInfo {
    /// Width and height of every image (a stored 0 means 256).
    pub sizes: Vec<(u32, u32)>,
}

impl IcoInfo {
    /// Sizes Windows uses for shortcuts that the file lacks (16, 32, 48 and 256 are the usual).
    pub fn missing_common_sizes(&self) -> Vec<u32> {
        [16, 32, 48, 256]
            .into_iter()
            .filter(|s| !self.sizes.iter().any(|&(w, h)| w == *s && h == *s))
            .collect()
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Checks an `.ico` file's structure: header, directory, and that each image lies inside the file
/// and starts like a PNG or a BMP.
pub fn check_ico(b: &[u8]) -> Result<IcoInfo, IcoError> {
    if b.is_empty() {
        return Err(IcoError::Empty);
    }
    if b.len() > MAX_BYTES {
        return Err(IcoError::TooLarge);
    }
    if u16_at(b, 0) != Some(0) || u16_at(b, 2) != Some(1) {
        return Err(IcoError::NotIco);
    }
    let count = u16_at(b, 4).ok_or(IcoError::NotIco)? as usize;
    if !(1..=64).contains(&count) {
        return Err(IcoError::Damaged(format!("{count} images")));
    }
    let dir_end = 6 + 16 * count;
    if b.len() < dir_end {
        return Err(IcoError::Damaged("the directory is cut short".into()));
    }
    let mut sizes = Vec::new();
    for i in 0..count {
        let e = 6 + 16 * i;
        let dim = |v: u8| if v == 0 { 256 } else { v as u32 };
        let (size, offset) = (
            u32_at(b, e + 8).unwrap_or(0) as usize,
            u32_at(b, e + 12).unwrap_or(0) as usize,
        );
        if size == 0 || offset < dir_end || offset.checked_add(size).is_none_or(|end| end > b.len())
        {
            return Err(IcoError::Damaged(format!(
                "image {} lies outside the file",
                i + 1
            )));
        }
        let data = &b[offset..offset + size];
        let is_png = data.starts_with(&PNG_SIGNATURE);
        let is_bmp = u32_at(data, 0) == Some(40);
        if !is_png && !is_bmp {
            return Err(IcoError::Damaged(format!(
                "image {} is neither PNG nor BMP data",
                i + 1
            )));
        }
        sizes.push((dim(b[e]), dim(b[e + 1])));
    }
    Ok(IcoInfo { sizes })
}

/// Wraps a square PNG of 16 to 256 pixels into an `.ico` with that one image.
pub fn png_to_ico(png: &[u8]) -> Result<Vec<u8>, IcoError> {
    if png.len() > MAX_BYTES {
        return Err(IcoError::TooLarge);
    }
    if !png.starts_with(&PNG_SIGNATURE) || png.get(12..16) != Some(b"IHDR") {
        return Err(IcoError::BadPng("the PNG header is missing".into()));
    }
    let (w, h) = (
        u32::from_be_bytes(
            png.get(16..20)
                .and_then(|s| s.try_into().ok())
                .unwrap_or([0; 4]),
        ),
        u32::from_be_bytes(
            png.get(20..24)
                .and_then(|s| s.try_into().ok())
                .unwrap_or([0; 4]),
        ),
    );
    if w != h || !(16..=256).contains(&w) {
        return Err(IcoError::BadPng(format!(
            "the image is {w}x{h}; it must be square, 16 to 256 pixels"
        )));
    }
    let mut out = Vec::with_capacity(22 + png.len());
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    let dim = if w == 256 { 0 } else { w as u8 };
    out.extend_from_slice(&[dim, dim, 0, 0]);
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&(png.len() as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(png);
    Ok(out)
}
