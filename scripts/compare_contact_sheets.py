#!/usr/bin/env python3
"""Rebuild the Windows album probe's real-path sheets and compare decoded pixels.

Run with Pillow installed, using the same Rust toolchain and locked debug build:
    cargo build --locked
    python3 scripts/compare_contact_sheets.py probe.zip target/debug/pixelpatch
"""

import argparse
import hashlib
import io
import json
import subprocess
import tempfile
import zipfile
from collections import Counter
from pathlib import Path

from PIL import Image

SOURCES = ("real/a.png", "real/b.png", "real/sub/c.png", "outside/d.png")
WIDTHS = (80, 100, 120, 140)
COMMANDS = {
    f"sample{i}": ["sample", "-o", path, "--width", str(width), "--height", "96"]
    for i, (path, width) in enumerate(zip(SOURCES, WIDTHS))
}
COMMANDS["real-sheet"] = ["contact-sheet", "-i", "real", "-o", "real.png"]
COMMANDS["real-batch"] = [
    "batch",
    "-i",
    "real",
    "-o",
    "out-real",
    "--recursive",
    "--json",
    "--brightness",
    "0.1",
    "--contact-sheet",
    "real-batch.png",
    "--audit-report",
    "real-report.json",
]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def compare(name, remote, local, tile, widths):
    with Image.open(io.BytesIO(remote)) as a, Image.open(io.BytesIO(local)) as b:
        if a.format != "PNG" or b.format != "PNG" or a.size != b.size:
            raise ValueError(
                f"{name}: expected equal PNG dimensions, got {a.size} and {b.size}"
            )
        width, height = a.size
        if (width, height) != (16 + len(widths) * (tile + 16), tile + 32):
            raise ValueError(f"{name}: unexpected grid size {a.size}")
        left = a.convert("RGBA").tobytes()
        right = b.convert("RGBA").tobytes()

    # The probe uses one row of opaque photos. Locate each resized thumbnail
    # separately from the card, border and background.
    inner = tile - 2 * (tile // 18)
    boxes = []
    for i, source_width in enumerate(widths):
        scale = inner / max(source_width, 96)
        w, h = round(source_width * scale), round(96 * scale)
        x = 16 + i * (tile + 16) + (tile - w) // 2
        y = 16 + (tile - h) // 2
        boxes.append((x, y, x + w, y + h))

    pixels = Counter()
    deltas = Counter()
    maximum = [0] * 4
    examples = []
    for offset in range(0, len(left), 4):
        a, b = left[offset : offset + 4], right[offset : offset + 4]
        if a == b:
            continue
        y, x = divmod(offset // 4, width)
        region = next(
            (
                i
                for i, (l, t, r, bot) in enumerate(boxes)
                if l <= x < r and t <= y < bot
            ),
            "outside",
        )
        pixels[region] += 1
        for channel, (u, v) in enumerate(zip(a, b)):
            if u != v:
                deltas[abs(u - v)] += 1
                maximum[channel] = max(maximum[channel], abs(u - v))
        if len(examples) < 5:
            examples.append([x, y, list(a), list(b)])
    return {
        "dimensions": [width, height],
        "thumbnail_boxes": boxes,
        "archive": {
            "bytes": len(remote),
            "png_sha256": sha(remote),
            "rgba_sha256": sha(left),
        },
        "local": {
            "bytes": len(local),
            "png_sha256": sha(local),
            "rgba_sha256": sha(right),
        },
        "different_pixels": sum(pixels.values()),
        "pixels_by_tile": dict(pixels),
        "changed_channels_by_delta": dict(deltas),
        "max_rgba_delta": maximum,
        "examples_xy_archive_local": examples,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with zipfile.ZipFile(args.archive) as archive, tempfile.TemporaryDirectory() as tmp:
        files = {Path(p).name: archive.read(p) for p in archive.namelist()}
        if len(files) != len(archive.namelist()):
            raise ValueError("Duplicate filenames in probe archive")
        work = Path(tmp)
        (work / "real/sub").mkdir(parents=True)
        (work / "outside").mkdir()
        for name, command in COMMANDS.items():
            if json.loads(files[name + ".args.json"]) != command:
                raise ValueError(f"Unexpected probe command: {name}")
            subprocess.run(
                [binary, *command], cwd=work, check=True, stdout=subprocess.DEVNULL
            )

        paths = [*SOURCES, *("out-" + path for path in SOURCES[:3])]
        hashes = {}
        for name in ("sources", "old"):
            before = files[name + "-before.snapshot.json"]
            if before != files[name + "-after.snapshot.json"]:
                raise ValueError(f"Changed {name} snapshot")
            for item in json.loads(before):
                path = item["Path"]
                if path in paths:
                    hashes[path] = sha((work / path).read_bytes())
                    if hashes[path] != item["SHA256"].lower():
                        raise ValueError(f"Input or output mismatch: {path}")
        if set(hashes) != set(paths):
            raise ValueError("Incomplete image snapshots")
        result = {"image_sha256": hashes}
        for name, tile, widths in [
            ("real.png", 260, WIDTHS[:2]),
            ("real-batch.png", 240, WIDTHS[:3]),
        ]:
            result[name] = compare(
                name, files[name], (work / name).read_bytes(), tile, widths
            )
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
