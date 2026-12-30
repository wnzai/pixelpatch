use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::audit::{
    AuditPolicy, AuditSummary, FailOnThreshold, audit_decoded_bytes, audit_existing_source,
    audit_failed_item, audit_processed_item_with_bytes, summarize_audit,
};
use crate::contact_sheet::{BatchSheet, MAX_CONTACT_SHEET_TILES};
use crate::error::{PixelPatchError, Result};
use crate::metrics::ProcessReport;
use crate::ops::{EncodeOptions, OutputFormat, decode_rgba, process_bytes_with_step};
use crate::outputs::{OutputPlan, SourceGuard, key, resolve_dir};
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

/// Delivery outcome on a verification abort, independent of audit severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Error,
    RolledBack,
    Verified,
}

/// Counts before staged images are folded into the legacy failed total.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct VerificationAbort {
    pub errors: usize,
    pub rolled_back: usize,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_status: Option<VerificationStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSummary {
    pub total_files: usize,
    pub succeeded: usize,
    /// Outputs that already existed and were kept because `--overwrite` was not set.
    #[serde(default)]
    pub skipped: usize,
    /// Number of existing outputs matched byte for byte in verification mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_existing: Option<usize>,
    /// Only set when a verification or processing error cancels publication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_abort: Option<VerificationAbort>,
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

pub fn run_batch(options: &BatchOptions, recipe: &Recipe) -> Result<BatchSummary> {
    run_batch_with_audit(options, recipe, "balanced", &AuditPolicy::default())
}

pub fn run_batch_with_audit(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
) -> Result<BatchSummary> {
    run_batch_with_outputs(options, recipe, audit_policy_id, audit_policy, None, None)
}

pub fn run_batch_with_outputs(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
) -> Result<BatchSummary> {
    run_batch_with_resume(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        ResumeMode::Skip,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeMode {
    Skip,
    VerifyExisting,
}

pub fn run_batch_with_resume(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
) -> Result<BatchSummary> {
    run_batch_with_diagnostics(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        |_| {},
    )
}

/// Report possible partial publication before staging, separately from the
/// structured batch summary and per-item verification diagnostics.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_with_diagnostics(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    mut warn: impl FnMut(&Path),
) -> Result<BatchSummary> {
    run_batch_with_publication_check(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        |transactions| {
            for dir in transactions {
                warn(dir);
            }
            Ok(())
        },
    )
}

/// Inspect all affected transaction directories before creating any staging
/// files. Returning an error here aborts the batch before image or auxiliary
/// writes. This preflight does not lock the destination against later changes.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_with_publication_check(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    check: impl FnOnce(&[PathBuf]) -> Result<()>,
) -> Result<BatchSummary> {
    run_batch_with_gate(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        check,
        None,
    )
    .map(|delivery| delivery.summary)
}

pub struct BatchDelivery {
    pub summary: BatchSummary,
    /// Some even when all images were skipped and only auxiliaries were withheld.
    pub withheld_by_gate: Option<usize>,
}

#[allow(clippy::too_many_arguments)]
pub fn run_batch_with_gate(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    check: impl FnOnce(&[PathBuf]) -> Result<()>,
    gate: Option<FailOnThreshold>,
) -> Result<BatchDelivery> {
    run_batch_with_report_encoder(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        check,
        gate,
        |audit, _| Ok(serde_json::to_vec_pretty(audit)?),
    )
}

/// Like `run_batch_with_gate`, with a custom report encoding inside the same
/// transaction. The encoder receives paired audit and processing rows in scan
/// order only when a report will be staged. A commit error still aborts delivery.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_with_report_encoder(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    check: impl FnOnce(&[PathBuf]) -> Result<()>,
    gate: Option<FailOnThreshold>,
    encode_report: impl FnOnce(&AuditSummary, &[BatchItemResult]) -> Result<Vec<u8>>,
) -> Result<BatchDelivery> {
    run_batch_with_delivery_encoder(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        check,
        gate,
        false,
        |audit, items, _| encode_report(audit, items),
    )
}

/// As in `run_batch_with_report_encoder`, optionally collecting SHA-256 over the
/// encoded image bytes. The last slice is empty when disabled. When enabled,
/// each row has a digest or None if no complete, decodable output was available.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_with_delivery_encoder(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    check: impl FnOnce(&[PathBuf]) -> Result<()>,
    gate: Option<FailOnThreshold>,
    include_sha256: bool,
    encode_report: impl FnOnce(&AuditSummary, &[BatchItemResult], &[Option<String>]) -> Result<Vec<u8>>,
) -> Result<BatchDelivery> {
    run_batch_with_image_encoder(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        check,
        gate,
        include_sha256,
        |audit, items, images| {
            let hashes: Vec<_> = images.into_iter().map(|image| image.sha256).collect();
            encode_report(audit, items, &hashes)
        },
    )
}

/// Evidence attached to a published batch image, in scan order.
#[derive(Clone, Default)]
pub struct DeliveryImage {
    pub sha256: Option<String>,
    pub output_relative_path: Option<String>,
}

// Use the actual job path before any lossy display conversion. A backslash
// within a Unix component is a filename character, not a directory separator.
fn relative_output(root: &Path, output: &Path) -> Option<String> {
    let mut name = String::new();
    for component in output.strip_prefix(root).ok()?.components() {
        let std::path::Component::Normal(part) = component else {
            return None;
        };
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(part.to_str()?);
    }
    (!name.is_empty()).then_some(name)
}

/// Like `run_batch_with_delivery_encoder`, passing the planned output location
/// alongside each digest. The last vector is empty when disabled.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_with_image_encoder(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    check: impl FnOnce(&[PathBuf]) -> Result<()>,
    gate: Option<FailOnThreshold>,
    include_delivery: bool,
    encode_report: impl FnOnce(&AuditSummary, &[BatchItemResult], Vec<DeliveryImage>) -> Result<Vec<u8>>,
) -> Result<BatchDelivery> {
    run_batch_observing_errors(
        options,
        recipe,
        audit_policy_id,
        audit_policy,
        recipe_path,
        report_path,
        resume,
        check,
        gate,
        include_delivery,
        encode_report,
        |_, _, _| {},
    )
}

/// Observe direct failures before serialization, in result order.
#[allow(clippy::too_many_arguments)]
pub fn run_batch_observing_errors(
    options: &BatchOptions,
    recipe: &Recipe,
    audit_policy_id: &str,
    audit_policy: &AuditPolicy,
    recipe_path: Option<&Path>,
    report_path: Option<&Path>,
    resume: ResumeMode,
    check: impl FnOnce(&[PathBuf]) -> Result<()>,
    gate: Option<FailOnThreshold>,
    include_delivery: bool,
    encode_report: impl FnOnce(&AuditSummary, &[BatchItemResult], Vec<DeliveryImage>) -> Result<Vec<u8>>,
    mut observe: impl FnMut(usize, usize, &PixelPatchError),
) -> Result<BatchDelivery> {
    let verify = resume == ResumeMode::VerifyExisting;
    if verify && options.overwrite {
        return Err(PixelPatchError::BatchConflict(
            "--verify-existing conflicts with --overwrite".into(),
        ));
    }
    recipe.validate()?;
    audit_policy.validate()?;

    if let Some(sheet) = &options.contact_sheet {
        crate::contact_sheet::check_contact_sheet_path(sheet)?;
    }

    if !options.input_dir.exists() || !options.input_dir.is_dir() {
        return Err(PixelPatchError::BatchConflict(format!(
            "input directory does not exist or is not a folder: {}",
            options.input_dir.display()
        )));
    }

    let canon_in = key(&resolve_dir(&options.input_dir)?);
    let canon_out = key(&resolve_dir(&options.output_dir)?);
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
    let mut sources = SourceGuard::default();
    let in_place = canon_in == canon_out;
    sources.lock_directory(&options.input_dir, in_place)?;
    let files = scan_images(&options.input_dir, options.recursive)?;
    if files.is_empty() {
        return Err(PixelPatchError::BatchConflict(format!(
            "no supported images in {}",
            options.input_dir.display()
        )));
    }

    let mut plan = OutputPlan::under_root(canon_out);
    for file in &files {
        sources.lock_image(file, in_place)?;
        plan.input(file)?;
    }
    if let Some(path) = recipe_path {
        plan.recipe(path)?;
    }
    let mut jobs: Vec<PathBuf> = Vec::with_capacity(files.len());
    for input in &files {
        let rel = input.strip_prefix(&options.input_dir).map_err(|_| {
            PixelPatchError::BatchConflict(format!(
                "input `{}` outside `{}`",
                input.display(),
                options.input_dir.display()
            ))
        })?;
        let mut output = options.output_dir.join(rel);
        if let Some(fmt) = options.format_override {
            output.set_extension(fmt.extension());
        } else if OutputFormat::from_path(&output).is_none() {
            output.set_extension("png");
        }
        plan.image_job(input, &output);
        jobs.push(output);
    }
    // Group planned outputs by name only, without filesystem queries, so a
    // conflict can name every input sharing an output, not just one pair.
    let mut groups: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (index, output) in jobs.iter().enumerate() {
        let rel = output.strip_prefix(&options.output_dir).unwrap_or(output);
        groups.entry(key(rel)).or_default().push(index);
    }
    let mut shared: Vec<_> = groups
        .into_values()
        .filter(|members| members.len() > 1)
        .collect();
    shared.sort();
    plan.shared_outputs(
        shared
            .into_iter()
            .map(|members| {
                let inputs = members.iter().map(|&i| files[i].clone()).collect();
                (jobs[members[0]].clone(), inputs)
            })
            .collect(),
    );
    for (input, output) in files.iter().zip(&jobs) {
        plan.image(output, input, options.overwrite, true)?;
    }
    if verify {
        plan.verified_auxiliaries(options.contact_sheet.as_deref(), report_path)?;
    } else {
        plan.batch_auxiliaries(
            options.contact_sheet.as_deref(),
            report_path,
            options.overwrite,
        )?;
    }
    if !in_place {
        let mut transactions: Vec<_> = plan.publishing_transactions().collect();
        if !transactions.is_empty() {
            transactions.sort();
            check(&transactions)?;
        }
    }
    let mut tx = plan.prepare()?;

    let mut items = Vec::with_capacity(files.len());
    let mut audit_items = Vec::with_capacity(files.len());
    let mut succeeded = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut total_before = 0usize;
    let mut total_after = 0usize;
    let mut sheet = if options.contact_sheet.is_some() {
        let capacity = files.len().min(MAX_CONTACT_SHEET_TILES);
        Some(BatchSheet::new(capacity)?)
    } else {
        None
    };
    let mut sheet_candidates = 0usize;

    let mut images = (include_delivery && report_path.is_some())
        .then(|| vec![DeliveryImage::default(); files.len()]);
    for (index, (input_path, output_path)) in files.into_iter().zip(jobs).enumerate() {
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

        let existing = output_path.exists() && !options.overwrite;
        if existing && !verify {
            // A kept file has an address even when we cannot read or decode it.
            if let Some(rows) = &mut images {
                rows[index].output_relative_path =
                    relative_output(&options.output_dir, &output_path);
            }
            // Rerunning a batch must not report finished outputs as failures.
            // The existing file is kept untouched, but it is still audited
            // read-only so a `--fail-on` gate judges what is on disk instead
            // of passing on an empty run.
            skipped += 1;
            items.push(BatchItemResult {
                verification_status: None,
                input: input_path.display().to_string(),
                output: output_path.display().to_string(),
                ok: false,
                skipped: true,
                report: None,
                error: None,
            });

            let output = std::fs::File::open(&output_path)
                .and_then(read_for_resume)
                .map_err(|err| PixelPatchError::path_io("read existing output", &output_path, err))
                .and_then(|bytes| {
                    let (img, fmt) = decode_rgba(&bytes).map_err(|err| {
                        PixelPatchError::Audit(format!(
                            "cannot decode existing output `{}`: {err}",
                            output_path.display()
                        ))
                    })?;
                    Ok((bytes, img, fmt))
                });
            let (bytes, img, fmt) = match output {
                Ok(decoded) => decoded,
                Err(err) => {
                    audit_items.push(audit_failed_item(
                        rel_display,
                        fname,
                        out_fname,
                        err.to_string(),
                    ));
                    continue;
                }
            };
            if let Some(rows) = &mut images {
                rows[index].sha256 = Some(format!("{:x}", Sha256::digest(&bytes)));
            }
            if let Some(builder) = &mut sheet {
                sheet_candidates += 1;
                builder.add_image(&img)?;
            }
            let mut audit = audit_decoded_bytes(
                rel_display,
                fname,
                out_fname,
                &bytes,
                &img,
                fmt,
                audit_policy,
            );
            audit_existing_source(&mut audit, &img, &input_path, recipe, audit_policy);
            audit_items.push(audit);
            continue;
        }

        let format = options
            .format_override
            .or_else(|| OutputFormat::from_path(&output_path))
            .or_else(|| OutputFormat::from_path(&input_path))
            .unwrap_or(OutputFormat::Png);

        let mut step = 0;
        let process_outcome = std::fs::read(&input_path)
            .map_err(|e| PixelPatchError::path_io("read", &input_path, e))
            .and_then(|bytes| {
                process_bytes_with_step(
                    &bytes,
                    recipe,
                    EncodeOptions {
                        format,
                        jpeg_quality: options.jpeg_quality,
                        target_max_bytes: options.target_max_bytes,
                    },
                    &mut step,
                )
            });

        let process_outcome = if existing {
            process_outcome.and_then(|processed| {
                verify_existing(&output_path, &processed.encoded)?;
                Ok(processed)
            })
        } else {
            process_outcome
        };

        match process_outcome {
            Ok(processed) => {
                if existing {
                    skipped += 1;
                } else {
                    tx.stage(&output_path, &processed.encoded)?;
                    succeeded += 1;
                    total_before += processed.report.before.bytes;
                    total_after += processed.report.after.bytes;
                }
                // This exact buffer was either staged or compared through EOF.
                if let Some(rows) = &mut images {
                    rows[index].output_relative_path =
                        relative_output(&options.output_dir, &output_path);
                    rows[index].sha256 = Some(format!("{:x}", Sha256::digest(&processed.encoded)));
                }
                audit_items.push(audit_processed_item_with_bytes(
                    rel_display,
                    fname,
                    out_fname,
                    &processed.image,
                    &processed.encoded,
                    &processed.report,
                    audit_policy,
                ));
                if let Some(builder) = &mut sheet {
                    sheet_candidates += 1;
                    builder.add_image(&processed.image)?;
                }
                items.push(BatchItemResult {
                    verification_status: None,
                    input: input_path.display().to_string(),
                    output: output_path.display().to_string(),
                    ok: !existing,
                    skipped: existing,
                    report: (!existing).then_some(processed.report),
                    error: None,
                });
            }
            // A retry of an in-place batch must start from the original set.
            // Dropping the transaction discards any images staged so far.
            Err(err) if in_place => {
                return Err(PixelPatchError::BatchConflict(format!(
                    "in-place batch aborted at `{}`: {err}",
                    input_path.display()
                )));
            }
            Err(err) => {
                observe(items.len(), step, &err);
                failed += 1;
                if verify {
                    // Keep collecting diagnostics, but stop drawing discarded tiles.
                    sheet = None;
                }
                let msg = if existing {
                    format!(
                        "Cannot verify existing output `{}` against `{}`: {err}",
                        output_path.display(),
                        input_path.display()
                    )
                } else {
                    err.to_string()
                };
                audit_items.push(audit_failed_item(
                    rel_display,
                    fname,
                    out_fname,
                    msg.clone(),
                ));
                items.push(BatchItemResult {
                    verification_status: None,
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

    // A failed strict run publishes nothing. Reflect discarded work in the
    // summary so neither the CLI nor JSON claims a staged image was written.
    let abort = verify && failed > 0;
    let verification_abort = abort.then_some(VerificationAbort {
        errors: failed,
        rolled_back: succeeded,
    });
    if abort {
        for (item, audit) in items.iter_mut().zip(&mut audit_items) {
            // Capture the real outcome before rollback makes both groups
            // look identical to older readers (ok=false and an error).
            item.verification_status = Some(if item.skipped {
                VerificationStatus::Verified
            } else if item.ok {
                VerificationStatus::RolledBack
            } else {
                VerificationStatus::Error
            });
            if item.ok {
                let message = "Not published because the verified batch failed";
                item.ok = false;
                item.report = None;
                item.error = Some(message.into());
                *audit = audit_failed_item(&audit.id, &audit.label, &audit.filename, message);
            }
        }
        failed += succeeded;
        succeeded = 0;
        total_before = 0;
        total_after = 0;
    }

    let mut contact_sheet_written = None;
    let mut contact_sheet_tiles = None;
    let mut contact_sheet_omitted = None;
    let audit = summarize_audit(audit_policy_id, audit_policy, audit_items);
    // Verification failures retain their own diagnostics. A quality refusal
    // keeps the actual audit intact and counts only real processing errors.
    let withheld_by_gate = gate
        .filter(|threshold| !abort && threshold.triggers(audit.overall_status))
        .map(|_| succeeded);
    if withheld_by_gate.is_some() {
        for item in &mut items {
            if item.ok {
                item.ok = false;
                item.report = None;
            }
        }
        succeeded = 0;
        total_before = 0;
        total_after = 0;
    } else if !abort {
        if let (Some(sheet_path), Some(builder)) = (&options.contact_sheet, sheet)
            && sheet_candidates > 0
        {
            let tiles = tx.stage_with(sheet_path, |file| builder.finish_into(file))?;
            contact_sheet_written = Some(sheet_path.display().to_string());
            contact_sheet_tiles = Some(tiles);
            let omitted = sheet_candidates.saturating_sub(tiles);
            if omitted > 0 {
                contact_sheet_omitted = Some(omitted);
            }
        }
        if let Some(path) = report_path {
            tx.stage(
                path,
                encode_report(&audit, &items, images.unwrap_or_default())?,
            )?;
        }
        tx.commit()?;
    }
    let total_duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    Ok(BatchDelivery {
        withheld_by_gate,
        summary: BatchSummary {
            total_files: items.len(),
            succeeded,
            skipped,
            verified_existing: verify.then_some(skipped),
            verification_abort,
            failed,
            total_bytes_before: total_before,
            total_bytes_after: total_after,
            total_duration_ms,
            contact_sheet: contact_sheet_written,
            contact_sheet_tiles,
            contact_sheet_omitted,
            items,
            audit: Some(audit),
        },
    })
}

// Only ordinary resume audits decode the old output. Keep an unrecognized
// prefix for the normal decoder diagnostic, without buffering its payload.
// A recognized signature alone says nothing about validity or metadata: pass
// the entire file on to the existing decoder and audit, reusing the prefix.
fn read_for_resume(mut file: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(crate::ops::IMAGE_PROBE_BYTES);
    file.by_ref()
        .take(crate::ops::IMAGE_PROBE_BYTES as u64)
        .read_to_end(&mut bytes)?;
    if crate::ops::probe_image(&bytes).is_ok() {
        file.read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

fn verify_existing(path: &Path, expected: &[u8]) -> Result<()> {
    let read_error = |err| PixelPatchError::path_io("read existing output", path, err);
    let file = std::fs::File::open(path).map_err(read_error)?;
    let size = file.metadata().map_err(read_error)?.len();
    if !matches_encoded(file, size, expected).map_err(read_error)? {
        return Err(PixelPatchError::BatchConflict(format!(
            "output bytes differ (existing {} B, recomputed {} B). Verification compares encoded bytes and cannot determine the cause. Keep the old files and retry with a new --output-dir and fresh --audit-report and --contact-sheet paths if used",
            size,
            expected.len()
        )));
    }
    Ok(())
}

const VERIFY_CHUNK: usize = 16 * 1024;

fn matches_encoded(mut file: impl Read, size: u64, mut expected: &[u8]) -> io::Result<bool> {
    if size != expected.len() as u64 {
        return Ok(false);
    }
    // Metadata is just a fast rejection. Even after a matching final chunk,
    // confirm EOF rather than trusting the length observed before the read.
    let mut buf = [0; VERIFY_CHUNK];
    loop {
        match file.read(&mut buf) {
            Ok(0) => return Ok(expected.is_empty()),
            Ok(n) => {
                let Some(rest) = expected.strip_prefix(&buf[..n]) else {
                    return Ok(false);
                };
                expected = rest;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

impl BatchSummary {
    /// One-line human summary, e.g.
    /// `5 written · 7 skipped (kept, not compared with this recipe) · 0 failed`.
    pub fn counts_line(&self) -> String {
        let mut line = format!("{} written", self.succeeded);
        if self.skipped > 0 {
            line.push_str(&format!(" · {} skipped", self.skipped));
            if self.verified_existing.is_none() {
                line.push_str(" (kept, not compared with this recipe)");
            }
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

/// Explicit input roots may be links. Never follow links encountered inside
/// the tree, and fail on traversal errors rather than preflighting a subset.
pub fn scan_images(root: &Path, recursive: bool) -> Result<Vec<PathBuf>> {
    crate::outputs::ensure_user_path(&std::fs::canonicalize(root)?)?;
    let max_depth = if recursive { usize::MAX } else { 1 };
    let mut files = Vec::new();
    let mut entries = WalkDir::new(root).max_depth(max_depth).into_iter();
    while let Some(entry) = entries.next() {
        let entry = entry.map_err(|err| {
            let path = err.path().unwrap_or(root).to_owned();
            PixelPatchError::path_io("scan", &path, err.into())
        })?;
        if entry.file_type().is_dir() && crate::outputs::is_staging(entry.path())? {
            entries.skip_current_dir();
            continue;
        }
        if entry.file_type().is_file()
            && (is_supported_image(entry.path())
                || crate::ops::unsupported_camera_extension(entry.path()).is_some())
        {
            files.push(entry.into_path());
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_failure_after_sheet_staging_leaves_the_previous_delivery_intact() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let input_dir = root.join("in");
        let output_dir = root.join("out");
        let sheet = root.join("sheet.png");
        let report = root.join("audit.json");
        std::fs::create_dir(&input_dir).unwrap();
        std::fs::create_dir(&output_dir).unwrap();
        let sample = crate::fixture::generate_sample_png_bytes(48, 32).unwrap();
        for i in 0..5 {
            std::fs::write(input_dir.join(format!("{i}.png")), &sample).unwrap();
        }
        let old = output_dir.join("0.png");
        std::fs::write(&old, b"old image").unwrap();
        std::fs::write(&sheet, b"old sheet").unwrap();
        std::fs::write(&report, b"old report").unwrap();
        let options = BatchOptions {
            input_dir,
            output_dir: output_dir.clone(),
            recursive: false,
            overwrite: true,
            format_override: None,
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: Some(sheet.clone()),
        };
        let failure = run_batch_with_report_encoder(
            &options,
            &Recipe::default(),
            "balanced",
            &AuditPolicy::default(),
            None,
            Some(&report),
            ResumeMode::Skip,
            |_| Ok(()),
            None,
            |_, _| Err(std::io::Error::other("injected report error").into()),
        );
        assert!(
            failure
                .err()
                .unwrap()
                .to_string()
                .contains("injected report error")
        );
        assert_eq!(std::fs::read(&old).unwrap(), b"old image");
        assert_eq!(std::fs::read(&sheet).unwrap(), b"old sheet");
        assert_eq!(std::fs::read(&report).unwrap(), b"old report");
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 4);
        assert_eq!(std::fs::read_dir(&output_dir).unwrap().count(), 1);

        let summary = run_batch_with_outputs(
            &options,
            &Recipe::default(),
            "balanced",
            &AuditPolicy::default(),
            None,
            Some(&report),
        )
        .unwrap();
        assert_eq!(summary.contact_sheet_tiles, Some(5));
        assert_eq!(std::fs::read_dir(&output_dir).unwrap().count(), 5);
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 4);
        assert!(image::open(sheet).is_ok());
        assert!(serde_json::from_slice::<AuditSummary>(&std::fs::read(report).unwrap()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn delivery_path_requires_lossless_relative_components_only() {
        use std::os::unix::ffi::OsStrExt;
        let root = Path::new(std::ffi::OsStr::from_bytes(b"/private-\xff"));
        assert_eq!(
            relative_output(root, &root.join(r"a\b/photo.jpg")).as_deref(),
            Some(r"a\b/photo.jpg")
        );
        let bad = std::ffi::OsStr::from_bytes(b"folder-\xff/photo.png");
        assert_eq!(relative_output(root, &root.join(bad)), None);
        assert_eq!(relative_output(root, &root.join("../other.png")), None);
        assert_eq!(relative_output(root, Path::new("/other.png")), None);
    }

    #[test]
    fn resume_probe_bounds_rejected_reads_and_preserves_recognized_streams() {
        struct Fault;
        impl Read for Fault {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "unreadable tail",
                ))
            }
        }

        // A one-byte short read must not terminate probing. The reader fails
        // if even one byte beyond the complete prefix is requested.
        for brand in [b"heic", b"avif", b"none"] {
            let mut prefix = [0; 64];
            prefix[..4].copy_from_slice(&128u32.to_be_bytes());
            prefix[4..8].copy_from_slice(b"ftyp");
            prefix[60..64].copy_from_slice(brand);
            let reader = prefix[..1].chain(&prefix[1..]).chain(Fault);
            let bytes = read_for_resume(reader).unwrap();
            assert_eq!(bytes, prefix);
            assert_eq!(
                decode_rgba(&bytes).unwrap_err().to_string(),
                decode_rgba(&[prefix, [0; 64]].concat())
                    .unwrap_err()
                    .to_string()
            );
        }

        // Recognized signatures, even for a disabled codec or a malformed
        // body, must still see any read error in the remaining bytes.
        for magic in [
            b"BM".as_slice(),
            b"II*\0",
            b"GIF89a",
            b"RIFF1234WEBP",
            b"\x89PNG\r\n\x1a\n",
            b"\xff\xd8\xff",
        ] {
            let mut bytes = vec![0; 8193];
            bytes[..magic.len()].copy_from_slice(magic);
            let short = bytes[..1].chain(&bytes[1..]);
            assert_eq!(read_for_resume(short).unwrap(), bytes);
            let broken = bytes.as_slice().chain(Fault);
            assert_eq!(
                read_for_resume(broken).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        }
        assert!(read_for_resume(io::empty()).unwrap().is_empty());
        assert_eq!(
            read_for_resume(Fault).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn verification_checks_the_stream_even_if_the_reported_size_matches() {
        for len in [0, VERIFY_CHUNK, 3 * VERIFY_CHUNK + 7] {
            let bytes: Vec<u8> = (0..len).map(|i| i as u8).collect();
            let size = len as u64;
            assert!(matches_encoded(bytes.as_slice(), size, &bytes).unwrap());
            // The first read stops at one byte. The remainder is not aligned
            // with the comparison buffer, including at the last read.
            if len > 0 {
                let short = bytes[..1].chain(&bytes[1..]);
                assert!(matches_encoded(short, size, &bytes).unwrap());
                assert!(!matches_encoded(&bytes[..len - 1], size, &bytes).unwrap());
            }
            let longer = bytes.as_slice().chain(&[42][..]);
            assert!(!matches_encoded(longer, size, &bytes).unwrap());
        }
    }

    #[test]
    fn verification_rejects_size_before_reading_and_propagates_late_errors() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read failed"))
            }
        }

        assert!(!matches_encoded(Broken, u64::MAX, b"x").unwrap());
        assert!(!matches_encoded(Broken, 0, b"x").unwrap());
        // A failed EOF probe is not a match, even after every expected byte.
        let reader = b"x".as_slice().chain(Broken);
        let err = matches_encoded(reader, 1, b"x").unwrap_err();
        assert_eq!(err.to_string(), "read failed");
    }
}
