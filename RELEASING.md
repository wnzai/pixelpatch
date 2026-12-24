# Building & Releasing PixelPatch

## Verify Before Tagging

Run the full CI check locally:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Verify the compiled binary end to end:

```sh
./target/release/pixelpatch doctor
./target/release/pixelpatch version --json
./target/release/pixelpatch sample --output /tmp/pp-check.png
./target/release/pixelpatch apply --input /tmp/pp-check.png --output /tmp/pp-out.png --preset clean-product --overwrite
./target/release/pixelpatch suggest --prompt "清理产品图，提亮，稍微锐化，导出 1200px"
```

## Automated GitHub Release Workflow

Pushing a `v*` tag triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds and attaches SHA-256-verified archives for:

- `aarch64-apple-darwin` (`.tar.gz` + `.sha256`)
- `x86_64-apple-darwin` (`.tar.gz` + `.sha256`)
- `x86_64-unknown-linux-gnu` (`.tar.gz` + `.sha256`)
- `x86_64-pc-windows-msvc` (`.zip` + `.sha256`)
- Combined `checksums.txt`

Note: Release binaries are currently unsigned community artifacts verified via SHA-256.

### Steps to Cut a Patch Release

1. Bump `version` in `Cargo.toml` and refresh `Cargo.lock` (`cargo check`).
2. Update version references in `README.md` and `site/`.
3. Commit and push to `main`.
4. Tag and push:

```sh
git tag -a v0.1.1 -m "PixelPatch v0.1.1"
git push origin v0.1.1
```

If an existing release already exists for the tag, the release workflow uploads assets with `--clobber`. You can also trigger the workflow manually via `workflow_dispatch` with a `tag` input.
