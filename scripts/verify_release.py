"""Check a native release executable and its final installer archive without extracting it."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tarfile
import zipfile

# Rust's std::env::consts and the public archive spelling for each native runner.
TARGETS = {
    "aarch64-apple-darwin": ("macos", "aarch64"),
    "x86_64-apple-darwin": ("macos", "x86_64"),
    "x86_64-unknown-linux-gnu": ("linux", "x86_64"),
    "x86_64-pc-windows-msvc": ("windows", "x86_64"),
}
CAPABILITIES = (
    "batch --include-delivery", "batch --issues-only", "verify-delivery",
    "verify-delivery --issues-only", "verify-delivery --reject-extra",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def checked(*args):
    # Check every process independently, including on Windows. Never rely
    # on a later command's exit status or echo arbitrary doctor output.
    result = subprocess.run(args, capture_output=True, timeout=120, check=True)
    return result.stdout.decode("utf-8")


def checkout_commit(tag, event, event_sha):
    def peel(ref):
        return checked("git", "rev-parse", "--verify", f"{ref}^{{commit}}").strip()

    require(event in {"push", "workflow_dispatch", "pull_request"}, f"Unexpected event: {event}")
    head = peel("HEAD")
    require(re.fullmatch(r"[0-9a-f]{40}", head), "Invalid checkout commit")
    if event != "pull_request":
        require(peel(f"refs/tags/{tag}") == head, "Checked-out commit differs from the release tag")
    # Dispatch SHA is the workflow ref, which need not contain the requested tag.
    if event != "workflow_dispatch":
        require(re.fullmatch(r"[0-9a-f]{40}", event_sha) and peel(event_sha) == head,
                "Checked-out commit differs from the triggering revision")
    return head


def verify_binary(binary, tag, target, commit):
    platform, arch = TARGETS[target]
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "Missing checked-out commit")
    require(binary.is_file() and not binary.is_symlink() and os.access(binary, os.X_OK),
            f"Expected executable: {binary}")
    require(checked(binary, "--version").strip() == f"pixelpatch {tag[1:]}", "Wrong short version")
    for command in ("version", "doctor"):
        data = json.loads(checked(binary, command, "--json"))
        require(isinstance(data, dict) and data.get("name") == "pixelpatch"
                and data.get("version") == tag[1:] and data.get("build_commit") == commit
                and data.get("build_tracked_dirty") is False and data.get("os") == platform
                and data.get("arch") == arch, f"Unexpected {command} build identity for {target}")
        caps = data.get("capabilities")
        require(isinstance(caps, list) and all(isinstance(c, str) for c in caps)
                and all(caps.count(c) == 1 for c in CAPABILITIES), f"Invalid {command} capabilities")
        if command == "doctor":
            require(data.get("engine_self_test_ok") is True and "engine_self_test_error" in data
                    and data["engine_self_test_error"] is None,
                    "Doctor engine self-test failed")
            path = data.get("executable")
            require(isinstance(path, str) and Path(path).is_file() and binary.samefile(path),
                    "Doctor reported a different executable")
    for command in ("batch", "verify-delivery"):
        lines = {line.strip() for line in checked(binary, command, "--help").splitlines()}
        for item in CAPABILITIES:
            name, _, flag = item.partition(" ")
            if name == command and flag:
                require(flag in lines, f"Missing standalone {command} option: {flag}")
    with binary.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_archive(dist, tag, target, verified_sha):
    windows = TARGETS[target][0] == "windows"
    stem = f"pixelpatch-{tag}-{target}"
    name = stem + (".zip" if windows else ".tar.gz")
    archive = dist / name
    sidecar = dist / (name + ".sha256")
    require(set(dist.iterdir()) == {archive, sidecar}
            and all(p.is_file() and not p.is_symlink() for p in (archive, sidecar)),
            f"Expected only {name} and its checksum")
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    line = f"{digest}  {name}".encode("ascii")
    require(sidecar.read_bytes() in (line, line + b"\n", line + b"\r\n"), "Wrong SHA-256 sidecar")

    binary = f"{stem}/pixelpatch" + (".exe" if windows else "")
    expected = {binary, *(f"{stem}/{item}" for item in ("README.md", "LICENSE-MIT", "LICENSE-APACHE"))}
    seen = set()

    def member(path, directory):
        if directory:
            require(path in (stem, stem + "/") and stem not in seen, f"Unexpected directory: {path!r}")
            seen.add(stem)
        else:
            require(path in expected and path not in seen, f"Unexpected or duplicate member: {path!r}")
            seen.add(path)

    if windows:
        with zipfile.ZipFile(archive) as package:
            for entry in package.infolist():
                mode = entry.external_attr >> 16
                require(entry.orig_filename == entry.filename and not entry.external_attr & 0x400
                        and stat.S_IFMT(mode) in (0, stat.S_IFDIR if entry.is_dir() else stat.S_IFREG),
                        "Invalid ZIP member type or name")
                member(entry.filename, entry.is_dir())
                if entry.filename == binary:
                    with package.open(entry) as stream:
                        require(hashlib.file_digest(stream, "sha256").hexdigest() == verified_sha,
                                "Packaged executable differs from verified build")
            require(package.testzip() is None, "Corrupt ZIP member")
    else:
        # Keep reading past tar padding so a second archive cannot hide a
        # duplicate. GzipFile checks the footer while tar iterates to EOF.
        with tarfile.open(archive, mode="r:gz", ignore_zeros=True) as package:
            for entry in package:
                require(entry.type in (tarfile.REGTYPE, tarfile.AREGTYPE, tarfile.DIRTYPE),
                        f"Invalid tar member: {entry.name!r}")
                member(entry.name, entry.isdir())
                if entry.name == binary:
                    require(entry.mode & stat.S_IXUSR, "Archive executable lost its execute bit")
                    with package.extractfile(entry) as stream:
                        require(hashlib.file_digest(stream, "sha256").hexdigest() == verified_sha,
                                "Packaged executable differs from verified build")
    require(seen - {stem} == expected, f"Incomplete archive: {name}")
    print(f"Verified {name} archive_sha256={digest} executable_sha256={verified_sha}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=["binary", "archive"])
    parser.add_argument("--tag", required=True)
    parser.add_argument("--target", required=True, choices=TARGETS)
    parser.add_argument("--sha256")
    args = parser.parse_args()
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", args.tag), "Unexpected release tag")
    if args.stage == "binary":
        commit = checkout_commit(args.tag, os.environ["GITHUB_EVENT_NAME"], os.environ["GITHUB_SHA"])
        exe = "pixelpatch.exe" if TARGETS[args.target][0] == "windows" else "pixelpatch"
        binary = Path("target", args.target, "release", exe).absolute()
        digest = verify_binary(binary, args.tag, args.target, commit)
        print(f"Verified {args.tag} {args.target} commit={commit} executable_sha256={digest}")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"sha256={digest}", file=output)
    else:
        require(re.fullmatch(r"[0-9a-f]{64}", args.sha256 or ""), "Missing verified SHA-256")
        verify_archive(Path("dist"), args.tag, args.target, args.sha256)


if __name__ == "__main__":
    main()
