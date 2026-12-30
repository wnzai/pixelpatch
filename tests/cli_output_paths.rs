use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use pixelpatch::contact_sheet::{
    ContactSheetOptions, build_contact_sheet_from_tiles, prepare_contact_sheet_tile,
};
use pixelpatch::fixture::generate_sample_png_bytes;
use tempfile::TempDir;
use walkdir::WalkDir;

fn fixture() -> TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("src/a.png"),
        generate_sample_png_bytes(96, 64).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("src/b.png"),
        generate_sample_png_bytes(64, 96).unwrap(),
    )
    .unwrap();
    tmp
}

#[derive(Debug, PartialEq)]
enum Entry {
    Directory,
    File(Vec<u8>),
    Link(PathBuf),
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Entry> {
    WalkDir::new(root)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let path = entry.path();
            let value = if entry.file_type().is_symlink() {
                Entry::Link(fs::read_link(path).unwrap())
            } else if entry.file_type().is_dir() {
                Entry::Directory
            } else {
                Entry::File(fs::read(path).unwrap())
            };
            (path.strip_prefix(root).unwrap().to_owned(), value)
        })
        .collect()
}

fn run(root: &Path, args: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(args.split_whitespace())
        .output()
        .unwrap()
}

fn reject(root: &Path, args: &str, paths: &[&str]) {
    let before = snapshot(root);
    let result = run(root, args);
    let error = String::from_utf8_lossy(&result.stderr);
    #[cfg(windows)]
    let error = error.replace('\\', "/");
    assert!(!result.status.success(), "{args:?}");
    for path in paths {
        assert!(error.contains(path), "{args:?} missing {path} in {error}");
    }
    assert_eq!(snapshot(root), before, "{args:?}");
}

fn succeed(root: &Path, args: &str) -> String {
    let result = run(root, args);
    assert!(
        result.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn rgb_contact_sheet_matches_explicit_rgba_conversion() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("src")).unwrap();
    let options = ContactSheetOptions {
        columns: 3,
        tile_size: 64,
        ..Default::default()
    };
    let mut tiles = Vec::new();
    // Exercise downsampling, upsampling and the exact-size copy path.
    for (name, width, height) in [("a.jpg", 321, 217), ("b.png", 15, 22), ("c.png", 48, 48)] {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([x as u8, y as u8, (x * 3 + y * 7) as u8])
        });
        let path = root.join("src").join(name);
        image.save(&path).unwrap();
        let (rgba, _) = pixelpatch::ops::decode_rgba(&fs::read(path).unwrap()).unwrap();
        tiles.push(prepare_contact_sheet_tile(&rgba, options.tile_size));
    }
    let expected = build_contact_sheet_from_tiles(&tiles, &options).unwrap();
    succeed(
        root,
        "contact-sheet -i src -o sheet.png --tile-size 64 --columns 3",
    );
    assert_eq!(
        fs::read(root.join("sheet.png")).unwrap(),
        expected.encoded_png
    );
}

#[test]
fn contact_sheet_keeps_sorted_prefix_and_rejects_corruption_before_publishing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("src")).unwrap();
    let options = ContactSheetOptions {
        columns: 4,
        tile_size: 64,
        ..Default::default()
    };
    let mut tiles = Vec::new();
    for i in (0..=255u8).rev() {
        let image = image::RgbaImage::from_pixel(48, 48, image::Rgba([i, 80, 170, i]));
        image.save(root.join(format!("src/{i:03}.png"))).unwrap();
        tiles.push(prepare_contact_sheet_tile(&image, options.tile_size));
    }
    tiles.reverse();
    fs::write(root.join("src/256.png"), b"outside the limit").unwrap();
    let args = "contact-sheet -i src -o sheet.png --tile-size 64 --overwrite";
    let result = run(root, args);
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap().trim(),
        "note: found 257 images in src; contact sheet includes the first 256 sorted files"
    );
    let expected = build_contact_sheet_from_tiles(&tiles, &options).unwrap();
    assert_eq!(
        fs::read(root.join("sheet.png")).unwrap(),
        expected.encoded_png
    );

    fs::write(root.join("src/255.png"), b"inside the limit").unwrap();
    reject(root, args, &["failed to decode image", "255.png"]);
    reject(
        root,
        "contact-sheet -i src -o src/256.png --overwrite",
        &["256.png"],
    );
}

#[test]
fn interrupted_reservations_are_private_but_user_hidden_directories_are_scanned() {
    let tmp = fixture();
    let root = tmp.path();
    let user = root.join("src/.pixelpatch-ABC123");
    fs::create_dir_all(user.join("new")).unwrap();
    fs::copy(root.join("src/a.png"), user.join("new/user.png")).unwrap();
    {
        let dir = root.join("src/.pixelpatch-ABC124");
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::create_dir(dir.join("old")).unwrap();
        fs::write(dir.join("pixelpatch-transaction-v1"), b"preparing").unwrap();
        fs::write(dir.join("unknown.txt"), b"keep").unwrap();
        fs::write(dir.join("new/a.png"), b"").unwrap();
        fs::hard_link(root.join("src/b.png"), dir.join("old/b.png")).unwrap();
        fs::copy(root.join("src/b.png"), dir.join("new/b.png")).unwrap();
    }
    let before = snapshot(root);
    let audit = succeed(root, "audit -i src --recursive --json");
    assert!(audit.contains("\"total_items\": 3"));
    assert!(audit.contains("\"failed\": 0"));
    assert_eq!(snapshot(root), before);
    let batch = succeed(
        root,
        "batch -i src -o out --recursive --brightness 0.1 --json",
    );
    assert!(batch.contains("\"succeeded\": 3"));
    assert!(root.join("out/.pixelpatch-ABC123/new/user.png").is_file());
    assert!(!root.join("out/.pixelpatch-ABC124").exists());
    reject(
        root,
        "contact-sheet -i src/.pixelpatch-ABC124/new -o sheet.png",
        &["transaction"],
    );
    reject(
        root,
        "audit -i src/.pixelpatch-ABC124/old/b.png",
        &["transaction"],
    );
    reject(
        root,
        "apply -i src/a.png -o src/.pixelpatch-ABC124/old/b.png --overwrite",
        &["transaction"],
    );
    let retry = succeed(
        root,
        "batch -i src -o src --recursive --overwrite --brightness 0.1 --json",
    );
    assert!(retry.contains("\"succeeded\": 3"));
    for name in ["a.png", "b.png", ".pixelpatch-ABC123/new/user.png"] {
        assert_eq!(
            fs::read(root.join("src").join(name)).unwrap(),
            fs::read(root.join("out").join(name)).unwrap()
        );
    }
    let after = snapshot(root);
    for (path, entry) in before {
        if path.starts_with("src/.pixelpatch-ABC124") {
            assert_eq!(after[&path], entry);
        }
    }
}

#[test]
fn recovery_advice_distinguishes_residual_transactions_and_occupied_targets() {
    let tmp = fixture();
    let root = tmp.path();
    let dir = root.join("src/.pixelpatch-ABC123");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("pixelpatch-transaction-v1"),
        b"preparingpublishing",
    )
    .unwrap();
    let before = snapshot(root);
    let result = run(root, "batch -i src -o out --json");
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).unwrap();
    for phrase in [
        "unsafe source: active or partially published transaction",
        "Wait for all writers to exit",
        "Retry only failed items if all writers exited normally",
        "no transaction remains",
        "verified the originals and targets",
        "Otherwise stop and preserve",
        "only after confirming an interruption and verifying trusted backups",
        "old/ may be absent or empty",
    ] {
        assert!(error.contains(phrase), "{error}");
    }
    assert!(!error.contains("move the recovery directory"));
    assert_eq!(snapshot(root), before);

    let tmp = fixture();
    let root = tmp.path();
    fs::write(root.join("occupied.png"), b"existing bytes").unwrap();
    let before = snapshot(root);
    let result = run(root, "apply -i src/a.png -o occupied.png --prompt Brighten");
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("already exists"));
    assert!(error.contains("choose a new output path"));
    assert!(error.contains("Only after confirming intentional replacement"));
    assert!(!error.contains("Wait for"));
    assert_eq!(snapshot(root), before);
    succeed(root, "apply -i src/a.png -o fresh.png --prompt Brighten");
    assert_eq!(
        fs::read(root.join("occupied.png")).unwrap(),
        b"existing bytes"
    );
}

#[test]
fn batch_warns_about_partial_publication_only_in_image_destinations() {
    let tmp = fixture();
    let root = tmp.path();
    let batch = "batch -i src -o out --brightness 0.1";
    succeed(root, "batch -i src -o expected --brightness 0.1");
    let expected = hashes(&root.join("expected"));
    let source = hashes(&root.join("src"));
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    fs::copy(root.join("expected/a.png"), out.join("a.png")).unwrap();
    fs::copy(root.join("src/b.png"), out.join("b.png")).unwrap();
    let tx = out.join(".pixelpatch-ABC123");
    fs::create_dir_all(tx.join("old")).unwrap();
    fs::create_dir(tx.join("new")).unwrap();
    fs::copy(root.join("src/a.png"), tx.join("old/a.png")).unwrap();
    fs::copy(root.join("expected/b.png"), tx.join("new/b.png")).unwrap();
    let marker = tx.join("pixelpatch-transaction-v1");
    fs::write(&marker, b"preparing").unwrap();
    let unrelated = out.join("other/.pixelpatch-ABC124");
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(
        unrelated.join("pixelpatch-transaction-v1"),
        b"preparingpublishing",
    )
    .unwrap();
    let clean = run(root, &format!("{batch} --json"));
    assert!(clean.status.success() && clean.stderr.is_empty());
    fs::write(&marker, b"preparingpublishing").unwrap();
    let before = snapshot(root);
    let residual = snapshot(&tx);
    for flags in [
        "",
        "--json",
        "--verify-existing --json",
        "--overwrite --json",
    ] {
        let result = run(root, &format!("{batch} {flags}"));
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert_eq!(
            stderr
                .matches("warning: possible partial publication")
                .count(),
            1
        );
        assert!(stderr.contains(".pixelpatch-ABC123"));
        assert!(!stderr.contains(".pixelpatch-ABC124"));
        assert!(stderr.contains("mix old and new files"));
        assert!(stderr.contains("Skipping existing files does not verify them"));
        assert!(stderr.contains("Wait for other writers to exit"));
        assert!(stderr.contains("preserve all files and directories"));
        assert!(stderr.contains("trusted copies in a new output directory"));
        let verify = flags.contains("--verify-existing");
        assert_eq!(result.status.code(), Some(i32::from(verify)));
        if flags.contains("--json") {
            let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            assert!(json.get("warning").is_none());
            if verify {
                assert_eq!(json["verified_existing"], 1);
                assert_eq!(json["failed"], 1);
                assert!(
                    json["items"][1]["error"]
                        .as_str()
                        .unwrap()
                        .contains("output bytes differ")
                );
            } else if flags.contains("--overwrite") {
                assert_eq!(json["succeeded"], 2);
            } else {
                assert_eq!(json["skipped"], 2);
                assert_eq!(json["failed"], 0);
            }
        }
        if flags.contains("--overwrite") {
            assert_eq!(hashes(&out), expected);
        } else {
            assert_eq!(snapshot(root), before);
        }
        assert_eq!(snapshot(&tx), residual);
        assert_eq!(hashes(&root.join("src")), source);
    }
    let fresh = run(root, "batch -i src -o fresh --brightness 0.1 --json");
    assert!(fresh.status.success() && fresh.stderr.is_empty());
    assert_eq!(hashes(&root.join("fresh")), expected);
}

#[test]
fn publication_guard_stops_before_images_and_auxiliaries() {
    let tmp = fixture();
    let root = tmp.path();
    let nested = root.join("src/album");
    fs::create_dir(&nested).unwrap();
    fs::rename(root.join("src/b.png"), nested.join("b.png")).unwrap();
    let base = "batch -i src -o out --recursive --brightness 0.1 --fail-on-incomplete-publish";
    let aux = "--audit-report reports/audit.json --contact-sheet reports/sheet.png";
    let output = root.join("out");
    let album = output.join("album");
    fs::create_dir_all(&album).unwrap();
    let preparing = output.join(".pixelpatch-ABC123");
    let unrelated = output.join("elsewhere/.pixelpatch-ABC124");
    for dir in [&preparing, &unrelated] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("pixelpatch-transaction-v1"), b"preparing").unwrap();
    }
    fs::write(
        unrelated.join("pixelpatch-transaction-v1"),
        b"preparingpublishing",
    )
    .unwrap();
    let clean = run(root, &format!("{base} --json"));
    assert!(clean.status.success() && clean.stderr.is_empty());
    let expected = snapshot(&output);
    let mut transactions = Vec::new();
    for dir in [
        album.join(".pixelpatch-ABC126"),
        album.join(".pixelpatch-ABC125"),
        output.join(".pixelpatch-ABC127"),
    ] {
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::create_dir(dir.join("old")).unwrap();
        fs::write(
            dir.join("pixelpatch-transaction-v1"),
            b"preparingpublishing",
        )
        .unwrap();
        transactions.push(fs::canonicalize(dir).unwrap());
    }
    transactions.sort();
    let before = snapshot(root);
    for mode in [
        "",
        "--verify-existing",
        "--overwrite",
        "--overwrite --min-width 1000 --fail-on fail",
    ] {
        let result = run(root, &format!("{base} {aux} {mode} --json"));
        assert_eq!(result.status.code(), Some(1));
        let diagnostic: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(diagnostic["error"], "incomplete_publish");
        assert_eq!(diagnostic["published"], false);
        assert_eq!(
            diagnostic["transaction_paths"],
            serde_json::to_value(&transactions).unwrap()
        );
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(stderr.contains("trusted copies in a new output directory"));
        assert!(stderr.contains("before staging"));
        assert_eq!(snapshot(root), before);
    }
    let human = run(root, &format!("{base} --overwrite"));
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    assert_eq!(snapshot(root), before);
    fs::remove_file(album.join("b.png")).unwrap();
    let missing = snapshot(root);
    let result = run(root, &format!("{base} --verify-existing --json {aux}"));
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(snapshot(root), missing);
    let fresh = run(root, &base.replace("-o out", "-o fresh"));
    assert!(fresh.status.success() && fresh.stderr.is_empty());
    let restored = snapshot(&root.join("fresh"));
    for path in ["a.png", "album/b.png"] {
        assert_eq!(restored[Path::new(path)], expected[Path::new(path)]);
    }
    reject(
        root,
        "batch -i out -o other --overwrite --fail-on-incomplete-publish",
        &["unsafe source"],
    );
}

#[test]
fn partial_publication_blocks_repeated_edits_and_preserves_backups() {
    for marked in [false, true] {
        let tmp = fixture();
        let root = tmp.path();
        let dir = root.join("src/.pixelpatch-ABC123");
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::create_dir(dir.join("old")).unwrap();
        if marked {
            fs::write(
                dir.join("pixelpatch-transaction-v1"),
                b"preparingpublishing",
            )
            .unwrap();
        }
        for name in ["a.png", "b.png"] {
            fs::hard_link(root.join("src").join(name), dir.join("old").join(name)).unwrap();
        }
        fs::copy(root.join("src/b.png"), dir.join("new/b.png")).unwrap();
        fs::copy(root.join("src/a.png"), dir.join("new/a.png")).unwrap();
        fs::rename(dir.join("new/a.png"), root.join("src/a.png")).unwrap();
        let reason = if marked { "unsafe source" } else { "ambiguous" };
        for command in [
            "batch -i src -o src --recursive --overwrite --brightness 0.1",
            "apply -i src/a.png -o src/a.png --overwrite --brightness 0.1",
            "batch -i src -o out --recursive --brightness 0.1 --json",
            "apply -i src/a.png -o out/a.png --brightness 0.1",
            "export-pack -i src/a.png -o out",
        ] {
            reject(root, command, &[reason, "old/", ".pixelpatch-ABC123"]);
        }
        assert!(dir.join("old/a.png").exists());
        assert!(dir.join("new/b.png").exists());
    }
}

#[test]
fn ambiguous_directories_require_an_explicit_decision() {
    for marker in [None, Some("123456789"), Some("preparingp"), Some("")] {
        let tmp = fixture();
        let root = tmp.path();
        let dir = root.join("src/.pixelpatch-ABC123");
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::create_dir(dir.join("old")).unwrap();
        fs::copy(root.join("src/a.png"), dir.join("new/photo.png")).unwrap();
        if let Some(contents) = marker {
            fs::write(dir.join("pixelpatch-transaction-v1"), contents).unwrap();
        }
        for cmd in [
            "audit -i src --recursive --json",
            "batch -i src -o out --recursive --contact-sheet sheet.png",
            "contact-sheet -i src -o sheet.png",
            "apply -i src/a.png -o out/a.png",
        ] {
            reject(root, cmd, &["ambiguous", ".pixelpatch-ABC123", "preserve"]);
        }
        fs::rename(&dir, root.join("src/.photos")).unwrap();
        assert!(succeed(root, "audit -i src --recursive --json").contains("\"total_items\": 3"));
    }
}

#[test]
fn unmarked_hard_links_are_ambiguous_before_any_write() {
    let tmp = fixture();
    let root = tmp.path();
    let dir = root.join("src/.pixelpatch-ABC123");
    fs::create_dir_all(dir.join("new")).unwrap();
    fs::create_dir(dir.join("old")).unwrap();
    let top = root.join("src/a.png");
    let old = dir.join("old/a.png");
    fs::hard_link(&top, &old).unwrap();
    fs::copy(root.join("src/b.png"), dir.join("new/a.png")).unwrap();
    for command in [
        "audit -i src --recursive --report report.json",
        "audit -i src/a.png --report report.json",
        "inspect -i src/a.png",
        "contact-sheet -i src -o sheet.png",
        "batch -i src -o out --recursive --brightness 0.1 --contact-sheet sheet.png",
        "batch -i src -o src --recursive --brightness 0.1 --overwrite",
        "apply -i src/a.png -o src/a.png --brightness 0.1 --overwrite",
        "export-pack -i src/a.png -o out",
        "sample -o src/a.png --overwrite",
        "audit -i src/.pixelpatch-ABC123/old/a.png",
    ] {
        reject(
            root,
            command,
            &["ambiguous", ".pixelpatch-ABC123", "hard link", "old/"],
        );
        #[cfg(windows)]
        assert!(same_file::is_same_file(&top, &old).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(top.metadata().unwrap().nlink(), 2);
            assert_eq!(top.metadata().unwrap().ino(), old.metadata().unwrap().ino());
        }
    }
    fs::rename(dir, root.join("src/versions")).unwrap();
    let audit = succeed(root, "audit -i src --recursive --json");
    assert!(audit.contains("\"total_items\": 4"));
    let batch = succeed(
        root,
        "batch -i src -o out --recursive --brightness 0.1 --json",
    );
    assert!(batch.contains("\"succeeded\": 4"));
    for path in ["a.png", "b.png", "versions/old/a.png", "versions/new/a.png"] {
        assert!(root.join("out").join(path).is_file());
    }
    assert_eq!(
        fs::read(top).unwrap(),
        fs::read(root.join("src/versions/old/a.png")).unwrap()
    );
}

#[test]
fn unmarked_reservations_need_manual_recovery_even_when_empty_files_match() {
    let tmp = fixture();
    let root = tmp.path();
    let dir = root.join("src/.pixelpatch-ABC123");
    fs::create_dir_all(dir.join("new")).unwrap();
    fs::create_dir(dir.join("old")).unwrap();
    fs::write(dir.join("new/a.png"), b"").unwrap();
    reject(
        root,
        "batch -i src -o src --recursive --overwrite",
        &["ambiguous"],
    );
    reject(root, "audit -i src --recursive", &["ambiguous"]);
    fs::rename(dir, root.join("recovery")).unwrap();
    assert!(succeed(root, "audit -i src --recursive --json").contains("\"total_items\": 2"));
}

#[test]
fn legacy_backups_with_extra_files_are_never_delivered() {
    let tmp = fixture();
    let root = tmp.path();
    let dir = root.join("src/.pixelpatch-ABC123");
    fs::create_dir_all(dir.join("new")).unwrap();
    fs::create_dir(dir.join("old")).unwrap();
    fs::hard_link(root.join("src/a.png"), dir.join("old/a.png")).unwrap();
    fs::write(dir.join(".DS_Store"), b"unknown").unwrap();
    reject(
        root,
        "batch -i src -o out --recursive",
        &["ambiguous", ".pixelpatch-ABC123"],
    );
    reject(
        root,
        "audit -i src --recursive",
        &["ambiguous", ".pixelpatch-ABC123"],
    );
}

#[test]
fn a_valid_marker_cannot_hide_an_unrelated_photo_collection() {
    let tmp = fixture();
    let root = tmp.path();
    let dir = root.join("src/.pixelpatch-ABC123");
    fs::create_dir_all(dir.join("new")).unwrap();
    fs::write(dir.join("pixelpatch-transaction-v1"), b"preparing").unwrap();
    fs::copy(root.join("src/a.png"), dir.join("new/photo.png")).unwrap();
    reject(root, "audit -i src --recursive", &["ambiguous"]);
    fs::create_dir(dir.join("old")).unwrap();
    fs::copy(root.join("src/a.png"), dir.join("family.png")).unwrap();
    reject(root, "batch -i src -o out --recursive", &["ambiguous"]);
}

#[test]
#[ignore = "subprocess for competing_edits_fail_before_preflight_without_waiting"]
fn hold_source_lock() {
    use std::io::{Read, Write};

    let mut guard = pixelpatch::outputs::SourceGuard::default();
    guard.lock_directory(Path::new("src"), true).unwrap();
    println!("source locked");
    std::io::stdout().flush().unwrap();
    let mut release = [0];
    std::io::stdin().read_exact(&mut release).unwrap();
}

fn hashes(root: &Path) -> [[u8; 32]; 2] {
    ["a.png", "b.png"].map(|name| {
        let bytes = fs::read(root.join(name)).unwrap();
        ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .try_into()
            .unwrap()
    })
}

#[test]
fn competing_edits_fail_before_preflight_without_waiting() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let tmp = fixture();
    let root = tmp.path();
    let original = hashes(&root.join("src"));
    succeed(root, "batch -i src -o once --brightness 0.1");
    succeed(root, "batch -i once -o twice --brightness 0.1");
    let once = hashes(&root.join("once"));
    assert_ne!(original, once);
    assert_ne!(once, hashes(&root.join("twice")));

    let mut holder = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "hold_source_lock", "--nocapture"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(holder.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("source locked") {
        line.clear();
        assert_ne!(output.read_line(&mut line).unwrap(), 0);
    }
    for cmd in [
        "batch -i src -o src --recursive --overwrite --brightness 0.1",
        "apply -i ./src/a.png -o src/a.png --overwrite --brightness 0.1",
        "batch -i src -o out --recursive --brightness 0.1",
    ] {
        reject(
            root,
            cmd,
            &[
                "cannot lock image directory",
                "Wait for all writers to exit",
                "Retry only failed items",
                "apply --overwrite jobs for the same source directory",
            ],
        );
    }
    assert_eq!(hashes(&root.join("src")), original);
    let failed = "apply -i src/a.png -o new.png --overwrite --brightness 0.1";
    reject(
        root,
        failed,
        &["cannot lock image directory", "no transaction remains"],
    );
    holder.stdin.take().unwrap().write_all(&[0]).unwrap();
    assert!(holder.wait().unwrap().success());
    succeed(root, failed);
    assert_eq!(
        fs::read(root.join("new.png")).unwrap(),
        fs::read(root.join("once/a.png")).unwrap()
    );
    assert_eq!(hashes(&root.join("src")), original);
    succeed(
        root,
        "batch -i src -o src --recursive --overwrite --brightness 0.1",
    );
    assert_eq!(hashes(&root.join("src")), once);
}

#[test]
fn failed_in_place_batch_discards_staged_images_before_retry() {
    let tmp = fixture();
    let root = tmp.path();
    succeed(root, "batch -i src -o once --brightness 0.1");
    let last = root.join("src/b.png");
    let bytes = fs::read(&last).unwrap();
    fs::write(&last, b"broken").unwrap();
    let command = "batch -i src -o src --overwrite --brightness 0.1 --audit-report audit.json";
    reject(root, command, &["in-place batch aborted", "b.png"]);
    fs::write(last, bytes).unwrap();
    succeed(root, command);
    assert_eq!(hashes(&root.join("src")), hashes(&root.join("once")));
}

#[cfg(windows)]
#[test]
fn windows_write_failure_preserves_originals_and_allows_retry() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let tmp = fixture();
    let root = tmp.path();
    succeed(root, "batch -i src -o once --brightness 0.1");
    let command = "batch -i src -o src --overwrite --brightness 0.1";
    let last = root.join("src/b.png");
    let mut permissions = fs::metadata(&last).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&last, permissions).unwrap();
    reject(root, command, &["read-only destination", "b.png"]);
    let mut permissions = fs::metadata(&last).unwrap().permissions();
    permissions.set_readonly(false);
    fs::set_permissions(&last, permissions).unwrap();

    // Permit reading and staging but deny replacement of the second image.
    let blocker = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&last)
        .unwrap();
    reject(root, command, &["publish", "b.png"]);
    drop(blocker);
    succeed(root, command);
    assert_eq!(hashes(&root.join("src")), hashes(&root.join("once")));
}

#[test]
fn collisions_precede_every_write_even_on_a_failed_gate_or_decode() {
    let tmp = fixture();
    let root = tmp.path();
    fs::write(root.join("src/b.png"), b"corrupt").unwrap();
    reject(
        root,
        "audit -i src --report src/b.png --fail-on fail",
        &["src/b.png"],
    );
    reject(
        root,
        "batch -i src -o out --audit-report src/a.png --min-width 500 --fail-on warn",
        &["src/a.png"],
    );
    reject(
        root,
        "batch -i src -o out --audit-report out/b.png",
        &["out/b.png"],
    );
    reject(
        root,
        "batch -i src -o out --contact-sheet out/./a.png --overwrite",
        &["multiple files would overwrite `out/a.png` and `out/./a.png`"],
    );
    reject(
        root,
        "batch -i src -o out --contact-sheet sheet.png --audit-report new/../sheet.png",
        &["sheet.png", "new/../sheet.png"],
    );
    reject(
        root,
        "batch -i src -o out --audit-report out/a.png/report.json",
        &["out/a.png", "out/a.png/report.json"],
    );
    reject(
        root,
        "batch -i src -o src/sub --recursive",
        &["src", "src/sub"],
    );
    reject(
        root,
        "apply -i src/a.png -o out/a.png --save-recipe nested/../out/a.png",
        &["out/a.png", "nested/../out/a.png"],
    );
    reject(
        root,
        "export-pack -i src/b.png -o pack --audit-report pack/b-hero-1600.jpg",
        &["pack/b-hero-1600.jpg"],
    );
    reject(
        root,
        "export-pack -i src/a.png -o pack --contact-sheet src/a.png --overwrite",
        &["src/a.png"],
    );
    reject(
        root,
        "export-pack -i src/a.png -o pack --contact-sheet sheet.png --audit-report ./sheet.png",
        &["sheet.png", "./sheet.png"],
    );
    reject(
        root,
        "contact-sheet -i src -o src/b.png --overwrite",
        &["src/b.png"],
    );
    #[cfg(target_os = "macos")]
    reject(
        root,
        "batch -i src -o out --contact-sheet café.png --audit-report café.png",
        &["café.png", "café.png"],
    );
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    reject(
        root,
        "batch -i src -o out --contact-sheet out/A.png",
        &["out/a.png", "out/A.png"],
    );
}

#[test]
fn in_place_hard_link_conflict_names_both_inputs_in_scan_order() {
    for (nested, first, second) in [
        (
            "src/versions/old/a.png",
            "src/a.png",
            "src/versions/old/a.png",
        ),
        ("src/0/old/a.png", "src/0/old/a.png", "src/a.png"),
    ] {
        let tmp = fixture();
        let root = tmp.path();
        fs::create_dir_all(root.join(nested).parent().unwrap()).unwrap();
        fs::hard_link(root.join("src/a.png"), root.join(nested)).unwrap();
        #[cfg(unix)]
        let before = fs::metadata(root.join(first)).unwrap();

        reject(
            root,
            "batch -i src -o src --recursive --overwrite --brightness 0.1 --json",
            &[
                &format!("`{first}` and `{second}`"),
                "share the same file",
                "separate output directory",
                "back up both paths",
                "verify independent copies",
            ],
        );
        #[cfg(windows)]
        assert!(same_file::is_same_file(root.join(first), root.join(second)).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let after = fs::metadata(root.join(first)).unwrap();
            assert_eq!(after.ino(), before.ino());
            assert_eq!(after.ino(), fs::metadata(root.join(second)).unwrap().ino());
            assert_eq!(after.nlink(), before.nlink());
        }
    }
}

#[cfg(unix)]
fn check_escaped_conflict(first: &Path, second: &Path, expected: &str) {
    use std::os::unix::fs::MetadataExt;

    for reverse in [false, true] {
        let tmp = fixture();
        let root = tmp.path();
        let first = root.join("src").join(first);
        let second = root.join("src").join(second);
        let (original, link) = if reverse {
            (&second, &first)
        } else {
            (&first, &second)
        };
        fs::rename(root.join("src/a.png"), original).unwrap();
        fs::hard_link(original, link).unwrap();
        let before = snapshot(root);
        let metadata = fs::metadata(original).unwrap();
        let result = run(
            root,
            "batch -i src -o src --recursive --overwrite --brightness 0.1 --json",
        );
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        let error = std::str::from_utf8(&result.stderr).unwrap();
        assert!(error.contains(expected), "{error:?}");
        assert_eq!(error.matches('`').count(), 4);
        assert!(!error.trim_end_matches('\n').chars().any(char::is_control));
        assert_eq!(snapshot(root), before);
        for path in [&first, &second] {
            let after = fs::metadata(path).unwrap();
            assert_eq!(after.ino(), metadata.ino());
            assert_eq!(after.nlink(), metadata.nlink());
        }
    }
}

#[cfg(unix)]
#[test]
fn hard_link_conflict_escapes_delimiters_and_controls() {
    check_escaped_conflict(
        Path::new("a` and `fake.png"),
        Path::new("雪 片.png"),
        r"cannot edit `src/a\x60 and \x60fake.png` and `src/雪 片.png`",
    );
    check_escaped_conflict(
        Path::new("a\nx.png"),
        Path::new("a\\nx.png"),
        r"cannot edit `src/a\nx.png` and `src/a\\nx.png`",
    );
    check_escaped_conflict(
        Path::new("a\r\t\u{1b}[2J.png"),
        Path::new("z.png"),
        r"cannot edit `src/a\r\t\u{1b}[2J.png` and `src/z.png`",
    );
}

#[cfg(target_os = "linux")]
#[test]
fn hard_link_conflict_distinguishes_non_utf8_names() {
    use std::os::unix::ffi::OsStrExt;

    check_escaped_conflict(
        Path::new(std::ffi::OsStr::from_bytes(b"\xfe.png")),
        Path::new(std::ffi::OsStr::from_bytes(b"\xff.png")),
        r"cannot edit `src/\xfe.png` and `src/\xff.png`",
    );
}

#[test]
fn hard_links_and_skipped_outputs_are_reserved() {
    let tmp = fixture();
    let root = tmp.path();
    fs::create_dir(root.join("out")).unwrap();
    fs::write(root.join("out/b.png"), b"skipped").unwrap();
    fs::hard_link(root.join("out/b.png"), root.join("report.json")).unwrap();
    fs::hard_link(root.join("src/a.png"), root.join("alias.png")).unwrap();
    reject(
        root,
        "audit -i src/a.png --report alias.png --overwrite",
        &["src/a.png", "alias.png"],
    );
    reject(
        root,
        "apply -i src/a.png -o alias.png --overwrite",
        &["src/a.png", "alias.png"],
    );
    reject(
        root,
        "batch -i src -o out --audit-report report.json",
        &["out/b.png", "report.json"],
    );
    reject(
        root,
        "batch -i src -o out --audit-report out/b.png",
        &["out/b.png"],
    );
    reject(
        root,
        "batch -i src -o out --contact-sheet alias.png --overwrite",
        &["src/a.png", "alias.png"],
    );
    fs::hard_link(root.join("out/b.png"), root.join("out/a.png")).unwrap();
    reject(
        root,
        "batch -i src -o out --overwrite",
        &["out/a.png", "out/b.png"],
    );
    fs::create_dir(root.join("pack")).unwrap();
    fs::hard_link(root.join("src/a.png"), root.join("pack/a-hero-1600.jpg")).unwrap();
    reject(
        root,
        "export-pack -i src/a.png -o pack --overwrite",
        &["src/a.png", "pack/a-hero-1600.jpg"],
    );
}

#[cfg(unix)]
#[test]
fn links_inside_the_input_are_skipped_and_output_redirects_are_blocked() {
    use std::os::unix::fs::symlink;

    let tmp = fixture();
    let root = tmp.path();
    fs::create_dir(root.join("external")).unwrap();
    fs::copy(root.join("src/a.png"), root.join("external/c.png")).unwrap();
    symlink("../external/c.png", root.join("src/file.png")).unwrap();
    symlink("../external", root.join("src/dir")).unwrap();
    symlink(".", root.join("src/loop")).unwrap();
    symlink("missing.png", root.join("src/broken.png")).unwrap();
    symlink("src", root.join("alias")).unwrap();
    symlink("src/a.png", root.join("alias.png")).unwrap();
    symlink("out", root.join("out-alias")).unwrap();
    reject(
        root,
        "batch -i src -o out --contact-sheet out-alias/a.png",
        &["out/a.png", "out-alias/a.png"],
    );
    reject(
        root,
        "audit -i alias --report alias.png --overwrite",
        &["alias.png", "src/a.png"],
    );
    reject(
        root,
        "audit -i alias.png --report src/a.png --overwrite",
        &["alias.png", "src/a.png"],
    );
    reject(
        root,
        "contact-sheet -i src -o alias/b.png --overwrite",
        &["alias/b.png", "src/b.png"],
    );
    reject(
        root,
        "batch -i src -o out --audit-report alias/a.png --overwrite",
        &["alias/a.png", "src/a.png"],
    );
    fs::create_dir(root.join("out")).unwrap();
    reject(
        root,
        "batch -i src -o out --contact-sheet out-alias/a.png",
        &["out/a.png", "out-alias/a.png"],
    );
    symlink("../external", root.join("out/dir")).unwrap();
    reject(
        root,
        "batch -i src -o out --audit-report out/dir/report.json",
        &["out/dir/report.json", "out/dir"],
    );
    symlink("missing", root.join("out/b.png")).unwrap();
    reject(root, "batch -i src -o out --overwrite", &["out/b.png"]);
    fs::remove_file(root.join("out/b.png")).unwrap();
    assert!(succeed(root, "audit -i alias --recursive --json").contains("\"total_items\": 2"));
    assert!(
        succeed(root, "contact-sheet -i alias -o sheet.png --tile-size 64").contains("2 tiles")
    );
    assert!(
        succeed(root, "batch -i alias -o out --recursive --json").contains("\"total_files\": 2")
    );
    fs::remove_file(root.join("src/dir")).unwrap();
    fs::create_dir(root.join("src/dir")).unwrap();
    fs::copy(root.join("src/b.png"), root.join("src/dir/c.png")).unwrap();
    reject(
        root,
        "batch -i src -o out --recursive --overwrite",
        &["out/dir/c.png", "out/dir"],
    );
}

#[cfg(any(unix, windows))]
#[test]
fn verified_resume_through_album_link_matches_real_path_and_skips_inner_links() {
    let dir = fixture();
    let root = dir.path();
    fs::create_dir(root.join("src/sub")).unwrap();
    fs::write(
        root.join("src/sub/c.png"),
        generate_sample_png_bytes(120, 80).unwrap(),
    )
    .unwrap();
    fs::create_dir(root.join("external")).unwrap();
    fs::copy(root.join("src/a.png"), root.join("external/hidden.png")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("src", root.join("album")).unwrap();
        symlink("../external/hidden.png", root.join("src/file.png")).unwrap();
        symlink("../external", root.join("src/dir")).unwrap();
        symlink("..", root.join("src/sub/loop")).unwrap();
        symlink("missing.png", root.join("src/broken.png")).unwrap();
    }
    #[cfg(windows)]
    {
        // Junctions work without granting symbolic-link creation privileges.
        let setup = Command::new("pwsh")
            .current_dir(root)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                r#"
                $ErrorActionPreference = 'Stop'
                foreach ($pair in @(@('album', 'src'), @('src/dir', 'external'))) {
                    $target = (Resolve-Path -LiteralPath $pair[1]).Path
                    $link = New-Item -ItemType Junction -Path $pair[0] -Target $target
                    if ($link.LinkType -ne 'Junction' -or
                        -not ($link.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                        throw "Expected a junction at $($pair[0])"
                    }
                }
            "#,
            ])
            .output()
            .expect("start PowerShell to create album junctions");
        assert!(
            setup.status.success(),
            "Junction setup failed: {}",
            String::from_utf8_lossy(&setup.stderr)
        );
        for (link, target) in [("album", "src"), ("src/dir", "external")] {
            assert_eq!(
                fs::canonicalize(root.join(link)).unwrap(),
                fs::canonicalize(root.join(target)).unwrap()
            );
        }
    }

    let originals = snapshot(root);
    let read = |path: &str| fs::read(root.join(path)).unwrap();
    for input in ["src", "album"] {
        let result = succeed(
            root,
            &format!("contact-sheet -i {input} -o {input}.png --columns 2 --tile-size 240"),
        );
        assert!(result.contains("2 tiles"));
    }
    assert_eq!(read("src.png"), read("album.png"));
    let audit = |input: &str| -> serde_json::Value {
        serde_json::from_str(&succeed(
            root,
            &format!("audit -i {input} --recursive --json"),
        ))
        .unwrap()
    };
    let source_audit = audit("src");
    assert_eq!(audit("album"), source_audit);
    let ids = ["a.png", "b.png", "sub/c.png"];
    assert_eq!(source_audit["total_items"], ids.len());
    for (item, id) in source_audit["items"].as_array().unwrap().iter().zip(ids) {
        assert_eq!(item["id"].as_str().unwrap().replace('\\', "/"), id);
    }

    let batch = |input: &str, label: &str, brightness: &str| {
        format!(
            "batch -i {input} -o out --recursive --verify-existing --brightness {brightness} --json --audit-report {label}.json --contact-sheet {label}.png"
        )
    };
    let first: serde_json::Value =
        serde_json::from_str(&succeed(root, &batch("src", "first", "0.2"))).unwrap();
    assert_eq!(first["succeeded"], 3);
    assert_eq!(first["contact_sheet_tiles"], 3);
    reject(
        root,
        &batch("album", "first", "0.2"),
        &["first.png", "first.json"],
    );

    let exports = ids.map(|id| read(&format!("out/{id}")));
    for (label, written) in [("full", 0), ("partial", 1), ("restored", 0)] {
        if label == "partial" {
            fs::remove_file(root.join("out/sub/c.png")).unwrap();
        }
        if label == "restored" {
            let before = snapshot(root);
            let changed = run(root, &batch("album", label, "0.4"));
            assert_eq!(changed.status.code(), Some(1));
            let failed: serde_json::Value = serde_json::from_slice(&changed.stdout).unwrap();
            assert_eq!(failed["failed"], 3);
            assert_eq!(failed["verified_existing"], 0);
            assert_eq!(snapshot(root), before);
        }
        let retry: serde_json::Value =
            serde_json::from_str(&succeed(root, &batch("album", label, "0.2"))).unwrap();
        assert_eq!(retry["succeeded"], written);
        assert_eq!(retry["verified_existing"], 3 - written);
        assert_eq!(retry["audit"], first["audit"]);
        assert_eq!(read(&format!("{label}.json")), read("first.json"));
        assert_eq!(read(&format!("{label}.png")), read("first.png"));
        for (index, item) in retry["items"].as_array().unwrap().iter().enumerate() {
            let id = ids[index];
            assert_eq!(
                item["input"].as_str().unwrap().replace('\\', "/"),
                format!("album/{id}")
            );
            assert_eq!(
                item["output"].as_str().unwrap().replace('\\', "/"),
                format!("out/{id}")
            );
            assert_eq!(read(&format!("out/{id}")), exports[index]);
        }
    }
    let final_state = snapshot(root);
    for (path, entry) in originals {
        assert_eq!(final_state[&path], entry);
    }
}

#[test]
fn explicit_overwrite_and_resume_keep_their_intended_scope() {
    let tmp = fixture();
    let root = tmp.path();
    let original = fs::read(root.join("src/a.png")).unwrap();
    reject(root, "sample -o src/a.png", &["src/a.png", "--overwrite"]);
    reject(
        root,
        "suggest grayscale -o src/a.png",
        &["src/a.png", "unused .json"],
    );
    succeed(root, "sample -o sample.png --width 96 --height 64");
    succeed(
        root,
        "sample -o sample.png --width 64 --height 96 --overwrite",
    );
    succeed(root, "suggest grayscale -o recipe.json");
    succeed(root, "suggest grayscale -o recipe.json --overwrite");
    reject(
        root,
        "apply -i src/a.png -o out.png --recipe recipe.json --save-recipe ./recipe.json --overwrite",
        &["recipe.json", "./recipe.json"],
    );
    reject(
        root,
        "batch -i src -o out --recipe recipe.json --audit-report recipe.json --overwrite",
        &["recipe.json"],
    );
    succeed(
        root,
        "apply -i src/a.png -o ./src/a.png --grayscale --overwrite",
    );
    assert_ne!(fs::read(root.join("src/a.png")).unwrap(), original);
    let before = fs::read(root.join("src/b.png")).unwrap();
    succeed(root, "batch -i src -o src --grayscale --overwrite");
    assert_ne!(fs::read(root.join("src/b.png")).unwrap(), before);
    fs::create_dir(root.join("out")).unwrap();
    fs::write(root.join("out/a.png"), &original).unwrap();
    let text = succeed(root, "batch -i src -o out --audit-report audit.json");
    assert!(text.contains("1 written · 1 skipped"));
    assert_eq!(fs::read(root.join("out/a.png")).unwrap(), original);
    reject(
        root,
        "audit -i src --report audit.json",
        &["audit.json", "--overwrite"],
    );
    succeed(root, "audit -i src --report audit.json --overwrite");
}

#[test]
fn report_outputs_reject_image_paths_before_audit_batch_or_pack_work() {
    let tmp = fixture();
    let root = tmp.path();
    let jpeg = root.join("old-report.jpg");
    let png = root.join("old-report.PNG");
    fs::write(&jpeg, image_bytes("old-report.jpg")).unwrap();
    fs::write(&png, image_bytes("old-report.png")).unwrap();
    let jpeg_bytes = fs::read(&jpeg).unwrap();
    let png_bytes = fs::read(&png).unwrap();

    reject(
        root,
        "audit -i src --report old-report.jpg --overwrite",
        &["old-report.jpg", "unused .json"],
    );
    assert_eq!(fs::read(&jpeg).unwrap(), jpeg_bytes);
    reject(
        root,
        "batch -i src -o fresh-out --audit-report old-report.PNG --overwrite",
        &["old-report.PNG", "unused .json"],
    );
    assert_eq!(fs::read(&png).unwrap(), png_bytes);
    fs::create_dir(root.join("inside-out")).unwrap();
    let inside = root.join("inside-out/other.jpg");
    fs::write(&inside, image_bytes("other.jpg")).unwrap();
    let inside_bytes = fs::read(&inside).unwrap();
    reject(
        root,
        "batch -i src -o inside-out --audit-report inside-out/other.jpg --overwrite",
        &["inside-out/other.jpg", "unused .json"],
    );
    assert_eq!(fs::read(&inside).unwrap(), inside_bytes);
    for mode in ["", "--overwrite", "--verify-existing"] {
        reject(
            root,
            &format!("batch -i src -o inside-out {mode} --audit-report inside-out/missing.jpg"),
            &["--audit-report", "inside-out/missing.jpg", "unused .json"],
        );
    }
    assert!(!root.join("inside-out/missing.jpg").exists());
    fs::create_dir(root.join("pack-out")).unwrap();
    reject(
        root,
        "export-pack -i src/a.png -o pack-out --audit-report pack-out/未用换行图.JPG --overwrite",
        &["--audit-report", "pack-out/未用换行图.JPG", "unused .json"],
    );
    assert!(!root.join("pack-out/未用换行图.JPG").exists());
    reject(
        root,
        "export-pack -i src/a.png -o fresh-pack --audit-report missing/report.JPEG --overwrite",
        &["missing/report.JPEG", "unused .json"],
    );
    assert!(!root.join("fresh-out").exists());
    assert!(!root.join("fresh-pack").exists());
    assert!(!root.join("missing").exists());

    let first = succeed(
        root,
        "batch -i src -o delivered --audit-report delivered.json --contact-sheet delivered.png --overwrite --json",
    );
    let first_json: serde_json::Value = serde_json::from_str(&first).unwrap();
    assert_eq!(first_json["succeeded"], 2);
    assert!(root.join("delivered.json").is_file());
    assert!(root.join("delivered.png").is_file());
    let verified = succeed(
        root,
        "batch -i src -o delivered --verify-existing --audit-report verified.json --contact-sheet verified.png --json",
    );
    let verified_json: serde_json::Value = serde_json::from_str(&verified).unwrap();
    assert_eq!(verified_json["verified_existing"], 2);
    assert!(root.join("verified.json").is_file());
    assert!(root.join("verified.png").is_file());
}

#[cfg(unix)]
#[test]
fn report_image_extension_error_escapes_special_path_on_one_line() {
    let tmp = fixture();
    let root = tmp.path();
    let special = "report\n[FAIL] old.jpg";
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(["audit", "-i", "src", "--report", special, "--overwrite"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains(r"report\n[FAIL] old.jpg"), "{stderr:?}");
}

#[test]
fn recipe_outputs_reject_image_paths_before_any_work_and_accept_recipe_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let input = root.join("photo.jpg");
    let png_input = root.join("photo.png");
    fs::write(&input, image_bytes("photo.jpg")).unwrap();
    fs::write(&png_input, image_bytes("photo.png")).unwrap();
    let original = fs::read(&input).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap()
    };

    let occupied = root.join("occupied.jpg");
    fs::write(&occupied, image_bytes("occupied.jpg")).unwrap();
    let occupied_bytes = fs::read(&occupied).unwrap();
    let suggest_occupied = run(&[
        "suggest",
        "--local-only",
        "--output",
        occupied.to_str().unwrap(),
        "grayscale",
        "--overwrite",
    ]);
    assert!(!suggest_occupied.status.success());
    assert!(
        String::from_utf8_lossy(&suggest_occupied.stderr).contains("choose an unused .json path")
    );
    assert_eq!(fs::read(&occupied).unwrap(), occupied_bytes);

    let occupied_png = root.join("occupied.PNG");
    fs::write(&occupied_png, image_bytes("occupied.png")).unwrap();
    let occupied_png_bytes = fs::read(&occupied_png).unwrap();
    let suggest_occupied_png = run(&[
        "suggest",
        "--local-only",
        "--output",
        occupied_png.to_str().unwrap(),
        "grayscale",
        "--overwrite",
    ]);
    assert!(!suggest_occupied_png.status.success());
    assert_eq!(fs::read(&occupied_png).unwrap(), occupied_png_bytes);

    let empty_upper = root.join("missing").join("recipe.PNG");
    let suggest_empty = run(&[
        "suggest",
        "--local-only",
        "--output",
        empty_upper.to_str().unwrap(),
        "grayscale",
        "--overwrite",
    ]);
    assert!(!suggest_empty.status.success());
    assert!(!empty_upper.parent().unwrap().exists());
    assert!(!String::from_utf8_lossy(&suggest_empty.stderr).contains("request"));

    let empty_camera = root.join("missing-camera").join("recipe.HEIC");
    let suggest_camera = run(&[
        "suggest",
        "--local-only",
        "--output",
        empty_camera.to_str().unwrap(),
        "grayscale",
    ]);
    assert!(!suggest_camera.status.success());
    assert!(!empty_camera.parent().unwrap().exists());

    let apply_bad = root.join("apply-bad.webp");
    let apply_bad_bytes = image_bytes("apply-bad.webp");
    fs::write(&apply_bad, &apply_bad_bytes).unwrap();
    let apply_out = root.join("published.png");
    let apply_rejected = run(&[
        "apply",
        "-i",
        input.to_str().unwrap(),
        "-o",
        apply_out.to_str().unwrap(),
        "--preset",
        "clean-product",
        "--save-recipe",
        apply_bad.to_str().unwrap(),
        "--overwrite",
    ]);
    assert!(!apply_rejected.status.success());
    assert!(
        String::from_utf8_lossy(&apply_rejected.stderr).contains("choose an unused .json path")
    );
    assert_eq!(fs::read(&input).unwrap(), original);
    assert_eq!(fs::read(&apply_bad).unwrap(), apply_bad_bytes);
    assert!(!apply_out.exists());

    let saved = root.join("saved.recipe");
    let first_out = root.join("first.png");
    let applied = run(&[
        "apply",
        "-i",
        png_input.to_str().unwrap(),
        "-o",
        first_out.to_str().unwrap(),
        "--preset",
        "clean-product",
        "--save-recipe",
        saved.to_str().unwrap(),
    ]);
    assert!(applied.status.success());
    let saved_json = root.join("saved.json");
    fs::rename(&saved, &saved_json).unwrap();
    let second_out = root.join("second.png");
    let reapplied = run(&[
        "apply",
        "-i",
        png_input.to_str().unwrap(),
        "-o",
        second_out.to_str().unwrap(),
        "--recipe",
        saved_json.to_str().unwrap(),
    ]);
    assert!(reapplied.status.success());
    assert_eq!(fs::read(first_out).unwrap(), fs::read(second_out).unwrap());

    for recipe_path in [root.join("suggested"), root.join("suggested.recipe")] {
        let suggested = run(&[
            "suggest",
            "--local-only",
            "--output",
            recipe_path.to_str().unwrap(),
            "grayscale",
        ]);
        assert!(suggested.status.success());
        assert!(recipe_path.is_file());
    }
}

#[cfg(unix)]
#[test]
fn recipe_image_extension_error_escapes_special_paths_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let input = root.join("photo.png");
    fs::write(&input, image_bytes("photo.png")).unwrap();
    let special = "recipe\n[PASS] photo.jpg";
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "suggest",
            "--local-only",
            "--output",
            special,
            "grayscale",
            "--overwrite",
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains(r"recipe\n[PASS] photo.jpg"), "{stderr:?}");
}

#[test]
fn all_recipe_and_report_writers_reject_tiff_and_raw_extensions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/photo.png"), image_bytes("photo.png")).unwrap();
    let old_tiff = root.join("old.TIFF");
    fs::write(&old_tiff, image_bytes("old.tiff")).unwrap();
    let old_bytes = fs::read(&old_tiff).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap()
    };
    let cases = [
        vec![
            "suggest",
            "--local-only",
            "-o",
            "old.TIFF",
            "grayscale",
            "--overwrite",
        ],
        vec![
            "apply",
            "-i",
            "src/photo.png",
            "-o",
            "applied.png",
            "--preset",
            "clean-product",
            "--save-recipe",
            "old.TIFF",
            "--overwrite",
        ],
        vec!["audit", "-i", "src", "--report", "old.TIFF", "--overwrite"],
        vec![
            "batch",
            "-i",
            "src",
            "-o",
            "out",
            "--audit-report",
            "old.TIFF",
            "--overwrite",
        ],
        vec![
            "export-pack",
            "-i",
            "src/photo.png",
            "-o",
            "pack",
            "--audit-report",
            "old.TIFF",
            "--overwrite",
        ],
    ];
    for args in cases {
        let result = run(&args);
        assert!(!result.status.success(), "{args:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("old.TIFF"), "{args:?}: {stderr}");
        assert!(stderr.contains(".json"), "{args:?}: {stderr}");
        assert!(!stderr.contains("pass --overwrite"), "{args:?}: {stderr}");
    }
    assert_eq!(fs::read(&old_tiff).unwrap(), old_bytes);
    assert!(!root.join("applied.png").exists());
    assert!(!root.join("out").exists());
    assert!(!root.join("pack").exists());

    for (name, command) in [
        (
            "missing/develop.DNG",
            vec![
                "suggest",
                "--local-only",
                "-o",
                "missing/develop.DNG",
                "grayscale",
            ],
        ),
        (
            "missing/camera.CR3",
            vec![
                "batch",
                "-i",
                "src",
                "-o",
                "fresh",
                "--audit-report",
                "missing/camera.CR3",
            ],
        ),
        (
            "missing/large.JXL",
            vec![
                "export-pack",
                "-i",
                "src/photo.png",
                "-o",
                "fresh-pack",
                "--audit-report",
                "missing/large.JXL",
            ],
        ),
    ] {
        let result = run(&command);
        assert!(!result.status.success(), "{name}: {command:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains(name) && stderr.contains(".json"),
            "{name}: {stderr}"
        );
    }
    assert!(!root.join("missing").exists());
    assert!(
        run(&["audit", "-i", "src", "--report", "recovered.json"])
            .status
            .success()
    );
    assert!(root.join("recovered.json").is_file());
}

#[test]
fn sample_rejects_non_png_suffix_before_generation_and_recovers_on_png_path() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let occupied = root.join("album150.LMTw/real.jpg");
    fs::create_dir_all(occupied.parent().unwrap()).unwrap();
    let jpeg = image::RgbImage::from_pixel(32, 24, image::Rgb([31, 97, 163]));
    jpeg.save_with_format(&occupied, image::ImageFormat::Jpeg)
        .unwrap();
    let original_jpeg = fs::read(&occupied).unwrap();
    let before = snapshot(root);

    let rejected_jpeg = run(root, "sample -o album150.LMTw/real.jpg --overwrite");
    let jpeg_stderr = String::from_utf8_lossy(&rejected_jpeg.stderr);
    assert!(!rejected_jpeg.status.success());
    assert!(
        jpeg_stderr.contains("album150.LMTw/real.jpg"),
        "{jpeg_stderr}"
    );
    assert!(
        jpeg_stderr.contains("choose an unused .png path"),
        "{jpeg_stderr}"
    );
    assert_eq!(fs::read(&occupied).unwrap(), original_jpeg);

    let rejected = run(root, "sample -o album150.LMTw/check.log --overwrite");
    let stderr = String::from_utf8_lossy(&rejected.stderr);
    assert!(!rejected.status.success());
    assert!(stderr.contains("album150.LMTw/check.log"), "{stderr}");
    assert!(stderr.contains("choose an unused .png path"), "{stderr}");
    assert_eq!(
        stderr.matches("album150.LMTw/check.log").count(),
        1,
        "{stderr}"
    );
    assert_eq!(snapshot(root), before);

    for path in [
        "missing/levels/sample.webp",
        "missing/other/levels/sample.heic",
    ] {
        reject(root, &format!("sample -o {path} --overwrite"), &[path]);
    }
    assert!(!root.join("missing").exists());

    succeed(
        root,
        "sample -o album150.LMTw/recovered.PNG --width 32 --height 24",
    );
    assert!(root.join("album150.LMTw/recovered.PNG").is_file());
    succeed(root, "sample -o legacy-sample --width 16 --height 16");
    assert!(root.join("legacy-sample").is_file());
    assert_eq!(fs::read(&occupied).unwrap(), original_jpeg);
}

#[test]
fn sample_png_extension_check_preserves_existing_conflict_protection() {
    let tmp = fixture();
    let root = tmp.path();
    let before = fs::read(root.join("src/a.png")).unwrap();
    reject(root, "sample -o src/a.png", &["src/a.png", "--overwrite"]);
    assert_eq!(fs::read(root.join("src/a.png")).unwrap(), before);
}

#[test]
fn new_names_use_the_destination_filesystems_equivalence() {
    let tmp = fixture();
    let root = tmp.path();
    for (first, second) in [("ς.png", "σ.png"), ("ſ.png", "s.png")] {
        let probe = root.join(first);
        fs::write(&probe, b"probe").unwrap();
        let aliases = root.join(second).exists();
        fs::remove_file(probe).unwrap();
        if !aliases {
            continue;
        }
        fs::copy(root.join("src/a.png"), root.join("src").join(first)).unwrap();
        for flag in ["--audit-report", "--contact-sheet"] {
            for overwrite in ["", "--overwrite"] {
                reject(
                    root,
                    &format!("batch -i src -o out {flag} out/{second} {overwrite}"),
                    &[first, second],
                );
            }
        }
        fs::remove_file(root.join("src").join(first)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn linked_parents_are_checked_through_every_alias() {
    use std::os::unix::fs::symlink;

    let tmp = fixture();
    let root = tmp.path();
    fs::create_dir(root.join("out")).unwrap();
    fs::create_dir(root.join("external")).unwrap();
    fs::write(root.join("external/x.png"), b"external").unwrap();
    symlink("../external", root.join("out/l")).unwrap();
    symlink("out/l", root.join("via")).unwrap();
    symlink("via", root.join("outer")).unwrap();
    for cmd in ["batch -i src", "export-pack -i src/a.png"] {
        for flag in ["--audit-report", "--contact-sheet"] {
            reject(
                root,
                &format!("{cmd} -o out --overwrite {flag} outer/x.png"),
                &["outer/x.png", "out/l"],
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn unwritable_sidecars_preserve_existing_outputs_and_leave_no_directories() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = fixture();
    let root = tmp.path();
    let deny = root.join("deny");
    fs::create_dir(&deny).unwrap();
    fs::create_dir(root.join("out")).unwrap();
    fs::write(root.join("out/a.png"), b"existing").unwrap();
    fs::write(root.join("out/a-hero-1600.jpg"), b"existing").unwrap();
    fs::set_permissions(&deny, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(deny.join("probe"), b"x").is_err() {
        for cmd in ["batch -i src", "export-pack -i src/a.png"] {
            for flag in ["--audit-report", "--contact-sheet"] {
                let target = if flag == "--audit-report" {
                    "deny/report.json"
                } else {
                    "deny/x.png"
                };
                reject(
                    root,
                    &format!("{cmd} -o out --overwrite {flag} {target}"),
                    &[target, "Permission denied"],
                );
            }
        }
        reject(
            root,
            "apply -i src/a.png -o src/a.png --overwrite --grayscale --save-recipe deny/recipe.json",
            &["deny/recipe.json", "Permission denied"],
        );
        reject(
            root,
            "batch -i src -o new/nested --audit-report deny/report.json",
            &["deny/report.json", "Permission denied"],
        );
    }
    fs::set_permissions(&deny, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn verify_existing_matches_bytes_and_rejects_changed_inputs_and_recipes() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --brightness 0.1 --json";
    let first: serde_json::Value = serde_json::from_str(&succeed(root, base)).unwrap();
    assert!(first.get("verified_existing").is_none());
    let before = snapshot(root);
    let verified: serde_json::Value =
        serde_json::from_str(&succeed(root, &format!("{base} --verify-existing"))).unwrap();
    assert_eq!(verified["verified_existing"], 2);
    assert_eq!(verified["skipped"], 2);
    assert_eq!(verified["succeeded"], 0);
    assert_eq!(verified["audit"], first["audit"]);
    assert_eq!(snapshot(root), before);

    let source = root.join("src/a.png");
    let mut image = image::open(&source).unwrap().into_rgba8();
    image.get_pixel_mut(10, 10).0[0] ^= 128;
    image.save(&source).unwrap();
    let skipped: serde_json::Value = serde_json::from_str(&succeed(root, base)).unwrap();
    assert_eq!(skipped["skipped"], 2);
    let before = snapshot(root);
    let result = run(root, &format!("{base} --verify-existing"));
    assert_eq!(result.status.code(), Some(1));
    let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(data["verified_existing"], 1);
    assert_eq!(data["verification_abort"]["errors"], 1);
    assert_eq!(data["verification_abort"]["rolled_back"], 0);
    assert_eq!(data["items"][0]["verification_status"], "error");
    assert_eq!(data["items"][1]["verification_status"], "verified");
    assert!(!String::from_utf8_lossy(&result.stderr).contains("[ROLLBACK]"));
    assert_eq!(data["failed"], 1);
    assert_eq!(data["audit"]["overall_status"], "fail");
    assert!(
        data["items"][0]["error"]
            .as_str()
            .unwrap()
            .contains("output bytes differ")
    );
    assert_eq!(snapshot(root), before);

    reject(
        root,
        "batch -i src -o out --verify-existing --brightness 0.2",
        &["a.png", "b.png", "output bytes differ"],
    );
    reject(
        root,
        "batch -i src -o out --verify-existing --overwrite",
        &["--overwrite", "--verify-existing"],
    );
    reject(
        root,
        "batch -i src -o src --verify-existing",
        &["matches input directory"],
    );
}

fn assert_cancelled_delivery(
    root: &Path,
    expected_skipped: usize,
    expected_failed: usize,
) -> serde_json::Value {
    let command = "batch -i src -o out --verify-existing --audit-report report.json --contact-sheet sheet.png";
    let before = snapshot(root);
    let result = run(root, &format!("{command} --json"));
    assert_eq!(result.status.code(), Some(1));
    let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(data["succeeded"], 0);
    assert_eq!(data["skipped"], expected_skipped);
    assert_eq!(data["verified_existing"], expected_skipped);
    assert_eq!(data["failed"], expected_failed);
    for key in [
        "contact_sheet",
        "contact_sheet_tiles",
        "contact_sheet_omitted",
    ] {
        assert!(data.get(key).is_none(), "unexpected {key}");
    }
    assert_eq!(snapshot(root), before);

    let human = run(root, command);
    assert_eq!(human.status.code(), Some(1));
    let stdout = String::from_utf8(human.stdout).unwrap();
    let stderr = String::from_utf8(human.stderr).unwrap();
    assert!(stderr.contains("no outputs published"));
    assert!(stderr.contains("output bytes differ"));
    for text in [&stdout, &stderr] {
        assert!(!text.contains("sheet.png") && !text.contains("report.json"));
        assert!(!text.contains("contact sheet includes"));
    }
    assert_eq!(snapshot(root), before);
    data
}

#[test]
fn verify_existing_mixed_abort_and_same_path_recovery() {
    for (bad, missing) in [("a.png", "c.png"), ("c.png", "a.png")] {
        let dir = fixture();
        let root = dir.path();
        fs::copy(root.join("src/a.png"), root.join("src/c.png")).unwrap();
        succeed(root, "batch -i src -o out --verify-existing");
        fs::remove_file(root.join("out").join(missing)).unwrap();
        fs::write(root.join("out").join(bad), b"broken").unwrap();
        let data = assert_cancelled_delivery(root, 1, 2);
        let items = data["items"].as_array().unwrap();
        assert_eq!(items[1]["skipped"], true);
        for (name, message) in [(bad, "output bytes differ"), (missing, "Not published")] {
            let item = items
                .iter()
                .find(|item| item["input"].as_str().unwrap().ends_with(name))
                .unwrap();
            assert!(item["error"].as_str().unwrap().contains(message));
        }
        fs::remove_file(root.join("out").join(bad)).unwrap();
        let output = succeed(
            root,
            "batch -i src -o out --verify-existing --audit-report report.json --contact-sheet sheet.png",
        );
        assert!(output.contains("2 written · 1 skipped"));
        assert!(output.contains("Contact sheet: sheet.png (3 tiles)"));
        assert!(output.contains("Audit report : report.json"));
        succeed(root, "batch -i src -o fresh --contact-sheet fresh.png");
        for name in ["a.png", "b.png", "c.png"] {
            assert_eq!(
                fs::read(root.join("out").join(name)).unwrap(),
                fs::read(root.join("fresh").join(name)).unwrap()
            );
        }
        assert_eq!(
            fs::read(root.join("sheet.png")).unwrap(),
            fs::read(root.join("fresh.png")).unwrap()
        );
    }
}

#[test]
fn verify_existing_abort_omits_truncation_details_above_sheet_limit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    let image = generate_sample_png_bytes(64, 64).unwrap();
    let count = pixelpatch::contact_sheet::MAX_CONTACT_SHEET_TILES + 2;
    for i in 0..count {
        fs::write(root.join(format!("src/{i:03}.png")), &image).unwrap();
    }
    succeed(root, "batch -i src -o out");
    fs::write(root.join(format!("out/{:03}.png", count - 1)), b"broken").unwrap();
    assert_cancelled_delivery(root, count - 1, 1);
}

#[test]
fn verify_existing_checks_every_block_before_publishing_missing_images() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --verify-existing --json";
    fs::write(
        root.join("src/b.png"),
        generate_sample_png_bytes(512, 384).unwrap(),
    )
    .unwrap();
    succeed(root, base);
    let complete = snapshot(root);
    let existing = root.join("out/b.png");
    let bytes = fs::read(&existing).unwrap();
    assert!(bytes.len() > 3 * 16 * 1024);
    // a.png sorts before b.png, so its replacement is staged before the
    // mismatch. The helper checks rollback in both JSON and human modes.
    fs::remove_file(root.join("out/a.png")).unwrap();
    let reject_bytes = |changed: &[u8]| {
        fs::write(&existing, changed).unwrap();
        let data = assert_cancelled_delivery(root, 0, 2);
        let error = data["items"][1]["error"].as_str().unwrap();
        let sizes = format!(
            "output bytes differ (existing {} B, recomputed {} B)",
            changed.len(),
            bytes.len()
        );
        assert!(error.contains(&sizes), "{error}");
    };
    for index in [0, bytes.len() / 2, bytes.len() - 1] {
        let mut changed = bytes.clone();
        changed[index] ^= 1;
        reject_bytes(&changed);
    }
    reject_bytes(&bytes[..bytes.len() - 1]);
    let mut longer = bytes.clone();
    longer.push(0);
    reject_bytes(&longer);

    fs::write(&existing, &bytes).unwrap();
    let retry: serde_json::Value = serde_json::from_str(&succeed(root, base)).unwrap();
    assert_eq!(retry["verified_existing"], 1);
    assert_eq!(retry["succeeded"], 1);
    assert_eq!(snapshot(root), complete);
}

#[cfg(unix)]
#[test]
fn verify_existing_unreadable_output_keeps_the_missing_image_unpublished() {
    use std::os::unix::fs::PermissionsExt;

    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --verify-existing --json --audit-report report.json --contact-sheet sheet.png";
    succeed(root, "batch -i src -o out");
    fs::remove_file(root.join("out/a.png")).unwrap();
    let existing = root.join("out/b.png");
    let before = snapshot(root);
    let permissions = existing.metadata().unwrap().permissions();
    fs::set_permissions(&existing, fs::Permissions::from_mode(0o000)).unwrap();
    // Root can still open a mode-000 file. The injected reader test also
    // covers failures on privileged runners and non-Unix hosts.
    let denied = fs::File::open(&existing).is_err();
    let result = denied.then(|| run(root, base));
    fs::set_permissions(&existing, permissions).unwrap();
    if let Some(result) = result {
        assert_eq!(result.status.code(), Some(1));
        let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(data["succeeded"], 0);
        assert_eq!(data["verified_existing"], 0);
        assert_eq!(data["verification_abort"]["errors"], 1);
        assert_eq!(data["verification_abort"]["rolled_back"], 1);
        assert_eq!(data["items"][0]["verification_status"], "rolled_back");
        assert_eq!(data["items"][1]["verification_status"], "error");
        let error = data["items"][1]["error"].as_str().unwrap();
        assert!(
            error.contains("read existing output `out/b.png`"),
            "{error}"
        );
        assert!(!error.contains("output bytes differ"));
        assert_eq!(snapshot(root), before);
    }
}

#[test]
fn verify_existing_cancels_staged_outputs_on_any_error() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --verify-existing --json";
    succeed(root, base);
    let a = root.join("out/a.png");
    let b = root.join("out/b.png");
    let original = fs::read(&b).unwrap();
    fs::remove_file(&a).unwrap();
    let mut different = original.clone();
    // A trailing byte leaves the decoded pixels identical.
    different.push(0);
    fs::write(&b, different).unwrap();
    let data = assert_cancelled_delivery(root, 0, 2);
    assert!(
        data["items"][0]["error"]
            .as_str()
            .unwrap()
            .contains("Not published")
    );
    assert!(
        data["items"][1]["error"]
            .as_str()
            .unwrap()
            .contains("output bytes differ")
    );
    fs::write(&b, &original).unwrap();
    let partial: serde_json::Value = serde_json::from_str(&succeed(
        root,
        &format!("{base} --audit-report report.json --contact-sheet sheet.png"),
    ))
    .unwrap();
    assert_eq!(partial["succeeded"], 1);
    assert_eq!(partial["verified_existing"], 1);
    assert_eq!(partial["contact_sheet_tiles"], 2);
    assert_eq!(fs::read(&b).unwrap(), original);
    reject(
        root,
        &format!("{base} --audit-report report.json"),
        &["already exists"],
    );
    reject(
        root,
        &format!("{base} --contact-sheet out/a.png"),
        &["a.png"],
    );
    fs::hard_link(&b, root.join("alias.json")).unwrap();
    reject(
        root,
        &format!("{base} --audit-report alias.json"),
        &["alias.json", "b.png"],
    );
    fs::write(root.join("src/a.png"), b"bad input").unwrap();
    fs::write(&b, b"bad output").unwrap();
    reject(
        root,
        "batch -i src -o out --verify-existing",
        &[
            "a.png",
            "b.png",
            "not a recognized image",
            "output bytes differ",
        ],
    );
}

#[test]
fn verify_existing_uses_encoding_options_and_preserves_audit_gates() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --format jpeg --quality 85 --verify-existing";
    succeed(root, base);
    succeed(root, base);
    reject(
        root,
        "batch -i src -o out --format jpeg --quality 20 --verify-existing",
        &["output bytes differ"],
    );
    reject(
        root,
        &format!("{base} --target-kb 1"),
        &["output bytes differ"],
    );
    reject(
        root,
        &format!("{base} --min-width 4000 --fail-on fail"),
        &["quality audit gate"],
    );
    // A different recipe that produces the same bytes still matches.
    succeed(root, &format!("{base} --brightness 0"));
}

#[test]
fn verified_resume_names_all_occupied_auxiliary_paths_and_recovers() {
    for (sheet, report) in [(true, false), (false, true), (true, true)] {
        for json in ["", "--json"] {
            let dir = fixture();
            let root = dir.path();
            let base = "batch -i src -o out --verify-existing";
            succeed(root, base);
            if sheet {
                fs::write(root.join("sheet.png"), b"old sheet").unwrap();
            }
            if report {
                fs::write(root.join("audit.json"), b"old report").unwrap();
            }
            let before = snapshot(root);
            let result = run(
                root,
                &format!("{base} {json} --contact-sheet sheet.png --audit-report audit.json"),
            );
            assert_eq!(result.status.code(), Some(1));
            assert!(result.stdout.is_empty());
            let error = String::from_utf8(result.stderr).unwrap();
            assert!(error.contains("choose new paths"), "{error}");
            assert_eq!(
                error.contains("--contact-sheet `sheet.png`"),
                sheet,
                "{error}"
            );
            assert_eq!(
                error.contains("--audit-report `audit.json`"),
                report,
                "{error}"
            );
            assert!(!error.contains("--overwrite"), "{error}");
            assert_eq!(snapshot(root), before);

            let new_sheet = if sheet { "new.png" } else { "sheet.png" };
            let new_report = if report { "new.json" } else { "audit.json" };
            let stdout = succeed(
                root,
                &format!("{base} {json} --contact-sheet {new_sheet} --audit-report {new_report}"),
            );
            assert!(!stdout.contains("--overwrite"));
            assert!(root.join(new_sheet).is_file());
            assert!(root.join(new_report).is_file());
            let after = snapshot(root);
            for (path, entry) in before {
                assert_eq!(after[&path], entry);
            }
        }
    }
}

#[test]
fn ordinary_batch_preflight_lists_only_occupied_attachments() {
    let dir = fixture();
    let root = dir.path();
    let base = ["batch", "-i", "src", "-o", "out", "--grayscale"];
    let sheet = "旧 sheet 'v1'.png";
    let report = "旧 report `v1`.json";
    let next_sheet = "new sheet.png";
    let next_report = "new report.json";
    let run = |sheet: &str, report: &str| {
        Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(base)
            .args(["--contact-sheet", sheet, "--audit-report", report])
            .output()
            .unwrap()
    };
    let initial = run(sheet, report);
    assert!(
        initial.status.success(),
        "{}",
        String::from_utf8_lossy(&initial.stderr)
    );
    // Keep a decodable image whose bytes an overwrite would replace.
    fs::copy(root.join("src/a.png"), root.join("out/a.png")).unwrap();
    fs::remove_file(root.join("out/b.png")).unwrap();
    let before = snapshot(root);
    for (sheet_path, report_path, sheet_conflict, report_conflict) in [
        (sheet, report, true, true),
        (next_sheet, report, false, true),
        (sheet, next_report, true, false),
    ] {
        let result = run(sheet_path, report_path);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        let error = String::from_utf8(result.stderr).unwrap();
        assert_eq!(
            error.contains("--contact-sheet `旧 sheet 'v1'.png` already exists"),
            sheet_conflict,
            "{error}"
        );
        assert_eq!(
            error.contains(r"--audit-report `旧 report \x60v1\x60.json` already exists"),
            report_conflict,
            "{error}"
        );
        assert!(
            error.contains("choose new paths only for the listed options"),
            "{error}"
        );
        assert!(
            error.contains("--overwrite also rewrites existing batch images"),
            "{error}"
        );
        assert!(!error.contains("pass --overwrite"), "{error}");
        assert_eq!(snapshot(root), before);
    }

    let result = run(next_sheet, next_report);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let after = snapshot(root);
    for (path, entry) in before {
        assert_eq!(after[&path], entry, "{}", path.display());
    }
    assert!(root.join("out/b.png").is_file());
    assert!(root.join(next_sheet).is_file() && root.join(next_report).is_file());
    assert!(
        after
            .keys()
            .all(|path| !path.to_string_lossy().contains(".pixelpatch-"))
    );

    // Explicit overwrite still replaces an existing batch image and both attachments.
    let old_sheet = fs::read(root.join(sheet)).unwrap();
    let old_report = fs::read(root.join(report)).unwrap();
    let old_image = fs::read(root.join("out/a.png")).unwrap();
    let overwritten = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(base)
        .args([
            "--brightness",
            "0.3",
            "--overwrite",
            "--contact-sheet",
            sheet,
            "--audit-report",
            report,
        ])
        .output()
        .unwrap();
    assert!(
        overwritten.status.success(),
        "{}",
        String::from_utf8_lossy(&overwritten.stderr)
    );
    assert_ne!(fs::read(root.join(sheet)).unwrap(), old_sheet);
    assert_ne!(fs::read(root.join(report)).unwrap(), old_report);
    assert_ne!(fs::read(root.join("out/a.png")).unwrap(), old_image);
    assert_eq!(
        snapshot(root)[Path::new("src/a.png")],
        after[Path::new("src/a.png")]
    );
}

#[test]
fn batch_auxiliary_conflicts_keep_path_protections() {
    let dir = fixture();
    let root = dir.path();
    succeed(
        root,
        "batch -i src -o out --contact-sheet sheet.png --audit-report audit.json",
    );
    for flag in ["--contact-sheet sheet.png", "--audit-report audit.json"] {
        reject(
            root,
            &format!("batch -i src -o out {flag}"),
            &[
                "already exists",
                "choose new paths only for the listed options",
            ],
        );
    }
    let ordinary = "batch -i src -o out";
    reject(
        root,
        &format!("{ordinary} --contact-sheet fresh.png --audit-report fresh.png"),
        &["fresh.png", "multiple files"],
    );
    fs::create_dir(root.join("directory.png")).unwrap();
    reject(
        root,
        &format!("{ordinary} --contact-sheet directory.png --audit-report audit.json"),
        &["contact sheet `directory.png` is a directory"],
    );
    reject(
        root,
        &format!("{ordinary} --contact-sheet fresh.png --audit-report directory.png"),
        &["--audit-report `directory.png` is a directory"],
    );
    reject(
        root,
        &format!("{ordinary} --audit-report src/b.png"),
        &["src/b.png", "conflicts"],
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("audit.json", root.join("linked.json")).unwrap();
        reject(
            root,
            &format!("{ordinary} --audit-report linked.json"),
            &["--audit-report `linked.json` is a symbolic link"],
        );
    }
    reject(
        root,
        "batch -i src -o out --verify-existing --contact-sheet sheet.png --audit-report sheet.png",
        &["sheet.png", "multiple files"],
    );
    fs::hard_link(root.join("out/a.png"), root.join("alias.json")).unwrap();
    reject(
        root,
        "batch -i src -o out --verify-existing --contact-sheet sheet.png --audit-report alias.json",
        &["alias.json", "a.png"],
    );
    reject(
        root,
        "batch -i src -o out --verify-existing --audit-report src/b.png",
        &["src/b.png"],
    );
}

#[test]
fn ordinary_batch_reports_later_unsafe_attachment_after_occupied_sheet() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --grayscale";
    succeed(
        root,
        &format!("{base} --contact-sheet sheet.png --audit-report audit.json"),
    );
    fs::remove_file(root.join("out/b.png")).unwrap();
    fs::create_dir(root.join("directory.json")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("audit.json", root.join("linked.json")).unwrap();

    fs::hard_link(root.join("src/a.png"), root.join("source-alias.json")).unwrap();
    let unsafe_reports = [
        (
            "src/a.png",
            "output `src/a.png` conflicts with `src/a.png`".to_owned(),
        ),
        (
            "source-alias.json",
            "output `source-alias.json` conflicts with `src/a.png`".to_owned(),
        ),
        (
            "directory.json",
            "destination `directory.json` is a directory, not a file".to_owned(),
        ),
        #[cfg(unix)]
        (
            "linked.json",
            format!(
                "destination `linked.json` is a symbolic link to `{}`",
                fs::canonicalize(root.join("audit.json")).unwrap().display()
            ),
        ),
    ];
    let before = snapshot(root);
    fs::create_dir(root.join("unsafe.png")).unwrap();
    let first_only = run(root, &format!("{base} --contact-sheet unsafe.png"));
    let first_with_occupied = run(
        root,
        &format!("{base} --contact-sheet unsafe.png --audit-report audit.json"),
    );
    assert_eq!(first_only.status.code(), Some(1));
    assert_eq!(first_with_occupied.stderr, first_only.stderr);
    fs::remove_dir(root.join("unsafe.png")).unwrap();
    assert_eq!(snapshot(root), before);
    for (report, reason) in unsafe_reports {
        let run = |sheet: &str, extra: &str| {
            let result = run(
                root,
                &format!("{base} --contact-sheet {sheet} --audit-report {report} {extra}"),
            );
            assert_eq!(result.status.code(), Some(1));
            assert!(result.stdout.is_empty());
            assert_eq!(snapshot(root), before);
            String::from_utf8(result.stderr).unwrap()
        };
        let mixed = run("sheet.png", "");
        let unsafe_only = run("new.png", "");
        assert!(
            mixed.starts_with(
                "error: batch configuration error: --contact-sheet `sheet.png` already exists"
            ),
            "{mixed}"
        );
        let additional = format!(
            "Additional destination error for --audit-report: batch configuration error: {reason}"
        );
        assert_eq!(
            mixed.replace('\\', "/").lines().nth(1),
            Some(additional.as_str()),
            "{mixed}"
        );
        assert_eq!(mixed.matches("--audit-report").count(), 1, "{mixed}");
        assert!(mixed.contains("Resolve both destination errors"), "{mixed}");
        assert!(!mixed.contains("only for the listed options"), "{mixed}");
        assert!(!mixed.contains("--overwrite"), "{mixed}");
        assert_eq!(run("sheet.png", "--overwrite"), unsafe_only);
    }

    let text = succeed(
        root,
        &format!("{base} --contact-sheet new.png --audit-report new.json"),
    );
    assert!(
        text.contains("1 written") && text.contains("1 skipped"),
        "{text}"
    );
    let after = snapshot(root);
    for (path, entry) in before {
        assert_eq!(after[&path], entry, "{}", path.display());
    }
    assert!(root.join("out/b.png").is_file());
    assert!(root.join("new.png").is_file() && root.join("new.json").is_file());
    assert!(
        after
            .keys()
            .all(|path| !path.to_string_lossy().contains(".pixelpatch-"))
    );
}

#[test]
fn verified_resume_explains_equal_length_and_encoding_only_mismatches() {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::{ColorType, ImageEncoder, RgbaImage};

    let dir = fixture();
    let root = dir.path();
    let strict = "batch -i src -o out --verify-existing --keep-metadata";
    let a = root.join("out/a.png");
    let b = root.join("out/b.png");
    let pixels = image::open(root.join("src/a.png")).unwrap().into_rgba8();
    let encode = |image: &RgbaImage, compression| {
        let mut bytes = Vec::new();
        PngEncoder::new_with_quality(&mut bytes, compression, FilterType::NoFilter)
            .write_image(
                image,
                image.width(),
                image.height(),
                ColorType::Rgba8.into(),
            )
            .unwrap();
        bytes
    };

    // Passthrough lets us control the exact expected PNG bytes.
    let first = encode(&pixels, CompressionType::Uncompressed);
    fs::write(root.join("src/b.png"), &first).unwrap();
    succeed(root, strict);
    let original_a = fs::read(&a).unwrap();
    assert_eq!(fs::read(&b).unwrap(), first);

    // A valid PNG with identical decoded pixels but different compression.
    let recoded = encode(&pixels, CompressionType::Best);
    assert_ne!(original_a, recoded);
    assert_eq!(
        image::load_from_memory(&recoded).unwrap().into_rgba8(),
        pixels
    );
    fs::write(&a, recoded).unwrap();

    // Uncompressed RGBA rows have a fixed size even when a channel changes.
    let mut changed = pixels.clone();
    changed.get_pixel_mut(30, 23).0[0] ^= 1;
    let second = encode(&changed, CompressionType::Uncompressed);
    assert_eq!(first.len(), second.len());
    assert_ne!(first, second);
    fs::write(&b, &second).unwrap();
    let before = snapshot(root);
    let result = run(root, &format!("{strict} --json"));
    assert_eq!(result.status.code(), Some(1));
    let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(data["failed"], 2);
    assert_eq!(data["verified_existing"], 0);
    assert_eq!(data["succeeded"], 0);
    let error = data["items"][1]["error"].as_str().unwrap();
    assert!(error.contains(&format!(
        "existing {} B, recomputed {} B",
        second.len(),
        first.len()
    )));
    for text in [
        "output bytes differ",
        "encoded bytes",
        "cannot determine the cause",
        "--output-dir",
        "--audit-report",
        "--contact-sheet",
    ] {
        assert!(error.contains(text), "{error}");
    }
    assert_eq!(snapshot(root), before);
    reject(
        root,
        strict,
        &[
            "encoded bytes",
            "--output-dir",
            "--audit-report",
            "--contact-sheet",
        ],
    );
    fs::write(&a, &original_a).unwrap();
    fs::write(&b, &first).unwrap();
    let retry: serde_json::Value =
        serde_json::from_str(&succeed(root, &format!("{strict} --json"))).unwrap();
    assert_eq!(retry["verified_existing"], 2);
    assert_eq!(fs::read(&a).unwrap(), original_a);
    assert_eq!(fs::read(&b).unwrap(), first);
}

#[test]
fn recursive_batch_distinguishes_written_and_skipped_identical_covers() {
    for (kept, added) in [("a", "b"), ("b", "a")] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let image = generate_sample_png_bytes(96, 72).unwrap();
        for name in ["a", "b"] {
            fs::create_dir_all(root.join("src").join(name)).unwrap();
            fs::write(root.join(format!("src/{name}/cover.png")), &image).unwrap();
        }
        fs::create_dir_all(root.join("out").join(kept)).unwrap();
        fs::write(root.join(format!("out/{kept}/cover.png")), &image).unwrap();
        let before = snapshot(root);
        let command = "batch -i src -o out --recursive";
        let text = succeed(root, command).replace('\\', "/");
        assert!(
            text.contains(&format!("[PASS] [skipped] {kept}/cover.png")),
            "{text}"
        );
        assert!(
            text.contains(&format!("[PASS] [written] {added}/cover.png")),
            "{text}"
        );
        let after = snapshot(root);
        for (path, entry) in before {
            assert_eq!(after[&path], entry);
        }
        let retry = succeed(root, command).replace('\\', "/");
        assert_eq!(retry.matches("[PASS] [skipped]").count(), 2);
        assert_eq!(snapshot(root), after);
    }
}

#[test]
fn export_pack_gate_withholds_all_variants_and_auxiliaries() {
    let tmp = fixture();
    let root = tmp.path();
    fs::write(
        root.join("src/a.png"),
        generate_sample_png_bytes(1200, 800).unwrap(),
    )
    .unwrap();
    let base = "export-pack -i src/a.png -o pack -t web-responsive --audit-report pack/audit.json --contact-sheet pack/sheet.png";
    let gate = format!("{base} --gate-before-publish");
    reject(root, &gate, &["--fail-on"]);
    reject(
        root,
        &format!("{gate} --fail-on invalid"),
        &["warn", "fail"],
    );
    let before = snapshot(root);
    let fail = "--min-width 600 --fail-on fail";
    let result = run(root, &format!("{gate} {fail} --json"));
    assert_eq!(result.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(json["error"], "quality_gate");
    assert_eq!(json["published"], false);
    assert_eq!(json["not_published"], 3);
    assert_eq!(json["total_output_bytes"], 0);
    assert!(json["contact_sheet_path"].is_null());
    assert_eq!(json["audit"]["failed"], 1);
    let items = json["audit"]["items"].as_array().unwrap();
    assert_eq!(items[2]["width"], 480);
    assert!(
        items[2]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "min_width_unmet")
    );
    assert_eq!(snapshot(root), before);

    let warning = "--max-upscale 1.1";
    let passed = succeed(root, &format!("{gate} {warning} --fail-on fail --json"));
    let json: serde_json::Value = serde_json::from_str(&passed).unwrap();
    assert_eq!(json["audit"]["overall_status"], "warn");
    assert!(json.get("published").is_none());
    assert_eq!(
        json["audit"],
        serde_json::from_slice::<serde_json::Value>(
            &fs::read(root.join("pack/audit.json")).unwrap()
        )
        .unwrap()
    );
    let existing = snapshot(root);
    reject(root, &format!("{gate} {fail}"), &["already exists"]);
    let result = run(
        root,
        &format!("{gate} {warning} --fail-on warn --overwrite"),
    );
    assert_eq!(result.status.code(), Some(1));
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("not published") && text.contains("upscale_risk"));
    assert!(
        !text.contains("wrote")
            && !text.contains("Audit report :")
            && !text.contains("Contact sheet:")
    );
    assert_eq!(snapshot(root), existing);
    succeed(
        root,
        &format!("{gate} {warning} --fail-on fail --overwrite"),
    );
    assert_eq!(snapshot(root), existing);
    let default = run(root, &format!("{base} {fail} --overwrite --json"));
    assert_eq!(default.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&default.stdout).unwrap();
    assert!(json.get("published").is_none());
    assert_eq!(json["audit"]["failed"], 1);
    assert_ne!(snapshot(root), existing);
}

#[test]
fn prepublication_gate_preserves_outputs_and_keeps_the_real_audit() {
    let tmp = fixture();
    let root = tmp.path();
    let base = "batch -i src -o out --brightness 0.1 --gate-before-publish";
    let aux = "--audit-report reports/audit.json --contact-sheet reports/sheet.png";
    reject(root, base, &["--fail-on"]);
    reject(
        root,
        &format!("{base} --fail-on invalid"),
        &["warn", "fail"],
    );
    let before = snapshot(root);
    for (flags, code) in [
        ("--min-width 500 --fail-on fail", "min_width_unmet"),
        ("--contrast -0.99 --fail-on warn", "low_contrast"),
    ] {
        let result = run(root, &format!("{base} {flags} {aux} --json"));
        assert_eq!(result.status.code(), Some(1));
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json["error"], "quality_gate");
        assert_eq!(json["published"], false);
        assert_eq!(json["succeeded"], 0);
        assert_eq!(json["failed"], 0);
        assert_eq!(json["not_published"], 2);
        assert!(json.get("contact_sheet").is_none());
        assert!(
            json["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["ok"] == false)
        );
        assert!(
            json["audit"]["items"][0]["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == code)
        );
        assert_eq!(snapshot(root), before);
    }
    let human = run(
        root,
        &format!("{base} --min-width 500 --fail-on fail {aux}"),
    );
    assert_eq!(human.status.code(), Some(1));
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("[FAIL] [not published] a.png") && text.contains("min_width_unmet"));
    assert!(!text.contains("[written]") && !text.contains("Audit report :"));
    assert_eq!(snapshot(root), before);
    let passed = succeed(
        root,
        &format!("{base} --contrast -0.99 --fail-on fail {aux} --json"),
    );
    let json: serde_json::Value = serde_json::from_str(&passed).unwrap();
    assert_eq!(json["succeeded"], 2);
    assert_eq!(json["audit"]["overall_status"], "warn");
    assert!(json.get("published").is_none());
    let source = snapshot(root);
    for destination in ["out", "src"] {
        let command = format!(
            "batch -i src -o {destination} --overwrite --gate-before-publish --min-width 500 --fail-on fail {aux} --json"
        );
        let result = run(root, &command);
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(snapshot(root), source);
    }
    let skipped = run(
        root,
        &format!("{base} --min-width 500 --fail-on fail --audit-report other.json --json"),
    );
    let json: serde_json::Value = serde_json::from_slice(&skipped.stdout).unwrap();
    assert_eq!(json["skipped"], 2);
    assert_eq!(json["not_published"], 0);
    assert_eq!(json["published"], false);
    assert_eq!(snapshot(root), source);
}

#[test]
fn prepublication_gate_distinguishes_processing_verification_and_residual_failures() {
    let tmp = fixture();
    let root = tmp.path();
    let base = "batch -i src -o out --brightness 0.1 --gate-before-publish --fail-on fail --json";
    succeed(root, "batch -i src -o out --brightness 0.1");
    fs::remove_file(root.join("out/b.png")).unwrap();
    let before = snapshot(root);
    let under_gate = run(root, &format!("{base} --verify-existing --min-width 500"));
    let json: serde_json::Value = serde_json::from_slice(&under_gate.stdout).unwrap();
    assert_eq!(json["verified_existing"], 1);
    assert_eq!(json["not_published"], 1);
    assert!(json.get("verification_abort").is_none());
    assert!(
        json["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item.get("verification_status").is_none())
    );
    assert_eq!(snapshot(root), before);
    fs::write(root.join("out/a.png"), b"mismatch").unwrap();
    let before = snapshot(root);
    let mismatch = run(root, &format!("{base} --verify-existing --min-width 500"));
    assert_eq!(mismatch.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&mismatch.stdout).unwrap();
    assert!(
        json["items"][0]["error"]
            .as_str()
            .unwrap()
            .contains("output bytes differ")
    );
    assert!(json.get("error").is_none());
    assert_eq!(snapshot(root), before);
    let tx = root.join("out/.pixelpatch-ABC123");
    fs::create_dir(&tx).unwrap();
    fs::write(tx.join("pixelpatch-transaction-v1"), b"preparingpublishing").unwrap();
    let before = snapshot(root);
    let guarded = run(
        root,
        &format!("{base} --overwrite --fail-on-incomplete-publish --min-width 500"),
    );
    let json: serde_json::Value = serde_json::from_slice(&guarded.stdout).unwrap();
    assert_eq!(json["error"], "incomplete_publish");
    assert_eq!(snapshot(root), before);
    fs::write(root.join("src/b.png"), b"broken").unwrap();
    let before = snapshot(root);
    let broken = run(root, &base.replace("-o out", "-o fresh"));
    assert_eq!(broken.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&broken.stdout).unwrap();
    assert_eq!(json["failed"], 1);
    assert_eq!(json["not_published"], 1);
    assert_eq!(json["succeeded"], 0);
    assert!(json["items"][1]["error"].is_string());
    assert_eq!(snapshot(root), before);
}

#[test]
fn ordinary_resume_diagnoses_damaged_outputs_and_keeps_good_outputs_on_retry() {
    let dir = fixture();
    let root = dir.path();
    let valid = fs::read(root.join("src/a.png")).unwrap();
    for folder in ["good", "bad", "missing"] {
        fs::create_dir_all(root.join("src").join(folder)).unwrap();
        fs::write(root.join(format!("src/{folder}/cover.png")), &valid).unwrap();
    }
    fs::create_dir_all(root.join("out/good")).unwrap();
    fs::create_dir_all(root.join("out/bad")).unwrap();
    fs::write(root.join("out/good/cover.png"), &valid).unwrap();
    fs::write(root.join("out/bad/cover.png"), b"broken output").unwrap();
    let before = snapshot(root);
    let base = "batch -i src -o out --recursive --grayscale";
    let gate = format!("{base} --fail-on fail --min-width 500");
    let guarded = run(
        root,
        &format!(
            "{gate} --gate-before-publish --issues-only --audit-report report.json --contact-sheet sheet.png"
        ),
    );
    assert_eq!(guarded.status.code(), Some(1));
    let text = String::from_utf8_lossy(&guarded.stdout).replace('\\', "/");
    let err = String::from_utf8_lossy(&guarded.stderr);
    let audit_issues =
        "skipped output read/decode errors: 1 · quality failures: 4 (skipped: 1, new: 3)";
    assert_eq!(
        text.lines().next().unwrap(),
        format!(
            "Batch not published (images): 0 written · 3 withheld · 2 skipped · {audit_issues}"
        )
    );
    assert!(text.contains("[skipped] bad/cover.png"));
    assert!(text.contains("out/bad/cover.png"), "{text}");
    assert!(text.contains("[skipped] good/cover.png"));
    assert!(!text.contains("pass --overwrite") && !text.contains("[written]"));
    assert_eq!(
        text.matches("skipped output read/decode errors:").count(),
        1
    );
    assert_eq!(
        err.lines().last().unwrap(),
        format!(
            "error: quality audit gate triggered --fail-on fail: {audit_issues} · images written: 0 · images withheld: 3"
        )
    );
    assert!(
        err.contains("Check permissions") && err.contains("move only damaged outputs"),
        "{err}"
    );
    assert_eq!(snapshot(root), before);

    let json = run(root, &format!("{gate} --gate-before-publish --json"));
    assert_eq!(json.status.code(), Some(1));
    let data: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(data["error"], "quality_gate");
    assert_eq!(data["not_published"], 3);
    assert_eq!(data["failed"], 0);
    assert_eq!(data["skipped"], 2);
    assert!(data.get("verification_abort").is_none());
    assert!(!String::from_utf8_lossy(&json.stderr).contains("Check permissions"));
    assert_eq!(snapshot(root), before);

    let result = run(root, &format!("{gate} --issues-only"));
    assert_eq!(result.status.code(), Some(1));
    let err = String::from_utf8_lossy(&result.stderr);
    let text = String::from_utf8_lossy(&result.stdout);
    assert!(
        text.lines().next().unwrap().starts_with(&format!(
            "Batch complete (images): 3 written · 2 skipped · {audit_issues} in "
        )),
        "{text}"
    );
    assert_eq!(
        err.lines().last().unwrap(),
        format!(
            "error: quality audit gate `balanced` triggered --fail-on fail: {audit_issues} · images written: 3"
        )
    );
    assert!(root.join("out/missing/cover.png").is_file());
    let after = snapshot(root);
    for (path, entry) in before {
        assert_eq!(after[&path], entry);
    }

    fs::write(root.join("src/z.png"), b"bad input").unwrap();
    let before = snapshot(root);
    let bad = run(root, &format!("{base} --issues-only"));
    assert_eq!(bad.status.code(), Some(1));
    let text = String::from_utf8_lossy(&bad.stdout);
    let mixed = "processing failures: 1 · skipped output read/decode errors: 1";
    assert!(
        text.lines().next().unwrap().starts_with(&format!(
            "Batch complete (images): 0 written · 5 skipped · {mixed} in "
        )),
        "{text}"
    );
    let paths = text.replace('\\', "/");
    assert!(
        paths.contains("[skipped] bad/cover.png") && !paths.contains("[skipped] good/cover.png")
    );
    assert!(!text.contains("pass --overwrite"));
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(err.contains("z.png"));
    assert_eq!(
        err.lines().last().unwrap(),
        format!("error: batch completed with errors: {mixed} · images written: 0")
    );
    assert_eq!(snapshot(root), before);
    fs::remove_file(root.join("src/z.png")).unwrap();

    let text = succeed(root, base);
    assert!(
        text.lines().next().unwrap().starts_with(
            "Batch complete (images): 0 written · 5 skipped · skipped output read/decode errors: 1 in "
        ),
        "{text}"
    );
    fs::remove_file(root.join("out/missing/cover.png")).unwrap();
    let single = run(root, &format!("{base} --fail-on fail"));
    assert_eq!(single.status.code(), Some(1));
    let err = String::from_utf8_lossy(&single.stderr);
    assert_eq!(
        err.lines().last().unwrap(),
        "error: quality audit gate `balanced` triggered --fail-on fail: skipped output read/decode errors: 1 · images written: 1"
    );
    assert!(root.join("out/missing/cover.png").is_file());
    fs::rename(root.join("out/bad/cover.png"), root.join("backup.png")).unwrap();
    assert!(succeed(root, base).contains("1 written"));
    let after = snapshot(root);
    assert_eq!(after[Path::new("out/good/cover.png")], Entry::File(valid));
    assert_eq!(
        after[Path::new("backup.png")],
        Entry::File(b"broken output".to_vec())
    );
    assert!(
        after
            .keys()
            .all(|path| !path.to_string_lossy().contains(".pixelpatch-"))
    );
}

#[test]
fn ordinary_resume_retries_with_fresh_attachment_paths() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --grayscale --fail-on fail";
    succeed(root, base);
    let valid_source = fs::read(root.join("src/a.png")).unwrap();
    let good = fs::read(root.join("out/a.png")).unwrap();
    fs::write(root.join("out/b.png"), b"broken output").unwrap();
    fs::write(root.join("src/c.png"), b"broken input").unwrap();

    let options = "--issues-only --audit-report original.json --contact-sheet original.png";
    let failed = run(root, &format!("{base} {options}"));
    assert_eq!(failed.status.code(), Some(1));
    let text = String::from_utf8_lossy(&failed.stdout).replace('\\', "/");
    let err = String::from_utf8_lossy(&failed.stderr).replace('\\', "/");
    assert!(
        text.starts_with("Batch complete (images): 0 written · 2 skipped · processing failures: 1"),
        "{text}"
    );
    assert!(text.contains("out/b.png"), "{text}");
    assert!(text.contains("Audit report : original.json"), "{text}");
    assert!(text.contains("Contact sheet: original.png"), "{text}");
    assert!(!text.contains("No new files written"), "{text}");
    assert!(!text.contains("[not written] c.png"), "{text}");
    assert_eq!(err.matches("src/c.png").count(), 1, "{err}");
    assert!(err.contains("Check the listed failed inputs"), "{err}");
    assert!(err.contains("move only damaged outputs"), "{err}");
    assert!(
        err.contains("choose new paths for --audit-report and --contact-sheet"),
        "{err}"
    );

    fs::remove_file(root.join("src/c.png")).unwrap();
    fs::write(root.join("src/a.png"), b"broken comparison input").unwrap();
    let comparison = run(root, base);
    assert_eq!(comparison.status.code(), Some(1));
    let err = String::from_utf8_lossy(&comparison.stderr);
    assert!(err.contains("Check the listed failed inputs"), "{err}");
    assert!(err.contains("source comparison errors: 1"), "{err}");
    fs::write(root.join("src/a.png"), &valid_source).unwrap();

    let sheet_only = run(root, &format!("{base} --contact-sheet only.png"));
    assert_eq!(sheet_only.status.code(), Some(1));
    let err = String::from_utf8_lossy(&sheet_only.stderr);
    assert!(
        err.contains("choose a new path for --contact-sheet"),
        "{err}"
    );
    assert!(!err.contains("--audit-report"), "{err}");
    assert!(root.join("only.png").is_file());

    fs::rename(root.join("out/b.png"), root.join("backup.png")).unwrap();
    fs::write(root.join("src/c.png"), valid_source).unwrap();
    let before = snapshot(root);
    for (flags, conflict) in [
        (options, "--contact-sheet `original.png` already exists"),
        (
            "--audit-report original.json --contact-sheet next.png",
            "--audit-report `original.json` already exists",
        ),
    ] {
        let retry = run(root, &format!("{base} {flags}"));
        assert_eq!(retry.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&retry.stderr).contains(conflict));
        assert_eq!(snapshot(root), before);
    }

    let text = succeed(
        root,
        &format!("{base} --audit-report next.json --contact-sheet next.png"),
    );
    assert!(text.contains("2 written") && text.contains("Audit report : next.json"));
    assert!(text.contains("Contact sheet: next.png"));
    let after = snapshot(root);
    for (path, entry) in before {
        assert_eq!(after[&path], entry, "{}", path.display());
    }
    assert_eq!(after[Path::new("out/a.png")], Entry::File(good));
    assert!(root.join("out/b.png").is_file() && root.join("out/c.png").is_file());
    assert!(
        after
            .keys()
            .all(|path| !path.to_string_lossy().contains(".pixelpatch-"))
    );

    let zero = succeed(
        root,
        &format!("{base} --audit-report clean.json --contact-sheet clean.png"),
    );
    assert!(zero.starts_with("Batch complete (images): 0 written"));
    assert!(!zero.contains("No new files written"));
    assert!(
        zero.contains("Contact sheet: clean.png") && zero.contains("Audit report : clean.json")
    );
    assert!(root.join("clean.png").is_file() && root.join("clean.json").is_file());

    let dir = fixture();
    let root = dir.path();
    for input in ["src/a.png", "src/b.png"] {
        fs::write(root.join(input), b"broken input").unwrap();
    }
    let before = snapshot(root);
    let guarded = run(root, &format!("{base} {options} --gate-before-publish"));
    assert_eq!(guarded.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&guarded.stderr).contains("choose a new path"));
    assert_eq!(snapshot(root), before);

    let failed = run(root, &format!("{base} {options}"));
    assert_eq!(failed.status.code(), Some(1));
    let text = String::from_utf8_lossy(&failed.stdout);
    let err = String::from_utf8_lossy(&failed.stderr);
    assert!(text.contains("Audit report : original.json"));
    assert!(!text.contains("Contact sheet:"));
    assert!(
        err.contains("choose a new path for --audit-report"),
        "{err}"
    );
    assert!(!err.contains("--contact-sheet"), "{err}");
    assert!(root.join("original.json").is_file());
    assert!(!root.join("original.png").exists());
}

#[test]
fn issues_only_keeps_causes_and_quality_findings_without_changing_delivery() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --issues-only";
    let strict = format!("{base} --verify-existing");
    let before = snapshot(root);
    let invalid = run(root, &format!("{strict} --json"));
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(snapshot(root), before);

    let gated = run(
        root,
        &format!("{base} --contrast -0.99 --fail-on warn --gate-before-publish"),
    );
    assert_eq!(gated.status.code(), Some(1));
    let text = String::from_utf8(gated.stdout).unwrap();
    assert!(
        text.contains("low_contrast") && text.contains("[not published]"),
        "{text}"
    );
    assert!(!text.contains("[rolled back]"));
    assert_eq!(snapshot(root), before);

    let text = succeed(
        root,
        &format!("{base} --min-width 80 --audit-report report.json"),
    );
    assert!(
        text.contains("[FAIL] [written] b.png") && text.contains("min_width_unmet"),
        "{text}"
    );
    assert!(!text.contains("a.png"), "{text}");
    let audit: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("report.json")).unwrap()).unwrap();
    assert_eq!(audit["items"].as_array().unwrap().len(), 2);
    assert!(root.join("out/a.png").exists() && root.join("out/b.png").exists());

    fs::remove_file(root.join("out/a.png")).unwrap();
    fs::write(root.join("src/c.png"), b"broken").unwrap();
    fs::write(root.join("src/d.png"), b"broken").unwrap();
    let before = snapshot(root);
    let result = run(root, &format!("{strict} --min-width 80"));
    assert_eq!(result.status.code(), Some(1));
    let text = String::from_utf8(result.stdout).unwrap();
    let errors = String::from_utf8(result.stderr).unwrap();
    assert!(
        text.contains("2 direct error(s), 1 rolled back, 1 verified"),
        "{text}"
    );
    assert!(!text.contains("a.png") && !errors.contains("a.png"));
    assert!(text.contains("[FAIL] [verified] b.png") && text.contains("min_width_unmet"));
    for name in ["c.png", "d.png"] {
        assert!(text.contains(&format!("{name} [cause]")) && errors.contains(name));
    }
    assert!(!errors.contains("See [rolled back]"));
    assert!(errors.contains("Keep --verify-existing"));
    assert_eq!(snapshot(root), before);
    let last = errors.lines().last().unwrap();
    assert!(last.contains("c.png") && last.contains("d.png"), "{last}");

    for name in ["e.png", "f.png", "g.png"] {
        fs::write(root.join("src").join(name), b"broken").unwrap();
    }
    let result = run(root, &strict);
    assert_eq!(result.status.code(), Some(1));
    let errors = String::from_utf8(result.stderr).unwrap();
    let last = errors.lines().last().unwrap();
    assert!(
        last.contains("e.png") && last.ends_with("(+2 more)"),
        "{last}"
    );
    assert!(!last.contains("f.png") && errors.contains("f.png") && errors.contains("g.png"));
}

#[test]
fn verified_abort_identifies_causes_before_many_discarded_outputs() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --verify-existing";
    succeed(root, base);
    fs::rename(root.join("src/b.png"), root.join("src/y.png")).unwrap();
    fs::rename(root.join("out/b.png"), root.join("out/y.png")).unwrap();
    let good = fs::read(root.join("out/y.png")).unwrap();
    let mut changed = good.clone();
    changed[0] ^= 1;
    fs::write(root.join("out/y.png"), changed).unwrap();
    for i in 0..24 {
        fs::copy(
            root.join("src/a.png"),
            root.join(format!("src/m{i:02}.png")),
        )
        .unwrap();
    }
    let before = snapshot(root);
    let command = format!("{base} --contact-sheet sheet.png --audit-report report.json");
    let result = run(root, &command);
    assert_eq!(result.status.code(), Some(1));
    let text = String::from_utf8(result.stdout).unwrap();
    let errors = String::from_utf8(result.stderr).unwrap().replace('\\', "/");
    assert!(
        errors.trim_start().starts_with("[FAIL] src/y.png"),
        "{errors}"
    );
    assert_eq!(errors.matches("output bytes differ").count(), 1);
    assert_eq!(errors.matches("Not published because").count(), 1);
    assert!(
        errors.contains("1 direct error(s), 24 rolled back"),
        "{errors}"
    );
    assert!(text.starts_with("Batch not published: 1 direct error(s), 24 rolled back, 1 verified"));
    assert!(
        errors
            .trim_end()
            .ends_with("first cause: src/y.png -> out/y.png")
    );
    assert_eq!(text.matches("[rolled back]").count(), 24);
    assert!(text.contains("[verified] a.png"));
    assert!(text.contains("[not published] y.png [cause]"));
    for i in 0..24 {
        assert!(text.contains(&format!("[not published] m{i:02}.png [rolled back]")));
    }
    assert_eq!(snapshot(root), before);

    // Add another independent failure after the mismatch. Quality flags
    // cannot replace verification diagnostics or publish auxiliary files.
    fs::write(root.join("src/z.png"), b"broken").unwrap();
    let before = snapshot(root);
    let strict = format!("{command} --min-width 4000 --fail-on fail --gate-before-publish");
    let result = run(root, &strict);
    assert_eq!(result.status.code(), Some(1));
    let errors = String::from_utf8(result.stderr).unwrap().replace('\\', "/");
    assert!(
        errors.contains("2 direct error(s), 24 rolled back"),
        "{errors}"
    );
    assert!(errors.contains("src/y.png") && errors.contains("src/z.png"));
    assert_eq!(errors.matches("not a recognized image").count(), 1);
    assert_eq!(errors.matches("Not published because").count(), 1);
    let result = run(root, &format!("{strict} --json"));
    assert_eq!(result.status.code(), Some(1));
    let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(String::from_utf8_lossy(&result.stderr).contains("2 direct error(s), 24 rolled back"));
    assert_eq!(data["items"].as_array().unwrap().len(), 27);
    assert_eq!(data["failed"], 26);
    assert_eq!(data["succeeded"], 0);
    assert_eq!(data["verified_existing"], 1);
    assert_eq!(
        data["verification_abort"],
        serde_json::json!({"errors":2,"rolled_back":24})
    );
    assert!(data.get("error").is_none() && data.get("not_published").is_none());
    for item in data["items"].as_array().unwrap() {
        let path = Path::new(item["input"].as_str().unwrap());
        match path.file_name().unwrap().to_str().unwrap() {
            "a.png" => assert_eq!(item["verification_status"], "verified"),
            "y.png" | "z.png" => assert_eq!(item["verification_status"], "error"),
            _ => {
                assert_eq!(item["verification_status"], "rolled_back");
                assert_eq!(
                    item["error"],
                    "Not published because the verified batch failed"
                );
            }
        }
    }
    assert_eq!(snapshot(root), before);

    fs::remove_file(root.join("src/z.png")).unwrap();
    fs::write(root.join("out/y.png"), good).unwrap();
    let retry: serde_json::Value =
        serde_json::from_str(&succeed(root, &format!("{base} --json"))).unwrap();
    assert_eq!(retry["succeeded"], 24);
    assert_eq!(retry["verified_existing"], 2);
    let complete = snapshot(root);
    let matched: serde_json::Value =
        serde_json::from_str(&succeed(root, &format!("{base} --json"))).unwrap();
    assert_eq!(matched["verified_existing"], 26);
    for data in [retry, matched] {
        assert!(data.get("verification_abort").is_none());
        assert!(
            data["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item.get("verification_status").is_none())
        );
    }
    assert_eq!(snapshot(root), complete);
}

#[test]
fn batch_delivery_status_is_independent_of_quality_and_strict_rollback() {
    let dir = fixture();
    let root = dir.path();
    let base = "batch -i src -o out --verify-existing";
    let gate = run(root, &format!("{base} --min-width 4000 --fail-on fail"));
    assert_eq!(gate.status.code(), Some(1));
    let text = String::from_utf8(gate.stdout).unwrap();
    assert!(text.contains("[FAIL] [written] a.png"), "{text}");
    assert!(text.contains("[FAIL] [written] b.png"), "{text}");
    assert!(root.join("out/a.png").exists() && root.join("out/b.png").exists());

    let old = fs::read(root.join("out/b.png")).unwrap();
    fs::remove_file(root.join("out/a.png")).unwrap();
    fs::write(root.join("src/c.png"), b"broken").unwrap();
    let before = snapshot(root);
    let aborted = run(root, base);
    assert_eq!(aborted.status.code(), Some(1));
    let text = String::from_utf8(aborted.stdout).unwrap();
    assert!(text.contains("[ROLLBACK] [not published] a.png"), "{text}");
    assert!(
        text.contains("Quality of verified outputs [balanced]: 1 pass, 0 warn, 0 fail"),
        "{text}"
    );
    assert!(text.contains("[PASS] [verified] b.png"), "{text}");
    assert!(text.contains("[FAIL] [not published] c.png"), "{text}");
    assert!(!text.contains("[written]"));
    let errors = String::from_utf8(aborted.stderr).unwrap();
    assert_eq!(errors.matches("Not published because").count(), 1);
    assert_eq!(errors.matches("not a recognized image").count(), 1);
    assert_eq!(snapshot(root), before);

    fs::remove_file(root.join("src/c.png")).unwrap();
    let resumed = succeed(root, base);
    assert!(resumed.contains("[PASS] [written] a.png"));
    assert!(resumed.contains("[PASS] [verified] b.png"));
    assert_eq!(fs::read(root.join("out/b.png")).unwrap(), old);
    fs::write(root.join("out/a.png"), b"broken").unwrap();
    let existing = succeed(root, "batch -i src -o out");
    assert!(existing.contains("[FAIL] [skipped] a.png"));
    assert!(existing.contains("cannot decode existing output"));
    assert_eq!(fs::read(root.join("out/a.png")).unwrap(), b"broken");
}

#[test]
fn batch_preserves_every_processing_error_and_json_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for i in 0..128 {
        let folder = root.join(format!("src/{i:03}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("cover.png"), b"bad").unwrap();
    }
    let before = snapshot(root);
    let command = "batch -i src -o out --recursive";
    let human = run(root, command);
    assert_eq!(human.status.code(), Some(1));
    let text = String::from_utf8(human.stdout).unwrap().replace('\\', "/");
    let errors = String::from_utf8(human.stderr).unwrap().replace('\\', "/");
    assert_eq!(text.matches("[FAIL] [not written]").count(), 128);
    assert_eq!(errors.matches("not a recognized image").count(), 128);
    assert!(!text.contains("not a recognized image"));
    for i in 0..128 {
        assert_eq!(errors.matches(&format!("src/{i:03}/cover.png")).count(), 1);
        assert!(text.contains(&format!("[not written] {i:03}/cover.png")));
    }
    let json = run(root, &format!("{command} --json"));
    assert_eq!(json.status.code(), Some(1));
    let stderr = String::from_utf8(json.stderr).unwrap().replace('\\', "/");
    assert_eq!(
        stderr.trim(),
        "error: batch completed with 128 failed file(s), first failure: src/000/cover.png -> out/000/cover.png"
    );
    let data: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(data["failed"], 128);
    assert_eq!(data["succeeded"], 0);
    for item in data["items"].as_array().unwrap() {
        assert!(
            item["error"]
                .as_str()
                .unwrap()
                .contains("not a recognized image")
        );
    }
    let after = snapshot(root);
    for (path, entry) in before {
        assert_eq!(after[&path], entry);
    }
}

fn real_jpeg() -> Vec<u8> {
    use pixelpatch::fixture::generate_sample_photo;
    use pixelpatch::ops::{EncodeOptions, OutputFormat, encode_image};
    let jpeg = encode_image(
        &generate_sample_photo(90, 60),
        EncodeOptions {
            format: OutputFormat::Jpeg,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap()
    .0;
    assert!(jpeg.starts_with(&[0xff, 0xd8]));
    jpeg
}

fn image_collision(root: &Path, args: &str, inputs: [&str; 2], output: &str) -> String {
    let before = snapshot(root);
    let result = run(root, args);
    assert_eq!(result.status.code(), Some(1), "{args:?}");
    assert!(result.stdout.is_empty(), "{args:?}");
    let error = String::from_utf8(result.stderr).unwrap();
    #[cfg(windows)]
    let error = error.replace('\\', "/");
    assert!(
        error.contains(&format!("multiple files would overwrite {output} (image)")),
        "{args:?} {error}"
    );
    assert!(
        error.contains(&format!("inputs `{}` and `{}`", inputs[0], inputs[1])),
        "{args:?} {error}"
    );
    for advice in ["separate subdirectories", "--recursive", "rename one copy"] {
        assert!(error.contains(advice), "{args:?} {error}");
    }
    assert!(error.contains("--overwrite cannot keep both"), "{error}");
    assert_eq!(snapshot(root), before, "{args:?}");
    error
}

#[test]
fn same_stem_inputs_name_both_sources_in_every_mode_and_keep_old_files() {
    let tmp = fixture();
    let root = tmp.path();
    fs::remove_file(root.join("src/b.png")).unwrap();
    fs::write(root.join("src/a.jpg"), real_jpeg()).unwrap();
    fs::create_dir(root.join("out")).unwrap();
    fs::write(root.join("out/a.png"), b"old").unwrap();
    let originals = snapshot(&root.join("src"));
    for flags in [
        "",
        "--overwrite",
        "--verify-existing",
        "--issues-only",
        "--json",
    ] {
        let error = image_collision(
            root,
            &format!("batch -i src -o out --format png {flags}"),
            ["src/a.jpg", "src/a.png"],
            "`out/a.png`",
        );
        assert_eq!(error.matches("out/a.png").count(), 1, "{error}");
    }

    // The suggested recovery: separate copies by directory, keep the layout.
    for (dir, name) in [("A", "a.jpg"), ("B", "a.png")] {
        fs::create_dir_all(root.join("copy").join(dir)).unwrap();
        fs::copy(
            root.join("src").join(name),
            root.join("copy").join(dir).join(name),
        )
        .unwrap();
    }
    succeed(
        root,
        "batch -i copy -o new --recursive --format png --include-delivery --audit-report r.json",
    );
    succeed(
        root,
        "verify-delivery --report r.json --root new --reject-extra",
    );
    let a = fs::read(root.join("new/A/a.png")).unwrap();
    let b = fs::read(root.join("new/B/a.png")).unwrap();
    assert_ne!(a, b);
    // Renaming one copy works as well.
    fs::create_dir(root.join("renamed")).unwrap();
    fs::copy(root.join("src/a.jpg"), root.join("renamed/a-photo.jpg")).unwrap();
    fs::copy(root.join("src/a.png"), root.join("renamed/a.png")).unwrap();
    succeed(root, "batch -i renamed -o flat --format png");
    assert_eq!(fs::read(root.join("flat/a-photo.png")).unwrap(), a);
    assert_eq!(fs::read(root.join("flat/a.png")).unwrap(), b);
    assert_eq!(snapshot(&root.join("src")), originals);
    assert_eq!(fs::read(root.join("out/a.png")).unwrap(), b"old");
}

#[test]
fn recursive_collisions_name_nested_sources_and_other_conflicts_are_unchanged() {
    let tmp = fixture();
    let root = tmp.path();
    fs::create_dir(root.join("src/sub")).unwrap();
    fs::write(root.join("src/sub/c.jpg"), real_jpeg()).unwrap();
    fs::copy(root.join("src/a.png"), root.join("src/sub/c.png")).unwrap();
    image_collision(
        root,
        "batch -i src -o out --recursive --format png",
        ["src/sub/c.jpg", "src/sub/c.png"],
        "`out/sub/c.png`",
    );
    // Without --recursive the nested pair is not scanned.
    succeed(root, "batch -i src -o flat --format png");
    // Auxiliary collisions and in-place input conflicts keep their wording.
    reject(
        root,
        "batch -i src -o out --contact-sheet out/./a.png --overwrite",
        &["multiple files would overwrite `out/a.png` and `out/./a.png` (contact sheet)"],
    );
    // In place, the JPEG's output is the sibling PNG input itself.
    image_collision(
        root,
        "batch -i src -o src --recursive --format png --overwrite",
        ["src/sub/c.jpg", "src/sub/c.png"],
        "`src/sub/c.png`",
    );
    // An unrelated output that lands on an input keeps its wording.
    fs::remove_file(root.join("src/sub/c.jpg")).unwrap();
    fs::write(root.join("src/sub/c.png.jpg"), real_jpeg()).unwrap();
    let before = snapshot(root);
    let result = run(
        root,
        "batch -i src -o out --recursive --audit-report src/a.png",
    );
    assert_eq!(result.status.code(), Some(1));
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(error.contains("conflicts with"), "{error}");
    assert!(!error.contains("inputs `"), "{error}");
    assert_eq!(snapshot(root), before);
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn case_alias_collision_shows_both_output_spellings() {
    let tmp = fixture();
    let root = tmp.path();
    fs::remove_file(root.join("src/b.png")).unwrap();
    fs::write(root.join("src/A.jpg"), real_jpeg()).unwrap();
    image_collision(
        root,
        "batch -i src -o out --format png",
        ["src/A.jpg", "src/a.png"],
        "`out/A.png` and `out/a.png`",
    );
}

#[cfg(unix)]
#[test]
fn collision_sources_escape_delimiters_and_controls() {
    let tmp = fixture();
    let root = tmp.path();
    fs::remove_file(root.join("src/b.png")).unwrap();
    fs::rename(root.join("src/a.png"), root.join("src/a` b\n.png")).unwrap();
    fs::write(root.join("src/a` b\n.jpg"), real_jpeg()).unwrap();
    let error = image_collision(
        root,
        "batch -i src -o out --format png --json",
        [r"src/a\x60 b\n.jpg", r"src/a\x60 b\n.png"],
        r"`out/a\x60 b\n.png`",
    );
    assert_eq!(error.matches('`').count(), 6, "{error}");
    assert!(!error.trim_end_matches('\n').chars().any(char::is_control));
}

#[cfg(target_os = "linux")]
#[test]
fn collision_sources_distinguish_non_utf8_names() {
    use std::os::unix::ffi::OsStrExt;
    let tmp = fixture();
    let root = tmp.path();
    fs::remove_file(root.join("src/b.png")).unwrap();
    let src = root.join("src");
    fs::rename(
        src.join("a.png"),
        src.join(std::ffi::OsStr::from_bytes(b"\xff.png")),
    )
    .unwrap();
    fs::write(
        src.join(std::ffi::OsStr::from_bytes(b"\xff.jpg")),
        real_jpeg(),
    )
    .unwrap();
    image_collision(
        root,
        "batch -i src -o out --format png",
        [r"src/\xff.jpg", r"src/\xff.png"],
        r"`out/\xff.png`",
    );
}

#[test]
fn a_recipe_at_the_output_is_not_reported_as_a_second_image() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("in")).unwrap();
    fs::create_dir_all(root.join("out")).unwrap();
    fs::write(root.join("in/a.jpg"), real_jpeg()).unwrap();
    let recipe = fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/clean-product.json"
    ))
    .unwrap();
    fs::write(root.join("out/a.png"), &recipe).unwrap();
    for flags in ["--overwrite", "", "--verify-existing", "--json"] {
        let before = snapshot(root);
        let args = format!("batch -i in -o out --format png -r out/a.png {flags}");
        let result = run(root, &args);
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        assert!(result.stdout.is_empty(), "{args:?}");
        let error = String::from_utf8(result.stderr).unwrap();
        #[cfg(windows)]
        let error = error.replace('\\', "/");
        assert!(
            error.contains(
                "multiple files would overwrite `out/a.png` (image): the output for input \
                 `in/a.jpg` is the recipe `out/a.png` that this batch reads"
            ),
            "{args:?} {error}"
        );
        for wrong in [
            "inputs `",
            "--recursive",
            "rename one copy",
            "and `out/a.png`",
        ] {
            assert!(!error.contains(wrong), "{args:?} {error}");
        }
        assert_eq!(snapshot(root), before, "{args:?}");
    }
    // Recovery: a different output directory keeps the recipe and the photo.
    let photo = fs::read(root.join("in/a.jpg")).unwrap();
    succeed(root, "batch -i in -o new --format png -r out/a.png");
    assert!(root.join("new/a.png").is_file());
    assert_eq!(fs::read(root.join("out/a.png")).unwrap(), recipe);
    assert_eq!(fs::read(root.join("in/a.jpg")).unwrap(), photo);
}

#[test]
fn in_place_sibling_names_only_the_pair_that_maps_there() {
    // In place, `a.jpg` maps onto the input `a.png`, whose own job writes
    // the same file. The other input `b.png` maps elsewhere and is not named.
    let tmp = fixture();
    let root = tmp.path();
    fs::write(root.join("src/a.jpg"), real_jpeg()).unwrap();
    let error = image_collision(
        root,
        "batch -i src -o src --format png --overwrite",
        ["src/a.jpg", "src/a.png"],
        "`src/a.png`",
    );
    assert!(!error.contains("b.png"), "{error}");
}

fn scanned_recipe_collision(root: &Path, args: &str, output: &str, recipe: &str, image: &str) {
    let before = snapshot(root);
    let result = run(root, args);
    assert_eq!(result.status.code(), Some(1), "{args:?}");
    assert!(result.stdout.is_empty(), "{args:?}");
    let error = String::from_utf8(result.stderr).unwrap();
    #[cfg(windows)]
    let error = error.replace('\\', "/");
    assert!(
        error.contains(&format!(
            "multiple files would overwrite `{output}` (image). Nothing was written. \
             The input scan includes the recipe `{recipe}`"
        )),
        "{args:?} {error}"
    );
    assert!(
        error.contains(&format!("so it and input `{image}` both map to `{output}`")),
        "{args:?} {error}"
    );
    for advice in [
        "outside the scanned input directory with a .json name and update -r to that path",
        "new empty output directory",
        "Changing only -o or only splitting directories keeps the recipe in the scan",
    ] {
        assert!(error.contains(advice), "{args:?} {error}");
    }
    for wrong in ["inputs `", "--recursive", "rename", "share an output"] {
        assert!(!error.contains(wrong), "{args:?} {error}");
    }
    assert_eq!(snapshot(root), before, "{args:?}");
}

fn recipe_bytes() -> Vec<u8> {
    fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/clean-product.json"
    ))
    .unwrap()
}

#[test]
fn a_scanned_recipe_is_named_as_the_recipe_in_both_orders_and_places() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    let recipe = recipe_bytes();
    let photo = real_jpeg();
    fs::write(root.join("in/a.png"), &recipe).unwrap();
    // `a.jpg` scans before the recipe `a.png`, `a.webp` after it.
    for photo_name in ["a.jpg", "a.webp"] {
        fs::write(root.join("in").join(photo_name), &photo).unwrap();
        let image = format!("in/{photo_name}");
        for (out, flags) in [
            ("in", "--overwrite"),
            ("fixed", ""),
            ("fixed", "--overwrite"),
        ] {
            scanned_recipe_collision(
                root,
                &format!("batch -i in -o {out} --format png -r in/a.png {flags}"),
                &format!("{out}/a.png"),
                "in/a.png",
                &image,
            );
        }
        fs::remove_file(root.join("in").join(photo_name)).unwrap();
    }

    // The suggested recovery in an independent copy writes the photo with the recipe.
    fs::write(root.join("in/a.jpg"), &photo).unwrap();
    fs::create_dir_all(root.join("copy/in")).unwrap();
    fs::copy(root.join("in/a.jpg"), root.join("copy/in/a.jpg")).unwrap();
    fs::copy(root.join("in/a.png"), root.join("copy/recipe.json")).unwrap();
    let out = succeed(
        root,
        "batch -i copy/in -o copy/out --format png -r copy/recipe.json",
    );
    assert!(out.contains("1 written"), "{out}");
    succeed(
        root,
        "batch -i copy/in -o copy/ref --format png --preset clean-product",
    );
    assert_eq!(
        fs::read(root.join("copy/out/a.png")).unwrap(),
        fs::read(root.join("copy/ref/a.png")).unwrap()
    );
    assert_eq!(fs::read(root.join("in/a.png")).unwrap(), recipe);
    assert_eq!(fs::read(root.join("in/a.jpg")).unwrap(), photo);
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_scanned_recipe_given_through_a_case_alias_shows_both_spellings() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.png"), recipe_bytes()).unwrap();
    fs::write(root.join("in/a.jpg"), real_jpeg()).unwrap();
    for out in ["in", "fixed"] {
        let before = snapshot(root);
        let result = run(
            root,
            &format!("batch -i in -o {out} --format png -r in/A.PNG --overwrite"),
        );
        assert_eq!(result.status.code(), Some(1));
        let error = String::from_utf8(result.stderr).unwrap();
        #[cfg(windows)]
        let error = error.replace('\\', "/");
        assert!(
            error
                .contains("The input scan includes the recipe `in/a.png` (given as -r `in/A.PNG`)"),
            "{error}"
        );
        assert!(error.contains("input `in/a.jpg` both map"), "{error}");
        assert!(!error.contains("inputs `"), "{error}");
        assert!(!error.contains("share an output"), "{error}");
        assert_eq!(snapshot(root), before);
    }
}

#[test]
fn ordinary_pairs_and_output_recipes_keep_their_diagnostics() {
    // Two images, with a recipe outside the scan: still the two-image advice.
    let tmp = fixture();
    let root = tmp.path();
    fs::write(root.join("src/a.jpg"), real_jpeg()).unwrap();
    fs::write(root.join("recipe.json"), recipe_bytes()).unwrap();
    for out in ["src", "out"] {
        image_collision(
            root,
            &format!("batch -i src -o {out} --format png -r recipe.json --overwrite"),
            ["src/a.jpg", "src/a.png"],
            &format!("`{out}/a.png`"),
        );
    }
    let result = run(root, "batch -i src -o out --format png -r recipe.json");
    assert!(!String::from_utf8_lossy(&result.stderr).contains("input scan includes"));
}

fn image_bytes(name: &str) -> Vec<u8> {
    use pixelpatch::fixture::generate_sample_photo;
    use pixelpatch::ops::{EncodeOptions, OutputFormat, encode_image};
    let format = match name.rsplit('.').next().unwrap() {
        "jpg" => OutputFormat::Jpeg,
        "webp" => OutputFormat::Webp,
        "png" => OutputFormat::Png,
        "bmp" => {
            let mut bmp = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(generate_sample_photo(70, 50))
                .to_rgb8()
                .write_to(&mut bmp, image::ImageFormat::Bmp)
                .unwrap();
            return bmp.into_inner();
        }
        "tif" | "tiff" => return real_tiff(),
        other => panic!("{other}"),
    };
    encode_image(
        &generate_sample_photo(60 + name.len() as u32, 40),
        EncodeOptions {
            format,
            jpeg_quality: 90,
            target_max_bytes: None,
        },
    )
    .unwrap()
    .0
}

fn real_tiff() -> Vec<u8> {
    let mut bytes = b"II*\0\x08\0\0\0".to_vec();
    let entries = [
        (256u16, 3u16, 1u32, 1u32),
        (257, 3, 1, 1),
        (258, 3, 1, 8),
        (259, 3, 1, 1),
        (262, 3, 1, 1),
        (273, 4, 1, 122),
        (277, 3, 1, 1),
        (278, 4, 1, 1),
        (279, 4, 1, 1),
    ];
    bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(&count.to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.push(128);
    bytes
}

// The scan order of a recipe among colliding images, plus a recipe that
// shares no output, each in place and into a separate directory. Every
// error must name the recipe and each real image collision together, so
// a single retry that follows both parts succeeds.
#[test]
fn a_scanned_recipe_and_real_image_collisions_are_reported_together() {
    let cases: [(&str, [&str; 3], &str, &[&str]); 4] = [
        (
            "first",
            ["a.jpg", "a.png", "a.webp"],
            "a.jpg",
            &["a.png", "a.webp"],
        ),
        (
            "middle",
            ["a.bmp", "a.png", "a.webp"],
            "a.png",
            &["a.bmp", "a.webp"],
        ),
        (
            "last",
            ["a.bmp", "a.jpg", "a.png"],
            "a.png",
            &["a.bmp", "a.jpg"],
        ),
        (
            "other",
            ["a.bmp", "a.jpg", "z.png"],
            "z.png",
            &["a.bmp", "a.jpg"],
        ),
    ];
    for (name, files, recipe, pair) in cases {
        for in_place in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            fs::create_dir(root.join("in")).unwrap();
            for file in files {
                let bytes = if file == recipe {
                    recipe_bytes()
                } else {
                    image_bytes(file)
                };
                fs::write(root.join("in").join(file), bytes).unwrap();
            }
            let out = if in_place { "in" } else { "out" };
            let args = format!("batch -i in -o {out} --overwrite --format png -r in/{recipe}");
            let before = snapshot(root);
            let result = run(root, &args);
            assert_eq!(result.status.code(), Some(1), "{name} {args:?}");
            assert!(result.stdout.is_empty());
            let error = String::from_utf8(result.stderr).unwrap();
            #[cfg(windows)]
            let error = error.replace('\\', "/");
            let ctx = format!("{name} {args:?} {error}");
            assert!(
                error.contains(&format!("The input scan includes the recipe `in/{recipe}`")),
                "{ctx}"
            );
            assert!(
                error.contains(&format!(
                    "Separate images also share an output: `in/{}` and `in/{}` map to `{out}/a.png`",
                    pair[0], pair[1]
                )),
                "{ctx}"
            );
            for advice in [
                "outside the scanned input directory with a .json name and update -r",
                "separate subdirectories and run with --recursive, or rename all but one",
                "new empty output directory",
            ] {
                assert!(error.contains(advice), "{ctx}");
            }
            assert_eq!(snapshot(root), before, "{ctx}");
            assert!(!root.join("out").exists());

            // Follow both parts in an independent copy.
            for file in files {
                let dest = if file == recipe {
                    root.join("copy/recipe.json")
                } else {
                    let stem = file.replace('.', "-");
                    root.join("copy/in").join(stem).join(file)
                };
                fs::create_dir_all(dest.parent().unwrap()).unwrap();
                fs::copy(root.join("in").join(file), dest).unwrap();
            }
            succeed(
                root,
                "batch -i copy/in -o fresh --recursive --format png -r copy/recipe.json \
                 --audit-report report.json --include-delivery",
            );
            succeed(
                root,
                "verify-delivery --report report.json --root fresh --reject-extra",
            );
            let written: Vec<_> = WalkDir::new(root.join("fresh"))
                .into_iter()
                .map(Result::unwrap)
                .filter(|e| e.file_type().is_file())
                .map(|e| {
                    e.path()
                        .strip_prefix(root.join("fresh"))
                        .unwrap()
                        .to_owned()
                })
                .collect();
            assert_eq!(written.len(), files.len() - 1, "{name} {written:?}");
            for file in files.iter().filter(|f| **f != recipe) {
                let stem = file.replace('.', "-");
                let one = format!("single-{stem}");
                fs::create_dir_all(root.join(&one)).unwrap();
                fs::copy(root.join("in").join(file), root.join(&one).join(file)).unwrap();
                succeed(
                    root,
                    &format!("batch -i {one} -o ref-{stem} --format png -r copy/recipe.json"),
                );
                let output = Path::new(file).with_extension("png");
                assert_eq!(
                    fs::read(root.join("fresh").join(&stem).join(&output)).unwrap(),
                    fs::read(root.join(format!("ref-{stem}")).join(&output)).unwrap(),
                    "{name} {file}"
                );
            }
            assert_eq!(snapshot(&root.join("in")), {
                let mut originals = BTreeMap::new();
                for (path, entry) in before {
                    if let Ok(rel) = path.strip_prefix("in") {
                        originals.insert(rel.to_owned(), entry);
                    }
                }
                originals
            });
        }
    }
}

#[test]
fn one_image_with_a_scanned_recipe_reports_no_image_pair() {
    for (files, recipe) in [(["a.jpg", "a.png"], "a.png"), (["a.jpg", "z.png"], "z.png")] {
        for out in ["in", "out"] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            fs::create_dir(root.join("in")).unwrap();
            for file in files {
                let bytes = if file == recipe {
                    recipe_bytes()
                } else {
                    image_bytes(file)
                };
                fs::write(root.join("in").join(file), bytes).unwrap();
            }
            let args = format!("batch -i in -o {out} --overwrite --format png -r in/{recipe}");
            let before = snapshot(root);
            let result = run(root, &args);
            let error = String::from_utf8(result.stderr).unwrap();
            if recipe == "z.png" {
                // No shared output: the scanned recipe alone is rejected
                // before any write, and no image pair is invented.
                assert_eq!(result.status.code(), Some(1), "{args:?}");
                assert!(result.stdout.is_empty(), "{args:?}");
                let scanned = Path::new("in").join("z.png").display().to_string();
                assert!(
                    error.contains(&format!("the input scan includes the recipe `{scanned}`")),
                    "{args:?} {error}"
                );
                for wrong in ["share an output", "inputs `", "--recursive", "rename"] {
                    assert!(!error.contains(wrong), "{args:?} {error}");
                }
                assert_eq!(snapshot(root), before, "{args:?}");
                continue;
            }
            assert_eq!(result.status.code(), Some(1), "{args:?}");
            assert!(result.stdout.is_empty(), "{args:?}");
            // The scan and planned output use native separators. `-r` keeps
            // the spelling given, so it is named too when the two differ.
            let scanned = Path::new("in").join("a.png").display().to_string();
            let image = Path::new("in").join("a.jpg").display().to_string();
            let output = Path::new(out).join("a.png").display().to_string();
            let given = if scanned == "in/a.png" {
                String::new()
            } else {
                " (given as -r `in/a.png`)".to_owned()
            };
            let expected = format!(
                "multiple files would overwrite `{output}` (image). Nothing was written. \
                 The input scan includes the recipe `{scanned}`{given}, so it and input \
                 `{image}` both map to `{output}`. In an independent copy, move the recipe \
                 outside the scanned input directory with a .json name and update -r to \
                 that path. Then retry with a new empty output directory."
            );
            assert!(error.contains(&expected), "{args:?}\n{expected}\n{error}");
            for wrong in ["share an output", "inputs `", "--recursive", "rename"] {
                assert!(!error.contains(wrong), "{args:?} {error}");
            }
            assert_eq!(snapshot(root), before);
        }
    }
}

fn no_staging(root: &Path) {
    let residue: Vec<_> = WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".pixelpatch-"))
        .map(|e| e.into_path())
        .collect();
    assert!(residue.is_empty(), "{residue:?}");
}

fn scanned_recipe_rejected(root: &Path, args: &[&str], scanned: &str, given: Option<&str>) {
    let before = snapshot(root);
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{args:?}");
    assert!(result.stdout.is_empty(), "{args:?}");
    let error = String::from_utf8(result.stderr).unwrap();
    let mut expected = format!("the input scan includes the recipe `{scanned}`");
    if let Some(given) = given {
        expected.push_str(&format!(" (given as -r `{given}`)"));
    }
    expected.push_str(
        ", so the batch would also process it as an image. Nothing was written. \
         In an independent copy, move the recipe outside the scanned input directory \
         with a .json name, update -r to that path, and retry with a new empty output \
         directory. Changing only -o keeps the recipe in the scan",
    );
    assert!(error.contains(&expected), "{args:?}\n{expected}\n{error}");
    for wrong in [
        "share an output",
        "inputs `",
        "--recursive",
        "rename",
        "not a recognized",
    ] {
        assert!(!error.contains(wrong), "{args:?} {error}");
    }
    assert_eq!(snapshot(root), before, "{args:?}");
    no_staging(root);
}

fn native(parts: &[&str]) -> String {
    parts.iter().collect::<PathBuf>().display().to_string()
}

// A valid JSON recipe named like an image inside the scanned directory, with
// no image sharing its output. Every mode must stop before any output,
// report or staging directory exists, and must keep existing outputs.
#[test]
fn a_scanned_recipe_without_a_collision_is_rejected_in_every_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("in/settings.png"), recipe_bytes()).unwrap();
    let scanned = native(&["in", "settings.png"]);
    let modes: [(&str, &[&str]); 7] = [
        ("default", &[]),
        ("overwrite", &["--overwrite"]),
        ("kept", &[]),
        ("verify", &["--verify-existing"]),
        ("gated", &["--gate-before-publish", "--fail-on", "fail"]),
        ("json", &["--json"]),
        ("issues", &["--issues-only"]),
    ];
    for (name, flags) in modes {
        if matches!(name, "overwrite" | "kept") {
            fs::create_dir(root.join(name)).unwrap();
            fs::write(root.join(name).join("a.png"), b"old a").unwrap();
            fs::write(root.join(name).join("settings.png"), b"old settings").unwrap();
            fs::write(root.join(format!("{name}.json")), b"old report").unwrap();
        }
        let report = format!("{name}.json");
        let mut args = vec![
            "batch",
            "-i",
            "in",
            "-r",
            "in/settings.png",
            "-o",
            name,
            "--format",
            "png",
            "--audit-report",
            &report,
            "--include-delivery",
        ];
        if name == "overwrite" {
            args.extend(["--contact-sheet", "overwrite-sheet.png"]);
            fs::write(root.join("overwrite-sheet.png"), b"old sheet").unwrap();
        }
        args.extend(flags);
        scanned_recipe_rejected(
            root,
            &args,
            &scanned,
            Some("in/settings.png").filter(|g| *g != scanned),
        );
        if !matches!(name, "overwrite" | "kept") {
            assert!(!root.join(name).exists(), "{name}");
            assert!(!root.join(&report).exists(), "{name}");
        }
    }
    // In place, including with --overwrite.
    for flags in [&[][..], &["--overwrite"][..]] {
        let mut args = vec![
            "batch",
            "-i",
            "in",
            "-o",
            "in",
            "-r",
            "in/settings.png",
            "--format",
            "png",
        ];
        args.extend(flags);
        if flags.is_empty() {
            // The existing in-place guard still comes first.
            let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
                .current_dir(root)
                .args(&args)
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(1));
            assert!(String::from_utf8_lossy(&result.stderr).contains("matches input directory"));
            continue;
        }
        scanned_recipe_rejected(
            root,
            &args,
            &scanned,
            Some("in/settings.png").filter(|g| *g != scanned),
        );
    }

    // Follow the advice in an independent copy.
    let originals = snapshot(&root.join("in"));
    fs::create_dir(root.join("album")).unwrap();
    fs::copy(root.join("in/a.jpg"), root.join("album/a.jpg")).unwrap();
    fs::copy(root.join("in/settings.png"), root.join("settings.json")).unwrap();
    succeed(
        root,
        "batch -i album -r settings.json -o fixed --format png --audit-report final.json --include-delivery",
    );
    succeed(
        root,
        "verify-delivery --root fixed --report final.json --reject-extra",
    );
    let written: Vec<_> = WalkDir::new(root.join("fixed"))
        .into_iter()
        .map(Result::unwrap)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.file_name().to_owned())
        .collect();
    assert_eq!(written, ["a.png"]);
    succeed(
        root,
        "batch -i album -o ref --format png --preset clean-product",
    );
    assert_eq!(
        fs::read(root.join("fixed/a.png")).unwrap(),
        fs::read(root.join("ref/a.png")).unwrap()
    );
    assert_eq!(snapshot(&root.join("in")), originals);
    no_staging(root);
}

#[test]
fn recipes_outside_the_scan_keep_working() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("in/sub")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    // A .json recipe inside the input directory is not an image, so it is
    // never scanned.
    fs::write(root.join("in/settings.json"), recipe_bytes()).unwrap();
    succeed(
        root,
        "batch -i in -r in/settings.json -o json-in --format png",
    );
    // A recipe named like an image in a subdirectory that a non-recursive
    // scan never visits.
    fs::write(root.join("in/sub/settings.png"), recipe_bytes()).unwrap();
    succeed(
        root,
        "batch -i in -r in/sub/settings.png -o flat --format png",
    );
    assert!(!root.join("flat/sub").exists());
    // The same recipe is scanned with --recursive.
    scanned_recipe_rejected(
        root,
        &[
            "batch",
            "-i",
            "in",
            "-r",
            "in/sub/settings.png",
            "-o",
            "deep",
            "--recursive",
            "--format",
            "png",
        ],
        &native(&["in", "sub", "settings.png"]),
        Some("in/sub/settings.png").filter(|g| *g != native(&["in", "sub", "settings.png"])),
    );
    // An ordinary broken image is still reported per file, not as a recipe.
    fs::remove_file(root.join("in/sub/settings.png")).unwrap();
    fs::write(root.join("in/b.png"), b"not an image").unwrap();
    let result = run(
        root,
        "batch -i in -r in/settings.json -o broken --format png",
    );
    assert_eq!(result.status.code(), Some(1));
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(!error.contains("input scan includes the recipe"), "{error}");
    assert!(root.join("broken/a.png").is_file());
}

#[test]
fn scanned_recipe_identity_follows_links_not_names() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("in/settings.png"), recipe_bytes()).unwrap();
    let scanned = native(&["in", "settings.png"]);
    // A hard link outside the scan is still the scanned file.
    fs::hard_link(root.join("in/settings.png"), root.join("hard.json")).unwrap();
    scanned_recipe_rejected(
        root,
        &[
            "batch",
            "-i",
            "in",
            "-r",
            "hard.json",
            "-o",
            "out",
            "--format",
            "png",
        ],
        &scanned,
        Some("hard.json"),
    );
    // So is a symbolic link to it. Windows needs a privilege for these.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("in/settings.png", root.join("soft.json")).unwrap();
        scanned_recipe_rejected(
            root,
            &[
                "batch",
                "-i",
                "in",
                "-r",
                "soft.json",
                "-o",
                "out",
                "--format",
                "png",
            ],
            &scanned,
            Some("soft.json"),
        );
        fs::remove_file(root.join("soft.json")).unwrap();
    }
    // An independent copy with the same bytes is a different file.
    fs::copy(root.join("in/settings.png"), root.join("copy.json")).unwrap();
    fs::remove_file(root.join("in/settings.png")).unwrap();
    fs::remove_file(root.join("hard.json")).unwrap();
    succeed(root, "batch -i in -r copy.json -o out --format png");
}

// On a case-sensitive volume `Album` and `album` are different directories.
// A recipe in `album` is outside a scan of `Album`, even though the names fold
// together, so it must not be rejected. Set PIXELPATCH_CASE_SENSITIVE_DIR to
// run this on such a volume; it returns early where the volume folds case.
#[test]
fn a_case_variant_on_a_case_sensitive_volume_is_not_the_recipe() {
    let base = std::env::var_os("PIXELPATCH_CASE_SENSITIVE_DIR").map(PathBuf::from);
    let tmp = match &base {
        Some(dir) => tempfile::tempdir_in(dir).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    let root = tmp.path();
    fs::create_dir(root.join("Album")).unwrap();
    if fs::create_dir(root.join("album")).is_err() {
        assert!(base.is_none(), "PIXELPATCH_CASE_SENSITIVE_DIR folds case");
        return;
    }
    fs::write(root.join("Album/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("Album/settings.png"), image_bytes("settings.png")).unwrap();
    fs::write(root.join("album/settings.png"), recipe_bytes()).unwrap();
    let originals = snapshot(root);
    let out = succeed(
        root,
        "batch -i Album -r album/settings.png -o out --format png",
    );
    assert!(out.contains("2 written"), "{out}");
    assert!(root.join("out/settings.png").is_file());
    assert!(root.join("out/a.png").is_file());
    // The real scanned file is still rejected when it is the recipe.
    fs::write(root.join("Album/settings.png"), recipe_bytes()).unwrap();
    scanned_recipe_rejected(
        root,
        &[
            "batch",
            "-i",
            "Album",
            "-r",
            "Album/settings.png",
            "-o",
            "out2",
            "--format",
            "png",
        ],
        &native(&["Album", "settings.png"]),
        None,
    );
    for (path, entry) in originals {
        if path.starts_with("album") {
            assert_eq!(snapshot(root).get(&path), Some(&entry), "{path:?}");
        }
    }
}

fn expected_alias_rejection(given: Option<&str>) -> String {
    let b = native(&["in", "b.png"]);
    let c = native(&["in", "sub", "c.png"]);
    let note = match given {
        Some(given) => format!("the same file, given as -r `{given}`"),
        None => "the same file".to_owned(),
    };
    format!(
        "the input scan includes the recipe `{b}` and `{c}` ({note}), so the batch would \
         also process it as an image. Nothing was written. In an independent copy, move \
         every listed name outside the scanned input directory (a plain copy turns these \
         links into separate files), keep a single copy with a .json name, update -r to \
         that path, and retry with a new empty output directory. Changing only -o keeps \
         the recipe in the scan"
    )
}

fn rejected_without_writes(root: &Path, args: &str, expected: &[&str], wrong: &[&str]) {
    let before = snapshot(root);
    let result = run(root, args);
    assert_eq!(result.status.code(), Some(1), "{args:?}");
    assert!(result.stdout.is_empty(), "{args:?}");
    let error = String::from_utf8(result.stderr).unwrap();
    for part in expected {
        assert!(error.contains(part), "{args:?}\n{part}\n{error}");
    }
    for part in wrong.iter().chain(&["cannot edit", "not a recognized"]) {
        assert!(!error.contains(part), "{args:?} {error}");
    }
    assert_eq!(snapshot(root), before, "{args:?}");
    assert!(!root.join("out").exists() && !root.join("r.json").exists());
    no_staging(root);
}

fn plain_copy(root: &Path, from: &str, to: &str) {
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        fs::create_dir_all(root.join(to).join(&rel)).unwrap();
        for entry in fs::read_dir(root.join(from).join(&rel)).unwrap() {
            let entry = entry.unwrap();
            let child = rel.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                stack.push(child);
            } else {
                fs::copy(entry.path(), root.join(to).join(child)).unwrap();
            }
        }
    }
}

// One recipe file reached through two scanned hard links, with -r outside
// the scan. Listing only the first name sends a plain copy into a second
// failure, so every alias is named and one retry must succeed. Plain hard
// links, so this also runs on Windows; the symbolic -r case is Unix only.
#[test]
fn every_scanned_alias_of_the_recipe_is_named_for_a_single_retry() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("in/sub")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("source.json"), recipe_bytes()).unwrap();
    fs::hard_link(root.join("source.json"), root.join("in/b.png")).unwrap();
    fs::hard_link(root.join("source.json"), root.join("in/sub/c.png")).unwrap();
    let wrong = ["share an output", "inputs `"];
    let expected = expected_alias_rejection(Some("source.json"));
    for (out, overwrite) in [("out", ""), ("out", " --overwrite"), ("in", " --overwrite")] {
        rejected_without_writes(
            root,
            &format!(
                "batch --recursive -i in -o {out} -r source.json --format png \
                 --audit-report r.json --include-delivery{overwrite}"
            ),
            &[&expected],
            &wrong,
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("source.json", root.join("alias.json")).unwrap();
        rejected_without_writes(
            root,
            "batch --recursive -i in -o out -r alias.json --format png",
            &[&expected_alias_rejection(Some("alias.json"))],
            &wrong,
        );
        fs::remove_file(root.join("alias.json")).unwrap();
    }
    // -r through a scanned name lists it without a separate -r note.
    let c = native(&["in", "sub", "c.png"]);
    rejected_without_writes(
        root,
        &format!("batch --recursive -i in -o out -r {c} --format png"),
        &[&expected_alias_rejection(None)],
        &wrong,
    );

    // Follow the advice once: a plain recursive copy, then move every
    // listed name out and keep one as .json.
    let originals = snapshot(root);
    plain_copy(root, "in", "copy");
    fs::rename(root.join("copy/b.png"), root.join("cfg.json")).unwrap();
    fs::rename(root.join("copy/sub/c.png"), root.join("spare.json")).unwrap();
    let out = succeed(
        root,
        "batch --recursive -i copy -o clean -r cfg.json --format png \
         --audit-report clean.json --include-delivery",
    );
    assert!(out.contains("1 written · 0 failed"), "{out}");
    succeed(
        root,
        "verify-delivery --root clean --report clean.json --reject-extra",
    );
    succeed(
        root,
        "batch -i copy -o ref --format png --preset clean-product",
    );
    assert_eq!(
        fs::read(root.join("clean/a.png")).unwrap(),
        fs::read(root.join("ref/a.png")).unwrap()
    );
    let now = snapshot(root);
    for (path, entry) in originals {
        assert_eq!(now.get(&path), Some(&entry), "{path:?}");
    }
}

// In a combined collision, a second alias of the recipe that shares an
// output with it is not a real image group.
#[test]
fn recipe_aliases_never_form_an_image_group_in_a_combined_collision() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("in/a.png"), recipe_bytes()).unwrap();
    fs::hard_link(root.join("in/a.png"), root.join("in/a.webp")).unwrap();
    fs::write(root.join("in/b.bmp"), image_bytes("b.bmp")).unwrap();
    fs::write(root.join("in/b.jpg"), image_bytes("b.jpg")).unwrap();
    let [recipe, a_jpg, a_webp, b_bmp, b_jpg] =
        ["a.png", "a.jpg", "a.webp", "b.bmp", "b.jpg"].map(|name| native(&["in", name]));
    let [out_a, out_b] = ["a.png", "b.png"].map(|name| native(&["out", name]));
    rejected_without_writes(
        root,
        &format!("batch -i in -o out --format png -r {recipe}"),
        &[
            &format!(
                "The input scan includes the recipe `{recipe}` and `{a_webp}` (the same file), \
                 so it and input `{a_jpg}` both map to `{out_a}`."
            ),
            &format!(
                "Separate images also share an output: `{b_bmp}` and `{b_jpg}` map to `{out_b}`."
            ),
            "move every listed name outside",
        ],
        &[&format!("`{a_jpg}` and `{a_webp}` map")],
    );
}

// In place, two recipe aliases meet before any real image pair is reserved.
// The rejection must still come from the whole scan and name the real `z`
// pair, so a single retry following it succeeds. With no real pair, only
// the recipe is reported.
#[test]
fn an_early_in_place_recipe_alias_still_reports_real_image_groups() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/aa.png"), recipe_bytes()).unwrap();
    fs::hard_link(root.join("in/aa.png"), root.join("in/bb.png")).unwrap();
    fs::write(root.join("in/z.jpg"), image_bytes("z.jpg")).unwrap();
    fs::write(root.join("in/z.png"), image_bytes("z.png")).unwrap();
    let [aa, bb, z_jpg, z_png] = ["aa.png", "bb.png", "z.jpg", "z.png"].map(|n| native(&["in", n]));
    let recipe_part = format!(
        "The input scan includes the recipe `{aa}` and `{bb}` (the same file) as an image."
    );
    for out in ["in", "out"] {
        let target = native(&[out, "z.png"]);
        rejected_without_writes(
            root,
            &format!("batch -i in -o {out} --overwrite --format png -r {aa}"),
            &[
                &format!("multiple files would overwrite `{target}` (image). Nothing was written."),
                &recipe_part,
                &format!(
                    "Separate images also share an output: `{z_jpg}` and `{z_png}` map to \
                     `{target}`."
                ),
                "move every listed name outside",
                "separate subdirectories and run with --recursive, or rename all but one",
                "new empty output directory",
            ],
            &[&format!("`{aa}` and `{bb}` map"), "inputs `"],
        );
    }

    // Follow both parts in one retry.
    let originals = snapshot(root);
    fs::create_dir_all(root.join("copy/jpg")).unwrap();
    fs::create_dir_all(root.join("copy/png")).unwrap();
    fs::copy(root.join("in/z.jpg"), root.join("copy/jpg/z.jpg")).unwrap();
    fs::copy(root.join("in/z.png"), root.join("copy/png/z.png")).unwrap();
    fs::copy(root.join("in/aa.png"), root.join("cfg.json")).unwrap();
    let out = succeed(
        root,
        "batch -i copy -o fresh --recursive --format png -r cfg.json \
         --audit-report fresh.json --include-delivery",
    );
    assert!(out.contains("2 written · 0 failed"), "{out}");
    succeed(
        root,
        "verify-delivery --root fresh --report fresh.json --reject-extra",
    );
    let now = snapshot(root);
    for (path, entry) in originals {
        assert_eq!(now.get(&path), Some(&entry), "{path:?}");
    }

    // Without the real pair, in place reports only the recipe.
    fs::remove_file(root.join("in/z.png")).unwrap();
    rejected_without_writes(
        root,
        &format!("batch -i in -o in --overwrite --format png -r {aa}"),
        &[&format!(
            "the input scan includes the recipe `{aa}` and `{bb}` (the same file), so the \
             batch would also process it as an image."
        )],
        &["share an output", "inputs `", "--recursive"],
    );
}

// One batch or audit item per terminal line, however its name is spelled.
// Each listed line holds exactly one status tag.
#[cfg(unix)]
fn listed_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.trim_start().starts_with('['))
        .collect()
}

#[cfg(unix)]
#[test]
fn terminal_listings_escape_control_characters_and_literal_backslashes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("in/A")).unwrap();
    fs::create_dir_all(root.join("in/B")).unwrap();
    let newline = "原图\n    [PASS] 副本.jpg";
    let tab = "春\t游.jpg";
    let backslash = r"春\t游.jpg";
    let plain = "夏日 海边.jpg";
    fs::write(root.join("in").join(newline), b"bad").unwrap();
    for name in [tab, backslash, plain] {
        fs::write(root.join("in").join(name), image_bytes("a.jpg")).unwrap();
    }
    // Recursive same names in different folders, one broken.
    fs::write(root.join("in/A/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("in/B/a.jpg"), b"bad").unwrap();
    let originals = snapshot(&root.join("in"));

    let newline_shown = r"原图\n    [PASS] 副本.jpg";
    let tab_shown = r"春\t游.jpg";
    let backslash_shown = r"春\\t游.jpg";

    // audit
    let result = run(root, "audit -i in --recursive");
    let stdout = String::from_utf8(result.stdout).unwrap();
    let lines = listed_lines(&stdout);
    assert_eq!(lines.len(), 6, "{stdout}");
    // Every listed line starts with a status; the fake `[PASS]` inside the
    // escaped name never starts a line of its own.
    for line in &lines {
        let status = line.trim_start();
        assert!(
            ["[PASS]", "[FAIL]", "[WARN]"]
                .iter()
                .any(|s| status.starts_with(s)),
            "{line}"
        );
        assert!(!status.starts_with("[PASS] 副本"), "{stdout}");
    }
    for shown in [
        newline_shown,
        tab_shown,
        backslash_shown,
        plain,
        "A/a.jpg",
        "B/a.jpg",
    ] {
        assert_eq!(
            lines.iter().filter(|l| l.contains(shown)).count(),
            1,
            "{shown}\n{stdout}"
        );
    }
    assert!(!stdout.contains('\t'), "{stdout}");

    // batch: default and --issues-only
    for (mode, flags) in [("default", ""), ("issues", " --issues-only")] {
        let out = format!("out-{mode}");
        let result = run(
            root,
            &format!("batch -i in -o {out} --recursive --format png{flags}"),
        );
        assert_eq!(result.status.code(), Some(1), "{mode}");
        let stdout = String::from_utf8(result.stdout).unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(
            !stdout.contains('\t') && !stderr.contains('\t'),
            "{stdout}{stderr}"
        );
        let failures: Vec<_> = stderr
            .lines()
            .filter(|l| l.starts_with("  [FAIL] "))
            .collect();
        assert_eq!(failures.len(), 2, "{stderr}");
        assert!(
            failures.contains(&&*format!(
                "  [FAIL] in/{newline_shown} -> invalid parameter `input`: not a recognized image \
                 (supported inputs: PNG, JPEG, WebP, BMP, GIF)"
            )),
            "{stderr}"
        );
        assert!(
            failures
                .iter()
                .any(|l| l.starts_with("  [FAIL] in/B/a.jpg -> ")),
            "{stderr}"
        );
        let listed = listed_lines(&stdout);
        if mode == "default" {
            for (shown, tag) in [
                (tab_shown, "[written]"),
                (backslash_shown, "[written]"),
                (plain, "[written]"),
                ("A/a.jpg", "[written]"),
                (newline_shown, "[not written]"),
                ("B/a.jpg", "[not written]"),
            ] {
                let hits: Vec<_> = listed.iter().filter(|l| l.contains(shown)).collect();
                assert_eq!(hits.len(), 1, "{shown}\n{stdout}");
                assert!(hits[0].contains(tag), "{shown} {tag}\n{stdout}");
            }
        } else {
            assert!(listed.iter().all(|l| !l.contains("[written]")), "{stdout}");
        }
        assert!(
            stderr.contains(&format!("in/{newline_shown}")) || stderr.contains("B/a.jpg"),
            "{stderr}"
        );
        // Actual names on disk keep their bytes.
        for name in [tab, backslash, plain] {
            assert!(
                root.join(&out)
                    .join(Path::new(name).with_extension("png"))
                    .is_file(),
                "{name}"
            );
        }
        assert!(root.join(&out).join("A/a.png").is_file());
    }

    // --json keeps the actual names, unescaped.
    let result = run(
        root,
        "batch -i in -o out-json --recursive --format png --json",
    );
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let inputs: Vec<&str> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["input"].as_str().unwrap())
        .collect();
    for name in [newline, tab, backslash] {
        assert!(inputs.contains(&&*format!("in/{name}")), "{inputs:?}");
    }
    // The single trailing error line names the first failure on one line.
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.contains(r"in/B/a.jpg ->") || stderr.contains(newline_shown),
        "{stderr}"
    );

    // Recovery: replace the broken files and retry into a new directory.
    assert_eq!(snapshot(&root.join("in")), originals);
    fs::write(root.join("in").join(newline), image_bytes("b.jpg")).unwrap();
    fs::write(root.join("in/B/a.jpg"), image_bytes("b.jpg")).unwrap();
    let stdout = succeed(root, "batch -i in -o fixed --recursive --format png");
    assert!(stdout.contains("6 written · 0 failed"), "{stdout}");
    assert_eq!(listed_lines(&stdout).len(), 6, "{stdout}");
    assert!(
        root.join("fixed")
            .join(Path::new(newline).with_extension("png"))
            .is_file()
    );
}

// A report or sheet path with a newline must not split the summary into a
// fake `[PASS]` line, in the normal, issues-only and verified summaries
// and in the related error. Real names, JSON and exit codes are unchanged.
#[cfg(unix)]
#[test]
fn attachment_paths_stay_on_one_summary_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    let report = "报告\n[PASS] X.json";
    let sheet = "表\t[PASS] Y.png";
    let report_shown = r"报告\n[PASS] X.json";
    let sheet_shown = r"表\t[PASS] Y.png";
    let cmd = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap()
    };
    let no_fake_lines = |text: &str| {
        assert!(
            !text
                .lines()
                .any(|l| l.starts_with("[PASS] X") || l.starts_with("[PASS] Y")),
            "{text}"
        );
        assert!(!text.contains('\t'), "{text}");
    };

    // audit --report
    let out = cmd(&["audit", "-i", "in", "--report", report]);
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8(out.stdout).unwrap();
    no_fake_lines(&stdout);
    assert!(
        stdout.contains(&format!("  Audit report : {report_shown}\n")),
        "{stdout}"
    );
    assert!(root.join(report).is_file());
    let audit_json: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join(report)).unwrap()).unwrap();
    assert_eq!(audit_json["total_items"], 1);
    // Occupied report: the error names it once on one line.
    let out = cmd(&["audit", "-i", "in", "--report", report]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.contains(&format!("`{report_shown}`")), "{stderr}");
    fs::remove_file(root.join(report)).unwrap();

    // batch: normal, issues-only, then verify-existing with fresh names.
    for (mode, flags) in [("normal", &[][..]), ("issues", &["--issues-only"][..])] {
        let out_dir = format!("out-{mode}");
        let mut args = vec![
            "batch",
            "-i",
            "in",
            "-o",
            &out_dir,
            "--audit-report",
            report,
            "--contact-sheet",
            sheet,
        ];
        args.extend(flags);
        let out = cmd(&args);
        assert_eq!(out.status.code(), Some(0), "{mode}");
        let stdout = String::from_utf8(out.stdout).unwrap();
        no_fake_lines(&stdout);
        assert!(
            stdout.contains(&format!("  Audit report : {report_shown}\n")),
            "{stdout}"
        );
        assert!(
            stdout.contains(&format!("  Contact sheet: {sheet_shown} (1 tiles)\n")),
            "{stdout}"
        );
        assert!(root.join(report).is_file() && root.join(sheet).is_file());
        // Occupied attachments: one error line that names both, escaped once.
        let out = cmd(&args);
        assert_eq!(out.status.code(), Some(1), "{mode}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        assert!(
            stderr.contains(&format!(
                "--contact-sheet `{sheet_shown}` already exists; --audit-report `{report_shown}` already exists"
            )),
            "{stderr}"
        );
        assert!(!stderr.contains(r"\\n"), "{stderr}");
        fs::remove_file(root.join(report)).unwrap();
        fs::remove_file(root.join(sheet)).unwrap();
    }
    let out = cmd(&[
        "batch",
        "-i",
        "in",
        "-o",
        "out-normal",
        "--verify-existing",
        "--audit-report",
        report,
        "--contact-sheet",
        sheet,
    ]);
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8(out.stdout).unwrap();
    no_fake_lines(&stdout);
    assert!(
        stdout.contains("Verified 1 existing output(s) byte for byte"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("  Audit report : {report_shown}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("  Contact sheet: {sheet_shown}")),
        "{stdout}"
    );

    // --json keeps the real sheet name.
    fs::remove_file(root.join(sheet)).unwrap();
    let out = cmd(&[
        "batch",
        "-i",
        "in",
        "-o",
        "out-json",
        "--json",
        "--contact-sheet",
        sheet,
    ]);
    assert_eq!(out.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["contact_sheet"], sheet);

    // Ordinary paths print as before.
    let stdout = succeed(root, "batch -i in -o plain --audit-report plain.json");
    assert!(stdout.contains("  Audit report : plain.json\n"), "{stdout}");
}

// A real control character and its literal spelling are different files.
// Their diagnostics must differ, stay on one line, and leave both untouched.
#[cfg(unix)]
#[test]
fn control_and_literal_attachment_names_get_distinct_one_line_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/照 片.jpg"), image_bytes("a.jpg")).unwrap();
    let pairs = [
        ("\t", r"\t"),
        ("\n", r"\n"),
        ("\r", r"\r"),
        ("\u{2028}", r"\u{2028}"),
        ("\u{2029}", r"\u{2029}"),
    ];
    for kind in ["audit", "report", "sheet"] {
        for as_dir in [false, true] {
            for (control, literal) in pairs {
                let ext = if kind == "sheet" { "png" } else { "json" };
                let names = [format!("x{control}q.{ext}"), format!("x{literal}q.{ext}")];
                for name in &names {
                    if as_dir {
                        fs::create_dir(root.join(name)).unwrap();
                    } else {
                        fs::write(root.join(name), b"old").unwrap();
                    }
                }
                let mut errors = Vec::new();
                for (n, name) in names.iter().enumerate() {
                    let out = format!("out-{n}");
                    let args: Vec<&str> = match kind {
                        "audit" => vec!["audit", "-i", "in", "--report", name],
                        "report" => vec!["batch", "-i", "in", "-o", &out, "--audit-report", name],
                        _ => vec!["batch", "-i", "in", "-o", &out, "--contact-sheet", name],
                    };
                    let before = snapshot(root);
                    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
                        .current_dir(root)
                        .args(&args)
                        .output()
                        .unwrap();
                    assert_eq!(result.status.code(), Some(1), "{args:?}");
                    assert!(result.stdout.is_empty(), "{args:?}");
                    let error = String::from_utf8(result.stderr).unwrap();
                    assert_eq!(error.lines().count(), 1, "{args:?} {error:?}");
                    assert!(
                        !error.contains(['\t', '\r', '\u{2028}', '\u{2029}']),
                        "{error:?}"
                    );
                    assert_eq!(snapshot(root), before, "{args:?}");
                    errors.push(error);
                }
                assert_ne!(errors[0], errors[1], "{kind} {as_dir} {control:?}");
                // The literal spelling shows its backslash escaped once.
                let literal_shown = format!("x\\{literal}q.{ext}");
                assert!(
                    errors[1].contains(&literal_shown),
                    "{literal_shown} {}",
                    errors[1]
                );
                assert!(
                    !errors[1].contains(&format!("x\\\\\\{literal}")),
                    "{}",
                    errors[1]
                );
                for name in &names {
                    if as_dir {
                        fs::remove_dir(root.join(name)).unwrap();
                    } else {
                        assert_eq!(fs::read(root.join(name)).unwrap(), b"old");
                        fs::remove_file(root.join(name)).unwrap();
                    }
                }
            }
        }
    }
}

// An image target that is a directory with a newline in its name.
#[cfg(unix)]
#[test]
fn an_image_target_directory_with_a_newline_is_named_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let name = "图\n[PASS] 错误.png";
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in").join(name), image_bytes("a.png")).unwrap();
    fs::create_dir_all(root.join("out").join(name)).unwrap();
    for (args, expected) in [
        (
            vec!["batch", "-i", "in", "-o", "out"],
            r"image `out/图\n[PASS] 错误.png` is a directory, not a file",
        ),
        (
            vec![
                "batch",
                "-i",
                "in",
                "-o",
                "new",
                "--contact-sheet",
                "out/图\n[PASS] 错误.png",
            ],
            r"contact sheet `out/图\n[PASS] 错误.png` is a directory, not a file",
        ),
        (
            vec!["audit", "-i", "in", "--report", "out/图\n[PASS] 错误.png"],
            r"--report `out/图\n[PASS] 错误.png` is a directory, not a file",
        ),
    ] {
        let before = snapshot(root);
        let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        let error = String::from_utf8(result.stderr).unwrap();
        assert_eq!(error.lines().count(), 1, "{error:?}");
        assert!(error.contains(expected), "{expected}\n{error}");
        assert_eq!(snapshot(root), before, "{args:?}");
    }
}

// Ordinary names, including Unicode, spaces and a decomposed accent, print
// exactly as given.
#[test]
fn ordinary_attachment_names_print_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    for name in ["报告 一.json", "cafe\u{301}.json", "plain.json"] {
        fs::write(root.join(name), b"old").unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(["audit", "-i", "in", "--report", name])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(
            error.contains(&format!(
                "--report already exists: `{name}`; choose a new output path"
            )),
            "{error}"
        );
    }
}

// I/O failures on report and sheet paths keep the path on one line, keep
// the OS cause, and tell a real newline from a literal `\n`. Covers a
// read-only parent, a parent whose own name has a newline, and a file size
// limit. Nothing is left behind.
#[cfg(unix)]
#[test]
fn report_and_sheet_io_failures_name_the_path_on_one_line() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::create_dir(root.join("locked")).unwrap();
    fs::create_dir(root.join("dir\n[PASS] p")).unwrap();
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o500)).unwrap();
    // Root ignores directory permissions; nothing to check then.
    if fs::write(root.join("locked/probe"), b"").is_ok() {
        fs::remove_file(root.join("locked/probe")).unwrap();
        fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o700)).unwrap();
        return;
    }
    let run_with = |args: &[&str], limit: Option<u32>| {
        let mut command = match limit {
            Some(blocks) => {
                let mut c = Command::new("sh");
                c.arg("-c")
                    .arg(format!(
                        "trap '' XFSZ; ulimit -f {blocks}; exec \"$0\" \"$@\""
                    ))
                    .arg(env!("CARGO_BIN_EXE_pixelpatch"));
                c
            }
            None => Command::new(env!("CARGO_BIN_EXE_pixelpatch")),
        };
        command.current_dir(root).args(args).output().unwrap()
    };
    let check = |args: &[&str], limit: Option<u32>, expected: &str, cause: &str| {
        let before = snapshot(root);
        let result = run_with(args, limit);
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8(result.stderr).unwrap();
        let last = stderr.lines().last().unwrap_or_default();
        assert!(last.starts_with("error: "), "{stderr:?}");
        assert!(last.contains(expected), "{expected}\n{stderr:?}");
        assert!(last.contains(cause), "{cause}\n{stderr:?}");
        assert!(!last.contains(r"\\\\"), "{stderr:?}");
        assert!(
            !stderr.lines().any(|l| l.starts_with("[PASS]")),
            "{stderr:?}"
        );
        let after = snapshot(root);
        assert_eq!(after, before, "{args:?}");
        for dir in ["locked", "dir\n[PASS] p"] {
            assert!(
                fs::read_dir(root.join(dir)).unwrap().next().is_none(),
                "{dir:?} {args:?}"
            );
        }
        assert!(!root.join("out").exists());
        last.to_owned()
    };
    let denied = "Permission denied";
    let pairs = [
        (
            "locked/report\n[PASS] x.json",
            r"locked/report\n[PASS] x.json",
        ),
        (
            r"locked/report\n[PASS] x.json",
            r"locked/report\\n[PASS] x.json",
        ),
    ];
    for (name, shown) in pairs {
        let audit = check(
            &["audit", "-i", "in", "--report", name],
            None,
            &format!("failed to write JSON report to {shown}: "),
            denied,
        );
        let report = check(
            &["batch", "-i", "in", "-o", "out", "--audit-report", name],
            None,
            &format!("failed to stage `{shown}`: "),
            denied,
        );
        let sheet_name = name.replace(".json", ".png");
        let sheet_shown = shown.replace(".json", ".png");
        check(
            &[
                "batch",
                "-i",
                "in",
                "-o",
                "out",
                "--contact-sheet",
                &sheet_name,
            ],
            None,
            &format!("failed to stage `{sheet_shown}`: "),
            denied,
        );
        assert!(!audit.is_empty() && !report.is_empty());
    }
    // The real and literal spellings give different messages.
    let a = run_with(&["audit", "-i", "in", "--report", pairs[0].0], None);
    let b = run_with(&["audit", "-i", "in", "--report", pairs[1].0], None);
    assert_ne!(a.stderr, b.stderr);

    // A parent directory whose own name has a newline, with a file size limit.
    let parent_shown = r"dir\n[PASS] p";
    check(
        &["audit", "-i", "in", "--report", "dir\n[PASS] p/r.json"],
        Some(0),
        &format!("failed to write JSON report to {parent_shown}/r.json: "),
        "File too large",
    );
    check(
        &[
            "batch",
            "-i",
            "in",
            "-o",
            "new",
            "--contact-sheet",
            "dir\n[PASS] p/s.png",
        ],
        Some(4),
        &format!("failed to write `{parent_shown}/s.png`: "),
        "File too large",
    );
    assert!(!root.join("new").exists() || fs::read_dir(root.join("new")).unwrap().next().is_none());

    // Recovery: a writable path succeeds and prints normally.
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o700)).unwrap();
    let stdout = succeed(root, "audit -i in --report locked/ok.json");
    assert!(
        stdout.contains("  Audit report : locked/ok.json\n"),
        "{stdout}"
    );
}

fn exec_in(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

#[cfg(unix)]
fn one_line_failure(root: &Path, args: &[&str], expected: &str) -> String {
    let before = snapshot(root);
    let result = exec_in(root, args);
    assert_eq!(result.status.code(), Some(1), "{args:?}");
    assert!(result.stdout.is_empty(), "{args:?}");
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{args:?} {stderr:?}");
    assert!(stderr.contains(expected), "{expected}\n{stderr}");
    assert_eq!(snapshot(root), before, "{args:?}");
    stderr
}

// apply, export-pack and contact-sheet print every human-readable path on
// one line, and tell a real newline from a literal `\n`. Files, JSON,
// template names and output bytes are unchanged.
#[cfg(unix)]
#[test]
fn apply_export_pack_and_contact_sheet_paths_stay_on_one_line() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let photo = image_bytes("a.jpg");
    let src = "原片\n[FAIL] 行.jpg";
    fs::write(root.join(src), &photo).unwrap();
    fs::create_dir(root.join("cs")).unwrap();
    fs::write(root.join("cs").join(src), &photo).unwrap();
    let no_fake = |text: &str| {
        assert!(
            !text
                .lines()
                .any(|l| l.starts_with("[PASS]") || l.starts_with("[FAIL]")),
            "{text}"
        );
    };

    // apply: summary, then occupied output, real and literal spellings.
    for (out, shown) in [
        ("a\n[PASS] 输出.png", r"a\n[PASS] 输出.png"),
        (r"a\n[PASS] 输出.png", r"a\\n[PASS] 输出.png"),
    ] {
        let recipe = out.replace(".png", ".json");
        let result = exec_in(
            root,
            &["apply", "-i", src, "-o", out, "--save-recipe", &recipe],
        );
        assert_eq!(result.status.code(), Some(0));
        let stdout = String::from_utf8(result.stdout).unwrap();
        no_fake(&stdout);
        assert!(
            stdout.starts_with(&format!("Applied 0 step(s) -> {shown}\n")),
            "{stdout}"
        );
        assert!(root.join(&recipe).is_file());
        one_line_failure(
            root,
            &["apply", "-i", src, "-o", out],
            &format!("image already exists: `{shown}`"),
        );
    }
    assert_ne!(
        exec_in(root, &["apply", "-i", src, "-o", "a\n[PASS] 输出.png"]).stderr,
        exec_in(root, &["apply", "-i", src, "-o", r"a\n[PASS] 输出.png"]).stderr
    );

    // export-pack: summary with sheet and report, then occupied variant.
    let result = exec_in(
        root,
        &[
            "export-pack",
            "-i",
            src,
            "-o",
            "e\n[PASS] 输出",
            "--audit-report",
            "报告\n[FAIL] 行.json",
            "--contact-sheet",
            "表\n[FAIL] 行.png",
        ],
    );
    assert_eq!(result.status.code(), Some(0));
    let stdout = String::from_utf8(result.stdout).unwrap();
    no_fake(&stdout);
    assert!(
        stdout.contains(r"wrote 3 variant(s) -> e\n[PASS] 输出 ("),
        "{stdout}"
    );
    assert!(
        stdout.contains("  Contact sheet: 表\\n[FAIL] 行.png\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("  Audit report : 报告\\n[FAIL] 行.json\n"),
        "{stdout}"
    );
    // Template names keep their sanitized real form.
    let variants: Vec<_> = fs::read_dir(root.join("e\n[PASS] 输出"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        variants.contains(&"原片_FAIL_行-hero-1600.jpg".to_owned()),
        "{variants:?}"
    );
    one_line_failure(
        root,
        &["export-pack", "-i", src, "-o", "e\n[PASS] 输出"],
        r"export variant already exists: `e\n[PASS] 输出/原片_FAIL_行-hero-1600.jpg`",
    );
    // --json keeps the real sheet path.
    let result = exec_in(
        root,
        &[
            "export-pack",
            "-i",
            src,
            "-o",
            "ej",
            "--json",
            "--contact-sheet",
            "j\n表.png",
        ],
    );
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(json["contact_sheet_path"], "j\n表.png");

    // contact-sheet: summary, then occupied.
    let result = exec_in(
        root,
        &["contact-sheet", "-i", "cs", "-o", "s\n[PASS] 输出.png"],
    );
    assert_eq!(result.status.code(), Some(0));
    let stdout = String::from_utf8(result.stdout).unwrap();
    no_fake(&stdout);
    assert!(stdout.ends_with("-> s\\n[PASS] 输出.png\n"), "{stdout}");
    one_line_failure(
        root,
        &["contact-sheet", "-i", "cs", "-o", "s\n[PASS] 输出.png"],
        r"s\n[PASS] 输出.png",
    );

    // Read-only parent: each command names the path on one line with the cause.
    fs::create_dir(root.join("ro")).unwrap();
    fs::set_permissions(root.join("ro"), fs::Permissions::from_mode(0o500)).unwrap();
    if fs::write(root.join("ro/probe"), b"").is_err() {
        for (args, expected) in [
            (
                vec!["apply", "-i", src, "-o", "ro/a\n[PASS].png"],
                r"`ro/a\n[PASS].png`",
            ),
            (
                vec!["apply", "-i", src, "-o", r"ro/a\n[PASS].png"],
                r"`ro/a\\n[PASS].png`",
            ),
            (
                vec![
                    "apply",
                    "-i",
                    src,
                    "-o",
                    "fresh.png",
                    "--save-recipe",
                    "ro/r\n[PASS].json",
                ],
                r"`ro/r\n[PASS].json`",
            ),
            (
                vec!["export-pack", "-i", src, "-o", "ro/e\n[PASS]"],
                r"`ro/e\n[PASS]/",
            ),
            (
                vec!["contact-sheet", "-i", "cs", "-o", "ro/s\n[PASS].png"],
                r"failed to write contact sheet to ro/s\n[PASS].png",
            ),
        ] {
            let stderr = one_line_failure(root, &args, expected);
            assert!(stderr.contains("Permission denied"), "{stderr}");
        }
        assert!(fs::read_dir(root.join("ro")).unwrap().next().is_none());
    }
    fs::set_permissions(root.join("ro"), fs::Permissions::from_mode(0o700)).unwrap();
    let _ = fs::remove_file(root.join("ro/probe"));

    // Recovery: the same commands into writable paths, with output bytes
    // identical to runs that use plain names.
    fs::write(root.join("plain.jpg"), &photo).unwrap();
    succeed(root, "apply -i plain.jpg -o ro/plain.png");
    let out = exec_in(root, &["apply", "-i", src, "-o", "ro/a\n[PASS].png"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        fs::read(root.join("ro/a\n[PASS].png")).unwrap(),
        fs::read(root.join("ro/plain.png")).unwrap()
    );
    fs::create_dir(root.join("plain-cs")).unwrap();
    fs::write(root.join("plain-cs").join(src), &photo).unwrap();
    succeed(root, "contact-sheet -i plain-cs -o ro/plain-sheet.png");
    assert_eq!(
        exec_in(
            root,
            &["contact-sheet", "-i", "cs", "-o", "ro/s\n[PASS].png"]
        )
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        fs::read(root.join("ro/s\n[PASS].png")).unwrap(),
        fs::read(root.join("ro/plain-sheet.png")).unwrap()
    );
    assert_eq!(fs::read(root.join(src)).unwrap(), photo);
}

// Ordinary names, including Unicode with spaces, print as given on every
// platform.
#[test]
fn ordinary_apply_export_and_sheet_paths_print_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("cs")).unwrap();
    fs::write(root.join("cs/照 片.jpg"), image_bytes("a.jpg")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "apply",
            "-i",
            &native(&["cs", "照 片.jpg"]),
            "-o",
            &native(&["输出 二", "a.png"]),
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(
        stdout.starts_with(&format!(
            "Applied 0 step(s) -> {}\n",
            native(&["输出 二", "a.png"])
        )),
        "{stdout}"
    );
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(["contact-sheet", "-i", "cs", "-o", "表 一.png"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .ends_with("-> 表 一.png\n")
    );
    let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args([
            "export-pack",
            "-i",
            &native(&["cs", "照 片.jpg"]),
            "-o",
            "包 一",
            "--contact-sheet",
            "包 表.png",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("wrote 3 variant(s) -> 包 一 ("), "{stdout}");
    assert!(stdout.contains("  Contact sheet: 包 表.png\n"), "{stdout}");
}

// Input extension and recipe failures in apply, export-pack and batch keep
// the path on one line and tell a real newline from a literal `\n`.
#[cfg(unix)]
#[test]
fn input_extension_and_recipe_errors_name_the_path_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let photo = image_bytes("a.jpg");
    fs::write(root.join("a.jpg"), &photo).unwrap();
    fs::create_dir(root.join("album")).unwrap();
    fs::write(root.join("album/test.jpg"), &photo).unwrap();
    for (suffix, shown) in [
        ("\n[PASS] 假", r"\n[PASS] 假"),
        (r"\n[PASS] 假", r"\\n[PASS] 假"),
    ] {
        let unknown = format!("图{suffix}.zzz");
        let camera = format!("相机{suffix}.heic");
        let invalid = format!("坏{suffix}.json");
        let missing = format!("缺{suffix}.json");
        fs::write(root.join(&unknown), &photo).unwrap();
        fs::write(root.join(&camera), &photo).unwrap();
        fs::write(root.join(&invalid), "invalid").unwrap();
        for cmd in ["apply", "export-pack", "batch"] {
            let out = if cmd == "apply" { "new.png" } else { "new" };
            let input = if cmd == "batch" { "album" } else { "a.jpg" };
            let mut cases: Vec<(Vec<&str>, String)> = vec![
                (
                    vec![cmd, "-i", input, "-o", out, "-r", &invalid],
                    format!("invalid recipe 坏{shown}.json: invalid recipe: "),
                ),
                (
                    vec![cmd, "-i", input, "-o", out, "-r", &missing],
                    format!("缺{shown}.json"),
                ),
            ];
            if cmd != "batch" {
                cases.push((
                    vec![cmd, "-i", &unknown, "-o", out],
                    format!("unsupported input image extension: 图{shown}.zzz"),
                ));
                cases.push((
                    vec![cmd, "-i", &camera, "-o", out],
                    format!("cannot read 相机{shown}.heic: "),
                ));
            }
            for (args, expected) in cases {
                let stderr = one_line_failure(root, &args, &expected);
                assert!(!stderr.contains(r"\\\\"), "{stderr}");
                assert!(!root.join(out).exists(), "{args:?}");
            }
        }
    }
    // Real and literal spellings give different messages.
    let a = exec_in(
        root,
        &[
            "apply",
            "-i",
            "a.jpg",
            "-o",
            "n.png",
            "-r",
            "坏\n[PASS] 假.json",
        ],
    );
    let b = exec_in(
        root,
        &[
            "apply",
            "-i",
            "a.jpg",
            "-o",
            "n.png",
            "-r",
            r"坏\n[PASS] 假.json",
        ],
    );
    assert_ne!(a.stderr, b.stderr);

    // Recovery: a valid recipe under a newline name works and leaves the
    // original untouched; an existing output is kept on a failed retry.
    fs::write(
        root.join("ok\n[PASS] 配方.json"),
        r#"{"version": 1, "operations": []}"#,
    )
    .unwrap();
    succeed(root, "apply -i a.jpg -o kept.png");
    let kept = fs::read(root.join("kept.png")).unwrap();
    one_line_failure(
        root,
        &[
            "apply",
            "-i",
            "a.jpg",
            "-o",
            "kept.png",
            "-r",
            "坏\n[PASS] 假.json",
            "--overwrite",
        ],
        r"invalid recipe 坏\n[PASS] 假.json",
    );
    assert_eq!(fs::read(root.join("kept.png")).unwrap(), kept);
    let result = exec_in(
        root,
        &[
            "apply",
            "-i",
            "a.jpg",
            "-o",
            "fresh.png",
            "-r",
            "ok\n[PASS] 配方.json",
        ],
    );
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(fs::read(root.join("fresh.png")).unwrap(), kept);
    assert_eq!(fs::read(root.join("a.jpg")).unwrap(), photo);
}

// Ordinary names keep the existing wording on every platform.
#[test]
fn ordinary_input_extension_and_recipe_errors_are_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.jpg"), image_bytes("a.jpg")).unwrap();
    fs::write(root.join("图 一.zzz"), b"x").unwrap();
    fs::write(root.join("坏 一.json"), "invalid").unwrap();
    for (args, expected) in [
        (
            vec!["apply", "-i", "图 一.zzz", "-o", "n.png"],
            "unsupported input image extension: 图 一.zzz".to_owned(),
        ),
        (
            vec!["apply", "-i", "a.jpg", "-o", "n.png", "-r", "坏 一.json"],
            "invalid recipe 坏 一.json: invalid recipe: ".to_owned(),
        ),
        (
            vec!["export-pack", "-i", "a.jpg", "-o", "n", "-r", "坏 一.json"],
            "invalid recipe 坏 一.json: invalid recipe: ".to_owned(),
        ),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
            .current_dir(root)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(stderr.contains(&expected), "{expected}\n{stderr}");
    }
}

// JSON items, audit findings and saved reports keep raw paths exactly as on
// main. Only the terminal listing escapes them, so one item stays one line
// and a real newline differs from a literal `\n`. Existing outputs and
// sources are never changed by the failed runs.
#[cfg(unix)]
#[test]
fn machine_readable_errors_keep_raw_paths_while_terminal_lines_escape_them() {
    for (name, shown) in [
        ("甲\n乙.jpg", r"甲\n乙.jpg"),
        (r"甲\n乙.jpg", r"甲\\n乙.jpg"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("in")).unwrap();
        fs::create_dir_all(root.join("out")).unwrap();
        let photo = image_bytes("a.jpg");
        fs::write(root.join("in").join(name), &photo).unwrap();
        fs::write(root.join("out").join(name), b"broken").unwrap();
        let input = format!("in/{name}");
        let output = format!("out/{name}");

        // Kept output that cannot be decoded.
        let result = exec_in(
            root,
            &[
                "batch",
                "-i",
                "in",
                "-o",
                "out",
                "--json",
                "--audit-report",
                "r.json",
            ],
        );
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let expected = format!("audit error: cannot decode existing output `{output}`: ");
        let finding = json["audit"]["items"][0]["findings"][0]["message"]
            .as_str()
            .unwrap();
        assert!(finding.starts_with(&expected), "{finding:?}");
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("r.json")).unwrap()).unwrap();
        let saved = report["items"][0]["findings"][0]["message"]
            .as_str()
            .unwrap();
        assert_eq!(saved, finding);
        assert_eq!(fs::read(root.join("out").join(name)).unwrap(), b"broken");

        // --verify-existing mismatch: items.error and the finding stay raw.
        let result = exec_in(
            root,
            &[
                "batch",
                "-i",
                "in",
                "-o",
                "out",
                "--json",
                "--verify-existing",
                "--audit-report",
                "v.json",
            ],
        );
        assert_eq!(result.status.code(), Some(1));
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let expected = format!("Cannot verify existing output `{output}` against `{input}`: ");
        let error = json["items"][0]["error"].as_str().unwrap();
        assert!(error.starts_with(&expected), "{error:?}");
        let finding = json["audit"]["items"][0]["findings"][0]["message"]
            .as_str()
            .unwrap();
        assert!(finding.starts_with(&expected), "{finding:?}");
        assert!(!root.join("v.json").exists());

        // The terminal shows each item on one line with the escaped name.
        let result = exec_in(
            root,
            &["batch", "-i", "in", "-o", "out", "--verify-existing"],
        );
        assert_eq!(result.status.code(), Some(1));
        let stderr = String::from_utf8(result.stderr).unwrap();
        let line = stderr.lines().find(|l| l.starts_with("  [FAIL] ")).unwrap();
        assert!(
            line.contains(&format!(
                "  [FAIL] in/{shown} -> Cannot verify existing output `out/{shown}` against `in/{shown}`: "
            )),
            "{stderr}"
        );
        let result = exec_in(root, &["batch", "-i", "in", "-o", "out"]);
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(
            stdout.contains(&format!("cannot decode existing output `out/{shown}`: ")),
            "{stdout}"
        );
        assert!(
            !stdout
                .lines()
                .chain(stderr.lines())
                .any(|l| l.starts_with("乙")),
            "{stdout}{stderr}"
        );
        assert_eq!(fs::read(root.join("out").join(name)).unwrap(), b"broken");
        assert_eq!(fs::read(root.join("in").join(name)).unwrap(), photo);

        // Recovery: a new output directory writes the image.
        let result = exec_in(root, &["batch", "-i", "in", "-o", "fresh"]);
        assert_eq!(result.status.code(), Some(0));
        assert!(root.join("fresh").join(name).is_file());
    }
}

// A newline after the last dot of an apply output is the "format". Its
// error names the value once, escaped, on one line, with and without
// --format and --json, and never touches an existing file.
#[cfg(unix)]
#[test]
fn unsupported_output_suffix_is_named_once_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let photo = image_bytes("a.jpg");
    fs::write(root.join("a.jpg"), &photo).unwrap();
    for (name, shown, ext) in [
        (
            "普通.图\n[PASS] 行",
            r"普通.图\n[PASS] 行",
            r"图\n[pass] 行",
        ),
        (
            r"普通.图\n[PASS] 行",
            r"普通.图\\n[PASS] 行",
            r"图\\n[pass] 行",
        ),
        ("普通.tiff", "普通.tiff", "tiff"),
    ] {
        let expected = format!(
            "error: invalid output {shown}: unsupported image format `{ext}` \
             (supported encode formats: png, jpeg, webp)"
        );
        for extra in [&[][..], &["--format", "jpeg"][..], &["--json"][..]] {
            let mut args = vec!["apply", "-i", "a.jpg", "-o", name];
            args.extend(extra);
            let stderr = one_line_failure(root, &args, &expected);
            assert_eq!(
                stderr.matches("unsupported image format").count(),
                1,
                "{stderr}"
            );
            assert!(!root.join(name).exists(), "{args:?}");
        }
        // With --overwrite, an existing file at the target stays as it is.
        fs::write(root.join(name), b"old").unwrap();
        one_line_failure(
            root,
            &["apply", "-i", "a.jpg", "-o", name, "--overwrite"],
            &expected,
        );
        assert_eq!(fs::read(root.join(name)).unwrap(), b"old");
        fs::remove_file(root.join(name)).unwrap();
    }
    // Real and literal spellings stay distinct.
    assert_ne!(
        exec_in(root, &["apply", "-i", "a.jpg", "-o", "普通.图\n[PASS] 行"]).stderr,
        exec_in(root, &["apply", "-i", "a.jpg", "-o", r"普通.图\n[PASS] 行"]).stderr
    );
    // Recovery: a supported extension writes the image; the source is kept.
    let result = exec_in(
        root,
        &["apply", "-i", "a.jpg", "-o", "普通.图\n[PASS] 行.png"],
    );
    assert_eq!(result.status.code(), Some(0));
    assert!(root.join("普通.图\n[PASS] 行.png").is_file());
    assert_eq!(fs::read(root.join("a.jpg")).unwrap(), photo);
}

// sample, inspect and suggest name every path once, escaped, on one line.
// Real files, JSON, bytes and exit codes are unchanged, and the generated
// sample and recipe still work with apply.
#[cfg(unix)]
#[test]
fn sample_inspect_and_suggest_paths_stay_on_one_line() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let plain_sample = {
        let out = exec_in(root, &["sample", "-o", "plain.png"]);
        assert_eq!(out.status.code(), Some(0));
        fs::read(root.join("plain.png")).unwrap()
    };
    let plain_recipe = {
        let out = exec_in(
            root,
            &["suggest", "--local-only", "brighten", "-o", "plain.json"],
        );
        assert_eq!(out.status.code(), Some(0));
        fs::read(root.join("plain.json")).unwrap()
    };
    let no_fake = |text: &str| {
        assert!(!text.lines().any(|l| l.starts_with("[FAIL]")), "{text}");
    };
    for (tag, shown) in [
        ("\n[FAIL] 记录", r"\n[FAIL] 记录"),
        (r"\n[FAIL] 记录", r"\\n[FAIL] 记录"),
        ("\t\u{2028}e\u{301}", "\\t\\u{2028}e\u{301}"),
    ] {
        let pic = format!("样本{tag}.png");
        let cfg = format!("配方{tag}.json");
        let pic_shown = format!("样本{shown}.png");
        let cfg_shown = format!("配方{shown}.json");

        // sample and inspect success.
        let out = exec_in(root, &["sample", "-o", &pic]);
        assert_eq!(out.status.code(), Some(0));
        let stdout = String::from_utf8(out.stdout).unwrap();
        no_fake(&stdout);
        assert!(
            stdout.ends_with(&format!(" at {pic_shown}\n")),
            "{stdout:?}"
        );
        assert_eq!(fs::read(root.join(&pic)).unwrap(), plain_sample);
        let out = exec_in(root, &["inspect", "-i", &pic]);
        assert_eq!(out.status.code(), Some(0));
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(
            stdout.starts_with(&format!("File       : {pic_shown}\nFormat     : Png\n")),
            "{stdout:?}"
        );
        let json = exec_in(root, &["inspect", "-i", &pic, "--json"]);
        let plain_json = exec_in(root, &["inspect", "-i", "plain.png", "--json"]);
        assert_eq!(json.stdout, plain_json.stdout);

        // suggest writes the same recipe as for a plain name.
        let out = exec_in(root, &["suggest", "--local-only", "brighten", "-o", &cfg]);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(fs::read(root.join(&cfg)).unwrap(), plain_recipe);

        // Occupied targets keep the old file.
        one_line_failure(
            root,
            &["sample", "-o", &pic],
            &format!("sample already exists: `{pic_shown}`"),
        );
        one_line_failure(
            root,
            &["suggest", "--local-only", "brighten", "-o", &cfg],
            &format!("suggested recipe already exists: `{cfg_shown}`"),
        );
        assert_eq!(fs::read(root.join(&pic)).unwrap(), plain_sample);
        assert_eq!(fs::read(root.join(&cfg)).unwrap(), plain_recipe);

        // Missing, corrupt, directory and HEIC inputs.
        let missing = format!("缺{tag}.png");
        one_line_failure(
            root,
            &["inspect", "-i", &missing],
            &format!("input file does not exist: 缺{shown}.png"),
        );
        let bad = format!("坏{tag}.png");
        fs::write(root.join(&bad), b"x").unwrap();
        one_line_failure(
            root,
            &["inspect", "-i", &bad],
            &format!("failed to decode image 坏{shown}.png: "),
        );
        let dir = format!("夹{tag}");
        fs::create_dir(root.join(&dir)).unwrap();
        one_line_failure(
            root,
            &["inspect", "-i", &dir],
            &format!("input path is a directory, not an image file: 夹{shown} "),
        );
        let heic = format!("相{tag}.heic");
        fs::write(root.join(&heic), b"x").unwrap();
        one_line_failure(
            root,
            &["inspect", "-i", &heic],
            &format!("cannot read 相{shown}.heic: "),
        );

        // A file used as a parent, then a read-only parent.
        let file_parent = format!("档{tag}");
        fs::write(root.join(&file_parent), b"f").unwrap();
        for args in [
            vec![
                "sample".to_owned(),
                "-o".to_owned(),
                format!("{file_parent}/x.png"),
            ],
            vec![
                "suggest".to_owned(),
                "--local-only".to_owned(),
                "brighten".to_owned(),
                "-o".to_owned(),
                format!("{file_parent}/x.json"),
            ],
        ] {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            one_line_failure(root, &args, &format!("档{shown}/x."));
        }
        let ro = format!("只读{tag}");
        fs::create_dir(root.join(&ro)).unwrap();
        fs::set_permissions(root.join(&ro), fs::Permissions::from_mode(0o500)).unwrap();
        if fs::write(root.join(&ro).join("probe"), b"").is_err() {
            one_line_failure(
                root,
                &["sample", "-o", &format!("{ro}/x.png")],
                &format!("failed to write sample PNG to 只读{shown}/x.png: Permission denied"),
            );
            one_line_failure(
                root,
                &[
                    "suggest",
                    "--local-only",
                    "brighten",
                    "-o",
                    &format!("{ro}/x.json"),
                ],
                &format!(
                    "failed to write suggested recipe to 只读{shown}/x.json: Permission denied"
                ),
            );
            one_line_failure(
                root,
                &["sample", "-o", &format!("{ro}/子/x.png")],
                &format!("failed to create directory 只读{shown}/子: Permission denied"),
            );
            assert!(fs::read_dir(root.join(&ro)).unwrap().next().is_none());
        }
        fs::set_permissions(root.join(&ro), fs::Permissions::from_mode(0o700)).unwrap();
        let _ = fs::remove_file(root.join(&ro).join("probe"));

        // Recovery: retry into a writable path, then hand the sample and the
        // recipe to apply.
        let out = exec_in(root, &["sample", "-o", &format!("{ro}/x.png")]);
        assert_eq!(out.status.code(), Some(0));
        let applied = format!("{ro}/out.png");
        let out = exec_in(root, &["apply", "-i", &pic, "-o", &applied, "-r", &cfg]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let reference = format!("ref-{}.png", applied.len());
        succeed(
            root,
            &format!("apply -i plain.png -o {reference} -r plain.json"),
        );
        assert_eq!(
            fs::read(root.join(&applied)).unwrap(),
            fs::read(root.join(&reference)).unwrap()
        );
    }
}

// Ordinary names print as given on every platform.
#[test]
fn ordinary_sample_inspect_and_suggest_paths_print_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = native(&["样 本", "a.png"]);
    let out = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(["sample", "-o", &path])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .ends_with(&format!(" at {path}\n"))
    );
    let out = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(["inspect", "-i", &path])
        .output()
        .unwrap();
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .starts_with(&format!("File       : {path}\n"))
    );
    let out = Command::new(env!("CARGO_BIN_EXE_pixelpatch"))
        .current_dir(root)
        .args(["inspect", "-i", "缺 一.png"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("input file does not exist: 缺 一.png")
    );
}

#[test]
fn extensionless_sample_warns_once_and_folder_scans_follow_the_existing_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("album151/in")).unwrap();
    let sample = native(&["album151", "sample"]);
    let default = exec_in(root, &["sample"]);
    assert!(default.status.success());
    assert!(default.stderr.is_empty());
    assert!(String::from_utf8_lossy(&default.stdout).contains("at sample.png"));
    let generated = exec_in(root, &["sample", "-o", &sample]);
    assert!(generated.status.success());
    assert!(String::from_utf8_lossy(&generated.stdout).contains(&format!("at {sample}")));
    let warning = String::from_utf8(generated.stderr).unwrap();
    assert_eq!(warning.lines().count(), 1, "{warning}");
    assert!(warning.contains(&sample), "{warning}");
    assert!(warning.contains("directly usable"), "{warning}");
    assert!(warning.contains("folder scans"), "{warning}");
    assert!(
        warning.contains("copy") && warning.contains("unused .png"),
        "{warning}"
    );

    let dot = native(&["album151", ".sample"]);
    let dot_generated = exec_in(root, &["sample", "-o", &dot]);
    assert!(dot_generated.status.success());
    let dot_warning = String::from_utf8(dot_generated.stderr).unwrap();
    assert_eq!(dot_warning.lines().count(), 1, "{dot_warning}");
    assert!(dot_warning.contains(&dot), "{dot_warning}");

    let occupied = native(&["album151", "occupied"]);
    fs::copy(root.join(&sample), root.join(&occupied)).unwrap();
    let occupied_bytes = fs::read(root.join(&occupied)).unwrap();
    let occupied_attempt = exec_in(root, &["sample", "-o", &occupied]);
    assert!(!occupied_attempt.status.success());
    assert!(!String::from_utf8_lossy(&occupied_attempt.stderr).contains("directly usable"));
    assert_eq!(fs::read(root.join(&occupied)).unwrap(), occupied_bytes);

    let inspected = exec_in(root, &["inspect", "-i", &sample]);
    assert!(inspected.status.success());
    assert!(inspected.stderr.is_empty());
    let audited = exec_in(root, &["audit", "-i", &sample, "--json"]);
    assert!(audited.status.success());
    assert!(audited.stderr.is_empty());
    let applied = exec_in(root, &["apply", "-i", &sample, "-o", "applied.png"]);
    assert!(applied.status.success());
    assert!(applied.stderr.is_empty());

    fs::copy(root.join(sample), root.join("album151/in/extensionless")).unwrap();
    let png = exec_in(root, &["sample", "-o", "album151/in/second.PNG"]);
    assert!(png.status.success());
    let audited_dir = exec_in(
        root,
        &["audit", "-i", "album151/in", "--recursive", "--json"],
    );
    assert!(audited_dir.status.success());
    let audit_json: serde_json::Value = serde_json::from_slice(&audited_dir.stdout).unwrap();
    assert_eq!(audit_json["total_items"], 1);

    let batch = exec_in(
        root,
        &[
            "batch",
            "-i",
            "album151/in",
            "-o",
            "album151/out",
            "--recursive",
            "--json",
        ],
    );
    assert!(batch.status.success());
    let batch_json: serde_json::Value = serde_json::from_slice(&batch.stdout).unwrap();
    assert_eq!(batch_json["succeeded"], 1);
    assert!(root.join("album151/out/second.PNG").is_file());
    assert!(!root.join("album151/out/extensionless").exists());

    let sheet = exec_in(
        root,
        &[
            "contact-sheet",
            "-i",
            "album151/in",
            "-o",
            "album151/sheet.png",
        ],
    );
    assert!(sheet.status.success());

    fs::copy(
        root.join("album151/in/extensionless"),
        root.join("album151/in/copied.png"),
    )
    .unwrap();
    let complete = exec_in(
        root,
        &[
            "batch",
            "-i",
            "album151/in",
            "-o",
            "album151/complete",
            "--recursive",
            "--json",
        ],
    );
    assert!(complete.status.success());
    let complete_json: serde_json::Value = serde_json::from_slice(&complete.stdout).unwrap();
    assert_eq!(complete_json["succeeded"], 2);
    assert!(root.join("album151/complete/copied.png").is_file());
    assert!(root.join("album151/complete/second.PNG").is_file());
    let verified = exec_in(
        root,
        &[
            "batch",
            "-i",
            "album151/in",
            "-o",
            "album151/complete",
            "--recursive",
            "--verify-existing",
            "--json",
        ],
    );
    assert!(verified.status.success());
    let verified_json: serde_json::Value = serde_json::from_slice(&verified.stdout).unwrap();
    assert_eq!(verified_json["verified_existing"], 2);

    for path in ["album151/default.png", "album151/upper.PNG"] {
        let png = exec_in(root, &["sample", "-o", path]);
        assert!(png.status.success());
        assert!(
            png.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&png.stderr)
        );
    }
    let failed = exec_in(root, &["sample", "-o", "album151/failed", "--width", "8"]);
    assert!(!failed.status.success());
    assert!(!String::from_utf8_lossy(&failed.stderr).contains("directly usable"));
    let conflict = exec_in(root, &["sample", "-o", "album151/default.png"]);
    assert!(!conflict.status.success());
    assert!(!String::from_utf8_lossy(&conflict.stderr).contains("directly usable"));
}

#[cfg(unix)]
#[test]
fn extensionless_sample_warning_escapes_control_characters_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("album151")).unwrap();
    let path = "album151/sample\n[PASS] output";
    let result = exec_in(root, &["sample", "-o", path]);
    assert!(result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains(r"sample\n[PASS] output"), "{stderr:?}");
    assert_eq!(stderr.matches('\n').count(), 1, "{stderr:?}");
}
