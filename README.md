<p align="right">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/logo-light.svg" />
    <img alt="PixelPatch" src="docs/logo-light.svg" width="208" height="40" />
  </picture>
</p>

# AI suggests. Rust applies.

**Turn raw product shots, dim document photos, and avatars into delivery-ready assets in milliseconds—100% locally in a single 5.6 MB Rust binary with zero uploads.**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#supported-platforms--known-limitations)
[![Zero Upload](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#privacy--security-boundary)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[30-Second Quickstart](#30-second-quickstart)** · **[Before / After Wall](#before--after-real-rust-outputs)** · **[Benchmarks](#measured-performance)** · **[FAQ](#faq)** · **[简体中文](README.zh-CN.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.3.1 local web studio running on 127.0.0.1 with before/after split comparison, offline recipe suggestion review, undo/redo history, and versioned JSON pipeline" src="docs/mac-studio-light.png" width="100%" />
</picture>

*Real headless capture of `pixelpatch serve` (`v0.3.1`, 1440px desktop, auto-switches light/dark with your GitHub theme): interactive before/after split compare, explicit `SUGGESTED · UNAPPLIED` offline EN/中文 recipe review, non-destructive Undo/Redo history, and live versioned JSON.*

> **5.55 MiB native binary** · **Zero pixel uploads** · **Bit-identical JSON recipes** · **Offline EN/中文 intent parser** · **Multi-size export packs, contact sheets & CI quality audit gates** · **EXIF/GPS stripped by default**

---

## Live Studio Workflow (Drop → Natural Language → Apply → Export)

Drop a photo into `pixelpatch serve`, describe the edit in Chinese or English (e.g. `去灰提亮，做成电商白底方图`), review the explicit `SUGGESTED · UNAPPLIED` recipe, apply it in Rust, scrub the before/after split, and export—without a single byte leaving `127.0.0.1`:

![Real PixelPatch v0.3.1 studio workflow: drag and drop a photo, enter Chinese intent to brighten and create a white-padded marketplace square, review suggestion, apply deterministically in Rust, compare split, and export](docs/studio-demo.webp)

---

## 30-Second Quickstart

### 1. Install

**macOS & Linux** (prebuilt binary + SHA-256 verification to `~/.local/bin`):

```sh
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
```

**Windows (PowerShell)**:

```powershell
irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex
```

**From source (Rust 1.85+, zero C toolchain)**:

```sh
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.3.1
```

### 2. Run a full local pipeline in 30 seconds

```sh
# 1. Verify binary & self-test the Rust pixel engine
pixelpatch doctor

# 2. Generate a deterministic local sample PNG (no downloads needed)
pixelpatch sample --output product.png --width 1200 --height 800

# 3. Draft an offline recipe from natural language (never mutates pixels until applied)
pixelpatch suggest --prompt "去灰提亮，做成电商白底方图" --output recipe.json

# 4. Apply a preset, or export an audited 3-size e-commerce pack + contact sheet
pixelpatch apply --input product.png --output square.png --preset marketplace-square --json
pixelpatch export-pack --input product.png --output-dir ./pack --template ecommerce-pack --preset clean-product --audit-profile ecommerce --audit-report ./pack/audit.json --contact-sheet ./pack/sheet.png

# 5. Launch the embedded zero-upload browser studio on localhost
pixelpatch serve --port 7860
```

---

## Before / After: Real Rust Outputs

Every **After** image below is the **unmodified output of `./target/release/pixelpatch apply --preset <id>`** on deterministic, zero-copyright studio fixtures (reproducible via [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs))—zero manual retouching:

![Real deterministic before and after outputs from PixelPatch v0.3.1 for clean-product, marketplace-square, document-scan, and social-avatar presets](docs/presets-before-after.png)

| Preset | What It Does | Dimensions | Size Delta | Wall Time | CLI Command |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | Auto-level, +0.16 EV lift, crisp micro-contrast & sharpen | `1200×800` | `250.6 KB → 274.8 KB` | **54.8 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | Tonal cleanup + centered `1080×1080` `#FFFFFF` 8% white pad (no edge crop) | `1200×800 → 1080×1080` | `458.9 KB → 685.9 KB` | **59.8 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% auto-level snap, Rec. 709 monochrome, high contrast & sharpen | `1200×800` | `505.9 KB → 701.0 KB` | **51.5 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 center crop, Lanczos3 resize to `512×512`, subtle tonal polish | `1200×800 → 512×512` | `263.5 KB → 166.3 KB` (`-36.9%`) | **17.7 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

Ready-to-run JSON recipes live in [`examples/clean-product.json`](examples/clean-product.json), [`examples/marketplace-square.json`](examples/marketplace-square.json), [`examples/document-scan.json`](examples/document-scan.json), and [`examples/social-avatar.json`](examples/social-avatar.json).

---

## Mobile Studio & Delivery Quality Audit

The embedded web studio works responsively down to 390px mobile viewports and shares the exact same Rust engine as the CLI for multi-size export packs, pure-Rust contact sheets, and delivery quality audit gates:

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.3.1 390px mobile studio showing before/after split comparison and telemetry" width="320" />
  &nbsp;&nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.3.1 390px mobile studio dark mode showing export pack contact sheet and PASS/WARN quality audit cards" width="320" />
</p>

<details>
<summary><strong>View full 1440px Desktop Export Pack &amp; Audit view</strong></summary>

<br />

![PixelPatch v0.3.1 desktop Export Pack and Quality Audit view showing 3 e-commerce deliverables, pure-Rust contact sheet, and PASS/WARN upscale checks](docs/studio-batch-screenshot.png)

</details>

---

## Capability Matrix (`v0.3.1`)

| Workflow | CLI (`pixelpatch`) | Local Web Studio (`pixelpatch serve`) | Determinism & Privacy |
| --- | --- | --- | --- |
| **Non-destructive recipes** | `--recipe` / `--save-recipe` | Undo/Redo (`⌘Z`/`⌘⇧Z`), clickable history timeline, Save/Load `.json` | Versioned JSON schema (`version: 1`), Rust-validated |
| **10 built-in presets** | `--preset clean-product \| marketplace-square \| document-scan \| social-avatar` (+6 more) | Presets tab with live split preview & history commits | Bit-identical RGBA math; alpha preserved on PNG/WebP |
| **Multi-size export packs** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | **Export Pack & Audit** surface with one-click variant downloads | Applies base recipe once, derives all variants deterministically |
| **Delivery quality audit gates** | `audit` & inline `--audit-profile`, `--max-kb`, `--audit-report`, `--fail-on warn\|fail` | Live `PASS`/`WARN`/`FAIL` review cards, attention filter, downloadable Audit JSON | Pure-Rust upscale, byte-budget, min-dim, alpha, clipping & EXIF/XMP/PNG chunk checks |
| **Visual contact sheets** | `contact-sheet` and `--contact-sheet` on `batch` & `export-pack` | Rendered live & downloadable as PNG in Export Pack and Batch views | Pure-Rust grid layout, zero external fonts or network calls |
| **Batch processing** | `batch --input-dir ... --output-dir ... [--recursive]` | Multi-file local batch (up to 24 files/run) with inline audit & byte deltas | Safe overwrite guard on CLI; stateless in-memory on Web |
| **Offline EN/中文 intent parser** | `suggest --prompt "..."` | Top `⌘K` intent bar with explicit `SUGGESTED · UNAPPLIED` review banner | 100% offline rules by default; optional text-only OpenAI/Ollama endpoint |

### Supported Operations (12 Deterministic Ops)

`exposure` (`-4..4` EV) · `brightness` (`-1..1`) · `contrast` (`-1..1`) · `saturation` (`-1..2`) · `temperature` (`-1..1`) · `sharpen` (`amount 0..3`, `radius 0.5..5`) · `grayscale` (Rec. 709) · `auto_level` (`clip_percent 0..10`) · `resize` (`contain|cover|exact`, Lanczos3) · `crop` (`x, y, w, h`) · `center_crop` (`aspect_w, aspect_h`) · `pad_square` (`size`, `padding_percent`, RGBA background).

---

## Measured Performance

Measured directly with [`scripts/benchmark.py`](scripts/benchmark.py) against `./target/release/pixelpatch` (`v0.3.1`, compiled with `cargo build --release --locked`, `lto = "thin"`, `strip = true`) on **Apple Silicon (`Darwin arm64`)**, **`rustc 1.100.1`**:

- **Stripped Release Binary Size**: **5.55 MiB** (`5,824,096` bytes) — includes CLI, pixel engine, audit engine, contact-sheet renderer, and embedded web studio.
- **Methodology**: 1 warmup run + **median of 5 runs** per workload against deterministic PNGs from `pixelpatch sample`. Wall time includes full process startup, PNG decode, pixel pipeline, SSIM+PSNR metrics, audit checks, and encode; Peak RSS is measured via `/usr/bin/time -l` (`maximum resident set size`).

| Workload | Input → Output | Output Size | Median Wall Time | Peak RSS Memory |
| --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **25.9 ms** | **18.5 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **118.8 ms** | **68.8 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` white PNG | `401.1 KB → 202.0 KB` (`-49.6%`) | **119.3 ms** | **88.5 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` mono PNG | `401.1 KB → 414.2 KB` | **116.7 ms** | **68.8 MiB** |
| `social-avatar` | `1920×1080` → `512×512` PNG | `401.1 KB → 106.9 KB` (`-73.3%`) | **33.2 ms** | **36.6 MiB** |
| `export-pack` + `audit` + sheet | `1920×1080` → 3 sizes + contact sheet + JSON | `ecommerce-pack` + `ecommerce` gate | **388.4 ms** | **118.0 MiB** |
| `audit` (standalone) | 3-file folder → JSON quality report | Read-only (no re-encode) | **8.9 ms** | **13.3 MiB** |

Reproduce on your machine:

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## Privacy & Security Boundary

- **Zero pixel uploads**: Every decode, transform, metric, audit check, and encode runs locally in Rust memory. `pixelpatch serve` binds to `127.0.0.1` by default and keeps zero server-side state.
- **Metadata stripped by default**: Re-encoded outputs strip EXIF, GPS coordinates, camera serials, IPTC, and PNG `tEXt` chunks unless `--keep-metadata` is passed on unchanged pass-through files.
- **Optional text-only AI endpoint**: If you configure `PIXELPATCH_AI_URL` (or the Studio **AI** drawer) for Ollama or an OpenAI-compatible API, PixelPatch sends **only your text prompt and optional `WxH` dimensions**—never image bytes—and automatically falls back to offline rules on failure.
- **Checksum-verified releases**: Every release publishes per-archive `.sha256` files and a combined `checksums.txt`.

## Supported Platforms & Known Limitations

- **Prebuilt Release targets**: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` (unsigned community binaries verified via SHA-256; or build from source via `cargo install`).
- **Lossless WebP only**: WebP export uses pure-Rust `image-webp` lossless mode to stay C-toolchain-free.
- **Web batch/audit cap**: Browser `/api/batch` and `/api/audit` cap requests at 24 files; use `pixelpatch batch` or `pixelpatch audit` CLI for large folders.
- **Intentionally non-generative**: No AI background removal, diffusion synthesis, layer stacks, or PSD editing.

---

## FAQ

<details>
<summary><strong>Does PixelPatch send my images to any AI or cloud server?</strong></summary>

Never. By default, PixelPatch runs 100% offline with zero network requests. Even if you opt in to `PIXELPATCH_AI_URL` (such as local Ollama or an OpenAI-compatible model), only your text prompt and optional pixel dimensions are sent to draft a JSON recipe—image pixels never leave your machine.

</details>

<details>
<summary><strong>Does it support AI background removal, inpainting, or Photoshop layers?</strong></summary>

No. PixelPatch is intentionally a fast, deterministic, CPU-only Rust pipeline for tonal repair, resizing, white-padded marketplace framing (`pad_square`), document scan cleanup, EXIF stripping, multi-size export packs, and CI quality gates. Keeping multi-GB model weights out is why the entire CLI + Web Studio fits in 5.6 MB and runs in milliseconds.

</details>

<details>
<summary><strong>Why use PixelPatch instead of ImageMagick or a web editor?</strong></summary>

ImageMagick is a great general-purpose Swiss Army knife; PixelPatch gives you a single zero-dependency native binary with a strict versioned JSON recipe contract (`version: 1`), built-in e-commerce/document presets, an embedded zero-upload browser studio with Undo/Redo and split comparison, offline EN/中文 intent drafting, and delivery quality audit gates (`--fail-on fail`) ready for CI.

</details>

<details>
<summary><strong>How do I wire PixelPatch into CI to catch oversized images or EXIF leaks?</strong></summary>

Run `pixelpatch audit --input ./dist-images --profile ecommerce --fail-on fail --json` (or pass `--audit-profile ecommerce --fail-on fail` directly to `export-pack` or `batch`). PixelPatch returns a non-zero exit code when any image violates your byte budget, minimum dimensions, upscale threshold, alpha preservation, or EXIF/XMP/PNG metadata policy.

</details>

<details>
<summary><strong>Are prebuilt binaries code-signed?</strong></summary>

Not yet—GitHub Release binaries are currently unsigned community builds verified with SHA-256 checksums (`checksums.txt`). If you prefer building from audited source, run `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.3.1`.

</details>

---

## Star History

<a href="https://www.star-history.com/#wnzai/pixelpatch&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date" />
    <img alt="Star History Chart for wnzai/pixelpatch" src="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date" width="100%" />
  </picture>
</a>

---

## Contributing

Issues, preset ideas, and PRs are welcome! Please keep the zero-external-build-chain philosophy (no npm bundler or heavy runtime dependencies) and verify locally before opening a PR:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
python3 scripts/check_assets.py
```

See [RELEASING.md](RELEASING.md) for release packaging instructions.

---

## Related Projects

If you like fast, focused, local-first developer & AI tools, check out these projects from our ecosystem:

- [**qybaihe/skyphone**](https://github.com/qybaihe/skyphone) — Control your Android phone by voice with ChatGPT Skydive over WebRTC; single-binary Rust CLI, MCP server, desktop app, and standalone Android APK ([skyphone.dev](https://skyphone.dev)).
- [**qybaihe/mu**](https://github.com/qybaihe/mu) — Most of what a coding agent decides isn't code; hands 40 kinds of yes/no calls to a small model for fewer wasted tokens and interruptions ([usemu.dev](https://usemu.dev)).
- [**wnzai/magpie-rust**](https://github.com/wnzai/magpie-rust) — Ultra-light Rust bidirectional OpenAI ↔ Anthropic local LLM gateway for Claude Code, Codex & OpenCode with per-task budgets, loop guard, failover, and desktop tray.
- [**wnzai/unrattle**](https://github.com/wnzai/unrattle) — Transpile Anthropic's Rattle language (`.rt`) into standard Rust Cargo projects with line-level migration diagnostics in browser WASM or offline CLI.

## License

Dual-licensed under either [MIT License](LICENSE-MIT) or [Apache License, Version 2.0](LICENSE-APACHE), at your option.
