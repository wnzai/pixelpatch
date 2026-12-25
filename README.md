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

**Turn raw product shots, dim document photos, and wide portraits into delivery-ready assets in milliseconds—100% locally in a single Rust binary (5.84 MiB in a local macOS arm64 build) with zero uploads.**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#supported-platforms--known-limitations)
[![Zero Upload](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#privacy--security-boundary)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[30-Second Quickstart](#30-second-quickstart)** · **[Before / After Wall](#before--after-real-rust-outputs)** · **[Benchmarks](#measured-performance)** · **[FAQ](#faq)** · **[简体中文](README.zh-CN.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.4.7 local web studio running on 127.0.0.1 with before/after split comparison, offline recipe suggestion review, undo/redo history, and versioned JSON pipeline" src="docs/mac-studio-light.png" width="100%" />
</picture>

*Real headless capture of `pixelpatch serve` (`v0.4.7`, 1440px desktop, switches with the browser’s preferred color scheme): interactive before/after split compare, explicit `SUGGESTED · UNAPPLIED` offline EN/中文 recipe review, non-destructive Undo/Redo history, and live versioned JSON.*

> **5.84 MiB macOS arm64 local build** · **Zero pixel uploads** · **Bit-identical JSON recipes** · **Target-KB compression (`--target-kb`)** · **EXIF auto-orientation + strip** · **⌘V clipboard paste** · **Multi-size export packs, contact sheets & CI quality audit gates**

---

## Live Studio Workflow (⌘V Paste → Natural Language → Apply → Export)

Paste an image directly with `⌘V` (or drag & drop) into `pixelpatch serve`, describe the edit in Chinese or English (e.g. `去灰提亮，做成电商白底方图`), review the explicit `SUGGESTED · UNAPPLIED` no-crop `pad_square` recipe, apply it in Rust, scrub the before/after split, and export—with every pixel processed on `127.0.0.1`:

![Real PixelPatch v0.4.7 studio workflow: paste via Cmd+V, enter Chinese intent to dehaze and create a white-padded marketplace square without cropping, review suggestion, apply deterministically in Rust, compare split, and export](docs/studio-demo.webp)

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

**From source (Rust 1.88+, zero C toolchain)**:

```sh
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.4.7
```

**Upgrading**: run the same install command again. It replaces the binary in place, and `pixelpatch --version` shows the new version. There is no config file to migrate. Saved recipe JSON (`version: 1`) stays compatible: a recipe saved with 0.4.0 produces byte-identical output on later releases. For `cargo install`, add `--force` and the new `--tag`.

### 2. Run a full local pipeline in 30 seconds

```sh
# 1. Verify binary & self-test the Rust pixel engine
pixelpatch doctor

# 2. Generate a deterministic local sample PNG (no downloads needed)
pixelpatch sample --output product.png --width 1200 --height 800

# 3. Draft an offline recipe from natural language (never mutates pixels until applied)
pixelpatch suggest "抖音封面 9:16" --json
pixelpatch suggest --prompt "去灰提亮，做成电商白底方图" --output recipe.json

# 4. Apply a preset, compress under a strict KB budget, or export an audited 3-size pack + contact sheet
pixelpatch apply --input product.png --output square.png --preset marketplace-square --json
pixelpatch apply --input product.png --output xhs.jpg --prompt "小红书封面 3:4，压到 500KB 以内" --json
pixelpatch apply --input product.png --output web.jpg --preset clean-product --target-kb 180 --json
pixelpatch export-pack --input product.png --output-dir ./pack --template ecommerce-pack --preset clean-product --audit-profile ecommerce --audit-report ./pack/audit.json --contact-sheet ./pack/sheet.png

# 5. Launch the embedded zero-upload browser studio on localhost (supports drag-drop & Cmd/Ctrl+V paste)
pixelpatch serve --port 0
```

With `--port 0`, Studio prints the assigned port. The CLI and phone capture use the same 1200×800 `product.png` generated above. The resulting `xhs.jpg` is 1080×1440 and 76,711 bytes (74.9 KB at 1024 bytes per KB).

---

## Before / After: Real Rust Outputs

Every **After** image below is the **unmodified output of `./target/release/pixelpatch apply --preset <id>`** (`v0.4.7`) on deterministic, zero-copyright studio fixtures (reproducible via [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs))—zero manual retouching:

![Real deterministic before and after outputs from PixelPatch v0.4.7 for clean-product, marketplace-square, document-scan, and social-avatar presets](docs/presets-before-after.png)

| Preset | What It Does | Dimensions | Size Delta | Wall Time | CLI Command |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | Auto-level, +0.16 EV lift, crisp micro-contrast & sharpen | `1200×800` | `250.6 KB → 274.8 KB` | **54.1 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | Tonal cleanup + centered `1080×1080` `#FFFFFF` 8% white pad (no edge crop) | `1200×800 → 1080×1080` | `458.9 KB → 685.9 KB` | **59.6 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% auto-level snap, Rec. 709 monochrome, high contrast & sharpen | `1200×800` | `505.9 KB → 701.0 KB` | **52.8 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 center crop, Lanczos3 resize to `512×512`, subtle tonal polish | `1200×800 → 512×512` | `263.5 KB → 166.3 KB` (`-36.9%`) | **17.9 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

Ready-to-run JSON recipes live in [`examples/clean-product.json`](examples/clean-product.json), [`examples/marketplace-square.json`](examples/marketplace-square.json), [`examples/document-scan.json`](examples/document-scan.json), and [`examples/social-avatar.json`](examples/social-avatar.json).

---

## Mobile Studio, Target-KB Compression & Delivery Quality Audit

The embedded web studio adapts cleanly to 390px mobile viewports and shares the exact same Rust engine as the CLI—supporting split comparison, 3:4 social framing with `--target-kb` compression (`小红书封面 3:4，压到 500KB 以内`), multi-size export packs, pure-Rust contact sheets, and quality audit gates:

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.4.7 390px mobile studio showing before/after split comparison and telemetry" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-xhs-targetkb.png" alt="PixelPatch v0.4.7 390px mobile studio showing 3:4 Xiaohongshu cover crop, target ≤500 KB compression suggestion, and 74.9 KB compressed output" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.4.7 390px mobile studio dark mode showing export pack contact sheet and PASS/WARN quality audit cards" width="265" />
</p>

<details>
<summary><strong>View full 1440px Desktop Export Pack &amp; Audit view</strong></summary>

<br />

![PixelPatch v0.4.7 desktop Export Pack and Quality Audit view showing 3 e-commerce deliverables, pure-Rust contact sheet, and PASS/WARN upscale checks](docs/studio-batch-screenshot.png)

</details>

---

## Capability Matrix (`v0.4.7`)

| Workflow | CLI (`pixelpatch`) | Local Web Studio (`pixelpatch serve`) | Determinism & Safety |
| --- | --- | --- | --- |
| **Non-destructive recipes** | `--recipe` / `--preset` / `--prompt` (strictly mutually exclusive) + `--save-recipe` | Undo/Redo (`⌘Z`/`⌘⇧Z`), clickable history timeline, Save/Load `.json` | Versioned JSON schema (`version: 1`), Rust-validated |
| **Target-KB compression** | `--target-kb <KB>` on `apply` & `batch` (or auto-suggested via `--prompt`) | **Target Max Size (KB)** + JPEG quality controls; `target_kb` on `/api/process` & `/api/batch` | Pure-Rust JPEG quality binary search + proportional downscale fallback |
| **EXIF auto-orientation & strip** | Automatic EXIF orientation rotation on decode; strips EXIF/GPS/IPTC/PNG chunks by default | Automatic on every upload/paste; visible in telemetry (`METADATA: Stripped`) | Phone photos stay upright while private EXIF tags are removed |
| **Aspect crops & framing** | `--center-crop` (`1:1`, `3:4`, `4:5`, `4:3`, `3:2`, `2:3`, `16:9`, `9:16`), `--crop`, `--pad-square` | Aspect Crop selector (`3:4 Xiaohongshu`, `9:16 Vertical`, `3:2`, `2:3`, etc.) & white square pad | Alpha-safe RGBA transforms; unsupported extensions fail explicitly |
| **Multi-size export packs** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | **Export Pack & Audit** surface with one-click variant downloads | Applies base recipe once, derives all variants deterministically |
| **Delivery quality audit gates** | `audit` & inline `--audit-profile`, `--max-kb`, `--audit-report`, `--fail-on warn\|fail` | Live `PASS`/`WARN`/`FAIL` review cards, attention filter, downloadable Audit JSON | Pure-Rust upscale, byte-budget, min-dim, alpha, clipping & EXIF/XMP/PNG chunk checks |
| **Visual contact sheets** | `contact-sheet` and `--contact-sheet` on `batch` & `export-pack` | Rendered live & downloadable as PNG in Export Pack and Batch views | Pure-Rust grid layout, zero external fonts or network calls |
| **Fast input & batching** | `batch --input-dir ... --output-dir ... [--recursive] [--target-kb <KB>]` | Drag-drop, file picker, global **`⌘V` / `Ctrl+V` clipboard paste**, multi-file batch (≤24/run) | Safe overwrite guard on CLI; stateless in-memory on Web |
| **Offline EN/中文 intent parser** | `suggest "..." --json` / `suggest --prompt "..." --json` (when applicable, outputs `suggested_target_kb`, `suggested_format`, `unsupported_hints`) | Top `⌘K` intent bar with `SUGGESTED · UNAPPLIED` review & honest `unsupported_hints` banner | 100% offline rules by default; optional text-only OpenAI/Ollama endpoint |

### CLI & API Quick Reference (`v0.4.7`)

```sh
# Target-KB compression on single file or recursive batch folder
pixelpatch apply -i raw.jpg -o ready.jpg --preset clean-product --target-kb 300 --overwrite
pixelpatch batch --input-dir ./raw --output-dir ./dist --preset clean-product --format jpeg --target-kb 500 --audit-profile web-delivery --fail-on fail

# Aspect crops (1:1, 3:4, 4:5, 4:3, 3:2, 2:3, 16:9, 9:16) & white padded square
pixelpatch apply -i photo.jpg -o cover.jpg --center-crop 3:4 --target-kb 500
pixelpatch apply -i photo.png -o mkt.png --pad-square 1080 --pad-percent 8

# Strict CLI safety guarantees:
# - --recipe, --preset, and --prompt are mutually exclusive (clap rejects conflicting combinations)
# - Unsupported output/input extensions return explicit validation errors instead of silent fallback
# - Phone JPEG EXIF orientation (1–8) is automatically normalized on decode before any crop/transform
```

- `suggest` accepts text either positionally or via `--prompt`. Use `--prompt` for natural language with `apply`, `batch` and `export-pack`.
- Xiaohongshu 3:4 defaults to 1080×1440 and Douyin 9:16 to 1080×1920. Explicit dimensions take precedence, as in `小红书封面 3:4 宽720`.
- `500k`, `0.5MB` and `1.5 MB` map to 500, 512 and 1536 KB. A size budget is a hard cap. Processing fails if it cannot be met.
- `--save-recipe` stores pixel operations only. A size budget from `--target-kb` or the prompt is not saved, so pass `--target-kb` again when you reuse the recipe.
- Outputs are written to a temporary file and renamed into place. A full disk, a permission error or Ctrl+C never leaves a partial file at the output path, and a failed `--overwrite` keeps the previous file.
- Rerunning `batch` skips outputs that already exist and lists them as skipped, not failed: `5 written · 7 skipped (already exist, pass --overwrite) · 0 failed`. The exit code is 0 unless a file really fails. Skipped outputs are still audited read-only, so a `--fail-on` gate judges the files on disk on every run. If a batch is interrupted, every file it finished is complete and kept, and the file in progress leaves nothing behind. Rerun the same command to continue.
- A wholly unsupported edit fails at execution. `suggest` returns `unsupported_hints` for review. Conflicting formats and output extensions or overlapping image and recipe paths fail validation. Batch output to the input directory requires `--overwrite`. Recursive batches reject output subdirectories inside the input tree.

<details>
<summary><strong>Every CLI flag</strong> (same as <code>pixelpatch &lt;command&gt; --help</code>)</summary>

- **Edit flags** (`apply`, `batch`, `export-pack`): `--exposure` (EV, -4..4), `--brightness` (-1..1), `--contrast` (-1..1), `--saturation` (-1..2), `--temperature` (-1 cool..1 warm), `--sharpen` (0..3) with `--sharpen-radius` (0.5..5, default 1.1), `--grayscale`, `--auto-level [clip %]` (default 1.0), `--resize WxH` or a single max side with `--fit contain|cover|exact`, `--crop X,Y,W,H`, `--center-crop W:H`, `--pad-square SIZE` with `--pad-percent` (0..35, default 8), `--keep-metadata`.
- **Output**: `--format png|jpeg|webp`, `--quality` (JPEG 1..100, default 90), `--target-kb` (`apply`, `batch`), `--overwrite`, `--save-recipe` (`apply`), `--json`.
- **Audit gates** (`batch`, `export-pack`): `--audit-profile`, `--max-kb`, `--min-width`, `--min-height`, `--max-upscale` (e.g. `1.0` forbids upscaling), `--require-alpha` (fail when a transparent source is flattened), `--audit-report`, `--fail-on warn|fail`. Standalone `audit` uses `--profile`, `--report`, `--recursive`, `--allow-metadata` (do not fail images that still carry metadata) and the same size and dimension flags.
- **`contact-sheet`**: `--columns` (1..8, default 4), `--tile-size` (64..1024 px, default 260). Sheets are always PNG, so the output path must end in `.png`. CLI `contact-sheet` and `batch --contact-sheet` render up to 256 tiles per sheet (including skipped outputs on batch resume) and print a note if more files exist.
- **`suggest`**: `--ai-url`, `--ai-model`, `--ai-key` (or `PIXELPATCH_AI_URL`, `PIXELPATCH_AI_MODEL`, `PIXELPATCH_AI_KEY`) for an optional text-only endpoint; `-o/--output` saves the recipe.
- **`serve`**: `--host` (default `127.0.0.1`), `-p/--port` (default 7860, `0` picks a free port).

</details>

**Local Studio HTTP API (`127.0.0.1`)**:
- `POST /api/suggest` → returns `recipe`, `status: "suggested_not_applied"`, `confidence`, `rationale`, `suggested_target_kb`, `suggested_format`, and `unsupported_hints` when applicable.
- `POST /api/process` & `POST /api/batch` → accept multipart `target_kb` (`1..=50000`), `quality` (`1..=100`), `format` (`png|jpeg|webp`), and `recipe` JSON.
- All `POST /api/*` requests must come from the Studio page itself or from a client that sends no `Origin` header (curl, scripts). A page on any other origin, including another port on `127.0.0.1`, gets HTTP 403. Recipe JSON is strict: unknown or misspelled keys such as `"radus"` are rejected instead of ignored.

---

## Measured Performance

Measured directly with [`scripts/benchmark.py`](scripts/benchmark.py) against `./target/release/pixelpatch` (`v0.4.7`, compiled with `cargo build --release --locked`, `lto = "thin"`, `strip = true`) on **Apple Silicon (`Darwin arm64`)**, **`rustc 1.100.1`**:

- **Local binary size** is **5.84 MiB** (6,123,872 bytes), measured on the executable built above.
- **Methodology**: 1 warmup run + **median of 5 runs** per workload against deterministic PNGs from `pixelpatch sample`. Wall time includes full process startup, PNG decode, pixel pipeline, SSIM+PSNR metrics, audit checks, and encode; Peak RSS is measured via `/usr/bin/time -l` (`maximum resident set size`). Internal time is the median of `total_duration_ms` in the reports. Standalone audit has no such field.

| Workload | Input → Output | Output Size | Median Wall Time | Median Internal Time | Peak RSS Memory |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **26.58 ms** | **21.99 ms** | **12.6 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **122.02 ms** | **115.82 ms** | **37.1 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` white PNG | `401.1 KB → 202.0 KB` (`-49.6%`) | **121.52 ms** | **115.30 ms** | **56.8 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` mono PNG | `401.1 KB → 414.2 KB` | **119.11 ms** | **113.30 ms** | **37.0 MiB** |
| `social-avatar` | `1920×1080` → `512×512` PNG | `401.1 KB → 106.9 KB` (`-73.3%`) | **35.15 ms** | **29.78 ms** | **36.7 MiB** |
| `export-pack` + `audit` + sheet | `1920×1080` → 3 sizes + contact sheet + JSON | `ecommerce-pack` + `ecommerce` gate | **394.96 ms** | **387.88 ms** | **103.8 MiB** |
| `audit` (standalone) | 3-file folder → JSON quality report | Read-only (no re-encode) | **9.67 ms** | — | **13.2 MiB** |

Reproduce on your machine:

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## Privacy & Security Boundary

- **Zero pixel uploads**: Every decode, EXIF auto-rotation, transform, target-KB compression, audit check, and encode runs locally in Rust memory. `pixelpatch serve` binds to `127.0.0.1` by default and keeps zero server-side state. Loopback listeners reject external `Host` headers to prevent DNS rebinding. State-changing requests from other origins, including other localhost ports, are rejected to prevent CSRF. Binding a non-loopback address prints a network exposure warning.
- **Cross-origin writes and load**: Studio rejects write requests (`POST /api/*`) from any other origin with HTTP 403, including pages on other `127.0.0.1` ports. Under heavy load, image jobs queue and 2 run at a time, so a burst of large uploads waits instead of exhausting memory.
- **Metadata** is stripped by default. `--keep-metadata` preserves it on unchanged, same-format pass-through. Re-encoding with this flag emits a warning.
- **Optional text-only AI endpoint**: If you configure `PIXELPATCH_AI_URL` (or the Studio **AI** drawer) for Ollama or an OpenAI-compatible API, PixelPatch sends **only your text prompt and optional `WxH` dimensions**—never image bytes—and automatically falls back to offline rules on failure.
- **Checksum-verified releases**: Every release publishes per-archive `.sha256` files and a combined `checksums.txt`.

## Supported Platforms & Known Limitations

- **Prebuilt Release targets**: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` (unsigned community binaries verified via SHA-256; or build from source via `cargo install`).
- **Inputs**: PNG, JPEG, WebP, BMP and GIF. HEIC/HEIF and AVIF (the iPhone default) are not decoded. They fail with a message telling you to convert to JPEG first, and `batch` counts them as failed instead of ignoring them. Images over 200 megapixels (for example 20000×20000) are rejected before decoding with a message to downscale first, so a small but highly compressed file cannot exhaust memory.
- **Lossless WebP only**: WebP export uses pure-Rust `image-webp` lossless mode to stay C-toolchain-free. Re-encoding animated images processes only the first frame and emits a warning.
- **Web batch/audit cap**: Browser `/api/batch` and `/api/audit` cap requests at 24 files; use `pixelpatch batch` or `pixelpatch audit` CLI for large folders.
- **Honest non-generative scope (`unsupported_hints`)**: No AI portrait matting, ID-photo background replacement, diffusion synthesis, layer stacks, or PSD editing. When asked for an unsupported task like `证件照换蓝底`, PixelPatch explicitly returns `unsupported_hints` and disables Apply rather than faking an edit:

![PixelPatch v0.4.7 Studio showing honest unsupported_hints notice when prompted for blue ID photo background replacement, leaving pixels untouched](docs/studio-unsupported-hint.png)

---

## FAQ

<details>
<summary><strong>Does PixelPatch send my images to any AI or cloud server?</strong></summary>

Never. By default, PixelPatch runs 100% offline with zero network requests. Even if you opt in to `PIXELPATCH_AI_URL` (such as local Ollama or an OpenAI-compatible model), only your text prompt and optional pixel dimensions are sent to draft a JSON recipe—image pixels never leave your machine.

</details>

<details>
<summary><strong>Does it support AI background removal, ID-photo color swap, or Photoshop layers?</strong></summary>

No. PixelPatch is intentionally a fast, deterministic, CPU-only Rust pipeline for tonal repair, resizing, white-padded marketplace framing (`pad_square`), document scan cleanup, `--target-kb` compression, EXIF auto-orientation & stripping, multi-size export packs, and CI quality gates. Keeping multi-GB model weights out is why the entire CLI + Web Studio fits in 5.84 MiB in a local macOS arm64 build and runs in milliseconds—and asking for `证件照换蓝底` returns an explicit `unsupported_hints` notice instead of faking results.

</details>

<details>
<summary><strong>How does <code>--target-kb</code> hit strict file size limits?</strong></summary>

For JPEG outputs, PixelPatch runs a deterministic pure-Rust binary search over JPEG quality (`1..=100`) to maximize visual quality under your KB cap, falling back to proportional downscaling only if quality alone cannot meet the budget. For lossless PNG/WebP, it preserves lossless fidelity and downscales proportionally when needed. If even a 1×1 image exceeds the budget, the command fails.

</details>

<details>
<summary><strong>How do I wire PixelPatch into CI to catch oversized images or EXIF leaks?</strong></summary>

Run `pixelpatch audit --input ./dist-images --profile ecommerce --fail-on fail --json` (or pass `--audit-profile ecommerce --fail-on fail` directly to `export-pack` or `batch`). PixelPatch returns a non-zero exit code when any image violates your byte budget, minimum dimensions, upscale threshold, alpha preservation, or EXIF/XMP/PNG metadata policy.

</details>

<details>
<summary><strong>Are prebuilt binaries code-signed?</strong></summary>

Not yet—GitHub Release binaries are currently unsigned community builds verified with SHA-256 checksums (`checksums.txt`). If you prefer building from audited source, run `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.4.7`.

</details>

---

## Star History

<a href="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date">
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
- [**wnzai/unrattle**](https://github.com/wnzai/unrattle) — Transpile Anthropic's Rattle language (`.rt`) into standard Rust Cargo projects with line-level migration diagnostics in browser WASM or offline CLI ([unrattle.online](https://unrattle.online)).

## License

Dual-licensed under either [MIT License](LICENSE-MIT) or [Apache License, Version 2.0](LICENSE-APACHE), at your option.
