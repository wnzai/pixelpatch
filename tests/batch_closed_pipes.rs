use std::collections::BTreeMap;
use std::fs;
use std::io::pipe;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const ATTACHMENTS: &[&str] = &[
    "--audit-report",
    "audit.json",
    "--include-delivery",
    "--contact-sheet",
    "sheet.png",
];
const MODES: &[&[&str]] = &[&[], &["--issues-only"], &["--json"]];

fn album() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    image::RgbaImage::from_fn(32, 24, |x, y| {
        image::Rgba([(x * 7) as u8, (y * 11) as u8, 90, 255])
    })
    .save(root.path().join("src/a.png"))
    .unwrap();
    root
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let relative = entry.path().strip_prefix(root).unwrap().to_owned();
            (
                relative,
                entry
                    .file_type()
                    .is_file()
                    .then(|| fs::read(entry.path()).unwrap()),
            )
        })
        .collect()
}

fn closed_pipe() -> Stdio {
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    Stdio::from(writer)
}

fn batch(root: &Path, args: &[&str], mode: &[&str], pipes: (bool, bool), code: i32) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pixelpatch"));
    command
        .current_dir(root)
        .args(["batch", "-i", "src", "-o", "out"])
        .args(args)
        .args(mode);
    if pipes.0 {
        command.stdout(closed_pipe());
    }
    if pipes.1 {
        command.stderr(closed_pipe());
    }
    let output = command.output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{args:?} {mode:?} {pipes:?}: {output:?}"
    );
    if pipes.0 {
        assert!(output.stdout.is_empty());
    }
    if pipes.1 {
        assert!(output.stderr.is_empty());
    }
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains("panicked"),
        "{output:?}"
    );
    output
}

fn diagnostic(output: &Output, fragments: &[&str]) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    for fragment in fragments {
        assert!(
            stderr.contains(fragment),
            "missing {fragment:?} in {stderr}"
        );
    }
    assert!(!stderr.contains("pass --overwrite"), "{stderr}");
}

fn verify(root: &Path, expected: i32) {
    let output = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "verify-delivery",
            "--report",
            "audit.json",
            "--root",
            "out",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(expected), "{output:?}");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["all_matched"], expected == 0);
}

#[test]
fn success_publishes_identical_files_in_all_modes_with_closed_stdout() {
    for mode in MODES {
        let normal = album();
        let output = batch(normal.path(), ATTACHMENTS, mode, (false, false), 0);
        assert!(output.stderr.is_empty(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        if *mode == ["--json"] {
            let json: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            let report: serde_json::Value =
                serde_json::from_slice(&fs::read(normal.path().join("audit.json")).unwrap())
                    .unwrap();
            assert_eq!(json["audit"], report);
            assert_eq!(json["succeeded"], 1);
        } else {
            assert!(
                stdout.starts_with("Batch complete (images): 1 written"),
                "{stdout}"
            );
            assert!(stdout.contains("Audit report : audit.json"), "{stdout}");
            assert_eq!(stdout.contains("[PASS]"), mode.is_empty(), "{stdout}");
        }
        let expected = snapshot(normal.path());
        for (pipes, exit) in [((true, false), 1), ((false, true), 0), ((true, true), 1)] {
            let closed = album();
            let output = batch(closed.path(), ATTACHMENTS, mode, pipes, exit);
            if !pipes.1 {
                diagnostic(
                    &output,
                    &[
                        "writing batch output",
                        "1 image(s) written in out",
                        "0 processing failure(s)",
                        "Published audit report: audit.json",
                        "Published contact sheet: sheet.png",
                        "Inspect the published files",
                    ],
                );
            }
            assert_eq!(snapshot(closed.path()), expected);
            verify(closed.path(), 0);
        }
    }
}

#[test]
fn partial_publication_keeps_the_bad_input_reason_and_recovers_in_fresh_paths() {
    for mode in MODES {
        for pipes in [(true, false), (false, true), (true, true)] {
            let dir = album();
            let root = dir.path();
            fs::write(root.join("src/b.png"), b"broken image").unwrap();
            let output = batch(root, ATTACHMENTS, mode, pipes, 1);
            if !pipes.1 {
                diagnostic(
                    &output,
                    &[
                        "writing batch output",
                        "1 image(s) written in out",
                        "1 processing failure(s)",
                        "b.png",
                        "not a recognized image",
                        "fresh destinations",
                    ],
                );
            } else if !pipes.0 {
                assert!(!output.stdout.is_empty());
            }
            verify(root, 1);
            let first = snapshot(root);
            assert!(first.contains_key(Path::new("sheet.png")));
            assert_eq!(snapshot(&root.join("out")).len(), 1);
            fs::copy(root.join("src/a.png"), root.join("src/b.png")).unwrap();
            batch(
                root,
                &[
                    "--audit-report",
                    "retry.json",
                    "--include-delivery",
                    "--contact-sheet",
                    "retry.png",
                ],
                mode,
                (false, false),
                0,
            );
            for path in ["out/a.png", "audit.json", "sheet.png"] {
                assert_eq!(snapshot(root)[Path::new(path)], first[Path::new(path)]);
            }
            assert!(root.join("out/b.png").is_file());
        }
    }
}

#[test]
fn closed_stdout_reports_unreadable_kept_outputs_without_replacing_them() {
    for mode in MODES {
        let dir = album();
        let root = dir.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("out/a.png"), b"unreadable kept bytes").unwrap();
        let before = snapshot(root);
        let output = batch(root, &["--fail-on", "fail"], mode, (true, false), 1);
        diagnostic(
            &output,
            &[
                "writing batch output",
                "No new images or attachments were published",
                "1 existing image(s) kept",
                "cannot decode existing output",
                "a.png",
                "quality audit gate",
            ],
        );
        assert_eq!(snapshot(root), before);
    }
}

#[test]
fn attachments_only_under_strict_verification_keeps_existing_images() {
    for mode in MODES {
        let dir = album();
        let root = dir.path();
        batch(root, &[], &[], (false, false), 0);
        let before = snapshot(&root.join("out"));
        let mut args = vec!["--verify-existing"];
        args.extend_from_slice(ATTACHMENTS);
        let output = batch(root, &args, mode, (true, false), 1);
        diagnostic(
            &output,
            &[
                "writing batch output",
                "Only attachments were published",
                "no new images written",
                "1 existing image(s) verified",
                "Published audit report: audit.json",
                "Published contact sheet: sheet.png",
            ],
        );
        assert_eq!(snapshot(&root.join("out")), before);
        assert!(root.join("sheet.png").is_file());
        verify(root, 0);
    }
}

#[test]
fn quality_refusal_preserves_old_files_and_post_publication_gate_reports_new_files() {
    for mode in MODES {
        let dir = album();
        let root = dir.path();
        batch(root, ATTACHMENTS, &[], (false, false), 0);
        let before = snapshot(root);
        let mut args = ATTACHMENTS.to_vec();
        args.extend([
            "--overwrite",
            "--brightness",
            "0.1",
            "--min-width",
            "1000",
            "--fail-on",
            "fail",
        ]);
        args.push("--gate-before-publish");
        for pipes in [(true, false), (false, true), (true, true)] {
            let output = batch(root, &args, mode, pipes, 1);
            if !pipes.1 {
                diagnostic(
                    &output,
                    &[
                        "writing batch output",
                        "quality gate withheld 1 image(s)",
                        "no outputs published",
                        "quality audit gate triggered",
                        "1000",
                    ],
                );
            }
            assert_eq!(snapshot(root), before);
        }
        args.pop();
        let output = batch(root, &args, mode, (true, false), 1);
        diagnostic(
            &output,
            &[
                "writing batch output",
                "1 image(s) written in out",
                "quality audit gate",
                "1000",
                "Published audit report: audit.json",
            ],
        );
        let after = snapshot(root);
        assert_ne!(
            after[Path::new("out/a.png")],
            before[Path::new("out/a.png")]
        );
        assert_eq!(
            after.keys().collect::<Vec<_>>(),
            before.keys().collect::<Vec<_>>()
        );
        verify(root, 0);
    }
}

#[test]
fn strict_rollback_preserves_the_mismatch_and_all_prior_files() {
    for mode in MODES {
        let dir = album();
        let root = dir.path();
        fs::copy(root.join("src/a.png"), root.join("src/c.png")).unwrap();
        batch(root, &[], &[], (false, false), 0);
        let good = fs::read(root.join("out/c.png")).unwrap();
        fs::write(root.join("out/c.png"), b"stale").unwrap();
        fs::copy(root.join("src/a.png"), root.join("src/b.png")).unwrap();
        let before = snapshot(root);
        let mut args = vec!["--verify-existing"];
        args.extend_from_slice(ATTACHMENTS);
        for pipes in [(true, false), (false, true), (true, true)] {
            let output = batch(root, &args, mode, pipes, 1);
            if !pipes.1 {
                diagnostic(
                    &output,
                    &[
                        "writing batch output",
                        "rolled back 1 staged image(s)",
                        "output bytes differ",
                        "c.png",
                        "no outputs published",
                        "Keep --verify-existing",
                    ],
                );
            }
            assert_eq!(snapshot(root), before);
        }
        fs::write(root.join("out/c.png"), good).unwrap();
        batch(root, &args, mode, (false, false), 0);
        verify(root, 0);
        assert_eq!(snapshot(&root.join("out")).len(), 3);
    }
}

#[test]
fn incomplete_and_top_level_diagnostics_can_fail_without_defeating_protection() {
    let dir = album();
    let root = dir.path();
    let tx = root.join("out/.pixelpatch-ABC123");
    fs::create_dir_all(tx.join("old")).unwrap();
    fs::create_dir(tx.join("new")).unwrap();
    fs::write(tx.join("pixelpatch-transaction-v1"), b"preparingpublishing").unwrap();
    fs::write(tx.join("old/recovery"), b"old bytes").unwrap();
    let before = snapshot(root);
    let guarded = ["--fail-on-incomplete-publish"];
    for pipes in [(true, false), (false, true), (true, true)] {
        let output = batch(root, &guarded, &["--json"], pipes, 1);
        if !pipes.1 {
            diagnostic(
                &output,
                &[
                    "writing batch output",
                    "possible partial publication",
                    ".pixelpatch-ABC123",
                    "recover from trusted copies",
                    "before staging",
                    "no outputs published",
                ],
            );
        }
        if !pipes.0 {
            let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(json["error"], "incomplete_publish");
            assert_eq!(json["published"], false);
        }
        assert_eq!(snapshot(root), before);
    }
    // A warning without the guard cannot change the decision to publish.
    batch(root, ATTACHMENTS, &[], (false, true), 1);
    assert!(root.join("sheet.png").is_file());
    verify(root, 0);
    let after = snapshot(root);
    for (path, bytes) in before {
        assert_eq!(after[&path], bytes);
    }

    let missing = tempfile::tempdir().unwrap();
    for mode in MODES {
        for pipes in [(false, false), (true, false), (false, true), (true, true)] {
            let output = batch(missing.path(), ATTACHMENTS, mode, pipes, 1);
            assert!(output.stdout.is_empty());
            if !pipes.1 {
                diagnostic(&output, &["error:", "input directory does not exist"]);
                assert!(!String::from_utf8_lossy(&output.stderr).contains("writing batch output"));
            }
            assert!(snapshot(missing.path()).is_empty());
        }
    }
}
