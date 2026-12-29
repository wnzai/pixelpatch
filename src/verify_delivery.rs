//! Read-only verification of a trusted, published batch report.
mod open;

use std::collections::HashSet;
use std::io::{self, BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use pixelpatch::audit::{AuditPolicy, AuditSeverity, ItemAudit};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SCOPE: &str = "Only listed files are checked. A match means the bytes agree with the trusted report. It does not prove quality, recipe or origin. Kept outputs may predate the recipe.";

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Delivery {
    Written,
    KeptUnverified,
    Verified,
    NotWritten,
}

#[derive(Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct DeliveryCounts {
    written: usize,
    kept_unverified: usize,
    verified: usize,
    not_written: usize,
}

#[derive(Deserialize)]
struct Report {
    total_items: usize,
    total_bytes: usize,
    overall_status: AuditSeverity,
    passed: usize,
    warned: usize,
    failed: usize,
    policy_id: String,
    policy: AuditPolicy,
    delivery_counts: DeliveryCounts,
    items: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(flatten)]
    audit: ItemAudit,
    delivery: Delivery,
    // Missing means an older schema. Explicit null is valid but cannot match.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    output_relative_path: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    sha256: Option<String>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Match,
    Mismatch,
    Missing,
    Unreadable,
    UnsafePath,
    NoBasis,
    NotWritten,
}

impl From<io::Error> for Status {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            io::ErrorKind::InvalidInput | io::ErrorKind::NotADirectory => Self::UnsafePath,
            _ => Self::Unreadable,
        }
    }
}

#[derive(Default, Serialize)]
struct Counts {
    matched: usize,
    mismatched: usize,
    missing: usize,
    unreadable: usize,
    unsafe_path: usize,
    no_basis: usize,
    not_written: usize,
}

#[derive(Serialize)]
struct Checked {
    id: String,
    output_relative_path: Option<String>,
    delivery: Delivery,
    quality_status: AuditSeverity,
    expected_sha256: Option<String>,
    actual_sha256: Option<String>,
    status: Status,
}

#[derive(Serialize)]
struct Verification {
    scope: &'static str,
    all_matched: bool,
    total_items: usize,
    counts: Counts,
    policy_id: String,
    overall_status: AuditSeverity,
    delivery_counts: DeliveryCounts,
    items: Vec<Checked>,
}

fn valid_path(path: &str) -> bool {
    // Reports always use slash boundaries. Backslashes inside a Unix
    // component are literal and must never be reinterpreted as separators.
    let bytes = path.as_bytes();
    if path.starts_with(r"\\")
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
    {
        return false;
    }
    path.split('/').all(|part| {
        if matches!(part, "" | "." | "..") || part.contains('\0') {
            return false;
        }
        #[cfg(windows)]
        {
            // Reject drive prefixes, alternate streams, Win32 trimming and
            // device names before joining even a single component.
            if part.contains(['\\', ':']) || part.ends_with(['.', ' ']) {
                return false;
            }
            let stem = part
                .split('.')
                .next()
                .unwrap()
                .trim_end()
                .to_ascii_uppercase();
            if matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) || ["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|n| {
                    matches!(
                        n,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            }) {
                return false;
            }
        }
        true
    })
}

fn key(path: &str) -> String {
    #[cfg(target_os = "macos")]
    return icu_normalizer::DecomposingNormalizer::new_nfd()
        .normalize(&path.to_lowercase())
        .into_owned();
    #[cfg(windows)]
    return path.to_lowercase();
    #[cfg(not(any(windows, target_os = "macos")))]
    path.to_owned()
}

impl Report {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.total_items > 0 && self.total_items == self.items.len(),
            "empty report or inconsistent total_items"
        );
        self.policy.validate()?;
        ensure!(!self.policy_id.is_empty(), "empty policy_id");
        let mut ids = HashSet::new();
        let mut paths = HashSet::new();
        let mut counts = DeliveryCounts::default();
        let (mut passed, mut warned, mut failed) = (0usize, 0usize, 0usize);
        let mut total_bytes = 0usize;
        for (index, row) in self.items.iter().enumerate() {
            let n = index + 1;
            let item = &row.audit;
            ensure!(
                !item.id.is_empty() && ids.insert(&item.id),
                "item {n}: empty or duplicate id"
            );
            ensure!(
                item.status
                    == item
                        .findings
                        .iter()
                        .map(|finding| finding.severity)
                        .max()
                        .unwrap_or(AuditSeverity::Pass),
                "item {n}: inconsistent quality status"
            );
            match item.status {
                AuditSeverity::Pass => passed += 1,
                AuditSeverity::Warn => warned += 1,
                AuditSeverity::Fail => failed += 1,
            }
            total_bytes = total_bytes
                .checked_add(item.bytes)
                .context("total_bytes overflow")?;
            if let Some(path) = &row.output_relative_path {
                ensure!(valid_path(path), "item {n}: unsafe output_relative_path");
                ensure!(
                    paths.insert(key(path)),
                    "item {n}: duplicate output_relative_path"
                );
                ensure!(
                    path.rsplit('/').next() == Some(&item.filename),
                    "item {n}: filename differs from output_relative_path"
                );
            }
            if let Some(hash) = &row.sha256 {
                ensure!(
                    item.bytes > 0,
                    "item {n}: unexpected sha256 for an unprocessed image"
                );
                ensure!(
                    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                    "item {n}: invalid sha256"
                );
            }
            match row.delivery {
                Delivery::Written => counts.written += 1,
                Delivery::Verified => counts.verified += 1,
                Delivery::KeptUnverified => counts.kept_unverified += 1,
                Delivery::NotWritten => {
                    ensure!(
                        row.output_relative_path.is_none()
                            && row.sha256.is_none()
                            && item.bytes == 0,
                        "item {n}: not_written cannot have output evidence"
                    );
                    counts.not_written += 1;
                }
            }
        }
        ensure!(
            counts == self.delivery_counts,
            "inconsistent delivery_counts"
        );
        ensure!(
            (passed, warned, failed) == (self.passed, self.warned, self.failed)
                && total_bytes == self.total_bytes,
            "inconsistent audit counts or total_bytes"
        );
        ensure!(
            self.items.iter().map(|row| row.audit.status).max() == Some(self.overall_status),
            "inconsistent overall_status"
        );
        Ok(())
    }
}

fn hash_file(mut file: std::fs::File) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(format!("{:x}", hash.finalize())),
            Ok(n) => hash.update(&buffer[..n]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

fn verify(report: &Path, root: &Path) -> Result<Verification> {
    let file = open::report(report).context("cannot open trusted report as a regular file")?;
    let report: Report = serde_json::from_reader(BufReader::new(file)).context(
        "invalid delivery report (requires batch --include-delivery with paths and sha256)",
    )?;
    report.validate()?;
    let root =
        open::Root::new(root).context("cannot open received root as a non-link directory")?;
    let mut counts = Counts::default();
    let mut items = Vec::with_capacity(report.total_items);
    for row in report.items {
        let mut actual = None;
        let status = match (&row.output_relative_path, &row.sha256) {
            _ if row.delivery == Delivery::NotWritten => Status::NotWritten,
            (Some(path), Some(expected)) => match root
                .image(path)
                .and_then(|file| hash_file(file).map_err(|_| Status::Unreadable))
            {
                Ok(hash) => {
                    let matches = hash.eq_ignore_ascii_case(expected);
                    actual = Some(hash);
                    if matches {
                        Status::Match
                    } else {
                        Status::Mismatch
                    }
                }
                Err(status) => status,
            },
            _ => Status::NoBasis,
        };
        match status {
            Status::Match => counts.matched += 1,
            Status::Mismatch => counts.mismatched += 1,
            Status::Missing => counts.missing += 1,
            Status::Unreadable => counts.unreadable += 1,
            Status::UnsafePath => counts.unsafe_path += 1,
            Status::NoBasis => counts.no_basis += 1,
            Status::NotWritten => counts.not_written += 1,
        }
        items.push(Checked {
            id: row.audit.id,
            output_relative_path: row.output_relative_path,
            delivery: row.delivery,
            quality_status: row.audit.status,
            expected_sha256: row.sha256,
            actual_sha256: actual,
            status,
        });
    }
    Ok(Verification {
        scope: SCOPE,
        all_matched: counts.matched == report.total_items,
        total_items: report.total_items,
        counts,
        policy_id: report.policy_id,
        overall_status: report.overall_status,
        delivery_counts: report.delivery_counts,
        items,
    })
}

pub(super) fn command(report: &Path, root: &Path, json: bool) -> i32 {
    let checked = match verify(report, root) {
        Ok(value) => value,
        Err(err) => {
            let message = format!("{err:#}");
            if json {
                println!(
                    "{}",
                    serde_json::json!({"all_matched":false,"error":message})
                );
            } else {
                eprintln!("error: {}", message.escape_debug());
            }
            return 2;
        }
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&checked).expect("serializable verification")
        );
    } else {
        println!("{SCOPE}");
        for item in &checked.items {
            let path = item
                .output_relative_path
                .as_deref()
                .unwrap_or("<no output path>");
            println!(
                "[{}] {path:?} (input {:?}, delivery {}, quality {})",
                serde_json::json!(item.status).as_str().unwrap(),
                item.id,
                serde_json::json!(item.delivery).as_str().unwrap(),
                item.quality_status.as_str()
            );
        }
        let c = &checked.counts;
        println!(
            "{} listed, {} matched, {} different, {} missing, {} unreadable, {} unsafe, {} without evidence, {} not written. Report quality ({:?}): {}.",
            checked.total_items,
            c.matched,
            c.mismatched,
            c.missing,
            c.unreadable,
            c.unsafe_path,
            c.no_basis,
            c.not_written,
            checked.policy_id,
            checked.overall_status.as_str()
        );
    }
    i32::from(!checked.all_matched)
}
