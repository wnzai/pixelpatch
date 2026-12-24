use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::{PixelPatchError, Result};
use crate::metrics::ProcessReport;
use crate::ops::{OutputFormat, process_file};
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemResult {
    pub input: String,
    pub output: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<ProcessReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSummary {
    pub total_files: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub total_bytes_before: usize,
    pub total_bytes_after: usize,
    pub total_duration_ms: f64,
    pub items: Vec<BatchItemResult>,
}

pub fn run_batch(options: &BatchOptions, recipe: &Recipe) -> Result<BatchSummary> {
    recipe.validate()?;

    if !options.input_dir.exists() || !options.input_dir.is_dir() {
        return Err(PixelPatchError::BatchConflict(format!(
            "input directory does not exist or is not a folder: {}",
            options.input_dir.display()
        )));
    }

    std::fs::create_dir_all(&options.output_dir)?;

    let canon_in = std::fs::canonicalize(&options.input_dir)?;
    let canon_out = std::fs::canonicalize(&options.output_dir)?;
    if canon_in == canon_out && !options.overwrite {
        return Err(PixelPatchError::BatchConflict(
            "output directory matches input directory; pass --overwrite to allow in-place updates"
                .into(),
        ));
    }

    let started = Instant::now();
    let max_depth = if options.recursive { usize::MAX } else { 1 };

    let mut files: Vec<PathBuf> = WalkDir::new(&options.input_dir)
        .max_depth(max_depth)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_file() && is_supported_image(entry.path()))
        .map(|entry| entry.into_path())
        .collect();
    files.sort();

    let mut items = Vec::with_capacity(files.len());
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut total_before = 0usize;
    let mut total_after = 0usize;

    for input_path in files {
        let rel = input_path
            .strip_prefix(&options.input_dir)
            .unwrap_or(&input_path);
        let mut output_path = options.output_dir.join(rel);
        if let Some(fmt) = options.format_override {
            output_path.set_extension(fmt.extension());
        } else if OutputFormat::from_path(&output_path).is_none() {
            // Convert bmp/gif inputs cleanly to PNG unless another format is requested.
            output_path.set_extension("png");
        }

        if output_path.exists() && !options.overwrite {
            failed += 1;
            items.push(BatchItemResult {
                input: input_path.display().to_string(),
                output: output_path.display().to_string(),
                ok: false,
                report: None,
                error: Some("output file already exists (pass --overwrite to replace)".into()),
            });
            continue;
        }

        match process_file(
            &input_path,
            &output_path,
            recipe,
            options.format_override,
            options.jpeg_quality,
        ) {
            Ok(report) => {
                succeeded += 1;
                total_before += report.before.bytes;
                total_after += report.after.bytes;
                items.push(BatchItemResult {
                    input: input_path.display().to_string(),
                    output: output_path.display().to_string(),
                    ok: true,
                    report: Some(report),
                    error: None,
                });
            }
            Err(err) => {
                failed += 1;
                items.push(BatchItemResult {
                    input: input_path.display().to_string(),
                    output: output_path.display().to_string(),
                    ok: false,
                    report: None,
                    error: Some(err.to_string()),
                });
            }
        }
    }

    let total_duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    Ok(BatchSummary {
        total_files: items.len(),
        succeeded,
        failed,
        total_bytes_before: total_before,
        total_bytes_after: total_after,
        total_duration_ms,
        items,
    })
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
