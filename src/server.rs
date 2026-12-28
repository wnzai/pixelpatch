use std::convert::Infallible;
use std::net::SocketAddr;
use std::time::Instant;

use anyhow::Context;
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Multipart, Request, State, multipart::MultipartError},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::audit::{
    AuditPolicy, AuditProfile, AuditSummary, audit_failed_item, audit_named_file,
    audit_processed_item_with_bytes, builtin_audit_profiles, find_audit_profile, summarize_audit,
};
use crate::contact_sheet::{
    ContactSheetOptions, build_contact_sheet_from_tiles, prepare_contact_sheet_tile,
};
use crate::export_pack::{
    ExportPackSummary, ExportTemplate, ExportVariantSummary, builtin_export_templates,
    find_export_template, render_export_pack_with_audit,
};
use crate::fixture::generate_sample_png_bytes;
use crate::intent::{AiEndpointConfig, suggest_recipe, suggest_recipe_offline};
use crate::metrics::ProcessReport;
use crate::ops::{EncodeOptions, OutputFormat, process_bytes};
use crate::recipe::{Preset, Recipe, builtin_presets};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = concat!(
    include_str!("../web/zh.js"),
    "\n",
    include_str!("../web/batch-zip.js"),
    "\n",
    include_str!("../web/app.js")
);
const FAVICON_SVG: &str = include_str!("../site/assets/favicon.svg");
const APPLE_TOUCH_ICON: &[u8] = include_bytes!("../site/assets/apple-touch-icon.png");

const MAX_UPLOAD_MIB: usize = 64;
const MAX_UPLOAD_BYTES: usize = MAX_UPLOAD_MIB * 1024 * 1024;
const MAX_BATCH_UPLOAD_MIB: usize = MAX_UPLOAD_MIB * 2;
/// Pixel jobs that may run at once. Each 48 MP job holds roughly 0.8 GB of
/// RGBA buffers, and the allocator keeps its high-water mark after the burst,
/// so unbounded concurrency let 5 parallel uploads pin about 4 GB. Extra
/// requests wait for a slot instead.
const MAX_CONCURRENT_PIXEL_JOBS: usize = 2;

static PIXEL_JOBS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(MAX_CONCURRENT_PIXEL_JOBS);

/// Runs CPU-heavy image work on the blocking pool, at most
/// `MAX_CONCURRENT_PIXEL_JOBS` at a time. If the client disconnects while the
/// request is queued, the handler future is dropped and the job never starts.
async fn run_pixel_job<F, T>(job: F) -> Result<T, tokio::task::JoinError>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let _permit = PIXEL_JOBS
        .acquire()
        .await
        .expect("pixel job semaphore is never closed");
    tokio::task::spawn_blocking(job).await
}

#[derive(Clone, Default)]
pub struct AppState {
    pub default_ai: Option<AiEndpointConfig>,
}

pub fn build_router(state: AppState) -> Router {
    build_router_for_binding(state, true)
}

fn build_router_for_binding(state: AppState, loopback_only: bool) -> Router {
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
        .route("/api/suggest/local", post(local_suggest_handler))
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
        .layer(middleware::from_fn_with_state(
            loopback_only,
            security_headers_and_host_guard,
        ))
        .with_state(state)
}

async fn security_headers_and_host_guard(
    State(loopback_only): State<bool>,
    req: Request,
    next: Next,
) -> Response {
    if loopback_only
        && let Some(host) = req.headers().get(header::HOST)
        && !host.to_str().is_ok_and(is_loopback_host_header)
    {
        return api_error(
            StatusCode::FORBIDDEN,
            "expected a loopback Host header".into(),
        );
    }

    if req.method() != axum::http::Method::GET
        && req.method() != axum::http::Method::HEAD
        && let Err(reason) = check_same_origin(req.headers())
    {
        return api_error(StatusCode::FORBIDDEN, reason);
    }

    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

/// Rejects cross-site state-changing requests (CSRF). A page served from any
/// other origin, including another port on 127.0.0.1, can still send a
/// "simple" multipart POST with `mode: "no-cors"`, and the server would do the
/// work even though the page cannot read the reply. Browsers always attach
/// `Origin` to cross-origin POSTs, so the request must either carry no `Origin`
/// (curl, scripts and other non-browser clients) or one whose host and port
/// match the `Host` the request was sent to.
fn check_same_origin(headers: &axum::http::HeaderMap) -> Result<(), String> {
    if headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|site| site.eq_ignore_ascii_case("cross-site"))
    {
        return Err("cross-site requests to the PixelPatch studio API are not allowed".into());
    }
    let Some(origin) = headers.get(header::ORIGIN) else {
        return Ok(());
    };
    let origin = origin.to_str().unwrap_or_default();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let origin_authority = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"));
    match origin_authority {
        Some(authority) if !host.is_empty() && authority.eq_ignore_ascii_case(host) => Ok(()),
        _ => Err(format!(
            "request origin `{origin}` does not match this studio (`{host}`); \
             open PixelPatch at the address printed by `pixelpatch serve`"
        )),
    }
}

fn is_loopback_host_header(raw: &str) -> bool {
    let Ok(authority) = raw.parse::<axum::http::uri::Authority>() else {
        return false;
    };
    let host = authority.host().trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

pub async fn serve(host: &str, port: u16) -> anyhow::Result<()> {
    let host = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    let ip = host.parse::<std::net::IpAddr>().with_context(|| {
        format!("invalid bind address `{host}`; expected an IP address such as 127.0.0.1")
    })?;
    let addr = SocketAddr::new(ip, port);
    let listener = tokio::net::TcpListener::bind(addr).await.with_context(|| {
        format!(
            "failed to bind PixelPatch studio on {addr} (port may already be in use; try `--port <PORT>`)"
        )
    })?;
    let bound_addr = listener
        .local_addr()
        .context("failed to read bound socket address")?;
    let is_loopback = bound_addr.ip().is_loopback();

    let state = AppState {
        default_ai: AiEndpointConfig::from_env(),
    };
    let app = build_router_for_binding(state, is_loopback);

    if is_loopback {
        println!("PixelPatch studio running locally at http://{bound_addr}");
        println!("Local-first mode: all pixel processing runs on this machine.");
    } else {
        eprintln!(
            "warning: binding to non-loopback address {bound_addr}; PixelPatch Studio is reachable from other hosts on the network."
        );
        println!("PixelPatch studio listening on http://{bound_addr}");
    }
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
    match run_pixel_job(|| generate_sample_png_bytes(760, 500)).await {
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

// A separate route fails closed on older servers that would ignore an
// unfamiliar option on /api/suggest. It has no access to endpoint settings.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalSuggestRequest {
    prompt: String,
}

async fn local_suggest_handler(Json(req): Json<LocalSuggestRequest>) -> Response {
    if req.prompt.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "prompt must not be empty".into());
    }
    Json(suggest_recipe_offline(&req.prompt)).into_response()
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
) -> Response {
    if req.prompt.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "prompt must not be empty".into());
    }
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
    Json(suggestion).into_response()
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

    let result = run_pixel_job(move || process_bytes(&image_bytes, &recipe, options)).await;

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

    let result = run_pixel_job(move || process_bytes(&image_bytes, &recipe, options)).await;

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
        Err(e) => return multipart_error_response(e, MAX_UPLOAD_MIB, "invalid multipart"),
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
                        return multipart_error_response(e, MAX_UPLOAD_MIB, "failed to read image");
                    }
                }
            }
            _ => {
                let text = match read_text(field, MAX_UPLOAD_MIB).await {
                    Ok(text) => text,
                    Err(response) => return response,
                };
                match name.as_str() {
                    "recipe" => recipe_raw = Some(text),
                    "template" if !text.trim().is_empty() => template_id = text.trim().to_string(),
                    "filename" if !text.trim().is_empty() => {
                        filename_stem = text.trim().to_string()
                    }
                    _ => audit_form.capture(&name, &text),
                }
            }
        }
    }

    let Some(bytes) = image_bytes else {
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
    let pack_result = run_pixel_job(move || {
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

impl WebBatchResponse {
    fn into_segments(mut self) -> Result<Vec<Bytes>, String> {
        // Serialize all metadata first, leaving empty strings for the base64 payloads.
        // Only these fields use these keys. Serde escapes quotes in user strings.
        let images = self
            .items
            .iter_mut()
            .filter_map(|item| item.image_base64.as_mut());
        let payloads: Vec<_> = self
            .contact_sheet_base64
            .iter_mut()
            .chain(images)
            .map(|value| Bytes::from(std::mem::take(value)))
            .collect();
        let json = serde_json::to_string(&self).map_err(|err| err.to_string())?;
        let slots: Vec<_> = json
            .match_indices(r#""contact_sheet_base64":"""#)
            .chain(json.match_indices(r#""image_base64":"""#))
            .map(|(index, slot)| index + slot.len() - 1)
            .collect();
        if slots.len() != payloads.len() {
            return Err("invalid batch image slots".into());
        }
        let mut parts = Vec::with_capacity(2 * payloads.len() + 1);
        let mut offset = 0;
        let metadata = Bytes::from(json);
        for (end, payload) in slots.into_iter().zip(payloads) {
            if end <= offset {
                return Err("invalid batch image order".into());
            }
            parts.push(metadata.slice(offset..end));
            parts.push(payload);
            offset = end;
        }
        parts.push(metadata.slice(offset..));
        Ok(parts)
    }
}

async fn batch_handler(mut multipart: Multipart) -> Response {
    let started = Instant::now();
    let mut uploads = Vec::new();
    let mut recipe_raw: Option<String> = None;
    let mut format_raw: Option<String> = None;
    let mut quality_raw: Option<String> = None;
    let mut target_kb_raw: Option<String> = None;
    let mut audit_form = AuditFormOverrides::default();

    while let Some(field) = match multipart.next_field().await {
        Ok(f) => f,
        Err(e) => return multipart_error_response(e, MAX_BATCH_UPLOAD_MIB, "invalid multipart"),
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
                    Ok(data) => {
                        // Multipart buffers may have grown well beyond the file length.
                        let mut bytes = Vec::from(data);
                        bytes.shrink_to_fit();
                        uploads.push((fname, bytes));
                    }
                    Err(e) => {
                        return multipart_error_response(
                            e,
                            MAX_BATCH_UPLOAD_MIB,
                            &format!("failed to read uploaded image `{fname}`"),
                        );
                    }
                }
            }
            _ => {
                let text = match read_text(field, MAX_BATCH_UPLOAD_MIB).await {
                    Ok(text) => text,
                    Err(response) => return response,
                };
                match name.as_str() {
                    "recipe" => recipe_raw = Some(text),
                    "format" => format_raw = Some(text),
                    "quality" => quality_raw = Some(text),
                    "target_kb" => target_kb_raw = Some(text),
                    _ => audit_form.capture(&name, &text),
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

    let quality = match parse_quality_str(quality_raw.as_deref()) {
        Ok(q) => q,
        Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg),
    };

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

    let batch_res = run_pixel_job(move || {
        let mut items = Vec::with_capacity(uploads.len());
        let mut audit_items = Vec::with_capacity(uploads.len());
        let mut sheet_tiles = Vec::new();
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
                    audit_items.push(audit_processed_item_with_bytes(
                        item_id,
                        &fname,
                        &output_filename,
                        &processed.image,
                        &processed.encoded,
                        &processed.report,
                        &policy,
                    ));
                    // Release full-resolution pixels before processing the next upload.
                    sheet_tiles.push(prepare_contact_sheet_tile(
                        &processed.image,
                        ContactSheetOptions::BATCH_TILE_SIZE,
                    ));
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

        let contact_sheet_base64 = if !sheet_tiles.is_empty() {
            build_contact_sheet_from_tiles(
                &sheet_tiles,
                &ContactSheetOptions::for_batch(sheet_tiles.len()),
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
        Ok(resp) => match resp.into_segments() {
            Ok(parts) => {
                let len = parts.iter().map(|part| part.len() as u64).sum::<u64>();
                let stream = futures_util::stream::iter(parts.into_iter().map(Ok::<_, Infallible>));
                (
                    [
                        (header::CONTENT_TYPE, "application/json".to_owned()),
                        (header::CONTENT_LENGTH, len.to_string()),
                    ],
                    Body::from_stream(stream),
                )
                    .into_response()
            }
            Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
        },
        Err(err) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("batch worker failed: {err}"),
        ),
    }
}

async fn audit_handler(mut multipart: Multipart) -> Response {
    let mut uploads: Vec<(String, Option<String>, Vec<u8>)> = Vec::new();
    let mut audit_form = AuditFormOverrides::default();

    while let Some(field) = match multipart.next_field().await {
        Ok(f) => f,
        Err(e) => return multipart_error_response(e, MAX_BATCH_UPLOAD_MIB, "invalid multipart"),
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
                let named = field
                    .file_name()
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned);
                let fname = named.clone().unwrap_or_else(|| "image.png".into());
                match field.bytes().await {
                    Ok(data) => uploads.push((fname, named, data.to_vec())),
                    Err(e) => {
                        return multipart_error_response(
                            e,
                            MAX_BATCH_UPLOAD_MIB,
                            &format!("failed to read uploaded image `{fname}`"),
                        );
                    }
                }
            }
            _ => match read_text(field, MAX_BATCH_UPLOAD_MIB).await {
                Ok(text) => audit_form.capture(&name, &text),
                Err(response) => return response,
            },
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

    let audit_res = run_pixel_job(move || {
        let items = uploads
            .into_iter()
            .enumerate()
            .map(|(idx, (fname, named, bytes))| {
                audit_named_file(
                    format!("audit-{}", idx + 1),
                    &fname,
                    &fname,
                    named.as_deref(),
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
    let mut quality_raw: Option<String> = None;
    let mut target_kb_raw: Option<String> = None;
    let mut filename_stem = "image".to_string();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| multipart_error_response(e, MAX_UPLOAD_MIB, "invalid multipart"))?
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
                    multipart_error_response(e, MAX_UPLOAD_MIB, "failed to read image")
                })?;
                image_bytes = Some(data.to_vec());
            }
            "recipe" => recipe_raw = Some(read_text(field, MAX_UPLOAD_MIB).await?),
            "format" => format_raw = Some(read_text(field, MAX_UPLOAD_MIB).await?),
            "quality" => quality_raw = Some(read_text(field, MAX_UPLOAD_MIB).await?),
            "target_kb" => target_kb_raw = Some(read_text(field, MAX_UPLOAD_MIB).await?),
            "filename" => {
                let text = read_text(field, MAX_UPLOAD_MIB).await?;
                if !text.trim().is_empty() {
                    filename_stem = text.trim().to_string();
                }
            }
            _ => {}
        }
    }

    let image_bytes = image_bytes.ok_or_else(|| {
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

    let quality = parse_quality_str(quality_raw.as_deref())
        .map_err(|msg| api_error(StatusCode::BAD_REQUEST, msg))?;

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

async fn read_text(
    field: axum::extract::multipart::Field<'_>,
    limit: usize,
) -> Result<String, Response> {
    field
        .text()
        .await
        .map_err(|e| multipart_error_response(e, limit, "failed to read form field"))
}

fn parse_quality_str(raw: Option<&str>) -> Result<u8, String> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(90);
    };
    let q = text
        .parse::<u8>()
        .map_err(|_| format!("invalid `quality` value `{text}`; expected integer in 1..=100"))?;
    if !(1..=100).contains(&q) {
        return Err(format!(
            "invalid `quality` value `{q}`; expected integer in 1..=100"
        ));
    }
    Ok(q)
}

fn multipart_error_response(err: MultipartError, max_mib: usize, context: &str) -> Response {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("upload exceeds maximum allowed size ({max_mib} MiB)"),
        );
    }
    api_error(err.status(), format!("{context}: {err}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_segments_preserve_serde_bytes_and_reuse_image_storage() {
        let item = |image: Option<&str>| WebBatchItem {
            filename: "中文 \"image_base64\":\"\" \\ \n.png".into(),
            output_filename: "out.png".into(),
            ok: image.is_some(),
            mime_type: image.map(|_| "image/png".into()),
            image_base64: image.map(str::to_owned),
            report: None,
            error: image
                .is_none()
                .then(|| "\"contact_sheet_base64\":\"\"".into()),
        };
        for images in [vec![None], vec![Some("YQ=="), None, Some("Yg==")]] {
            let succeeded = images.iter().flatten().count();
            let response = WebBatchResponse {
                total_files: images.len(),
                succeeded,
                failed: images.len() - succeeded,
                total_bytes_before: succeeded,
                total_bytes_after: succeeded,
                total_duration_ms: 1.0,
                contact_sheet_base64: (succeeded > 0).then(|| "Yw==".into()),
                audit: summarize_audit("balanced", &AuditPolicy::default(), vec![]),
                items: images.into_iter().map(item).collect(),
            };
            let expected = serde_json::to_vec(&response).unwrap();
            let pointers: Vec<_> = response
                .contact_sheet_base64
                .iter()
                .chain(
                    response
                        .items
                        .iter()
                        .filter_map(|i| i.image_base64.as_ref()),
                )
                .map(|s| s.as_ptr())
                .collect();
            let parts = response.into_segments().unwrap();
            assert_eq!(parts.concat(), expected);
            assert_eq!(parts.len(), 2 * pointers.len() + 1);
            for (part, pointer) in parts.iter().skip(1).step_by(2).zip(pointers) {
                assert_eq!(part.as_ptr(), pointer);
            }
        }
    }
}
