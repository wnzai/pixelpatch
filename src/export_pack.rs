use std::path::Path;
use std::time::Instant;

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::audit::{
    AuditPolicy, AuditSummary, FailOnThreshold, audit_processed_item_with_bytes, summarize_audit,
};
use crate::contact_sheet::{ContactSheetOptions, build_contact_sheet};
use crate::error::{PixelPatchError, Result};
use crate::metrics::ProcessReport;
use crate::ops::{EncodeOptions, OutputFormat, process_bytes};
use crate::outputs::{OutputPlan, SourceGuard, key, resolve_dir};
use crate::recipe::{Operation, Recipe, ResizeFit};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportVariantSpec {
    pub id: String,
    pub label: String,
    pub suffix: String,
    pub format: OutputFormat,
    pub jpeg_quality: u8,
    pub operations: Vec<Operation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportTemplate {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub variants: Vec<ExportVariantSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportVariantSummary {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub report: ProcessReport,
}

#[derive(Debug, Clone)]
pub struct RenderedExportVariant {
    pub summary: ExportVariantSummary,
    pub image: RgbaImage,
    pub encoded: Vec<u8>,
    pub mime_type: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportPackSummary {
    pub template_id: String,
    pub template_label: String,
    pub source_bytes: usize,
    pub total_output_bytes: usize,
    pub total_duration_ms: f64,
    pub contact_sheet_path: Option<String>,
    pub variants: Vec<ExportVariantSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<AuditSummary>,
}

#[derive(Debug, Clone)]
pub struct RenderedExportPack {
    pub summary: ExportPackSummary,
    pub variants: Vec<RenderedExportVariant>,
    pub contact_sheet_png: Option<Vec<u8>>,
}

pub fn builtin_export_templates() -> Vec<ExportTemplate> {
    vec![
        ExportTemplate {
            id: "ecommerce-pack".into(),
            label: "E-Commerce Product Pack".into(),
            summary: "Hero 1600px JPEG, 1080px white padded marketplace square PNG, and 400px WebP thumbnail."
                .into(),
            variants: vec![
                ExportVariantSpec {
                    id: "hero-1600".into(),
                    label: "Hero 1600px".into(),
                    suffix: "hero-1600".into(),
                    format: OutputFormat::Jpeg,
                    jpeg_quality: 90,
                    operations: vec![
                        Operation::Resize {
                            width: Some(1600),
                            height: Some(1600),
                            fit: ResizeFit::Contain,
                        },
                        Operation::Sharpen {
                            amount: 0.20,
                            radius: 0.9,
                        },
                    ],
                },
                ExportVariantSpec {
                    id: "marketplace-1080".into(),
                    label: "Marketplace 1080²".into(),
                    suffix: "square-1080".into(),
                    format: OutputFormat::Png,
                    jpeg_quality: 92,
                    operations: vec![Operation::PadSquare {
                        size: 1080,
                        padding_percent: 8.0,
                        background: [255, 255, 255, 255],
                    }],
                },
                ExportVariantSpec {
                    id: "thumb-400".into(),
                    label: "Catalog Thumb 400px".into(),
                    suffix: "thumb-400".into(),
                    format: OutputFormat::Webp,
                    jpeg_quality: 90,
                    operations: vec![Operation::Resize {
                        width: Some(400),
                        height: Some(400),
                        fit: ResizeFit::Contain,
                    }],
                },
            ],
        },
        ExportTemplate {
            id: "social-pack".into(),
            label: "Social & Avatar Pack".into(),
            summary: "512px 1:1 avatar PNG, 1080px 4:5 portrait JPEG, and 1200x630 OG card JPEG."
                .into(),
            variants: vec![
                ExportVariantSpec {
                    id: "avatar-512".into(),
                    label: "Avatar 512²".into(),
                    suffix: "avatar-512".into(),
                    format: OutputFormat::Png,
                    jpeg_quality: 92,
                    operations: vec![
                        Operation::CenterCrop {
                            aspect_w: 1,
                            aspect_h: 1,
                        },
                        Operation::Resize {
                            width: Some(512),
                            height: Some(512),
                            fit: ResizeFit::Cover,
                        },
                    ],
                },
                ExportVariantSpec {
                    id: "feed-4x5".into(),
                    label: "Feed 4:5 (1080×1350)".into(),
                    suffix: "feed-1080x1350".into(),
                    format: OutputFormat::Jpeg,
                    jpeg_quality: 90,
                    operations: vec![
                        Operation::CenterCrop {
                            aspect_w: 4,
                            aspect_h: 5,
                        },
                        Operation::Resize {
                            width: Some(1080),
                            height: Some(1350),
                            fit: ResizeFit::Cover,
                        },
                    ],
                },
                ExportVariantSpec {
                    id: "og-1200x630".into(),
                    label: "Social OG 1200×630".into(),
                    suffix: "og-1200x630".into(),
                    format: OutputFormat::Jpeg,
                    jpeg_quality: 90,
                    operations: vec![Operation::Resize {
                        width: Some(1200),
                        height: Some(630),
                        fit: ResizeFit::Cover,
                    }],
                },
            ],
        },
        ExportTemplate {
            id: "web-responsive".into(),
            label: "Responsive Web Set".into(),
            summary: "Three clean lossless WebP breakpoints (1600px, 960px, 480px) for srcset."
                .into(),
            variants: vec![
                ExportVariantSpec {
                    id: "w-1600".into(),
                    label: "Desktop 1600w".into(),
                    suffix: "1600w".into(),
                    format: OutputFormat::Webp,
                    jpeg_quality: 90,
                    operations: vec![Operation::Resize {
                        width: Some(1600),
                        height: None,
                        fit: ResizeFit::Contain,
                    }],
                },
                ExportVariantSpec {
                    id: "w-960".into(),
                    label: "Tablet 960w".into(),
                    suffix: "960w".into(),
                    format: OutputFormat::Webp,
                    jpeg_quality: 90,
                    operations: vec![Operation::Resize {
                        width: Some(960),
                        height: None,
                        fit: ResizeFit::Contain,
                    }],
                },
                ExportVariantSpec {
                    id: "w-480".into(),
                    label: "Mobile 480w".into(),
                    suffix: "480w".into(),
                    format: OutputFormat::Webp,
                    jpeg_quality: 90,
                    operations: vec![Operation::Resize {
                        width: Some(480),
                        height: None,
                        fit: ResizeFit::Contain,
                    }],
                },
            ],
        },
        ExportTemplate {
            id: "document-pack".into(),
            label: "Document Delivery Pack".into(),
            summary: "Full-resolution crisp PNG archive plus 1400px compact JPEG share copy.".into(),
            variants: vec![
                ExportVariantSpec {
                    id: "archive-png".into(),
                    label: "Full PNG".into(),
                    suffix: "archive".into(),
                    format: OutputFormat::Png,
                    jpeg_quality: 92,
                    operations: vec![],
                },
                ExportVariantSpec {
                    id: "share-1400".into(),
                    label: "Share 1400px JPEG".into(),
                    suffix: "share-1400".into(),
                    format: OutputFormat::Jpeg,
                    jpeg_quality: 86,
                    operations: vec![Operation::Resize {
                        width: Some(1400),
                        height: Some(1400),
                        fit: ResizeFit::Contain,
                    }],
                },
            ],
        },
    ]
}

pub fn find_export_template(id: &str) -> Option<ExportTemplate> {
    let needle = id.trim().to_ascii_lowercase();
    builtin_export_templates()
        .into_iter()
        .find(|t| t.id.eq_ignore_ascii_case(&needle))
}

pub fn render_export_pack(
    input_bytes: &[u8],
    stem: &str,
    base_recipe: &Recipe,
    template: &ExportTemplate,
    include_contact_sheet: bool,
) -> Result<RenderedExportPack> {
    render_export_pack_with_audit(
        input_bytes,
        stem,
        base_recipe,
        template,
        include_contact_sheet,
        "balanced",
        &AuditPolicy::default(),
    )
}

pub fn render_export_pack_with_audit(
    input_bytes: &[u8],
    stem: &str,
    base_recipe: &Recipe,
    template: &ExportTemplate,
    include_contact_sheet: bool,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
) -> Result<RenderedExportPack> {
    base_recipe.validate()?;
    audit_policy.validate()?;
    let started = Instant::now();
    let safe_stem = sanitize_stem(stem);

    let mut rendered = Vec::with_capacity(template.variants.len());
    let mut summaries = Vec::with_capacity(template.variants.len());
    let mut audit_items = Vec::with_capacity(template.variants.len());
    let mut sheet_images = Vec::with_capacity(template.variants.len());
    let mut total_out_bytes = 0usize;

    for variant in &template.variants {
        let mut combined = base_recipe.clone();
        combined.operations.extend(variant.operations.clone());
        combined.validate()?;

        let processed = process_bytes(
            input_bytes,
            &combined,
            EncodeOptions {
                format: variant.format,
                jpeg_quality: variant.jpeg_quality,
                target_max_bytes: None,
            },
        )?;

        let filename = variant.filename(&safe_stem);
        total_out_bytes += processed.encoded.len();

        let item_audit = audit_processed_item_with_bytes(
            &variant.id,
            &variant.label,
            &filename,
            &processed.image,
            &processed.encoded,
            &processed.report,
            audit_policy,
        );
        audit_items.push(item_audit);

        let summary = ExportVariantSummary {
            id: variant.id.clone(),
            label: variant.label.clone(),
            filename,
            format: variant.format.as_str().to_string(),
            width: processed.report.after.width,
            height: processed.report.after.height,
            bytes: processed.encoded.len(),
            report: processed.report,
        };

        sheet_images.push(processed.image.clone());
        summaries.push(summary.clone());
        rendered.push(RenderedExportVariant {
            summary,
            image: processed.image,
            encoded: processed.encoded,
            mime_type: variant.format.mime_type(),
        });
    }

    let contact_sheet_png = if include_contact_sheet && !sheet_images.is_empty() {
        let sheet = build_contact_sheet(
            &sheet_images,
            &ContactSheetOptions {
                columns: sheet_images.len().min(3) as u32,
                tile_size: 260,
                padding: 16,
                ..ContactSheetOptions::default()
            },
        )?;
        Some(sheet.encoded_png)
    } else {
        None
    };

    let audit = summarize_audit(audit_policy_id, audit_policy, audit_items);
    let total_duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    Ok(RenderedExportPack {
        summary: ExportPackSummary {
            template_id: template.id.clone(),
            template_label: template.label.clone(),
            source_bytes: input_bytes.len(),
            total_output_bytes: total_out_bytes,
            total_duration_ms,
            contact_sheet_path: None,
            variants: summaries,
            audit: Some(audit),
        },
        variants: rendered,
        contact_sheet_png,
    })
}

pub fn write_export_pack(
    input_path: &Path,
    output_dir: &Path,
    base_recipe: &Recipe,
    template: &ExportTemplate,
    contact_sheet_path: Option<&Path>,
    overwrite: bool,
) -> Result<ExportPackSummary> {
    write_export_pack_with_audit(
        input_path,
        output_dir,
        base_recipe,
        template,
        contact_sheet_path,
        overwrite,
        "balanced",
        &AuditPolicy::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn write_export_pack_with_audit(
    input_path: &Path,
    output_dir: &Path,
    base_recipe: &Recipe,
    template: &ExportTemplate,
    contact_sheet_path: Option<&Path>,
    overwrite: bool,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
) -> Result<ExportPackSummary> {
    write_export_pack_with_outputs(
        input_path,
        output_dir,
        base_recipe,
        template,
        contact_sheet_path,
        overwrite,
        audit_policy_id,
        audit_policy,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn write_export_pack_with_outputs(
    input_path: &Path,
    output_dir: &Path,
    base_recipe: &Recipe,
    template: &ExportTemplate,
    contact_sheet_path: Option<&Path>,
    overwrite: bool,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
) -> Result<ExportPackSummary> {
    write_export_pack_with_gate(
        input_path,
        output_dir,
        base_recipe,
        template,
        contact_sheet_path,
        overwrite,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        None,
    )
    .map(|delivery| delivery.summary)
}

pub struct ExportPackDelivery {
    pub summary: ExportPackSummary,
    pub withheld_by_gate: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn write_export_pack_with_gate(
    input_path: &Path,
    output_dir: &Path,
    base_recipe: &Recipe,
    template: &ExportTemplate,
    contact_sheet_path: Option<&Path>,
    overwrite: bool,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    gate: Option<FailOnThreshold>,
) -> Result<ExportPackDelivery> {
    if let Some(sheet) = contact_sheet_path {
        crate::contact_sheet::check_contact_sheet_path(sheet)?;
    }
    let mut sources = SourceGuard::default();
    sources.lock_image(input_path, false)?;
    let bytes =
        std::fs::read(input_path).map_err(|e| PixelPatchError::path_io("read", input_path, e))?;
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");

    let mut plan = OutputPlan::under_root(key(&resolve_dir(output_dir)?));
    plan.input(input_path)?;
    if let Some(path) = recipe_path {
        plan.input(path)?;
    }
    let safe_stem = sanitize_stem(stem);
    for variant in &template.variants {
        plan.output(
            &output_dir.join(variant.filename(&safe_stem)),
            "export variant",
            overwrite,
        )?;
    }
    if let Some(sheet) = contact_sheet_path {
        plan.output(sheet, "contact sheet", overwrite)?;
    }
    if let Some(report) = report_path {
        plan.report_output(report, "--audit-report", overwrite)?;
    }
    let mut tx = plan.prepare()?;
    let mut rendered = render_export_pack_with_audit(
        &bytes,
        stem,
        base_recipe,
        template,
        contact_sheet_path.is_some(),
        audit_policy_id,
        audit_policy,
    )?;

    // Preserve the rendered audit and let the transaction drop its reservations
    // before any variant, sheet or report can be published.
    if let (Some(threshold), Some(audit)) = (gate, &rendered.summary.audit)
        && threshold.triggers(audit.overall_status)
    {
        return Ok(ExportPackDelivery {
            summary: rendered.summary,
            withheld_by_gate: true,
        });
    }

    for item in &rendered.variants {
        let dest = output_dir.join(&item.summary.filename);
        tx.stage(&dest, &item.encoded)?;
    }

    if let (Some(sheet_path), Some(sheet_bytes)) = (contact_sheet_path, &rendered.contact_sheet_png)
    {
        tx.stage(sheet_path, sheet_bytes)?;
        rendered.summary.contact_sheet_path = Some(sheet_path.display().to_string());
    }

    if let (Some(path), Some(audit)) = (report_path, &rendered.summary.audit) {
        tx.stage(path, serde_json::to_vec_pretty(audit)?)?;
    }
    tx.commit()?;
    Ok(ExportPackDelivery {
        summary: rendered.summary,
        withheld_by_gate: false,
    })
}

impl ExportVariantSpec {
    fn filename(&self, safe_stem: &str) -> String {
        format!("{safe_stem}-{}.{}", self.suffix, self.format.extension())
    }
}

fn sanitize_stem(stem: &str) -> String {
    let mut cleaned = String::new();
    let mut last_sep = false;
    for c in stem.trim().chars() {
        if cleaned.chars().count() >= 48 {
            break;
        }
        if c.is_alphanumeric() {
            cleaned.push(c);
            last_sep = false;
        } else if (c == '-' || c == '_' || c.is_whitespace()) && !cleaned.is_empty() && !last_sep {
            cleaned.push(if c.is_whitespace() { '_' } else { c });
            last_sep = true;
        }
    }
    let trimmed = cleaned.trim_matches(['-', '_']);
    if trimmed.is_empty() {
        "image".into()
    } else {
        trimmed.to_string()
    }
}
