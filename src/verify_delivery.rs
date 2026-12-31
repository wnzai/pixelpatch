//! Read-only verification of a trusted, published batch report.
mod directory;
mod open;

use std::collections::{HashMap, HashSet};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use pixelpatch::audit::{AuditPolicy, AuditSeverity, ItemAudit};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SCOPE: &str = "Only listed files are checked. A match means the bytes agree with the trusted report. It does not prove quality, recipe or origin. Kept outputs may predate the recipe.";

const STRICT_SCOPE: &str = "Listed files are checked against the trusted report. The entire root is also checked for extra files and uninspectable entries. A match does not prove quality, recipe or origin. Kept outputs may predate the recipe.";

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
    #[serde(default, deserialize_with = "present")]
    delivery_counts: Option<DeliveryCounts>,
    items: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(flatten)]
    audit: ItemAudit,
    #[serde(default, deserialize_with = "present")]
    delivery: Option<Delivery>,
    #[serde(default, deserialize_with = "present")]
    output_relative_path: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    sha256: Option<Option<String>>,
}

// Preserve the difference between an absent field (old schema) and explicit
// null (a current report without evidence). Invalid values still fail parsing.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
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
    #[serde(skip)]
    identity: Option<open::Identity>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    directory_check: Option<directory::Check>,
    /// Report rows (by index) that opened one and the same file. Terminal
    /// output only; JSON keeps the per-item status.
    #[serde(skip)]
    shared: Vec<Vec<usize>>,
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
        // Only a consistent earlier schema merits a request for a new report.
        // Mixed rows or damaged totals are ordinary validation errors.
        // An incomplete first row must not set the schema for the entire album.
        // The outer Option tests for the key, so an explicit null still counts.
        let has_delivery = self.items.iter().any(|row| row.delivery.is_some());
        let has_paths = self
            .items
            .iter()
            .any(|row| row.output_relative_path.is_some());
        let has_hashes = self.items.iter().any(|row| row.sha256.is_some());
        ensure!(
            self.delivery_counts.is_some() || !(has_delivery || has_paths || has_hashes),
            "missing delivery_counts"
        );
        ensure!(
            has_delivery || self.delivery_counts.is_none(),
            "delivery_counts without any item delivery"
        );
        let mut ids = HashSet::new();
        let mut paths = HashSet::new();
        let mut counts = DeliveryCounts::default();
        let (mut passed, mut warned, mut failed) = (0usize, 0usize, 0usize);
        let mut total_bytes = 0usize;
        for (index, row) in self.items.iter().enumerate() {
            let n = index + 1;
            let item = &row.audit;
            ensure!(
                !has_delivery || row.delivery.is_some(),
                "item {n}: missing delivery"
            );
            ensure!(
                !has_paths || row.output_relative_path.is_some(),
                "item {n}: missing output_relative_path"
            );
            ensure!(
                !has_hashes || row.sha256.is_some(),
                "item {n}: missing sha256"
            );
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
            if let Some(Some(path)) = &row.output_relative_path {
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
            if let Some(Some(hash)) = &row.sha256 {
                ensure!(
                    item.bytes > 0,
                    "item {n}: unexpected sha256 for an unprocessed image"
                );
                ensure!(
                    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                    "item {n}: invalid sha256"
                );
            }
            let Some(delivery) = row.delivery else {
                continue;
            };
            match delivery {
                Delivery::Written => counts.written += 1,
                Delivery::Verified => counts.verified += 1,
                Delivery::KeptUnverified => counts.kept_unverified += 1,
                Delivery::NotWritten => {
                    ensure!(
                        row.output_relative_path
                            .as_ref()
                            .is_none_or(Option::is_none)
                            && row.sha256.as_ref().is_none_or(Option::is_none)
                            && item.bytes == 0,
                        "item {n}: not_written cannot have output evidence"
                    );
                    counts.not_written += 1;
                }
            }
        }
        if let Some(declared) = &self.delivery_counts {
            ensure!(&counts == declared, "inconsistent delivery_counts");
        }
        ensure!(
            (passed, warned, failed) == (self.passed, self.warned, self.failed)
                && total_bytes == self.total_bytes,
            "inconsistent audit counts or total_bytes"
        );
        ensure!(
            self.items.iter().map(|row| row.audit.status).max() == Some(self.overall_status),
            "inconsistent overall_status"
        );
        ensure!(
            has_delivery && has_paths && has_hashes,
            "This report lacks delivery details, output paths or SHA-256. Ask the sender for a new trusted report from a current version of PixelPatch using batch --include-delivery --audit-report NEW_REPORT.json."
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

fn verify(report: &Path, root: &Path, reject_extra: bool) -> Result<Verification> {
    let file = open::report(report)?;
    let report: Report =
        serde_json::from_reader(BufReader::new(file)).with_context(|| format!(
            "invalid delivery report: --report file `{}`. Check that this is the trusted delivery report outside the received root",
            report.display()
        ))?;
    report.validate()?;
    let root = open::received_root(root)?;
    let mut counts = Counts::default();
    let mut items = Vec::with_capacity(report.total_items);
    for row in report.items {
        let delivery = row.delivery.context("missing delivery")?;
        let path = row
            .output_relative_path
            .context("missing output_relative_path")?;
        let expected_sha256 = row.sha256.context("missing sha256")?;
        let mut actual = None;
        let mut identity = None;
        let status = match (&path, &expected_sha256) {
            _ if delivery == Delivery::NotWritten => Status::NotWritten,
            (Some(path), Some(expected)) => match root.image(path).and_then(|(file, id)| {
                identity = Some(id);
                hash_file(file).map_err(|_| Status::Unreadable)
            }) {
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
            identity,
            id: row.audit.id,
            output_relative_path: path,
            delivery,
            quality_status: row.audit.status,
            expected_sha256,
            actual_sha256: actual,
            status,
        });
    }
    // A receiving volume can fold names that were distinct for the sender, so
    // two rows may open one file. Neither row can confirm it.
    let shared = shared_groups(items.iter().map(|item| item.identity));
    for &index in shared.iter().flatten() {
        let item = &mut items[index];
        match item.status {
            Status::Match => counts.matched -= 1,
            Status::Mismatch => counts.mismatched -= 1,
            Status::Unreadable => counts.unreadable -= 1,
            _ => continue,
        }
        item.status = Status::UnsafePath;
        counts.unsafe_path += 1;
    }
    let directory_check = reject_extra.then(|| directory::scan(root, &items));
    Ok(Verification {
        scope: if reject_extra { STRICT_SCOPE } else { SCOPE },
        all_matched: counts.matched == report.total_items
            && directory_check.as_ref().is_none_or(directory::Check::clean),
        directory_check,
        total_items: report.total_items,
        counts,
        policy_id: report.policy_id,
        overall_status: report.overall_status,
        delivery_counts: report.delivery_counts.context("missing delivery_counts")?,
        items,
        shared,
    })
}

/// Groups of row indices whose keys are equal, in report order. Rows without
/// a key (nothing was opened) never join a group.
fn shared_groups<K: Eq + std::hash::Hash + Copy>(
    keys: impl Iterator<Item = Option<K>>,
) -> Vec<Vec<usize>> {
    let mut order = Vec::new();
    let mut groups = HashMap::<K, Vec<usize>>::new();
    for (index, key) in keys.enumerate() {
        if let Some(key) = key {
            let group = groups.entry(key).or_insert_with(|| {
                order.push(key);
                Vec::new()
            });
            group.push(index);
        }
    }
    order
        .into_iter()
        .filter_map(|key| groups.remove(&key).filter(|group| group.len() > 1))
        .collect()
}

/// Explains rows that resolved to one file. Printed once, after the rows.
fn shared_note(groups: &[Vec<usize>], path: impl Fn(usize) -> String) -> Vec<String> {
    if groups.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        "Several listed paths opened the same file on this volume, so none of them is confirmed:"
            .to_owned(),
    ];
    for group in groups {
        let names: Vec<String> = group
            .iter()
            .map(|&index| format!("{:?}", path(index)))
            .collect();
        let (last, rest) = names.split_last().expect("a group has at least two rows");
        lines.push(format!(
            "  {} and {last} are one file here.",
            rest.join(", ")
        ));
    }
    lines.push(
        "The receiving volume may treat these names as equivalent. Check how it compares names. \
         Ask the sender for the complete images under names that stay distinct on this volume and for an updated trusted report. \
         Do not delete or overwrite this file. It may be the only copy."
            .to_owned(),
    );
    lines
}

fn write_shared(output: &mut impl Write, checked: &Verification) -> io::Result<()> {
    let path = |index: usize| {
        checked.items[index]
            .output_relative_path
            .clone()
            .unwrap_or_default()
    };
    for line in shared_note(&checked.shared, path) {
        writeln!(output, "{line}")?;
    }
    Ok(())
}

fn write_item(output: &mut impl Write, item: &Checked) -> io::Result<()> {
    let path = item
        .output_relative_path
        .as_deref()
        .unwrap_or("<no output path>");
    writeln!(
        output,
        "[{}] {path:?} (input {:?}, delivery {}, quality {})",
        serde_json::json!(item.status).as_str().unwrap(),
        item.id,
        serde_json::json!(item.delivery).as_str().unwrap(),
        item.quality_status.as_str()
    )
}

fn write_issues(output: &mut impl Write, checked: &Verification) -> io::Result<()> {
    let groups: &[(&str, &[Status])] = &[
        (
            "Ask the sender to resend missing or different files",
            &[Status::Missing, Status::Mismatch],
        ),
        (
            "Check local access and path safety before retrying",
            &[Status::Unreadable, Status::UnsafePath],
        ),
        (
            "Ask the sender for usable verification evidence",
            &[Status::NoBasis],
        ),
        (
            "Ask the sender to produce the unwritten images",
            &[Status::NotWritten],
        ),
    ];
    for (action, statuses) in groups {
        let mut rows = checked
            .items
            .iter()
            .filter(|item| statuses.contains(&item.status))
            .peekable();
        if rows.peek().is_some() {
            writeln!(output, "{action}:")?;
            for item in rows {
                write_item(output, item)?;
            }
        }
    }
    write_shared(output, checked)?;
    if checked.directory_check.is_none() {
        if checked.counts.matched == checked.total_items {
            writeln!(
                output,
                "All listed files match the trusted report byte for byte."
            )?;
        } else {
            let remaining = checked.total_items - checked.counts.matched;
            if remaining == 1 {
                writeln!(output, "1 listed item remains unconfirmed.")?;
            } else {
                writeln!(output, "{remaining} listed items remain unconfirmed.")?;
            }
        }
    }
    let warnings = checked
        .items
        .iter()
        .filter(|item| item.quality_status == AuditSeverity::Warn)
        .count();
    let failures = checked
        .items
        .iter()
        .filter(|item| item.quality_status == AuditSeverity::Fail)
        .count();
    writeln!(
        output,
        "Reported quality: {warnings} warned, {failures} failed. These counts are independent of the byte check."
    )?;
    let kept = checked.delivery_counts.kept_unverified;
    if kept > 0 {
        writeln!(
            output,
            "Sender: {kept} kept_unverified. The sender kept these files without checking them against the current recipe."
        )?;
    } else {
        writeln!(output, "Sender: 0 kept_unverified.")?;
    }
    if checked.directory_check.is_some() {
        return writeln!(output, "{STRICT_SCOPE}");
    }
    writeln!(
        output,
        "Only listed files are compared with the trusted report. Extra files are ignored. A match does not prove quality, recipe or origin."
    )
}

fn write_json(output: impl Write, value: &impl Serialize, pretty: bool) -> io::Result<()> {
    let mut output = BufWriter::with_capacity(8 * 1024, output);
    if pretty {
        serde_json::to_writer_pretty(&mut output, value)?;
    } else {
        serde_json::to_writer(&mut output, value)?;
    }
    output.write_all(b"\n")?;
    output.flush()
}

fn print_json(value: &impl Serialize, pretty: bool, status: i32) -> i32 {
    if let Err(err) = write_json(io::stdout().lock(), value, pretty) {
        let _ = writeln!(
            io::stderr().lock(),
            "error: writing verification JSON: {err}"
        );
        return status.max(1);
    }
    status
}

pub(super) fn command(
    report: &Path,
    root: &Path,
    json: bool,
    issues_only: bool,
    reject_extra: bool,
) -> i32 {
    let checked = match verify(report, root, reject_extra) {
        Ok(value) => value,
        Err(err) => {
            let message = format!("{err:#}");
            if json {
                return print_json(
                    &serde_json::json!({"all_matched":false,"error":message}),
                    false,
                    2,
                );
            }
            let _ = write_human_error(io::stderr().lock(), &message);
            return 2;
        }
    };
    let status = i32::from(!checked.all_matched);
    if json {
        return print_json(&checked, true, status);
    }
    if let Err(err) = write_human(io::stdout().lock(), &checked, issues_only) {
        let _ = write_human_error(
            io::stderr().lock(),
            &format!("writing verification output: {err}"),
        );
        return status.max(1);
    }
    status
}

fn write_human_error(mut output: impl Write, message: &str) -> io::Result<()> {
    writeln!(output, "error: {}", message.escape_debug())?;
    output.flush()
}

fn write_human(
    mut output: impl Write,
    checked: &Verification,
    issues_only: bool,
) -> io::Result<()> {
    if let Some(directory) = &checked.directory_check {
        directory.write_summary(
            &mut output,
            checked.all_matched,
            checked.total_items - checked.counts.matched,
        )?;
    }
    if issues_only {
        write_issues(&mut output, checked)?;
    } else {
        writeln!(output, "{}", checked.scope)?;
        for item in &checked.items {
            write_item(&mut output, item)?;
        }
        write_shared(&mut output, checked)?;
    }
    let c = &checked.counts;
    writeln!(
        output,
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
    )?;
    if let Some(directory) = &checked.directory_check {
        directory.write_issues(&mut output)?;
    }
    output.flush()
}

#[cfg(test)]
mod output_tests {
    use super::*;

    #[derive(Default)]
    struct ShortWriter(Vec<u8>);

    impl Write for ShortWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let count = bytes.len().min(7);
            self.0.extend_from_slice(&bytes[..count]);
            Ok(count)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn streaming_json_matches_previous_bytes_with_short_writes() {
        let checked = Verification {
            scope: STRICT_SCOPE,
            all_matched: false,
            total_items: 1,
            counts: Counts {
                missing: 1,
                ..Counts::default()
            },
            policy_id: "default".into(),
            overall_status: AuditSeverity::Pass,
            delivery_counts: DeliveryCounts {
                written: 1,
                ..DeliveryCounts::default()
            },
            items: vec![Checked {
                identity: None,
                id: "é\"\\\n".repeat(3000),
                output_relative_path: Some("album/é.jpg".into()),
                delivery: Delivery::Written,
                quality_status: AuditSeverity::Pass,
                expected_sha256: Some("a".repeat(64)),
                actual_sha256: None,
                status: Status::Missing,
            }],
            directory_check: Some(directory::Check::default()),
            shared: Vec::new(),
        };
        let mut output = ShortWriter::default();
        write_json(&mut output, &checked, true).unwrap();
        let expected = format!("{}\n", serde_json::to_string_pretty(&checked).unwrap());
        assert_eq!(output.0, expected.as_bytes());

        let diagnostic = serde_json::json!({"all_matched":false,"error":"é\"\\\n"});
        let mut output = ShortWriter::default();
        write_json(&mut output, &diagnostic, false).unwrap();
        assert_eq!(output.0, format!("{diagnostic}\n").as_bytes());
    }

    struct FailingWriter {
        bytes: Vec<u8>,
        fail_write: bool,
    }

    impl Write for FailingWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.fail_write {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.bytes.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }

    #[test]
    fn streaming_json_propagates_write_and_flush_errors() {
        let mut writer = FailingWriter {
            bytes: Vec::new(),
            fail_write: true,
        };
        let err = write_json(&mut writer, &"a".repeat(32 * 1024), true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
        assert!(writer.bytes.is_empty());

        writer.fail_write = false;
        let err = write_json(&mut writer, &"verification", true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(writer.bytes, b"\"verification\"\n");
    }

    #[test]
    fn human_output_and_diagnostics_complete_short_writes_and_check_flush() {
        let checked = Verification {
            scope: STRICT_SCOPE,
            all_matched: true,
            total_items: 1,
            counts: Counts {
                matched: 1,
                ..Counts::default()
            },
            policy_id: "default".into(),
            overall_status: AuditSeverity::Pass,
            delivery_counts: DeliveryCounts {
                written: 1,
                ..DeliveryCounts::default()
            },
            items: vec![Checked {
                identity: None,
                id: "photo".into(),
                output_relative_path: Some("album/é.jpg".into()),
                delivery: Delivery::Written,
                quality_status: AuditSeverity::Pass,
                expected_sha256: None,
                actual_sha256: None,
                status: Status::Match,
            }],
            directory_check: Some(directory::Check::default()),
            shared: Vec::new(),
        };
        let expected = format!(
            "Verification passed. Unconfirmed listed items: 0. Extra files: 0. Unchecked entries: 0.\n\
             {STRICT_SCOPE}\n\
             [match] \"album/é.jpg\" (input \"photo\", delivery written, quality pass)\n\
             1 listed, 1 matched, 0 different, 0 missing, 0 unreadable, 0 unsafe, 0 without evidence, 0 not written. Report quality (\"default\"): pass.\n"
        );
        let message = "invalid é\nreport";
        let expected_error = b"error: invalid \xc3\xa9\\nreport\n";
        let mut output = ShortWriter::default();
        write_human(&mut output, &checked, false).unwrap();
        assert_eq!(output.0, expected.as_bytes());
        let mut diagnostic = ShortWriter::default();
        write_human_error(&mut diagnostic, message).unwrap();
        assert_eq!(diagnostic.0, expected_error);

        let mut writer = FailingWriter {
            bytes: Vec::new(),
            fail_write: true,
        };
        assert_eq!(
            write_human(&mut writer, &checked, false)
                .unwrap_err()
                .kind(),
            io::ErrorKind::BrokenPipe
        );
        assert_eq!(
            write_human_error(&mut writer, message).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        assert!(writer.bytes.is_empty());

        writer.fail_write = false;
        assert_eq!(
            write_human(&mut writer, &checked, false)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(writer.bytes, expected.as_bytes());
        writer.bytes.clear();
        assert_eq!(
            write_human_error(&mut writer, message).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(writer.bytes, expected_error);
    }
}

#[cfg(test)]
mod shared_tests {
    use super::{shared_groups, shared_note};

    #[test]
    fn groups_only_repeated_keys_in_report_order() {
        let keys = [
            Some(7),
            None,
            Some(3),
            Some(7),
            Some(3),
            Some(9),
            Some(7),
            None,
        ];
        assert_eq!(
            shared_groups(keys.into_iter()),
            vec![vec![0, 3, 6], vec![2, 4]]
        );
        assert!(shared_groups([Some(1), Some(2), None].into_iter()).is_empty());
        assert!(shared_groups([None::<u8>, None].into_iter()).is_empty());
    }

    #[test]
    fn note_names_every_path_once_and_gives_safe_next_steps() {
        let paths = ["Straße/Σ.jpg", "STRASSE/ς.jpg", "a.jpg", "A.jpg", "á.jpg"];
        let lines = shared_note(&[vec![0, 1], vec![2, 3, 4]], |i| paths[i].to_owned());
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("Several listed paths opened the same file"));
        assert_eq!(
            lines[1],
            "  \"Straße/Σ.jpg\" and \"STRASSE/ς.jpg\" are one file here."
        );
        assert_eq!(
            lines[2],
            "  \"a.jpg\", \"A.jpg\" and \"á.jpg\" are one file here."
        );
        let advice = &lines[3];
        for phrase in [
            "may treat these names as equivalent",
            "updated trusted report",
            "Do not delete or overwrite",
        ] {
            assert!(advice.contains(phrase), "{advice}");
        }
        // Never asserts a single cause.
        for claim in ["case", "missing", "lost"] {
            assert!(!advice.to_lowercase().contains(claim), "{advice}");
        }
        assert!(shared_note(&[], |_| String::new()).is_empty());
    }
}
