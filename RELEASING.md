# Building & Releasing PixelPatch

## Verify Before Tagging

Run the full CI check locally:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
python3 scripts/check_assets.py
cargo build --release --locked
```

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
2. Update version references in `README.md` and `site/`.
3. Commit and push to `main`.
4. Tag and push:

```sh
git tag -a v0.4.1 -m "PixelPatch v0.4.1"
git push origin v0.4.1
```

You can also re-dispatch the release workflow for an existing tag via `gh workflow run release.yml --ref main -f tag=v0.4.1`.
