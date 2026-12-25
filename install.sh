#!/usr/bin/env sh
set -eu

# PixelPatch installer for macOS and Linux.
# Note: Prebuilt community binaries are unsigned and verified via SHA-256 checksums.

REPO="${PIXELPATCH_REPO:-wnzai/pixelpatch}"
INSTALL_DIR="${PIXELPATCH_INSTALL_DIR:-$HOME/.local/bin}"
REQUESTED_VERSION="${PIXELPATCH_VERSION:-latest}"

log() {
  printf '%s\n' "$*"
}

err() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || err "required command not found: $1"
}

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"

  case "$os" in
    Darwin)
      case "$arch" in
        arm64|aarch64) printf 'aarch64-apple-darwin' ;;
        x86_64|amd64)  printf 'x86_64-apple-darwin' ;;
        *) err "unsupported macOS architecture: $arch (install via: cargo install --git https://github.com/$REPO)" ;;
      esac
      ;;
    Linux)
      case "$arch" in
        x86_64|amd64) printf 'x86_64-unknown-linux-gnu' ;;
        *) err "unsupported Linux architecture: $arch (prebuilt binaries target x86_64; build from source with cargo install --git https://github.com/$REPO)" ;;
      esac
      ;;
    *)
      err "unsupported OS: $os (on Windows, use install.ps1 or cargo install)"
      ;;
  esac
}

resolve_version() {
  if [ "$REQUESTED_VERSION" != "latest" ]; then
    case "$REQUESTED_VERSION" in
      v*) printf '%s' "$REQUESTED_VERSION" ;;
      *)  printf 'v%s' "$REQUESTED_VERSION" ;;
    esac
    return
  fi

  api_url="https://api.github.com/repos/${REPO}/releases/latest"
  tag="$(curl -fsSL "$api_url" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  [ -n "$tag" ] || err "failed to resolve latest release tag from $api_url"
  printf '%s' "$tag"
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    err "neither sha256sum nor shasum found to verify SHA-256 checksum"
  fi
}

main() {
  need_cmd tar
  target="$(detect_target)"

  tmpdir="$(mktemp -d 2>/dev/null || mktemp -d -t pixelpatch-install)"
  tmp_dest=""
  cleanup() {
    if [ -n "${tmp_dest:-}" ]; then
      rm -f "$tmp_dest"
    fi
    if [ -n "${tmpdir:-}" ]; then
      rm -rf "$tmpdir"
    fi
  }
  trap 'cleanup' EXIT
  trap 'cleanup; exit 130' INT
  trap 'cleanup; exit 143' TERM

  if [ -n "${PIXELPATCH_LOCAL_ARCHIVE:-}" ]; then
    archive_path="$PIXELPATCH_LOCAL_ARCHIVE"
    [ -f "$archive_path" ] || err "PIXELPATCH_LOCAL_ARCHIVE not found: $archive_path"
    sha_path="${PIXELPATCH_LOCAL_SHA256:-${archive_path}.sha256}"
    [ -f "$sha_path" ] || err "checksum file not found: $sha_path"
    log "Installing PixelPatch from local archive ($target)..."
  else
    need_cmd curl
    version="$(resolve_version)"
    asset="pixelpatch-${version}-${target}.tar.gz"
    base_url="https://github.com/${REPO}/releases/download/${version}"
    archive_path="${tmpdir}/${asset}"
    sha_path="${tmpdir}/${asset}.sha256"

    log "Downloading PixelPatch ${version} for ${target}..."
    curl -fsSL "${base_url}/${asset}" -o "$archive_path" || err "failed to download ${base_url}/${asset}"
    curl -fsSL "${base_url}/${asset}.sha256" -o "$sha_path" || err "failed to download ${base_url}/${asset}.sha256"
  fi

  expected_sha="$(awk '{print $1}' "$sha_path" | tr '[:upper:]' '[:lower:]')"
  actual_sha="$(sha256_file "$archive_path" | tr '[:upper:]' '[:lower:]')"
  [ -n "$expected_sha" ] || err "invalid empty SHA-256 file: $sha_path"
  if [ "$expected_sha" != "$actual_sha" ]; then
    err "SHA-256 verification failed (expected ${expected_sha}, got ${actual_sha})"
  fi
  log "SHA-256 verified: ${actual_sha}"

  tar -xzf "$archive_path" -C "$tmpdir"
  extracted_bin="$(find "$tmpdir" -type f -name pixelpatch | head -n 1)"
  [ -n "$extracted_bin" ] || err "pixelpatch binary not found inside archive"

  mkdir -p "$INSTALL_DIR"
  dest="${INSTALL_DIR}/pixelpatch"
  tmp_dest="$(mktemp "${INSTALL_DIR}/.pixelpatch.tmp.XXXXXX" 2>/dev/null || printf '%s/.pixelpatch.tmp.%s' "$INSTALL_DIR" "$$")"
  cp "$extracted_bin" "$tmp_dest"
  chmod 755 "$tmp_dest"
  "$tmp_dest" --version >/dev/null || err "installed binary failed --version check"
  mv -f "$tmp_dest" "$dest"
  tmp_dest=""

  log "Installed to ${dest}"
  "$dest" --version || err "installed binary failed --version check"

  case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
      log ""
      log "Note: ${INSTALL_DIR} is not in your PATH. Add it to your shell profile:"
      log "  export PATH=\"${INSTALL_DIR}:\$PATH\""
      ;;
  esac

  log ""
  log "Next steps:"
  log "  pixelpatch doctor"
  log "  pixelpatch serve --port 7860"
}

main "$@"
