use std::path::Path;
use std::process::Command;

use serde_json::Value;

fn supports(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| {
            let (label, value) = line.split_once(':')?;
            (label.trim() == "Supports").then(|| value.trim())
        })
        .collect()
}

fn run(root: &Path, args: &[&str]) -> String {
    // The installed binary must work offline with neither Git nor a checkout.
    let bin = Path::new(env!("CARGO_BIN_EXE_pixelpatch"));
    let result = Command::new(bin)
        .current_dir(root)
        .env("PATH", root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stderr.is_empty());
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn diagnostics_describe_the_same_binary_without_changing_installer_version() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let expected = format!("pixelpatch {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        assert_eq!(run(root, &[flag]), expected);
    }
    let mut previous = None;
    for name in ["version", "doctor"] {
        let human = run(root, &[name]);
        let json: Value = serde_json::from_str(&run(root, &[name, "--json"])).unwrap();
        assert_eq!(json["name"], "pixelpatch");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(json["os"], std::env::consts::OS);
        assert_eq!(json["arch"], std::env::consts::ARCH);
        if name == "doctor" {
            assert_eq!(json["engine_self_test_ok"], true);
            assert!(json["executable"].is_string());
            assert!(human.contains(&format!(
                "PixelPatch doctor — v{}",
                env!("CARGO_PKG_VERSION")
            )));
        } else {
            assert_eq!(json["local_only_pixels"], true);
            assert!(human.starts_with(expected.trim_end()));
        }
        assert!(human.contains("tracked "));
        let commit = json["build_commit"].as_str().unwrap();
        if commit == "unknown" {
            assert!(json["build_tracked_dirty"].is_null());
        } else {
            assert!(
                matches!(commit.len(), 40 | 64)
                    && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            );
            assert!(
                json["build_tracked_dirty"].is_boolean() || json["build_tracked_dirty"].is_null()
            );
        }
        assert!(
            human.contains(commit) && human.contains("source reference only"),
            "{human}"
        );
        let expected_commands = [
            "batch --include-delivery",
            "batch --issues-only",
            "verify-delivery",
            "verify-delivery --issues-only",
            "verify-delivery --reject-extra",
        ];
        assert_eq!(json["capabilities"], serde_json::json!(expected_commands));
        assert_eq!(supports(&human), expected_commands);
        for command in expected_commands {
            let mut parts = command.split_whitespace();
            let help = run(root, &[parts.next().unwrap(), "--help"]);
            if let Some(flag) = parts.next() {
                // A usage example can still mention an option removed from Clap.
                assert!(help.lines().any(|line| line.trim() == flag), "{help}");
            }
        }
        let identity = (
            &json["build_commit"],
            &json["build_tracked_dirty"],
            &json["capabilities"],
        );
        let identity = serde_json::to_value(identity).unwrap();
        assert_eq!(previous.get_or_insert_with(|| identity.clone()), &identity);
    }
}

#[test]
fn incremental_source_identity_follows_worktree_and_stops_at_package_root() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("build.rs"), include_bytes!("../build.rs")).unwrap();
    std::fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname='probe'\nversion='0.1.0'\nedition='2024'\n",
    )
    .unwrap();
    std::fs::write(repo.join("src/main.rs"), r#"fn main(){println!("{} {}",env!("PIXELPATCH_BUILD_COMMIT"),env!("PIXELPATCH_BUILD_DIRTY"));}"#).unwrap();
    let git = |dir: &Path, args: &[&str]| {
        let result = Command::new("git")
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_CONFIG_GLOBAL", tmp.path().join("empty"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let run_probe = |dir: &Path, target: &str| {
        let result = Command::new(env!("CARGO"))
            .current_dir(dir)
            .env("GIT_DIR", repo.join(".git"))
            .env("GIT_WORK_TREE", &repo)
            .args(["run", "--quiet", "--offline", "--target-dir"])
            .arg(tmp.path().join(target))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let build = |dir: &Path| run_probe(dir, "target");
    git(&repo, &["init"]);
    assert_eq!(build(&repo), "unknown unknown");
    std::fs::write(repo.join("tracked.txt"), "tracked").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-m", "fixture"]);
    let first = git(&repo, &["rev-parse", "HEAD"]);
    assert_eq!(build(&repo), format!("{first} false"));
    git(&repo, &["worktree", "add", "--detach", "../linked", "HEAD"]);
    let linked = tmp.path().join("linked");
    assert_eq!(build(&linked), format!("{first} false"));
    git(&linked, &["commit", "--allow-empty", "-m", "next"]);
    let next = git(&linked, &["rev-parse", "HEAD"]);
    assert_ne!(first, next);
    assert_eq!(build(&linked), format!("{next} false"));
    // No intervening git status or index refresh. Use a fresh target
    // with the untracked file present and compare it to the cached result.
    let extra = linked.join("extra.txt");
    std::fs::write(&extra, "untracked").unwrap();
    assert_eq!(build(&linked), format!("{next} false"));
    assert_eq!(run_probe(&linked, "fresh"), format!("{next} false"));
    std::fs::remove_file(extra).unwrap();
    assert_eq!(build(&linked), format!("{next} false"));
    let source = linked.join("src/main.rs");
    let original = std::fs::read(&source).unwrap();
    std::fs::write(&source, [original.as_slice(), b"\n// modified"].concat()).unwrap();
    assert_eq!(build(&linked), format!("{next} true"));
    std::fs::write(&source, original).unwrap();
    assert_eq!(build(&linked), format!("{next} false"));
    let tracked = linked.join("tracked.txt");
    std::fs::remove_file(&tracked).unwrap();
    assert_eq!(build(&linked), format!("{next} true"));
    std::fs::write(tracked, "tracked").unwrap();
    assert_eq!(build(&linked), format!("{next} false"));
    let nested = repo.join("nested");
    std::fs::create_dir_all(nested.join("src")).unwrap();
    for file in ["Cargo.toml", "build.rs", "src/main.rs"] {
        std::fs::copy(repo.join(file), nested.join(file)).unwrap();
    }
    assert_eq!(build(&nested), "unknown unknown");
}

#[test]
fn doctor_distinguishes_path_membership_from_first_native_command() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("old release");
    let new = tmp.path().join("current build");
    let empty = tmp.path().join("empty");
    for dir in [&old, &new, &empty] {
        std::fs::create_dir(dir).unwrap();
    }
    let name = format!("pixelpatch{}", std::env::consts::EXE_SUFFIX);
    let bin = new.join(&name);
    std::fs::copy(env!("CARGO_BIN_EXE_pixelpatch"), &bin).unwrap();
    let shadow = old.join(&name);
    std::fs::write(&shadow, "#!/bin/sh\n/usr/bin/touch ran\n").unwrap();
    let doctor = |dirs: &[&Path]| {
        let output = Command::new(&bin)
            .current_dir(tmp.path())
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .args(["doctor", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(doctor(&[&old, &new])["path_same_file"], true);
        // The owner lacks execute permission, but privileged callers may
        // still execute this file. Ask the native shell without running it.
        std::fs::set_permissions(&shadow, std::fs::Permissions::from_mode(0o641)).unwrap();
        let access = Command::new("/bin/sh")
            .args(["-c", "test -x \"$1\"", "probe"])
            .arg(&shadow)
            .status()
            .unwrap();
        assert!(matches!(access.code(), Some(0 | 1)));
        let mixed = doctor(&[&old, &new]);
        assert_eq!(mixed["path_same_file"], !access.success());
        assert_eq!(mixed["path_warning"].is_string(), access.success());
        assert_eq!(
            doctor(&[&old])["path_first_executable"].is_null(),
            !access.success()
        );
        std::fs::set_permissions(&shadow, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let conflict = doctor(&[&old, &new]);
    assert_eq!(conflict["path_first_executable"], shadow.to_str().unwrap());
    assert_eq!(conflict["path_same_file"], false);
    assert_eq!(conflict["capabilities"], doctor(&[&new])["capabilities"]);
    assert!(
        conflict["path_warning"]
            .as_str()
            .unwrap()
            .contains("PATH conflict")
    );
    assert!(!tmp.path().join("ran").exists());
    let human = Command::new(&bin)
        .current_dir(tmp.path())
        .env("PATH", std::env::join_paths([&old, &new]).unwrap())
        .arg("doctor")
        .output()
        .unwrap();
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("PATH selects     : no (a different pixelpatch comes first)"));
    assert!(text.contains("PATH conflict"));
    assert_eq!(serde_json::json!(supports(&text)), conflict["capabilities"]);
    assert!(!tmp.path().join("ran").exists());
    let preferred = doctor(&[&new, &old]);
    assert_eq!(preferred["path_same_file"], true);
    assert!(preferred["path_warning"].is_null());
    // A relative PATH entry directly naming the current `new` directory is
    // portable across platforms and still exercises PATH selection separately
    // from literal directory membership.
    let relative_dir = new.file_name().unwrap().to_str().unwrap();
    let relative_human = Command::new(&bin)
        .current_dir(tmp.path())
        .env("PATH", relative_dir)
        .args(["doctor"])
        .output()
        .unwrap();
    assert!(relative_human.status.success());
    let relative_text = String::from_utf8(relative_human.stdout).unwrap();
    assert!(relative_text.contains(
        "PATH selects     : yes (PATH already points to this executable; no PATH change needed)"
    ));
    let relative_hit = Command::new(&bin)
        .current_dir(tmp.path())
        .env("PATH", relative_dir)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert!(relative_hit.status.success());
    let relative_hit: Value = serde_json::from_slice(&relative_hit.stdout).unwrap();
    assert_eq!(relative_hit["path_same_file"], true);
    assert!(relative_hit["path_warning"].is_null());
    assert_eq!(relative_hit["executable_in_path"], false);
    // Unix symlinks remain covered as an alias-specific regression.
    #[cfg(unix)]
    {
        let alias = tmp.path().join("alias");
        std::fs::create_dir(&alias).unwrap();
        std::os::unix::fs::symlink(&bin, alias.join(&name)).unwrap();
        let alias_hit = doctor(&[&alias]);
        assert_eq!(alias_hit["path_same_file"], true);
        assert!(alias_hit["path_warning"].is_null());
    }
    #[cfg(target_os = "macos")]
    {
        let private = new.to_str().unwrap().replace("/var/", "/private/var/");
        let private = Path::new(&private);
        if private.is_dir() {
            let private_hit = doctor(&[private]);
            assert_eq!(private_hit["path_same_file"], true);
            assert!(private_hit["path_warning"].is_null());
        }
    }
    let missing = doctor(&[&empty]);
    assert!(missing["path_first_executable"].is_null());
    assert!(missing["path_same_file"].is_null());
    #[cfg(unix)]
    {
        std::fs::remove_file(&shadow).unwrap();
        std::os::unix::fs::symlink(&bin, &shadow).unwrap();
        let link = doctor(&[&old]);
        assert_eq!(link["path_first_executable"], shadow.to_str().unwrap());
        assert_eq!(link["path_same_file"], true);
        assert_eq!(link["executable_in_path"], false);
    }
}
