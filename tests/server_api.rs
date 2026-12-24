use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use tower::ServiceExt;

use pixelpatch::fixture::generate_sample_png_bytes;
use pixelpatch::server::{AppState, build_router};

#[tokio::test]
async fn web_endpoints_health_presets_sample_and_suggest() {
    let app = build_router(AppState::default());

    // GET / serves HTML UI with unified favicon & touch-icon links
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let html = String::from_utf8_lossy(&html_bytes);
    assert!(html.contains("PixelPatch"));
    assert!(html.contains("/favicon.svg"));
    assert!(html.contains("/apple-touch-icon.png"));

    // GET /favicon.svg returns valid SVG mark
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/favicon.svg")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("image/svg+xml")
    );
    let svg_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&svg_bytes).contains("<svg"));

    // GET /apple-touch-icon.png returns valid PNG bytes
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/apple-touch-icon.png")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let icon_png = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&icon_png[..8], b"\x89PNG\r\n\x1a\n");

    // GET /api/health
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["local_only_pixels"], true);

    // GET /api/presets
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/presets")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let presets: Vec<serde_json::Value> =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(presets.len() >= 6);

    // GET /api/sample returns valid PNG bytes
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/sample")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let png = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

    // POST /api/suggest returns offline deterministic suggestion clearly marked not applied
    let req_body = serde_json::json!({
        "prompt": "clean product photo, cool tone, sharpen",
        "width": 760,
        "height": 500
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/suggest")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(req_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let suggestion: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(suggestion["source"], "offline_rules");
    assert_eq!(suggestion["status"], "suggested_not_applied");
    assert!(
        !suggestion["recipe"]["operations"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn web_process_multipart_endpoint_returns_repaired_image_and_report() {
    let app = build_router(AppState::default());
    let sample_png = generate_sample_png_bytes(80, 60).unwrap();
    let recipe_json = r#"{"version":1,"strip_metadata":true,"operations":[{"op":"grayscale"},{"op":"contrast","amount":0.15}]}"#;

    let boundary = "----PixelPatchTestBoundary7MA4YWxkTrZu0gW";
    let mut payload = Vec::new();
    payload.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"test.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(&sample_png);
    payload.extend_from_slice(b"\r\n");
    payload.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"recipe\"\r\n\r\n{recipe_json}\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"format\"\r\n\r\npng\r\n")
            .as_bytes(),
    );
    payload.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/process")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["mime_type"], "image/png");
    assert_eq!(body["report"]["before"]["width"], 80);
    assert_eq!(body["report"]["after"]["width"], 80);
    assert_eq!(body["report"]["metadata_stripped"], true);
    assert!(body["report"]["after"]["mean_saturation"].as_f64().unwrap() < 0.001);
    assert!(!body["image_base64"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn web_v02_endpoints_templates_validate_export_pack_and_batch() {
    let app = build_router(AppState::default());

    // GET /api/export-templates
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/export-templates")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tpls: Vec<serde_json::Value> =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(tpls.len() >= 4);

    // POST /api/recipe/validate — valid and invalid error payload
    let valid_recipe = r#"{"version":1,"strip_metadata":true,"operations":[{"op":"pad_square","size":1080,"padding_percent":8}]}"#;
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/recipe/validate")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(valid_recipe))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let val_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(val_body["valid"], true);
    assert_eq!(val_body["operation_count"], 1);

    let bad_recipe = r#"{"version":1,"operations":[{"op":"exposure","stops":99}]}"#;
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/recipe/validate")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(bad_recipe))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let err_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(
        err_body["error"]
            .as_str()
            .unwrap()
            .contains("exposure.stops")
    );

    // POST /api/export-pack
    let sample_png = generate_sample_png_bytes(120, 80).unwrap();
    let boundary = "----PixelPatchPackBoundary99";
    let mut payload = Vec::new();
    payload.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"cup.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(&sample_png);
    payload.extend_from_slice(b"\r\n");
    payload.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"template\"\r\n\r\necommerce-pack\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/export-pack")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let pack_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pack_body["variants"].as_array().unwrap().len(), 3);
    assert!(
        !pack_body["contact_sheet_base64"]
            .as_str()
            .unwrap()
            .is_empty()
    );

    // POST /api/batch with 2 images
    let b2 = "----PixelPatchBatchBoundary88";
    let mut batch_payload = Vec::new();
    for fname in ["one.png", "two.png"] {
        batch_payload.extend_from_slice(
            format!(
                "--{b2}\r\nContent-Disposition: form-data; name=\"images\"; filename=\"{fname}\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        batch_payload.extend_from_slice(&sample_png);
        batch_payload.extend_from_slice(b"\r\n");
    }
    batch_payload.extend_from_slice(
        format!("--{b2}\r\nContent-Disposition: form-data; name=\"format\"\r\n\r\npng\r\n")
            .as_bytes(),
    );
    batch_payload.extend_from_slice(format!("--{b2}--\r\n").as_bytes());

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/batch")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b2}"),
                )
                .body(Body::from(batch_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let batch_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(batch_body["total_files"], 2);
    assert_eq!(batch_body["succeeded"], 2);
    assert!(
        !batch_body["contact_sheet_base64"]
            .as_str()
            .unwrap()
            .is_empty()
    );
    assert_eq!(batch_body["audit"]["total_items"], 2);
    assert_eq!(batch_body["audit"]["overall_status"], "pass");
}

#[tokio::test]
async fn web_v03_audit_profiles_and_quality_gate_endpoints() {
    let app = build_router(AppState::default());

    // GET /api/audit-profiles
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/audit-profiles")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let profiles: Vec<serde_json::Value> =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(profiles.len(), 4);
    assert!(profiles.iter().any(|p| p["id"] == "ecommerce"));

    // POST /api/export-pack with audit_profile=strict flags upscale on small source
    let small_png = generate_sample_png_bytes(160, 100).unwrap();
    let b1 = "----PixelPatchAuditPackBoundary1";
    let mut payload = Vec::new();
    payload.extend_from_slice(
        format!(
            "--{b1}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"small.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(&small_png);
    payload.extend_from_slice(b"\r\n");
    payload.extend_from_slice(
        format!(
            "--{b1}\r\nContent-Disposition: form-data; name=\"template\"\r\n\r\necommerce-pack\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(
        format!(
            "--{b1}\r\nContent-Disposition: form-data; name=\"audit_profile\"\r\n\r\nstrict\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(format!("--{b1}--\r\n").as_bytes());

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/export-pack")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b1}"),
                )
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let pack_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pack_body["audit"]["policy_id"], "strict");
    assert_eq!(pack_body["audit"]["overall_status"], "fail");
    assert!(pack_body["audit"]["failed"].as_u64().unwrap() >= 1);

    // POST /api/audit returns clean JSON summary & catches budget violations
    let b2 = "----PixelPatchAuditStandaloneBoundary2";
    let mut audit_payload = Vec::new();
    audit_payload.extend_from_slice(
        format!(
            "--{b2}\r\nContent-Disposition: form-data; name=\"images\"; filename=\"small.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    audit_payload.extend_from_slice(&small_png);
    audit_payload.extend_from_slice(b"\r\n");
    audit_payload.extend_from_slice(
        format!("--{b2}\r\nContent-Disposition: form-data; name=\"max_kb\"\r\n\r\n1\r\n")
            .as_bytes(),
    );
    audit_payload.extend_from_slice(format!("--{b2}--\r\n").as_bytes());

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/audit")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b2}"),
                )
                .body(Body::from(audit_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let audit_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(audit_body["total_items"], 1);
    assert_eq!(audit_body["overall_status"], "fail");
    assert_eq!(
        audit_body["items"][0]["findings"][0]["code"],
        "size_budget_exceeded"
    );

    // POST /api/audit rejects invalid audit_profile with HTTP 400 and helpful message
    let b3 = "----PixelPatchAuditInvalidBoundary3";
    let mut bad_payload = Vec::new();
    bad_payload.extend_from_slice(
        format!(
            "--{b3}\r\nContent-Disposition: form-data; name=\"images\"; filename=\"small.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    bad_payload.extend_from_slice(&small_png);
    bad_payload.extend_from_slice(b"\r\n");
    bad_payload.extend_from_slice(
        format!(
            "--{b3}\r\nContent-Disposition: form-data; name=\"audit_profile\"\r\n\r\nbogus\r\n"
        )
        .as_bytes(),
    );
    bad_payload.extend_from_slice(format!("--{b3}--\r\n").as_bytes());

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/audit")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b3}"),
                )
                .body(Body::from(bad_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let err_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(
        err_body["error"]
            .as_str()
            .unwrap()
            .contains("unknown audit profile")
    );
}

#[tokio::test]
async fn web_target_kb_compression_and_cn_intent_hints() {
    let app = build_router(AppState::default());

    // 1. /api/suggest returns suggested_target_kb for compression intent
    let req_compress = serde_json::json!({ "prompt": "提亮，压到 500KB 以内" });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/suggest")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(req_compress.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["suggested_target_kb"], 500);
    assert_eq!(body["suggested_format"], "jpeg");

    // 2. /api/suggest returns honest unsupported_hints for ID photo background color
    let req_unsup = serde_json::json!({ "prompt": "证件照底色" });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/suggest")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(req_unsup.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(!body["unsupported_hints"].as_array().unwrap().is_empty());
    assert!(body["recipe"]["operations"].as_array().unwrap().is_empty());

    // 3. /api/process honors target_kb and compresses under budget
    let sample_png = generate_sample_png_bytes(600, 400).unwrap();
    let boundary = "----PixelPatchTargetKbBoundary77";
    let mut payload = Vec::new();
    payload.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"big.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(&sample_png);
    payload.extend_from_slice(b"\r\n");
    payload.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"format\"\r\n\r\njpeg\r\n")
            .as_bytes(),
    );
    payload.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"target_kb\"\r\n\r\n15\r\n")
            .as_bytes(),
    );
    payload.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/process")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let proc_body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(proc_body["report"]["after"]["bytes"].as_u64().unwrap() <= 15 * 1024);

    // 4. /api/process rejects target_kb=0 with HTTP 400
    let b_bad = "----PixelPatchTargetKbBad0";
    let mut bad_payload = Vec::new();
    bad_payload.extend_from_slice(
        format!(
            "--{b_bad}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"big.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    bad_payload.extend_from_slice(&sample_png);
    bad_payload.extend_from_slice(b"\r\n");
    bad_payload.extend_from_slice(
        format!("--{b_bad}\r\nContent-Disposition: form-data; name=\"target_kb\"\r\n\r\n0\r\n")
            .as_bytes(),
    );
    bad_payload.extend_from_slice(format!("--{b_bad}--\r\n").as_bytes());

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/process")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b_bad}"),
                )
                .body(Body::from(bad_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}
