"""Exercise the POSIX installer and smoke assertions with isolated local fixtures."""
import contextlib
import io
import json
from unittest.mock import patch
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import signal
import threading
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

from scripts import installer_smoke as smoke


class WindowsRetryDiagnosis(unittest.TestCase):
    def test_collision_and_retry_have_distinct_diagnostics(self):
        # A protected target can have a long, wrapped error and a successful
        # retry with no command on PATH. Neither label implies shadowing.
        for newline in ("\n", "\r\n"):
            with self.subTest(newline=newline):
                prefix = newline.join(["Protected directory (pinned): old bin with spaces",
                                       "  pixelpatch.exe is a directory. Retry the same command.",
                                       "Installed to alternate bin/pixelpatch.exe",
                                       "User PATH was not changed (-NoModifyPath).", "Lookup: missing"])
                missing = prefix + newline + "Current session: pixelpatch was not found on PATH."
                shadow = prefix + newline + "Current session: another command takes precedence: old.exe"
                smoke.check_windows_diagnosis(missing, "directory", None)
                smoke.check_windows_diagnosis(missing, "absent", None)
                smoke.check_windows_diagnosis(shadow, "shadowed", Path("old.exe"))
                smoke.check_windows_diagnosis(shadow, "function", None)
                for wrong in (shadow, missing.replace("User PATH was not changed", "Added PATH"),
                              missing.replace("Current session:", "function output:")):
                    with self.assertRaisesRegex(RuntimeError, "Wrong diagnosis"):
                        smoke.check_windows_diagnosis(wrong, "directory", None)


class DeliveryUpgradeChecks(unittest.TestCase):
    def test_release_inputs_are_paired_and_strict(self):
        for tag, commit in [("v0.6.0", ""), ("", "a" * 40), ("v0.5.1", "a" * 40),
                            ("v0.6.0-rc1", "a" * 40), ("v0.6.0\n", "a" * 40),
                            ("v0.6.0", "abc123"), ("v0.6.0", "g" * 40)]:
            with self.subTest(tag=tag, commit=commit), patch.dict(os.environ,
                    PIXELPATCH_EXPECTED_TAG=tag, PIXELPATCH_EXPECTED_COMMIT=commit):
                with self.assertRaises(RuntimeError):
                    smoke.release_expectations()

    def test_pinned_upgrade_rejects_stale_and_wrong_latest_before_install(self):
        for latest in ("v0.5.1", "v0.6.1"):
            with self.subTest(latest=latest), patch.dict(os.environ,
                    PIXELPATCH_EXPECTED_TAG="v0.6.0", PIXELPATCH_EXPECTED_COMMIT="a" * 40), \
                    patch.object(smoke, "latest_tag", return_value=latest), \
                    patch.object(smoke, "install") as install:
                with self.assertRaisesRegex(RuntimeError, "Public latest"):
                    smoke.latest_upgrade(Path("."), Path("bin"), {})
                install.assert_not_called()

    def test_same_public_latest_explicitly_skips(self):
        with patch.object(smoke, "latest_tag", return_value="v0.5.1"), \
                patch.object(smoke, "install") as install, contextlib.redirect_stdout(io.StringIO()) as log:
            smoke.latest_upgrade(Path("."), Path("bin"), {})
            install.assert_not_called()
            self.assertIn("SKIP in-place delivery upgrade", log.getvalue())

    def test_default_windows_install_omits_version(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / smoke.EXE).write_bytes(b"exe")
            expected = (work / "archive", "digest", smoke.sha(b"exe"))
            with patch.object(smoke, "WINDOWS", True), \
                    patch.object(smoke, "run", return_value="SHA-256 verified: digest") as run:
                smoke.install(None, work, work, expected)
                args = run.call_args.args[0]
                self.assertNotIn("-Version", args)
                self.assertIn("-NoModifyPath", args)
                self.assertIn(work.as_posix(), [Path(arg).as_posix() for arg in args])

    def test_report_faults(self):
        outputs = {"a.png": "a" * 64, "b.png": "b" * 64}
        for fault in ("none", "duplicate", "hash", "delivery", "count", "rewrite", "json"):
            with self.subTest(fault=fault):
                report = {"delivery_counts": dict(verified=2, written=0, kept_unverified=0, not_written=0),
                          "items": [dict(output_relative_path=k, delivery="verified", sha256=v)
                                    for k, v in outputs.items()]}
                result = dict(total_files=2, succeeded=0, skipped=2, failed=0, audit=report)
                row = report["items"][0]
                if fault == "duplicate":
                    row["output_relative_path"] = "b.png"
                elif fault == "hash":
                    row["sha256"] = outputs["b.png"]
                elif fault == "delivery":
                    row["delivery"] = "kept_unverified"
                elif fault == "count":
                    report["delivery_counts"]["verified"] = 1
                elif fault == "rewrite":
                    result.update(succeeded=1, skipped=1)
                elif fault == "json":
                    result["audit"] = {}
                else:
                    smoke.check_delivery(report, result, outputs)
                    continue
                with self.assertRaises(RuntimeError):
                    smoke.check_delivery(report, result, outputs)

    def test_in_place_upgrade_and_attachment_faults(self):
        for fault in ("none", "future", "strict failure", "prior.png", "prior.json", "saved.json", "published/a.png",
                      "missing capability", "verification failure", "wrong version", "wrong commit", "absent commit"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as directory:
                work = Path(directory)
                dest = work / "delivery bin"
                for name in ("saved.json", "a.png"):
                    (work / name).write_bytes(b"old")
                digest = smoke.sha(b"old")
                installs = []
                future = fault in ("future", "strict failure")
                latest = "v0.6.1" if future else "v0.6.0"

                def install(tag, destination, cwd, expected):
                    installs.append((tag, destination))
                    if tag is None and (work / fault).is_file():
                        (work / fault).write_bytes(b"changed")
                    return {}

                def run(args, env, cwd):
                    if args[1] == "version":
                        return json.dumps(dict(version="0.6.1" if fault == "wrong version" else latest[1:],
                                               build_commit={"wrong commit": "b" * 40,
                                                             "absent commit": None}.get(fault, "a" * 40),
                                               capabilities=[] if fault == "missing capability"
                                               else ["batch --include-delivery", "verify-delivery",
                                                     "verify-delivery --issues-only"]))
                    if args[1] == "verify-delivery":
                        self.assertIn("--issues-only", args)
                        if fault == "verification failure":
                            raise RuntimeError("different")
                        return "matched"
                    if "--verify-existing" not in args:
                        (work / "published").mkdir()
                        for name in ("published/a.png", "prior.json", "prior.png"):
                            (work / name).write_bytes(b"old")
                        return json.dumps(dict(succeeded=1, failed=0))
                    self.assertIn("--include-delivery", args)
                    report = dict(delivery_counts=dict(verified=1, written=0, kept_unverified=0, not_written=0),
                                  items=[dict(output_relative_path="a.png", delivery="verified", sha256=digest)])
                    (work / "delivery.json").write_text(json.dumps(report))
                    return json.dumps(dict(total_files=1, skipped=1, succeeded=0, failed=0, audit=report))

                with patch.dict(os.environ, PIXELPATCH_EXPECTED_TAG=latest,
                                PIXELPATCH_EXPECTED_COMMIT="a" * 40), \
                        patch.object(smoke, "latest_tag", return_value=latest), \
                        patch.object(smoke, "install", install), patch.object(smoke, "reference"), \
                        patch.object(smoke, "redirect_upgrade"), \
                        patch.object(smoke, "strict_upgrade", side_effect=RuntimeError("strict gate")
                                     if fault == "strict failure" else None) as strict, \
                        patch.object(smoke, "check_cli"), patch.object(smoke, "run", run), \
                        patch.object(smoke, "process_images", return_value={"a.png": digest}), \
                        contextlib.redirect_stdout(io.StringIO()) as log:
                    if fault in ("none", "future"):
                        smoke.latest_upgrade(work, dest, {"a.png": digest})
                    else:
                        with self.assertRaises(RuntimeError):
                            smoke.latest_upgrade(work, dest, {"a.png": digest})
                    self.assertEqual("PASS public in-place upgrade" in log.getvalue(), fault in ("none", "future"))
                    self.assertEqual(strict.call_count, int(future))
                    self.assertIn("build_commit=", log.getvalue())
                    if fault == "none":
                        self.assertIn("SKIP strict delivery upgrade", log.getvalue())
                    self.assertEqual(installs, [("v0.5.1", dest), (None, dest)])


class StrictUpgradeChecks(unittest.TestCase):
    def test_numeric_release_boundary(self):
        for tag, enabled in [("v0.6.0", False), ("v0.6.1", True), ("v0.6.10", True),
                             ("v0.7.0", True), ("v0.10.0", True), ("v1.0.0", True)]:
            with self.subTest(tag=tag):
                self.assertEqual(smoke.strict_upgrade_required(tag), enabled)
        for tag in ("v0.5.9", "v0.6.1-rc.1", "0.7.0", "v0.6.1\n", "v0.6", "v0.6.01"):
            with self.subTest(tag=tag), self.assertRaises(RuntimeError):
                smoke.strict_upgrade_required(tag)

    def test_extra_exit_is_exact(self):
        for code in (0, 1, 2, -1):
            result = subprocess.CompletedProcess([], code, "{}", "bad arguments")
            with self.subTest(code=code), patch.object(subprocess, "run", return_value=result):
                if code == 1:
                    self.assertEqual(smoke.run(["binary"], {}, Path("."), expected_code=1), "{}")
                else:
                    with self.assertRaises(RuntimeError):
                        smoke.run(["binary"], {}, Path("."), expected_code=1)

    def test_strict_upgrade_checks_old_evidence_diagnostics_and_recovery(self):
        for fault in ("none", "missing", "substring", "duplicate", "doctor", "wrong commit",
                      "wrong tag", "wrong path", "broken json", "ignored", "wrong count", "wrong path issue",
                      "default strict", "extra unchecked", "modified file", "report changed", "recipe changed",
                      "original changed", "extra changed", "restore failed", "sheet changed", "missing commit",
                      "doctor commit", "invalid directory counts", "bad report", "listed mismatch", "broken verify"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as folder:
                work = Path(folder)
                dest = work / "same bin"
                dest.mkdir()
                binary = dest / smoke.EXE
                original = work / "a.png"
                recipe = work / "saved.json"
                for path in (original, recipe):
                    path.write_bytes(b"original")
                protected = smoke.file_snapshot([original, recipe])
                digest = smoke.sha(b"output")
                report = dict(delivery_counts=dict(verified=0, written=1, kept_unverified=0, not_written=0),
                              items=[dict(output_relative_path="a.png", delivery="written", sha256=digest)])
                installs = []
                calls = []
                caps = ["batch --include-delivery", "verify-delivery", "verify-delivery --issues-only",
                        "verify-delivery --reject-extra"]
                if fault == "missing":
                    caps.pop()
                elif fault == "substring":
                    caps[-1] += "-typo"
                elif fault == "duplicate":
                    caps.append(caps[-1])
                info = dict(version="0.7.0" if fault == "wrong tag" else "0.6.1",
                            build_commit={"wrong commit": "b" * 40, "missing commit": None}.get(fault, "a" * 40),
                            capabilities=caps)

                def install(tag, destination, cwd, package):
                    installs.append((tag, destination))
                    binary.write_bytes(b"old" if tag else b"new")
                    return {"PATH": str(dest)}

                def doctor(tag, destination, env, cwd):
                    return dict(info, path_same_file=fault != "wrong path",
                                build_commit="b" * 40 if fault == "doctor commit" else info["build_commit"],
                                capabilities=[] if fault == "doctor" else caps)

                def run(args, env, cwd, *, expected_code=0):
                    self.assertEqual(Path(args[0]), binary)
                    if args[1] == "batch":
                        self.assertEqual(binary.read_bytes(), b"old")
                        self.assertIn("--include-delivery", args)
                        published = cwd / args[args.index("-o") + 1]
                        published.mkdir()
                        (published / "a.png").write_bytes(b"output")
                        if fault == "bad report":
                            report["items"][0]["sha256"] = "f" * 64
                        (cwd / args[args.index("--audit-report") + 1]).write_text(json.dumps(report))
                        (cwd / args[args.index("--contact-sheet") + 1]).write_bytes(b"sheet")
                        return json.dumps(dict(total_files=1, succeeded=1, failed=0, skipped=0, audit=report))
                    self.assertEqual(binary.read_bytes(), b"new")
                    if args[1] == "version":
                        return "{" if fault == "broken json" else json.dumps(info)
                    self.assertEqual(args[1], "verify-delivery")
                    self.assertIn("--json", args)
                    directory = cwd / args[args.index("--root") + 1]
                    evidence = cwd / args[args.index("--report") + 1]
                    if fault == "broken verify":
                        return "not JSON"
                    extra = [p for p in directory.iterdir() if p.name != "a.png"]
                    strict = "--reject-extra" in args
                    calls.append((strict, len(extra), expected_code))
                    for key, path in [("modified file", directory / "a.png"), ("report changed", evidence),
                                      ("recipe changed", recipe), ("original changed", original),
                                      ("sheet changed", cwd / "strict sheet.png")]:
                        if fault == key:
                            path.write_bytes(b"changed")
                    if extra and fault == "extra changed":
                        extra[0].write_bytes(b"changed")
                    if fault == "restore failed" and len(calls) == 4:
                        raise RuntimeError("not restored")
                    bad = bool(strict and extra)
                    if fault == "ignored":
                        bad = False
                    if fault == "default strict" and extra:
                        bad = True
                    counts = dict(matched=1, mismatched=0, missing=0, unreadable=0,
                                  unsafe_path=0, no_basis=0, not_written=0)
                    if fault == "listed mismatch":
                        counts["mismatched"] = 1
                    doc = dict(all_matched=not bad, total_items=1, counts=counts,
                               items=[dict(output_relative_path="a.png", actual_sha256=digest,
                                           expected_sha256=digest, status="match")])
                    if strict and not (fault == "ignored" and extra):
                        issues = [dict(relative_path="wrong" if fault == "wrong path issue" else p.name,
                                       status="extra_file") for p in extra]
                        doc["directory_check"] = dict(extra_files=2 if fault == "wrong count" else len(extra),
                                                      unchecked=int(fault == "extra unchecked"), issues=issues)
                        if fault == "invalid directory counts":
                            doc["directory_check"]["extra_files"] = bool(extra)
                    return json.dumps(doc)

                with patch.object(smoke, "reference"), patch.object(smoke, "install", install), \
                        patch.object(smoke, "check_cli", doctor), patch.object(smoke, "run", run), \
                        contextlib.redirect_stdout(io.StringIO()) as out:
                    def exercise():
                        smoke.strict_upgrade(work, dest, "v0.6.1", None, ("v0.6.1", "a" * 40),
                                             protected, {"a.png": digest})
                    if fault == "none":
                        exercise()
                        self.assertEqual(calls, [(True, 0, 0), (False, 1, 0), (True, 1, 1), (True, 0, 0)])
                    else:
                        with self.assertRaises((RuntimeError, ValueError)):
                            exercise()
                    expected = [("v0.6.0", dest)]
                    if fault != "bad report":
                        expected.append((None, dest))
                    self.assertEqual(installs, expected)
                    self.assertNotIn("PASS public", out.getvalue())
                    self.assertFalse(list(work.rglob("smoke-unlisted.txt")))


class RestrictedLogChecks(unittest.TestCase):
    def test_legacy_output_preserves_traceback_and_status(self):
        output = io.TextIOWrapper(io.BytesIO(), encoding="cp1252")
        error = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(error):
            with self.assertRaises(SystemExit) as failure:
                smoke.report_restricted_log(io.BytesIO("Traceback: 路径�".encode() + b"\xff"), 17)
        self.assertEqual(failure.exception.code, 17)
        self.assertIn(r"Traceback: \u8def\u5f84\ufffd\xff", output.buffer.getvalue().decode())
        self.assertIn("exited with 17", error.getvalue())

    def test_unicode_success(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            smoke.report_restricted_log(io.BytesIO("doctor — 成功".encode()), 0)
        self.assertEqual(output.getvalue().strip(), "doctor — 成功")


@unittest.skipUnless(os.name == "posix", "install.sh runs on macOS and Linux")
class PosixPathChecks(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve()
        self.bin = self.home / ".local" / "bin"
        self.other = self.home / "other tools"
        self.other.mkdir()
        fake = self.home / "pixelpatch"
        fake.write_text("#!/bin/sh\nprintf 'target %s\\n' \"$*\"\n")
        archive = self.home / "fixture.tar.gz"
        with tarfile.open(archive, "w:gz") as tar:
            tar.add(fake, arcname="release/pixelpatch")
        Path(str(archive) + ".sha256").write_text(hashlib.sha256(archive.read_bytes()).hexdigest())
        self.env = {"HOME": str(self.home), "TMPDIR": str(self.home),
                    "PIXELPATCH_LOCAL_ARCHIVE": str(archive), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin"}

    def test_directory_target_is_preserved_and_retry_upgrades_a_file(self):
        retry = self.home / "working alternative"
        retry.mkdir()
        alternate = retry / "pixelpatch"
        for kind in ("directory", "link"):
            with self.subTest(kind=kind):
                folder = self.home / f"{kind} install bin"
                folder.mkdir()
                target = folder / "pixelpatch"
                data = target if kind == "directory" else self.home / "linked contents"
                data.mkdir()
                if data != target:
                    target.symlink_to(data, target_is_directory=True)
                nested = data / "pixelpatch"
                nested.write_bytes(b"keep me")
                marker = data / "other.txt"
                marker.write_bytes(b"unrelated")
                before = smoke.file_snapshot([nested, marker])
                original = target.lstat()
                scratch = self.home / "stage"
                scratch.mkdir(exist_ok=True)
                env = dict(self.env, PIXELPATCH_INSTALL_DIR=str(folder), TMPDIR=str(scratch))
                result = subprocess.run(["sh"], input=(smoke.ROOT / "install.sh").read_text(),
                                        cwd=self.home, env=env, text=True, capture_output=True, timeout=15)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("Installed to", result.stdout)
                self.assertNotIn("export PATH=", result.stdout)
                self.assertIn(str(target), result.stderr)
                self.assertIn("PIXELPATCH_INSTALL_DIR=", result.stderr)
                self.assertIn("is a directory", result.stderr)
                self.assertIn("same command", result.stderr)
                self.assertNotIn("https://", result.stderr)
                for options in ({"PIXELPATCH_VERSION": "v0.5.1"}, {}, {"PIXELPATCH_REPO": "other/repo"}):
                    remote = dict(env, **options)
                    del remote["PIXELPATCH_LOCAL_ARCHIVE"]
                    refused = subprocess.run(["sh", str(smoke.ROOT / "install.sh")], env=remote,
                                             cwd=self.home, text=True, capture_output=True, timeout=5)
                    self.assertEqual(refused.returncode, 1)
                    self.assertIn(str(target), refused.stderr)
                    self.assertIn("PIXELPATCH_INSTALL_DIR=", refused.stderr)
                    self.assertEqual("curl -fsSL" in refused.stderr, not options)
                self.assertEqual(target.lstat().st_ino, original.st_ino)
                self.assertEqual(set(data.iterdir()), {nested, marker})
                self.assertEqual(list(folder.iterdir()), [target])
                self.assertEqual(list(scratch.iterdir()), [])
                smoke.check_unchanged(before)
                alternate.write_bytes(b"old version")
                output = self.shell("-ec", 'PIXELPATCH_INSTALL_DIR="$1" sh "$2"', "retry",
                                    str(retry), str(smoke.ROOT / "install.sh"))
                self.assertIn(f"Installed to {alternate}", output)
                self.assertEqual(alternate.read_bytes(), (self.home / "pixelpatch").read_bytes())
                self.assertEqual(list(retry.iterdir()), [alternate])
                smoke.check_unchanged(before)

    def test_regular_file_and_symlink_install_layouts(self):
        for kind in ("fresh", "regular", "file link", "dangling link", "linked bin"):
            with self.subTest(kind=kind):
                folder = self.home / kind
                folder.mkdir()
                dest = folder / "pixelpatch"
                original = self.home / f"{kind} original"
                if kind == "regular":
                    dest.write_text("old")
                if kind == "file link":
                    original.write_text("do not overwrite the referent")
                    dest.symlink_to(original)
                if kind == "dangling link":
                    dest.symlink_to(original)
                if kind == "linked bin":
                    link = self.home / "bin shortcut"
                    link.symlink_to(folder, target_is_directory=True)
                    folder = link
                self.env["PIXELPATCH_INSTALL_DIR"] = str(folder)
                output = self.install()
                self.assertIn("Installed to", output)
                self.assertTrue(output.index("Installed to") < output.index("target --version"))
                self.assertEqual(dest.read_bytes(), (self.home / "pixelpatch").read_bytes())
                self.assertFalse(dest.is_symlink())
                if kind == "linked bin":
                    self.assertTrue(folder.is_symlink())
                if kind == "file link":
                    self.assertEqual(original.read_text(), "do not overwrite the referent")
                if kind == "dangling link":
                    self.assertFalse(original.exists())
                self.assertEqual(list(dest.parent.iterdir()), [dest])

    def test_final_version_failure_never_announces_success(self):
        fake = self.home / "pixelpatch"
        fake.write_text('#!/bin/sh\n[ "$0" != "$PIXELPATCH_INSTALL_DIR/pixelpatch" ]\n')
        archive = Path(self.env["PIXELPATCH_LOCAL_ARCHIVE"])
        with tarfile.open(archive, "w:gz") as tar:
            tar.add(fake, arcname="release/pixelpatch")
        Path(str(archive) + ".sha256").write_text(smoke.sha(archive.read_bytes()))
        result = subprocess.run(["sh", str(smoke.ROOT / "install.sh")],
                                env=dict(self.env, PIXELPATCH_INSTALL_DIR=str(self.other)),
                                capture_output=True, text=True, timeout=15)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("--version check", result.stderr)
        self.assertNotIn("Installed to", result.stdout)
        self.assertFalse(list(self.other.glob(".pixelpatch.tmp.*")))

    def test_cancel_only_the_active_download(self):
        """Real curl, piped installer, blocked socket and an unrelated in-flight upgrade."""
        archive = Path(self.env.pop("PIXELPATCH_LOCAL_ARCHIVE"))
        tools = self.other
        curl = tools / "curl"
        curl.write_text('#!/bin/sh\nprintf "%s\\n" "$$" >> "$PID_LOG"\nexec /usr/bin/curl "$@"\n')
        curl.chmod(0o755)
        self.env.update(PATH=str(tools) + os.pathsep + self.env["PATH"],
                        NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        script = (smoke.ROOT / "install.sh").read_text()
        good = b'{"tag_name":"v0.6.0"}'
        replies = {"api": good, "archive": archive.read_bytes(),
                   "checksum": Path(str(archive) + ".sha256").read_bytes()}
        calls = []
        blocked = threading.Event()
        closed = threading.Event()
        other_ready = threading.Event()
        resume = threading.Event()

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                owner, part = self.path.strip("/").split("/")
                calls.append((owner, part))
                if owner == "parallel" and part == "api":
                    other_ready.set()
                    if not resume.wait(15):
                        return
                if owner == "cancel" and part == stage:
                    self.send_response(200)
                    self.send_header("Content-Length", "4096")
                    self.end_headers()
                    self.wfile.write(b"partial")
                    blocked.set()
                    self.connection.settimeout(12)
                    try:
                        if self.rfile.read(1) == b"":
                            closed.set()
                    except ConnectionResetError:
                        closed.set()
                    return
                if part == "api" and stage == "fallback":
                    self.send_error(403)
                    return
                data = replies[part]
                self.send_response(200)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.addCleanup(resume.set)
        threading.Thread(target=server.serve_forever, daemon=True).start()

        def launch(owner, shell):
            root = self.home / owner
            root.mkdir(exist_ok=True)
            scratch = root / "scratch"
            scratch.mkdir(exist_ok=True)
            old = root / "bin" / "pixelpatch"
            old.parent.mkdir(exist_ok=True)
            old.write_bytes(b"prior binary")
            url = f"http://127.0.0.1:{server.server_port}/{owner}"
            source = script.replace("https://api.github.com/repos/${REPO}/releases/latest", url + "/api")
            source = source.replace('"$releases/latest"', '"' + url + '/fallback"')
            source = source.replace('"${base_url}/${asset}"', '"' + url + '/archive"')
            source = source.replace('"${base_url}/${asset}.sha256"', '"' + url + '/checksum"')
            env = dict(self.env, PIXELPATCH_INSTALL_DIR=str(old.parent), TMPDIR=str(scratch),
                       PID_LOG=str(root / "children"))
            proc = subprocess.Popen([shell], stdin=subprocess.PIPE, env=env, start_new_session=True,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=root)
            proc.stdin.write(source.encode())
            proc.stdin.close()
            proc.stdin = None
            return proc

        def stop(proc):
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
            proc.communicate(timeout=5)

        stage = "api"
        other = launch("parallel", "/bin/sh")
        self.addCleanup(stop, other)
        self.assertTrue(other_ready.wait(5))
        shells = ["/bin/sh"]
        if Path("/bin/dash").exists() and not Path("/bin/dash").samefile("/bin/sh"):
            shells.append("/bin/dash")
        for shell in shells:
            for stage, group in [("api", False), ("fallback", False), ("archive", False),
                                 ("checksum", False), ("api", True)]:
                with self.subTest(shell=shell, stage=stage, group=group):
                    calls.clear()
                    closed.clear()
                    blocked.clear()
                    proc = launch("cancel", shell)
                    root = self.home / "cancel"
                    before = smoke.file_snapshot([root / "bin" / "pixelpatch"])
                    try:
                        self.assertTrue(blocked.wait(4), calls)
                        pid = int((root / "children").read_text().splitlines()[-1])
                        os.kill(pid, 0)
                        expected = list(calls)
                        if group:
                            os.killpg(proc.pid, signal.SIGTERM)
                        else:
                            proc.terminate()
                        _, stderr = proc.communicate(timeout=3)
                        self.assertEqual(proc.returncode, 143, stderr)
                        self.assertTrue(closed.wait(1), "Download connection remained open")
                        with self.assertRaises(ProcessLookupError):
                            os.kill(pid, 0)
                        self.assertEqual(calls, expected)
                        self.assertIsNone(other.poll())
                        smoke.check_unchanged(before)
                        self.assertEqual(list((root / "scratch").iterdir()), [])
                        self.assertEqual(list((root / "bin").iterdir()), [root / "bin" / "pixelpatch"])
                    finally:
                        stop(proc)
        resume.set()
        stdout, stderr = other.communicate(timeout=5)
        self.assertEqual(other.returncode, 0, stderr)
        self.assertIn(b"SHA-256 verified:", stdout)
        self.assertEqual((self.home / "parallel/bin/pixelpatch").read_bytes(),
                         (self.home / "pixelpatch").read_bytes())

    def test_public_redirect_with_local_fixture(self):
        # Exercise the same redirect matrix as native CI without a network or published binaries.
        archive = Path(self.env.pop("PIXELPATCH_LOCAL_ARCHIVE"))
        target = subprocess.check_output(
            ["sh", "-c", (smoke.ROOT / "install.sh").read_text().split("resolve_version()")[0]
             + "\ndetect_target"], env=self.env, text=True)
        renamed = self.home / f"pixelpatch-v0.6.0-{target}.tar.gz"
        archive.rename(renamed)
        Path(str(archive) + ".sha256").rename(Path(str(renamed) + ".sha256"))
        archive = renamed
        prior = self.home / "previous"
        prior.write_bytes(b"old executable")
        digest = smoke.sha(archive.read_bytes())
        executable = smoke.sha((self.home / "pixelpatch").read_bytes())

        def seed(tag, destination, work, package):
            destination.mkdir(exist_ok=True)
            (destination / smoke.EXE).write_bytes(prior.read_bytes())
            return dict(self.env, PIXELPATCH_INSTALL_DIR=str(destination), PIXELPATCH_VERSION=tag)

        with patch.object(smoke, "install", seed), patch.object(smoke, "check_cli"):
            smoke.redirect_upgrade(self.home, (None, None, smoke.sha(prior.read_bytes())),
                                   "v0.6.0", (archive, digest, executable))

    def test_latest_rejects_invalid_repository_before_lookup(self):
        curl = self.other / "curl"
        curl.write_text("#!/bin/sh\ntouch called\nexit 22\n")
        curl.chmod(0o755)
        self.env.pop("PIXELPATCH_LOCAL_ARCHIVE")
        self.env["PATH"] = str(self.other) + os.pathsep + self.env["PATH"]
        for repo in ("owner/..", "owner/repo?x", "owner/thing/extra", "owner/name\nmore"):
            with self.subTest(repo=repo):
                result = subprocess.run(["sh", str(smoke.ROOT / "install.sh")], cwd=self.home,
                                        env=dict(self.env, PIXELPATCH_REPO=repo), capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b"PIXELPATCH_VERSION=", result.stderr)
                self.assertFalse((self.home / "called").exists())

    def shell(self, *args):
        result = subprocess.run(["/bin/sh", *args], cwd=self.home, env=self.env,
                                capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def install(self, *prefix):
        self.env["PATH"] = os.pathsep.join([*map(str, prefix), self.env["PATH"]])
        return self.shell(str(smoke.ROOT / "install.sh"))

    def check_commands(self, output):
        # Execute the printed examples verbatim in a fresh, isolated shell.
        commands = [line.strip() for line in output.splitlines() if line.startswith("  ")]
        direct = [line for line in commands if line.startswith("'")]
        self.assertEqual(self.shell("-ec", "\n".join(direct)).splitlines(),
                         ["target --version", "target doctor", "target serve --port 7860"])
        repair = [line for line in commands if line.startswith(("export PATH=", "hash -r"))]
        self.assertEqual(len(repair), 2)
        self.assertEqual(self.shell("-ec", "\n".join(repair + ["command -v pixelpatch", "pixelpatch --version"])),
                         str(self.bin / "pixelpatch") + "\ntarget --version\n")

    def test_path_precedence(self):
        shadow = self.other / "pixelpatch"
        shadow.write_text("#!/bin/sh\ntouch ran-other\nexit 42\n")
        shadow.chmod(0o755)
        output = self.install(self.other, self.bin)
        self.assertIn("different", output)
        self.assertIn(str(shadow), output)
        self.assertNotIn("  pixelpatch doctor", output)
        self.assertTrue(shadow.is_file())
        self.check_commands(output)
        self.assertFalse((self.home / "ran-other").exists())

    def test_installed_first(self):
        output = self.install(self.bin)
        self.assertIn("resolves to the installed file", output)
        self.assertNotIn("export PATH=", output)
        self.assertIn("  pixelpatch doctor", output)
        self.assertIn("hash -r", output)

    def test_same_file_via_symlink(self):
        (self.other / "pixelpatch").symlink_to(self.bin / "pixelpatch")
        output = self.install(self.other)
        self.assertIn("resolves to the installed file", output)
        self.assertNotIn("export PATH=", output)

    def test_missing_with_literal_shell_characters(self):
        self.bin = self.home / """tools 'n' "quotes" $HOME $(touch unexpected) `touch injected` & ! * [a]"""
        self.env["PIXELPATCH_INSTALL_DIR"] = str(self.bin)
        output = self.install()
        self.assertIn("not found on PATH", output)
        self.assertNotIn("  pixelpatch doctor", output)
        self.check_commands(output)
        self.assertFalse((self.home / "unexpected").exists())
        self.assertFalse((self.home / "injected").exists())

    def test_colon_in_directory_requires_direct_commands(self):
        self.env["PIXELPATCH_INSTALL_DIR"] = "private:bin"
        output = self.install()
        self.assertIn("cannot be a PATH entry", output)
        self.assertNotIn("export PATH=", output)
        self.assertIn(f"  '{self.home}/private:bin/pixelpatch' --version", output)


class ResumeChecks(unittest.TestCase):
    names = {"000.png", "001.png"}

    def result(self, skipped):
        items = []
        audits = []
        for name in sorted(self.names):
            items.append({"input": f"src/{name}", "output": f"out/{name}",
                          "ok": not skipped, "skipped": skipped})
            audits.append({"id": name, "label": name, "filename": name, "status": "warn",
                           "upscale_ratio": 1.0,
                           "findings": [{"code": "size_growth", "severity": "warn"}]})
        return {"total_files": 2, "succeeded": 0 if skipped else 2,
                "skipped": 2 if skipped else 0, "failed": 0, "items": items,
                "audit": {"overall_status": "warn", "warned": 2, "total_items": 2,
                          "passed": 0, "failed": 0, "items": audits}}

    def check(self, result, skipped):
        return smoke.checked_batch(result, self.names, 0 if skipped else 2, 2 if skipped else 0)

    def test_same_bytes_replacement_changes_inode(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "001.png"
            path.write_bytes(b"unchanged pixels")
            before = smoke.file_snapshot([path])
            replacement = path.with_suffix(".tmp")
            replacement.write_bytes(path.read_bytes())
            os.utime(replacement, ns=(before[path][2], before[path][2]))
            replacement.replace(path)
            after = smoke.file_snapshot([path])
            self.assertNotEqual(before[path][1], after[path][1])
            self.assertEqual(before[path][2:], after[path][2:])
            with self.assertRaisesRegex(RuntimeError, "Changed .*001.png"):
                smoke.check_unchanged(before)

    def test_duplicate_records_fail_in_each_round(self):
        for skipped in (False, True):
            for section in ("batch", "audit"):
                with self.subTest(skipped=skipped, section=section):
                    result = self.result(skipped)
                    records = result["items"] if section == "batch" else result["audit"]["items"]
                    records[1] = records[0].copy()
                    with self.assertRaisesRegex(RuntimeError, f"Unexpected {section} paths"):
                        self.check(result, skipped)

    def test_wrong_severity_fails_in_each_round(self):
        for skipped in (False, True):
            with self.subTest(skipped=skipped):
                result = self.result(skipped)
                result["audit"]["items"][1]["findings"][0]["severity"] = "pass"
                with self.assertRaisesRegex(RuntimeError, "size_growth severity warn for 001.png"):
                    self.check(result, skipped)

    def test_swapped_destinations_fail_even_with_unique_names(self):
        result = self.result(True)
        first, second = result["items"]
        first["output"], second["output"] = second["output"], first["output"]
        with self.assertRaisesRegex(RuntimeError, "Unexpected batch paths"):
            self.check(result, True)

    def test_record_order_does_not_matter(self):
        first = self.check(self.result(False), False)
        retry = self.result(True)
        retry["items"].reverse()
        retry["audit"]["items"].reverse()
        self.assertEqual(first, self.check(retry, True))


if __name__ == "__main__":
    unittest.main()
