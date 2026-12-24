# PixelPatch

**AI suggests. Rust applies.**
A local-first, deterministic Rust image repair CLI and zero-upload browser studio—with offline English & Chinese recipe suggestions.

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-0A0A0A.svg)](https://www.rust-lang.org/)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[Releases & Checksums](https://github.com/wnzai/pixelpatch/releases)** · **[中文说明](#中文说明)** · **[Measured Benchmarks](#measured-performance)**

![PixelPatch local web studio screenshot](docs/studio-screenshot.png)

> Single ~5.2 MB native binary · Zero cloud credentials · Zero image uploads · Bit-identical JSON recipes · Alpha-preserving RGBA transforms · EXIF/GPS stripped by default.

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
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.1.1
```

Or download archives and `.sha256` checksums directly from [GitHub Releases](https://github.com/wnzai/pixelpatch/releases).

> **Note on binaries:** Prebuilt GitHub Release binaries are currently **unsigned** community builds verified via SHA-256 checksums (`checksums.txt`). On macOS/Windows you may see standard unsigned-binary prompts, or you can compile locally with `cargo install`.

Verify your installation anytime:

```sh
pixelpatch doctor
pixelpatch version --json
```

---

## Who It Is For

- **Developers & technical writers** cleaning up screenshots, product shots, or avatars before committing docs—without uploading internal assets to a cloud service.
- **E-commerce & studio workflows** needing reproducible, batch-friendly tonal cleanup (`auto-level`, EV exposure, contrast, unsharp-mask sharpen, resize) driven by diffable JSON recipes.
- **Privacy-conscious users** who want EXIF, GPS, and camera metadata stripped deterministically on localhost.

---

## Why PixelPatch? (Honest Comparison)

Broad Photoshop-style editors and AI image suites (such as PhotoCraft in the recent wave of AI editors) aim for full creative compositing, layers, or generative pixel synthesis. PixelPatch takes inspiration from the natural-language UX of AI editors as context, **without attempting feature parity**—it is intentionally scoped to fast, local, reproducible pixel repair:

| Capability | Photoshop-style / Generative AI Tools | PixelPatch (`v0.1.1`) |
| --- | --- | --- |
| **Pixel execution** | Interactive layers / generative diffusion | Deterministic Rust RGBA math (`bit-identical` runs) |
| **Local zero-upload guarantee** | Often cloud-backed or account-gated | 100% localhost; zero pixel uploads |
| **Model downloads** | Multi-GB weights / GPU VRAM | None (single ~5.2 MB binary) |
| **Batch reproducibility** | Hard to diff or replay identically | Versioned JSON recipes + `pixelpatch batch` |
| **Role of AI** | Directly synthesizes/rewrites pixels | **Suggests** a reviewable recipe (`suggested_not_applied`) |
| **Inpainting / layers / masking** | Full creative suite | Out of scope by design |

---

## Quick Usage (CLI & Web Studio)

### Launch the Embedded Local Web Studio

```sh
pixelpatch serve --host 127.0.0.1 --port 7860
```

Open `http://127.0.0.1:7860`. Drag any PNG, JPEG, WebP, BMP, or GIF onto the canvas (or click **Load Studio Sample**), press `⌘K` / `Ctrl+K` to suggest a recipe in English or Chinese, inspect the `SUGGESTED · UNAPPLIED` banner before applying, compare split before/after, and export.

### CLI Examples

```sh
# 1. Generate a deterministic local sample (no remote download)
pixelpatch sample --output sample.png --width 760 --height 500
pixelpatch inspect --input sample.png

# 2. Suggest a recipe offline (English or Chinese) — does NOT modify pixels yet
pixelpatch suggest --prompt "清理产品图，提亮，稍微锐化，导出 1200px" --output recipe.json
pixelpatch suggest --prompt "clean product photo, warm tone, resize 1200x800"

# 3. Apply a saved JSON recipe, built-in preset, or composable flags
pixelpatch apply --input sample.png --output clean.png --recipe recipe.json --json
pixelpatch apply --input sample.png --output avatar.png --recipe examples/social-avatar.json
pixelpatch apply --input sample.png --output mono.jpg --preset editorial-mono

# 4. Export a custom flag pipeline as a reusable JSON recipe
pixelpatch apply \
  --input sample.png \
  --output custom.webp \
  --auto-level 1.0 \
  --exposure 0.20 \
  --sharpen 0.40 \
  --resize 1200x1200 --fit contain \
  --save-recipe my-recipe.json

# 5. Batch-process a folder safely (in-place overwrite blocked unless --overwrite)
pixelpatch batch --input-dir ./raw --output-dir ./web-ready --preset web-optimize --format webp --recursive
```

Ready-to-use JSON recipe examples live in [`examples/clean-product.json`](examples/clean-product.json) and [`examples/social-avatar.json`](examples/social-avatar.json).

---

## 中文说明

**PixelPatch** 是一个纯 Rust 编写的本地确定性修图流水线（CLI + 内嵌本地 Web 工作台）：**AI 只负责建议配方（Recipe），确定性 Rust 代码负责修改像素，图片永不上传。**

### 快速安装与启动

```sh
# macOS / Linux 一键安装（自动校验 SHA-256，安装到 ~/.local/bin）
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh

# 检查本地运行环境与内置自检
pixelpatch doctor

# 启动本地零上传浏览器工作台
pixelpatch serve --port 7860
```

### 中文离线意图示例（无需 API Key / 无需联网）

```sh
# 仅生成可审阅的 JSON 配方（明确标注 suggested_not_applied，不会直接改图）
pixelpatch suggest --prompt "清理产品图，提亮，稍微锐化，导出 1200px" --output product.json

# 审阅配方后用 Rust 确定性执行修图
pixelpatch sample --output sample.png
pixelpatch apply --input sample.png --output repaired.png --recipe product.json
```

内置离线中文解析支持常见关键词与强弱修饰：`清理` / `产品图` / `商品图`、`提亮` / `亮度` / `降低亮度`、`锐化`、`黑白`、`暖色` / `冷色`、`头像`、`去元数据` / `清理元数据`、`对比度`、`饱和度`、`正方形` / `宽屏`、`缩略图`、`导出 1200px` / `导出800x600` 等，也可与英文混排使用。

---

## Measured Performance

Measured using `./target/release/pixelpatch` (stripped release binary, `5.2 MB`) on Apple Silicon (`aarch64-apple-darwin`) against deterministic PNGs from `pixelpatch sample`. Wall time includes full decode, RGBA transform pipeline, before/after SSIM+PSNR metrics, and output encode:

| Workload | Input → Output | Pipeline Steps | Size Change | Total Wall Time |
| --- | --- | --- | --- | --- |
| `clean-product` | `760×500` PNG → `760×500` PNG | 5 ops (auto-level, EV, contrast, sat, sharpen) | `131 KB → 148 KB` (`+12.76%`) | **28.85 ms** |
| `clean-product` | `1920×1080` PNG → `1920×1080` PNG | 5 ops (full 1080p pass) | `411 KB → 443 KB` (`+7.69%`) | **114.59 ms** |
| `social-avatar` | `1920×1080` PNG → `512×512` PNG | 5 ops (1:1 crop, Lanczos3 resize, tone, sharpen) | `411 KB → 109 KB` (`-73.45%`) | **29.53 ms** |
| `editorial-mono` | `1920×1080` PNG → `1920×1080` JPEG | 4 ops (auto-level, Rec. 709 mono, contrast, sharpen) | `411 KB → 119 KB` (`-71.00%`) | **85.47 ms** |
| `web-optimize` | `1920×1080` PNG → `1600×900` WebP | 2 ops (contain resize, light sharpen) | `411 KB → 246 KB` (`-40.29%`) | **65.71 ms** |

Reproduce locally:

```sh
pixelpatch sample --output /tmp/sample-1920.png --width 1920 --height 1080
pixelpatch apply --input /tmp/sample-1920.png --output /tmp/out.png --preset clean-product --overwrite
```

---

## Supported Platforms & Known Limitations

- **Prebuilt release targets** (GitHub Actions):
  - macOS Apple Silicon (`aarch64-apple-darwin`) — `.tar.gz` + `.sha256`
  - macOS Intel (`x86_64-apple-darwin`) — `.tar.gz` + `.sha256`
  - Linux x86_64 (`x86_64-unknown-linux-gnu`) — `.tar.gz` + `.sha256`
  - Windows x86_64 (`x86_64-pc-windows-msvc`) — `.zip` + `.sha256`
  - Other architectures (e.g. Linux `aarch64`): install from source via `cargo install`.
- **Known limitations**:
  - **Lossless WebP only**: WebP output currently uses pure-Rust `image-webp` lossless encoding to stay C-dependency-free (output files can be larger than lossy WebP).
  - **Unsigned binaries**: Prebuilt release binaries are unsigned and verified via SHA-256 checksums.
  - **Scope**: No generative AI inpainting, layers, or RAW camera demosaicing.

---

## Architecture

```text
pixelpatch/
├── src/
│   ├── lib.rs         # Public Rust library API
│   ├── main.rs        # clap CLI (apply, batch, suggest, presets, inspect, sample, serve, doctor, version)
│   ├── recipe.rs      # Versioned JSON Recipe schema, validation, and 8 curated presets
│   ├── ops.rs         # Deterministic alpha-safe RGBA transforms + PNG/JPEG/WebP encoders
│   ├── metrics.rs     # Tonal stats, MAE/RMSE/PSNR, windowed SSIM perceptual similarity
│   ├── intent.rs      # Offline EN/中文 intent parser + optional text-only OpenAI-compatible adapter
│   ├── batch.rs       # Safe recursive batch-folder processor
│   ├── fixture.rs     # Deterministic local studio sample & alpha test generators
│   └── server.rs      # Axum HTTP server + embedded web studio
├── web/               # Dependency-free HTML/CSS/JS studio embedded via include_str!
├── site/              # Standalone static landing page deployed to GitHub Pages
├── examples/          # Reusable JSON recipe examples
├── tests/             # Core transforms, alpha, metadata strip, CLI smoke, and Axum API tests
├── install.sh         # macOS/Linux SHA-256 verified installer
├── install.ps1        # Windows PowerShell SHA-256 verified installer
└── .github/workflows/ # CI, multi-platform Release, and GitHub Pages workflows
```

---

## Security & Privacy

- **Zero pixel uploads**: CLI and `pixelpatch serve` process every byte locally; the server binds to `127.0.0.1` by default.
- **Metadata stripped by default**: Re-encoded images remove EXIF, GPS, camera serials, IPTC, and PNG `tEXt` chunks unless `--keep-metadata` is set on unchanged pass-through files.
- **Optional text-only AI endpoint**: If you explicitly configure `PIXELPATCH_AI_URL` (or fill the UI **AI Settings** drawer), only the text prompt and optional `width x height` string are sent to `{base_url}/chat/completions`—never image pixels. Network errors or invalid JSON automatically fall back to offline rules.

---

## Roadmap

- Additional deterministic ops: rotate/flip, canvas padding/border, highlight/shadow recovery, and tone curves.
- Optional lossy WebP / AVIF encoding behind clean Cargo feature flags.
- Signed release artifacts and Homebrew / Scoop / Winget manifests once release cadence stabilizes.

---

## Contributing

PRs and issues are welcome. Please run the full local check before opening a PR:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

See [RELEASING.md](RELEASING.md) for release packaging and tag instructions.

---

## License

Dual-licensed under either of:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
