use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use pixelpatch::audit::AuditSummary;
use pixelpatch::fixture::generate_sample_png_bytes;
use serde_json::{Value, json};
use tempfile::TempDir;
use walkdir::WalkDir;

fn album(names: &[&str]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let bytes = generate_sample_png_bytes(96, 64).unwrap();
    for name in names {
        let path = dir.path().join("src").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, &bytes).unwrap();
    }
    dir
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    WalkDir::new(root)
        .into_iter()
        .map(|entry| {
            let path = entry.unwrap().into_path();
            let bytes = path.is_file().then(|| fs::read(&path).unwrap());
            (path.strip_prefix(root).unwrap().to_owned(), bytes)
        })
        .collect()
}

fn batch(root: &Path, extra: &str, code: i32) -> Output {
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "batch",
            "-i",
            "src",
            "-o",
            "out",
            "--recursive",
            "--grayscale",
        ])
        .args(extra.split_whitespace())
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{extra}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

fn published(root: &Path, report: &str, extra: &str, code: i32) -> Value {
    let result = batch(
        root,
        &format!("--audit-report {report} --include-delivery --json {extra}"),
        code,
    );
    let summary: Value = serde_json::from_slice(&result.stdout).unwrap();
    let audit: Value = serde_json::from_slice(&fs::read(root.join(report)).unwrap()).unwrap();
    assert_eq!(summary["audit"], audit);
    assert_eq!(
        summary["items"].as_array().unwrap().len(),
        audit["items"].as_array().unwrap().len()
    );
    let counts = &audit["delivery_counts"];
    let rows = audit["items"].as_array().unwrap();
    assert_eq!(counts.as_object().unwrap().len(), 4);
    let mut total = 0;
    for state in ["written", "kept_unverified", "verified", "not_written"] {
        let count = rows.iter().filter(|row| row["delivery"] == state).count();
        assert_eq!(counts[state], count, "{report}: {state}");
        total += count;
    }
    assert_eq!(audit["total_items"], total);
    summary
}

#[test]
fn delivery_requires_a_batch_report_and_explains_missing_fields() {
    let dir = album(&["a.png"]);
    let root = dir.path();
    let before = snapshot(root);
    let bad = batch(root, "--include-delivery --json", 2);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("--audit-report"));
    assert_eq!(snapshot(root), before);
    let help = batch(root, "--help", 0);
    let text = String::from_utf8(help.stdout).unwrap();
    for term in [
        "--include-delivery",
        "written",
        "kept_unverified",
        "verified",
        "not_written",
        "delivery_counts",
        "unreadable",
        "status",
        "quality only",
        "unknown",
    ] {
        assert!(text.contains(term), "{text}");
    }
    let audit = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .args(["audit", "--help"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&audit.stdout).contains("--include-delivery"));
}

#[test]
fn delivery_separates_identical_audits_without_changing_legacy_bytes() {
    let dir = album(&["photo.png"]);
    let root = dir.path();
    let plain = batch(root, "--audit-report plain.json --json", 0);
    let legacy = fs::read(root.join("plain.json")).unwrap();
    let summary: Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert_eq!(
        summary["audit"],
        serde_json::from_slice::<Value>(&legacy).unwrap()
    );
    assert!(summary["audit"]["items"][0].get("delivery").is_none());
    assert!(summary["audit"].get("delivery_counts").is_none());
    let image = fs::read(root.join("out/photo.png")).unwrap();
    fs::remove_file(root.join("out/photo.png")).unwrap();

    for (report, flags, expected) in [
        ("new.json", "", "written"),
        ("skip.json", "", "kept_unverified"),
        ("check.json", "--verify-existing", "verified"),
        ("overwrite.json", "--overwrite", "written"),
    ] {
        let summary = published(root, report, flags, 0);
        // Existing Rust readers still see the original audit shape.
        let decoded: AuditSummary = serde_json::from_value(summary["audit"].clone()).unwrap();
        assert_eq!(serde_json::to_vec_pretty(&decoded).unwrap(), legacy);
        let mut audit = summary["audit"].clone();
        assert_eq!(
            audit["items"][0]
                .as_object_mut()
                .unwrap()
                .remove("delivery")
                .unwrap(),
            expected
        );
        audit
            .as_object_mut()
            .unwrap()
            .remove("delivery_counts")
            .unwrap();
        assert_eq!(audit, serde_json::from_slice::<Value>(&legacy).unwrap());
        assert_eq!(fs::read(root.join("out/photo.png")).unwrap(), image);
        assert_eq!(summary["items"][0]["ok"], expected == "written");
    }
    batch(root, "--audit-report plain-again.json --verify-existing", 0);
    assert_eq!(fs::read(root.join("plain-again.json")).unwrap(), legacy);
    batch(root, "--audit-report terminal.json --include-delivery", 0);
    let report: Value =
        serde_json::from_slice(&fs::read(root.join("terminal.json")).unwrap()).unwrap();
    assert_eq!(report["items"][0]["delivery"], "kept_unverified");
    assert_eq!(report["delivery_counts"]["kept_unverified"], 1);
}

#[test]
fn delivery_counts_distinguish_three_runs_with_the_same_quality() {
    let dir = album(&["a.png", "b.png"]);
    let root = dir.path();
    let mut quality = None;
    for (report, flags, expected) in [
        ("new.json", "", [2, 0, 0]),
        ("kept.json", "", [0, 2, 0]),
        ("verified.json", "--verify-existing", [0, 0, 2]),
    ] {
        let result = published(root, report, flags, 0);
        let mut audit = result["audit"].clone();
        let [written, kept, verified] = expected;
        assert_eq!(
            audit
                .as_object_mut()
                .unwrap()
                .remove("delivery_counts")
                .unwrap(),
            json!({"written": written, "kept_unverified": kept, "verified": verified, "not_written": 0})
        );
        audit.as_object_mut().unwrap().remove("items");
        assert_eq!(quality.get_or_insert_with(|| audit.clone()), &audit);
    }
}

#[test]
fn delivery_tracks_scan_order_despite_same_names_and_independent_quality() {
    let dir = album(&["a/cover.png", "b/cover.png", "c/cover.png", "d/cover.png"]);
    let root = dir.path();
    batch(root, "", 0);
    fs::write(root.join("out/b/cover.png"), b"damaged").unwrap();
    fs::remove_file(root.join("out/c/cover.png")).unwrap();
    fs::remove_file(root.join("out/d/cover.png")).unwrap();
    fs::write(root.join("src/d/cover.png"), b"bad source").unwrap();
    let before = snapshot(root);
    let summary = published(root, "mixed.json", "--min-width 500", 1);
    let items = summary["audit"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    for (item, (id, outcome)) in items.iter().zip([
        ("a/cover.png", "kept_unverified"),
        ("b/cover.png", "kept_unverified"),
        ("c/cover.png", "written"),
        ("d/cover.png", "not_written"),
    ]) {
        assert_eq!(item["id"].as_str().unwrap().replace('\\', "/"), id);
        assert_eq!(item["delivery"], outcome);
        assert_eq!(item["status"], "fail");
    }
    for index in [1, 3] {
        assert_eq!(items[index]["findings"][0]["code"], "processing_failed");
    }
    assert_eq!(
        summary["audit"]["delivery_counts"],
        json!({"written": 1, "kept_unverified": 2, "verified": 0, "not_written": 1})
    );
    assert_eq!(summary["failed"], 1);
    assert_eq!(summary["skipped"], 2);
    assert_eq!(summary["succeeded"], 1);
    let after = snapshot(root);
    for (path, bytes) in before {
        assert_eq!(after[&path], bytes, "{}", path.display());
    }
    assert!(root.join("out/c/cover.png").is_file());
    assert!(!root.join("out/d/cover.png").exists());
    assert!(
        after
            .keys()
            .all(|path| !path.to_string_lossy().contains(".pixelpatch-"))
    );
}

#[test]
fn delivery_respects_gate_timing_conflicts_and_verification_abort() {
    let dir = album(&["a.png", "b.png"]);
    let root = dir.path();
    let base = "--include-delivery --audit-report report.json --contact-sheet sheet.png --json";
    let gate = "--min-width 500 --fail-on fail";
    let before = snapshot(root);
    let blocked = batch(root, &format!("{base} {gate} --gate-before-publish"), 1);
    let data: Value = serde_json::from_slice(&blocked.stdout).unwrap();
    assert_eq!(data["published"], false);
    assert_eq!(data["not_published"], 2);
    assert_eq!(data["succeeded"], 0);
    assert!(data["audit"].get("delivery_counts").is_none());
    assert!(
        data["audit"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item.get("delivery").is_none())
    );
    assert_eq!(snapshot(root), before);

    let after_gate = published(
        root,
        "report.json",
        &format!("{gate} --contact-sheet sheet.png"),
        1,
    );
    assert!(
        after_gate["audit"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["delivery"] == "written")
    );
    // With all destinations kept, a pre-publication refusal still withholds
    // the report and sheet, even though its staged image count is zero.
    let before = snapshot(root);
    let kept = batch(
        root,
        &format!(
            "{gate} --gate-before-publish --include-delivery --audit-report held.json --contact-sheet held.png --json"
        ),
        1,
    );
    let data: Value = serde_json::from_slice(&kept.stdout).unwrap();
    assert_eq!(data["not_published"], 0);
    assert_eq!(data["skipped"], 2);
    assert!(data["audit"].get("delivery_counts").is_none());
    assert!(
        data["audit"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("delivery").is_none())
    );
    assert_eq!(snapshot(root), before);
    fs::remove_file(root.join("out/a.png")).unwrap();
    let before = snapshot(root);
    let conflict = batch(root, base, 1);
    assert!(conflict.stdout.is_empty());
    let err = String::from_utf8_lossy(&conflict.stderr);
    assert!(err.contains("--audit-report") && err.contains("--contact-sheet"));
    assert_eq!(snapshot(root), before);

    let strict = "--verify-existing --include-delivery --audit-report verify.json --contact-sheet verify.png --json";
    let resumed = published(root, "verify.json", "--verify-existing", 0);
    assert_eq!(resumed["audit"]["items"][0]["delivery"], "written");
    assert_eq!(resumed["audit"]["items"][1]["delivery"], "verified");
    fs::remove_file(root.join("verify.json")).unwrap();
    fs::copy(root.join("src/a.png"), root.join("src/c.png")).unwrap();
    fs::copy(root.join("out/a.png"), root.join("out/c.png")).unwrap();
    fs::remove_file(root.join("out/a.png")).unwrap();
    fs::write(root.join("out/b.png"), b"wrong").unwrap();
    let before = snapshot(root);
    let aborted = batch(root, strict, 1);
    let data: Value = serde_json::from_slice(&aborted.stdout).unwrap();
    assert_eq!(data["verification_abort"]["rolled_back"], 1);
    assert_eq!(data["items"][0]["verification_status"], "rolled_back");
    assert_eq!(data["items"][1]["verification_status"], "error");
    assert_eq!(data["items"][2]["verification_status"], "verified");
    assert_eq!(data["succeeded"], 0);
    assert!(data["audit"].get("delivery_counts").is_none());
    assert!(
        data["audit"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item.get("delivery").is_none())
    );
    assert_eq!(snapshot(root), before);
}

#[test]
fn withholding_overwrite_preserves_prior_artifacts_and_the_legacy_diagnostic() {
    let dir = album(&["a.png"]);
    let root = dir.path();
    batch(root, "--audit-report old.json --contact-sheet old.png", 0);
    let before = snapshot(root);
    let flags = "--overwrite --min-width 500 --fail-on fail --gate-before-publish --audit-report old.json --contact-sheet old.png --json";
    let plain = batch(root, flags, 1);
    let opted = batch(root, &format!("{flags} --include-delivery"), 1);
    let parse = |output: Output| {
        let mut data: Value = serde_json::from_slice(&output.stdout).unwrap();
        data.as_object_mut().unwrap().remove("total_duration_ms");
        data
    };
    assert_eq!(parse(plain), parse(opted));
    assert_eq!(snapshot(root), before);
}
