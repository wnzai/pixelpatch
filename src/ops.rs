use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

use image::{
    ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, Rgb, RgbImage, Rgba,
    RgbaImage,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
    imageops::FilterType,
    metadata::Orientation,
};
use serde::{Deserialize, Serialize};

use crate::error::{PixelPatchError, Result};
use crate::metrics::{ProcessReport, StepTiming, compare_images, compute_image_stats};
use crate::recipe::{Operation, Recipe, ResizeFit};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
}

impl OutputFormat {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Ok(Self::Jpeg),
            "webp" => Ok(Self::Webp),
            other => Err(PixelPatchError::UnsupportedFormat(other.to_string())),
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        Self::parse(ext).ok()
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Webp => "webp",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EncodeOptions {
    pub format: OutputFormat,
    pub jpeg_quality: u8,
    /// Optional target maximum file size in bytes (pure-Rust quality search + downscale if needed).
    pub target_max_bytes: Option<usize>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            format: OutputFormat::Png,
            jpeg_quality: 90,
            target_max_bytes: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessedImage {
    pub image: RgbaImage,
    pub encoded: Vec<u8>,
    pub format: OutputFormat,
    pub report: ProcessReport,
}

/// Largest pixel count PixelPatch decodes. A 200 MP phone photo
/// (16320x12240) or a wide panorama still fits; a tiny compressed PNG that
/// declares 20000x20000 is rejected before it can allocate gigabytes.
pub const MAX_DECODE_PIXELS: u64 = 200_000_000;

fn check_decode_dimensions((width, height): (u32, u32)) -> Result<()> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_DECODE_PIXELS {
        return Err(PixelPatchError::InvalidParameter {
            name: "input",
            reason: format!(
                "image is {width}x{height} ({} MP); PixelPatch decodes at most {} MP. Downscale it first",
                pixels.div_ceil(1_000_000),
                MAX_DECODE_PIXELS / 1_000_000
            ),
        });
    }
    Ok(())
}

pub fn decode_rgba(bytes: &[u8]) -> Result<(RgbaImage, Option<ImageFormat>)> {
    let (image, format) = decode_image(bytes)?;
    Ok((image.into_rgba8(), format))
}

// image 0.25.9 guesses from at most 16 bytes. Our ISO-BMFF check below
// scans farther, including compatible brands ending at byte 64.
pub(crate) const IMAGE_PROBE_BYTES: usize = 64;

pub(crate) fn probe_image(bytes: &[u8]) -> Result<image::ImageReader<Cursor<&[u8]>>> {
    if bytes.is_empty() {
        return Err(PixelPatchError::InvalidParameter {
            name: "input",
            reason: "image file is empty (0 bytes)".into(),
        });
    }
    if let Some(kind) = sniff_unsupported_container(bytes) {
        return Err(PixelPatchError::InvalidParameter {
            name: "input",
            reason: unsupported_container_message(kind),
        });
    }
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(PixelPatchError::from)?;
    if reader.format().is_none() {
        return Err(PixelPatchError::InvalidParameter {
            name: "input",
            reason: "not a recognized image (supported inputs: PNG, JPEG, WebP, BMP, GIF)".into(),
        });
    }
    Ok(reader)
}

/// Decode and apply orientation while retaining the decoder's pixel format.
pub fn decode_image(bytes: &[u8]) -> Result<(DynamicImage, Option<ImageFormat>)> {
    let reader = probe_image(bytes)?;
    let guessed = reader.format();
    let mut decoder = reader.into_decoder()?;
    check_decode_dimensions(decoder.dimensions())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut dyn_img = DynamicImage::from_decoder(decoder)?;
    if orientation != Orientation::NoTransforms {
        dyn_img.apply_orientation(orientation);
    }
    Ok((dyn_img, guessed))
}

/// Human-readable reason for a known-but-unsupported container, shared by the
/// CLI, batch, audit and Studio so every surface explains HEIC the same way.
pub fn unsupported_container_message(kind: &str) -> String {
    format!(
        "{kind} images are not supported (PixelPatch decodes PNG, JPEG, WebP, BMP and GIF). \
         Convert it to JPEG first, e.g. on macOS `sips -s format jpeg in.heic --out in.jpg`, \
         or set iPhone Settings > Camera > Formats to Most Compatible"
    )
}

/// Returns the container name if `path` has a HEIC/HEIF/AVIF extension.
pub fn unsupported_camera_extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "heic" | "heif" | "hif" => Some("HEIC/HEIF"),
        "avif" => Some("AVIF"),
        _ => None,
    }
}

/// Detects ISO-BMFF image containers (HEIC/HEIF/AVIF) by their `ftyp` brand,
/// so a renamed `photo.jpg` that is really HEIC gets a clear error.
pub fn sniff_unsupported_container(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let box_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let end = box_len.clamp(12, bytes.len().min(IMAGE_PROBE_BYTES));
    let mut brands = vec![&bytes[8..12]];
    let mut i = 16;
    while i + 4 <= end {
        brands.push(&bytes[i..i + 4]);
        i += 4;
    }
    let has = |set: &[&[u8; 4]]| brands.iter().any(|b| set.iter().any(|s| *b == &s[..]));
    if has(&[b"avif", b"avis"]) {
        Some("AVIF")
    } else if has(&[
        b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1",
    ]) {
        Some("HEIC/HEIF")
    } else {
        None
    }
}

/// Detects whether the encoded image bytes contain a multi-frame animation (GIF or WebP).
pub fn is_animated_image(bytes: &[u8], format: Option<ImageFormat>) -> bool {
    match format {
        Some(ImageFormat::WebP) => is_animated_webp(bytes),
        Some(ImageFormat::Gif) => is_animated_gif(bytes),
        _ => false,
    }
}

fn is_animated_webp(bytes: &[u8]) -> bool {
    image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
        .is_ok_and(|decoder| decoder.has_animation())
}

fn is_animated_gif(bytes: &[u8]) -> bool {
    if bytes.len() < 14 || (&bytes[..6] != b"GIF87a" && &bytes[..6] != b"GIF89a") {
        return false;
    }
    let packed = bytes[10];
    let mut pos = 13usize;
    if (packed & 0x80) != 0 {
        let gct_size = 3usize * (1usize << ((packed & 0x07) + 1));
        pos = pos.saturating_add(gct_size);
    }
    let mut frames = 0usize;
    while pos < bytes.len() {
        match bytes[pos] {
            0x3B => break, // Trailer
            0x2C => {
                // Image Descriptor
                frames += 1;
                if frames > 1 {
                    return true;
                }
                if pos + 10 > bytes.len() {
                    break;
                }
                let img_packed = bytes[pos + 9];
                pos += 10;
                if (img_packed & 0x80) != 0 {
                    let lct_size = 3usize * (1usize << ((img_packed & 0x07) + 1));
                    pos = pos.saturating_add(lct_size);
                }
                if pos >= bytes.len() {
                    break;
                }
                pos += 1; // LZW minimum code size
                while pos < bytes.len() {
                    let sub_len = bytes[pos] as usize;
                    pos += 1;
                    if sub_len == 0 {
                        break;
                    }
                    pos = pos.saturating_add(sub_len);
                }
            }
            0x21 => {
                // Extension block
                if pos + 2 > bytes.len() {
                    break;
                }
                pos += 2;
                while pos < bytes.len() {
                    let sub_len = bytes[pos] as usize;
                    pos += 1;
                    if sub_len == 0 {
                        break;
                    }
                    pos = pos.saturating_add(sub_len);
                }
            }
            _ => break,
        }
    }
    false
}

pub fn encode_image(img: &RgbaImage, options: EncodeOptions) -> Result<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    match options.format {
        OutputFormat::Png => {
            let encoder = PngEncoder::new(&mut out);
            encoder.write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                ColorType::Rgba8.into(),
            )?;
            Ok((out, true))
        }
        OutputFormat::Webp => {
            let encoder = WebPEncoder::new_lossless(&mut out);
            encoder.encode(
                img.as_raw(),
                img.width(),
                img.height(),
                ColorType::Rgba8.into(),
            )?;
            Ok((out, true))
        }
        OutputFormat::Jpeg => {
            let rgb = flatten_alpha_on_white(img);
            let quality = options.jpeg_quality.clamp(1, 100);
            let mut cursor = Cursor::new(&mut out);
            let encoder = JpegEncoder::new_with_quality(&mut cursor, quality);
            encoder.write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ColorType::Rgb8.into(),
            )?;
            Ok((out, false))
        }
    }
}

fn encode_image_to_budget(
    img: RgbaImage,
    options: EncodeOptions,
) -> Result<(Vec<u8>, RgbaImage, bool)> {
    let Some(max_bytes) = options.target_max_bytes else {
        let (buf, preserved) = encode_image(&img, options)?;
        return Ok((buf, img, preserved));
    };

    if max_bytes == 0 {
        return Err(PixelPatchError::InvalidParameter {
            name: "target_max_bytes",
            reason: "target maximum size must be greater than zero".into(),
        });
    }

    let base_opts = EncodeOptions {
        format: options.format,
        jpeg_quality: options.jpeg_quality.clamp(1, 100),
        target_max_bytes: None,
    };

    let (initial_buf, preserved) = encode_image(&img, base_opts)?;
    if initial_buf.len() <= max_bytes {
        return Ok((initial_buf, img, preserved));
    }

    let jpeg = options.format == OutputFormat::Jpeg;
    if jpeg && let Some(buf) = fit_jpeg_quality(&img, base_opts.jpeg_quality, 20, max_bytes)? {
        return Ok((buf, img, false));
    }

    // Keep reducing until the budget is met or even a single pixel cannot fit.
    let (src_w, src_h) = img.dimensions();
    let mut previous = img.dimensions();
    let mut scale = 1.0_f64;
    while previous != (1, 1) {
        scale *= 0.85;
        let nw = ((src_w as f64 * scale).round() as u32).max(1);
        let nh = ((src_h as f64 * scale).round() as u32).max(1);
        if (nw, nh) == previous {
            continue;
        }
        previous = (nw, nh);
        let scaled = image::imageops::resize(&img, nw, nh, FilterType::Lanczos3);
        if jpeg {
            if let Some(buf) = fit_jpeg_quality(&scaled, base_opts.jpeg_quality, 10, max_bytes)? {
                return Ok((buf, scaled, false));
            }
        } else {
            let (buf, preserved) = encode_image(&scaled, base_opts)?;
            if buf.len() <= max_bytes {
                return Ok((buf, scaled, preserved));
            }
        }
    }
    Err(PixelPatchError::InvalidParameter {
        name: "target_max_bytes",
        reason: format!("cannot encode even a 1x1 image within {max_bytes} bytes"),
    })
}

fn fit_jpeg_quality(
    img: &RgbaImage,
    max_q: u8,
    min_q: u8,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>> {
    let hi_init = max_q.clamp(1, 100);
    let lo_init = min_q.min(hi_init).max(1);

    let (min_buf, _) = encode_image(
        img,
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: lo_init,
            target_max_bytes: None,
        },
    )?;
    if min_buf.len() > max_bytes {
        return Ok(None);
    }

    let mut best = min_buf;
    let mut lo = lo_init;
    let mut hi = hi_init;

    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        if mid == lo_init {
            if lo == hi {
                break;
            }
            lo = mid + 1;
            continue;
        }
        let (buf, _) = encode_image(
            img,
            EncodeOptions {
                format: OutputFormat::Jpeg,
                jpeg_quality: mid,
                target_max_bytes: None,
            },
        )?;
        if buf.len() <= max_bytes {
            best = buf;
            if mid == u8::MAX {
                break;
            }
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }

    Ok(Some(best))
}

pub fn process_bytes(
    input_bytes: &[u8],
    recipe: &Recipe,
    options: EncodeOptions,
) -> Result<ProcessedImage> {
    process_bytes_with_step(input_bytes, recipe, options, &mut 0)
}

/// Record the one-based operation index for CLI diagnostics on failure.
pub(crate) fn process_bytes_with_step(
    input_bytes: &[u8],
    recipe: &Recipe,
    options: EncodeOptions,
    step: &mut usize,
) -> Result<ProcessedImage> {
    recipe.validate()?;
    let started = Instant::now();
    let (before_img, detected_fmt) = decode_rgba(input_bytes)?;
    let animated = is_animated_image(input_bytes, detected_fmt);
    let before_stats = compute_image_stats(&before_img, input_bytes.len());

    let applied = apply_recipe_with_scale(&before_img, recipe, step)?;
    let after_img = applied.image;
    let timings = applied.timings;
    let (mut scale_x, mut scale_y) = applied.scale;
    let pipeline_flattened_alpha = applied.flattened_alpha;

    // If strip_metadata is false, no operations were applied, output matches detected format,
    // and input already fits any requested target_max_bytes, pass original bytes through unchanged.
    let same_container = matches!(
        (detected_fmt, options.format),
        (Some(ImageFormat::Png), OutputFormat::Png)
            | (Some(ImageFormat::Jpeg), OutputFormat::Jpeg)
            | (Some(ImageFormat::WebP), OutputFormat::Webp)
    );
    let passthrough_fits = options
        .target_max_bytes
        .is_none_or(|limit| input_bytes.len() <= limit);

    let (after_w, after_h) = after_img.dimensions();
    let (encoded, final_img, alpha_preserved, metadata_stripped) = if !recipe.strip_metadata
        && recipe.operations.is_empty()
        && same_container
        && passthrough_fits
    {
        (input_bytes.to_vec(), after_img, true, false)
    } else {
        let (buf, encoded_img, preserved_alpha) = encode_image_to_budget(after_img, options)?;
        let (enc_w, enc_h) = encoded_img.dimensions();
        if after_w > 0 && after_h > 0 && (enc_w != after_w || enc_h != after_h) {
            scale_x *= enc_w as f64 / after_w as f64;
            scale_y *= enc_h as f64 / after_h as f64;
        }
        (
            buf,
            encoded_img,
            !before_stats.has_alpha || (preserved_alpha && !pipeline_flattened_alpha),
            true,
        )
    };
    let effective_scale_ratio = Some(round2(scale_x.max(scale_y)));

    // Compare actual JPEG pixels, including compression artifacts and alpha flattening.
    let stats_img = if options.format == OutputFormat::Jpeg && metadata_stripped {
        decode_rgba(&encoded)?.0
    } else {
        final_img
    };

    let after_stats = compute_image_stats(&stats_img, encoded.len());
    let comparison = compare_images(&before_img, input_bytes.len(), &stats_img, encoded.len());
    let total_duration_ms = round2(started.elapsed().as_secs_f64() * 1000.0);

    let mut warnings = Vec::new();
    if animated && metadata_stripped {
        let fmt_label = match detected_fmt {
            Some(ImageFormat::Gif) => "GIF",
            Some(ImageFormat::WebP) => "WebP",
            _ => "image",
        };
        warnings.push(format!(
            "Animated {fmt_label} input detected; only the first frame was processed as a static image."
        ));
    }

    if !recipe.strip_metadata && metadata_stripped {
        warnings.push("Re-encoding removed metadata. Keeping metadata requires an unchanged, same-format pass-through.".into());
    }
    let report = ProcessReport {
        before: before_stats,
        after: after_stats,
        comparison,
        applied_operations: timings,
        total_duration_ms,
        metadata_stripped,
        alpha_preserved,
        output_format: options.format.as_str().to_string(),
        effective_scale_ratio,
        warnings,
    };

    Ok(ProcessedImage {
        image: stats_img,
        encoded,
        format: options.format,
        report,
    })
}

pub fn process_file(
    input_path: &Path,
    output_path: &Path,
    recipe: &Recipe,
    format_override: Option<OutputFormat>,
    jpeg_quality: u8,
) -> Result<ProcessReport> {
    process_file_with_target(
        input_path,
        output_path,
        recipe,
        format_override,
        jpeg_quality,
        None,
    )
}

pub fn process_file_with_target(
    input_path: &Path,
    output_path: &Path,
    recipe: &Recipe,
    format_override: Option<OutputFormat>,
    jpeg_quality: u8,
    target_max_bytes: Option<usize>,
) -> Result<ProcessReport> {
    let result = render_file(
        input_path,
        output_path,
        recipe,
        format_override,
        jpeg_quality,
        target_max_bytes,
    )?;
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| PixelPatchError::path_io("create directory", parent, e))?;
    }
    crate::fsutil::write_atomic(output_path, &result.encoded)
        .map_err(|e| PixelPatchError::path_io("write", output_path, e))?;
    Ok(result.report)
}

pub fn render_file(
    input_path: &Path,
    output_path: &Path,
    recipe: &Recipe,
    format_override: Option<OutputFormat>,
    jpeg_quality: u8,
    target_max_bytes: Option<usize>,
) -> Result<ProcessedImage> {
    render_file_with_step(
        input_path,
        output_path,
        recipe,
        format_override,
        jpeg_quality,
        target_max_bytes,
        &mut 0,
    )
}

/// Record the one-based operation index for CLI diagnostics on failure.
pub fn render_file_with_step(
    input_path: &Path,
    output_path: &Path,
    recipe: &Recipe,
    format_override: Option<OutputFormat>,
    jpeg_quality: u8,
    target_max_bytes: Option<usize>,
    step: &mut usize,
) -> Result<ProcessedImage> {
    let bytes =
        std::fs::read(input_path).map_err(|e| PixelPatchError::path_io("read", input_path, e))?;
    let format = match format_override {
        Some(fmt) => {
            if let Some(ext) = output_path.extension().and_then(|e| e.to_str())
                && !ext.is_empty()
                && OutputFormat::parse(ext)? != fmt
            {
                return Err(PixelPatchError::InvalidParameter {
                    name: "format",
                    reason: format!(
                        "output extension of {} does not match {}",
                        crate::outputs::display_path(output_path),
                        fmt.as_str()
                    ),
                });
            }
            fmt
        }
        None => match output_path.extension().and_then(|e| e.to_str()) {
            Some(ext) if !ext.is_empty() => OutputFormat::parse(ext)?,
            _ => OutputFormat::from_path(input_path).unwrap_or(OutputFormat::Png),
        },
    };

    process_bytes_with_step(
        &bytes,
        recipe,
        EncodeOptions {
            format,
            jpeg_quality,
            target_max_bytes,
        },
        step,
    )
}

struct AppliedRecipe {
    image: RgbaImage,
    timings: Vec<StepTiming>,
    scale: (f64, f64),
    flattened_alpha: bool,
}

pub fn apply_recipe(source: &RgbaImage, recipe: &Recipe) -> Result<(RgbaImage, Vec<StepTiming>)> {
    let applied = apply_recipe_with_scale(source, recipe, &mut 0)?;
    Ok((applied.image, applied.timings))
}

fn apply_recipe_with_scale(
    source: &RgbaImage,
    recipe: &Recipe,
    step: &mut usize,
) -> Result<AppliedRecipe> {
    recipe.validate()?;
    let mut current = source.clone();
    let mut timings = Vec::with_capacity(recipe.operations.len());
    let mut scale_x = 1.0_f64;
    let mut scale_y = 1.0_f64;
    let mut flattened_alpha = false;

    for (index, op) in recipe.operations.iter().enumerate() {
        *step = index + 1;
        if matches!(
            *op,
            Operation::PadSquare {
                background: [_, _, _, 255],
                ..
            }
        ) && current.pixels().any(|px| px.0[3] < 255)
        {
            flattened_alpha = true;
        }
        let t0 = Instant::now();
        let (next, (op_sx, op_sy)) = apply_operation_with_scale(&current, op)?;
        current = next;
        scale_x *= op_sx;
        scale_y *= op_sy;
        timings.push(StepTiming {
            op: op.kind().to_string(),
            duration_ms: round2(t0.elapsed().as_secs_f64() * 1000.0),
        });
    }

    Ok(AppliedRecipe {
        image: current,
        timings,
        scale: (scale_x, scale_y),
        flattened_alpha,
    })
}

pub fn apply_operation(img: &RgbaImage, op: &Operation) -> Result<RgbaImage> {
    let (out, _) = apply_operation_with_scale(img, op)?;
    Ok(out)
}

fn apply_operation_with_scale(img: &RgbaImage, op: &Operation) -> Result<(RgbaImage, (f64, f64))> {
    op.validate()?;
    match *op {
        Operation::Exposure { stops } => Ok((apply_exposure(img, stops), (1.0, 1.0))),
        Operation::Brightness { delta } => Ok((apply_brightness(img, delta), (1.0, 1.0))),
        Operation::Contrast { amount } => Ok((apply_contrast(img, amount), (1.0, 1.0))),
        Operation::Saturation { amount } => Ok((apply_saturation(img, amount), (1.0, 1.0))),
        Operation::Temperature { shift } => Ok((apply_temperature(img, shift), (1.0, 1.0))),
        Operation::Sharpen { amount, radius } => {
            Ok((apply_sharpen(img, amount, radius), (1.0, 1.0)))
        }
        Operation::Grayscale {} => Ok((apply_grayscale(img), (1.0, 1.0))),
        Operation::AutoLevel { clip_percent } => {
            Ok((apply_auto_level(img, clip_percent), (1.0, 1.0)))
        }
        Operation::Resize { width, height, fit } => {
            apply_resize_with_scale(img, width, height, fit)
        }
        Operation::Crop {
            x,
            y,
            width,
            height,
        } => Ok((apply_crop(img, x, y, width, height)?, (1.0, 1.0))),
        Operation::CenterCrop { aspect_w, aspect_h } => {
            Ok((apply_center_crop(img, aspect_w, aspect_h)?, (1.0, 1.0)))
        }
        Operation::PadSquare {
            size,
            padding_percent,
            background,
        } => apply_pad_square_with_scale(img, size, padding_percent, background),
    }
}

fn apply_exposure(img: &RgbaImage, stops: f32) -> RgbaImage {
    let gain = 2.0_f32.powf(stops);
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        let rl = srgb_to_linear(r) * gain;
        let gl = srgb_to_linear(g) * gain;
        let bl = srgb_to_linear(b) * gain;
        px.0 = [
            linear_to_srgb(rl),
            linear_to_srgb(gl),
            linear_to_srgb(bl),
            a,
        ];
    }
    out
}

fn apply_brightness(img: &RgbaImage, delta: f32) -> RgbaImage {
    let offset = delta * 255.0;
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        px.0 = [
            clamp_u8(r as f32 + offset),
            clamp_u8(g as f32 + offset),
            clamp_u8(b as f32 + offset),
            a,
        ];
    }
    out
}

fn apply_contrast(img: &RgbaImage, amount: f32) -> RgbaImage {
    // Smooth perceptual contrast factor: amount in [-1, 1] -> factor in [0.0, ~3.0].
    let factor = if amount >= 0.0 {
        1.0 + amount * 1.5
    } else {
        (1.0 + amount).max(0.0)
    };
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        px.0 = [
            clamp_u8((r as f32 - 127.5) * factor + 127.5),
            clamp_u8((g as f32 - 127.5) * factor + 127.5),
            clamp_u8((b as f32 - 127.5) * factor + 127.5),
            a,
        ];
    }
    out
}

fn apply_saturation(img: &RgbaImage, amount: f32) -> RgbaImage {
    let sat = (1.0 + amount).max(0.0);
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        let rf = r as f32;
        let gf = g as f32;
        let bf = b as f32;
        let luma = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        px.0 = [
            clamp_u8(luma + (rf - luma) * sat),
            clamp_u8(luma + (gf - luma) * sat),
            clamp_u8(luma + (bf - luma) * sat),
            a,
        ];
    }
    out
}

fn apply_temperature(img: &RgbaImage, shift: f32) -> RgbaImage {
    // Warm shifts boost red + gentle green and pull blue; cool does the inverse.
    let r_gain = 1.0 + shift * 0.18;
    let g_gain = 1.0 + shift * 0.03;
    let b_gain = 1.0 - shift * 0.18;

    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        px.0 = [
            clamp_u8(r as f32 * r_gain),
            clamp_u8(g as f32 * g_gain),
            clamp_u8(b as f32 * b_gain),
            a,
        ];
    }
    out
}

fn apply_grayscale(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        let y = clamp_u8(0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32);
        px.0 = [y, y, y, a];
    }
    out
}

fn apply_auto_level(img: &RgbaImage, clip_percent: f32) -> RgbaImage {
    let mut hist = [[0u64; 256]; 3];
    let mut visible = 0u64;

    for px in img.pixels() {
        let [r, g, b, a] = px.0;
        if a == 0 {
            continue;
        }
        hist[0][r as usize] += 1;
        hist[1][g as usize] += 1;
        hist[2][b as usize] += 1;
        visible += 1;
    }

    if visible == 0 {
        return img.clone();
    }

    let clip_frac = (clip_percent as f64 / 100.0).clamp(0.0, 0.25);
    let low_thresh = ((visible as f64) * clip_frac).floor() as u64;
    let high_thresh = ((visible as f64) * (1.0 - clip_frac)).ceil() as u64;

    let mut mins = [0u8; 3];
    let mut maxs = [255u8; 3];

    for ch in 0..3 {
        let mut acc = 0u64;
        for (bin, &count) in hist[ch].iter().enumerate() {
            acc += count;
            if acc > low_thresh {
                mins[ch] = bin as u8;
                break;
            }
        }
        acc = 0;
        for (bin, &count) in hist[ch].iter().enumerate() {
            acc += count;
            if acc >= high_thresh {
                maxs[ch] = bin as u8;
                break;
            }
        }
    }

    let mut out = img.clone();
    for px in out.pixels_mut() {
        let [r, g, b, a] = px.0;
        if a == 0 {
            continue;
        }
        px.0 = [
            stretch_channel(r, mins[0], maxs[0]),
            stretch_channel(g, mins[1], maxs[1]),
            stretch_channel(b, mins[2], maxs[2]),
            a,
        ];
    }
    out
}

fn stretch_channel(v: u8, lo: u8, hi: u8) -> u8 {
    if hi <= lo {
        return v;
    }
    let norm = (v as f32 - lo as f32) / (hi as f32 - lo as f32);
    clamp_u8(norm * 255.0)
}

fn apply_sharpen(img: &RgbaImage, amount: f32, radius: f32) -> RgbaImage {
    if amount <= 1e-4 {
        return img.clone();
    }
    let blurred = gaussian_blur_rgb(img, radius);
    let mut out = img.clone();

    for (orig, blur) in out.pixels_mut().zip(blurred.pixels()) {
        let [r, g, b, a] = orig.0;
        if a == 0 {
            continue;
        }
        let [br, bg, bb, _] = blur.0;
        orig.0 = [
            clamp_u8(r as f32 + amount * (r as f32 - br as f32)),
            clamp_u8(g as f32 + amount * (g as f32 - bg as f32)),
            clamp_u8(b as f32 + amount * (b as f32 - bb as f32)),
            a,
        ];
    }
    out
}

fn gaussian_blur_rgb(img: &RgbaImage, sigma: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }

    let radius = (sigma * 2.5).ceil().max(1.0) as i32;
    let mut kernel = Vec::with_capacity((radius * 2 + 1) as usize);
    let denom = 2.0 * sigma * sigma;
    let mut ksum = 0.0f32;
    for i in -radius..=radius {
        let val = (-((i * i) as f32) / denom).exp();
        kernel.push(val);
        ksum += val;
    }
    for k in &mut kernel {
        *k /= ksum;
    }

    // Separable blur. The horizontal pass is alpha-weighted to avoid dark
    // bleeding across transparent edges. Only the `2 * radius + 1` horizontal
    // rows the vertical kernel needs are kept, in a ring buffer, instead of a
    // full-frame f32 copy (16 bytes per pixel, ~800 MB for a 50 MP photo).
    // The arithmetic and its order are unchanged, so output stays bit-identical.
    let src_raw = img.as_raw();
    let w_usize = w as usize;
    let h_usize = h as usize;
    let max_x = w as i32 - 1;
    let max_y = h as i32 - 1;
    let horiz_row = |y: usize, row: &mut [[f32; 4]]| {
        let row_off = y * w_usize;
        for (x, slot) in row.iter_mut().enumerate() {
            let mut r = 0.0f32;
            let mut g = 0.0f32;
            let mut b = 0.0f32;
            let mut wsum = 0.0f32;
            for k in -radius..=radius {
                let sx = (x as i32 + k).clamp(0, max_x) as usize;
                let idx = (row_off + sx) * 4;
                let alpha_w = (src_raw[idx + 3] as f32 * (1.0 / 255.0)).max(0.001);
                let wt = kernel[(k + radius) as usize] * alpha_w;
                r += src_raw[idx] as f32 * wt;
                g += src_raw[idx + 1] as f32 * wt;
                b += src_raw[idx + 2] as f32 * wt;
                wsum += wt;
            }
            let inv = if wsum > 0.0 { 1.0 / wsum } else { 0.0 };
            let orig_a = src_raw[(row_off + x) * 4 + 3] as f32;
            *slot = [r * inv, g * inv, b * inv, orig_a];
        }
    };

    let ring_len = ((radius * 2 + 1) as usize).min(h_usize);
    let mut ring = vec![[0.0f32; 4]; ring_len * w_usize];
    let mut computed_through: Option<usize> = None;

    // Vertical pass.
    let mut out_raw = vec![0u8; w_usize * h_usize * 4];
    for y in 0..h_usize {
        let need = (y as i32 + radius).min(max_y) as usize;
        let first_new = computed_through.map_or(0, |c| c + 1);
        for ry in first_new..=need {
            let slot = (ry % ring_len) * w_usize;
            horiz_row(ry, &mut ring[slot..slot + w_usize]);
        }
        computed_through = Some(need.max(computed_through.unwrap_or(0)));

        let row_off = y * w_usize;
        for x in 0..w_usize {
            let mut r = 0.0f32;
            let mut g = 0.0f32;
            let mut b = 0.0f32;
            let mut wsum = 0.0f32;
            for k in -radius..=radius {
                let sy = (y as i32 + k).clamp(0, max_y) as usize;
                let hpx = ring[(sy % ring_len) * w_usize + x];
                let alpha_w = (hpx[3] * (1.0 / 255.0)).max(0.001);
                let wt = kernel[(k + radius) as usize] * alpha_w;
                r += hpx[0] * wt;
                g += hpx[1] * wt;
                b += hpx[2] * wt;
                wsum += wt;
            }
            let inv = if wsum > 0.0 { 1.0 / wsum } else { 0.0 };
            let out_idx = (row_off + x) * 4;
            out_raw[out_idx] = clamp_u8(r * inv);
            out_raw[out_idx + 1] = clamp_u8(g * inv);
            out_raw[out_idx + 2] = clamp_u8(b * inv);
            out_raw[out_idx + 3] = src_raw[out_idx + 3];
        }
    }

    RgbaImage::from_raw(w, h, out_raw).unwrap_or_else(|| img.clone())
}

/// Recover the scale of the content from geometry alone. Cropping changes
/// the frame without scaling pixels. Padding scales only the inner image.
pub(crate) fn scale_for_existing_output(
    source: (u32, u32),
    output: (u32, u32),
    recipe: &Recipe,
) -> Result<f64> {
    let mut dimensions = source;
    let (mut sx, mut sy) = (1.0, 1.0);
    for op in &recipe.operations {
        match *op {
            Operation::Crop {
                x,
                y,
                width,
                height,
            } => {
                check_crop(dimensions, x, y, width, height)?;
                dimensions = (width, height);
            }
            Operation::CenterCrop { aspect_w, aspect_h } => {
                dimensions = center_crop_dimensions(dimensions, aspect_w, aspect_h)?;
            }
            Operation::Resize { width, height, fit } => {
                if let (Some(w), Some(h), ResizeFit::Cover) = (width, height, fit) {
                    dimensions = center_crop_dimensions(dimensions, w, h)?;
                }
                let target = resize_dimensions(dimensions, width, height, fit)?;
                sx *= target.0 as f64 / dimensions.0 as f64;
                sy *= target.1 as f64 / dimensions.1 as f64;
                dimensions = target;
            }
            Operation::PadSquare {
                size,
                padding_percent,
                ..
            } => {
                let target = padded_content_dimensions(dimensions, size, padding_percent)?;
                sx *= target.0 as f64 / dimensions.0 as f64;
                sy *= target.1 as f64 / dimensions.1 as f64;
                dimensions = (size, size);
            }
            _ => {}
        }
    }
    // The final encoder can shrink the frame to meet a byte budget.
    sx *= output.0 as f64 / dimensions.0 as f64;
    sy *= output.1 as f64 / dimensions.1 as f64;
    Ok(round2(sx.max(sy)))
}

fn apply_resize_with_scale(
    img: &RgbaImage,
    width: Option<u32>,
    height: Option<u32>,
    fit: ResizeFit,
) -> Result<(RgbaImage, (f64, f64))> {
    // Crop before resizing to avoid large intermediate buffers for extreme aspect ratios.
    let cropped = match (width, height, fit) {
        (Some(w), Some(h), ResizeFit::Cover) => Some(apply_center_crop(img, w, h)?),
        _ => None,
    };
    let source = cropped.as_ref().unwrap_or(img);
    let (src_w, src_h) = source.dimensions();
    let (target_w, target_h) = resize_dimensions(source.dimensions(), width, height, fit)?;
    let filter = if target_w < src_w || target_h < src_h {
        FilterType::Lanczos3
    } else {
        FilterType::CatmullRom
    };

    let sx = target_w as f64 / src_w as f64;
    let sy = target_h as f64 / src_h as f64;
    Ok((
        image::imageops::resize(source, target_w, target_h, filter),
        (sx, sy),
    ))
}

fn resize_dimensions(
    (src_w, src_h): (u32, u32),
    width: Option<u32>,
    height: Option<u32>,
    fit: ResizeFit,
) -> Result<(u32, u32)> {
    if src_w == 0 || src_h == 0 {
        return Err(PixelPatchError::InvalidResize(
            "cannot resize empty image".into(),
        ));
    }

    const MAX_RESIZE_DIM: u32 = 16_384;

    let (target_w, target_h) = match (width, height, fit) {
        (Some(w), None, _) => {
            let h_f = ((src_h as f64) * (w as f64) / (src_w as f64))
                .round()
                .max(1.0);
            if h_f > MAX_RESIZE_DIM as f64 {
                return Err(PixelPatchError::InvalidResize(format!(
                    "computed resize dimensions {w}x{} exceed maximum {MAX_RESIZE_DIM}px",
                    h_f as u64
                )));
            }
            (w, h_f as u32)
        }
        (None, Some(h), _) => {
            let w_f = ((src_w as f64) * (h as f64) / (src_h as f64))
                .round()
                .max(1.0);
            if w_f > MAX_RESIZE_DIM as f64 {
                return Err(PixelPatchError::InvalidResize(format!(
                    "computed resize dimensions {}x{h} exceed maximum {MAX_RESIZE_DIM}px",
                    w_f as u64
                )));
            }
            (w_f as u32, h)
        }
        (Some(w), Some(h), ResizeFit::Exact) => (w, h),
        (Some(w), Some(h), ResizeFit::Contain) => {
            let scale = (w as f64 / src_w as f64).min(h as f64 / src_h as f64);
            let nw = ((src_w as f64 * scale).round() as u32).max(1);
            let nh = ((src_h as f64 * scale).round() as u32).max(1);
            (nw, nh)
        }
        (Some(w), Some(h), ResizeFit::Cover) => (w, h),
        (None, None, _) => {
            return Err(PixelPatchError::InvalidResize(
                "resize requires width or height".into(),
            ));
        }
    };

    Ok((target_w, target_h))
}

fn apply_crop(img: &RgbaImage, x: u32, y: u32, width: u32, height: u32) -> Result<RgbaImage> {
    check_crop(img.dimensions(), x, y, width, height)?;
    Ok(image::imageops::crop_imm(img, x, y, width, height).to_image())
}

fn check_crop((img_w, img_h): (u32, u32), x: u32, y: u32, width: u32, height: u32) -> Result<()> {
    if width == 0
        || height == 0
        || x.saturating_add(width) > img_w
        || y.saturating_add(height) > img_h
    {
        return Err(PixelPatchError::InvalidCrop {
            x,
            y,
            width,
            height,
            img_width: img_w,
            img_height: img_h,
        });
    }
    Ok(())
}

fn apply_center_crop(img: &RgbaImage, aspect_w: u32, aspect_h: u32) -> Result<RgbaImage> {
    let (w, h) = img.dimensions();
    let (crop_w, crop_h) = center_crop_dimensions((w, h), aspect_w, aspect_h)?;
    apply_crop(img, (w - crop_w) / 2, (h - crop_h) / 2, crop_w, crop_h)
}

fn center_crop_dimensions((w, h): (u32, u32), aspect_w: u32, aspect_h: u32) -> Result<(u32, u32)> {
    if w == 0 || h == 0 {
        return Err(PixelPatchError::InvalidParameter {
            name: "center_crop",
            reason: "cannot crop empty image".into(),
        });
    }
    let target_ratio = aspect_w as f64 / aspect_h as f64;
    let current_ratio = w as f64 / h as f64;

    let (crop_w, crop_h) = if current_ratio > target_ratio {
        let cw = ((h as f64 * target_ratio).round() as u32).clamp(1, w);
        (cw, h)
    } else {
        let ch = ((w as f64 / target_ratio).round() as u32).clamp(1, h);
        (w, ch)
    };

    Ok((crop_w, crop_h))
}

fn padded_content_dimensions(
    (src_w, src_h): (u32, u32),
    size: u32,
    padding_percent: f32,
) -> Result<(u32, u32)> {
    if src_w == 0 || src_h == 0 {
        return Err(PixelPatchError::InvalidParameter {
            name: "pad_square",
            reason: "cannot pad empty image".into(),
        });
    }

    let pad_px = ((size as f32) * (padding_percent / 100.0)).round() as u32;
    let inner = size.saturating_sub(pad_px * 2).max(16);

    let scale = (inner as f64 / src_w as f64).min(inner as f64 / src_h as f64);
    let target_w = ((src_w as f64 * scale).round() as u32).clamp(1, inner);
    let target_h = ((src_h as f64 * scale).round() as u32).clamp(1, inner);

    Ok((target_w, target_h))
}

fn apply_pad_square_with_scale(
    img: &RgbaImage,
    size: u32,
    padding_percent: f32,
    background: [u8; 4],
) -> Result<(RgbaImage, (f64, f64))> {
    let (src_w, src_h) = img.dimensions();
    let (target_w, target_h) = padded_content_dimensions(img.dimensions(), size, padding_percent)?;
    let filter = if target_w < src_w || target_h < src_h {
        FilterType::Lanczos3
    } else {
        FilterType::CatmullRom
    };
    let fitted = image::imageops::resize(img, target_w, target_h, filter);

    let mut canvas = RgbaImage::from_pixel(size, size, Rgba(background));
    let off_x = (size - target_w) / 2;
    let off_y = (size - target_h) / 2;

    if background[3] == 0 {
        // Transparent background: copy RGBA pixels directly to preserve alpha.
        for (x, y, px) in fitted.enumerate_pixels() {
            canvas.put_pixel(off_x + x, off_y + y, *px);
        }
    } else {
        // Opaque/tinted canvas: alpha-composite source over background color.
        let bg_a = background[3] as f32 / 255.0;
        for (x, y, px) in fitted.enumerate_pixels() {
            let [r, g, b, a] = px.0;
            let af = a as f32 / 255.0;
            let out_a = af + bg_a * (1.0 - af);
            if out_a <= 1e-6 {
                canvas.put_pixel(off_x + x, off_y + y, Rgba([0, 0, 0, 0]));
            } else {
                let rr = (r as f32 * af + background[0] as f32 * bg_a * (1.0 - af)) / out_a;
                let gg = (g as f32 * af + background[1] as f32 * bg_a * (1.0 - af)) / out_a;
                let bb = (b as f32 * af + background[2] as f32 * bg_a * (1.0 - af)) / out_a;
                canvas.put_pixel(
                    off_x + x,
                    off_y + y,
                    Rgba([
                        clamp_u8(rr),
                        clamp_u8(gg),
                        clamp_u8(bb),
                        clamp_u8(out_a * 255.0),
                    ]),
                );
            }
        }
    }

    let sx = target_w as f64 / src_w as f64;
    let sy = target_h as f64 / src_h as f64;
    Ok((canvas, (sx, sy)))
}

fn flatten_alpha_on_white(img: &RgbaImage) -> RgbImage {
    let mut rgb = RgbImage::new(img.width(), img.height());
    for (x, y, px) in img.enumerate_pixels() {
        let [r, g, b, a] = px.0;
        let af = a as f32 / 255.0;
        let inv = 1.0 - af;
        let rr = clamp_u8(r as f32 * af + 255.0 * inv);
        let gg = clamp_u8(g as f32 * af + 255.0 * inv);
        let bb = clamp_u8(b as f32 * af + 255.0 * inv);
        rgb.put_pixel(x, y, Rgb([rr, gg, bb]));
    }
    rgb
}

fn srgb_to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> u8 {
    let clamped = c.clamp(0.0, 1.0);
    let s = if clamped <= 0.0031308 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    clamp_u8(s * 255.0)
}

fn clamp_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_encoding_reuses_rgba_buffer_when_no_resize_is_needed() {
        let image = crate::fixture::generate_alpha_fixture(64, 48);
        let (expected, _) = encode_image(&image, EncodeOptions::default()).unwrap();
        for target_max_bytes in [None, Some(expected.len())] {
            let input = image.clone();
            let pixels = input.as_raw().as_ptr();
            let options = EncodeOptions {
                target_max_bytes,
                ..EncodeOptions::default()
            };
            let (bytes, output, preserved) = encode_image_to_budget(input, options).unwrap();
            assert_eq!(output.as_raw().as_ptr(), pixels);
            assert_eq!(output, image);
            assert_eq!(bytes, expected);
            assert!(preserved);
        }
    }
}
