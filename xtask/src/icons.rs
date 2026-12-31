use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};
use image::{
    ExtendedColorType, Rgba, RgbaImage,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::{FilterType, resize},
};
use std::{
    fs::{self, File},
    path::Path,
};

fn ico(source: &RgbaImage, path: &Path, sizes: &[u32]) -> Result<()> {
    let mut frames = Vec::new();
    for &size in sizes {
        let image = resize(source, size, size, FilterType::Lanczos3);
        frames.push(IcoFrame::as_png(
            &image,
            size,
            size,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(File::create(path)?).encode_images(&frames)?;
    Ok(())
}
pub fn export(dir: &Path) -> Result<()> {
    let original = image::open("docs/images/yuekey-icon.png")?.into_rgba8();
    ensure!(
        original.width() == original.height(),
        "Expected a square master"
    );
    for size in [16, 24, 32, 48, 64, 128, 256, 512] {
        let target = dir.join(format!("hicolor/{size}x{size}/apps"));
        fs::create_dir_all(&target)?;
        let icon = resize(&original, size, size, FilterType::Lanczos3);
        icon.save(target.join("yuekey.png"))?;
        if size == 64 || size == 256 {
            icon.save(dir.join(if size == 64 {
                "yuekey-64.png"
            } else {
                "yuekey.png"
            }))?;
        }
    }
    ico(
        &original,
        &dir.join("yuekey.ico"),
        &[16, 24, 32, 48, 64, 128, 256],
    )
}

pub fn status(dir: &Path, font: &Path) -> Result<()> {
    let bytes = fs::read(font)?;
    let font = FontRef::try_from_slice_and_index(&bytes, 4)?;
    let scale = PxScale::from(
        206.0 * font.height_unscaled() / font.units_per_em().context("missing font size")?,
    );
    fs::create_dir_all(dir)?;
    for (mode, ch) in [("hk", '港'), ("en", 'A'), ("keyboard", '中')] {
        let mut icon = RgbaImage::from_fn(256, 256, |x, y| {
            let dx = x.abs_diff(x.clamp(36, 219));
            let dy = y.abs_diff(y.clamp(36, 219));
            if mode != "keyboard" && dx * dx + dy * dy <= 36 * 36 {
                Rgba([23, 63, 58, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        let glyph = font.as_scaled(scale).scaled_glyph(ch);
        ensure!(glyph.id.0 != 0, "Missing glyph {ch}");
        let outline = font.outline_glyph(glyph).context("Missing glyph outline")?;
        let bounds = outline.px_bounds();
        let at = point((256. - bounds.width()) / 2., (256. - bounds.height()) / 2.);
        outline.draw(|x, y, alpha| {
            let Some(pixel) = icon.get_pixel_mut_checked(x + at.x as u32, y + at.y as u32) else {
                return;
            };
            if mode == "keyboard" {
                *pixel = Rgba([0, 0, 0, (alpha * 255.) as u8]);
            } else {
                for c in &mut pixel.0[..3] {
                    *c = (*c as f32 * (1. - alpha) + 255. * alpha).round() as u8;
                }
            }
        });
        ico(
            &icon,
            &dir.join(format!("yuekey-{mode}.ico")),
            &[16, 20, 24, 32, 40, 48, 64, 128, 256],
        )?;
    }
    Ok(())
}
