use std::process::Command;

use pixelpatch::batch::{BatchOptions, run_batch};
use pixelpatch::contact_sheet::{ContactSheetOptions, build_contact_sheet};
use pixelpatch::export_pack::{find_export_template, render_export_pack};
use pixelpatch::fixture::{
    generate_alpha_fixture, generate_sample_photo, generate_sample_png_bytes,
};
use pixelpatch::intent::{SuggestionSource, suggest_recipe_offline};
use pixelpatch::ops::{
    EncodeOptions, OutputFormat, apply_operation, decode_rgba, encode_image, process_bytes,
};
use pixelpatch::recipe::{Operation, Recipe, ResizeFit, find_preset};

#[test]
fn recipe_json_roundtrip_and_validation() {
    let raw = r#"{
        "version": 1,
        "name": "Test Pipeline",
        "strip_metadata": true,
        "operations": [
            { "op": "auto_level", "clip_percent": 1.0 },
            { "op": "exposure", "stops": 0.35 },
            { "op": "contrast", "amount": 0.12 },
            { "op": "sharpen", "amount": 0.4, "radius": 1.2 },
            { "op": "resize", "width": 320, "height": 240, "fit": "contain" }
        ]
    }"#;

    let recipe = Recipe::from_json_str(raw).expect("valid recipe should parse");
    assert_eq!(recipe.operations.len(), 5);
    assert!(recipe.strip_metadata);

    let reserialized = recipe.to_json_pretty().expect("serialize");
    let reparsed = Recipe::from_json_str(&reserialized).expect("reparse");
    assert_eq!(recipe, reparsed);

    // Out-of-range exposure should fail validation cleanly.
    let bad = r#"{"version":1,"operations":[{"op":"exposure","stops":9.0}]}"#;
    assert!(Recipe::from_json_str(bad).is_err());
}

#[test]
fn alpha_channel_is_preserved_across_pixel_transforms() {
    let src = generate_alpha_fixture(64, 64);

    let ops = vec![
        Operation::Exposure { stops: 0.4 },
        Operation::Brightness { delta: 0.05 },
        Operation::Contrast { amount: 0.18 },
        Operation::Saturation { amount: 0.25 },
        Operation::Temperature { shift: 0.2 },
        Operation::Sharpen {
            amount: 0.6,
            radius: 1.0,
        },
        Operation::AutoLevel { clip_percent: 1.0 },
        Operation::Grayscale,
    ];

    for op in ops {
        let out = apply_operation(&src, &op).expect("transform should succeed");
        assert_eq!(out.dimensions(), src.dimensions());
        // Top-left transparent quadrant stays alpha=0.
        assert_eq!(out.get_pixel(2, 2).0[3], 0, "failed for op {:?}", op);
        // Bottom-right semi-transparent quadrant stays alpha=128.
        assert_eq!(out.get_pixel(60, 60).0[3], 128, "failed for op {:?}", op);
        // Center stays opaque alpha=255.
        assert_eq!(out.get_pixel(32, 32).0[3], 255, "failed for op {:?}", op);
    }

    // PNG encode/decode preserves alpha and reports alpha_preserved = true.
    let (png_bytes, _) = encode_image(&src, EncodeOptions::default()).unwrap();
    let recipe = Recipe::new("Alpha Test", vec![Operation::Exposure { stops: 0.2 }]);
    let processed = process_bytes(&png_bytes, &recipe, EncodeOptions::default()).unwrap();
    assert!(processed.report.before.has_alpha);
    assert!(processed.report.after.has_alpha);
    assert!(processed.report.alpha_preserved);
}

#[test]
fn deterministic_transforms_produce_expected_tonal_and_geometry_changes() {
    let src = generate_sample_photo(200, 140);
    let (png_bytes, _) = encode_image(&src, EncodeOptions::default()).unwrap();

    // Exposure lift increases mean luminance.
    let bright_recipe = Recipe::new("Brighten", vec![Operation::Exposure { stops: 0.6 }]);
    let bright = process_bytes(&png_bytes, &bright_recipe, EncodeOptions::default()).unwrap();
    assert!(bright.report.after.mean_luminance > bright.report.before.mean_luminance);

    // Grayscale drives saturation to zero.
    let gray_recipe = Recipe::new("Gray", vec![Operation::Grayscale]);
    let gray = process_bytes(&png_bytes, &gray_recipe, EncodeOptions::default()).unwrap();
    assert!(gray.report.after.mean_saturation < 0.001);

    // CenterCrop 1:1 + Resize 100x100 Cover produces exact 100x100 output.
    let avatar_recipe = Recipe::new(
        "Avatar",
        vec![
            Operation::CenterCrop {
                aspect_w: 1,
                aspect_h: 1,
            },
            Operation::Resize {
                width: Some(100),
                height: Some(100),
                fit: ResizeFit::Cover,
            },
        ],
    );
    let avatar = process_bytes(&png_bytes, &avatar_recipe, EncodeOptions::default()).unwrap();
    assert_eq!(
        (avatar.report.after.width, avatar.report.after.height),
        (100, 100)
    );
    assert!(!avatar.report.comparison.same_dimensions);

    // Identical determinism check: running the same pipeline twice produces bit-identical bytes.
    let preset = find_preset("clean-product").unwrap().recipe;
    let run1 = process_bytes(&png_bytes, &preset, EncodeOptions::default()).unwrap();
    let run2 = process_bytes(&png_bytes, &preset, EncodeOptions::default()).unwrap();
    assert_eq!(run1.encoded, run2.encoded);
}

#[test]
fn metadata_chunk_is_stripped_by_default() {
    // Take a valid PNG and inject a custom tEXt chunk (simulating metadata) before IEND.
    let mut png = generate_sample_png_bytes(64, 64).unwrap();
    let iend_len = 12;
    let iend = png.split_off(png.len() - iend_len);

    let text_payload = b"Comment\0GPS=37.7749,-122.4194;Camera=Secret";
    let chunk_type = *b"tEXt";
    let mut crc_input = Vec::new();
    crc_input.extend_from_slice(&chunk_type);
    crc_input.extend_from_slice(text_payload);
    let crc = crc32_ieee(&crc_input);

    png.extend_from_slice(&(text_payload.len() as u32).to_be_bytes());
    png.extend_from_slice(&chunk_type);
    png.extend_from_slice(text_payload);
    png.extend_from_slice(&crc.to_be_bytes());
    png.extend_from_slice(&iend);

    assert!(png.windows(4).any(|w| w == b"tEXt"));

    let strip_recipe = Recipe::default(); // strip_metadata = true
    let cleaned = process_bytes(&png, &strip_recipe, EncodeOptions::default()).unwrap();
    assert!(cleaned.report.metadata_stripped);
    assert!(!cleaned.encoded.windows(4).any(|w| w == b"tEXt"));
    assert!(!cleaned.encoded.windows(3).any(|w| w == b"GPS"));
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn offline_intent_parser_handles_common_intents() {
    let s1 = suggest_recipe_offline("clean product photo and resize to 1200x800");
    assert_eq!(s1.source, SuggestionSource::OfflineRules);
    assert_eq!(s1.status, "suggested_not_applied");
    assert!(
        s1.matched_intents
            .iter()
            .any(|m| m == "clean_product_photo")
    );
    assert!(s1.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(1200),
            height: Some(800),
            ..
        }
    )));

    let s2 = suggest_recipe_offline("social avatar warm slightly sharpen");
    assert!(s2.matched_intents.iter().any(|m| m == "social_avatar"));
    assert!(s2.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::CenterCrop {
            aspect_w: 1,
            aspect_h: 1
        }
    )));
    assert!(
        s2.recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Temperature { shift } if *shift > 0.0))
    );

    let s3 = suggest_recipe_offline("black and white high contrast");
    assert!(
        s3.recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Grayscale))
    );
    assert!(
        s3.recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Contrast { amount } if *amount > 0.0))
    );
}

#[test]
fn offline_intent_parser_handles_chinese_keywords_and_mixed_prompts() {
    // Regression test for Chinese product-photo repair prompt.
    let product = suggest_recipe_offline("清理产品图，提亮，稍微锐化，导出 1200px");
    assert_eq!(product.source, SuggestionSource::OfflineRules);
    assert_eq!(product.status, "suggested_not_applied");
    assert!(
        product
            .matched_intents
            .iter()
            .any(|m| m == "clean_product_photo")
    );
    assert!(product.matched_intents.iter().any(|m| m == "brighten"));
    assert!(product.matched_intents.iter().any(|m| m == "sharpen"));
    assert!(product.matched_intents.iter().any(|m| m == "resize"));
    assert!(product.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(1200),
            height: Some(1200),
            ..
        }
    )));
    assert!(
        product
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::AutoLevel { .. }))
    );
    assert!(
        product
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Exposure { stops } if *stops > 0.0))
    );
    assert!(
        product
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Sharpen { amount, .. } if *amount > 0.0))
    );

    // 亮度 / 降低亮度 disambiguation.
    let brighter = suggest_recipe_offline("提高亮度一点");
    assert!(brighter.matched_intents.iter().any(|m| m == "brighten"));
    assert!(
        brighter
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Exposure { stops } if *stops > 0.0))
    );

    let darker = suggest_recipe_offline("降低亮度");
    assert!(darker.matched_intents.iter().any(|m| m == "darken"));
    assert!(
        darker
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Exposure { stops } if *stops < 0.0))
    );

    // 黑白 + 去元数据.
    let mono = suggest_recipe_offline("黑白高对比，去元数据");
    assert!(mono.matched_intents.iter().any(|m| m == "grayscale"));
    assert!(mono.matched_intents.iter().any(|m| m == "strip_metadata"));
    assert!(mono.recipe.strip_metadata);
    assert!(
        mono.recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Grayscale))
    );

    // 清理元数据 must not falsely trigger clean_product_photo.
    let meta_only = suggest_recipe_offline("清理元数据");
    assert!(
        meta_only
            .matched_intents
            .iter()
            .any(|m| m == "strip_metadata")
    );
    assert!(
        !meta_only
            .matched_intents
            .iter()
            .any(|m| m == "clean_product_photo")
    );
    assert!(meta_only.recipe.operations.is_empty());

    // 暖色 / 冷色 / 头像.
    let warm_avatar = suggest_recipe_offline("头像，暖色，锐化");
    assert!(
        warm_avatar
            .matched_intents
            .iter()
            .any(|m| m == "social_avatar")
    );
    assert!(warm_avatar.matched_intents.iter().any(|m| m == "warm"));
    assert!(warm_avatar.matched_intents.iter().any(|m| m == "sharpen"));
    assert!(warm_avatar.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::CenterCrop {
            aspect_w: 1,
            aspect_h: 1
        }
    )));
    assert!(
        warm_avatar
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Temperature { shift } if *shift > 0.0))
    );

    let cool = suggest_recipe_offline("冷色，清理，导出800x600");
    assert!(cool.matched_intents.iter().any(|m| m == "cool"));
    assert!(
        cool.matched_intents
            .iter()
            .any(|m| m == "clean_product_photo")
    );
    assert!(
        cool.recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Temperature { shift } if *shift < 0.0))
    );
    assert!(cool.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(800),
            height: Some(600),
            ..
        }
    )));
}

#[test]
fn batch_folder_mode_processes_images_and_guards_in_place_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let in_dir = tmp.path().join("in");
    let out_dir = tmp.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();

    let sample = generate_sample_png_bytes(96, 72).unwrap();
    std::fs::write(in_dir.join("a.png"), &sample).unwrap();
    std::fs::write(in_dir.join("b.png"), &sample).unwrap();
    std::fs::write(in_dir.join("notes.txt"), b"ignore me").unwrap();

    let recipe = find_preset("brighten-lift").unwrap().recipe;

    // Same input/output dir without overwrite must error safely.
    let conflict = run_batch(
        &BatchOptions {
            input_dir: in_dir.clone(),
            output_dir: in_dir.clone(),
            recursive: false,
            overwrite: false,
            format_override: None,
            jpeg_quality: 90,
            contact_sheet: None,
        },
        &recipe,
    );
    assert!(conflict.is_err());

    // Valid batch run processes only the 2 images and writes contact sheet when requested.
    let sheet_path = tmp.path().join("batch-sheet.png");
    let summary = run_batch(
        &BatchOptions {
            input_dir: in_dir.clone(),
            output_dir: out_dir.clone(),
            recursive: false,
            overwrite: false,
            format_override: Some(OutputFormat::Webp),
            jpeg_quality: 90,
            contact_sheet: Some(sheet_path.clone()),
        },
        &recipe,
    )
    .unwrap();

    assert_eq!(summary.total_files, 2);
    assert_eq!(summary.succeeded, 2);
    assert_eq!(summary.failed, 0);
    assert!(out_dir.join("a.webp").exists());
    assert!(out_dir.join("b.webp").exists());
    assert!(sheet_path.exists());
    assert!(summary.contact_sheet.is_some());
}

#[test]
fn cli_binary_smoke_sample_apply_suggest_and_batch() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let sample_path = tmp.path().join("sample.png");
    let out_path = tmp.path().join("repaired.png");
    let recipe_path = tmp.path().join("recipe.json");

    // 1. Generate deterministic sample.
    let st = Command::new(bin)
        .args([
            "sample",
            "--output",
            sample_path.to_str().unwrap(),
            "--width",
            "128",
            "--height",
            "96",
        ])
        .status()
        .expect("run sample");
    assert!(st.success());
    assert!(sample_path.exists());

    // 2. Suggest recipe offline and save to JSON.
    let out = Command::new(bin)
        .args([
            "suggest",
            "--prompt",
            "brighten and sharpen 96x96",
            "--output",
            recipe_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run suggest");
    assert!(out.status.success());
    assert!(recipe_path.exists());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("suggested_not_applied"));

    // 3. Apply saved recipe via CLI and check JSON report.
    let apply = Command::new(bin)
        .args([
            "apply",
            "--input",
            sample_path.to_str().unwrap(),
            "--output",
            out_path.to_str().unwrap(),
            "--recipe",
            recipe_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run apply");
    assert!(apply.status.success());
    assert!(out_path.exists());
    let report: serde_json::Value = serde_json::from_slice(&apply.stdout).unwrap();
    assert_eq!(report["metadata_stripped"], true);
    assert_eq!(report["after"]["width"], 96);

    // 4. Verify `version --json` and `doctor --json` commands.
    let ver = Command::new(bin)
        .args(["version", "--json"])
        .output()
        .expect("run version --json");
    assert!(ver.status.success());
    let ver_json: serde_json::Value = serde_json::from_slice(&ver.stdout).unwrap();
    assert_eq!(ver_json["name"], "pixelpatch");
    assert_eq!(ver_json["local_only_pixels"], true);

    let doc = Command::new(bin)
        .args(["doctor", "--json"])
        .output()
        .expect("run doctor --json");
    assert!(doc.status.success());
    let doc_json: serde_json::Value = serde_json::from_slice(&doc.stdout).unwrap();
    assert_eq!(doc_json["engine_self_test_ok"], true);
    assert_eq!(doc_json["name"], "pixelpatch");
}

#[test]
fn sample_command_honors_exact_dimensions_and_rejects_out_of_range() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let sample_64x48 = tmp.path().join("sample-64x48.png");

    // Regression test: 64x48 must produce exact 64x48 (not silently clamped to 64x64).
    let out = Command::new(bin)
        .args([
            "sample",
            "--output",
            sample_64x48.to_str().unwrap(),
            "--width",
            "64",
            "--height",
            "48",
        ])
        .output()
        .expect("run sample 64x48");
    assert!(out.status.success());
    let bytes = std::fs::read(&sample_64x48).unwrap();
    let (img, _) = decode_rgba(&bytes).unwrap();
    assert_eq!(img.dimensions(), (64, 48));

    // Invalid dimension (< 16) must fail cleanly instead of mutating output size.
    let bad = Command::new(bin)
        .args([
            "sample",
            "--output",
            tmp.path().join("bad.png").to_str().unwrap(),
            "--width",
            "8",
            "--height",
            "48",
        ])
        .output()
        .expect("run sample invalid");
    assert!(!bad.status.success());
}

#[test]
fn pad_square_marketplace_document_presets_and_export_pack() {
    let sample = generate_sample_png_bytes(160, 100).unwrap();

    // Marketplace square preset produces exact 1080x1080 with crisp white corner padding.
    let mkt = find_preset("marketplace-square").expect("marketplace-square preset exists");
    let mkt_out = process_bytes(&sample, &mkt.recipe, EncodeOptions::default()).unwrap();
    assert_eq!(
        (mkt_out.report.after.width, mkt_out.report.after.height),
        (1080, 1080)
    );
    assert_eq!(mkt_out.image.get_pixel(4, 4).0, [255, 255, 255, 255]);

    // Document scan preset outputs monochrome high-contrast image.
    let doc = find_preset("document-scan").expect("document-scan preset exists");
    let doc_out = process_bytes(&sample, &doc.recipe, EncodeOptions::default()).unwrap();
    assert!(doc_out.report.after.mean_saturation < 0.001);

    // Offline intents map both EN and Chinese phrases for marketplace square & document scan.
    let s_mkt = suggest_recipe_offline("电商白底方图");
    assert!(
        s_mkt
            .matched_intents
            .iter()
            .any(|m| m == "marketplace_square")
    );
    assert!(
        s_mkt
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::PadSquare { size: 1080, .. }))
    );

    let s_doc = suggest_recipe_offline("文档扫描件");
    assert!(s_doc.matched_intents.iter().any(|m| m == "document_scan"));
    assert!(
        s_doc
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Grayscale))
    );

    // Transparent pad_square preserves alpha.
    let alpha_src = generate_alpha_fixture(80, 50);
    let padded_alpha = apply_operation(
        &alpha_src,
        &Operation::PadSquare {
            size: 120,
            padding_percent: 10.0,
            background: [0, 0, 0, 0],
        },
    )
    .unwrap();
    assert_eq!(padded_alpha.dimensions(), (120, 120));
    assert_eq!(padded_alpha.get_pixel(2, 2).0[3], 0);

    // Export pack renders all 3 ecommerce variants + deterministic contact sheet PNG.
    let tpl = find_export_template("ecommerce-pack").unwrap();
    let pack = render_export_pack(&sample, "mug", &Recipe::default(), &tpl, true).unwrap();
    assert_eq!(pack.variants.len(), 3);
    let sheet_bytes = pack
        .contact_sheet_png
        .expect("contact sheet should be generated");
    assert_eq!(&sheet_bytes[..8], b"\x89PNG\r\n\x1a\n");

    // Empty contact sheet input returns a clean error.
    assert!(build_contact_sheet(&[], &ContactSheetOptions::default()).is_err());

    // CLI export-pack & contact-sheet smoke test.
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let in_file = tmp.path().join("product.png");
    let pack_dir = tmp.path().join("pack");
    let pack_sheet = tmp.path().join("pack-sheet.png");
    std::fs::write(&in_file, &sample).unwrap();

    let ep = Command::new(bin)
        .args([
            "export-pack",
            "--input",
            in_file.to_str().unwrap(),
            "--output-dir",
            pack_dir.to_str().unwrap(),
            "--template",
            "ecommerce-pack",
            "--preset",
            "clean-product",
            "--contact-sheet",
            pack_sheet.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run export-pack");
    assert!(ep.status.success());
    let ep_json: serde_json::Value = serde_json::from_slice(&ep.stdout).unwrap();
    assert_eq!(ep_json["variants"].as_array().unwrap().len(), 3);
    assert!(pack_sheet.exists());

    let cs_out = tmp.path().join("dir-sheet.png");
    let cs = Command::new(bin)
        .args([
            "contact-sheet",
            "--input-dir",
            pack_dir.to_str().unwrap(),
            "--output",
            cs_out.to_str().unwrap(),
            "--columns",
            "3",
            "--tile-size",
            "180",
        ])
        .output()
        .expect("run contact-sheet");
    assert!(cs.status.success());
    assert!(cs_out.exists());
}
