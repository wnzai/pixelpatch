use std::process::Command;

use image::GenericImageView;

use pixelpatch::audit::{
    AuditPolicy, AuditSeverity, audit_encoded_bytes, audit_processed_item, builtin_audit_profiles,
    detect_embedded_metadata, find_audit_profile,
};
use pixelpatch::batch::{BatchOptions, run_batch};
use pixelpatch::contact_sheet::{ContactSheetOptions, build_contact_sheet};
use pixelpatch::error::PixelPatchError;
use pixelpatch::export_pack::{
    find_export_template, render_export_pack, render_export_pack_with_audit,
};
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
        Operation::Grayscale {},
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
    let gray_recipe = Recipe::new("Gray", vec![Operation::Grayscale {}]);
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

    for prompt in [
        "别去掉元数据",
        "不需要清理 EXIF",
        "不要删除原图的元数据",
        "Don’t remove EXIF",
        "Do not strip the original metadata",
        "不要锐化，保留元数据",
        "No sharpening, preserve metadata",
    ] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(!suggestion.recipe.strip_metadata, "{prompt}");
        let result = process_bytes(&png, &suggestion.recipe, EncodeOptions::default()).unwrap();
        assert_eq!(result.encoded, png, "{prompt}");
        assert!(!result.report.metadata_stripped);
    }
    for prompt in [
        "不要保留元数据",
        "别保留 EXIF",
        "Don't keep metadata",
        "Do not preserve EXIF",
        "不要去掉元数据，去 GPS",
        "保留 EXIF，去掉定位信息",
        "Don't strip metadata, remove GPS",
        "Keep metadata, strip EXIF",
        "别去掉元数据；删除元数据",
        "不要保留元数据，别去掉 EXIF",
        "不要锐化，去掉元数据",
        "Do not sharpen, remove metadata",
        "黑白，别去掉原图的颜色；去掉元数据",
    ] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(suggestion.recipe.strip_metadata, "{prompt}");
        let result = process_bytes(&png, &suggestion.recipe, EncodeOptions::default()).unwrap();
        assert!(result.report.metadata_stripped);
        assert!(
            !detect_embedded_metadata(&result.encoded).has_metadata,
            "{prompt}"
        );
        assert_eq!(
            decode_rgba(&result.encoded).unwrap().0,
            decode_rgba(&png).unwrap().0
        );
    }
    for prompt in ["黑白，别去掉元数据", "Black and white, preserve metadata"] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(!suggestion.recipe.strip_metadata);
        let result = process_bytes(&png, &suggestion.recipe, EncodeOptions::default()).unwrap();
        assert!(result.report.metadata_stripped);
        assert!(!detect_embedded_metadata(&result.encoded).has_metadata);
        assert!(
            result
                .report
                .warnings
                .iter()
                .any(|s| s.contains("Re-encoding removed metadata"))
        );
        assert!(
            decode_rgba(&result.encoded)
                .unwrap()
                .0
                .pixels()
                .all(|p| p[0] == p[1] && p[1] == p[2])
        );
    }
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
            .any(|op| matches!(op, Operation::Grayscale {}))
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
            .any(|op| matches!(op, Operation::Grayscale {}))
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
            target_max_bytes: None,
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
            target_max_bytes: None,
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
            .any(|op| matches!(op, Operation::Grayscale {}))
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

#[test]
fn quality_audit_detects_upscale_budget_alpha_metadata_and_policy_errors() {
    assert_eq!(builtin_audit_profiles().len(), 4);
    assert!(find_audit_profile("ecommerce").is_some());
    assert!(find_audit_profile("unknown").is_none());

    // Policy validation rejects invalid parameters with explicit field names.
    let bad_budget = AuditPolicy::default().with_overrides(Some(0), None, None, None, false);
    assert!(bad_budget.is_err());
    let bad_upscale = AuditPolicy::default().with_overrides(None, None, None, Some(0.05), false);
    assert!(bad_upscale.is_err());

    // Upscaling a small 200x140 source through ecommerce-pack triggers upscale_risk under balanced
    // and fails under strict (zero-upscale).
    let small_src = generate_sample_png_bytes(200, 140).unwrap();
    let tpl = find_export_template("ecommerce-pack").unwrap();
    let strict = find_audit_profile("strict").unwrap();
    let pack_strict = render_export_pack_with_audit(
        &small_src,
        "small",
        &Recipe::default(),
        &tpl,
        false,
        &strict.id,
        &strict.policy,
    )
    .unwrap();
    let strict_audit = pack_strict.summary.audit.expect("audit summary present");
    assert_eq!(strict_audit.overall_status, AuditSeverity::Fail);
    assert!(
        strict_audit
            .items
            .iter()
            .any(|it| it.findings.iter().any(|f| f.code == "upscale_risk"))
    );

    // High-res 1920x1080 source passes balanced ecommerce-pack with zero upscale warnings
    // and PadSquare white margins do not falsely trigger highlight_clipping.
    let hd_src = generate_sample_png_bytes(1920, 1080).unwrap();
    let pack_hd = render_export_pack(&hd_src, "hd", &Recipe::default(), &tpl, false).unwrap();
    let hd_audit = pack_hd.summary.audit.expect("hd audit present");
    assert_eq!(hd_audit.overall_status, AuditSeverity::Pass);
    assert_eq!(hd_audit.passed, 3);
    assert_eq!(hd_audit.warned, 0);
    assert_eq!(hd_audit.failed, 0);

    // Flattening alpha to JPEG warns by default and fails when require_alpha_preserved=true.
    let alpha_src = generate_alpha_fixture(64, 64);
    let (alpha_png, _) = encode_image(&alpha_src, EncodeOptions::default()).unwrap();
    let jpeg_out = process_bytes(
        &alpha_png,
        &Recipe::default(),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap();
    let warn_item = audit_processed_item(
        "alpha",
        "Alpha",
        "alpha.jpg",
        &jpeg_out.image,
        &jpeg_out.report,
        &AuditPolicy::default(),
    );
    assert_eq!(warn_item.status, AuditSeverity::Warn);
    assert!(
        warn_item
            .findings
            .iter()
            .any(|f| f.code == "alpha_flattened")
    );

    let require_alpha_policy = AuditPolicy {
        require_alpha_preserved: true,
        ..AuditPolicy::default()
    };
    let fail_item = audit_processed_item(
        "alpha",
        "Alpha",
        "alpha.jpg",
        &jpeg_out.image,
        &jpeg_out.report,
        &require_alpha_policy,
    );
    assert_eq!(fail_item.status, AuditSeverity::Fail);

    // Embedded PNG tEXt chunk is detected by standalone metadata scanner & audit_encoded_bytes.
    let mut dirty_png = generate_sample_png_bytes(64, 64).unwrap();
    let iend = dirty_png.split_off(dirty_png.len() - 12);
    let payload = b"Author\0CameraGPS";
    let chunk_type = *b"tEXt";
    let mut crc_input = Vec::new();
    crc_input.extend_from_slice(&chunk_type);
    crc_input.extend_from_slice(payload);
    let crc = crc32_ieee(&crc_input);
    dirty_png.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    dirty_png.extend_from_slice(&chunk_type);
    dirty_png.extend_from_slice(payload);
    dirty_png.extend_from_slice(&crc.to_be_bytes());
    dirty_png.extend_from_slice(&iend);

    let scan = detect_embedded_metadata(&dirty_png);
    assert!(scan.has_metadata);
    assert!(scan.markers.iter().any(|m| m == "PNG:tEXt"));

    let dirty_audit = audit_encoded_bytes(
        "dirty",
        "dirty.png",
        "dirty.png",
        &dirty_png,
        &AuditPolicy::default(),
    );
    assert_eq!(dirty_audit.status, AuditSeverity::Fail);
    assert!(
        dirty_audit
            .findings
            .iter()
            .any(|f| f.code == "metadata_present")
    );
}

#[test]
fn cli_audit_and_export_pack_batch_quality_gates() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let sample_path = tmp.path().join("small.png");
    let pack_dir = tmp.path().join("pack");
    let audit_json_path = tmp.path().join("pack-audit.json");

    let small = generate_sample_png_bytes(160, 120).unwrap();
    std::fs::write(&sample_path, &small).unwrap();

    // export-pack with --audit-profile strict --fail-on fail exits non-zero AND writes JSON report.
    let ep_fail = Command::new(bin)
        .args([
            "export-pack",
            "--input",
            sample_path.to_str().unwrap(),
            "--output-dir",
            pack_dir.to_str().unwrap(),
            "--template",
            "ecommerce-pack",
            "--audit-profile",
            "strict",
            "--audit-report",
            audit_json_path.to_str().unwrap(),
            "--fail-on",
            "fail",
            "--json",
        ])
        .output()
        .expect("run export-pack strict fail");
    assert!(!ep_fail.status.success());
    assert!(audit_json_path.exists());
    let saved_report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&audit_json_path).unwrap()).unwrap();
    assert_eq!(saved_report["overall_status"], "fail");
    assert_eq!(saved_report["policy_id"], "strict");

    // Standalone `pixelpatch audit` inspects the generated pack directory.
    let audit_ok = Command::new(bin)
        .args([
            "audit",
            "--input",
            pack_dir.to_str().unwrap(),
            "--profile",
            "balanced",
            "--json",
            "--fail-on",
            "fail",
        ])
        .output()
        .expect("run audit dir");
    assert!(audit_ok.status.success());
    let audit_val: serde_json::Value = serde_json::from_slice(&audit_ok.stdout).unwrap();
    assert_eq!(audit_val["total_items"], 3);
    assert_eq!(audit_val["overall_status"], "pass");

    // Tight byte budget (--max-kb 1) with --fail-on fail cleanly rejects oversized files.
    let audit_budget_fail = Command::new(bin)
        .args([
            "audit",
            "--input",
            pack_dir.to_str().unwrap(),
            "--max-kb",
            "1",
            "--fail-on",
            "fail",
        ])
        .output()
        .expect("run audit budget fail");
    assert!(!audit_budget_fail.status.success());

    // Invalid audit profile gives clear error message.
    let bad_prof = Command::new(bin)
        .args([
            "audit",
            "--input",
            pack_dir.to_str().unwrap(),
            "--profile",
            "nonexistent",
        ])
        .output()
        .expect("run audit bad profile");
    assert!(!bad_prof.status.success());
    let stderr = String::from_utf8_lossy(&bad_prof.stderr);
    assert!(stderr.contains("unknown audit profile"));
}

#[test]
fn gps_removal_overrides_retention_before_encoding() {
    // Synthetic APP1 with little-endian TIFF, GPS IFD and two sets of
    // rational coordinates (12°34'56" N, 45°12'30" E).
    let source = include_bytes!("fixtures/synthetic-gps.jpg");
    let tiff = &source[12..];
    assert_eq!(&source[6..12], b"Exif\0\0");
    assert_eq!(&tiff[22..24], &[0x25, 0x88]);
    let gps = u32::from_le_bytes(tiff[30..34].try_into().unwrap()) as usize;
    assert_eq!(&tiff[gps..gps + 2], &[5, 0]);
    for (entry, values) in [(gps + 26, [12, 34, 56]), (gps + 50, [45, 12, 30])] {
        let offset = u32::from_le_bytes(tiff[entry + 8..entry + 12].try_into().unwrap()) as usize;
        for (i, value) in values.into_iter().enumerate() {
            assert_eq!(
                &tiff[offset + i * 8..offset + i * 8 + 8],
                &[value, 0, 0, 0, 1, 0, 0, 0]
            );
        }
    }
    let options = EncodeOptions {
        format: OutputFormat::Jpeg,
        jpeg_quality: 90,
        target_max_bytes: None,
    };
    for prompt in [
        "别去掉元数据，但删掉 GPS",
        "保留元数据，删掉GPS",
        "保留元数据，删掉元数据",
        "保留元数据，去掉照片中的 GPS",
        "保留元数据，去掉图片里的定位信息",
        "保留元数据，删掉地理位置",
        "保留 EXIF，去掉：GPS",
        "Keep metadata, remove GPS: location",
        "Keep metadata, remove GPS:",
        "Keep EXIF but remove geotags",
        "Keep metadata; strip geo-tags",
        "Keep metadata, remove geolocation",
        "Keep metadata, remove the GPS",
        "Keep EXIF, no GPS",
        "Don't remove metadata, delete GPS data",
    ] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(suggestion.recipe.strip_metadata, "{prompt}");
        assert!(suggestion.recipe.operations.is_empty(), "{prompt}");
        assert!(!suggestion.unsupported_hints.is_empty(), "{prompt}");
        let result = process_bytes(source, &suggestion.recipe, options).unwrap();
        assert!(result.report.metadata_stripped);
        assert!(!detect_embedded_metadata(&result.encoded).has_metadata);
        assert!(!result.encoded.windows(6).any(|w| w == b"Exif\0\0"));
    }
    for prompt in [
        "保留元数据，不要删掉 GPS",
        "保留元数据，别去掉照片中的 GPS",
        "Keep metadata, do not remove GPS: location",
        "Keep EXIF but don’t remove geotags",
        "Keep metadata, remove GPS123",
        "Keep metadata, remove geotagsExtra",
    ] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(!suggestion.recipe.strip_metadata, "{prompt}");
        assert!(suggestion.unsupported_hints.is_empty(), "{prompt}");
        let result = process_bytes(source, &suggestion.recipe, options).unwrap();
        assert_eq!(result.encoded, source, "{prompt}");
    }
    assert!(suggest_recipe_offline("不要锐化").recipe.strip_metadata);
    assert!(
        suggest_recipe_offline("保留元数据，锐化，删掉GPS")
            .recipe
            .strip_metadata
    );
}

fn jpeg_with_orientation(base: &[u8], orientation: u16) -> Vec<u8> {
    let mut app = vec![
        0xff, 0xe1, 0x00, 0x22, 0x45, 0x78, 0x69, 0x66, 0x00, 0x00, 0x49, 0x49, 0x2a, 0x00, 0x08,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, 0x06, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    app[28..30].copy_from_slice(&orientation.to_le_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(&base[..2]);
    if base.len() > 5 && base[2] == 0xff && base[3] == 0xe1 {
        let old_len = u16::from_be_bytes([base[4], base[5]]) as usize + 2;
        out.extend_from_slice(&app);
        out.extend_from_slice(&base[2 + old_len..]);
    } else {
        out.extend_from_slice(&app);
        out.extend_from_slice(&base[2..]);
    }
    out
}

#[test]
fn exif_orientation_all_eight_transformations_have_independent_pixel_guards() {
    let source = generate_sample_photo(120, 80);
    let (base, _) = encode_image(
        &source,
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 95,
            target_max_bytes: None,
        },
    )
    .unwrap();
    let (decoded, _) = pixelpatch::ops::decode_image(&base).unwrap();
    let (w, h) = decoded.dimensions();
    for orientation in 1..=8u16 {
        let bytes = jpeg_with_orientation(&base, orientation);
        let processed = process_bytes(
            &bytes,
            &Recipe::default(),
            EncodeOptions {
                format: OutputFormat::Png,
                jpeg_quality: 90,
                target_max_bytes: None,
            },
        )
        .unwrap();
        let (actual, _) = pixelpatch::ops::decode_image(&processed.encoded).unwrap();
        let (ow, oh) = if orientation >= 5 { (h, w) } else { (w, h) };
        assert_eq!(actual.dimensions(), (ow, oh), "orientation {orientation}");
        for oy in [0, oh / 3, oh.saturating_sub(1)] {
            for ox in [0, ow / 3, ow.saturating_sub(1)] {
                let (sx, sy) = oriented_source_pixel(orientation, (w, h), ox, oy);
                let expected = decoded.get_pixel(sx, sy);
                let got = actual.get_pixel(ox, oy);
                assert_eq!(expected, got, "orientation {orientation} at {ox},{oy}");
            }
        }
        assert!(
            !detect_embedded_metadata(&processed.encoded).has_metadata,
            "orientation {orientation}"
        );
    }
}

/// Source pixel shown at upright position (ox, oy) for an EXIF orientation of a w x h image.
fn oriented_source_pixel(orientation: u16, (w, h): (u32, u32), ox: u32, oy: u32) -> (u32, u32) {
    match orientation {
        1 => (ox, oy),
        2 => (w - 1 - ox, oy),
        3 => (w - 1 - ox, h - 1 - oy),
        4 => (ox, h - 1 - oy),
        5 => (oy, ox),
        6 => (oy, h - 1 - ox),
        7 => (w - 1 - oy, h - 1 - ox),
        8 => (w - 1 - oy, ox),
        _ => unreachable!(),
    }
}

#[test]
fn exif_orientation_edge_crops_accept_exact_bounds_and_reject_one_pixel_overflow() {
    let fixture = include_bytes!("fixtures/synthetic-gps.jpg");
    let (decoded, _) = pixelpatch::ops::decode_image(fixture).unwrap();
    let (w, h) = decoded.dimensions();
    assert_eq!((w, h), (121, 77));
    let (cw, ch) = (40, 30);
    let crop = |x, y| {
        Recipe::new(
            "edge crop",
            vec![Operation::Crop {
                x,
                y,
                width: cw,
                height: ch,
            }],
        )
    };
    for orientation in 1..=8u16 {
        let oriented = jpeg_with_orientation(fixture, orientation);
        let (ow, oh) = if orientation >= 5 { (h, w) } else { (w, h) };
        // The bottom-right corner, away from the origin, of the upright image.
        let (x, y) = (ow - cw, oh - ch);
        let result = process_bytes(&oriented, &crop(x, y), EncodeOptions::default())
            .unwrap_or_else(|e| panic!("orientation {orientation} crop {x},{y}: {e}"));
        let (actual, _) = pixelpatch::ops::decode_image(&result.encoded).unwrap();
        assert_eq!(actual.dimensions(), (cw, ch), "orientation {orientation}");
        for cy in 0..ch {
            for cx in 0..cw {
                let (sx, sy) = oriented_source_pixel(orientation, (w, h), x + cx, y + cy);
                assert_eq!(
                    actual.get_pixel(cx, cy),
                    decoded.get_pixel(sx, sy),
                    "orientation {orientation} at crop pixel {cx},{cy}"
                );
            }
        }
        for (bx, by) in [(x + 1, y), (x, y + 1)] {
            match process_bytes(&oriented, &crop(bx, by), EncodeOptions::default()) {
                Err(PixelPatchError::InvalidCrop {
                    x: ex,
                    y: ey,
                    width,
                    height,
                    img_width,
                    img_height,
                }) => assert_eq!(
                    (ex, ey, width, height, img_width, img_height),
                    (bx, by, cw, ch, ow, oh),
                    "orientation {orientation}"
                ),
                other => panic!(
                    "orientation {orientation} crop {bx},{by} must fail as an invalid crop, got {:?}",
                    other.map(|r| r.encoded.len())
                ),
            }
        }
    }
}

#[test]
fn exif_orientation_is_applied_before_stripping_metadata() {
    let landscape = generate_sample_photo(120, 80);
    let (base_jpg, _) = encode_image(
        &landscape,
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap();
    assert_eq!(&base_jpg[..2], b"\xFF\xD8");

    // Build minimal little-endian EXIF APP1 segment with Orientation = 6 (Rotate 90 CW).
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II");
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 IFD entry
    tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
    tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_le_bytes()); // count = 1
    tiff.extend_from_slice(&6u16.to_le_bytes()); // Rotate90 CW
    tiff.extend_from_slice(&0u16.to_le_bytes()); // padding
    tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0

    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&tiff);
    let mut exif_jpg = Vec::new();
    exif_jpg.extend_from_slice(&base_jpg[..2]);
    exif_jpg.extend_from_slice(b"\xFF\xE1");
    exif_jpg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    exif_jpg.extend_from_slice(&payload);
    exif_jpg.extend_from_slice(&base_jpg[2..]);

    // Scanner detects EXIF before processing.
    assert!(detect_embedded_metadata(&exif_jpg).has_metadata);

    // Processing rotates pixels to 80x120 portrait and strips EXIF.
    let processed = process_bytes(
        &exif_jpg,
        &Recipe::default(),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap();
    assert_eq!(
        (processed.report.after.width, processed.report.after.height),
        (80, 120)
    );
    assert!(processed.report.metadata_stripped);
    assert!(!detect_embedded_metadata(&processed.encoded).has_metadata);
}

#[test]
fn offline_intent_r3_coverage_and_honest_unsupported_hints() {
    // 1. 去灰 (dehaze)
    let dehaze = suggest_recipe_offline("去灰");
    assert!(dehaze.matched_intents.iter().any(|m| m == "dehaze"));
    assert!(
        dehaze
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::AutoLevel { .. }))
    );
    assert!(
        dehaze
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Contrast { amount } if *amount > 0.0))
    );

    // 2. 白平衡偏黄 -> cool temperature shift
    let yellow = suggest_recipe_offline("白平衡偏黄");
    assert!(
        yellow
            .matched_intents
            .iter()
            .any(|m| m == "fix_yellow_cast")
    );
    assert!(
        yellow
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Temperature { shift } if *shift < 0.0))
    );

    // 3. 小红书封面 3:4 & 抖音 9:16 & generic aspect 5:7
    let xhs = suggest_recipe_offline("小红书封面 3:4");
    assert!(xhs.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::CenterCrop {
            aspect_w: 3,
            aspect_h: 4
        }
    )));
    let vertical = suggest_recipe_offline("抖音封面 9:16");
    assert!(vertical.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::CenterCrop {
            aspect_w: 9,
            aspect_h: 16
        }
    )));
    let custom_ratio = suggest_recipe_offline("裁成 5:7");
    assert!(custom_ratio.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::CenterCrop {
            aspect_w: 5,
            aspect_h: 7
        }
    )));

    // 4. 压到 500KB 以内 -> target size KB + recommended JPEG format
    let compress = suggest_recipe_offline("压到 500KB 以内");
    assert_eq!(compress.suggested_target_kb, Some(500));
    assert_eq!(compress.suggested_format.as_deref(), Some("jpeg"));
    assert!(
        compress
            .matched_intents
            .iter()
            .any(|m| m == "target_size_kb")
    );

    // 5. 去除exif must strip metadata without triggering clean_product_photo
    let strip = suggest_recipe_offline("去除exif");
    assert!(strip.matched_intents.iter().any(|m| m == "strip_metadata"));
    assert!(
        !strip
            .matched_intents
            .iter()
            .any(|m| m == "clean_product_photo")
    );
    assert!(strip.recipe.operations.is_empty());

    // 6. Regression: 电商白底方图 & marketplace square must NOT crop edges with CenterCrop(1:1)
    for phrase in ["电商白底方图", "marketplace square"] {
        let mkt = suggest_recipe_offline(phrase);
        assert!(
            !mkt.recipe
                .operations
                .iter()
                .any(|op| matches!(op, Operation::CenterCrop { .. })),
            "phrase `{phrase}` should not add CenterCrop before PadSquare"
        );
        assert!(
            mkt.recipe
                .operations
                .iter()
                .any(|op| matches!(op, Operation::PadSquare { size: 1080, .. }))
        );
    }

    // 电商白底方图 800px should set PadSquare size=800 without adding redundant Resize
    let mkt800 = suggest_recipe_offline("电商白底方图 800px");
    assert!(
        mkt800
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::PadSquare { size: 800, .. }))
    );
    assert!(
        !mkt800
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Resize { .. }))
    );

    // 7. 证件照底色 -> honest Chinese unsupported hint, empty operations, low confidence
    let id_bg = suggest_recipe_offline("证件照底色");
    assert!(!id_bg.unsupported_hints.is_empty());
    assert!(id_bg.recipe.operations.is_empty());
    assert!(id_bg.confidence <= 0.25);
    assert!(id_bg.rationale.contains("不支持"));

    // Mixed supported + unsupported: keeps brighten AND provides unsupported hint
    let mixed = suggest_recipe_offline("证件照底色，提亮");
    assert!(!mixed.unsupported_hints.is_empty());
    assert!(
        mixed
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Exposure { stops } if *stops > 0.0))
    );
}

#[test]
fn target_max_bytes_compresses_deterministically_for_jpeg_and_png() {
    let sample = generate_sample_png_bytes(1200, 800).unwrap();
    let target = 25 * 1024; // 25 KB

    let run1 = process_bytes(
        &sample,
        &Recipe::default(),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 92,
            target_max_bytes: Some(target),
        },
    )
    .unwrap();
    let run2 = process_bytes(
        &sample,
        &Recipe::default(),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 92,
            target_max_bytes: Some(target),
        },
    )
    .unwrap();

    assert!(
        run1.encoded.len() <= target,
        "expected <= {target} bytes, got {}",
        run1.encoded.len()
    );
    assert_eq!(
        run1.encoded, run2.encoded,
        "target-size encode must be bit-identical"
    );

    // Alpha PNG downscales deterministically while preserving alpha.
    let alpha_src = generate_alpha_fixture(320, 240);
    let (alpha_png, _) = encode_image(&alpha_src, EncodeOptions::default()).unwrap();
    let png_target = 6 * 1024;
    let shrunk = process_bytes(
        &alpha_png,
        &Recipe::default(),
        EncodeOptions {
            format: OutputFormat::Png,
            jpeg_quality: 90,
            target_max_bytes: Some(png_target),
        },
    )
    .unwrap();
    assert!(shrunk.encoded.len() <= png_target);
    assert!(shrunk.report.alpha_preserved);
}

#[test]
fn cli_validation_target_kb_conflicts_and_error_messages() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let sample_path = tmp.path().join("photo.png");
    std::fs::write(&sample_path, generate_sample_png_bytes(800, 600).unwrap()).unwrap();

    // 1. --target-kb compresses JPEG under budget
    let out_jpg = tmp.path().join("compressed.jpg");
    let ok = Command::new(bin)
        .args([
            "apply",
            "--input",
            sample_path.to_str().unwrap(),
            "--output",
            out_jpg.to_str().unwrap(),
            "--target-kb",
            "20",
            "--json",
        ])
        .output()
        .expect("run apply --target-kb");
    assert!(ok.status.success());
    let report: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert!(report["after"]["bytes"].as_u64().unwrap() <= 20 * 1024);

    // 2. Unsupported output extension (.bmp) fails cleanly instead of writing PNG bytes
    let out_bmp = tmp.path().join("bad.bmp");
    let bmp_res = Command::new(bin)
        .args([
            "apply",
            "--input",
            sample_path.to_str().unwrap(),
            "--output",
            out_bmp.to_str().unwrap(),
        ])
        .output()
        .expect("run apply .bmp");
    assert!(!bmp_res.status.success());
    assert!(!out_bmp.exists());
    assert!(
        String::from_utf8_lossy(&bmp_res.stderr).contains("unsupported image format"),
        "stderr: {}",
        String::from_utf8_lossy(&bmp_res.stderr)
    );

    // 3. Conflicting --preset and --prompt rejected cleanly
    let conflict = Command::new(bin)
        .args([
            "apply",
            "--input",
            sample_path.to_str().unwrap(),
            "--output",
            tmp.path().join("c.png").to_str().unwrap(),
            "--preset",
            "clean-product",
            "--prompt",
            "黑白",
        ])
        .output()
        .expect("run apply conflict");
    assert!(!conflict.status.success());

    // 4. Invalid --quality 0 rejected cleanly
    let bad_q = Command::new(bin)
        .args([
            "apply",
            "--input",
            sample_path.to_str().unwrap(),
            "--output",
            tmp.path().join("q.jpg").to_str().unwrap(),
            "--quality",
            "0",
        ])
        .output()
        .expect("run apply quality 0");
    assert!(!bad_q.status.success());
    assert!(String::from_utf8_lossy(&bad_q.stderr).contains("--quality"));

    // 5. Corrupted file reports failing path clearly in inspect & apply
    let corrupt = tmp.path().join("broken.jpg");
    std::fs::write(&corrupt, b"\xFF\xD8\xFF\xE0broken_jpeg_data").unwrap();
    let insp = Command::new(bin)
        .args(["inspect", "--input", corrupt.to_str().unwrap()])
        .output()
        .expect("run inspect corrupt");
    assert!(!insp.status.success());
    assert!(String::from_utf8_lossy(&insp.stderr).contains("broken.jpg"));
}

#[test]
fn suggest_cli_supports_positional_and_flag_and_rejects_conflicts() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();

    // Positional prompt works directly (Known Issue 1)
    let pos = Command::new(bin)
        .args(["suggest", "小红书封面 3:4", "--json"])
        .output()
        .expect("run positional suggest");
    assert!(
        pos.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&pos.stderr)
    );
    let val: serde_json::Value = serde_json::from_slice(&pos.stdout).unwrap();
    let ops = val["recipe"]["operations"].as_array().unwrap();
    assert!(
        ops.iter()
            .any(|o| o["op"] == "center_crop" && o["aspect_w"] == 3 && o["aspect_h"] == 4)
    );
    assert!(
        ops.iter()
            .any(|o| o["op"] == "resize" && o["width"] == 1080 && o["height"] == 1440)
    );

    // --prompt flag continues to work
    let flag = Command::new(bin)
        .args(["suggest", "--prompt", "抖音 9:16", "--json"])
        .output()
        .expect("run flag suggest");
    assert!(flag.status.success());
    let fval: serde_json::Value = serde_json::from_slice(&flag.stdout).unwrap();
    let fops = fval["recipe"]["operations"].as_array().unwrap();
    assert!(
        fops.iter()
            .any(|o| o["op"] == "center_crop" && o["aspect_w"] == 9 && o["aspect_h"] == 16)
    );
    assert!(
        fops.iter()
            .any(|o| o["op"] == "resize" && o["width"] == 1080 && o["height"] == 1920)
    );

    // Passing BOTH positional and --prompt fails with a clear error
    let both = Command::new(bin)
        .args(["suggest", "提亮", "--prompt", "压暗"])
        .output()
        .expect("run conflicting suggest");
    assert!(!both.status.success());
    assert!(String::from_utf8_lossy(&both.stderr).contains("--prompt"));

    // Passing neither fails cleanly
    let none = Command::new(bin)
        .args(["suggest"])
        .output()
        .expect("run empty suggest");
    assert!(!none.status.success());
    assert!(String::from_utf8_lossy(&none.stderr).contains("missing prompt"));

    // Whitespace-only prompt fails cleanly
    let blank = Command::new(bin)
        .args(["suggest", "   "])
        .output()
        .expect("run blank suggest");
    assert!(!blank.status.success());
    assert!(String::from_utf8_lossy(&blank.stderr).contains("empty"));

    // --output in a non-existent parent directory creates parents automatically
    let nested_recipe = tmp.path().join("nested").join("dir").join("recipe.json");
    let out = Command::new(bin)
        .args([
            "suggest",
            "提亮",
            "--output",
            nested_recipe.to_str().unwrap(),
        ])
        .output()
        .expect("run suggest nested output");
    assert!(out.status.success());
    assert!(nested_recipe.exists());
}

#[test]
fn suggest_local_only_rejects_explicit_ai_options_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let existing = tmp.path().join("saved.json");
    std::fs::write(&existing, b"keep").unwrap();
    for (flag, value) in [
        ("--ai-url", "http://127.0.0.1:1/v1"),
        ("--ai-model", "local-mock"),
        ("--ai-key", "placeholder"),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(tmp.path())
            .args([
                "suggest",
                "grayscale",
                flag,
                value,
                "--local-only",
                "-o",
                "saved.json",
                "--overwrite",
            ])
            .output()
            .unwrap();
        assert!(!result.status.success());
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(diagnostic.contains("--local-only") && diagnostic.contains(flag));
        assert!(result.stdout.is_empty());
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suggest_local_only_skips_environment_for_one_invocation() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(move || {
        let count = count.clone();
        async move {
            count.fetch_add(1, Ordering::SeqCst);
            axum::Json(serde_json::json!({"choices": [{"message": {
                "content": r#"{"version":1,"name":"Mock","strip_metadata":true,"operations":[{"op":"grayscale"}]}"#
            }}]}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let tmp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(tmp.path())
            .env("PIXELPATCH_AI_URL", &url)
            .env("PIXELPATCH_AI_MODEL", "local-mock")
            .env_remove("PIXELPATCH_AI_KEY")
            .arg("suggest")
            .args(args)
            .output()
            .unwrap()
    };
    let prompt = "提亮，压到 500KB 以内";
    let expected = suggest_recipe_offline(prompt);
    let json = run(&[prompt, "--local-only", "--json", "-o", "nested/recipe.json"]);
    assert!(json.status.success());
    assert_eq!(
        String::from_utf8(json.stdout).unwrap().trim_end(),
        serde_json::to_string_pretty(&expected).unwrap()
    );
    let path = tmp.path().join("nested/recipe.json");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, expected.recipe.to_json_pretty().unwrap());
    let text = run(&["--prompt", prompt, "--local-only"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("OfflineRules") && text.contains("TargetSize") && !text.contains("Fallback")
    );
    let conflict = run(&[
        prompt,
        "--local-only",
        "--ai-url",
        &url,
        "-o",
        "missing/recipe.json",
    ]);
    assert!(!conflict.status.success());
    assert!(!tmp.path().join("missing").exists());
    let occupied = run(&["grayscale", "--local-only", "-o", "nested/recipe.json"]);
    assert!(!occupied.status.success());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    let overwrite = run(&[
        "grayscale",
        "--local-only",
        "-o",
        "nested/recipe.json",
        "--overwrite",
    ]);
    assert!(overwrite.status.success());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        suggest_recipe_offline("grayscale")
            .recipe
            .to_json_pretty()
            .unwrap()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let ordinary = run(&[prompt, "--json"]);
    assert!(ordinary.status.success());
    let normal: serde_json::Value = serde_json::from_slice(&ordinary.stdout).unwrap();
    assert_eq!(normal["source"], "open_ai_compatible");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}

#[test]
fn cli_color_intent_matches_applied_pixels() {
    let tmp = tempfile::tempdir().unwrap();
    let input = generate_sample_png_bytes(163, 109).unwrap();
    let source = tmp.path().join("source.png");
    std::fs::write(&source, &input).unwrap();
    let original = decode_rgba(&input).unwrap().0;
    assert!(original.pixels().any(|p| p[0] != p[1] || p[1] != p[2]));
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(tmp.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        output.stdout
    };
    for (prompt, target, keep) in [
        ("别转成黑白，请保持彩色", "keep.png", true),
        ("不需要转成黑白", "need.png", true),
        ("黑白，别去掉原图的颜色", "remove.png", true),
        ("黑白，不要做锐化", "no-sharpen.png", false),
        (
            "Don't make it black and white, keep it in color",
            "color.png",
            true,
        ),
        ("不要锐化，转成黑白", "mono.png", false),
    ] {
        let suggestion = run(&["suggest", prompt, "--local-only", "--json"]);
        assert_eq!(
            String::from_utf8(suggestion).unwrap().trim_end(),
            serde_json::to_string_pretty(&suggest_recipe_offline(prompt)).unwrap()
        );
        run(&[
            "apply",
            "-i",
            "source.png",
            "-o",
            target,
            "--format",
            "png",
            "--prompt",
            prompt,
        ]);
        let output = std::fs::read(tmp.path().join(target)).unwrap();
        let pixels = decode_rgba(&output).unwrap().0;
        if keep {
            assert_eq!(pixels, original);
        } else {
            assert!(pixels.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
        }
    }
    assert_eq!(std::fs::read(source).unwrap(), input);
}

#[test]
fn offline_grayscale_respects_scoped_negation_and_color_retention() {
    for prompt in [
        "别转成黑白，请保持彩色",
        "不要把照片转为灰度",
        "请保留原图的色彩",
        "不要去色",
        "不需要转成黑白",
        "不需要将照片转为灰度。",
        "黑白，别去掉原图的颜色",
        "黑白；不要去除照片的色彩！",
        "别移除原始颜色，转为黑白",
        "Don't make it black and white, keep it in color",
        "Don’t turn the photo into greyscale",
        "Do not convert it to grayscale",
        "Avoid making it monochrome",
        "No B&W",
        "Keep it in colour",
        "Preserve the original colors",
    ] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(
            suggestion
                .matched_intents
                .iter()
                .any(|m| m == "no_grayscale"),
            "{prompt}"
        );
        assert!(suggestion.recipe.operations.is_empty(), "{prompt}");
    }
    for prompt in [
        "不要锐化，转成黑白",
        "黑白，不要做锐化",
        "不需要进行锐化；转成黑白",
        "需要转成黑白，保留元数据",
        "黑白，去掉原图的颜色",
        "黑白，别去掉元数据",
        "不要做锐化，转为黑白",
        "不要保持彩色，转为灰阶",
        "Don’t sharpen, make it monochrome",
        "Do not sharpen and convert to grey scale",
        "Black & white",
        "BW",
        "mono",
    ] {
        let ops = suggest_recipe_offline(prompt).recipe.operations;
        assert!(
            ops.iter().any(|op| matches!(op, Operation::Grayscale {})),
            "{prompt}"
        );
        assert!(
            ops.iter()
                .any(|op| matches!(op, Operation::Contrast { .. })),
            "{prompt}"
        );
        assert!(
            !ops.iter().any(|op| matches!(op, Operation::Sharpen { .. })),
            "{prompt}"
        );
    }
    for prompt in [
        "monopoly",
        "monotone",
        "bw123",
        "monochromed",
        "grayscale123",
    ] {
        assert!(
            !suggest_recipe_offline(prompt)
                .matched_intents
                .iter()
                .any(|m| m == "grayscale"),
            "{prompt}"
        );
    }
    for prompt in ["黑白，不要做锐化", "黑白；不需要进行锐化"] {
        let suggestion = suggest_recipe_offline(prompt);
        assert!(suggestion.matched_intents.iter().any(|m| m == "no_sharpen"));
        assert!(suggestion.rationale.contains("skipped sharpening"));
    }
    let positive = suggest_recipe_offline("需要转成黑白，做锐化");
    assert!(matches!(
        positive.recipe.operations.as_slice(),
        [
            Operation::Grayscale {},
            Operation::Contrast { .. },
            Operation::Sharpen { .. }
        ]
    ));
    for (prompt, strip) in [
        ("黑白，别去掉原图的颜色；保留元数据", false),
        ("黑白，别去掉原图的颜色；去掉元数据", true),
    ] {
        let recipe = suggest_recipe_offline(prompt).recipe;
        assert_eq!(recipe.strip_metadata, strip);
        assert!(recipe.operations.is_empty());
    }
    let lift = suggest_recipe_offline("别转成黑白，提亮");
    assert!(
        matches!(lift.recipe.operations.as_slice(), [Operation::Exposure { stops }, Operation::Brightness { delta }] if *stops > 0.0 && *delta > 0.0)
    );
    let contrast = suggest_recipe_offline("Keep it in colour, boost contrast");
    assert!(
        matches!(contrast.recipe.operations.as_slice(), [Operation::Contrast { amount }] if *amount > 0.0)
    );
}

#[test]
fn color_document_scan_preserves_cleanup_without_monochrome_contrast() {
    for (plain, color) in [
        ("文档扫描", "文档扫描，保持彩色"),
        ("document scan", "document scan, retain original colours"),
    ] {
        let default = suggest_recipe_offline(plain);
        assert!(default.rationale.contains("monochrome"));
        assert!(
            default
                .recipe
                .operations
                .iter()
                .any(|op| matches!(op, Operation::Grayscale {}))
        );
        let preserved = suggest_recipe_offline(color);
        assert!(preserved.rationale.contains("preserving color"));
        assert!(!preserved.rationale.contains("monochrome"));
        assert_eq!(
            preserved.recipe.description.as_deref(),
            Some(preserved.rationale.as_str())
        );
        assert!(matches!(
            preserved.recipe.operations.as_slice(),
            [
                Operation::AutoLevel { .. },
                Operation::Exposure { .. },
                Operation::Sharpen { .. }
            ]
        ));
    }
}

#[test]
fn intent_parser_platform_defaults_units_negations_conflicts_and_dedup_rationale() {
    // 1. Platform default sizes (Known Issue 3) & user overrides
    let xhs = suggest_recipe_offline("小红书封面 3:4");
    assert!(xhs.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(1080),
            height: Some(1440),
            fit: ResizeFit::Cover
        }
    )));
    let xhs_override = suggest_recipe_offline("小红书封面 3:4 宽720");
    assert!(xhs_override.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(720),
            height: None,
            ..
        }
    )));
    let douyin = suggest_recipe_offline("抖音封面 9:16");
    assert!(douyin.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(1080),
            height: Some(1920),
            fit: ResizeFit::Cover
        }
    )));
    let douyin_override = suggest_recipe_offline("抖音 9:16 720*1280");
    assert!(douyin_override.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::Resize {
            width: Some(720),
            height: Some(1280),
            ..
        }
    )));
    // Plain aspect ratio without platform name must NOT invent pixel dimensions
    let plain_34 = suggest_recipe_offline("裁成 3:4");
    assert!(plain_34.recipe.operations.iter().any(|op| matches!(
        op,
        Operation::CenterCrop {
            aspect_w: 3,
            aspect_h: 4
        }
    )));
    assert!(
        !plain_34
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Resize { .. }))
    );

    // 2. Deduplicated unsupported rationale (Known Issue 2)
    let id_bg = suggest_recipe_offline("证件照换蓝底");
    assert!(!id_bg.unsupported_hints.is_empty());
    assert_ne!(
        id_bg.rationale.trim(),
        id_bg.unsupported_hints.join(" ").trim()
    );
    assert!(id_bg.rationale.chars().count() < id_bg.unsupported_hints[0].chars().count());

    let mixed_id = suggest_recipe_offline("证件照换蓝底，提亮");
    assert!(!mixed_id.unsupported_hints.is_empty());
    assert!(!mixed_id.rationale.contains(&mixed_id.unsupported_hints[0]));

    // 3. Numbers & units: 500k, 0.5MB, 1.5 MB, 1M 以内, 宽800, 高600, 宽800 高600, 800*600, 1080 x 1440
    assert_eq!(
        suggest_recipe_offline("500k").suggested_target_kb,
        Some(500)
    );
    assert_eq!(
        suggest_recipe_offline("压到 0.5MB").suggested_target_kb,
        Some(512)
    );
    assert_eq!(
        suggest_recipe_offline("under 1.5 MB").suggested_target_kb,
        Some(1536)
    );
    assert_eq!(
        suggest_recipe_offline("压缩到 1M 以内").suggested_target_kb,
        Some(1024)
    );
    // "4k" without compression context must NOT misparse as 4 KB
    assert_eq!(
        suggest_recipe_offline("4k photo brighten").suggested_target_kb,
        None
    );

    assert!(
        suggest_recipe_offline("宽800")
            .recipe
            .operations
            .iter()
            .any(|op| matches!(
                op,
                Operation::Resize {
                    width: Some(800),
                    height: None,
                    ..
                }
            ))
    );
    assert!(
        suggest_recipe_offline("宽800 高600")
            .recipe
            .operations
            .iter()
            .any(|op| matches!(
                op,
                Operation::Resize {
                    width: Some(800),
                    height: Some(600),
                    ..
                }
            ))
    );
    assert!(
        suggest_recipe_offline("800*600")
            .recipe
            .operations
            .iter()
            .any(|op| matches!(
                op,
                Operation::Resize {
                    width: Some(800),
                    height: Some(600),
                    ..
                }
            ))
    );
    assert!(
        suggest_recipe_offline("1080 x 1440")
            .recipe
            .operations
            .iter()
            .any(|op| matches!(
                op,
                Operation::Resize {
                    width: Some(1080),
                    height: Some(1440),
                    ..
                }
            ))
    );

    // 4. Negations suppress operations instead of triggering them
    let no_sharp_zh = suggest_recipe_offline("清理产品图，不要锐化");
    assert!(
        !no_sharp_zh
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Sharpen { .. }))
    );
    let no_sharp_en = suggest_recipe_offline("clean product photo, no sharpen");
    assert!(
        !no_sharp_en
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Sharpen { .. }))
    );
    let no_crop_mkt = suggest_recipe_offline("不要裁剪，电商白底方图");
    assert!(
        !no_crop_mkt
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::CenterCrop { .. }))
    );
    assert!(
        no_crop_mkt
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::PadSquare { size: 1080, .. }))
    );
    let no_bw = suggest_recipe_offline("不要黑白，高对比");
    assert!(
        !no_bw
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Grayscale {}))
    );
    let no_strip = suggest_recipe_offline("提亮，不要去元数据");
    assert!(!no_strip.recipe.strip_metadata);

    // 5. Conflicting intents omit contradictory ops and report conflict hints
    let exp_conflict = suggest_recipe_offline("提亮又压暗");
    assert!(!exp_conflict.unsupported_hints.is_empty());
    assert!(
        !exp_conflict
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Exposure { .. }))
    );

    let temp_conflict = suggest_recipe_offline("warm and cool");
    assert!(!temp_conflict.unsupported_hints.is_empty());
    assert!(
        !temp_conflict
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Temperature { .. }))
    );

    let con_conflict = suggest_recipe_offline("高对比又低对比");
    assert!(!con_conflict.unsupported_hints.is_empty());
    assert!(
        !con_conflict
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Contrast { .. }))
    );

    let sat_conflict = suggest_recipe_offline("高饱和又低饱和");
    assert!(!sat_conflict.unsupported_hints.is_empty());
    assert!(
        !sat_conflict
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Saturation { .. }))
    );

    let meta_conflict = suggest_recipe_offline("保留元数据又去除元数据");
    assert!(!meta_conflict.unsupported_hints.is_empty());
    assert!(meta_conflict.recipe.strip_metadata);
}

#[test]
fn edge_cases_0byte_1x1_16384_resize_animated_paths_and_errors() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();

    // 1. 0-byte file reports explicit empty-file error + path
    let zero_path = tmp.path().join("empty.png");
    std::fs::write(&zero_path, b"").unwrap();
    let zero_apply = Command::new(bin)
        .args([
            "apply",
            "-i",
            zero_path.to_str().unwrap(),
            "-o",
            tmp.path().join("zero_out.png").to_str().unwrap(),
        ])
        .output()
        .expect("run apply 0-byte");
    assert!(!zero_apply.status.success());
    let zero_err = String::from_utf8_lossy(&zero_apply.stderr);
    assert!(zero_err.contains("empty.png"));
    assert!(zero_err.contains("0 bytes"));

    // 2. 1x1 image processes cleanly through presets
    let one_px = image::RgbaImage::from_pixel(1, 1, image::Rgba([120, 80, 40, 255]));
    let (one_png, _) = encode_image(&one_px, EncodeOptions::default()).unwrap();
    let preset = find_preset("marketplace-square").unwrap().recipe;
    let one_res = process_bytes(&one_png, &preset, EncodeOptions::default()).unwrap();
    assert_eq!(
        (one_res.report.after.width, one_res.report.after.height),
        (1080, 1080)
    );

    // 3. 16384x16 extreme aspect ratio: Cover works safely, computed >16384px fails cleanly
    let wide = image::RgbaImage::from_pixel(16_384, 16, image::Rgba([100, 120, 140, 255]));
    let cover_ok = apply_operation(
        &wide,
        &Operation::Resize {
            width: Some(256),
            height: Some(256),
            fit: ResizeFit::Cover,
        },
    )
    .expect("cover resize on 16384x16 must crop first without OOM");
    assert_eq!(cover_ok.dimensions(), (256, 256));

    let too_wide = apply_operation(
        &wide,
        &Operation::Resize {
            width: None,
            height: Some(32),
            fit: ResizeFit::Contain,
        },
    );
    assert!(
        too_wide.is_err(),
        "computed 32768x32 resize must be rejected by 16384px limit"
    );

    // 4. Multi-frame animated GIF emits explicit first-frame warning
    let anim_gif: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 2, 0, 2, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 255, 0x21,
        0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03, 0x01,
        0x00, 0x00, 0x00, 0x21, 0xF9, 0x04, 0x00, 0x0A, 0x00, 0x00, 0x00, 0x2C, 0, 0, 0, 0, 2, 0,
        2, 0, 0, 2, 3, 0x04, 0x80, 0x02, 0x00, 0x21, 0xF9, 0x04, 0x00, 0x0A, 0x00, 0x00, 0x00,
        0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 3, 0x4C, 0x89, 0x02, 0x00, 0x3B,
    ];
    let anim_out = process_bytes(anim_gif, &Recipe::default(), EncodeOptions::default()).unwrap();
    assert!(
        anim_out
            .report
            .warnings
            .iter()
            .any(|w| w.contains("Animated GIF")),
        "expected animated GIF warning, got {:?}",
        anim_out.report.warnings
    );

    // Two 2x2 lossless WebP frames, red followed by blue.
    let anim_webp = [
        82, 73, 70, 70, 132, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 88, 10, 0, 0, 0, 2, 0, 0, 0, 1,
        0, 0, 1, 0, 0, 65, 78, 73, 77, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 65, 78, 77, 70, 40, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 100, 0, 0, 2, 86, 80, 56, 76, 15, 0, 0, 0, 47, 1, 64,
        0, 0, 7, 16, 253, 143, 254, 7, 34, 162, 255, 1, 0, 65, 78, 77, 70, 40, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 1, 0, 0, 1, 0, 0, 100, 0, 0, 0, 86, 80, 56, 76, 15, 0, 0, 0, 47, 1, 64, 0, 0, 7, 16,
        209, 255, 254, 7, 34, 162, 255, 1, 0,
    ];
    let first = process_bytes(&anim_webp, &Recipe::default(), EncodeOptions::default()).unwrap();
    assert_eq!(first.image.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert!(first.report.warnings[0].contains("Animated WebP"));
    let copy = process_bytes(
        &anim_webp,
        &Recipe {
            strip_metadata: false,
            ..Recipe::default()
        },
        EncodeOptions {
            format: OutputFormat::Webp,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(copy.encoded, anim_webp);
    assert!(copy.report.warnings.is_empty());

    // 5. Chinese + spaces paths and export-pack Unicode stem preservation
    let sample = generate_sample_png_bytes(120, 80).unwrap();
    let cn_dir = tmp.path().join("中文 目录");
    std::fs::create_dir_all(&cn_dir).unwrap();
    let cn_in = cn_dir.join("测试 图片 01.png");
    let cn_pack = cn_dir.join("导出包");
    std::fs::write(&cn_in, &sample).unwrap();
    let ep = Command::new(bin)
        .args([
            "export-pack",
            "-i",
            cn_in.to_str().unwrap(),
            "-o",
            cn_pack.to_str().unwrap(),
            "--template",
            "document-pack",
        ])
        .output()
        .expect("run CN export-pack");
    assert!(ep.status.success());
    assert!(cn_pack.join("测试_图片_01-archive.png").exists());

    // 6. --save-recipe auto-creates missing parent dirs
    let save_rec = tmp.path().join("rec_parent").join("saved.json");
    let nested_out = tmp.path().join("out_parent").join("out.png");
    let apply_rec = Command::new(bin)
        .args([
            "apply",
            "-i",
            cn_in.to_str().unwrap(),
            "-o",
            nested_out.to_str().unwrap(),
            "--preset",
            "clean-product",
            "--save-recipe",
            save_rec.to_str().unwrap(),
        ])
        .output()
        .expect("run apply --save-recipe");
    assert!(apply_rec.status.success());
    assert!(save_rec.exists());
    assert!(nested_out.exists());

    // 7. apply -o <existing_dir> --overwrite rejects cleanly with directory path
    let dir_out = tmp.path().join("already_a_dir");
    std::fs::create_dir_all(&dir_out).unwrap();
    let dir_err = Command::new(bin)
        .args([
            "apply",
            "-i",
            cn_in.to_str().unwrap(),
            "-o",
            dir_out.to_str().unwrap(),
            "--overwrite",
        ])
        .output()
        .expect("run apply dir output");
    assert!(!dir_err.status.success());
    let dir_stderr = String::from_utf8_lossy(&dir_err.stderr);
    assert!(dir_stderr.contains("already_a_dir"));
    assert!(dir_stderr.contains("directory"));

    // 8. apply --prompt with unsupported-only capability fails cleanly without writing untouched copy
    let unsup_out = tmp.path().join("unsup.png");
    let unsup_res = Command::new(bin)
        .args([
            "apply",
            "-i",
            cn_in.to_str().unwrap(),
            "-o",
            unsup_out.to_str().unwrap(),
            "--prompt",
            "证件照换蓝底",
        ])
        .output()
        .expect("run apply unsupported prompt");
    assert!(!unsup_res.status.success());
    assert!(!unsup_out.exists());

    // 9. batch --recursive rejects output_dir nested inside input_dir
    let rec_in = tmp.path().join("rec_in");
    std::fs::create_dir_all(&rec_in).unwrap();
    std::fs::write(rec_in.join("a.png"), &sample).unwrap();
    let rec_err = run_batch(
        &BatchOptions {
            input_dir: rec_in.clone(),
            output_dir: rec_in.join("nested_out"),
            recursive: true,
            overwrite: false,
            format_override: None,
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: None,
        },
        &Recipe::default(),
    );
    assert!(rec_err.is_err());

    // 10. Read-only output directory error mentions the failing output path (Unix)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro_dir = tmp.path().join("readonly_out");
        std::fs::create_dir_all(&ro_dir).unwrap();
        std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let ro_target = ro_dir.join("blocked.png");
        let ro_res = Command::new(bin)
            .args([
                "apply",
                "-i",
                cn_in.to_str().unwrap(),
                "-o",
                ro_target.to_str().unwrap(),
            ])
            .output()
            .expect("run apply readonly");
        std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Skip assertion if running as root (uid 0 ignores chmod 0555)
        if !ro_res.status.success() {
            let err_text = String::from_utf8_lossy(&ro_res.stderr);
            assert!(
                err_text.contains("blocked.png"),
                "expected output path in error, got: {err_text}"
            );
        }
    }
}

#[test]
fn compression_respects_tiny_budgets_and_reports_encoded_pixels() {
    let bytes = generate_sample_png_bytes(180, 120).unwrap();
    for format in [OutputFormat::Png, OutputFormat::Webp, OutputFormat::Jpeg] {
        let opts = EncodeOptions {
            format,
            jpeg_quality: 1,
            target_max_bytes: Some(1024),
        };
        let out = process_bytes(&bytes, &Recipe::default(), opts).unwrap();
        assert!(out.encoded.len() <= 1024);
        assert_eq!(out.image, decode_rgba(&out.encoded).unwrap().0);
        assert!(
            process_bytes(
                &bytes,
                &Recipe::default(),
                EncodeOptions {
                    target_max_bytes: Some(1),
                    ..opts
                }
            )
            .is_err()
        );
    }

    let out = process_bytes(
        &bytes,
        &Recipe::default(),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 20,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!out.report.comparison.identical_pixels);
    assert!(out.report.comparison.psnr_db.is_some());
    let recipe = Recipe {
        strip_metadata: false,
        ..Recipe::default()
    };
    let copy = process_bytes(
        &out.encoded,
        &recipe,
        EncodeOptions {
            format: OutputFormat::Jpeg,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(copy.report.alpha_preserved);
    assert_eq!(copy.encoded, out.encoded);
    assert!(copy.report.warnings.is_empty());
    let reencoded = process_bytes(&out.encoded, &recipe, EncodeOptions::default()).unwrap();
    assert!(
        reencoded
            .report
            .warnings
            .iter()
            .any(|s| s.contains("metadata"))
    );
}

#[test]
fn prompt_overrides_and_conflicting_paths_are_checked_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = generate_sample_png_bytes(120, 80).unwrap();
    let input = dir.path().join("photo.png");
    std::fs::write(&input, &bytes).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        &[
            "apply",
            "-i",
            "photo.png",
            "-o",
            "photo.png",
            "--overwrite",
            "--save-recipe",
            "./photo.png",
        ][..],
        &[
            "apply",
            "-i",
            "photo.png",
            "-o",
            "out.png",
            "--save-recipe",
            "./out.png",
        ],
        &[
            "apply",
            "-i",
            "photo.png",
            "-o",
            "out.png",
            "--format",
            "jpeg",
        ],
        &[
            "apply",
            "-i",
            "photo.png",
            "-o",
            "out.abc",
            "--format",
            "jpeg",
        ],
        &[
            "export-pack",
            "-i",
            "photo.png",
            "-o",
            "pack",
            "--prompt",
            "500kb",
        ],
    ] {
        let result = run(args);
        assert!(!result.status.success(), "{args:?}");
        assert_eq!(std::fs::read(&input).unwrap(), bytes);
        assert!(!dir.path().join("out.png").exists());
    }
    let alias = run(&[
        "apply",
        "-i",
        "photo.png",
        "-o",
        "nested/foo.png",
        "--save-recipe",
        "./nested/../nested/foo.png",
    ]);
    assert!(!alias.status.success());
    assert!(String::from_utf8_lossy(&alias.stderr).contains("--save-recipe"));
    assert!(!dir.path().join("nested/foo.png").exists());

    for base in [
        &["apply", "-i", "photo.png", "-o", "out.png"][..],
        &["batch", "--input-dir", ".", "--output-dir", "converted"],
        &["export-pack", "-i", "photo.png", "-o", "pack"],
    ] {
        for prompt in [
            &["--prompt", "  "][..],
            &["--prompt", "brighten", "--preset", "clean-product"],
            &["--prompt", "证件照换蓝底"],
        ] {
            let result = run(&[base, prompt].concat());
            assert!(!result.status.success(), "{base:?} {prompt:?}");
            assert!(String::from_utf8_lossy(&result.stderr).contains("prompt"));
        }
    }

    std::fs::write(dir.path().join("photo.abc"), &bytes).unwrap();
    assert!(
        !run(&["apply", "-i", "photo.abc", "-o", "out.png"])
            .status
            .success()
    );
    let result = run(&[
        "apply",
        "-i",
        "photo.png",
        "-o",
        "out.png",
        "--prompt",
        "小红书封面 3:4",
        "--resize",
        "72x96",
        "--json",
    ]);
    assert!(result.status.success());
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["after"]["width"], 72);
    assert_eq!(report["after"]["height"], 96);
    assert_eq!(report["applied_operations"].as_array().unwrap().len(), 2);

    std::fs::create_dir(dir.path().join("pack")).unwrap();
    std::fs::write(dir.path().join("pack/sheet.png"), &bytes).unwrap();
    let result = run(&[
        "export-pack",
        "-i",
        "photo.png",
        "-o",
        "pack",
        "--contact-sheet",
        "pack/sheet.png",
    ]);
    assert!(!result.status.success());
    assert_eq!(
        std::fs::read_dir(dir.path().join("pack")).unwrap().count(),
        1
    );
    std::fs::create_dir(dir.path().join("empty")).unwrap();
    assert!(
        !run(&["batch", "--input-dir", "empty", "--output-dir", "converted"])
            .status
            .success()
    );

    std::fs::write(dir.path().join("photo.jpg"), &bytes).unwrap();
    let result = run(&[
        "batch",
        "--input-dir",
        ".",
        "--output-dir",
        "converted",
        "--format",
        "jpeg",
        "--overwrite",
    ]);
    assert!(!result.status.success());
    assert!(!dir.path().join("converted/photo.jpg").exists());
}

#[test]
fn parser_prioritizes_explicit_units_and_preserves_no_crop() {
    assert_eq!(
        suggest_recipe_offline("compress 4k photo to 500kb").suggested_target_kb,
        Some(500)
    );
    assert_eq!(
        suggest_recipe_offline("500kb").suggested_target_kb,
        Some(500)
    );
    assert!(
        suggest_recipe_offline("小红书封面3:4宽800")
            .recipe
            .operations
            .iter()
            .any(|op| matches!(
                op,
                Operation::Resize {
                    width: Some(800),
                    height: None,
                    ..
                }
            ))
    );
    assert!(
        suggest_recipe_offline("desaturate")
            .recipe
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Saturation { amount } if *amount < 0.0))
    );
    for prompt in ["不要裁剪，头像", "no crop, cover 800x600"] {
        assert!(
            !suggest_recipe_offline(prompt)
                .recipe
                .operations
                .iter()
                .any(|op| matches!(
                    op,
                    Operation::CenterCrop { .. }
                        | Operation::Resize {
                            fit: ResizeFit::Cover,
                            ..
                        }
                ))
        );
    }
}

fn dir_entries(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn atomic_write_replaces_whole_file_and_leaves_no_temp() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("out.png");
    pixelpatch::fsutil::write_atomic(&dest, b"first version, longer content").unwrap();
    pixelpatch::fsutil::write_atomic(&dest, b"second").unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"second");
    assert_eq!(dir_entries(tmp.path()), vec!["out.png".to_string()]);
}

#[cfg(unix)]
#[test]
fn failed_overwrite_keeps_previous_output_intact() {
    use std::os::unix::fs::PermissionsExt;

    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("in.png");
    std::fs::write(&input, generate_sample_png_bytes(64, 48).unwrap()).unwrap();
    let out_dir = tmp.path().join("locked");
    std::fs::create_dir(&out_dir).unwrap();
    let dest = out_dir.join("out.png");
    std::fs::write(&dest, b"previous good output").unwrap();

    std::fs::set_permissions(&out_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    // Root ignores directory permissions, so the failure cannot be simulated there.
    let probe = out_dir.join("probe");
    if std::fs::write(&probe, b"x").is_ok() {
        std::fs::remove_file(&probe).unwrap();
        std::fs::set_permissions(&out_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }

    // Output is staged in a sibling temp file, so a directory that refuses new
    // files (like a full disk) must fail the write without touching `dest`.
    let lib_err = pixelpatch::fsutil::write_atomic(&dest, b"new");
    let cli = Command::new(bin)
        .args([
            "apply",
            "-i",
            input.to_str().unwrap(),
            "-o",
            dest.to_str().unwrap(),
            "--preset",
            "clean-product",
            "--overwrite",
        ])
        .output()
        .expect("run apply");
    let kept = std::fs::read(&dest).unwrap();
    let entries = dir_entries(&out_dir);
    std::fs::set_permissions(&out_dir, std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(lib_err.is_err());
    assert!(!cli.status.success());
    assert!(String::from_utf8_lossy(&cli.stderr).contains("Permission denied"));
    assert_eq!(kept, b"previous good output");
    assert_eq!(entries, vec!["out.png".to_string()]);
}

#[test]
fn save_recipe_warns_that_size_budget_is_not_stored() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("in.png");
    std::fs::write(&input, generate_sample_png_bytes(64, 48).unwrap()).unwrap();
    let recipe_path = tmp.path().join("saved.json");
    let out = Command::new(bin)
        .args([
            "apply",
            "-i",
            input.to_str().unwrap(),
            "-o",
            tmp.path().join("out.jpg").to_str().unwrap(),
            "--prompt",
            "提亮，压到 300KB",
            "--save-recipe",
            recipe_path.to_str().unwrap(),
        ])
        .output()
        .expect("run apply");
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("300 KB size limit is not saved"),
        "{stderr}"
    );
    assert!(stderr.contains("--target-kb 300"), "{stderr}");

    let plain = Command::new(bin)
        .args([
            "apply",
            "-i",
            input.to_str().unwrap(),
            "-o",
            tmp.path().join("plain.png").to_str().unwrap(),
            "--preset",
            "clean-product",
            "--save-recipe",
            tmp.path().join("plain.json").to_str().unwrap(),
        ])
        .output()
        .expect("run apply");
    assert!(plain.status.success());
    assert!(!String::from_utf8_lossy(&plain.stderr).contains("size limit"));
}

#[test]
fn batch_rerun_counts_existing_outputs_as_skipped_not_failed() {
    let tmp = tempfile::tempdir().unwrap();
    let input_dir = tmp.path().join("raw");
    let output_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&input_dir).unwrap();
    for name in ["a.png", "b.png", "c.png"] {
        std::fs::write(
            input_dir.join(name),
            generate_sample_png_bytes(48, 32).unwrap(),
        )
        .unwrap();
    }
    let options = BatchOptions {
        input_dir: input_dir.clone(),
        output_dir: output_dir.clone(),
        recursive: false,
        overwrite: false,
        format_override: None,
        jpeg_quality: 90,
        target_max_bytes: None,
        contact_sheet: None,
    };
    let recipe = find_preset("clean-product").unwrap().recipe;
    let first = run_batch(&options, &recipe).unwrap();
    assert_eq!((first.succeeded, first.skipped, first.failed), (3, 0, 0));
    assert!(
        first.bytes_line().starts_with("Total bytes: "),
        "{}",
        first.bytes_line()
    );
    assert_eq!(first.counts_line(), "3 written · 0 failed");

    let kept = std::fs::read(output_dir.join("a.png")).unwrap();
    std::fs::remove_file(output_dir.join("c.png")).unwrap();
    let second = run_batch(&options, &recipe).unwrap();
    assert_eq!((second.succeeded, second.skipped, second.failed), (1, 2, 0));
    assert_eq!(
        second.counts_line(),
        "1 written · 2 skipped (kept, not compared with this recipe) · 0 failed"
    );
    assert!(second.bytes_line().starts_with("Total bytes: "));
    assert!(second.items.iter().all(|item| item.error.is_none()));
    assert_eq!(second.audit.as_ref().unwrap().failed, 0);
    assert_eq!(std::fs::read(output_dir.join("a.png")).unwrap(), kept);
}

#[test]
fn batch_cli_exit_code_ignores_skipped_but_not_failures() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let input_dir = tmp.path().join("raw");
    let output_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&input_dir).unwrap();
    std::fs::write(
        input_dir.join("a.png"),
        generate_sample_png_bytes(48, 32).unwrap(),
    )
    .unwrap();
    let run = || {
        Command::new(bin)
            .args([
                "batch",
                "--input-dir",
                input_dir.to_str().unwrap(),
                "--output-dir",
                output_dir.to_str().unwrap(),
                "--preset",
                "clean-product",
            ])
            .output()
            .expect("run batch")
    };
    let first = run();
    let stdout = String::from_utf8_lossy(&first.stdout);
    assert!(first.status.success(), "{stdout}");
    assert!(stdout.contains("  Total bytes: "), "{stdout}");
    assert!(!stdout.contains("No new files written"), "{stdout}");

    let rerun = run();
    let stdout = String::from_utf8_lossy(&rerun.stdout);
    assert!(rerun.status.success(), "{stdout}");
    assert!(
        stdout.contains("0 written · 1 skipped (kept, not compared with this recipe) · 0 failed"),
        "{stdout}"
    );
    // An all-skipped rerun must not print the confusing `0 B -> 0 B`.
    assert!(stdout.contains("  No new files written\n"), "{stdout}");
    assert!(!stdout.contains("Total bytes"), "{stdout}");

    std::fs::write(input_dir.join("broken.png"), b"not an image").unwrap();
    let broken = run();
    let stdout = String::from_utf8_lossy(&broken.stdout);
    assert!(!broken.status.success());
    assert!(
        stdout.starts_with(
            "Batch complete (images): 0 written · 1 skipped · processing failures: 1 in "
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("No new files written"), "{stdout}");
    let stderr = String::from_utf8_lossy(&broken.stderr);
    assert!(stderr.contains("broken.png"), "{stderr}");
    assert_eq!(
        stderr.lines().last().unwrap(),
        "error: batch completed with errors: processing failures: 1 · images written: 0"
    );
}

#[test]
fn batch_rerun_audit_gate_still_judges_skipped_outputs() {
    // Round 6: a rerun used to skip every file and audit nothing, so
    // `--fail-on fail` passed on outputs that had just failed the gate.
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let input_dir = tmp.path().join("raw");
    let output_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&input_dir).unwrap();
    std::fs::write(
        input_dir.join("a.png"),
        generate_sample_png_bytes(640, 420).unwrap(),
    )
    .unwrap();
    let run = || {
        Command::new(bin)
            .args([
                "batch",
                "--input-dir",
                input_dir.to_str().unwrap(),
                "--output-dir",
                output_dir.to_str().unwrap(),
                "--preset",
                "clean-product",
                "--audit-profile",
                "ecommerce",
                "--max-kb",
                "1",
                "--fail-on",
                "fail",
            ])
            .output()
            .expect("run batch")
    };
    let first = run();
    assert!(!first.status.success(), "first run must trip the 1 KB gate");
    let written = std::fs::read(output_dir.join("a.png")).unwrap();

    let rerun = run();
    let stdout = String::from_utf8_lossy(&rerun.stdout);
    let stderr = String::from_utf8_lossy(&rerun.stderr);
    assert!(
        stdout.starts_with(
            "Batch complete (images): 0 written · 1 skipped · quality failures: 1 (skipped: 1) in "
        ),
        "{stdout}"
    );
    assert!(
        !rerun.status.success(),
        "rerun must still fail the gate\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("size_budget_exceeded"), "{stdout}");
    // The skipped output is audited read-only, never rewritten.
    assert_eq!(std::fs::read(output_dir.join("a.png")).unwrap(), written);
}

fn heic_like_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&24u32.to_be_bytes());
    bytes.extend_from_slice(b"ftypheic");
    bytes.extend_from_slice(&0u32.to_be_bytes());
    bytes.extend_from_slice(b"mif1heic");
    bytes.extend_from_slice(&[0u8; 32]);
    bytes
}

#[test]
fn heic_input_is_reported_clearly_everywhere() {
    use pixelpatch::ops::sniff_unsupported_container;
    assert_eq!(
        sniff_unsupported_container(&heic_like_bytes()),
        Some("HEIC/HEIF")
    );
    let mut avif = heic_like_bytes();
    avif[8..12].copy_from_slice(b"avif");
    avif[16..24].copy_from_slice(b"avifmif1");
    assert_eq!(sniff_unsupported_container(&avif), Some("AVIF"));
    assert_eq!(
        sniff_unsupported_container(&generate_sample_png_bytes(16, 16).unwrap()),
        None
    );

    // Decoding bytes (Studio upload or a renamed .jpg) names the format.
    let err = decode_rgba(&heic_like_bytes()).unwrap_err().to_string();
    assert!(err.contains("HEIC/HEIF images are not supported"), "{err}");
    assert!(err.contains("Convert it to JPEG"), "{err}");
    let err = decode_rgba(b"definitely not an image")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a recognized image"), "{err}");

    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let tmp = tempfile::tempdir().unwrap();
    let heic = tmp.path().join("IMG_0001.HEIC");
    std::fs::write(&heic, heic_like_bytes()).unwrap();
    let out = Command::new(bin)
        .args(["apply", "-i", heic.to_str().unwrap(), "-o"])
        .arg(tmp.path().join("x.png"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("HEIC/HEIF images are not supported"),
        "{stderr}"
    );
    assert!(!tmp.path().join("x.png").exists());

    // Batch counts HEIC files as failed instead of silently ignoring them.
    let input_dir = tmp.path().join("phone");
    std::fs::create_dir_all(&input_dir).unwrap();
    std::fs::write(input_dir.join("IMG_0002.heic"), heic_like_bytes()).unwrap();
    std::fs::write(
        input_dir.join("IMG_0003.png"),
        generate_sample_png_bytes(48, 32).unwrap(),
    )
    .unwrap();
    let options = BatchOptions {
        input_dir: input_dir.clone(),
        output_dir: tmp.path().join("dist"),
        recursive: false,
        overwrite: false,
        format_override: None,
        jpeg_quality: 90,
        target_max_bytes: None,
        contact_sheet: None,
    };
    let summary = run_batch(&options, &Recipe::default()).unwrap();
    assert_eq!((summary.succeeded, summary.failed), (1, 1));
    let failed = summary.items.iter().find(|i| !i.ok).unwrap();
    assert!(failed.input.ends_with("IMG_0002.heic"));
    assert!(
        failed
            .error
            .as_deref()
            .unwrap()
            .contains("HEIC/HEIF images are not supported")
    );
    assert!(!tmp.path().join("dist/IMG_0002.png").exists());
}

#[test]
fn sharpen_output_matches_full_frame_reference_blur() {
    // The blur keeps a ring of horizontal rows instead of a full-frame f32
    // buffer. This reference is the previous full-frame implementation; any
    // drift would change recipe output bytes across releases.
    fn reference_sharpen(img: &image::RgbaImage, amount: f32, sigma: f32) -> image::RgbaImage {
        let (w, h) = img.dimensions();
        let radius = (sigma * 2.5).ceil().max(1.0) as i32;
        let denom = 2.0 * sigma * sigma;
        let mut kernel: Vec<f32> = (-radius..=radius)
            .map(|i| (-((i * i) as f32) / denom).exp())
            .collect();
        let ksum: f32 = kernel.iter().sum();
        for k in &mut kernel {
            *k /= ksum;
        }
        let src = img.as_raw();
        let (wu, hu) = (w as usize, h as usize);
        let mut horiz = vec![[0.0f32; 4]; wu * hu];
        for y in 0..hu {
            for x in 0..wu {
                let (mut r, mut g, mut b, mut ws) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for k in -radius..=radius {
                    let sx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                    let i = (y * wu + sx) * 4;
                    let wt = kernel[(k + radius) as usize]
                        * (src[i + 3] as f32 * (1.0 / 255.0)).max(0.001);
                    r += src[i] as f32 * wt;
                    g += src[i + 1] as f32 * wt;
                    b += src[i + 2] as f32 * wt;
                    ws += wt;
                }
                let inv = if ws > 0.0 { 1.0 / ws } else { 0.0 };
                horiz[y * wu + x] = [r * inv, g * inv, b * inv, src[(y * wu + x) * 4 + 3] as f32];
            }
        }
        let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        let mut out = img.clone();
        for y in 0..hu {
            for x in 0..wu {
                let (mut r, mut g, mut b, mut ws) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for k in -radius..=radius {
                    let sy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                    let p = horiz[sy * wu + x];
                    let wt = kernel[(k + radius) as usize] * (p[3] * (1.0 / 255.0)).max(0.001);
                    r += p[0] * wt;
                    g += p[1] * wt;
                    b += p[2] * wt;
                    ws += wt;
                }
                let inv = if ws > 0.0 { 1.0 / ws } else { 0.0 };
                let blur = [c(r * inv), c(g * inv), c(b * inv)];
                let px = out.get_pixel_mut(x as u32, y as u32);
                let [pr, pg, pb, pa] = px.0;
                if pa == 0 {
                    continue;
                }
                px.0 = [
                    c(pr as f32 + amount * (pr as f32 - blur[0] as f32)),
                    c(pg as f32 + amount * (pg as f32 - blur[1] as f32)),
                    c(pb as f32 + amount * (pb as f32 - blur[2] as f32)),
                    pa,
                ];
            }
        }
        out
    }

    for (w, h) in [(97u32, 61u32), (5, 3), (1, 40), (40, 1)] {
        let img = generate_alpha_fixture(w, h);
        for (amount, radius) in [(0.45f32, 1.0f32), (1.2, 3.0), (2.0, 5.0)] {
            let got = apply_operation(&img, &Operation::Sharpen { amount, radius }).unwrap();
            assert_eq!(
                got.as_raw(),
                reference_sharpen(&img, amount, radius).as_raw(),
                "{w}x{h} amount={amount} radius={radius}"
            );
        }
    }
}

#[test]
fn ai_endpoint_garbage_or_unreachable_falls_back_with_clear_reason() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut buf = vec![0u8; 64 * 1024];
        let n = conn.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        let body = br#"{"choices": [ {"oops":"#;
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        conn.write_all(head.as_bytes()).unwrap();
        conn.write_all(body).unwrap();
        request
    });

    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let suggest = |url: String| {
        let out = Command::new(bin)
            .args(["suggest", "小红书封面 3:4，压到 500KB 以内", "--json"])
            .env("PIXELPATCH_AI_URL", url)
            .output()
            .unwrap();
        assert!(out.status.success());
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };

    let garbage = suggest(format!("http://{addr}"));
    assert_eq!(garbage["source"], "offline_rules");
    assert_eq!(garbage["suggested_target_kb"], 500);
    let reason = garbage["fallback_reason"].as_str().unwrap();
    assert!(reason.contains("not OpenAI-compatible JSON"), "{reason}");
    // Only text leaves the machine: the request is a small JSON chat body.
    let request = server.join().unwrap();
    assert!(request.contains("User intent: 小红书封面"), "{request}");
    assert!(request.len() < 8 * 1024);

    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = closed.local_addr().unwrap();
    drop(closed);
    let refused = suggest(format!("http://{dead}"));
    assert_eq!(refused["source"], "offline_rules");
    let reason = refused["fallback_reason"].as_str().unwrap();
    assert!(reason.contains("could not connect"), "{reason}");
}

#[test]
fn recipe_rejects_misspelled_fields_and_non_object_json() {
    // A typo used to be silently ignored and produced an unedited image.
    for (raw, needle) in [
        (
            r#"{"version":1,"operation":[{"op":"grayscale"}]}"#,
            "unknown field `operation`",
        ),
        (
            r#"{"version":1,"operations":[{"op":"sharpen","amount":1,"radus":2}]}"#,
            "unknown field `radus`",
        ),
        (
            r#"{"version":1,"operations":[{"op":"exposure","stops":0.1,"stop":2}]}"#,
            "unknown field `stop`",
        ),
        (
            r#"{"version":1,"operations":[{"op":"grayscale","amount":1}]}"#,
            "unknown field `amount`",
        ),
        ("[]", "must be a JSON object"),
        ("  [1, null]", "must be a JSON object"),
    ] {
        let err = Recipe::from_json_str(raw).expect_err(raw).to_string();
        assert!(err.contains(needle), "{raw} -> {err}");
    }

    // Every shipped example and built-in preset still parses.
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/examples")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") {
            let raw = std::fs::read_to_string(&path).unwrap();
            Recipe::from_json_str(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
    }
    for preset in pixelpatch::recipe::builtin_presets() {
        let json = preset.recipe.to_json_pretty().unwrap();
        assert_eq!(Recipe::from_json_str(&json).unwrap(), preset.recipe);
    }
}

#[test]
fn cli_recipe_errors_are_printed_once() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.png");
    std::fs::write(&input, generate_sample_png_bytes(64, 48).unwrap()).unwrap();
    let recipe = dir.path().join("bad.json");
    std::fs::write(&recipe, r#"{"version":1,"operations":[{"op":"exposure"}]}"#).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .args(["apply", "-i"])
        .arg(&input)
        .arg("-o")
        .arg(dir.path().join("out.png"))
        .arg("-r")
        .arg(&recipe)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        stderr.matches("missing field `stops`").count(),
        1,
        "{stderr}"
    );
    assert!(!dir.path().join("out.png").exists());
}

#[test]
fn contact_sheet_paths_must_be_png() {
    let dir = tempfile::tempdir().unwrap();
    let input_dir = dir.path().join("in");
    std::fs::create_dir(&input_dir).unwrap();
    let input = input_dir.join("a.png");
    std::fs::write(&input, generate_sample_png_bytes(96, 64).unwrap()).unwrap();
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let run = |args: &[&std::ffi::OsStr]| Command::new(bin).args(args).output().unwrap();
    let os = |s: &str| std::ffi::OsString::from(s);

    let sheet_jpg = dir.path().join("sheet.jpg");
    let out = run(&[
        &os("contact-sheet"),
        &os("-i"),
        input_dir.as_os_str(),
        &os("-o"),
        sheet_jpg.as_os_str(),
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("use a `.png` path"));
    assert!(!sheet_jpg.exists());

    let pack_dir = dir.path().join("pack");
    let sheet_webp = pack_dir.join("sheet.webp");
    let out = run(&[
        &os("export-pack"),
        &os("-i"),
        input.as_os_str(),
        &os("-o"),
        pack_dir.as_os_str(),
        &os("--contact-sheet"),
        sheet_webp.as_os_str(),
    ]);
    assert!(!out.status.success());
    // Rejected before any variant is written.
    assert!(!pack_dir.exists());

    let batch_out = dir.path().join("dist");
    let out = run(&[
        &os("batch"),
        &os("-i"),
        input_dir.as_os_str(),
        &os("-o"),
        batch_out.as_os_str(),
        &os("--contact-sheet"),
        dir.path().join("b.JPG").as_os_str(),
    ]);
    assert!(!out.status.success());
    assert!(!batch_out.exists());

    let sheet_png = dir.path().join("Sheet.PNG");
    let out = run(&[
        &os("contact-sheet"),
        &os("-i"),
        input_dir.as_os_str(),
        &os("-o"),
        sheet_png.as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(std::fs::read(&sheet_png).unwrap().starts_with(b"\x89PNG"));
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = kind.to_vec();
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32_ieee(&crc_input).to_be_bytes());
    out
}

/// A PNG header that declares `width`x`height` RGB pixels and carries no pixel data.
fn png_header_only(width: u32, height: u32) -> Vec<u8> {
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(png_chunk(b"IHDR", &ihdr));
    png.extend(png_chunk(b"IDAT", &[]));
    png.extend(png_chunk(b"IEND", &[]));
    png
}

#[test]
fn decode_rejects_images_over_the_pixel_cap_before_allocating() {
    // 400 MP declared in under 100 bytes. Without the cap a valid file like
    // this (1.1 MB of zeros once compressed) drove the CLI to 5 GB RSS and
    // two Studio batch uploads to 8.9 GB.
    let err = decode_rgba(&png_header_only(20_000, 20_000))
        .unwrap_err()
        .to_string();
    assert!(err.contains("20000x20000"), "{err}");
    assert!(err.contains("at most 200 MP"), "{err}");

    // A wide panorama under the pixel cap still reaches the pixel decoder,
    // which reports the missing data instead of the size cap.
    let err = decode_rgba(&png_header_only(30_000, 2_000))
        .unwrap_err()
        .to_string();
    assert!(!err.contains("at most 200 MP"), "{err}");

    // Barely over 200 MP rounds up so the message never contradicts itself with "(200 MP); ... at most 200 MP".
    let err = decode_rgba(&png_header_only(20_001, 10_001))
        .unwrap_err()
        .to_string();
    assert!(err.contains("201 MP"), "{err}");
    assert!(!err.contains("(200 MP)"), "{err}");
}

#[test]
fn audit_upscale_ratio_tracks_pad_square_crop_and_target_kb_downscale() {
    let ecommerce = find_audit_profile("ecommerce").unwrap();

    // 1. PadSquare on a wide 1200x600 source downscales content to 908x454 (0.76x) inside 1080x1080.
    // Must NOT emit a false-positive upscale_risk warning.
    let wide = generate_sample_png_bytes(1200, 600).unwrap();
    let pad_recipe = find_preset("marketplace-square").unwrap().recipe;
    let padded = process_bytes(&wide, &pad_recipe, EncodeOptions::default()).unwrap();
    assert_eq!(padded.report.effective_scale_ratio, Some(0.76));
    let padded_audit = audit_processed_item(
        "pad-wide",
        "pad-wide",
        "pad-wide.png",
        &padded.image,
        &padded.report,
        &ecommerce.policy,
    );
    assert_eq!(padded_audit.upscale_ratio, Some(0.76));
    assert!(
        !padded_audit
            .findings
            .iter()
            .any(|f| f.code == "upscale_risk"),
        "unexpected upscale_risk: {:?}",
        padded_audit.findings
    );

    // 2. PadSquare on a 400x200 source upscales content to 908x454 (2.27x, not canvas 5.40x).
    let small_wide = generate_sample_png_bytes(400, 200).unwrap();
    let padded_small = process_bytes(&small_wide, &pad_recipe, EncodeOptions::default()).unwrap();
    assert_eq!(padded_small.report.effective_scale_ratio, Some(2.27));
    let padded_small_audit = audit_processed_item(
        "pad-small",
        "pad-small",
        "pad-small.png",
        &padded_small.image,
        &padded_small.report,
        &ecommerce.policy,
    );
    assert_eq!(padded_small_audit.upscale_ratio, Some(2.27));
    let upscale_finding = padded_small_audit
        .findings
        .iter()
        .find(|f| f.code == "upscale_risk")
        .expect("expected upscale_risk for 2.27x");
    assert_eq!(upscale_finding.severity, AuditSeverity::Warn);

    // 3. Crop 200x200 from 1000x1000 then Resize to 540x540 is a 2.70x content upscale (Fail >= 2.5x),
    // even though final canvas 540x540 is smaller than source 1000x1000.
    let big = generate_sample_png_bytes(1000, 1000).unwrap();
    let crop_resize = Recipe::new(
        "Crop then upscale",
        vec![
            Operation::Crop {
                x: 100,
                y: 100,
                width: 200,
                height: 200,
            },
            Operation::Resize {
                width: Some(540),
                height: Some(540),
                fit: ResizeFit::Exact,
            },
        ],
    );
    let cropped = process_bytes(&big, &crop_resize, EncodeOptions::default()).unwrap();
    assert_eq!(cropped.report.effective_scale_ratio, Some(2.7));
    let cropped_audit = audit_processed_item(
        "crop-up",
        "crop-up",
        "crop-up.png",
        &cropped.image,
        &cropped.report,
        &ecommerce.policy,
    );
    assert_eq!(cropped_audit.upscale_ratio, Some(2.7));
    let crop_finding = cropped_audit
        .findings
        .iter()
        .find(|f| f.code == "upscale_risk")
        .expect("expected upscale_risk for cropped 2.70x upscale");
    assert_eq!(crop_finding.severity, AuditSeverity::Fail);

    // 4. Target-KB downscaling reduces effective_scale_ratio below the pre-budget resize scale.
    let xhs_recipe = Recipe::new(
        "3:4 cover",
        vec![
            Operation::CenterCrop {
                aspect_w: 3,
                aspect_h: 4,
            },
            Operation::Resize {
                width: Some(1080),
                height: Some(1440),
                fit: ResizeFit::Cover,
            },
        ],
    );
    let src_1200 = generate_sample_png_bytes(1200, 800).unwrap();
    let budgeted = process_bytes(
        &src_1200,
        &xhs_recipe,
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: Some(8 * 1024),
        },
    )
    .unwrap();
    assert!(
        budgeted.report.effective_scale_ratio.unwrap() < 1.8,
        "expected target_max_bytes downscale to lower effective_scale_ratio, got {:?}",
        budgeted.report.effective_scale_ratio
    );
}

#[test]
fn detect_embedded_metadata_covers_gif_png_time_and_extended_xmp() {
    // 1. PNG tIME, post-IDAT iTXt (XMP), and post-IDAT eXIf chunks.
    let base_png = generate_sample_png_bytes(64, 64).unwrap();
    let iend_pos = base_png.len() - 12;
    let time_chunk = png_chunk(b"tIME", &[0x07, 0xEA, 12, 25, 12, 0, 0]);
    let mut png_with_time = Vec::new();
    png_with_time.extend_from_slice(&base_png[..iend_pos]);
    png_with_time.extend_from_slice(&time_chunk);
    png_with_time.extend_from_slice(&base_png[iend_pos..]);
    let scan_time = detect_embedded_metadata(&png_with_time);
    assert!(scan_time.has_metadata);
    assert!(scan_time.markers.iter().any(|m| m == "PNG:tIME"));

    let mut itxt_payload = b"XML:com.adobe.xmp\0\0\0\0\0".to_vec();
    itxt_payload.extend_from_slice(b"<x:xmpmeta/>");
    let mut png_post_idat_xmp = Vec::new();
    png_post_idat_xmp.extend_from_slice(&base_png[..iend_pos]);
    png_post_idat_xmp.extend_from_slice(&png_chunk(b"iTXt", &itxt_payload));
    png_post_idat_xmp.extend_from_slice(&base_png[iend_pos..]);
    let scan_xmp = detect_embedded_metadata(&png_post_idat_xmp);
    assert!(scan_xmp.has_metadata);
    assert!(scan_xmp.markers.iter().any(|m| m == "PNG:iTXt"));

    // 2. JPEG Extended XMP APP1 segment is labeled JPEG:XMP.
    let base_jpg = encode_image(
        &generate_sample_photo(64, 64),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 85,
            target_max_bytes: None,
        },
    )
    .unwrap()
    .0;
    let ext_xmp = b"http://ns.adobe.com/xmp/extension/\x00guid-123456789012345678901234567<x/>";
    let mut jpg_ext_xmp = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpg_ext_xmp.extend_from_slice(&((ext_xmp.len() + 2) as u16).to_be_bytes());
    jpg_ext_xmp.extend_from_slice(ext_xmp);
    jpg_ext_xmp.extend_from_slice(&base_jpg[2..]);
    let scan_jpg = detect_embedded_metadata(&jpg_ext_xmp);
    assert!(scan_jpg.has_metadata);
    assert!(scan_jpg.markers.iter().any(|m| m == "JPEG:XMP"));

    // 3. Minimal valid 1x1 GIF89a with NETSCAPE2.0 (not metadata), Comment (GIF:COM), and XMP (GIF:XMP).
    let minimal_gif_head: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255,
    ];
    let gif_frame: &[u8] = &[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C, 0x01, 0x00];
    let netscape_ext: &[u8] = &[
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 3, 1,
        0, 0, 0,
    ];

    let mut gif_clean = Vec::new();
    gif_clean.extend_from_slice(minimal_gif_head);
    gif_clean.extend_from_slice(netscape_ext);
    gif_clean.extend_from_slice(gif_frame);
    gif_clean.push(0x3B);
    assert!(!detect_embedded_metadata(&gif_clean).has_metadata);

    // GIF with Comment Extension + Adobe XMP Application Extension (with magic trailer)
    let mut gif_dirty = Vec::new();
    gif_dirty.extend_from_slice(minimal_gif_head);
    gif_dirty.extend_from_slice(gif_frame);
    // Adobe XMP extension with raw packet + 258-byte magic trailer
    gif_dirty.extend_from_slice(&[0x21, 0xFF, 0x0B]);
    gif_dirty.extend_from_slice(b"XMP DataXMP");
    gif_dirty.extend_from_slice(b"<?xpacket begin=\"\"?><x:xmpmeta/><?xpacket end=\"w\"?>");
    gif_dirty.push(0x01);
    for b in (0u8..=255u8).rev() {
        gif_dirty.push(b);
    }
    gif_dirty.push(0x00);
    // Comment extension placed AFTER XMP to verify parser stays synchronized
    gif_dirty.extend_from_slice(&[0x21, 0xFE, 6]);
    gif_dirty.extend_from_slice(b"secret");
    gif_dirty.push(0x00);
    gif_dirty.push(0x3B);

    let scan_gif = detect_embedded_metadata(&gif_dirty);
    assert!(scan_gif.has_metadata);
    assert!(
        scan_gif.markers.iter().any(|m| m == "GIF:XMP"),
        "{:?}",
        scan_gif.markers
    );
    assert!(
        scan_gif.markers.iter().any(|m| m == "GIF:COM"),
        "{:?}",
        scan_gif.markers
    );
}

#[test]
fn keep_metadata_passthrough_audit_matches_standalone_audit() {
    let tmp = tempfile::tempdir().unwrap();
    let in_dir = tmp.path().join("in");
    let out_dir = tmp.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();

    // Clean PNG (no embedded metadata)
    let clean_png = generate_sample_png_bytes(420, 300).unwrap();
    std::fs::write(in_dir.join("clean.png"), &clean_png).unwrap();

    // Dirty PNG (contains tEXt chunk)
    let iend_pos = clean_png.len() - 12;
    let mut dirty_png = Vec::new();
    dirty_png.extend_from_slice(&clean_png[..iend_pos]);
    dirty_png.extend_from_slice(&png_chunk(b"tEXt", b"Author\0Jane"));
    dirty_png.extend_from_slice(&clean_png[iend_pos..]);
    std::fs::write(in_dir.join("dirty.png"), &dirty_png).unwrap();

    let recipe = Recipe {
        strip_metadata: false,
        ..Recipe::default()
    };
    let ecommerce = find_audit_profile("ecommerce").unwrap();
    let summary = pixelpatch::batch::run_batch_with_audit(
        &BatchOptions {
            input_dir: in_dir,
            output_dir: out_dir.clone(),
            recursive: false,
            overwrite: false,
            format_override: None,
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: None,
        },
        &recipe,
        &ecommerce.id,
        &ecommerce.policy,
    )
    .unwrap();

    let batch_audit = summary.audit.unwrap();
    let standalone_audit =
        pixelpatch::audit::audit_path(&out_dir, false, &ecommerce.id, &ecommerce.policy).unwrap();

    let clean_batch = batch_audit
        .items
        .iter()
        .find(|i| i.filename == "clean.png")
        .unwrap();
    let clean_standalone = standalone_audit
        .items
        .iter()
        .find(|i| i.filename == "clean.png")
        .unwrap();
    assert!(clean_batch.metadata_stripped);
    assert_eq!(
        clean_batch.metadata_stripped,
        clean_standalone.metadata_stripped
    );
    assert!(
        !clean_batch
            .findings
            .iter()
            .any(|f| f.code == "metadata_present")
    );

    let dirty_batch = batch_audit
        .items
        .iter()
        .find(|i| i.filename == "dirty.png")
        .unwrap();
    let dirty_standalone = standalone_audit
        .items
        .iter()
        .find(|i| i.filename == "dirty.png")
        .unwrap();
    assert!(!dirty_batch.metadata_stripped);
    assert_eq!(
        dirty_batch.metadata_stripped,
        dirty_standalone.metadata_stripped
    );
    let batch_msg = &dirty_batch
        .findings
        .iter()
        .find(|f| f.code == "metadata_present")
        .unwrap()
        .message;
    assert!(batch_msg.contains("PNG:tEXt"), "{batch_msg}");
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn batch_detects_outputs_that_differ_only_in_case() {
    // APFS and NTFS ignore case: `Photo.png` -> `Photo.jpg` and `photo.jpg`
    // are one file. Before the fix the second job was "skipped" against the
    // first job's output, and an in-place --overwrite run replaced the
    // unrelated original `photo.jpg`.
    let tmp = tempfile::tempdir().unwrap();
    let in_dir = tmp.path().join("in");
    std::fs::create_dir_all(&in_dir).unwrap();
    std::fs::write(
        in_dir.join("Photo.png"),
        generate_sample_png_bytes(96, 72).unwrap(),
    )
    .unwrap();
    let jpeg = encode_image(
        &generate_sample_photo(120, 80),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap()
    .0;
    std::fs::write(in_dir.join("photo.jpg"), &jpeg).unwrap();
    let recipe = find_preset("clean-product").unwrap().recipe;

    for (output_dir, overwrite) in [(tmp.path().join("out"), false), (in_dir.clone(), true)] {
        let err = run_batch(
            &BatchOptions {
                input_dir: in_dir.clone(),
                output_dir,
                recursive: false,
                overwrite,
                format_override: Some(OutputFormat::Jpeg),
                jpeg_quality: 90,
                target_max_bytes: None,
                contact_sheet: None,
            },
            &recipe,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("multiple files would overwrite"), "{err}");
    }
    assert_eq!(std::fs::read(in_dir.join("photo.jpg")).unwrap(), jpeg);
}

#[test]
fn opaque_pad_square_reports_alpha_flattened_in_report_and_audit() {
    let alpha_img = generate_alpha_fixture(120, 80);
    let (alpha_png, _) = encode_image(&alpha_img, EncodeOptions::default()).unwrap();

    // 1. Opaque white pad_square (marketplace-square) flattens transparency even when saved as PNG.
    let mkt = find_preset("marketplace-square").unwrap();
    let mkt_out = process_bytes(&alpha_png, &mkt.recipe, EncodeOptions::default()).unwrap();
    assert!(mkt_out.report.before.has_alpha);
    assert!(!mkt_out.report.after.has_alpha);
    assert!(!mkt_out.report.alpha_preserved);

    let balanced = find_audit_profile("balanced").unwrap();
    let warn_audit = pixelpatch::audit::audit_processed_item_with_bytes(
        "mkt",
        "Marketplace",
        "mkt.png",
        &mkt_out.image,
        &mkt_out.encoded,
        &mkt_out.report,
        &balanced.policy,
    );
    let finding = warn_audit
        .findings
        .iter()
        .find(|f| f.code == "alpha_flattened")
        .expect("opaque pad_square on transparent source must report alpha_flattened");
    assert_eq!(finding.severity, AuditSeverity::Warn);
    assert!(
        finding.message.contains("opaque background"),
        "expected non-JPEG alpha flattening message, got: {}",
        finding.message
    );

    let strict = find_audit_profile("strict").unwrap();
    let fail_audit = pixelpatch::audit::audit_processed_item_with_bytes(
        "mkt",
        "Marketplace",
        "mkt.png",
        &mkt_out.image,
        &mkt_out.encoded,
        &mkt_out.report,
        &strict.policy,
    );
    assert_eq!(fail_audit.status, AuditSeverity::Fail);
    assert!(
        fail_audit
            .findings
            .iter()
            .any(|f| f.code == "alpha_flattened" && f.severity == AuditSeverity::Fail)
    );

    // 2. Transparent pad_square background preserves alpha and does not trigger alpha_flattened.
    let transparent_pad = Recipe::new(
        "Transparent Pad",
        vec![Operation::PadSquare {
            size: 160,
            padding_percent: 8.0,
            background: [0, 0, 0, 0],
        }],
    );
    let tp_out = process_bytes(&alpha_png, &transparent_pad, EncodeOptions::default()).unwrap();
    assert!(tp_out.report.after.has_alpha);
    assert!(tp_out.report.alpha_preserved);
    let tp_audit = pixelpatch::audit::audit_processed_item_with_bytes(
        "tp",
        "Transparent Pad",
        "tp.png",
        &tp_out.image,
        &tp_out.encoded,
        &tp_out.report,
        &strict.policy,
    );
    assert!(
        !tp_audit
            .findings
            .iter()
            .any(|f| f.code == "alpha_flattened")
    );

    // 3. Opaque source + marketplace-square stays alpha_preserved=true with no alpha_flattened finding.
    let opaque_png = generate_sample_png_bytes(1200, 800).unwrap();
    let opaque_mkt = process_bytes(&opaque_png, &mkt.recipe, EncodeOptions::default()).unwrap();
    assert!(!opaque_mkt.report.before.has_alpha);
    assert!(opaque_mkt.report.alpha_preserved);
    let opaque_audit = pixelpatch::audit::audit_processed_item_with_bytes(
        "op",
        "Opaque Mkt",
        "op.png",
        &opaque_mkt.image,
        &opaque_mkt.encoded,
        &opaque_mkt.report,
        &strict.policy,
    );
    assert!(
        !opaque_audit
            .findings
            .iter()
            .any(|f| f.code == "alpha_flattened")
    );

    // 4. Cropping a transparent PNG into an opaque interior does not falsely claim alpha was flattened.
    let mut bordered = image::RgbaImage::from_pixel(100, 100, image::Rgba([0, 0, 0, 0]));
    for y in 25..75 {
        for x in 25..75 {
            bordered.put_pixel(x, y, image::Rgba([120, 160, 200, 255]));
        }
    }
    let (bordered_png, _) = encode_image(&bordered, EncodeOptions::default()).unwrap();
    let crop_recipe = Recipe::new(
        "Interior Crop",
        vec![Operation::Crop {
            x: 30,
            y: 30,
            width: 40,
            height: 40,
        }],
    );
    let cropped_out = process_bytes(&bordered_png, &crop_recipe, EncodeOptions::default()).unwrap();
    assert!(cropped_out.report.before.has_alpha);
    assert!(!cropped_out.report.after.has_alpha);
    assert!(cropped_out.report.alpha_preserved);

    // 5. ecommerce-pack on transparent PNG under strict flags both hero-1600 (JPEG) and marketplace-1080 (opaque pad_square).
    let tpl = find_export_template("ecommerce-pack").unwrap();
    let pack = render_export_pack_with_audit(
        &alpha_png,
        "alpha",
        &Recipe::default(),
        &tpl,
        false,
        &strict.id,
        &strict.policy,
    )
    .unwrap();
    let audit = pack.summary.audit.unwrap();
    let hero = audit.items.iter().find(|i| i.id == "hero-1600").unwrap();
    let square = audit
        .items
        .iter()
        .find(|i| i.id == "marketplace-1080")
        .unwrap();
    let thumb = audit.items.iter().find(|i| i.id == "thumb-400").unwrap();
    assert!(
        hero.findings
            .iter()
            .any(|f| f.code == "alpha_flattened" && f.severity == AuditSeverity::Fail)
    );
    assert!(
        square
            .findings
            .iter()
            .any(|f| f.code == "alpha_flattened" && f.severity == AuditSeverity::Fail)
    );
    assert!(!thumb.findings.iter().any(|f| f.code == "alpha_flattened"));
}

#[test]
fn all_builtin_presets_and_templates_succeed_on_landscape_portrait_and_alpha() {
    let landscape = generate_sample_png_bytes(180, 120).unwrap();
    let portrait = generate_sample_png_bytes(120, 180).unwrap();
    let (alpha, _) =
        encode_image(&generate_alpha_fixture(150, 105), EncodeOptions::default()).unwrap();
    let inputs = [
        ("landscape", &landscape, 180u32, 120u32, false),
        ("portrait", &portrait, 120, 180, false),
        ("alpha", &alpha, 150, 105, true),
    ];

    let presets = pixelpatch::recipe::builtin_presets();
    assert_eq!(presets.len(), 10);
    for preset in &presets {
        for (label, bytes, iw, ih, has_alpha) in &inputs {
            let out = process_bytes(bytes, &preset.recipe, EncodeOptions::default())
                .unwrap_or_else(|e| panic!("preset {} failed on {label}: {e}", preset.id));
            let (aw, ah) = (out.report.after.width, out.report.after.height);
            match preset.id.as_str() {
                "social-avatar" => assert_eq!((aw, ah), (512, 512)),
                "marketplace-square" => assert_eq!((aw, ah), (1080, 1080)),
                "web-optimize" => assert_eq!(aw.max(ah), 1600),
                _ => assert_eq!((aw, ah), (*iw, *ih)),
            }
            if *has_alpha && preset.id != "marketplace-square" {
                assert!(out.report.after.has_alpha, "{} lost alpha", preset.id);
                assert!(out.report.alpha_preserved, "{} alpha_preserved", preset.id);
            }
            if *has_alpha && preset.id == "marketplace-square" {
                assert!(!out.report.after.has_alpha);
                assert!(!out.report.alpha_preserved);
            }
        }
    }

    let templates = pixelpatch::export_pack::builtin_export_templates();
    assert_eq!(templates.len(), 4);
    for tpl in &templates {
        for (label, bytes, _, _, _) in &inputs {
            let pack = render_export_pack(bytes, label, &Recipe::default(), tpl, true)
                .unwrap_or_else(|e| panic!("template {} failed on {label}: {e}", tpl.id));
            assert_eq!(pack.variants.len(), tpl.variants.len());
            assert!(pack.contact_sheet_png.is_some());
            for (rendered, spec) in pack.variants.iter().zip(&tpl.variants) {
                assert_eq!(rendered.summary.format, spec.format.as_str());
                match spec.format {
                    OutputFormat::Png => assert_eq!(&rendered.encoded[..8], b"\x89PNG\r\n\x1a\n"),
                    OutputFormat::Jpeg => assert_eq!(&rendered.encoded[..2], b"\xff\xd8"),
                    OutputFormat::Webp => {
                        assert_eq!(&rendered.encoded[..4], b"RIFF");
                        assert_eq!(&rendered.encoded[8..12], b"WEBP");
                    }
                }
            }
        }
    }
}

#[test]
fn contact_sheet_tile_streaming_matches_build_contact_sheet_byte_for_byte() {
    use pixelpatch::contact_sheet::{build_contact_sheet_from_tiles, prepare_contact_sheet_tile};

    let imgs: Vec<_> = [(120, 80), (80, 120), (100, 100), (160, 90)]
        .into_iter()
        .map(|(w, h)| {
            decode_rgba(&generate_sample_png_bytes(w, h).unwrap())
                .unwrap()
                .0
        })
        .collect();
    let opts = ContactSheetOptions::for_batch(imgs.len());
    let direct = build_contact_sheet(&imgs, &opts).unwrap();
    let tiles: Vec<_> = imgs
        .iter()
        .map(|img| prepare_contact_sheet_tile(img, opts.tile_size))
        .collect();
    let streamed = build_contact_sheet_from_tiles(&tiles, &opts).unwrap();
    assert_eq!(direct.encoded_png, streamed.encoded_png);
    assert_eq!(direct.tiles, streamed.tiles);
    assert_eq!(direct.columns, streamed.columns);
    assert_eq!(direct.rows, streamed.rows);
}

#[test]
fn batch_contact_sheet_includes_all_50_images_without_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let in_dir = dir.path().join("in");
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();

    let sample = generate_sample_png_bytes(120, 90).unwrap();
    for i in 1..=50 {
        std::fs::write(in_dir.join(format!("sku_{i:03}.png")), &sample).unwrap();
    }

    let sheet_path = dir.path().join("boss-sheet.png");
    let summary = run_batch(
        &BatchOptions {
            input_dir: in_dir,
            output_dir: out_dir,
            recursive: false,
            overwrite: false,
            format_override: Some(OutputFormat::Jpeg),
            jpeg_quality: 85,
            target_max_bytes: None,
            contact_sheet: Some(sheet_path.clone()),
        },
        &Recipe::default(),
    )
    .unwrap();

    assert_eq!(summary.succeeded, 50);
    assert_eq!(summary.contact_sheet_tiles, Some(50));
    assert_eq!(summary.contact_sheet_omitted, None);

    let sheet_bytes = std::fs::read(&sheet_path).unwrap();
    let (sheet_img, _) = decode_rgba(&sheet_bytes).unwrap();
    // 4 columns x 13 rows at tile_size=240, padding=16
    assert_eq!(sheet_img.width(), 4 * 240 + 5 * 16);
    assert_eq!(sheet_img.height(), 13 * 240 + 14 * 16);
}

#[test]
fn batch_contact_sheet_includes_skipped_outputs_on_resume_and_preflights_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let in_dir = dir.path().join("in");
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();

    let sample = generate_sample_png_bytes(120, 90).unwrap();
    for i in 1..=5 {
        std::fs::write(in_dir.join(format!("item_{i:02}.png")), &sample).unwrap();
    }
    // Pre-populate 3 of 5 outputs to simulate resuming an interrupted batch.
    for i in 1..=3 {
        std::fs::write(out_dir.join(format!("item_{i:02}.png")), &sample).unwrap();
    }

    // 1. Existing contact sheet without --overwrite must fail BEFORE writing remaining files.
    let existing_sheet = dir.path().join("existing.png");
    std::fs::write(&existing_sheet, b"keep-me").unwrap();
    let conflict = run_batch(
        &BatchOptions {
            input_dir: in_dir.clone(),
            output_dir: out_dir.clone(),
            recursive: false,
            overwrite: false,
            format_override: None,
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: Some(existing_sheet.clone()),
        },
        &Recipe::default(),
    );
    assert!(conflict.is_err());
    assert!(!out_dir.join("item_04.png").exists());
    assert!(!out_dir.join("item_05.png").exists());
    assert_eq!(std::fs::read(&existing_sheet).unwrap(), b"keep-me");

    // 2. Partial resume builds a full 5-tile contact sheet (3 skipped + 2 written).
    let resume_sheet = dir.path().join("resume.png");
    let partial = run_batch(
        &BatchOptions {
            input_dir: in_dir.clone(),
            output_dir: out_dir.clone(),
            recursive: false,
            overwrite: false,
            format_override: None,
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: Some(resume_sheet.clone()),
        },
        &Recipe::default(),
    )
    .unwrap();
    assert_eq!(partial.succeeded, 2);
    assert_eq!(partial.skipped, 3);
    assert_eq!(partial.contact_sheet_tiles, Some(5));
    let (img, _) = decode_rgba(&std::fs::read(&resume_sheet).unwrap()).unwrap();
    // 5 tiles -> 4 cols x 2 rows
    assert_eq!(img.width(), 4 * 240 + 5 * 16);
    assert_eq!(img.height(), 2 * 240 + 3 * 16);

    // 3. Full rerun (0 written, 5 skipped) with a fresh contact sheet path still generates all 5 tiles.
    let rerun_sheet = dir.path().join("rerun.png");
    let rerun = run_batch(
        &BatchOptions {
            input_dir: in_dir,
            output_dir: out_dir,
            recursive: false,
            overwrite: false,
            format_override: None,
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: Some(rerun_sheet.clone()),
        },
        &Recipe::default(),
    )
    .unwrap();
    assert_eq!(rerun.succeeded, 0);
    assert_eq!(rerun.skipped, 5);
    assert_eq!(rerun.contact_sheet_tiles, Some(5));
    assert!(rerun_sheet.exists());
}

#[test]
fn cli_contact_sheet_handles_50_images_without_32_tile_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let in_dir = dir.path().join("images");
    std::fs::create_dir_all(&in_dir).unwrap();
    let sample = generate_sample_png_bytes(80, 80).unwrap();
    for i in 1..=50 {
        std::fs::write(in_dir.join(format!("img_{i:03}.png")), &sample).unwrap();
    }
    let sheet_path = dir.path().join("sheet50.png");
    let output = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .args([
            "contact-sheet",
            "--input-dir",
            in_dir.to_str().unwrap(),
            "--output",
            sheet_path.to_str().unwrap(),
            "--columns",
            "4",
            "--tile-size",
            "120",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("50 tiles, 4x13 grid"), "stdout: {stdout}");
    let (img, _) = decode_rgba(&std::fs::read(&sheet_path).unwrap()).unwrap();
    assert_eq!(img.width(), 4 * 120 + 5 * 16);
    assert_eq!(img.height(), 13 * 120 + 14 * 16);
}

#[test]
fn audit_empty_and_missing_paths_report_audit_error_not_batch_error() {
    let dir = tempfile::tempdir().unwrap();
    let empty_dir = dir.path().join("empty");
    std::fs::create_dir_all(&empty_dir).unwrap();
    let missing_dir = dir.path().join("missing");

    let empty_err =
        pixelpatch::audit::audit_path(&empty_dir, false, "balanced", &AuditPolicy::default())
            .unwrap_err()
            .to_string();
    assert!(empty_err.starts_with("audit error:"), "got: {empty_err}");
    assert!(!empty_err.contains("batch configuration error"));

    let missing_err =
        pixelpatch::audit::audit_path(&missing_dir, false, "balanced", &AuditPolicy::default())
            .unwrap_err()
            .to_string();
    assert!(
        missing_err.starts_with("audit error:"),
        "got: {missing_err}"
    );
    assert!(!missing_err.contains("batch configuration error"));
}

#[cfg(unix)]
#[test]
fn install_sh_replaces_binary_atomically_and_cleans_up_temp_files() {
    use std::os::unix::fs::MetadataExt;

    let dir = tempfile::tempdir().unwrap();
    let stage = dir.path().join("stage");
    let install_dir = dir.path().join("bin");
    std::fs::create_dir_all(&stage).unwrap();

    // Package the compiled test binary into a local tar.gz + .sha256 archive.
    let bin_src = std::path::Path::new(env!("CARGO_BIN_EXE_pixelpatch"));
    std::fs::copy(bin_src, stage.join("pixelpatch")).unwrap();
    let archive = dir.path().join("pixelpatch-local.tar.gz");
    let tar_status = Command::new("tar")
        .args([
            "-czf",
            archive.to_str().unwrap(),
            "-C",
            stage.to_str().unwrap(),
            "pixelpatch",
        ])
        .status()
        .unwrap();
    assert!(tar_status.success());

    let sha_out = Command::new("sh")
        .args([
            "-c",
            "if command -v sha256sum >/dev/null 2>&1; then sha256sum \"$1\"; else shasum -a 256 \"$1\"; fi",
            "_",
            archive.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(sha_out.status.success());
    let sha_file = dir.path().join("pixelpatch-local.tar.gz.sha256");
    std::fs::write(&sha_file, &sha_out.stdout).unwrap();

    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
    let syntax = Command::new("sh")
        .args(["-n", script.to_str().unwrap()])
        .status()
        .unwrap();
    assert!(syntax.success());

    // 1. Fresh install into empty INSTALL_DIR.
    let out1 = Command::new("sh")
        .arg(&script)
        .env("HOME", dir.path())
        .env("PIXELPATCH_INSTALL_DIR", &install_dir)
        .env("PIXELPATCH_LOCAL_ARCHIVE", &archive)
        .env("PIXELPATCH_LOCAL_SHA256", &sha_file)
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "fresh install failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let dest = install_dir.join("pixelpatch");
    assert!(dest.exists());
    let ino1 = std::fs::metadata(&dest).unwrap().ino();

    // 2. In-place upgrade replaces via atomic mv (new inode, no leftover temp files).
    let out2 = Command::new("sh")
        .arg(&script)
        .env("HOME", dir.path())
        .env("PIXELPATCH_INSTALL_DIR", &install_dir)
        .env("PIXELPATCH_LOCAL_ARCHIVE", &archive)
        .env("PIXELPATCH_LOCAL_SHA256", &sha_file)
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "upgrade install failed: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let ino2 = std::fs::metadata(&dest).unwrap().ino();
    assert_ne!(ino1, ino2, "expected atomic rename to replace inode");

    // 3. A broken binary archive fails before mv, keeps existing dest intact, and removes temp file.
    let bad_stage = dir.path().join("bad-stage");
    std::fs::create_dir_all(&bad_stage).unwrap();
    std::fs::write(bad_stage.join("pixelpatch"), b"#!/bin/sh\nexit 42\n").unwrap();
    let bad_archive = dir.path().join("pixelpatch-bad.tar.gz");
    assert!(
        Command::new("tar")
            .args([
                "-czf",
                bad_archive.to_str().unwrap(),
                "-C",
                bad_stage.to_str().unwrap(),
                "pixelpatch",
            ])
            .status()
            .unwrap()
            .success()
    );
    let bad_sha = Command::new("sh")
        .args([
            "-c",
            "if command -v sha256sum >/dev/null 2>&1; then sha256sum \"$1\"; else shasum -a 256 \"$1\"; fi",
            "_",
            bad_archive.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(bad_sha.status.success());
    let bad_sha_file = dir.path().join("pixelpatch-bad.tar.gz.sha256");
    std::fs::write(&bad_sha_file, &bad_sha.stdout).unwrap();

    let out3 = Command::new("sh")
        .arg(&script)
        .env("HOME", dir.path())
        .env("PIXELPATCH_INSTALL_DIR", &install_dir)
        .env("PIXELPATCH_LOCAL_ARCHIVE", &bad_archive)
        .env("PIXELPATCH_LOCAL_SHA256", &bad_sha_file)
        .output()
        .unwrap();
    assert!(!out3.status.success(), "broken binary must fail install");
    assert_eq!(
        std::fs::metadata(&dest).unwrap().ino(),
        ino2,
        "failed upgrade must keep previous binary untouched"
    );

    let entries: Vec<String> = std::fs::read_dir(&install_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        entries,
        vec!["pixelpatch".to_string()],
        "no leftover temp files should remain in install_dir"
    );
}

fn format_fixtures() -> (Vec<u8>, Vec<u8>) {
    let photo = generate_sample_photo(64, 48);
    let encode = |format| {
        encode_image(
            &photo,
            EncodeOptions {
                format,
                jpeg_quality: 90,
                target_max_bytes: None,
            },
        )
        .unwrap()
        .0
    };
    (encode(OutputFormat::Png), encode(OutputFormat::Jpeg))
}

#[test]
fn extension_mismatch_compares_only_explicit_supported_extensions() {
    use pixelpatch::audit::{audit_named_file, extension_mismatch_finding};
    let (png, jpeg) = format_fixtures();
    let policy = AuditPolicy::default();
    let audit =
        |name: &str, bytes: &[u8]| audit_named_file(name, name, name, Some(name), bytes, &policy);
    let codes = |item: &pixelpatch::audit::ItemAudit| {
        item.findings
            .iter()
            .map(|f| f.code.clone())
            .collect::<Vec<_>>()
    };
    for (name, bytes) in [
        ("a.png", &png),
        ("A.PNG", &png),
        ("d.jpg", &jpeg),
        ("d.JPEG", &jpeg),
        ("d.Jpeg", &jpeg),
        ("noext", &png),
        ("unknown.tiff", &png),
        ("notes.txt", &jpeg),
        (".png", &jpeg),
    ] {
        let item = audit(name, bytes);
        assert_eq!(
            item.status,
            AuditSeverity::Pass,
            "{name}: {:?}",
            codes(&item)
        );
    }
    let item = audit("b.jpg", &png);
    assert_eq!(item.status, AuditSeverity::Warn);
    assert_eq!(codes(&item), ["extension_mismatch"]);
    assert_eq!(
        item.findings[0].message,
        "File content is PNG but the name ends in .jpg. Rename it to b.png (if that name is taken, choose another unused name ending in .png; do not replace the existing file), or convert it to JPEG to keep the .jpg name."
    );
    assert_eq!(
        item.findings[0].detail.as_deref(),
        Some("PixelPatch did not rename or modify this file.")
    );
    let item = audit("photo 2.v1.PNG", &jpeg);
    assert_eq!(
        item.findings[0].message,
        "File content is JPEG but the name ends in .PNG. Rename it to photo 2.v1.jpg (if that name is taken, choose another unused name ending in .jpg; do not replace the existing file), or convert it to PNG to keep the .PNG name."
    );
    assert!(extension_mismatch_finding("c.webp", "png").is_some());
    assert!(extension_mismatch_finding("dir.jpg/x.gif", "gif").is_none());
    // A broken body stays a processing failure and never gains a mismatch.
    let broken = audit("broken.jpg", b"not an image");
    assert_eq!(codes(&broken), ["processing_failed"]);
    // No user name means no extension judgement.
    let unnamed = audit_named_file("x", "image.png", "image.png", None, &jpeg, &policy);
    assert_eq!(unnamed.status, AuditSeverity::Pass);
    // Mismatch is a warning and never lowers an existing failure.
    let tight = AuditPolicy {
        max_bytes: Some(1),
        ..AuditPolicy::default()
    };
    let item = audit_named_file("b.jpg", "b.jpg", "b.jpg", Some("b.jpg"), &png, &tight);
    assert_eq!(item.status, AuditSeverity::Fail);
    assert!(codes(&item).contains(&"extension_mismatch".to_string()));
}

/// A PNG with different pixels, standing in for an existing `cover.png`.
fn flipped_png(png: &[u8]) -> Vec<u8> {
    let (img, _) = decode_rgba(png).unwrap();
    let flipped = image::imageops::flip_horizontal(&img);
    encode_image(&flipped, EncodeOptions::default()).unwrap().0
}

#[test]
fn cli_audit_warns_on_extension_mismatch_without_touching_files() {
    let bin = env!("CARGO_BIN_EXE_pixelpatch");
    let dir = tempfile::tempdir().unwrap();
    let (png, jpeg) = format_fixtures();
    let files = [
        ("a.png", &png),
        ("b.jpg", &png),
        ("d.jpg", &jpeg),
        ("e.png", &jpeg),
        ("noext", &png),
    ];
    for (name, bytes) in files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    std::fs::write(dir.path().join("broken.png"), b"broken").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.png", dir.path().join("c.webp")).unwrap();
    let snapshot = || {
        let mut all = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| {
                let path = e.unwrap().path();
                (path.clone(), std::fs::read(&path).unwrap_or_default())
            })
            .collect::<Vec<_>>();
        all.sort();
        all
    };
    let before = snapshot();
    let audit = |name: &str, extra: &[&str]| {
        Command::new(bin)
            .args(["audit", "-i"])
            .arg(dir.path().join(name))
            .args(["--json"])
            .args(extra)
            .output()
            .unwrap()
    };
    let item_codes = |out: &std::process::Output| {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["items"][0]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["code"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    for name in ["a.png", "d.jpg"] {
        let out = audit(name, &["--fail-on", "warn"]);
        assert!(out.status.success(), "{name}");
        assert!(item_codes(&out).is_empty(), "{name}");
    }
    let mut wrong = vec!["b.jpg", "e.png"];
    if cfg!(unix) {
        wrong.push("c.webp");
    }
    for name in wrong {
        let out = audit(name, &["--fail-on", "warn"]);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert_eq!(item_codes(&out), ["extension_mismatch"], "{name}");
        // Default exit and --fail-on fail stay compatible with a warning.
        assert!(audit(name, &[]).status.success(), "{name}");
        assert!(
            audit(name, &["--fail-on", "fail"]).status.success(),
            "{name}"
        );
    }
    let human = Command::new(bin)
        .args(["audit", "-i"])
        .arg(dir.path().join("e.png"))
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&human.stdout).contains(
        "extension_mismatch — File content is JPEG but the name ends in .png. Rename it to e.jpg"
    ));
    // A name collision: the suggestion must not tell the user to replace cover.png.
    let collide = tempfile::tempdir().unwrap();
    std::fs::write(collide.path().join("cover.jpg"), &png).unwrap();
    std::fs::write(collide.path().join("cover.png"), flipped_png(&png)).unwrap();
    let collide_before = [
        std::fs::read(collide.path().join("cover.jpg")).unwrap(),
        std::fs::read(collide.path().join("cover.png")).unwrap(),
    ];
    let out = Command::new(bin)
        .args(["audit", "-i"])
        .arg(collide.path())
        .args(["--json", "--fail-on", "warn"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["items"][0]["filename"], "cover.jpg");
    assert_eq!(
        v["items"][0]["findings"][0]["message"],
        "File content is PNG but the name ends in .jpg. Rename it to cover.png (if that name is taken, choose another unused name ending in .png; do not replace the existing file), or convert it to JPEG to keep the .jpg name."
    );
    assert_eq!(v["items"][1]["status"], "pass");
    assert_eq!(
        [
            std::fs::read(collide.path().join("cover.jpg")).unwrap(),
            std::fs::read(collide.path().join("cover.png")).unwrap(),
        ],
        collide_before
    );
    // A mixed folder with a report lists each file by its own name.
    let report = tempfile::tempdir().unwrap();
    let report_path = report.path().join("audit.json");
    let out = Command::new(bin)
        .args(["audit", "-i"])
        .arg(dir.path())
        .args(["--json", "--fail-on", "warn", "--report"])
        .arg(&report_path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&report_path).unwrap()).unwrap();
    let mut expected = vec![
        ("a.png", vec![]),
        ("b.jpg", vec!["extension_mismatch"]),
        ("broken.png", vec!["processing_failed"]),
        ("d.jpg", vec![]),
        ("e.png", vec!["extension_mismatch"]),
    ];
    let listed = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let codes = item["findings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["code"].as_str().unwrap())
                .collect::<Vec<_>>();
            (item["filename"].as_str().unwrap(), codes)
        })
        .collect::<Vec<_>>();
    // Directory scans do not follow links inside the tree; `noext` is not an image name.
    expected.sort();
    assert_eq!(listed, expected);
    assert_eq!(snapshot(), before, "audit must not rename or modify inputs");
    // After the suggested rename, the same file passes.
    std::fs::rename(dir.path().join("b.jpg"), dir.path().join("b.png")).unwrap();
    let out = audit("b.png", &["--fail-on", "warn"]);
    assert!(out.status.success());
    assert!(item_codes(&out).is_empty());
}

#[test]
fn crop_guidance_uses_oriented_step_dimensions_and_only_direct_failures() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let photos = root.join("photos");
    std::fs::create_dir(&photos).unwrap();
    for orientation in [6, 8] {
        let path = photos.join(format!("{orientation}.jpg"));
        image::RgbImage::new(120, 79).save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(path, jpeg_with_orientation(&bytes, orientation)).unwrap();
    }
    image::RgbImage::new(100, 150)
        .save(photos.join("ok.png"))
        .unwrap();
    std::fs::write(photos.join("broken.png"), b"bad").unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        String::from_utf8(output.stderr).unwrap()
    };
    for (directory, mode) in [
        ("normal", vec![]),
        ("strict", vec!["--issues-only", "--verify-existing"]),
        ("gate", vec!["--fail-on", "fail", "--gate-before-publish"]),
    ] {
        let mut args = vec![
            "batch",
            "-i",
            "photos",
            "-o",
            directory,
            "--crop",
            "20,30,60,91",
        ];
        args.extend(mode);
        let err = run(&args);
        assert_eq!(
            err.matches("right by 1 px, bottom by 1 px").count(),
            2,
            "{err}"
        );
        assert_eq!(err.matches("new empty output directory").count(), 1);
        assert_eq!(err.matches("width 1..=59, height 1..=90").count(), 2);
        assert!(err.contains("broken.png"));
        assert_eq!(err.matches("Retry:").count(), 1, "{err}");
        assert!(err.contains("resolve all direct errors first"), "{err}");
        assert!(err.contains("other reported errors"), "{err}");
        assert!(err.contains("--audit-report") && err.contains("--contact-sheet"));
        if directory == "strict" {
            assert!(err.contains("3 direct error(s), 1 rolled back"), "{err}");
        }
    }
    std::fs::remove_file(photos.join("broken.png")).unwrap();
    let only_crop = run(&[
        "batch",
        "-i",
        "photos",
        "-o",
        "rollback",
        "--crop",
        "20,30,60,91",
        "--verify-existing",
    ]);
    assert!(
        only_crop.contains("2 direct error(s), 1 rolled back"),
        "{only_crop}"
    );
    assert!(!only_crop.contains("other reported errors"));
    assert_eq!(only_crop.matches("Retry:").count(), 1);
    std::fs::write(photos.join("broken.png"), b"bad").unwrap();
    let retry = run(&[
        "batch",
        "-i",
        "photos",
        "-o",
        "retry",
        "--crop",
        "20,30,59,89",
        "--verify-existing",
    ]);
    assert!(
        retry.contains("1 direct error(s), 3 rolled back"),
        "{retry}"
    );
    assert!(!retry.contains("Crop step"));
    assert!(retry.contains("resolve all direct errors first"));
    for name in ["ok.png", "6.jpg", "8.jpg"] {
        assert!(!root.join("retry").join(name).exists());
    }
    for (spec, expected) in [
        ("79,0,1,1", "outside"),
        ("0,0,0,2", "greater than zero"),
        ("1,1,4294967295,4294967295", "right by 4294967217 px"),
    ] {
        let err = run(&[
            "apply",
            "-i",
            "photos/6.jpg",
            "-o",
            "result.png",
            "--crop",
            spec,
        ]);
        assert!(err.contains(expected), "{err}");
        assert!(!root.join("result.png").exists());
    }
    std::fs::write(
        root.join("steps.json"),
        r#"{"version":1,"name":"steps","strip_metadata":true,"operations":[
            {"op":"crop","x":0,"y":0,"width":30,"height":40},
            {"op":"crop","x":1,"y":2,"width":30,"height":40}
        ]}"#,
    )
    .unwrap();
    let err = run(&[
        "apply",
        "-i",
        "photos/8.jpg",
        "-o",
        "result.png",
        "--recipe",
        "steps.json",
    ]);
    assert!(
        err.contains("30x40 image") && err.contains("width 1..=29, height 1..=38"),
        "{err}"
    );
    assert!(err.contains("Crop step 2 (30x40)"));
    std::fs::write(
        root.join("resize.json"),
        r#"{"version":1,"name":"resize","operations":[
            {"op":"resize","width":40},
            {"op":"crop","x":20,"y":30,"width":59,"height":89}
        ]}"#,
    )
    .unwrap();
    let err = run(&[
        "apply",
        "-i",
        "photos/8.jpg",
        "-o",
        "result.png",
        "--recipe",
        "resize.json",
    ]);
    assert!(
        err.contains("Crop step 2 (40x61)") && err.contains("width 1..=20, height 1..=31"),
        "{err}"
    );
    let err = run(&[
        "batch",
        "-i",
        "photos",
        "-o",
        "json",
        "--crop",
        "20,30,60,91",
        "--json",
    ]);
    assert!(!err.contains("Crop step"));
    std::fs::create_dir(root.join("valid")).unwrap();
    std::fs::copy(photos.join("6.jpg"), root.join("valid/6.jpg")).unwrap();
    let err = run(&[
        "batch",
        "-i",
        "valid",
        "-o",
        "gated",
        "--crop",
        "20,30,59,89",
        "--audit-profile",
        "strict",
        "--fail-on",
        "fail",
        "--gate-before-publish",
    ]);
    assert!(err.contains("quality audit gate triggered"), "{err}");
    assert!(!err.contains("Crop step"));
    assert!(!root.join("gated/6.jpg").exists());
    let err = run(&["batch", "-i", "photos", "-o", "other", "--crop", "0,0,1,1"]);
    assert!(!err.contains("new empty output directory"));
}

#[test]
fn crop_retry_protects_kept_outputs_and_published_attachments() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let inputs = root.join("inputs");
    std::fs::create_dir(&inputs).unwrap();
    image::RgbImage::new(79, 120)
        .save(inputs.join("small.png"))
        .unwrap();
    image::RgbImage::new(100, 150)
        .save(inputs.join("good.png"))
        .unwrap();
    std::fs::copy(inputs.join("good.png"), inputs.join("kept.png")).unwrap();
    std::fs::write(inputs.join("bad.png"), b"bad source").unwrap();
    for (dir, mode) in [("ordinary", vec![]), ("brief", vec!["--issues-only"])] {
        let out = root.join(dir);
        std::fs::create_dir(&out).unwrap();
        std::fs::write(out.join("kept.png"), b"old").unwrap();
        std::fs::copy(inputs.join("good.png"), out.join("bad.png")).unwrap();
        let report = format!("{dir}.json");
        let sheet = format!("{dir}.png");
        let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args([
                "batch",
                "-i",
                "inputs",
                "-o",
                dir,
                "--crop",
                "20,30,60,90",
                "--audit-report",
                &report,
                "--contact-sheet",
                &sheet,
            ])
            .args(mode)
            .output()
            .unwrap();
        let err = String::from_utf8(result.stderr).unwrap();
        assert_eq!(result.status.code(), Some(1), "{err}");
        assert_eq!(err.matches("Retry:").count(), 1, "{err}");
        assert!(
            err.contains("Check permissions") && err.contains("source comparison"),
            "{err}"
        );
        assert!(
            err.contains("leave existing outputs untouched")
                && err.contains("new empty output directory"),
            "{err}"
        );
        assert!(
            err.contains("published attachments")
                && err.contains("--audit-report")
                && err.contains("--contact-sheet"),
            "{err}"
        );
        assert!(
            !err.contains("original processing settings")
                && !err.contains("move only damaged")
                && !err.contains("--overwrite")
        );
        assert_eq!(std::fs::read(out.join("kept.png")).unwrap(), b"old");
        assert_eq!(
            std::fs::read(out.join("bad.png")).unwrap(),
            std::fs::read(inputs.join("good.png")).unwrap()
        );
        assert!(root.join(report).exists() && root.join(sheet).exists());
    }
}
