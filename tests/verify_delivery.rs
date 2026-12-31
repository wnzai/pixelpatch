use std::collections::BTreeMap;
use std::fs;
use std::io::pipe;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use pixelpatch::fixture::generate_sample_png_bytes;
use serde_json::{Value, json};
use tempfile::TempDir;
use walkdir::WalkDir;

fn cli(root: &Path, args: &[&str], expected: i32) -> Output {
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(expected),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

fn verify(root: &Path, code: i32) -> Value {
    let result = cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "received",
            "--report",
            "audit.json",
            "--json",
        ],
        code,
    );
    assert!(result.stderr.is_empty());
    let result: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(result["all_matched"], code == 0);
    if code == 2 {
        assert!(result["error"].is_string());
        assert!(result.get("items").is_none());
    }
    result
}

fn store(root: &Path, data: &Value) {
    fs::write(root.join("audit.json"), serde_json::to_vec(data).unwrap()).unwrap();
}

fn inventory(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    WalkDir::new(root)
        .into_iter()
        .map(|entry| {
            let path = entry.unwrap().into_path();
            let bytes = path.is_file().then(|| fs::read(&path).unwrap());
            (path.strip_prefix(root).unwrap().to_owned(), bytes)
        })
        .collect()
}

fn album() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (folder, width) in [("a", 112), ("b", 96)] {
        fs::create_dir_all(root.join("source").join(folder)).unwrap();
        let bytes = generate_sample_png_bytes(width, 64).unwrap();
        fs::write(root.join("source").join(folder).join("photo.png"), &bytes).unwrap();
        fs::create_dir_all(root.join("received").join(folder)).unwrap();
        fs::write(root.join("received").join(folder).join("photo.png"), &bytes).unwrap();
    }
    cli(
        root,
        &[
            "batch",
            "-i",
            "source",
            "-o",
            "received",
            "--recursive",
            "--grayscale",
            "--format",
            "jpeg",
            "--include-delivery",
            "--audit-report",
            "audit.json",
            "--min-width",
            "500",
        ],
        0,
    );
    fs::remove_dir_all(root.join("source")).unwrap();
    dir
}

fn report(root: &Path) -> Value {
    serde_json::from_slice(&fs::read(root.join("audit.json")).unwrap()).unwrap()
}

#[test]
fn original_batch_report_resolves_same_names_and_preserves_quality_on_a_byte_match() {
    let dir = album();
    let root = dir.path();
    let manifest = report(root);
    assert_eq!(manifest["overall_status"], "fail");
    let before = inventory(root);
    let result = verify(root, 0);
    assert_eq!(result["overall_status"], "fail");
    assert_eq!(result["delivery_counts"], manifest["delivery_counts"]);
    assert_eq!(result["counts"]["matched"], 2);
    for (i, folder) in ["a", "b"].iter().enumerate() {
        let row = &result["items"][i];
        assert_eq!(row["output_relative_path"], format!("{folder}/photo.jpg"));
        assert_eq!(row["delivery"], "written");
        assert_eq!(row["quality_status"], "fail");
        assert_eq!(row["status"], "match");
        assert_eq!(row["actual_sha256"], manifest["items"][i]["sha256"]);
        assert_eq!(row["expected_sha256"], row["actual_sha256"]);
    }
    assert_eq!(inventory(root), before);
    let a = root.join("received/a/photo.jpg");
    let b = root.join("received/b/photo.jpg");
    let first = fs::read(&a).unwrap();
    let second = fs::read(&b).unwrap();
    fs::write(&a, &second).unwrap();
    fs::write(&b, &first).unwrap();
    let swapped = verify(root, 1);
    assert_eq!(swapped["counts"]["mismatched"], 2);
    assert_eq!(
        swapped["items"][0]["actual_sha256"],
        manifest["items"][1]["sha256"]
    );
    fs::remove_file(&b).unwrap();
    let mixed = verify(root, 1);
    assert_eq!(mixed["items"][0]["status"], "mismatch");
    assert_eq!(mixed["items"][1]["status"], "missing");
    assert!(mixed["items"][1]["actual_sha256"].is_null());
    fs::write(&a, first).unwrap();
    fs::write(&b, second).unwrap();
    verify(root, 0);
    assert_eq!(inventory(root), before);
    let text = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "audit.json",
            "--root",
            "received",
        ],
        0,
    );
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("trusted report")
            && text.contains("does not prove quality, recipe or origin")
    );
    assert!(
        text.contains("a/photo.jpg")
            && text.contains("quality fail")
            && text.contains("delivery written")
    );
}

#[test]
fn damaged_old_output_and_unwritten_image_have_distinct_nonmatching_states() {
    let dir = album();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("mixed")).unwrap();
    for name in ["bad.png", "broken.png", "new.png", "stale.png"] {
        fs::write(
            root.join("src").join(name),
            generate_sample_png_bytes(96, 64).unwrap(),
        )
        .unwrap();
    }
    fs::write(root.join("mixed/bad.png"), b"bad old").unwrap();
    fs::write(root.join("src/broken.png"), b"bad source").unwrap();
    fs::copy(root.join("src/stale.png"), root.join("mixed/stale.png")).unwrap();
    cli(
        root,
        &[
            "batch",
            "-i",
            "src",
            "-o",
            "mixed",
            "--grayscale",
            "--include-delivery",
            "--audit-report",
            "mixed.json",
        ],
        1,
    );
    let result = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "mixed.json",
            "--root",
            "mixed",
            "--json",
        ],
        1,
    );
    let checked: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(checked["counts"]["matched"], 2);
    assert_eq!(checked["counts"]["no_basis"], 1);
    assert_eq!(checked["counts"]["not_written"], 1);
    for (row, (delivery, status)) in checked["items"].as_array().unwrap().iter().zip([
        ("kept_unverified", "no_basis"),
        ("not_written", "not_written"),
        ("written", "match"),
        ("kept_unverified", "match"),
    ]) {
        assert_eq!(row["delivery"], delivery);
        assert_eq!(row["status"], status);
    }
    let before = inventory(root);
    let short = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "mixed.json",
            "--root",
            "mixed",
            "--issues-only",
        ],
        1,
    );
    let text = String::from_utf8(short.stdout).unwrap();
    assert!(
        text.contains("Ask the sender for usable verification evidence:")
            && text.contains("[no_basis] \"bad.png\"")
            && text.contains("delivery kept_unverified"),
        "{text}"
    );
    assert!(
        text.contains("Ask the sender to produce the unwritten images:")
            && text.contains("[not_written] \"<no output path>\" (input \"broken.png\""),
        "{text}"
    );
    assert!(!text.contains("[match]") && !text.contains("new.png") && !text.contains("stale.png"));
    assert!(
        text.contains("2 kept_unverified") && text.contains("2 failed"),
        "{text}"
    );
    assert_eq!(inventory(root), before);
}

#[test]
fn malformed_legacy_or_ambiguous_reports_never_pass() {
    let dir = album();
    let root = dir.path();
    let original = report(root);
    let mut cases = Vec::new();
    for (field, value) in [
        ("total_items", json!(0)),
        ("total_items", json!(1)),
        ("total_bytes", json!(0)),
        ("passed", json!(2)),
        ("overall_status", json!("pass")),
        ("items", json!([])),
        ("delivery_counts", json!({"written":2})),
    ] {
        let mut data = original.clone();
        data[field] = value;
        cases.push(data);
    }
    for (field, value) in [
        ("sha256", json!("zz".repeat(32))),
        ("sha256", json!("ab".repeat(31))),
        ("id", original["items"][0]["id"].clone()),
        ("delivery", json!("bogus")),
        ("filename", json!("other.jpg")),
        ("output_relative_path", json!("a/photo.jpg")),
    ] {
        let mut data = original.clone();
        data["items"][1][field] = value;
        cases.push(data);
    }
    for field in [
        "delivery",
        "sha256",
        "output_relative_path",
        "status",
        "bytes",
    ] {
        let mut data = original.clone();
        data["items"][1].as_object_mut().unwrap().remove(field);
        cases.push(data);
    }
    let mut counts = original.clone();
    counts["delivery_counts"]["written"] = json!(1);
    counts["delivery_counts"]["verified"] = json!(1);
    cases.push(counts);
    let mut legacy = original.clone();
    legacy.as_object_mut().unwrap().remove("delivery_counts");
    cases.push(legacy);
    let mut extra_count = original.clone();
    extra_count["delivery_counts"]["unknown"] = json!(1);
    cases.push(extra_count);
    let mut inconsistent = original.clone();
    inconsistent["items"][0]["delivery"] = json!("not_written");
    inconsistent["delivery_counts"]["written"] = json!(1);
    inconsistent["delivery_counts"]["not_written"] = json!(1);
    cases.push(inconsistent);
    let mut empty = original.clone();
    empty["items"] = json!([]);
    empty["total_items"] = json!(0);
    empty["total_bytes"] = json!(0);
    empty["failed"] = json!(0);
    empty["overall_status"] = json!("pass");
    empty["delivery_counts"]["written"] = json!(0);
    cases.push(empty);
    for data in cases {
        store(root, &data);
        verify(root, 2);
    }
    let plain = serde_json::to_string(&original).unwrap();
    for raw in [
        "".to_string(),
        "{".to_string(),
        format!("{plain} junk"),
        plain.replacen("{", "{\"total_items\":2,", 1),
        plain.replacen("\"sha256\":", "\"sha256\":null,\"sha256\":", 1),
    ] {
        fs::write(root.join("audit.json"), raw).unwrap();
        verify(root, 2);
    }
    let mut absent = original.clone();
    absent["items"][0]["output_relative_path"] = Value::Null;
    store(root, &absent);
    assert_eq!(verify(root, 1)["items"][0]["status"], "no_basis");
    // Without an output path, neither a familiar basename nor an input id
    // licenses an on-disk file. Extra files stay separate from missing evidence.
    let strict = strict_json(root, 1);
    assert_eq!(strict["counts"]["no_basis"], 1);
    assert!(
        strict["directory_check"]["issues"]
            .as_array()
            .unwrap()
            .contains(&json!({"relative_path":"a/photo.jpg","status":"extra_file"}))
    );
    let mut unhashed = original;
    unhashed["items"][0]["sha256"] = Value::Null;
    store(root, &unhashed);
    let strict = strict_json(root, 1);
    assert_eq!(strict["counts"]["no_basis"], 1);
    assert_eq!(strict["directory_check"]["extra_files"], 2);
}

#[test]
fn never_resolve_an_unsafe_path_or_fall_back_to_filename_or_input_id() {
    let dir = album();
    let root = dir.path();
    let original = report(root);
    let before = inventory(&root.join("received"));
    for path in [
        "",
        ".",
        "a/../a/photo.jpg",
        "./a/photo.jpg",
        "/a/photo.jpg",
        "a//photo.jpg",
        "../photo.jpg",
        "a/./photo.jpg",
        "a/photo.jpg/",
        "a/\0/photo.jpg",
        "C:/a/photo.jpg",
        r"C:\a\photo.jpg",
        r"\\host\share\photo.jpg",
    ] {
        let mut data = original.clone();
        data["items"][0]["output_relative_path"] = json!(path);
        store(root, &data);
        verify(root, 2);
    }
    let mut data = original.clone();
    data["items"][0]["output_relative_path"] = json!("nonexistent/photo.jpg");
    store(root, &data);
    let result = verify(root, 1);
    assert_eq!(result["counts"]["missing"], 1);
    assert_eq!(result["counts"]["matched"], 1);
    assert_eq!(inventory(&root.join("received")), before);
}

#[test]
fn rejects_directory_and_hard_link_even_when_content_matches() {
    let dir = album();
    let root = dir.path();
    let path = root.join("received/a/photo.jpg");
    let outside = root.join("outside.jpg");
    fs::rename(&path, &outside).unwrap();
    fs::hard_link(&outside, &path).unwrap();
    let checked = verify(root, 1);
    assert_eq!(checked["items"][0]["status"], "unsafe_path");
    assert!(checked["items"][0]["actual_sha256"].is_null());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let text = compact(root, 1);
    assert!(
        text.contains("1 listed item remains unconfirmed.") && !text.contains("Exit 0"),
        "{text}"
    );
    assert!(
        text.contains("Check local access and path safety")
            && text.contains("[unsafe_path]")
            && !text.contains("resend"),
        "{text}"
    );
    assert_eq!(verify(root, 1)["items"][0]["status"], "unsafe_path");
    fs::remove_dir(&path).unwrap();
    fs::rename(&outside, &path).unwrap();
    verify(root, 0);
}

#[cfg(unix)]
#[test]
fn refuses_link_ancestors_leaf_root_and_fifo_without_reading_the_target() {
    use std::os::unix::fs::symlink;
    let dir = album();
    let root = dir.path();
    let path = root.join("received/a/photo.jpg");
    let outside = root.join("outside.jpg");
    fs::rename(&path, &outside).unwrap();
    symlink(&outside, &path).unwrap();
    assert_eq!(verify(root, 1)["items"][0]["status"], "unsafe_path");
    fs::remove_file(&path).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(verify(root, 1)["items"][0]["status"], "unsafe_path");
    fs::remove_file(&path).unwrap();
    fs::rename(&outside, &path).unwrap();
    fs::rename(root.join("received/a"), root.join("outside")).unwrap();
    symlink("../outside", root.join("received/a")).unwrap();
    assert_eq!(verify(root, 1)["items"][0]["status"], "unsafe_path");
    assert_eq!(verify(root, 1)["counts"]["matched"], 1);
    symlink("received", root.join("alias")).unwrap();
    cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "alias/",
            "--report",
            "audit.json",
            "--json",
        ],
        2,
    );
    symlink("audit.json", root.join("alias.json")).unwrap();
    cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "received",
            "--report",
            "alias.json",
            "--json",
        ],
        2,
    );
}

#[cfg(unix)]
#[test]
fn literal_backslashes_control_characters_and_large_trailing_bytes() {
    let dir = album();
    let root = dir.path();
    let name = "sub\\dir/quote\"\n\u{1b}[31m.jpg";
    let mut data = report(root);
    let original = root.join("received/a/photo.jpg");
    let unusual = root.join("received").join(name);
    fs::create_dir(unusual.parent().unwrap()).unwrap();
    fs::rename(original, &unusual).unwrap();
    data["items"][0]["output_relative_path"] = json!(name);
    data["items"][0]["filename"] = json!(name.split('/').next_back().unwrap());
    data["items"][0]["id"] = json!("input\n\u{001b}[1m.png");
    store(root, &data);
    let human = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "audit.json",
            "--root",
            "received",
        ],
        0,
    );
    let text = String::from_utf8(human.stdout).unwrap();
    assert_eq!(text.lines().count(), 4, "{text}");
    assert!(!text.contains('\u{1b}'));
    assert_eq!(verify(root, 0)["items"][0]["output_relative_path"], name);
    let file = fs::OpenOptions::new().write(true).open(unusual).unwrap();
    file.set_len(8 * 1024 * 1024).unwrap();
    drop(file);
    assert_eq!(verify(root, 1)["items"][0]["status"], "mismatch");
    let short = compact(root, 1);
    assert!(!short.contains('\u{1b}'));
    let issues = short
        .lines()
        .filter(|line| line.starts_with('['))
        .collect::<Vec<_>>();
    assert_eq!(issues.len(), 1, "{short}");
    assert!(issues[0].starts_with("[mismatch]") && issues[0].contains(&format!("{name:?}")));
}

#[cfg(windows)]
#[test]
fn refuses_windows_secondary_separators_streams_and_device_names() {
    let dir = album();
    let root = dir.path();
    let mut data = report(root);
    for path in [
        r"a\photo.jpg",
        r"..\photo.jpg",
        r"a\..\photo.jpg",
        "a/CON.jpg",
        "a/photo.jpg:stream",
        "a /photo.jpg",
        "a./photo.jpg",
        r"\\?\C:\a\photo.jpg",
    ] {
        data["items"][0]["output_relative_path"] = json!(path);
        store(root, &data);
        verify(root, 2);
    }
}

#[test]
fn only_the_trusted_report_is_a_basis_and_scan_results_have_no_default_fallback() {
    let dir = album();
    let root = dir.path();
    let manifest = report(root);
    let mut trusted = manifest.clone();
    trusted["items"][0]["sha256"] = json!("00".repeat(32));
    store(root, &trusted);
    let checked = verify(root, 1);
    assert_eq!(checked["items"][0]["status"], "mismatch");
    assert_eq!(
        checked["items"][0]["actual_sha256"],
        manifest["items"][0]["sha256"]
    );
    assert_eq!(checked["items"][1]["status"], "match");
    fs::remove_file(root.join("audit.json")).unwrap();
    verify(root, 2);
    store(root, &manifest);
    fs::rename(root.join("received"), root.join("gone")).unwrap();
    let before = inventory(root);
    verify(root, 2);
    assert_eq!(before, inventory(root));
    let help = cli(root, &["verify-delivery", "--help"], 0);
    let text = String::from_utf8(help.stdout).unwrap();
    for term in [
        "trusted",
        "offline",
        "--report",
        "--root",
        "--json",
        "Exit 0",
        "Exit 1",
        "Exit 2",
        "ignored",
        "quality",
        "--issues-only",
        "byte matches",
    ] {
        assert!(text.contains(term), "{text}");
    }
}

#[cfg(unix)]
#[test]
fn denied_file_is_unreadable_and_does_not_hide_the_other_result() {
    use std::os::unix::fs::PermissionsExt;
    let dir = album();
    let root = dir.path();
    let p = root.join("received/a/photo.jpg");
    let original = fs::metadata(&p).unwrap().permissions();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o000)).unwrap();
    let denied = fs::File::open(&p).is_err();
    let result = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "audit.json",
            "--root",
            "received",
            "--json",
        ],
        if denied { 1 } else { 0 },
    );
    if denied {
        let text = compact(root, 1);
        assert!(
            text.contains("[unreadable]")
                && text.contains("Check local access")
                && !text.contains("resend"),
            "{text}"
        );
    }
    fs::set_permissions(&p, original).unwrap();
    let checked: Value = serde_json::from_slice(&result.stdout).unwrap();
    if denied {
        assert_eq!(checked["items"][0]["status"], "unreadable");
        assert_eq!(checked["counts"]["unreadable"], 1);
    }
    assert_eq!(checked["items"][1]["status"], "match");
}

#[cfg(windows)]
#[test]
fn windows_directory_junction_is_not_followed() {
    let dir = album();
    let root = dir.path();
    fs::rename(root.join("received/a"), root.join("outside")).unwrap();
    let made = Command::new("cmd.exe")
        .current_dir(root)
        .args(["/d", "/c", "mklink", "/J", "received\\a", "outside"])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let result = verify(root, 1);
    assert_eq!(result["items"][0]["status"], "unsafe_path");
    assert_eq!(result["items"][1]["status"], "match");
    fs::write(root.join("outside/never-listed"), b"outside").unwrap();
    let checked = strict_json(root, 1);
    assert_eq!(checked["directory_check"]["unchecked"], 1);
    assert!(
        checked["directory_check"]["issues"]
            .as_array()
            .unwrap()
            .contains(&json!({"relative_path":"a","status":"unsafe_entry"}))
    );
    assert!(
        !checked["directory_check"]
            .to_string()
            .contains("never-listed")
    );
    fs::remove_dir(root.join("received/a")).unwrap();
}

#[test]
fn a_verified_batch_still_checks_the_received_bytes_and_ignores_extras() {
    let dir = album();
    let root = dir.path();
    fs::create_dir_all(root.join("src")).unwrap();
    for folder in ["a", "b"] {
        fs::create_dir_all(root.join("src").join(folder)).unwrap();
        fs::copy(
            root.join("received").join(folder).join("photo.png"),
            root.join("src").join(folder).join("photo.png"),
        )
        .unwrap();
    }
    cli(
        root,
        &[
            "batch",
            "-i",
            "src",
            "-o",
            "received",
            "--recursive",
            "--grayscale",
            "--format",
            "jpeg",
            "--verify-existing",
            "--include-delivery",
            "--audit-report",
            "strict.json",
        ],
        0,
    );
    fs::copy(root.join("strict.json"), root.join("audit.json")).unwrap();
    fs::remove_dir_all(root.join("src")).unwrap();
    let checked = verify(root, 0);
    assert_eq!(checked["delivery_counts"]["verified"], 2);
    fs::write(
        root.join("received/a/photo.jpg"),
        b"edited after publication",
    )
    .unwrap();
    let checked = verify(root, 1);
    assert_eq!(checked["items"][0]["delivery"], "verified");
    assert_eq!(checked["items"][0]["status"], "mismatch");
    assert_eq!(checked["items"][1]["status"], "match");
}

fn compact(root: &Path, code: i32) -> String {
    let result = cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "received",
            "--report",
            "audit.json",
            "--issues-only",
        ],
        code,
    );
    assert!(result.stderr.is_empty());
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn large_album_issues_only_keeps_every_unconfirmed_path_and_full_json() {
    let dir = album();
    let root = dir.path();
    let mut data = report(root);
    let mut entries = Vec::new();
    // Two real JPEG outputs alternate across a 120-image manifest. Use stale
    // PNGs as extra files, just as in the unmodified recipient fixture.
    for n in 1..=120 {
        let mut row = data["items"][n % 2].clone();
        let name = format!("封面{n:03}.jpg");
        let file = root.join("received").join(&name);
        fs::copy(
            root.join(if n % 2 == 0 {
                "received/a/photo.jpg"
            } else {
                "received/b/photo.jpg"
            }),
            &file,
        )
        .unwrap();
        row["id"] = json!(format!("封面{n:03}.png"));
        row["filename"] = json!(name);
        row["output_relative_path"] = json!(name);
        entries.push(row);
    }
    data["items"] = Value::Array(entries);
    data["total_items"] = json!(120);
    data["failed"] = json!(120);
    data["total_bytes"] = json!(data["total_bytes"].as_u64().unwrap() * 60);
    data["delivery_counts"]["written"] = json!(119);
    data["delivery_counts"]["kept_unverified"] = json!(1);
    data["items"][75]["delivery"] = json!("kept_unverified");
    store(root, &data);
    // A hash match is independent of sender warnings, too. Keep one
    // warning beside the failures without creating a resend row for it.
    let mut warned = data.clone();
    warned["items"][0]["status"] = json!("warn");
    for finding in warned["items"][0]["findings"].as_array_mut().unwrap() {
        finding["severity"] = json!("warn");
    }
    warned["warned"] = json!(1);
    warned["failed"] = json!(119);
    store(root, &warned);
    let warning_text = compact(root, 0);
    assert!(
        warning_text.contains("1 warned, 119 failed") && !warning_text.contains("[match]"),
        "{warning_text}"
    );
    store(root, &data);
    let clean = inventory(root);
    let text = compact(root, 0);
    assert!(
        !text.contains("[match]") && !text.contains("封面"),
        "{text}"
    );
    assert!(
        text.contains("120 listed, 120 matched") && text.contains("120 failed"),
        "{text}"
    );
    assert!(
        text.contains("1 kept_unverified") && text.contains("current recipe"),
        "{text}"
    );
    assert!(
        text.contains("All listed files match the trusted report byte for byte.")
            && text.contains("Extra files are ignored")
            && text.contains("does not prove quality, recipe or origin")
            && !text.contains("remain unconfirmed"),
        "{text}"
    );
    assert_eq!(inventory(root), clean);
    let original = fs::read(root.join("received/封面003.jpg")).unwrap();
    fs::remove_file(root.join("received/封面003.jpg")).unwrap();
    fs::write(root.join("received/封面062.jpg"), &original).unwrap();
    fs::create_dir_all(root.join("received/extra")).unwrap();
    fs::write(root.join("received/extra/unlisted.jpg"), b"extra").unwrap();
    let before = inventory(root);
    let long = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "audit.json",
            "--root",
            "received",
        ],
        1,
    );
    let full = String::from_utf8(long.stdout).unwrap();
    let short = compact(root, 1);
    assert!(
        short.contains("2 listed items remain unconfirmed.")
            && short.contains("trusted report")
            && short.contains("Extra files are ignored")
            && short.contains("does not prove quality, recipe or origin")
            && !short.contains("Exit 0")
            && !short.contains("All listed files match"),
        "{short}"
    );
    assert_eq!(full.matches("[match]").count(), 118);
    assert_eq!(
        full.lines().filter(|line| line.starts_with('[')).count(),
        120
    );
    let affected = short
        .lines()
        .filter(|line| line.starts_with('['))
        .collect::<Vec<_>>();
    assert_eq!(affected.len(), 2, "{short}");
    assert!(
        affected[0].starts_with("[missing] \"封面003.jpg\""),
        "{short}"
    );
    assert!(
        affected[1].starts_with("[mismatch] \"封面062.jpg\""),
        "{short}"
    );
    for line in affected {
        assert!(full.lines().any(|original| original == line));
    }
    assert!(
        short.contains("120 listed, 118 matched, 1 different, 1 missing"),
        "{short}"
    );
    assert!(!short.contains("封面076.jpg") && !short.contains("extra/unlisted.jpg"));
    let result = verify(root, 1);
    assert_eq!(result["items"].as_array().unwrap().len(), 120);
    assert_eq!(result["counts"]["matched"], 118);
    assert_eq!(result["items"][75]["delivery"], "kept_unverified");
    assert_eq!(result["items"][75]["status"], "match");
    let bad = cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "received",
            "--report",
            "audit.json",
            "--json",
            "--issues-only",
        ],
        2,
    );
    assert!(bad.stdout.is_empty());
    let err = String::from_utf8(bad.stderr).unwrap();
    assert!(err.contains("--json") && err.contains("--issues-only"));
    assert_eq!(inventory(root), before);
}

#[test]
fn old_reports_get_sender_guidance_but_inconsistent_reports_do_not() {
    let dir = album();
    let root = dir.path();
    let current = report(root);
    for absent in [
        vec!["delivery", "output_relative_path", "sha256"],
        vec!["output_relative_path", "sha256"],
        vec!["output_relative_path"],
        vec!["sha256"],
    ] {
        let mut data = current.clone();
        if absent.contains(&"delivery") {
            data.as_object_mut().unwrap().remove("delivery_counts");
        }
        for item in data["items"].as_array_mut().unwrap() {
            for key in &absent {
                item.as_object_mut().unwrap().remove(*key);
            }
        }
        store(root, &data);
        let before = inventory(root);
        for mode in ["--issues-only", "--json", ""] {
            let mut args = vec![
                "verify-delivery",
                "--root",
                "received",
                "--report",
                "audit.json",
            ];
            if !mode.is_empty() {
                args.push(mode);
            }
            let result = cli(root, &args, 2);
            let err = if mode == "--json" {
                let value: Value = serde_json::from_slice(&result.stdout).unwrap();
                assert_eq!(value["all_matched"], false);
                value["error"].as_str().unwrap().to_owned()
            } else {
                assert!(result.stdout.is_empty());
                String::from_utf8(result.stderr).unwrap()
            };
            assert!(
                err.contains("Ask the sender")
                    && err.contains("--include-delivery")
                    && err.contains("--audit-report"),
                "{err}"
            );
            assert!(
                !err.contains("--overwrite")
                    && !err.contains("at line")
                    && !err.contains("missing field"),
                "{err}"
            );
        }
        assert_eq!(inventory(root), before);
        data["total_items"] = json!(99);
        store(root, &data);
        assert!(
            !verify(root, 2)["error"]
                .as_str()
                .unwrap()
                .contains("Ask the sender")
        );
    }
    for raw in [
        b"{invalid".as_slice(),
        br#"{"items":[{}]}"#,
        br#"{"items":[]}"#,
    ] {
        fs::write(root.join("audit.json"), raw).unwrap();
        let data = verify(root, 2);
        assert!(
            !data["error"]
                .as_str()
                .unwrap()
                .contains("--include-delivery"),
            "{data}"
        );
    }
}

#[test]
fn partial_delivery_columns_point_to_the_missing_row_and_field_in_any_position() {
    let dir = album();
    let root = dir.path();
    let mut current = report(root);
    let mut third = current["items"][0].clone();
    third["id"] = json!("c/photo.png");
    third["output_relative_path"] = json!("c/photo.jpg");
    current["total_bytes"] =
        json!(current["total_bytes"].as_u64().unwrap() + third["bytes"].as_u64().unwrap());
    current["items"].as_array_mut().unwrap().push(third);
    current["total_items"] = json!(3);
    current["failed"] = json!(3);
    current["delivery_counts"]["written"] = json!(3);

    for field in ["delivery", "output_relative_path", "sha256"] {
        for index in 0..3 {
            let mut data = current.clone();
            data["items"][index].as_object_mut().unwrap().remove(field);
            store(root, &data);
            let before = inventory(root);
            let expected = format!("item {}: missing {field}", index + 1);
            assert_eq!(verify(root, 2)["error"], expected);
            let text = cli(
                root,
                &[
                    "verify-delivery",
                    "--root",
                    "received",
                    "--report",
                    "audit.json",
                    "--issues-only",
                ],
                2,
            );
            assert!(text.stdout.is_empty());
            assert_eq!(
                String::from_utf8(text.stderr).unwrap().trim(),
                format!("error: {expected}")
            );
            assert_eq!(before, inventory(root));
        }
    }
    // An explicit null in the only row with this column is still evidence
    // of its presence. The other two rows are the ones missing the field.
    for field in ["sha256", "output_relative_path"] {
        let mut data = current.clone();
        for row in &mut data["items"].as_array_mut().unwrap()[..2] {
            row.as_object_mut().unwrap().remove(field);
        }
        data["items"][2][field] = Value::Null;
        store(root, &data);
        assert_eq!(verify(root, 2)["error"], format!("item 1: missing {field}"));
        data["items"][0][field] = Value::Null;
        data["items"][1][field] = Value::Null;
        store(root, &data);
        assert_eq!(verify(root, 1)["counts"]["no_basis"], 3);
    }
    current["delivery_counts"]["written"] = json!(2);
    store(root, &current);
    assert_eq!(verify(root, 2)["error"], "inconsistent delivery_counts");
}

fn strict(root: &Path, mode: &[&str], code: i32) -> String {
    let mut args = vec![
        "verify-delivery",
        "--report",
        "audit.json",
        "--root",
        "received",
        "--reject-extra",
    ];
    args.extend_from_slice(mode);
    let output = cli(root, &args, code);
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

fn strict_json(root: &Path, code: i32) -> Value {
    let data: Value = serde_json::from_str(&strict(root, &["--json"], code)).unwrap();
    assert_eq!(data["all_matched"], code == 0);
    data
}

#[test]
fn strict_first_line_reports_the_combined_result_in_both_terminal_modes() {
    let dir = album();
    let root = dir.path();
    let received = root.join("received");
    for folder in ["a", "b"] {
        fs::remove_file(received.join(folder).join("photo.png")).unwrap();
    }
    let listed = received.join("a/photo.jpg");
    let old = received.join("older album");
    fs::create_dir(&old).unwrap();
    let extra = old.join("original.jpg");
    let check = |unconfirmed: usize, extras: usize, unchecked: usize| {
        let failed = unconfirmed + extras + unchecked > 0;
        let outcome = if failed { "failed" } else { "passed" };
        let headline = format!(
            "Verification {outcome}. Unconfirmed listed items: {unconfirmed}. Extra files: {extras}. Unchecked entries: {unchecked}."
        );
        for mode in [&[][..], &["--issues-only"][..]] {
            let text = strict(root, mode, i32::from(failed));
            assert_eq!(text.lines().next(), Some(headline.as_str()), "{text}");
            for label in [
                "Unconfirmed listed items:",
                "Extra files:",
                "Unchecked entries:",
            ] {
                assert_eq!(text.matches(label).count(), 1, "{text}");
            }
            assert!(
                !text.contains("All listed files match") && !text.contains("remain unconfirmed")
            );
            assert!(text.contains("Report quality") && text.contains("2 listed"));
            assert_eq!(text.contains("[missing] \"a/photo.jpg\""), unconfirmed != 0);
            assert_eq!(
                text.contains("[extra_file] \"older album/original.jpg\""),
                extras != 0
            );
            assert_eq!(text.contains("[match]"), mode.is_empty());
            if failed && unconfirmed == 0 {
                assert!(!text.contains("Ask the sender"), "{text}");
                assert!(text.contains("before delivery"), "{text}");
                assert!(!text.contains("delete") && !text.contains("overwrite"));
            }
            assert_eq!(text.contains("Review extra files"), extras > 0);
            assert_eq!(text.contains("Complete the directory check"), unchecked > 0);
        }
    };
    check(0, 0, 0);
    fs::write(&extra, b"left over").unwrap();
    check(0, 1, 0);
    fs::rename(&listed, root.join("saved.jpg")).unwrap();
    check(1, 1, 0);
    fs::remove_file(&extra).unwrap();
    check(1, 0, 0);
    fs::rename(root.join("saved.jpg"), listed).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("absent", received.join("link")).unwrap();
        check(0, 0, 1);
        fs::write(&extra, b"old").unwrap();
        check(0, 1, 1);
    }
}

#[test]
fn extra_file_guidance_preserves_the_check_and_describes_a_safe_retry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["a", "b"] {
        fs::create_dir_all(root.join("source").join(folder)).unwrap();
        fs::write(
            root.join("source").join(folder).join("photo.png"),
            generate_sample_png_bytes(112, 64).unwrap(),
        )
        .unwrap();
    }
    fs::create_dir(root.join("received")).unwrap();
    cli(
        root,
        &[
            "batch",
            "-i",
            "source",
            "-o",
            "received",
            "--recursive",
            "--format",
            "jpeg",
            "--include-delivery",
            "--audit-report",
            "received/audit.json",
            "--contact-sheet",
            "received/contact-sheet.png",
        ],
        0,
    );
    fs::remove_dir_all(root.join("source")).unwrap();
    let received = root.join("received");
    let before = inventory(root);
    let strict = |root: &Path, scan_root: &str, mode: &[&str], code: i32| {
        let mut args = vec![
            "verify-delivery",
            "--report",
            "received/audit.json",
            "--root",
            scan_root,
            "--reject-extra",
        ];
        args.extend_from_slice(mode);
        let output = cli(root, &args, code);
        assert!(output.stderr.is_empty());
        String::from_utf8(output.stdout).unwrap()
    };
    for mode in [&[][..], &["--issues-only"][..]] {
        let text = strict(root, "received", mode, 1);
        assert!(
            text.contains("Unlisted reports, contact sheets, and other attachments are counted as extra entries."),
            "{text}"
        );
        assert!(
            text.contains("Keep the originals and trusted report unchanged."),
            "{text}"
        );
        assert!(text.contains("new empty directory"), "{text}");
        assert!(text.contains("only confirmed delivery images"), "{text}");
        assert!(text.contains("report's relative paths"), "{text}");
        assert!(text.contains("report outside that directory"), "{text}");
        assert!(text.contains("strict verification"), "{text}");
        assert!(!text.contains("delete"), "{text}");
    }
    assert_eq!(inventory(root), before);

    let retry = root.join("retry");
    for folder in ["a", "b"] {
        fs::create_dir_all(retry.join(folder)).unwrap();
        fs::copy(
            received.join(folder).join("photo.jpg"),
            retry.join(folder).join("photo.jpg"),
        )
        .unwrap();
    }
    let clean = cli(
        root,
        &[
            "verify-delivery",
            "--report",
            "received/audit.json",
            "--root",
            "retry",
            "--reject-extra",
            "--json",
        ],
        0,
    );
    let clean: Value = serde_json::from_slice(&clean.stdout).unwrap();
    assert!(clean["all_matched"].as_bool().unwrap());
    fs::remove_file(retry.join("b/photo.jpg")).unwrap();
    fs::write(retry.join("unlisted.txt"), b"extra").unwrap();
    let mixed = strict(root, "retry", &[], 1);
    assert!(mixed.contains("[missing] \"b/photo.jpg\""), "{mixed}");
    assert!(mixed.contains("[extra_file] \"unlisted.txt\""), "{mixed}");
    fs::remove_file(retry.join("unlisted.txt")).unwrap();
    let missing = strict(root, "retry", &[], 1);
    assert!(missing.contains("[missing] \"b/photo.jpg\""), "{missing}");
    assert_eq!(
        inventory(root).get(Path::new("received/audit.json")),
        before.get(Path::new("received/audit.json"))
    );
}

#[test]
fn advertised_reject_extra_checks_a_real_batch_with_the_same_binary() {
    let temp = album();
    let root = temp.path();
    let output = cli(root, &["version", "--json"], 0);
    let version: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        version["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry == "verify-delivery --reject-extra")
    );

    // The batch fixture keeps two source PNGs beside the delivered JPEGs.
    for folder in ["a", "b"] {
        fs::remove_file(root.join("received").join(folder).join("photo.png")).unwrap();
    }
    let clean = strict_json(root, 0);
    assert_eq!(clean["directory_check"]["extra_files"], 0);
    fs::write(root.join("received/extra.txt"), b"unlisted").unwrap();
    let strict = strict_json(root, 1);
    assert_eq!(strict["directory_check"]["extra_files"], 1);
    assert_eq!(
        strict["directory_check"]["issues"][0]["relative_path"],
        "extra.txt"
    );
    let default = verify(root, 0);
    assert!(default.get("directory_check").is_none());
    assert_eq!(default["items"], clean["items"]);
}

#[test]
fn reject_extra_scans_all_files_and_preserves_the_original_verification() {
    let dir = album();
    let root = dir.path();
    let received = root.join("received");
    fs::remove_file(received.join("a/photo.png")).unwrap();
    fs::remove_file(received.join("b/photo.png")).unwrap();
    fs::create_dir_all(received.join("empty/nothing")).unwrap();
    let baseline = verify(root, 0);
    assert!(baseline.get("directory_check").is_none());
    let clean = strict_json(root, 0);
    assert_eq!(
        clean["directory_check"],
        json!({"extra_files": 0, "unchecked": 0, "issues":[]})
    );
    assert_eq!(clean["items"], baseline["items"]);
    assert_eq!(clean["counts"], baseline["counts"]);
    assert!(!strict(root, &["--issues-only"], 0).contains("Extra files are ignored"));

    let old = received.join("old batch");
    fs::create_dir(&old).unwrap();
    fs::copy(received.join("a/photo.jpg"), old.join("photo.jpg")).unwrap();
    fs::write(received.join(".DS_Store"), b"hidden").unwrap();
    fs::create_dir(received.join("__MACOSX")).unwrap();
    fs::write(received.join("__MACOSX/._photo"), b"attachment").unwrap();
    fs::copy(root.join("audit.json"), received.join("report.json")).unwrap();
    let before = inventory(root);
    assert_eq!(verify(root, 0), baseline);
    let result = strict_json(root, 1);
    assert_eq!(result["items"], baseline["items"]);
    assert_eq!(result["counts"], baseline["counts"]);
    let paths = [
        ".DS_Store",
        "__MACOSX/._photo",
        "old batch/photo.jpg",
        "report.json",
    ];
    assert_eq!(result["directory_check"]["extra_files"], 4);
    assert_eq!(result["directory_check"]["unchecked"], 0);
    assert_eq!(
        result["directory_check"]["issues"],
        json!(paths.map(|path| { json!({"relative_path":path,"status":"extra_file"}) }))
    );
    let inside = cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "received",
            "--report",
            "received/report.json",
            "--reject-extra",
            "--json",
        ],
        1,
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&inside.stdout).unwrap(),
        result
    );
    let compact = strict(root, &["--issues-only"], 1);
    assert!(compact.starts_with("Verification failed. Unconfirmed listed items: 0."));
    assert!(!compact.contains("a/photo.jpg"));
    for mode in [&[][..], &["--issues-only"][..]] {
        let text = strict(root, mode, 1);
        assert!(!text.contains("Extra files are ignored"));
        assert!(!text.contains(root.to_str().unwrap()));
        assert!(text.contains("2 listed, 2 matched"));
        for path in paths {
            assert!(text.contains(&format!("[extra_file] {path:?}")), "{text}");
        }
    }
    assert_eq!(inventory(root), before);

    let a = received.join("a/photo.jpg");
    let b = received.join("b/photo.jpg");
    let bytes = fs::read(&a).unwrap();
    fs::write(&a, b"damaged").unwrap();
    fs::rename(&b, root.join("backup")).unwrap();
    let mixed = strict_json(root, 1);
    assert_eq!(mixed["counts"]["mismatched"], 1);
    assert_eq!(mixed["counts"]["missing"], 1);
    assert_eq!(mixed["directory_check"], result["directory_check"]);
    let issues = strict(root, &["--issues-only"], 1);
    assert!(
        issues.contains("[mismatch]")
            && issues.contains("[missing]")
            && issues.contains("[extra_file]")
    );
    fs::write(a, bytes).unwrap();
    fs::rename(root.join("backup"), b).unwrap();
    for path in paths {
        fs::remove_file(received.join(path)).unwrap();
    }
    assert_eq!(strict_json(root, 0), clean);
}

#[test]
fn strict_invalid_inputs_still_exit_two_before_inspecting_the_tree() {
    let dir = album();
    let root = dir.path();
    let data = report(root);
    let mut invalid = data.clone();
    invalid["items"][1]["output_relative_path"] =
        invalid["items"][0]["output_relative_path"].clone();
    store(root, &invalid);
    let error = strict_json(root, 2);
    assert!(error["error"].is_string() && error.get("directory_check").is_none());
    store(root, &data);
    cli(
        root,
        &[
            "verify-delivery",
            "--root",
            "received",
            "--report",
            "audit.json",
            "--reject-extra",
            "--issues-only",
            "--json",
        ],
        2,
    );
    fs::rename(root.join("received"), root.join("gone")).unwrap();
    assert!(strict_json(root, 2)["error"].is_string());
    let help = String::from_utf8(cli(root, &["verify-delivery", "--help"], 0).stdout).unwrap();
    for term in [
        "--reject-extra",
        "hidden",
        "report itself",
        "Empty directories",
        "exit 1",
        "Higher ancestors",
        "./receipts/delivery.json",
        "immediate parent",
    ] {
        assert!(help.contains(term), "{help}");
    }
}

#[cfg(unix)]
#[test]
fn strict_never_enters_links_or_reads_special_and_unlisted_files() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = album();
    let root = dir.path();
    let out = root.join("received");
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("never-listed"), b"outside").unwrap();
    symlink(&outside, out.join("dir-link")).unwrap();
    symlink("../outside/never-listed", out.join("leaf-link")).unwrap();
    symlink("nonexistent", out.join("dangling")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(out.join("pipe"))
            .status()
            .unwrap()
            .success()
    );
    let sealed = out.join("sealed");
    fs::create_dir(&sealed).unwrap();
    fs::write(sealed.join("under-seal"), b"no").unwrap();
    let extra = out.join("opaque.bin");
    fs::write(&extra, b"content unnecessary").unwrap();
    let original = fs::metadata(&sealed).unwrap().permissions();
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000)).unwrap();
    fs::set_permissions(&extra, fs::Permissions::from_mode(0o000)).unwrap();
    let denied = fs::read_dir(&sealed).is_err();
    let checked = strict_json(root, 1);
    fs::set_permissions(&sealed, original).unwrap();
    fs::set_permissions(&extra, fs::Permissions::from_mode(0o600)).unwrap();
    let issues = &checked["directory_check"]["issues"];
    for name in ["dir-link", "leaf-link", "dangling", "pipe"] {
        assert!(
            issues
                .as_array()
                .unwrap()
                .contains(&json!({"relative_path":name, "status":"unsafe_entry"}))
        );
    }
    assert!(!issues.to_string().contains("never-listed"));
    assert_eq!(
        checked["directory_check"]["unchecked"],
        if denied { 5 } else { 4 }
    );
    if denied {
        assert!(
            issues
                .as_array()
                .unwrap()
                .contains(&json!({"relative_path":"sealed","status":"unreadable"}))
        );
        assert!(!issues.to_string().contains("under-seal"));
    }
    assert!(
        issues
            .as_array()
            .unwrap()
            .contains(&json!({"relative_path":"opaque.bin","status":"extra_file"}))
    );
    let text = strict(root, &["--issues-only"], 1);
    assert!(text.contains("[unsafe_entry]") && text.contains("[extra_file]"));
    assert_eq!(fs::read(outside.join("never-listed")).unwrap(), b"outside");
}

#[cfg(unix)]
#[test]
fn strict_preserves_literal_names_controls_and_non_unicode_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let dir = album();
    let root = dir.path();
    let out = root.join("received");
    let name = "a\\photo.jpg\n\u{1b}[31m";
    fs::write(out.join(name), b"x").unwrap();
    let mut expected = Vec::new();
    for raw in [b"odd-\xfe".as_slice(), b"odd-\xff".as_slice()] {
        let file = out.join(std::ffi::OsStr::from_bytes(raw));
        match fs::write(file, b"y") {
            Ok(()) => expected.push(json!({"unix_bytes":raw})),
            // APFS rejects invalid UTF-8 with EILSEQ (Darwin 92).
            #[cfg(target_os = "macos")]
            Err(e) if e.raw_os_error() == Some(92) => continue,
            Err(e) => panic!("{e}"),
        }
    }
    let result = strict_json(root, 1);
    let issues = result["directory_check"]["issues"].as_array().unwrap();
    assert!(issues.iter().any(|entry| entry["relative_path"] == name));
    for raw in expected {
        assert!(
            issues.iter().any(|entry| entry["relative_path"] == raw),
            "{issues:?}"
        );
    }
    let text = strict(root, &["--issues-only"], 1);
    assert!(text.contains(&format!("{name:?}")));
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn strict_keeps_each_extra_even_when_names_share_a_platform_key() {
    let dir = album();
    let root = dir.path();
    let folder = root.join("received/a");
    let original = folder.join("photo.jpg");
    let alias = folder.join("PHOTO.jpg");
    if !alias.exists() {
        fs::write(&alias, b"distinct").unwrap();
        let result = strict_json(root, 1);
        let issues = result["directory_check"]["issues"].as_array().unwrap();
        assert!(
            issues
                .iter()
                .any(|entry| entry["relative_path"] == "a/PHOTO.jpg")
        );
        assert!(
            !issues
                .iter()
                .any(|entry| entry["relative_path"] == "a/photo.jpg")
        );
        fs::remove_file(alias).unwrap();
    } else {
        let mut data = report(root);
        data["items"][0]["output_relative_path"] = json!("a/PHOTO.jpg");
        data["items"][0]["filename"] = json!("PHOTO.jpg");
        store(root, &data);
        let checked = strict_json(root, 1);
        assert_eq!(checked["counts"]["matched"], 2);
        assert_eq!(checked["directory_check"]["extra_files"], 2);
    }
    assert!(original.is_file());
}

#[test]
fn strict_many_unlisted_files_are_complete_sorted_and_repeatable() {
    let dir = album();
    let root = dir.path();
    let folder = root.join("received/old/files");
    fs::create_dir_all(&folder).unwrap();
    for i in (0..1024).rev() {
        fs::write(folder.join(format!("hidden-{i:05}.dat")), []).unwrap();
    }
    let first = strict(root, &["--json"], 1);
    let second = strict(root, &["--json"], 1);
    assert_eq!(first, second);
    let data: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(data["directory_check"]["extra_files"], 1026);
    let rows = data["directory_check"]["issues"].as_array().unwrap();
    assert_eq!(rows.len(), 1026);
    assert!(
        rows.windows(2)
            .all(|pair| pair[0]["relative_path"].as_str() < pair[1]["relative_path"].as_str())
    );
    assert_eq!(
        strict(root, &["--issues-only"], 1)
            .lines()
            .filter(|l| l.starts_with("[extra_file]"))
            .count(),
        1026
    );
}

fn closed_pipe() -> Stdio {
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    Stdio::from(writer)
}

#[test]
fn verification_human_handles_closed_stdout_and_stderr() {
    let dir = single_photo_album("", "photo");
    let root = dir.path();
    fs::write(root.join("invalid.json"), b"{").unwrap();
    let mut failures = Vec::new();

    for (report, normal_status) in [("audit.json", 0), ("audit.json", 1), ("invalid.json", 2)] {
        if normal_status == 1 {
            fs::remove_file(listed(root, "photo.jpg")).unwrap();
            fs::write(root.join("received/extra.txt"), []).unwrap();
        }
        let before = inventory(root);
        for mode in [
            &[][..],
            &["--reject-extra"],
            &["--issues-only"],
            &["--reject-extra", "--issues-only"],
        ] {
            let mut args = vec!["verify-delivery", "--report", report, "--root", "received"];
            args.extend_from_slice(mode);
            let normal = cli(root, &args, normal_status);
            assert_eq!(normal.stdout.is_empty(), normal_status == 2);
            assert_eq!(normal.stderr.is_empty(), normal_status != 2);
            for (close_stdout, close_stderr) in [(true, false), (false, true), (true, true)] {
                let mut command = Command::new(env!("CARGO_BIN_EXE_pixelpatch"));
                command.current_dir(root).args(&args);
                if close_stdout {
                    command.stdout(closed_pipe());
                }
                if close_stderr {
                    command.stderr(closed_pipe());
                }
                let output = command.output().unwrap();
                let expected = if close_stdout {
                    normal_status.max(1)
                } else {
                    normal_status
                };
                let expected_stdout = if close_stdout {
                    &[][..]
                } else {
                    normal.stdout.as_slice()
                };
                let stderr_ok = if close_stderr {
                    output.stderr.is_empty()
                } else if close_stdout && normal_status != 2 {
                    output
                        .stderr
                        .starts_with(b"error: writing verification output: ")
                } else {
                    output.stderr == normal.stderr
                };
                if output.status.code() != Some(expected)
                    || output.stdout != expected_stdout
                    || !stderr_ok
                {
                    failures.push(format!(
                        "{mode:?}, normal {normal_status}, closed stdout={close_stdout} stderr={close_stderr}: expected {expected}, got {:?}, stderr={:?}",
                        output.status.code(),
                        String::from_utf8_lossy(&output.stderr),
                    ));
                }
            }
        }
        assert_eq!(inventory(root), before);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn verification_json_handles_closed_stdout_and_stderr() {
    let dir = single_photo_album("", "photo");
    let root = dir.path();
    fs::write(root.join("invalid.json"), b"{").unwrap();

    for (report, normal_status, failure_status) in [
        ("audit.json", 0, 1),
        ("audit.json", 1, 1),
        ("invalid.json", 2, 2),
    ] {
        if normal_status == 1 {
            fs::write(root.join("received/extra.txt"), []).unwrap();
        }
        let args = [
            "verify-delivery",
            "--report",
            report,
            "--root",
            "received",
            "--reject-extra",
            "--json",
        ];
        let expected = cli(root, &args, normal_status);
        if normal_status == 2 {
            let diagnostic: Value = serde_json::from_slice(&expected.stdout).unwrap();
            assert_eq!(diagnostic["all_matched"], false);
            assert!(diagnostic["error"].is_string());
            assert_eq!(expected.stdout, format!("{diagnostic}\n").as_bytes());
            assert!(expected.stderr.is_empty());
        }

        for close_stderr in [false, true] {
            let (reader, writer) = pipe().unwrap();
            drop(reader);
            let mut command = Command::new(env!("CARGO_BIN_EXE_pixelpatch"));
            command
                .current_dir(root)
                .args(args)
                .stdout(Stdio::from(writer));
            if close_stderr {
                let (reader, writer) = pipe().unwrap();
                drop(reader);
                command.stderr(Stdio::from(writer));
            }
            let failed = command.output().unwrap();
            assert_eq!(failed.status.code(), Some(failure_status), "{failed:?}");
            if !close_stderr {
                let stderr = String::from_utf8(failed.stderr).unwrap();
                assert!(
                    stderr.starts_with("error: writing verification JSON: "),
                    "{stderr}"
                );
            }
        }

        assert_eq!(cli(root, &args, normal_status).stdout, expected.stdout);
    }
}

fn entry_diagnostic(dir: &Path, report: &str, root: &str, expected: &str, cause: &str) {
    for mode in ["", "--issues-only", "--json"] {
        let mut args = vec!["verify-delivery", "--report", report, "--root", root];
        if !mode.is_empty() {
            args.extend(["--reject-extra", mode]);
        }
        let output = cli(dir, &args, 2);
        let message = if mode == "--json" {
            assert!(output.stderr.is_empty());
            let v: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(v.as_object().unwrap().len(), 2);
            assert_eq!(v["all_matched"], false);
            v["error"].as_str().unwrap().to_owned()
        } else {
            assert!(output.stdout.is_empty());
            String::from_utf8(output.stderr).unwrap()
        };
        assert!(message.contains(expected), "{message}");
        assert_eq!(
            message.contains("link or junction"),
            cause == "link or junction",
            "{message}"
        );
        assert!(message.to_ascii_lowercase().contains(cause), "{message}");
        if expected.starts_with("--report") {
            assert!(!message.contains("--root"), "{message}");
        }
        assert!(!message.contains("private-target"), "{message}");
        assert!(
            message.contains("Check") || message.contains("confirm"),
            "{message}"
        );
    }
}

#[test]
fn entry_failures_identify_the_option_without_guessing_link_causes() {
    let temp = album();
    let dir = temp.path();
    fs::write(dir.join("wrong.json"), b"{").unwrap();
    fs::copy(dir.join("audit.json"), dir.join("standalone.json")).unwrap();
    fs::hard_link(dir.join("standalone.json"), dir.join("two.json")).unwrap();
    let before = inventory(dir);
    for (report, root, expected, cause) in [
        (
            "missing/a.json",
            "gone",
            "--report parent directory `missing`",
            "directory not found",
        ),
        (
            "absent.json",
            "gone",
            "--report file `absent.json`",
            "check access",
        ),
        (
            "wrong.json",
            "gone",
            "--report file `wrong.json`",
            "invalid delivery report",
        ),
        (
            "received",
            "gone",
            "--report file `received`",
            "not a regular file",
        ),
        (
            "two.json",
            "gone",
            "--report file `two.json`",
            "multiple hard links",
        ),
        (
            "audit.json",
            "gone/",
            "--root `gone/`",
            "directory not found",
        ),
        (
            "audit.json",
            "wrong.json",
            "--root `wrong.json`",
            "not a directory",
        ),
    ] {
        entry_diagnostic(dir, report, root, expected, cause);
    }
    assert_eq!(inventory(dir), before);
}

#[cfg(any(unix, windows))]
#[test]
fn linked_entries_explain_the_exact_boundary_and_recover_with_trusted_paths() {
    let tmp = album();
    let dir = tmp.path();
    for name in ["a/photo.png", "b/photo.png"] {
        fs::remove_file(dir.join("received").join(name)).unwrap();
    }
    let album = "private-target photos";
    let receipts = "private-target receipts";
    fs::rename(dir.join("received"), dir.join(album)).unwrap();
    fs::create_dir(dir.join(receipts)).unwrap();
    fs::rename(
        dir.join("audit.json"),
        dir.join(receipts).join("trusted.json"),
    )
    .unwrap();
    for (name, target) in [("send", album), ("receipts", receipts)] {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, dir.join(name)).unwrap();
        #[cfg(windows)]
        assert!(
            Command::new("cmd.exe")
                .current_dir(dir)
                .args(["/d", "/c", "mklink", "/J", name, target])
                .status()
                .unwrap()
                .success()
        );
    }
    let trusted = format!("{receipts}/trusted.json");
    let before = inventory(dir);
    entry_diagnostic(
        dir,
        "receipts/trusted.json",
        "send",
        "--report parent directory `receipts`",
        "link or junction",
    );
    for path in ["send", "send/", "send/.", "./send/"] {
        entry_diagnostic(
            dir,
            &trusted,
            path,
            &format!("--root `{path}`"),
            "link or junction",
        );
    }
    entry_diagnostic(
        dir,
        "receipts/",
        "send",
        "--report file `receipts/`",
        "link or junction",
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&trusted, dir.join("alias.json")).unwrap();
        entry_diagnostic(
            dir,
            "alias.json",
            "send",
            "--report file `alias.json`",
            "link or junction",
        );
        fs::remove_file(dir.join("alias.json")).unwrap();
    }
    cli(
        dir,
        &[
            "verify-delivery",
            "--report",
            &trusted,
            "--root",
            album,
            "--reject-extra",
        ],
        0,
    );
    assert_eq!(inventory(dir), before);
}

#[cfg(unix)]
#[test]
fn report_fifo_and_denied_access_are_distinct_from_link_rejection() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = album();
    let dir = tmp.path();
    assert!(
        Command::new("mkfifo")
            .current_dir(dir)
            .arg("pipe.json")
            .status()
            .unwrap()
            .success()
    );
    entry_diagnostic(
        dir,
        "pipe.json",
        "received",
        "--report file `pipe.json`",
        "not a regular file",
    );
    let path = dir.join("audit.json");
    let permissions = fs::metadata(&path).unwrap().permissions();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&path).is_err() {
        entry_diagnostic(
            dir,
            "audit.json",
            "received",
            "--report file `audit.json`",
            "permission denied",
        );
    }
    fs::set_permissions(path, permissions).unwrap();
}

#[test]
fn higher_directory_aliases_keep_their_existing_os_resolution() {
    let tmp = album();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("real/reports")).unwrap();
    fs::rename(dir.join("received"), dir.join("real/images")).unwrap();
    fs::rename(dir.join("audit.json"), dir.join("real/reports/list.json")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("real", dir.join("alias")).unwrap();
    #[cfg(windows)]
    assert!(
        Command::new("cmd.exe")
            .current_dir(dir)
            .args(["/d", "/c", "mklink", "/J", "alias", "real"])
            .status()
            .unwrap()
            .success()
    );
    let before = inventory(dir);
    cli(
        dir,
        &[
            "verify-delivery",
            "--root",
            "alias/images/",
            "--report",
            "alias/reports/list.json",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(before, inventory(dir));
}

// A name the receiving volume treats as equivalent (case, ß/SS, ς/σ, ligatures)
// opens the listed file under another spelling. Only that exact file pairs with
// its row; another independent file with the same bytes stays extra.
fn rename_through(from: &Path, to: &Path) {
    let hold = from.with_file_name("rename-hold");
    fs::rename(from, &hold).unwrap();
    fs::rename(&hold, to).unwrap();
}

fn single_photo_album(folder: &str, leaf: &str) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = if folder.is_empty() {
        root.join("source")
    } else {
        root.join("source").join(folder)
    };
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join(format!("{leaf}.png")),
        generate_sample_png_bytes(80, 48).unwrap(),
    )
    .unwrap();
    cli(
        root,
        &[
            "batch",
            "-i",
            "source",
            "-o",
            "received",
            "--recursive",
            "--format",
            "jpeg",
            "--include-delivery",
            "--audit-report",
            "audit.json",
        ],
        0,
    );
    fs::remove_dir_all(root.join("source")).unwrap();
    dir
}

fn listed(root: &Path, relative: &str) -> PathBuf {
    root.join("received").join(relative)
}

#[test]
fn strict_pairs_an_equivalent_spelling_only_with_the_file_it_opened() {
    for (folder, leaf, new_folder, new_leaf) in [
        ("Straße", "Σ", "STRASSE", "ς"),
        ("", "Straße", "", "STRASSE"),
        ("", "oﬃce", "", "office"),
        ("a", "Photo", "A", "photo"),
    ] {
        let dir = single_photo_album(folder, leaf);
        let root = dir.path();
        let join = |folder: &str, leaf: &str| {
            if folder.is_empty() {
                format!("{leaf}.jpg")
            } else {
                format!("{folder}/{leaf}.jpg")
            }
        };
        let original = listed(root, &join(folder, leaf));
        let renamed = listed(root, &join(new_folder, new_leaf));
        let bytes = fs::read(&original).unwrap();
        if folder != new_folder {
            // Rename the folder, then the leaf inside it.
            rename_through(original.parent().unwrap(), renamed.parent().unwrap());
            rename_through(&renamed.with_file_name(format!("{leaf}.jpg")), &renamed);
        } else {
            rename_through(&original, &renamed);
        }
        let equivalent =
            original.is_file() && original.metadata().unwrap().len() as usize == bytes.len();
        let label = format!("{folder}/{leaf} -> {new_folder}/{new_leaf}");
        if !equivalent {
            // Case-sensitive or non-folding volume: the listed spelling is gone
            // and the renamed one is an unlisted file.
            let checked = strict_json(root, 1);
            assert_eq!(checked["counts"]["missing"], 1, "{label}");
            assert_eq!(checked["directory_check"]["extra_files"], 1, "{label}");
            continue;
        }
        let checked = strict_json(root, 0);
        assert_eq!(checked["counts"]["matched"], 1, "{label}");
        assert_eq!(checked["directory_check"]["extra_files"], 0, "{label}");
        // Same bytes, independent file: still extra, named by its own path.
        let twin = root.join("received").join("twin.jpg");
        fs::write(&twin, &bytes).unwrap();
        let checked = strict_json(root, 1);
        let issues = checked["directory_check"]["issues"].as_array().unwrap();
        assert_eq!(issues.len(), 1, "{label} {issues:?}");
        assert_eq!(issues[0]["relative_path"], "twin.jpg", "{label}");
        fs::remove_file(&twin).unwrap();
        // Changed bytes are a mismatch, never an extra under the new name.
        fs::write(&renamed, &bytes[..bytes.len() - 1]).unwrap();
        let checked = strict_json(root, 1);
        assert_eq!(checked["counts"]["mismatched"], 1, "{label}");
        assert_eq!(checked["directory_check"]["extra_files"], 0, "{label}");
        fs::write(&renamed, &bytes).unwrap();
        strict_json(root, 0);
        // Restoring the listed spelling still passes.
        rename_through(&renamed, &original);
        strict_json(root, 0);
    }
}

#[test]
fn two_rows_that_open_one_file_never_both_match_in_either_mode() {
    let dir = single_photo_album("", "Straße");
    let root = dir.path();
    if !listed(root, "STRASSE.jpg").is_file() {
        // A case-sensitive volume keeps two names apart, so this cannot occur.
        return;
    }
    let mut data = report(root);
    let mut second = data["items"][0].clone();
    second["id"] = json!("STRASSE.png");
    second["label"] = json!("STRASSE.png");
    second["filename"] = json!("STRASSE.jpg");
    second["output_relative_path"] = json!("STRASSE.jpg");
    data["items"].as_array_mut().unwrap().push(second);
    data["total_items"] = json!(2);
    data["passed"] = json!(data["passed"].as_u64().unwrap() * 2);
    data["total_bytes"] = json!(data["total_bytes"].as_u64().unwrap() * 2);
    data["delivery_counts"]["written"] = json!(2);
    store(root, &data);
    let before = inventory(root);
    let default = verify(root, 1);
    assert_eq!(default["counts"]["matched"], 0);
    assert_eq!(default["counts"]["unsafe_path"], 2);
    let checked = strict_json(root, 1);
    assert_eq!(checked["counts"]["matched"], 0);
    assert_eq!(checked["counts"]["unsafe_path"], 2);
    assert_eq!(checked["directory_check"]["extra_files"], 0);
    let text = strict(root, &["--issues-only"], 1);
    assert!(text.contains("path safety"), "{text}");
    assert_eq!(inventory(root), before);
}

#[test]
fn distinct_files_with_equal_bytes_each_need_their_own_row() {
    let dir = album();
    let root = dir.path();
    let bytes = fs::read(listed(root, "a/photo.jpg")).unwrap();
    fs::write(listed(root, "a/copy.jpg"), &bytes).unwrap();
    let checked = strict_json(root, 1);
    assert_eq!(checked["counts"]["matched"], 2);
    let issues = checked["directory_check"]["issues"].as_array().unwrap();
    // The album keeps its original PNGs as extras; only the copy is new.
    assert!(
        issues
            .iter()
            .any(|row| row["relative_path"] == "a/copy.jpg")
    );
    assert!(
        !issues
            .iter()
            .any(|row| row["relative_path"] == "a/photo.jpg")
    );
    fs::remove_file(listed(root, "a/copy.jpg")).unwrap();
    let without = strict_json(root, 1);
    assert_eq!(
        without["directory_check"]["issues"]
            .as_array()
            .unwrap()
            .len(),
        issues.len() - 1
    );
    fs::write(listed(root, "a/copy.jpg"), &bytes).unwrap();
    // The default mode keeps ignoring extras and stays one to one.
    assert_eq!(verify(root, 0)["counts"]["matched"], 2);
}

const SHARED_NOTE: &str = "Several listed paths opened the same file on this volume";

fn terminal(root: &Path, extra: &[&str], code: i32) -> String {
    let mut args = vec![
        "verify-delivery",
        "--report",
        "audit.json",
        "--root",
        "received",
    ];
    args.extend_from_slice(extra);
    let output = cli(root, &args, code);
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn shared_file_note_names_both_paths_once_in_every_terminal_mode() {
    let dir = single_photo_album("", "Straße");
    let root = dir.path();
    if !listed(root, "STRASSE.jpg").is_file() {
        // Volumes that keep both names apart cannot open one file twice.
        return;
    }
    let mut data = report(root);
    let mut second = data["items"][0].clone();
    second["id"] = json!("STRASSE.png");
    second["label"] = json!("STRASSE.png");
    second["filename"] = json!("STRASSE.jpg");
    second["output_relative_path"] = json!("STRASSE.jpg");
    data["items"].as_array_mut().unwrap().push(second);
    data["total_items"] = json!(2);
    data["passed"] = json!(data["passed"].as_u64().unwrap() * 2);
    data["total_bytes"] = json!(data["total_bytes"].as_u64().unwrap() * 2);
    data["delivery_counts"]["written"] = json!(2);
    store(root, &data);
    let before = inventory(root);
    for mode in [
        &[][..],
        &["--issues-only"],
        &["--reject-extra"],
        &["--reject-extra", "--issues-only"],
    ] {
        let text = terminal(root, mode, 1);
        assert_eq!(text.matches(SHARED_NOTE).count(), 1, "{mode:?}\n{text}");
        assert!(
            text.contains(r#"  "Straße.jpg" and "STRASSE.jpg" are one file here."#),
            "{mode:?}\n{text}"
        );
        // Each row keeps its own line and status.
        assert!(text.contains(r#"[unsafe_path] "Straße.jpg""#), "{text}");
        assert!(text.contains(r#"[unsafe_path] "STRASSE.jpg""#), "{text}");
        assert!(text.contains("updated trusted report"), "{text}");
        assert!(text.contains("Do not delete or overwrite"), "{text}");
    }
    // JSON stays per item, with no extra field.
    let json = verify(root, 1);
    assert_eq!(json["counts"]["unsafe_path"], 2);
    assert!(json.get("shared").is_none());
    assert!(!serde_json::to_string(&json).unwrap().contains(SHARED_NOTE));
    assert_eq!(inventory(root), before);
}

#[test]
fn shared_file_note_is_absent_for_links_equal_bytes_and_ordinary_failures() {
    let dir = album();
    let root = dir.path();
    let photo = listed(root, "a/photo.jpg");
    let bytes = fs::read(&photo).unwrap();
    // An independent copy with equal bytes is extra, never "one file".
    fs::write(listed(root, "a/copy.jpg"), &bytes).unwrap();
    for mode in [
        &[][..],
        &["--issues-only"],
        &["--reject-extra", "--issues-only"],
    ] {
        let code = if mode.contains(&"--reject-extra") {
            1
        } else {
            0
        };
        let text = terminal(root, mode, code);
        assert!(!text.contains(SHARED_NOTE), "{mode:?}\n{text}");
    }
    fs::remove_file(listed(root, "a/copy.jpg")).unwrap();
    // A hard link is rejected before any identity is compared.
    let held = root.join("held.jpg");
    fs::hard_link(&photo, &held).unwrap();
    for mode in [&[][..], &["--issues-only"]] {
        let text = terminal(root, mode, 1);
        assert!(text.contains(r#"[unsafe_path] "a/photo.jpg""#), "{text}");
        assert!(!text.contains(SHARED_NOTE), "{mode:?}\n{text}");
    }
    fs::remove_file(&held).unwrap();
    // A changed file is an ordinary mismatch.
    fs::write(&photo, &bytes[..bytes.len() - 1]).unwrap();
    let text = terminal(root, &["--issues-only"], 1);
    assert!(
        text.contains("[mismatch]") && !text.contains(SHARED_NOTE),
        "{text}"
    );
    fs::write(&photo, &bytes).unwrap();
    let text = terminal(root, &[], 0);
    assert!(!text.contains(SHARED_NOTE), "{text}");
}

#[cfg(unix)]
#[test]
fn shared_file_note_is_absent_for_a_symlinked_row() {
    let dir = album();
    let root = dir.path();
    let photo = listed(root, "a/photo.jpg");
    let moved = root.join("outside.jpg");
    fs::rename(&photo, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &photo).unwrap();
    for mode in [
        &[][..],
        &["--issues-only"],
        &["--reject-extra", "--issues-only"],
    ] {
        let text = terminal(root, mode, 1);
        assert!(text.contains(r#"[unsafe_path] "a/photo.jpg""#), "{text}");
        assert!(!text.contains(SHARED_NOTE), "{mode:?}\n{text}");
    }
}
