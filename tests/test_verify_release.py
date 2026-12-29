"""Portable release checks. No release, tag or credential is needed."""
import hashlib
import io
import json
from pathlib import Path
import stat
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

from scripts import verify_release as gate


TAG = "v0.7.2"
COMMIT = "a" * 40
WIN = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
CAPS = ["batch --include-delivery", "batch --issues-only", "verify-delivery",
        "verify-delivery --issues-only", "verify-delivery --reject-extra"]


class ReleaseWorkflow(unittest.TestCase):
    def test_pr_verifies_every_native_package_without_publishing(self):
        workflow = Path(".github/workflows/release.yml").read_text()
        events, jobs = workflow.split("\njobs:\n")
        self.assertIn("  pull_request:\n    paths:", events)
        self.assertNotIn("pull_request_target", workflow)
        self.assertIn("permissions:\n  contents: read", events)
        build, rest = jobs.split("\n  publish:\n")
        publish, pages = rest.split("\n  pages:\n")
        guard = "if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'"
        for job in (publish, pages):
            self.assertEqual(job.strip().splitlines()[0], guard)
        self.assertIn("persist-credentials: false", build)
        self.assertNotIn("secrets.", build)
        self.assertNotIn(": write", build)
        self.assertNotIn("gh release", build)
        self.assertNotIn("gh workflow run", build)
        for target in gate.TARGETS:
            self.assertEqual(build.count("target: " + target), 1)
        upload = build.split("name: Upload target artifact", 1)[1]
        self.assertEqual(upload.strip().splitlines()[0], guard)
        self.assertEqual(build.count("actions/upload-artifact@"), 1)
        self.assertLess(build.index("cargo build --release --locked"), build.index("verify_release.py binary"))
        self.assertLess(build.index("verify_release.py binary"), build.index("Compress-Archive"))
        self.assertLess(build.index("verify_release.py archive"), build.index("actions/upload-artifact"))
        self.assertIn("steps.verified.outputs.sha256", build)
        self.assertIn("format('refs/tags/{0}', inputs.tag || github.ref_name)", build)
        self.assertIn("github.event_name == 'pull_request' && github.sha", build)


class ReleaseIdentity(unittest.TestCase):
    def test_annotated_tag_is_peeled_and_dispatch_ignores_workflow_sha(self):
        refs = {"HEAD^{commit}": COMMIT, "refs/tags/v0.7.2^{commit}": COMMIT,
                "b" * 40 + "^{commit}": COMMIT, "c" * 40 + "^{commit}": "c" * 40}

        def git(*args):
            self.assertEqual(args[:3], ("git", "rev-parse", "--verify"))
            return refs[args[3]] + "\n"

        with patch.object(gate, "checked", side_effect=git):
            self.assertEqual(gate.checkout_commit(TAG, "workflow_dispatch", "c" * 40), COMMIT)
            self.assertEqual(gate.checkout_commit(TAG, "push", "b" * 40), COMMIT)
            with self.assertRaises(ValueError):
                gate.checkout_commit(TAG, "push", "c" * 40)
            del refs["refs/tags/v0.7.2^{commit}"]
            refs["HEAD^{commit}"] = "c" * 40
            self.assertEqual(gate.checkout_commit(TAG, "pull_request", "c" * 40), "c" * 40)
            refs["refs/tags/v0.7.2^{commit}"] = COMMIT
            with self.assertRaises(ValueError):
                gate.checkout_commit(TAG, "workflow_dispatch", "c" * 40)

    def test_native_commands_fail_closed_on_each_target(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "release binary.exe"
            path.write_bytes(b"candidate")
            path.chmod(0o755)
            for target, (system, cpu) in gate.TARGETS.items():
                for fault in ("valid", "empty", "broken", "old", "wrong os", "wrong cpu", "version commit",
                              "doctor commit", "dirty", "unknown", "false number", "engine", "fake success",
                              "duplicate", "doctor missing", "substring", "prose", "short", "wrong exe"):
                    with self.subTest(target=target, fault=fault):
                        def run(args, **kwargs):
                            self.assertTrue(kwargs["check"])
                            if args[1] == "--version":
                                data = "pixelpatch " + ("0.7.3" if fault == "short" else TAG[1:])
                            elif args[-1] == "--help":
                                data = "Example: verify-delivery --reject-extra\n" + "\n".join(
                                    "      " + s.split()[1] for s in CAPS
                                    if s.startswith(args[1] + " ") and not (fault == "prose" and s.endswith("--reject-extra")))
                            elif fault == "empty":
                                data = "{}"
                            elif fault == "broken":
                                data = "{"
                            else:
                                caps = list(CAPS)
                                if fault == "old" or (fault == "doctor missing" and args[1] == "doctor"):
                                    caps.pop()
                                if fault == "substring":
                                    caps[-1] += "-other"
                                if fault == "duplicate":
                                    caps.append(caps[-1])
                                info = dict(name="pixelpatch", version=TAG[1:], os="other" if fault == "wrong os" else system,
                                            arch="wrong" if fault == "wrong cpu" else cpu, capabilities=caps,
                                            build_commit="c" * 40 if fault == args[1] + " commit" else COMMIT,
                                            build_tracked_dirty={"dirty": True, "unknown": None,
                                                                 "false number": 0}.get(fault, False))
                                if args[1] == "doctor":
                                    info.update(executable=str(path.parent if fault == "wrong exe" else path),
                                                engine_self_test_ok=fault != "engine",
                                                engine_self_test_error="failed" if fault == "fake success" else None)
                                data = json.dumps(info)
                            return subprocess.CompletedProcess(args, 0, data.encode(), b"")

                        with patch.object(subprocess, "run", side_effect=run):
                            if fault == "valid":
                                self.assertEqual(gate.verify_binary(path, TAG, target, COMMIT),
                                                 hashlib.sha256(b"candidate").hexdigest())
                            else:
                                with self.assertRaises(ValueError):
                                    gate.verify_binary(path, TAG, target, COMMIT)

    def test_nonzero_version_stops_before_successful_doctor(self):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / "pixelpatch.exe"
            binary.write_bytes(b"fixture")
            binary.chmod(0o755)
            with patch.object(subprocess, "run", side_effect=[
                subprocess.CompletedProcess([], 0, b"pixelpatch 0.7.2", b""),
                subprocess.CalledProcessError(3, ["version", "--json"]),
                subprocess.CompletedProcess([], 0, b"{}", b""),
            ]) as invoke:
                with self.assertRaises(subprocess.CalledProcessError):
                    gate.verify_binary(binary, TAG, WIN, COMMIT)
                self.assertEqual(invoke.call_count, 2)


class ReleaseArchive(unittest.TestCase):
    def make_package(self, folder, target, fault):
        win = target == WIN
        stem = f"pixelpatch-{TAG}-{target}"
        archive = folder / (stem + (".zip" if win else ".tar.gz"))
        exe = "pixelpatch.exe" if win else "pixelpatch"
        files = [(f"{stem}/{name}", b"docs") for name in ("README.md", "LICENSE-MIT", "LICENSE-APACHE")]
        item = (f"{stem}/{exe}", b"current")
        if fault == "wrong path":
            files.append((f"other/{exe}", item[1]))
        elif fault == "old":
            files.append((item[0], b"old"))
        elif fault != "missing":
            files.append(item)
        if fault == "duplicate":
            files.append(item)
        if fault == "alias":
            files.append((f"{stem}/../{exe}", b"other"))
        if fault == "wrong docs":
            files.pop(0)
        if win:
            with zipfile.ZipFile(archive, "w") as z, warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)
                for name, body in files:
                    info = zipfile.ZipInfo(name)
                    if name == item[0] and fault == "link":
                        info.external_attr = (stat.S_IFLNK | 0o777) << 16
                    z.writestr(info, body)
        else:
            with tarfile.open(archive, "w:gz") as tar:
                root = tarfile.TarInfo(stem)
                root.type = tarfile.DIRTYPE
                tar.addfile(root)
                for name, body in files:
                    entry = tarfile.TarInfo(name)
                    entry.mode = 0o644 if fault == "no execute" else 0o755
                    entry.size = len(body)
                    if name == item[0] and fault in ("link", "hard link"):
                        entry.type = tarfile.SYMTYPE if fault == "link" else tarfile.LNKTYPE
                        entry.linkname = "README.md"
                        entry.size = 0
                    tar.addfile(entry, io.BytesIO(body))
        if fault == "corrupt":
            content = archive.read_bytes()
            archive.write_bytes(content.replace(b"current", b"damaged") if win else content[:-6])
        if fault == "concatenated":
            archive.write_bytes(archive.read_bytes() * 2)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        if fault == "wrong sum":
            digest = "0" * 64
        name = "other" if fault == "sidecar name" else archive.name
        line = f"{digest}  {name}" + ("" if win else "\n")
        if fault == "second line":
            line += line
        (folder / (archive.name + ".sha256")).write_text(line, encoding="ascii")
        if fault == "wrong target":
            archive.rename(folder / "wrong.zip")

    def test_package_is_exact_and_matches_verified_executable(self):
        for target in (LINUX, WIN):
            faults = ["valid", "old", "missing", "wrong path", "wrong target", "alias", "duplicate",
                      "wrong docs", "link", "corrupt", "wrong sum", "sidecar name", "second line"]
            if target == LINUX:
                faults.extend(["no execute", "hard link", "concatenated"])
            for fault in faults:
                with self.subTest(target=target, fault=fault), tempfile.TemporaryDirectory() as tmp:
                    folder = Path(tmp)
                    self.make_package(folder, target, fault)
                    digest = hashlib.sha256(b"current").hexdigest()
                    if fault == "valid":
                        gate.verify_archive(folder, TAG, target, digest)
                    else:
                        with self.assertRaises((ValueError, OSError, EOFError, tarfile.TarError, zipfile.BadZipFile)):
                            gate.verify_archive(folder, TAG, target, digest)


if __name__ == "__main__":
    unittest.main()
