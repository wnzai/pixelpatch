use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
        "trusted", "offline", "--report", "--root", "--json", "Exit 0", "Exit 1", "Exit 2",
        "ignored", "quality",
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
