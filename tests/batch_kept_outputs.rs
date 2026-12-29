//! Ordinary resume keeps existing outputs without comparing them with the
//! current recipe. The terminal must say so without recommending --overwrite,
//! while JSON, exit codes and writes stay unchanged.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use image::{Rgba, RgbaImage};

const KEPT: &str = "Kept 1 existing output(s) unchanged and not compared with this recipe. A passing audit does not show they match.";
const VERIFY: &str = "To compare, --verify-existing recomputes each image. On success it can still write missing images and attachments";

fn color_png(path: &Path) {
    let img = RgbaImage::from_fn(24, 16, |x, y| {
        Rgba([200, (x * 9) as u8, (y * 13) as u8, 255])
    });
    img.save(path).unwrap();
}

/// `src/a.png` and `src/b.png` are color. `out/a.png` is a stale color copy
/// from an earlier recipe and `out/b.png` is missing.
fn stale_album(root: &Path) -> Vec<u8> {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("out")).unwrap();
    color_png(&root.join("src/a.png"));
    color_png(&root.join("src/b.png"));
    fs::copy(root.join("src/a.png"), root.join("out/a.png")).unwrap();
    fs::read(root.join("out/a.png")).unwrap()
}

fn batch(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(["batch", "-i", "src", "-o", "out", "--grayscale"])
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

fn is_gray(path: &Path) -> bool {
    let img = image::open(path).unwrap().to_rgba8();
    img.pixels().all(|p| p[0] == p[1] && p[1] == p[2])
}

#[test]
fn stale_color_output_is_kept_and_reported_without_recommending_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let stale = stale_album(root);

    for extra in [&[][..], &["--issues-only"][..]] {
        let _ = fs::remove_file(root.join("out/b.png"));
        let result = batch(root, extra);
        let (stdout, stderr) = text(&result);
        assert_eq!(result.status.code(), Some(0), "{stdout}{stderr}");
        assert!(
            stdout
                .contains("1 written · 1 skipped (kept, not compared with this recipe) · 0 failed"),
            "{stdout}"
        );
        assert!(
            !stdout.contains("--overwrite") && !stderr.contains("--overwrite"),
            "{stdout}{stderr}"
        );
        assert!(stdout.contains("PASS (2 pass, 0 warn, 0 fail)"), "{stdout}");
        assert_eq!(stderr.matches(KEPT).count(), 1, "{stderr}");
        assert!(stderr.contains(&format!("{VERIFY}.")), "{stderr}");
        // The kept file is untouched and still color, the missing one is gray.
        assert_eq!(fs::read(root.join("out/a.png")).unwrap(), stale);
        assert!(!is_gray(&root.join("out/a.png")));
        assert!(is_gray(&root.join("out/b.png")));
    }
}

#[test]
fn note_names_only_requested_attachments_and_survives_gates() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    stale_album(root);

    let both = batch(
        root,
        &["--audit-report", "r.json", "--contact-sheet", "s.png"],
    );
    let (_, stderr) = text(&both);
    assert!(both.status.success(), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "{VERIFY}, so give it unused --audit-report and --contact-sheet paths."
        )),
        "{stderr}"
    );
    assert!(root.join("r.json").is_file() && root.join("s.png").is_file());

    fs::remove_file(root.join("out/b.png")).unwrap();
    let report = batch(root, &["--audit-report", "r2.json"]);
    let (_, stderr) = text(&report);
    assert!(
        stderr.contains(&format!(
            "{VERIFY}, so give it an unused --audit-report path."
        )),
        "{stderr}"
    );

    // After-publication gate: exit 1, the missing file is written, the note stays once.
    fs::remove_file(root.join("out/b.png")).unwrap();
    let gate = batch(
        root,
        &["--fail-on", "fail", "--min-width", "1000", "--issues-only"],
    );
    let (stdout, stderr) = text(&gate);
    assert_eq!(gate.status.code(), Some(1), "{stdout}{stderr}");
    assert!(root.join("out/b.png").is_file());
    assert_eq!(stderr.matches(KEPT).count(), 1, "{stderr}");

    // Gate before publication: nothing written, the note stays once.
    fs::remove_file(root.join("out/b.png")).unwrap();
    let held = batch(
        root,
        &[
            "--fail-on",
            "fail",
            "--min-width",
            "1000",
            "--gate-before-publish",
        ],
    );
    let (stdout, stderr) = text(&held);
    assert_eq!(held.status.code(), Some(1), "{stdout}{stderr}");
    assert!(!root.join("out/b.png").exists());
    assert_eq!(stderr.matches(KEPT).count(), 1, "{stderr}");
}

#[test]
fn mixed_failure_keeps_one_note_and_processing_error() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    stale_album(root);
    fs::write(root.join("src/z.png"), b"bad").unwrap();
    let result = batch(root, &["--issues-only"]);
    let (stdout, stderr) = text(&result);
    assert_eq!(result.status.code(), Some(1), "{stdout}{stderr}");
    // The CLI prints the input path with the platform separator.
    let failed = format!("  [FAIL] {} -> ", Path::new("src").join("z.png").display());
    assert_eq!(stderr.matches(&failed).count(), 1, "{stderr}");
    assert!(
        stderr.contains(&format!(
            "{failed}invalid parameter `input`: not a recognized image"
        )),
        "{stderr}"
    );
    assert_eq!(stderr.matches(KEPT).count(), 1, "{stderr}");
    assert!(root.join("out/b.png").is_file());
}

#[test]
fn verify_overwrite_json_and_fresh_runs_print_no_note() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let stale = stale_album(root);

    // Strict verification rolls back on the stale file and writes nothing.
    let strict = batch(root, &["--verify-existing"]);
    let (stdout, stderr) = text(&strict);
    assert_eq!(strict.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("Batch not published: 1 direct error(s), 1 rolled back, 0 verified"),
        "{stdout}"
    );
    assert!(!root.join("out/b.png").exists());
    assert_eq!(fs::read(root.join("out/a.png")).unwrap(), stale);
    assert!(!stderr.contains(KEPT), "{stderr}");

    // JSON keeps its shape and stderr stays quiet.
    let json = batch(root, &["--json"]);
    let (stdout, stderr) = text(&json);
    assert!(json.status.success(), "{stderr}");
    let data: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        (
            data["succeeded"].as_u64(),
            data["skipped"].as_u64(),
            data["failed"].as_u64()
        ),
        (Some(1), Some(1), Some(0))
    );
    assert!(data.get("verified_existing").is_none());
    assert!(stderr.is_empty(), "{stderr}");

    // A matching output verifies, and the missing file is filled with attachments.
    fs::remove_file(root.join("out/b.png")).unwrap();
    let fixed = batch(root, &["--overwrite"]);
    let (stdout, stderr) = text(&fixed);
    assert!(fixed.status.success(), "{stderr}");
    assert!(
        !stdout.contains("skipped") && !stderr.contains(KEPT),
        "{stdout}{stderr}"
    );
    fs::remove_file(root.join("out/b.png")).unwrap();
    let verified = batch(
        root,
        &[
            "--verify-existing",
            "--audit-report",
            "v.json",
            "--contact-sheet",
            "v.png",
        ],
    );
    let (stdout, stderr) = text(&verified);
    assert!(verified.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains("1 written · 1 skipped · 0 failed"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Verified 1 existing output(s) byte for byte"),
        "{stdout}"
    );
    assert!(!stderr.contains(KEPT), "{stderr}");
    assert!(
        root.join("out/b.png").is_file()
            && root.join("v.json").is_file()
            && root.join("v.png").is_file()
    );
}
