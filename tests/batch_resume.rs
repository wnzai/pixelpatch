use std::fs;
use std::path::Path;
use std::process::Command;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ColorType, ImageEncoder, Rgb, RgbImage};
use serde_json::Value;

fn run(root: &Path, args: &[&str], exit: i32, written: usize, skipped: usize) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "batch",
            "-i",
            "src",
            "-o",
            "out",
            "--brightness",
            "0.1",
            "--json",
        ])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let data: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(data["succeeded"], written);
    assert_eq!(data["skipped"], skipped);
    assert_eq!(data["failed"], 0);
    data["audit"].clone()
}

fn growth_inputs(root: &Path) {
    fs::create_dir(root.join("src")).unwrap();
    // The repeating RGB pattern compresses well without PNG row filters.
    for i in 0..2 {
        let img = RgbImage::from_fn(640, 480, |x, y| {
            Rgb([0, 1, 2].map(|c| (x * 7 + y * 5 + i + c * 62) as u8))
        });
        let file = fs::File::create(root.join(format!("src/00{i}.png"))).unwrap();
        PngEncoder::new_with_quality(file, CompressionType::Best, FilterType::NoFilter)
            .write_image(&img, 640, 480, ColorType::Rgb8.into())
            .unwrap();
    }
}

#[test]
fn growth_gate_matches_first_run_on_full_and_partial_resume() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    growth_inputs(root);
    let first = run(
        root,
        &[
            "--fail-on",
            "warn",
            "--audit-report",
            "first.json",
            "--contact-sheet",
            "first.png",
        ],
        1,
        2,
        0,
    );
    assert_eq!(first["overall_status"], "warn");
    for item in first["items"].as_array().unwrap() {
        assert_eq!(item["findings"][0]["code"], "size_growth");
        assert_eq!(item["upscale_ratio"], 1.0);
    }
    let read = |path: &str| fs::read(root.join(path)).unwrap();
    let original = read("out/000.png");
    let report = read("first.json");
    let sheet = read("first.png");
    let retry = run(
        root,
        &[
            "--fail-on",
            "warn",
            "--audit-report",
            "retry.json",
            "--contact-sheet",
            "retry.png",
        ],
        1,
        0,
        2,
    );
    assert_eq!(retry, first);
    assert_eq!(read("retry.json"), report);
    assert_eq!(read("retry.png"), sheet);
    fs::remove_file(root.join("out/001.png")).unwrap();
    assert_eq!(run(root, &["--fail-on", "warn"], 1, 1, 1), first);
    assert_eq!(run(root, &["--fail-on", "warn"], 1, 0, 2), first);
    assert_eq!(run(root, &[], 0, 0, 2), first);
    assert_eq!(read("out/000.png"), original);
    assert_eq!(read("first.json"), report);
    assert_eq!(read("first.png"), sheet);
}

#[test]
fn mixed_batch_and_absolute_gates_keep_their_severity() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    growth_inputs(root);
    let ordinary = pixelpatch::fixture::generate_sample_png_bytes(320, 240).unwrap();
    fs::write(root.join("src/001.png"), ordinary).unwrap();
    let first = run(root, &["--fail-on", "warn"], 1, 2, 0);
    assert_eq!(first["items"][0]["status"], "warn");
    assert_eq!(first["items"][1]["status"], "pass");
    assert_eq!(run(root, &["--fail-on", "fail"], 0, 0, 2), first);
    fs::remove_file(root.join("out/001.png")).unwrap();
    assert_eq!(run(root, &["--fail-on", "warn"], 1, 1, 1), first);
    let strict = run(root, &["--min-width", "4000", "--fail-on", "fail"], 1, 0, 2);
    assert_eq!(strict["failed"], 2);
    assert_eq!(strict["overall_status"], "fail");
    fs::remove_file(root.join("src/000.png")).unwrap();
    assert_eq!(
        run(root, &["--fail-on", "warn"], 0, 0, 1)["overall_status"],
        "pass"
    );
}

#[test]
fn mixed_sheet_compacts_around_corrupt_outputs_and_keeps_their_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&out).unwrap();
    for i in 0..6 {
        let name = format!("{i}.png");
        let bytes = pixelpatch::fixture::generate_sample_png_bytes(80 + i, 64).unwrap();
        fs::write(src.join(&name), &bytes).unwrap();
        if i != 4 {
            fs::write(
                out.join(&name),
                if i == 1 { &bytes[..] } else { b"bad output" },
            )
            .unwrap();
        }
    }
    let audit = run(root, &["--contact-sheet", "sheet.png"], 0, 1, 5);
    assert_eq!(audit["failed"], 4);
    let images = ["1.png", "4.png"].map(|name| image::open(out.join(name)).unwrap().into_rgba8());
    let options = pixelpatch::contact_sheet::ContactSheetOptions::for_batch(2);
    let expected = pixelpatch::contact_sheet::build_contact_sheet(&images, &options).unwrap();
    assert_eq!(
        fs::read(root.join("sheet.png")).unwrap(),
        expected.encoded_png
    );
    for name in ["0.png", "2.png", "3.png", "5.png"] {
        assert_eq!(fs::read(out.join(name)).unwrap(), b"bad output");
    }
    assert_eq!(run(root, &["--contact-sheet", "retry.png"], 0, 0, 6), audit);
    assert_eq!(
        fs::read(root.join("retry.png")).unwrap(),
        expected.encoded_png
    );
}

#[test]
fn unreadable_pairs_fail_the_audit_but_count_as_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    growth_inputs(root);
    run(root, &[], 0, 2, 0);
    let source = root.join("src/000.png");
    let output = root.join("out/001.png");
    let bytes = fs::read(&source).unwrap();
    // A valid header alone must not make a truncated source pass.
    fs::write(&source, &bytes[..40]).unwrap();
    fs::write(&output, b"bad output").unwrap();
    let audit = run(root, &["--contact-sheet", "sheet.png"], 0, 0, 2);
    assert_eq!(audit["failed"], 2);
    let input_failure = &audit["items"][0]["findings"][0];
    assert_eq!(input_failure["code"], "source_comparison_failed");
    assert!(
        input_failure["message"]
            .as_str()
            .unwrap()
            .contains("000.png")
    );
    let output_failure = &audit["items"][1]["findings"][0];
    assert_eq!(output_failure["code"], "processing_failed");
    assert!(
        output_failure["message"]
            .as_str()
            .unwrap()
            .contains("existing output")
    );
    assert_eq!(run(root, &["--fail-on", "warn"], 1, 0, 2), audit);
    assert_eq!(run(root, &["--fail-on", "fail"], 1, 0, 2), audit);
    assert_eq!(fs::read(source).unwrap(), &bytes[..40]);
    assert_eq!(fs::read(output).unwrap(), b"bad output");
}

#[test]
fn resumed_content_scale_accounts_for_crop_padding_and_budget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    let bytes = pixelpatch::fixture::generate_sample_png_bytes(320, 240).unwrap();
    fs::write(root.join("src/image.png"), bytes).unwrap();
    for operations in [
        r#"[{"op":"center_crop","aspect_w":1,"aspect_h":1},{"op":"resize","width":320,"height":240,"fit":"exact"}]"#,
        r#"[{"op":"resize","width":320,"height":320,"fit":"cover"}]"#,
        r#"[{"op":"pad_square","size":360,"padding_percent":10}]"#,
        r#"[{"op":"crop","x":0,"y":0,"width":160,"height":120},{"op":"resize","width":320}]"#,
    ] {
        fs::write(root.join("recipe.json"), format!(
            r#"{{"version":1,"name":"geometry","strip_metadata":true,"operations":{operations}}}"#
        )).unwrap();
        for budget in [false, true] {
            let mut args = vec!["--recipe", "recipe.json"];
            if budget {
                args.extend(["--target-kb", "40"]);
            }
            let first = run(root, &args, 0, 1, 0);
            assert_eq!(run(root, &args, 0, 0, 1), first);
            fs::remove_file(root.join("out/image.png")).unwrap();
        }
    }
}

#[test]
fn verified_warning_gate_reports_published_sheet_in_json_and_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    growth_inputs(root);
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args([
                "batch",
                "-i",
                "src",
                "-o",
                "out",
                "--brightness",
                "0.1",
                "--verify-existing",
                "--fail-on",
                "warn",
            ])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("quality audit gate"));
        result.stdout
    };
    let json = run(&[
        "--json",
        "--contact-sheet",
        "first.png",
        "--audit-report",
        "first.json",
    ]);
    let data: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(data["failed"], 0);
    assert_eq!(data["audit"]["warned"], 2);
    assert_eq!(data["contact_sheet"], "first.png");
    assert_eq!(data["contact_sheet_tiles"], 2);
    let human = run(&[
        "--contact-sheet",
        "retry.png",
        "--audit-report",
        "retry.json",
    ]);
    let text = String::from_utf8(human).unwrap();
    assert!(text.contains("Contact sheet: retry.png (2 tiles)"));
    assert!(text.contains("Audit report : retry.json"));
    for ext in ["png", "json"] {
        assert_eq!(
            fs::read(root.join(format!("first.{ext}"))).unwrap(),
            fs::read(root.join(format!("retry.{ext}"))).unwrap()
        );
    }
}

#[test]
fn resume_probes_content_and_keeps_decoder_diagnostics_and_publication_rules() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&out).unwrap();
    let png = pixelpatch::fixture::generate_sample_png_bytes(120, 90).unwrap();
    let mut brand = [0u8; 68];
    brand[..4].copy_from_slice(&68u32.to_be_bytes());
    brand[4..12].copy_from_slice(b"ftypheic");
    brand[60..64].copy_from_slice(b"avif");
    brand[64..68].copy_from_slice(b"heic");
    let mut late = brand;
    late[60..64].fill(0);
    late[64..68].copy_from_slice(b"avif");
    let samples = [
        ("a.png", b"".as_slice(), "image file is empty"),
        ("b.png", b"invalid", "not a recognized image"),
        ("c.png", &brand, "AVIF images are not supported"),
        ("d.png", &late, "HEIC/HEIF images are not supported"),
        ("e.png", &png[..40], "image decode/encode error"),
    ];
    for (name, old, _) in samples {
        fs::write(src.join(name), &png).unwrap();
        fs::write(out.join(name), old).unwrap();
    }
    // A valid PNG in a JPEG-named destination needs the entire body for
    // decoding, size accounting and inclusion in the contact sheet.
    fs::write(src.join("f.jpg"), &png).unwrap();
    fs::write(out.join("f.jpg"), &png).unwrap();
    fs::write(src.join("g.png"), &png).unwrap();
    let aux = [
        "--contact-sheet",
        "sheet.png",
        "--audit-report",
        "report.json",
    ];
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "batch",
            "-i",
            "src",
            "-o",
            "out",
            "--brightness",
            "0.1",
            "--json",
            "--fail-on",
            "fail",
            "--gate-before-publish",
        ])
        .args(aux)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let withheld: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(withheld["error"], "quality_gate");
    assert_eq!(withheld["not_published"], 1);
    assert_eq!(withheld["skipped"], 6);
    assert_eq!(withheld["failed"], 0);
    assert!(
        !out.join("g.png").exists()
            && !root.join("sheet.png").exists()
            && !root.join("report.json").exists()
    );
    assert_eq!(fs::read_dir(&out).unwrap().count(), 6);

    let audit = run(
        root,
        &[
            "--fail-on",
            "fail",
            "--contact-sheet",
            "sheet.png",
            "--audit-report",
            "report.json",
        ],
        1,
        1,
        6,
    );
    assert_eq!(audit, withheld["audit"]);
    assert_eq!(audit["failed"], samples.len());
    for (index, (name, bytes, reason)) in samples.iter().enumerate() {
        let finding = &audit["items"][index]["findings"][0];
        let message = finding["message"].as_str().unwrap().replace('\\', "/");
        assert_eq!(finding["code"], "processing_failed");
        assert!(
            message.contains(&format!("cannot decode existing output `out/{name}`")),
            "{message}"
        );
        assert!(message.contains(reason), "{message}");
        assert_eq!(fs::read(out.join(name)).unwrap(), *bytes);
        assert_eq!(fs::read(src.join(name)).unwrap(), png);
    }
    let disguised = &audit["items"][5];
    assert_eq!(disguised["format"], "png");
    assert_eq!(disguised["bytes"], png.len());
    assert_eq!(fs::read(out.join("f.jpg")).unwrap(), png);
    assert!(out.join("g.png").is_file() && root.join("report.json").is_file());
    let tiles = ["f.jpg", "g.png"].map(|name| {
        image::load_from_memory(&fs::read(out.join(name)).unwrap())
            .unwrap()
            .into_rgba8()
    });
    let options = pixelpatch::contact_sheet::ContactSheetOptions::for_batch(2);
    let sheet = pixelpatch::contact_sheet::build_contact_sheet(&tiles, &options).unwrap();
    assert_eq!(fs::read(root.join("sheet.png")).unwrap(), sheet.encoded_png);
}
