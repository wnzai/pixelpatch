//! A successful `--verify-existing` run can publish only a report or contact
//! sheet. The terminal must say no new images were written and name the
//! attachments that were, while files, JSON and exit codes stay unchanged.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use image::{Rgba, RgbaImage};
use sha2::{Digest, Sha256};

const ZERO: &str = "  No new images written · Attachments written: ";

fn color_png(path: &Path, seed: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    RgbaImage::from_fn(32, 24, |x, y| {
        Rgba([(x * 7 + seed) as u8, (y * 11) as u8, 90, 255])
    })
    .save(path)
    .unwrap();
}

fn batch(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "batch",
            "-i",
            "src",
            "-o",
            "out",
            "--recursive",
            "--format",
            "jpeg",
        ])
        .args(args)
        .output()
        .unwrap()
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn digests(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let hash = Sha256::digest(fs::read(&path).unwrap());
                let name = path.strip_prefix(dir).unwrap().to_path_buf();
                out.insert(name, format!("{hash:x}"));
            }
        }
    }
    out
}

/// Two nested sources and a fully published album, as after an upgrade.
fn album(root: &Path) -> BTreeMap<PathBuf, String> {
    color_png(&root.join("src/a/photo.png"), 3);
    color_png(&root.join("src/b/photo.png"), 40);
    let first = batch(root, &[]);
    assert!(first.status.success(), "{}", text(&first).1);
    digests(&root.join("out"))
}

/// One strict-verification run that publishes attachments and no images.
#[derive(Clone, Copy)]
struct AttachmentCase {
    extra: &'static [&'static str],
    /// Kinds named once in the summary line.
    kinds: &'static str,
    report: Option<&'static str>,
    sheet: Option<&'static str>,
}

#[test]
fn verified_run_with_attachments_names_kinds_once_and_each_path_once() {
    const REPORT: &str = "报告 收据.json";
    const SHEET: &str = "联系表 总览.png";
    let cases = [
        AttachmentCase {
            extra: &["--include-delivery", "--audit-report", REPORT],
            kinds: "audit report",
            report: Some(REPORT),
            sheet: None,
        },
        AttachmentCase {
            extra: &["--contact-sheet", SHEET],
            kinds: "contact sheet",
            report: None,
            sheet: Some(SHEET),
        },
        AttachmentCase {
            extra: &["--audit-report", REPORT, "--contact-sheet", SHEET],
            kinds: "audit report and contact sheet",
            report: Some(REPORT),
            sheet: Some(SHEET),
        },
    ];
    for issues_only in [false, true] {
        for AttachmentCase {
            extra,
            kinds,
            report,
            sheet,
        } in cases
        {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let before = album(root);
            let mut args = vec!["--verify-existing"];
            args.extend_from_slice(extra);
            if issues_only {
                args.push("--issues-only");
            }
            let result = batch(root, &args);
            let (stdout, stderr) = text(&result);
            let context = format!("issues_only={issues_only} {extra:?}\n{stdout}{stderr}");
            assert_eq!(result.status.code(), Some(0), "{context}");
            assert_eq!(
                stdout
                    .matches("Batch complete (images): 0 written · 2 skipped · 0 failed")
                    .count(),
                1,
                "{context}"
            );
            assert_eq!(
                stdout.matches(&format!("{ZERO}{kinds}\n")).count(),
                1,
                "{context}"
            );
            assert!(!stdout.contains("No new files written"), "{context}");
            assert_eq!(
                stdout
                    .matches("Verified 2 existing output(s) byte for byte")
                    .count(),
                1,
                "{context}"
            );
            // Each published path appears exactly once, on its detail line.
            for (path, line) in [
                (report, report.map(|p| format!("  Audit report : {p}\n"))),
                (
                    sheet,
                    sheet.map(|p| format!("  Contact sheet: {p} (2 tiles)\n")),
                ),
            ] {
                if let (Some(path), Some(line)) = (path, line) {
                    assert_eq!(stdout.matches(path).count(), 1, "{context}");
                    assert_eq!(stdout.matches(&line).count(), 1, "{context}");
                    assert!(!stderr.contains(path), "{context}");
                    assert!(root.join(path).is_file(), "{context}");
                }
            }
            if report.is_none() {
                assert!(!stdout.contains("Audit report"), "{context}");
                assert!(!root.join(REPORT).exists(), "{context}");
            }
            if sheet.is_none() {
                assert!(!stdout.contains("Contact sheet"), "{context}");
                assert!(!root.join(SHEET).exists(), "{context}");
            }
            // Images keep their exact bytes.
            assert_eq!(digests(&root.join("out")), before, "{context}");
        }
    }
}

#[test]
fn verified_run_without_attachments_keeps_the_original_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let before = album(root);
    let result = batch(root, &["--verify-existing"]);
    let (stdout, stderr) = text(&result);
    assert!(result.status.success(), "{stderr}");
    assert!(
        stdout.contains("Batch complete: 0 written · 2 skipped · 0 failed"),
        "{stdout}"
    );
    assert!(stdout.contains("  No new files written\n"), "{stdout}");
    assert!(!stdout.contains("Attachments written"), "{stdout}");
    assert_eq!(digests(&root.join("out")), before);
}

#[test]
fn verified_fill_reports_bytes_and_publishes_the_missing_image() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let before = album(root);
    let missing = PathBuf::from("b").join("photo.jpg");
    fs::remove_file(root.join("out").join(&missing)).unwrap();
    let result = batch(root, &["--verify-existing", "--audit-report", "r.json"]);
    let (stdout, stderr) = text(&result);
    assert!(result.status.success(), "{stderr}");
    assert!(
        stdout.contains("Batch complete (images): 1 written · 1 skipped · 0 failed"),
        "{stdout}"
    );
    assert!(stdout.contains("  Total bytes: "), "{stdout}");
    assert!(!stdout.contains("No new images written"), "{stdout}");
    // The refilled image is byte-identical to the first publication.
    assert_eq!(digests(&root.join("out")), before);
    assert!(root.join("r.json").is_file());
}

#[test]
fn rollback_gate_and_json_keep_their_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let before = album(root);
    let stale = root.join("out").join("a").join("photo.jpg");
    let mut bytes = fs::read(&stale).unwrap();
    bytes.push(0);
    fs::write(&stale, &bytes).unwrap();
    let changed = digests(&root.join("out"));
    assert_ne!(changed, before);

    let rollback = batch(
        root,
        &[
            "--verify-existing",
            "--audit-report",
            "r.json",
            "--contact-sheet",
            "s.png",
        ],
    );
    let (stdout, stderr) = text(&rollback);
    assert_eq!(rollback.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("Batch not published: 1 direct error(s), 0 rolled back, 1 verified"),
        "{stdout}"
    );
    assert!(stdout.contains("  No new files written\n"), "{stdout}");
    assert!(!stdout.contains("Attachments written"), "{stdout}");
    assert!(!root.join("r.json").exists() && !root.join("s.png").exists());
    assert_eq!(digests(&root.join("out")), changed);

    fs::write(&stale, &bytes[..bytes.len() - 1]).unwrap();
    assert_eq!(digests(&root.join("out")), before);
    let gate = batch(
        root,
        &[
            "--verify-existing",
            "--audit-report",
            "g.json",
            "--min-width",
            "1000",
            "--fail-on",
            "fail",
            "--gate-before-publish",
        ],
    );
    let (stdout, stderr) = text(&gate);
    assert_eq!(gate.status.code(), Some(1), "{stdout}{stderr}");
    assert!(!stdout.contains("Attachments written"), "{stdout}");
    assert!(!root.join("g.json").exists());

    // After-publication gate: the report is still written and the run exits 1.
    // The summary names the kind and the path stays on its own line.
    let after = batch(
        root,
        &[
            "--verify-existing",
            "--audit-report",
            "a.json",
            "--min-width",
            "1000",
            "--fail-on",
            "fail",
        ],
    );
    let (stdout, stderr) = text(&after);
    assert_eq!(after.status.code(), Some(1), "{stdout}{stderr}");
    assert!(root.join("a.json").is_file());
    assert_eq!(
        stdout.matches("  Audit report : a.json\n").count(),
        1,
        "{stdout}"
    );
    assert_eq!(
        stdout.matches(&format!("{ZERO}audit report\n")).count(),
        1,
        "{stdout}"
    );
    assert_eq!(stdout.matches("a.json").count(), 1, "{stdout}");
    assert_eq!(digests(&root.join("out")), before);

    let json = batch(
        root,
        &["--verify-existing", "--audit-report", "j.json", "--json"],
    );
    let (stdout, stderr) = text(&json);
    assert!(json.status.success(), "{stderr}");
    let data: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(data["succeeded"], 0);
    assert_eq!(data["skipped"], 2);
    assert_eq!(data["verified_existing"], 2);
    assert!(!stdout.contains("Attachments written"));
    assert!(root.join("j.json").is_file());
    assert_eq!(digests(&root.join("out")), before);
}

#[test]
fn verified_sheet_discards_completed_bands_on_late_failure_then_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for i in 0..9 {
        color_png(&root.join(format!("src/{i}.png")), i);
    }
    assert!(
        batch(root, &["--contact-sheet", "first.png"])
            .status
            .success()
    );
    let original = digests(&root.join("out"));
    let last = root.join("out/8.jpg");
    let saved = fs::read(&last).unwrap();
    fs::write(&last, b"damaged").unwrap();
    let damaged = digests(&root.join("out"));
    let args = [
        "--verify-existing",
        "--contact-sheet",
        "retry.png",
        "--audit-report",
        "retry.json",
    ];
    let failed = batch(root, &args);
    assert_eq!(failed.status.code(), Some(1), "{:?}", text(&failed));
    assert!(!root.join("retry.png").exists() && !root.join("retry.json").exists());
    assert_eq!(digests(&root.join("out")), damaged);
    fs::write(last, saved).unwrap();
    let mut gated = args.to_vec();
    gated.extend([
        "--min-width",
        "1000",
        "--fail-on",
        "fail",
        "--gate-before-publish",
    ]);
    let withheld = batch(root, &gated);
    assert_eq!(withheld.status.code(), Some(1), "{:?}", text(&withheld));
    assert!(!root.join("retry.png").exists() && !root.join("retry.json").exists());
    assert_eq!(digests(&root.join("out")), original);
    let recovered = batch(root, &args);
    assert!(recovered.status.success(), "{:?}", text(&recovered));
    assert_eq!(digests(&root.join("out")), original);
    assert_eq!(
        fs::read(root.join("first.png")).unwrap(),
        fs::read(root.join("retry.png")).unwrap()
    );
}
