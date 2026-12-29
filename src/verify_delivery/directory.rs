//! Optional read-only directory closure check. Never use a sender's input id
//! or the basename of a listed file to decide whether an entry belongs here.
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};

use serde::{Serialize, Serializer};

use super::open::{Kind, Root};
use super::{Checked, Status, key};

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

    pub(super) fn print_summary(&self, passed: bool, unconfirmed: usize) {
        let outcome = if passed { "passed" } else { "failed" };
        println!(
            "Verification {outcome}. Unconfirmed listed items: {unconfirmed}. Extra files: {}. Unchecked entries: {}.",
            self.extra_files, self.unchecked
        );
        if self.extra_files > 0 {
            println!("Review extra files before delivery and confirm which belong in this folder.");
        }
        if self.unchecked > 0 {
            println!(
                "Complete the directory check before delivery by resolving access or path safety issues."
            );
        }
    }

    pub(super) fn print_issues(&self) {
        if self.clean() {
            return;
        }
        println!("Directory findings:");
        for issue in &self.issues {
            let status = match issue.status {
                IssueKind::ExtraFile => "extra_file",
                IssueKind::UnsafeEntry => "unsafe_entry",
                IssueKind::Unreadable => "unreadable",
            };
            println!("[{status}] {:?}", issue.relative_path);
        }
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

// Compare regular files only. An exact spelling wins, regardless of enumeration
// order. One report row can account for at most one on-disk name, including on
// case-sensitive volumes that use a case-insensitive report key.
struct Listing<'a> {
    remaining: HashMap<String, (&'a str, Status)>,
    aliases: Vec<(String, OsString)>,
}

impl Listing<'_> {
    fn record(&mut self, path: OsString, check: &mut Check) {
        let Some(actual) = path.to_str() else {
            return check.add(path, IssueKind::ExtraFile);
        };
        let k = key(actual);
        match self.remaining.get(&k) {
            Some(&(expected, _)) if expected == actual => {
                self.remaining.remove(&k);
            }
            Some(&(_, status)) if status != Status::Missing => self.aliases.push((k, path)),
            _ => check.add(path, IssueKind::ExtraFile),
        }
    }

    fn finish(mut self, check: &mut Check) {
        self.aliases.sort_unstable();
        for (k, path) in self.aliases {
            if self.remaining.remove(&k).is_none() {
                check.add(path, IssueKind::ExtraFile);
            }
        }
    }
}

impl Frame {
    fn read(dir: Root, path: OsString, listing: &mut Listing<'_>, check: &mut Check) -> Self {
        let mut children = Vec::new();
        let result = dir.visit(|name, kind| match kind {
            Kind::Directory => children.push(name.to_owned()),
            Kind::File => listing.record(join(&path, name), check),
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
    let remaining = items
        .iter()
        .filter_map(|item| {
            let path = item.output_relative_path.as_deref()?;
            Some((key(path), (path, item.status)))
        })
        .collect::<HashMap<_, _>>();
    let mut listing = Listing {
        remaining,
        aliases: Vec::new(),
    };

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
