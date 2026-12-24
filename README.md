# PixelPatch

**A local-first, deterministic Rust image repair pipeline with offline natural-language recipe suggestions and a zero-upload browser studio.**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-111827.svg)](#license)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-111827.svg)](https://www.rust-lang.org/)

> **AI may suggest an edit recipe. Deterministic Rust code applies every pixel.**
> Single ~5.2 MB native binary · Zero cloud credentials · Zero image uploads · Reproducible JSON recipes · Alpha-preserving transforms.

![PixelPatch local web studio screenshot](docs/studio-screenshot.png)

---

## Why PixelPatch?

Heavy AI photo suites (including large Photoshop-style AI editors like PhotoCraft) are great when you want full-canvas generative synthesis, layers, or multi-gigabyte diffusion models. Most day-to-day image work, however, is much simpler—and far more sensitive to speed, reproducibility, and privacy:

- Cleaning up underexposed product photos for docs or listings
- Cropping and resizing 1:1 social avatars or 1600px web assets
- Stripping EXIF / GPS / camera metadata before publishing
- Running the exact same tonal repair across a folder of screenshots or photos

**PixelPatch** is inspired by the recent wave of AI-assisted editors such as PhotoCraft, but deliberately takes the opposite architectural stance:

| Dimension | Generative / Photoshop-like AI Suites | PixelPatch |
| --- | --- | --- |
| **Pixel execution** | Probabilistic diffusion / cloud inference | 100% deterministic Rust pixel math |
| **Privacy** | Often uploads images or needs API keys | Localhost only; zero pixel uploads |
| **Reproducibility** | Hard to replay identical pixel output | Versioned, diffable JSON recipes (`bit-identical` runs) |
| **Footprint** | Multi-GB models + heavy desktop runtimes | Single ~5.2 MB native binary with embedded web UI |
| **Role of AI** | Rewrites pixels directly | **Suggests** a reviewable recipe (offline by default) |

---

## Features

- **Deterministic Rust Engine (`pixelpatch` library + CLI)**:
  - Exposure (linear-light EV stops), brightness, contrast, saturation, color temperature, unsharp-mask sharpen, Rec. 709 grayscale, percentile auto-level normalization, exact crop, aspect center-crop (`1:1`, `16:9`, `4:5`, `4:3`), and Lanczos3/CatmullRom resize (`contain`, `cover`, `exact`).
  - **Alpha preservation**: RGBA alpha is preserved across all pixel transforms and PNG/WebP exports (JPEG composites cleanly onto white `#FFFFFF` and reports `alpha_preserved: false`).
  - **Metadata stripping**: Enabled by default; re-encoding strips EXIF, GPS, IPTC, XMP, and text chunks.
  - **Perceptual & size reporting**: Every run reports before/after dimensions, encoded byte delta, luminance/contrast/saturation stats, PSNR, windowed SSIM-like perceptual similarity, and per-step timing in milliseconds.
- **Honest Offline Intent-to-Recipe Assistant**:
  - Parses natural-language intents locally without network calls (e.g., *"clean product photo, warm tone, resize 1200x800"*, *"social avatar"*, *"brighten slightly and sharpen"*, *"black and white high contrast"*).
  - Suggestions are explicitly labeled `SUGGESTED · UNAPPLIED` until you review and apply them.
  - Optional OpenAI-compatible text endpoint (`PIXELPATCH_AI_URL` / UI drawer) for users who want LLM recipe drafting (Ollama, vLLM, OpenAI, etc.)—**sends only your text prompt and optional pixel dimensions, never image bytes**, and falls back deterministically to offline rules if unreachable.
- **Local Web Studio (`pixelpatch serve`)**:
  - Embedded directly into the Rust binary (zero external frontend runtime).
  - Drag-and-drop or file picker, one-click deterministic sample generator, split-screen before/after comparison slider, curated presets, live parameter sliders, inspectable/editable JSON recipe rail, and direct PNG/JPEG/WebP export.
- **Batch Folder CLI (`pixelpatch batch`)**:
  - Applies one deterministic recipe across a directory (optional `--recursive`), with safe overwrite guards so input folders are never silently clobbered.

---

## Quick Start

### Install from source

Requires Rust `1.85+` (Edition 2024).

```bash
git clone https://github.com/wnzai/pixelpatch.git
cd pixelpatch
cargo build --release
# Optional: install into ~/.cargo/bin
cargo install --path .
```

### Launch the Local Web Studio

```bash
pixelpatch serve --host 127.0.0.1 --port 7860
```

Open `http://127.0.0.1:7860` in your browser. Click **Load Studio Sample** or drag any PNG, JPEG, WebP, BMP, or GIF onto the stage. Press `⌘K` (or `Ctrl+K`) to jump straight to the natural-language intent bar.

---

## CLI Usage

### 1. Generate a deterministic local sample (no remote fixtures)

```bash
pixelpatch sample --output sample.png --width 760 --height 500
pixelpatch inspect --input sample.png
```

### 2. Apply a preset, JSON recipe, or composable flags

```bash
# List built-in presets
pixelpatch presets

# Apply a curated preset
pixelpatch apply --input sample.png --output clean.png --preset clean-product

# Apply an explicit JSON recipe (see examples/clean-product.json)
pixelpatch apply --input sample.png --output clean.png --recipe examples/clean-product.json --json

# Compose flags directly and save the resulting recipe for reuse
pixelpatch apply \
  --input sample.png \
  --output avatar.webp \
  --center-crop 1:1 \
  --resize 512x512 --fit cover \
  --auto-level 1.0 \
  --contrast 0.10 \
  --sharpen 0.35 \
  --save-recipe avatar-recipe.json
```

### 3. Suggest a recipe offline from natural language

```bash
pixelpatch suggest --prompt "clean product photo, warm tone, resize 1200x800" --output suggested.json
```

The command clearly prints `Status: suggested_not_applied (not applied to any pixels)` along with the source (`OfflineRules` or `OpenAiCompatible`), confidence, rationale, and validated JSON recipe. Review `suggested.json`, then apply it deterministically:

```bash
pixelpatch apply --input sample.png --output repaired.png --recipe suggested.json
```

### 4. Batch-process a folder

```bash
pixelpatch batch \
  --input-dir ./raw-photos \
  --output-dir ./web-ready \
  --preset web-optimize \
  --format webp \
  --recursive
```

In-place writes to the same directory are blocked by default unless you explicitly pass `--overwrite`.

### Example Recipe JSON

```json
{
  "version": 1,
  "name": "Clean Product Photo",
  "strip_metadata": true,
  "operations": [
    { "op": "auto_level", "clip_percent": 1.0 },
    { "op": "exposure", "stops": 0.16 },
    { "op": "contrast", "amount": 0.10 },
    { "op": "saturation", "amount": 0.05 },
    { "op": "sharpen", "amount": 0.45, "radius": 1.1 }
  ]
}
```

---

## Privacy & Trust Model

- **Zero pixel uploads**: Both CLI and `pixelpatch serve` decode, transform, measure, and re-encode pixels exclusively in local Rust memory. The web server binds to `127.0.0.1` by default.
- **Metadata stripped by default**: Re-encoded outputs drop EXIF, GPS coordinates, camera serials, IPTC, and PNG `tEXt` chunks unless `--keep-metadata` is specified on unchanged pass-through files.
- **Transparent optional AI endpoint**: If you explicitly configure `PIXELPATCH_AI_URL` (or fill the optional **AI Settings** drawer in the UI), PixelPatch sends only your text prompt and optional `width x height` string to `{base_url}/chat/completions`. No image bytes are ever attached, and any invalid response or network failure cleanly falls back to the offline deterministic parser.

---

## Architecture

```text
pixelpatch/
├── src/
│   ├── lib.rs         # Public Rust library exports
│   ├── main.rs        # clap CLI (apply, batch, suggest, presets, inspect, sample, serve)
│   ├── recipe.rs      # Versioned JSON Recipe schema, validation, and 8 built-in presets
│   ├── ops.rs         # Deterministic alpha-safe RGBA transforms + PNG/JPEG/WebP encoders
│   ├── metrics.rs     # Luminance/contrast/saturation stats, MAE/RMSE/PSNR, windowed SSIM
│   ├── intent.rs      # Offline rule-based intent parser + optional text-only OpenAI adapter
│   ├── batch.rs       # Safe recursive batch-folder runner
│   ├── fixture.rs     # Deterministic local studio sample & alpha test generators
│   └── server.rs      # Axum HTTP server + embedded static web studio
├── web/               # Dependency-free HTML/CSS/JS studio embedded via include_str!
├── examples/          # Ready-to-run JSON recipe examples
├── tests/             # Core transforms, alpha, metadata strip, CLI smoke, and Axum API tests
└── .github/workflows/ # CI for rustfmt, clippy (-D warnings), tests, and release build
```

---

## Measured Local Performance

Measured using `./target/release/pixelpatch` (stripped release binary, `5.2 MB`) on Apple Silicon (`aarch64-apple-darwin`) against deterministic sample PNGs generated by `pixelpatch sample`. Timings include full decode, pixel pipeline, before/after SSIM+PSNR metrics, and output encode:

| Workload | Input → Output | Pipeline Steps | Size Change | Total Wall Time |
| --- | --- | --- | --- | --- |
| `clean-product` | `760×500` PNG → `760×500` PNG | 5 ops (auto-level, EV, contrast, sat, sharpen) | `131 KB → 148 KB` (`+12.76%`) | **28.85 ms** |
| `clean-product` | `1920×1080` PNG → `1920×1080` PNG | 5 ops (full 1080p pass) | `411 KB → 443 KB` (`+7.69%`) | **114.59 ms** |
| `social-avatar` | `1920×1080` PNG → `512×512` PNG | 5 ops (1:1 crop, Lanczos3 resize, tone, sharpen) | `411 KB → 109 KB` (`-73.45%`) | **29.53 ms** |
| `editorial-mono` | `1920×1080` PNG → `1920×1080` JPEG | 4 ops (auto-level, Rec. 709 mono, contrast, sharpen) | `411 KB → 119 KB` (`-71.00%`) | **85.47 ms** |
| `web-optimize` | `1920×1080` PNG → `1600×900` WebP | 2 ops (contain resize, light sharpen) | `411 KB → 246 KB` (`-40.29%`) | **65.71 ms** |

Reproduce locally:

```bash
cargo build --release
./target/release/pixelpatch sample --output /tmp/sample-1920.png --width 1920 --height 1080
./target/release/pixelpatch apply --input /tmp/sample-1920.png --output /tmp/out.png --preset clean-product --overwrite
```

---

## Development & Contributing

Contributions are welcome—especially new deterministic operations (e.g., curves, vignette, border/padding, rotate/flip), richer offline intent phrases, and tighter codec controls.

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

See [RELEASING.md](RELEASING.md) for release build and packaging steps.

### Suggested GitHub Topics

`rust`, `image-processing`, `cli`, `local-first`, `privacy`, `photo-editing`, `axum`, `deterministic`, `offline-first`, `batch-processing`

---

## License

Dual-licensed under either of:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
