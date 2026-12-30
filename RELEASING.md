# Building & Releasing PixelPatch

## Verify Before Tagging

Run the full CI check locally:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
python3 scripts/check_assets.py
python3 -m unittest discover -s tests -p test_readme_preview.py
python3 -m unittest discover -s tests -p test_pages.py
cargo build --release --locked
node tests/studio.cjs
```

The Studio tests require Playwright with Chromium. Set `PLAYWRIGHT_PATH` if Playwright is installed outside the project.

Verify the compiled binary end to end:

```sh
./target/release/pixelpatch doctor
./target/release/pixelpatch version --json
./target/release/pixelpatch sample --output /tmp/pp-check.png --width 64 --height 48
./target/release/pixelpatch apply --input /tmp/pp-check.png --output /tmp/pp-out.png --preset marketplace-square --overwrite
./target/release/pixelpatch export-pack --input /tmp/pp-check.png --output-dir /tmp/pp-pack --template ecommerce-pack --audit-profile balanced --contact-sheet /tmp/pp-pack/sheet.png --overwrite
./target/release/pixelpatch audit --input /tmp/pp-pack --profile balanced --json
./target/release/pixelpatch suggest --prompt "清理产品图，提亮，稍微锐化，导出 1200px"
```

### Updating the README preview revision

For a new preview, use the same full commit SHA in both README checkout commands. Verify that the commit is reachable from `main` or will remain reachable through a merge commit. Run each preview example from the public repository, including once from an older preview directory. Confirm the help flag, both delivery labels and the Studio controls. Run the sample batch and unpack the complete ZIP to check the image, audit JSON and contact sheet. After verification, update `VERIFIED_PREVIEW_REVISION` in `scripts/check_assets.py` in the same change and run the asset and preview checks above. These checks compare the documented revision with the recorded one offline.

## Automated GitHub Release Workflow

Pushing a `v*` tag triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds and attaches SHA-256-verified archives for:

- `aarch64-apple-darwin` (`macos-15`) — `.tar.gz` + `.sha256`
- `x86_64-apple-darwin` (`macos-15-intel`) — `.tar.gz` + `.sha256`
- `x86_64-unknown-linux-gnu` (`ubuntu-latest`) — `.tar.gz` + `.sha256`
- `x86_64-pc-windows-msvc` (`windows-latest`) — `.zip` + `.sha256`
- Combined `checksums.txt`

Note: Release binaries are currently unsigned community artifacts verified via SHA-256.

### Steps to Cut a Release

1. Bump `version` in `Cargo.toml` and refresh `Cargo.lock` (`cargo check`).
2. Update both READMEs, `site/`, `web/index.html`, `scripts/capture_showcase.mjs`, this guide and the example tag in the release workflow. Run `node scripts/capture_showcase.mjs` with Playwright and `img2webp` against the locked release build. Use its output and `python3 scripts/benchmark.py` to refresh the published measurements.
   Compare the release build with both README preview sections. Move shipped features into the release guide, remove the pinned preview commands if no previews remain, and update or remove the matching `hero.preview` text in both site languages and the HTML fallback. Check capabilities with `batch --help` and Studio directly.
3. Open a release PR against `main`. After review and merge, confirm Linux and Windows CI passed on the merged commit. The Pages workflow checks the version on current `main` on site changes. A missing tag leaves the existing site live.
4. Check out the verified release commit and push its annotated tag. Release requires a stable `vMAJOR.MINOR.PATCH` tag matching the package version in `Cargo.toml`.

```sh
git tag -a v0.7.1 -m "PixelPatch v0.7.1"
git push origin v0.7.1
```

5. Check all four builds and confirm the workflow published a public stable release (draft and prerelease both false) and GitHub lists it as latest. Check the Pages dispatch job. After publication, Release explicitly dispatches `pages.yml` on `main` with the release tag using the workflow token. Check the separate Pages run for deployment success.
6. Verify all nine release assets against both checksum sources (four archives, four individual SHA-256 files and `checksums.txt`). Run the installers in temporary directories and check `pixelpatch --version` after a fresh install and an upgrade. Confirm the English and Chinese download links, structured data and Cargo command resolve to the release tag.
7. Once the public latest redirect resolves to the new stable tag and all nine assets are available, manually dispatch the installer smoke workflow on main with both inputs. Resolve the annotated tag to its commit in the verified release checkout.

```sh
tag=v0.7.1
commit=$(git rev-parse --verify "${tag}^{commit}") &&
  gh workflow run installer-smoke.yml --ref main -f expected_tag="$tag" -f expected_commit="$commit"
```

Check both Ubuntu and Windows logs for the previous stable release → latest in-place upgrade, installed version and full build commit, replayed recipe, verified outputs, unchanged attachments and the matching `PASS public in-place upgrade` line. Both inputs are optional together for development checks. A pre-release SKIP without expectations leaves the upgrade untested. With both inputs supplied, a stale latest or mismatched binary fails the run.

### Pages deployment and retry

Pages checks the tag on main's history, the public stable release and latest, and downloads all four archives to compare their SHA-256 hashes with both sets of checksums. Preparation records a digest of the resolved tag commit, release ID and all nine files. Before deployment, Pages repeats the public page and download checks, compares the digest and checks main and the tag again. A failure or change keeps the old site live. Ordinary site changes use the same checks. A dispatch retries preparation up to five times to allow for publication delays.

The last check and the Pages switch are separate operations. Keep the tag, release and assets unchanged through deployment and confirm the public links afterward. A change after the final check can still affect the live site.

Wait for the automatic Pages dispatch and its result before considering a manual retry. If publication succeeded but Pages failed, check the release and retry just Pages on main. A mismatched tag or stale checkout blocks deployment.

```sh
gh workflow run pages.yml --ref main -f release_tag=v0.7.1
```

You can also re-dispatch the release workflow for an existing tag via `gh workflow run release.yml --ref main -f tag=v0.7.1`.
