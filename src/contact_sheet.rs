use image::{GenericImageView, RgbImage, Rgba, RgbaImage, imageops::FilterType};

use crate::error::{PixelPatchError, Result};
use crate::ops::{EncodeOptions, MAX_DECODE_PIXELS, OutputFormat, encode_image};
use crate::outputs::diagnostic_path;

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
                diagnostic_path(path)
            ),
        })
    }
}

fn max_thumb_for_tile(tile_size: u32) -> u32 {
    let clamped = tile_size.clamp(64, 1024);
    let inner_pad = (clamped / 18).max(8);
    clamped.saturating_sub(inner_pad * 2).max(16)
}

/// Supply opaque alpha on demand, keeping the same four-channel resize math
/// without expanding the full source to RGBA.
struct OpaqueRgb<'a>(&'a RgbImage);

impl GenericImageView for OpaqueRgb<'_> {
    type Pixel = Rgba<u8>;

    fn dimensions(&self) -> (u32, u32) {
        self.0.dimensions()
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let [r, g, b] = self.0.get_pixel(x, y).0;
        Rgba([r, g, b, 255])
    }
}

/// Downscales one RGBA image into a contact-sheet tile thumbnail so callers can
/// immediately drop the full-resolution image buffer while collecting tiles.
pub fn prepare_contact_sheet_tile(src: &RgbaImage, tile_size: u32) -> ContactSheetTile {
    prepare_tile(src, tile_size)
}

fn prepare_tile(src: &impl GenericImageView<Pixel = Rgba<u8>>, tile_size: u32) -> ContactSheetTile {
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
    let mut sheet = ContactSheetBuilder::new(options, tiles.len())?;
    for tile in tiles {
        sheet.draw_tile(tile);
    }
    sheet.finish()
}

/// A bounded canvas for images arriving in order. The batch knows only an
/// upper bound until corrupt outputs and failed inputs have been excluded.
pub struct ContactSheetBuilder {
    canvas: RgbaImage,
    background: Rgba<u8>,
    tile_size: u32,
    padding: u32,
    columns: u32,
    capacity: usize,
    count: usize,
}

impl ContactSheetBuilder {
    pub fn new(options: &ContactSheetOptions, count: usize) -> Result<Self> {
        if count == 0 {
            return Err(PixelPatchError::InvalidParameter {
                name: "contact_sheet",
                reason: "at least one image is required to build a contact sheet".into(),
            });
        }

        let tile_size = options.tile_size.clamp(64, 1024);
        let padding = options.padding.clamp(4, 64);
        let tile_count = u32::try_from(count).map_err(|_| PixelPatchError::InvalidParameter {
            name: "contact_sheet",
            reason: "too many tiles to build a contact sheet".into(),
        })?;
        let cols = options.columns.clamp(1, 8).min(tile_count);
        let rows = tile_count.div_ceil(cols);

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

        Ok(Self {
            canvas: RgbaImage::new(sheet_w, sheet_h),
            background: Rgba(options.background),
            tile_size,
            padding,
            columns: cols,
            capacity: count,
            count: 0,
        })
    }

    /// Draws one image, ignoring candidates beyond the allotted capacity.
    pub fn add_image(&mut self, image: &RgbaImage) {
        self.add_view(image);
    }

    /// Draws an opaque RGB source directly from its decoded pixels.
    pub fn add_rgb_image(&mut self, image: &RgbImage) {
        self.add_view(&OpaqueRgb(image));
    }

    fn add_view(&mut self, image: &impl GenericImageView<Pixel = Rgba<u8>>) {
        if self.count < self.capacity {
            self.draw_tile(&prepare_tile(image, self.tile_size));
        }
    }

    fn draw_tile(&mut self, tile: &ContactSheetTile) {
        let idx = self.count;
        self.count += 1;
        let tile_size = self.tile_size;
        let padding = self.padding;
        let cols = self.columns;
        let canvas = &mut self.canvas;
        let card_bg = Rgba([255, 255, 255, 255]);
        let border = Rgba([229, 231, 235, 255]);
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let cell_x = padding + col * (tile_size + padding);
        let cell_y = padding + row * (tile_size + padding);

        // Initialize only rows that receive a tile. The first row also
        // includes the top padding, and every row includes its bottom padding.
        if col == 0 {
            let start = if row == 0 { 0 } else { cell_y };
            let end = cell_y + tile_size + padding;
            let stride = canvas.width() as usize * 4;
            let pixels = &mut canvas.as_mut()[start as usize * stride..end as usize * stride];
            pixels.as_chunks_mut::<4>().0.fill(self.background.0);
        }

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
            return;
        };
        let resized_fallback;
        let thumb = if tile.tile_size == tile_size {
            raw_thumb
        } else {
            resized_fallback = prepare_contact_sheet_tile(raw_thumb, tile_size);
            match resized_fallback.thumb.as_ref() {
                Some(img) => img,
                None => return,
            }
        };

        let (tw, th) = thumb.dimensions();
        let off_x = cell_x + (tile_size.saturating_sub(tw)) / 2;
        let off_y = cell_y + (tile_size.saturating_sub(th)) / 2;

        // Alpha-blend thumbnail onto the white studio cell.
        for (tx, ty, px) in thumb.enumerate_pixels() {
            let [r, g, b, a] = px.0;
            if a == 255 {
                canvas.put_pixel(off_x + tx, off_y + ty, *px);
                continue;
            }
            if a == 0 {
                continue;
            }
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

    pub fn finish(self) -> Result<ContactSheetOutput> {
        let count = self.count;
        if count == 0 {
            return Err(PixelPatchError::InvalidParameter {
                name: "contact_sheet",
                reason: "at least one image is required to build a contact sheet".into(),
            });
        }
        let cols = self.columns.min(count as u32);
        let rows = (count as u32).div_ceil(cols);
        let mut canvas = self.canvas;
        // With fewer successful candidates, only the unused right and bottom
        // edges are outside the final grid. Keep a full padding strip.
        let width = self.padding + cols * (self.tile_size + self.padding);
        let height = self.padding + rows * (self.tile_size + self.padding);
        if canvas.width() != width {
            // Fewer tiles than columns fit on one row.
            canvas = image::imageops::crop_imm(&canvas, 0, 0, width, height).to_image();
        } else if canvas.height() != height {
            // Drop unused rows without copying the populated canvas.
            let mut pixels = canvas.into_raw();
            pixels.truncate(width as usize * height as usize * 4);
            canvas = RgbaImage::from_raw(width, height, pixels).expect("complete cropped rows");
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
            tiles: count,
            columns: cols,
            rows,
        })
    }
}

/// Builds a deterministic studio contact sheet PNG from a slice of RGBA images.
pub fn build_contact_sheet(
    images: &[RgbaImage],
    options: &ContactSheetOptions,
) -> Result<ContactSheetOutput> {
    let mut sheet = ContactSheetBuilder::new(options, images.len())?;
    for image in images {
        sheet.add_image(image);
    }
    sheet.finish()
}

mod batch_png;
pub(crate) use batch_png::BatchSheet;
