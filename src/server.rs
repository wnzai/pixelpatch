use std::net::SocketAddr;
use std::time::Instant;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, State},
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::audit::{
    AuditPolicy, AuditProfile, AuditSummary, audit_encoded_bytes, audit_failed_item,
    audit_processed_item, builtin_audit_profiles, find_audit_profile, summarize_audit,
};
use crate::contact_sheet::{ContactSheetOptions, build_contact_sheet};
use crate::export_pack::{
    ExportPackSummary, ExportTemplate, ExportVariantSummary, builtin_export_templates,
    find_export_template, render_export_pack_with_audit,
};
use crate::fixture::generate_sample_png_bytes;
use crate::intent::{AiEndpointConfig, RecipeSuggestion, suggest_recipe};
use crate::metrics::ProcessReport;
use crate::ops::{EncodeOptions, OutputFormat, process_bytes};
use crate::recipe::{Preset, Recipe, builtin_presets};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");
const FAVICON_SVG: &str = include_str!("../site/assets/favicon.svg");
const APPLE_TOUCH_ICON: &[u8] = include_bytes!("../site/assets/apple-touch-icon.png");

const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct AppState {
    pub default_ai: Option<AiEndpointConfig>,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/favicon.svg", get(favicon_svg_handler))
        .route("/apple-touch-icon.png", get(apple_touch_icon_handler))
        .route("/assets/app.css", get(css_handler))
        .route("/assets/app.js", get(js_handler))
        .route("/api/health", get(health_handler))
        .route("/api/presets", get(presets_handler))
        .route("/api/export-templates", get(export_templates_handler))
        .route("/api/audit-profiles", get(audit_profiles_handler))
        .route("/api/recipe/validate", post(validate_recipe_handler))
        .route("/api/sample", get(sample_handler))
        .route("/api/suggest", post(suggest_handler))
        .route(
            "/api/audit",
            post(audit_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES * 2)),
        )
        .route(
            "/api/process",
            post(process_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/api/export",
            post(export_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/api/export-pack",
            post(export_pack_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/api/batch",
            post(batch_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES * 2)),
        )
        .with_state(state)
}

pub async fn serve(host: &str, port: u16) -> anyhow::Result<()> {
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let state = AppState {
        default_ai: AiEndpointConfig::from_env(),
    };
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("PixelPatch studio running locally at http://{addr}");
    println!("Local-first mode: all pixel processing runs on this machine.");
    println!("Press Ctrl+C to stop.");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

async fn index_handler() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn css_handler() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], APP_CSS)
}

async fn js_handler() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        APP_JS,
    )
}

async fn favicon_svg_handler() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        FAVICON_SVG,
    )
}

async fn apple_touch_icon_handler() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        APPLE_TOUCH_ICON,
    )
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    name: &'static str,
    version: &'static str,
    local_only_pixels: bool,
    ai_endpoint_configured: bool,
}

async fn health_handler(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        name: "pixelpatch",
        version: env!("CARGO_PKG_VERSION"),
        local_only_pixels: true,
        ai_endpoint_configured: state.default_ai.is_some(),
    })
}

async fn presets_handler() -> Json<Vec<Preset>> {
    Json(builtin_presets())
}

async fn export_templates_handler() -> Json<Vec<ExportTemplate>> {
    Json(builtin_export_templates())
}

async fn audit_profiles_handler() -> Json<Vec<AuditProfile>> {
    Json(builtin_audit_profiles())
}

#[derive(Serialize)]
struct ValidateRecipeResponse {
    valid: bool,
    operation_count: usize,
    recipe: Recipe,
}

async fn validate_recipe_handler(body: String) -> Response {
    match Recipe::from_json_str(&body) {
        Ok(recipe) => Json(ValidateRecipeResponse {
            valid: true,
            operation_count: recipe.operations.len(),
            recipe,
        })
        .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

async fn sample_handler() -> Response {
    match tokio::task::spawn_blocking(|| generate_sample_png_bytes(760, 500)).await {
        Ok(Ok(bytes)) => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(err)) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("background task failed: {err}"),
        ),
    }
}

#[derive(Deserialize)]
struct SuggestRequest {
    prompt: String,
    width: Option<u32>,
    height: Option<u32>,
    ai_endpoint: Option<String>,
    ai_model: Option<String>,
    ai_api_key: Option<String>,
}

async fn suggest_handler(
    State(state): State<AppState>,
    Json(req): Json<SuggestRequest>,
) -> Json<RecipeSuggestion> {
    let dims = match (req.width, req.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
        _ => None,
    };

    let custom_ai = req
        .ai_endpoint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|url| AiEndpointConfig {
            base_url: url.to_string(),
            api_key: req
                .ai_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            model: req
                .ai_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("gpt-4o-mini")
                .to_string(),
        });

    let ai_cfg = custom_ai.as_ref().or(state.default_ai.as_ref());
    let suggestion = suggest_recipe(&req.prompt, dims, ai_cfg).await;
    Json(suggestion)
}

#[derive(Serialize)]
struct ProcessResponse {
    image_base64: String,
    mime_type: String,
    report: ProcessReport,
    recipe: Recipe,
}

async fn process_handler(multipart: Multipart) -> Response {
    let parsed = match parse_process_multipart(multipart).await {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let options = EncodeOptions {
        format: parsed.format,
        jpeg_quality: parsed.quality,
        target_max_bytes: parsed.target_max_bytes,
    };

    let image_bytes = parsed.image_bytes;
    let recipe = parsed.recipe;
    let recipe_for_resp = recipe.clone();

    let result =
        tokio::task::spawn_blocking(move || process_bytes(&image_bytes, &recipe, options)).await;

    match result {
        Ok(Ok(processed)) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&processed.encoded);
            Json(ProcessResponse {
                image_base64: b64,
                mime_type: processed.format.mime_type().to_string(),
                report: processed.report,
                recipe: recipe_for_resp,
            })
            .into_response()
        }
        Ok(Err(err)) => api_error(StatusCode::BAD_REQUEST, err.to_string()),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("processing worker failed: {err}"),
        ),
    }
}

async fn export_handler(multipart: Multipart) -> Response {
    let parsed = match parse_process_multipart(multipart).await {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let options = EncodeOptions {
        format: parsed.format,
        jpeg_quality: parsed.quality,
        target_max_bytes: parsed.target_max_bytes,
    };

    let image_bytes = parsed.image_bytes;
    let recipe = parsed.recipe;
    let filename_stem = parsed.filename_stem;

    let result =
        tokio::task::spawn_blocking(move || process_bytes(&image_bytes, &recipe, options)).await;

    match result {
        Ok(Ok(processed)) => {
            let stem = sanitize_filename(&filename_stem);
            let filename = format!("{stem}-pixelpatch.{}", processed.format.extension());
            let mut resp = Response::new(axum::body::Body::from(processed.encoded));
            let headers = resp.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(processed.format.mime_type()),
            );
            if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            {
                headers.insert(header::CONTENT_DISPOSITION, disp);
            }
            resp
        }
        Ok(Err(err)) => api_error(StatusCode::BAD_REQUEST, err.to_string()),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("export worker failed: {err}"),
        ),
    }
}

#[derive(Serialize)]
struct ExportPackVariantPayload {
    summary: ExportVariantSummary,
    mime_type: String,
    image_base64: String,
}

#[derive(Serialize)]
struct ExportPackApiResponse {
    summary: ExportPackSummary,
    audit: AuditSummary,
    contact_sheet_base64: Option<String>,
    variants: Vec<ExportPackVariantPayload>,
}

async fn export_pack_handler(mut multipart: Multipart) -> Response {
    let mut image_bytes: Option<Vec<u8>> = None;
    let mut recipe_raw: Option<String> = None;
    let mut template_id = "ecommerce-pack".to_string();
    let mut filename_stem = "image".to_string();
    let mut audit_form = AuditFormOverrides::default();

    while let Some(field) = match multipart.next_field().await {
        Ok(f) => f,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, format!("invalid multipart: {e}")),
    } {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "image" => {
                if let Some(fname) = field.file_name() {
                    let stem = std::path::Path::new(fname)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image");
                    if !stem.is_empty() {
                        filename_stem = stem.to_string();
                    }
                }
                match field.bytes().await {
                    Ok(data) => image_bytes = Some(data.to_vec()),
                    Err(e) => {
                        return api_error(
                            StatusCode::BAD_REQUEST,
                            format!("failed to read image: {e}"),
                        );
                    }
                }
            }
            "recipe" => {
                if let Ok(text) = field.text().await {
                    recipe_raw = Some(text);
                }
            }
            "template" => {
                if let Ok(text) = field.text().await
                    && !text.trim().is_empty()
                {
                    template_id = text.trim().to_string();
                }
            }
            "filename" => {
                if let Ok(text) = field.text().await
                    && !text.trim().is_empty()
                {
                    filename_stem = text.trim().to_string();
                }
            }
            _ => {
                if let Ok(text) = field.text().await {
                    audit_form.capture(&name, &text);
                }
            }
        }
    }

    let Some(bytes) = image_bytes.filter(|b| !b.is_empty()) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "missing `image` upload field".into(),
        );
    };

    let Some(template) = find_export_template(&template_id) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!("unknown export template `{template_id}`"),
        );
    };

    let (policy_id, policy) = match audit_form.resolve() {
        Ok(pair) => pair,
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg),
    };

    let recipe = match recipe_raw {
        Some(raw) if !raw.trim().is_empty() => match Recipe::from_json_str(&raw) {
            Ok(r) => r,
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err.to_string()),
        },
        _ => Recipe::default(),
    };

    let policy_id_clone = policy_id.clone();
    let policy_clone = policy.clone();
    let pack_result = tokio::task::spawn_blocking(move || {
        render_export_pack_with_audit(
            &bytes,
            &filename_stem,
            &recipe,
            &template,
            true,
            &policy_id_clone,
            &policy_clone,
        )
    })
    .await;

    match pack_result {
        Ok(Ok(rendered)) => {
            let audit = rendered
                .summary
                .audit
                .clone()
                .unwrap_or_else(|| summarize_audit(&policy_id, &policy, vec![]));
            let variants = rendered
                .variants
                .into_iter()
                .map(|v| ExportPackVariantPayload {
                    summary: v.summary,
                    mime_type: v.mime_type.to_string(),
                    image_base64: base64::engine::general_purpose::STANDARD.encode(&v.encoded),
                })
                .collect();
            let contact_sheet_base64 = rendered
                .contact_sheet_png
                .as_ref()
                .map(|b| base64::engine::general_purpose::STANDARD.encode(b));

            Json(ExportPackApiResponse {
                summary: rendered.summary,
                audit,
                contact_sheet_base64,
                variants,
            })
            .into_response()
        }
        Ok(Err(err)) => api_error(StatusCode::BAD_REQUEST, err.to_string()),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("export pack worker failed: {err}"),
        ),
    }
}

#[derive(Serialize)]
struct WebBatchItem {
    filename: String,
    output_filename: String,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    report: Option<ProcessReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct WebBatchResponse {
    total_files: usize,
    succeeded: usize,
    failed: usize,
    total_bytes_before: usize,
    total_bytes_after: usize,
    total_duration_ms: f64,
    contact_sheet_base64: Option<String>,
    audit: AuditSummary,
    items: Vec<WebBatchItem>,
}

async fn batch_handler(mut multipart: Multipart) -> Response {
    let started = Instant::now();
    let mut uploads: Vec<(String, Vec<u8>)> = Vec::new();
    let mut recipe_raw: Option<String> = None;
    let mut format_raw: Option<String> = None;
    let mut quality: u8 = 90;
    let mut target_kb_raw: Option<String> = None;
    let mut audit_form = AuditFormOverrides::default();

    while let Some(field) = match multipart.next_field().await {
        Ok(f) => f,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, format!("invalid multipart: {e}")),
    } {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "images" | "image" => {
                if uploads.len() >= 24 {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        "web batch supports up to 24 images per run; use `pixelpatch batch` CLI for large folders"
                            .into(),
                    );
                }
                let fname = field.file_name().unwrap_or("image.png").to_string();
                match field.bytes().await {
                    Ok(data) if !data.is_empty() => uploads.push((fname, data.to_vec())),
                    Ok(_) => {}
                    Err(e) => {
                        return api_error(
                            StatusCode::BAD_REQUEST,
                            format!("failed to read uploaded image `{fname}`: {e}"),
                        );
                    }
                }
            }
            "recipe" => {
                if let Ok(text) = field.text().await {
                    recipe_raw = Some(text);
                }
            }
            "format" => {
                if let Ok(text) = field.text().await {
                    format_raw = Some(text);
                }
            }
            "quality" => {
                if let Ok(text) = field.text().await
                    && let Ok(q) = text.trim().parse::<u8>()
                {
                    quality = q.clamp(1, 100);
                }
            }
            "target_kb" => {
                if let Ok(text) = field.text().await
                    && !text.trim().is_empty()
                {
                    target_kb_raw = Some(text.trim().to_string());
                }
            }
            _ => {
                if let Ok(text) = field.text().await {
                    audit_form.capture(&name, &text);
                }
            }
        }
    }

    if uploads.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "upload at least one image in the `images` multipart field".into(),
        );
    }

    let target_max_bytes = match parse_target_kb_str(target_kb_raw.as_deref()) {
        Ok(v) => v,
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg),
    };

    let (policy_id, policy) = match audit_form.resolve() {
        Ok(pair) => pair,
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg),
    };

    let recipe = match recipe_raw {
        Some(raw) if !raw.trim().is_empty() => match Recipe::from_json_str(&raw) {
            Ok(r) => r,
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err.to_string()),
        },
        _ => Recipe::default(),
    };

    let format = match format_raw.as_deref() {
        Some(f) if !f.trim().is_empty() => match OutputFormat::parse(f) {
            Ok(fmt) => fmt,
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err.to_string()),
        },
        _ => OutputFormat::Png,
    };

    let batch_res = tokio::task::spawn_blocking(move || {
        let mut items = Vec::with_capacity(uploads.len());
        let mut audit_items = Vec::with_capacity(uploads.len());
        let mut sheet_images = Vec::new();
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut total_before = 0usize;
        let mut total_after = 0usize;

        for (idx, (fname, bytes)) in uploads.into_iter().enumerate() {
            let stem = std::path::Path::new(&fname)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("image");
            let output_filename = format!(
                "{}-pixelpatch.{}",
                sanitize_filename(stem),
                format.extension()
            );
            let before_len = bytes.len();
            let item_id = format!("batch-{}", idx + 1);
            match process_bytes(
                &bytes,
                &recipe,
                EncodeOptions {
                    format,
                    jpeg_quality: quality,
                    target_max_bytes,
                },
            ) {
                Ok(processed) => {
                    succeeded += 1;
                    total_before += before_len;
                    total_after += processed.encoded.len();
                    audit_items.push(audit_processed_item(
                        item_id,
                        &fname,
                        &output_filename,
                        &processed.image,
                        &processed.report,
                        &policy,
                    ));
                    sheet_images.push(processed.image);
                    items.push(WebBatchItem {
                        filename: fname,
                        output_filename,
                        ok: true,
                        mime_type: Some(format.mime_type().to_string()),
                        image_base64: Some(
                            base64::engine::general_purpose::STANDARD.encode(&processed.encoded),
                        ),
                        report: Some(processed.report),
                        error: None,
                    });
                }
                Err(err) => {
                    failed += 1;
                    let msg = err.to_string();
                    audit_items.push(audit_failed_item(
                        item_id,
                        &fname,
                        &output_filename,
                        msg.clone(),
                    ));
                    items.push(WebBatchItem {
                        filename: fname,
                        output_filename,
                        ok: false,
                        mime_type: None,
                        image_base64: None,
                        report: None,
                        error: Some(msg),
                    });
                }
            }
        }

        let contact_sheet_base64 = if !sheet_images.is_empty() {
            build_contact_sheet(
                &sheet_images,
                &ContactSheetOptions {
                    columns: sheet_images.len().min(4) as u32,
                    tile_size: 220,
                    padding: 14,
                    ..ContactSheetOptions::default()
                },
            )
            .ok()
            .map(|s| base64::engine::general_purpose::STANDARD.encode(&s.encoded_png))
        } else {
            None
        };

        let audit = summarize_audit(&policy_id, &policy, audit_items);
        let total_duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

        WebBatchResponse {
            total_files: items.len(),
            succeeded,
            failed,
            total_bytes_before: total_before,
            total_bytes_after: total_after,
            total_duration_ms,
            contact_sheet_base64,
            audit,
            items,
        }
    })
    .await;

    match batch_res {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("batch worker failed: {err}"),
        ),
    }
}

async fn audit_handler(mut multipart: Multipart) -> Response {
    let mut uploads: Vec<(String, Vec<u8>)> = Vec::new();
    let mut audit_form = AuditFormOverrides::default();

    while let Some(field) = match multipart.next_field().await {
        Ok(f) => f,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, format!("invalid multipart: {e}")),
    } {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "images" | "image" => {
                if uploads.len() >= 24 {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        "web audit supports up to 24 images per request; use `pixelpatch audit` CLI for large folders"
                            .into(),
                    );
                }
                let fname = field.file_name().unwrap_or("image.png").to_string();
                match field.bytes().await {
                    Ok(data) if !data.is_empty() => uploads.push((fname, data.to_vec())),
                    Ok(_) => {}
                    Err(e) => {
                        return api_error(
                            StatusCode::BAD_REQUEST,
                            format!("failed to read uploaded image `{fname}`: {e}"),
                        );
                    }
                }
            }
            _ => {
                if let Ok(text) = field.text().await {
                    audit_form.capture(&name, &text);
                }
            }
        }
    }

    if uploads.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "upload at least one image in the `images` or `image` multipart field".into(),
        );
    }

    let (policy_id, policy) = match audit_form.resolve() {
        Ok(pair) => pair,
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg),
    };

    let audit_res = tokio::task::spawn_blocking(move || {
        let items = uploads
            .into_iter()
            .enumerate()
            .map(|(idx, (fname, bytes))| {
                audit_encoded_bytes(
                    format!("audit-{}", idx + 1),
                    &fname,
                    &fname,
                    &bytes,
                    &policy,
                )
            })
            .collect();
        summarize_audit(&policy_id, &policy, items)
    })
    .await;

    match audit_res {
        Ok(summary) => Json(summary).into_response(),
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("audit worker failed: {err}"),
        ),
    }
}

#[derive(Default)]
struct AuditFormOverrides {
    profile: Option<String>,
    max_kb: Option<String>,
    min_width: Option<String>,
    min_height: Option<String>,
    max_upscale: Option<String>,
    require_alpha: bool,
    allow_metadata: bool,
}

impl AuditFormOverrides {
    fn capture(&mut self, name: &str, value: &str) {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return;
        }
        match name {
            "audit_profile" | "profile" => self.profile = Some(trimmed.to_string()),
            "max_kb" => self.max_kb = Some(trimmed.to_string()),
            "min_width" => self.min_width = Some(trimmed.to_string()),
            "min_height" => self.min_height = Some(trimmed.to_string()),
            "max_upscale" => self.max_upscale = Some(trimmed.to_string()),
            "require_alpha" => {
                self.require_alpha = matches!(
                    trimmed.to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "allow_metadata" => {
                self.allow_metadata = matches!(
                    trimmed.to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            _ => {}
        }
    }

    fn resolve(&self) -> Result<(String, AuditPolicy), String> {
        let profile_name = self.profile.as_deref().unwrap_or("balanced");
        let profile = find_audit_profile(profile_name).ok_or_else(|| {
            let names = builtin_audit_profiles()
                .into_iter()
                .map(|p| p.id)
                .collect::<Vec<_>>()
                .join(", ");
            format!("unknown audit profile `{profile_name}`; expected one of: {names}")
        })?;

        let max_kb = match &self.max_kb {
            Some(raw) => Some(
                raw.parse::<u64>()
                    .map_err(|_| format!("invalid `max_kb` value `{raw}`; expected integer KB"))?,
            ),
            None => None,
        };
        let min_width = match &self.min_width {
            Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
                format!("invalid `min_width` value `{raw}`; expected positive integer px")
            })?),
            None => None,
        };
        let min_height = match &self.min_height {
            Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
                format!("invalid `min_height` value `{raw}`; expected positive integer px")
            })?),
            None => None,
        };
        let max_upscale = match &self.max_upscale {
            Some(raw) => Some(raw.parse::<f64>().map_err(|_| {
                format!("invalid `max_upscale` value `{raw}`; expected number like 1.5")
            })?),
            None => None,
        };

        let mut policy = profile
            .policy
            .with_overrides(
                max_kb,
                min_width,
                min_height,
                max_upscale,
                self.require_alpha,
            )
            .map_err(|e| e.to_string())?;
        if self.allow_metadata {
            policy.require_metadata_stripped = false;
        }
        Ok((profile.id, policy))
    }
}

struct ParsedProcessRequest {
    image_bytes: Vec<u8>,
    recipe: Recipe,
    format: OutputFormat,
    quality: u8,
    target_max_bytes: Option<usize>,
    filename_stem: String,
}

async fn parse_process_multipart(
    mut multipart: Multipart,
) -> Result<ParsedProcessRequest, Response> {
    let mut image_bytes: Option<Vec<u8>> = None;
    let mut recipe_raw: Option<String> = None;
    let mut format_raw: Option<String> = None;
    let mut quality: u8 = 90;
    let mut target_kb_raw: Option<String> = None;
    let mut filename_stem = "image".to_string();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, format!("invalid multipart: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "image" => {
                if let Some(fname) = field.file_name() {
                    let stem = std::path::Path::new(fname)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image");
                    if !stem.is_empty() {
                        filename_stem = stem.to_string();
                    }
                }
                let data = field.bytes().await.map_err(|e| {
                    api_error(
                        StatusCode::BAD_REQUEST,
                        format!("failed to read image: {e}"),
                    )
                })?;
                image_bytes = Some(data.to_vec());
            }
            "recipe" => {
                let text = field.text().await.map_err(|e| {
                    api_error(
                        StatusCode::BAD_REQUEST,
                        format!("failed to read recipe: {e}"),
                    )
                })?;
                recipe_raw = Some(text);
            }
            "format" => {
                if let Ok(text) = field.text().await {
                    format_raw = Some(text);
                }
            }
            "quality" => {
                if let Ok(text) = field.text().await
                    && let Ok(q) = text.trim().parse::<u8>()
                {
                    quality = q.clamp(1, 100);
                }
            }
            "target_kb" => {
                if let Ok(text) = field.text().await
                    && !text.trim().is_empty()
                {
                    target_kb_raw = Some(text.trim().to_string());
                }
            }
            "filename" => {
                if let Ok(text) = field.text().await
                    && !text.trim().is_empty()
                {
                    filename_stem = text.trim().to_string();
                }
            }
            _ => {}
        }
    }

    let image_bytes = image_bytes.filter(|b| !b.is_empty()).ok_or_else(|| {
        api_error(
            StatusCode::BAD_REQUEST,
            "missing `image` upload field".into(),
        )
    })?;

    let recipe = match recipe_raw {
        Some(raw) if !raw.trim().is_empty() => Recipe::from_json_str(&raw)
            .map_err(|e| api_error(StatusCode::BAD_REQUEST, e.to_string()))?,
        _ => Recipe::default(),
    };

    let format = match format_raw.as_deref() {
        Some(f) if !f.trim().is_empty() => {
            OutputFormat::parse(f).map_err(|e| api_error(StatusCode::BAD_REQUEST, e.to_string()))?
        }
        _ => OutputFormat::Png,
    };

    let target_max_bytes = parse_target_kb_str(target_kb_raw.as_deref())
        .map_err(|msg| api_error(StatusCode::BAD_REQUEST, msg))?;

    Ok(ParsedProcessRequest {
        image_bytes,
        recipe,
        format,
        quality,
        target_max_bytes,
        filename_stem,
    })
}

fn parse_target_kb_str(raw: Option<&str>) -> Result<Option<usize>, String> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let kb = text
        .parse::<u64>()
        .map_err(|_| format!("invalid `target_kb` value `{text}`; expected integer KB"))?;
    if kb == 0 || kb > 50_000 {
        return Err(format!(
            "invalid `target_kb` value `{kb}`; expected integer in 1..=50000 KB"
        ));
    }
    Ok(Some((kb as usize).saturating_mul(1024)))
}

fn sanitize_filename(stem: &str) -> String {
    let cleaned: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "image".into()
    } else {
        cleaned
    }
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

fn api_error(status: StatusCode, message: String) -> Response {
    (status, Json(ErrorBody { error: message })).into_response()
}
