//! The icon of a browser, read from its executable: the first icon group, the one Explorer shows.
//! Reads the file through `detect::System`; nothing is written.

use eframe::egui::ColorImage;
use std::path::Path;

/// The size the icons are scaled to (they are drawn at 32 px; 48 keeps them sharp at 150 %).
pub const SIZE: u32 = 48;

/// The browser's icon, or `None` when the executable has none that can be read.
pub fn from_exe(sys: &dyn detect::System, exe: &Path) -> Option<ColorImage> {
    let bytes = sys.read_bytes(exe).ok()?;
    let pe = pelite::PeFile::from_bytes(&bytes).ok()?;
    let resources = pe.resources().ok()?;
    let (_, group) = resources.icons().find_map(Result::ok)?;
    let mut ico = Vec::new();
    group.write(&mut ico).ok()?;
    let image = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico)
        .ok()?
        .to_rgba8();
    let image = image::imageops::resize(&image, SIZE, SIZE, image::imageops::FilterType::Triangle);
    Some(ColorImage::from_rgba_unmultiplied(
        [SIZE as usize, SIZE as usize],
        image.as_raw(),
    ))
}
