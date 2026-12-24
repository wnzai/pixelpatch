# Building & Releasing PixelPatch

## Verify Before Tagging

Run the full CI check locally:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Verify the compiled binary end to end:

```bash
./target/release/pixelpatch sample --output /tmp/pp-check.png
./target/release/pixelpatch apply --input /tmp/pp-check.png --output /tmp/pp-out.png --preset clean-product --overwrite
./target/release/pixelpatch suggest --prompt "clean product photo, sharpen"
```

## Creating a GitHub Release

1. Bump `version` in `Cargo.toml` and update `Cargo.lock` (`cargo check`).
2. Commit and push to `main`.
3. Create an annotated tag and GitHub release:

```bash
git tag -a v0.1.0 -m "PixelPatch v0.1.0"
git push origin v0.1.0
gh release create v0.1.0 --title "PixelPatch v0.1.0" --generate-notes
```
