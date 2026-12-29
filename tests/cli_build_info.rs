use std::path::Path;
use std::process::Command;

use serde_json::Value;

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
        let commit = json["build_commit"].as_str().unwrap();
        if commit == "unknown" {
            assert!(json["build_dirty"].is_null());
        } else {
            assert!(
                matches!(commit.len(), 40 | 64)
                    && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            );
            assert!(json["build_dirty"].is_boolean() || json["build_dirty"].is_null());
        }
        assert!(
            human.contains(commit) && human.contains("source reference only"),
            "{human}"
        );
        let capabilities = json["capabilities"].as_array().unwrap();
        for command in [
            "batch --include-delivery",
            "batch --issues-only",
            "verify-delivery",
            "verify-delivery --issues-only",
        ] {
            assert!(capabilities.iter().any(|entry| entry == command), "{json}");
            assert!(human.contains(command), "{human}");
            let mut parts = command.split_whitespace();
            let help = run(root, &[parts.next().unwrap(), "--help"]);
            if let Some(flag) = parts.next() {
                assert!(help.contains(flag), "{help}");
            }
        }
        let identity = (
            &json["build_commit"],
            &json["build_dirty"],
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
    let build = |dir: &Path| {
        let result = Command::new(env!("CARGO"))
            .current_dir(dir)
            .env("GIT_DIR", repo.join(".git"))
            .env("GIT_WORK_TREE", &repo)
            .args(["run", "--quiet", "--offline", "--target-dir"])
            .arg(tmp.path().join("target"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    git(&repo, &["init"]);
    assert_eq!(build(&repo), "unknown unknown");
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
    std::fs::write(linked.join("src/new.rs"), "// dirty").unwrap();
    assert_eq!(build(&linked), format!("{next} true"));
    std::fs::remove_file(linked.join("src/new.rs")).unwrap();
    assert_eq!(build(&linked), format!("{next} false"));
    let nested = repo.join("nested");
    std::fs::create_dir_all(nested.join("src")).unwrap();
    for file in ["Cargo.toml", "build.rs", "src/main.rs"] {
        std::fs::copy(repo.join(file), nested.join(file)).unwrap();
    }
    assert_eq!(build(&nested), "unknown unknown");
}
