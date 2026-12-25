use image::{Rgba, RgbaImage, imageops::FilterType};

use crate::error::{PixelPatchError, Result};
use crate::ops::{EncodeOptions, OutputFormat, encode_image};

#[derive(Debug, Clone)]
pub struct ContactSheetOptions {
    pub columns: u32,
    pub tile_size: u32,
    pub padding: u32,
    pub background: [u8; 4],
}

impl Default for ContactSheetOptions {
    fn default() -> Self {
        Self {
            columns: 3,
            tile_size: 260,
            padding: 16,
            background: [248, 250, 252, 255], // #F8FAFC cold architectural gray
        }
    }
}

impl ContactSheetOptions {
    /// Shared layout used by both CLI `batch --contact-sheet` and Studio `/api/batch`
    /// so batch contact sheets match byte for byte across surfaces.
    pub fn for_batch(tile_count: usize) -> Self {
        Self {
            columns: tile_count.clamp(1, 4) as u32,
            tile_size: 240,
            padding: 16,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct ContactSheetOutput {
    pub image: RgbaImage,
    pub encoded_png: Vec<u8>,
    pub tiles: usize,
    pub columns: u32,
    pub rows: u32,
}

/// Contact sheets are always encoded as PNG. Reject any other extension up
/// front so `--contact-sheet sheet.jpg` cannot write PNG bytes under a
/// misleading name.
pub fn check_contact_sheet_path(path: &std::path::Path) -> Result<()> {
    let is_png = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if is_png {
        Ok(())
    } else {
        Err(PixelPatchError::InvalidParameter {
            name: "contact_sheet",
            reason: format!(
                "contact sheets are PNG files; use a `.png` path instead of `{}`",
                path.display()
            ),
        })
    }
}

/// Builds a deterministic studio contact sheet PNG from a slice of RGBA images.
pub fn build_contact_sheet(
    images: &[RgbaImage],
    options: &ContactSheetOptions,
) -> Result<ContactSheetOutput> {
    if images.is_empty() {
        return Err(PixelPatchError::InvalidParameter {
            name: "contact_sheet",
            reason: "at least one image is required to build a contact sheet".into(),
        });
    }

    let tile_size = options.tile_size.clamp(64, 1024);
    let padding = options.padding.clamp(4, 64);
    let cols = options.columns.clamp(1, 8).min(images.len() as u32);
    let rows = (images.len() as u32).div_ceil(cols);

    let sheet_w = cols * tile_size + (cols + 1) * padding;
    let sheet_h = rows * tile_size + (rows + 1) * padding;

    let bg = Rgba(options.background);
    let card_bg = Rgba([255, 255, 255, 255]);
    let border = Rgba([229, 231, 235, 255]); // #E5E7EB hairline
    let inner_pad = (tile_size / 18).max(8);
    let max_thumb = tile_size.saturating_sub(inner_pad * 2).max(16);

    let mut canvas = RgbaImage::from_pixel(sheet_w, sheet_h, bg);

    for (idx, src) in images.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let cell_x = padding + col * (tile_size + padding);
        let cell_y = padding + row * (tile_size + padding);

        // Draw crisp white card with 1px cold-gray border.
        for y in 0..tile_size {
            for x in 0..tile_size {
                let is_edge = x == 0 || y == 0 || x + 1 == tile_size || y + 1 == tile_size;
                canvas.put_pixel(
                    cell_x + x,
                    cell_y + y,
                    if is_edge { border } else { card_bg },
                );
            }
        }

        let (sw, sh) = src.dimensions();
        if sw == 0 || sh == 0 {
            continue;
        }
        let scale = (max_thumb as f64 / sw as f64).min(max_thumb as f64 / sh as f64);
        let tw = ((sw as f64 * scale).round() as u32).clamp(1, max_thumb);
        let th = ((sh as f64 * scale).round() as u32).clamp(1, max_thumb);
        let filter = if tw < sw || th < sh {
            FilterType::Lanczos3
        } else {
            FilterType::CatmullRom
        };
        let thumb = image::imageops::resize(src, tw, th, filter);

        let off_x = cell_x + (tile_size - tw) / 2;
        let off_y = cell_y + (tile_size - th) / 2;

        // Alpha-blend thumbnail onto the white studio cell.
        for (tx, ty, px) in thumb.enumerate_pixels() {
            let [r, g, b, a] = px.0;
            let dst = canvas.get_pixel(off_x + tx, off_y + ty).0;
            let af = a as f32 / 255.0;
            let inv = 1.0 - af;
            let blended = Rgba([
                (r as f32 * af + dst[0] as f32 * inv)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (g as f32 * af + dst[1] as f32 * inv)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (b as f32 * af + dst[2] as f32 * inv)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                255,
            ]);
            canvas.put_pixel(off_x + tx, off_y + ty, blended);
        }
    }

    let (encoded_png, _) = encode_image(
        &canvas,
        EncodeOptions {
            format: OutputFormat::Png,
            jpeg_quality: 92,
            target_max_bytes: None,
        },
    )?;

    Ok(ContactSheetOutput {
        image: canvas,
        encoded_png,
        tiles: images.len(),
        columns: cols,
        rows,
    })
}
