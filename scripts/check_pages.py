"""Gate Pages on the public release advertised by the current main checkout."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import tomllib
from urllib.request import Request, urlopen

REPO = "wnzai/pixelpatch"
API = f"https://api.github.com/repos/{REPO}/releases"
RELEASES = f"https://github.com/{REPO}/releases"
TARGETS = (
    "aarch64-apple-darwin.tar.gz",
    "x86_64-apple-darwin.tar.gz",
    "x86_64-unknown-linux-gnu.tar.gz",
    "x86_64-pc-windows-msvc.zip",
)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def check_source(expected):
    version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    tag = f"v{version}"
    require(re.fullmatch(r"v\d+\.\d+\.\d+", tag), f"Invalid version {tag}")
    require(not expected or expected == tag, f"Expected {expected}, main advertises {tag}")
    html = Path("site/index.html").read_text()
    js = Path("site/app.js").read_text()
    url = f"{RELEASES}/tag/{tag}"
    require(f'"softwareVersion": "{tag}"' in html and f'"downloadUrl": "{url}"' in html
            and f'href="{url}"' in html and re.search(rf'--tag {re.escape(tag)}[ "]', js),
            f"Site download links or Cargo command disagree with {tag}")
    head = git("rev-parse", "HEAD")
    ref = f"refs/tags/{tag}"
    lines = git("ls-remote", "origin", "refs/heads/main", ref, ref + "^{}").splitlines()
    refs = {name: sha for sha, name in (line.split() for line in lines)}
    require(refs.get("refs/heads/main") == head, "Checkout is no longer current main")
    if ref not in refs:
        return tag, None, None
    commit = refs.get(ref + "^{}", refs[ref])
    git("merge-base", "--is-ancestor", commit, head)
    tagged = tomllib.loads(git("show", f"{commit}:Cargo.toml"))
    require(tagged["package"]["version"] == version, f"{tag} points to a different version")
    return tag, head, commit


def fetch(url):
    request = Request(url, headers={"User-Agent": "PixelPatch-Pages", "Cache-Control": "no-cache"})
    with urlopen(request, timeout=30) as response:
        require(response.status == 200, f"{url} returned {response.status}")
        return response.read()


def verify_release(tag, commit):
    release = json.loads(fetch(f"{API}/tags/{tag}"))
    latest = json.loads(fetch(f"{API}/latest"))
    page = f"{RELEASES}/tag/{tag}"
    for record in (release, latest):
        require(record["tag_name"] == tag and record["id"] == release["id"]
                and not record["draft"] and not record["prerelease"]
                and record["published_at"] and record["html_url"] == page,
                f"{tag} is not the public latest stable release")
    archives = [f"pixelpatch-{tag}-{target}" for target in TARGETS]
    names = ["checksums.txt", *archives, *(name + ".sha256" for name in archives)]
    for record in (latest, release):
        assets = {asset["name"]: asset for asset in record["assets"]}
        for name in names:
            asset = assets.get(name)
            require(asset and asset["state"] == "uploaded" and asset["size"] > 0
                    and asset["browser_download_url"] == f"{RELEASES}/download/{tag}/{name}",
                    f"Missing or incomplete asset {name}")
    fetch(page)
    hashes = {}

    def download(name):
        data = fetch(assets[name]["browser_download_url"])
        require(len(data) == assets[name]["size"], f"Unexpected size for {name}")
        hashes[name] = hashlib.sha256(data).hexdigest()
        return data

    checksums = download("checksums.txt").decode().splitlines()
    require(len(checksums) == len(archives), "Unexpected checksums.txt entry count")
    for name in archives:
        download(name)
        entry = f"{hashes[name]}  {name}"
        require(entry in checksums and download(name + ".sha256").decode().strip() == entry,
                f"Checksum mismatch for {name}")
    snapshot = json.dumps([tag, commit, release["id"], hashes], sort_keys=True)
    return hashlib.sha256(snapshot.encode()).hexdigest()


def run(event, expected, recheck=False, expected_snapshot=None):
    tag, head, commit = check_source(expected)
    if not head:
        if event == "push" and not recheck:
            print(f"Waiting for {tag}. Keeping the current site.")
            return None, None
        raise ValueError(f"Missing tag {tag}")

    # Allow GitHub's public endpoints to catch up after publication.
    attempts = 5 if event == "workflow_dispatch" and not recheck else 1
    for attempt in range(attempts):
        try:
            snapshot = verify_release(tag, commit)
            break
        except (OSError, ValueError, KeyError) as error:
            if attempt + 1 == attempts:
                raise
            print(f"Waiting for {tag}: {error}", flush=True)
            time.sleep(15)
    if recheck:
        require(snapshot == expected_snapshot, "Release assets or tag commit changed since preparation")
        require(check_source(expected) == (tag, head, commit), "Source changed during verification")
    print(f"Verified {tag} ({commit}) on main {head}, snapshot {snapshot}")
    return head, snapshot


if __name__ == "__main__":
    recheck = "--recheck" in sys.argv
    try:
        sha, snapshot = run(os.environ["GITHUB_EVENT_NAME"], os.environ.get("EXPECTED_TAG"),
                            recheck, os.environ.get("EXPECTED_SNAPSHOT"))
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"Pages blocked: {error}")
    if sha and not recheck:
        with open(os.environ["GITHUB_OUTPUT"], "a") as output:
            print(f"sha={sha}", file=output)
            print(f"snapshot={snapshot}", file=output)
