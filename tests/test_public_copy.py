"""Public copy checks for privacy scope, delivery hand-off, flag matrix and KB unit.

Each case runs check_assets.check_public_copy on an in-memory corpus, so no
repository file, Git state or network is needed.
"""

import unittest
from unittest.mock import patch

from scripts import check_assets

CLEAN = {
    "README.md": """# PixelPatch

`--target-kb` and `--max-kb` count 1 KB as 1,024 bytes.
Studio sends images only to `pixelpatch serve`, which listens on `127.0.0.1` by default.

| **Audit** | `audit -i ./dist --profile ecommerce --report ./audit.json`; `batch` & `export-pack` with `--gate-before-publish`; `--issues-only` on `batch` only |
| **Verify** | Recipient: `verify-delivery --report <report> --root <dir>` with `--issues-only` **or** `--json` (not both) |

```sh
pixelpatch batch -i ./raw -o ./dist --format jpeg
pixelpatch batch -i ./raw -o ./handoff-out --recursive --audit-report ./handoff-report.json --include-delivery
pixelpatch verify-delivery --report ./handoff-report.json --root ./received --issues-only
```
""",
    "README.zh-CN.md": """# PixelPatch

`--target-kb` 与 `--max-kb` 按 1 KB = 1024 字节计算。
工作台只把图片发给 `pixelpatch serve`，默认监听 `127.0.0.1`。

| **审计** | `audit -i ./dist --profile ecommerce --report ./audit.json`；`--issues-only` 仅用于 `batch` |

```sh
pixelpatch batch -i ./raw -o ./handoff-out --recursive --audit-report ./handoff-report.json --include-delivery
pixelpatch verify-delivery --report ./handoff-report.json --root ./received --json
```
""",
    "site/index.html": '<p data-i18n="privacy.p1">No external image uploads by default.</p>\n'
                       "<li>Recipients run <code>pixelpatch verify-delivery --report report.json "
                       "--root ./received</code> with <code>--issues-only</code> or <code>--json</code>.</li>\n",
    "site/app.js": 'const en = { "privacy.title": "Your photos stay on your machine by default" };\n'
                   'const zh = { "privacy.title": "照片默认留在本机" };\n',
}


def run(files):
    errors = []
    with patch.object(check_assets, "read_text", lambda rel: files[rel]):
        check_assets.check_public_copy(errors)
    return errors


def appended(path, text):
    files = dict(CLEAN)
    files[path] = files[path] + text
    return files


def edited(path, before, after):
    files = dict(CLEAN)
    assert before in files[path], (path, before)
    files[path] = files[path].replace(before, after, 1)
    return files


class PublicCopy(unittest.TestCase):
    def assert_blocked(self, files, path, fragment):
        errors = run(files)
        self.assertTrue(any(f"[{path}" in e and fragment in e for e in errors), errors)

    def test_clean_corpus_passes(self):
        self.assertEqual(run(CLEAN), [])

    def test_live_copy_passes(self):
        errors = []
        check_assets.check_public_copy(errors)
        self.assertEqual(errors, [])

    def test_unconditional_privacy_claims_are_blocked(self):
        cases = [
            ("README.md", "\n**0 bytes uploaded** · local\n"),
            ("README.md", "\nNever. PixelPatch runs offline with zero network requests.\n"),
            ("README.md", "\nExport with zero bytes leaving `127.0.0.1`.\n"),
            ("README.md", "\nwithout uploading a single byte\n"),
            ("README.md", "\n[![Zero Upload](badge.svg)](#privacy)\n"),
            ("README.zh-CN.md", "\n**0 字节上传**\n"),
            ("README.zh-CN.md", "\n默认 100% 离线运行，无任何外网请求。\n"),
            ("README.zh-CN.md", "\n启动内嵌零上传浏览器工作台\n"),
            ("site/index.html", "<span>PURE RUST · ZERO PIXEL UPLOADS</span>\n"),
            ("site/index.html", "<h2>Your photos never leave localhost</h2>\n"),
            ("site/app.js", 'const zh = { "hero.eyebrow": "纯 Rust · 零像素上传" };\n'),
            ("site/app.js", 'const zh = { "privacy.title": "你的照片永远停留在 localhost" };\n'),
        ]
        for path, text in cases:
            with self.subTest(path=path, text=text.strip()):
                self.assert_blocked(appended(path, text), path, "unconditional privacy claim")

    def test_issues_only_beside_audit_or_export_pack_is_blocked(self):
        row = ("\n| **Gates** | `audit` & inline `--audit-profile`, `--fail-on warn\\|fail`, "
               "`--gate-before-publish`, `--issues-only` | cards |\n")
        for path in ("README.md", "README.zh-CN.md"):
            with self.subTest(path=path):
                self.assert_blocked(appended(path, row), path, "--issues-only beside audit/export-pack")

    def test_verify_delivery_options_must_stay_exclusive(self):
        self.assert_blocked(
            appended("README.md", "\n| x | `verify-delivery --report a --root b [--issues-only] [--json]` |\n"),
            "README.md", "as combinable")
        self.assert_blocked(
            appended("README.md", "\n```sh\npixelpatch verify-delivery --report a.json --root r --issues-only --json\n```\n"),
            "README.md", "combines --issues-only and --json")
        # Prose that names both options as alternatives is fine.
        self.assertEqual(run(appended("README.md", "\nAdd `--issues-only` or `--json` (not both).\n")), [])

    def test_report_inside_delivered_folder_is_blocked(self):
        self.assert_blocked(
            edited("README.md", "--audit-report ./handoff-report.json", "--audit-report ./handoff-out/delivery.json"),
            "README.md", "written inside the output folder handoff-out")
        self.assert_blocked(
            edited("README.zh-CN.md", "--report ./handoff-report.json --root ./received",
                   "--report ./received/delivery.json --root ./received"),
            "README.zh-CN.md", "reads its report from inside --root ./received")
        self.assert_blocked(
            appended("site/index.html", "<code>pixelpatch verify-delivery --report dist/r.json --root dist</code>\n"),
            "site/index.html", "inside --root dist")

    def test_delivery_folder_shared_with_another_example_is_blocked(self):
        # A second batch into the same folder ships a file the report omits.
        shared = edited("README.md", "-o ./handoff-out", "-o ./dist")
        self.assert_blocked(shared, "README.md", "delivery output folder dist is reused")
        spelled = edited("README.md", "-o ./dist --format", "--output-dir handoff-out --format")
        self.assert_blocked(spelled, "README.md", "delivery output folder handoff-out is reused")

    def test_kb_unit_is_required_in_each_guide(self):
        for path, unit in check_assets.KB_UNIT.items():
            with self.subTest(path=path):
                files = edited(path, unit, "KB")
                self.assert_blocked(files, path, "state the KB unit")


if __name__ == "__main__":
    unittest.main()
