use image::{RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageStats {
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub has_alpha: bool,
    pub mean_luminance: f64,
    pub luminance_std: f64,
    pub mean_saturation: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonMetrics {
    pub same_dimensions: bool,
    pub identical_pixels: bool,
    pub mae: Option<f64>,
    pub rmse: Option<f64>,
    pub psnr_db: Option<f64>,
    /// Structural/tonal perceptual similarity score in [0.0, 1.0].
    pub perceptual_similarity: f64,
    pub byte_delta: i64,
    pub byte_delta_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepTiming {
    pub op: String,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessReport {
    pub before: ImageStats,
    pub after: ImageStats,
    pub comparison: ComparisonMetrics,
    pub applied_operations: Vec<StepTiming>,
    pub total_duration_ms: f64,
    pub metadata_stripped: bool,
    pub alpha_preserved: bool,
    pub output_format: String,
    /// Effective pixel upscale ratio applied to image content (accounting for crop, pad_square, and target-KB downscaling).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_scale_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub fn compute_image_stats(img: &RgbaImage, encoded_bytes: usize) -> ImageStats {
    let (width, height) = img.dimensions();
    let total_pixels = (width as usize) * (height as usize);
    if total_pixels == 0 {
        return ImageStats {
            width,
            height,
            bytes: encoded_bytes,
            has_alpha: false,
            mean_luminance: 0.0,
            luminance_std: 0.0,
            mean_saturation: 0.0,
        };
    }

    let mut has_alpha = false;
    let mut visible_count: f64 = 0.0;
    let mut lum_sum: f64 = 0.0;
    let mut lum_sq_sum: f64 = 0.0;
    let mut sat_sum: f64 = 0.0;

    for px in img.pixels() {
        let [r, g, b, a] = px.0;
        if a < 255 {
            has_alpha = true;
        }
        if a == 0 {
            continue;
        }
        let rf = r as f64 / 255.0;
        let gf = g as f64 / 255.0;
        let bf = b as f64 / 255.0;

        let lum = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        let max_c = rf.max(gf).max(bf);
        let min_c = rf.min(gf).min(bf);
        let sat = if max_c > 1e-6 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };

        visible_count += 1.0;
        lum_sum += lum;
        lum_sq_sum += lum * lum;
        sat_sum += sat;
    }

    let (mean_lum, lum_std, mean_sat) = if visible_count > 0.0 {
        let mean = lum_sum / visible_count;
        let var = (lum_sq_sum / visible_count - mean * mean).max(0.0);
        (mean, var.sqrt(), sat_sum / visible_count)
    } else {
        (0.0, 0.0, 0.0)
    };

    ImageStats {
        width,
        height,
        bytes: encoded_bytes,
        has_alpha,
        mean_luminance: round4(mean_lum),
        luminance_std: round4(lum_std),
        mean_saturation: round4(mean_sat),
    }
}

pub(crate) fn byte_delta_percent(before_bytes: usize, after_bytes: usize) -> f64 {
    if before_bytes == 0 {
        return 0.0;
    }
    let delta = after_bytes as i64 - before_bytes as i64;
    round2((delta as f64 / before_bytes as f64) * 100.0)
}

pub fn compare_images(
    before: &RgbaImage,
    before_bytes: usize,
    after: &RgbaImage,
    after_bytes: usize,
) -> ComparisonMetrics {
    let same_dimensions = before.dimensions() == after.dimensions();
    let byte_delta = after_bytes as i64 - before_bytes as i64;
    let byte_delta_percent = byte_delta_percent(before_bytes, after_bytes);

    if same_dimensions {
        let mut abs_sum: f64 = 0.0;
        let mut sq_sum: f64 = 0.0;
        let mut count: f64 = 0.0;
        let mut identical = true;

        for (p1, p2) in before.pixels().zip(after.pixels()) {
            if p1.0 != p2.0 {
                identical = false;
            }
            for c in 0..4 {
                let d = (p1.0[c] as f64) - (p2.0[c] as f64);
                abs_sum += d.abs();
                sq_sum += d * d;
                count += 1.0;
            }
        }

        let mae = if count > 0.0 { abs_sum / count } else { 0.0 };
        let mse = if count > 0.0 { sq_sum / count } else { 0.0 };
        let rmse = mse.sqrt();
        let psnr_db = if mse <= 1e-12 {
            None
        } else {
            Some(round2(10.0 * ((255.0_f64 * 255.0) / mse).log10()))
        };

        let perceptual_similarity = if identical {
            1.0
        } else {
            compute_ssim_like(before, after)
        };

        ComparisonMetrics {
            same_dimensions: true,
            identical_pixels: identical,
            mae: Some(round4(mae)),
            rmse: Some(round4(rmse)),
            psnr_db,
            perceptual_similarity: round4(perceptual_similarity),
            byte_delta,
            byte_delta_percent,
        }
    } else {
        // Resize both to a small common thumbnail to provide a meaningful structural comparison.
        let thumb_w = 128;
        let thumb_h = 128;
        let a_thumb = image::imageops::resize(before, thumb_w, thumb_h, FilterType::Triangle);
        let b_thumb = image::imageops::resize(after, thumb_w, thumb_h, FilterType::Triangle);
        let perceptual_similarity = compute_ssim_like(&a_thumb, &b_thumb);

        ComparisonMetrics {
            same_dimensions: false,
            identical_pixels: false,
            mae: None,
            rmse: None,
            psnr_db: None,
            perceptual_similarity: round4(perceptual_similarity),
            byte_delta,
            byte_delta_percent,
        }
    }
}

/// Computes a fast multi-block luminance SSIM score in [0.0, 1.0] on images up to 256px wide.
fn compute_ssim_like(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let (w, h) = a.dimensions();
    if w == 0 || h == 0 || b.dimensions() != (w, h) {
        return 0.0;
    }

    let max_dim = 256;
    let (img_a, img_b) = if w > max_dim || h > max_dim {
        let scale = (max_dim as f64) / (w.max(h) as f64);
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        (
            image::imageops::resize(a, nw, nh, FilterType::Triangle),
            image::imageops::resize(b, nw, nh, FilterType::Triangle),
        )
    } else {
        (a.clone(), b.clone())
    };

    let (sw, sh) = img_a.dimensions();
    let block = 8u32;
    let c1 = (0.01_f64 * 255.0).powi(2);
    let c2 = (0.03_f64 * 255.0).powi(2);

    let mut ssim_total = 0.0;
    let mut blocks = 0.0;

    let mut y0 = 0;
    while y0 < sh {
        let y1 = (y0 + block).min(sh);
        let mut x0 = 0;
        while x0 < sw {
            let x1 = (x0 + block).min(sw);
            let mut n = 0.0;
            let mut sum_x = 0.0;
            let mut sum_y = 0.0;
            let mut sum_xx = 0.0;
            let mut sum_yy = 0.0;
            let mut sum_xy = 0.0;

            for y in y0..y1 {
                for x in x0..x1 {
                    let pa = img_a.get_pixel(x, y).0;
                    let pb = img_b.get_pixel(x, y).0;
                    let la = 0.2126 * pa[0] as f64 + 0.7152 * pa[1] as f64 + 0.0722 * pa[2] as f64;
                    let lb = 0.2126 * pb[0] as f64 + 0.7152 * pb[1] as f64 + 0.0722 * pb[2] as f64;
                    sum_x += la;
                    sum_y += lb;
                    sum_xx += la * la;
                    sum_yy += lb * lb;
                    sum_xy += la * lb;
                    n += 1.0;
                }
            }

            if n > 0.0 {
                let mu_x = sum_x / n;
                let mu_y = sum_y / n;
                let var_x = (sum_xx / n - mu_x * mu_x).max(0.0);
                let var_y = (sum_yy / n - mu_y * mu_y).max(0.0);
                let cov_xy = sum_xy / n - mu_x * mu_y;

                let num = (2.0 * mu_x * mu_y + c1) * (2.0 * cov_xy + c2);
                let den = (mu_x * mu_x + mu_y * mu_y + c1) * (var_x + var_y + c2);
                let ssim = if den > 1e-12 {
                    (num / den).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                ssim_total += ssim;
                blocks += 1.0;
            }

            x0 += block;
        }
        y0 += block;
    }

    if blocks > 0.0 {
        (ssim_total / blocks).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
