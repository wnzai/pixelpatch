use std::net::SocketAddr;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, State},
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::fixture::generate_sample_png_bytes;
use crate::intent::{AiEndpointConfig, RecipeSuggestion, suggest_recipe};
use crate::metrics::ProcessReport;
use crate::ops::{EncodeOptions, OutputFormat, process_bytes};
use crate::recipe::{Preset, Recipe, builtin_presets};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");

const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct AppState {
    pub default_ai: Option<AiEndpointConfig>,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/assets/app.css", get(css_handler))
        .route("/assets/app.js", get(js_handler))
        .route("/api/health", get(health_handler))
        .route("/api/presets", get(presets_handler))
        .route("/api/sample", get(sample_handler))
        .route("/api/suggest", post(suggest_handler))
        .route(
            "/api/process",
            post(process_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/api/export",
            post(export_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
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

async fn sample_handler() -> Response {
    match generate_sample_png_bytes(760, 500) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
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
    };

    match process_bytes(&parsed.image_bytes, &parsed.recipe, options) {
        Ok(processed) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&processed.encoded);
            Json(ProcessResponse {
                image_base64: b64,
                mime_type: processed.format.mime_type().to_string(),
                report: processed.report,
                recipe: parsed.recipe,
            })
            .into_response()
        }
        Err(err) => api_error(StatusCode::BAD_REQUEST, err.to_string()),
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
    };

    match process_bytes(&parsed.image_bytes, &parsed.recipe, options) {
        Ok(processed) => {
            let stem = sanitize_filename(&parsed.filename_stem);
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
        Err(err) => api_error(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

struct ParsedProcessRequest {
    image_bytes: Vec<u8>,
    recipe: Recipe,
    format: OutputFormat,
    quality: u8,
    filename_stem: String,
}

async fn parse_process_multipart(
    mut multipart: Multipart,
) -> Result<ParsedProcessRequest, Response> {
    let mut image_bytes: Option<Vec<u8>> = None;
    let mut recipe_raw: Option<String> = None;
    let mut format_raw: Option<String> = None;
    let mut quality: u8 = 90;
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

    Ok(ParsedProcessRequest {
        image_bytes,
        recipe,
        format,
        quality,
        filename_stem,
    })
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
