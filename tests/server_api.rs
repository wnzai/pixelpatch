use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use tower::ServiceExt;

use pixelpatch::fixture::generate_sample_png_bytes;
use pixelpatch::intent::{AiEndpointConfig, suggest_recipe_offline};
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
async fn local_suggestions_bypass_configured_ai_and_accept_only_the_prompt() {
    let app = build_router(AppState {
        default_ai: Some(AiEndpointConfig {
            base_url: "http://127.0.0.1:1/v1".into(),
            model: "local-mock".into(),
            api_key: None,
        }),
    });
    let send = |body: &'static str| {
        app.clone().oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/suggest/local")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
    };
    let response = send(r#"{"prompt":"提亮"}"#).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let data = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        data.as_ref(),
        serde_json::to_vec(&suggest_recipe_offline("提亮")).unwrap()
    );
    assert_eq!(
        send(r#"{"prompt":"  "}"#).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    for body in [
        r#"{"prompt":"grayscale","ai_endpoint":"http://127.0.0.1:1/v1"}"#,
        r#"{"prompt":"grayscale","ai_model":"local-mock"}"#,
        r#"{"prompt":"grayscale","ai_api_key":null}"#,
        r#"{"prompt":"grayscale","width":100,"height":100}"#,
    ] {
        assert_eq!(
            send(body).await.unwrap().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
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

#[tokio::test]
async fn web_host_guard_quality_validation_413_and_concurrent_process() {
    let app = build_router(AppState::default());

    // 1. Loopback mode rejects non-localhost Host headers (DNS rebinding guard)
    let evil = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .header(header::HOST, "evil.example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(evil.status(), StatusCode::FORBIDDEN);

    // Loopback hosts are allowed and carry X-Content-Type-Options: nosniff
    for valid_host in [
        "127.0.0.1:7860",
        "127.0.0.2:7860",
        "localhost:7860",
        "[::1]:7860",
    ] {
        let ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .header(header::HOST, valid_host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK, "host {valid_host} should pass");
        assert_eq!(
            ok.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
    }

    let blank = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/suggest")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"prompt":"   "}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blank.status(), StatusCode::BAD_REQUEST);

    // 2. Invalid quality values return HTTP 400 instead of silently clamping
    let sample_png = generate_sample_png_bytes(64, 48).unwrap();
    for bad_q in ["0", "101", "notanumber"] {
        let b = "----QualityBadBnd";
        let mut payload = Vec::new();
        payload.extend_from_slice(
            format!(
                "--{b}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        payload.extend_from_slice(&sample_png);
        payload.extend_from_slice(b"\r\n");
        payload.extend_from_slice(
            format!("--{b}\r\nContent-Disposition: form-data; name=\"quality\"\r\n\r\n{bad_q}\r\n")
                .as_bytes(),
        );
        payload.extend_from_slice(format!("--{b}--\r\n").as_bytes());

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/process")
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={b}"),
                    )
                    .body(Body::from(payload))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "quality={bad_q} should fail with 400"
        );
    }

    // 3. Non-image multipart returns HTTP 400 JSON error
    let b_txt = "----NonImgBnd";
    let mut txt_payload = Vec::new();
    txt_payload.extend_from_slice(
        format!(
            "--{b_txt}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"hello.txt\"\r\nContent-Type: text/plain\r\n\r\nnot an image\r\n--{b_txt}--\r\n"
        )
        .as_bytes(),
    );
    let txt_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/process")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b_txt}"),
                )
                .body(Body::from(txt_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(txt_resp.status(), StatusCode::BAD_REQUEST);

    // 4. Oversized multipart (>64 MiB) returns HTTP 413 Payload Too Large JSON
    let b_big = "----OversizeBnd";
    let mut big_payload = Vec::with_capacity(65 * 1024 * 1024 + 256);
    big_payload.extend_from_slice(
        format!(
            "--{b_big}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"huge.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    big_payload.resize(big_payload.len() + 65 * 1024 * 1024, b'A');
    big_payload.extend_from_slice(format!("\r\n--{b_big}--\r\n").as_bytes());
    let big_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/process")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b_big}"),
                )
                .body(Body::from(big_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(big_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let big_json: serde_json::Value =
        serde_json::from_slice(&big_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(big_json["error"].as_str().unwrap().contains("64 MiB"));

    // Oversized text fields must not silently drop the requested constraints.
    let mut body =
        b"--x\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\n\r\n"
            .to_vec();
    body.extend_from_slice(&sample_png);
    body.extend_from_slice(
        b"\r\n--x\r\nContent-Disposition: form-data; name=\"target_kb\"\r\n\r\n",
    );
    body.resize(64 * 1024 * 1024 + 1, b'1');
    body.extend_from_slice(b"\r\n--x--\r\n");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/process")
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=x")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 5. 10 concurrent /api/process requests all succeed cleanly
    let mut handles = Vec::new();
    for idx in 0..10 {
        let router = app.clone();
        let bytes = sample_png.clone();
        handles.push(tokio::spawn(async move {
            let b = format!("----ConcurrentBnd{idx}");
            let mut body = Vec::new();
            body.extend_from_slice(
                format!(
                    "--{b}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"img{idx}.png\"\r\nContent-Type: image/png\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(&bytes);
            body.extend_from_slice(
                format!(
                    "\r\n--{b}\r\nContent-Disposition: form-data; name=\"recipe\"\r\n\r\n{{\"version\":1,\"operations\":[{{\"op\":\"exposure\",\"stops\":0.2}}]}}\r\n--{b}--\r\n"
                )
                .as_bytes(),
            );
            let resp = router
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/process")
                        .header(
                            header::CONTENT_TYPE,
                            format!("multipart/form-data; boundary={b}"),
                        )
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
}

#[test]
fn serve_cli_port_zero_prints_actual_port_and_busy_port_reports_address() {
    use std::process::{Command, Stdio};

    let bin = env!("CARGO_BIN_EXE_pixelpatch");

    // 1. Busy port fails with non-zero exit and prints the address + --port hint
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = listener.local_addr().unwrap().port();
    let busy = Command::new(bin)
        .args(["serve", "--port", &busy_port.to_string()])
        .output()
        .expect("run serve on busy port");
    drop(listener);
    assert!(!busy.status.success());
    let stderr = String::from_utf8_lossy(&busy.stderr);
    assert!(
        stderr.contains(&busy_port.to_string()),
        "expected busy port in stderr: {stderr}"
    );

    use std::io::{BufRead, BufReader, Write};
    for (host, expected) in [("127.0.0.1", "403"), ("0.0.0.0", "200")] {
        let mut child = Command::new(bin)
            .args(["serve", "--host", host, "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let result = (|| -> std::io::Result<String> {
            let mut stdout = String::new();
            // Keep the pipe open while the server prints the rest of its startup banner.
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            reader.read_line(&mut stdout)?;
            let port: u16 = stdout
                .trim()
                .rsplit(':')
                .next()
                .unwrap()
                .parse()
                .map_err(std::io::Error::other)?;
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))?;
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
            stream.write_all(
                b"GET /api/health HTTP/1.1\r\nHost: remote.test\r\nConnection: close\r\n\r\n",
            )?;
            let mut status = String::new();
            BufReader::new(stream).read_line(&mut status)?;
            Ok(status)
        })();
        let _ = child.kill();
        child.wait().unwrap();
        assert!(result.unwrap().starts_with(&format!("HTTP/1.1 {expected}")));
    }
}

fn tiny_process_request(origin: Option<&str>, fetch_site: Option<&str>) -> Request<Body> {
    let png = generate_sample_png_bytes(32, 24).unwrap();
    let b = "----CsrfBnd";
    let mut payload = Vec::new();
    payload.extend_from_slice(
        format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(&png);
    payload.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/process")
        .header(header::HOST, "127.0.0.1:7860")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={b}"),
        );
    if let Some(origin) = origin {
        req = req.header(header::ORIGIN, origin);
    }
    if let Some(site) = fetch_site {
        req = req.header("sec-fetch-site", site);
    }
    req.body(Body::from(payload)).unwrap()
}

#[tokio::test]
async fn web_rejects_cross_origin_posts_but_allows_studio_and_scripts() {
    let app = build_router(AppState::default());

    // A page on another local port can send a no-cors multipart POST; it must
    // be refused before any pixels are processed.
    for (origin, site) in [
        (Some("http://localhost:8765"), None),
        (Some("http://127.0.0.1:9999"), Some("same-site")),
        (Some("https://evil.example"), Some("cross-site")),
        (Some("null"), None),
        (None, Some("cross-site")),
    ] {
        let resp = app
            .clone()
            .oneshot(tiny_process_request(origin, site))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "origin {origin:?} site {site:?}"
        );
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(json["error"].as_str().unwrap().contains("not"), "{json}");
    }

    // The Studio page itself (same origin) and non-browser clients without an
    // Origin header keep working.
    for (origin, site) in [
        (Some("http://127.0.0.1:7860"), Some("same-origin")),
        (None, None),
        (None, Some("none")),
    ] {
        let resp = app
            .clone()
            .oneshot(tiny_process_request(origin, site))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "origin {origin:?}");
    }

    // Read-only GETs are unaffected.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .header(header::HOST, "127.0.0.1:7860")
                .header(header::ORIGIN, "http://elsewhere.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn web_batch_and_export_pack_match_cli_outputs_and_contact_sheets_byte_for_byte() {
    use base64::Engine;
    use pixelpatch::audit::find_audit_profile;
    use pixelpatch::batch::{BatchOptions, run_batch_with_audit};
    use pixelpatch::export_pack::{builtin_export_templates, write_export_pack_with_audit};
    use pixelpatch::fixture::generate_alpha_fixture;
    use pixelpatch::ops::{EncodeOptions, OutputFormat, encode_image};
    use pixelpatch::recipe::find_preset;

    let app = build_router(AppState::default());
    let recipe = find_preset("clean-product").unwrap().recipe;
    let recipe_json = serde_json::to_string(&recipe).unwrap();

    // 1. Batch parity: Studio /api/batch vs CLI run_batch_with_audit (images + contact sheet).
    let imgs = [
        ("a.png", generate_sample_png_bytes(180, 120).unwrap()),
        ("bad.png", b"invalid PNG".to_vec()),
        ("b.png", generate_sample_png_bytes(120, 180).unwrap()),
        (
            "c.png",
            encode_image(&generate_alpha_fixture(360, 270), EncodeOptions::default())
                .unwrap()
                .0,
        ),
        // Five successful images span two rows after excluding the broken upload.
        ("d.png", generate_sample_png_bytes(96, 320).unwrap()),
        ("e.png", generate_sample_png_bytes(320, 96).unwrap()),
    ];
    let tmp = tempfile::tempdir().unwrap();
    let in_dir = tmp.path().join("in");
    let out_dir = tmp.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();
    for (name, bytes) in &imgs {
        std::fs::write(in_dir.join(name), bytes).unwrap();
    }
    let cli_sheet_path = tmp.path().join("cli-batch-sheet.png");
    let ecom = find_audit_profile("ecommerce").unwrap();
    let cli_batch = run_batch_with_audit(
        &BatchOptions {
            input_dir: in_dir.clone(),
            output_dir: out_dir.clone(),
            recursive: false,
            overwrite: true,
            format_override: Some(OutputFormat::Png),
            jpeg_quality: 90,
            target_max_bytes: None,
            contact_sheet: Some(cli_sheet_path.clone()),
        },
        &recipe,
        &ecom.id,
        &ecom.policy,
    )
    .unwrap();

    let b = "----BatchParityBoundary";
    let mut payload = Vec::new();
    for (name, bytes) in &imgs {
        payload.extend_from_slice(
            format!(
                "--{b}\r\nContent-Disposition: form-data; name=\"images\"; filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        payload.extend_from_slice(bytes);
        payload.extend_from_slice(b"\r\n");
    }
    payload.extend_from_slice(
        format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"recipe\"\r\n\r\n{recipe_json}\r\n\
             --{b}\r\nContent-Disposition: form-data; name=\"format\"\r\n\r\npng\r\n\
             --{b}\r\nContent-Disposition: form-data; name=\"audit_profile\"\r\n\r\necommerce\r\n\
             --{b}--\r\n"
        )
        .as_bytes(),
    );
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/batch")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={b}"),
                )
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "application/json");
    let length = resp.headers()[header::CONTENT_LENGTH]
        .to_str()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body.len(), length);
    let batch_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(batch_json["succeeded"], 5);
    assert_eq!(batch_json["failed"], 1);
    assert_eq!(cli_batch.failed, 1);
    assert_eq!(cli_batch.contact_sheet_tiles, Some(5));
    for (idx, (name, _)) in imgs.iter().enumerate() {
        let item = &batch_json["items"][idx];
        assert_eq!(item["filename"], *name);
        if *name == "bad.png" {
            assert_eq!(item["ok"], false);
            assert!(item["error"].is_string());
            assert!(item.get("image_base64").is_none());
            assert!(!out_dir.join(name).exists());
            continue;
        }
        assert_eq!(item["ok"], true);
        let web_bytes = base64::engine::general_purpose::STANDARD
            .decode(item["image_base64"].as_str().unwrap())
            .unwrap();
        let cli_bytes = std::fs::read(out_dir.join(name)).unwrap();
        assert_eq!(web_bytes, cli_bytes, "batch output mismatch for {name}");
    }
    let web_sheet = base64::engine::general_purpose::STANDARD
        .decode(batch_json["contact_sheet_base64"].as_str().unwrap())
        .unwrap();
    let cli_sheet = std::fs::read(&cli_sheet_path).unwrap();
    assert_eq!(
        web_sheet, cli_sheet,
        "Studio /api/batch contact sheet must match CLI batch --contact-sheet byte for byte"
    );

    // 2. Export Pack parity across all 4 templates (every variant + contact sheet).
    let src_path = tmp.path().join("product.png");
    let src_bytes = generate_sample_png_bytes(300, 200).unwrap();
    std::fs::write(&src_path, &src_bytes).unwrap();
    for tpl in builtin_export_templates() {
        let cli_pack_dir = tmp.path().join(format!("pack-{}", tpl.id));
        let cli_pack_sheet = tmp.path().join(format!("pack-sheet-{}.png", tpl.id));
        let cli_summary = write_export_pack_with_audit(
            &src_path,
            &cli_pack_dir,
            &recipe,
            &tpl,
            Some(&cli_pack_sheet),
            true,
            &ecom.id,
            &ecom.policy,
        )
        .unwrap();

        let pb = "----PackParityBoundary";
        let mut pack_payload = Vec::new();
        pack_payload.extend_from_slice(
            format!(
                "--{pb}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"product.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        pack_payload.extend_from_slice(&src_bytes);
        pack_payload.extend_from_slice(
            format!(
                "\r\n--{pb}\r\nContent-Disposition: form-data; name=\"recipe\"\r\n\r\n{recipe_json}\r\n\
                 --{pb}\r\nContent-Disposition: form-data; name=\"template\"\r\n\r\n{}\r\n\
                 --{pb}\r\nContent-Disposition: form-data; name=\"audit_profile\"\r\n\r\necommerce\r\n\
                 --{pb}--\r\n",
                tpl.id
            )
            .as_bytes(),
        );
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/export-pack")
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={pb}"),
                    )
                    .body(Body::from(pack_payload))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let pack_json: serde_json::Value =
            serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
        for (idx, variant) in cli_summary.variants.iter().enumerate() {
            let web_v = base64::engine::general_purpose::STANDARD
                .decode(pack_json["variants"][idx]["image_base64"].as_str().unwrap())
                .unwrap();
            let cli_v = std::fs::read(cli_pack_dir.join(&variant.filename)).unwrap();
            assert_eq!(
                web_v, cli_v,
                "export-pack variant mismatch for {}/{}",
                tpl.id, variant.filename
            );
        }
        let web_psheet = base64::engine::general_purpose::STANDARD
            .decode(pack_json["contact_sheet_base64"].as_str().unwrap())
            .unwrap();
        let cli_psheet = std::fs::read(&cli_pack_sheet).unwrap();
        assert_eq!(
            web_psheet, cli_psheet,
            "export-pack contact sheet mismatch for {}",
            tpl.id
        );
    }
}

#[tokio::test]
async fn audit_api_warns_on_extension_mismatch_by_uploaded_name() {
    use pixelpatch::fixture::generate_sample_photo;
    use pixelpatch::ops::{EncodeOptions, OutputFormat, encode_image};
    let photo = generate_sample_photo(64, 48);
    let jpeg = encode_image(
        &photo,
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap()
    .0;
    let png = generate_sample_png_bytes(64, 48).unwrap();
    let boundary = "----PixelPatchExtensionMismatch";
    let mut body = Vec::new();
    // An upload without a filename is audited without an extension judgement.
    for (name, bytes) in [
        (Some("right.PNG"), &png),
        (Some("wrong.jpg"), &png),
        (Some("wrong.png"), &jpeg),
        (Some("plain"), &jpeg),
        (None, &jpeg),
    ] {
        let disposition = match name {
            Some(name) => format!("name=\"images\"; filename=\"{name}\""),
            None => "name=\"images\"; filename=\"\"".into(),
        };
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; {disposition}\r\nContent-Type: application/octet-stream\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let resp = build_router(AppState::default())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/audit")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let v: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let items = v["items"].as_array().unwrap();
    let statuses = items
        .iter()
        .map(|i| i["status"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(statuses, ["pass", "warn", "warn", "pass", "pass"]);
    assert_eq!(v["overall_status"], "warn");
    assert_eq!(
        items[1]["findings"][0]["message"],
        "File content is PNG but the name ends in .jpg. Rename it to wrong.png (if that name is taken, choose another unused name ending in .png; do not replace the existing file), or convert it to JPEG to keep the .jpg name."
    );
    assert_eq!(items[2]["findings"][0]["code"], "extension_mismatch");
    assert_eq!(items[2]["format"], "jpeg");
}
