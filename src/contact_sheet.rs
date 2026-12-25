use image::{Rgba, RgbaImage, imageops::FilterType};

use crate::error::{PixelPatchError, Result};
use crate::ops::{EncodeOptions, MAX_DECODE_PIXELS, OutputFormat, encode_image};

/// Maximum number of tiles rendered into a single CLI contact sheet.
/// Covers large production batches (e.g., 50–250 SKUs) while keeping canvas
/// size and memory bounded.
pub const MAX_CONTACT_SHEET_TILES: usize = 256;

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
    pub const BATCH_TILE_SIZE: u32 = 240;

    /// Shared layout used by both CLI `batch --contact-sheet` and Studio `/api/batch`
    /// so batch contact sheets match byte for byte across surfaces.
    pub fn for_batch(tile_count: usize) -> Self {
        Self {
            columns: tile_count.clamp(1, 4) as u32,
            tile_size: Self::BATCH_TILE_SIZE,
            padding: 16,
            ..Self::default()
        }
    }
}

/// Pre-scaled thumbnail ready to be composited into a contact sheet without
/// keeping full-resolution source images resident in memory during a batch.
#[derive(Debug, Clone)]
pub struct ContactSheetTile {
    thumb: Option<RgbaImage>,
    tile_size: u32,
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

fn max_thumb_for_tile(tile_size: u32) -> u32 {
    let clamped = tile_size.clamp(64, 1024);
    let inner_pad = (clamped / 18).max(8);
    clamped.saturating_sub(inner_pad * 2).max(16)
}

/// Downscales one RGBA image into a contact-sheet tile thumbnail so callers can
/// immediately drop the full-resolution image buffer while collecting tiles.
pub fn prepare_contact_sheet_tile(src: &RgbaImage, tile_size: u32) -> ContactSheetTile {
    let clamped_tile = tile_size.clamp(64, 1024);
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 {
        return ContactSheetTile {
            thumb: None,
            tile_size: clamped_tile,
        };
    }
    let max_thumb = max_thumb_for_tile(clamped_tile);
    let scale = (max_thumb as f64 / sw as f64).min(max_thumb as f64 / sh as f64);
    let tw = ((sw as f64 * scale).round() as u32).clamp(1, max_thumb);
    let th = ((sh as f64 * scale).round() as u32).clamp(1, max_thumb);
    let filter = if tw < sw || th < sh {
        FilterType::Lanczos3
    } else {
        FilterType::CatmullRom
    };
    let thumb = image::imageops::resize(src, tw, th, filter);
    ContactSheetTile {
        thumb: Some(thumb),
        tile_size: clamped_tile,
    }
}

/// Builds a deterministic studio contact sheet PNG from pre-scaled tiles.
pub fn build_contact_sheet_from_tiles(
    tiles: &[ContactSheetTile],
    options: &ContactSheetOptions,
) -> Result<ContactSheetOutput> {
    if tiles.is_empty() {
        return Err(PixelPatchError::InvalidParameter {
            name: "contact_sheet",
            reason: "at least one image is required to build a contact sheet".into(),
        });
    }

    let tile_size = options.tile_size.clamp(64, 1024);
    let padding = options.padding.clamp(4, 64);
    let cols = options.columns.clamp(1, 8).min(tiles.len() as u32);
    let rows = (tiles.len() as u32).div_ceil(cols);

    let sheet_w_u64 =
        u64::from(cols) * u64::from(tile_size) + u64::from(cols + 1) * u64::from(padding);
    let sheet_h_u64 =
        u64::from(rows) * u64::from(tile_size) + u64::from(rows + 1) * u64::from(padding);
    let total_pixels = sheet_w_u64.saturating_mul(sheet_h_u64);
    if total_pixels > MAX_DECODE_PIXELS
        || sheet_w_u64 > u64::from(u32::MAX)
        || sheet_h_u64 > u64::from(u32::MAX)
    {
        return Err(PixelPatchError::InvalidParameter {
            name: "contact_sheet",
            reason: format!(
                "contact sheet dimensions {sheet_w_u64}x{sheet_h_u64} ({} MP) exceed the {} MP safety limit; reduce --tile-size or image count",
                total_pixels.div_ceil(1_000_000),
                MAX_DECODE_PIXELS / 1_000_000
            ),
        });
    }
    let sheet_w = sheet_w_u64 as u32;
    let sheet_h = sheet_h_u64 as u32;

    let bg = Rgba(options.background);
    let card_bg = Rgba([255, 255, 255, 255]);
    let border = Rgba([229, 231, 235, 255]); // #E5E7EB hairline

    let mut canvas = RgbaImage::from_pixel(sheet_w, sheet_h, bg);

    for (idx, tile) in tiles.iter().enumerate() {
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

        let Some(ref raw_thumb) = tile.thumb else {
            continue;
        };
        let resized_fallback;
        let thumb = if tile.tile_size == tile_size {
            raw_thumb
        } else {
            resized_fallback = prepare_contact_sheet_tile(raw_thumb, tile_size);
            match resized_fallback.thumb.as_ref() {
                Some(img) => img,
                None => continue,
            }
        };

        let (tw, th) = thumb.dimensions();
        let off_x = cell_x + (tile_size.saturating_sub(tw)) / 2;
        let off_y = cell_y + (tile_size.saturating_sub(th)) / 2;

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
        tiles: tiles.len(),
        columns: cols,
        rows,
    })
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
    let tiles: Vec<ContactSheetTile> = images
        .iter()
        .map(|img| prepare_contact_sheet_tile(img, options.tile_size))
        .collect();
    build_contact_sheet_from_tiles(&tiles, options)
}
