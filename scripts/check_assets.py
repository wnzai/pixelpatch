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
# Verified by running both preview guides. See RELEASING.md before changing this.
VERIFIED_PREVIEW_REVISION = "fb46aa3ac531c3dfb7cf41885e61c45253c94a0d"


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
    command = f"cargo install --git https://github.com/wnzai/pixelpatch --tag v{version} --locked"
    site = read_text("site/app.js")
    site_html = read_text("site/index.html")
    if command not in site:
        errors.append("[site/app.js] expected the tagged Cargo install command")

    previews = []
    local_suggestions = []
    for rel in ("README.md", "README.zh-CN.md"):
        text = read_text(rel)
        if command not in text:
            errors.append(f"[{rel}] expected the tagged Cargo install command")
        sections = re.split(r"(?m)^## ", text)
        preview = next((s for s in sections if re.match(r"[^\n]*fixed preview", s, re.IGNORECASE) or re.match(r"[^\n]*固定预览", s)), "")
        if not preview:
            previews.append(None)
            continue

        block = re.search(r"```sh\n(.*?)\n```", preview, re.DOTALL)
        code = block[1] if block else ""
        previews.append(code)
        # Only the separate main checkout can demonstrate the new flag.
        local = re.search(r"```sh\n(next=\$\(mktemp -d\).*?)\n```", preview, re.DOTALL)
        local_code = local[1] if local else ""
        local_suggestions.append(local_code)
        reuse = re.search(r"(?:If you already ran|如果已执行).*?```sh\n(\"\$work/source/target/release/pixelpatch\" suggest .*?)\n```", preview, re.DOTALL)
        reuse_code = reuse[1] if reuse else ""
        reuse_expected = '\"$work/source/target/release/pixelpatch\" suggest \"提亮\" --local-only --json'
        if reuse_code != reuse_expected:
            errors.append(f"[{rel}] expected fixed-preview binary reuse command")
        if ("Only choose the isolated path below" not in preview and
                "只有尚未构建固定预览" not in preview):
            errors.append(f"[{rel}] expected guidance before isolated local-only path")
        if "--local-only" in preview:
            binary = '"$next/target/release/pixelpatch"'
            steps = [
                "next=$(mktemp -d) &&",
                'git clone --no-checkout https://github.com/wnzai/pixelpatch.git "$next/source" &&',
                'cd "$next/source" &&',
                'git checkout --detach fb46aa3ac531c3dfb7cf41885e61c45253c94a0d &&',
                'cargo build --release --locked --target-dir "$next/target" &&',
                f"{binary} suggest --help | grep -F -- '--local-only' &&",
                f'{binary} suggest "提亮" --local-only --json',
            ]
            if local_code.splitlines() != steps:
                errors.append(f"[{rel}] expected an isolated fixed preview build and local-only capability check")
        pinned = preview.replace(local_code, "", 1) if local_code else preview
        if (pinned.count("cargo build") != 1 or text.count("./target/release/pixelpatch serve") != 1
                or text.count("git checkout --detach") != 2):
            errors.append(f"[{rel}] use only the pinned preview build and server")
        controls = {
            "README.md": ("Local Multi-File Batch", "Run & Audit", "Download complete batch ZIP"),
            "README.zh-CN.md": ("本地批处理", "处理并审计", "下载本批完整 ZIP"),
        }[rel]
        if not all(control in preview for control in controls) or "$work/input/a/cover.png" not in preview:
            errors.append(f"[{rel}] expected a Studio batch check for the complete ZIP")
        steps = (
            "work=$(mktemp -d)", 'git clone --no-checkout https://github.com/wnzai/pixelpatch.git "$work/source"',
            'cd "$work/source"', "cargo build --release --locked --target-dir target",
            "./target/release/pixelpatch batch --help", "grep -F -- '--verify-existing'",
            './target/release/pixelpatch batch -i "$work/input" -o "$work/out" --recursive',
            "grep -F -- '[skipped] a/cover.png'", "grep -F -- '[written] b/cover.png'",
            "./target/release/pixelpatch serve --port 0",
        )
        checkouts = [line.strip() for line in code.splitlines() if "git checkout" in line]
        if checkouts != [f"git checkout --detach {VERIFIED_PREVIEW_REVISION} &&"]:
            errors.append(f"[{rel}] expected verified preview revision {VERIFIED_PREVIEW_REVISION}")
        if not all(step in code for step in steps) or "cargo install" in code:
            errors.append(f"[{rel}] expected an isolated, pinned main build and capability checks")
    if previews[0] != previews[1]:
        errors.append("README preview commands must match across languages")
    if len(set(local_suggestions)) > 1:
        errors.append("README local-only commands must match across languages")
    if bool(previews[0]) != ('"hero.preview"' in site):
        errors.append("Site release notice and README previews disagree")
    site_html = read_text("site/index.html")
    if previews[0] and (site.count('"hero.preview"') != 2 or
                        'data-i18n="hero.preview"' not in site_html):
        errors.append("Expected a bilingual site release notice and HTML fallback")
    if 'id="heroPreviewLink"' not in site_html or 'README.md#try-fixed-preview-features' not in site_html:
        errors.append("Expected English fixed preview guide link")
    if 'heroPreviewLink.href' not in site or 'README.zh-CN.md#试用固定预览功能' not in site:
        errors.append("Expected language-specific fixed preview guide links")
    expected_preview_switch = 'activeLang === "zh"\n        ? "https://github.com/wnzai/pixelpatch/blob/main/README.zh-CN.md#试用固定预览功能"\n        : "https://github.com/wnzai/pixelpatch/blob/main/README.md#try-fixed-preview-features"'
    if expected_preview_switch not in site:
        errors.append("Expected language-specific fixed preview guide link mapping")
    hero_terms = ("complete batch ZIP", "complete export-pack ZIP", "offline local suggestions",
                  "pre-publication guards", "tab drafts")
    hero_zh_terms = ("完整批次 ZIP", "完整套图 ZIP", "离线本地建议", "写前保护", "标签页草稿")
    if not all(term in site for term in hero_terms) or not all(term in site_html for term in hero_terms) or not all(term in site for term in hero_zh_terms):
        errors.append("Site bilingual hero preview feature list is incomplete")
    expected_headings = {
        "README.md": "## Try fixed preview features",
        "README.zh-CN.md": "## 试用固定预览功能",
    }
    for rel, heading in expected_headings.items():
        text = read_text(rel)
        if len(re.findall(r"(?m)^" + re.escape(heading) + r"$", text)) != 1:
            errors.append(f"[{rel}] expected exact fixed preview heading")
    if "#try-fixed-preview-features" not in read_text("site/index.html") or "#试用固定预览功能" not in site:
        errors.append("Site fixed preview links must match both guide headings")
    for rel in ("README.md", "README.zh-CN.md"):
        text = read_text(rel)
        if "--local-only" in text:
            declaration = ("fixed preview and current `main` build support `--local-only`"
                           if rel == "README.md" else "固定预览和当前 `main` 构建支持 `--local-only`")
            if declaration not in text:
                errors.append(f"[{rel}] local-only must mention the fixed preview")
            if "only the current `main` build supports `--local-only`" in text or "仅当前 `main` 构建支持 `--local-only`" in text:
                errors.append(f"[{rel}] local-only must mention the fixed preview")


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

    if errors:
        print(f"Asset & consistency check FAILED ({len(errors)} issue(s)):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(f"Asset & consistency check PASSED (version v{version}).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
