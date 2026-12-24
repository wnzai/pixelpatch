<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/logo-light.svg" />
    <img alt="PixelPatch" src="docs/logo-light.svg" width="208" height="40" />
  </picture>
</p>

**AI suggests. Rust applies.**
A local-first, deterministic Rust image repair CLI and zero-upload browser studio—with non-destructive recipe history, marketplace/document presets, multi-size export packs, deterministic delivery quality audit gates, and pure-Rust visual contact sheets.

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#supported-platforms--known-limitations)
[![Zero Upload](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#privacy--security-boundary)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[Releases & Checksums](https://github.com/wnzai/pixelpatch/releases)** · **[Quick Try](#quick-try)** · **[中文说明](#中文说明)** · **[Measured Benchmarks](#measured-performance)**

![PixelPatch v0.3.0 local web studio workbench showing before/after split comparison, Chinese offline suggestion review, non-destructive recipe history, and JSON pipeline](docs/studio-screenshot.png)

*Real localhost capture of `pixelpatch serve` (`127.0.0.1:7860`): interactive split comparison, explicit `SUGGESTED · UNAPPLIED` offline EN/中文 recipe review, non-destructive Undo/Redo history timeline, applied pipeline, and live versioned JSON.*

> Single ~5.6 MB native binary · Zero cloud credentials · Zero image uploads · Bit-identical JSON recipes · Undo/Redo history · Multi-size export packs, quality audit gates & contact sheets · EXIF/GPS stripped by default.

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
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.3.0
```

Or download archives and `.sha256` / `checksums.txt` directly from [GitHub Releases](https://github.com/wnzai/pixelpatch/releases).

> **Note on binaries:** Prebuilt GitHub Release binaries are currently **unsigned** community builds verified via SHA-256 checksums (`checksums.txt`). You can also build locally from source with `cargo install`.

---

## Quick Try

Try the full deterministic workflow locally in under a minute (no sample downloads or accounts required):

```sh
# 1. Verify binary & self-test the Rust pixel engine
pixelpatch doctor
pixelpatch version --json

# 2. Generate a deterministic local studio sample PNG
pixelpatch sample --output product.png --width 1200 --height 800

# 3. Draft an offline recipe from natural language (never mutates pixels until applied)
pixelpatch suggest --prompt "clean product photo, brighten slightly, resize 1080px" --output recipe.json

# 4. Apply a built-in preset or generate an audited 3-size e-commerce export pack + contact sheet
pixelpatch apply --input product.png --output mkt.png --preset marketplace-square --json
pixelpatch export-pack --input product.png --output-dir ./pack --template ecommerce-pack --preset clean-product --audit-profile ecommerce --audit-report ./pack/audit.json --contact-sheet ./pack/sheet.png

# 5. Audit any existing folder of images for EXIF leaks, byte budgets, or dimension gates
pixelpatch audit --input ./pack --profile ecommerce --fail-on fail --json

# 6. Launch the embedded zero-upload browser studio on localhost
pixelpatch serve --port 7860
```

---

## Capability Matrix (v0.3.0)

| Workflow | CLI | Local Web Studio (`pixelpatch serve`) | Determinism & Privacy |
| --- | --- | --- | --- |
| **Non-destructive recipes** | `--recipe` / `--save-recipe` | Recipe History **Undo/Redo** (`⌘Z`/`⌘⇧Z`), timeline jump, Save/Load `.json` | Versioned JSON schema (`version: 1`), validated by Rust |
| **Core product presets** | `--preset clean-product \| social-avatar \| marketplace-square \| document-scan` (+6 more) | Presets tab with instant preview & history recording | Bit-identical RGBA output; alpha preserved on PNG/WebP |
| **Multi-size export packs** | `pixelpatch export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | **Export Pack & Audit** view with one-click variant downloads | Applies base recipe once, derives every size deterministically |
| **Delivery quality audit gates** | `pixelpatch audit` & inline `--audit-profile`, `--max-kb`, `--audit-report`, `--fail-on warn\|fail` | Live `PASS`/`WARN`/`FAIL` review cards, attention filter, standalone file audit, downloadable Audit JSON | Pure-Rust upscale, byte budget, min-dim, alpha, clipping & EXIF/XMP/PNG chunk checks |
| **Visual contact sheets** | `pixelpatch contact-sheet` and `--contact-sheet` on `batch` & `export-pack` | Rendered live & downloadable as PNG in Export Pack and Batch views | Pure Rust grid layout, zero external fonts or uploads |
| **Batch processing** | `pixelpatch batch --input-dir ... --output-dir ... [--recursive]` | Multi-file local batch (up to 24 files/run) with inline audit & byte-delta summary | Safe overwrite guard on CLI; stateless in-memory on Web |
| **Offline intent suggestions** | `pixelpatch suggest --prompt "..."` (EN + 中文) | Top `⌘K` intent bar with explicit `SUGGESTED · UNAPPLIED` review banner | 100% offline rules by default; optional text-only AI endpoint |

![PixelPatch v0.3.0 multi-size export pack, delivery quality audit review cards, and deterministic contact sheet preview](docs/studio-batch-screenshot.png)

*Real localhost capture of **Export Pack & Audit**: `ecommerce-pack` renders 3 deliverables + a pure-Rust contact sheet and flags real delivery risks (`upscale_risk` when scaling a 760×500 source to 1600px) with `PASS`/`WARN` badges, filter pills, and downloadable Audit JSON.*

---

## Why PixelPatch? (Honest Positioning)

Broad creative suites and node-based generative pipelines excel at interactive layers, matting, or diffusion synthesis. PixelPatch draws inspiration from their workflow ergonomics—non-destructive history, marketplace square framing, inspectable pipelines, and contact sheets—**without claiming parity with generative AI or full layer editors**:

| Dimension | Broad Creative / Generative Suites | PixelPatch (`v0.3.0`) |
| --- | --- | --- |
| **Pixel execution** | Interactive layers / generative diffusion | Deterministic Rust RGBA math (`bit-identical` runs) |
| **Local zero-upload guarantee** | Often cloud-backed or account-gated | 100% localhost; zero pixel uploads |
| **Model downloads** | Multi-GB weights / GPU VRAM | None (single ~5.6 MB native binary) |
| **Batch & multi-size repeatability** | Manual exports or heavy graph setup | Diffable JSON recipes + `export-pack` + `batch` + `audit` CI gates |
| **Role of AI** | Directly synthesizes/rewrites pixels | **Suggests** a reviewable recipe (`suggested_not_applied`) |
| **Diffusion / matting / layers / PSD** | Full creative suite | Intentionally out of scope in default binary (see [Roadmap](#roadmap)) |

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

### 3. Multi-size export packs, batch folders, quality audit gates & contact sheets

```sh
# List built-in multi-size export templates
pixelpatch templates

# Export 3 e-commerce variants + contact sheet + quality audit gate (writes audit.json, fails CI on violations)
pixelpatch export-pack \
  --input product.png \
  --output-dir ./dist-pack \
  --template ecommerce-pack \
  --preset clean-product \
  --audit-profile ecommerce \
  --audit-report ./dist-pack/audit.json \
  --contact-sheet ./dist-pack/contact-sheet.png \
  --fail-on fail \
  --json

# Batch-process a folder + inline delivery audit + contact sheet
pixelpatch batch \
  --input-dir ./raw \
  --output-dir ./web-ready \
  --preset clean-product \
  --format webp \
  --audit-profile web-delivery \
  --max-kb 250 \
  --audit-report ./web-ready/batch-audit.json \
  --contact-sheet ./web-ready/sheet.png \
  --recursive

# Standalone read-only audit of any image file or folder (checks EXIF/XMP/PNG text chunks, byte budget, dims, clipping)
pixelpatch audit --input ./web-ready --profile web-delivery --fail-on warn --json

# Build a standalone contact sheet from any image folder
pixelpatch contact-sheet --input-dir ./web-ready --output ./review-sheet.png --columns 4 --tile-size 260
```

Built-in quality audit profiles (`balanced`, `ecommerce`, `web-delivery`, `strict`) share the exact same Rust policy engine across CLI (`audit`, `export-pack`, `batch`) and Web Studio (`/api/audit`, `/api/export-pack`, `/api/batch`).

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

Supported `op` types (12 deterministic operations): `exposure` (`stops` -4..4), `brightness` (`delta` -1..1), `contrast` (`amount` -1..1), `saturation` (`amount` -1..2), `temperature` (`shift` -1..1), `sharpen` (`amount` 0..3, `radius` 0.5..5), `grayscale`, `auto_level` (`clip_percent` 0..10), `resize` (`width?`, `height?`, `fit`: `contain|cover|exact`), `crop` (`x`, `y`, `width`, `height`), `center_crop` (`aspect_w`, `aspect_h`), `pad_square` (`size` 32..16384, `padding_percent` 0..35, `background` RGBA).

---

## 中文说明

**PixelPatch v0.3.0** 是一个轻量、本地、确定性的纯 Rust 修图与交付质检工具（CLI + 内嵌零上传 Web 工作台）：**AI 只负责建议配方（Recipe），确定性 Rust 代码执行像素计算与交付审计，图片永不上传外网。**

### 核心能力
- **交付质量审计门禁（v0.3.0 新增）**：内置 `balanced`、`ecommerce`、`web-delivery`、`strict` 四个纯 Rust 审计档位，支持 `pixelpatch audit` 独立只读扫描，也内嵌在 `export-pack` 与 `batch`（CLI 及 Web Studio 同源）。自动检测**过度放大风险（upscale）**、**体积预算超标（`--max-kb`）**、**最小尺寸不足**、**透明通道被拍平**、**低对比度/暗部或高光裁切**以及 **EXIF/XMP/PNG 文本元数据残留**，可导出机器可读 `Audit JSON` 并在 CI 中通过 `--fail-on warn|fail` 自动拦截。
- **非破坏配方历史（Undo/Redo）**：Web 工作台记录每一步修图操作，支持 `⌘Z` / `⌘⇧Z` 撤销重做、点击历史时间轴回退、以及配方 `.json` 文件的本地保存与导入校验。
- **10 个内置确定性预设**：含 `clean-product`（清洁产品图）、`social-avatar`（1:1 512px 头像）、`marketplace-square`（1080×1080 白底留白电商方图，不裁切商品边缘）、`document-scan`（高对比黑白文档扫描清理），外加 6 个色调与隐私预设。
- **多尺寸导出模板 + 联系表（Contact Sheet）**：一条命令或一次点击，从单图确定性导出多规格产物（`ecommerce-pack`、`social-pack`、`web-responsive`、`document-pack`）并生成纯 Rust 网格联系表 PNG；批处理模式也支持同步生成联系表。
- **中英文离线意图解析**：支持 `清理产品图，提亮，稍微锐化，导出 1200px`、`电商白底方图`、`文档扫描件`、`黑白高对比，去元数据` 等常见中文表达，明确标注 `SUGGESTED · UNAPPLIED`，需用户确认后才应用。

### 快速体验

```sh
# 1. 安装并运行内置自检
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
pixelpatch doctor

# 2. 启动本地 Web 工作台（默认仅监听 127.0.0.1，支持桌面 1440px 与移动 390px）
pixelpatch serve --port 7860

# 3. 命令行一键生成电商多尺寸包 + 联系表 + 质量审计报告
pixelpatch sample --output product.png --width 1920 --height 1080
pixelpatch export-pack --input product.png --output-dir ./out --template ecommerce-pack --preset clean-product --audit-profile ecommerce --audit-report ./out/audit.json --contact-sheet ./out/sheet.png

# 4. 独立审计已有输出目录（支持 --fail-on fail 接入 CI）
pixelpatch audit --input ./out --profile ecommerce --fail-on fail --json
```

---

## Measured Performance

Measured using `./target/release/pixelpatch` v0.3.0 (stripped ~5.6 MB release binary on Apple Silicon `aarch64-apple-darwin`) against deterministic PNGs from `pixelpatch sample`. Timings include decode, pixel pipeline, SSIM+PSNR metrics, audit checks, and encode:

| Workload | Input → Output | Pipeline | Size Change | Wall Time |
| --- | --- | --- | --- | --- |
| `clean-product` | `760×500` PNG → `760×500` PNG | 5 ops | `128 KB → 145 KB` (`+12.98%`) | **28.48 ms** |
| `clean-product` | `1920×1080` PNG → `1920×1080` PNG | 5 ops | `401 KB → 433 KB` (`+7.95%`) | **115.62 ms** |
| `marketplace-square` | `1920×1080` PNG → `1080×1080` white padded PNG | 5 ops (`pad_square`) | `401 KB → 202 KB` (`-49.63%`) | **116.44 ms** |
| `document-scan` | `1920×1080` PNG → `1920×1080` monochrome PNG | 5 ops | `401 KB → 414 KB` (`+3.26%`) | **119.47 ms** |
| `social-avatar` | `1920×1080` PNG → `512×512` PNG | 5 ops (1:1 cover) | `401 KB → 107 KB` (`-73.36%`) | **29.80 ms** |
| `export-pack` + `audit` | `1920×1080` PNG → 3 variants + sheet + audit | `ecommerce-pack` + `ecommerce` gate | `104 KB + 205 KB + 47 KB` | **397.78 ms** |
| `audit` (standalone) | 3-file folder → JSON quality report | EXIF scan + tone + budget gate | Read-only (no re-encode) | **16.13 ms** |

---

## Privacy & Security Boundary

- **Zero pixel uploads**: CLI and `pixelpatch serve` process every byte locally in Rust memory. The web server binds to `127.0.0.1` by default and stays stateless (history and recipes live in your browser session).
- **Metadata stripped by default**: Re-encoded outputs remove EXIF, GPS, camera serials, IPTC, and PNG `tEXt` chunks unless `--keep-metadata` is set on unchanged pass-through files.
- **Optional text-only AI endpoint**: Configuring `PIXELPATCH_AI_URL` (or the UI **AI** popover) sends only your text prompt and optional `width x height` string to `{base_url}/chat/completions`—never image pixels—with automatic fallback to offline rules on error.

## Supported Platforms & Known Limitations

- **Prebuilt GitHub Release targets**: `aarch64-apple-darwin` (`macos-15`), `x86_64-apple-darwin` (`macos-15-intel`), `x86_64-unknown-linux-gnu` (`ubuntu-latest`), `x86_64-pc-windows-msvc` (`windows-latest`), each with `.sha256` and combined `checksums.txt`.
- **Unsigned community binaries**: Release artifacts are unsigned and verified via SHA-256.
- **Lossless WebP only**: WebP encoding currently uses pure-Rust `image-webp` lossless mode to stay C-toolchain-free.
- **Web batch & audit limit**: Browser `/api/batch` and `/api/audit` cap each request at 24 files; use `pixelpatch batch` or `pixelpatch audit` CLI for large folders.
- **Not a generative/layer suite**: No AI background removal, diffusion synthesis, layer stacks, or PSD editing.

## Architecture

```text
pixelpatch/
├── src/
│   ├── lib.rs           # Public Rust library exports
│   ├── main.rs          # clap CLI (apply, batch, export-pack, audit, contact-sheet, templates, suggest, presets, inspect, sample, serve, doctor, version)
│   ├── recipe.rs        # Versioned JSON Recipe schema, validation, and 10 curated presets
│   ├── ops.rs           # Deterministic alpha-safe RGBA transforms (incl. pad_square) + PNG/JPEG/WebP encoders
│   ├── audit.rs         # Pure-Rust quality audit gates (upscale, byte budget, dims, clipping, EXIF/XMP/PNG chunk scan)
│   ├── export_pack.rs   # Multi-size export templates + inline audit shared by CLI and Web API
│   ├── contact_sheet.rs # Pure-Rust deterministic studio contact sheet PNG generator
│   ├── metrics.rs       # Tonal stats, MAE/RMSE/PSNR, windowed SSIM perceptual similarity
│   ├── intent.rs        # Offline EN/中文 intent parser + optional text-only OpenAI-compatible adapter
│   ├── batch.rs         # Safe recursive batch-folder runner with optional contact sheet & quality audit
│   ├── fixture.rs       # Exact-dimension deterministic sample & alpha test generators
│   └── server.rs        # Stateless Axum HTTP server + embedded 2-zone web studio & icons
├── web/                 # Dependency-free HTML/CSS/JS studio embedded via include_str!
├── site/                # Standalone static product site & icons deployed to GitHub Pages
├── docs/                # Light/dark brand SVG lockups and real localhost studio screenshots
├── examples/            # 4 ready-to-run JSON recipe examples
├── scripts/             # Zero-dependency asset, link, and version consistency checker
├── tests/               # Unit, CLI smoke, and Axum API integration tests
└── .github/workflows/   # CI, 4-target Release, and GitHub Pages workflows
```

## Related Projects & Inspirations

PixelPatch stands on the shoulders of mature open-source imaging ecosystems while staying intentionally small and focused:

- [**`image-rs`**](https://github.com/image-rs/image) — Pure-Rust image decoding/encoding crate powering PixelPatch's zero-C-toolchain foundation.
- [**ImageMagick**](https://imagemagick.org/) & [**libvips**](https://www.libvips.org/) — Industry standards for scripted batch image manipulation; PixelPatch narrows the scope to a single self-contained binary with a versioned JSON recipe schema and embedded browser studio.
- [**darktable**](https://www.darktable.org/) & [**RawTherapee**](https://rawtherapee.com/) — Inspiration for non-destructive edit history and repeatable tonal pipelines.
- [**ComfyUI**](https://github.com/comfyanonymous/ComfyUI) & modern creative suites — Inspiration for inspectable pipelines, marketplace square framing, and visual contact sheets, while PixelPatch remains strictly deterministic, CPU-only, and non-generative.

## Roadmap

- Optional external / ONNX plugin hook (opt-in local CLI/plugin boundary for background removal or upscaling without bundling heavy models into the core binary).
- Additional deterministic ops: rotate/flip, highlight/shadow recovery, and tone curves.
- Optional lossy WebP / AVIF encoding behind Cargo feature flags.
- Signed release artifacts and Homebrew / Scoop manifests.

## Contributing

Contributions, bug reports, and recipe presets are welcome. Please keep the zero-external-build-chain philosophy (no npm bundler or heavy runtime dependencies) and run the full check suite locally before opening a PR:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
python3 scripts/check_assets.py
```

See [RELEASING.md](RELEASING.md) for release packaging and tag instructions.

## License

Dual-licensed under either:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
