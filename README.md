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

**Fix product photos, document scans, and social covers in milliseconds without generative AI hallucinating your labels—pixels are processed on your machine, with no image upload to an external service, in one 6.49 MiB local Rust binary (macOS arm64 build) with CLI + embedded browser Studio.**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#supported-platforms--known-limitations)
[![Local pixels](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#privacy--security-boundary)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[Why Not Generative AI?](#why-not-generative-ai-image-editors)** · **[30-Second Quickstart](#30-second-quickstart)** · **[Before / After Wall](#before--after-real-rust-outputs)** · **[Benchmarks](#measured-performance)** · **[FAQ](#faq)** · **[简体中文](README.zh-CN.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.6.0 local web studio running on 127.0.0.1 with before/after split comparison, applied EN/中文 recipe history, and live versioned JSON pipeline" src="docs/mac-studio-light.png" width="100%" />
</picture>

*Real headless capture of `pixelpatch serve` (`v0.6.0`, 1440px desktop, auto-switches with GitHub light/dark theme): interactive before/after split compare, offline EN/中文 recipe pipeline, non-destructive Undo/Redo history, and live `version: 1` JSON.*

> **6.49 MiB macOS arm64 local build** · **No external image uploads** · **Bit-identical JSON recipes** · **Target-KB compression (`--target-kb`)** · **EXIF auto-orientation + strip** · **Complete Studio ZIPs** · **Pre-publication guards & offline delivery verification (`verify-delivery`)**

### What's new in v0.6.0

- **Offline delivery verification (`batch --include-delivery` & `verify-delivery`)**: `batch --include-delivery --audit-report <file>` records per-item delivery outcomes (`written`, `kept_unverified`, `verified`, `not_written`), lossless `/`-separated `output_relative_path`, actual encoded `sha256`, and `delivery_counts`. Recipients run `pixelpatch verify-delivery --report <file> --root <dir>` (with optional `--issues-only` or `--json`) offline in read-only mode to check listed files byte for byte.
- **Clearer kept-output handling & strict verification**: Ordinary resume keeps existing outputs unchanged without comparing them to the current recipe (`kept_unverified`) and notes that a passing audit does not prove kept files match, instead of suggesting `--overwrite`. Use `batch --verify-existing` to recompute and compare bytes before publishing, `--issues-only` to focus terminal output on findings, `--fail-on-incomplete-publish` to refuse staging on partial-publication markers, and `--gate-before-publish` with `--fail-on warn|fail` on `batch` or `export-pack` to withhold outputs before commit.
- **Local-only suggestions**: `pixelpatch suggest "..." --local-only` ignores `PIXELPATCH_AI_*` environment settings for one call, and Studio adds a per-page local-rules-only switch.
- **Studio upgrades**: Complete batch ZIP and complete export-pack ZIP (offline archives with a fixed 64 MiB cap that counts file names and ZIP headers, separate from per-image `--target-kb` / `--max-kb` budgets), **Not generated** batch filter with rerun-preserving filter lifecycle, opt-in tab drafts (`sessionStorage`) with offline `.txt` load/save, content-ID recipe filenames, positioned standalone audit JSON, `extension_mismatch` warnings, and offline download recovery after a lost connection.
- **Upgrade & CLI diagnostics**: `pixelpatch version` and `pixelpatch doctor` now report `build_commit` (tracked changes only, source reference only) and supported delivery `capabilities`, and `doctor` flags `PATH` shadowing without executing competing binaries. Saved `version: 1` recipes remain compatible; new JSON fields are additive/opt-in, while terminal scripts parsing older resume or strict-verification summaries should update to the new wording.

---

## Why Not Generative AI Image Editors?

Most everyday image prep—brightening a dim product shot, padding to a `1080×1080` white marketplace square, cleaning up a document photo, or compressing a `3:4` cover under `500 KB`—gets **worse** when you hand pixels to a diffusion model.

| Everyday Requirement | Generative AI Editors | PixelPatch (Pure Rust Engine) |
| --- | --- | --- |
| **Product text & logo fidelity** | Re-paints labels, warps typography, hallucinates edges | **Deterministic pixel math** — never invents or garbles a single pixel |
| **Privacy & uploads** | Uploads raw assets to cloud GPUs & third-party servers | **No external image uploads** — Studio listens on loopback `127.0.0.1` by default; strips EXIF/GPS by default |
| **Footprint & speed** | Multi-GB model weights, GPU/VRAM, seconds per image | **6.49 MiB single binary** (macOS arm64), CPU-only, runs in milliseconds |
| **Batch reproducibility** | Random drift on every run; fragile in scripts & CI | **Bit-identical `version: 1` JSON recipes** — same input + recipe = same SHA-256 |

---

## Live Studio Workflow (⌘V Paste → Natural Language → Apply → Export)

Paste an image with `⌘V` (or drag & drop) into `pixelpatch serve`, type your intent in Chinese or English (e.g. `去灰提亮，做成电商白底方图`), review the explicit `SUGGESTED · UNAPPLIED` no-crop `pad_square` recipe, apply it in Rust, scrub the split slider, and export. With the default `127.0.0.1` binding, images stay on your machine:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/studio-demo-dark.webp" />
  <source media="(prefers-color-scheme: light)" srcset="docs/studio-demo.webp" />
  <img alt="Real PixelPatch v0.6.0 studio workflow: paste via Cmd+V, enter Chinese intent to dehaze and create a white-padded marketplace square without cropping, review suggestion, apply deterministically in Rust, compare split, and export" src="docs/studio-demo.webp" width="100%" />
</picture>

---

## 30-Second Quickstart

### 1. Install

The installers default to the latest release, and Cargo builds the tagged `v0.6.0` release. All delivery verification, pre-publication guards, local-only suggestions, complete Studio ZIPs, and tab drafts are included in `v0.6.0`.

**macOS & Linux** (prebuilt binary + SHA-256 verification to `~/.local/bin`):

```sh
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
```

**Windows (PowerShell)**:

```powershell
irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex
```

**From the release tag (Rust 1.88+, zero C toolchain)**:

```sh
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.6.0 --locked
```

**Upgrading** requires closing running PixelPatch processes and rerunning the installer for your platform. For Cargo, append `--force` to the command above. If you previously used an isolated source checkout, switch to the `v0.6.0` release and run `pixelpatch version` and `pixelpatch doctor` to confirm the version, build commit, supported delivery capabilities, and `PATH` resolution. You can reuse saved `version: 1` JSON recipes directly; older audit reports without delivery fields cannot be verified by `verify-delivery` until the sender generates a fresh `batch --include-delivery` report.

On **macOS and Linux**, compare `command -v pixelpatch` in your terminal with the installer's destination. Another copy can take precedence even if the destination directory is on `PATH`. To check the default installation directly, run `"$HOME/.local/bin/pixelpatch" --version` and `"$HOME/.local/bin/pixelpatch" doctor`. For a custom `PIXELPATCH_INSTALL_DIR`, use the path printed by the installer.

To prefer the default directory in this terminal only, run the following commands. The installer leaves other copies and shell profiles alone. If your shell still chooses another command, check for an alias or function with `type pixelpatch`.

```sh
export PATH="$HOME/.local/bin:$PATH"
hash -r
command -v pixelpatch
pixelpatch --version
```

On **Windows (PowerShell)**, the installer appends a missing directory to User PATH unless you pass `-NoModifyPath`. For a relative `-InstallDir` such as `.\regular`, it records the absolute directory so the command works from other folders. Existing entries retain their order, including any old relative entries. It checks the installer session. A new terminal can pick up the change, but an earlier copy, alias or function can still take precedence. Check with `Get-Command pixelpatch -All`. To use the default installation directly and optionally put its directory first for this session only:

```powershell
$bin = Join-Path $env:LOCALAPPDATA 'Programs\PixelPatch\bin'
& "$bin\pixelpatch.exe" --version
& "$bin\pixelpatch.exe" doctor
$env:Path = "$bin;$env:Path"
Get-Command pixelpatch
```

For a custom `-InstallDir`, use the full-path commands printed by the installer. If an alias or function wins, keep using the full path. Changing PATH only affects executable lookup.

If the absolute installation directory contains a semicolon (`;`), Windows would split it into multiple PATH entries. The installer still installs the executable, skips the User PATH update and prints quoted commands to run it directly. Use those commands even in a new terminal, or choose a directory without a semicolon to use PATH.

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

# 5. Launch the embedded browser studio on loopback 127.0.0.1 (supports drag-drop & Cmd/Ctrl+V paste)
pixelpatch serve --port 0
```

With `--port 0`, Studio prints the assigned port. On `pixelpatch sample` (`1200×800`), the Xiaohongshu command outputs a `1080×1440` JPEG at `76,711` bytes (`74.9 KB`); Studio and CLI outputs match byte for byte.

Use **中文** or **English** next to the Studio logo to switch languages instantly. Studio starts in Chinese for a Chinese browser language and in English otherwise. It remembers your choice in local browser storage. If storage is blocked, the switch still works for the current page. Switching preserves the original image, recipe, drafts, undo and redo history, preview, and export settings. Recipe JSON uses the same schema in both languages.

Load an image before applying a pixel crop. Studio checks each crop against the dimensions produced by the preceding steps before adding the recipe to history. If a crop falls outside the image, Studio shows the rectangle and image dimensions. You can correct the JSON draft or export the last valid preview.

When you open another image, Studio keeps the current preview available for export until the new image is ready. The new history starts with the original and includes the current recipe if it works on the new image. If a crop or resize fails, Studio uses the original with your export settings. In **History**, choose **Restore previous recipe** to put the saved recipe in the JSON editor. Adjust it or reopen a compatible image, then select **Validate & Apply JSON**.

Studio keeps numbered drafts in memory until you leave the page. Whenever an adjustment, preset, Reset, undo, redo or recipe recovery is about to replace JSON you typed but did not apply, the text is kept first as **Restore draft 1**, **Restore draft 2** and so on, and the activity log notes it. Unchanged text and text you applied are not kept again, so moving a slider does not add drafts. Use a numbered draft to return to that text. Drafts are never stored, validated or applied on their own, and tab drafts stay off unless you turn them on. **Save .json** and **Copy** always use the applied recipe. While the editor holds different text, a note below it says so and offers **Save editor text (.txt)**, which downloads the exact editor text, including unfinished, invalid, blank or empty text, as a plain `.txt` file with its own numbered name. It does not upload, validate or apply anything. Restoring a recipe or draft only changes the editor. Apply valid JSON to update the preview and history.

When you save applied recipes from sources with the same name on one page, the first gets `photo-recipe.json` for a source such as `photo.png`. Different JSON gets `photo-recipe-2.json`, then `photo-recipe-3.json`, and so on. Saving the same JSON again, including after undo or redo, reuses its suggested name. Reloading starts over. Other tabs and files already on disk can use the same names.

For a name you can recognize across tabs and reloads, open **Save .json with a recipe ID** and choose **Save applied JSON with ID**. A name such as `photo-recipe-id-3d1f568097acba01.json` uses a short fingerprint of the applied JSON. The same source name and applied JSON give the same suggestion regardless of save order. Unapplied text and the image bytes are excluded. This works offline without storing a naming history and leaves regular numbering alone. IDs can collide. Check for existing files to avoid overwriting them.

---

## Delivery Verification, Kept Outputs & Studio Workflows

### Local rules for one suggestion

Use `--local-only` to run a single `suggest` call strictly with offline rules:

```sh
pixelpatch suggest "提亮" --local-only --json
```

This call ignores `PIXELPATCH_AI_URL`, `PIXELPATCH_AI_MODEL`, and `PIXELPATCH_AI_KEY`. You can also pass the text with `--prompt`. Combining `--local-only` with `--ai-url`, `--ai-model`, or `--ai-key` stops the command before any request or file write. Later calls without the flag use the usual configuration. `apply --prompt` always uses local rules. In Studio, **Use only local rules on this page until reload** affects only the current page.

### Kept outputs, strict verification & pre-publication guards

**Batch status in the terminal** uses the input path relative to the source directory. The first label is the quality result, and the second shows delivery for this run. `[FAIL] [written] a/cover.png` means the file was written and failed an audit check. `[skipped]` keeps an existing file unchanged, `[verified]` confirms its bytes matched, and `[not written]` marks a processing failure. A strict batch that rolls back or a quality gate that withholds outputs marks affected items `[not published]`. The terminal lists every processing error on stderr. With `--json`, see `items[].error` on stdout.

**Kept outputs on ordinary resume (`kept_unverified`)**. When you omit `--overwrite`, ordinary resume keeps existing outputs unchanged and audits them as found without comparing them against the current recipe. A passing audit does not prove those kept files match the current recipe or inputs—the terminal summary explicitly notes that kept files were not compared rather than pointing you to `--overwrite`. To check whether existing files match the current recipe, use `--verify-existing`; to regenerate everything from scratch, use a fresh `--output-dir` or `--overwrite`.

**Verify existing exports (`--verify-existing`)**. Run `batch --verify-existing` when inputs or settings may have changed. PixelPatch renders each current input with the resolved recipe, format, JPEG quality, and byte budget, then compares existing outputs byte for byte. A match confirms the current result only (different inputs or recipes can produce identical bytes). Verification costs a full render per image, including encoding and any size retries. Matches count as skipped and JSON reports their number in `verified_existing`. Missing outputs are published on success. If every existing image matches and no new images are written, PixelPatch can still publish requested attachments (`--audit-report` and/or `--contact-sheet`) and reports `No new images written · Attachments written: ...` while listing each path once. When retrying after attachments were already written, keep the existing image files and provide fresh paths for any occupied `--contact-sheet` or `--audit-report` options (for example `--contact-sheet retry.png --audit-report retry.json`). `--verify-existing` conflicts with `--overwrite`. By default, quality gates run after publication.

**Partial publication warning & `--fail-on-incomplete-publish`**. Before staging, the CLI warns on stderr if an image destination directory contains a validated transaction that reached publication (applies to `--json`, ordinary resume, and `--overwrite`). A directory may mix old and new images, and skipping existing files does not verify them. Add `--fail-on-incomplete-publish` to `batch` (including with `--overwrite` or `--verify-existing`) to exit `1` before staging images, filling gaps, replacing files, or writing sheets and reports. With `--json`, this refusal prints one object on stdout, such as `{"error":"incomplete_publish","transaction_paths":["/work/out/.pixelpatch-ABC123"],"published":false}`, with recovery guidance on stderr. This check inspects the destination at preflight only and cannot prevent later changes by other writers.

**Gate before publication (`--gate-before-publish`)**. Both `batch` and `export-pack` support `--gate-before-publish` together with `--fail-on warn` or `--fail-on fail`. By default, `--fail-on` evaluates quality after publication, so exit `1` can follow replacement of existing files or in-place originals. With `--gate-before-publish`, the audit runs before commit: if any item or variant reaches the threshold (`warn` stops on warnings or failures; `fail` stops only on failures; skipped batch images can also trigger the gate), the entire batch or export pack is withheld—including images/variants, contact sheets, and audit reports—even when `--overwrite` is set. On refusal, `--json` reports `"error":"quality_gate"`, `"published":false`, and `not_published` (plus `succeeded: 0` for `batch` or `total_output_bytes: 0` for `export-pack`), while retaining per-item audit findings.

**Find the cause of a failed verification & `--issues-only`**. When `--verify-existing` aborts, stderr lists each direct cause once, the file list marks direct causes `[cause]` and discarded images `[ROLLBACK]`, and the audit heading reads `Quality of verified outputs` (counting only verified files). The final error line reports both counts and names the first cause with its output path, or up to three input paths followed by `(+N more)`. Fix every cause before rerunning.

To hide passing and rolled-back rows in the terminal without changing processing, files, or audit reports, add `--issues-only` (conflicts with `--json`):

```sh
pixelpatch batch -i input -o out --recursive --verify-existing --issues-only
```

In `--json` output, `failed` still includes rolled-back items; read `verification_abort.errors` and `verification_abort.rolled_back` instead. From a saved `result.json`, print only direct causes offline:

```sh
python3 -c 'import json,sys; [print(i["input"], "->", i["error"]) for i in json.load(open(sys.argv[1])).get("items", []) if i.get("verification_status") == "error"]' result.json
```

**Recover by cause**:

- **Processing error** (such as `not a recognized image`): the source or recipe is at fault, so a new output directory fails the same way. Repair, convert, or move the file. Run read-only `audit` to list unreadable sources without writing files or running the recipe.
- **Output mismatch** (`output bytes differ`): keep the old album and rerun the same recipe and encoding options into a fresh `--output-dir` with fresh paths for any requested report and contact sheet. Verification compares the entire encoded file even when sizes match; compare the new exports with the old files before choosing which to keep.
- **Both**: fix the sources first, then rerun once into a new output directory.

In the retry example below, `--resize 61x47 --fit exact --format png` stands in for your original recipe and encoding options:

```sh
pixelpatch audit --input input --recursive --allow-metadata
pixelpatch batch -i input -o fresh --recursive --resize 61x47 --fit exact --format png --verify-existing --audit-report fresh-report.json --contact-sheet fresh-sheet.png
```

### Offline delivery verification (`--include-delivery` & `verify-delivery`)

**Sender side**: add `--include-delivery` to a `batch` run that writes `--audit-report`. Use a new, empty output directory that no other run has written to, because the recipient checks only files listed in this report and anything else in the folder would ship unverified. Write the report outside the output directory so it travels separately from the images:

```sh
pixelpatch batch -i ./input -o ./delivery-out --recursive --preset clean-product --audit-profile ecommerce --audit-report ./delivery.json --include-delivery
```

Each entry gains `delivery` (`written`, `kept_unverified`, `verified` or `not_written`), `output_relative_path` (the `/`-separated path under `--output-dir`, or `null` when nothing was written or the path cannot be represented exactly) and `sha256` (the encoded bytes, or `null` when unreadable or not written). The report also has top-level `delivery_counts`. `item.status` and `overall_status` still describe quality only. For a `kept_unverified` file, `sha256` describes the existing file as found, not the current recipe.

**Hand-off**: send the whole `./delivery-out` directory with its subdirectories unchanged, for example as one archive. Send `delivery.json` through a channel the recipient trusts, separately from the images. The recipient checks the report they trust, not a copy that arrived inside the delivery.

**Recipient side (read-only, offline)**: unpack the delivery into `./received` so that `./received` holds what was `./delivery-out`, with the same subdirectories, and place the trusted report at `./delivery.json`:

```sh
pixelpatch verify-delivery --report ./delivery.json --root ./received --issues-only
```

Leave out `--issues-only` to list every file, or use `--json` for scripts. Byte checks and quality are separate: in an `ecommerce` run on 128×128 inputs, both images fail the size rules and still match byte for byte, so the command exits `0` and reports the failed quality counts. Read the report's quality findings before accepting the delivery.

Verification rules and exit codes:
- **Scope**: checks only the files listed in the trusted report using `output_relative_path` (never the input `id`), in read-only mode. Extra files in `--root` are ignored.
- **Safety**: symlinks, special files, and path traversal are rejected. `not_written` items and entries lacking usable path/hash evidence (`no_basis`) cannot pass.
- **Meaning of a match**: exit `0` means every listed file's bytes matched the trusted report—even if the report contains quality warnings or failures. A match does not prove quality, recipe, or origin, and matching `kept_unverified` files may predate the sender's current recipe.
- **Exit codes**: `0` = all listed bytes matched; `1` = at least one listed item could not be confirmed (`mismatch`, `missing`, `unreadable`, `unsafe_path`, `no_basis`, or `not_written`); `2` = invalid report or root directory, including older audit reports lacking delivery fields, output paths, or SHA-256 (ask the sender for a fresh report generated with `batch --include-delivery --audit-report NEW_REPORT.json`).
- **`--issues-only`** (conflicts with `--json`): groups unconfirmed entries by recommended action (resend missing/different files, check local access/path safety, request usable evidence, or produce unwritten images) and summarizes reported quality and `kept_unverified` counts without changing verification logic, counts, or exit codes.

### Tab drafts

**Optional tab drafts** are off by default. In **History → Recipe JSON**, choose **Enable tab drafts** to save the current editor text and subsequent changes in this tab's `sessionStorage`. This includes invalid JSON, whitespace, and empty text. Draft saving makes no network requests and stores no image data, AI credentials, file paths, or history from elsewhere in Studio. Anything you type into the editor is included, so keep secrets out of it.

Use **Load text (.txt)** beside **Validate & Apply JSON** to reopen a UTF-8 draft in an already open Studio page, even offline. It only replaces the editor text. Empty files, spaces, unfinished JSON, and line breaks are accepted. The editor uses LF for line endings. If the file cannot be read as UTF-8, keep the original and export it as UTF-8 in a text editor. Displaced unapplied text is available under **Restore draft** until you leave the page. Loading respects your current tab draft setting, including paused saving. **Load .json** validates and applies a recipe immediately. To apply a TXT draft, reconnect to the local server and choose **Validate & Apply JSON**.

After a reload at the same Studio address, saving pauses. Choose **Restore & resume saving** to load the text into the editor and resume saving. Studio keeps displaced edits as numbered drafts on the current page. **Clear draft** discards the stored copy and leaves the editor intact. **Turn off & clear** stops saving and removes the copy. If storage is blocked, full, or damaged, Studio shows a warning and you can keep editing. If saving stops, reloading may lose your edits or restore an older copy. Choose **Save editor text (.txt)** and check the file on disk before reloading, or select the text in the editor and copy it manually. The **Copy** button copies only the applied recipe. Save recipes to disk for long-term use. Browsers normally clear tab storage on close but may restore it with a browser session.

### Working through batches & export packs in Studio

**Complete Export Pack ZIP**: after generating a single-image export pack in Studio, choose **Download complete export pack ZIP**. One offline request bundles all generated variants (including audit failures and filtered items), the audit JSON, and the contact sheet when available. The suggested filename and top-level ZIP folder distinguish the template, page, and generation; repeating a download of the same result keeps its name. The 64 MiB limit includes filenames and ZIP headers—above that limit, download individual variants, audit JSON, and the contact sheet separately.

**Multi-file queue & Standalone File Audit**: in **Local Multi-File Batch** or **Standalone File Audit**, open **Review files** to inspect the selection in order. Each row shows the original position, name, and size. Removing a queued file brings in the next waiting file; restore puts a file back in its original position.

In **Standalone File Audit**, **Download Audit JSON** saves the standard report, while **Audit JSON with positions** saves one file containing the full `report`, the one-based `batch_number`, and `original_positions` (aligned with `report.items`, including unreadable files). Manually queuing the next batch increments the number and adds a suffix such as `-run-2` to both suggested filenames. Both names also end with this page's 12-character id and the count of successful audits on the page (for example `pixelpatch-audit-report-run-2-1a2b3c4d5e6f-3.json` and `pixelpatch-audit-positions-run-2-1a2b3c4d5e6f-3.json`), so results from other tabs, reloads, new selections, and reruns stay distinct while plain and positioned files from one result share the same ending. After four audit downloads within two seconds, a tip below the buttons asks you to check your browser downloads and wait before retrying any missing file.

**Extension mismatch**: standalone `audit`, `/api/audit`, and **Standalone File Audit** add an `extension_mismatch` warning when a readable file decodes as a different supported format than its own name says (for example a PNG named `b.jpg` or a symlink `c.webp` pointing to a PNG). Only `png`, `jpg`/`jpeg`, `webp`, `bmp`, and `gif` are compared (case-insensitive). PixelPatch never renames or rewrites the file; default exit status is unchanged and `--fail-on warn` exits `1`.

**Batch ZIPs, filters & disconnect recovery**: each Studio batch run takes up to 24 files. Choose **Download complete batch ZIP** to bundle all successful images, the audit JSON, and the contact sheet when available into one offline archive (up to 64 MiB total including filenames and ZIP headers; if every image failed, it contains only the audit JSON). Or choose **Download current batch ZIP** for image-only archives (automatically split into independent 64 MiB parts in original order, listing images over 64 MiB individually). Studio builds ZIPs offline from existing output bytes using flat UTF-8 filenames prefixed with original selection positions.

Each batch result card shows one status (**Not generated** or the audit result), and on-screen quality counts cover generated images only (downloaded audit JSON still lists processing failures). Use the **Not generated** filter to focus on files to fix, and **Show all** to return; filters never affect ZIPs or downloads. A new selection, the next batch, or a single-file retry resets the filter to **All**, while rerunning the same batch (or restoring previous results after a lost connection) preserves your active filter.

Check your browser's downloads before clicking **Queue next batch and clear results**. If the server connection fails or a successful response is interrupted during a rerun, **Local Multi-File Batch** and **Standalone File Audit** let you download the previous completed result offline for the same files and effective settings. Each queue keeps at most one completed result in page memory. Changing an effective setting while idle hides that result and disables its downloads. An invalid entry, such as 0 or a decimal, keeps a shown result because the last submitted value stays in effect, but never brings back a hidden one. Changing every field back to its original valid value on the same page restores the result. Changing the files, a run that ends other than in the connection failure above, changing a setting while a run is in progress, selecting a retry, queuing the next batch, or an HTTP error such as 413 clears it, and changing the settings back afterwards does not restore it. The 128 MiB limit covers the entire multipart request, including filenames, fields, and boundaries.

![Studio showing the 25th file waiting after 24 queued files](docs/studio-batch-queue-en.png)

---

## Before / After: Real Rust Outputs

Every **After** image below is the **unmodified output of `./target/release/pixelpatch apply --preset <id>`** (`v0.6.0`) on deterministic, zero-copyright studio fixtures (reproducible via [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs))—zero manual retouching:

![Real deterministic before and after outputs from PixelPatch v0.6.0 for clean-product, marketplace-square, document-scan, and social-avatar presets](docs/presets-before-after.png)

| Preset | What It Does | Dimensions | Size Delta | Rust Time | CLI Command |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | Auto-level, +0.16 EV lift, crisp micro-contrast & sharpen | `1200×800` | `1203.8 KB → 2376.3 KB` | **57.7 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | Tonal cleanup + centered `1080×1080` `#FFFFFF` 8% white pad (no edge crop) | `1200×800 → 1080×1080` | `1187.3 KB → 1107.4 KB` (`-6.7%`) | **62.4 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% auto-level snap, Rec. 709 monochrome, high contrast & sharpen | `1200×800` | `571.6 KB → 705.2 KB` | **52.6 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 center crop, Lanczos3 resize to `512×512`, subtle tonal polish | `1200×800 → 512×512` | `1180.9 KB → 566.7 KB` (`-52.0%`) | **21.0 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

Ready-to-run JSON recipes live in [`examples/clean-product.json`](examples/clean-product.json), [`examples/marketplace-square.json`](examples/marketplace-square.json), [`examples/document-scan.json`](examples/document-scan.json), and [`examples/social-avatar.json`](examples/social-avatar.json).

---

## Mobile Studio, Target-KB Compression & Delivery Quality Audit

The embedded web studio adapts cleanly to `390px` mobile viewports and shares the exact same Rust engine as the CLI—covering split compare, `3:4` Xiaohongshu cover framing with `--target-kb` compression (`407.4 KB`, `-66.2%` under the `500 KB` budget), multi-size export packs, pure-Rust contact sheets, and `PASS`/`WARN`/`FAIL` quality audit gates:

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.6.0 390px mobile studio showing before/after split comparison of a rangefinder camera padded into a white square" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-xhs-targetkb.png" alt="PixelPatch v0.6.0 390px mobile studio showing 3:4 Xiaohongshu cover before/after split compressed to 407.4 KB (-66.2%) under the 500 KB budget" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.6.0 390px mobile studio dark mode showing export pack contact sheet and PASS/FAIL quality audit cards" width="265" />
</p>

<details>
<summary><strong>View full 1440px Desktop Export Pack &amp; Audit view</strong></summary>

<br />

![PixelPatch v0.6.0 desktop Export Pack and Quality Audit view showing 3 e-commerce deliverables, pure-Rust contact sheet, and PASS/FAIL byte-budget checks](docs/studio-batch-screenshot.png)

</details>

---

## Capability Matrix (`v0.6.0`)

| Workflow | CLI (`pixelpatch`) | Local Web Studio (`pixelpatch serve`) | Determinism & Safety |
| --- | --- | --- | --- |
| **Non-destructive recipes** | `--recipe` / `--preset` / `--prompt` (strictly mutually exclusive) + `--save-recipe` | Undo/Redo (`⌘Z`/`⌘⇧Z`), clickable history timeline, Save/Load `.json`, recipe IDs, opt-in tab drafts & `.txt` drafts | Versioned JSON schema (`version: 1`), Rust-validated |
| **Target-KB compression** | `--target-kb <KB>` on `apply` & `batch` (or auto-suggested via `--prompt`) | **Target Max Size (KB)** + JPEG quality controls; `target_kb` on `/api/process` & `/api/batch` | Pure-Rust JPEG quality binary search + proportional downscale fallback |
| **EXIF auto-orientation & strip** | Automatic EXIF orientation rotation on decode; strips EXIF/GPS/IPTC/PNG chunks by default | Automatic on every upload/paste; visible in telemetry (`METADATA: Stripped`) | Phone photos stay upright while private EXIF tags are removed |
| **Aspect crops & framing** | `--center-crop` (`1:1`, `3:4`, `4:5`, `4:3`, `3:2`, `2:3`, `16:9`, `9:16`), `--crop`, `--pad-square` | Aspect Crop selector (`3:4 Xiaohongshu`, `9:16 Vertical`, `3:2`, `2:3`, etc.) & white square pad | Alpha-safe RGBA transforms; unsupported extensions fail explicitly |
| **Multi-size export packs** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` + `--gate-before-publish` | Full-width **Export Pack & Audit** surface with individual downloads & **Download complete export pack ZIP** | Applies base recipe once; optional pre-publication quality gate |
| **Delivery quality audit gates** | `audit -i ./dist --profile ecommerce --report ./audit.json --fail-on fail` (`--profile balanced\|ecommerce\|web-delivery\|strict`, `--fail-on warn\|fail`); `batch` & `export-pack` with `--audit-profile`, `--max-kb`, `--audit-report`, `--fail-on`, `--gate-before-publish`; `--issues-only` on `batch` only | Live `PASS`/`WARN`/`FAIL` review cards, **Not generated** / attention filters, positioned Audit JSON & `extension_mismatch` warnings | Pure-Rust upscale, byte-budget, min-dim, alpha, clipping & EXIF/XMP/PNG chunk checks |
| **Offline delivery verification** | Sender: `batch --include-delivery --audit-report <report>`. Recipient: `verify-delivery --report <report> --root <dir>` with `--issues-only` **or** `--json` (not both) | Not available in Studio. Studio ZIPs and audit JSON have no delivery paths or SHA-256, so use the CLI report | Read-only byte-for-byte SHA-256 check on listed files; rejects symlinks & traversal |
| **Visual contact sheets** | `contact-sheet` and `--contact-sheet` on `batch` & `export-pack` | Rendered live & downloadable as PNG (or inside complete ZIPs) | Pure-Rust grid layout, zero external fonts or network calls |
| **Fast input & batching** | `batch -i ... -o ... [--recursive] [--verify-existing] [--fail-on-incomplete-publish] [--target-kb <KB>]` | Drag-drop, file picker, global **`⌘V` / `Ctrl+V` clipboard paste**, multi-file batch (≤24/run), complete/split offline ZIPs | Atomic writes, strict byte verification & disconnect recovery |
| **Offline EN/中文 intent parser** | `suggest "..." [--local-only] --json` / `suggest --prompt "..." --json` | Top `⌘K` intent bar with `SUGGESTED · UNAPPLIED` review, local-rules switch & honest `unsupported_hints` banner | 100% offline rules by default; an optional OpenAI/Ollama endpoint receives only the prompt text and optional dimensions |

### CLI & API Quick Reference (`v0.6.0`)

```sh
# Target-KB compression on single file or recursive batch folder
pixelpatch apply -i raw.jpg -o ready.jpg --preset clean-product --target-kb 300 --overwrite
pixelpatch batch --input-dir ./raw --output-dir ./dist --preset clean-product --format jpeg --target-kb 500 --audit-profile web-delivery --fail-on fail --gate-before-publish

# Aspect crops (1:1, 3:4, 4:5, 4:3, 3:2, 2:3, 16:9, 9:16) & white padded square
pixelpatch apply -i photo.jpg -o cover.jpg --center-crop 3:4 --target-kb 500
pixelpatch apply -i photo.png -o mkt.png --pad-square 1080 --pad-percent 8

# Sender: use a new, empty output folder (not ./dist from the examples above) and keep the report outside it.
# Send ./handoff-out with its subfolders intact, and send handoff-report.json over a separate trusted channel.
pixelpatch batch -i ./raw -o ./handoff-out --recursive --preset clean-product --audit-report ./handoff-report.json --include-delivery
# Recipient: unpack into ./received with the same subfolders, then check it against the trusted report
pixelpatch verify-delivery --report ./handoff-report.json --root ./received --issues-only
```

<details>
<summary><strong>Behavior guarantees, edge cases &amp; Local Studio HTTP API (<code>127.0.0.1</code>)</strong></summary>

- **Prompt & dimension rules**: `suggest` accepts text positionally or via `--prompt`; use `--prompt` with `apply`, `batch`, and `export-pack`. `--recipe`, `--preset`, and `--prompt` are strictly mutually exclusive. Xiaohongshu `3:4` defaults to `1080×1440` and Douyin `9:16` to `1080×1920` (explicit dimensions take precedence, e.g. `小红书封面 3:4 宽720`).
- **Hard size budgets**: `--target-kb` and `--max-kb` count 1 KB as 1,024 bytes. `500k`, `0.5MB`, and `1.5 MB` map to `500`, `512`, and `1536` KB. A size budget is a hard cap—processing fails if it cannot be met. `--save-recipe` stores pixel operations only (not `--target-kb`), so pass `--target-kb` again when reusing a saved recipe.
- **Batch resume** requires omitting `--overwrite` to skip existing images. PixelPatch reads the current source and existing output to check file growth and content scale for `--fail-on` gates. If either image cannot be read or decoded, the audit marks the item as failed and the batch still counts it as skipped. In-place batches require `--overwrite` and discard all staged changes if any image fails to process. A batch exporting elsewhere can still write successful items and report individual failures.
- **Source directory lock**. On Unix and Windows, `batch`, `apply` and `export-pack` take nonblocking source directory locks. Readers can share a lock. In-place batches and `apply --overwrite` require exclusive access. Run `apply --overwrite` jobs for the same source directory one at a time, even for new files in separate destinations. Windows uses the volume and directory file ID to coordinate local processes and rejects read-only destinations before staging. Avoid concurrent changes from other machines or tools.
- **Active or unfinished transaction**. PixelPatch stages outputs before publishing files by atomic rename. Overwrites require hard links on the destination filesystem. A failed rename triggers a rollback attempt. Scans skip validated transaction data. A valid `preparing` marker can remain after an interruption. Possible partial publication blocks processing of the affected source directory even when exporting elsewhere.
- **Retry after a lock or transaction error**. First wait for all writers to exit. If they exited normally, the transaction directory is gone and you have checked the originals and destinations, retry only the failed items. If a writer exited abnormally, files differ from expectations or a transaction remains, stop and preserve the originals, outputs and entire directory in place.
- **Manual recovery**. Consider restoring affected files only after confirming an interruption and verifying trusted backups against the originals and outputs. Keep the transaction directory intact. The `old/` directory may be absent or empty. Matching names, empty reservations and hard links cannot establish backup provenance. A bad marker or an unmarked `.pixelpatch-XXXXXX` directory with both `new/` and `old/` and files in either stops the scan. If it contains user photos or its origin is uncertain, preserve it and verify the file list separately.
- **Existing destination**. Choose a new path. Waiting will not free the name. Use `--overwrite` only after checking the destination and confirming you intend to replace it.
- **CLI output safety**: Before publishing any file, PixelPatch checks inputs (including recipe files), images, skipped batch items, variants, sheets and reports for path aliases and hard links. For new names, exclusive reservations in temporary directories detect aliases using the actual destination filesystem. A collision stops the command before any output is published. The same destination rules apply to `sample`, `suggest -o`, `--save-recipe`, `--report` and `--audit-report`. Only `apply` and `batch` can edit their own images in place. For a batch resume, choose fresh report and sheet paths to keep skipping existing images. A quality gate can still return a nonzero status after writing valid outputs. If two in-place inputs share a file, the error names both paths. Use a separate output directory or back up both paths and verify independent copies before retrying in place.
- **Directory links**: `batch`, `audit` and `contact-sheet` skip file and directory symlinks inside a scanned folder. An explicitly supplied input path may be a symlink. Output filenames cannot be symlinks. Batch and export-pack reject linked subdirectories below the chosen output root. Keep the directory tree stable while running a command.
- **Strict validation**: Phone JPEG EXIF orientation (`1–8`) is auto-rotated on decode. Wholly unsupported edits fail at execution (`suggest` returns `unsupported_hints`). Conflicting formats/extensions, overlapping image/recipe paths, batch writes into the input dir without `--overwrite`, and recursive output subdirectories inside the input tree are rejected explicitly.
- **Local Studio HTTP API (`127.0.0.1`)**:
  - `POST /api/suggest` → returns `recipe`, `status: "suggested_not_applied"`, `confidence`, `rationale`, `suggested_target_kb`, `suggested_format`, and `unsupported_hints` when applicable.
  - `POST /api/process` & `POST /api/batch` → accept multipart `target_kb` (`1..=50000`), `quality` (`1..=100`), `format` (`png|jpeg|webp`), and strict `recipe` JSON (unknown or misspelled keys like `"radus"` are rejected).
  - All `POST /api/*` requests must come from the Studio page itself or a client without an `Origin` header (`curl`, scripts); any other origin—including another `127.0.0.1` port—gets HTTP `403`.

</details>

<details>
<summary><strong>Every CLI flag</strong> (same as <code>pixelpatch &lt;command&gt; --help</code>)</summary>

- **Edit flags** (`apply`, `batch`, `export-pack`): `--exposure` (EV, -4..4), `--brightness` (-1..1), `--contrast` (-1..1), `--saturation` (-1..2), `--temperature` (-1 cool..1 warm), `--sharpen` (0..3) with `--sharpen-radius` (0.5..5, default 1.1), `--grayscale`, `--auto-level [clip %]` (default 1.0), `--resize WxH` or a single max side with `--fit contain|cover|exact`, `--crop X,Y,W,H`, `--center-crop W:H`, `--pad-square SIZE` with `--pad-percent` (0..35, default 8), `--keep-metadata`.
- **Output**: `--format png|jpeg|webp`, `--quality` (JPEG 1..100, default 90), `--target-kb` (`apply`, `batch`), `--overwrite`, `--save-recipe` (`apply`), `--json`.
- **Audit gates & guards** (`batch`, `export-pack`): `--audit-profile`, `--max-kb`, `--min-width`, `--min-height`, `--max-upscale` (e.g. `1.0` forbids upscaling), `--require-alpha` (fail when a transparent source is flattened), `--audit-report`, `--fail-on warn|fail`, `--gate-before-publish` (withhold all outputs before commit when the threshold is reached). `batch` also supports `--verify-existing`, `--fail-on-incomplete-publish`, `--include-delivery` (requires `--audit-report`), and `--issues-only` (conflicts with `--json`). Standalone `audit` uses `--profile`, `--report`, `--recursive`, `--allow-metadata` (do not fail images that still carry metadata), and the same size and dimension flags.
- **`verify-delivery`**: `--report <FILE>` (trusted `batch --include-delivery --audit-report`), `--root <DIR>`, `--issues-only` (conflicts with `--json`), `--json`.
- **`contact-sheet`**: `--columns` (1..8, default 4), `--tile-size` (64..1024 px, default 260). Sheets are always PNG, so the output path must end in `.png`. CLI `contact-sheet` and `batch --contact-sheet` render up to 256 tiles per sheet (including skipped outputs on batch resume) and print a note if more files exist.
- **`suggest`**: `--local-only` (ignores `PIXELPATCH_AI_*`; conflicts with `--ai-url`, `--ai-model`, `--ai-key`), `--ai-url`, `--ai-model`, `--ai-key` (or `PIXELPATCH_AI_URL`, `PIXELPATCH_AI_MODEL`, `PIXELPATCH_AI_KEY`) for an optional endpoint that receives only the prompt text and optional dimensions; `-o/--output` saves the recipe.
- **`version` & `doctor`**: `--json` prints machine-readable `version`, `build_commit`, `build_tracked_dirty`, and `capabilities`; `doctor` also reports `PATH` resolution and shadowing warnings without executing competing binaries.
- **`serve`**: `--host` (default `127.0.0.1`), `-p/--port` (default 7860, `0` picks a free port).

</details>

---

## Measured Performance

Measured directly with [`scripts/benchmark.py`](scripts/benchmark.py) against `./target/release/pixelpatch` (`v0.6.0`, compiled with `cargo build --release --locked`, `lto = "thin"`, `strip = true`) on **Apple Silicon (`Darwin arm64`)**, **`rustc 1.101.0`**:

- **Local binary size** is **6.49 MiB** (6,807,312 bytes), measured on the executable built above.
- **Methodology**: 1 warmup run + **median of 5 runs** per workload against deterministic PNGs from `pixelpatch sample`. Wall time includes full process startup, PNG decode, pixel pipeline, SSIM+PSNR metrics, audit checks, and encode; Peak RSS is measured via `/usr/bin/time -l` (`maximum resident set size`). Internal time is the median of `total_duration_ms` in the reports. Standalone audit has no such field.

| Workload | Input → Output | Output Size | Median Wall Time | Median Internal Time | Peak RSS Memory |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **43.99 ms** | **22.60 ms** | **11.6 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **138.03 ms** | **118.01 ms** | **37.6 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` white PNG | `401.1 KB → 202.0 KB` (`-49.6%`) | **138.24 ms** | **117.43 ms** | **57.3 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` mono PNG | `401.1 KB → 414.2 KB` | **147.84 ms** | **116.33 ms** | **37.5 MiB** |
| `social-avatar` | `1920×1080` → `512×512` PNG | `401.1 KB → 106.9 KB` (`-73.3%`) | **52.36 ms** | **30.22 ms** | **37.2 MiB** |
| `export-pack` + `audit` + sheet | `1920×1080` → 3 sizes + contact sheet + JSON | `ecommerce-pack` + `ecommerce` gate | **456.45 ms** | **399.09 ms** | **106.9 MiB** |
| `audit` (standalone) | 3-file folder → JSON quality report | Read-only (no re-encode) | **9.26 ms** | — | **9.0 MiB** |

Reproduce on your machine:

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## Privacy & Security Boundary

- **No external image uploads**: Every decode, EXIF auto-rotation, transform, target-KB compression, audit check, and encode runs in Rust memory on the machine running PixelPatch. Studio sends images over HTTP only to the `pixelpatch serve` process. It binds to `127.0.0.1` by default; if you pass a non-loopback `--host`, images travel to that address and the `Host` check is off. On a loopback binding it rejects external `Host` headers (DNS rebinding guard). It keeps zero server-side state, rejects cross-origin `POST /api/*` writes with HTTP `403` (CSRF guard), and queues heavy image jobs (max 2 concurrent) to cap peak memory.
- **Metadata** is stripped by default. `--keep-metadata` preserves it on unchanged, same-format pass-through; re-encoding strips it and emits a warning.
- **Optional text-only AI endpoint**: If you configure `PIXELPATCH_AI_URL` (or the Studio **AI** drawer) for Ollama or an OpenAI-compatible API, PixelPatch sends **only your text prompt and optional `WxH` dimensions** to that endpoint, never image bytes, and automatically falls back to offline rules on failure.
- **Checksum-verified releases**: Every release publishes per-archive `.sha256` files and a combined `checksums.txt`.

## Supported Platforms & Known Limitations

- **Prebuilt Release targets**: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` (unsigned community binaries verified via SHA-256; or build from source via `cargo install`).
- **Inputs**: PNG, JPEG, WebP, BMP, and GIF. HEIC/HEIF and AVIF (iPhone defaults) fail with conversion instructions (`batch` counts them as failed rather than silently skipping). Images above 200 MP are rejected before decode to protect memory.
- **Lossless WebP & animation**: Pure-Rust `image-webp` lossless export keeps builds C-toolchain-free. Re-encoding animated inputs processes the first frame with a warning. Web `/api/batch` and `/api/audit` cap at 24 files/run (use CLI for large folders).
- **Honest non-generative scope (`unsupported_hints`)**: No AI portrait matting, ID-photo background replacement, diffusion synthesis, layer stacks, or PSD editing. Asking for `证件照换蓝底` explicitly returns `unsupported_hints` and disables Apply rather than faking an edit:

![PixelPatch v0.6.0 Studio showing honest unsupported_hints notice when prompted for blue ID photo background replacement, leaving pixels untouched](docs/studio-unsupported-hint.png)

---

## FAQ

<details>
<summary><strong>Does PixelPatch send my images to any AI or cloud server?</strong></summary>

No. The CLI processes images without network requests. Studio sends images only to the `pixelpatch serve` process, which listens on loopback `127.0.0.1` by default. If you bind it to another address with `--host`, images travel to that machine. If you opt in to `PIXELPATCH_AI_URL` (such as local Ollama or an OpenAI-compatible model), only your text prompt and optional pixel dimensions are sent to draft a recipe, never image bytes.

</details>

<details>
<summary><strong>Does it support AI background removal, ID-photo color swap, or Photoshop layers?</strong></summary>

No. PixelPatch is intentionally a fast, deterministic, CPU-only Rust pipeline for tonal repair, resizing, white-padded marketplace framing (`pad_square`), document scan cleanup, `--target-kb` compression, EXIF auto-orientation & stripping, multi-size export packs, and CI quality gates. Keeping multi-GB model weights out is why the entire CLI + Web Studio fits in 6.49 MiB in a local macOS arm64 build and runs in milliseconds—and asking for `证件照换蓝底` returns an explicit `unsupported_hints` notice instead of faking results.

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

Not yet—GitHub Release binaries are currently unsigned community builds verified with SHA-256 checksums (`checksums.txt`). If you prefer building from audited source, run `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.6.0 --locked`.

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
