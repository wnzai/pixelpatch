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

    // GET / serves HTML UI
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = resp.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&html).contains("PixelPatch"));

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
