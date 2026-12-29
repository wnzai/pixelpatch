"""Check the pinned preview guides without running shell examples or using Git."""

import shlex
import unittest
from unittest.mock import patch

from scripts import check_assets


class PreviewRevision(unittest.TestCase):
    guides = ("README.md", "README.zh-CN.md")
    old = "b9ae342713e7b10670b255ad4f5e285a08f7e30a"

    def check(self, replacements, edits=None):
        read = check_assets.read_text

        def fixture(path):
            text = read(path)
            if path in replacements:
                return text.replace(check_assets.VERIFIED_PREVIEW_REVISION, replacements[path])
            if edits and path in edits:
                before, after = edits[path]
                self.assertIn(before, text)
                return text.replace(before, after, 1)
            return text

        errors = []
        with patch.object(check_assets, "read_text", fixture):
            check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        return errors

    def test_verified_revision(self):
        self.assertEqual(self.check({}), [])

    def test_verification_retry_keeps_nested_albums(self):
        for guide in self.guides:
            with self.subTest(guide=guide):
                lines = check_assets.read_text(guide).splitlines()
                retries = [shlex.split(line) for line in lines
                           if " batch " in line and "--audit-report fresh-report.json" in line]
                self.assertEqual(len(retries), 1)
                self.assertIn("--recursive", retries[0])
                self.assertIn("--verify-existing", retries[0])
                self.assertNotIn("--overwrite", retries[0])

    def test_reject_old_checkout_instructions(self):
        for guide, anchor in zip(self.guides, ("In the pinned preview above", "在上方固定预览中")):
            with self.subTest(guide=guide):
                stale = "`cargo build --release --locked` and `./target/release/pixelpatch serve --port 0`"
                errors = self.check({}, {guide: (anchor, stale)})
                self.assertIn(f"[{guide}] use only the pinned preview build and server", errors)

    def test_reject_missing_batch_check(self):
        for guide, action in zip(self.guides, ("Run & Audit", "处理并审计")):
            with self.subTest(guide=guide):
                errors = self.check({}, {guide: (action, "")})
                self.assertIn(f"[{guide}] expected a Studio batch check for the complete ZIP", errors)

    def test_reject_second_preview_build(self):
        extra = "\n```sh\ncargo build --release --locked\n```"
        end = "./target/release/pixelpatch serve --port 0\n```"
        for guide in self.guides:
            errors = self.check({}, {guide: (end, end + extra)})
            self.assertIn(f"[{guide}] use only the pinned preview build and server", errors)

    def test_both_guides_reject_unverified_revisions(self):
        for revision in (self.old, "f" * 40):
            with self.subTest(revision=revision):
                errors = self.check(dict.fromkeys(self.guides, revision))
                for guide in self.guides:
                    self.assertTrue(any(guide in e and "verified preview" in e for e in errors), errors)

    def test_local_only_example_rejects_installed_binary_and_missing_check(self):
        binary = '"$next/target/release/pixelpatch"'
        for guide in self.guides:
            for before, after in [(binary, "pixelpatch"), (f"{binary} suggest --help", "pixelpatch suggest --help")]:
                with self.subTest(guide=guide, before=before):
                    errors = self.check({}, {guide: (before, after)})
                    self.assertIn(f"[{guide}] expected an isolated fixed preview build and local-only capability check", errors)
                    self.assertIn("README local-only commands must match across languages", errors)

    def test_either_guide_drifting_is_rejected(self):
        for guide in self.guides:
            with self.subTest(guide=guide):
                errors = self.check({guide: self.old})
                self.assertTrue(any(guide in e and "verified preview" in e for e in errors), errors)
                self.assertIn("README preview commands must match across languages", errors)

class PreviewWebsiteCopy(unittest.TestCase):
    def test_bilingual_hero_preview_stays_in_sync_and_rejects_main_only_copy(self):
        html = check_assets.read_text("site/index.html")
        app = check_assets.read_text("site/app.js")
        self.assertIn("complete batch ZIPs, complete export-pack ZIPs", html)
        self.assertIn("complete batch ZIPs, complete export-pack ZIPs", app)
        self.assertIn("固定预览包含", app)
        self.assertNotIn("仅在 <code>main</code> 提供", app)
        self.assertNotIn("only on <code>main</code>", html)

    def test_site_hero_feature_drift_is_rejected(self):
        read = check_assets.read_text
        def fixture(path):
            text = read(path)
            if path == "site/index.html":
                return text.replace("complete export-pack ZIPs", "missing ZIP", 1)
            return text
        errors = []
        with patch.object(check_assets, "read_text", fixture):
            check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        self.assertTrue(any("Site bilingual hero preview feature list is incomplete" in e for e in errors), errors)

    def test_readme_local_only_main_only_copy_is_rejected(self):
        read = check_assets.read_text
        def fixture(path):
            text = read(path)
            if path == "README.md":
                return text.replace("fixed preview and current `main` build support `--local-only`", "only the current `main` build supports `--local-only`", 1)
            return text
        errors = []
        with patch.object(check_assets, "read_text", fixture):
            check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        self.assertTrue(any("local-only must mention the fixed preview" in e for e in errors), errors)

    def test_reuse_command_is_required_and_positive_declaration_is_checked(self):
        read = check_assets.read_text
        for guide, phrase in (("README.md", "fixed preview and current `main` build support `--local-only`"),
                              ("README.zh-CN.md", "固定预览和当前 `main` 构建支持 `--local-only`")):
            def fixture(path, guide=guide):
                text = read(path)
                if path == guide:
                    return text.replace('"$work/source/target/release/pixelpatch" suggest "提亮" --local-only --json', "", 1)
                return text
            errors = []
            with patch.object(check_assets, "read_text", fixture):
                check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
            self.assertTrue(any(f"[{guide}] expected fixed-preview binary reuse command" in e for e in errors), errors)

    def test_positive_local_only_declaration_must_mention_fixed_preview(self):
        read = check_assets.read_text
        def fixture(path):
            text = read(path)
            if path == "README.md":
                return text.replace("fixed preview and current `main` build support `--local-only`", "Only `main` supports `--local-only`", 1)
            return text
        errors = []
        with patch.object(check_assets, "read_text", fixture):
            check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        self.assertTrue(any("local-only must mention the fixed preview" in e for e in errors), errors)

class PreviewGuideLink(unittest.TestCase):
    def test_fixed_preview_links_are_present_and_language_specific(self):
        errors = []
        check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        self.assertFalse(errors, errors)

    def test_missing_anchor_or_wrong_language_link_is_rejected(self):
        read = check_assets.read_text
        def fixture(path):
            text = read(path)
            if path == "site/index.html":
                return text.replace("README.md#try-fixed-preview-features", "README.md#missing", 1)
            if path == "site/app.js":
                return text.replace("README.zh-CN.md#试用固定预览功能", "README.md#try-fixed-preview-features", 1)
            return text
        errors = []
        with patch.object(check_assets, "read_text", fixture):
            check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        self.assertTrue(any("fixed preview guide link" in error for error in errors), errors)

    def test_exact_heading_drift_is_rejected(self):
        read = check_assets.read_text
        for path, old, new in (("README.md", "## Try fixed preview features", "## Try fixed preview features now"),
                               ("README.zh-CN.md", "## 试用固定预览功能", "## 试用固定预览功能介绍"),
                               ("site/app.js", "README.md#try-fixed-preview-features", "README.zh-CN.md#试用固定预览功能")):
            def fixture(name, path=path, old=old, new=new):
                text = read(name)
                return text.replace(old, new, 1) if name == path else text
            errors = []
            with patch.object(check_assets, "read_text", fixture):
                check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
            self.assertTrue(errors, path)
