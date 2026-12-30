//! Read-only preflight for all files a command may write or keep on resume.
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{ErrorKind, Read, Write};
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
        let folded = path
            .to_string_lossy()
            .to_lowercase()
            .replace('ς', "σ")
            .replace('ſ', "s");
        #[cfg(target_os = "macos")]
        let folded = icu_normalizer::DecomposingNormalizer::new_nfd()
            .normalize(&folded)
            .into_owned();
        return PathBuf::from(folded);
    }
    path.to_owned()
}

pub fn paths_equivalent(first: &Path, second: &Path) -> bool {
    key(first) == key(second)
}

pub fn has_image_extension(path: &Path) -> bool {
    crate::batch::is_supported_image(path)
        || crate::ops::unsupported_camera_extension(path).is_some()
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "tif"
                        | "tiff"
                        | "dng"
                        | "cr2"
                        | "cr3"
                        | "nef"
                        | "arw"
                        | "raf"
                        | "orf"
                        | "rw2"
                        | "jxl"
                        | "jp2"
                        | "j2k"
                )
            })
}

fn conflict(path: &Path, other: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "output `{}` conflicts with `{}`",
        diagnostic_path(path),
        diagnostic_path(other)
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
    resolve_parent(path, None, &mut |_, _| Ok(()))
}

fn resolve_parent(
    path: &Path,
    output: Option<&Path>,
    visit: &mut dyn FnMut(&Path, bool) -> Result<()>,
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
                    let canonical = fs::canonicalize(&resolved).map_err(|e| {
                        if meta.is_symlink()
                            && let Ok(target) = fs::read_link(&resolved)
                        {
                            let mut target = target.join(components.as_path());
                            if let Some(name) = output.and_then(Path::file_name) {
                                target.push(name);
                            }
                            return PixelPatchError::BatchConflict(format!(
                                "cannot resolve `{}` through link `{}` to `{}` ({e})",
                                diagnostic_path(output.unwrap_or(path)),
                                diagnostic_path(&resolved),
                                diagnostic_path(&target)
                            ));
                        }
                        PixelPatchError::path_io("resolve directory", &resolved, e)
                    })?;
                    // canonicalize follows the entire chain. Inspect each target
                    // component as well, including links reached via an alias.
                    if meta.is_symlink() {
                        let target = fs::read_link(&resolved)
                            .map_err(|e| PixelPatchError::path_io("read link", &resolved, e))?;
                        resolved.pop();
                        resolve_parent(&resolved.join(target), output, visit)?;
                    }
                    resolved = canonical;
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
    // Inputs read as a recipe, keyed like `inputs`, with the `-r` spelling.
    recipes: HashMap<PathBuf, PathBuf>,
    // A recipe the image scan also listed: (scanned spelling, `-r` spelling).
    scanned_recipe: Option<(PathBuf, PathBuf)>,
    directories: HashMap<PathBuf, PathBuf>,
    checked_overwrites: HashSet<PathBuf>,
    batch_destinations: HashSet<PathBuf>,
    existing: HashMap<FileId, PathBuf>,
    writes: Vec<PathBuf>,
}

/// A batch scan and its planned outputs, borrowed from the caller so the plan
/// keeps no second copy of either list. Only collision wording reads it.
#[derive(Clone, Copy)]
pub(crate) struct ImageJobs<'a> {
    pub(crate) inputs: &'a [PathBuf],
    pub(crate) outputs: &'a [PathBuf],
    pub(crate) output_dir: &'a Path,
}

impl<'a> ImageJobs<'a> {
    // The input of the earlier job that reserved `output`. Jobs reserve in
    // scan order and stop at the first conflict, so every job before
    // `before` holds its reservation and the first matching spelling won.
    fn reserved_by(&self, output: &Path, before: usize) -> Option<&'a Path> {
        let inputs = self.inputs;
        self.outputs[..before]
            .iter()
            .position(|planned| planned == output)
            .map(|index| inputs[index].as_path())
    }

    // True only when `other` is an image input whose own job writes the same
    // file, as when converting `a.jpg` in place next to `a.png`.
    fn maps_here(&self, other: &Path, key_here: &Path) -> bool {
        self.inputs
            .iter()
            .position(|input| input == other)
            .and_then(|index| fs::canonicalize(&self.outputs[index]).ok())
            .is_some_and(|planned| key(&planned) == key_here)
    }

    // Group planned outputs by name only, without filesystem queries, so a
    // conflict can name every input sharing an output, not just one pair.
    // Built on the error path from the whole scan, in scan order.
    fn shared_outputs(&self) -> Vec<(&'a Path, Vec<&'a Path>)> {
        let mut groups: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (index, output) in self.outputs.iter().enumerate() {
            let rel = output.strip_prefix(self.output_dir).unwrap_or(output);
            groups.entry(key(rel)).or_default().push(index);
        }
        let mut shared: Vec<_> = groups
            .into_values()
            .filter(|members| members.len() > 1)
            .collect();
        shared.sort();
        let (inputs, outputs) = (self.inputs, self.outputs);
        shared
            .into_iter()
            .map(|members| {
                let images = members.iter().map(|&i| inputs[i].as_path()).collect();
                (outputs[members[0]].as_path(), images)
            })
            .collect()
    }
}

enum Destination<'a> {
    Image {
        input: &'a Path,
        resume: bool,
        // The batch job being reserved, by index into the scan.
        job: Option<(ImageJobs<'a>, usize)>,
    },
    Output,
    Recipe,
    Report,
    AuditReport,
    BatchAuxiliary,
}

impl OutputPlan {
    /// An explicitly selected root may itself be a link. Reject redirects
    /// below it, including those on a sheet or report path.
    pub fn under_root(root: PathBuf) -> Self {
        Self {
            root: Some(root),
            ..Self::default()
        }
    }

    pub fn input(&mut self, path: &Path) -> Result<()> {
        let resolved = fs::canonicalize(path)
            .map_err(|e| PixelPatchError::path_io("resolve input", path, e))?;
        ensure_user_path(&resolved)?;
        self.inputs
            .entry(key(&resolved))
            .or_insert_with(|| path.to_owned());
        self.existing
            .entry(file_id(path)?)
            .or_insert_with(|| path.to_owned());
        Ok(())
    }

    /// Register a recipe file the command reads. Same checks as `input`.
    pub(crate) fn recipe(&mut self, path: &Path) -> Result<()> {
        let resolved = fs::canonicalize(path)
            .map_err(|e| PixelPatchError::path_io("resolve input", path, e))?;
        let key = key(&resolved);
        // Batch registers every scanned image before the recipe, so a known
        // file identity means the scan listed this very file, possibly under
        // a hard link or through a linked -r path. Compare identities, not
        // folded names: a case variant on a case-sensitive volume is a
        // different file and is not the recipe.
        if let Some(scanned) = self.existing.get(&file_id(path)?) {
            self.scanned_recipe = Some((scanned.clone(), path.to_owned()));
        }
        self.input(path)?;
        self.recipes.insert(key, path.to_owned());
        Ok(())
    }

    /// Reserve every batch image output in scan order. `jobs` stays borrowed
    /// only for this call and only words a conflict.
    pub(crate) fn images(&mut self, jobs: ImageJobs<'_>, overwrite: bool) -> Result<()> {
        assert_eq!(jobs.inputs.len(), jobs.outputs.len());
        for (index, (input, output)) in jobs.inputs.iter().zip(jobs.outputs).enumerate() {
            self.reserve(
                output,
                "image",
                overwrite,
                Destination::Image {
                    input,
                    resume: true,
                    job: Some((jobs, index)),
                },
            )?;
        }
        Ok(())
    }

    /// Reject a batch whose image scan also lists the recipe it reads. Runs
    /// after image reservations, so a combined collision keeps its wording,
    /// and before any output, staging directory or report exists.
    pub(crate) fn check_scanned_recipe(&self, scan: &[PathBuf]) -> Result<()> {
        match &self.scanned_recipe {
            Some((scanned, recipe)) => Err(scanned_recipe_only(
                &recipe_aliases(scan, scanned, recipe),
                recipe,
            )),
            None => Ok(()),
        }
    }

    // Word an image collision from the whole scan. When the scan also listed
    // the recipe, a single pair can hide the other half of the fix.
    fn duplicate_image(
        &self,
        jobs: &ImageJobs<'_>,
        first: &Path,
        second: &Path,
        earlier: &Path,
        path: &Path,
    ) -> PixelPatchError {
        if self.scanned_recipe.is_none() {
            return duplicate_image(first, second, earlier, path);
        }
        self.recipe_conflict(jobs, Some((first, second)), path)
    }

    // Report a scanned recipe from the whole scan: every alias of the recipe
    // and every real image group, however early the reservation stopped. A
    // collision between recipe aliases alone is no image group, so with no
    // real group this is the plain scanned-recipe rejection.
    fn recipe_conflict(
        &self,
        jobs: &ImageJobs<'_>,
        pair: Option<(&Path, &Path)>,
        path: &Path,
    ) -> PixelPatchError {
        let (scanned, recipe) = self
            .scanned_recipe
            .as_ref()
            .expect("only called for a scanned recipe");
        let aliases = recipe_aliases(jobs.inputs, scanned, recipe);
        let is_recipe = |input: &Path| aliases.contains(&input);
        let mut recipe_outputs = Vec::new();
        let mut pairs = Vec::new();
        for (output, inputs) in jobs.shared_outputs() {
            // Recipe aliases are never real images, so they never form or
            // join an image group.
            let images: Vec<&Path> = inputs.iter().copied().filter(|i| !is_recipe(i)).collect();
            if images.len() < inputs.len() && !images.is_empty() {
                recipe_outputs.push((output, images.clone()));
            }
            if images.len() > 1 {
                pairs.push((output, images));
            }
        }
        // The planned groups mirror the reservations. Keep the actual pair
        // if a filesystem rule joined names the plan kept apart.
        if recipe_outputs.is_empty()
            && pairs.is_empty()
            && let Some((first, second)) = pair
            && !is_recipe(first)
            && !is_recipe(second)
        {
            pairs.push((path, vec![first, second]));
        }
        if recipe_outputs.is_empty() && pairs.is_empty() {
            return scanned_recipe_only(&aliases, recipe);
        }
        // Without an image pair, the reservation stopped on a recipe alias.
        // Headline a real collision instead.
        let path = match pair {
            Some(_) => path,
            None => recipe_outputs
                .iter()
                .chain(&pairs)
                .next()
                .map_or(path, |g| g.0),
        };
        scanned_recipe_collision(&aliases, recipe, &recipe_outputs, &pairs, path)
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
        self.reserve(
            path,
            "image",
            overwrite,
            Destination::Image {
                input,
                resume,
                job: None,
            },
        )?;
        Ok(())
    }

    pub fn output(&mut self, path: &Path, label: &str, overwrite: bool) -> Result<()> {
        self.reserve(path, label, overwrite, Destination::Output)?;
        Ok(())
    }

    pub fn recipe_output(&mut self, path: &Path, label: &str, overwrite: bool) -> Result<()> {
        self.reserve(path, label, overwrite, Destination::Recipe)?;
        Ok(())
    }

    pub fn report_output(&mut self, path: &Path, label: &str, overwrite: bool) -> Result<bool> {
        self.reserve(path, label, overwrite, Destination::AuditReport)
    }

    pub(crate) fn attachment_report_output(
        &mut self,
        path: &Path,
        label: &str,
        overwrite: bool,
    ) -> Result<bool> {
        self.reserve(path, label, overwrite, Destination::Report)
    }

    pub(crate) fn batch_auxiliaries(
        &mut self,
        sheet: Option<&Path>,
        report: Option<&Path>,
        overwrite: bool,
    ) -> Result<()> {
        let mut occupied = Vec::new();
        for (flag, label, path) in [
            ("--contact-sheet", "contact sheet", sheet),
            ("--audit-report", "--audit-report", report),
        ] {
            let Some(path) = path else { continue };
            if overwrite {
                if flag == "--audit-report" {
                    self.attachment_report_output(path, label, true)?;
                } else {
                    self.output(path, label, true)?;
                }
                continue;
            }
            // A mixed diagnostic names the option in its outer context.
            let error_label = if occupied.is_empty() {
                label
            } else {
                "destination"
            };
            let destination = if flag == "--audit-report" {
                Destination::Report
            } else {
                Destination::BatchAuxiliary
            };
            match self.reserve(path, error_label, false, destination) {
                Ok(true) => {
                    occupied.push(format!("{flag} `{}` already exists", diagnostic_path(path)))
                }
                Ok(false) => {}
                Err(err) if occupied.is_empty() => return Err(err),
                Err(err) => {
                    return Err(PixelPatchError::BatchConflict(format!(
                        "{}\nAdditional destination error for {flag}: {err}\nResolve both destination errors before retrying.",
                        occupied.join("; ")
                    )));
                }
            }
        }
        if !occupied.is_empty() {
            return Err(PixelPatchError::BatchConflict(format!(
                "{}. To keep existing files, choose new paths only for the listed options. --overwrite also rewrites existing batch images",
                occupied.join("; ")
            )));
        }
        Ok(())
    }

    /// Check both destinations through the normal alias and link checks before
    /// reporting occupied names. Never allow a verified batch to reuse them.
    pub(crate) fn verified_auxiliaries(
        &mut self,
        sheet: Option<&Path>,
        report: Option<&Path>,
    ) -> Result<()> {
        let mut occupied = Vec::new();
        for (flag, path) in [("--contact-sheet", sheet), ("--audit-report", report)] {
            if let Some(path) = path
                && self.reserve(
                    path,
                    flag,
                    false,
                    if flag == "--audit-report" {
                        Destination::Report
                    } else {
                        Destination::BatchAuxiliary
                    },
                )?
            {
                occupied.push(format!("{flag} `{}` already exists", diagnostic_path(path)));
            }
        }
        if !occupied.is_empty() {
            return Err(PixelPatchError::BatchConflict(format!(
                "{}. To keep existing files, choose new paths for the listed options and retry with --verify-existing",
                occupied.join("; ")
            )));
        }
        Ok(())
    }

    /// Returns whether the destination already exists.
    fn reserve(
        &mut self,
        path: &Path,
        label: &str,
        overwrite: bool,
        kind: Destination<'_>,
    ) -> Result<bool> {
        let (input, resume, job) = match kind {
            Destination::Image { input, resume, job } => (Some(input), resume, job),
            Destination::Output
            | Destination::Recipe
            | Destination::Report
            | Destination::AuditReport
            | Destination::BatchAuxiliary => (None, false, None),
        };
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
        let dir = resolve_parent(parent, Some(path), &mut |directory, is_link| {
            let key = key(directory);
            if is_link
                && let Some(root) = &self.root
                && key.starts_with(root)
                && key != *root
            {
                return Err(PixelPatchError::BatchConflict(format!(
                    "output `{}` under `{}` has a linked parent `{}`",
                    diagnostic_path(path),
                    diagnostic_path(root),
                    diagnostic_path(directory)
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
        ensure_user_path(&dir)?;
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
                    diagnostic_path(path),
                    diagnostic_path(&target)
                )));
            }
            if meta.is_dir() {
                return Err(PixelPatchError::BatchConflict(format!(
                    "{label} `{}` is a directory, not a file",
                    diagnostic_path(path)
                )));
            }
            return Err(PixelPatchError::BatchConflict(format!(
                "{label} `{}` must be a regular file",
                diagnostic_path(path)
            )));
        }
        let resolved = if meta.is_some() {
            fs::canonicalize(&destination)
                .map_err(|e| PixelPatchError::path_io("resolve output", path, e))?
        } else {
            destination
        };
        if overwrite && meta.is_some() && self.checked_overwrites.insert(dir.clone()) {
            check_staging_children(&dir, false)?;
        }
        if resume {
            self.batch_destinations.insert(dir.clone());
        }
        let key = key(&resolved);
        if let Some(other) = self.outputs.get(&key) {
            if let Some(input) = input
                && let Some((jobs, index)) = &job
                && let Some(first) = jobs.reserved_by(other, *index)
            {
                return Err(self.duplicate_image(jobs, first, input, other, path));
            }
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
                if input == Some(other.as_path())
                    && let Some(first) = id.as_ref().and_then(|id| self.existing.get(id))
                    && first != other
                {
                    // The shared file is the recipe: no image can be edited
                    // here, and a separate output would still scan it.
                    if let Some((scanned, _)) = &self.scanned_recipe
                        && scanned == first
                        && let Some((jobs, _)) = job
                    {
                        return Err(self.recipe_conflict(&jobs, None, path));
                    }
                    return Err(PixelPatchError::BatchConflict(format!(
                        "cannot edit `{}` and `{}` in place because they share the same file. \
                         Use a separate output directory, or back up both paths and verify \
                         independent copies before retrying in place",
                        diagnostic_path(first),
                        diagnostic_path(other)
                    )));
                }
                // Another input already owns this name and also maps to it.
                if let Some(input) = input
                    && input != other
                    && let Some((jobs, _)) = &job
                    && jobs.maps_here(other, &key)
                {
                    return Err(self.duplicate_image(jobs, other, input, other, path));
                }
                if let Some(input) = input
                    && self.recipes.contains_key(&key)
                {
                    return Err(overwrites_recipe(input, path, other));
                }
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
            if matches!(
                kind,
                Destination::Recipe | Destination::Report | Destination::AuditReport
            ) && has_image_extension(path)
            {
                let noun = if matches!(kind, Destination::Recipe) {
                    "recipe output path"
                } else {
                    label
                };
                return Err(PixelPatchError::BatchConflict(format!(
                    "{noun} {} has an image extension; choose an unused .json path",
                    diagnostic_path(path),
                )));
            }
            if !overwrite
                && !resume
                && !matches!(kind, Destination::BatchAuxiliary | Destination::Report)
            {
                return Err(PixelPatchError::BatchConflict(format!(
                    "{label} already exists: `{}`; choose a new output path. Only after confirming intentional replacement, pass --overwrite to replace the existing file",
                    diagnostic_path(path)
                )));
            }
            self.existing.insert(id, path.to_owned());
        }
        if matches!(
            kind,
            Destination::Recipe | Destination::Report | Destination::AuditReport
        ) && meta.is_none()
            && has_image_extension(path)
        {
            let noun = if matches!(kind, Destination::Recipe) {
                "recipe output path"
            } else {
                label
            };
            return Err(PixelPatchError::BatchConflict(format!(
                "{noun} {} has an image extension; choose an unused .json path",
                diagnostic_path(path),
            )));
        }
        if overwrite || meta.is_none() {
            self.writes.push(path.to_owned());
        }
        self.outputs.insert(key, path.to_owned());
        Ok(meta.is_some())
    }

    pub(crate) fn publishing_transactions(&self) -> impl Iterator<Item = PathBuf> + '_ {
        // Inspect only actual image destinations, once per directory and
        // before the current batch creates any staging directories.
        self.batch_destinations
            .iter()
            .flat_map(|dir| publishing_transactions(dir))
    }
}

// Preserve readable Unicode and distinguish literal escapes from control
// characters and invalid bytes. Only the surrounding backticks delimit paths.
pub(crate) fn diagnostic_path(path: &Path) -> String {
    let mut escaped = String::new();
    for chunk in path.as_os_str().as_encoded_bytes().utf8_chunks() {
        push_escaped(&mut escaped, chunk.valid());
        for byte in chunk.invalid() {
            write!(escaped, r"\x{byte:02x}").unwrap();
        }
    }
    escaped
}

fn push_escaped(escaped: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '`' => escaped.push_str(r"\x60"),
            #[cfg(windows)]
            '\\' => escaped.push(ch),
            '\'' | '"' => escaped.push(ch),
            _ => push_char(escaped, ch),
        }
    }
}

// Escape what can break or hide a line: controls (newline, tab, ESC) and
// whitespace other than a plain space, such as U+2028 and U+2029. Other
// characters, including combining accents in decomposed names, stay as text.
fn push_char(escaped: &mut String, ch: char) {
    if ch == '\\' || ch.is_control() || (ch.is_whitespace() && ch != ' ') {
        escaped.extend(ch.escape_debug());
    } else {
        escaped.push(ch);
    }
}

/// Escape a path for a one-line diagnostic with the `diagnostic_path` rules.
pub fn display_path(path: &Path) -> String {
    diagnostic_path(path)
}

/// Escape a path that was already rendered with `Path::display`, with the
/// `diagnostic_path` rules, so a terminal listing keeps one item per line and
/// tabs, newlines and literal backslashes stay distinct. Only for display:
/// never store or serialize the result.
pub fn display_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    push_escaped(&mut escaped, text);
    escaped
}

/// Escape each occurrence of `paths` in `message` like `display_text`, and
/// only control characters elsewhere. Text that already holds escaped paths,
/// such as a conflict diagnostic, is therefore not escaped twice.
pub fn display_message(message: &str, paths: &[&str]) -> String {
    let mut paths: Vec<&str> = paths.iter().copied().filter(|p| !p.is_empty()).collect();
    // Prefer the longest match, so a full path wins over its file name.
    paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut escaped = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(ch) = rest.chars().next() {
        if let Some(path) = paths.iter().find(|p| rest.starts_with(**p)) {
            push_escaped(&mut escaped, path);
            rest = &rest[path.len()..];
            continue;
        }
        if ch.is_control() {
            escaped.extend(ch.escape_debug());
        } else {
            escaped.push(ch);
        }
        rest = &rest[ch.len_utf8()..];
    }
    escaped
}

fn duplicate(path: &Path, other: &Path, label: &str) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "multiple files would overwrite `{}` and `{}` ({label})",
        diagnostic_path(other),
        diagnostic_path(path)
    ))
}

// Name both sources. Folding or another spelling can hide why two names
// map to one destination, so show each output spelling when they differ.
fn duplicate_image(first: &Path, second: &Path, earlier: &Path, path: &Path) -> PixelPatchError {
    let earlier = diagnostic_path(earlier);
    let path = diagnostic_path(path);
    let outputs = if earlier == path {
        format!("`{path}`")
    } else {
        format!("`{earlier}` and `{path}`")
    };
    // Scan order, independent of which job reached the name first.
    let (first, second) = if first <= second {
        (first, second)
    } else {
        (second, first)
    };
    PixelPatchError::BatchConflict(format!(
        "multiple files would overwrite {outputs} (image): inputs `{}` and `{}` both map to this output. \
         Nothing was written. To keep independent copies, move them into separate subdirectories \
         and run with --recursive to keep that layout, or rename one copy. \
         --overwrite cannot keep both and is not recommended here",
        diagnostic_path(first),
        diagnostic_path(second)
    ))
}

fn quoted(paths: &[&Path]) -> String {
    let quoted: Vec<String> = paths
        .iter()
        .map(|path| format!("`{}`", diagnostic_path(path)))
        .collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

// The recipe sits in the scanned input directory under an image name, so the
// scan lists it as an image too. Name it and every real image collision, so
// one retry can fix both. Changing only -o or splitting keeps it scanned.
fn scanned_recipe_collision(
    aliases: &[&Path],
    recipe: &Path,
    recipe_outputs: &[(&Path, Vec<&Path>)],
    pairs: &[(&Path, Vec<&Path>)],
    path: &Path,
) -> PixelPatchError {
    let mut message = format!(
        "multiple files would overwrite `{}` (image). Nothing was written. \
         The input scan includes the recipe {}",
        diagnostic_path(path),
        recipe_names(aliases, recipe)
    );
    if recipe_outputs.is_empty() {
        message.push_str(" as an image");
    } else {
        let groups: Vec<String> = recipe_outputs
            .iter()
            .map(|(output, images)| {
                format!(
                    "{} {} {} map to `{}`",
                    if images.len() == 1 { "input" } else { "inputs" },
                    quoted(images),
                    if images.len() == 1 { "both" } else { "all" },
                    diagnostic_path(output)
                )
            })
            .collect();
        write!(message, ", so it and {}", groups.join("; it and ")).unwrap();
    }
    message.push_str(". In an independent copy, ");
    message.push_str(move_recipe_advice(aliases));
    message.push_str(" and update -r to that path.");
    if !pairs.is_empty() {
        let pairs: Vec<String> = pairs
            .iter()
            .map(|(output, images)| {
                format!("{} map to `{}`", quoted(images), diagnostic_path(output))
            })
            .collect();
        write!(
            message,
            " Separate images also share an output: {}. In the same copy, move those \
             images into separate subdirectories and run with --recursive, or rename \
             all but one.",
            pairs.join("; ")
        )
        .unwrap();
    }
    message.push_str(
        " Then retry with a new empty output directory. \
         Changing only -o or only splitting directories keeps the recipe in the scan",
    );
    PixelPatchError::BatchConflict(message)
}

// Every scanned name that is the recipe file itself, in scan order. Only run
// once a conflict is reported: it inspects each scanned path. A recipe with
// a single link needs no inspection. On Windows the link count is unknown.
fn recipe_aliases<'a>(scan: &'a [PathBuf], first: &'a Path, recipe: &Path) -> Vec<&'a Path> {
    let Ok(id) = file_id(recipe) else {
        return vec![first];
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if fs::metadata(recipe).is_ok_and(|meta| meta.nlink() <= 1) {
            return vec![first];
        }
    }
    let mut aliases: Vec<&Path> = scan
        .iter()
        .map(PathBuf::as_path)
        .filter(|path| *path == first || file_id(path).is_ok_and(|other| other == id))
        .collect();
    if aliases.is_empty() {
        aliases.push(first);
    }
    aliases
}

// `in/b.png`, or `in/b.png` and `in/sub/c.png` (the same file), plus the -r
// spelling when it differs from every scanned name.
fn recipe_names(aliases: &[&Path], recipe: &Path) -> String {
    let mut names = quoted(aliases);
    let given = diagnostic_path(recipe);
    let shown = aliases.iter().any(|alias| diagnostic_path(alias) == given);
    match (aliases.len() > 1, shown) {
        (true, true) => names.push_str(" (the same file)"),
        (true, false) => write!(names, " (the same file, given as -r `{given}`)").unwrap(),
        (false, true) => {}
        (false, false) => write!(names, " (given as -r `{given}`)").unwrap(),
    }
    names
}

// Each caller appends its own "update -r to that path" clause.
fn move_recipe_advice(aliases: &[&Path]) -> &'static str {
    if aliases.len() > 1 {
        "move every listed name outside the scanned input directory (a plain copy \
         turns these links into separate files), keep a single copy with a .json name"
    } else {
        "move the recipe outside the scanned input directory with a .json name"
    }
}

fn scanned_recipe_only(aliases: &[&Path], recipe: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "the input scan includes the recipe {}, so the batch would also process it as \
         an image. Nothing was written. In an independent copy, {}, update -r to that \
         path, and retry with a new empty output directory. Changing only -o keeps the \
         recipe in the scan",
        recipe_names(aliases, recipe),
        move_recipe_advice(aliases)
    ))
}

fn overwrites_recipe(input: &Path, path: &Path, recipe: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "multiple files would overwrite `{}` (image): the output for input `{}` is the \
         recipe `{}` that this batch reads. Nothing was written. Choose an output \
         directory that does not contain the recipe, or move the recipe elsewhere",
        diagnostic_path(path),
        diagnostic_path(input),
        diagnostic_path(recipe)
    ))
}

fn invalid_name(path: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "expected a file name at `{}`",
        diagnostic_path(path)
    ))
}

const PREFIX: &str = ".pixelpatch-";
const MARKER: &str = "pixelpatch-transaction-v1";
const PREPARING: &[u8] = b"preparing";

fn create_marker(dir: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Scans must be able to read the marker while its writer is alive.
        options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    let mut marker = options.open(dir.join(MARKER))?;
    #[cfg(unix)]
    rustix::fs::flock(&marker, rustix::fs::FlockOperation::LockExclusive)
        .map_err(std::io::Error::from)?;
    marker.write_all(PREPARING)?;
    Ok(marker)
}

fn staging_name(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(PREFIX))
        .is_some_and(|suffix| {
            suffix.len() == 6 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}

const RETRY_GUIDANCE: &str = "Wait for all writers to exit. Retry only failed items if all writers exited normally, no transaction remains and you verified the originals and targets. Otherwise stop and preserve all files and directories. Consider manual recovery only after confirming an interruption and verifying trusted backups.";

fn ambiguous(dir: &Path) -> PixelPatchError {
    PixelPatchError::BatchConflict(format!(
        "ambiguous PixelPatch transaction at `{}`. {RETRY_GUIDANCE} A matching name or hard link cannot identify a backup. old/ may be absent or empty.",
        diagnostic_path(dir)
    ))
}

// The private directory disappears on failure. Identify the user's output.
fn initialize_staging(dir: &Path, output: &Path) -> Result<fs::File> {
    let marker = create_marker(dir)
        .map_err(|e| PixelPatchError::path_io("create staging marker for", output, e))?;
    for part in ["new", "old"] {
        fs::create_dir(dir.join(part))
            .map_err(|e| PixelPatchError::path_io("create staging directory for", output, e))?;
    }
    Ok(marker)
}

fn publishing_marker(dir: &Path) -> Result<Option<bool>> {
    let marker = dir.join(MARKER);
    let Some(meta) = metadata(&marker)? else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Err(ambiguous(dir));
    }
    let mut contents = Vec::new();
    fs::File::open(&marker)
        .map_err(|_| ambiguous(dir))?
        .take(32)
        .read_to_end(&mut contents)?;
    match contents.as_slice() {
        PREPARING => Ok(Some(false)),
        b"preparingpublishing" => Ok(Some(true)),
        _ => Err(ambiguous(dir)),
    }
}

pub(crate) fn is_staging(dir: &Path) -> Result<bool> {
    if !staging_name(dir) {
        return Ok(false);
    }
    if publishing_marker(dir)?.is_some() {
        // A marker alone must not hide a photo collection. The writer creates
        // both staging directories before reserving any files and removes
        // them only after the staged files and backups are gone.
        let mut parts = 0;
        let mut populated = false;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if name == "new" || name == "old" {
                if !entry.file_type()?.is_dir() {
                    return Err(ambiguous(dir));
                }
                parts += 1;
                for file in fs::read_dir(entry.path())? {
                    if !file?.file_type()?.is_file() {
                        return Err(ambiguous(dir));
                    }
                    populated = true;
                }
            } else if !entry.file_type()?.is_file()
                || crate::batch::is_supported_image(&entry.path())
                || crate::ops::unsupported_camera_extension(&entry.path()).is_some()
            {
                return Err(ambiguous(dir));
            }
        }
        if populated && parts != 2 {
            return Err(ambiguous(dir));
        }
        return Ok(true);
    }
    // A legacy reservation and a user's version folder can have identical
    // names, contents and hard links. Only a validated marker permits skipping.
    for part in ["new", "old"] {
        if !metadata(&dir.join(part))?.is_some_and(|m| m.is_dir()) {
            return Ok(false);
        }
    }
    for part in ["new", "old"] {
        if fs::read_dir(dir.join(part))?.next().transpose()?.is_some() {
            return Err(ambiguous(dir));
        }
    }
    Ok(false)
}

pub(crate) fn ensure_user_path(path: &Path) -> Result<()> {
    for dir in path.ancestors() {
        if is_staging(dir)? {
            return Err(PixelPatchError::BatchConflict(format!(
                "path `{}` is inside a PixelPatch transaction; preserve recovery files in `{}`",
                diagnostic_path(path),
                diagnostic_path(dir)
            )));
        }
    }
    Ok(())
}

/// Single-file reads bypass directory traversal, so also inspect siblings.
pub fn check_image_path(path: &Path) -> Result<()> {
    let resolved = fs::canonicalize(path)?;
    ensure_user_path(&resolved)?;
    check_staging_children(resolved.parent().unwrap(), false)
}

fn may_have_published(dir: &Path) -> Result<bool> {
    if publishing_marker(dir)? != Some(false) {
        return Ok(true);
    }
    #[cfg(unix)]
    {
        let file = fs::File::open(dir.join(MARKER))?;
        if rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockShared).is_err() {
            return Ok(true);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        // Denying write sharing conflicts with an active marker writer.
        if fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(dir.join(MARKER))
            .is_err()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn check_source(parent: &Path) -> Result<()> {
    check_staging_children(parent, true)
}

fn publishing_transactions(parent: &Path) -> impl Iterator<Item = PathBuf> {
    // An advisory must not turn a skipped file or a new destination into
    // a preflight failure. Only report validated publication markers.
    fs::read_dir(parent)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|ty| ty.is_dir()))
        .map(|entry| entry.path())
        .filter(|dir| {
            staging_name(dir)
                && matches!(publishing_marker(dir), Ok(Some(true)))
                && matches!(is_staging(dir), Ok(true))
        })
}

fn check_staging_children(parent: &Path, processing: bool) -> Result<()> {
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        let dir = entry.path();
        if staging_name(&dir)
            && entry.file_type()?.is_dir()
            && is_staging(&dir)?
            && processing
            && may_have_published(&dir)?
        {
            return Err(PixelPatchError::BatchConflict(format!(
                "unsafe source: active or partially published transaction in `{}`. {RETRY_GUIDANCE} old/ may be absent or empty.",
                diagnostic_path(&dir)
            )));
        }
    }
    Ok(())
}

/// Hold a directory lock across preflight, image reads and publication.
/// The directory inode survives replacement of individual image files.
#[derive(Default)]
pub struct SourceGuard {
    parents: HashMap<PathBuf, bool>,
    #[cfg(unix)]
    locks: Vec<fs::File>,
    #[cfg(windows)]
    locks: Vec<std::os::windows::io::OwnedHandle>,
}

impl SourceGuard {
    pub fn lock_image(&mut self, path: &Path, exclusive: bool) -> Result<()> {
        let resolved = fs::canonicalize(path)?;
        ensure_user_path(&resolved)?;
        self.lock_directory(resolved.parent().unwrap(), exclusive)
    }

    pub fn lock_directory(&mut self, path: &Path, exclusive: bool) -> Result<()> {
        let parent = fs::canonicalize(path)?;
        if let Some(&held_exclusive) = self.parents.get(&parent) {
            if exclusive && !held_exclusive {
                return Err(PixelPatchError::BatchConflict(format!(
                    "cannot upgrade shared lock on image directory `{}`",
                    diagnostic_path(&parent)
                )));
            }
            return Ok(());
        }
        let lock = lock_directory(&parent, exclusive).map_err(|e| {
            PixelPatchError::BatchConflict(format!(
                "cannot lock image directory `{}` ({e}). {RETRY_GUIDANCE} Run apply --overwrite jobs for the same source directory one at a time.",
                diagnostic_path(&parent)
            ))
        })?;
        check_source(&parent)?;
        self.parents.insert(parent, exclusive);
        self.locks.push(lock);
        Ok(())
    }
}

#[cfg(unix)]
fn lock_directory(parent: &Path, exclusive: bool) -> std::io::Result<fs::File> {
    use rustix::fs::FlockOperation;
    let dir = fs::File::open(parent)?;
    let operation = if exclusive {
        FlockOperation::NonBlockingLockExclusive
    } else {
        FlockOperation::NonBlockingLockShared
    };
    rustix::fs::flock(&dir, operation).map_err(std::io::Error::from)?;
    Ok(dir)
}

#[cfg(windows)]
fn lock_directory(
    parent: &Path,
    exclusive: bool,
) -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{
        ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx, SYNCHRONIZE,
    };
    use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW};

    // Directory identity survives image replacement and unifies drive aliases,
    // junctions and alternate spellings without creating files in the input.
    let directory = same_file::Handle::from_path(parent)?;
    let mut id = FILE_ID_INFO::default();
    // SAFETY: directory owns a live handle and id is a writable FILE_ID_INFO.
    if unsafe {
        GetFileInformationByHandleEx(
            directory.as_raw_handle(),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let name = |writer: bool| {
        format!(
            "Global\\PixelPatch-source-{:016x}-{:032x}-{}",
            id.VolumeSerialNumber,
            u128::from_le_bytes(id.FileId.Identifier),
            if writer { "writer" } else { "readers" }
        )
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>()
    };

    // Use object lifetime, not thread ownership. Publish our presence before
    // checking the opposite mode, so a racing reader and writer cannot both
    // pass. Only one writer may create its object. The kernel releases handles
    // on process exit, including termination during an edit.
    let own = name(exclusive);
    // SAFETY: names are NUL-terminated and handles are non-inheritable.
    let raw = unsafe { CreateMutexW(std::ptr::null(), 0, own.as_ptr()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: read the creation status immediately, before any other Win32 call.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: CreateMutexW returned a new owned handle, even for an existing object.
    let guard = unsafe { OwnedHandle::from_raw_handle(raw) };
    if exclusive && existed {
        return Err(ErrorKind::WouldBlock.into());
    }
    let opposite = name(!exclusive);
    // SAFETY: opposite remains valid throughout the call.
    let raw = unsafe { OpenMutexW(SYNCHRONIZE, 0, opposite.as_ptr()) };
    if !raw.is_null() {
        // SAFETY: OpenMutexW returned an owned handle.
        drop(unsafe { OwnedHandle::from_raw_handle(raw) });
        return Err(ErrorKind::WouldBlock.into());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_FILE_NOT_FOUND as i32) {
        return Err(error);
    }
    Ok(guard)
}

/// A private staging directory per destination parent keeps all renames on
/// the same filesystem. Reserve the actual basenames exclusively, so the
/// filesystem decides which spellings collide, even for brand-new outputs.
#[derive(Default)]
pub struct Transaction {
    directories: Vec<PathBuf>,
    staging: HashMap<PathBuf, Staging>,
    reserved: HashMap<PathBuf, Reservation>,
    ready: Vec<Staged>,
    committed: bool,
}

struct Reservation {
    source: PathBuf,
    // Never publish earlier items after an unsuccessful write. Unused
    // reservations are normal when a batch skips an undecodable input.
    attempted: bool,
}

struct Staged {
    destination: PathBuf,
    source: PathBuf,
    backup: Option<PathBuf>,
}

struct Staging {
    marker: fs::File,
    dir: PathBuf,
}

impl Staging {
    fn cleanup(self) {
        // Only remove empty directories. Keep the marker visible until the
        // image data is gone, and leave unfamiliar files for inspection.
        for part in ["new", "old"] {
            if fs::remove_dir(self.dir.join(part)).is_err() {
                return;
            }
        }
        drop(self.marker);
        let _ = fs::remove_file(self.dir.join(MARKER));
        let _ = fs::remove_dir(self.dir);
    }
}

impl OutputPlan {
    pub fn prepare(self) -> Result<Transaction> {
        let mut tx = Transaction::default();
        let mut names: HashMap<FileId, PathBuf> = HashMap::new();
        for path in self.writes {
            let parent = path.parent().unwrap_or(Path::new("."));
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            let dir = resolve_parent(parent, Some(&path), &mut |directory, is_link| {
                if !is_link && metadata(directory)?.is_none() {
                    fs::create_dir(directory)
                        .map_err(|e| PixelPatchError::path_io("create directory for", &path, e))?;
                    tx.directories.push(directory.to_owned());
                }
                Ok(())
            })?;
            let dir = fs::canonicalize(&dir)
                .map_err(|e| PixelPatchError::path_io("resolve directory for", &path, e))?;
            if !tx.staging.contains_key(&dir) {
                let temp = tempfile::Builder::new()
                    .prefix(PREFIX)
                    .rand_bytes(6)
                    .tempdir_in(&dir)
                    .map_err(|e| PixelPatchError::path_io("stage", &path, e))?;
                let marker = initialize_staging(temp.path(), &path)?;
                tx.staging.insert(
                    dir.clone(),
                    Staging {
                        marker,
                        dir: temp.keep(),
                    },
                );
            }
            let staged = tx.staging[&dir]
                .dir
                .join("new")
                .join(path.file_name().unwrap());
            if let Err(e) = fs::File::create_new(&staged) {
                if e.kind() == ErrorKind::AlreadyExists
                    && let Some(other) = names.get(&file_id(&staged)?)
                {
                    return Err(duplicate(&path, other, "output"));
                }
                return Err(PixelPatchError::path_io("reserve", &path, e));
            }
            tx.reserved.insert(
                path.clone(),
                Reservation {
                    source: staged,
                    attempted: false,
                },
            );
            names.insert(file_id(&tx.reserved[&path].source)?, path);
        }
        Ok(tx)
    }
}

impl Transaction {
    pub fn stage(&mut self, path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
        self.stage_with(path, |file| Ok(file.write_all(bytes.as_ref())?))
    }

    /// Write into the already reserved file. Only a completed and synced
    /// write may acquire a backup and join the publication list.
    pub(crate) fn stage_with<T>(
        &mut self,
        path: &Path,
        write: impl FnOnce(&mut fs::File) -> Result<T>,
    ) -> Result<T> {
        let reservation = self
            .reserved
            .get_mut(path)
            .ok_or_else(|| invalid_name(path))?;
        reservation.attempted = true;
        let source = &reservation.source;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(source)
            .map_err(|e| PixelPatchError::path_io("stage", path, e))?;
        let value = write(&mut file).map_err(|err| match err {
            PixelPatchError::Io(cause) => PixelPatchError::path_io("write", path, cause),
            other => other,
        })?;
        file.flush()
            .map_err(|e| PixelPatchError::path_io("flush", path, e))?;
        let existing = metadata(path)?;
        if let Some(meta) = &existing {
            // Windows refuses to remove read-only files, including staged
            // copies and backup links. Fail before creating either.
            #[cfg(windows)]
            if meta.permissions().readonly() {
                return Err(PixelPatchError::path_io(
                    "overwrite",
                    path,
                    std::io::Error::new(ErrorKind::PermissionDenied, "read-only destination"),
                ));
            }
            file.set_permissions(meta.permissions())
                .map_err(|e| PixelPatchError::path_io("set permissions for", path, e))?;
        }
        file.sync_all()
            .map_err(|e| PixelPatchError::path_io("flush", path, e))?;
        let backup = if existing.is_some() {
            let backup = source
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("old")
                .join(path.file_name().unwrap());
            fs::hard_link(path, &backup)
                .map_err(|e| PixelPatchError::path_io("back up", path, e))?;
            Some(backup)
        } else {
            None
        };
        self.ready.push(Staged {
            destination: path.to_owned(),
            source: self.reserved.remove(path).unwrap().source,
            backup,
        });
        Ok(value)
    }

    pub fn commit(mut self) -> Result<()> {
        if let Some((path, _)) = self.reserved.iter().find(|(_, entry)| entry.attempted) {
            return Err(PixelPatchError::BatchConflict(format!(
                "incomplete staged write for `{}`",
                path.display()
            )));
        }
        // Mark every parent before the first rename. After a crash, a retry
        // cannot assume a non-idempotent edit is safe in any of these folders.
        for staging in self.staging.values_mut() {
            staging.marker.write_all(b"publishing")?;
            staging.marker.sync_all()?;
        }
        for (index, item) in self.ready.iter().enumerate() {
            if let Err(e) = fs::rename(&item.source, &item.destination) {
                let error = PixelPatchError::path_io("publish", &item.destination, e);
                let mut failures = Vec::new();
                for previous in self.ready[..index].iter().rev() {
                    let result = match &previous.backup {
                        Some(backup) => fs::rename(backup, &previous.destination),
                        None => fs::remove_file(&previous.destination),
                    };
                    if let Err(err) = result {
                        failures.push(format!("{}: {err}", previous.destination.display()));
                    }
                }
                if !failures.is_empty() {
                    let recovery: Vec<_> = self
                        .staging
                        .drain()
                        .map(|(_, staging)| staging.dir)
                        .collect();
                    // Leave the entire transaction intact for manual recovery.
                    self.reserved.clear();
                    self.ready.clear();
                    return Err(PixelPatchError::BatchConflict(format!(
                        "{error}; rollback failed for {}; recovery directories: {recovery:?}",
                        failures.join(", ")
                    )));
                }
                return Err(error);
            }
        }
        self.committed = true;
        for item in &self.ready {
            crate::fsutil::sync_parent_dir(&item.destination);
        }
        Ok(())
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        for reservation in self.reserved.values() {
            let _ = fs::remove_file(&reservation.source);
        }
        for item in &self.ready {
            let _ = fs::remove_file(&item.source);
            if let Some(backup) = &item.backup {
                let _ = fs::remove_file(backup);
            }
        }
        for (_, staging) in self.staging.drain() {
            staging.cleanup();
        }
        if !self.committed {
            for directory in self.directories.iter().rev() {
                let _ = fs::remove_dir(directory);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_setup_names_the_output_and_preserves_the_cause() {
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join("相册 report.json");
        fs::write(&output, b"previous").unwrap();
        for part in [MARKER, "new", "old"] {
            {
                let scratch = tempfile::tempdir_in(tmp.path()).unwrap();
                fs::write(scratch.path().join(part), b"collision").unwrap();
                let error = initialize_staging(scratch.path(), &output).unwrap_err();
                let message = error.to_string();
                assert!(message.contains(if part == MARKER {
                    "create staging marker for"
                } else {
                    "create staging directory for"
                }));
                assert!(message.contains(&output.display().to_string()));
                assert!(!message.contains(&scratch.path().display().to_string()));
                assert!(!message.contains("shorter"));
                assert!(matches!(error, PixelPatchError::PathIo { cause, .. }
                    if cause.kind() == ErrorKind::AlreadyExists));
            }
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
            assert_eq!(fs::read(&output).unwrap(), b"previous");
        }
        let mut plan = OutputPlan::default();
        plan.output(&output, "report", true).unwrap();
        let mut tx = plan.prepare().unwrap();
        tx.stage(&output, b"updated").unwrap();
        tx.commit().unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"updated");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    // A batch plan borrows the scan instead of keeping per-job copies, so the
    // wording of a late collision must still come from the whole scan: the
    // earlier input that holds the name, and every group sharing an output.
    #[test]
    fn batch_images_word_late_collisions_from_the_borrowed_scan() {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("in");
        let output = tmp.path().join("out");
        fs::create_dir(&input).unwrap();
        fs::create_dir(&output).unwrap();
        let mut inputs = Vec::new();
        for i in 0..400 {
            inputs.push(input.join(format!("photo-{i:03}.png")));
        }
        // Three late inputs share one output, and so do two earlier ones.
        for name in ["late.bmp", "late.jpg", "late.png", "early.jpg", "early.png"] {
            inputs.push(input.join(name));
        }
        for path in &inputs {
            fs::write(path, b"x").unwrap();
        }
        let outputs: Vec<PathBuf> = inputs
            .iter()
            .map(|path| output.join(path.file_name().unwrap()).with_extension("png"))
            .collect();
        let plan_with = |recipe: Option<&Path>| {
            let mut plan = OutputPlan::under_root(key(&output.canonicalize().unwrap()));
            for path in &inputs {
                plan.input(path).unwrap();
            }
            if let Some(recipe) = recipe {
                plan.recipe(recipe).unwrap();
            }
            plan.images(
                ImageJobs {
                    inputs: &inputs,
                    outputs: &outputs,
                    output_dir: &output,
                },
                false,
            )
            .unwrap_err()
            .to_string()
        };
        let show = |path: &Path| diagnostic_path(path);
        let error = plan_with(None);
        assert!(
            error.contains(&format!(
                "inputs `{}` and `{}` both map",
                show(&inputs[400]),
                show(&inputs[401])
            )),
            "{error}"
        );
        // With the recipe scanned too, every shared group is named at once,
        // ordered by its first input in the scan.
        let error = plan_with(Some(&inputs[0]));
        assert!(
            error.contains(&format!(
                "The input scan includes the recipe `{}`",
                show(&inputs[0])
            )),
            "{error}"
        );
        assert!(
            error.contains(&format!(
                "`{}`, `{}` and `{}` map to `{}`; `{}` and `{}` map to `{}`.",
                show(&inputs[400]),
                show(&inputs[401]),
                show(&inputs[402]),
                show(&outputs[400]),
                show(&inputs[403]),
                show(&inputs[404]),
                show(&outputs[403]),
            )),
            "{error}"
        );
        assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
    }

    #[test]
    fn display_text_keeps_one_line_and_distinguishes_escapes() {
        // Names are built in memory, so this runs on every platform.
        assert_eq!(
            display_text("原图\n    [PASS] 副本.jpg"),
            r"原图\n    [PASS] 副本.jpg"
        );
        assert_eq!(display_text("春\t游.jpg"), r"春\t游.jpg");
        #[cfg(not(windows))]
        assert_eq!(display_text(r"春\t游.jpg"), r"春\\t游.jpg");
        assert_eq!(display_text("a\r\u{1b}[2J.png"), r"a\r\u{1b}[2J.png");
        // Ordinary Unicode, spaces and quotes stay as they are.
        for plain in ["夏日 海边/照片 01.jpg", "café ‘x’ \"y\".png", "A/a.jpg"] {
            assert_eq!(display_text(plain), plain);
        }
        assert_eq!(display_text("a`b.png"), r"a\x60b.png");
        // Line and paragraph separators are escaped; combining accents in a
        // decomposed name are ordinary text.
        assert_eq!(display_text("x\u{2028}y\u{2029}z"), r"x\u{2028}y\u{2029}z");
        assert_eq!(display_text("cafe\u{301}.png"), "cafe\u{301}.png");
        // Escaping agrees with the conflict diagnostics for the same name.
        let name = "x\ty\n`z`.png";
        assert_eq!(display_text(name), diagnostic_path(Path::new(name)));
    }

    #[cfg(windows)]
    #[test]
    fn display_text_keeps_windows_separators() {
        let path = r"C:\Users\照片\in\a b.jpg";
        assert_eq!(display_text(path), path);
    }

    #[test]
    fn display_message_escapes_paths_once_and_controls_elsewhere() {
        let input = "in/原图\n[PASS] x.jpg";
        let output = "out/原图\n[PASS] x.png";
        let err = format!("failed to read `{input}`: denied, writing {output}");
        assert_eq!(
            display_message(&err, &[input, output]),
            r"failed to read `in/原图\n[PASS] x.jpg`: denied, writing out/原图\n[PASS] x.png"
        );
        // Text that already carries escaped paths, such as a conflict
        // diagnostic, is left alone rather than escaped a second time.
        let escaped = format!("output `{}` conflicts", diagnostic_path(Path::new(input)));
        assert_eq!(display_message(&escaped, &[input, output]), escaped);
        // A stray control character outside any path still stays on one line.
        assert_eq!(display_message("bad\nthing", &[]), r"bad\nthing");
        assert_eq!(
            display_message("ordinary — 中文 message", &["x"]),
            "ordinary — 中文 message"
        );
    }

    #[cfg(unix)]
    #[test]
    fn diagnostic_path_preserves_invalid_bytes_and_literal_escapes() {
        use std::os::unix::ffi::OsStrExt;

        let name = std::ffi::OsStr::from_bytes(b"\xfe\xff\\xff.png");
        assert_eq!(diagnostic_path(Path::new(name)), r"\xfe\xff\\xff.png");
    }

    #[test]
    fn shared_readers_exclude_writers_and_a_failed_guard_can_retry() {
        let tmp = tempfile::tempdir().unwrap();
        let mut first = SourceGuard::default();
        let mut second = SourceGuard::default();
        let mut writer = SourceGuard::default();
        first.lock_directory(tmp.path(), false).unwrap();
        second.lock_directory(tmp.path(), false).unwrap();
        assert!(first.lock_directory(tmp.path(), true).is_err());
        assert!(writer.lock_directory(tmp.path(), true).is_err());
        drop(first);
        assert!(writer.lock_directory(tmp.path(), true).is_err());
        drop(second);
        writer.lock_directory(tmp.path(), true).unwrap();
        assert!(
            SourceGuard::default()
                .lock_directory(tmp.path(), false)
                .is_err()
        );
    }

    #[test]
    fn active_staging_is_private_and_blocks_in_place_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let image = tmp.path().join("photo.png");
        fs::write(&image, b"original").unwrap();
        let mut plan = OutputPlan::default();
        plan.input(&image).unwrap();
        plan.image(&image, &image, true, false).unwrap();
        let mut tx = plan.prepare().unwrap();
        assert_eq!(
            crate::batch::scan_images(tmp.path(), true).unwrap(),
            std::slice::from_ref(&image)
        );
        assert!(check_source(tmp.path()).is_err());
        tx.stage(&image, b"replacement").unwrap();
        assert_eq!(
            crate::batch::scan_images(tmp.path(), true).unwrap(),
            [image]
        );
        assert!(check_source(tmp.path()).is_err());
        drop(tx);
        check_source(tmp.path()).unwrap();
    }

    #[test]
    fn cleanup_keeps_unowned_files_and_the_marker() {
        let tmp = tempfile::tempdir().unwrap();
        let image = tmp.path().join("photo.png");
        let mut plan = OutputPlan::default();
        plan.output(&image, "image", false).unwrap();
        let tx = plan.prepare().unwrap();
        let dir = tx.staging.values().next().unwrap().dir.clone();
        let unknown = dir.join("new/unknown.png");
        fs::write(&unknown, b"unowned").unwrap();
        drop(tx);
        assert_eq!(fs::read(unknown).unwrap(), b"unowned");
        assert!(is_staging(&dir).unwrap());
        assert!(
            crate::batch::scan_images(tmp.path(), true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn interrupted_sheet_blocks_publication_and_a_shorter_retry_has_no_tail() {
        let tmp = tempfile::tempdir().unwrap();
        let photo = tmp.path().join("old.jpg");
        let fresh = tmp.path().join("new/photo.jpg");
        let sheet = tmp.path().join("sheet.png");
        let report = tmp.path().join("report.json");
        fs::write(&photo, b"original").unwrap();
        fs::write(&sheet, b"previous sheet").unwrap();
        fs::write(&report, b"previous report").unwrap();
        let original = file_id(&sheet).unwrap();
        for retry in [false, true] {
            let mut plan = OutputPlan::default();
            for path in [&photo, &fresh, &report, &sheet] {
                plan.output(path, "test", true).unwrap();
            }
            let mut tx = plan.prepare().unwrap();
            tx.stage(&photo, b"updated").unwrap();
            tx.stage(&fresh, b"new").unwrap();
            tx.stage(&report, b"new report").unwrap();
            let failure = tx
                .stage_with(&sheet, |file| {
                    file.write_all(b"partial PNG data that is longer than the retry")?;
                    Err::<(), _>(std::io::Error::other("injected sheet failure").into())
                })
                .unwrap_err();
            assert!(failure.to_string().contains(&sheet.display().to_string()));
            assert!(failure.to_string().contains("injected sheet failure"));
            assert_eq!(tx.ready.len(), 3);
            assert!(
                !tx.reserved[&sheet]
                    .source
                    .parent()
                    .unwrap()
                    .parent()
                    .unwrap()
                    .join("old/sheet.png")
                    .exists()
            );
            assert_eq!(fs::read(&sheet).unwrap(), b"previous sheet");
            if retry {
                let count = tx
                    .stage_with(&sheet, |file| {
                        file.write_all(b"short")?;
                        Ok(5)
                    })
                    .unwrap();
                assert_eq!(count, 5);
                tx.commit().unwrap();
                assert_eq!(fs::read(&sheet).unwrap(), b"short");
                assert_eq!(fs::read(&photo).unwrap(), b"updated");
                assert_eq!(fs::read(&report).unwrap(), b"new report");
                assert_eq!(fs::read(&fresh).unwrap(), b"new");
                assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 4);
            } else {
                assert!(tx.commit().is_err());
                assert_eq!(file_id(&sheet).unwrap(), original);
                assert_eq!(fs::read(&photo).unwrap(), b"original");
                assert_eq!(fs::read(&report).unwrap(), b"previous report");
                assert_eq!(fs::read(&sheet).unwrap(), b"previous sheet");
                assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 3);
            }
        }
    }

    #[test]
    fn publish_failure_restores_old_files_and_removes_new_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old.png");
        let new = tmp.path().join("sub/new.png");
        let last = tmp.path().join("report.json");
        fs::write(&old, b"original").unwrap();
        let original_id = file_id(&old).unwrap();
        let mut plan = OutputPlan::default();
        for path in [&old, &new, &last] {
            plan.output(path, "test", true).unwrap();
        }
        let mut tx = plan.prepare().unwrap();
        tx.stage_with(&old, |file| Ok(file.write_all(b"replacement")?))
            .unwrap();
        tx.stage(&new, b"replacement").unwrap();
        tx.stage(&last, b"replacement").unwrap();
        // Force the third rename to fail after two successful publications.
        fs::remove_file(&tx.ready[2].source).unwrap();
        assert!(tx.commit().is_err());
        assert_eq!(fs::read(&old).unwrap(), b"original");
        assert_eq!(file_id(&old).unwrap(), original_id);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
