"""Release-mode guide checks, run on in-memory fixtures without Git or network.

PixelPatch releases ship without a pinned preview build. These tests build a
minimal clean release corpus and check that preview-era copy a version bump
would leave behind is rejected.
"""

import shlex
import unittest
from unittest.mock import patch

from scripts import check_assets

VERSION = "9.8.7"
TAG = f"v{VERSION}"
CARGO = f"cargo install --git https://github.com/wnzai/pixelpatch --tag {TAG} --locked"
RELEASE_URL = f"https://github.com/wnzai/pixelpatch/releases/tag/{TAG}"

CLEAN = {
    "README.md": f"""# PixelPatch {TAG}

## Install

```sh
{CARGO}
```

Batch, delivery receipts and `verify-delivery` ship in {TAG}.
Run `pixelpatch --version` to confirm `pixelpatch {VERSION}`.
""",
    "README.zh-CN.md": f"""# PixelPatch {TAG}

## 安装

```sh
{CARGO}
```

{TAG} 包含批处理、交付回执和 `verify-delivery`。
运行 `pixelpatch --version` 应显示 `pixelpatch {VERSION}`。
""",
    "site/index.html": f"""<script type="application/ld+json">
{{"softwareVersion": "{TAG}", "downloadUrl": "{RELEASE_URL}"}}
</script>
<a class="cta" href="{RELEASE_URL}" data-i18n="hero.download">Download {TAG}</a>
""",
    "site/app.js": f"""const copy = {{
  en: {{ "hero.download": "Download {TAG}" }},
  zh: {{ "hero.download": "下载 {TAG}" }},
}};
const cmd = "{CARGO}";
""",
    "web/index.html": f'<span class="version-pill" id="versionPill">{TAG}</span>\n',
}


def run(files):
    errors = []

    def fixture(path):
        return files[path]

    with patch.object(check_assets, "read_text", fixture):
        check_assets.check_install_guides(VERSION, errors)
    return errors


def edited(path, before, after):
    files = dict(CLEAN)
    assert before in files[path], (path, before)
    files[path] = files[path].replace(before, after, 1)
    return files


def appended(path, text):
    files = dict(CLEAN)
    files[path] = files[path] + text
    return files


class ReleaseMode(unittest.TestCase):
    def assert_blocked(self, files, path, fragment):
        errors = run(files)
        self.assertTrue(any(path in e and fragment in e for e in errors), errors)

    def test_clean_release_corpus_passes(self):
        self.assertEqual(run(CLEAN), [])

    def test_repository_has_no_fixed_preview(self):
        # The live guides must already be in release mode.
        for rel in check_assets.GUIDES:
            text = check_assets.read_text(rel)
            self.assertNotIn(check_assets.PREVIEW_HEADINGS[rel], text)
            self.assertIsNone(check_assets.PINNED_COMMIT.search(text), rel)

    def test_preview_headings_and_anchors_are_blocked(self):
        cases = [
            ("README.md", "\n## Try fixed preview features\n\nBuild it.\n", "remove the fixed preview section"),
            ("README.zh-CN.md", "\n## 试用固定预览功能\n\n构建。\n", "remove the fixed preview section"),
            ("README.md", "\nSee [preview](#try-fixed-preview-features).\n", "#try-fixed-preview-features"),
            ("README.zh-CN.md", "\n见[预览](#试用固定预览功能)。\n", "#试用固定预览功能"),
            ("site/index.html", '<a id="heroPreviewLink" href="README.md#try-fixed-preview-features">x</a>\n',
             "heroPreviewLink"),
            ("site/index.html", '<p data-i18n="hero.preview">The fixed preview includes more.</p>\n', "fixed preview"),
            ("site/app.js", 'const zh = { "hero.preview": "固定预览包含更多。" };\n', '"hero.preview"'),
            ("site/app.js", 'link.href = "README.zh-CN.md#试用固定预览功能";\n', "#试用固定预览功能"),
        ]
        for path, text, fragment in cases:
            with self.subTest(path=path, fragment=fragment):
                self.assert_blocked(appended(path, text), path, fragment)

    def test_pinned_sha_and_preview_walkthrough_are_blocked(self):
        sha = "fb46aa3ac531c3dfb7cf41885e61c45253c94a0d"
        cases = [
            ("README.md", f"\n```sh\ngit checkout --detach {sha} &&\n```\n", "pinned commit"),
            ("README.zh-CN.md", f"\n固定在 `{sha}`。\n", "pinned commit"),
            ("README.md", '\n```sh\n"$work/source/target/release/pixelpatch" serve\n```\n', "$work"),
            ("README.zh-CN.md", '\n```sh\n"$next/target/release/pixelpatch" suggest "提亮"\n```\n', "$next"),
            ("site/app.js", f'const preview = "{sha}";\n', "pinned commit"),
        ]
        for path, text, fragment in cases:
            with self.subTest(path=path, fragment=fragment):
                self.assert_blocked(appended(path, text), path, fragment)

    def test_missing_feature_claims_are_blocked(self):
        cases = [
            ("README.md", f"\nThe `{TAG}` release lacks this flag.\n"),
            ("README.md", f"\n`--verify-existing` is absent from {TAG}.\n"),
            ("README.md", "\nThe release does not include the batch ZIP.\n"),
            ("README.md", f"\nThis option is absent from {TAG}.\n"),
            ("README.zh-CN.md", f"\n正式版 `{TAG}` 不含此选项。\n"),
            ("README.zh-CN.md", f"\n{TAG} 不含 `--verify-existing`。\n"),
            ("README.zh-CN.md", "\n正式版没有「下载本批完整 ZIP」。\n"),
            ("site/app.js", 'const zh = { "hero.note": "正式版不含这些未发布功能。" };\n'),
            ("site/index.html", "<p>The release lacks complete batch ZIPs.</p>\n"),
        ]
        for path, text in cases:
            with self.subTest(path=path, text=text.strip()):
                self.assert_blocked(appended(path, text), path, "says a release lacks a feature")

    def test_main_only_claims_are_blocked(self):
        cases = [
            ("README.md", "\nThe fixed preview and current `main` build support `--local-only`.\n"),
            ("README.md", "\nSet `pp` to a binary built from current `main`.\n"),
            ("README.zh-CN.md", "\n当前 `main` 构建支持 `--issues-only`。\n"),
        ]
        for path, text in cases:
            with self.subTest(path=path):
                self.assert_blocked(appended(path, text), path, "describes a feature as main-only")

    def test_mechanical_replacement_leaves_detectable_copy(self):
        # A bare version bump over preview-era copy: tags change, sentences do not.
        stale = (
            f"\n## Try fixed preview features\n\nThe `{TAG}` release and the fixed preview below both report `0.5.1`. "
            f"The release lacks **Download complete batch ZIP**.\n"
        )
        errors = run(appended("README.md", stale))
        for fragment in ("remove the fixed preview section", "says a release lacks a feature",
                         "stale version 0.5.1", "fixed preview"):
            self.assertTrue(any("README.md" in e and fragment in e for e in errors), (fragment, errors))

    def test_bare_old_version_is_blocked_but_current_and_dependencies_pass(self):
        self.assert_blocked(appended("README.md", "\nBoth report `0.5.1`.\n"), "README.md", "stale version 0.5.1")
        self.assert_blocked(appended("web/index.html", "<small>0.5.1</small>\n"), "web/index.html", "stale version")
        self.assertEqual(run(appended("README.md", f"\nShows `{VERSION}`; needs Rust 1.88.0 and Node 20.10.0.\n")), [])

    def test_download_and_install_version_mismatch_is_blocked(self):
        old = "v0.5.1"
        cases = [
            ("site/index.html", f'"downloadUrl": "{RELEASE_URL}"',
             f'"downloadUrl": "https://github.com/wnzai/pixelpatch/releases/tag/{old}"', "downloadUrl"),
            ("site/index.html", f'href="{RELEASE_URL}"',
             f'href="https://github.com/wnzai/pixelpatch/releases/tag/{old}"', f"points at {old}"),
            ("site/index.html", f'"softwareVersion": "{TAG}"', f'"softwareVersion": "{old}"', "softwareVersion"),
            ("site/app.js", f'"hero.download": "下载 {TAG}"', f'"hero.download": "下载 {old}"',
             "bilingual download labels"),
            ("site/app.js", f"--tag {TAG}", f"--tag {old}", "Cargo install command"),
            ("README.zh-CN.md", f"--tag {TAG}", f"--tag {old}", "Cargo install command"),
        ]
        for path, before, after, fragment in cases:
            with self.subTest(path=path, fragment=fragment):
                self.assert_blocked(edited(path, before, after), path, fragment)
        mixed = appended("README.md",
                         f"\nOld archive: https://github.com/wnzai/pixelpatch/releases/download/{old}/a.tar.gz\n")
        self.assert_blocked(mixed, "README.md", f"points at {old}")

    def test_each_language_is_checked_independently(self):
        for path in ("README.md", "README.zh-CN.md"):
            with self.subTest(path=path):
                errors = run(appended(path, "\n## Try fixed preview features\n"))
                other = "README.zh-CN.md" if path == "README.md" else "README.md"
                self.assertTrue(any(path in e for e in errors), errors)
                self.assertFalse(any(f"[{other}" in e for e in errors), errors)


class LiveGuides(unittest.TestCase):
    def test_verification_retry_keeps_nested_albums(self):
        for guide in check_assets.GUIDES:
            with self.subTest(guide=guide):
                lines = check_assets.read_text(guide).splitlines()
                retries = [shlex.split(line) for line in lines
                           if " batch " in line and "--audit-report fresh-report.json" in line]
                self.assertEqual(len(retries), 1)
                self.assertIn("--recursive", retries[0])
                self.assertIn("--verify-existing", retries[0])
                self.assertNotIn("--overwrite", retries[0])
