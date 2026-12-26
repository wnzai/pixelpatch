"""Offline fixtures for the Pages workflow. No network or git writes."""

import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import textwrap
import tomllib
import unittest
from unittest.mock import patch

from scripts import check_pages as pages


class PagesGate(unittest.TestCase):
    def setUp(self):
        self.tag = "v" + tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
        self.ref = f"refs/tags/{self.tag}"
        self.refs = f"head refs/heads/main\nobject {self.ref}\ncommit {self.ref}^{{}}"
        self.page = f"{pages.RELEASES}/tag/{self.tag}"
        self.release = dict(id=1, tag_name=self.tag, draft=False, prerelease=False,
                            published_at="2026-01-01", html_url=self.page, assets=[])
        self.latest = self.release.copy()
        self.files = {self.page: b"release page"}
        self.base = f"{pages.RELEASES}/download/{self.tag}/"
        self.names = [f"pixelpatch-{self.tag}-{target}" for target in pages.TARGETS]
        entries = []
        for name in self.names:
            data = name.encode()
            entry = f"{hashlib.sha256(data).hexdigest()}  {name}\n".encode()
            self.add_asset(name, data)
            self.add_asset(name + ".sha256", entry)
            entries.append(entry)
        self.add_asset("checksums.txt", b"".join(entries))
        self.requests = []
        for name, replacement in (("git", self.git), ("fetch", self.fetch)):
            mock = patch.object(pages, name, replacement)
            mock.start()
            self.addCleanup(mock.stop)
        delay = patch.object(pages.time, "sleep")
        delay.start()
        self.addCleanup(delay.stop)

    def add_asset(self, name, data):
        url = self.base + name
        self.files[url] = data
        self.release["assets"].append(dict(name=name, browser_download_url=url,
                                           size=len(data), state="uploaded"))

    def git(self, command, *args):
        if command == "merge-base":
            self.assertEqual(args, ("--is-ancestor", self.refs.splitlines()[-1].split()[0], "head"))
        return {"rev-parse": "head", "ls-remote": self.refs, "merge-base": "",
                "show": Path("Cargo.toml").read_text()}[command]

    def fetch(self, url):
        self.requests.append(url)
        if url == f"{pages.API}/tags/{self.tag}":
            return json.dumps(self.release).encode()
        if url == f"{pages.API}/latest":
            return json.dumps(self.latest).encode()
        if url not in self.files:
            raise OSError("404")
        return self.files[url]

    def test_missing_tag_keeps_current_site(self):
        self.refs = "head refs/heads/main"
        self.assertEqual(pages.run("push", None), (None, None))
        with self.assertRaisesRegex(ValueError, "Missing tag"):
            pages.run("workflow_dispatch", self.tag)
        self.assertEqual(self.requests, [])

    def test_stale_replay_and_wrong_tag(self):
        with self.assertRaisesRegex(ValueError, "Expected"):
            pages.run("workflow_dispatch", "v0.0.1")
        self.refs = self.refs.replace("head refs", "newer refs")
        with self.assertRaisesRegex(ValueError, "current main"):
            pages.run("workflow_dispatch", self.tag, recheck=True)
        self.assertEqual(self.requests, [])

    def test_unpublished_or_not_latest(self):
        for key, value in (("draft", True), ("prerelease", True), ("published_at", None),
                           ("tag_name", "v9.0.0"), ("id", 2)):
            with self.subTest(key=key), patch.dict(self.latest, {key: value}):
                with self.assertRaisesRegex(ValueError, "latest stable"):
                    pages.run("push", None)

    def test_partial_assets(self):
        assets = self.release["assets"]
        for missing in assets:
            with self.subTest(name=missing["name"]), patch.dict(
                    self.release, assets=[asset for asset in assets if asset != missing]):
                with self.assertRaisesRegex(ValueError, "incomplete asset"):
                    pages.run("push", None)
        with patch.dict(assets[0], state="starter"):
            with self.assertRaisesRegex(ValueError, "incomplete asset"):
                pages.run("push", None)

    def test_404_and_manual_retry(self):
        for url in (self.page, self.base + self.names[0], self.base + "checksums.txt"):
            with self.subTest(url=url):
                data = self.files.pop(url)
                with self.assertRaisesRegex(OSError, "404"):
                    pages.run("workflow_dispatch", self.tag)
                self.files[url] = data
                self.assertEqual(pages.run("workflow_dispatch", self.tag)[0], "head")

    def test_release_api_failure(self):
        with patch.object(pages, "fetch", side_effect=OSError("404")):
            with self.assertRaisesRegex(OSError, "404"):
                pages.run("push", None)

    def test_corrupt_archive_or_checksum(self):
        for name in (self.names[0], self.names[1] + ".sha256", "checksums.txt"):
            url = self.base + name
            with self.subTest(name=name), patch.dict(self.files, {url: b"x" + self.files[url][1:]}):
                with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
                    pages.run("push", None)

    def test_success_and_recheck(self):
        for event in ("push", "workflow_dispatch", "workflow_dispatch"):
            self.requests.clear()
            head, snapshot = pages.run(event, self.tag)
            self.assertEqual(head, "head")
            self.assertTrue(set(self.files).issubset(self.requests))
            self.requests.clear()
            self.assertEqual(pages.run(event, self.tag, True, snapshot), (head, snapshot))
            self.assertTrue(set(self.files).issubset(self.requests))
        with self.assertRaisesRegex(ValueError, "changed since preparation"):
            pages.run("push", None, recheck=True)
        self.latest["tag_name"] = "v9.0.0"
        with self.assertRaisesRegex(ValueError, "latest stable"):
            pages.run("workflow_dispatch", self.tag, recheck=True)

    def test_recheck_rejects_changed_downloads(self):
        _, snapshot = pages.run("push", None)
        for name in self.names + [name + ".sha256" for name in self.names] + ["checksums.txt"]:
            url = self.base + name
            with self.subTest(name=name), patch.dict(self.files, {url: b"x" + self.files[url][1:]}):
                with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
                    pages.run("push", None, True, snapshot)
        del self.files[self.page]
        with self.assertRaisesRegex(OSError, "404"):
            pages.run("push", None, True, snapshot)

    def test_recheck_rejects_consistent_replacement(self):
        _, snapshot = pages.run("push", None)
        name = self.names[0]
        url = self.base + name
        data = self.files[url]
        self.files[url] = b"x" + data[1:]
        for path in (url + ".sha256", self.base + "checksums.txt"):
            self.files[path] = self.files[path].replace(
                hashlib.sha256(data).hexdigest().encode(),
                hashlib.sha256(self.files[url]).hexdigest().encode())
        with self.assertRaisesRegex(ValueError, "changed since preparation"):
            pages.run("push", None, True, snapshot)

    def test_recheck_rejects_moved_tag_on_same_version(self):
        _, snapshot = pages.run("push", None)
        self.refs = self.refs.replace("commit ", "other ")
        with self.assertRaisesRegex(ValueError, "changed since preparation"):
            pages.run("push", None, True, snapshot)

    def test_publication_delay(self):
        def delayed(url):
            if not self.requests:
                self.requests.append(url)
                raise OSError("404")
            return self.fetch(url)

        with patch.object(pages, "fetch", delayed):
            self.assertEqual(pages.run("workflow_dispatch", self.tag)[0], "head")
            pages.time.sleep.assert_called_once_with(15)

    def test_git_failure_blocks_deployment(self):
        with patch.object(pages, "git", side_effect=subprocess.CalledProcessError(1, "git")):
            with self.assertRaises(subprocess.CalledProcessError):
                pages.run("push", None)
        self.assertEqual(self.requests, [])


class ReleaseTag(unittest.TestCase):
    def test_actual_bash_step(self):
        workflow = Path(".github/workflows/release.yml").read_text()
        step = workflow.split("name: Determine release tag", 1)[1].split("run: |\n", 1)[1]
        script = textwrap.dedent(step.split("\n\n", 1)[0])
        tag = "v" + tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "output"
            for value in (tag + "-rc1", "v9.9.9", "", tag):
                with self.subTest(tag=value):
                    result = subprocess.run(
                        ["/bin/bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script],
                        env={"TAG": value, "GITHUB_OUTPUT": str(output), "PATH": "/nonexistent"},
                        capture_output=True)
                    if value == tag:
                        self.assertEqual(result.returncode, 0)
                        self.assertEqual(output.read_text(), f"tag={tag}\n")
                    else:
                        self.assertNotEqual(result.returncode, 0)
                        self.assertFalse(output.exists())
