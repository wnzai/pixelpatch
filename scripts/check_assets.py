#!/usr/bin/env python3
"""Verify PixelPatch local assets, links, DOM bindings, and version consistency.

Zero external dependencies (Python 3 stdlib only).
"""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def read_text(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def extract_cargo_version() -> str:
    text = read_text("Cargo.toml")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
    if not m:
        raise RuntimeError("Could not find package version in Cargo.toml")
    return m.group(1)


def check_file_non_empty(path: pathlib.Path, errors: list[str], context: str) -> None:
    if not path.exists():
        errors.append(f"[{context}] missing local asset/link: {path.relative_to(ROOT)}")
        return
    if path.is_file() and path.stat().st_size == 0:
        errors.append(f"[{context}] empty file: {path.relative_to(ROOT)}")
        return
    if path.suffix.lower() == ".png":
        header = path.read_bytes()[:8]
        if header != PNG_MAGIC:
            errors.append(f"[{context}] invalid PNG magic header: {path.relative_to(ROOT)}")
    elif path.suffix.lower() == ".svg":
        body = path.read_text(encoding="utf-8")
        if "<svg" not in body or "</svg>" not in body:
            errors.append(f"[{context}] invalid SVG markup: {path.relative_to(ROOT)}")


def check_readme_links(errors: list[str]) -> None:
    md = read_text("README.md")
    # Markdown links & images: [text](target)
    for target in re.findall(r"\]\(([^)]+)\)", md):
        target = target.strip()
        if target.startswith(("http://", "https://", "#", "mailto:")):
            continue
        clean = target.split("#", 1)[0]
        if clean:
            check_file_non_empty(ROOT / clean, errors, "README.md")

    # HTML img/source attributes in README (<picture>, <img>)
    for attr in re.findall(r'(?:src|srcset)="([^"]+)"', md):
        attr = attr.strip()
        if attr.startswith(("http://", "https://")):
            continue
        check_file_non_empty(ROOT / attr, errors, "README.md")


def check_site_assets(errors: list[str]) -> None:
    site_dir = ROOT / "site"
    html = read_text("site/index.html")
    js = read_text("site/app.js")

    for target in re.findall(r'(?:href|src)="([^"]+)"', html):
        if target.startswith(("http://", "https://", "#", "mailto:")):
            continue
        check_file_non_empty(site_dir / target, errors, "site/index.html")

    for target in re.findall(r'src:\s*"(assets/[^"]+)"', js):
        check_file_non_empty(site_dir / target, errors, "site/app.js")

    # Verify every getElementById in site/app.js exists in site/index.html
    html_ids = set(re.findall(r'\bid="([^"]+)"', html))
    for js_id in sorted(set(re.findall(r'getElementById\("([^"]+)"\)', js))):
        if js_id not in html_ids:
            errors.append(f"[site/app.js] references missing DOM id #{js_id}")


def check_web_assets_and_bindings(errors: list[str]) -> None:
    web_html = read_text("web/index.html")
    web_js = read_text("web/app.js")
    server_rs = read_text("src/server.rs")

    # Every static local href/src in web/index.html must be routed in src/server.rs
    for target in re.findall(r'(?:href|src)="(/[^"]+)"', web_html):
        if target == "/":
            continue
        if f'"{target}"' not in server_rs:
            errors.append(f"[web/index.html] route {target} not found in src/server.rs")

    # Every getElementById in web/app.js must exist in web/index.html
    html_ids = set(re.findall(r'\bid="([^"]+)"', web_html))
    for js_id in sorted(set(re.findall(r'getElementById\("([^"]+)"\)', web_js))):
        if js_id not in html_ids:
            errors.append(f"[web/app.js] references missing DOM id #{js_id}")

    # Embedded icon source files referenced by include_str!/include_bytes! in src/server.rs
    for inc in re.findall(r'include_(?:str|bytes)!\("\.\./([^"]+)"\)', server_rs):
        check_file_non_empty(ROOT / inc, errors, "src/server.rs")


def check_version_consistency(version: str, errors: list[str]) -> None:
    expected_tag = f"v{version}"
    checked_files = [
        "README.md",
        "site/index.html",
        "site/app.js",
        "web/index.html",
        "RELEASING.md",
    ]
    for rel in checked_files:
        text = read_text(rel)
        found = sorted(set(re.findall(r"\bv0\.\d+\.\d+\b", text)))
        if expected_tag not in found:
            errors.append(f"[{rel}] missing current version tag {expected_tag}")
        stale = [v for v in found if v != expected_tag]
        if stale:
            errors.append(f"[{rel}] stale version tag(s) {stale} (expected {expected_tag})")


def main() -> int:
    errors: list[str] = []
    version = extract_cargo_version()

    check_readme_links(errors)
    check_site_assets(errors)
    check_web_assets_and_bindings(errors)
    check_version_consistency(version, errors)

    if errors:
        print(f"Asset & consistency check FAILED ({len(errors)} issue(s)):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(f"Asset & consistency check PASSED (version v{version}).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
