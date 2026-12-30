#!/usr/bin/env python3
"""Compare batch planning cost and results between two PixelPatch release builds.

Each case runs on the same generated data with both binaries, alternating
which one goes first. The script fails if the binaries disagree on output
bytes, exit status or diagnostics, or if a kept file changes. It prints one
JSON document with input hashes, median wall time and median peak RSS.

    cargo build --release --locked
    python3 scripts/compare_batch_plan.py BASE_BINARY CANDIDATE_BINARY

macOS reads peak RSS from `/usr/bin/time -l`, Linux from `/usr/bin/time -v`.
Stdlib only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

LONG_NAME = "相册-" + "item" * 18


def peak_rss(stderr: str) -> int:
    if sys.platform == "darwin":
        match = re.search(r"(\d+)\s+maximum resident set size", stderr)
        return int(match[1]) if match else 0
    match = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", stderr)
    return int(match[1]) * 1024 if match else 0


def timed(binary: Path, args: list[str], cwd: Path) -> tuple[subprocess.CompletedProcess, float, int]:
    flag = "-l" if sys.platform == "darwin" else "-v"
    start = time.perf_counter()
    result = subprocess.run(
        ["/usr/bin/time", flag, str(binary), *args], cwd=cwd, capture_output=True
    )
    elapsed = time.perf_counter() - start
    stderr = result.stderr.decode("utf-8", "replace")
    rss = peak_rss(stderr)
    # Drop the timing report so diagnostics compare byte for byte.
    marker = stderr.find("        ") if sys.platform == "darwin" else stderr.find("\tCommand being timed")
    if marker >= 0:
        result.stderr = stderr[:marker].rstrip("\n").encode()
    return result, elapsed, rss


def tree(root: Path) -> dict[str, str]:
    """Relative path -> SHA-256 for every file, including hidden staging."""
    if not root.exists():
        return {}
    return {
        str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


def digest(files: dict[str, str]) -> str:
    return hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()


def long_names(work: Path, sample: bytes, count: int) -> dict:
    for side in ("in", "out"):
        (work / side).mkdir()
        for i in range(count):
            (work / side / f"{LONG_NAME}{i}.png").write_bytes(sample)
    return {
        "args": ["batch", "-i", "in", "-o", "out", "--issues-only"],
        "fresh_output": False,
        "expect_status": 0,
        "expect_stdout": f"{count} skipped",
    }


def nested_albums(work: Path, sample: bytes, albums: int, per_album: int) -> dict:
    for n in range(albums):
        rel = Path(*[f"长路径相册 {n} 山河" * 4] * 5)
        for side in ("in", "out"):
            folder = work / side / rel
            folder.mkdir(parents=True)
            for i in range(per_album):
                (folder / f"照片 {i:03}.png").write_bytes(sample)
    return {
        "args": ["batch", "--recursive", "-i", "in", "-o", "out", "--issues-only"],
        "fresh_output": False,
        "expect_status": 0,
        "expect_stdout": f"{albums * per_album} skipped",
    }


def real_images(work: Path, binary: Path, count: int) -> dict:
    (work / "in").mkdir()
    for i in range(count):
        subprocess.run(
            [str(binary), "sample", "-o", f"in/photo-{i:03}.png",
             "--width", str(640 + i % 7 * 16), "--height", "480"],
            cwd=work, check=True, capture_output=True,
        )
    return {
        "args": ["batch", "-i", "in", "-o", "out", "--preset", "clean-product",
                 "--audit-report", "report.json", "--include-delivery"],
        "fresh_output": True,
        "expect_status": 0,
        "expect_stdout": f"{count} written",
    }


def combined_diagnostic(work: Path, sample: bytes, recipe: bytes, count: int) -> dict:
    # A recipe the scan lists as an image, plus real collisions late in a long scan.
    (work / "in").mkdir()
    for i in range(count):
        (work / "in" / f"{LONG_NAME}{i}.png").write_bytes(sample)
    for name in ("zz.bmp", "zz.jpg", "zz.png", "zy.jpg"):
        (work / "in" / name).write_bytes(sample)
    (work / "in" / "zy.png").write_bytes(recipe)
    return {
        "args": ["batch", "-i", "in", "-o", "out", "--format", "png", "-r", "in/zy.png"],
        "fresh_output": True,
        "expect_status": 1,
        "expect_stderr": "The input scan includes the recipe",
    }


def bench(name: str, work: Path, case: dict, binaries: dict[str, Path], rounds: int) -> dict:
    inputs = tree(work)
    samples = {label: [] for label in binaries}
    seen = {}
    for n in range(rounds):
        order = list(binaries) if n % 2 == 0 else list(binaries)[::-1]
        for label in order:
            if case["fresh_output"]:
                shutil.rmtree(work / "out", ignore_errors=True)
                (work / "report.json").unlink(missing_ok=True)
            result, elapsed, rss = timed(binaries[label], case["args"], work)
            stdout = result.stdout.decode("utf-8", "replace")
            stderr = result.stderr.decode("utf-8", "replace")
            assert result.returncode == case["expect_status"], (name, label, stdout[:300], stderr[:600])
            if "expect_stdout" in case:
                assert case["expect_stdout"] in stdout, (name, label, stdout[:300])
            if "expect_stderr" in case:
                assert case["expect_stderr"] in stderr, (name, label, stderr[:600])
            after = tree(work)
            if not case["fresh_output"] or case["expect_status"] != 0:
                assert after == inputs, (name, label, "files changed")
            # The report embeds run time, so compare it without that field.
            report = work / "report.json"
            if report.exists():
                data = json.loads(report.read_text())
                data.pop("elapsed_ms", None)
                after["report.json"] = digest(data)
            outcome = (result.returncode, digest(after), stderr)
            if label in seen:
                assert seen[label] == outcome, (name, label, "nondeterministic")
            seen[label] = outcome
            samples[label].append((elapsed, rss))
    labels = list(binaries)
    same = seen[labels[0]] == seen[labels[1]]
    assert same, (name, "binaries disagree", seen[labels[0]][2][:600], seen[labels[1]][2][:600])
    result = {"case": name, "input_files": len(inputs), "input_sha256": digest(inputs),
              "result_sha256": seen[labels[0]][1], "status": seen[labels[0]][0], "rounds": rounds}
    for label, rows in samples.items():
        result[label] = {
            "wall_s_median": round(statistics.median(r[0] for r in rows), 4),
            "peak_rss_mib_median": round(statistics.median(r[1] for r in rows) / 1048576, 3),
            "peak_rss_mib": [round(r[1] / 1048576, 3) for r in rows],
        }
    base, cand = (result[label]["peak_rss_mib_median"] for label in labels)
    result["rss_delta_mib"] = round(cand - base, 3)
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--count", type=int, default=4000, help="long-name album size")
    parser.add_argument("--case", action="append", choices=["long", "nested", "real", "combined"])
    args = parser.parse_args()
    binaries = {"base": args.base.resolve(), "candidate": args.candidate.resolve()}
    for binary in binaries.values():
        if not os.access(binary, os.X_OK):
            parser.error(f"not executable: {binary}")
    recipe = (Path(__file__).resolve().parent.parent / "examples" / "clean-product.json").read_bytes()
    cases = args.case or ["long", "nested", "real", "combined"]
    report = {"binaries": {k: str(v) for k, v in binaries.items()}, "results": []}
    with tempfile.TemporaryDirectory(prefix="pp-plan-") as tmp:
        tmp = Path(tmp)
        subprocess.run([str(binaries["base"]), "sample", "-o", "sample.png", "--width", "32",
                        "--height", "32"], cwd=tmp, check=True, capture_output=True)
        sample = (tmp / "sample.png").read_bytes()
        for name in cases:
            work = tmp / name
            work.mkdir()
            if name == "long":
                case = long_names(work, sample, args.count)
            elif name == "nested":
                case = nested_albums(work, sample, 20, 100)
            elif name == "real":
                case = real_images(work, binaries["base"], 120)
            else:
                case = combined_diagnostic(work, sample, recipe, args.count)
            row = bench(name, work, case, binaries, args.rounds)
            report["results"].append(row)
            print(json.dumps(row, ensure_ascii=False), file=sys.stderr, flush=True)
            shutil.rmtree(work)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
