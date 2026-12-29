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

**Fix product photos, document scans, and social covers in milliseconds without generative AI hallucinating your labels or uploading a single byte—one 6.06 MiB local Rust binary (macOS arm64 build) with CLI + embedded browser Studio.**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#license)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#supported-platforms--known-limitations)
[![Zero Upload](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#privacy--security-boundary)

**[Website](https://wnzai.github.io/pixelpatch/)** · **[Why Not Generative AI?](#why-not-generative-ai-image-editors)** · **[30-Second Quickstart](#30-second-quickstart)** · **[Before / After Wall](#before--after-real-rust-outputs)** · **[Benchmarks](#measured-performance)** · **[FAQ](#faq)** · **[简体中文](README.zh-CN.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.5.1 local web studio running on 127.0.0.1 with before/after split comparison, applied EN/中文 recipe history, and live versioned JSON pipeline" src="docs/mac-studio-light.png" width="100%" />
</picture>

*Real headless capture of `pixelpatch serve` (`v0.5.1`, 1440px desktop, auto-switches with GitHub light/dark theme): interactive before/after split compare, offline EN/中文 recipe pipeline, non-destructive Undo/Redo history, and live `version: 1` JSON.*

> **6.06 MiB macOS arm64 local build** · **0 bytes uploaded** · **Bit-identical JSON recipes** · **Target-KB compression (`--target-kb`)** · **EXIF auto-orientation + strip** · **⌘V clipboard paste** · **Multi-size export packs, contact sheets & CI quality audit gates**

### What's new in v0.5.1

- **Batch resume** now checks skipped outputs for the same `size_growth` warning as newly written files. An output above 64 KiB and more than twice the source size without upscaling triggers the warning. `--fail-on warn` exits with status 1 even when every output already exists.
- The audit reads the source as it exists at resume time and uses the current recipe to estimate content scale. Changed inputs or settings can change the result. To regenerate outputs after edits, use a fresh directory or `--overwrite`.
- **Installer coverage** adds public Linux and Windows install and upgrade tests in CI. The installer scripts are unchanged.

---

## Why Not Generative AI Image Editors?

Most everyday image prep—brightening a dim product shot, padding to a `1080×1080` white marketplace square, cleaning up a document photo, or compressing a `3:4` cover under `500 KB`—gets **worse** when you hand pixels to a diffusion model.

| Everyday Requirement | Generative AI Editors | PixelPatch (Pure Rust Engine) |
| --- | --- | --- |
| **Product text & logo fidelity** | Re-paints labels, warps typography, hallucinates edges | **Deterministic pixel math** — never invents or garbles a single pixel |
| **Privacy & uploads** | Uploads raw assets to cloud GPUs & third-party servers | **0 bytes uploaded** — 100% local `127.0.0.1` memory, strips EXIF/GPS by default |
| **Footprint & speed** | Multi-GB model weights, GPU/VRAM, seconds per image | **6.06 MiB single binary** (macOS arm64), CPU-only, runs in milliseconds |
| **Batch reproducibility** | Random drift on every run; fragile in scripts & CI | **Bit-identical `version: 1` JSON recipes** — same input + recipe = same SHA-256 |

---

## Live Studio Workflow (⌘V Paste → Natural Language → Apply → Export)

Paste an image with `⌘V` (or drag & drop) into `pixelpatch serve`, type your intent in Chinese or English (e.g. `去灰提亮，做成电商白底方图`), review the explicit `SUGGESTED · UNAPPLIED` no-crop `pad_square` recipe, apply it in Rust, scrub the split slider, and export—with zero bytes leaving `127.0.0.1`:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/studio-demo-dark.webp" />
  <source media="(prefers-color-scheme: light)" srcset="docs/studio-demo.webp" />
  <img alt="Real PixelPatch v0.5.1 studio workflow: paste via Cmd+V, enter Chinese intent to dehaze and create a white-padded marketplace square without cropping, review suggestion, apply deterministically in Rust, compare split, and export" src="docs/studio-demo.webp" width="100%" />
</picture>

---

## 30-Second Quickstart

### 1. Install

The installers default to the latest release. Cargo builds the tagged `v0.5.1` release. It supports ordinary batch resume, standard audit JSON and numbered drafts for the current page. Build the [fixed preview features](#try-fixed-preview-features), including the complete batch ZIP, separately.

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
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.5.1 --locked
```

**Upgrading** requires closing running PixelPatch processes and rerunning the installer for your platform. For Cargo, append `--force` to the command above. Run `pixelpatch --version` to see the version number. You can reuse saved `version: 1` JSON recipes directly.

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

# 5. Launch the embedded zero-upload browser studio on localhost (supports drag-drop & Cmd/Ctrl+V paste)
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

## Try fixed preview features

The `v0.5.1` release and the fixed preview below both report `0.5.1`. The release lacks **Download complete batch ZIP**. The fixed preview at `fb46aa3ac531c3dfb7cf41885e61c45253c94a0d` includes the complete batch ZIP, local-only suggestions and pre-publication guards.

On macOS or Linux, install Git and Rust 1.88+ and run the entire block below from any directory. If you are in an older preview directory, stop its server with Ctrl+C first. Each run checks out the pinned commit in a new temporary directory and runs its binary, keeping your installation and old preview intact. After you stop the server, your shell stays in the new source directory.

```sh
work=$(mktemp -d) &&
git clone --no-checkout https://github.com/wnzai/pixelpatch.git "$work/source" &&
cd "$work/source" &&
git checkout --detach fb46aa3ac531c3dfb7cf41885e61c45253c94a0d &&
cargo build --release --locked --target-dir target &&
./target/release/pixelpatch batch --help | grep -F -- '--verify-existing' &&
mkdir -p "$work/input/a" "$work/input/b" "$work/out/a" &&
./target/release/pixelpatch sample -o "$work/input/a/cover.png" --width 96 --height 72 &&
cp "$work/input/a/cover.png" "$work/input/b/cover.png" &&
cp "$work/input/a/cover.png" "$work/out/a/cover.png" &&
./target/release/pixelpatch batch -i "$work/input" -o "$work/out" --recursive > "$work/batch.txt" &&
grep -F -- '[skipped] a/cover.png' "$work/batch.txt" &&
grep -F -- '[written] b/cover.png' "$work/batch.txt" &&
./target/release/pixelpatch serve --port 0
```

Check that help lists `--verify-existing` and the batch shows `[skipped] a/cover.png` and `[written] b/cover.png`. The example copies the same sample into both input folders and pre-fills only the first output. Then open the address printed by Studio. Look for **Enable tab drafts** in History. In Standalone File Audit, select a file and run the audit to see **Audit JSON with positions**.

In **Local Multi-File Batch**, select the generated `$work/input/a/cover.png` and choose **Run & Audit**. After processing succeeds, look for **Download complete batch ZIP** in the results. Click once, check your browser downloads and unpack the ZIP to verify the image, audit JSON and contact sheet.

### Local rules for one suggestion

The fixed preview and current `main` build support `--local-only`. The `v0.5.1` release lacks this flag. Run the block below from any directory, including the pinned checkout. It builds in a separate temporary directory and checks the new binary before running the example. Your installed binary and pinned checkout stay intact.

If you already ran the fixed-preview block above and kept `$work`, reuse its isolated binary directly without cloning or compiling again:

```sh
"$work/source/target/release/pixelpatch" suggest "提亮" --local-only --json
```

Only choose the isolated path below when the preview binary has not been built or the original terminal has been closed.

```sh
next=$(mktemp -d) &&
git clone --no-checkout https://github.com/wnzai/pixelpatch.git "$next/source" &&
cd "$next/source" &&
git checkout --detach fb46aa3ac531c3dfb7cf41885e61c45253c94a0d &&
cargo build --release --locked --target-dir "$next/target" &&
"$next/target/release/pixelpatch" suggest --help | grep -F -- '--local-only' &&
"$next/target/release/pixelpatch" suggest "提亮" --local-only --json
```

This call ignores `PIXELPATCH_AI_URL`, `PIXELPATCH_AI_MODEL` and `PIXELPATCH_AI_KEY`. You can also pass the text with `--prompt`. Combining `--local-only` with `--ai-url`, `--ai-model` or `--ai-key` stops the command before any request or file write. Later calls without the flag use the usual configuration. `apply --prompt` always uses local rules. The Studio switch affects only the current page.

### Verify existing exports

**Batch status in the terminal** uses the input path relative to the source directory. The first label is the quality result. The second shows delivery for this run. `[FAIL] [written] a/cover.png` means the file was written and failed an audit check. `[skipped]` keeps an existing file, `[verified]` confirms its bytes matched, and `[not written]` marks a processing failure. A strict batch that rolls back marks affected items `[not published]`. The terminal lists every processing error on stderr. With `--json`, see `items[].error` on stdout.

**Verify existing exports** with `batch --verify-existing` when inputs or settings may have changed. PixelPatch renders each current input with the resolved recipe, format, JPEG quality and byte budget, then compares existing outputs byte for byte. A match confirms the current result only. Different inputs or recipes can produce the same bytes. Verification costs a full render per image, including encoding and any size retries. Matches count as skipped and JSON reports their number in `verified_existing`. A mismatch, unreadable file or processing error exits nonzero with per-item diagnostics and discards all staged images, sheets and reports. Missing outputs are published on success. When retrying, keep the existing files and change the path for each occupied option listed in the error, `--contact-sheet` or `--audit-report`. For example, use `--contact-sheet retry.png --audit-report retry.json` when both files exist. The flag conflicts with `--overwrite`. By default, quality gates run after publication.

**Partial publication in batch output**. Before staging, the CLI warns on stderr if an image destination directory contains a validated transaction that reached publication. This also applies to `--json`, ordinary resume and `--overwrite`. A directory may contain both old and new images. Skipping existing files does not verify them. `--verify-existing` compares each existing file with the current result and reports mismatches individually. Wait for other writers to exit. If a writer failed or the transaction remains, preserve all files and directories and use trusted copies in a new output directory. An explicit overwrite can still replace files in the current run.

**Optional write guard**. In the fixed preview or a current `main` build, add `--fail-on-incomplete-publish` to `batch`, including when using `--overwrite` or `--verify-existing`. If preflight finds a validated publication marker in a directory targeted by this batch’s images, the command exits 1 before staging images, filling gaps, replacing files or writing sheets and reports. With `--json`, this specific refusal returns one object on stdout, for example `{"error":"incomplete_publish","transaction_paths":["/work/out/.pixelpatch-ABC123"],"published":false}`. Paths are sorted and identify the transaction directories. Recovery guidance goes to stderr. This check only observes the destination at preflight. It cannot prevent later changes by other writers. Without the option, the warning remains advisory.

**Gate before publication**. The fixed preview and current `main` build support `batch --gate-before-publish --fail-on warn` or `--fail-on fail`. The v0.5.1 release lacks this option. Check `batch --help` on the binary you run. By default, `--fail-on` checks quality after publication, so exit 1 can follow replacement of existing files or in-place originals. With the option, the audit runs before commit. At the threshold, the entire batch is discarded, including new images, missing items, replacements, reports and contact sheets. `warn` stops on warnings or failures. `fail` stops only on failures. A skipped image can also trigger the gate.

With `--json`, a quality refusal reports `"error":"quality_gate"`, `"published":false`, `succeeded: 0` and `not_published` for the number of withheld images. The audit retains individual findings. `failed` counts processing failures. A publication guard refusal still reports `incomplete_publish`. A failed strict verification retains its per-item errors and aborts before the quality decision.

**Studio export pack ZIP**. In the fixed preview or a current `main` build, generate a single-image export pack and choose **Download complete export pack ZIP**. This option is absent from v0.5.1. One offline request includes all generated variants, including audit failures and filtered items, the audit JSON and the contact sheet when available. The suggested name and the folder inside the ZIP distinguish the template, page and generation. Repeating a download of the same result keeps its name. The 64 MiB limit includes filenames and ZIP headers. Above that limit, download the individual variants, audit and available sheet separately.

**Export pack quality gate**. The fixed preview and current `main` build support `export-pack --gate-before-publish --fail-on warn` or `--fail-on fail`. This option is absent from v0.5.1. Check `export-pack --help` on your binary. By default, `--fail-on` runs after publication and a failing command can replace the entire pack. With the option, a single variant reaching the threshold stops publication of all variants, the contact sheet and the audit report, even with `--overwrite`. Existing filename conflicts still require a new destination or explicit replacement. On refusal, `--json` reports `"error":"quality_gate"`, `"published":false`, `not_published` and `total_output_bytes: 0`. Variant sizes and `rendered_bytes` describe the rendered candidates. The audit retains each variant’s findings.

**Find the cause of a failed verification**. `--verify-existing` is absent from v0.5.1. In the fixed preview, a failed run reports every discarded image with the same `Not published because the verified batch failed` error, next to the real causes. Current `main` builds separate them. Stderr lists each cause once, the file list marks it `[cause]` and shows discarded images as `[ROLLBACK]` rows, and the audit heading reads `Quality of verified outputs` because it counts only verified files. The final error line gives both counts. It names a single cause with its output path, or lists up to three input paths followed by `(+N more)`. Fix every cause before rerunning, or the next run stops on the one you skipped.

To hide passing and rolled-back rows, set `pp` to a binary built from current `main` and add `--issues-only` to your batch command. The option changes only the terminal view and conflicts with `--json`. The fixed preview rejects it before writing anything.

```sh
"${pp:?set pp to a current main build}" batch -i input -o out --recursive --verify-existing --issues-only
```

In JSON, `failed` still counts rolled-back items. Read `verification_abort.errors` and `verification_abort.rolled_back` instead. If you already saved a `--json` run from current `main` as `result.json`, this prints only the causes without running the batch again:

```sh
python3 -c 'import json,sys; [print(i["input"], "->", i["error"]) for i in json.load(open(sys.argv[1])).get("items", []) if i.get("verification_status") == "error"]' result.json
```

**Recover by cause**:

- **Processing error**, such as `not a recognized image`: the source or recipe is at fault, so a new output directory fails the same way. Repair, convert or move the file. The read-only audit below lists unreadable sources without writing files, running the recipe or comparing outputs.
- **Output mismatch** (`output bytes differ`): keep the old album and rerun the same recipe and encoding options with a new `--output-dir` and fresh paths for any requested report and contact sheet. Verification compares the entire encoded file, even when sizes match. Different settings, pixel values, metadata or compression can change the bytes, so a mismatch alone leaves the cause unknown. Compare the new exports with the old files before choosing which to keep.
- **Both**: fix the sources first, then rerun once into a new output directory.

In the example below, `--resize 61x47 --fit exact --format png` stands in for your original options. Keep the recipe and encoding options from the failed run.

```sh
"$work/source/target/release/pixelpatch" audit --input input --recursive --allow-metadata
```

```sh
"$work/source/target/release/pixelpatch" batch -i input -o fresh --recursive --resize 61x47 --fit exact --format png --verify-existing --audit-report fresh-report.json --contact-sheet fresh-sheet.png
```

### Tab drafts

**Optional tab drafts** are off by default. In **History → Recipe JSON**, choose **Enable tab drafts** to save the current editor text and subsequent changes in this tab's `sessionStorage`. This includes invalid JSON, whitespace and empty text. Draft saving makes no network requests and stores no image data, AI credentials, file paths or history from elsewhere in Studio. Anything you type into the editor is included, so keep secrets out of it.

Use **Load text (.txt)** beside **Validate & Apply JSON** to reopen a UTF-8 draft in an already open Studio page, even offline. It only replaces the editor text. Empty files, spaces, unfinished JSON and line breaks are accepted. The editor uses LF for line endings. If the file cannot be read as UTF-8, keep the original and export it as UTF-8 in a text editor. Displaced unapplied text is available under **Restore draft** until you leave the page. Loading respects your current tab draft setting, including paused saving. **Load .json** validates and applies a recipe immediately. To apply a TXT draft, reconnect to the local server and choose **Validate & Apply JSON**.

After a reload at the same Studio address, saving pauses. Choose **Restore & resume saving** to load the text into the editor and resume saving. Studio keeps displaced edits as numbered drafts on the current page. **Clear draft** discards the stored copy and leaves the editor intact. **Turn off & clear** stops saving and removes the copy. If storage is blocked, full or damaged, Studio shows a warning and you can keep editing. If saving stops, reloading may lose your edits or restore an older copy. Choose **Save editor text (.txt)** and check the file on disk before reloading, or select the text in the editor and copy it manually. The **Copy** button copies only the applied recipe. Save recipes to disk for long-term use. Browsers normally clear tab storage on close but may restore it with a browser session.

### Working through a large selection in Studio

In **Local Multi-File Batch** or **Standalone File Audit**, open **Review files** to inspect the selection in order. Each row shows the original position, name and size. Removing a queued file brings in the next waiting file. Restore puts a file back in its original position.

In **Standalone File Audit**, **Download Audit JSON** saves the standard report. Choose **Audit JSON with positions** for one file containing the full `report`, the one-based `batch_number` and `original_positions`. Each position corresponds to the same index in `report.items`, including unreadable files. Manually queuing the next batch increments the number and adds a suffix such as `-run-2` to both suggested filenames. Retrying keeps the number. A new selection starts at 1. Both suggested names also end with this page’s 12-character id and the count of successful audits on the page, for example `pixelpatch-audit-report-run-2-1a2b3c4d5e6f-3.json` and `pixelpatch-audit-positions-run-2-1a2b3c4d5e6f-3.json`. Results from other tabs, reloads, new selections and reruns get different names, while the plain and positioned files of one result share the same ending. Downloading the same result again or switching language keeps its names. A cancelled or failed audit does not use a number. After four audit downloads within two seconds, a tip below the buttons asks you to check your browser downloads and, if a file is missing, wait and click its original button again. A download request does not confirm that the browser saved the file. The tip offers no ZIP and does not retry. Close hides it until requests pause for two seconds.

**Extension mismatch**. Standalone `audit`, `/api/audit` and **Standalone File Audit** add an `extension_mismatch` warning when a readable file decodes as a different supported format than its own name says, for example a PNG named `b.jpg` or a link `c.webp` that points at a PNG. The message names the real format and the current extension, and suggests a rename to an unused name with the correct extension, or a conversion. It never tells you to replace an existing file. Only `png`, `jpg`/`jpeg`, `webp`, `bmp` and `gif` are compared, ignoring case. Names without an extension, other extensions and unreadable files get no such warning. PixelPatch never renames or rewrites the file. The default exit status is unchanged; `--fail-on warn` exits 1. Batch and export-pack outputs are not checked, because PixelPatch writes them in the format their name states.

Each run takes up to 24 files. In **Local Multi-File Batch**, choose **Download current batch ZIP** to request the processed images from this run. Images hidden by filters and images with audit warnings or failures are included. Studio lists processing failures separately. The image ZIP excludes those failed files, waiting files, the contact sheet and audit JSON. In a current `main` build, each result card shows one status, **Not generated** or the audit result, and the on-screen quality counts include only generated images. The downloaded audit JSON still lists processing failures. Choose the **Not generated** filter to list the files to fix, and **Show all** to return. Filters never change ZIPs or downloads. A new selection, the next batch or a single-file retry starts on **All**. Running the same batch again keeps your filter, including when Studio restores the previous results after a lost connection. If that run leaves the filter empty, the notice with **Show all** appears above the downloads.

In the pinned preview above, choose **Download complete batch ZIP** to request those images, the audit JSON and the contact sheet when available in one archive. If every image failed, the complete ZIP contains only the audit JSON. Its 64 MiB limit includes all entries, names and ZIP headers. Above that limit, use the image ZIPs or individual downloads and request the report and any contact sheet separately.

Each image ZIP holds up to 64 MiB of image data. For larger batches, Studio groups images in their original order and shows each archive's number, image count and range of selection positions. Click each ZIP you need separately. Each archive opens independently. Studio lists images larger than 64 MiB for individual download and packs the remaining images. The image ZIP button is disabled when no image qualifies.

Studio builds only the requested ZIP offline from existing output bytes without re-encoding or uploading. Flat UTF-8 filenames start with the original position in the selection, including across manually queued batches. Subsequent batches include the run number in the suggested archive name, such as `pixelpatch-batch-run-2.zip`.

Check your browser's downloads before clearing results. Studio can request a download, but only the browser can confirm it was saved. Choose **Queue next batch and clear results** and start the next run yourself. A new selection replaces the queue. During a rerun, the previous downloads are unavailable. In the current Studio build, if the server connection fails or a successful response is interrupted, **Local Multi-File Batch** and **Standalone File Audit** let you download the previous completed result offline for the same files and effective settings. The warning identifies the failed attempt. No rerun or download starts automatically.

Each queue keeps at most one previous result in page memory while rerunning. Large batches can temporarily need room for both the old output and the incoming response. A completed rerun replaces the result. Changing the current files, reselecting them, advancing the queue, selecting a different retry or changing effective settings discards it, even if you undo the change. An HTTP error such as 413 also clears it. Save the files before leaving the page.

The 128 MiB limit covers the entire multipart request, including filenames, fields and boundaries. Studio blocks a run when the files alone reach that limit. If the server returns HTTP 413, remove files and retry from the same selection.

![Studio showing the 25th file waiting after 24 queued files](docs/studio-batch-queue-en.png)

---

## Before / After: Real Rust Outputs

Every **After** image below is the **unmodified output of `./target/release/pixelpatch apply --preset <id>`** (`v0.5.1`) on deterministic, zero-copyright studio fixtures (reproducible via [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs))—zero manual retouching:

![Real deterministic before and after outputs from PixelPatch v0.5.1 for clean-product, marketplace-square, document-scan, and social-avatar presets](docs/presets-before-after.png)

| Preset | What It Does | Dimensions | Size Delta | Rust Time | CLI Command |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | Auto-level, +0.16 EV lift, crisp micro-contrast & sharpen | `1200×800` | `1203.8 KB → 2376.3 KB` | **61.5 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | Tonal cleanup + centered `1080×1080` `#FFFFFF` 8% white pad (no edge crop) | `1200×800 → 1080×1080` | `1187.3 KB → 1107.4 KB` (`-6.7%`) | **67.7 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% auto-level snap, Rec. 709 monochrome, high contrast & sharpen | `1200×800` | `571.6 KB → 705.2 KB` | **56.3 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 center crop, Lanczos3 resize to `512×512`, subtle tonal polish | `1200×800 → 512×512` | `1180.9 KB → 566.7 KB` (`-52.0%`) | **24.7 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

Ready-to-run JSON recipes live in [`examples/clean-product.json`](examples/clean-product.json), [`examples/marketplace-square.json`](examples/marketplace-square.json), [`examples/document-scan.json`](examples/document-scan.json), and [`examples/social-avatar.json`](examples/social-avatar.json).

---

## Mobile Studio, Target-KB Compression & Delivery Quality Audit

The embedded web studio adapts cleanly to `390px` mobile viewports and shares the exact same Rust engine as the CLI—covering split compare, `3:4` Xiaohongshu cover framing with `--target-kb` compression (`407.4 KB`, `-66.2%` under the `500 KB` budget), multi-size export packs, pure-Rust contact sheets, and `PASS`/`WARN`/`FAIL` quality audit gates:

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.5.1 390px mobile studio showing before/after split comparison of a rangefinder camera padded into a white square" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-xhs-targetkb.png" alt="PixelPatch v0.5.1 390px mobile studio showing 3:4 Xiaohongshu cover before/after split compressed to 407.4 KB (-66.2%) under the 500 KB budget" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.5.1 390px mobile studio dark mode showing export pack contact sheet and PASS/FAIL quality audit cards" width="265" />
</p>

<details>
<summary><strong>View full 1440px Desktop Export Pack &amp; Audit view</strong></summary>

<br />

![PixelPatch v0.5.1 desktop Export Pack and Quality Audit view showing 3 e-commerce deliverables, pure-Rust contact sheet, and PASS/FAIL byte-budget checks](docs/studio-batch-screenshot.png)

</details>

---

## Capability Matrix (`v0.5.1`)

| Workflow | CLI (`pixelpatch`) | Local Web Studio (`pixelpatch serve`) | Determinism & Safety |
| --- | --- | --- | --- |
| **Non-destructive recipes** | `--recipe` / `--preset` / `--prompt` (strictly mutually exclusive) + `--save-recipe` | Undo/Redo (`⌘Z`/`⌘⇧Z`), clickable history timeline, Save/Load `.json` | Versioned JSON schema (`version: 1`), Rust-validated |
| **Target-KB compression** | `--target-kb <KB>` on `apply` & `batch` (or auto-suggested via `--prompt`) | **Target Max Size (KB)** + JPEG quality controls; `target_kb` on `/api/process` & `/api/batch` | Pure-Rust JPEG quality binary search + proportional downscale fallback |
| **EXIF auto-orientation & strip** | Automatic EXIF orientation rotation on decode; strips EXIF/GPS/IPTC/PNG chunks by default | Automatic on every upload/paste; visible in telemetry (`METADATA: Stripped`) | Phone photos stay upright while private EXIF tags are removed |
| **Aspect crops & framing** | `--center-crop` (`1:1`, `3:4`, `4:5`, `4:3`, `3:2`, `2:3`, `16:9`, `9:16`), `--crop`, `--pad-square` | Aspect Crop selector (`3:4 Xiaohongshu`, `9:16 Vertical`, `3:2`, `2:3`, etc.) & white square pad | Alpha-safe RGBA transforms; unsupported extensions fail explicitly |
| **Multi-size export packs** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | Full-width **Export Pack & Audit** surface with one-click variant downloads | Applies base recipe once, derives all variants deterministically |
| **Delivery quality audit gates** | `audit` & inline `--audit-profile`, `--max-kb`, `--audit-report`, `--fail-on warn\|fail` | Live `PASS`/`WARN`/`FAIL` review cards, attention filter, downloadable Audit JSON | Pure-Rust upscale, byte-budget, min-dim, alpha, clipping & EXIF/XMP/PNG chunk checks |
| **Visual contact sheets** | `contact-sheet` and `--contact-sheet` on `batch` & `export-pack` | Rendered live & downloadable as PNG in Export Pack and Batch views | Pure-Rust grid layout, zero external fonts or network calls |
| **Fast input & batching** | `batch --input-dir ... --output-dir ... [--recursive] [--target-kb <KB>]` | Drag-drop, file picker, global **`⌘V` / `Ctrl+V` clipboard paste**, multi-file batch (≤24/run) | Atomic writes & resume-safe `batch`; stateless in-memory on Web |
| **Offline EN/中文 intent parser** | `suggest "..." --json` / `suggest --prompt "..." --json` | Top `⌘K` intent bar with `SUGGESTED · UNAPPLIED` review & honest `unsupported_hints` banner | 100% offline rules by default; optional text-only OpenAI/Ollama endpoint |

### CLI & API Quick Reference (`v0.5.1`)

```sh
# Target-KB compression on single file or recursive batch folder
pixelpatch apply -i raw.jpg -o ready.jpg --preset clean-product --target-kb 300 --overwrite
pixelpatch batch --input-dir ./raw --output-dir ./dist --preset clean-product --format jpeg --target-kb 500 --audit-profile web-delivery --fail-on fail

# Aspect crops (1:1, 3:4, 4:5, 4:3, 3:2, 2:3, 16:9, 9:16) & white padded square
pixelpatch apply -i photo.jpg -o cover.jpg --center-crop 3:4 --target-kb 500
pixelpatch apply -i photo.png -o mkt.png --pad-square 1080 --pad-percent 8
```

<details>
<summary><strong>Behavior guarantees, edge cases &amp; Local Studio HTTP API (<code>127.0.0.1</code>)</strong></summary>

- **Prompt & dimension rules**: `suggest` accepts text positionally or via `--prompt`; use `--prompt` with `apply`, `batch`, and `export-pack`. `--recipe`, `--preset`, and `--prompt` are strictly mutually exclusive. Xiaohongshu `3:4` defaults to `1080×1440` and Douyin `9:16` to `1080×1920` (explicit dimensions take precedence, e.g. `小红书封面 3:4 宽720`).
- **Hard size budgets**: `500k`, `0.5MB`, and `1.5 MB` map to `500`, `512`, and `1536` KB. A size budget is a hard cap—processing fails if it cannot be met. `--save-recipe` stores pixel operations only (not `--target-kb`), so pass `--target-kb` again when reusing a saved recipe.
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
- **Audit gates** (`batch`, `export-pack`): `--audit-profile`, `--max-kb`, `--min-width`, `--min-height`, `--max-upscale` (e.g. `1.0` forbids upscaling), `--require-alpha` (fail when a transparent source is flattened), `--audit-report`, `--fail-on warn|fail`. Standalone `audit` uses `--profile`, `--report`, `--recursive`, `--allow-metadata` (do not fail images that still carry metadata) and the same size and dimension flags.
- **`contact-sheet`**: `--columns` (1..8, default 4), `--tile-size` (64..1024 px, default 260). Sheets are always PNG, so the output path must end in `.png`. CLI `contact-sheet` and `batch --contact-sheet` render up to 256 tiles per sheet (including skipped outputs on batch resume) and print a note if more files exist.
- **`suggest`**: `--ai-url`, `--ai-model`, `--ai-key` (or `PIXELPATCH_AI_URL`, `PIXELPATCH_AI_MODEL`, `PIXELPATCH_AI_KEY`) for an optional text-only endpoint; `-o/--output` saves the recipe.
- **`serve`**: `--host` (default `127.0.0.1`), `-p/--port` (default 7860, `0` picks a free port).

</details>

---

## Measured Performance

Measured directly with [`scripts/benchmark.py`](scripts/benchmark.py) against `./target/release/pixelpatch` (`v0.5.1`, compiled with `cargo build --release --locked`, `lto = "thin"`, `strip = true`) on **Apple Silicon (`Darwin arm64`)**, **`rustc 1.100.1`**:

- **Local binary size** is **6.06 MiB** (6,358,800 bytes), measured on the executable built above.
- **Methodology**: 1 warmup run + **median of 5 runs** per workload against deterministic PNGs from `pixelpatch sample`. Wall time includes full process startup, PNG decode, pixel pipeline, SSIM+PSNR metrics, audit checks, and encode; Peak RSS is measured via `/usr/bin/time -l` (`maximum resident set size`). Internal time is the median of `total_duration_ms` in the reports. Standalone audit has no such field.

| Workload | Input → Output | Output Size | Median Wall Time | Median Internal Time | Peak RSS Memory |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **43.82 ms** | **24.63 ms** | **11.6 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **153.08 ms** | **132.55 ms** | **37.5 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` white PNG | `401.1 KB → 202.0 KB` (`-49.6%`) | **148.23 ms** | **127.93 ms** | **57.2 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` mono PNG | `401.1 KB → 414.2 KB` | **141.22 ms** | **120.07 ms** | **37.4 MiB** |
| `social-avatar` | `1920×1080` → `512×512` PNG | `401.1 KB → 106.9 KB` (`-73.3%`) | **53.59 ms** | **32.90 ms** | **37.0 MiB** |
| `export-pack` + `audit` + sheet | `1920×1080` → 3 sizes + contact sheet + JSON | `ecommerce-pack` + `ecommerce` gate | **473.36 ms** | **430.70 ms** | **104.7 MiB** |
| `audit` (standalone) | 3-file folder → JSON quality report | Read-only (no re-encode) | **11.40 ms** | — | **8.9 MiB** |

Reproduce on your machine:

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## Privacy & Security Boundary

- **Zero pixel uploads**: Every decode, EXIF auto-rotation, transform, target-KB compression, audit check, and encode runs locally in Rust memory. `pixelpatch serve` binds to `127.0.0.1` by default, keeps zero server-side state, rejects external `Host` headers (DNS rebinding guard), rejects cross-origin `POST /api/*` writes with HTTP `403` (CSRF guard), and queues heavy image jobs (max 2 concurrent) to cap peak memory.
- **Metadata** is stripped by default. `--keep-metadata` preserves it on unchanged, same-format pass-through; re-encoding strips it and emits a warning.
- **Optional text-only AI endpoint**: If you configure `PIXELPATCH_AI_URL` (or the Studio **AI** drawer) for Ollama or an OpenAI-compatible API, PixelPatch sends **only your text prompt and optional `WxH` dimensions**—never image bytes—and automatically falls back to offline rules on failure.
- **Checksum-verified releases**: Every release publishes per-archive `.sha256` files and a combined `checksums.txt`.

## Supported Platforms & Known Limitations

- **Prebuilt Release targets**: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` (unsigned community binaries verified via SHA-256; or build from source via `cargo install`).
- **Inputs**: PNG, JPEG, WebP, BMP, and GIF. HEIC/HEIF and AVIF (iPhone defaults) fail with conversion instructions (`batch` counts them as failed rather than silently skipping). Images above 200 MP are rejected before decode to protect memory.
- **Lossless WebP & animation**: Pure-Rust `image-webp` lossless export keeps builds C-toolchain-free. Re-encoding animated inputs processes the first frame with a warning. Web `/api/batch` and `/api/audit` cap at 24 files/run (use CLI for large folders).
- **Honest non-generative scope (`unsupported_hints`)**: No AI portrait matting, ID-photo background replacement, diffusion synthesis, layer stacks, or PSD editing. Asking for `证件照换蓝底` explicitly returns `unsupported_hints` and disables Apply rather than faking an edit:

![PixelPatch v0.5.1 Studio showing honest unsupported_hints notice when prompted for blue ID photo background replacement, leaving pixels untouched](docs/studio-unsupported-hint.png)

---

## FAQ

<details>
<summary><strong>Does PixelPatch send my images to any AI or cloud server?</strong></summary>

Never. By default, PixelPatch runs 100% offline with zero network requests. Even if you opt in to `PIXELPATCH_AI_URL` (such as local Ollama or an OpenAI-compatible model), only your text prompt and optional pixel dimensions are sent to draft a JSON recipe—image pixels never leave your machine.

</details>

<details>
<summary><strong>Does it support AI background removal, ID-photo color swap, or Photoshop layers?</strong></summary>

No. PixelPatch is intentionally a fast, deterministic, CPU-only Rust pipeline for tonal repair, resizing, white-padded marketplace framing (`pad_square`), document scan cleanup, `--target-kb` compression, EXIF auto-orientation & stripping, multi-size export packs, and CI quality gates. Keeping multi-GB model weights out is why the entire CLI + Web Studio fits in 6.06 MiB in a local macOS arm64 build and runs in milliseconds—and asking for `证件照换蓝底` returns an explicit `unsupported_hints` notice instead of faking results.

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

Not yet—GitHub Release binaries are currently unsigned community builds verified with SHA-256 checksums (`checksums.txt`). If you prefer building from audited source, run `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.5.1 --locked`.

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
