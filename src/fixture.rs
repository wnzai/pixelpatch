use image::{Rgba, RgbaImage};

use crate::error::{PixelPatchError, Result};
use crate::ops::{EncodeOptions, OutputFormat, encode_image};

pub const MIN_SAMPLE_DIM: u32 = 16;
pub const MAX_SAMPLE_DIM: u32 = 8_192;

/// Generates a deterministic, studio-style slightly underexposed sample photograph
/// at the exact requested dimensions (minimum 1x1).
pub fn generate_sample_photo(width: u32, height: u32) -> RgbaImage {
    let w = width.max(1);
    let h = height.max(1);
    let mut img = RgbaImage::new(w, h);

    let cx = w as f32 * 0.44;
    let cy = h as f32 * 0.50;
    let sphere_r = ((w.min(h) as f32) * 0.27).max(1.0);

    let card_x0 = (w as f32 * 0.72) as u32;
    let card_x1 = (w as f32 * 0.91) as u32;
    let card_y0 = (h as f32 * 0.16) as u32;
    let card_y1 = (h as f32 * 0.84) as u32;

    let swatches: [[f32; 3]; 5] = [
        [176.0, 74.0, 68.0],   // muted terracotta red
        [182.0, 136.0, 72.0],  // muted ochre
        [78.0, 134.0, 102.0],  // studio sage
        [68.0, 114.0, 158.0],  // slate cobalt
        [136.0, 142.0, 150.0], // neutral mid-gray
    ];

    for y in 0..h {
        let ny = y as f32 / h as f32;
        for x in 0..w {
            let nx = x as f32 / w as f32;

            // Slightly underexposed cool studio cyclorama backdrop with subtle floor horizon.
            let horizon = 0.74;
            let vignette = 1.0 - 0.34 * ((nx - 0.5).powi(2) + (ny - 0.5).powi(2));
            let base = if ny < horizon {
                let t = ny / horizon;
                [
                    (124.0 + 34.0 * (1.0 - t)) * vignette,
                    (129.0 + 35.0 * (1.0 - t)) * vignette,
                    (138.0 + 36.0 * (1.0 - t)) * vignette,
                ]
            } else {
                let t = (ny - horizon) / (1.0 - horizon);
                [
                    (104.0 - 24.0 * t) * vignette,
                    (108.0 - 24.0 * t) * vignette,
                    (116.0 - 22.0 * t) * vignette,
                ]
            };

            let mut rgb = base;

            // Soft contact shadow below the studio sphere.
            let sx = (x as f32 - (cx + sphere_r * 0.12)) / (sphere_r * 1.12);
            let sy = (y as f32 - (cy + sphere_r * 0.96)) / (sphere_r * 0.24);
            let shadow_d = sx * sx + sy * sy;
            if shadow_d < 1.0 {
                let factor = 0.52 + 0.48 * shadow_d;
                rgb[0] *= factor;
                rgb[1] *= factor;
                rgb[2] *= factor;
            }

            // Sculptural anodized aluminum sphere with directional studio softbox lighting.
            let dx = (x as f32 - cx) / sphere_r;
            let dy = (y as f32 - cy) / sphere_r;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq <= 1.0 {
                let dz = (1.0 - dist_sq).sqrt();
                // Key light from top-left-front.
                let lx = -0.45f32;
                let ly = -0.52f32;
                let lz = 0.72f32;
                let ndl = (dx * lx + dy * ly + dz * lz).max(0.0);

                // Specular lobe (Blinn-Phong).
                let hx = lx;
                let hy = ly;
                let hz = lz + 1.0;
                let hlen = (hx * hx + hy * hy + hz * hz).sqrt();
                let ndh = ((dx * hx + dy * hy + dz * hz) / hlen).max(0.0);
                let spec = ndh.powf(28.0) * 86.0;

                // Cool rim fill on the bottom-right edge.
                let rim = (1.0 - dz).powf(2.2) * 28.0;

                let albedo = [152.0f32, 158.0, 168.0];
                let shade = 0.24 + 0.76 * ndl;
                rgb = [
                    albedo[0] * shade + spec + rim * 0.75,
                    albedo[1] * shade + spec + rim * 0.85,
                    albedo[2] * shade + spec + rim,
                ];
            }

            // Precision studio calibration card on the right (color swatches + sharpness stripes).
            if x >= card_x0 && x < card_x1 && y >= card_y0 && y < card_y1 {
                let cw = (card_x1 - card_x0).max(1);
                let ch = (card_y1 - card_y0).max(1);
                let rx = x - card_x0;
                let ry = y - card_y0;
                let pad = (cw / 10).clamp(1, (cw.min(ch) / 3).max(1));

                rgb = [34.0, 36.0, 40.0];

                if rx >= pad
                    && rx < cw.saturating_sub(pad)
                    && ry >= pad
                    && ry < ch.saturating_sub(pad)
                {
                    let inner_h = ch.saturating_sub(2 * pad).max(1);
                    let rel_y = ry - pad;
                    let swatch_zone = (inner_h * 72) / 100;

                    if rel_y < swatch_zone {
                        let idx = ((rel_y * swatches.len() as u32) / swatch_zone.max(1))
                            .min((swatches.len() - 1) as u32)
                            as usize;
                        let cell_h = (swatch_zone / swatches.len() as u32).max(1);
                        let local_y = rel_y % cell_h;
                        if cell_h <= 4 || (local_y >= 1 && local_y + 1 < cell_h) {
                            rgb = swatches[idx];
                        }
                    } else {
                        // High-frequency resolution stripes for verifying sharpening.
                        let stripe = (rx / 2).is_multiple_of(2);
                        let v = if stripe { 196.0 } else { 54.0 };
                        rgb = [v, v, v];
                    }
                }
            }

            img.put_pixel(
                x,
                y,
                Rgba([
                    rgb[0].round().clamp(0.0, 255.0) as u8,
                    rgb[1].round().clamp(0.0, 255.0) as u8,
                    rgb[2].round().clamp(0.0, 255.0) as u8,
                    255,
                ]),
            );
        }
    }

    img
}

/// Generates a compact deterministic RGBA image containing transparent, semi-transparent,
/// and opaque pixels for alpha-preservation verification.
pub fn generate_alpha_fixture(width: u32, height: u32) -> RgbaImage {
    let w = width.max(1);
    let h = height.max(1);
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let alpha = if x < w / 4 && y < h / 4 {
                0
            } else if x >= (3 * w) / 4 && y >= (3 * h) / 4 {
                128
            } else {
                255
            };
            let r = ((x * 220) / w.max(1)) as u8 + 20;
            let g = ((y * 200) / h.max(1)) as u8 + 25;
            let b = 150u8;
            img.put_pixel(x, y, Rgba([r, g, b, alpha]));
        }
    }
    img
}

pub fn generate_sample_png_bytes(width: u32, height: u32) -> Result<Vec<u8>> {
    if !(MIN_SAMPLE_DIM..=MAX_SAMPLE_DIM).contains(&width)
        || !(MIN_SAMPLE_DIM..=MAX_SAMPLE_DIM).contains(&height)
    {
        return Err(PixelPatchError::InvalidParameter {
            name: "sample",
            reason: format!(
                "width and height must be in [{MIN_SAMPLE_DIM}, {MAX_SAMPLE_DIM}], got {width}x{height}"
            ),
        });
    }
    let img = generate_sample_photo(width, height);
    let (bytes, _) = encode_image(
        &img,
        EncodeOptions {
            format: OutputFormat::Png,
            jpeg_quality: 92,
            target_max_bytes: None,
        },
    )?;
    Ok(bytes)
}
