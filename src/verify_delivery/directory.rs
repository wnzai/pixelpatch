//! Optional read-only directory closure check. Never use a sender's input id
//! or the basename of a listed file to decide whether an entry belongs here.
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};

use serde::{Serialize, Serializer};

use super::Checked;
use super::open::{Identity, Kind, Root};

#[derive(Serialize, PartialEq, Eq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
enum IssueKind {
    ExtraFile,
    UnsafeEntry,
    Unreadable,
}

#[derive(Serialize)]
struct Issue {
    #[serde(serialize_with = "serialize_path")]
    relative_path: OsString,
    status: IssueKind,
}

// Never collapse two non-Unicode names to the same replacement character.
// Use native units only for names that cannot be represented as JSON strings.
fn serialize_path<S: Serializer>(path: &OsStr, serializer: S) -> Result<S::Ok, S::Error> {
    if let Some(path) = path.to_str() {
        return serializer.serialize_str(path);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        serde_json::json!({"unix_bytes":path.as_bytes()}).serialize(serializer)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        serde_json::json!({"windows_utf16":path.encode_wide().collect::<Vec<_>>()})
            .serialize(serializer)
    }
}

#[derive(Default, Serialize)]
pub(super) struct Check {
    extra_files: usize,
    unchecked: usize,
    issues: Vec<Issue>,
}

impl Check {
    pub(super) fn clean(&self) -> bool {
        self.issues.is_empty()
    }

    fn add(&mut self, relative_path: OsString, status: IssueKind) {
        match status {
            IssueKind::ExtraFile => self.extra_files += 1,
            IssueKind::UnsafeEntry | IssueKind::Unreadable => self.unchecked += 1,
        }
        self.issues.push(Issue {
            relative_path,
            status,
        });
    }

    pub(super) fn write_summary(
        &self,
        output: &mut impl Write,
        passed: bool,
        unconfirmed: usize,
    ) -> io::Result<()> {
        let outcome = if passed { "passed" } else { "failed" };
        writeln!(
            output,
            "Verification {outcome}. Unconfirmed listed items: {unconfirmed}. Extra files: {}. Unchecked entries: {}.",
            self.extra_files, self.unchecked
        )?;
        if self.extra_files > 0 {
            writeln!(
                output,
                "Review extra files before delivery and confirm which belong in this folder."
            )?;
            writeln!(
                output,
                "Unlisted reports, contact sheets, and other attachments are counted as extra entries. Keep the originals and trusted report unchanged."
            )?;
            writeln!(
                output,
                "For a safe retry, use a new empty directory and copy only confirmed delivery images to the report's relative paths. Keep the report outside that directory, then rerun strict verification."
            )?;
        }
        if self.unchecked > 0 {
            writeln!(
                output,
                "Complete the directory check before delivery by resolving access or path safety issues."
            )?;
        }
        Ok(())
    }

    pub(super) fn write_issues(&self, output: &mut impl Write) -> io::Result<()> {
        if self.clean() {
            return Ok(());
        }
        writeln!(output, "Directory findings:")?;
        for issue in &self.issues {
            let status = match issue.status {
                IssueKind::ExtraFile => "extra_file",
                IssueKind::UnsafeEntry => "unsafe_entry",
                IssueKind::Unreadable => "unreadable",
            };
            writeln!(output, "[{status}] {:?}", issue.relative_path)?;
        }
        Ok(())
    }
}

fn join(parent: &OsStr, name: &OsStr) -> OsString {
    let mut path = parent.to_owned();
    if !path.is_empty() {
        path.push("/");
    }
    path.push(name);
    path
}

struct Frame {
    dir: Root,
    path: OsString,
    children: std::vec::IntoIter<OsString>,
}

// Compare regular files only. Each report row accounts for at most one entry.
// The exact spelling wins regardless of enumeration order. Any other spelling
// belongs to a row only if it is the same file the row actually opened (same
// volume and file number), never because two names fold to one string. A
// distinct file with an equivalent name on a case-sensitive volume stays extra.
struct Listing<'a> {
    exact: HashMap<&'a str, usize>,
    opened: HashMap<Identity, Vec<usize>>,
    claimed: Vec<bool>,
    others: Vec<(OsString, Option<Identity>)>,
}

impl<'a> Listing<'a> {
    fn new(items: &'a [Checked]) -> Self {
        let mut exact = HashMap::new();
        let mut opened = HashMap::<Identity, Vec<usize>>::new();
        for (index, item) in items.iter().enumerate() {
            if let Some(path) = item.output_relative_path.as_deref() {
                exact.insert(path, index);
            }
            if let Some(identity) = item.identity {
                opened.entry(identity).or_default().push(index);
            }
        }
        Self {
            exact,
            opened,
            claimed: vec![false; items.len()],
            others: Vec::new(),
        }
    }

    /// Returns true when the entry is listed under this exact spelling.
    fn claim_exact(&mut self, path: &OsStr) -> bool {
        let Some(&index) = path.to_str().and_then(|path| self.exact.get(path)) else {
            return false;
        };
        !std::mem::replace(&mut self.claimed[index], true)
    }

    fn record(&mut self, path: OsString, identity: Option<Identity>) {
        self.others.push((path, identity));
    }

    fn finish(mut self, check: &mut Check) {
        self.others.sort_unstable();
        for (path, identity) in self.others {
            let row = identity
                .and_then(|identity| self.opened.get(&identity))
                .and_then(|rows| rows.iter().copied().find(|&row| !self.claimed[row]));
            match row {
                Some(row) => self.claimed[row] = true,
                None => check.add(path, IssueKind::ExtraFile),
            }
        }
    }
}

impl Frame {
    fn read(dir: Root, path: OsString, listing: &mut Listing<'_>, check: &mut Check) -> Self {
        let mut children = Vec::new();
        let result = dir.visit(|name, kind| match kind {
            Kind::Directory => children.push(name.to_owned()),
            Kind::File => {
                let entry = join(&path, name);
                // Read identity metadata only for names that are not listed.
                if !listing.claim_exact(&entry) {
                    listing.record(entry, dir.identity(name));
                }
            }
            Kind::Unsafe => check.add(join(&path, name), IssueKind::UnsafeEntry),
            Kind::Unreadable => check.add(join(&path, name), IssueKind::Unreadable),
        });
        if result.is_err() {
            let here = if path.is_empty() {
                ".".into()
            } else {
                path.clone()
            };
            check.add(here, IssueKind::Unreadable);
        }
        Self {
            dir,
            path,
            children: children.into_iter(),
        }
    }
}

pub(super) fn scan(root: Root, items: &[Checked]) -> Check {
    let mut check = Check::default();
    let mut listing = Listing::new(items);

    // Keep only one open directory per level. Hold ancestors until all their
    // children have been processed, without recursing on the native stack.
    let mut stack = vec![Frame::read(root, OsString::new(), &mut listing, &mut check)];
    while let Some(parent) = stack.last_mut() {
        let Some(name) = parent.children.next() else {
            stack.pop();
            continue;
        };
        let path = join(&parent.path, &name);
        match parent.dir.child(&name) {
            Ok(child) => stack.push(Frame::read(child, path, &mut listing, &mut check)),
            Err(_) => check.add(path, IssueKind::Unreadable),
        }
    }
    listing.finish(&mut check);
    check
        .issues
        .sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));
    check
}
