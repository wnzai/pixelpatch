#!/usr/bin/env python3
"""Reproducible local benchmark suite for PixelPatch release binary.

Measures stripped binary size, wall-clock latency (median of N runs),
and peak RSS memory via `/usr/bin/time -l` (macOS) or `/usr/bin/time -v` (Linux).
Zero external Python dependencies (stdlib only).
"""

from __future__ import annotations

import json
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target" / "release" / "pixelpatch"
RUNS = 5


def run_timed(cmd: list[str]) -> tuple[float, int, str]:
    """Run command with OS time utility to capture wall time (ms) and peak RSS (bytes)."""
    is_mac = sys.platform == "darwin"
    wrapped = ["/usr/bin/time", "-l", *cmd] if is_mac else ["/usr/bin/time", "-v", *cmd]
    t0 = time.perf_counter()
    proc = subprocess.run(wrapped, capture_output=True, text=True, check=True)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0

    peak_bytes = 0
    if is_mac:
        m = re.search(r"(\d+)\s+maximum resident set size", proc.stderr)
        if m:
            peak_bytes = int(m.group(1))
    else:
        m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", proc.stderr)
        if m:
            peak_bytes = int(m.group(1)) * 1024

    return elapsed_ms, peak_bytes, proc.stdout


def bench_case(name: str, cmd: list[str], json_time_key: str | None = None) -> dict:
    # Warmup run
    run_timed(cmd)
    wall_samples: list[float] = []
    internal_samples: list[float] = []
    rss_samples: list[int] = []
    last_stdout = ""

    for _ in range(RUNS):
        wall_ms, rss_b, out = run_timed(cmd)
        wall_samples.append(wall_ms)
        rss_samples.append(rss_b)
        last_stdout = out
        if json_time_key:
            try:
                data = json.loads(out)
                if json_time_key in data:
                    internal_samples.append(float(data[json_time_key]))
            except json.JSONDecodeError:
                pass

    return {
        "name": name,
        "runs": RUNS,
        "wall_ms_median": round(statistics.median(wall_samples), 2),
        "internal_ms_median": round(statistics.median(internal_samples), 2) if internal_samples else None,
        "peak_rss_mb": round(statistics.median(rss_samples) / (1024 * 1024), 1),
        "last_stdout": last_stdout,
    }


def main() -> int:
    if not BIN.exists():
        print(f"Release binary not found at {BIN}. Run: cargo build --release --locked", file=sys.stderr)
        return 1

    bin_bytes = BIN.stat().st_size
    rustc_ver = subprocess.check_output(["rustc", "--version"], text=True).strip()
    pp_ver = subprocess.check_output([str(BIN), "--version"], text=True).strip()

    with tempfile.TemporaryDirectory(prefix="pixelpatch-bench-") as tmp:
        td = Path(tmp)
        s760 = td / "sample-760x500.png"
        s1080 = td / "sample-1920x1080.png"
        subprocess.run([str(BIN), "sample", "--output", str(s760), "--width", "760", "--height", "500"], check=True, capture_output=True)
        subprocess.run([str(BIN), "sample", "--output", str(s1080), "--width", "1920", "--height", "1080"], check=True, capture_output=True)

        results = []

        # 1. clean-product 760x500
        out1 = td / "clean-760.png"
        r = bench_case(
            "clean-product (760x500)",
            [str(BIN), "apply", "--input", str(s760), "--output", str(out1), "--preset", "clean-product", "--overwrite", "--json"],
            "elapsed_ms",
        )
        r["input_kb"] = round(s760.stat().st_size / 1024, 1)
        r["output_kb"] = round(out1.stat().st_size / 1024, 1)
        results.append(r)

        # 2. clean-product 1920x1080
        out2 = td / "clean-1080.png"
        r = bench_case(
            "clean-product (1920x1080)",
            [str(BIN), "apply", "--input", str(s1080), "--output", str(out2), "--preset", "clean-product", "--overwrite", "--json"],
            "elapsed_ms",
        )
        r["input_kb"] = round(s1080.stat().st_size / 1024, 1)
        r["output_kb"] = round(out2.stat().st_size / 1024, 1)
        results.append(r)

        # 3. marketplace-square 1920x1080 -> 1080x1080
        out3 = td / "mkt-1080.png"
        r = bench_case(
            "marketplace-square (1920x1080 -> 1080x1080)",
            [str(BIN), "apply", "--input", str(s1080), "--output", str(out3), "--preset", "marketplace-square", "--overwrite", "--json"],
            "elapsed_ms",
        )
        r["input_kb"] = round(s1080.stat().st_size / 1024, 1)
        r["output_kb"] = round(out3.stat().st_size / 1024, 1)
        results.append(r)

        # 4. document-scan 1920x1080
        out4 = td / "doc-1080.png"
        r = bench_case(
            "document-scan (1920x1080)",
            [str(BIN), "apply", "--input", str(s1080), "--output", str(out4), "--preset", "document-scan", "--overwrite", "--json"],
            "elapsed_ms",
        )
        r["input_kb"] = round(s1080.stat().st_size / 1024, 1)
        r["output_kb"] = round(out4.stat().st_size / 1024, 1)
        results.append(r)

        # 5. social-avatar 1920x1080 -> 512x512
        out5 = td / "avatar-512.png"
        r = bench_case(
            "social-avatar (1920x1080 -> 512x512)",
            [str(BIN), "apply", "--input", str(s1080), "--output", str(out5), "--preset", "social-avatar", "--overwrite", "--json"],
            "elapsed_ms",
        )
        r["input_kb"] = round(s1080.stat().st_size / 1024, 1)
        r["output_kb"] = round(out5.stat().st_size / 1024, 1)
        results.append(r)

        # 6. export-pack + audit + contact sheet
        pack_dir = td / "pack"
        pack_dir.mkdir()
        r = bench_case(
            "export-pack + audit + sheet (1920x1080)",
            [
                str(BIN), "export-pack",
                "--input", str(s1080),
                "--output-dir", str(pack_dir),
                "--template", "ecommerce-pack",
                "--preset", "clean-product",
                "--audit-profile", "ecommerce",
                "--audit-report", str(pack_dir / "audit.json"),
                "--contact-sheet", str(pack_dir / "sheet.png"),
                "--overwrite",
                "--json",
            ],
            "elapsed_ms",
        )
        results.append(r)

        # 7. standalone audit on pack dir (3 variants + sheet)
        audit_dir = td / "audit_only"
        audit_dir.mkdir()
        for f in pack_dir.glob("*.png"):
            if f.name != "sheet.png":
                (audit_dir / f.name).write_bytes(f.read_bytes())
        r = bench_case(
            "audit standalone (3 files)",
            [str(BIN), "audit", "--input", str(audit_dir), "--profile", "ecommerce", "--json"],
            "elapsed_ms",
        )
        results.append(r)

        summary = {
            "pixelpatch": pp_ver,
            "rustc": rustc_ver,
            "platform": f"{platform.system()} {platform.machine()}",
            "binary_bytes": bin_bytes,
            "binary_mb": round(bin_bytes / (1024 * 1024), 2),
            "runs_per_case": RUNS,
            "results": [
                {k: v for k, v in item.items() if k != "last_stdout"}
                for item in results
            ],
        }
        print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
