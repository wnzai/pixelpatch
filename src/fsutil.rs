//! Crash-safe file output.
//!
//! Every file PixelPatch produces is written to a hidden temporary sibling,
//! flushed, and then renamed over the destination. A full disk, a permission
//! error, or an interrupted run therefore never leaves a truncated image at
//! the requested path, and a failed `--overwrite` keeps the previous file.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Suffix shared by every in-progress temporary file. It is not an image
/// extension, so batch and audit never pick up a leftover temp file.
pub const TEMP_SUFFIX: &str = ".pixelpatch-tmp";

fn temp_sibling(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".into());
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{name}.{}-{n}{TEMP_SUFFIX}", std::process::id());
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

/// Writes `bytes` to `path` atomically: either the complete new content is
/// visible at `path`, or `path` is left exactly as it was.
///
/// If `path` already exists, its permissions are carried over to the new file.
pub fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let bytes = bytes.as_ref();
    let tmp = temp_sibling(path);
    let result = (|| {
        let mut file: File = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        if let Ok(meta) = fs::metadata(path) {
            file.set_permissions(meta.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        return result;
    }
    sync_parent_dir(path);
    result
}

/// Flushes the directory entry created by the rename so it survives a power
/// loss. Best effort: some filesystems cannot fsync directories, and the file
/// content itself is already on disk, so errors are ignored.
#[cfg(unix)]
pub(crate) fn sync_parent_dir(path: &Path) {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
}

#[cfg(not(unix))]
pub(crate) fn sync_parent_dir(_path: &Path) {}
