#!/usr/bin/env python3
"""Verify PixelPatch local assets, links, anchors, DOM bindings, CLI examples, and version consistency.

Zero external dependencies (Python 3 stdlib only).
"""

from __future__ import annotations

import pathlib
import re
import sys
from urllib.parse import urlsplit

ROOT = pathlib.Path(__file__).resolve().parent.parent
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
# Public copy checked for release-mode wording. The release documents what
# it ships; there is no pinned preview build alongside it.
GUIDES = ("README.md", "README.zh-CN.md")
SITE = ("site/index.html", "site/app.js")
PUBLIC_COPY = (*GUIDES, *SITE, "web/index.html")
PREVIEW_HEADINGS = {
    "README.md": "## Try fixed preview features",
    "README.zh-CN.md": "## 试用固定预览功能",
}
PREVIEW_MARKERS = (
    "#try-fixed-preview-features", "#试用固定预览功能", "fixed preview", "Fixed preview",
    "固定预览", '"hero.preview"', "hero.previewLink", "heroPreviewLink",
)
# Shell variables from the removed preview walkthrough.
PREVIEW_VARIABLES = ("$work/", '"$work', "$next/", '"$next')
MAIN_ONLY = re.compile(r"current `main`|当前 `main`")
PINNED_COMMIT = re.compile(r"\b[0-9a-f]{40}\b|git checkout --detach")
_TAG = r"`?v?\d+\.\d+\.\d+`?"
# A release guide describes its own features. Claims that a release or a
# version lacks something are leftovers from preview-era copy.
MISSING_FEATURE = (
    re.compile(rf"\b(?:[Tt]he |This )?(?:{_TAG} )?release (?:lacks|does not (?:include|support|have))"),
    re.compile(rf"\b{_TAG}(?: release)? lacks\b"),
    re.compile(rf"\b(?:is |are )?absent from (?:the )?(?:{_TAG}|release)"),
    re.compile(rf"正式版\s*(?:{_TAG})?\s*(?:不含|没有|不支持)"),
    re.compile(rf"(?<![\w.]){_TAG}\s*(?:不含|没有|不支持)"),
)
RELEASE_LINK = re.compile(r"releases/(?:tag|download)/(v\d+\.\d+\.\d+)")
CARGO_TAG = re.compile(r"--tag (v\d+\.\d+\.\d+)")
BARE_VERSION = re.compile(r"(?<![\w.])0\.\d+\.\d+(?![\w.])")
# Studio sends images to the local `serve` process, the bind address is
# configurable, and an AI endpoint can receive text. Privacy copy must say
# where images go instead of promising zero uploads or zero requests.
UNCONDITIONAL_PRIVACY = re.compile(
    r"(?i)zero[- ](?:pixel |image |byte )?uploads?|zero pixels uploaded|\b0 bytes uploaded"
    r"|zero bytes leaving|zero network requests|never leave localhost|uploading a single byte"
    r"|零(?:像素|字节)?上传|0 字节上传|零字节离开|无任何外网请求|永远停留在 localhost"
)
KB_UNIT = {"README.md": "1 KB as 1,024 bytes", "README.zh-CN.md": "1 KB = 1024 字节"}
ISSUES_ONLY_SCOPE = ("`--issues-only` on `batch` only", "`--issues-only` 仅用于 `batch`")


def read_text(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def extract_cargo_version() -> str:
    text = read_text("Cargo.toml")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
    if not m:
        raise RuntimeError("Could not find package version in Cargo.toml")
    return m.group(1)


def github_slug(heading: str) -> str:
    text = re.sub(r"`([^`]*)`", r"\1", heading)
    text = re.sub(r"\*\*([^*]*)\*\*", r"\1", text)
    text = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    text = text.strip().lower()
    out: list[str] = []
    for ch in text:
        if ch.isalnum() or ch in (" ", "-", "_") or "\u4e00" <= ch <= "\u9fff":
            out.append(ch)
    return "".join(out).replace(" ", "-")


def extract_md_anchors(md_text: str) -> set[str]:
    anchors: set[str] = set()
    counts: dict[str, int] = {}
    in_fence = False
    for line in md_text.splitlines():
        if line.strip().startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        m = re.match(r"^#{1,6}\s+(.+)$", line)
        if not m:
            continue
        base = github_slug(m.group(1))
        if base in counts:
            counts[base] += 1
            anchors.add(f"{base}-{counts[base]}")
        else:
            counts[base] = 0
            anchors.add(base)
    return anchors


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


def check_suggest_prompt_syntax(rel: str, text: str, errors: list[str]) -> None:
    for line_no, line in enumerate(text.splitlines(), 1):
        if "pixelpatch suggest" not in line:
            continue
        if not re.search(r"""pixelpatch suggest\s+(?:--help\b|(?:--prompt\s+)?(?:"[^"]+"|'[^']+'))""", line):
            errors.append(f"[{rel}:{line_no}] pixelpatch suggest example missing prompt text")


def check_readme_links(errors: list[str]) -> None:
    for rel in ("README.md", "README.zh-CN.md"):
        md = read_text(rel)
        anchors = extract_md_anchors(md)

        # Markdown links & images: [text](target)
        for target in re.findall(r"\]\(([^)]+)\)", md):
            target = target.strip()
            if target.startswith(("http://", "https://", "mailto:")):
                continue
            if target.startswith("#"):
                if target[1:] not in anchors:
                    errors.append(f"[{rel}] broken internal anchor: {target}")
                continue
            clean = target.split("#", 1)[0]
            if clean:
                check_file_non_empty(ROOT / clean, errors, rel)

        # HTML img/source attributes in README (<picture>, <img>)
        for attr in re.findall(r'(?:href|src|srcset)="([^"]+)"', md):
            attr = attr.strip()
            if attr.startswith(("http://", "https://")):
                continue
            check_file_non_empty(ROOT / attr, errors, rel)

        # Verify <picture> blocks have both dark and light sources and non-empty alt
        for idx, block in enumerate(re.findall(r"<picture>.*?</picture>", md, re.DOTALL), 1):
            if "prefers-color-scheme: dark" not in block or "prefers-color-scheme: light" not in block:
                errors.append(f"[{rel}] <picture> #{idx} missing light/dark media sources")
            alt_m = re.search(r'alt="([^"]+)"', block)
            if not alt_m:
                errors.append(f"[{rel}] <picture> #{idx} missing non-empty alt attribute")

        check_suggest_prompt_syntax(rel, md, errors)


def check_site_assets(errors: list[str]) -> None:
    site_dir = ROOT / "site"
    html = read_text("site/index.html")
    js = read_text("site/app.js")
    html_ids = set(re.findall(r'\bid="([^"]+)"', html))
    if len(html_ids) != len(re.findall(r'\bid="([^"]+)"', html)):
        errors.append("[site/index.html] duplicate DOM id")

    for img in re.findall(r"<img\b[^>]*>", html):
        if not re.search(r'\balt="[^"]+"', img):
            errors.append(f"[site/index.html] missing image alt: {img}")

    for card in ("og:image", "twitter:image"):
        match = re.search(rf'(?:property|name)="{card}" content="([^"]+)"', html)
        if not match:
            errors.append(f"[site/index.html] missing {card}")
            continue
        path = urlsplit(match.group(1)).path.removeprefix("/pixelpatch/")
        check_file_non_empty(site_dir / path, errors, card)

    for target in re.findall(r'(?:href|src)="([^"]+)"', html):
        if target.startswith(("http://", "https://", "mailto:")):
            continue
        if target.startswith("#"):
            if target != "#" and target[1:] not in html_ids:
                errors.append(f"[site/index.html] broken internal anchor: {target}")
            continue
        check_file_non_empty(site_dir / target, errors, "site/index.html")

    for target in sorted(set(re.findall(r'"(assets/[^"]+)"', js))):
        check_file_non_empty(site_dir / target, errors, "site/app.js")

    # Verify every getElementById in site/app.js exists in site/index.html
    for js_id in sorted(set(re.findall(r'getElementById\("([^"]+)"\)', js))):
        if js_id not in html_ids:
            errors.append(f"[site/app.js] references missing DOM id #{js_id}")

    check_suggest_prompt_syntax("site/app.js", js, errors)
    check_suggest_prompt_syntax("site/index.html", html, errors)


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


def check_install_guides(version: str, errors: list[str]) -> None:
    """Release mode: install commands and downloads name this version only."""
    tag = f"v{version}"
    command = f"cargo install --git https://github.com/wnzai/pixelpatch --tag {tag} --locked"
    for rel in (*GUIDES, "site/app.js"):
        if command not in read_text(rel):
            errors.append(f"[{rel}] expected the tagged Cargo install command")
    for rel in PUBLIC_COPY:
        text = read_text(rel)
        for found in sorted(set(RELEASE_LINK.findall(text) + CARGO_TAG.findall(text)) - {tag}):
            errors.append(f"[{rel}] download or install points at {found}, expected {tag}")
    html = read_text("site/index.html")
    app = read_text("site/app.js")
    url = f"https://github.com/wnzai/pixelpatch/releases/tag/{tag}"
    for needle in (f'"softwareVersion": "{tag}"', f'"downloadUrl": "{url}"', f'href="{url}"'):
        if needle not in html:
            errors.append(f"[site/index.html] expected {needle}")
    if app.count(f'"hero.download": ') != 2 or app.count(tag) < 2 or (
            f'"hero.download": "Download {tag}"' not in app or f'"hero.download": "下载 {tag}"' not in app):
        errors.append(f"[site/app.js] expected bilingual download labels for {tag}")
    check_release_copy(version, errors)


def check_release_copy(version: str, errors: list[str]) -> None:
    """Reject preview-era copy that a version bump alone would leave behind."""
    for rel in PUBLIC_COPY:
        text = read_text(rel)
        heading = PREVIEW_HEADINGS.get(rel)
        if heading and re.search(r"(?m)^" + re.escape(heading), text):
            errors.append(f"[{rel}] remove the fixed preview section")
        for marker in PREVIEW_MARKERS:
            if marker in text:
                errors.append(f"[{rel}] preview reference remains: {marker}")
        for variable in PREVIEW_VARIABLES:
            if variable in text:
                errors.append(f"[{rel}] preview shell variable remains: {variable}")
        if PINNED_COMMIT.search(text):
            errors.append(f"[{rel}] pinned commit or detached checkout remains")
        for line_no, line in enumerate(text.splitlines(), 1):
            if MAIN_ONLY.search(line):
                errors.append(f"[{rel}:{line_no}] describes a feature as main-only")
            if any(pattern.search(line) for pattern in MISSING_FEATURE):
                errors.append(f"[{rel}:{line_no}] says a release lacks a feature")
            for found in sorted(set(BARE_VERSION.findall(line)) - {version}):
                errors.append(f"[{rel}:{line_no}] stale version {found} (expected {version})")


def _option(args: list[str], *names: str) -> str | None:
    for i, arg in enumerate(args[:-1]):
        if arg in names:
            return args[i + 1]
    return None


def _inside(path: str, root: str) -> bool:
    path, root = (str(pathlib.PurePosixPath(p.removeprefix("./"))) for p in (path, root))
    return root == "." or path == root or path.startswith(root.rstrip("/") + "/")


def check_delivery_handoff(rel: str, text: str, errors: list[str]) -> None:
    """The trusted report travels apart from a folder used only for this delivery."""
    outputs: dict[str, int] = {}
    delivery: list[tuple[int, str]] = []
    fenced = False
    for line_no, line in enumerate(text.splitlines(), 1):
        if line.lstrip().startswith("```"):
            fenced = not fenced
            continue
        plain = re.sub(r"<[^>]+>", " ", line.replace("`", " "))
        if "[--issues-only] [--json]" in plain:
            errors.append(f"[{rel}:{line_no}] verify-delivery lists --issues-only and --json as combinable")
        spans = [line] if fenced else re.findall(r"`([^`]+)`|<code>(.*?)</code>", line)
        for span in spans:
            span = span if isinstance(span, str) else "".join(span)
            match = re.search(r"pixelpatch\s.*", span.split("#")[0])
            if not match:
                continue
            args = match.group(0).split()
            if args[1:2] == ["verify-delivery"]:
                report, root = _option(args, "--report"), _option(args, "--root")
                if report and root and _inside(report, root):
                    errors.append(f"[{rel}:{line_no}] verify-delivery reads its report from inside --root {root}")
                if "--issues-only" in args and "--json" in args:
                    errors.append(f"[{rel}:{line_no}] verify-delivery combines --issues-only and --json")
            if args[1:2] == ["batch"]:
                out = _option(args, "-o", "--output-dir")
                if not out:
                    continue
                out = str(pathlib.PurePosixPath(out.removeprefix("./")))
                outputs[out] = outputs.get(out, 0) + 1
                if "--include-delivery" in args:
                    delivery.append((line_no, out))
                    report = _option(args, "--audit-report")
                    if report and _inside(report, out):
                        errors.append(f"[{rel}:{line_no}] delivery report is written inside the output folder {out}")
    # A delivery folder shared with another example ships files its report omits.
    for line_no, out in delivery:
        if outputs[out] > 1:
            errors.append(f"[{rel}:{line_no}] delivery output folder {out} is reused by another batch example")


def check_public_copy(errors: list[str]) -> None:
    """Privacy scope, delivery handoff, flag matrix and KB unit in public copy."""
    for rel in (*GUIDES, *SITE):
        text = read_text(rel)
        for line_no, line in enumerate(text.splitlines(), 1):
            for found in sorted(set(m.group(0) for m in UNCONDITIONAL_PRIVACY.finditer(line))):
                errors.append(f"[{rel}:{line_no}] unconditional privacy claim: {found}")
            cells = line.split("|")
            if (line.startswith("|") and "`--issues-only`" in line
                    and re.search(r"`(?:audit|export-pack)\b", line)
                    and "verify-delivery" not in line
                    and not any(scope in line for scope in ISSUES_ONLY_SCOPE)
                    and len(cells) > 3):
                errors.append(f"[{rel}:{line_no}] matrix offers --issues-only beside audit/export-pack "
                              "without limiting it to batch")
        check_delivery_handoff(rel, text, errors)
    for rel, unit in KB_UNIT.items():
        if unit not in read_text(rel):
            errors.append(f"[{rel}] state the KB unit: {unit}")


def check_version_consistency(version: str, errors: list[str]) -> None:
    expected_tag = f"v{version}"
    checked_files = [
        ".github/workflows/release.yml",
        "scripts/capture_showcase.mjs",
        "README.md",
        "README.zh-CN.md",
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
    check_install_guides(version, errors)
    check_public_copy(errors)

    if errors:
        print(f"Asset & consistency check FAILED ({len(errors)} issue(s)):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(f"Asset & consistency check PASSED (version v{version}).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
