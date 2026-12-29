"""Exercise the POSIX installer and smoke assertions with isolated local fixtures."""
import contextlib
import io
import hashlib
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

from scripts import installer_smoke as smoke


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
