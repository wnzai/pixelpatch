"""Run on native Linux or Windows x86_64 with Python 3 and the official installers."""
import csv
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import signal
import threading
import time
import json
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
from urllib.request import urlopen
import zipfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = sys.platform == "win32"
TARGET = "x86_64-pc-windows-msvc.zip" if WINDOWS else "x86_64-unknown-linux-gnu.tar.gz"
EXE = "pixelpatch.exe" if WINDOWS else "pixelpatch"
OLD, NEW = "v0.4.8", "v0.5.0"
RESUME_RELEASE = "v0.5.1"
DELIVERY_RELEASE = "v0.6.0"
DELIVERY_CAPABILITIES = {"batch --include-delivery", "verify-delivery", "verify-delivery --issues-only"}
STABLE_TAG = r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def run(args, env, cwd, failure=None, *, warn_gate=False, expected_code=0):
    # CreateProcess searches the parent's PATH, even when given a new
    # environment. Resolve against the isolated PATH before launching.
    if args[0] == "pixelpatch":
        resolved = shutil.which(args[0], path=env["PATH"])
        require(resolved, "Missing PixelPatch on the test PATH")
        args = [resolved, *args[1:]]
    result = subprocess.run(args, env=env, cwd=cwd, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=120)
    if warn_gate:
        require(result.returncode == 1 and "triggered --fail-on warn" in result.stderr,
                f"Expected the warning gate to exit 1, got {result}")
        print(f"Batch exit {result.returncode}: {result.stderr.strip()}")
    elif failure:
        require(result.returncode != 0 and failure in result.stderr,
                f"Expected {failure}, got {result}")
    elif result.returncode != expected_code:
        raise RuntimeError(f"{args} exited {result.returncode}, expected {expected_code}: "
                           f"{result.stdout}\n{result.stderr}")
    return result.stdout


def reference(tag, work):
    asset = f"pixelpatch-{tag}-{TARGET}"
    base = f"https://github.com/wnzai/pixelpatch/releases/download/{tag}/"
    archive = work / asset
    for name in ("checksums.txt", asset, asset + ".sha256"):
        with urlopen(base + name, timeout=60) as response:
            (work / name).write_bytes(response.read())
    digest = sha(archive.read_bytes())
    manifest = (work / "checksums.txt").read_text().splitlines()
    require([line.split() for line in manifest if line.split()[-1] == asset] == [[digest, asset]],
            f"Manifest mismatch for {asset}")
    require((work / (asset + ".sha256")).read_text().split() == [digest, asset],
            f"Sidecar mismatch for {asset}")
    member = f"{asset.rsplit('.zip' if WINDOWS else '.tar.gz', 1)[0]}/{EXE}"
    if WINDOWS:
        with zipfile.ZipFile(archive) as package:
            binary = package.read(member)
    else:
        with tarfile.open(archive) as package:
            binary = package.extractfile(member).read()
    print(f"{asset} archive SHA-256 {digest}, executable SHA-256 {sha(binary)}")
    return archive, digest, sha(binary)


def install(tag, destination, work, expected, bad_checksum=False):
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIXELPATCH_")}
    env["PATH"] = str(destination) + os.pathsep + env["PATH"]
    archive, digest, binary_hash = expected
    failure = "SHA-256 verification failed" if bad_checksum else None
    if WINDOWS:
        args = ["pwsh", "-NoProfile", "-NonInteractive", "-File", str(ROOT / "install.ps1"),
                "-InstallDir", str(destination), "-NoModifyPath"]
        if tag:
            args.extend(["-Version", tag])
        if bad_checksum:
            # Replace only the checksum response in this negative test.
            script = work / "bad-checksum.ps1"
            script.write_text("""param($Installer, $Destination, $Tag)
function Invoke-WebRequest($Uri, $OutFile) {
    if ($Uri.EndsWith('.sha256')) {
        Set-Content -Path $OutFile -Value ('0' * 64) -Encoding ascii
    } else {
        Microsoft.PowerShell.Utility\\Invoke-WebRequest -Uri $Uri -OutFile $OutFile
    }
}
& $Installer -Version $Tag -InstallDir $Destination -NoModifyPath
""")
            args[4:] = [str(script), str(ROOT / "install.ps1"), str(destination), tag]
    else:
        env["PIXELPATCH_INSTALL_DIR"] = str(destination)
        if tag:
            env["PIXELPATCH_VERSION"] = tag
        args = ["sh", str(ROOT / "install.sh")]
        if bad_checksum:
            bad = work / "bad.sha256"
            bad.write_text("0" * 64)
            env.update(PIXELPATCH_LOCAL_ARCHIVE=str(archive), PIXELPATCH_LOCAL_SHA256=str(bad))
    log = run(args, env, work, failure)
    if not bad_checksum:
        require(f"SHA-256 verified: {digest}" in log, f"Missing verification: {log}")
        require(sha((destination / EXE).read_bytes()) == binary_hash, "Installed binary mismatch")
        print(log.strip())
    return env


def check_cli(tag, destination, env, work):
    path = destination / EXE
    resolved = shutil.which("pixelpatch", path=env["PATH"])
    require(resolved and path.samefile(resolved), f"Unexpected command path: {resolved}")
    version = run(["pixelpatch", "--version"], env, work).strip()
    require(version == f"pixelpatch {tag[1:]}", version)
    doctor = json.loads(run(["pixelpatch", "doctor", "--json"], env, work))
    require(doctor["version"] == tag[1:] and doctor["arch"] == "x86_64"
            and doctor["os"] == ("windows" if WINDOWS else "linux")
            and path.samefile(doctor["executable"]) and doctor["executable_in_path"]
            and doctor["engine_self_test_ok"] and doctor["localhost_bind_ok"],
            f"Unexpected doctor result: {doctor}")
    print(f"{version} {doctor['executable']} doctor engine, PATH and loopback OK")
    return doctor


def process_images(work, env, label, originals):
    output = work / label
    output.mkdir()
    results = {}
    for name, original in originals.items():
        source = work / name
        dest = output / name
        report = json.loads(run(["pixelpatch", "apply", "-i", source, "-o", dest,
                                 "--recipe", "saved.json", "--json"], env, work))
        digest = sha(dest.read_bytes())
        require(report["applied_operations"] and not report["comparison"]["identical_pixels"]
                and report["after"]["bytes"] == dest.stat().st_size and digest != original,
                f"Unexpected output for {name}: {report}")
        results[name] = digest
        print(f"{label} {name} original {original} output {digest}")
    require({name: sha((work / name).read_bytes()) for name in originals} == originals,
            "An original image changed")
    return results


def latest_tag():
    # Resolve the public redirect independently of the installer's API lookup.
    with urlopen("https://github.com/wnzai/pixelpatch/releases/latest", timeout=60) as response:
        latest = response.url.removeprefix("https://github.com/wnzai/pixelpatch/releases/tag/")
    require(re.fullmatch(r"v\d+\.\d+\.\d+", latest), f"Unexpected release tag: {latest}")
    return latest


def growth_inputs(work):
    # Same unfiltered RGB pattern as tests/batch_resume.rs. The source is
    # highly compressible, but the edited PNG grows without upscaling.
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    source = work / "src"
    source.mkdir()
    header = struct.pack(">IIBBBBB", 640, 480, 8, 2, 0, 0, 0)
    for i in range(2):
        pixels = b"".join(
            b"\0" + bytes((x * 7 + y * 5 + i + c * 62) % 256 for x in range(640) for c in range(3))
            for y in range(480)
        )
        png = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
               + chunk(b"IDAT", zlib.compress(pixels, 9)) + chunk(b"IEND", b""))
        (source / f"00{i}.png").write_bytes(png)


def file_snapshot(paths):
    records = {}
    for path in paths:
        stat = path.stat()
        records[path] = (stat.st_dev, stat.st_ino, stat.st_mtime_ns, sha(path.read_bytes()))
    return records


def check_unchanged(records):
    for path, expected in records.items():
        actual = file_snapshot([path])[path]
        require(actual == expected, f"Changed {path} (device, inode, mtime_ns, SHA-256): "
                f"{expected} -> {actual}")


def checked_batch(result, names, written, skipped):
    count = len(names)
    require((result["total_files"], result["succeeded"], result["skipped"], result["failed"])
            == (count, written, skipped, 0), f"Unexpected batch counts: {result}")
    expected = {(f"src/{name}", f"out/{name}") for name in names}
    pairs = [(item["input"], item["output"]) for item in result["items"]]
    require(len(pairs) == count and set(pairs) == expected, f"Unexpected batch paths: {pairs}")
    for item in result["items"]:
        require(item["ok"] is bool(written) and item.get("skipped", False) is bool(skipped),
                f"Unexpected item result: {item}")

    audit = result["audit"]
    require(audit["overall_status"] == "warn" and audit["warned"] == count
            and audit["total_items"] == count and audit["passed"] == audit["failed"] == 0,
            f"Unexpected audit: {audit}")
    filenames = [item["filename"] for item in audit["items"]]
    require(len(filenames) == count and set(filenames) == names, f"Unexpected audit paths: {filenames}")
    for item in audit["items"]:
        name = item["filename"]
        require(item["id"] == item["label"] == name and item["status"] == "warn"
                and item["upscale_ratio"] == 1.0, f"Unexpected audit item: {item}")
        growth = [f for f in item["findings"] if f["code"] == "size_growth"]
        require(growth and all(f["severity"] == "warn" for f in growth),
                f"Expected size_growth severity warn for {name}: {growth}")
    # Compare the complete audit by filename, independently of traversal order.
    return {**audit, "items": {item["filename"]: item for item in audit["items"]}}


def linux_resume(work, destination, env):
    print(f"Fixed Linux batch resume regression: {NEW} -> {RESUME_RELEASE}")
    growth_inputs(work)
    names = {"000.png", "001.png"}
    args = ["pixelpatch", "batch", "-i", "src", "-o", "out", "--brightness", "0.1",
            "--json", "--fail-on", "warn"]

    def batch(tag, written, skipped):
        result = json.loads(run(args, env, work, warn_gate=True))
        audit = checked_batch(result, names, written, skipped)
        for name in sorted(names):
            print(f"{tag} written={written} skipped={skipped} {name} size_growth warn")
        return audit

    sources = [work / "src" / name for name in sorted(names)]
    originals = file_snapshot(sources)
    first = batch(NEW, 2, 0)
    check_unchanged(originals)
    outputs = [work / "out" / source.name for source in sources]
    published = file_snapshot(outputs)
    for source, output in zip(sources, outputs):
        require(output.stat().st_size > max(65536, 2 * source.stat().st_size), "Missing growth fixture")
        print(f"{source.name} {source.stat().st_size} -> {output.stat().st_size} bytes, "
              f"SHA-256 {published[output][3]}")

    release = reference(RESUME_RELEASE, work)
    env = install(RESUME_RELEASE, destination, work, release)
    check_cli(RESUME_RELEASE, destination, env, work)
    require(batch(RESUME_RELEASE, 0, 2) == first, "Skipped audit differs from the original audit")
    check_unchanged(originals)
    check_unchanged(published)
    print("Skipped audit matched the first run; original and output device, inode, mtime_ns and SHA-256 unchanged")

    latest = latest_tag()
    print(f"Independent Linux latest install: {latest}")
    expected = release if latest == RESUME_RELEASE else reference(latest, work)
    latest_bin = work / "latest bin"
    env = install(None, latest_bin, work, expected)
    check_cli(latest, latest_bin, env, work)


def check_delivery(report, result, outputs, *, fresh=False):
    require(result["audit"] == report, "Published report differs from JSON audit")
    count = len(outputs)
    require((result["total_files"], result["succeeded"], result["skipped"], result["failed"])
            == ((count, count, 0, 0) if fresh else (count, 0, count, 0)), "Unexpected batch outcomes")
    written = count if fresh else 0
    require(report["delivery_counts"] == dict(verified=count - written, written=written, kept_unverified=0,
                                               not_written=0), "Unexpected delivery counts")
    items = report["items"]
    require(len(items) == count and {row["output_relative_path"] for row in items} == set(outputs),
            "Missing or duplicate delivery paths")
    for row in items:
        name = row["output_relative_path"]
        require(row["delivery"] == ("written" if fresh else "verified") and row["sha256"] == outputs[name],
                f"Incorrect delivery evidence for {name}")


def release_expectations():
    tag = os.environ.get("PIXELPATCH_EXPECTED_TAG", "")
    commit = os.environ.get("PIXELPATCH_EXPECTED_COMMIT", "")
    if not tag and not commit:
        return None
    require(tag and commit, "Supply expected_tag and expected_commit together")
    require(re.fullmatch(STABLE_TAG, tag),
            "expected_tag must be a stable vMAJOR.MINOR.PATCH tag")
    require(re.fullmatch(r"[0-9a-fA-F]{40}", commit), "expected_commit must be a full Git SHA")
    require(tuple(map(int, tag[1:].split("."))) >= (0, 6, 0),
            "expected_tag must be a delivery-capable release after v0.5.1")
    return tag, commit.lower()


def metadata_deadlines(work, destination, command, env, latest, package):
    """Use real HTTP stacks with a connected peer that withholds the response."""
    archive, digest, binary = package
    state = {"mode": "cancel"}
    connected = threading.Event()
    release = threading.Event()
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            requests.append(self.path)
            if self.path == "/api" or (self.path == "/latest" and state["mode"] == "both"):
                # First hang after successful headers, then before any response.
                if self.path == "/api":
                    self.send_response(200)
                    self.send_header("Content-Length", "128")
                    self.end_headers()
                connected.set()
                release.wait(60)
                return
            if self.path == "/latest":
                self.send_response(302)
                self.send_header("Location", f"https://github.com/wnzai/pixelpatch/releases/tag/{latest}")
                self.end_headers()
                return
            if self.path == "/files/" + archive.name:
                # A metadata deadline accidentally applied to the archive must fail this test.
                time.sleep(11)
                data = archive.read_bytes()
            elif self.path == "/files/" + archive.name + ".sha256":
                data = Path(str(archive) + ".sha256").read_bytes()
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        endpoint = f"http://127.0.0.1:{server.server_port}"
        script = ROOT / ("install.ps1" if WINDOWS else "install.sh")
        source = script.read_text()
        # Change transport addresses only. Keep the real limits, tag checks and SHA verification.
        if WINDOWS:
            source = source.replace("https://api.github.com/repos/$Repo/releases/latest", endpoint + "/api")
            source = source.replace('"$Releases/latest"', '"' + endpoint + '/latest"')
            source = source.replace("https://github.com/$Repo/releases/download/$Tag", endpoint + "/files")
            source = source.replace("Invoke-WebRequest -Uri", "Invoke-WebRequest -UseBasicParsing -Uri")
            # Dot-source like the documented pipeline so a leaked preference is visible.
            wrapper = work / "captured download.ps1"
            wrapper.write_text(r"""param($Installer, $Destination)
$ProgressPreference = 'Continue'
try {
    . $Installer -InstallDir $Destination -NoModifyPath
} finally {
    if ($ProgressPreference -ne 'Continue') { throw 'Download progress preference leaked' }
    Write-Host "Caller progress restored: $ProgressPreference"
}
""")
            args = [command[0], "-NoProfile", "-NonInteractive", "-File", str(wrapper),
                    str(work / "delay.ps1"), str(destination)]
        else:
            source = source.replace("https://api.github.com/repos/${REPO}/releases/latest", endpoint + "/api")
            source = source.replace('"$releases/latest"', '"' + endpoint + '/latest"')
            source = source.replace("https://github.com/${REPO}/releases/download/${version}", endpoint + "/files")
            args = ["sh", str(work / "delay.sh")]
        (work / ("delay.ps1" if WINDOWS else "delay.sh")).write_text(source)
        scratch = work / "metadata temp"
        scratch.mkdir(exist_ok=True)
        isolated = dict(env, TMPDIR=str(scratch), TMP=str(scratch), TEMP=str(scratch),
                        NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        if not WINDOWS:
            isolated["PATH"] = isolated["PATH"].split(os.pathsep, 1)[1]
        target = destination / EXE
        before = file_snapshot([target])
        with subprocess.Popen(args, env=isolated, cwd=work, start_new_session=not WINDOWS,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
            try:
                require(connected.wait(15), "Cancellation probe never reached loopback API")
            finally:
                if process.poll() is None:
                    if WINDOWS:
                        process.terminate()
                    else:
                        os.killpg(process.pid, signal.SIGTERM)
                process.communicate(timeout=15)
            require(process.returncode != 0, "Cancelled installation succeeded")
        check_unchanged(before)
        require(not list(scratch.iterdir()), "Cancelled metadata lookup leaked staging files")
        for mode in ("both", "recover"):
            state["mode"] = mode
            requests.clear()
            start = time.monotonic()
            result = subprocess.run(args, env=isolated, cwd=work, capture_output=True, text=True,
                                    encoding="utf-8", errors="replace", timeout=45)
            elapsed = time.monotonic() - start
            if WINDOWS:
                require("Caller progress restored: Continue" in result.stdout,
                        f"Caller preference check failed: {result}")
            require(requests[:2] == ["/api", "/latest"], f"Unexpected metadata sequence: {requests}")
            if mode == "both":
                require(result.returncode and "Cannot resolve a stable release" in result.stderr
                        and len(requests) == 2 and 18 <= elapsed < 36, f"Unbounded lookup: {elapsed}, {result}")
                check_unchanged(before)
            else:
                require(result.returncode == 0 and f"SHA-256 verified: {digest}" in result.stdout
                        and sha(target.read_bytes()) == binary and 20 <= elapsed < 44,
                        f"Failed bounded recovery: {elapsed}, {result}")
            require(not list(scratch.iterdir()), f"Metadata lookup leaked staging files: {list(scratch.iterdir())}")
            print(f"{command[0]} loopback {mode}: {elapsed:.2f}s, exit {result.returncode}, staging clean")
    finally:
        release.set()
        server.shutdown()
        server.server_close()
        thread.join()


def redirect_upgrade(work, previous, latest, package):
    """Replay metadata faults against real released archives without changing user PATH."""
    destination = work / "redirect upgrade bin"
    archive, digest, binary = package
    base = "https://github.com/wnzai/pixelpatch/releases"
    good = f"{base}/tag/{latest}"
    if WINDOWS:
        # The deadline test exercises the real HTTP client against loopback.
        # Here replace only metadata transport for the redirect validation matrix.
        source = (ROOT / "install.ps1").read_text()
        fixture = work / "redirect fixture.ps1"
        fixture.write_text(source.replace("function Get-ReleaseMetadata(", "function UnusedMetadata("))
        driver = work / "redirect driver.ps1"
        driver.write_text(r"""param($Installer, $Destination)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'Continue'
Write-Host "Host $($PSVersionTable.PSVersion), SHA-256 via $((Get-Command Get-FileHash).Source)"
function Get-ReleaseMetadata($Url, [switch]$HeadersOnly) {
    if ($HeadersOnly) {
        if ($Url -cne "$env:PP_BASE/latest") { throw 'Unexpected latest URL' }
        return @{StatusCode=[int]$env:PP_CODE; Location=$env:PP_LOCATION}
    }
    if ($env:PP_API -eq 'ok') { return @{tag_name=$env:PP_TAG} }
    if ($env:PP_API -eq 'invalid') { return @{tag_name='v1.0.0-rc1'} }
    throw 'Simulated API 403'
}
function Invoke-WebRequest($Uri, $OutFile) {
    if ($ProgressPreference -ne 'SilentlyContinue') { throw 'Download progress not scoped' }
    $url = "$env:PP_BASE/download/$env:PP_TAG/" + [IO.Path]::GetFileName($env:PP_ARCHIVE)
    if ($Uri -ceq $url) { Copy-Item -LiteralPath $env:PP_ARCHIVE -Destination $OutFile }
    elseif ($Uri -ceq "$url.sha256") {
        if ($env:PP_BAD -eq 'yes') { Set-Content $OutFile ('0' * 64) -Encoding ascii }
        else { Copy-Item -LiteralPath "$env:PP_ARCHIVE.sha256" -Destination $OutFile }
    } else { throw "Unexpected asset URL: $Uri" }
}
try {
    . $Installer -InstallDir $Destination -NoModifyPath
} finally {
    if ($ProgressPreference -ne 'Continue') { throw 'Caller progress preference changed' }
}
""")
        commands = [[shell, "-NoProfile", "-NonInteractive", "-File", str(driver),
                     str(fixture), str(destination)] for shell in ("powershell.exe", "pwsh")]
    else:
        tools = work / "redirect tools"
        tools.mkdir()
        curl = tools / "curl"
        curl.write_text(r"""#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
  case "$1" in
    -D) headers=$2; shift ;;
    -o) output=$2; shift ;;
    -w) shift ;;
    -L|*SL) follow=yes ;;
    https://*) url=$1 ;;
  esac
  shift
done
asset="$PP_BASE/download/$PP_TAG/${PP_ARCHIVE##*/}"
case "$url" in
  https://api.github.com/repos/wnzai/pixelpatch/releases/latest)
    case "$PP_API" in
      ok) printf '{"tag_name":"%s"}' "$PP_TAG" > "$output"; printf 200 ;;
      invalid) printf '{"tag_name":"v1.0.0-rc1"}' > "$output"; printf 200 ;;
      *) exit 22 ;;
    esac ;;
  "$PP_BASE/latest")
    [ -z "${follow:-}" ] || exit 3
    printf 'HTTP/2 %s\r\nLocation: %s\r\n\r\n' "$PP_CODE" "$PP_LOCATION" > "$headers"
    printf '%s' "$PP_CODE" ;;
  "$asset") cp "$PP_ARCHIVE" "$output" ;;
  "$asset.sha256")
    if [ "$PP_BAD" = yes ]; then printf '%064d' 0 > "$output"
    else cp "$PP_ARCHIVE.sha256" "$output"; fi ;;
  *) exit 4 ;;
esac
""")
        curl.chmod(0o755)
        commands = [["sh", str(ROOT / "install.sh")]]
    for command in commands:
        # Each host starts with the pinned old binary and its own pristine environment.
        env = install(RESUME_RELEASE, destination, work, previous)
        check_cli(RESUME_RELEASE, destination, env, work)
        env.pop("PIXELPATCH_VERSION", None)
        env.update(PP_ARCHIVE=str(archive), PP_BASE=base, PP_TAG=latest, PP_API="403")
        if WINDOWS:
            # The Actions parent runs pwsh. Windows PowerShell 5.1 needs its own
            # Microsoft.PowerShell.Utility module for the real Get-FileHash.
            env["PSMODULEPATH"] = str(Path(shutil.which(command[0])).parent / "Modules")
        else:
            env["PATH"] = str(tools) + os.pathsep + env["PATH"]
        for code, location in [(503, good), (200, good), (302, ""), (302, good + "-rc1"),
                               (302, good + "?download"), (302, good.replace("https:", "http:")),
                               (302, good.replace("github.com", "github.com.invalid")),
                               (302, good.replace("wnzai/", "other/")), (302, good + "/extra")]:
            env.update(PP_CODE=str(code), PP_LOCATION=location, PP_BAD="no")
            run(command, env, work, "Cannot resolve a stable release")
            require(sha((destination / EXE).read_bytes()) == previous[2], "Resolution replaced old CLI")
        # A healthy API must go directly to the asset even if the public page fails.
        env.update(PP_API="ok", PP_CODE="503", PP_LOCATION=good, PP_BAD="yes")
        run(command, env, work, "SHA-256 verification failed")
        env.update(PP_API="invalid", PP_CODE="302", PP_LOCATION=good, PP_BAD="yes")
        run(command, env, work, "SHA-256 verification failed")
        require(sha((destination / EXE).read_bytes()) == previous[2], "Bad SHA replaced old CLI")
        check_cli(RESUME_RELEASE, destination, env, work)
        metadata_deadlines(work, destination, command, env, latest, package)
        check_cli(latest, destination, env, work)
        install(RESUME_RELEASE, destination, work, previous)
        check_cli(RESUME_RELEASE, destination, env, work)
        env.update(PP_API="403", PP_BAD="no")
        log = run(command, env, work)
        require(f"SHA-256 verified: {digest}" in log and sha((destination / EXE).read_bytes()) == binary,
                "Redirect upgrade did not install the verified public binary")
        check_cli(latest, destination, env, work)
        print(log.strip())
        print(f"{command[0]} simulated API 403, verified redirect upgrade {RESUME_RELEASE} -> {latest}")


def strict_upgrade_required(tag):
    require(re.fullmatch(STABLE_TAG, tag),
            f"Unexpected stable release: {tag}")
    version = tuple(map(int, tag[1:].split(".")))
    baseline = tuple(map(int, DELIVERY_RELEASE[1:].split(".")))
    require(version >= baseline, f"Expected a delivery-capable latest, got {tag}")
    return version > baseline


def strict_upgrade(work, destination, latest, package, expected, protected, outputs):
    """Preserve a report actually written by the first delivery-capable release."""
    print(f"Strict public upgrade: {DELIVERY_RELEASE} -> {latest}")
    binary = destination / EXE
    previous = reference(DELIVERY_RELEASE, work)
    env = install(DELIVERY_RELEASE, destination, work, previous)
    check_cli(DELIVERY_RELEASE, destination, env, work)
    published = work / "strict published"
    report = work / "strict delivery.json"
    sheet = work / "strict sheet.png"
    batch = json.loads(run([binary, "batch", "-i", "delivery album", "-o", published,
                            "--recipe", "saved.json", "--include-delivery", "--audit-report", report,
                            "--contact-sheet", sheet, "--json"], env, work))
    check_delivery(json.loads(report.read_bytes()), batch, outputs, fresh=True)
    protected.update(file_snapshot([report, sheet, *(published / name for name in outputs)]))
    check_unchanged(protected)

    env = install(None, destination, work, package)
    doctor = check_cli(latest, destination, env, work)
    version = json.loads(run([binary, "version", "--json"], env, work))
    require(doctor.get("path_same_file") is True, "Another executable is first on PATH")
    commit = version.get("build_commit")
    require(isinstance(commit, str) and re.fullmatch(r"[a-f0-9]{40}", commit)
            and (not expected or (latest, commit) == expected), f"Unexpected installed release: {version}")
    flag = "verify-delivery --reject-extra"
    for name, data in (("version", version), ("doctor", doctor)):
        caps = data.get("capabilities")
        require(data.get("version") == latest[1:] and isinstance(caps, list)
                and all(isinstance(item, str) for item in caps) and caps.count(flag) == 1
                and DELIVERY_CAPABILITIES.issubset(caps),
                f"Invalid {name} diagnostics for {binary}: {data}")
        require(data.get("build_commit") == commit,
                f"Unexpected {name} build_commit for {binary}: {data}")
    require(version["capabilities"] == doctor["capabilities"], "Inconsistent installed capabilities")
    check_unchanged(protected)
    print(f"Strict candidate {binary} tag={latest} build_commit={commit}: version and doctor declare {flag}")

    extra = published / "smoke-unlisted.txt"

    def verify(strict, unlisted=False):
        args = [binary, "verify-delivery", "--report", report, "--root", published, "--json"]
        if strict:
            args.append("--reject-extra")
        code = int(strict and unlisted)
        data = json.loads(run(args, env, work, expected_code=code))
        counts = dict(matched=len(outputs), mismatched=0, missing=0, unreadable=0,
                      unsafe_path=0, no_basis=0, not_written=0)
        require(data.get("all_matched") is (code == 0) and data.get("total_items") == len(outputs)
                and data.get("counts") == counts
                and len(data.get("items", [])) == len(outputs)
                and {item["output_relative_path"]: item["actual_sha256"] for item in data["items"]} == outputs
                and all(item["status"] == "match" and item["expected_sha256"] == item["actual_sha256"]
                        for item in data["items"]), f"Unexpected listed-file verification: {data}")
        if strict:
            issues = [dict(relative_path=extra.name, status="extra_file")] if unlisted else []
            scan = data.get("directory_check")
            require(isinstance(scan, dict) and type(scan.get("extra_files")) is int
                    and type(scan.get("unchecked")) is int
                    and scan == dict(extra_files=len(issues), unchecked=0, issues=issues),
                    f"Unexpected directory check: {data}")
        else:
            require("directory_check" not in data, f"Default verification scanned extra files: {data}")
        check_unchanged(protected)
        print(f"{binary} strict={strict} unlisted={unlisted} exit={code} matched={len(outputs)}")

    verify(True)
    with extra.open("xb") as handle:
        handle.write(b"not in the delivery report")
    try:
        sentinel = file_snapshot([extra])
        verify(False, True)
        check_unchanged(sentinel)
        verify(True, True)
        check_unchanged(sentinel)
    finally:
        extra.unlink()
    verify(True)
    print(f"{DELIVERY_RELEASE} -> {latest}: strict verification recovered, old delivery unchanged")


def latest_upgrade(work, destination, originals):
    expected = release_expectations()
    latest = latest_tag()
    if expected:
        print(f"Release check: expected_tag={expected[0]} expected_commit={expected[1]} public_latest={latest}")
        require(latest == expected[0], f"Public latest {latest} differs from expected {expected[0]}")
    elif latest == RESUME_RELEASE:
        print(f"SKIP in-place delivery upgrade: public latest is still {latest}")
        return
    strict = strict_upgrade_required(latest)
    require({name: sha((work / name).read_bytes()) for name in originals} == originals,
            "Original images changed before delivery upgrade")
    print(f"In-place public upgrade: {RESUME_RELEASE} -> {latest}")
    previous = reference(RESUME_RELEASE, work)
    package = reference(latest, work)
    env = install(RESUME_RELEASE, destination, work, previous)
    check_cli(RESUME_RELEASE, destination, env, work)
    album = work / "delivery album"
    album.mkdir()
    for name in originals:
        shutil.copyfile(work / name, album / name)
    args = ["pixelpatch", "batch", "-i", album.name, "-o", "published",
            "--recipe", "saved.json", "--json"]
    protected = file_snapshot([work / "saved.json", *(work / name for name in originals),
                               *(album / name for name in originals)])
    first = json.loads(run([*args, "--audit-report", "prior.json", "--contact-sheet", "prior.png"],
                           env, work))
    require(first["succeeded"] == len(originals) and first["failed"] == 0, "Old batch failed")
    check_unchanged(protected)
    protected.update(file_snapshot([work / "prior.json", work / "prior.png",
                                    *(work / "published" / name for name in originals)]))
    outputs = {name: protected[work / "published" / name][3] for name in originals}
    for path, record in protected.items():
        print(f"Before upgrade {path.relative_to(work)}: SHA-256 {record[3]}")

    env = install(None, destination, work, package)
    check_cli(latest, destination, env, work)
    version = json.loads(run(["pixelpatch", "version", "--json"], env, work))
    print(f"Installed {destination / EXE}: version={version.get('version')} "
          f"build_commit={version.get('build_commit')}")
    if expected:
        require(version.get("build_commit") == expected[1], "Installed build_commit differs from expected_commit")
    require(version["version"] == latest[1:] and DELIVERY_CAPABILITIES.issubset(version["capabilities"]),
            f"Unexpected delivery capabilities: {version}")
    require(process_images(work, env, "replayed", originals) == outputs, "Old recipe replay changed")
    result = json.loads(run([*args, "--verify-existing", "--include-delivery",
                             "--audit-report", "delivery.json"], env, work))
    report = json.loads((work / "delivery.json").read_bytes())
    check_delivery(report, result, outputs)
    protected.update(file_snapshot([work / "delivery.json"]))
    summary = run(["pixelpatch", "verify-delivery", "--report", "delivery.json",
                   "--root", "published", "--issues-only"], env, work)
    check_unchanged(protected)
    print(summary.strip())
    redirect_upgrade(work, previous, latest, package)
    if strict:
        strict_upgrade(work, work / "strict delivery bin", latest, package, expected, protected, outputs)
    else:
        print(f"SKIP strict delivery upgrade: public latest is still {DELIVERY_RELEASE}")
    check_unchanged(protected)
    if expected:
        print(f"PASS public in-place upgrade tag={latest} build_commit={expected[1]}")
    print(f"{RESUME_RELEASE} -> {latest}: {len(outputs)} verified, recipe, images and attachments unchanged")


def require_hosted_windows():
    require(os.environ.get("GITHUB_ACTIONS") == "true"
            and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("RUNNER_OS") == "Windows"
            and os.environ.get("RUNNER_ARCH") == "X64", "Requires a hosted Windows x64 runner")


def check_semicolon_examples(shell, env, work, binary, log):
    """Run only the three exact, validated examples in a disposable runner."""
    quoted = "& '" + str(binary.resolve()).replace("'", "''") + "'"
    examples = [line.strip() for line in log.splitlines() if line.startswith("  & ")]
    require(examples == [quoted + " --version", quoted + " doctor", quoted + " serve --port 7860"],
            f"Missing or invalid direct invocation: {examples}")
    # Keep the native server in our job so cleanup affects only this process tree.
    output = run(shell + ["-Command", """
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
""" + "\n".join(examples[:2]) + """
if ($LASTEXITCODE -ne 0) { throw 'Direct doctor failed' }
$job = Start-Job -ScriptBlock { """ + examples[2] + """ }
try {
    $url = 'http://127.0.0.1:7860'
    $until = [DateTime]::UtcNow.AddSeconds(15)
    while (-not ((Receive-Job $job -Keep) -like "*$url*")) {
        if ($job.State -in 'Failed','Stopped','Completed' -or [DateTime]::UtcNow -gt $until) { throw 'Server failed to start' }
        Start-Sleep -Milliseconds 100
    }
    $sample = Invoke-WebRequest -UseBasicParsing -Uri "$url/api/sample" -TimeoutSec 5
    if ($sample.StatusCode -ne 200 -or $sample.RawContentLength -le 0) { throw 'Missing sample' }
    Write-Output "Serve OK $url"
} finally {
    Stop-Job $job
    Remove-Job $job
}
"""], env, work)
    require(f"pixelpatch {RESUME_RELEASE[1:]}" in output and "Serve OK" in output,
            f"Direct commands failed: {output}")


def check_relative_install(shell, work, probe, installer, release):
    """Only called after the hosted Windows guard. Restore the disposable user's PATH."""
    env = os.environ.copy()
    env["PSMODULEPATH"] = str(Path(shell[0]).parent / "Modules")
    parent = work / "relative install"
    elsewhere = work / "elsewhere"
    parent.mkdir(exist_ok=True)
    elsewhere.mkdir(exist_ok=True)
    binary = parent / "regular" / EXE
    original = run(shell + ["-Command", "[Environment]::GetEnvironmentVariable('Path','User') | ConvertTo-Json"], env, work)
    env["PP_ORIGINAL"] = json.loads(original) or ""
    env["PP_TARGET"] = str(parent.resolve() / "regular" / EXE)
    try:
        # Include historical relative entries and an empty entry.
        run(shell + ["-Command", r"""
            [Environment]::SetEnvironmentVariable('Path', '.\legacy;;.\prior', 'User')
        """], env, work)
        for case in ("relative-explicit", "relative-default"):
            log = run(shell + ["-File", str(probe), installer, r".\regular", str(release[0]),
                               RESUME_RELEASE, case], env, parent)
            require(f"Installed to {binary.resolve()}" in log, log)
            if case == "relative-explicit":
                require("User PATH was not changed" in log, log)
                continue
            require(log.count("Added ") == 1 and f"Added {binary.resolve().parent} to" in log, log)
            path = run(shell + ["-Command", """
                ([Environment]::GetEnvironmentVariable('Path','Machine') + ';' +
                    [Environment]::GetEnvironmentVariable('Path','User')) | ConvertTo-Json
            """], env, work)
            terminal = {**env, "PATH": json.loads(path)}
            result = run(shell + ["-Command", """
                $ErrorActionPreference = 'Stop'
                # Native doctor output includes a Unicode dash. Decode and relay it as UTF-8.
                [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
                if ((Get-Command pixelpatch).Source -ine $env:PP_TARGET) { throw 'Wrong target' }
                pixelpatch --version
                if ($LASTEXITCODE) { throw 'Version failed' }
                pixelpatch doctor
                if ($LASTEXITCODE) { throw 'Doctor failed' }
            """], terminal, elsewhere)
            require(f"pixelpatch {RESUME_RELEASE[1:]}" in result
                    and f"PixelPatch doctor — {RESUME_RELEASE}" in result
                    and sha(binary.read_bytes()) == release[2], result)
            print(f"{shell[0]} fresh elsewhere, absolute PATH once: {result.strip()}")
    finally:
        run(shell + ["-Command", """
            [Environment]::SetEnvironmentVariable('Path', $env:PP_ORIGINAL, 'User')
            if ([Environment]::GetEnvironmentVariable('Path','User') -cne $env:PP_ORIGINAL) {
                throw 'User PATH restoration failed'
            }
        """], env, work)


def check_windows_diagnosis(log, label, expected):
    # A collision retry and an absent CLI both have an empty search path.
    # Functions take precedence even though they have no executable file.
    shadowed = expected is not None or label == "function"
    reason = ("Current session: another command takes precedence:" if shadowed
              else "Current session: pixelpatch was not found on PATH.")
    require(any(line.startswith(reason) for line in log.splitlines())
            and "User PATH was not changed (-NoModifyPath)." in log.splitlines(),
            f"Wrong diagnosis: {label} (expected {reason})\n{log}")


def windows_resolution(work, originals, baseline, earlier, release):
    """Isolate command precedence in child processes and check every PATH scope."""
    installer = str(ROOT / "install.ps1")
    old = earlier / EXE
    old_hash = sha(old.read_bytes())
    probe = work / "resolution.ps1"
    # Use the same public ZIP and sidecar, already checked against checksums.txt,
    # for each shell. The unmocked upgrade and default tests still use HTTPS.
    probe.write_text("""param($Installer, $Destination, $Archive, $Tag, $Case)
$ErrorActionPreference = 'Stop'
# Windows PowerShell 5.1 cannot render Expand-Archive progress in a redirected console.
$ProgressPreference = 'SilentlyContinue'
$process = $env:Path
$user = [Environment]::GetEnvironmentVariable('Path', 'User')
$machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
function Invoke-WebRequest($Uri, $OutFile) {
    $source = if ($Uri.EndsWith('.sha256')) { "$Archive.sha256" } else { $Archive }
    Copy-Item -LiteralPath $source -Destination $OutFile
}
if ($Case -eq 'directory') {
    foreach ($kind in 'directory', 'junction') {
        $blocked = Join-Path $Destination "$kind blocked bin"
        $target = Join-Path $blocked 'pixelpatch.exe'
        New-Item -ItemType Directory -Path $blocked -Force | Out-Null
        $contents = if ($kind -eq 'junction') { Join-Path $Destination 'linked contents' } else { $target }
        New-Item -ItemType Directory -Path $contents -Force | Out-Null
        if ($kind -eq 'junction') {
            New-Item -ItemType Junction -Path $target -Target $contents | Out-Null
        }
        $inner = Join-Path $contents 'pixelpatch.exe'
        $marker = Join-Path $contents 'other.txt'
        Set-Content -LiteralPath $inner -Value 'user executable' -Encoding ascii
        Set-Content -LiteralPath $marker -Value 'user data' -Encoding ascii
        $before = Get-FileHash -LiteralPath $inner, $marker
        foreach ($source in 'pinned', 'custom', 'default') {
            $options = @{ InstallDir = $blocked }
            if ($source -eq 'pinned') { $options.Version = $Tag }
            if ($source -eq 'custom') { $options.Repo = 'example/repo' }
            if ($env:PIXELPATCH_TEST_HOSTED_DEFAULTS -ne 'true') { $options.NoModifyPath = $true }
            $reason = ''
            # Retain messages already emitted even when the installer throws.
            $output = [System.Text.StringBuilder]::new()
            try {
                & $Installer @options 6>&1 | ForEach-Object { [void]$output.AppendLine([string]$_) }
            } catch {
                $reason = $_.Exception.Message
            }
            if (!$reason.Contains($target) -or !$reason.Contains('is a directory') -or
                !$reason.Contains('-InstallDir') -or !$reason.Contains('same command') -or
                $reason.Contains('https://') -ne ($source -eq 'default') -or
                "$output" -match 'Installed to|Added .*PATH') {
                throw "Unexpected collision result: $reason $output"
            }
            Write-Output "Protected $kind ($source): $reason"
        }
        if ($env:Path -cne $process -or $user -cne [Environment]::GetEnvironmentVariable('Path', 'User') -or
            $machine -cne [Environment]::GetEnvironmentVariable('Path', 'Machine')) { throw 'PATH changed' }
        if ($kind -eq 'junction' -and !((Get-Item -LiteralPath $target).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Junction replaced'
        }
        if (@(Get-ChildItem -LiteralPath $contents -Force).Count -ne 2 -or
            @(Get-ChildItem -LiteralPath $blocked -Force).Count -ne 1) { throw 'Unexpected residue' }
        foreach ($file in $before) {
            if ((Get-FileHash -LiteralPath $file.Path).Hash -ne $file.Hash) { throw 'User file changed' }
        }
        Write-Output "Protected $kind, nested files and all PATH scopes"
    }
}
if ($Case -eq 'function') {
    function pixelpatch { throw 'Installer ran an unrelated command' }
}
if ($Case -in 'semicolon-default', 'relative-default') {
    & $Installer -InstallDir $Destination -Version $Tag
} else {
    & $Installer -InstallDir $Destination -Version $Tag -NoModifyPath
}
if ($Case -eq 'relative-default') {
    $dir = (Get-Item -LiteralPath $Destination).FullName
    $expected = "$user;$dir"
    if ([Environment]::GetEnvironmentVariable('Path', 'User') -cne $expected) { throw 'Wrong persisted directory' }
    & $Installer -InstallDir $dir -Version $Tag
    & $Installer -InstallDir $Destination -Version $Tag
    $user = $expected
}
if ($env:Path -cne $process -or $user -cne [Environment]::GetEnvironmentVariable('Path', 'User') -or
    $machine -cne [Environment]::GetEnvironmentVariable('Path', 'Machine')) { throw 'PATH changed' }
$command = Get-Command pixelpatch -ErrorAction SilentlyContinue
if ($command) { Write-Output "Lookup: $($command.Source)" } else { Write-Output 'Lookup: missing' }
""")
    system = str(Path(os.environ["SystemRoot"]) / "System32")
    for host in ("pwsh", "powershell.exe"):
        # Each shell needs a fresh junction and its own protected contents.
        # Never remove an existing reparse point to reset the next fixture.
        sandbox = work / f"resolution-{host}"
        sandbox.mkdir()
        target = sandbox / "Pat's new bin $tools & files"
        binary = target / EXE
        cases = [("directory", [], None), ("shadowed", [earlier, target], old),
                 ("first", [target, earlier], binary),
                 ("absent", [], None), ("function", [target], None)]
        # Only the disposable hosted runner may exercise the unflagged installer.
        if os.environ.get("PIXELPATCH_TEST_HOSTED_DEFAULTS") == "true":
            require_hosted_windows()
            cases.extend([("semicolon-default", [], None), ("semicolon-explicit", [earlier], old)])
        exe = "& '" + str(binary.resolve()).replace("'", "''") + "'"
        prepend = "$env:Path = '" + str(target.resolve()).replace("'", "''") + ";' + $env:Path"
        shell = [shutil.which(host), "-NoProfile", "-NonInteractive"]
        if os.environ.get("PIXELPATCH_TEST_HOSTED_DEFAULTS") == "true":
            check_relative_install(shell, sandbox, probe, installer, release)
        for label, entries, expected in cases:
            env = os.environ.copy()
            # A runner launched under pwsh can leave Windows PowerShell 5.1
            # looking in the wrong module directory for Get-FileHash.
            env["PSMODULEPATH"] = str(Path(shell[0]).parent / "Modules")
            env["PATH"] = os.pathsep.join(map(str, [*entries, system]))
            folder, cwd = target, work
            if label.startswith("semicolon-"):
                # The relative case has no separator in the argument itself.
                folder = sandbox / "Pat's tools; $tools & files" / "bin"
                folder.parent.mkdir(exist_ok=True)
                if label == "semicolon-default":
                    cwd = folder.parent
            argument = ".\\bin" if cwd != work else str(folder)
            if label == "directory":
                # Seed a real older file in the alternate bin before retrying.
                folder.mkdir(exist_ok=True)
                shutil.copyfile(old, binary)
                require(sha(binary.read_bytes()) == old_hash, "Failed to seed the old CLI")
            log = run(shell + ["-File", str(probe), installer, argument, str(release[0]),
                               RESUME_RELEASE, label], env, cwd)
            print(f"Isolated Windows PATH {host} {label}:\n{log.strip()}")
            require(sha((folder / EXE).read_bytes()) == release[2] and sha(old.read_bytes()) == old_hash,
                    "The target or earlier copy changed unexpectedly")
            if label != "function":
                lookup = next(line[8:] for line in log.splitlines() if line.startswith("Lookup: "))
                require(lookup == "missing" if not expected else expected.samefile(lookup),
                        f"Unexpected resolution: {log}")
            if label.startswith("semicolon-"):
                require("Skipped User PATH" in log and "cannot be one PATH entry" in log
                        and ("-NoModifyPath" in log) == (label == "semicolon-explicit"),
                        f"Missing reason for skipping PATH: {label}")
                for wrong in ("Added ", "new terminal", "$env:Path =", "put this directory first",
                              "  pixelpatch doctor", "  pixelpatch serve"):
                    require(wrong not in log, f"Unsafe guidance for {label}: {wrong}")
                check_semicolon_examples(shell, env, work, folder / EXE, log)
                print(f"{host} {label}: all PATH scopes unchanged, direct version, doctor and serve OK")
                continue
            if expected == binary:
                require("resolves to the installed executable" in log and "  pixelpatch doctor" in log
                        and "  pixelpatch serve --port 7860" in log and prepend not in log,
                        "A matching executable must not trigger a PATH repair")
                continue
            require("  pixelpatch doctor" not in log and "  pixelpatch serve" not in log,
                    "Bare next steps select a different command or no command")
            check_windows_diagnosis(log, label, expected)
            if label == "shadowed":
                require(str(old) in log, "Missing the actual command path")
            for command in [exe + " --version", exe + " doctor", exe + " serve --port 7860", prepend]:
                require("  " + command in log.splitlines(), f"Missing literal example: {command}")
            # Exercise the validated snippets without starting a long-lived server.
            output = run(shell + ["-Command", f"""
$ErrorActionPreference = 'Stop'
{exe} --version
{exe} doctor
{exe} serve --help
{prepend}
(Get-Command pixelpatch).Source
"""], env, work)
            require(f"pixelpatch {RESUME_RELEASE[1:]}" in output and "--port" in output
                    and binary.samefile(output.strip().splitlines()[-1]), f"Invalid PowerShell guidance: {output}")
            print(f"{host} {label}: quoted version, doctor, serve help and temporary PATH OK")
    fixed = {**env, "PATH": str(target) + os.pathsep + system}
    check_cli(RESUME_RELEASE, target, fixed, work)
    require(process_images(work, fixed, "resolved", originals) == baseline, "Saved recipe mismatch")


def windows_defaults(work, originals, baseline, old, new):
    """Exercise persistent user PATH only on a disposable hosted runner."""
    require_hosted_windows()
    destination = Path(os.environ["LOCALAPPDATA"]) / "Programs" / "PixelPatch" / "bin"
    binary = destination / EXE
    installer = str(ROOT / "install.ps1")
    powershell = ["pwsh", "-NoProfile", "-NonInteractive"]
    env = os.environ.copy()

    def paths():
        # Read persisted values in a separate process, excluding the runner's
        # process-only PATH entries and the fixed-version test directories.
        return json.loads(run(powershell + ["-Command", """
            @{ machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
               user = [Environment]::GetEnvironmentVariable('Path', 'User') } | ConvertTo-Json
        """], env, work))

    before = paths()
    entries = [entry for entry in (before["user"] or "").split(";") if entry]
    require(not binary.exists() and str(destination).lower() not in [e.lower() for e in entries],
            "Default installation already present")

    def verify(tag, expected):
        current = paths()
        require(current["machine"] == before["machine"], "Machine PATH changed")
        require([item for item in current["user"].split(";") if item] == entries + [str(destination)],
                "User PATH did not preserve its entries and append the default directory once")
        terminal = env.copy()
        terminal["PATH"] = os.pathsep.join([current["machine"], current["user"]])
        for directory in ("fresh bin", "upgrade bin"):
            require(str(work / directory).lower() not in terminal["PATH"].lower(),
                    "Test PATH leaked into the new terminal")
        # Invoke by name in PowerShell itself. A direct executable launch would
        # bypass the command lookup that the installer promises to users.
        resolved = json.loads(run(powershell + ["-Command", """
            $ErrorActionPreference = 'Stop'
            $command = Get-Command pixelpatch
            if ($command.CommandType -ne 'Application') { throw 'Unexpected command type' }
            $version = pixelpatch --version
            if ($LASTEXITCODE -ne 0) { throw 'Version failed' }
            @{ path = $command.Source; version = $version
               hash = (Get-FileHash $command.Source -Algorithm SHA256).Hash } | ConvertTo-Json
        """], terminal, work))
        require(binary.samefile(resolved["path"]) and resolved["version"] == f"pixelpatch {tag[1:]}"
                and resolved["hash"].lower() == expected[2], f"Wrong terminal binary: {resolved}")
        print(f"Rebuilt machine + user PATH: {resolved['path']} {resolved['version']} SHA-256 {expected[2]}")
        check_cli(tag, destination, terminal, work)
        return terminal

    def install_default(tag, expected):
        args = powershell + ["-File", installer]
        if tag:
            args += ["-Version", tag]
        output = run(args, env, work)
        print(output.strip())
        require(f"Installed to {binary}" in output and f"SHA-256 verified: {expected[1]}" in output,
                "Unexpected default installation or checksum")
        return output

    first = install_default(OLD, old)
    require(f"Added {destination} to your User PATH" in first and "open a new terminal" in first,
            "Missing new-terminal guidance")
    verify(OLD, old)
    # Simulate a truncated archive download, then throw before the installer
    # can fetch the sidecar. The successful installs use the real network.
    interrupt = work / "interrupt.ps1"
    interrupt.write_text("""param($Installer, $Tag, $Archive)
function Invoke-WebRequest($Uri, $OutFile) {
    if (!$Uri.EndsWith("/pixelpatch-$Tag-x86_64-pc-windows-msvc.zip")) {
        throw "Unexpected request: $Uri"
    }
    $bytes = [IO.File]::ReadAllBytes($Archive)
    [IO.File]::WriteAllBytes($OutFile, $bytes[0..1023])
    throw 'Simulated download interruption after 1024 bytes'
}
& $Installer -Version $Tag
""")
    staging = set(work.parent.glob("pixelpatch-install-*"))
    run(powershell + ["-File", str(interrupt), installer, NEW, str(new[0])], env, work,
        "Simulated download interruption after 1024 bytes")
    require(set(work.parent.glob("pixelpatch-install-*")) == staging, "Installer left partial downloads")
    verify(OLD, old)
    print("Interrupted download preserved the old executable, PATH and doctor; staging cleaned")
    install_default(NEW, new)
    terminal = verify(NEW, new)
    require(process_images(work, terminal, "default-retry", originals) == baseline,
            "Retry changed results for the saved recipe")

    latest = latest_tag()
    expected = new if latest == NEW else reference(latest, work)
    print(f"Testing default latest without version or directory arguments: {latest}")
    install_default(None, expected)
    verify(latest, expected)


def smoke(work):
    require(platform.machine().lower() in ("amd64", "x86_64"), platform.machine())
    if WINDOWS:
        with (work / "groups.csv").open("wb") as output:
            subprocess.run(["whoami", "/groups", "/fo", "csv"], stdout=output, check=True)
        groups = (work / "groups.csv").read_bytes().decode(errors="replace")
        print("Windows integrity SID", [line.split(",")[2] for line in groups.splitlines() if "S-1-16-" in line])
        require("S-1-16-8192" in groups, "Expected medium-integrity Windows process")
        admin = subprocess.check_output(["pwsh", "-NoProfile", "-Command",
            "([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)"])
        require(admin.strip() == b"False", "Administrator token active")
        print("Windows medium integrity, administrator role disabled")
    else:
        require(sys.platform == "linux" and os.geteuid() != 0, "Requires a non-root Linux user")
        print(f"Linux uid {os.geteuid()}")
    fresh, upgrade = work / "fresh bin", work / "upgrade bin"
    new, old = reference(NEW, work), reference(OLD, work)
    env = install(NEW, fresh, work, new)
    check_cli(NEW, fresh, env, work)
    env = install(OLD, upgrade, work, old)
    check_cli(OLD, upgrade, env, work)
    originals = {}
    for name, width, height in [("landscape.png", 160, 96), ("portrait.png", 96, 160)]:
        run(["pixelpatch", "sample", "-o", name, "--width", str(width), "--height", str(height)], env, work)
        originals[name] = sha((work / name).read_bytes())
    run(["pixelpatch", "apply", "-i", "landscape.png", "-o", "initial.png",
         "--brightness", "0.1", "--save-recipe", "saved.json"], env, work)
    recipe = (work / "saved.json").read_bytes()
    require(json.loads(recipe)["version"] == 1, "Expected a version 1 recipe")
    print(f"Saved v0.4.8 recipe SHA-256 {sha(recipe)}")
    baseline = process_images(work, env, "before", originals)
    require(sha((work / "initial.png").read_bytes()) == baseline["landscape.png"], "Recipe replay mismatch")
    install(NEW, upgrade, work, new, bad_checksum=True)
    require(sha((upgrade / EXE).read_bytes()) == old[2], "Failed verification changed old binary")
    check_cli(OLD, upgrade, env, work)
    print("Bad checksum rejected, original binary still runnable")
    env = install(NEW, upgrade, work, new)
    check_cli(NEW, upgrade, env, work)
    require(process_images(work, env, "after", originals) == baseline, "Upgrade changed image results")
    require((work / "saved.json").read_bytes() == recipe, "Saved recipe changed")
    latest_upgrade(work, work / "delivery bin", originals)
    if not WINDOWS:
        linux_resume(work, upgrade, env)
    if WINDOWS:
        windows_resolution(work, originals, baseline, fresh, reference(RESUME_RELEASE, work))
    if WINDOWS and os.environ.get("PIXELPATCH_TEST_HOSTED_DEFAULTS") == "true":
        windows_defaults(work, originals, baseline, old, new)
        require((work / "saved.json").read_bytes() == recipe, "Default retry changed the saved recipe")


def report_restricted_log(log, code):
    log.seek(0)
    message = log.read().decode("utf-8", errors="backslashreplace")
    # A redirected Windows runner may expose only cp1252 to the parent.
    try:
        print(message, flush=True)
    except UnicodeEncodeError:
        print(message.encode(sys.stdout.encoding, "backslashreplace").decode(sys.stdout.encoding), flush=True)
    if code:
        print(f"Restricted smoke test exited with {code}", file=sys.stderr)
        raise SystemExit(code)


def restricted_windows_smoke():
    # Hosted runners can start elevated. Run the entire test with a filtered
    # token derived from the current user, without passwords or account changes.
    import ctypes as c
    from ctypes import wintypes as w
    import msvcrt

    class StartupInfo(c.Structure):
        _fields_ = [("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
                    ("title", w.LPWSTR), ("position", w.DWORD * 8), ("show", w.WORD),
                    ("reserved_size", w.WORD), ("buffer", w.LPVOID), ("handles", w.HANDLE * 3)]

    class ProcessInfo(c.Structure):
        _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE),
                    ("pid", w.DWORD), ("tid", w.DWORD)]

    class MandatoryLabel(c.Structure):
        _fields_ = [("sid", w.LPVOID), ("attributes", w.DWORD)]

    kernel = c.WinDLL("kernel32", use_last_error=True)
    security = c.WinDLL("advapi32", use_last_error=True)
    current, restricted = w.HANDLE(), w.HANDLE()
    descriptor = w.LPVOID()
    medium = w.LPVOID()
    process = ProcessInfo()
    startup = StartupInfo(cb=c.sizeof(StartupInfo))
    command = c.create_unicode_buffer(subprocess.list2cmdline(
        [sys.executable, "-u", str(Path(__file__).resolve()), "--restricted"]))
    # A directory created by the elevated parent can be unwritable to the
    # child. Pass only the log handle and let the child create its own paths.
    log = tempfile.TemporaryFile(mode="w+b")
    stdin = open(os.devnull, "rb")
    input_handle = msvcrt.get_osfhandle(stdin.fileno())
    os.set_handle_inheritable(input_handle, True)
    handle = msvcrt.get_osfhandle(log.fileno())
    os.set_handle_inheritable(handle, True)
    startup.position[7] = 0x100  # STARTF_USESTDHANDLES
    startup.handles[0] = input_handle
    startup.handles[1] = startup.handles[2] = handle
    try:
        # TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT
        if not security.OpenProcessToken(w.HANDLE(-1), 0x008B, c.byref(current)):
            raise c.WinError(c.get_last_error())
        # LUA_TOKEN creates a limited-user token for the current account.
        if not security.CreateRestrictedToken(current, 0x4, 0, None, 0, None, 0, None,
                                              c.byref(restricted)):
            raise c.WinError(c.get_last_error())
        # An elevated runner can have an administrators-only default ACL.
        # Give only the current user and SYSTEM access to new child objects
        # (including anonymous pipes). This changes only the filtered token.
        user = subprocess.check_output(["whoami", "/user", "/fo", "csv", "/nh"]).decode()
        sid = next(csv.reader([user.strip()]))[1]
        acl = f"D:(A;;GA;;;SY)(A;;GA;;;{sid})"
        if not security.ConvertStringSecurityDescriptorToSecurityDescriptorW(
                acl, 1, c.byref(descriptor), None):
            raise c.WinError(c.get_last_error())
        dacl = w.LPVOID()
        present, defaulted = w.BOOL(), w.BOOL()
        if not security.GetSecurityDescriptorDacl(descriptor, c.byref(present),
                                                  c.byref(dacl), c.byref(defaulted)):
            raise c.WinError(c.get_last_error())
        if not security.SetTokenInformation(restricted, 6, c.byref(dacl), c.sizeof(dacl)):
            raise c.WinError(c.get_last_error())
        # The runner retains high integrity after filtering. Lower only the
        # child token to medium and verify its actual SID in smoke().
        if not security.ConvertStringSidToSidW("S-1-16-8192", c.byref(medium)):
            raise c.WinError(c.get_last_error())
        label = MandatoryLabel(medium, 0x20)  # SE_GROUP_INTEGRITY
        size = c.sizeof(label) + security.GetLengthSid(medium)
        if not security.SetTokenInformation(restricted, 25, c.byref(label), size):
            raise c.WinError(c.get_last_error())
        if not security.CreateProcessAsUserW(restricted, None, command, None, None, True,
                                            0, None, None, c.byref(startup), c.byref(process)):
            raise c.WinError(c.get_last_error())
        handle = w.HANDLE(process.process)
        if kernel.WaitForSingleObject(handle, 480000) != 0:
            kernel.TerminateProcess(handle, 1)
            raise RuntimeError("Restricted smoke test timed out")
        code = w.DWORD()
        if not kernel.GetExitCodeProcess(handle, c.byref(code)):
            raise c.WinError(c.get_last_error())
        report_restricted_log(log, code.value)
    finally:
        if medium:
            kernel.LocalFree(medium)
        if descriptor:
            kernel.LocalFree(descriptor)
        stdin.close()
        log.close()
        for handle in (current, restricted, w.HANDLE(process.thread), w.HANDLE(process.process)):
            if handle:
                kernel.CloseHandle(handle)


def main():
    release_expectations()  # Fail before any network or installer work.
    if WINDOWS:
        for stream in (sys.stdout, sys.stderr):
            stream.reconfigure(encoding="utf-8", errors="backslashreplace")
    if WINDOWS and sys.argv[1:] != ["--restricted"]:
        restricted_windows_smoke()
        return
    with tempfile.TemporaryDirectory(prefix="pixelpatch-smoke-") as tmp:
        smoke(Path(tmp))


if __name__ == "__main__":
    main()
