use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use pixelpatch::audit::AuditSummary;
use pixelpatch::fixture::generate_sample_png_bytes;
use ring::digest::{SHA256, digest};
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

// Independent of the CLI's sha2 implementation. Check the complete file on
// disk, including any bytes beyond the part needed to decode the image.
fn fingerprint(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
    for (row, processing) in audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .zip(summary["items"].as_array().unwrap())
    {
        let actual = root.join(processing["output"].as_str().unwrap());
        if row["delivery"] == "not_written" {
            assert_eq!(row.get("output_relative_path"), Some(&Value::Null));
        } else {
            let reported = row["output_relative_path"].as_str().unwrap();
            assert_eq!(root.join("out").join(reported), actual);
        }
        if row["delivery"] == "not_written" || row["bytes"] == 0 {
            assert_eq!(row.get("sha256"), Some(&Value::Null), "{row}");
        } else {
            assert_eq!(
                row["sha256"],
                fingerprint(&fs::read(actual).unwrap()),
                "{row}"
            );
        }
    }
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
        "sha256",
        "output_relative_path",
        "input identifier",
        "output directory",
        "file kept at the time",
        "current recipe",
        "losslessly",
        "trusted report",
        "origin",
        "recipe",
    ] {
        assert!(text.contains(term), "{text}");
    }
    let help = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for explanation in [
        "id is the input identifier. Resolve output_relative_path under the output directory using / between components.",
        "It is null for not_written or when the path cannot be represented losslessly.",
        "For kept_unverified, sha256 describes the file kept at the time. A match does not prove origin or agreement with the current recipe",
    ] {
        assert!(help.contains(explanation), "{help}");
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
    assert!(summary["audit"]["items"][0].get("sha256").is_none());
    assert!(
        summary["audit"]["items"][0]
            .get("output_relative_path")
            .is_none()
    );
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
                .remove("output_relative_path")
                .unwrap(),
            "photo.png"
        );
        assert_eq!(
            audit["items"][0]
                .as_object_mut()
                .unwrap()
                .remove("sha256")
                .unwrap(),
            fingerprint(&image)
        );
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
    assert_eq!(report["items"][0]["sha256"], fingerprint(&image));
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
    assert!(items[0]["sha256"].is_string() && items[2]["sha256"].is_string());
    for index in [1, 3] {
        assert_eq!(items[index].get("sha256"), Some(&Value::Null));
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
            .all(|item| item.get("delivery").is_none()
                && item.get("sha256").is_none()
                && item.get("output_relative_path").is_none())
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
            .all(|row| row.get("delivery").is_none()
                && row.get("sha256").is_none()
                && row.get("output_relative_path").is_none())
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
            .all(|item| item.get("delivery").is_none()
                && item.get("sha256").is_none()
                && item.get("output_relative_path").is_none())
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

#[test]
fn same_name_and_length_identify_the_actual_kept_bytes_including_the_tail() {
    let dir = album(&["photo.png"]);
    let root = dir.path();
    batch(root, "", 0);
    let path = root.join("out/photo.png");
    let mut bytes = fs::read(&path).unwrap();
    // A PNG decoder ignores data after IEND. The two files have the same
    // quality, decoded pixels, size, and first 64 bytes.
    bytes.extend_from_slice(&[1; 4096]);
    fs::write(&path, &bytes).unwrap();
    let first = published(root, "first.json", "", 0);
    let first_hash = fingerprint(&bytes);
    *bytes.last_mut().unwrap() = 2;
    fs::write(&path, &bytes).unwrap();
    let next = published(root, "next.json", "", 0);
    let mut a = first["audit"].clone();
    let mut b = next["audit"].clone();
    for (audit, expected) in [(&mut a, first_hash), (&mut b, fingerprint(&bytes))] {
        assert_eq!(audit["items"][0]["delivery"], "kept_unverified");
        assert_eq!(
            audit["items"][0]
                .as_object_mut()
                .unwrap()
                .remove("sha256")
                .unwrap(),
            expected
        );
    }
    assert_eq!(a, b);
    assert_ne!(
        first["audit"]["items"][0]["sha256"],
        next["audit"]["items"][0]["sha256"]
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);

    // Now swap the pixels as well. Mirroring preserves quality statistics and
    // padding both files to the same size keeps the old reports indistinguishable.
    let mut pixels = image::load_from_memory(&bytes).unwrap().to_rgba8();
    image::imageops::flip_horizontal_in_place(&mut pixels);
    let mut mirrored = std::io::Cursor::new(Vec::new());
    pixels
        .write_to(&mut mirrored, image::ImageFormat::Png)
        .unwrap();
    let mut mirrored = mirrored.into_inner();
    assert!(mirrored.len() <= bytes.len());
    mirrored.resize(bytes.len(), 0);
    assert_ne!(image::load_from_memory(&bytes).unwrap().to_rgba8(), pixels);
    fs::write(&path, &mirrored).unwrap();
    let swapped = published(root, "swapped.json", "", 0);
    let mut swapped_audit = swapped["audit"].clone();
    assert_eq!(
        swapped_audit["items"][0]
            .as_object_mut()
            .unwrap()
            .remove("sha256")
            .unwrap(),
        fingerprint(&mirrored)
    );
    assert_eq!(swapped_audit, a);
    assert_ne!(
        swapped["audit"]["items"][0]["sha256"],
        next["audit"]["items"][0]["sha256"]
    );
}

#[test]
fn delivery_hashes_encoded_jpeg_and_the_unrelated_existing_output() {
    let dir = album(&["source.png"]);
    let root = dir.path();
    let flags = "--format jpeg --quality 76";
    let written = published(root, "render.json", flags, 0);
    let output = Path::new(written["items"][0]["output"].as_str().unwrap());
    let encoded = fs::read(root.join(output)).unwrap();
    assert!(encoded.starts_with(&[0xff, 0xd8]));
    assert_ne!(
        fingerprint(&encoded),
        fingerprint(&fs::read(root.join("src/source.png")).unwrap())
    );
    let verified = published(
        root,
        "matching.json",
        &format!("{flags} --verify-existing"),
        0,
    );
    assert_eq!(verified["audit"]["items"][0]["delivery"], "verified");
    assert_eq!(
        verified["audit"]["items"][0]["sha256"],
        fingerprint(&encoded)
    );

    let other = generate_sample_png_bytes(108, 78).unwrap();
    fs::write(root.join(output), &other).unwrap();
    let kept = published(root, "kept.json", flags, 0);
    assert_eq!(kept["audit"]["items"][0]["delivery"], "kept_unverified");
    assert_eq!(kept["audit"]["items"][0]["sha256"], fingerprint(&other));
    assert_eq!(fs::read(root.join(output)).unwrap(), other);
    let before = snapshot(root);
    let mismatch = batch(
        root,
        &format!("{flags} --verify-existing --include-delivery --audit-report reject.json --json"),
        1,
    );
    let diagnostic: Value = serde_json::from_slice(&mismatch.stdout).unwrap();
    assert!(diagnostic["audit"]["items"][0].get("sha256").is_none());
    assert!(
        diagnostic["audit"]["items"][0]
            .get("output_relative_path")
            .is_none()
    );
    assert_eq!(snapshot(root), before);
}

#[test]
fn kept_digest_depends_on_output_decode_even_when_the_source_is_broken() {
    let dir = album(&["a.png", "b.png"]);
    let root = dir.path();
    batch(root, "", 0);
    let good = fs::read(root.join("out/a.png")).unwrap();
    // The decoder sees the complete file for a recognized but truncated PNG.
    fs::write(root.join("out/b.png"), &good[..64]).unwrap();
    fs::write(root.join("src/a.png"), b"damaged source").unwrap();
    let before = snapshot(root);
    let data = published(root, "existing.json", "--fail-on fail", 1);
    let items = data["audit"]["items"].as_array().unwrap();
    assert!(items.iter().all(|row| row["delivery"] == "kept_unverified"));
    assert!(
        items[0]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| finding["code"] == "source_comparison_failed")
    );
    assert_eq!(items[0]["sha256"], fingerprint(&good));
    assert_eq!(items[1].get("sha256"), Some(&Value::Null));
    let mut after = snapshot(root);
    after.remove(Path::new("existing.json"));
    assert_eq!(before, after);
}

#[test]
fn delivery_paths_locate_converted_outputs_beside_stale_pngs() {
    for (format, ext, absolute) in [("jpeg", "jpg", true), ("webp", "webp", false)] {
        let dir = album(&["a/photo.png", "b/photo.png", "多 层/子 #1/photo.png"]);
        let root = dir.path();
        let dest = root.join("private output");
        fs::write(
            root.join("src/b/photo.png"),
            generate_sample_png_bytes(104, 72).unwrap(),
        )
        .unwrap();
        let output_root = if absolute {
            dest.as_path()
        } else {
            Path::new("./private output")
        };
        for folder in ["a", "b", "多 层/子 #1"] {
            let png = Path::new(folder).join("photo.png");
            fs::create_dir_all(dest.join(folder)).unwrap();
            fs::copy(root.join("src").join(&png), dest.join(&png)).unwrap();
        }
        for (report, mode, expected) in [
            ("new.json", None, "written"),
            ("kept.json", None, "kept_unverified"),
            ("verified.json", Some("--verify-existing"), "verified"),
        ] {
            let mut run = Command::new(env!("CARGO_BIN_EXE_pixelpatch"));
            run.current_dir(root)
                .args(["batch", "-i", "src", "-o"])
                .arg(output_root)
                .args([
                    "--recursive",
                    "--grayscale",
                    "--format",
                    format,
                    "--include-delivery",
                    "--json",
                    "--audit-report",
                    report,
                ]);
            if let Some(flag) = mode {
                run.arg(flag);
            }
            let output = run.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let audit: Value =
                serde_json::from_slice(&fs::read(root.join(report)).unwrap()).unwrap();
            let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(summary["audit"], audit);
            let rows = audit["items"].as_array().unwrap();
            assert_eq!(rows.len(), 3);
            for (row, folder) in rows.iter().zip(["a", "b", "多 层/子 #1"]) {
                assert_eq!(
                    row["id"].as_str().unwrap().replace('\\', "/"),
                    format!("{folder}/photo.png")
                );
                assert_eq!(row["filename"], format!("photo.{ext}"));
                assert_eq!(row["delivery"], expected);
                let relative = row["output_relative_path"].as_str().unwrap();
                assert_eq!(relative, format!("{folder}/photo.{ext}"));
                let actual = fs::read(dest.join(relative)).unwrap();
                let stale = fs::read(dest.join(folder).join("photo.png")).unwrap();
                assert_eq!(row["sha256"], fingerprint(&actual));
                assert_ne!(row["sha256"], fingerprint(&stale));
                assert_eq!(
                    stale,
                    fs::read(root.join("src").join(folder).join("photo.png")).unwrap()
                );
            }
            assert_ne!(rows[0]["sha256"], rows[1]["sha256"]);
            assert!(!audit.to_string().contains("private output"));
        }
    }
}

#[cfg(unix)]
#[test]
fn delivery_paths_preserve_literal_backslashes() {
    let dir = album(&[r"a\b/照 片.png", "a/b/照 片.png"]);
    let root = dir.path();
    let result = batch(
        root,
        "--include-delivery --audit-report paths.json --json",
        0,
    );
    let summary: Value = serde_json::from_slice(&result.stdout).unwrap();
    let audit: Value = serde_json::from_slice(&fs::read(root.join("paths.json")).unwrap()).unwrap();
    assert_eq!(summary["audit"], audit);
    let rows = audit["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["output_relative_path"], "a/b/照 片.png");
    assert_eq!(rows[1]["output_relative_path"], r"a\b/照 片.png");
}

#[cfg(target_os = "linux")]
#[test]
fn delivery_does_not_guess_non_utf8_output_paths() {
    use std::os::unix::ffi::OsStrExt;
    let dir = album(&["a/b/照 片.png"]);
    let root = dir.path();
    let invalid = std::ffi::OsStr::from_bytes(b"bad-\xff.png");
    fs::copy(
        root.join("src/a/b/照 片.png"),
        root.join("src").join(invalid),
    )
    .unwrap();
    let result = batch(
        root,
        "--include-delivery --audit-report paths.json --json",
        0,
    );
    let summary: Value = serde_json::from_slice(&result.stdout).unwrap();
    let audit: Value = serde_json::from_slice(&fs::read(root.join("paths.json")).unwrap()).unwrap();
    assert_eq!(summary["audit"], audit);
    let rows = audit["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].get("output_relative_path"), Some(&Value::Null));
    assert_eq!(
        rows[1]["sha256"],
        fingerprint(&fs::read(root.join("out").join(invalid)).unwrap())
    );
}
