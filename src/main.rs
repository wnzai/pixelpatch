mod batch_cli_output;
mod verify_delivery;

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use batch_cli_output::{BatchOutput, DiagnosticOutput};
use clap::{Args, Parser, Subcommand};

use pixelpatch::audit::{
    AuditPolicy, AuditSeverity, AuditSummary, FailOnThreshold, audit_path_with_report,
    builtin_audit_profiles, find_audit_profile,
};
use pixelpatch::batch::{
    BatchDelivery, BatchOptions, BatchSummary, ResumeMode, VerificationStatus,
    run_batch_observing_errors, scan_images,
};
use pixelpatch::contact_sheet::{
    ContactSheetBuilder, ContactSheetOptions, MAX_CONTACT_SHEET_TILES,
};
use pixelpatch::export_pack::{
    builtin_export_templates, find_export_template, write_export_pack_with_gate,
};
use pixelpatch::fixture::generate_sample_png_bytes;
use pixelpatch::intent::{AiEndpointConfig, suggest_recipe, suggest_recipe_offline};
use pixelpatch::metrics::compute_image_stats;
use pixelpatch::ops::{
    EncodeOptions, OutputFormat, decode_image, decode_rgba, is_animated_image, process_bytes,
    render_file_with_step,
};
use pixelpatch::outputs::{OutputPlan, SourceGuard, display_message, display_path, display_text};
use pixelpatch::recipe::{Operation, Recipe, ResizeFit, builtin_presets, find_preset};

#[derive(Parser, Debug)]
#[command(
    name = "pixelpatch",
    version,
    about = "Local-first deterministic Rust image repair pipeline with offline recipe suggestions and a zero-upload web studio."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Apply a deterministic recipe, preset, intent, or flags to a single image.
    Apply(ApplyArgs),
    /// Process all supported images in a directory using one deterministic recipe.
    Batch(BatchArgs),
    /// Check files offline against a trusted batch delivery report.
    ///
    /// Compares encoded bytes in read-only mode. A match does not prove quality,
    /// recipe or origin. By default extra files are ignored. Exit 0 requires all
    /// listed bytes to match and any requested directory check to pass. Reported
    /// quality does not affect this. Exit 1 means unconfirmed bytes or a failed
    /// directory check. Exit 2 means an invalid report or root.
    /// Use output_relative_path, never the input id. Linked files,
    /// special files and path traversal are rejected. Missing evidence and not_written
    /// cannot pass. Matching kept_unverified files may predate the current recipe.
    ///
    /// These link checks apply to the root itself, the report and its direct
    /// parent. Higher ancestors use normal OS path resolution. Independently
    /// confirm the real directories and trusted report before retrying.
    /// Example: pixelpatch verify-delivery --root ./received --report ./receipts/delivery.json --reject-extra
    VerifyDelivery {
        /// Trusted batch --audit-report created with --include-delivery.
        /// Use a single-link regular file outside the root. The file and its
        /// immediate parent must not be symlinks or junctions.
        #[arg(long)]
        report: PathBuf,
        /// Received output directory. Use the same directory layout as the sender.
        /// Pass the real directory directly, without a final symlink or junction.
        #[arg(long)]
        root: PathBuf,
        /// Also check the whole root recursively, including hidden files, non-images
        /// and attachments (even the report itself). Keep the report outside the root.
        /// Empty directories are allowed. Extra files are never read or hashed.
        /// Unlisted files, links, special entries or incomplete scans cause exit 1.
        /// Combines with --issues-only or --json. Use a stable tree during the check.
        #[arg(long)]
        reject_extra: bool,
        /// Group unconfirmed items by action and hide byte matches in the terminal.
        /// Verification, counts and exit codes are unchanged.
        #[arg(long, conflicts_with = "json")]
        issues_only: bool,
        /// Print complete verification results as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Export multiple sized variants from one image using a built-in export template.
    ExportPack(ExportPackArgs),
    /// Build a deterministic visual contact sheet PNG from a directory of images.
    ContactSheet(ContactSheetArgs),
    /// Audit an image file or folder against deterministic delivery & privacy quality gates.
    Audit(AuditArgs),
    /// List built-in multi-size export templates.
    Templates {
        /// Output templates as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Suggest a recipe from natural language (offline by default; never uploads pixels).
    Suggest(SuggestArgs),
    /// List built-in curated presets.
    Presets {
        /// Output presets as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Inspect an image's dimensions, alpha presence, file size, and tonal summary.
    Inspect {
        /// Path to the input image.
        #[arg(short, long)]
        input: PathBuf,
        /// Output inspection stats as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Generate a deterministic studio sample PNG locally (no remote download needed).
    Sample {
        /// Output PNG path.
        #[arg(short, long, default_value = "sample.png")]
        output: PathBuf,
        /// Allow replacing an existing sample file.
        #[arg(long)]
        overwrite: bool,
        /// Image width in pixels.
        #[arg(long, default_value_t = 760)]
        width: u32,
        /// Image height in pixels.
        #[arg(long, default_value_t = 500)]
        height: u32,
    },
    /// Launch the local-only PixelPatch web studio.
    Serve {
        /// Bind host address.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Bind port.
        #[arg(short, long, default_value_t = 7860)]
        port: u16,
    },
    /// Verify local installation, codecs, engine self-test, and localhost readiness. PATH lookup excludes shell aliases and caches. Build changes cover tracked files only.
    Doctor {
        /// Output diagnostics as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show version, platform, CLI capabilities and build commit (source reference only, tracked changes only).
    Version {
        /// Output version metadata as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args, Debug, Clone)]
struct RecipeFlags {
    /// Path to a JSON recipe file (mutually exclusive with --preset and --prompt).
    #[arg(short, long, conflicts_with_all = ["preset", "prompt"])]
    recipe: Option<PathBuf>,

    /// Built-in preset ID (`pixelpatch presets` to list; mutually exclusive with --recipe and --prompt).
    #[arg(long, conflicts_with_all = ["recipe", "prompt"])]
    preset: Option<String>,

    /// Natural-language intent parsed into a recipe offline (mutually exclusive with --recipe and --preset).
    #[arg(long, conflicts_with_all = ["recipe", "preset"])]
    prompt: Option<String>,

    /// Exposure adjustment in EV stops (-4.0 to +4.0).
    #[arg(long, allow_hyphen_values = true)]
    exposure: Option<f32>,

    /// Additive brightness delta (-1.0 to +1.0).
    #[arg(long, allow_hyphen_values = true)]
    brightness: Option<f32>,

    /// Contrast adjustment (-1.0 to +1.0).
    #[arg(long, allow_hyphen_values = true)]
    contrast: Option<f32>,

    /// Saturation adjustment (-1.0 to +2.0).
    #[arg(long, allow_hyphen_values = true)]
    saturation: Option<f32>,

    /// Color temperature shift (-1.0 cool to +1.0 warm).
    #[arg(long, allow_hyphen_values = true)]
    temperature: Option<f32>,

    /// Unsharp mask sharpen amount (0.0 to 3.0).
    #[arg(long)]
    sharpen: Option<f32>,

    /// Sharpen blur radius (0.5 to 5.0).
    #[arg(long, default_value_t = 1.1)]
    sharpen_radius: f32,

    /// Convert to Rec. 709 grayscale (preserves alpha).
    #[arg(long)]
    grayscale: bool,

    /// Apply percentile auto-level normalization (optional clip %, default 1.0).
    #[arg(long, num_args = 0..=1, default_missing_value = "1.0")]
    auto_level: Option<f32>,

    /// Resize target: `WxH` (e.g. 1200x800) or single max dimension (e.g. 1200).
    #[arg(long)]
    resize: Option<String>,

    /// Resize fit mode: contain, cover, or exact.
    #[arg(long, default_value = "contain")]
    fit: String,

    /// Exact pixel crop: `X,Y,W,H`.
    #[arg(long)]
    crop: Option<String>,

    /// Aspect center crop: `W:H` (e.g. 1:1, 16:9, 4:5).
    #[arg(long)]
    center_crop: Option<String>,

    /// Fit image inside a centered white square canvas of SIZE pixels (e.g. 1080).
    #[arg(long)]
    pad_square: Option<u32>,

    /// Padding percentage around image for --pad-square (0.0 to 35.0).
    #[arg(long, default_value_t = 8.0)]
    pad_percent: f32,

    /// Keep metadata when possible (by default EXIF/GPS/container metadata is stripped).
    #[arg(long)]
    keep_metadata: bool,
}

#[derive(Args, Debug)]
struct ApplyArgs {
    /// Input image path.
    #[arg(short, long)]
    input: PathBuf,

    /// Output image path.
    #[arg(short, long)]
    output: PathBuf,

    #[command(flatten)]
    flags: RecipeFlags,

    /// Override output format (png, jpeg, webp). Defaults to output extension.
    #[arg(long)]
    format: Option<String>,

    /// JPEG quality (1-100).
    #[arg(long, default_value_t = 90)]
    quality: u8,

    /// Target maximum output file size in kilobytes (pure-Rust quality search + downscale if needed).
    #[arg(long)]
    target_kb: Option<u64>,

    /// Allow replacing existing outputs, including in-place edits and saved recipes.
    #[arg(long)]
    overwrite: bool,

    /// Save the resolved deterministic JSON recipe to a file.
    #[arg(long)]
    save_recipe: Option<PathBuf>,

    /// Print full machine-readable JSON report.
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug, Clone)]
struct AuditFlags {
    /// Built-in quality audit profile: balanced, ecommerce, web-delivery, or strict.
    #[arg(long, default_value = "balanced")]
    audit_profile: String,

    /// Maximum allowed file size per output in kilobytes (KB).
    #[arg(long)]
    max_kb: Option<u64>,

    /// Minimum required width in pixels.
    #[arg(long)]
    min_width: Option<u32>,

    /// Minimum required height in pixels.
    #[arg(long)]
    min_height: Option<u32>,

    /// Maximum allowed upscale factor before warning/failing (e.g. 1.5, or 1.0 to forbid upscaling).
    #[arg(long)]
    max_upscale: Option<f64>,

    /// Fail audit if a transparent source has its alpha channel flattened (e.g. to JPEG).
    #[arg(long)]
    require_alpha: bool,

    /// Write machine-readable JSON audit report to a file.
    #[arg(long)]
    audit_report: Option<PathBuf>,

    /// Exit nonzero at `warn` or `fail`. By default this is checked after publication,
    /// so existing files or in-place images may already have changed. See --gate-before-publish.
    #[arg(long)]
    fail_on: Option<String>,
}

#[derive(Args, Debug)]
struct AuditArgs {
    /// Image file or folder to audit. Direct links are allowed. File and directory symlinks inside folders are skipped.
    #[arg(short, long)]
    input: PathBuf,

    /// Recurse into subdirectories when input is a folder.
    #[arg(long)]
    recursive: bool,

    /// Built-in quality audit profile: balanced, ecommerce, web-delivery, or strict.
    #[arg(long, default_value = "balanced")]
    profile: String,

    /// Maximum allowed file size per image in kilobytes (KB).
    #[arg(long)]
    max_kb: Option<u64>,

    /// Minimum required width in pixels.
    #[arg(long)]
    min_width: Option<u32>,

    /// Minimum required height in pixels.
    #[arg(long)]
    min_height: Option<u32>,

    /// Do not fail images that still contain EXIF/XMP/IPTC/PNG text metadata (by default the audit fails them).
    #[arg(long)]
    allow_metadata: bool,

    /// Write machine-readable JSON audit report to a file.
    #[arg(short, long)]
    report: Option<PathBuf>,

    /// Exit with a non-zero code if overall audit status reaches `warn` or `fail`.
    #[arg(long)]
    fail_on: Option<String>,

    /// Allow replacing an existing report file.
    #[arg(long, requires = "report")]
    overwrite: bool,

    /// Print full machine-readable JSON audit summary.
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct BatchArgs {
    /// Source directory. The root may be a link. File and directory symlinks inside are skipped.
    #[arg(short = 'i', long)]
    input_dir: PathBuf,

    /// Destination directory for repaired images.
    #[arg(short = 'o', long)]
    output_dir: PathBuf,

    #[command(flatten)]
    flags: RecipeFlags,

    #[command(flatten)]
    audit: AuditFlags,

    /// Add per-item delivery, output_relative_path and sha256 plus top-level delivery_counts to a published
    /// --audit-report and the matching --json audit. written = image published this run,
    /// kept_unverified = existing output kept without verification, including unreadable
    /// files, verified = bytes matched a fresh render under --verify-existing,
    /// not_written = processing failed without writing an image. Item status and
    /// overall_status describe quality only. Missing delivery fields mean unknown,
    /// including older reports and unpublished diagnostics.
    /// id is the input identifier. Resolve output_relative_path under the output directory
    /// using / between components. It is null for not_written or when the path cannot
    /// be represented losslessly. Compare the complete output bytes against sha256 in
    /// a trusted report. A null digest means the image was unreadable or not written.
    /// For kept_unverified, sha256 describes the file kept at the time. A match does
    /// not prove origin or agreement with the current recipe.
    #[arg(long, requires = "audit_report")]
    include_delivery: bool,

    /// Recurse into subdirectories.
    #[arg(long)]
    recursive: bool,

    /// Recompute and compare existing output bytes before resuming. Costs a full
    /// render per image. A mismatch or processing error cancels publication.
    #[arg(long, conflicts_with = "overwrite")]
    verify_existing: bool,

    /// Stop before staging any files if an image destination contains a possible
    /// incomplete publication. This preflight cannot detect later changes.
    #[arg(long)]
    fail_on_incomplete_publish: bool,

    /// With --fail-on warn|fail, discard the whole batch before publication if
    /// the audit reaches the threshold, including images, reports and sheets.
    #[arg(long, requires = "fail_on")]
    gate_before_publish: bool,

    /// Allow replacing existing outputs, including in-place edits, sheets and reports.
    #[arg(long)]
    overwrite: bool,

    /// Override output format for all files (png, jpeg, webp).
    #[arg(long)]
    format: Option<String>,

    /// JPEG quality (1-100).
    #[arg(long, default_value_t = 90)]
    quality: u8,

    /// Target maximum output file size per image in kilobytes (pure-Rust quality search + downscale if needed).
    #[arg(long)]
    target_kb: Option<u64>,

    /// Optional output PNG path to write a visual contact sheet of repaired images.
    #[arg(long)]
    contact_sheet: Option<PathBuf>,

    /// List only errors and audit findings in the terminal. Omit passing and
    /// rolled-back rows without changing processing, files, or audit reports.
    #[arg(long, conflicts_with = "json")]
    issues_only: bool,

    /// Print full machine-readable JSON summary.
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ExportPackArgs {
    /// Input image path.
    #[arg(short, long)]
    input: PathBuf,

    /// Output directory for all generated variants.
    #[arg(short = 'o', long)]
    output_dir: PathBuf,

    /// Built-in export template ID (`pixelpatch templates` to list).
    #[arg(short, long, default_value = "ecommerce-pack")]
    template: String,

    #[command(flatten)]
    flags: RecipeFlags,

    #[command(flatten)]
    audit: AuditFlags,

    /// Optional PNG path to write a contact sheet preview of all exported variants.
    #[arg(long)]
    contact_sheet: Option<PathBuf>,

    /// With --fail-on warn|fail, withhold the entire pack if any variant reaches
    /// the threshold. No variants, contact sheet or audit report are published.
    #[arg(long, requires = "fail_on")]
    gate_before_publish: bool,

    /// Allow replacing existing variants, sheets and reports.
    #[arg(long)]
    overwrite: bool,

    /// Print full machine-readable JSON summary.
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ContactSheetArgs {
    /// Source directory. The root may be a link. File and directory symlinks inside are skipped.
    #[arg(short = 'i', long)]
    input_dir: PathBuf,

    /// Output PNG path for the contact sheet.
    #[arg(short, long)]
    output: PathBuf,

    /// Number of columns (1-8).
    #[arg(long, default_value_t = 4)]
    columns: u32,

    /// Tile size in pixels (64-1024).
    #[arg(long, default_value_t = 260)]
    tile_size: u32,

    /// Allow overwriting existing output file.
    #[arg(long)]
    overwrite: bool,
}

#[derive(Args, Debug)]
struct SuggestArgs {
    /// Natural-language repair intent (positional; alternative to --prompt).
    #[arg(value_name = "PROMPT")]
    prompt_positional: Option<String>,

    /// Natural-language repair intent (flag; mutually exclusive with positional PROMPT).
    #[arg(short, long, value_name = "PROMPT")]
    prompt: Option<String>,

    /// Use only local rules for this request, ignoring PIXELPATCH_AI_* settings.
    #[arg(long, conflicts_with_all = ["ai_url", "ai_model", "ai_key"])]
    local_only: bool,

    /// Optional OpenAI-compatible base URL (text-only; falls back to offline rules on error).
    #[arg(long)]
    ai_url: Option<String>,

    /// Optional model name for the OpenAI-compatible endpoint.
    #[arg(long)]
    ai_model: Option<String>,

    /// Optional API key (or set PIXELPATCH_AI_KEY).
    #[arg(long)]
    ai_key: Option<String>,

    /// Save the suggested recipe JSON to a file.
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Allow replacing an existing recipe file.
    #[arg(long, requires = "output")]
    overwrite: bool,

    /// Print raw JSON suggestion.
    #[arg(long)]
    json: bool,
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        let mut stderr = io::stderr().lock();
        let _ = writeln!(stderr, "error: {err:#}").and_then(|()| stderr.flush());
        std::process::exit(1);
    }
}

async fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Apply(args) => cmd_apply(args).await,
        Commands::Batch(args) => cmd_batch(args).await,
        Commands::VerifyDelivery {
            report,
            root,
            json,
            issues_only,
            reject_extra,
        } => std::process::exit(verify_delivery::command(
            &report,
            &root,
            json,
            issues_only,
            reject_extra,
        )),
        Commands::ExportPack(args) => cmd_export_pack(args).await,
        Commands::ContactSheet(args) => cmd_contact_sheet(args),
        Commands::Audit(args) => cmd_audit(args),
        Commands::Templates { json } => cmd_templates(json),
        Commands::Suggest(args) => cmd_suggest(args).await,
        Commands::Presets { json } => cmd_presets(json),
        Commands::Inspect { input, json } => cmd_inspect(input, json),
        Commands::Sample {
            output,
            width,
            height,
            overwrite,
        } => cmd_sample(output, width, height, overwrite),
        Commands::Serve { host, port } => pixelpatch::server::serve(&host, port).await,
        Commands::Doctor { json } => cmd_doctor(json),
        Commands::Version { json } => cmd_version(json),
    }
}

// Command spellings are shared between the machine and terminal diagnostics.
// The integration test checks each capability against the installed parser.
const CAPABILITIES: &[&str] = &[
    "batch --include-delivery",
    "batch --issues-only",
    "verify-delivery",
    "verify-delivery --issues-only",
    "verify-delivery --reject-extra",
];
const BUILD_COMMIT: &str = env!("PIXELPATCH_BUILD_COMMIT");

fn build_dirty() -> Option<bool> {
    env!("PIXELPATCH_BUILD_DIRTY").parse().ok()
}

fn print_build_info() {
    let state = match build_dirty() {
        Some(true) => "tracked files modified",
        Some(false) => "tracked files unchanged",
        None => "tracked changes unknown",
    };
    println!("  Build commit     : {BUILD_COMMIT} ({state}, source reference only)");
    for command in CAPABILITIES {
        println!("  Supports         : {command}");
    }
}

fn cmd_version(json: bool) -> anyhow::Result<()> {
    let info = serde_json::json!({
        "name": env!("CARGO_PKG_NAME"),
        "version": env!("CARGO_PKG_VERSION"),
        "build_commit": BUILD_COMMIT,
        "build_tracked_dirty": build_dirty(),
        "capabilities": CAPABILITIES,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "local_only_pixels": true,
    });
    if json {
        println!("{}", serde_json::to_string_pretty(&info)?);
    } else {
        println!(
            "{} {} ({}/{})",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        print_build_info();
    }
    Ok(())
}

// Inspect the native command without invoking anything from PATH.
fn first_pixelpatch() -> Option<std::path::PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let name = format!("pixelpatch{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&paths)
        .map(|dir| dir.join(&name))
        .find(|path| {
            let Ok(meta) = path.metadata() else {
                return false;
            };
            #[cfg(unix)]
            {
                use rustix::fs::{Access, access};
                meta.is_file() && access(path, Access::EXEC_OK).is_ok()
            }
            #[cfg(not(unix))]
            meta.is_file()
        })
}

#[cfg(unix)]
fn same_executable(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let a = a.metadata()?;
    let b = b.metadata()?;
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}

#[cfg(windows)]
fn same_executable(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<bool> {
    same_file::is_same_file(a, b)
}

fn cmd_doctor(json: bool) -> anyhow::Result<()> {
    let exe_path = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "unknown".into());

    let in_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .and_then(|dir| {
            std::env::var_os("PATH")
                .map(|paths| std::env::split_paths(&paths).any(|entry| entry == dir))
        })
        .unwrap_or(false);

    let first = first_pixelpatch();
    let same = first
        .as_ref()
        .and_then(|path| same_executable(path, &std::env::current_exe().ok()?).ok());
    let warning = (same == Some(false)).then_some(
        "PATH conflict: another pixelpatch comes first. Use the explicit executable path above.",
    );
    // `in_path` describes literal PATH directory membership. `same` describes
    // the executable actually selected by the native lookup, which can be the
    // same file through a symlink, `/var` vs `/private/var`, or a relative entry.
    let path_guidance = match (&first, same) {
        (None, _) => "no executable found in PATH (add its directory to PATH)",
        (Some(_), Some(true)) => {
            "yes (PATH already points to this executable; no PATH change needed)"
        }
        (Some(_), Some(false)) => "no (a different pixelpatch comes first)",
        (Some(_), None) => "unknown (PATH hit identity could not be verified)",
    };

    let self_test = (|| -> anyhow::Result<f64> {
        let sample = generate_sample_png_bytes(32, 32)?;
        let recipe = Recipe::new(
            "Doctor Self-Test",
            vec![
                Operation::AutoLevel { clip_percent: 1.0 },
                Operation::Exposure { stops: 0.15 },
            ],
        );
        let processed = process_bytes(&sample, &recipe, EncodeOptions::default())?;
        Ok(processed.report.total_duration_ms)
    })();

    let (engine_ok, engine_ms, engine_error) = match self_test {
        Ok(ms) => (true, Some(ms), None),
        Err(err) => (false, None, Some(err.to_string())),
    };

    let localhost_bind_ok = std::net::TcpListener::bind("127.0.0.1:0").is_ok();
    let ai_cfg = AiEndpointConfig::from_env();

    let report = serde_json::json!({
        "name": env!("CARGO_PKG_NAME"),
        "version": env!("CARGO_PKG_VERSION"),
        "build_commit": BUILD_COMMIT,
        "build_tracked_dirty": build_dirty(),
        "capabilities": CAPABILITIES,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "executable": exe_path,
        "executable_in_path": in_path,
        "path_first_executable": first.as_ref().map(|path| path.display().to_string()),
        "path_same_file": same,
        "path_warning": warning,
        "codecs_decode": ["png", "jpeg", "webp", "bmp", "gif"],
        "codecs_encode": ["png", "jpeg", "webp (lossless)"],
        "engine_self_test_ok": engine_ok,
        "engine_self_test_ms": engine_ms,
        "engine_self_test_error": engine_error,
        "localhost_bind_ok": localhost_bind_ok,
        "audit_profiles": builtin_audit_profiles().into_iter().map(|p| p.id).collect::<Vec<_>>(),
        "ai_endpoint_configured": ai_cfg.is_some(),
        "ai_endpoint_url": ai_cfg.as_ref().map(|c| c.base_url.as_str()),
        "ai_endpoint_model": ai_cfg.as_ref().map(|c| c.model.as_str()),
        "privacy": "pixels processed locally; zero uploads",
    });

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "PixelPatch doctor — v{} ({}/{})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        print_build_info();
        println!("  Executable       : {exe_path}");
        println!("  PATH selects     : {path_guidance}");
        println!(
            "  First PATH hit   : {:?} (native command only, excludes shell aliases and caches)",
            first
                .as_deref()
                .unwrap_or_else(|| std::path::Path::new("not found"))
        );
        println!(
            "  Same file        : {}",
            match same {
                Some(true) => "yes",
                Some(false) => "no",
                None => "unknown",
            }
        );
        if let Some(message) = warning {
            println!("  Warning          : {message}");
        }
        println!("  Decode codecs    : png, jpeg, webp, bmp, gif");
        println!("  Encode codecs    : png, jpeg, webp (lossless)");
        println!(
            "  Engine self-test : {}",
            if engine_ok {
                format!("ok ({:.2} ms)", engine_ms.unwrap_or(0.0))
            } else {
                format!("FAILED ({})", engine_error.unwrap_or_default())
            }
        );
        println!(
            "  Localhost studio : {}",
            if localhost_bind_ok {
                "ready (127.0.0.1)"
            } else {
                "bind blocked"
            }
        );
        println!(
            "  AI endpoint      : {}",
            ai_cfg
                .as_ref()
                .map(|c| format!("configured ({}, model {}) — text-only", c.base_url, c.model))
                .unwrap_or_else(|| "offline rules (default, zero network)".into())
        );
    }

    if !engine_ok {
        bail!("engine self-test failed");
    }
    Ok(())
}

fn check_input_extension(path: &Path) -> anyhow::Result<()> {
    if let Some(kind) = pixelpatch::ops::unsupported_camera_extension(path) {
        bail!(
            "cannot read {}: {}",
            display_path(path),
            pixelpatch::ops::unsupported_container_message(kind)
        );
    }
    if path.extension().is_some() && !pixelpatch::batch::is_supported_image(path) {
        bail!("unsupported input image extension: {}", display_path(path));
    }
    Ok(())
}

fn crop_hint(error: &pixelpatch::error::PixelPatchError, step: usize) -> Option<String> {
    use pixelpatch::error::PixelPatchError;
    let &PixelPatchError::InvalidCrop {
        x,
        y,
        width,
        height,
        img_width,
        img_height,
    } = error
    else {
        return None;
    };
    let mut hint = format!("Crop step {step} ({img_width}x{img_height}): ");
    let right = (u64::from(x) + u64::from(width)).saturating_sub(u64::from(img_width));
    let bottom = (u64::from(y) + u64::from(height)).saturating_sub(u64::from(img_height));
    let mut edges = Vec::new();
    if right > 0 {
        edges.push(format!("right by {right} px"));
    }
    if bottom > 0 {
        edges.push(format!("bottom by {bottom} px"));
    }
    if !edges.is_empty() {
        hint.push_str(&format!("exceeds {}. ", edges.join(", ")));
    }
    if x >= img_width || y >= img_height {
        hint.push_str(&format!("Start outside image. Choose x < {img_width} and y < {img_height} before sizing the crop."));
    } else {
        hint.push_str(&format!(
            "At ({x}, {y}) for this image only: width 1..={}, height 1..={} px.",
            img_width - x,
            img_height - y
        ));
    }
    Some(hint)
}

fn write_batch_recovery(
    stderr: &mut DiagnosticOutput,
    summary: &BatchSummary,
    crop_count: usize,
    issues: Option<&BatchAuditIssues>,
    report_written: bool,
    sheet_written: bool,
) {
    if crop_count == 0 {
        if let Some(issues) = issues {
            issues.write_recovery(stderr, summary.failed > 0, report_written, sheet_written);
        }
        return;
    }
    let outputs = if issues.is_some_and(|i| i.unreadable_outputs > 0) {
        "Check permissions on the listed output paths and leave existing outputs untouched. "
    } else {
        ""
    };
    let sources = if issues.is_some_and(|i| i.source_comparison_errors > 0) {
        "Check the listed inputs for source comparison errors. "
    } else {
        ""
    };
    let attachments = if report_written || sheet_written {
        "Use fresh --audit-report and --contact-sheet paths to keep the published attachments."
    } else {
        "Use fresh --audit-report and --contact-sheet paths if requested."
    };
    // Strict failure totals include discarded successes. Only direct errors
    // need a fix before a clean retry.
    let direct = summary
        .verification_abort
        .map_or(summary.failed, |abort| abort.errors);
    let first = if direct > crop_count {
        "Check the other reported errors and resolve all direct errors first. "
    } else {
        ""
    };
    stderr.line(format_args!(
        "  Retry: {outputs}{sources}{first}Adjust the recipe for all inputs and rerun the entire batch in a new empty output directory to avoid mixing old results. Keep verification and quality gates (including --verify-existing if used). {attachments} Recheck quality."
    ));
}

async fn cmd_apply(args: ApplyArgs) -> anyhow::Result<()> {
    if !args.input.exists() {
        bail!("input file does not exist: {}", display_path(&args.input));
    }
    if args.input.is_dir() {
        bail!(
            "input path is a directory, not an image file: {} (use `pixelpatch batch` for folders)",
            display_path(&args.input)
        );
    }
    check_input_extension(&args.input)?;
    let mut sources = SourceGuard::default();
    sources.lock_image(&args.input, args.overwrite)?;
    let mut plan = OutputPlan::default();
    plan.input(&args.input)?;
    if let Some(path) = &args.flags.recipe {
        plan.input(path)?;
    }
    plan.image(&args.output, &args.input, args.overwrite, false)?;
    if let Some(path) = &args.save_recipe {
        plan.recipe_output(path, "--save-recipe", args.overwrite)?;
    }
    validate_quality(args.quality)?;

    let resolved = resolve_recipe_with_hints(&args.flags).await?;
    if resolved.unsupported_only && args.target_kb.is_none() {
        bail!(
            "unsupported prompt: {}",
            resolved.unsupported_hints.join(" ")
        );
    }
    for hint in &resolved.unsupported_hints {
        eprintln!("note: {hint}");
    }
    let recipe = resolved.recipe;
    let fmt_override = args
        .format
        .as_deref()
        .map(OutputFormat::parse)
        .transpose()?;
    let target_max_bytes = parse_target_kb(args.target_kb.or(resolved.suggested_target_kb))?;

    let mut step = 0;
    let processed = render_file_with_step(
        &args.input,
        &args.output,
        &recipe,
        fmt_override,
        args.quality,
        target_max_bytes,
        &mut step,
    )
    .map_err(|err| match err {
        pixelpatch::error::PixelPatchError::PathIo { .. } => anyhow::Error::new(err),
        // The value is the raw extension. Escape it once here, on the
        // terminal path, so a newline after the last dot cannot split the line.
        pixelpatch::error::PixelPatchError::UnsupportedFormat(ext) => anyhow::Error::new(
            pixelpatch::error::PixelPatchError::UnsupportedFormat(display_text(&ext)),
        )
        .context(format!("invalid output {}", display_path(&args.output))),
        other => {
            if !args.json
                && let Some(hint) = crop_hint(&other, step)
            {
                eprintln!("{hint}");
            }
            // The library message may repeat the raw paths, for example in
            // an extension mismatch. Escape them here, on the terminal path.
            let (input, output) = (
                args.input.display().to_string(),
                args.output.display().to_string(),
            );
            anyhow::anyhow!(
                "failed to process {}: {}",
                display_path(&args.input),
                display_message(&other.to_string(), &[&input, &output])
            )
        }
    })?;

    let mut tx = plan.prepare()?;
    tx.stage(&args.output, &processed.encoded)?;
    if let Some(save_path) = &args.save_recipe {
        tx.stage(save_path, recipe.to_json_pretty()?)?;
        if let Some(kb) = args.target_kb.or(resolved.suggested_target_kb) {
            // Recipes describe pixel operations only; the byte budget is an encode option.
            eprintln!(
                "note: {} stores pixel operations only; the {kb} KB size limit is not saved. Pass --target-kb {kb} when reusing it.",
                display_path(save_path)
            );
        }
    }
    tx.commit()?;
    let report = processed.report;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for warning in &report.warnings {
            let (input, output) = (
                args.input.display().to_string(),
                args.output.display().to_string(),
            );
            eprintln!("note: {}", display_message(warning, &[&input, &output]));
        }
        println!(
            "Applied {} step(s) -> {}",
            report.applied_operations.len(),
            display_path(&args.output)
        );
        println!(
            "  Dimensions : {}x{} -> {}x{}",
            report.before.width, report.before.height, report.after.width, report.after.height
        );
        println!(
            "  File size  : {} B -> {} B ({:+.2}%)",
            report.before.bytes, report.after.bytes, report.comparison.byte_delta_percent
        );
        println!(
            "  Similarity : {:.2}% (PSNR: {})",
            report.comparison.perceptual_similarity * 100.0,
            report
                .comparison
                .psnr_db
                .map(|p| format!("{p:.2} dB"))
                .unwrap_or_else(|| {
                    if report.comparison.identical_pixels {
                        "identical".into()
                    } else {
                        "resized".into()
                    }
                })
        );
        println!(
            "  Metadata   : {} | Alpha preserved: {} | Time: {:.2} ms",
            if report.metadata_stripped {
                "stripped"
            } else {
                "kept"
            },
            report.alpha_preserved,
            report.total_duration_ms
        );
    }
    Ok(())
}

#[derive(Default)]
struct BatchAuditIssues {
    unreadable_outputs: usize,
    source_comparison_errors: usize,
    quality_failures: usize,
    skipped_quality_failures: usize,
    quality_warnings: usize,
}

impl BatchAuditIssues {
    // Audit and delivery records share scan order, even for repeated basenames
    // and outputs withheld by the gate. Use finding codes, never message text.
    fn from_summary(summary: &BatchSummary) -> Self {
        let mut issues = Self::default();
        if let Some(audit) = &summary.audit {
            for (result, item) in summary.items.iter().zip(&audit.items) {
                if result.skipped && item.findings.iter().any(|f| f.code == "processing_failed") {
                    issues.unreadable_outputs += 1;
                } else if item
                    .findings
                    .iter()
                    .any(|f| f.code == "source_comparison_failed")
                {
                    issues.source_comparison_errors += 1;
                } else if result.error.is_none() {
                    match item.status {
                        AuditSeverity::Fail => {
                            issues.quality_failures += 1;
                            issues.skipped_quality_failures += usize::from(result.skipped);
                        }
                        AuditSeverity::Warn => issues.quality_warnings += 1,
                        AuditSeverity::Pass => {}
                    }
                }
            }
        }
        issues
    }

    fn diagnostics(&self, processing_failures: usize) -> String {
        let mut details = Vec::new();
        for (label, count) in [
            ("processing failures", processing_failures),
            ("skipped output read/decode errors", self.unreadable_outputs),
            ("source comparison errors", self.source_comparison_errors),
        ] {
            if count > 0 {
                details.push(format!("{label}: {count}"));
            }
        }
        if self.quality_failures > 0 {
            let skipped = self.skipped_quality_failures;
            let new = self.quality_failures - skipped;
            let breakdown = match (skipped, new) {
                (0, new) => format!("new: {new}"),
                (skipped, 0) => format!("skipped: {skipped}"),
                (skipped, new) => format!("skipped: {skipped}, new: {new}"),
            };
            details.push(format!(
                "quality failures: {} ({breakdown})",
                self.quality_failures
            ));
        }
        if self.quality_warnings > 0 {
            details.push(format!("quality warnings: {}", self.quality_warnings));
        }
        details.join(" · ")
    }

    fn write_recovery(
        &self,
        stderr: &mut DiagnosticOutput,
        needs_input_retry: bool,
        report_written: bool,
        sheet_written: bool,
    ) {
        if needs_input_retry || self.source_comparison_errors > 0 {
            stderr.line(format_args!(
                "  Retry: Check the listed failed inputs and their reported errors."
            ));
        }
        if self.unreadable_outputs > 0 {
            stderr.line(format_args!(
                "  Retry: Check permissions on the listed output paths. If an output is damaged, back up and move only damaged outputs aside, then rerun with the original processing settings and without --overwrite."
            ));
        }
        let attachment_paths = match (report_written, sheet_written) {
            (true, true) => "choose new paths for --audit-report and --contact-sheet",
            (true, false) => "choose a new path for --audit-report",
            (false, true) => "choose a new path for --contact-sheet",
            (false, false) => return,
        };
        stderr.line(format_args!(
            "  If you retry, {attachment_paths} to keep the published attachments."
        ));
    }
}

/// One line for an ordinary resume that kept existing outputs. The audit
/// checks their quality as found, not whether this recipe produced them.
fn kept_outputs_note(summary: &BatchSummary, report: bool, sheet: bool) -> Option<String> {
    if summary.verified_existing.is_some() || summary.skipped == 0 {
        return None;
    }
    let attachments = match (report, sheet) {
        (true, true) => ", so give it unused --audit-report and --contact-sheet paths",
        (true, false) => ", so give it an unused --audit-report path",
        (false, true) => ", so give it an unused --contact-sheet path",
        (false, false) => "",
    };
    Some(format!(
        "  Kept {} existing output(s) unchanged and not compared with this recipe. A passing audit does not show they match.\n  \
         To compare, --verify-existing recomputes each image. On success it can still write missing images and attachments{attachments}.",
        summary.skipped
    ))
}

fn normalized_path(path: &Path) -> PathBuf {
    if let Ok(path) = std::fs::canonicalize(path) {
        return path;
    }
    if let Some(parent) = path.parent()
        && let Some(name) = path.file_name()
        && let Ok(parent) = std::fs::canonicalize(parent)
    {
        return parent.join(name);
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

fn path_is_under(path: &Path, root: &Path) -> bool {
    let path = normalized_path(path);
    let root = normalized_path(root);
    path == root || path.starts_with(root)
}

fn preflight_report_extension(
    report: Option<&Path>,
    label: &str,
    roots: &[&Path],
    contact_sheet: Option<&Path>,
    output_root: Option<&Path>,
) -> anyhow::Result<()> {
    let Some(report) = report else { return Ok(()) };
    if !pixelpatch::outputs::has_image_extension(report)
        || report.exists()
        || roots.iter().any(|root| path_is_under(report, root))
        || contact_sheet.is_some_and(|sheet| pixelpatch::outputs::paths_equivalent(sheet, report))
        || contact_sheet.is_some_and(|sheet| path_is_under(report, sheet))
    {
        return Ok(());
    }
    let mut plan = output_root
        .and_then(|root| std::fs::canonicalize(root).ok())
        .map(OutputPlan::under_root)
        .unwrap_or_default();
    plan.report_output(report, label, true)?;
    Ok(())
}

async fn cmd_batch(args: BatchArgs) -> anyhow::Result<()> {
    let mut output = BatchOutput::default();
    let result = run_batch_command(args, &mut output).await;
    result.and(output.stderr.finish().context("writing batch diagnostics"))
}

async fn run_batch_command(args: BatchArgs, output: &mut BatchOutput) -> anyhow::Result<()> {
    validate_quality(args.quality)?;
    preflight_report_extension(
        args.audit.audit_report.as_deref(),
        "--audit-report",
        &[&args.input_dir, &args.output_dir],
        args.contact_sheet.as_deref(),
        Some(&args.output_dir),
    )?;
    let resolved = resolve_recipe_with_hints(&args.flags).await?;
    if resolved.unsupported_only && args.target_kb.is_none() {
        bail!(
            "unsupported prompt: {}",
            resolved.unsupported_hints.join(" ")
        );
    }
    for hint in &resolved.unsupported_hints {
        output.stderr.line(format_args!("note: {hint}"));
    }
    let recipe = resolved.recipe;
    let (policy_id, policy, fail_on) = resolve_audit_flags(&args.audit)?;
    let fmt_override = args
        .format
        .as_deref()
        .map(OutputFormat::parse)
        .transpose()?;
    let target_max_bytes = parse_target_kb(args.target_kb.or(resolved.suggested_target_kb))?;

    let resume = if args.verify_existing {
        ResumeMode::VerifyExisting
    } else {
        ResumeMode::Skip
    };
    let mut published_audit = None;
    let mut crop_hints = std::collections::BTreeMap::new();
    let delivery = run_batch_observing_errors(
        &BatchOptions {
            input_dir: args.input_dir.clone(),
            output_dir: args.output_dir.clone(),
            recursive: args.recursive,
            overwrite: args.overwrite,
            format_override: fmt_override,
            jpeg_quality: args.quality,
            target_max_bytes,
            contact_sheet: args.contact_sheet.clone(),
        },
        &recipe,
        &policy_id,
        &policy,
        args.flags.recipe.as_deref(),
        args.audit.audit_report.as_deref(),
        resume,
        |transactions| {
            for dir in transactions {
                output.stderr.line(format_args!(
                    "warning: possible partial publication in `{}`. Outputs may mix old and new files. \
                     Skipping existing files does not verify them. Wait for other writers to exit. \
                     If a writer failed or the transaction remains, preserve all files and directories \
                     and recover from trusted copies in a new output directory.",
                    display_path(dir)
                ));
            }
            if args.fail_on_incomplete_publish {
                if args.json {
                    output.stdout.line(format_args!(
                        "{}",
                        serde_json::json!({
                            "error": "incomplete_publish",
                            "transaction_paths": transactions.iter().map(|dir| dir.to_string_lossy()).collect::<Vec<_>>(),
                            "published": false,
                        })
                    ));
                }
                return Err(pixelpatch::error::PixelPatchError::BatchConflict(
                    "--fail-on-incomplete-publish stopped the batch before staging; no outputs published".into(),
                ));
            }
            Ok(())
        },
        if args.gate_before_publish {
            fail_on
        } else {
            None
        },
        args.include_delivery,
        |audit, items, images| {
            if !args.include_delivery {
                return Ok(serde_json::to_vec_pretty(audit)?);
            }
            // Only batches eligible for publication reach the encoder. The two
            // lists have one row per scanned input, including unreadable skips.
            let mut report = serde_json::to_value(audit)?;
            let rows = report["items"]
                .as_array_mut()
                .filter(|rows| rows.len() == items.len() && rows.len() == images.len())
                .ok_or_else(|| {
                    pixelpatch::error::PixelPatchError::Audit(
                        "batch results and audit items are out of sync".into(),
                    )
                })?;
            let mut counts = std::collections::BTreeMap::from([
                ("written", 0usize),
                ("kept_unverified", 0),
                ("verified", 0),
                ("not_written", 0),
            ]);
            for ((row, item), image) in rows.iter_mut().zip(items).zip(images) {
                let outcome = match (item.ok, item.skipped, resume) {
                    (true, _, _) => "written",
                    (_, true, ResumeMode::VerifyExisting) => "verified",
                    (_, true, ResumeMode::Skip) => "kept_unverified",
                    _ => "not_written",
                };
                row["delivery"] = outcome.into();
                row["output_relative_path"] = image.output_relative_path.into();
                row["sha256"] = image.sha256.into();
                *counts.entry(outcome).or_default() += 1;
            }
            report["delivery_counts"] = serde_json::to_value(counts)?;
            let encoded = serde_json::to_vec_pretty(&report)?;
            if args.json {
                published_audit = Some(report);
            }
            Ok(encoded)
        },
        |index, step, error| {
            if !args.json
                && let Some(hint) = crop_hint(error, step)
            {
                crop_hints.insert(index, hint);
            }
        },
    );
    let delivery = match delivery {
        Ok(delivery) => delivery,
        Err(err) => {
            // Only the incomplete-publication check writes to stdout before
            // a delivery result, and it does so only when refusing to start.
            return output.finish_stdout(Err(err.into()), |_| {
                "This run stopped before staging; no outputs published".into()
            });
        }
    };
    let result = write_batch_result(
        &args,
        &delivery,
        fail_on,
        published_audit,
        &crop_hints,
        output,
    );
    output.finish_stdout(result, |stderr| {
        batch_cli_output::describe_publication_failure(stderr, &args, &delivery)
    })
}

fn write_batch_result(
    args: &BatchArgs,
    delivery: &BatchDelivery,
    fail_on: Option<FailOnThreshold>,
    published_audit: Option<serde_json::Value>,
    crop_hints: &std::collections::BTreeMap<usize, String>,
    output: &mut BatchOutput,
) -> anyhow::Result<()> {
    let summary = &delivery.summary;
    let report_path =
        args.audit.audit_report.as_ref().filter(|_| {
            summary.verification_abort.is_none() && delivery.withheld_by_gate.is_none()
        });
    let sheet_written = summary.contact_sheet.is_some();
    let issues = (!args.json
        && !args.verify_existing
        && (summary.failed > 0
            || summary.audit.as_ref().is_some_and(|audit| {
                audit.failed > 0 || fail_on.is_some_and(|gate| gate.triggers(audit.overall_status))
            })))
    .then(|| BatchAuditIssues::from_summary(summary));
    let diagnostics = issues
        .as_ref()
        .map(|issues| issues.diagnostics(summary.failed));
    let kept_note = (!args.json).then(|| {
        kept_outputs_note(
            summary,
            args.audit.audit_report.is_some(),
            args.contact_sheet.is_some(),
        )
    });
    let kept_note = kept_note.flatten();

    if let Some(count) = delivery.withheld_by_gate {
        if args.json {
            let mut diagnostic = serde_json::to_value(summary)?;
            diagnostic["error"] = serde_json::json!("quality_gate");
            diagnostic["published"] = serde_json::json!(false);
            diagnostic["not_published"] = serde_json::json!(count);
            output.stdout.line(format_args!(
                "{}",
                serde_json::to_string_pretty(&diagnostic)?
            ));
        } else {
            if let Some(diagnostics) = &diagnostics {
                output.stdout.line(format_args!(
                    "Batch not published (images): 0 written · {count} withheld · {} skipped · {diagnostics}",
                    summary.skipped
                ));
            } else {
                output.stdout.line(format_args!(
                    "Batch not published: {count} withheld, {} skipped, {} failed",
                    summary.skipped, summary.failed
                ));
            }
            for (index, item) in summary.items.iter().enumerate() {
                if let Some(err) = &item.error {
                    output
                        .stderr
                        .line(format_args!("  [FAIL] {}", failure_line(item, err)));
                    if let Some(hint) = crop_hints.get(&index) {
                        output.stderr.line(format_args!("    {hint}"));
                    }
                }
            }
            if let Some(audit) = &summary.audit {
                output.stdout.write(|writer| {
                    write_audit_human(writer, audit, Some(summary), args.issues_only)
                });
            }
            if let Some(note) = &kept_note {
                output.stderr.line(format_args!("{note}"));
            }
        }
        write_batch_recovery(
            &mut output.stderr,
            summary,
            crop_hints.len(),
            issues.as_ref(),
            false,
            false,
        );
        if let Some(diagnostics) = &diagnostics {
            bail!(
                "quality audit gate triggered --fail-on {}: {diagnostics} · images written: 0 · images withheld: {count}",
                args.audit.fail_on.as_deref().unwrap_or_default()
            );
        }
        bail!(
            "quality audit gate triggered --fail-on {}; no outputs published",
            args.audit.fail_on.as_deref().unwrap_or_default()
        );
    }
    if args.json {
        if let Some(audit) = published_audit {
            let mut json = serde_json::to_value(summary)?;
            json["audit"] = audit;
            output
                .stdout
                .line(format_args!("{}", serde_json::to_string_pretty(&json)?));
        } else {
            output
                .stdout
                .line(format_args!("{}", serde_json::to_string_pretty(summary)?));
        }
    } else {
        // Counts describe images whenever attachments were published, including
        // a successful strict verification. A rollback publishes nothing.
        let show_image_counts =
            summary.verification_abort.is_none() && (report_path.is_some() || sheet_written);
        if let Some(abort) = summary.verification_abort {
            output.stdout.line(format_args!(
                "Batch not published: {} direct error(s), {} rolled back, {} verified",
                abort.errors, abort.rolled_back, summary.skipped
            ));
        } else if let Some(diagnostics) = &diagnostics {
            output.stdout.line(format_args!(
                "Batch complete (images): {} written · {} skipped · {diagnostics} in {:.2} ms",
                summary.succeeded, summary.skipped, summary.total_duration_ms
            ));
        } else {
            let scope = if show_image_counts { " (images)" } else { "" };
            output.stdout.line(format_args!(
                "Batch complete{scope}: {} in {:.2} ms",
                summary.counts_line(),
                summary.total_duration_ms
            ));
        }
        if summary.succeeded > 0 || (diagnostics.is_none() && !show_image_counts) {
            output
                .stdout
                .line(format_args!("  {}", summary.bytes_line()));
        } else if args.verify_existing && show_image_counts {
            // Verification can publish only a report or sheet. Name the kinds
            // here; each path stays once on its own line below.
            let kinds = match (report_path.is_some(), sheet_written) {
                (true, true) => "audit report and contact sheet",
                (true, false) => "audit report",
                _ => "contact sheet",
            };
            output.stdout.line(format_args!(
                "  No new images written · Attachments written: {kinds}"
            ));
        }
        if let Some(count) = summary.verified_existing {
            output.stdout.line(format_args!(
                "  Verified {count} existing output(s) byte for byte"
            ));
        }
        if let Some(sheet) = &summary.contact_sheet {
            let sheet = display_text(sheet);
            if let Some(tiles) = summary.contact_sheet_tiles {
                output
                    .stdout
                    .line(format_args!("  Contact sheet: {sheet} ({tiles} tiles)"));
            } else {
                output.stdout.line(format_args!("  Contact sheet: {sheet}"));
            }
            if let Some(omitted) = summary.contact_sheet_omitted {
                let tiles = summary.contact_sheet_tiles.unwrap_or(0);
                output.stderr.line(format_args!(
                    "note: contact sheet includes the first {tiles} of {} images ({omitted} omitted)",
                    tiles + omitted
                ));
            }
        }
        // Put all actionable errors together at the end of long terminal runs.
        // Keep per-file delivery status on stdout even when stderr is redirected.
        if let Some(audit) = &summary.audit {
            output
                .stdout
                .write(|writer| write_audit_human(writer, audit, Some(summary), args.issues_only));
        }
        for (index, item) in summary.items.iter().enumerate() {
            if let Some(report) = &item.report {
                for warning in &report.warnings {
                    output.stderr.line(format_args!(
                        "note: {}: {}",
                        display_text(&item.input),
                        display_message(warning, &[&item.input, &item.output])
                    ));
                }
            }
            // The audit already labels each discarded path.
            if item.verification_status == Some(VerificationStatus::RolledBack) {
                continue;
            }
            if let Some(err) = &item.error {
                output
                    .stderr
                    .line(format_args!("  [FAIL] {}", failure_line(item, err)));
                if let Some(hint) = crop_hints.get(&index) {
                    output.stderr.line(format_args!("    {hint}"));
                }
            }
        }
        if let Some(abort) = summary.verification_abort
            && abort.rolled_back > 0
            && !args.issues_only
        {
            output.stderr.line(format_args!(
                "  [ROLLBACK] Not published because the verified batch failed: {} file(s). See [rolled back] paths in the audit.",
                abort.rolled_back
            ));
        }
        if let Some(note) = &kept_note {
            output.stderr.line(format_args!("{note}"));
        }
        write_batch_recovery(
            &mut output.stderr,
            summary,
            crop_hints.len(),
            issues.as_ref(),
            report_path.is_some(),
            sheet_written,
        );
        if let Some(report_path) = report_path {
            output.stdout.line(format_args!(
                "  Audit report : {}",
                display_text(&report_path.display().to_string())
            ));
        }
    }

    if summary.failed > 0 {
        if let Some(abort) = summary.verification_abort {
            if !args.json && crop_hints.is_empty() {
                output.stderr.line(format_args!(
                    "  Retry: resolve all direct errors first. Keep --verify-existing even in a new output directory to avoid partial publication on processing errors."
                ));
            }
            // Log viewers often show only the last line. Keep small sets of
            // causes together and bound the summary for very large albums.
            const LIMIT: usize = 3;
            let mut causes = summary
                .items
                .iter()
                .filter(|item| item.verification_status == Some(VerificationStatus::Error));
            let detail = if abort.errors == 1 {
                let first = causes
                    .next()
                    .expect("verification abort has a direct error");
                format!(
                    "first cause: {} -> {}",
                    display_text(&first.input),
                    display_text(&first.output)
                )
            } else {
                let paths = causes
                    .take(LIMIT)
                    .map(|item| display_text(&item.input))
                    .collect::<Vec<_>>();
                let more = abort.errors.saturating_sub(LIMIT);
                let suffix = if more == 0 {
                    String::new()
                } else {
                    format!(" (+{more} more)")
                };
                format!("causes: {}{suffix}", paths.join(", "))
            };
            bail!(
                "verified batch failed: {} direct error(s), {} rolled back; no outputs published; {detail}",
                abort.errors,
                abort.rolled_back
            );
        }
        if let Some(diagnostics) = &diagnostics {
            bail!(
                "batch completed with errors: {diagnostics} · images written: {}",
                summary.succeeded
            );
        }
        let first = summary
            .items
            .iter()
            .find(|item| !item.ok && !item.skipped)
            .unwrap();
        bail!(
            "batch completed with {} failed file(s), first failure: {} -> {}",
            summary.failed,
            display_text(&first.input),
            display_text(&first.output)
        );
    }
    if let (Some(threshold), Some(audit)) = (fail_on, &summary.audit)
        && threshold.triggers(audit.overall_status)
    {
        let threshold = match threshold {
            FailOnThreshold::Warn => "warn",
            FailOnThreshold::Fail => "fail",
        };
        if let Some(diagnostics) = &diagnostics {
            bail!(
                "quality audit gate `{}` triggered --fail-on {threshold}: {diagnostics} · images written: {}",
                audit.policy_id,
                summary.succeeded
            );
        }
        bail!(
            "quality audit gate `{}` triggered --fail-on {threshold}: {} passed, {} warned, {} failed",
            audit.policy_id,
            audit.passed,
            audit.warned,
            audit.failed
        );
    }
    Ok(())
}

async fn cmd_export_pack(args: ExportPackArgs) -> anyhow::Result<()> {
    if !args.input.exists() {
        bail!("input file does not exist: {}", display_path(&args.input));
    }
    if args.input.is_dir() {
        bail!(
            "input path is a directory, not an image file: {}",
            display_path(&args.input)
        );
    }
    check_input_extension(&args.input)?;
    if args.output_dir.exists() && !args.output_dir.is_dir() {
        bail!(
            "output path is a file, not a directory: {}",
            display_path(&args.output_dir)
        );
    }
    preflight_report_extension(
        args.audit.audit_report.as_deref(),
        "--audit-report",
        &[&args.input, &args.output_dir],
        args.contact_sheet.as_deref(),
        Some(&args.output_dir),
    )?;
    let template = find_export_template(&args.template).with_context(|| {
        format!(
            "unknown export template `{}`; run `pixelpatch templates` to list available templates",
            args.template
        )
    })?;
    let resolved = resolve_recipe_with_hints(&args.flags).await?;
    if resolved.unsupported_only {
        bail!(
            "unsupported prompt: {}",
            resolved.unsupported_hints.join(" ")
        );
    }
    for hint in &resolved.unsupported_hints {
        eprintln!("note: {hint}");
    }
    if resolved.suggested_target_kb.is_some() {
        bail!(
            "export-pack cannot apply a prompt size budget to fixed template variants; use apply or batch for --target-kb"
        );
    }
    let recipe = resolved.recipe;
    let (policy_id, policy, fail_on) = resolve_audit_flags(&args.audit)?;
    let delivery = write_export_pack_with_gate(
        &args.input,
        &args.output_dir,
        &recipe,
        &template,
        args.contact_sheet.as_deref(),
        args.overwrite,
        &policy_id,
        &policy,
        args.flags.recipe.as_deref(),
        args.audit.audit_report.as_deref(),
        if args.gate_before_publish {
            fail_on
        } else {
            None
        },
    )?;
    let summary = delivery.summary;
    if delivery.withheld_by_gate {
        let count = summary.variants.len();
        if args.json {
            let mut diagnostic = serde_json::to_value(&summary)?;
            diagnostic["error"] = serde_json::json!("quality_gate");
            diagnostic["published"] = serde_json::json!(false);
            diagnostic["not_published"] = serde_json::json!(count);
            diagnostic["rendered_bytes"] = serde_json::json!(summary.total_output_bytes);
            diagnostic["total_output_bytes"] = serde_json::json!(0);
            println!("{}", serde_json::to_string_pretty(&diagnostic)?);
        } else {
            println!(
                "Export pack `{}` not published: {count} variant(s) withheld",
                summary.template_id
            );
            if let Some(audit) = &summary.audit {
                write_audit_human(io::stdout().lock(), audit, None, false)?;
            }
        }
        bail!(
            "quality audit gate triggered --fail-on {}; no outputs published",
            args.audit.fail_on.as_deref().unwrap_or_default()
        );
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!(
            "Export pack `{}` wrote {} variant(s) -> {} ({:.2} ms)",
            summary.template_id,
            summary.variants.len(),
            display_path(&args.output_dir),
            summary.total_duration_ms
        );
        for v in &summary.variants {
            for warning in &v.report.warnings {
                eprintln!(
                    "note: {}: {}",
                    display_text(&v.filename),
                    display_message(warning, &[&v.filename])
                );
            }
            println!(
                "  - {:<24} {}x{}  {} B ({})",
                display_text(&v.filename),
                v.width,
                v.height,
                v.bytes,
                v.format
            );
        }
        if let Some(sheet) = &summary.contact_sheet_path {
            println!("  Contact sheet: {}", display_text(sheet));
        }
        if let Some(audit) = &summary.audit {
            write_audit_human(io::stdout().lock(), audit, None, false)?;
        }
        if let Some(report_path) = &args.audit.audit_report {
            println!("  Audit report : {}", display_path(report_path));
        }
    }

    if let (Some(threshold), Some(audit)) = (fail_on, &summary.audit)
        && threshold.triggers(audit.overall_status)
    {
        bail!(
            "quality audit gate `{}` triggered --fail-on {}: {} passed, {} warned, {} failed",
            audit.policy_id,
            match threshold {
                FailOnThreshold::Warn => "warn",
                FailOnThreshold::Fail => "fail",
            },
            audit.passed,
            audit.warned,
            audit.failed
        );
    }
    Ok(())
}

fn cmd_audit(args: AuditArgs) -> anyhow::Result<()> {
    let profile = find_audit_profile(&args.profile).with_context(|| {
        let names = builtin_audit_profiles()
            .into_iter()
            .map(|p| p.id)
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "unknown audit profile `{}`; expected one of: {names}",
            args.profile
        )
    })?;
    let mut policy =
        profile
            .policy
            .with_overrides(args.max_kb, args.min_width, args.min_height, None, false)?;
    if args.allow_metadata {
        policy.require_metadata_stripped = false;
    }
    let fail_on = args
        .fail_on
        .as_deref()
        .map(FailOnThreshold::parse)
        .transpose()?;

    preflight_report_extension(
        args.report.as_deref(),
        "--report",
        &[&args.input],
        None,
        None,
    )?;

    let summary = audit_path_with_report(
        &args.input,
        args.recursive,
        &profile.id,
        &policy,
        args.report.as_deref(),
        args.overwrite,
    )?;

    if let Some(report_path) = &args.report {
        write_json_file(report_path, &summary)?;
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!(
            "Audit target : {} ({} item(s))",
            display_text(&args.input.display().to_string()),
            summary.total_items
        );
        write_audit_human(io::stdout().lock(), &summary, None, false)?;
        if let Some(report_path) = &args.report {
            println!(
                "  Audit report : {}",
                display_text(&report_path.display().to_string())
            );
        }
    }

    if let Some(threshold) = fail_on
        && threshold.triggers(summary.overall_status)
    {
        bail!(
            "quality audit `{}` triggered --fail-on {}: {} passed, {} warned, {} failed",
            summary.policy_id,
            match threshold {
                FailOnThreshold::Warn => "warn",
                FailOnThreshold::Fail => "fail",
            },
            summary.passed,
            summary.warned,
            summary.failed
        );
    }
    Ok(())
}

fn resolve_audit_flags(
    flags: &AuditFlags,
) -> anyhow::Result<(String, AuditPolicy, Option<FailOnThreshold>)> {
    let profile = find_audit_profile(&flags.audit_profile).with_context(|| {
        let names = builtin_audit_profiles()
            .into_iter()
            .map(|p| p.id)
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "unknown audit profile `{}`; expected one of: {names}",
            flags.audit_profile
        )
    })?;
    let policy = profile.policy.with_overrides(
        flags.max_kb,
        flags.min_width,
        flags.min_height,
        flags.max_upscale,
        flags.require_alpha,
    )?;
    let fail_on = flags
        .fail_on
        .as_deref()
        .map(FailOnThreshold::parse)
        .transpose()?;
    Ok((profile.id, policy, fail_on))
}

// One terminal line per failed item. The input and output may hold
// newlines or tabs; the cause may repeat them or hold escaped diagnostics.
fn failure_line(item: &pixelpatch::batch::BatchItemResult, err: &str) -> String {
    format!(
        "{} -> {}",
        display_text(&item.input),
        display_message(err, &[&item.input, &item.output])
    )
}

fn write_audit_human(
    mut output: impl Write,
    audit: &AuditSummary,
    batch: Option<&BatchSummary>,
    issues_only: bool,
) -> io::Result<()> {
    // A verification abort replaces staged audit records with synthetic
    // failures for JSON compatibility. Count only retained quality results here.
    if let Some(batch) = batch.filter(|b| b.verification_abort.is_some()) {
        let quality_failures = audit
            .items
            .iter()
            .zip(&batch.items)
            .filter(|(audit, result)| {
                result.verification_status == Some(VerificationStatus::Verified)
                    && audit.status == AuditSeverity::Fail
            })
            .count();
        writeln!(
            output,
            "  Quality of verified outputs [{}]: {} pass, {} warn, {} fail",
            audit.policy_id, audit.passed, audit.warned, quality_failures
        )?;
    } else {
        writeln!(
            output,
            "  Quality Audit [{}]: {} ({} pass, {} warn, {} fail)",
            audit.policy_id,
            audit.overall_status.as_str().to_uppercase(),
            audit.passed,
            audit.warned,
            audit.failed
        )?;
    }
    for (index, item) in audit.items.iter().enumerate() {
        let status = batch.and_then(|batch| batch.items[index].verification_status);
        if status == Some(VerificationStatus::RolledBack) {
            if !issues_only {
                writeln!(
                    output,
                    "    [ROLLBACK] [not published] {} [rolled back]",
                    display_text(&item.id)
                )?;
            }
            continue;
        }
        if issues_only && item.status == AuditSeverity::Pass {
            continue;
        }
        // Batch and audit items share scan order. Delivery is independent of
        // quality, including when a gate fails after the file was written.
        let (label, reported_error) = if let Some(batch) = batch {
            let result = &batch.items[index];
            let verified = batch.verified_existing.is_some();
            let delivery = match (result.ok, result.skipped, verified) {
                (true, _, _) => "written",
                (_, true, true) => "verified",
                (_, true, false) => "skipped",
                (_, _, true) => "not published",
                (_, _, false) if result.error.is_none() => "not published",
                _ => "not written",
            };
            let reason = if status == Some(VerificationStatus::Error) {
                " [cause]"
            } else {
                ""
            };
            (
                format!("[{delivery}] {}{reason}", display_text(&item.id)),
                result.error.is_some(),
            )
        } else {
            (display_text(&item.filename), false)
        };
        if item.findings.is_empty() {
            writeln!(
                output,
                "    [PASS] {:<24} {}x{}  {} B",
                label, item.width, item.height, item.bytes
            )?;
        } else {
            for finding in &item.findings {
                if reported_error && finding.code == "processing_failed" {
                    // The full cause already appears once on stderr.
                    if !issues_only || batch.is_some_and(|batch| batch.verified_existing.is_some())
                    {
                        writeln!(output, "    [FAIL] {label}")?;
                    }
                    continue;
                }
                writeln!(
                    output,
                    "    [{}] {:<24} {} — {}",
                    finding.severity.as_str().to_uppercase(),
                    label,
                    finding.code,
                    display_message(&finding.message, &[&item.id, &item.filename])
                )?;
            }
        }
    }
    Ok(())
}

fn write_json_file<T: serde::Serialize>(path: &std::path::Path, value: &T) -> anyhow::Result<()> {
    if path.is_dir() {
        bail!(
            "JSON report path is a directory, not a file: {}",
            display_path(path)
        );
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory {}", display_path(parent)))?;
    }
    pixelpatch::fsutil::write_atomic(path, serde_json::to_string_pretty(value)?)
        .with_context(|| format!("failed to write JSON report to {}", display_path(path)))?;
    Ok(())
}

fn cmd_contact_sheet(args: ContactSheetArgs) -> anyhow::Result<()> {
    if !args.input_dir.exists() || !args.input_dir.is_dir() {
        bail!(
            "input directory does not exist: {}",
            display_path(&args.input_dir)
        );
    }
    pixelpatch::contact_sheet::check_contact_sheet_path(&args.output)?;
    if !(1..=8).contains(&args.columns) {
        bail!(
            "invalid --columns {}; expected an integer in 1..=8",
            args.columns
        );
    }
    if !(64..=1024).contains(&args.tile_size) {
        bail!(
            "invalid --tile-size {}; expected an integer in 64..=1024",
            args.tile_size
        );
    }

    let entries = scan_images(&args.input_dir, false)?;
    if entries.is_empty() {
        bail!(
            "no supported images found in directory: {}",
            display_path(&args.input_dir)
        );
    }
    let mut plan = OutputPlan::default();
    for path in &entries {
        plan.input(path)?;
    }
    plan.output(&args.output, "contact sheet", args.overwrite)?;
    drop(plan);
    if entries.len() > MAX_CONTACT_SHEET_TILES {
        eprintln!(
            "note: found {} images in {}; contact sheet includes the first {} sorted files",
            entries.len(),
            display_path(&args.input_dir),
            MAX_CONTACT_SHEET_TILES
        );
    }

    let mut sheet = ContactSheetBuilder::new(
        &ContactSheetOptions {
            columns: args.columns,
            tile_size: args.tile_size,
            ..ContactSheetOptions::default()
        },
        entries.len().min(MAX_CONTACT_SHEET_TILES),
    );
    for path in entries.into_iter().take(MAX_CONTACT_SHEET_TILES) {
        let bytes = std::fs::read(&path)
            .with_context(|| format!("failed to read image {}", display_path(&path)))?;
        let (img, _) = decode_image(&bytes)
            .with_context(|| format!("failed to decode image {}", display_path(&path)))?;
        // Preserve the first read/decode error even for an oversized layout.
        if let Ok(builder) = &mut sheet {
            match img {
                image::DynamicImage::ImageRgb8(rgb) => builder.add_rgb_image(&rgb),
                other => builder.add_image(&other.into_rgba8()),
            }
        }
    }
    let sheet = sheet?.finish()?;

    if let Some(parent) = args.output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory {}", display_path(parent)))?;
    }
    pixelpatch::fsutil::write_atomic(&args.output, &sheet.encoded_png).with_context(|| {
        format!(
            "failed to write contact sheet to {}",
            display_path(&args.output)
        )
    })?;
    println!(
        "Built contact sheet ({} tiles, {}x{} grid, {}x{} px, {} B) -> {}",
        sheet.tiles,
        sheet.columns,
        sheet.rows,
        sheet.image.width(),
        sheet.image.height(),
        sheet.encoded_png.len(),
        display_path(&args.output)
    );
    Ok(())
}

fn cmd_templates(json: bool) -> anyhow::Result<()> {
    let templates = builtin_export_templates();
    if json {
        println!("{}", serde_json::to_string_pretty(&templates)?);
    } else {
        for t in templates {
            println!(
                "{:<16} [{} variants] {} — {}",
                t.id,
                t.variants.len(),
                t.label,
                t.summary
            );
        }
    }
    Ok(())
}

async fn cmd_suggest(args: SuggestArgs) -> anyhow::Result<()> {
    let prompt = match (args.prompt_positional, args.prompt) {
        (Some(_), Some(_)) => {
            bail!(
                "cannot specify both a positional prompt and --prompt; pass the intent in one place only"
            );
        }
        (Some(p), None) | (None, Some(p)) => p,
        (None, None) => {
            bail!(
                "missing prompt: pass a natural-language intent positionally (e.g. `pixelpatch suggest \"小红书封面 3:4\"`) or via --prompt"
            );
        }
    };
    if prompt.trim().is_empty() {
        bail!("prompt must not be empty");
    }

    if let Some(out_path) = &args.output {
        OutputPlan::default().recipe_output(out_path, "suggested recipe", args.overwrite)?;
    }
    let suggestion = if args.local_only {
        suggest_recipe_offline(&prompt)
    } else {
        let ai_cfg = if let Some(url) = args.ai_url {
            Some(AiEndpointConfig {
                base_url: url,
                api_key: args
                    .ai_key
                    .or_else(|| std::env::var("PIXELPATCH_AI_KEY").ok()),
                model: args.ai_model.unwrap_or_else(|| "gpt-4o-mini".into()),
            })
        } else {
            AiEndpointConfig::from_env()
        };
        suggest_recipe(&prompt, None, ai_cfg.as_ref()).await
    };

    if let Some(out_path) = &args.output {
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory {}", display_path(parent)))?;
        }
        pixelpatch::fsutil::write_atomic(out_path, suggestion.recipe.to_json_pretty()?)
            .with_context(|| {
                format!(
                    "failed to write suggested recipe to {}",
                    display_path(out_path)
                )
            })?;
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&suggestion)?);
    } else {
        println!(
            "Status     : {} (not applied to any pixels)",
            suggestion.status
        );
        println!(
            "Source     : {:?} (confidence {:.0}%)",
            suggestion.source,
            suggestion.confidence * 100.0
        );
        println!("Rationale  : {}", suggestion.rationale);
        if let Some(kb) = suggestion.suggested_target_kb {
            let fmt = suggestion
                .suggested_format
                .as_deref()
                .unwrap_or("jpeg")
                .to_ascii_uppercase();
            println!("TargetSize : <= {kb} KB (recommended format: {fmt}; pass --target-kb {kb})");
        }
        for hint in &suggestion.unsupported_hints {
            println!("Note       : {hint}");
        }
        if let Some(fb) = &suggestion.fallback_reason {
            println!("Fallback   : {fb}");
        }
        println!(
            "\nSuggested recipe JSON:\n{}",
            suggestion.recipe.to_json_pretty()?
        );
    }
    Ok(())
}

fn cmd_presets(json: bool) -> anyhow::Result<()> {
    let presets = builtin_presets();
    if json {
        println!("{}", serde_json::to_string_pretty(&presets)?);
    } else {
        for p in presets {
            println!(
                "{:<16} [{:<8}] {} — {}",
                p.id, p.category, p.label, p.summary
            );
        }
    }
    Ok(())
}

fn cmd_inspect(input: PathBuf, json: bool) -> anyhow::Result<()> {
    if !input.exists() {
        bail!("input file does not exist: {}", display_path(&input));
    }
    if input.is_dir() {
        bail!(
            "input path is a directory, not an image file: {} (use `pixelpatch audit` for folders)",
            display_path(&input)
        );
    }
    pixelpatch::outputs::check_image_path(&input)?;
    let bytes = std::fs::read(&input)
        .with_context(|| format!("failed to read {}", display_path(&input)))?;
    check_input_extension(&input)?;
    let (img, fmt) = decode_rgba(&bytes)
        .with_context(|| format!("failed to decode image {}", display_path(&input)))?;
    let animated = is_animated_image(&bytes, fmt);
    let stats = compute_image_stats(&img, bytes.len());
    if json {
        println!("{}", serde_json::to_string_pretty(&stats)?);
    } else {
        println!("File       : {}", display_path(&input));
        println!(
            "Format     : {}",
            fmt.map(|f| format!("{f:?}"))
                .unwrap_or_else(|| "Unknown".into())
        );
        if animated {
            println!("Animated   : yes (first frame inspected)");
        }
        println!("Dimensions : {}x{}", stats.width, stats.height);
        println!("Size       : {} bytes", stats.bytes);
        println!("Has alpha  : {}", stats.has_alpha);
        println!(
            "Luminance  : mean {:.4} (std {:.4})",
            stats.mean_luminance, stats.luminance_std
        );
        println!("Saturation : mean {:.4}", stats.mean_saturation);
    }
    Ok(())
}

fn cmd_sample(output: PathBuf, width: u32, height: u32, overwrite: bool) -> anyhow::Result<()> {
    if output
        .extension()
        .is_some_and(|extension| !extension.eq_ignore_ascii_case("png"))
    {
        bail!(
            "sample output path {} has a non-PNG extension; choose an unused .png path",
            display_path(&output)
        );
    }
    OutputPlan::default().output(&output, "sample", overwrite)?;
    let bytes = generate_sample_png_bytes(width, height)?;
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory {}", display_path(parent)))?;
    }
    pixelpatch::fsutil::write_atomic(&output, &bytes)
        .with_context(|| format!("failed to write sample PNG to {}", display_path(&output)))?;
    println!(
        "Generated deterministic sample PNG ({}x{}, {} bytes) at {}",
        width,
        height,
        bytes.len(),
        display_path(&output)
    );
    if output.extension().is_none() {
        eprintln!(
            "note: {} is directly usable, but folder scans (audit, batch, contact-sheet) skip it; copy it to an unused .png path to include it",
            display_path(&output)
        );
    }
    Ok(())
}

struct ResolvedRecipe {
    recipe: Recipe,
    suggested_target_kb: Option<u64>,
    unsupported_hints: Vec<String>,
    unsupported_only: bool,
}

async fn resolve_recipe_with_hints(flags: &RecipeFlags) -> anyhow::Result<ResolvedRecipe> {
    let mut suggested_target_kb = None;
    let mut unsupported_hints = Vec::new();
    let mut prompt_unsupported_only = false;
    let mut recipe = if let Some(path) = &flags.recipe {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read recipe {}", display_path(path)))?;
        Recipe::from_json_str(&raw)
            .with_context(|| format!("invalid recipe {}", display_path(path)))?
    } else if let Some(preset_id) = &flags.preset {
        let preset = find_preset(preset_id).with_context(|| {
            format!(
                "unknown preset `{preset_id}`; run `pixelpatch presets` to list available presets"
            )
        })?;
        preset.recipe
    } else if let Some(prompt) = &flags.prompt {
        if prompt.trim().is_empty() {
            bail!("--prompt must not be empty");
        }
        let suggestion = suggest_recipe(prompt, None, None).await;
        suggested_target_kb = suggestion.suggested_target_kb;
        unsupported_hints = suggestion.unsupported_hints;
        prompt_unsupported_only = suggestion.matched_intents.is_empty()
            && suggestion.recipe.operations.is_empty()
            && suggestion.suggested_target_kb.is_none()
            && !unsupported_hints.is_empty();
        suggestion.recipe
    } else {
        Recipe::default()
    };

    let has_manual_ops = flags.crop.is_some()
        || flags.center_crop.is_some()
        || flags.resize.is_some()
        || flags.auto_level.is_some()
        || flags.exposure.is_some()
        || flags.brightness.is_some()
        || flags.grayscale
        || flags.contrast.is_some()
        || flags.temperature.is_some()
        || flags.saturation.is_some()
        || flags.sharpen.is_some()
        || flags.pad_square.is_some();

    if flags.keep_metadata {
        recipe.strip_metadata = false;
    }

    if let Some(spec) = &flags.crop {
        let (x, y, w, h) = parse_crop_spec(spec)?;
        recipe.operations.push(Operation::Crop {
            x,
            y,
            width: w,
            height: h,
        });
    }

    if let Some(spec) = &flags.center_crop {
        let (aw, ah) = parse_aspect_spec(spec)?;
        recipe.operations.push(Operation::CenterCrop {
            aspect_w: aw,
            aspect_h: ah,
        });
    }

    if let Some(spec) = &flags.resize {
        let fit = parse_resize_fit(&flags.fit)?;
        let (w, h) = parse_resize_spec(spec)?;
        if flags.prompt.is_some() {
            recipe
                .operations
                .retain(|op| !matches!(op, Operation::Resize { .. }));
        }
        recipe.operations.push(Operation::Resize {
            width: w,
            height: h,
            fit,
        });
    }

    if let Some(clip) = flags.auto_level {
        recipe
            .operations
            .push(Operation::AutoLevel { clip_percent: clip });
    }
    if let Some(stops) = flags.exposure {
        recipe.operations.push(Operation::Exposure { stops });
    }
    if let Some(delta) = flags.brightness {
        recipe.operations.push(Operation::Brightness { delta });
    }
    if flags.grayscale {
        recipe.operations.push(Operation::Grayscale {});
    }
    if let Some(amount) = flags.contrast {
        recipe.operations.push(Operation::Contrast { amount });
    }
    if let Some(shift) = flags.temperature {
        recipe.operations.push(Operation::Temperature { shift });
    }
    if let Some(amount) = flags.saturation {
        recipe.operations.push(Operation::Saturation { amount });
    }
    if let Some(amount) = flags.sharpen {
        recipe.operations.push(Operation::Sharpen {
            amount,
            radius: flags.sharpen_radius,
        });
    }
    if let Some(size) = flags.pad_square {
        recipe.operations.push(Operation::PadSquare {
            size,
            padding_percent: flags.pad_percent,
            background: [255, 255, 255, 255],
        });
    }

    recipe.validate()?;
    Ok(ResolvedRecipe {
        recipe,
        suggested_target_kb,
        unsupported_hints,
        unsupported_only: prompt_unsupported_only && !has_manual_ops,
    })
}

fn validate_quality(quality: u8) -> anyhow::Result<()> {
    if !(1..=100).contains(&quality) {
        bail!("invalid --quality {quality}; expected an integer in 1..=100");
    }
    Ok(())
}

fn parse_target_kb(target_kb: Option<u64>) -> anyhow::Result<Option<usize>> {
    match target_kb {
        None => Ok(None),
        Some(0) => bail!("invalid --target-kb 0; expected at least 1 KB"),
        Some(kb) if kb > 50_000 => {
            bail!("invalid --target-kb {kb}; expected value in 1..=50000 KB")
        }
        Some(kb) => Ok(Some((kb as usize).saturating_mul(1024))),
    }
}

fn parse_resize_fit(raw: &str) -> anyhow::Result<ResizeFit> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "contain" => Ok(ResizeFit::Contain),
        "cover" => Ok(ResizeFit::Cover),
        "exact" => Ok(ResizeFit::Exact),
        other => bail!("invalid --fit `{other}`; expected contain, cover, or exact"),
    }
}

fn parse_resize_spec(spec: &str) -> anyhow::Result<(Option<u32>, Option<u32>)> {
    let s = spec.trim().to_ascii_lowercase();
    if let Some((a, b)) = s.split_once('x') {
        let w = if a.is_empty() {
            None
        } else {
            Some(a.parse::<u32>().context("invalid resize width")?)
        };
        let h = if b.is_empty() {
            None
        } else {
            Some(b.parse::<u32>().context("invalid resize height")?)
        };
        Ok((w, h))
    } else {
        let dim = s
            .parse::<u32>()
            .context("invalid --resize dimension (use WxH or N)")?;
        Ok((Some(dim), Some(dim)))
    }
}

fn parse_crop_spec(spec: &str) -> anyhow::Result<(u32, u32, u32, u32)> {
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        bail!("invalid --crop `{spec}`; expected X,Y,W,H");
    }
    Ok((
        parts[0].parse()?,
        parts[1].parse()?,
        parts[2].parse()?,
        parts[3].parse()?,
    ))
}

fn parse_aspect_spec(spec: &str) -> anyhow::Result<(u32, u32)> {
    let (a, b) = spec.trim().split_once(':').with_context(|| {
        format!("invalid --center-crop `{spec}`; expected W:H like 1:1 or 16:9")
    })?;
    Ok((a.trim().parse()?, b.trim().parse()?))
}
