//! Read-only preflight for all files a command may write or keep on resume.
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::error::{PixelPatchError, Result};

#[cfg(unix)]
type FileId = (u64, u64);
#[cfg(windows)]
type FileId = same_file::Handle;

#[cfg(unix)]
fn file_id(path: &Path) -> Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).map_err(|e| PixelPatchError::path_io("stat", path, e))?;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn file_id(path: &Path) -> Result<FileId> {
    same_file::Handle::from_path(path).map_err(|e| PixelPatchError::path_io("identify", path, e))
}

// Match the batch collision policy for names that do not yet exist.
pub(crate) fn key(path: &Path) -> PathBuf {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        let folded = path.to_string_lossy().to_lowercase();
        #[cfg(target_os = "macos")]
        let folded = icu_normalizer::DecomposingNormalizer::new_nfd()
            .normalize(&folded)
            .into_owned();
        return PathBuf::from(folded);
    }
    path.to_owned()
}

fn conflict(path: &Path, other: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "output `{}` conflicts with `{}`",
        path.display(),
        other.display()
    ))
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(PixelPatchError::path_io("inspect", path, err)),
    }
}

/// Resolve symlinks before applying '..'. Keep track of every directory
/// creation a spelling such as 'new/../out' would require.
pub(crate) fn resolve_dir(path: &Path) -> Result<PathBuf> {
    resolve_parent(path, None, |_, _| Ok(()))
}

fn resolve_parent(
    path: &Path,
    output: Option<&Path>,
    mut visit: impl FnMut(&Path, bool) -> Result<()>,
) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut resolved = PathBuf::new();
    let mut components = absolute.components();
    while let Some(component) = components.next() {
        match component {
            Component::Prefix(_) | Component::RootDir => resolved.push(component),
            Component::CurDir => continue,
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => {
                resolved.push(name);
                if let Some(meta) = metadata(&resolved)? {
                    if meta.is_symlink() {
                        visit(&resolved, true)?;
                    }
                    resolved = fs::canonicalize(&resolved).map_err(|e| {
                        if meta.is_symlink()
                            && let Ok(target) = fs::read_link(&resolved)
                        {
                            let mut target = target.join(components.as_path());
                            if let Some(name) = output.and_then(Path::file_name) {
                                target.push(name);
                            }
                            return PixelPatchError::BatchConflict(format!(
                                "cannot resolve `{}` through link `{}` to `{}` ({e})",
                                output.unwrap_or(path).display(),
                                resolved.display(),
                                target.display()
                            ));
                        }
                        PixelPatchError::path_io("resolve directory", &resolved, e)
                    })?;
                    if !resolved.is_dir() {
                        return Err(conflict(output.unwrap_or(path), &resolved));
                    }
                }
                visit(&resolved, false)?;
            }
        }
    }
    Ok(resolved)
}

#[derive(Default)]
pub struct OutputPlan {
    root: Option<PathBuf>,
    inputs: HashMap<PathBuf, PathBuf>,
    outputs: HashMap<PathBuf, PathBuf>,
    directories: HashMap<PathBuf, PathBuf>,
    existing: HashMap<FileId, PathBuf>,
}

impl OutputPlan {
    /// An explicitly selected root may itself be a link. Reject redirects
    /// below it, including those on a sheet or report path.
    pub(crate) fn under_root(root: PathBuf) -> Self {
        Self {
            root: Some(root),
            ..Self::default()
        }
    }

    pub fn input(&mut self, path: &Path) -> Result<()> {
        let resolved = fs::canonicalize(path)
            .map_err(|e| PixelPatchError::path_io("resolve input", path, e))?;
        self.inputs
            .entry(key(&resolved))
            .or_insert_with(|| path.to_owned());
        self.existing
            .entry(file_id(path)?)
            .or_insert_with(|| path.to_owned());
        Ok(())
    }

    /// Only a matching image job can replace its own input. A hard link
    /// with another name is a conflict even when overwrite was requested.
    pub fn image(
        &mut self,
        path: &Path,
        input: &Path,
        overwrite: bool,
        resume: bool,
    ) -> Result<()> {
        self.reserve(path, "image", overwrite, resume, Some(input))
    }

    pub fn output(&mut self, path: &Path, label: &str, overwrite: bool) -> Result<()> {
        self.reserve(path, label, overwrite, false, None)
    }

    fn reserve(
        &mut self,
        path: &Path,
        label: &str,
        overwrite: bool,
        resume: bool,
        input: Option<&Path>,
    ) -> Result<()> {
        let name = path.file_name().ok_or_else(|| invalid_name(path))?;
        if !path
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes())
        {
            return Err(invalid_name(path));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = resolve_parent(parent, Some(path), |directory, is_link| {
            let key = key(directory);
            if is_link
                && let Some(root) = &self.root
                && key.starts_with(root)
                && key != *root
            {
                return Err(PixelPatchError::BatchConflict(format!(
                    "output `{}` under `{}` has a linked parent `{}`",
                    path.display(),
                    root.display(),
                    directory.display()
                )));
            }
            if let Some(file) = self.outputs.get(&key) {
                return Err(conflict(path, file));
            }
            self.directories
                .entry(key)
                .or_insert_with(|| path.to_owned());
            Ok(())
        })?;
        let destination = dir.join(name);
        let meta = metadata(&destination)?;
        if let Some(meta) = &meta
            && !meta.is_file()
        {
            if meta.is_symlink() {
                let target = fs::canonicalize(&destination)
                    .or_else(|_| fs::read_link(&destination))
                    .map_err(|e| PixelPatchError::path_io("read link", path, e))?;
                return Err(PixelPatchError::BatchConflict(format!(
                    "{label} `{}` is a symbolic link to `{}`",
                    path.display(),
                    target.display()
                )));
            }
            if meta.is_dir() {
                return Err(PixelPatchError::BatchConflict(format!(
                    "{label} `{}` is a directory, not a file",
                    path.display()
                )));
            }
            return Err(PixelPatchError::BatchConflict(format!(
                "{label} `{}` must be a regular file",
                path.display()
            )));
        }
        let resolved = if meta.is_some() {
            fs::canonicalize(&destination)
                .map_err(|e| PixelPatchError::path_io("resolve output", path, e))?
        } else {
            destination
        };
        let key = key(&resolved);
        if let Some(other) = self.outputs.get(&key) {
            return Err(duplicate(path, other, label));
        }
        if let Some(other) = self.directories.get(&key) {
            return Err(conflict(path, other));
        }
        let id = meta.as_ref().map(|_| file_id(&resolved)).transpose()?;
        let in_place = overwrite
            && input.is_some_and(|p| self.inputs.get(&key).is_some_and(|original| original == p))
            && id
                .as_ref()
                .and_then(|id| self.existing.get(id))
                .map(PathBuf::as_path)
                == input;
        if let Some(other) = self.inputs.get(&key)
            && !in_place
        {
            if input.is_some() && resume {
                return Err(duplicate(path, other, label));
            }
            return Err(conflict(path, other));
        }
        if let Some(id) = id {
            if let Some(other) = self.existing.get(&id)
                && !in_place
            {
                return Err(conflict(path, other));
            }
            if !overwrite && !resume {
                return Err(PixelPatchError::BatchConflict(format!(
                    "{label} already exists: `{}` (pass --overwrite to replace)",
                    path.display()
                )));
            }
            self.existing.insert(id, path.to_owned());
        }
        self.outputs.insert(key, path.to_owned());
        Ok(())
    }
}

fn duplicate(path: &Path, other: &Path, label: &str) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "multiple files would overwrite `{}` and `{}` ({label})",
        other.display(),
        path.display()
    ))
}

fn invalid_name(path: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!("expected a file name at `{}`", path.display()))
}
