use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::audit::{
    AuditPolicy, AuditSummary, audit_encoded_bytes, audit_failed_item,
    audit_processed_item_with_bytes, summarize_audit,
};
use crate::contact_sheet::{
    ContactSheetOptions, MAX_CONTACT_SHEET_TILES, build_contact_sheet_from_tiles,
    prepare_contact_sheet_tile,
};
use crate::error::{PixelPatchError, Result};
use crate::metrics::ProcessReport;
use crate::ops::{EncodeOptions, OutputFormat, decode_rgba, process_bytes};
use crate::recipe::Recipe;

const SUPPORTED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

#[derive(Debug, Clone)]
pub struct BatchOptions {
    pub input_dir: PathBuf,
    pub output_dir: PathBuf,
    pub recursive: bool,
    pub overwrite: bool,
    pub format_override: Option<OutputFormat>,
    pub jpeg_quality: u8,
    pub target_max_bytes: Option<usize>,
    pub contact_sheet: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemResult {
    pub input: String,
    pub output: String,
    pub ok: bool,
    /// The output already existed and `--overwrite` was not set, so the file
    /// was left untouched. Skipped items are neither written nor failed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<ProcessReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSummary {
    pub total_files: usize,
    pub succeeded: usize,
    /// Outputs that already existed and were kept because `--overwrite` was not set.
    #[serde(default)]
    pub skipped: usize,
    pub failed: usize,
    pub total_bytes_before: usize,
    pub total_bytes_after: usize,
    pub total_duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_sheet: Option<String>,
    /// Number of tiles included in `contact_sheet`, when generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_sheet_tiles: Option<usize>,
    /// Number of batch outputs omitted from `contact_sheet` because they exceeded
    /// the maximum tile cap (`MAX_CONTACT_SHEET_TILES`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_sheet_omitted: Option<usize>,
    pub items: Vec<BatchItemResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<AuditSummary>,
}

/// Key used to detect two batch jobs that would write the same file.
///
/// The default filesystems on macOS (APFS) and Windows (NTFS) ignore case, so
/// `Photo.png` and `photo.jpg` both land on one `photo.jpg`. Comparing raw
/// paths there would let the second job overwrite or skip the first job's
/// output, and an in-place batch would overwrite a different original.
fn collision_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        raw.to_lowercase()
    } else {
        raw.into_owned()
    }
}

pub fn run_batch(options: &BatchOptions, recipe: &Recipe) -> Result<BatchSummary> {
    run_batch_with_audit(options, recipe, "balanced", &AuditPolicy::default())
}

pub fn run_batch_with_audit(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
) -> Result<BatchSummary> {
    recipe.validate()?;
    audit_policy.validate()?;

    if let Some(sheet) = &options.contact_sheet {
        if sheet.is_dir() {
            return Err(PixelPatchError::BatchConflict(format!(
                "contact sheet path is a directory, not a file: {}",
                sheet.display()
            )));
        }
        crate::contact_sheet::check_contact_sheet_path(sheet)?;
        if sheet.exists() && !options.overwrite {
            return Err(PixelPatchError::BatchConflict(format!(
                "contact sheet already exists: {} (pass --overwrite to replace)",
                sheet.display()
            )));
        }
    }

    if !options.input_dir.exists() || !options.input_dir.is_dir() {
        return Err(PixelPatchError::BatchConflict(format!(
            "input directory does not exist or is not a folder: {}",
            options.input_dir.display()
        )));
    }

    std::fs::create_dir_all(&options.output_dir)
        .map_err(|e| PixelPatchError::path_io("create output directory", &options.output_dir, e))?;

    let canon_in = std::fs::canonicalize(&options.input_dir)
        .map_err(|e| PixelPatchError::path_io("resolve input directory", &options.input_dir, e))?;
    let canon_out = std::fs::canonicalize(&options.output_dir).map_err(|e| {
        PixelPatchError::path_io("resolve output directory", &options.output_dir, e)
    })?;
    if canon_in == canon_out && !options.overwrite {
        return Err(PixelPatchError::BatchConflict(format!(
            "output directory {} matches input directory; pass --overwrite to allow in-place updates",
            options.output_dir.display()
        )));
    }
    if options.recursive && canon_out != canon_in && canon_out.starts_with(&canon_in) {
        return Err(PixelPatchError::BatchConflict(format!(
            "output directory `{}` cannot be nested inside input directory `{}` when --recursive is enabled",
            options.output_dir.display(),
            options.input_dir.display()
        )));
    }

    let started = Instant::now();
    let max_depth = if options.recursive { usize::MAX } else { 1 };

    let mut files: Vec<PathBuf> = WalkDir::new(&options.input_dir)
        .max_depth(max_depth)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.file_type().is_file()
                && (is_supported_image(entry.path())
                    || crate::ops::unsupported_camera_extension(entry.path()).is_some())
        })
        .map(|entry| entry.into_path())
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(PixelPatchError::BatchConflict(format!(
            "no supported images in {}",
            options.input_dir.display()
        )));
    }

    let mut destinations = std::collections::HashSet::new();
    let mut jobs = Vec::with_capacity(files.len());
    let source_paths: std::collections::HashSet<_> = files
        .iter()
        .map(|p| collision_key(p.strip_prefix(&options.input_dir).unwrap_or(p)))
        .collect();
    for input in &files {
        let rel = input.strip_prefix(&options.input_dir).unwrap_or(input);
        let mut output = options.output_dir.join(rel);
        if let Some(fmt) = options.format_override {
            output.set_extension(fmt.extension());
        } else if OutputFormat::from_path(&output).is_none() {
            output.set_extension("png");
        }
        let dest = output.strip_prefix(&options.output_dir).unwrap_or(&output);
        let dest_key = collision_key(dest);
        if !destinations.insert(collision_key(&output))
            || (canon_in == canon_out
                && collision_key(rel) != dest_key
                && source_paths.contains(&dest_key))
        {
            return Err(PixelPatchError::BatchConflict(format!(
                "multiple files would overwrite {} during batch conversion",
                output.display()
            )));
        }
        if options
            .contact_sheet
            .as_ref()
            .is_some_and(|sheet| collision_key(sheet) == collision_key(&output))
        {
            return Err(PixelPatchError::BatchConflict(format!(
                "contact sheet conflicts with output {}",
                output.display()
            )));
        }
        jobs.push(output);
    }
    let mut items = Vec::with_capacity(files.len());
    let mut audit_items = Vec::with_capacity(files.len());
    let mut succeeded = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut total_before = 0usize;
    let mut total_after = 0usize;
    let mut sheet_tiles = Vec::new();
    let mut sheet_candidates = 0usize;

    for (input_path, output_path) in files.into_iter().zip(jobs) {
        let rel = input_path
            .strip_prefix(&options.input_dir)
            .unwrap_or(&input_path);
        let rel_display = rel.display().to_string();
        let fname = input_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string();
        let out_fname = output_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&fname)
            .to_string();

        if output_path.exists() && !options.overwrite {
            // Rerunning a batch must not report finished outputs as failures.
            // The existing file is kept untouched, but it is still audited
            // read-only so a `--fail-on` gate judges what is on disk instead
            // of passing on an empty run.
            skipped += 1;
            audit_items.push(match std::fs::read(&output_path) {
                Ok(bytes) => {
                    if options.contact_sheet.is_some()
                        && let Ok((img, _)) = decode_rgba(&bytes)
                    {
                        sheet_candidates += 1;
                        if sheet_tiles.len() < MAX_CONTACT_SHEET_TILES {
                            sheet_tiles.push(prepare_contact_sheet_tile(
                                &img,
                                ContactSheetOptions::BATCH_TILE_SIZE,
                            ));
                        }
                    }
                    audit_encoded_bytes(
                        rel_display.clone(),
                        fname.clone(),
                        out_fname.clone(),
                        &bytes,
                        audit_policy,
                    )
                }
                Err(err) => audit_failed_item(
                    rel_display.clone(),
                    fname.clone(),
                    out_fname.clone(),
                    PixelPatchError::path_io("read existing output", &output_path, err).to_string(),
                ),
            });
            items.push(BatchItemResult {
                input: input_path.display().to_string(),
                output: output_path.display().to_string(),
                ok: false,
                skipped: true,
                report: None,
                error: None,
            });
            continue;
        }

        let format = options
            .format_override
            .or_else(|| OutputFormat::from_path(&output_path))
            .or_else(|| OutputFormat::from_path(&input_path))
            .unwrap_or(OutputFormat::Png);

        let process_outcome = std::fs::read(&input_path)
            .map_err(|e| PixelPatchError::path_io("read", &input_path, e))
            .and_then(|bytes| {
                process_bytes(
                    &bytes,
                    recipe,
                    EncodeOptions {
                        format,
                        jpeg_quality: options.jpeg_quality,
                        target_max_bytes: options.target_max_bytes,
                    },
                )
            })
            .and_then(|processed| {
                if let Some(parent) = output_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| PixelPatchError::path_io("create directory", parent, e))?;
                }
                crate::fsutil::write_atomic(&output_path, &processed.encoded)
                    .map_err(|e| PixelPatchError::path_io("write", &output_path, e))?;
                Ok(processed)
            });

        match process_outcome {
            Ok(processed) => {
                succeeded += 1;
                total_before += processed.report.before.bytes;
                total_after += processed.report.after.bytes;
                audit_items.push(audit_processed_item_with_bytes(
                    rel_display,
                    fname,
                    out_fname,
                    &processed.image,
                    &processed.encoded,
                    &processed.report,
                    audit_policy,
                ));
                if options.contact_sheet.is_some() {
                    sheet_candidates += 1;
                    if sheet_tiles.len() < MAX_CONTACT_SHEET_TILES {
                        sheet_tiles.push(prepare_contact_sheet_tile(
                            &processed.image,
                            ContactSheetOptions::BATCH_TILE_SIZE,
                        ));
                    }
                }
                items.push(BatchItemResult {
                    input: input_path.display().to_string(),
                    output: output_path.display().to_string(),
                    ok: true,
                    skipped: false,
                    report: Some(processed.report),
                    error: None,
                });
            }
            Err(err) => {
                failed += 1;
                let msg = err.to_string();
                audit_items.push(audit_failed_item(
                    rel_display,
                    fname,
                    out_fname,
                    msg.clone(),
                ));
                items.push(BatchItemResult {
                    input: input_path.display().to_string(),
                    output: output_path.display().to_string(),
                    ok: false,
                    skipped: false,
                    report: None,
                    error: Some(msg),
                });
            }
        }
    }

    let mut contact_sheet_written = None;
    let mut contact_sheet_tiles = None;
    let mut contact_sheet_omitted = None;
    if let Some(sheet_path) = &options.contact_sheet
        && !sheet_tiles.is_empty()
    {
        let sheet = build_contact_sheet_from_tiles(
            &sheet_tiles,
            &ContactSheetOptions::for_batch(sheet_tiles.len()),
        )?;
        if let Some(parent) = sheet_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| PixelPatchError::path_io("create directory", parent, e))?;
        }
        crate::fsutil::write_atomic(sheet_path, &sheet.encoded_png)
            .map_err(|e| PixelPatchError::path_io("write contact sheet", sheet_path, e))?;
        contact_sheet_written = Some(sheet_path.display().to_string());
        contact_sheet_tiles = Some(sheet.tiles);
        let omitted = sheet_candidates.saturating_sub(sheet.tiles);
        if omitted > 0 {
            contact_sheet_omitted = Some(omitted);
        }
    }

    let audit = summarize_audit(audit_policy_id, audit_policy, audit_items);
    let total_duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    Ok(BatchSummary {
        total_files: items.len(),
        succeeded,
        skipped,
        failed,
        total_bytes_before: total_before,
        total_bytes_after: total_after,
        total_duration_ms,
        contact_sheet: contact_sheet_written,
        contact_sheet_tiles,
        contact_sheet_omitted,
        items,
        audit: Some(audit),
    })
}

impl BatchSummary {
    /// One-line human summary, e.g.
    /// `5 written · 7 skipped (already exist, pass --overwrite) · 0 failed`.
    pub fn counts_line(&self) -> String {
        let mut line = format!("{} written", self.succeeded);
        if self.skipped > 0 {
            line.push_str(&format!(
                " · {} skipped (already exist, pass --overwrite)",
                self.skipped
            ));
        }
        line.push_str(&format!(" · {} failed", self.failed));
        line
    }

    /// Second summary line. When this run wrote nothing (every file skipped
    /// or failed), say so plainly instead of the misleading `0 B -> 0 B`.
    pub fn bytes_line(&self) -> String {
        if self.succeeded == 0 {
            "No new files written".into()
        } else {
            format!(
                "Total bytes: {} B -> {} B",
                self.total_bytes_before, self.total_bytes_after
            )
        }
    }
}

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
