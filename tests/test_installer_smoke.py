"""Exercise the Linux smoke assertions without downloading or installing anything."""
import os
from pathlib import Path
import tempfile
import unittest

from scripts import installer_smoke as smoke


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
