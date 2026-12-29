//! Only open ordinary files. Walk from the supplied directory without
//! following a link, including one introduced between inspection and open.
use std::fs::File;
use std::io;
use std::path::Path;

use anyhow::Context;

use super::Status;

pub(super) struct Root {
    #[cfg(unix)]
    dir: File,
    #[cfg(windows)]
    dir: std::path::PathBuf,
    #[cfg(windows)]
    _lock: File,
}

/// The volume and file number of an opened or enumerated regular file. Used
/// only to pair report rows with directory entries, never to read content.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Identity {
    device: u64,
    file: u64,
}

pub(super) enum Kind {
    File,
    Directory,
    Unsafe,
    Unreadable,
}

impl Root {
    // The caller retains every parent until the subtree is finished. Never
    // resolve a descendant from an unchecked directory entry.
    #[cfg(unix)]
    pub(super) fn child(&self, name: &std::ffi::OsStr) -> io::Result<Self> {
        use rustix::fs::{Mode, OFlags, openat};
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let dir = openat(&self.dir, name, flags, Mode::empty())?;
        Ok(Self { dir: dir.into() })
    }

    #[cfg(windows)]
    pub(super) fn child(&self, name: &std::ffi::OsStr) -> io::Result<Self> {
        Self::new(&self.dir.join(name))
    }

    #[cfg(unix)]
    pub(super) fn visit(&self, mut entry: impl FnMut(&std::ffi::OsStr, Kind)) -> io::Result<()> {
        use rustix::fs::{AtFlags, Dir, FileType, statat};
        use std::os::unix::ffi::OsStrExt;

        for result in Dir::read_from(&self.dir)? {
            let item = result?;
            let name = item.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            // Metadata only: even an unreadable regular file can be identified
            // as extra. Never open a FIFO, device, link or unlisted image.
            let kind = match statat(&self.dir, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => match FileType::from_raw_mode(stat.st_mode) {
                    FileType::RegularFile => Kind::File,
                    FileType::Directory => Kind::Directory,
                    _ => Kind::Unsafe,
                },
                Err(_) => Kind::Unreadable,
            };
            entry(std::ffi::OsStr::from_bytes(name.to_bytes()), kind);
        }
        Ok(())
    }

    #[cfg(windows)]
    pub(super) fn visit(&self, mut entry: impl FnMut(&std::ffi::OsStr, Kind)) -> io::Result<()> {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

        // The root and all ancestors are locked against write/delete sharing.
        // DirEntry metadata comes from enumeration and never follows a reparse point.
        for item in std::fs::read_dir(&self.dir)? {
            let item = item?;
            let name = item.file_name();
            let kind = match item.metadata() {
                Err(_) => Kind::Unreadable,
                Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => Kind::Unsafe,
                Ok(m) if m.is_file() => Kind::File,
                Ok(m) if m.is_dir() => Kind::Directory,
                _ => Kind::Unsafe,
            };
            entry(&name, kind);
        }
        Ok(())
    }

    pub(super) fn new(path: &Path) -> io::Result<Self> {
        // Rebuilding removes a trailing slash that would otherwise cause
        // symlink_metadata to follow a final directory link.
        let path = path.components().collect::<std::path::PathBuf>();
        #[cfg(unix)]
        {
            use rustix::fs::{Mode, OFlags, open};
            let fd = open(
                &path,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?;
            Ok(Self { dir: fd.into() })
        }
        #[cfg(windows)]
        {
            let lock = checked_handle(&path, true)?;
            Ok(Self {
                dir: path,
                _lock: lock,
            })
        }
    }

    #[cfg(unix)]
    fn open_regular(dir: &File, name: &std::ffi::OsStr) -> io::Result<File> {
        Self::open_identified(dir, name).map(|(file, _)| file)
    }

    #[cfg(unix)]
    fn open_identified(dir: &File, name: &std::ffi::OsStr) -> io::Result<(File, Identity)> {
        use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, openat, statat};
        // Reject devices and FIFOs before opening. Recheck the open descriptor
        // as well, so a replacement cannot redirect us to a link or block here.
        let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from)?;
        match FileType::from_raw_mode(stat.st_mode) {
            FileType::Symlink => return Err(rejected("symbolic link or junction")),
            FileType::RegularFile if stat.st_nlink > 1 => {
                return Err(rejected("multiple hard links"));
            }
            FileType::RegularFile if stat.st_nlink == 1 => {}
            FileType::RegularFile => return Err(rejected("unconfirmed link count")),
            _ => return Err(rejected("not a regular file")),
        }
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file = File::from(openat(dir, name, flags, Mode::empty()).map_err(io::Error::from)?);
        let meta = fstat(&file).map_err(io::Error::from)?;
        if FileType::from_raw_mode(meta.st_mode) != FileType::RegularFile
            || meta.st_nlink != 1
            || meta.st_ino != stat.st_ino
            || meta.st_dev != stat.st_dev
        {
            return Err(rejected("entry changed during verification"));
        }
        let identity = Identity {
            device: meta.st_dev as u64,
            file: meta.st_ino as u64,
        };
        Ok((file, identity))
    }

    /// Metadata only, without following links or opening the entry.
    #[cfg(unix)]
    pub(super) fn identity(&self, name: &std::ffi::OsStr) -> Option<Identity> {
        use rustix::fs::{AtFlags, FileType, statat};
        let stat = statat(&self.dir, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
        (FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile).then_some(Identity {
            device: stat.st_dev as u64,
            file: stat.st_ino as u64,
        })
    }

    /// Opens the entry for attributes only (no data access) and never follows
    /// a reparse point.
    #[cfg(windows)]
    pub(super) fn identity(&self, name: &std::ffi::OsStr) -> Option<Identity> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let file = File::options()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(self.dir.join(name))
            .ok()?;
        handle_identity(&file, false).ok()
    }

    #[cfg(unix)]
    pub(super) fn image(&self, path: &str) -> Result<(File, Identity), Status> {
        use rustix::fs::{AtFlags, FileType, Mode, OFlags, openat, statat};
        let (parents, leaf) = path.rsplit_once('/').unwrap_or(("", path));
        let mut parent = None;
        for name in parents.split('/').filter(|name| !name.is_empty()) {
            let dir = parent.as_ref().unwrap_or(&self.dir);
            let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from)?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::Directory {
                return Err(Status::UnsafePath);
            }
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
            parent = Some(File::from(
                openat(dir, name, flags, Mode::empty()).map_err(io::Error::from)?,
            ));
        }
        Self::open_identified(parent.as_ref().unwrap_or(&self.dir), leaf.as_ref())
            .map_err(Status::from)
    }

    #[cfg(windows)]
    pub(super) fn image(&self, path: &str) -> Result<(File, Identity), Status> {
        let mut current = self.dir.clone();
        // Keep each ancestor open without FILE_SHARE_DELETE until the leaf
        // has been opened, preventing a junction substitution on the walk.
        let mut ancestors = Vec::new();
        let mut parts = path.split('/').peekable();
        while let Some(name) = parts.next() {
            current.push(name);
            let directory = parts.peek().is_some();
            let file = checked_handle(&current, directory)?;
            if !directory {
                let identity = handle_identity(&file, true)?;
                return Ok((file, identity));
            }
            ancestors.push(file);
        }
        Err(Status::UnsafePath)
    }
}

fn rejected(reason: &str) -> io::Error {
    let original = io::Error::from(io::ErrorKind::InvalidInput);
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{original} ({reason})"),
    )
}

#[cfg(windows)]
fn checked_handle(path: &Path, directory: bool) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ,
    };
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let meta = file.metadata()?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(rejected("reparse point (possible link or junction)"));
    }
    if meta.is_dir() != directory || (!directory && !meta.is_file()) {
        return Err(rejected(if directory {
            "not a directory"
        } else {
            "not a regular file"
        }));
    }
    if !directory {
        let info = file_information(&file)?;
        if info.nNumberOfLinks != 1 {
            return Err(rejected(if info.nNumberOfLinks > 1 {
                "multiple hard links"
            } else {
                "unconfirmed link count"
            }));
        }
    }
    Ok(file)
}

#[cfg(windows)]
fn file_information(
    file: &File,
) -> io::Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live File owns the handle and info is writable for the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

#[cfg(windows)]
fn handle_identity(file: &File, single_link: bool) -> io::Result<Identity> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let meta = file.metadata()?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !meta.is_file() {
        return Err(rejected("not a regular file"));
    }
    let info = file_information(file)?;
    if single_link && info.nNumberOfLinks != 1 {
        return Err(rejected("entry changed during verification"));
    }
    Ok(Identity {
        device: u64::from(info.dwVolumeSerialNumber),
        file: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    })
}

// Inspect only the rejected directory entry on Unix. Rebuild it just like
// Root::new so a trailing slash cannot turn lstat into a target lookup.
// Windows already checked the reparse attributes on its opened handle.
fn directory_reason(path: &Path, error: &io::Error) -> &'static str {
    #[cfg(unix)]
    if error.kind() == io::ErrorKind::NotADirectory
        || error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error())
    {
        let entry = path.components().collect::<std::path::PathBuf>();
        if let Ok(meta) = std::fs::symlink_metadata(entry) {
            if meta.is_symlink() {
                return "The final entry is a symbolic link or junction. ";
            }
            if !meta.is_dir() {
                return "This is not a directory. ";
            }
        }
    }
    #[cfg(windows)]
    let _ = path;
    match error.kind() {
        io::ErrorKind::NotFound => "Directory not found. ",
        io::ErrorKind::PermissionDenied => "Permission denied. ",
        _ => "",
    }
}

pub(super) fn received_root(path: &Path) -> anyhow::Result<Root> {
    Root::new(path).map_err(|error| {
        let reason = directory_reason(path, &error);
        anyhow::Error::new(error).context(format!(
            "cannot open received root as a non-link directory: --root `{}`. \
             {reason}Check access and independently confirm the real received directory. Pass its path directly to --root",
            path.display()
        ))
    })
}

pub(super) fn report(path: &Path) -> anyhow::Result<File> {
    let context = || {
        format!(
            "cannot open trusted report as a regular file: --report file `{}`. \
             Check access and independently confirm the trusted original report. \
             Pass a regular file with one hard link in its real parent directory outside the received root",
            path.display()
        )
    };
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
        .with_context(context)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = Root::new(parent).map_err(|error| {
        let reason = directory_reason(parent, &error);
        anyhow::Error::new(error).context(format!(
            "cannot open trusted report as a regular file: --report parent directory `{}` for `{}`. \
             {reason}Check access and independently confirm the real parent directory and trusted regular report outside the received root",
            parent.display(),
            path.display()
        ))
    })?;
    #[cfg(unix)]
    let file = Root::open_regular(&dir.dir, name).map_err(|err| {
        // Keep specific rejections from the no-follow inspection. Raw OS
        // errors retain the report reader's original status mapping.
        if err.get_ref().is_some() && err.kind() == io::ErrorKind::InvalidInput {
            return err;
        }
        io::Error::from(match Status::from(err) {
            Status::Missing => io::ErrorKind::NotFound,
            Status::UnsafePath => io::ErrorKind::InvalidInput,
            _ => io::ErrorKind::PermissionDenied,
        })
    });
    #[cfg(windows)]
    let file = checked_handle(&dir.dir.join(name), false);
    file.with_context(context)
}

#[cfg(unix)]
#[test]
fn directory_check_stays_on_the_open_root_and_rejects_a_replaced_child() {
    use std::os::unix::fs::symlink;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("received");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(root.join("child")).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("do-not-list"), b"private").unwrap();
    let opened = Root::new(&root).unwrap();
    let pinned = tmp.path().join("pinned");
    std::fs::rename(&root, &pinned).unwrap();
    symlink(&outside, &root).unwrap();
    let mut children = Vec::new();
    opened
        .visit(|name, _| children.push(name.to_owned()))
        .unwrap();
    assert_eq!(children, ["child"]);
    std::fs::remove_dir(pinned.join("child")).unwrap();
    symlink(&outside, pinned.join("child")).unwrap();
    assert!(opened.child(&children[0]).is_err());
}
