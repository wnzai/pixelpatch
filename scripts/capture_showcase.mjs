#!/usr/bin/env node
/**
 * PixelPatch Showcase Asset Generator (Headless Chrome + Real `pixelpatch serve` & CLI)
 *
 * Generates:
 *  1. Framed Mac window screenshots (1440px light & dark) -> docs/mac-studio-{light,dark}.png
 *  2. Fresh raw v0.4.7 Studio screenshots -> docs/studio-screenshot.png, docs/studio-batch-screenshot.png
 *  3. Framed iPhone screenshots (390px mobile: compare, export, Xiaohongshu 3:4 + target_kb) -> docs/iphone-{compare,export,xhs-targetkb}.png
 *  4. Honest unsupported_hints capture ("证件照换蓝底") -> docs/studio-unsupported-hint.png
 *  5. Real before/after preset comparison pairs (4 presets) -> site/assets/compare/*.png
 *     and compact 2x2 showcase wall -> docs/presets-before-after.png
 *  6. Real Studio interactive workflow animated WebP (<=3MB, Cmd+V paste + no-crop pad_square) -> docs/studio-demo.webp
 *  7. Refreshed 1200x630 OG preview card -> site/assets/og-preview.png
 *
 * All "After" images are genuine unmodified outputs of `./target/release/pixelpatch apply`.
 */

import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import net from "node:net";
import { createRequire } from "node:module";
import { execFileSync, spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");
const BIN = path.join(ROOT, "target", "release", "pixelpatch");
const DOCS = path.join(ROOT, "docs");
const SITE_ASSETS = path.join(ROOT, "site", "assets");
const COMPARE_DIR = path.join(SITE_ASSETS, "compare");

function loadPlaywright() {
  const candidates = [
    process.env.PLAYWRIGHT_PATH,
    "playwright",
    "/opt/homebrew/lib/node_modules/@playwright/cli/node_modules/playwright",
    "/usr/local/lib/node_modules/@playwright/cli/node_modules/playwright",
  ].filter(Boolean);
  for (const mod of candidates) {
    try {
      return require(mod);
    } catch {
      // try next
    }
  }
  throw new Error(
    "Playwright not found. Set PLAYWRIGHT_PATH or install playwright / @playwright/cli."
  );
}

function findChromeExecutable() {
  const candidates = [
    process.env.CHROME_PATH,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ].filter(Boolean);
  for (const p of candidates) {
    if (fs.existsSync(p)) return p;
  }
  return undefined;
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address();
      srv.close(() => resolve(addr.port));
    });
    srv.on("error", reject);
  });
}

async function waitForHealth(url, timeoutMs = 15000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(`${url}/api/health`);
      if (res.ok) return await res.json();
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for ${url}/api/health`);
}

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function toDataUri(filePath, mime = "image/png") {
  const b64 = fs.readFileSync(filePath).toString("base64");
  return `data:${mime};base64,${b64}`;
}

function fmtKb(bytes) {
  return `${(bytes / 1024).toFixed(1)} KB`;
}

// ---------------------------------------------------------------------------
// 1. Deterministic zero-copyright studio fixtures (for real preset comparisons)
// ---------------------------------------------------------------------------

async function renderHtmlFixture(browser, html, width, height, outPath) {
  const page = await browser.newPage({
    viewport: { width, height },
    deviceScaleFactor: 1,
  });
  await page.setContent(html, { waitUntil: "load" });
  await page.screenshot({ path: outPath, type: "png" });
  await page.close();
}

function buildProductFixtureHtml() {
  // Dim, slightly underexposed studio tabletop shot of a minimalist matte-black camera lens & metallic dial
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { width: 1200px; height: 800px; overflow: hidden; background: #8f96a0; }
</style></head><body>
<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" viewBox="0 0 1200 800">
  <defs>
    <linearGradient id="wall" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#9ca3ad"/>
      <stop offset="100%" stop-color="#7c838d"/>
    </linearGradient>
    <linearGradient id="table" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#737983"/>
      <stop offset="100%" stop-color="#5d636c"/>
    </linearGradient>
    <radialGradient id="vignette" cx="50%" cy="46%" r="68%">
      <stop offset="0%" stop-color="#ffffff" stop-opacity="0.06"/>
      <stop offset="100%" stop-color="#1b1e24" stop-opacity="0.32"/>
    </radialGradient>
    <linearGradient id="bodyGrad" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#484d57"/>
      <stop offset="48%" stop-color="#2e323a"/>
      <stop offset="100%" stop-color="#1f2228"/>
    </linearGradient>
    <linearGradient id="topPlate" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#9ba2ac"/>
      <stop offset="32%" stop-color="#c0c6cf"/>
      <stop offset="68%" stop-color="#8b929d"/>
      <stop offset="100%" stop-color="#69707a"/>
    </linearGradient>
    <radialGradient id="lensGlass" cx="38%" cy="34%" r="62%">
      <stop offset="0%" stop-color="#6c8aa6"/>
      <stop offset="28%" stop-color="#35485d"/>
      <stop offset="65%" stop-color="#1c2530"/>
      <stop offset="100%" stop-color="#11151b"/>
    </radialGradient>
    <linearGradient id="ringMetal" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#8e96a1"/>
      <stop offset="50%" stop-color="#3a3f48"/>
      <stop offset="100%" stop-color="#757d88"/>
    </linearGradient>
    <filter id="softShadow" x="-30%" y="-30%" width="160%" height="160%">
      <feGaussianBlur stdDeviation="18"/>
    </filter>
  </defs>

  <!-- Studio backdrop & tabletop -->
  <rect width="1200" height="540" fill="url(#wall)"/>
  <rect y="540" width="1200" height="260" fill="url(#table)"/>
  <line x1="0" y1="540" x2="1200" y2="540" stroke="#666c75" stroke-width="2"/>

  <!-- Ground shadow -->
  <ellipse cx="608" cy="596" rx="285" ry="42" fill="#21252c" opacity="0.55" filter="url(#softShadow)"/>

  <!-- Minimalist Rangefinder Camera Body -->
  <g transform="translate(310, 210)">
    <!-- Shutter dial & hot shoe -->
    <rect x="74" y="-22" width="66" height="24" rx="4" fill="url(#topPlate)" stroke="#555b65" stroke-width="1.5"/>
    <rect x="438" y="-32" width="54" height="34" rx="5" fill="url(#topPlate)" stroke="#555b65" stroke-width="1.5"/>
    <rect x="454" y="-44" width="22" height="14" rx="3" fill="#b4bac3"/>
    <rect x="242" y="-16" width="96" height="18" rx="3" fill="#5e646e"/>

    <!-- Top aluminum plate -->
    <path d="M 28 0 H 552 Q 580 0 580 28 V 88 H 0 V 28 Q 0 0 28 0 Z" fill="url(#topPlate)"/>
    <!-- Viewfinder window -->
    <rect x="46" y="22" width="74" height="44" rx="6" fill="#232830" stroke="#5a616c" stroke-width="2"/>
    <rect x="54" y="29" width="58" height="30" rx="3" fill="#3a4c5e"/>
    <path d="M 58 33 L 84 33 L 68 55 L 58 55 Z" fill="#90abc4" opacity="0.32"/>

    <!-- Accent dot & engraving -->
    <circle cx="486" cy="44" r="11" fill="#9c4b45"/>
    <text x="150" y="52" fill="#464c55" font-family="-apple-system, Helvetica, sans-serif" font-size="18" font-weight="600" letter-spacing="4">MODEL M-03</text>

    <!-- Main leatherette body -->
    <path d="M 0 88 H 580 V 352 Q 580 380 552 380 H 28 Q 0 380 0 352 Z" fill="url(#bodyGrad)"/>
    <!-- Grip accent strip -->
    <rect x="28" y="114" width="84" height="236" rx="10" fill="#262930" stroke="#3b404a" stroke-width="1.5"/>

    <!-- Precision lens barrel -->
    <circle cx="316" cy="236" r="148" fill="#181b20" stroke="#7d8590" stroke-width="3"/>
    <circle cx="316" cy="236" r="134" fill="url(#ringMetal)"/>
    <circle cx="316" cy="236" r="118" fill="#22262d" stroke="#535a66" stroke-width="2"/>
    <circle cx="316" cy="236" r="102" fill="#16191e" stroke="#424852" stroke-width="1.5"/>
    <!-- Lens optics -->
    <circle cx="316" cy="236" r="82" fill="url(#lensGlass)"/>
    <circle cx="316" cy="236" r="56" fill="none" stroke="#5a738c" stroke-width="1.5" opacity="0.45"/>
    <circle cx="316" cy="236" r="28" fill="#0d1117" opacity="0.85"/>
    <!-- Subtle specular reflection on glass -->
    <ellipse cx="288" cy="204" rx="22" ry="12" transform="rotate(-28 288 204)" fill="#bfd6ea" opacity="0.28"/>
    <circle cx="348" cy="264" r="7" fill="#7aa6cc" opacity="0.3"/>
    <!-- Fine lens text markings -->
    <text x="316" y="144" text-anchor="middle" fill="#a2aab6" font-family="ui-monospace, Menlo, monospace" font-size="11" letter-spacing="2">35MM  1:1.4  ASPH</text>
    <text x="316" y="336" text-anchor="middle" fill="#8d95a1" font-family="ui-monospace, Menlo, monospace" font-size="10" letter-spacing="1.5">OPTICAL · ZERO UPLOAD</text>
  </g>

  <!-- Subtle dim flat exposure veil so real Rust pipeline visibly rescues it -->
  <rect width="1200" height="800" fill="url(#vignette)"/>
  <rect width="1200" height="800" fill="#6b727d" opacity="0.16"/>
</svg>
</body></html>`;
}

function buildDocumentFixtureHtml() {
  // Dimly photographed paper invoice/spec sheet with gray desk edge and uneven shadow falloff
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    width: 1200px; height: 800px; overflow: hidden;
    background: linear-gradient(135deg, #62666d 0%, #4d5157 100%);
    display: flex; align-items: center; justify-content: center;
    font-family: -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif;
    position: relative;
  }
  .paper {
    width: 1020px; height: 700px;
    background: linear-gradient(148deg, #c2c5ca 0%, #aeb3ba 58%, #969ba4 100%);
    box-shadow: 0 22px 48px rgba(0,0,0,0.34);
    padding: 52px 62px;
    color: #3a3e45;
    position: relative;
  }
  .paper::after {
    content: "";
    position: absolute; inset: 0;
    background: radial-gradient(circle at 82% 85%, rgba(35,38,44,0.28), transparent 58%);
    pointer-events: none;
  }
  .head {
    display: flex; justify-content: space-between; align-items: flex-start;
    border-bottom: 2px solid #595e66; padding-bottom: 18px; margin-bottom: 28px;
  }
  .title { font-size: 28px; font-weight: 700; letter-spacing: -0.02em; color: #30343b; }
  .sub { font-size: 13px; color: #545962; margin-top: 4px; font-family: ui-monospace, Menlo, monospace; }
  .meta { text-align: right; font-family: ui-monospace, Menlo, monospace; font-size: 13px; line-height: 1.7; color: #454a52; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 28px; margin-bottom: 28px; font-size: 14px; line-height: 1.6; }
  .label { font-family: ui-monospace, Menlo, monospace; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: #5b6069; margin-bottom: 6px; }
  table { width: 100%; border-collapse: collapse; margin-top: 8px; font-size: 14px; }
  th, td { text-align: left; padding: 11px 10px; border-bottom: 1px solid #8a9099; }
  th { font-family: ui-monospace, Menlo, monospace; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: #4f545d; border-bottom: 1.5px solid #5c616a; }
  td.num, th.num { text-align: right; font-family: ui-monospace, Menlo, monospace; }
  .summary {
    margin-top: 28px; display: flex; justify-content: space-between; align-items: flex-end;
    padding-top: 18px; border-top: 1.5px solid #636870;
  }
  .stamp {
    border: 2px solid #565c66; padding: 6px 14px; font-family: ui-monospace, Menlo, monospace;
    font-size: 12px; font-weight: 700; letter-spacing: 0.12em; color: #494e56;
  }
  .total { font-size: 22px; font-weight: 700; font-family: ui-monospace, Menlo, monospace; color: #2f333a; }
</style></head><body>
  <div class="paper">
    <div class="head">
      <div>
        <div class="title">DELIVERY AUDIT SPECIFICATION</div>
        <div class="sub">PIXELPATCH LOCAL PIPELINE · REF #PP-2026-031</div>
      </div>
      <div class="meta">
        <div>DATE: 2026-12-24</div>
        <div>PROFILE: ECOMMERCE</div>
        <div>EXIF POLICY: STRIP ALL</div>
      </div>
    </div>
    <div class="grid">
      <div>
        <div class="label">Source Asset</div>
        <div>Deterministic Local Capture (PNG · sRGB)<br/>Zero external network transfer verified</div>
      </div>
      <div>
        <div class="label">Verification Notes</div>
        <div>Captured under low ambient desk light.<br/>Run <code>document-scan</code> for high-contrast monochrome legibility.</div>
      </div>
    </div>
    <table>
      <thead>
        <tr><th>Gate Check</th><th>Policy Target</th><th>Engine</th><th class="num">Status</th></tr>
      </thead>
      <tbody>
        <tr><td>Metadata Strip (EXIF / GPS / XMP)</td><td>0 retained chunks</td><td>Pure Rust</td><td class="num">PASS</td></tr>
        <tr><td>Upscale Risk Guard</td><td>&lt;= 1.5x scale factor</td><td>Deterministic</td><td class="num">PASS</td></tr>
        <tr><td>Byte Budget Enforcement</td><td>&lt;= 500 KB per deliverable</td><td>Strict Gate</td><td class="num">PASS</td></tr>
        <tr><td>Recipe Reproducibility</td><td>Bit-identical SHA-256</td><td>Version 1 JSON</td><td class="num">PASS</td></tr>
      </tbody>
    </table>
    <div class="summary">
      <div class="stamp">VERIFIED · LOCALHOST ONLY</div>
      <div class="total">4 / 4 GATES PASSED</div>
    </div>
  </div>
</body></html>`;
}

function buildAvatarFixtureHtml() {
  // Wide 1200x800 slightly dim editorial portrait studio frame -> social-avatar center-crops 1:1 to 512x512 + brightens/crisps
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { width: 1200px; height: 800px; overflow: hidden; }
</style></head><body>
<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" viewBox="0 0 1200 800">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#8b96a6"/>
      <stop offset="50%" stop-color="#758091"/>
      <stop offset="100%" stop-color="#5d6675"/>
    </linearGradient>
    <radialGradient id="halo" cx="50%" cy="44%" r="36%">
      <stop offset="0%" stop-color="#c9d3e0" stop-opacity="0.5"/>
      <stop offset="100%" stop-color="#6a7485" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="coat" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#313844"/>
      <stop offset="100%" stop-color="#1f242d"/>
    </linearGradient>
    <linearGradient id="skin" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#d5b39b"/>
      <stop offset="100%" stop-color="#b59078"/>
    </linearGradient>
  </defs>
  <rect width="1200" height="800" fill="url(#bg)"/>
  <!-- Subtle architectural studio wall panels on left/right (cropped away by 1:1 center-crop) -->
  <rect x="64" y="68" width="210" height="664" rx="8" fill="#687282" opacity="0.45"/>
  <rect x="926" y="68" width="210" height="664" rx="8" fill="#687282" opacity="0.45"/>
  <circle cx="600" cy="360" r="320" fill="url(#halo)"/>

  <!-- Clean geometric editorial studio portrait centered in 1200x800 -->
  <g transform="translate(600, 405)">
    <!-- Shoulders & minimalist studio jacket -->
    <path d="M -215 395 C -210 215 -140 155 -68 140 L 68 140 C 140 155 210 215 215 395 Z" fill="url(#coat)"/>
    <path d="M -52 140 L 0 215 L 52 140 Z" fill="#cfd6df"/>
    <!-- Neck -->
    <rect x="-38" y="72" width="76" height="82" rx="28" fill="#ba957d"/>
    <!-- Head -->
    <ellipse cx="0" cy="-42" rx="108" ry="132" fill="url(#skin)"/>
    <!-- Hair silhouette -->
    <path d="M -112 -52 C -114 -148 -58 -194 6 -192 C 74 -190 116 -140 112 -46 C 98 -108 58 -126 -4 -124 C -62 -122 -96 -96 -112 -52 Z" fill="#232832"/>
    <!-- Minimalist glasses -->
    <g stroke="#222730" stroke-width="5.5" fill="rgba(220,234,248,0.16)">
      <rect x="-82" y="-66" width="66" height="44" rx="14"/>
      <rect x="16" y="-66" width="66" height="44" rx="14"/>
      <line x1="-16" y1="-44" x2="16" y2="-44"/>
    </g>
    <!-- Subtle eyes & expression -->
    <circle cx="-48" cy="-44" r="6" fill="#222730"/>
    <circle cx="48" cy="-44" r="6" fill="#222730"/>
    <path d="M -24 22 Q 0 36 24 22" fill="none" stroke="#6c5144" stroke-width="4" stroke-linecap="round"/>
  </g>

  <!-- Subtle camera crop guides in margins to show 3:2 wide framing -->
  <g stroke="#d2dae4" stroke-opacity="0.3" stroke-width="1.5" fill="none">
    <path d="M 48 96 V 48 H 96"/>
    <path d="M 1152 96 V 48 H 1104"/>
    <path d="M 48 704 V 752 H 96"/>
    <path d="M 1152 704 V 752 H 1104"/>
  </g>
  <!-- Flat exposure haze so Rust auto_level + contrast + sharpen visibly pops -->
  <rect width="1200" height="800" fill="#5e6775" opacity="0.18"/>
</svg>
</body></html>`;
}

// ---------------------------------------------------------------------------
// 2. Clean SVG/CSS Device Frame Wrappers (Mac Window & iPhone)
// ---------------------------------------------------------------------------

async function renderMacFrame(browser, screenshotPath, outPath, { theme = "light", urlLabel, innerWidth = 1440, innerHeight = 900 }) {
  const isDark = theme === "dark";
  const pageBg = isDark ? "#0B0B0E" : "#F8FAFC";
  const winBorder = isDark ? "#2A2E39" : "#CBD5E1";
  const titleBg = isDark ? "#14161D" : "#FFFFFF";
  const titleBorder = isDark ? "#232630" : "#E5E7EB";
  const pillBg = isDark ? "#1C1F29" : "#F1F5F9";
  const pillText = isDark ? "#A1A8B8" : "#475569";
  const badgeBorder = isDark ? "#2C3140" : "#E2E8F0";
  const badgeText = isDark ? "#94A3B8" : "#64748B";
  const shadow = isDark
    ? "0 32px 80px rgba(0, 0, 0, 0.72), 0 0 0 1px rgba(255,255,255,0.04)"
    : "0 24px 64px rgba(10, 10, 10, 0.12), 0 4px 16px rgba(10, 10, 10, 0.05)";
  const imgUri = toDataUri(screenshotPath);
  const padX = 96;
  const padY = 80;
  const outerW = innerWidth + padX;
  const outerH = innerHeight + 40 + padY;

  const html = `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    width: ${outerW}px; height: ${outerH}px;
    background: ${pageBg};
    display: flex; align-items: center; justify-content: center;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter", sans-serif;
    -webkit-font-smoothing: antialiased;
  }
  .mac-window {
    width: ${innerWidth}px;
    border-radius: 14px;
    overflow: hidden;
    border: 1px solid ${winBorder};
    background: ${titleBg};
    box-shadow: ${shadow};
  }
  .mac-titlebar {
    height: 40px;
    padding: 0 16px;
    background: ${titleBg};
    border-bottom: 1px solid ${titleBorder};
    display: grid;
    grid-template-columns: 160px 1fr 160px;
    align-items: center;
  }
  .lights {
    display: inline-flex; align-items: center; gap: 8px;
  }
  .lights span {
    width: 12px; height: 12px; border-radius: 50%; display: block;
  }
  .l-red { background: #FF5F57; box-shadow: inset 0 0 0 0.5px rgba(0,0,0,0.16); }
  .l-yel { background: #FEBC2E; box-shadow: inset 0 0 0 0.5px rgba(0,0,0,0.16); }
  .l-grn { background: #28C840; box-shadow: inset 0 0 0 0.5px rgba(0,0,0,0.16); }
  .url-pill {
    justify-self: center;
    height: 24px;
    padding: 0 14px;
    border-radius: 6px;
    background: ${pillBg};
    color: ${pillText};
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11.5px;
    display: inline-flex; align-items: center; gap: 7px;
  }
  .url-dot {
    width: 6px; height: 6px; border-radius: 50%; background: #16A34A;
  }
  .right-tag {
    justify-self: end;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 10px;
    letter-spacing: 0.05em;
    color: ${badgeText};
    border: 1px solid ${badgeBorder};
    border-radius: 4px;
    padding: 2px 7px;
  }
  .mac-body img {
    display: block;
    width: ${innerWidth}px;
    height: ${innerHeight}px;
  }
</style></head><body>
  <div class="mac-window">
    <div class="mac-titlebar">
      <div class="lights"><span class="l-red"></span><span class="l-yel"></span><span class="l-grn"></span></div>
      <div class="url-pill"><i class="url-dot"></i><span>${urlLabel}</span></div>
      <div class="right-tag">127.0.0.1 · LOCAL</div>
    </div>
    <div class="mac-body"><img src="${imgUri}" /></div>
  </div>
</body></html>`;

  const page = await browser.newPage({
    viewport: { width: outerW, height: outerH },
    deviceScaleFactor: 1,
  });
  await page.setContent(html, { waitUntil: "load" });
  await page.screenshot({ path: outPath, type: "png" });
  await page.close();
}

async function renderIphoneFrame(browser, screenshotPath, outPath, { theme = "light", caption }) {
  const isDark = theme === "dark";
  const pageBg = isDark ? "#0B0B0E" : "#F8FAFC";
  const statusBg = isDark ? "#0B0B0E" : "#FFFFFF";
  const statusFg = isDark ? "#F8FAFC" : "#0A0A0A";
  const capColor = isDark ? "#A1A8B8" : "#475569";
  const shadow = isDark
    ? "0 30px 70px rgba(0,0,0,0.78)"
    : "0 24px 60px rgba(10,10,10,0.16), 0 4px 14px rgba(10,10,10,0.06)";
  const imgUri = toDataUri(screenshotPath);

  const html = `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    width: 470px; height: 960px;
    background: ${pageBg};
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 16px;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter", sans-serif;
    -webkit-font-smoothing: antialiased;
  }
  .phone-shell {
    position: relative;
    width: 418px;
    padding: 14px;
    border-radius: 56px;
    background: linear-gradient(155deg, #2b2f38 0%, #14161b 52%, #242830 100%);
    box-shadow: ${shadow}, inset 0 0 0 1.5px rgba(255,255,255,0.14);
  }
  .phone-screen {
    width: 390px;
    border-radius: 44px;
    overflow: hidden;
    background: ${statusBg};
    border: 1px solid rgba(0,0,0,0.35);
    display: flex; flex-direction: column;
  }
  .status-bar {
    height: 44px;
    padding: 0 26px;
    background: ${statusBg};
    color: ${statusFg};
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    font-size: 13px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .island {
    width: 108px; height: 28px;
    border-radius: 999px;
    background: #050507;
    justify-self: center;
  }
  .status-icons {
    justify-self: end;
    display: inline-flex; align-items: center; gap: 6px;
  }
  .screen-content {
    width: 390px;
    height: 760px;
    overflow: hidden;
    background: ${statusBg};
  }
  .screen-content img {
    display: block;
    width: 390px;
    height: 760px;
    object-fit: cover;
    object-position: top;
  }
  .home-bar-wrap {
    height: 22px;
    background: ${statusBg};
    display: flex; align-items: center; justify-content: center;
  }
  .home-bar {
    width: 126px; height: 4px; border-radius: 999px;
    background: ${isDark ? "rgba(248,250,252,0.36)" : "rgba(10,10,10,0.24)"};
  }
  .caption {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11.5px;
    color: ${capColor};
    letter-spacing: 0.02em;
  }
</style></head><body>
  <div class="phone-shell">
    <div class="phone-screen">
      <div class="status-bar">
        <span>9:41</span>
        <div class="island"></div>
        <div class="status-icons">
          <svg width="16" height="11" viewBox="0 0 16 11" fill="currentColor"><rect x="0" y="7" width="2.5" height="4" rx="0.6"/><rect x="4" y="5" width="2.5" height="6" rx="0.6"/><rect x="8" y="2.5" width="2.5" height="8.5" rx="0.6"/><rect x="12" y="0" width="2.5" height="11" rx="0.6"/></svg>
          <svg width="22" height="11" viewBox="0 0 22 11" fill="none"><rect x="0.7" y="0.7" width="18" height="9.6" rx="2.3" stroke="currentColor" stroke-width="1.2"/><rect x="2.6" y="2.6" width="14.2" height="5.8" rx="1" fill="currentColor"/><rect x="19.8" y="3.5" width="1.6" height="4" rx="0.7" fill="currentColor"/></svg>
        </div>
      </div>
      <div class="screen-content"><img src="${imgUri}" /></div>
      <div class="home-bar-wrap"><div class="home-bar"></div></div>
    </div>
  </div>
  <div class="caption">${caption}</div>
</body></html>`;

  const page = await browser.newPage({
    viewport: { width: 470, height: 960 },
    deviceScaleFactor: 2,
  });
  await page.setContent(html, { waitUntil: "load" });
  await page.screenshot({ path: outPath, type: "png" });
  await page.close();
}

// ---------------------------------------------------------------------------
// 3. Combined 2x2 Real Before/After Presets Wall
// ---------------------------------------------------------------------------

async function renderPresetsWall(browser, items, outPath) {
  const cardsHtml = items
    .map((item) => {
      const beforeUri = toDataUri(item.beforePath);
      const afterUri = toDataUri(item.afterPath);
      return `
      <div class="card">
        <div class="card-head">
          <div class="head-top">
            <div class="head-left">
              <span class="preset-code">--preset ${item.id}</span>
              <span class="preset-title">${item.title}</span>
            </div>
            <div class="head-metrics"><strong>${item.ms}</strong></div>
          </div>
          <div class="head-metrics">
            <span>${item.dims}</span>
            <span class="sep">·</span>
            <span>${item.sizeDelta}</span>
          </div>
        </div>
        <div class="pair">
          <div class="pane">
            <span class="pill pill-before">BEFORE</span>
            <div class="img-box"><img src="${beforeUri}" /></div>
          </div>
          <div class="arrow" aria-hidden="true">→</div>
          <div class="pane">
            <span class="pill pill-after">AFTER · RUST</span>
            <div class="img-box"><img src="${afterUri}" /></div>
          </div>
        </div>
      </div>`;
    })
    .join("\n");

  const html = `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    width: 1440px; height: 736px;
    background: #FFFFFF;
    color: #0A0A0A;
    padding: 26px 34px 26px;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", "Inter", sans-serif;
    -webkit-font-smoothing: antialiased;
    display: flex; flex-direction: column; gap: 16px;
  }
  .wall-head {
    display: flex; justify-content: space-between; align-items: baseline;
    border-bottom: 1px solid #E5E7EB; padding-bottom: 12px;
  }
  .wall-head h1 {
    font-size: 22px; font-weight: 700; letter-spacing: -0.03em;
  }
  .wall-head p {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 12px; color: #64748B;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }
  .card {
    border: 1px solid #E5E7EB;
    border-radius: 12px;
    background: #F8FAFC;
    padding: 12px 14px 14px;
    display: flex; flex-direction: column; gap: 10px;
  }
  .card-head {
    display: flex; flex-direction: column; gap: 6px;
  }
  .head-top {
    display: flex; justify-content: space-between; align-items: center; gap: 10px;
  }
  .head-left { display: flex; align-items: center; gap: 9px; min-width: 0; }
  .preset-code {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11px; font-weight: 600;
    background: #0A0A0A; color: #FFFFFF;
    padding: 3px 8px; border-radius: 5px;
    white-space: nowrap; flex-shrink: 0;
  }
  .preset-title { font-size: 14px; font-weight: 650; letter-spacing: -0.015em; white-space: nowrap; }
  .head-metrics {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11px; color: #475569;
    display: flex; align-items: center; gap: 6px;
    white-space: nowrap;
  }
  .head-metrics strong { color: #0A0A0A; }
  .sep { color: #CBD5E1; }
  .pair {
    display: grid;
    grid-template-columns: 1fr 22px 1fr;
    align-items: center;
    gap: 6px;
    flex: 1;
    min-height: 0;
  }
  .pane {
    position: relative;
    border-radius: 8px;
    border: 1px solid #E2E8F0;
    background: #EEF2F6;
    overflow: hidden;
    display: flex; align-items: center; justify-content: center;
    padding: 32px 10px 10px;
  }
  .img-box {
    width: 100%; height: 196px;
    display: flex; align-items: center; justify-content: center;
  }
  .img-box img {
    max-width: 100%; max-height: 100%;
    object-fit: contain;
    border-radius: 4px;
    box-shadow: 0 2px 10px rgba(10,10,10,0.08);
  }
  .pill {
    position: absolute; top: 8px; left: 8px; z-index: 2;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 9.5px; font-weight: 600; letter-spacing: 0.04em;
    padding: 2.5px 6.5px; border-radius: 4px;
  }
  .pill-before { background: rgba(15, 23, 42, 0.72); color: #F8FAFC; }
  .pill-after { background: #0A0A0A; color: #FFFFFF; }
  .arrow {
    text-align: center;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 16px; color: #64748B; font-weight: 600;
  }
</style></head><body>
  <div class="wall-head">
    <h1>Real Deterministic Pipeline Outputs · 4 Built-In Presets</h1>
    <p>Unmodified pixelpatch v0.4.7 CLI outputs · Zero retouching · Bit-identical JSON recipes</p>
  </div>
  <div class="grid">
    ${cardsHtml}
  </div>
</body></html>`;

  const page = await browser.newPage({
    viewport: { width: 1440, height: 736 },
    deviceScaleFactor: 1,
  });
  await page.setContent(html, { waitUntil: "load" });
  await page.screenshot({ path: outPath, type: "png" });
  await page.close();
}

// ---------------------------------------------------------------------------
// 4. Real Studio Interactive Demo -> Animated WebP (<=3MB)
// ---------------------------------------------------------------------------

async function recordStudioDemoWebp(browser, baseUrl, sampleImgPath, outWebpPath, tmpDir) {
  const framesDir = path.join(tmpDir, "demo-frames");
  ensureDir(framesDir);

  const context = await browser.newContext({
    viewport: { width: 1120, height: 690 },
    deviceScaleFactor: 1,
    acceptDownloads: true,
  });
  const page = await context.newPage();

  const frames = [];
  let idx = 0;
  async function snap(durationMs) {
    const f = path.join(framesDir, `frame_${String(idx++).padStart(3, "0")}.png`);
    await page.screenshot({ path: f, type: "png" });
    frames.push({ file: f, durationMs });
  }

  await page.goto(`${baseUrl}/?theme=light`, { waitUntil: "networkidle" });
  await page.waitForSelector("#emptyStage");

  // 1. Empty drop stage (clearly showing Cmd+V Paste image shortcut)
  await snap(950);

  // 2. Real Clipboard Paste (Cmd+V) loading the studio PNG via window paste event
  const imgB64 = fs.readFileSync(sampleImgPath).toString("base64");
  await page.evaluate((b64) => {
    const raw = atob(b64);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
    const file = new File([bytes], "studio-camera.png", { type: "image/png" });
    const dt = new DataTransfer();
    dt.items.add(file);
    const ev = new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: dt });
    window.dispatchEvent(ev);
  }, imgB64);
  await page.waitForSelector("#compareViewport:not(.hidden)");
  await page.waitForFunction(() => {
    const img = document.getElementById("afterImg");
    return img && img.complete && img.naturalWidth > 0;
  });
  await page.waitForTimeout(220);
  await snap(950);

  // 4. Focus intent input and progressively type Chinese prompt: "去灰提亮，做成电商白底方图"
  const fullPrompt = "去灰提亮，做成电商白底方图";
  const chunks = ["去灰", "去灰提亮，", "去灰提亮，做成", "去灰提亮，做成电商", "去灰提亮，做成电商白底方图"];
  await page.focus("#intentInput");
  for (const text of chunks) {
    await page.fill("#intentInput", text);
    await snap(200);
  }
  await snap(350);

  // 5. Click Suggest -> shows real SUGGESTED · UNAPPLIED offline recipe review card
  await page.click("#suggestBtn");
  await page.waitForSelector("#suggestionBox:not(.hidden)");
  await page.waitForTimeout(220);
  await snap(1350);

  // 6. Click Apply Suggestion -> Rust executes the pipeline & renders 1080x1080 white padded square
  await page.click("#applySuggestionBtn");
  await page.waitForSelector("#suggestionBox", { state: "hidden" });
  await page.waitForFunction(() => {
    const dims = document.getElementById("metricDims")?.textContent || "";
    return dims.includes("1080");
  });
  await page.waitForTimeout(280);
  await snap(950);

  // 7. Sweep the before/after split slider smoothly so the change is unmistakable
  const sweep = [75, 88, 60, 28, 14, 50];
  for (const pct of sweep) {
    await page.evaluate((val) => {
      const slider = document.getElementById("splitSlider");
      if (slider) {
        slider.value = String(val);
        slider.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }, pct);
    await page.waitForTimeout(80);
    await snap(280);
  }
  await snap(600);

  // 8. Click Export -> downloads real PNG & shows Studio export toast
  const downloadPromise = page.waitForEvent("download");
  await page.click("#exportBtn");
  const download = await downloadPromise;
  await download.path();
  await page.waitForSelector("#toast:not(.hidden)");
  await page.waitForTimeout(180);
  await snap(1600);

  await context.close();

  // Assemble animated WebP with img2webp
  const args = ["-loop", "0"];
  for (const fr of frames) {
    args.push("-d", String(fr.durationMs), "-lossy", "-q", "82", "-m", "4", fr.file);
  }
  args.push("-o", outWebpPath);
  execFileSync("img2webp", args, { stdio: "inherit" });

  const sizeBytes = fs.statSync(outWebpPath).size;
  if (sizeBytes > 3 * 1024 * 1024) {
    // Re-encode with slightly higher compression if over 3MB
    const retryArgs = ["-loop", "0"];
    for (const fr of frames) {
      retryArgs.push("-d", String(fr.durationMs), "-lossy", "-q", "68", "-m", "5", fr.file);
    }
    retryArgs.push("-o", outWebpPath);
    execFileSync("img2webp", retryArgs, { stdio: "inherit" });
  }
  return fs.statSync(outWebpPath).size;
}

// ---------------------------------------------------------------------------
// 5. Fresh 1200x630 OG Preview Card
// ---------------------------------------------------------------------------

async function renderOgCard(browser, macLightPath, outPath) {
  const shotUri = toDataUri(macLightPath);
  const html = `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    width: 1200px; height: 630px; overflow: hidden;
    background: #FFFFFF;
    color: #0A0A0A;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", "Inter", sans-serif;
    display: grid;
    grid-template-columns: 455px 1fr;
    align-items: center;
    padding: 46px 0 46px 56px;
    background-image: radial-gradient(rgba(10,10,10,0.06) 1px, transparent 1px);
    background-size: 20px 20px;
  }
  .left { display: flex; flex-direction: column; gap: 18px; padding-right: 24px; }
  .brand { display: inline-flex; align-items: center; gap: 10px; font-weight: 700; font-size: 18px; letter-spacing: -0.02em; }
  .tag {
    font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11px;
    background: #F8FAFC; border: 1px solid #E5E7EB; padding: 2px 7px; border-radius: 5px; color: #475569;
  }
  h1 { font-size: 52px; line-height: 1.03; letter-spacing: -0.04em; font-weight: 750; }
  p { font-size: 16.5px; line-height: 1.5; color: #475569; }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 6px; }
  .chip {
    font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; font-weight: 600;
    border: 1px solid #CBD5E1; background: #FFFFFF; padding: 5px 10px; border-radius: 6px;
  }
  .chip-dark { background: #0A0A0A; color: #FFFFFF; border-color: #0A0A0A; }
  .right {
    height: 540px; display: flex; align-items: center; justify-content: center; padding-right: 36px;
  }
  .right img {
    width: 100%; height: auto;
    border-radius: 10px;
    border: 1px solid #E2E8F0;
    box-shadow: 0 20px 52px rgba(10,10,10,0.12);
  }
</style></head><body>
  <div class="left">
    <div class="brand">
      <svg width="28" height="28" viewBox="0 0 32 32" fill="none">
        <rect x="0.5" y="0.5" width="31" height="31" rx="7.5" fill="#0A0A0A"/>
        <rect x="6" y="6" width="9" height="9" rx="2" fill="#FFFFFF"/>
        <rect x="17.75" y="6.75" width="7.5" height="7.5" rx="1.5" stroke="#FFFFFF" stroke-width="1.5"/>
        <rect x="20" y="9" width="3" height="3" rx="0.5" fill="#FFFFFF"/>
        <rect x="6" y="17" width="9" height="9" rx="2" fill="#FFFFFF" fill-opacity="0.42"/>
        <rect x="17" y="17" width="9" height="9" rx="2" fill="#FFFFFF"/>
      </svg>
      <span>PixelPatch</span>
      <span class="tag">v0.4.7</span>
    </div>
    <h1>AI suggests.<br/>Rust applies.</h1>
    <p>Local-first deterministic image repair CLI &amp; zero-upload browser studio. Offline EN/中文 recipes, target-KB compression &amp; quality audit gates.</p>
    <div class="chips">
      <span class="chip chip-dark">${(fs.statSync(BIN).size / 1024 ** 2).toFixed(2)} MiB · local build</span>
      <span class="chip">Zero Upload</span>
      <span class="chip">Bit-Identical</span>
    </div>
  </div>
  <div class="right"><img src="${shotUri}" /></div>
</body></html>`;

  const page = await browser.newPage({
    viewport: { width: 1200, height: 630 },
    deviceScaleFactor: 1,
  });
  await page.setContent(html, { waitUntil: "load" });
  await page.screenshot({ path: outPath, type: "png" });
  await page.close();
}

// ---------------------------------------------------------------------------
// Main Runner
// ---------------------------------------------------------------------------

async function main() {
  if (!fs.existsSync(BIN)) {
    throw new Error(`Missing release binary at ${BIN}. Run: cargo build --release --locked`);
  }
  ensureDir(DOCS);
  ensureDir(SITE_ASSETS);
  ensureDir(COMPARE_DIR);

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-showcase-"));
  const port = await getFreePort();
  const baseUrl = `http://127.0.0.1:${port}`;

  console.log(`Starting pixelpatch serve on ${baseUrl}...`);
  const server = spawn(BIN, ["serve", "--port", String(port)], {
    stdio: ["ignore", "pipe", "pipe"],
  });

  const cleanup = () => {
    if (!server.killed) server.kill("SIGTERM");
    fs.rmSync(tmpDir, { recursive: true, force: true });
  };
  process.on("SIGINT", () => {
    cleanup();
    process.exit(130);
  });

  let browser;
  try {
    const health = await waitForHealth(baseUrl);
    console.log("Studio health:", health);

    const { chromium } = loadPlaywright();
    const executablePath = findChromeExecutable();
    browser = await chromium.launch({
      headless: true,
      executablePath,
      args: ["--disable-gpu", "--no-sandbox"],
    });

    // --- A. Desktop 1440x900 Studio Captures (Light, Dark, Export Pack & Audit) ---
    console.log("Capturing 1440x900 desktop Studio (light, dark, export pack)...");
    const rawLight = path.join(DOCS, "studio-screenshot.png");
    const rawDark = path.join(tmpDir, "studio-dark-raw.png");
    const rawBatch = path.join(DOCS, "studio-batch-screenshot.png");

    {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
      await page.goto(`${baseUrl}/?demo=1&tab=history&theme=light`, { waitUntil: "networkidle" });
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      await page.waitForTimeout(300);
      await page.screenshot({ path: rawLight, type: "png" });
      fs.copyFileSync(rawLight, path.join(SITE_ASSETS, "studio-screenshot.png"));
      await page.close();
    }

    {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
      await page.goto(`${baseUrl}/?demo=1&tab=history&theme=dark`, { waitUntil: "networkidle" });
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      await page.waitForTimeout(300);
      await page.screenshot({ path: rawDark, type: "png" });
      await page.close();
    }

    {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
      await page.goto(`${baseUrl}/?demo=1&surface=batch&audit_profile=ecommerce&theme=light`, { waitUntil: "networkidle" });
      await page.waitForSelector("#packResults:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("packSheetImg")?.naturalWidth > 0);
      await page.waitForTimeout(300);
      await page.screenshot({ path: rawBatch, type: "png" });
      fs.copyFileSync(rawBatch, path.join(SITE_ASSETS, "studio-batch-screenshot.png"));
      await page.close();
    }

    await renderMacFrame(browser, rawLight, path.join(DOCS, "mac-studio-light.png"), {
      theme: "light",
      urlLabel: "http://127.0.0.1:7860 — PixelPatch Studio v0.4.7",
    });
    fs.copyFileSync(path.join(DOCS, "mac-studio-light.png"), path.join(SITE_ASSETS, "mac-studio-light.png"));

    await renderMacFrame(browser, rawDark, path.join(DOCS, "mac-studio-dark.png"), {
      theme: "dark",
      urlLabel: "http://127.0.0.1:7860 — PixelPatch Studio v0.4.7",
    });
    fs.copyFileSync(path.join(DOCS, "mac-studio-dark.png"), path.join(SITE_ASSETS, "mac-studio-dark.png"));

    // --- A2. Honest unsupported_hints Capture ("证件照换蓝底") ---
    console.log("Capturing honest unsupported_hints panel (证件照换蓝底)...");
    const rawUnsupported = path.join(tmpDir, "studio-unsupported-raw.png");
    {
      const page = await browser.newPage({ viewport: { width: 1120, height: 640 }, deviceScaleFactor: 1 });
      await page.goto(`${baseUrl}/?theme=light`, { waitUntil: "networkidle" });
      await page.click("#emptySampleBtn");
      await page.waitForSelector("#compareViewport:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      await page.fill("#intentInput", "证件照换蓝底");
      await page.click("#suggestBtn");
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.waitForSelector("#suggestionHints:not(.hidden)");
      await page.waitForTimeout(250);
      await page.screenshot({ path: rawUnsupported, type: "png" });
      await page.close();
    }
    await renderMacFrame(browser, rawUnsupported, path.join(DOCS, "studio-unsupported-hint.png"), {
      theme: "light",
      urlLabel: "http://127.0.0.1:7860 — Honest Capability Boundary (v0.4.7)",
      innerWidth: 1120,
      innerHeight: 640,
    });
    fs.copyFileSync(
      path.join(DOCS, "studio-unsupported-hint.png"),
      path.join(SITE_ASSETS, "studio-unsupported-hint.png")
    );

    // --- B. Mobile 390px iPhone Studio Captures (3 distinct views) ---
    console.log("Capturing 390px mobile Studio views (compare + export + Xiaohongshu 3:4 <=500KB)...");
    const rawMobCompare = path.join(tmpDir, "mobile-compare-raw.png");
    const rawMobExport = path.join(tmpDir, "mobile-export-raw.png");
    const rawMobXhs = path.join(tmpDir, "mobile-xhs-raw.png");

    {
      const page = await browser.newPage({ viewport: { width: 390, height: 760 }, deviceScaleFactor: 2 });
      await page.goto(`${baseUrl}/?demo=1&tab=adjust&theme=light`, { waitUntil: "networkidle" });
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      // Dismiss pending suggestion box and scroll cleanly to top so Before/After split canvas is hero-framed
      const dismiss = await page.$("#dismissSuggestionBtn");
      if (dismiss && (await dismiss.isVisible())) await dismiss.click();
      await page.evaluate(() => window.scrollTo(0, 0));
      await page.waitForTimeout(250);
      await page.screenshot({ path: rawMobCompare, type: "png" });
      await page.close();
    }

    {
      const page = await browser.newPage({ viewport: { width: 390, height: 760 }, deviceScaleFactor: 2 });
      await page.goto(`${baseUrl}/?demo=1&surface=batch&audit_profile=ecommerce&theme=dark`, { waitUntil: "networkidle" });
      await page.waitForSelector("#packResults:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("packSheetImg")?.naturalWidth > 0);
      await page.waitForTimeout(250);
      await page.evaluate(() => {
        const target = document.getElementById("packResults");
        if (target) target.scrollIntoView({ behavior: "instant", block: "start" });
      });
      await page.waitForTimeout(200);
      await page.screenshot({ path: rawMobExport, type: "png" });
      await page.close();
    }

    // Use the README quickstart sample for both the Studio capture and the CLI check.
    const mktBeforeEarly = path.join(COMPARE_DIR, "marketplace-square-before.png");
    await renderHtmlFixture(browser, buildProductFixtureHtml(), 1200, 800, mktBeforeEarly);
    const product = path.join(tmpDir, "product.png");
    const xhsOutput = path.join(tmpDir, "xhs.jpg");
    const xhsPrompt = "小红书封面 3:4，压到 500KB 以内";
    execFileSync(BIN, ["sample", "--output", product, "--width", "1200", "--height", "800"]);
    execFileSync(BIN, ["apply", "--input", product, "--output", xhsOutput, "--prompt", xhsPrompt, "--json"]);

    {
      const page = await browser.newPage({ viewport: { width: 390, height: 760 }, deviceScaleFactor: 2 });
      await page.goto(`${baseUrl}/?theme=light`, { waitUntil: "networkidle" });
      await page.setInputFiles("#fileInput", product);
      await page.waitForSelector("#compareViewport:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      await page.fill("#intentInput", xhsPrompt);
      await page.click("#suggestBtn");
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.click("#applySuggestionBtn");
      await page.waitForSelector("#suggestionBox", { state: "hidden" });
      await page.waitForFunction(() => {
        const dims = document.getElementById("metricDims")?.textContent || "";
        return dims.includes("1080×1440");
      });
      const studioImage = await page.locator("#afterImg").getAttribute("src");
      const cliImage = fs.readFileSync(xhsOutput);
      if (!studioImage.startsWith("data:image/jpeg;base64,") ||
          !Buffer.from(studioImage.split(",")[1], "base64").equals(cliImage)) {
        throw new Error("Studio and CLI generated different Xiaohongshu covers");
      }
      console.log("Xiaohongshu JPEG:", cliImage.length, "bytes");
      // Switch to History tab so bottom half shows the Chinese prompt history + Applied Pipeline (center_crop 3:4)
      await page.click('.itab[data-tab="history"]');
      // Re-open the suggestion panel so the 390px view clearly shows BOTH the 3:4 compressed size telemetry AND the <=500KB suggestion card
      await page.click("#suggestBtn");
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.evaluate(() => {
        const tel = document.getElementById("telemetryBar");
        if (tel) tel.scrollIntoView({ behavior: "instant", block: "start" });
      });
      await page.waitForTimeout(250);
      await page.screenshot({ path: rawMobXhs, type: "png" });
      await page.close();
    }

    await renderIphoneFrame(browser, rawMobCompare, path.join(DOCS, "iphone-compare.png"), {
      theme: "light",
      caption: "v0.4.7 · 390px Studio · Before / After Split",
    });
    fs.copyFileSync(path.join(DOCS, "iphone-compare.png"), path.join(SITE_ASSETS, "iphone-compare.png"));

    await renderIphoneFrame(browser, rawMobExport, path.join(DOCS, "iphone-export.png"), {
      theme: "dark",
      caption: "v0.4.7 · 390px Studio · Export Pack & Audit",
    });
    fs.copyFileSync(path.join(DOCS, "iphone-export.png"), path.join(SITE_ASSETS, "iphone-export.png"));

    await renderIphoneFrame(browser, rawMobXhs, path.join(DOCS, "iphone-xhs-targetkb.png"), {
      theme: "light",
      caption: "v0.4.7 · 390px · 3:4 Crop & Target <=500KB",
    });
    fs.copyFileSync(path.join(DOCS, "iphone-xhs-targetkb.png"), path.join(SITE_ASSETS, "iphone-xhs-targetkb.png"));

    // --- C. Real Before/After Comparisons (4 Real Presets) ---
    console.log("Generating deterministic fixtures & running real pixelpatch apply presets...");
    const cleanBefore = path.join(COMPARE_DIR, "clean-product-before.png");
    const cleanAfter = path.join(COMPARE_DIR, "clean-product-after.png");
    execFileSync(BIN, ["sample", "--output", cleanBefore, "--width", "1200", "--height", "800"]);

    const mktBefore = mktBeforeEarly;
    const mktAfter = path.join(COMPARE_DIR, "marketplace-square-after.png");

    const docBefore = path.join(COMPARE_DIR, "document-scan-before.png");
    const docAfter = path.join(COMPARE_DIR, "document-scan-after.png");
    await renderHtmlFixture(browser, buildDocumentFixtureHtml(), 1200, 800, docBefore);

    const avatarBefore = path.join(COMPARE_DIR, "social-avatar-before.png");
    const avatarAfter = path.join(COMPARE_DIR, "social-avatar-after.png");
    await renderHtmlFixture(browser, buildAvatarFixtureHtml(), 1200, 800, avatarBefore);

    const presetJobs = [
      { id: "clean-product", title: "Clean Product Photo", beforePath: cleanBefore, afterPath: cleanAfter },
      { id: "marketplace-square", title: "Marketplace Square 1:1", beforePath: mktBefore, afterPath: mktAfter },
      { id: "document-scan", title: "Document Scan Clean", beforePath: docBefore, afterPath: docAfter },
      { id: "social-avatar", title: "Social Avatar 1:1", beforePath: avatarBefore, afterPath: avatarAfter },
    ];

    const presetMetrics = [];
    for (const job of presetJobs) {
      const jsonOut = execFileSync(
        BIN,
        ["apply", "--input", job.beforePath, "--output", job.afterPath, "--preset", job.id, "--overwrite", "--json"],
        { encoding: "utf8" }
      );
      const report = JSON.parse(jsonOut);
      const inBytes = fs.statSync(job.beforePath).size;
      const outBytes = fs.statSync(job.afterPath).size;
      const pct = (((outBytes - inBytes) / inBytes) * 100).toFixed(1);
      const sign = outBytes >= inBytes ? "+" : "";
      const inDims = `${report.before.width}×${report.before.height}`;
      const outDims = `${report.after.width}×${report.after.height}`;
      const dims = inDims === outDims ? outDims : `${inDims} → ${outDims}`;
      const ms = `${Number(report.total_duration_ms ?? report.elapsed_ms ?? 0).toFixed(1)} ms`;
      presetMetrics.push({
        ...job,
        dims,
        sizeDelta: `${fmtKb(inBytes)} → ${fmtKb(outBytes)} (${sign}${pct}%)`,
        ms,
        rawReport: report,
      });
    }

    await renderPresetsWall(browser, presetMetrics, path.join(DOCS, "presets-before-after.png"));

    // --- D. Real Studio Interactive Workflow Animated WebP ---
    console.log("Recording real Studio workflow animated WebP...");
    const demoWebp = path.join(DOCS, "studio-demo.webp");
    const webpBytes = await recordStudioDemoWebp(browser, baseUrl, mktBefore, demoWebp, tmpDir);
    fs.copyFileSync(demoWebp, path.join(SITE_ASSETS, "studio-demo.webp"));
    console.log(`Generated ${demoWebp} (${fmtKb(webpBytes)})`);

    // --- E. Refresh 1200x630 OG Preview ---
    console.log("Rendering fresh v0.4.7 OG preview card...");
    await renderOgCard(browser, path.join(DOCS, "mac-studio-light.png"), path.join(SITE_ASSETS, "og-preview.png"));

    console.log(
      JSON.stringify(
        {
          demo_webp_kb: Number((webpBytes / 1024).toFixed(1)),
          presets: presetMetrics.map(({ rawReport, ...rest }) => ({
            id: rest.id,
            dims: rest.dims,
            sizeDelta: rest.sizeDelta,
            ms: rest.ms,
            ssim: rawReport?.comparison?.ssim ?? null,
          })),
        },
        null,
        2
      )
    );
  } finally {
    if (browser) await browser.close();
    cleanup();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
