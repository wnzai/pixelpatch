"""Check the pinned preview guides without running shell examples or using Git."""

import unittest
from unittest.mock import patch

from scripts import check_assets


class PreviewRevision(unittest.TestCase):
    guides = ("README.md", "README.zh-CN.md")
    old = "a3ee8bd22a11a82e562ae89c75ed2070e9fac42c"

    def check(self, replacements):
        read = check_assets.read_text

        def fixture(path):
            text = read(path)
            if path in replacements:
                return text.replace(check_assets.VERIFIED_PREVIEW_REVISION, replacements[path])
            return text

        errors = []
        with patch.object(check_assets, "read_text", fixture):
            check_assets.check_install_guides(check_assets.extract_cargo_version(), errors)
        return errors

    def test_verified_revision(self):
        self.assertEqual(self.check({}), [])

    def test_both_guides_reject_unverified_revisions(self):
        for revision in (self.old, "f" * 40):
            with self.subTest(revision=revision):
                errors = self.check(dict.fromkeys(self.guides, revision))
                for guide in self.guides:
                    self.assertTrue(any(guide in e and "verified preview" in e for e in errors), errors)

    def test_either_guide_drifting_is_rejected(self):
        for guide in self.guides:
            with self.subTest(guide=guide):
                errors = self.check({guide: self.old})
                self.assertTrue(any(guide in e and "verified preview" in e for e in errors), errors)
                self.assertIn("README preview commands must match across languages", errors)
