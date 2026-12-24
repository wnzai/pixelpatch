# PixelPatch

**AI suggests. Rust applies.**
A local-first, deterministic Rust image repair CLI and zero-upload browser studio—now with non-destructive recipe history, marketplace/document presets, multi-size export packs, and visual contact sheets.

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-0A0A0A.svg)](https://www.rust-lang.org/)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[Releases & Checksums](https://github.com/wnzai/pixelpatch/releases)** · **[中文说明](#中文说明)** · **[Measured Benchmarks](#measured-performance)**

![PixelPatch v0.2.0 local web studio workbench showing before/after split comparison, Chinese offline suggestion review, non-destructive recipe history, and JSON pipeline](docs/studio-screenshot.png)

> Single ~5.4 MB native binary · Zero cloud credentials · Zero image uploads · Bit-identical JSON recipes · Undo/Redo history · Multi-size export packs & contact sheets · EXIF/GPS stripped by default.

---

## Install

### macOS & Linux (prebuilt binary + SHA-256 verification)

```sh
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
```

Detects macOS (`arm64` / `x86_64`) or Linux (`x86_64`), downloads the matching release archive, verifies SHA-256, installs to `~/.local/bin`, and runs `pixelpatch --version`.

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex
```

### Build from source (all Rust targets)

```sh
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.2.0
```

Or download archives and `.sha256` / `checksums.txt` directly from [GitHub Releases](https://github.com/wnzai/pixelpatch/releases).

> **Note on binaries:** Prebuilt GitHub Release binaries are currently **unsigned** community builds verified via SHA-256 checksums (`checksums.txt`). You can also build locally from source with `cargo install`.

Verify your installation anytime:

```sh
pixelpatch doctor
pixelpatch version --json
```

---

## Capability Matrix (v0.2.0)

| Workflow | CLI | Local Web Studio (`pixelpatch serve`) | Determinism & Privacy |
| --- | --- | --- | --- |
| **Non-destructive recipes** | `--recipe` / `--save-recipe` | Recipe History **Undo/Redo** (`⌘Z`/`⌘⇧Z`), timeline jump, Save/Load `.json` | Versioned JSON schema (`version: 1`), validated by Rust |
| **Core product presets** | `--preset clean-product \| social-avatar \| marketplace-square \| document-scan` (+6 more) | Presets tab with instant preview & history recording | Bit-identical RGBA output; alpha preserved on PNG/WebP |
| **Multi-size export packs** | `pixelpatch export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | **Export Pack & Batch** view with one-click variant downloads | Applies base recipe once, derives every size deterministically |
| **Visual contact sheets** | `pixelpatch contact-sheet` and `--contact-sheet` on `batch` & `export-pack` | Rendered live & downloadable as PNG in Export Pack and Batch views | Pure Rust grid layout, zero external fonts or uploads |
| **Batch processing** | `pixelpatch batch --input-dir ... --output-dir ... [--recursive]` | Multi-file local batch (up to 24 files/run) with byte-delta summary | Safe overwrite guard on CLI; stateless in-memory on Web |
| **Offline intent suggestions** | `pixelpatch suggest --prompt "..."` (EN + 中文) | Top `⌘K` intent bar with explicit `SUGGESTED · UNAPPLIED` review banner | 100% offline rules by default; optional text-only AI endpoint |

![PixelPatch v0.2.0 multi-size export pack and deterministic contact sheet preview](docs/studio-batch-screenshot.png)

---

## Why PixelPatch? (Honest Positioning)

Broad creative suites (Photoshop, PhotoRoom) and node-based generative pipelines (ComfyUI) excel at interactive layers, matting, or diffusion synthesis. PixelPatch draws inspiration from their best workflow ergonomics—non-destructive history, marketplace square framing, inspectable pipelines, and contact sheets—**without claiming parity with generative AI or full layer editors**:

| Dimension | Broad Creative / Generative Suites | PixelPatch (`v0.2.0`) |
| --- | --- | --- |
| **Pixel execution** | Interactive layers / generative diffusion | Deterministic Rust RGBA math (`bit-identical` runs) |
| **Local zero-upload guarantee** | Often cloud-backed or account-gated | 100% localhost; zero pixel uploads |
| **Model downloads** | Multi-GB weights / GPU VRAM | None (single ~5.4 MB native binary) |
| **Batch & multi-size repeatability** | Manual exports or heavy graph setup | Diffable JSON recipes + `export-pack` + `batch` |
| **Role of AI** | Directly synthesizes/rewrites pixels | **Suggests** a reviewable recipe (`suggested_not_applied`) |
| **Diffusion / matting / layers** | Full creative suite | Out of scope in default binary (see [Roadmap](#roadmap)) |

---

## CLI & Recipe Reference

CLI and Web Studio share the exact same Rust engine, presets, export templates, and JSON recipe schema.

### 1. Generate an exact-dimension local sample (no remote fixtures)

`pixelpatch sample` honors exact dimensions in `[16, 8192]` and rejects out-of-range sizes instead of silently clamping:

```sh
pixelpatch sample --output sample-64x48.png --width 64 --height 48
pixelpatch inspect --input sample-64x48.png
# Dimensions : 64x48
```

### 2. Built-in presets & offline EN/中文 recipe suggestions

```sh
# List all 10 curated presets (including clean-product, social-avatar, marketplace-square, document-scan)
pixelpatch presets

# Offline Chinese or English suggestion (clearly labeled suggested_not_applied)
pixelpatch suggest --prompt "清理产品图，提亮，稍微锐化，导出 1200px" --output product.json
pixelpatch suggest --prompt "电商白底方图"
pixelpatch suggest --prompt "文档扫描件"

# Apply preset or saved recipe JSON
pixelpatch apply --input sample.png --output mkt.png --preset marketplace-square
pixelpatch apply --input sample.png --output scan.png --recipe examples/document-scan.json --json
```

Ready-to-run JSON recipes live in:
- [`examples/clean-product.json`](examples/clean-product.json)
- [`examples/social-avatar.json`](examples/social-avatar.json)
- [`examples/marketplace-square.json`](examples/marketplace-square.json)
- [`examples/document-scan.json`](examples/document-scan.json)

### 3. Multi-size export packs, batch folders & contact sheets

```sh
# List built-in multi-size export templates
pixelpatch templates

# Export 3 e-commerce variants (1600px hero JPG, 1080x1080 white square PNG, 400px thumb WebP) + contact sheet
pixelpatch export-pack \
  --input product.png \
  --output-dir ./dist-pack \
  --template ecommerce-pack \
  --preset clean-product \
  --contact-sheet ./dist-pack/contact-sheet.png \
  --json

# Batch-process a folder + generate a visual contact sheet of repaired images
pixelpatch batch \
  --input-dir ./raw \
  --output-dir ./web-ready \
  --preset clean-product \
  --format webp \
  --contact-sheet ./web-ready/sheet.png \
  --recursive

# Build a standalone contact sheet from any image folder
pixelpatch contact-sheet --input-dir ./web-ready --output ./review-sheet.png --columns 4 --tile-size 260
```

### 4. Recipe JSON Schema (`version: 1`)

```json
{
  "version": 1,
  "name": "Marketplace Square 1:1",
  "strip_metadata": true,
  "operations": [
    { "op": "auto_level", "clip_percent": 1.0 },
    { "op": "exposure", "stops": 0.14 },
    { "op": "contrast", "amount": 0.10 },
    { "op": "sharpen", "amount": 0.45, "radius": 1.0 },
    { "op": "pad_square", "size": 1080, "padding_percent": 8.0, "background": [255, 255, 255, 255] }
  ]
}
```

Supported `op` types: `exposure` (`stops` -4..4), `brightness` (`delta` -1..1), `contrast` (`amount` -1..1), `saturation` (`amount` -1..2), `temperature` (`shift` -1..1), `sharpen` (`amount` 0..3, `radius` 0.5..5), `grayscale`, `auto_level` (`clip_percent` 0..10), `resize` (`width?`, `height?`, `fit`: `contain|cover|exact`), `crop` (`x`, `y`, `width`, `height`), `center_crop` (`aspect_w`, `aspect_h`), `pad_square` (`size` 32..16384, `padding_percent` 0..35, `background` RGBA).

---

## 中文说明

**PixelPatch v0.2.0** 是一个轻量、本地、确定性的纯 Rust 修图工具（CLI + 内嵌零上传 Web 工作台）：**AI 只负责建议配方（Recipe），确定性 Rust 代码执行像素计算，图片永不上传外网。**

### v0.2.0 新增实用能力
- **非破坏配方历史（Undo/Redo）**：Web 工作台记录每一步修图操作，支持 `⌘Z` / `⌘⇧Z` 撤销重做、点击历史时间轴回退、以及配方 `.json` 文件的本地保存与导入校验。
- **4 个核心产品/办公预设**：`clean-product`（清洁产品图）、`social-avatar`（1:1 512px 头像）、`marketplace-square`（1080×1080 白底留白电商方图，不裁切商品边缘）、`document-scan`（高对比黑白文档扫描清理），外加 6 个色调与隐私预设。
- **多尺寸导出模板 + 联系表（Contact Sheet）**：一条命令或一次点击，从单图确定性导出多规格产物（`ecommerce-pack`、`social-pack`、`web-responsive`、`document-pack`）并生成网格联系表 PNG；批处理模式也支持同步生成联系表。
- **中英文离线意图解析**：支持 `清理产品图，提亮，稍微锐化，导出 1200px`、`电商白底方图`、`文档扫描件`、`黑白高对比，去元数据` 等常见中文表达，明确标注 `SUGGESTED · UNAPPLIED`，需用户确认后才应用。

### 快速体验

```sh
# 1. 安装并运行内置自检
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
pixelpatch doctor

# 2. 启动本地 Web 工作台（默认仅监听 127.0.0.1，支持桌面 1440px 与移动 390px）
pixelpatch serve --port 7860

# 3. 命令行一键生成电商多尺寸包 + 联系表
pixelpatch sample --output product.png --width 1920 --height 1080
pixelpatch export-pack --input product.png --output-dir ./out --template ecommerce-pack --preset clean-product --contact-sheet ./out/sheet.png
```

---

## Measured Performance

Measured using `./target/release/pixelpatch` (`v0.2.0`, stripped release binary on Apple Silicon `aarch64-apple-darwin`) against deterministic PNGs from `pixelpatch sample`. Timings include decode, pixel pipeline, SSIM+PSNR metrics, and encode:

| Workload | Input → Output | Pipeline | Size Change | Wall Time |
| --- | --- | --- | --- | --- |
| `clean-product` | `760×500` PNG → `760×500` PNG | 5 ops | `131 KB → 148 KB` (`+12.76%`) | **28.85 ms** |
| `clean-product` | `1920×1080` PNG → `1920×1080` PNG | 5 ops | `411 KB → 443 KB` (`+7.69%`) | **114.59 ms** |
| `marketplace-square` | `1920×1080` PNG → `1080×1080` white padded PNG | 5 ops (`pad_square`) | `411 KB → 207 KB` (`-49.63%`) | **123.67 ms** |
| `document-scan` | `1920×1080` PNG → `1920×1080` monochrome PNG | 5 ops | `411 KB → 424 KB` (`+3.26%`) | **112.75 ms** |
| `social-avatar` | `1920×1080` PNG → `512×512` PNG | 5 ops (1:1 cover) | `411 KB → 109 KB` (`-73.45%`) | **29.53 ms** |
| `export-pack` (`ecommerce-pack`) | `1920×1080` PNG → 3 variants + contact sheet PNG | `clean-product` + 3 sizes + sheet | `106 KB + 210 KB + 48 KB` | **378.95 ms** |

---

## Privacy & Security Boundary

- **Zero pixel uploads**: CLI and `pixelpatch serve` process every byte locally in Rust memory. The web server binds to `127.0.0.1` by default and stays stateless (history and recipes live in your browser session).
- **Metadata stripped by default**: Re-encoded outputs remove EXIF, GPS, camera serials, IPTC, and PNG `tEXt` chunks unless `--keep-metadata` is set on unchanged pass-through files.
- **Optional text-only AI endpoint**: Configuring `PIXELPATCH_AI_URL` (or the UI **AI** popover) sends only your text prompt and optional `width x height` string to `{base_url}/chat/completions`—never image pixels—with automatic fallback to offline rules on error.

## Supported Platforms & Known Limitations

- **Prebuilt GitHub Release targets**: `aarch64-apple-darwin` (`macos-15`), `x86_64-apple-darwin` (`macos-15-intel`), `x86_64-unknown-linux-gnu` (`ubuntu-latest`), `x86_64-pc-windows-msvc` (`windows-latest`), each with `.sha256` and combined `checksums.txt`.
- **Unsigned community binaries**: Release artifacts are unsigned and verified via SHA-256.
- **Lossless WebP only**: WebP encoding currently uses pure-Rust `image-webp` lossless mode to stay C-toolchain-free.
- **Web batch limit**: Browser `/api/batch` caps each request at 24 files; use `pixelpatch batch` CLI for large folders.

## Architecture

```text
pixelpatch/
├── src/
│   ├── lib.rs           # Public Rust library exports
│   ├── main.rs          # clap CLI (apply, batch, export-pack, contact-sheet, templates, suggest, presets, inspect, sample, serve, doctor, version)
│   ├── recipe.rs        # Versioned JSON Recipe schema, validation, and 10 curated presets
│   ├── ops.rs           # Deterministic alpha-safe RGBA transforms (incl. pad_square) + PNG/JPEG/WebP encoders
│   ├── export_pack.rs   # Multi-size export templates shared by CLI and Web API
│   ├── contact_sheet.rs # Pure-Rust deterministic studio contact sheet PNG generator
│   ├── metrics.rs       # Tonal stats, MAE/RMSE/PSNR, windowed SSIM perceptual similarity
│   ├── intent.rs        # Offline EN/中文 intent parser + optional text-only OpenAI-compatible adapter
│   ├── batch.rs         # Safe recursive batch-folder runner with optional contact sheet
│   ├── fixture.rs       # Exact-dimension deterministic sample & alpha test generators
│   └── server.rs        # Stateless Axum HTTP server + embedded 2-zone web studio
├── web/                 # Dependency-free HTML/CSS/JS studio embedded via include_str!
├── site/                # Standalone static product site deployed to GitHub Pages
├── examples/            # 4 ready-to-run JSON recipe examples
├── tests/               # 13 unit, CLI smoke, and Axum API integration tests
└── .github/workflows/   # CI, 4-target Release, and GitHub Pages workflows
```

## Roadmap

- Optional external / ONNX plugin hook (opt-in local CLI/plugin boundary for background removal or upscaling without bundling heavy models into the core binary).
- Additional deterministic ops: rotate/flip, highlight/shadow recovery, and tone curves.
- Optional lossy WebP / AVIF encoding behind Cargo feature flags.
- Signed release artifacts and Homebrew / Scoop manifests.

## Contributing & License

Run the full check suite locally before opening a PR:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

Dual-licensed under **MIT** ([LICENSE-MIT](LICENSE-MIT)) OR **Apache-2.0** ([LICENSE-APACHE](LICENSE-APACHE)). See [RELEASING.md](RELEASING.md) for release instructions.
