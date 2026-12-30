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

# A shell may defer traps for a foreground command or command substitution.
# Keep curl a direct child and use the interruptible POSIX wait builtin.
download() {
  curl "$@" </dev/null &
  download_pid=$!
  if wait "$download_pid"; then
    download_status=0
  else
    download_status=$?
  fi
  download_pid=""
  return "$download_status"
}

resolve_version() {
  if [ "$REQUESTED_VERSION" != "latest" ]; then
    case "$REQUESTED_VERSION" in
      v*) version=$REQUESTED_VERSION ;;
      *)  version="v$REQUESTED_VERSION" ;;
    esac
    return
  fi

  recovery="Cannot resolve a stable release. Choose a stable tag from https://github.com/$REPO/releases and retry, for example: curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | PIXELPATCH_VERSION=v0.7.0 sh"
  printf '%s\n' "$REPO" | grep -Eq '^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+$' &&
    [ "${REPO#*/}" != "." ] && [ "${REPO#*/}" != ".." ] || err "$recovery"
  case "$REPO" in *[[:cntrl:]]*) err "$recovery" ;; esac

  api_url="https://api.github.com/repos/${REPO}/releases/latest"
  stable='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
  if download -q --connect-timeout 5 --max-time 10 -fsS -o "$tmpdir/latest.json" -w '%{http_code}' "$api_url" > "$tmpdir/api.code" &&
    [ "$(cat "$tmpdir/api.code")" = 200 ]; then
    tag="$(sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' "$tmpdir/latest.json" | head -n 1)"
    if printf '%s\n' "$tag" | grep -Eq "$stable"; then
      version=$tag
      return
    fi
  fi

  # Read the first response only. Never follow an unverified Location or parse HTML.
  releases="https://github.com/$REPO/releases"
  printf 'Latest API unavailable. Checking %s/latest\n' "$releases" >&2
  download -q --connect-timeout 5 --max-time 10 -sS -D "$tmpdir/latest.headers" -o /dev/null -w '%{http_code}' "$releases/latest" > "$tmpdir/redirect.code" ||
    err "$recovery"
  case "$(cat "$tmpdir/redirect.code")" in 301|302|303|307|308) ;; *) err "$recovery" ;; esac
  location="$(awk '
    /^HTTP\// { count = 0; value = ""; next }
    tolower($1) == "location:" { count++; sub(/^[^:]*:[ \t]*/, ""); sub(/\r$/, ""); value = $0 }
    END { if (count != 1) exit 1; print value }
  ' "$tmpdir/latest.headers")" || err "$recovery"
  case "$location" in
    "$releases/tag/"*) tag="${location#"$releases/tag/"}" ;;
    *) err "$recovery" ;;
  esac
  printf '%s\n' "$tag" | grep -Eq "$stable" || err "$recovery"
  version=$tag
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

# Quote a literal argument for pasting into a POSIX shell. End the quoted
# string at each apostrophe, emit an escaped apostrophe, then reopen it.
shell_quote() {
  rest=$1
  printf "'"
  while [ "${rest#*\'}" != "$rest" ]; do
    printf '%s' "${rest%%\'*}" "'\''"
    rest=${rest#*\'}
  done
  printf "%s'" "$rest"
}

next_steps() {
  # Inspect the installer's command search without running a different binary.
  resolved="$(command -v pixelpatch || :)"
  if [ -n "$resolved" ] && [ "$resolved" -ef "$dest" ]; then
    log "In the installer shell, pixelpatch resolves to the installed file."
    log "If your terminal cached a different path, run hash -r before continuing."
    log ""
    log "Next steps:"
    log "  pixelpatch doctor"
    log "  pixelpatch serve --port 7860"
    return
  fi

  log ""
  if [ -n "$resolved" ]; then
    log "Warning: pixelpatch resolves to a different command: $(shell_quote "$resolved")"
  else
    log "Note: pixelpatch was not found on PATH."
  fi
  case "$INSTALL_DIR" in
    /*) dir=$INSTALL_DIR ;;
    *)  dir=$PWD/$INSTALL_DIR ;;
  esac
  executable="$(shell_quote "$dir/pixelpatch")"
  log "Use the installed file directly:"
  log "  $executable --version"
  log "  $executable doctor"
  log "  $executable serve --port 7860"
  log ""
  case "$dir" in
    *:*) log "A directory containing ':' cannot be a PATH entry. Use the full path above." ;;
    *)
      log "To put this directory first for the current shell and clear cached paths:"
      log "  export PATH=$(shell_quote "$dir"):\"\$PATH\""
      log "  hash -r"
      ;;
  esac
}

check_destination() {
  if [ -d "$dest" ]; then
    printf 'error: Cannot install: %s is a directory or points to one. Its contents were left intact.\n' "$dest" >&2
    printf '%s\n' 'Retry the same command with an unused directory. Keep your original version and archive options.' >&2
    if [ -n "${PIXELPATCH_LOCAL_ARCHIVE:-}" ] || [ "$REQUESTED_VERSION" != latest ] || [ "$REPO" != wnzai/pixelpatch ]; then
      printf '%s\n' 'Set PIXELPATCH_INSTALL_DIR="$HOME/PixelPatch alternate bin" on the original installer command.' >&2
      exit 1
    fi
    printf '%s\n' 'Example: curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | PIXELPATCH_INSTALL_DIR="$HOME/PixelPatch alternate bin" sh' >&2
    exit 1
  fi
}

main() {
  dest="${INSTALL_DIR}/pixelpatch"
  check_destination
  need_cmd tar
  target="$(detect_target)"

  tmpdir="$(mktemp -d 2>/dev/null || mktemp -d -t pixelpatch-install)"
  stage=""
  cleanup() {
    if [ -n "${stage:-}" ]; then
      rm -f "$stage/pixelpatch"
      rmdir "$stage"
    fi
    if [ -n "${tmpdir:-}" ]; then
      rm -rf "$tmpdir"
    fi
  }
  download_pid=""
  cancel() {
    trap '' INT TERM
    if [ -n "$download_pid" ]; then
      kill -TERM "$download_pid" 2>/dev/null || :
      wait "$download_pid" 2>/dev/null || :
    fi
    exit "$1"
  }
  trap 'cleanup' EXIT
  trap 'cancel 130' INT
  trap 'cancel 143' TERM

  if [ -n "${PIXELPATCH_LOCAL_ARCHIVE:-}" ]; then
    archive_path="$PIXELPATCH_LOCAL_ARCHIVE"
    [ -f "$archive_path" ] || err "PIXELPATCH_LOCAL_ARCHIVE not found: $archive_path"
    sha_path="${PIXELPATCH_LOCAL_SHA256:-${archive_path}.sha256}"
    [ -f "$sha_path" ] || err "checksum file not found: $sha_path"
    log "Installing PixelPatch from local archive ($target)..."
  else
    need_cmd curl
    resolve_version
    asset="pixelpatch-${version}-${target}.tar.gz"
    base_url="https://github.com/${REPO}/releases/download/${version}"
    archive_path="${tmpdir}/${asset}"
    sha_path="${tmpdir}/${asset}.sha256"

    log "Downloading PixelPatch ${version} for ${target}..."
    download -fsSL "${base_url}/${asset}" -o "$archive_path" || err "failed to download ${base_url}/${asset}"
    download -fsSL "${base_url}/${asset}.sha256" -o "$sha_path" || err "failed to download ${base_url}/${asset}.sha256"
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
  # Give the staged binary its final name. A late directory at the target
  # must not make mv place a hidden staging file inside the user's directory.
  stage="$(mktemp -d "${INSTALL_DIR}/.pixelpatch.tmp.XXXXXX")"
  tmp_dest="$stage/pixelpatch"
  cp "$extracted_bin" "$tmp_dest"
  chmod 755 "$tmp_dest"
  "$tmp_dest" --version >/dev/null || err "installed binary failed --version check"
  check_destination
  mv -f "$tmp_dest" "$INSTALL_DIR/"

  installed_version="$("$dest" --version)" || err "installed binary failed --version check"
  log "Installed to ${dest}"
  log "$installed_version"

  next_steps
}

main "$@"
