use std::path::Path;

use crate::batch::scan_images;
use crate::outputs::{OutputPlan, diagnostic_path};
use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::error::{PixelPatchError, Result};
use crate::metrics::{ProcessReport, byte_delta_percent, compute_image_stats};
use crate::ops::{decode_rgba, scale_for_existing_output};
use crate::recipe::{Operation, Recipe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    Pass,
    Warn,
    Fail,
}

impl AuditSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FailOnThreshold {
    Warn,
    Fail,
}

impl FailOnThreshold {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "warn" | "warning" => Ok(Self::Warn),
            "fail" | "error" => Ok(Self::Fail),
            other => Err(PixelPatchError::InvalidParameter {
                name: "fail_on",
                reason: format!("expected `warn` or `fail`, got `{other}`"),
            }),
        }
    }

    pub fn triggers(self, status: AuditSeverity) -> bool {
        match self {
            Self::Warn => matches!(status, AuditSeverity::Warn | AuditSeverity::Fail),
            Self::Fail => matches!(status, AuditSeverity::Fail),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_height: Option<u32>,
    #[serde(default = "default_max_upscale_ratio")]
    pub max_upscale_ratio: f64,
    #[serde(default = "default_true")]
    pub require_metadata_stripped: bool,
    #[serde(default)]
    pub require_alpha_preserved: bool,
    #[serde(default = "default_min_contrast_std")]
    pub min_contrast_std: f64,
    #[serde(default = "default_max_shadow_clip")]
    pub max_shadow_clip_percent: f64,
    #[serde(default = "default_max_highlight_clip")]
    pub max_highlight_clip_percent: f64,
}

fn default_max_upscale_ratio() -> f64 {
    1.5
}

fn default_true() -> bool {
    true
}

fn default_min_contrast_std() -> f64 {
    0.04
}

fn default_max_shadow_clip() -> f64 {
    15.0
}

fn default_max_highlight_clip() -> f64 {
    20.0
}

impl Default for AuditPolicy {
    fn default() -> Self {
        Self {
            max_bytes: None,
            min_width: None,
            min_height: None,
            max_upscale_ratio: default_max_upscale_ratio(),
            require_metadata_stripped: true,
            require_alpha_preserved: false,
            min_contrast_std: default_min_contrast_std(),
            max_shadow_clip_percent: default_max_shadow_clip(),
            max_highlight_clip_percent: default_max_highlight_clip(),
        }
    }
}

impl AuditPolicy {
    pub fn validate(&self) -> Result<()> {
        if matches!(self.max_bytes, Some(0)) {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.max_bytes",
                reason: "max_bytes must be greater than zero".into(),
            });
        }
        if matches!(self.min_width, Some(0)) {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.min_width",
                reason: "min_width must be greater than zero".into(),
            });
        }
        if matches!(self.min_height, Some(0)) {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.min_height",
                reason: "min_height must be greater than zero".into(),
            });
        }
        if !self.max_upscale_ratio.is_finite()
            || self.max_upscale_ratio < 0.1
            || self.max_upscale_ratio > 16.0
        {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.max_upscale_ratio",
                reason: format!(
                    "expected finite value in [0.1, 16.0], got {}",
                    self.max_upscale_ratio
                ),
            });
        }
        if !self.min_contrast_std.is_finite()
            || self.min_contrast_std < 0.0
            || self.min_contrast_std > 1.0
        {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.min_contrast_std",
                reason: format!(
                    "expected finite value in [0.0, 1.0], got {}",
                    self.min_contrast_std
                ),
            });
        }
        if !self.max_shadow_clip_percent.is_finite()
            || self.max_shadow_clip_percent < 0.0
            || self.max_shadow_clip_percent > 100.0
        {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.max_shadow_clip_percent",
                reason: format!(
                    "expected finite percentage in [0.0, 100.0], got {}",
                    self.max_shadow_clip_percent
                ),
            });
        }
        if !self.max_highlight_clip_percent.is_finite()
            || self.max_highlight_clip_percent < 0.0
            || self.max_highlight_clip_percent > 100.0
        {
            return Err(PixelPatchError::InvalidParameter {
                name: "audit.max_highlight_clip_percent",
                reason: format!(
                    "expected finite percentage in [0.0, 100.0], got {}",
                    self.max_highlight_clip_percent
                ),
            });
        }
        Ok(())
    }

    pub fn with_overrides(
        mut self,
        max_kb: Option<u64>,
        min_width: Option<u32>,
        min_height: Option<u32>,
        max_upscale_ratio: Option<f64>,
        require_alpha_preserved: bool,
    ) -> Result<Self> {
        if let Some(kb) = max_kb {
            if kb == 0 {
                return Err(PixelPatchError::InvalidParameter {
                    name: "max_kb",
                    reason: "max_kb must be at least 1 KB".into(),
                });
            }
            self.max_bytes = Some((kb as usize).saturating_mul(1024));
        }
        if let Some(w) = min_width {
            self.min_width = Some(w);
        }
        if let Some(h) = min_height {
            self.min_height = Some(h);
        }
        if let Some(ratio) = max_upscale_ratio {
            self.max_upscale_ratio = ratio;
        }
        if require_alpha_preserved {
            self.require_alpha_preserved = true;
        }
        self.validate()?;
        Ok(self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditProfile {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub policy: AuditPolicy,
}

pub fn builtin_audit_profiles() -> Vec<AuditProfile> {
    vec![
        AuditProfile {
            id: "balanced".into(),
            label: "Balanced Review".into(),
            summary:
                "Flags >1.50x upscaling, retained metadata, low-contrast washout, or heavy clipping."
                    .into(),
            policy: AuditPolicy::default(),
        },
        AuditProfile {
            id: "ecommerce".into(),
            label: "E-Commerce Gate".into(),
            summary:
                "Enforces <=500 KB payload, >=400x200px minimum, <=1.35x upscale, and stripped EXIF."
                    .into(),
            policy: AuditPolicy {
                max_bytes: Some(500 * 1024),
                min_width: Some(400),
                min_height: Some(200),
                max_upscale_ratio: 1.35,
                require_metadata_stripped: true,
                require_alpha_preserved: false,
                min_contrast_std: 0.04,
                max_shadow_clip_percent: 12.0,
                max_highlight_clip_percent: 25.0,
            },
        },
        AuditProfile {
            id: "web-delivery".into(),
            label: "Web Delivery Budget".into(),
            summary:
                "Enforces <=250 KB payload budget, >=320px width, <=1.25x upscale, and stripped EXIF."
                    .into(),
            policy: AuditPolicy {
                max_bytes: Some(250 * 1024),
                min_width: Some(320),
                min_height: None,
                max_upscale_ratio: 1.25,
                require_metadata_stripped: true,
                require_alpha_preserved: false,
                min_contrast_std: 0.04,
                max_shadow_clip_percent: 15.0,
                max_highlight_clip_percent: 20.0,
            },
        },
        AuditProfile {
            id: "strict".into(),
            label: "Strict Zero-Upscale".into(),
            summary:
                "Blocks any upscaling (>1.00x), enforces >=512x512px, <=500 KB, preserved alpha, and stripped EXIF."
                    .into(),
            policy: AuditPolicy {
                max_bytes: Some(500 * 1024),
                min_width: Some(512),
                min_height: Some(512),
                max_upscale_ratio: 1.0,
                require_metadata_stripped: true,
                require_alpha_preserved: true,
                min_contrast_std: 0.05,
                max_shadow_clip_percent: 10.0,
                max_highlight_clip_percent: 15.0,
            },
        },
    ]
}

pub fn find_audit_profile(id: &str) -> Option<AuditProfile> {
    let needle = id.trim().to_ascii_lowercase();
    builtin_audit_profiles()
        .into_iter()
        .find(|p| p.id.eq_ignore_ascii_case(&needle))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditFinding {
    pub code: String,
    pub severity: AuditSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemAudit {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub status: AuditSeverity,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upscale_ratio: Option<f64>,
    pub shadow_clip_percent: f64,
    pub highlight_clip_percent: f64,
    /// For standalone audits, true means no metadata markers were detected.
    /// A `processing_failed` finding means the scan did not run, so false
    /// and the zero measurements are placeholders, not positive findings.
    pub metadata_stripped: bool,
    pub findings: Vec<AuditFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditSummary {
    pub policy_id: String,
    pub policy: AuditPolicy,
    pub overall_status: AuditSeverity,
    pub total_items: usize,
    pub passed: usize,
    pub warned: usize,
    pub failed: usize,
    pub total_bytes: usize,
    pub items: Vec<ItemAudit>,
}

#[derive(Debug, Clone, Default)]
pub struct MetadataScan {
    pub has_metadata: bool,
    pub markers: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PixelToneAudit {
    pub shadow_clip_percent: f64,
    pub highlight_clip_percent: f64,
    pub transparent_percent: f64,
    pub has_uniform_white_border: bool,
}

/// Scans encoded PNG/JPEG/WebP/GIF container headers for EXIF/XMP/IPTC/text/comment metadata chunks.
pub fn detect_embedded_metadata(bytes: &[u8]) -> MetadataScan {
    let mut markers = Vec::new();

    // PNG chunk scan
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        let mut pos = 8usize;
        while pos + 12 <= bytes.len() {
            let chunk_len =
                u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                    as usize;
            let chunk_type = &bytes[pos + 4..pos + 8];
            if matches!(chunk_type, b"eXIf" | b"tEXt" | b"iTXt" | b"zTXt" | b"tIME") {
                let tag = format!("PNG:{}", String::from_utf8_lossy(chunk_type));
                if !markers.contains(&tag) {
                    markers.push(tag);
                }
            }
            if chunk_type == b"IEND" {
                break;
            }
            let Some(next) = pos.checked_add(12).and_then(|v| v.checked_add(chunk_len)) else {
                break;
            };
            if next > bytes.len() {
                break;
            }
            pos = next;
        }
    } else if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        // JPEG marker scan
        let mut pos = 2usize;
        while pos + 4 <= bytes.len() {
            if bytes[pos] != 0xFF {
                break;
            }
            while pos < bytes.len() && bytes[pos] == 0xFF {
                pos += 1;
            }
            if pos >= bytes.len() {
                break;
            }
            let marker = bytes[pos];
            pos += 1;
            // Start of Scan or End of Image ends metadata headers
            if marker == 0xDA || marker == 0xD9 {
                break;
            }
            // Standalone markers without length field
            if (0xD0..=0xD8).contains(&marker) || marker == 0x01 {
                continue;
            }
            if pos + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
            if seg_len < 2 || pos + seg_len > bytes.len() {
                break;
            }
            match marker {
                0xE1 => {
                    let payload = &bytes[pos + 2..pos + seg_len];
                    let tag = if payload.starts_with(b"Exif\0\0") {
                        "JPEG:EXIF"
                    } else if payload.starts_with(b"http://ns.adobe.com/xap/")
                        || payload.starts_with(b"http://ns.adobe.com/xmp/")
                    {
                        "JPEG:XMP"
                    } else {
                        "JPEG:APP1"
                    };
                    if !markers.iter().any(|m| m == tag) {
                        markers.push(tag.to_string());
                    }
                }
                0xED if !markers.iter().any(|m| m == "JPEG:IPTC") => {
                    markers.push("JPEG:IPTC".into());
                }
                0xFE if !markers.iter().any(|m| m == "JPEG:COM") => {
                    markers.push("JPEG:COM".into());
                }
                _ => {}
            }
            pos += seg_len;
        }
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        // WebP RIFF chunk scan
        let mut pos = 12usize;
        while pos + 8 <= bytes.len() {
            let fourcc = &bytes[pos..pos + 4];
            let chunk_size = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]) as usize;
            if matches!(fourcc, b"EXIF" | b"XMP ") {
                let tag = format!("WEBP:{}", String::from_utf8_lossy(fourcc).trim());
                if !markers.contains(&tag) {
                    markers.push(tag);
                }
            }
            let padded = chunk_size.saturating_add(chunk_size % 2);
            let Some(next) = pos.checked_add(8).and_then(|v| v.checked_add(padded)) else {
                break;
            };
            if next > bytes.len() {
                break;
            }
            pos = next;
        }
    } else if bytes.len() >= 14 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        // GIF block scan for Comment (0x21 0xFE) and XMP Application (0x21 0xFF "XMP DataXMP") extensions.
        let packed = bytes[10];
        let mut pos = 13usize;
        if (packed & 0x80) != 0 {
            let gct_size = 3usize * (1usize << ((packed & 0x07) + 1));
            pos = pos.saturating_add(gct_size);
        }
        while pos < bytes.len() {
            match bytes[pos] {
                0x3B => break, // Trailer
                0x2C => {
                    // Image Descriptor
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
                    // Extension Introducer
                    if pos + 2 > bytes.len() {
                        break;
                    }
                    let label = bytes[pos + 1];
                    pos += 2;
                    if label == 0xFE {
                        let mut has_data = false;
                        while pos < bytes.len() {
                            let sub_len = bytes[pos] as usize;
                            pos += 1;
                            if sub_len == 0 {
                                break;
                            }
                            has_data = true;
                            pos = pos.saturating_add(sub_len);
                        }
                        if has_data && !markers.iter().any(|m| m == "GIF:COM") {
                            markers.push("GIF:COM".into());
                        }
                    } else if label == 0xFF {
                        if pos >= bytes.len() {
                            break;
                        }
                        let block_size = bytes[pos] as usize;
                        pos += 1;
                        let is_xmp = block_size == 11
                            && pos + 11 <= bytes.len()
                            && &bytes[pos..pos + 11] == b"XMP DataXMP";
                        pos = pos.saturating_add(block_size);
                        if is_xmp {
                            if !markers.iter().any(|m| m == "GIF:XMP") {
                                markers.push("GIF:XMP".into());
                            }
                            let start = pos;
                            let mut standard_ok = false;
                            let mut scan = start;
                            while scan < bytes.len() {
                                let sub_len = bytes[scan] as usize;
                                scan += 1;
                                if sub_len == 0 {
                                    standard_ok = true;
                                    break;
                                }
                                scan = scan.saturating_add(sub_len);
                            }
                            if standard_ok
                                && scan <= bytes.len()
                                && (scan == bytes.len()
                                    || matches!(bytes[scan], 0x21 | 0x2C | 0x3B))
                            {
                                pos = scan;
                            } else if let Some(rel) = bytes[start..]
                                .windows(4)
                                .position(|w| w == [0x02, 0x01, 0x00, 0x00])
                            {
                                pos = start + rel + 4;
                            } else {
                                break;
                            }
                        } else {
                            while pos < bytes.len() {
                                let sub_len = bytes[pos] as usize;
                                pos += 1;
                                if sub_len == 0 {
                                    break;
                                }
                                pos = pos.saturating_add(sub_len);
                            }
                        }
                    } else {
                        while pos < bytes.len() {
                            let sub_len = bytes[pos] as usize;
                            pos += 1;
                            if sub_len == 0 {
                                break;
                            }
                            pos = pos.saturating_add(sub_len);
                        }
                    }
                }
                _ => break,
            }
        }
    }

    MetadataScan {
        has_metadata: !markers.is_empty(),
        markers,
    }
}

pub fn analyze_pixel_tone(img: &RgbaImage) -> PixelToneAudit {
    let (w, h) = img.dimensions();
    let total = (w as usize) * (h as usize);
    if total == 0 {
        return PixelToneAudit {
            shadow_clip_percent: 0.0,
            highlight_clip_percent: 0.0,
            transparent_percent: 0.0,
            has_uniform_white_border: false,
        };
    }

    let mut visible = 0usize;
    let mut transparent = 0usize;
    let mut shadow_clipped = 0usize;
    let mut highlight_clipped = 0usize;

    for px in img.pixels() {
        let [r, g, b, a] = px.0;
        if a < 255 {
            transparent += 1;
        }
        if a == 0 {
            continue;
        }
        visible += 1;
        if r <= 3 && g <= 3 && b <= 3 {
            shadow_clipped += 1;
        } else if r >= 252 && g >= 252 && b >= 252 {
            highlight_clipped += 1;
        }
    }

    // Check perimeter for deliberate white studio/document margins (e.g. PadSquare or scanned paper).
    let mut border_total = 0usize;
    let mut border_white = 0usize;
    for x in 0..w {
        for y in [0, h - 1] {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            border_total += 1;
            if a == 255 && r >= 250 && g >= 250 && b >= 250 {
                border_white += 1;
            }
        }
    }
    if h > 2 {
        for y in 1..(h - 1) {
            for x in [0, w - 1] {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                border_total += 1;
                if a == 255 && r >= 250 && g >= 250 && b >= 250 {
                    border_white += 1;
                }
            }
        }
    }

    let has_uniform_white_border =
        border_total > 0 && (border_white as f64 / border_total as f64) >= 0.95;

    let (shadow_pct, highlight_pct) = if visible > 0 {
        (
            round2((shadow_clipped as f64 / visible as f64) * 100.0),
            round2((highlight_clipped as f64 / visible as f64) * 100.0),
        )
    } else {
        (0.0, 0.0)
    };

    PixelToneAudit {
        shadow_clip_percent: shadow_pct,
        highlight_clip_percent: highlight_pct,
        transparent_percent: round2((transparent as f64 / total as f64) * 100.0),
        has_uniform_white_border,
    }
}

pub fn audit_processed_item(
    id: impl Into<String>,
    label: impl Into<String>,
    filename: impl Into<String>,
    img: &RgbaImage,
    report: &ProcessReport,
    policy: &AuditPolicy,
) -> ItemAudit {
    audit_processed_item_inner(id, label, filename, img, None, report, policy)
}

pub fn audit_processed_item_with_bytes(
    id: impl Into<String>,
    label: impl Into<String>,
    filename: impl Into<String>,
    img: &RgbaImage,
    encoded: &[u8],
    report: &ProcessReport,
    policy: &AuditPolicy,
) -> ItemAudit {
    audit_processed_item_inner(id, label, filename, img, Some(encoded), report, policy)
}

fn audit_processed_item_inner(
    id: impl Into<String>,
    label: impl Into<String>,
    filename: impl Into<String>,
    img: &RgbaImage,
    encoded: Option<&[u8]>,
    report: &ProcessReport,
    policy: &AuditPolicy,
) -> ItemAudit {
    let tone = analyze_pixel_tone(img);
    let mut findings = Vec::new();

    let (metadata_stripped, metadata_markers) = if report.metadata_stripped {
        (true, None)
    } else if let Some(bytes) = encoded {
        let meta = detect_embedded_metadata(bytes);
        if meta.has_metadata {
            (false, Some(meta.markers.join(", ")))
        } else {
            (true, None)
        }
    } else {
        (false, None)
    };

    evaluate_common_rules(
        &mut findings,
        report.after.width,
        report.after.height,
        report.after.bytes,
        report.after.mean_luminance,
        report.after.luminance_std,
        metadata_stripped,
        metadata_markers,
        &tone,
        policy,
    );

    let mut item = ItemAudit {
        id: id.into(),
        label: label.into(),
        filename: filename.into(),
        status: AuditSeverity::Pass,
        width: report.after.width,
        height: report.after.height,
        bytes: report.after.bytes,
        format: report.output_format.clone(),
        upscale_ratio: None,
        shadow_clip_percent: tone.shadow_clip_percent,
        highlight_clip_percent: tone.highlight_clip_percent,
        metadata_stripped,
        findings,
    };
    apply_source_checks(
        &mut item,
        SourceComparison {
            dimensions: (report.before.width, report.before.height),
            bytes: report.before.bytes,
            effective_scale: report.effective_scale_ratio,
            alpha_flattened: report.before.has_alpha && !report.alpha_preserved,
        },
        policy,
    );
    item
}

struct SourceComparison {
    pub dimensions: (u32, u32),
    pub bytes: usize,
    pub effective_scale: Option<f64>,
    pub alpha_flattened: bool,
}

fn apply_source_checks(item: &mut ItemAudit, source: SourceComparison, policy: &AuditPolicy) {
    let raw_ratio = if source.dimensions.0 > 0 && source.dimensions.1 > 0 {
        let rx = item.width as f64 / source.dimensions.0 as f64;
        let ry = item.height as f64 / source.dimensions.1 as f64;
        Some(round2(rx.max(ry)))
    } else {
        None
    };
    let upscale_ratio = source.effective_scale.map(round2).or(raw_ratio);

    if let Some(ratio) = upscale_ratio
        && ratio > policy.max_upscale_ratio + 1e-6
    {
        let sev = if policy.max_upscale_ratio <= 1.0001 || ratio >= 2.5 {
            AuditSeverity::Fail
        } else {
            AuditSeverity::Warn
        };
        let framed_differently = raw_ratio.is_some_and(|raw| (raw - ratio).abs() > 0.02);
        let message = if framed_differently {
            format!(
                "Upscaled content {:.2}x (source {}x{}, output {}x{}, limit {:.2}x)",
                ratio,
                source.dimensions.0,
                source.dimensions.1,
                item.width,
                item.height,
                policy.max_upscale_ratio
            )
        } else {
            format!(
                "Upscaled {:.2}x from {}x{} to {}x{} (limit {:.2}x)",
                ratio,
                source.dimensions.0,
                source.dimensions.1,
                item.width,
                item.height,
                policy.max_upscale_ratio
            )
        };
        item.findings.insert(0, AuditFinding {
            code: "upscale_risk".into(),
            severity: sev,
            message,
            detail: Some(
                "Use a higher-resolution source or a smaller export target to avoid interpolation softness."
                    .into(),
            ),
        });
    }

    if source.alpha_flattened {
        let sev = if policy.require_alpha_preserved {
            AuditSeverity::Fail
        } else {
            AuditSeverity::Warn
        };
        let (message, detail) = if item.format.eq_ignore_ascii_case("jpeg") {
            (
                format!(
                    "Transparent source alpha was flattened to opaque white for {} output",
                    item.format.to_uppercase()
                ),
                "Export as PNG or WebP to preserve transparency.",
            )
        } else {
            (
                "Transparent source alpha was flattened onto an opaque background during processing"
                    .to_string(),
                "Use a transparent pad_square background or omit opaque padding to preserve transparency.",
            )
        };
        item.findings.push(AuditFinding {
            code: "alpha_flattened".into(),
            severity: sev,
            message,
            detail: Some(detail.into()),
        });
    }

    if upscale_ratio.unwrap_or(1.0) <= 1.0
        && source.bytes > 0
        && item.bytes > source.bytes.saturating_mul(2)
        && item.bytes > 64 * 1024
    {
        item.findings.push(AuditFinding {
            code: "size_growth".into(),
            severity: AuditSeverity::Warn,
            message: format!(
                "Output grew by {:+.1}% ({} -> {}) without upscaling",
                byte_delta_percent(source.bytes, item.bytes),
                format_bytes_short(source.bytes),
                format_bytes_short(item.bytes)
            ),
            detail: Some("Consider JPEG or smaller target dimensions for web delivery.".into()),
        });
    }

    item.upscale_ratio = upscale_ratio;
    item.status = item
        .findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(AuditSeverity::Pass);
}

pub fn audit_failed_item(
    id: impl Into<String>,
    label: impl Into<String>,
    filename: impl Into<String>,
    error_message: impl Into<String>,
) -> ItemAudit {
    ItemAudit {
        id: id.into(),
        label: label.into(),
        filename: filename.into(),
        status: AuditSeverity::Fail,
        width: 0,
        height: 0,
        bytes: 0,
        format: "unknown".into(),
        upscale_ratio: None,
        shadow_clip_percent: 0.0,
        highlight_clip_percent: 0.0,
        metadata_stripped: false,
        findings: vec![AuditFinding {
            code: "processing_failed".into(),
            severity: AuditSeverity::Fail,
            message: error_message.into(),
            detail: None,
        }],
    }
}

pub fn audit_encoded_bytes(
    id: impl Into<String>,
    label: impl Into<String>,
    filename: impl Into<String>,
    bytes: &[u8],
    policy: &AuditPolicy,
) -> ItemAudit {
    let id_s = id.into();
    let label_s = label.into();
    let filename_s = filename.into();

    let (img, fmt) = match decode_rgba(bytes) {
        Ok(res) => res,
        Err(err) => return audit_failed_item(id_s, label_s, filename_s, err.to_string()),
    };

    audit_decoded_bytes(id_s, label_s, filename_s, bytes, &img, fmt, policy)
}

/// Canonical extension for a decoded format among the explicitly supported
/// image types. `jpg` and `jpeg` are the same type.
fn supported_extension_format(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("png"),
        "jpg" | "jpeg" => Some("jpeg"),
        "webp" => Some("webp"),
        "bmp" => Some("bmp"),
        "gif" => Some("gif"),
        _ => None,
    }
}

fn preferred_extension(format: &str) -> Option<&'static str> {
    match format {
        "png" => Some("png"),
        "jpeg" => Some("jpg"),
        "webp" => Some("webp"),
        "bmp" => Some("bmp"),
        "gif" => Some("gif"),
        _ => None,
    }
}

/// Warns when a user-named file decodes as a different supported format than
/// its extension claims. Names without an extension, with an unknown
/// extension, or with an undecodable body are never reported. Nothing is
/// renamed or rewritten.
pub fn extension_mismatch_finding(filename: &str, format: &str) -> Option<AuditFinding> {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let claimed = supported_extension_format(ext)?;
    let fix = preferred_extension(format)?;
    if claimed == format {
        return None;
    }
    let real = format.to_ascii_uppercase();
    Some(AuditFinding {
        code: "extension_mismatch".into(),
        severity: AuditSeverity::Warn,
        message: format!(
            "File content is {real} but the name ends in .{ext}. Rename it to {stem}.{fix} (if that name is taken, choose another unused name ending in .{fix}; do not replace the existing file), or convert it to {} to keep the .{ext} name.",
            claimed.to_ascii_uppercase()
        ),
        detail: Some("PixelPatch did not rename or modify this file.".into()),
    })
}

/// Audits a file the user named, such as a CLI input or an uploaded file with
/// its browser-provided name. Pass `None` when no real name is known so the
/// extension check is skipped instead of judging a placeholder.
pub fn audit_named_file(
    id: impl Into<String>,
    label: impl Into<String>,
    filename: impl Into<String>,
    user_name: Option<&str>,
    bytes: &[u8],
    policy: &AuditPolicy,
) -> ItemAudit {
    let mut item = audit_encoded_bytes(id, label, filename, bytes, policy);
    if item.findings.iter().any(|f| f.code == "processing_failed") {
        return item;
    }
    if let Some(finding) = user_name.and_then(|name| extension_mismatch_finding(name, &item.format))
    {
        item.status = item.status.max(finding.severity);
        item.findings.push(finding);
    }
    item
}

pub(crate) fn audit_existing_source(
    item: &mut ItemAudit,
    img: &RgbaImage,
    input_path: &Path,
    recipe: &Recipe,
    policy: &AuditPolicy,
) {
    match compare_existing_source(input_path, img, &item.format, recipe) {
        Ok(source) => apply_source_checks(item, source, policy),
        Err(err) => {
            item.status = AuditSeverity::Fail;
            item.findings.push(AuditFinding {
                code: "source_comparison_failed".into(),
                severity: AuditSeverity::Fail,
                message: format!(
                    "Cannot verify existing output against source `{}`: {err}",
                    input_path.display()
                ),
                detail: None,
            });
        }
    }
}

fn compare_existing_source(
    path: &Path,
    output: &RgbaImage,
    format: &str,
    recipe: &Recipe,
) -> Result<SourceComparison> {
    let bytes = std::fs::read(path).map_err(|err| PixelPatchError::path_io("read", path, err))?;
    let (source, _) = decode_rgba(&bytes)?;
    let dimensions = source.dimensions();
    let ratio = scale_for_existing_output(dimensions, output.dimensions(), recipe)?;
    let alpha_flattened = source.pixels().any(|px| px.0[3] < 255)
        && !output.pixels().any(|px| px.0[3] < 255)
        && (format == "jpeg"
            || recipe.operations.iter().any(|op| {
                matches!(
                    op,
                    Operation::PadSquare {
                        background: [_, _, _, 255],
                        ..
                    }
                )
            }));
    Ok(SourceComparison {
        dimensions,
        bytes: bytes.len(),
        effective_scale: Some(ratio),
        alpha_flattened,
    })
}

pub(crate) fn audit_decoded_bytes(
    id: String,
    label: String,
    filename: String,
    bytes: &[u8],
    img: &RgbaImage,
    fmt: Option<image::ImageFormat>,
    policy: &AuditPolicy,
) -> ItemAudit {
    let stats = compute_image_stats(img, bytes.len());
    let tone = analyze_pixel_tone(img);
    let meta = detect_embedded_metadata(bytes);
    let mut findings = Vec::new();

    evaluate_common_rules(
        &mut findings,
        stats.width,
        stats.height,
        stats.bytes,
        stats.mean_luminance,
        stats.luminance_std,
        !meta.has_metadata,
        if meta.has_metadata {
            Some(meta.markers.join(", "))
        } else {
            None
        },
        &tone,
        policy,
    );

    let status = findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(AuditSeverity::Pass);

    let format_name = fmt
        .map(|f| format!("{f:?}").to_ascii_lowercase())
        .unwrap_or_else(|| "unknown".into());

    ItemAudit {
        id,
        label,
        filename,
        status,
        width: stats.width,
        height: stats.height,
        bytes: stats.bytes,
        format: format_name,
        upscale_ratio: None,
        shadow_clip_percent: tone.shadow_clip_percent,
        highlight_clip_percent: tone.highlight_clip_percent,
        metadata_stripped: !meta.has_metadata,
        findings,
    }
}

pub fn audit_path(
    input: &Path,
    recursive: bool,
    policy_id: &str,
    policy: &AuditPolicy,
) -> Result<AuditSummary> {
    audit_path_with_report(input, recursive, policy_id, policy, None, false)
}

pub fn audit_path_with_report(
    input: &Path,
    recursive: bool,
    policy_id: &str,
    policy: &AuditPolicy,
    report: Option<&Path>,
    overwrite: bool,
) -> Result<AuditSummary> {
    policy.validate()?;

    if !input.exists() {
        return Err(PixelPatchError::Audit(format!(
            "audit input does not exist: {}",
            diagnostic_path(input)
        )));
    }

    let files = if input.is_file() {
        crate::outputs::check_image_path(input)?;
        vec![input.to_owned()]
    } else {
        scan_images(input, recursive)?
    };

    if files.is_empty() {
        return Err(PixelPatchError::Audit(format!(
            "no supported images found at {}",
            diagnostic_path(input)
        )));
    }

    if let Some(report) = report {
        let mut plan = OutputPlan::default();
        for file in &files {
            plan.input(file)?;
        }
        plan.recipe_output(report, "--report", overwrite)?;
    }

    let mut items = Vec::with_capacity(files.len());
    for path in files {
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string();
        let display_id = path
            .strip_prefix(input)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| fname.clone());

        match std::fs::read(&path) {
            Ok(bytes) => {
                items.push(audit_named_file(
                    display_id.clone(),
                    fname.clone(),
                    display_id,
                    Some(&fname),
                    &bytes,
                    policy,
                ));
            }
            Err(err) => {
                items.push(audit_failed_item(
                    display_id.clone(),
                    fname,
                    display_id,
                    err.to_string(),
                ));
            }
        }
    }

    Ok(summarize_audit(policy_id, policy, items))
}

pub fn summarize_audit(
    policy_id: &str,
    policy: &AuditPolicy,
    items: Vec<ItemAudit>,
) -> AuditSummary {
    let mut passed = 0usize;
    let mut warned = 0usize;
    let mut failed = 0usize;
    let mut total_bytes = 0usize;

    for item in &items {
        total_bytes += item.bytes;
        match item.status {
            AuditSeverity::Pass => passed += 1,
            AuditSeverity::Warn => warned += 1,
            AuditSeverity::Fail => failed += 1,
        }
    }

    let overall_status = if failed > 0 {
        AuditSeverity::Fail
    } else if warned > 0 {
        AuditSeverity::Warn
    } else {
        AuditSeverity::Pass
    };

    AuditSummary {
        policy_id: policy_id.to_string(),
        policy: policy.clone(),
        overall_status,
        total_items: items.len(),
        passed,
        warned,
        failed,
        total_bytes,
        items,
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_common_rules(
    findings: &mut Vec<AuditFinding>,
    width: u32,
    height: u32,
    bytes: usize,
    mean_luminance: f64,
    luminance_std: f64,
    metadata_stripped: bool,
    metadata_markers: Option<String>,
    tone: &PixelToneAudit,
    policy: &AuditPolicy,
) {
    if let Some(max_bytes) = policy.max_bytes
        && bytes > max_bytes
    {
        let over = bytes - max_bytes;
        findings.push(AuditFinding {
            code: "size_budget_exceeded".into(),
            severity: AuditSeverity::Fail,
            message: format!(
                "File size {} exceeds {} budget (+{})",
                format_bytes_short(bytes),
                format_bytes_short(max_bytes),
                format_bytes_short(over)
            ),
            detail: Some(
                "Lower target dimensions, switch to JPEG, or raise --max-kb if intentional.".into(),
            ),
        });
    }

    if let Some(min_w) = policy.min_width
        && width < min_w
    {
        findings.push(AuditFinding {
            code: "min_width_unmet".into(),
            severity: AuditSeverity::Fail,
            message: format!("Width {width}px is below minimum {min_w}px"),
            detail: None,
        });
    }

    if let Some(min_h) = policy.min_height
        && height < min_h
    {
        findings.push(AuditFinding {
            code: "min_height_unmet".into(),
            severity: AuditSeverity::Fail,
            message: format!("Height {height}px is below minimum {min_h}px"),
            detail: None,
        });
    }

    if policy.require_metadata_stripped && !metadata_stripped {
        findings.push(AuditFinding {
            code: "metadata_present".into(),
            severity: AuditSeverity::Fail,
            message: match metadata_markers {
                Some(ref m) => format!("Embedded metadata detected ({m})"),
                None => "Metadata was kept instead of stripped".into(),
            },
            detail: Some(
                "Re-encode with PixelPatch default strip_metadata=true to remove EXIF/GPS/text chunks."
                    .into(),
            ),
        });
    }

    if luminance_std < policy.min_contrast_std {
        findings.push(AuditFinding {
            code: "low_contrast".into(),
            severity: AuditSeverity::Warn,
            message: format!(
                "Very low tonal contrast (luminance SD {:.3} < {:.3})",
                luminance_std, policy.min_contrast_std
            ),
            detail: Some("Image may look washed out, fogged, or near-blank.".into()),
        });
    }

    if mean_luminance < 0.08 {
        findings.push(AuditFinding {
            code: "underexposed".into(),
            severity: AuditSeverity::Warn,
            message: format!("Mean luminance is very dark ({:.3})", mean_luminance),
            detail: Some("Check exposure/brightness before delivery.".into()),
        });
    } else if mean_luminance > 0.94 && !tone.has_uniform_white_border {
        findings.push(AuditFinding {
            code: "overexposed".into(),
            severity: AuditSeverity::Warn,
            message: format!("Mean luminance is very bright ({:.3})", mean_luminance),
            detail: Some("Highlights may be washed out.".into()),
        });
    }

    if tone.shadow_clip_percent > policy.max_shadow_clip_percent {
        findings.push(AuditFinding {
            code: "shadow_clipping".into(),
            severity: AuditSeverity::Warn,
            message: format!(
                "Shadow clipping at {:.1}% (threshold {:.1}%)",
                tone.shadow_clip_percent, policy.max_shadow_clip_percent
            ),
            detail: Some("Large area of near-black pixels detected.".into()),
        });
    }

    if !tone.has_uniform_white_border
        && tone.highlight_clip_percent > policy.max_highlight_clip_percent
    {
        findings.push(AuditFinding {
            code: "highlight_clipping".into(),
            severity: AuditSeverity::Warn,
            message: format!(
                "Highlight clipping at {:.1}% (threshold {:.1}%)",
                tone.highlight_clip_percent, policy.max_highlight_clip_percent
            ),
            detail: Some("Large area of blown-out near-white pixels detected.".into()),
        });
    }
}

fn format_bytes_short(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
