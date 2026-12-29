//! Optional source identification. Only the validated object ID and a
//! three-state tracked-file flag are embedded in the executable.
use std::env;
use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("git");
    // Cargo may run inside another checkout, or inherit a hook's Git context.
    // Name this package's own metadata explicitly, never search its parents.
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let out = cmd
        .args(["--no-optional-locks", "--git-dir=.git", "--work-tree=."])
        .args(args)
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn watch(path: &str) {
    // Cargo directives are line-oriented. Never turn a filename into a directive.
    if !path.contains(['\n', '\r']) {
        println!("cargo::rerun-if-changed={path}");
    }
}

fn revision() -> Option<String> {
    let raw = git(&["rev-parse", "--verify", "HEAD^{commit}"])?;
    let sha = std::str::from_utf8(&raw).ok()?.trim_end();
    (matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| sha.to_ascii_lowercase())
}

fn main() {
    println!("cargo::rerun-if-env-changed=PATH");
    watch("build.rs");
    watch("Cargo.toml");
    watch("Cargo.lock");

    let mut commit = None;
    let mut dirty = "unknown";
    if Path::new(".git").exists() {
        if Path::new(".git").is_file() {
            watch(".git");
        }
        // In linked worktrees HEAD and index are private, refs may be shared
        // or packed. Ask Git which locations are authoritative for this build.
        for name in ["HEAD", "index", "refs/heads", "packed-refs"] {
            if let Some(path) = git(&["rev-parse", "--git-path", name])
                && let Ok(path) = std::str::from_utf8(&path)
            {
                let location = path.trim_end_matches(['\r', '\n']);
                if Path::new(location).exists() {
                    watch(location);
                }
            }
        }
        commit = revision();
        if commit.is_some() {
            // Keep deleted tracked paths registered so restoration is observed.
            // Watch tracked files only, never the whole root (which includes target).
            if let Some(paths) = git(&["ls-files", "-z", "--cached"]) {
                for path in paths.split(|&b| b == 0) {
                    if !path.is_empty()
                        && let Ok(path) = std::str::from_utf8(path)
                    {
                        watch(path);
                    }
                }
            }
            if let Some(changes) = git(&["status", "--porcelain=v1", "--untracked-files=no"]) {
                dirty = if changes.is_empty() { "false" } else { "true" };
            }
        }
    }
    println!(
        "cargo::rustc-env=PIXELPATCH_BUILD_COMMIT={}",
        commit.as_deref().unwrap_or("unknown")
    );
    println!("cargo::rustc-env=PIXELPATCH_BUILD_DIRTY={dirty}");
}
