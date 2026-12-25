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
 *  6. Real Studio interactive workflow animated WebPs (light & dark, <=3MB) -> docs/studio-demo.webp, docs/studio-demo-dark.webp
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
// 1. Deterministic zero-copyright photographic-grade studio fixtures
//    (pure local Canvas 2D + SVG lighting & fine optical sensor grain)
// ---------------------------------------------------------------------------

async function renderHtmlFixture(browser, html, width, height, outPath) {
  const page = await browser.newPage({
    viewport: { width, height },
    deviceScaleFactor: 1,
  });
  await page.setContent(html, { waitUntil: "load" });
  await page.waitForTimeout(80);
  await page.screenshot({ path: outPath, type: "png" });
  await page.close();
}

function buildSerumBottleFixtureHtml() {
  // High-detail luxury botanical glass serum bottle + travertine stone plinth
  // Shot slightly flat/hazy like an unprocessed RAW studio capture so `clean-product` visibly lifts & sharpens it.
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { width: 1200px; height: 800px; overflow: hidden; background: #8e96a1; }
  canvas { display: block; width: 1200px; height: 800px; }
</style></head><body>
<canvas id="c" width="1200" height="800"></canvas>
<script>
const canvas = document.getElementById("c");
const ctx = canvas.getContext("2d");

// Deterministic PRNG for authentic micro-grain & stone texture
let seed = 42107;
function rand() {
  seed = (seed * 1664525 + 1013904223) >>> 0;
  return seed / 4294967296;
}

// 1. Studio cyclorama backdrop (cool muted studio slate with diagonal window key-light)
const bg = ctx.createLinearGradient(0, 0, 1200, 800);
bg.addColorStop(0, "#aeb6c0");
bg.addColorStop(0.45, "#949da8");
bg.addColorStop(1, "#6f7783");
ctx.fillStyle = bg;
ctx.fillRect(0, 0, 1200, 800);

// Soft diagonal architectural window gobo light across back wall
ctx.save();
const beam = ctx.createLinearGradient(120, 40, 880, 560);
beam.addColorStop(0, "rgba(232, 238, 245, 0.28)");
beam.addColorStop(0.55, "rgba(220, 227, 235, 0.08)");
beam.addColorStop(1, "rgba(40, 46, 56, 0.14)");
ctx.fillStyle = beam;
ctx.beginPath();
ctx.moveTo(0, 0); ctx.lineTo(740, 0); ctx.lineTo(1060, 560); ctx.lineTo(140, 560);
ctx.closePath();
ctx.fill();
ctx.restore();

// Soft ambient studio light pool behind bottle
const glow = ctx.createRadialGradient(570, 340, 30, 570, 340, 420);
glow.addColorStop(0, "rgba(238, 243, 248, 0.34)");
glow.addColorStop(0.6, "rgba(185, 194, 205, 0.08)");
glow.addColorStop(1, "rgba(50, 56, 66, 0)");
ctx.fillStyle = glow;
ctx.fillRect(0, 0, 1200, 800);

// 2. Studio tabletop sweep
const tableY = 555;
const tbl = ctx.createLinearGradient(0, tableY, 0, 800);
tbl.addColorStop(0, "#858d98");
tbl.addColorStop(0.35, "#777f8a");
tbl.addColorStop(1, "#5d6570");
ctx.fillStyle = tbl;
ctx.fillRect(0, tableY, 1200, 800 - tableY);

// Horizon bounce reflection
const hGrad = ctx.createLinearGradient(0, tableY - 4, 0, tableY + 12);
hGrad.addColorStop(0, "rgba(215, 222, 232, 0)");
hGrad.addColorStop(0.5, "rgba(215, 222, 232, 0.22)");
hGrad.addColorStop(1, "rgba(55, 62, 72, 0)");
ctx.fillStyle = hGrad;
ctx.fillRect(0, tableY - 4, 1200, 16);

// 3. Secondary architectural ceramic stone block (back-right depth prop)
ctx.save();
// Shadow of right plinth
ctx.fillStyle = "rgba(24, 28, 36, 0.26)";
ctx.filter = "blur(16px)";
ctx.beginPath();
ctx.ellipse(840, 620, 165, 28, 0, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "none";

const blockGrad = ctx.createLinearGradient(690, 410, 955, 620);
blockGrad.addColorStop(0, "#b8bec6");
blockGrad.addColorStop(0.6, "#9da4ae");
blockGrad.addColorStop(1, "#7d8490");
ctx.fillStyle = blockGrad;
ctx.fillRect(710, 420, 235, 198);
// Top bevel of stone block
const blockTop = ctx.createLinearGradient(710, 400, 945, 424);
blockTop.addColorStop(0, "#cdd3db");
blockTop.addColorStop(1, "#aeb5bf");
ctx.fillStyle = blockTop;
ctx.beginPath();
ctx.moveTo(710, 420); ctx.lineTo(742, 396); ctx.lineTo(968, 396); ctx.lineTo(945, 420);
ctx.closePath();
ctx.fill();
// Right shadowed side of stone block
ctx.fillStyle = "#6c737f";
ctx.beginPath();
ctx.moveTo(945, 420); ctx.lineTo(968, 396); ctx.lineTo(968, 592); ctx.lineTo(945, 618);
ctx.closePath();
ctx.fill();
ctx.restore();

// 4. Primary round matte-ceramic plinth under the serum bottle
ctx.save();
// Cast shadow on tabletop (long soft key-light shadow to the right)
ctx.fillStyle = "rgba(20, 24, 32, 0.42)";
ctx.filter = "blur(20px)";
ctx.beginPath();
ctx.ellipse(615, 650, 248, 38, 0.02, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "blur(6px)";
ctx.fillStyle = "rgba(18, 22, 28, 0.45)";
ctx.beginPath();
ctx.ellipse(542, 646, 178, 24, 0, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "none";

// Plinth cylinder side
const plSide = ctx.createLinearGradient(358, 590, 722, 590);
plSide.addColorStop(0, "#c8ced6");
plSide.addColorStop(0.28, "#dde2e8");
plSide.addColorStop(0.68, "#a6adb8");
plSide.addColorStop(1, "#7a828e");
ctx.fillStyle = plSide;
ctx.beginPath();
ctx.moveTo(358, 592);
ctx.lineTo(358, 634);
ctx.ellipse(540, 634, 182, 26, 0, Math.PI, 0, true);
ctx.lineTo(722, 592);
ctx.closePath();
ctx.fill();

// Plinth top face
const plTop = ctx.createRadialGradient(485, 582, 20, 540, 592, 195);
plTop.addColorStop(0, "#e5e9ee");
plTop.addColorStop(0.7, "#c6ccd5");
plTop.addColorStop(1, "#a7aeb9");
ctx.fillStyle = plTop;
ctx.beginPath();
ctx.ellipse(540, 592, 182, 26, 0, 0, Math.PI * 2);
ctx.fill();

// Subtle travertine pores on plinth
for (let i = 0; i < 120; i++) {
  const px = 365 + rand() * 350;
  const py = 594 + rand() * 56;
  ctx.fillStyle = rand() > 0.5 ? "rgba(70,76,86,0.08)" : "rgba(255,255,255,0.09)";
  ctx.fillRect(px, py, 2 + rand() * 8, 1 + rand() * 2);
}
ctx.restore();

// 5. Realistic bottle contact shadow + amber glass caustic glow on plinth
ctx.save();
ctx.filter = "blur(12px)";
ctx.fillStyle = "rgba(18, 22, 30, 0.56)";
ctx.beginPath();
ctx.ellipse(575, 594, 118, 18, 0, 0, Math.PI * 2);
ctx.fill();
// Amber caustic refraction transmitted through the glass serum!
ctx.fillStyle = "rgba(196, 134, 72, 0.36)";
ctx.beginPath();
ctx.ellipse(638, 596, 62, 11, 0, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "none";
ctx.restore();

// 6. Luxury Glass Serum Bottle (centered at x=540, sitting on plinth y=592)
ctx.save();
function bottlePath(x, y, w, h, r) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r + 24);
  ctx.lineTo(x + w, y + h - 22);
  ctx.quadraticCurveTo(x + w, y + h, x + w - 24, y + h);
  ctx.lineTo(x + 24, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - 22);
  ctx.lineTo(x, y + r + 24);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

const bx = 432, by = 248, bw = 216, bh = 342;

// Thick glass outer shell
bottlePath(bx, by, bw, bh, 46);
const glassOuter = ctx.createLinearGradient(bx, by, bx + bw, by);
glassOuter.addColorStop(0, "#3b2c22");
glassOuter.addColorStop(0.08, "#8e6c51");
glassOuter.addColorStop(0.18, "#c79e78");
glassOuter.addColorStop(0.32, "#734a2d");
glassOuter.addColorStop(0.58, "#4c2f1d");
glassOuter.addColorStop(0.84, "#2d1c12");
glassOuter.addColorStop(0.94, "#7e5d43");
glassOuter.addColorStop(1, "#2a1b13");
ctx.fillStyle = glassOuter;
ctx.fill();

// Clip inside bottle for internal liquid, thick glass base & specular highlights
ctx.save();
bottlePath(bx, by, bw, bh, 46);
ctx.clip();

// Golden amber botanical liquid glow inside bottle
const liquid = ctx.createRadialGradient(505, 430, 18, 530, 440, 165);
liquid.addColorStop(0, "rgba(232, 164, 92, 0.72)");
liquid.addColorStop(0.5, "rgba(158, 92, 42, 0.45)");
liquid.addColorStop(1, "rgba(32, 18, 10, 0.55)");
ctx.fillStyle = liquid;
ctx.fillRect(bx + 12, by + 48, bw - 24, bh - 82);

// Liquid meniscus surface curve
ctx.strokeStyle = "rgba(248, 214, 166, 0.55)";
ctx.lineWidth = 2.5;
ctx.beginPath();
ctx.ellipse(540, by + 56, 86, 9, 0, 0, Math.PI * 2);
ctx.stroke();

// Thick heavy crystal base refraction
const baseGlass = ctx.createLinearGradient(bx, by + bh - 44, bx, by + bh);
baseGlass.addColorStop(0, "rgba(255, 224, 184, 0.12)");
baseGlass.addColorStop(0.35, "rgba(24, 15, 10, 0.65)");
baseGlass.addColorStop(0.75, "rgba(218, 178, 134, 0.48)");
baseGlass.addColorStop(1, "rgba(22, 14, 9, 0.85)");
ctx.fillStyle = baseGlass;
ctx.fillRect(bx, by + bh - 44, bw, 44);

// Crisp left studio softbox specular reflection strip
const specL = ctx.createLinearGradient(bx + 14, by, bx + 42, by);
specL.addColorStop(0, "rgba(255, 255, 255, 0)");
specL.addColorStop(0.35, "rgba(248, 251, 255, 0.58)");
specL.addColorStop(0.65, "rgba(248, 251, 255, 0.25)");
specL.addColorStop(1, "rgba(255, 255, 255, 0)");
ctx.fillStyle = specL;
ctx.fillRect(bx + 14, by + 26, 28, bh - 56);

// Subtle right rim reflection strip
const specR = ctx.createLinearGradient(bx + bw - 24, by, bx + bw - 8, by);
specR.addColorStop(0, "rgba(255, 255, 255, 0)");
specR.addColorStop(0.5, "rgba(225, 234, 245, 0.36)");
specR.addColorStop(1, "rgba(255, 255, 255, 0)");
ctx.fillStyle = specR;
ctx.fillRect(bx + bw - 24, by + 34, 16, bh - 74);

// Shoulder curved highlight
ctx.strokeStyle = "rgba(255, 250, 242, 0.48)";
ctx.lineWidth = 4;
ctx.filter = "blur(2px)";
ctx.beginPath();
ctx.arc(bx + 54, by + 56, 38, Math.PI * 1.06, Math.PI * 1.46);
ctx.stroke();
ctx.filter = "none";

// Minimalist Editorial Cotton-Paper Product Label (with cylindrical wrap shading!)
const lx = bx + 20, ly = by + 98, lw = bw - 40, lh = 178;
const labelGrad = ctx.createLinearGradient(lx, ly, lx + lw, ly);
labelGrad.addColorStop(0, "#cfd3d8");
labelGrad.addColorStop(0.18, "#eaedf1");
labelGrad.addColorStop(0.55, "#e0e4e9");
labelGrad.addColorStop(0.88, "#bec4cc");
labelGrad.addColorStop(1, "#a7aeb7");
ctx.fillStyle = labelGrad;
ctx.fillRect(lx, ly, lw, lh);

// Fine hairline border on label
ctx.strokeStyle = "rgba(28, 32, 38, 0.22)";
ctx.lineWidth = 1;
ctx.strokeRect(lx + 10, ly + 10, lw - 20, lh - 20);

// Typography on label (crisp high-frequency detail for sharpen comparison!)
ctx.fillStyle = "#1c2026";
ctx.textAlign = "center";
ctx.font = '600 11px "SF Mono", Menlo, monospace';
ctx.fillText("N° 04  ·  COLD PRESSED", 540, ly + 36);

ctx.font = '700 24px -apple-system, "SF Pro Display", Helvetica, sans-serif';
ctx.fillText("ATELIER", 540, ly + 72);

ctx.fillStyle = "#48505b";
ctx.font = '500 10.5px -apple-system, Helvetica, sans-serif';
ctx.fillText("BOTANICAL REPAIR SERUM", 540, ly + 94);

ctx.strokeStyle = "rgba(28, 32, 38, 0.28)";
ctx.beginPath();
ctx.moveTo(lx + 42, ly + 112);
ctx.lineTo(lx + lw - 42, ly + 112);
ctx.stroke();

ctx.fillStyle = "#363d46";
ctx.font = '500 9.5px "SF Mono", Menlo, monospace';
ctx.fillText("SQUALANE · NEROLI · VIT E", 540, ly + 132);
ctx.fillText("50 ML  e  1.7 FL. OZ.", 540, ly + 150);

ctx.restore(); // end bottle clip

// 7. Brushed Titanium Collar & Matte Obsidian Dropper Cap
// Glass neck
const neckGrad = ctx.createLinearGradient(504, 212, 576, 212);
neckGrad.addColorStop(0, "#4b382a");
neckGrad.addColorStop(0.3, "#b99779");
neckGrad.addColorStop(0.7, "#5e4331");
neckGrad.addColorStop(1, "#2a1e16");
ctx.fillStyle = neckGrad;
ctx.fillRect(504, 214, 72, 38);

// Anodized ribbed metallic collar
const colGrad = ctx.createLinearGradient(492, 174, 588, 174);
colGrad.addColorStop(0, "#505660");
colGrad.addColorStop(0.18, "#d4dae2");
colGrad.addColorStop(0.34, "#eef2f6");
colGrad.addColorStop(0.58, "#8c939e");
colGrad.addColorStop(0.86, "#464c56");
colGrad.addColorStop(1, "#707782");
ctx.fillStyle = colGrad;
ctx.beginPath();
ctx.roundRect(492, 176, 96, 44, 4);
ctx.fill();

// Fine vertical knurling grooves on metallic collar
for (let kx = 498; kx < 586; kx += 4) {
  ctx.fillStyle = kx % 8 === 0 ? "rgba(255,255,255,0.22)" : "rgba(18,22,28,0.24)";
  ctx.fillRect(kx, 180, 1.5, 36);
}

// Matte black rubber dropper bulb
const bulbGrad = ctx.createLinearGradient(512, 108, 568, 108);
bulbGrad.addColorStop(0, "#1c1f25");
bulbGrad.addColorStop(0.28, "#454b56");
bulbGrad.addColorStop(0.62, "#242830");
bulbGrad.addColorStop(1, "#13161b");
ctx.fillStyle = bulbGrad;
ctx.beginPath();
ctx.moveTo(516, 176);
ctx.lineTo(516, 134);
ctx.bezierCurveTo(516, 104, 564, 104, 564, 134);
ctx.lineTo(564, 176);
ctx.closePath();
ctx.fill();

// Subtle specular rim on dropper bulb
ctx.strokeStyle = "rgba(220, 228, 238, 0.25)";
ctx.lineWidth = 2.5;
ctx.beginPath();
ctx.moveTo(525, 172);
ctx.lineTo(525, 136);
ctx.quadraticCurveTo(526, 118, 537, 114);
ctx.stroke();

// 8. Secondary foreground glass dropper cap prop on the right stone block
ctx.save();
ctx.fillStyle = "rgba(22, 26, 34, 0.35)";
ctx.filter = "blur(10px)";
ctx.beginPath();
ctx.ellipse(812, 412, 54, 10, 0, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "none";

const jarGrad = ctx.createLinearGradient(768, 340, 846, 340);
jarGrad.addColorStop(0, "#2b2f38");
jarGrad.addColorStop(0.26, "#585f6c");
jarGrad.addColorStop(0.64, "#313640");
jarGrad.addColorStop(1, "#1c2028");
ctx.fillStyle = jarGrad;
ctx.beginPath();
ctx.roundRect(768, 342, 78, 68, 8);
ctx.fill();
ctx.fillStyle = "#8a929e";
ctx.fillRect(768, 348, 78, 14);
ctx.restore();

// 9. Authentic photographic sensor micro-grain + slight flat RAW haze veil
//    so PixelPatch's real auto_level + exposure + contrast + sharpen dramatically pops!
const imgData = ctx.getImageData(0, 0, 1200, 800);
const d = imgData.data;
for (let i = 0; i < d.length; i += 4) {
  const n = (rand() - 0.5) * 9;
  // Slightly lift blacks and compress highlights like an unprocessed flat studio photo
  d[i]     = Math.min(255, Math.max(0, d[i] * 0.80 + 34 + n));
  d[i + 1] = Math.min(255, Math.max(0, d[i + 1] * 0.80 + 35 + n));
  d[i + 2] = Math.min(255, Math.max(0, d[i + 2] * 0.80 + 38 + n));
}
ctx.putImageData(imgData, 0, 0);

// Subtle optical vignette
const vig = ctx.createRadialGradient(600, 390, 260, 600, 400, 740);
vig.addColorStop(0, "rgba(0,0,0,0)");
vig.addColorStop(1, "rgba(18, 22, 28, 0.30)");
ctx.fillStyle = vig;
ctx.fillRect(0, 0, 1200, 800);
</script>
</body></html>`;
}

function buildCameraFixtureHtml() {
  // High-detail Leica-inspired silver & obsidian rangefinder camera with leatherette vulcanite grain,
  // multi-coated optical glass reflections, knurled dials & studio lighting.
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { width: 1200px; height: 800px; overflow: hidden; background: #8f96a0; }
  canvas { display: block; width: 1200px; height: 800px; }
</style></head><body>
<canvas id="c" width="1200" height="800"></canvas>
<script>
const canvas = document.getElementById("c");
const ctx = canvas.getContext("2d");

let seed = 91827;
function rand() {
  seed = (seed * 1664525 + 1013904223) >>> 0;
  return seed / 4294967296;
}

// Studio sweep backdrop
const wall = ctx.createLinearGradient(0, 0, 0, 550);
wall.addColorStop(0, "#aab2bc");
wall.addColorStop(1, "#848c98");
ctx.fillStyle = wall;
ctx.fillRect(0, 0, 1200, 550);

const sweep = ctx.createRadialGradient(580, 310, 40, 580, 340, 520);
sweep.addColorStop(0, "rgba(235, 240, 246, 0.32)");
sweep.addColorStop(1, "rgba(38, 44, 54, 0)");
ctx.fillStyle = sweep;
ctx.fillRect(0, 0, 1200, 550);

// Tabletop
const table = ctx.createLinearGradient(0, 545, 0, 800);
table.addColorStop(0, "#7c8490");
table.addColorStop(0.5, "#6b737f");
table.addColorStop(1, "#555c67");
ctx.fillStyle = table;
ctx.fillRect(0, 545, 1200, 255);

// Ground soft shadow + contact shadow
ctx.save();
ctx.filter = "blur(24px)";
ctx.fillStyle = "rgba(18, 22, 28, 0.56)";
ctx.beginPath();
ctx.ellipse(615, 608, 312, 46, 0, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "blur(6px)";
ctx.fillStyle = "rgba(12, 15, 20, 0.65)";
ctx.beginPath();
ctx.ellipse(602, 598, 280, 20, 0, 0, Math.PI * 2);
ctx.fill();
ctx.filter = "none";
ctx.restore();

// Camera geometry origin
const ox = 295, oy = 204, cw = 610, ch = 390;

// Strap lugs
ctx.fillStyle = "#8a929e";
ctx.beginPath(); ctx.roundRect(ox - 12, oy + 96, 16, 30, 6); ctx.fill();
ctx.beginPath(); ctx.roundRect(ox + cw - 4, oy + 96, 16, 30, 6); ctx.fill();

// Top dials (shutter speed, ISO, hot shoe, release button)
function drawKnurledDial(x, y, w, h, dark = false) {
  const g = ctx.createLinearGradient(x, y, x + w, y);
  if (dark) {
    g.addColorStop(0, "#242830"); g.addColorStop(0.3, "#4e5562"); g.addColorStop(0.7, "#262a33"); g.addColorStop(1, "#181b21");
  } else {
    g.addColorStop(0, "#7e8692"); g.addColorStop(0.25, "#e2e7ee"); g.addColorStop(0.55, "#b3bac4"); g.addColorStop(0.85, "#6e7682"); g.addColorStop(1, "#959da8");
  }
  ctx.fillStyle = g;
  ctx.beginPath(); ctx.roundRect(x, y, w, h, 4); ctx.fill();
  for (let kx = x + 4; kx < x + w - 3; kx += 4) {
    ctx.fillStyle = "rgba(15, 18, 24, 0.25)";
    ctx.fillRect(kx, y + 2, 1.5, h - 4);
  }
}
drawKnurledDial(ox + 68, oy - 24, 72, 26, false);
drawKnurledDial(ox + 154, oy - 14, 46, 16, true);
drawKnurledDial(ox + 454, oy - 30, 64, 32, false);
// Shutter button
const sb = ctx.createLinearGradient(ox + 474, oy - 44, ox + 498, oy - 44);
sb.addColorStop(0, "#b8c0ca"); sb.addColorStop(0.4, "#f4f7fb"); sb.addColorStop(1, "#7b8390");
ctx.fillStyle = sb;
ctx.beginPath(); ctx.roundRect(ox + 474, oy - 44, 24, 16, 4); ctx.fill();
// Hot shoe
ctx.fillStyle = "#505762";
ctx.beginPath(); ctx.roundRect(ox + 252, oy - 16, 106, 18, 3); ctx.fill();

// Brushed Titanium Top Plate
const topPlate = ctx.createLinearGradient(ox, oy, ox + cw, oy + 96);
topPlate.addColorStop(0, "#adb5c0");
topPlate.addColorStop(0.22, "#dde2e9");
topPlate.addColorStop(0.48, "#c2c9d3");
topPlate.addColorStop(0.78, "#939ba6");
topPlate.addColorStop(1, "#727a86");
ctx.fillStyle = topPlate;
ctx.beginPath();
ctx.moveTo(ox + 28, oy);
ctx.lineTo(ox + cw - 28, oy);
ctx.quadraticCurveTo(ox + cw, oy, ox + cw, oy + 28);
ctx.lineTo(ox + cw, oy + 92);
ctx.lineTo(ox, oy + 92);
ctx.lineTo(ox, oy + 28);
ctx.quadraticCurveTo(ox, oy, ox + 28, oy);
ctx.closePath();
ctx.fill();

// Brushed aluminum horizontal micro-lines
ctx.save();
ctx.beginPath();
ctx.roundRect(ox, oy, cw, 92, [28, 28, 0, 0]);
ctx.clip();
for (let y = oy; y < oy + 92; y += 2) {
  ctx.fillStyle = rand() > 0.5 ? "rgba(255,255,255,0.05)" : "rgba(0,0,0,0.04)";
  ctx.fillRect(ox, y, cw, 1);
}
// Top chamfer highlight
ctx.fillStyle = "rgba(255, 255, 255, 0.42)";
ctx.fillRect(ox + 20, oy + 2, cw - 40, 2.5);
ctx.restore();

// Rangefinder Viewfinder Window + Frameline Illuminator
ctx.fillStyle = "#20242c";
ctx.beginPath(); ctx.roundRect(ox + 44, oy + 20, 82, 50, 7); ctx.fill();
const vf = ctx.createLinearGradient(ox + 50, oy + 26, ox + 120, oy + 64);
vf.addColorStop(0, "#4c6a84"); vf.addColorStop(0.5, "#233444"); vf.addColorStop(1, "#121a22");
ctx.fillStyle = vf;
ctx.beginPath(); ctx.roundRect(ox + 50, oy + 26, 70, 38, 4); ctx.fill();
// Viewfinder diagonal glass reflection
ctx.fillStyle = "rgba(186, 218, 245, 0.32)";
ctx.beginPath();
ctx.moveTo(ox + 54, oy + 28); ctx.lineTo(ox + 84, oy + 28); ctx.lineTo(ox + 64, oy + 62); ctx.lineTo(ox + 54, oy + 62);
ctx.closePath(); ctx.fill();

// Rangefinder secondary patch window
ctx.fillStyle = "#2b303a";
ctx.beginPath(); ctx.roundRect(ox + 144, oy + 28, 30, 34, 4); ctx.fill();
ctx.fillStyle = "#485260";
ctx.beginPath(); ctx.roundRect(ox + 148, oy + 32, 22, 26, 2); ctx.fill();

// Engraved top-plate branding + crimson studio badge
ctx.fillStyle = "#3c424d";
ctx.font = '600 17px -apple-system, "SF Pro Display", Helvetica, sans-serif';
ctx.fillText("RANGEFINDER  M-04", ox + 196, oy + 52);

const dotGrad = ctx.createRadialGradient(ox + 516, oy + 42, 2, ox + 520, oy + 46, 14);
dotGrad.addColorStop(0, "#d4554d");
dotGrad.addColorStop(0.7, "#a3332c");
dotGrad.addColorStop(1, "#6b1e19");
ctx.fillStyle = dotGrad;
ctx.beginPath(); ctx.arc(ox + 520, oy + 46, 13, 0, Math.PI * 2); ctx.fill();

// Main Vulcanite Leatherette Body
const bodyGrad = ctx.createLinearGradient(ox, oy + 92, ox + cw, oy + ch);
bodyGrad.addColorStop(0, "#373c46");
bodyGrad.addColorStop(0.5, "#252931");
bodyGrad.addColorStop(1, "#171a20");
ctx.fillStyle = bodyGrad;
ctx.beginPath();
ctx.moveTo(ox, oy + 92);
ctx.lineTo(ox + cw, oy + 92);
ctx.lineTo(ox + cw, oy + ch - 28);
ctx.quadraticCurveTo(ox + cw, oy + ch, ox + cw - 28, oy + ch);
ctx.lineTo(ox + 28, oy + ch);
ctx.quadraticCurveTo(ox, oy + ch, ox, oy + ch - 28);
ctx.closePath();
ctx.fill();

// Vulcanite leatherette pebble texture inside body
ctx.save();
ctx.beginPath();
ctx.roundRect(ox, oy + 92, cw, ch - 92, [0, 0, 28, 28]);
ctx.clip();
for (let py = oy + 94; py < oy + ch - 20; py += 5) {
  for (let px = ox + 2; px < ox + cw - 2; px += 5) {
    const v = rand();
    ctx.fillStyle = v > 0.55 ? "rgba(255,255,255,0.045)" : "rgba(0,0,0,0.16)";
    ctx.beginPath();
    ctx.arc(px + rand() * 2, py + rand() * 2, 1.4, 0, Math.PI * 2);
    ctx.fill();
  }
}
// Bottom brushed baseplate strip
const baseP = ctx.createLinearGradient(ox, oy + ch - 22, ox + cw, oy + ch - 22);
baseP.addColorStop(0, "#7b838f"); baseP.addColorStop(0.35, "#c4cbd5"); baseP.addColorStop(0.75, "#878f9b"); baseP.addColorStop(1, "#626974");
ctx.fillStyle = baseP;
ctx.fillRect(ox, oy + ch - 20, cw, 20);
ctx.restore();

// Ergonomic grip contour on left
ctx.strokeStyle = "rgba(255, 255, 255, 0.08)";
ctx.lineWidth = 2;
ctx.beginPath();
ctx.roundRect(ox + 24, oy + 118, 90, 232, 12);
ctx.stroke();

// Self-timer lever detail
ctx.fillStyle = "#aeb6c2";
ctx.beginPath(); ctx.roundRect(ox + 150, oy + 132, 14, 46, 7); ctx.fill();
ctx.fillStyle = "#464c56";
ctx.beginPath(); ctx.arc(ox + 157, oy + 170, 5, 0, Math.PI * 2); ctx.fill();

// Precision 35mm f/1.4 Lens Assembly
const lx = ox + 332, ly = oy + 242;

// Lens cast shadow on body
ctx.save();
ctx.filter = "blur(16px)";
ctx.fillStyle = "rgba(0, 0, 0, 0.58)";
ctx.beginPath(); ctx.arc(lx + 12, ly + 16, 156, 0, Math.PI * 2); ctx.fill();
ctx.filter = "none";
ctx.restore();

// Outer chrome bayonet flange
const flange = ctx.createLinearGradient(lx - 156, ly - 156, lx + 156, ly + 156);
flange.addColorStop(0, "#d7dde6"); flange.addColorStop(0.35, "#7c8490"); flange.addColorStop(0.65, "#c8cfd9"); flange.addColorStop(1, "#4e5560");
ctx.fillStyle = flange;
ctx.beginPath(); ctx.arc(lx, ly, 154, 0, Math.PI * 2); ctx.fill();

// Anodized black barrel + ribbed focus ring
ctx.fillStyle = "#191c22";
ctx.beginPath(); ctx.arc(lx, ly, 144, 0, Math.PI * 2); ctx.fill();

// Knurled focus ring teeth around circumference
for (let a = 0; a < 96; a++) {
  const rad = (a / 96) * Math.PI * 2;
  ctx.strokeStyle = a % 2 === 0 ? "rgba(255,255,255,0.12)" : "rgba(0,0,0,0.45)";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(lx + Math.cos(rad) * 130, ly + Math.sin(rad) * 130);
  ctx.lineTo(lx + Math.cos(rad) * 143, ly + Math.sin(rad) * 143);
  ctx.stroke();
}

// Machined silver aperture ring
const apRing = ctx.createLinearGradient(lx - 122, ly - 122, lx + 122, ly + 122);
apRing.addColorStop(0, "#cfd6e0"); apRing.addColorStop(0.45, "#87909c"); apRing.addColorStop(0.75, "#bec6d0"); apRing.addColorStop(1, "#555c68");
ctx.fillStyle = apRing;
ctx.beginPath(); ctx.arc(lx, ly, 126, 0, Math.PI * 2); ctx.fill();

ctx.fillStyle = "#171a20";
ctx.beginPath(); ctx.arc(lx, ly, 114, 0, Math.PI * 2); ctx.fill();

ctx.strokeStyle = "#3f4652";
ctx.lineWidth = 1.5;
ctx.beginPath(); ctx.arc(lx, ly, 102, 0, Math.PI * 2); ctx.stroke();

// Multi-coated optical glass element
const glass = ctx.createRadialGradient(lx - 26, ly - 28, 6, lx, ly, 92);
glass.addColorStop(0, "#4e809e");
glass.addColorStop(0.24, "#24475c");
glass.addColorStop(0.55, "#172130");
glass.addColorStop(0.82, "#1c1728");
glass.addColorStop(1, "#0b0d12");
ctx.fillStyle = glass;
ctx.beginPath(); ctx.arc(lx, ly, 88, 0, Math.PI * 2); ctx.fill();

// Internal aperture blades (8-sided subtle iris)
ctx.strokeStyle = "rgba(130, 168, 198, 0.28)";
ctx.lineWidth = 1.5;
ctx.beginPath(); ctx.arc(lx, ly, 58, 0, Math.PI * 2); ctx.stroke();
ctx.fillStyle = "#080a0e";
ctx.beginPath(); ctx.arc(lx, ly, 34, 0, Math.PI * 2); ctx.fill();

// Authentic emerald + magenta + cyan lens anti-reflective coating reflections
ctx.save();
ctx.beginPath(); ctx.arc(lx, ly, 86, 0, Math.PI * 2); ctx.clip();
const refl1 = ctx.createRadialGradient(lx - 32, ly - 32, 2, lx - 28, ly - 28, 34);
refl1.addColorStop(0, "rgba(218, 245, 255, 0.68)");
refl1.addColorStop(0.5, "rgba(104, 196, 178, 0.28)");
refl1.addColorStop(1, "rgba(0,0,0,0)");
ctx.fillStyle = refl1;
ctx.beginPath(); ctx.ellipse(lx - 30, ly - 30, 32, 17, -0.55, 0, Math.PI * 2); ctx.fill();

const refl2 = ctx.createRadialGradient(lx + 34, ly + 30, 2, lx + 34, ly + 30, 22);
refl2.addColorStop(0, "rgba(182, 132, 228, 0.42)");
refl2.addColorStop(1, "rgba(0,0,0,0)");
ctx.fillStyle = refl2;
ctx.beginPath(); ctx.arc(lx + 34, ly + 30, 22, 0, Math.PI * 2); ctx.fill();

ctx.fillStyle = "rgba(134, 222, 194, 0.35)";
ctx.beginPath(); ctx.arc(lx - 14, ly + 42, 7, 0, Math.PI * 2); ctx.fill();
ctx.restore();

// Fine engraved markings on lens bezel
ctx.fillStyle = "#b9c1cc";
ctx.textAlign = "center";
ctx.font = '600 10.5px "SF Mono", Menlo, monospace';
ctx.fillText("SUMMILUX  35MM  f/1.4  ASPH", lx, ly - 94);
ctx.fillStyle = "#8d96a3";
ctx.font = '500 9.5px "SF Mono", Menlo, monospace';
ctx.fillText("OPTICAL · ZERO UPLOAD · LOCAL", lx, ly + 105);

// Photographic micro-grain + subtle unprocessed hazy veil
const imgData = ctx.getImageData(0, 0, 1200, 800);
const d = imgData.data;
for (let i = 0; i < d.length; i += 4) {
  const n = (rand() - 0.5) * 8;
  d[i]     = Math.min(255, Math.max(0, d[i] * 0.80 + 34 + n));
  d[i + 1] = Math.min(255, Math.max(0, d[i + 1] * 0.80 + 35 + n));
  d[i + 2] = Math.min(255, Math.max(0, d[i + 2] * 0.80 + 37 + n));
}
ctx.putImageData(imgData, 0, 0);

const vig = ctx.createRadialGradient(600, 395, 260, 600, 400, 740);
vig.addColorStop(0, "rgba(0,0,0,0)");
vig.addColorStop(1, "rgba(18, 22, 28, 0.32)");
ctx.fillStyle = vig;
ctx.fillRect(0, 0, 1200, 800);
</script>
</body></html>`;
}

function buildDocumentFixtureHtml() {
  // Authentic dimly photographed paper engineering spec sheet on a dark desk with uneven light falloff & paper grain
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    width: 1200px; height: 800px; overflow: hidden;
    background: radial-gradient(circle at 22% 18%, #676c74 0%, #444850 62%, #2f333a 100%);
    display: flex; align-items: center; justify-content: center;
    font-family: -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif;
    position: relative;
  }
  .paper {
    width: 1036px; height: 706px;
    background: linear-gradient(142deg, #c9ccd1 0%, #b6bac1 52%, #989da6 100%);
    box-shadow: 0 26px 56px rgba(0,0,0,0.46), 0 4px 12px rgba(0,0,0,0.28);
    padding: 48px 58px;
    color: #363a42;
    position: relative;
    overflow: hidden;
  }
  .paper::before {
    content: "";
    position: absolute; inset: 0;
    background:
      linear-gradient(90deg, rgba(255,255,255,0.08) 0%, transparent 12%, transparent 88%, rgba(20,24,30,0.14) 100%),
      radial-gradient(circle at 86% 86%, rgba(26,30,36,0.34), transparent 56%);
    pointer-events: none;
  }
  .head {
    display: flex; justify-content: space-between; align-items: flex-start;
    border-bottom: 2px solid #525760; padding-bottom: 16px; margin-bottom: 24px;
  }
  .title { font-size: 27px; font-weight: 720; letter-spacing: -0.025em; color: #2b2f36; }
  .sub { font-size: 12.5px; color: #525760; margin-top: 4px; font-family: ui-monospace, Menlo, monospace; }
  .meta { text-align: right; font-family: ui-monospace, Menlo, monospace; font-size: 12.5px; line-height: 1.65; color: #434851; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 28px; margin-bottom: 24px; font-size: 13.5px; line-height: 1.58; }
  .label { font-family: ui-monospace, Menlo, monospace; font-size: 10.5px; letter-spacing: 0.08em; text-transform: uppercase; color: #595e68; margin-bottom: 5px; }
  table { width: 100%; border-collapse: collapse; margin-top: 6px; font-size: 13.5px; }
  th, td { text-align: left; padding: 11px 10px; border-bottom: 1px solid #888e98; }
  th { font-family: ui-monospace, Menlo, monospace; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: #4b5059; border-bottom: 1.5px solid #585d66; }
  td.num, th.num { text-align: right; font-family: ui-monospace, Menlo, monospace; font-weight: 600; }
  .summary {
    margin-top: 26px; display: flex; justify-content: space-between; align-items: flex-end;
    padding-top: 16px; border-top: 1.5px solid #60656e;
  }
  .stamp {
    border: 2px solid #535862; padding: 6px 14px; font-family: ui-monospace, Menlo, monospace;
    font-size: 11.5px; font-weight: 700; letter-spacing: 0.12em; color: #474c55;
  }
  .barcode {
    display: flex; gap: 2px; height: 28px; align-items: stretch; opacity: 0.72;
  }
  .barcode i { display: block; background: #30343c; }
  .total { font-size: 21px; font-weight: 700; font-family: ui-monospace, Menlo, monospace; color: #2b2f36; }
</style></head><body>
  <div class="paper">
    <div class="head">
      <div>
        <div class="title">DELIVERY AUDIT SPECIFICATION</div>
        <div class="sub">PIXELPATCH LOCAL PIPELINE · REF #PP-2026-047</div>
      </div>
      <div class="meta">
        <div>DATE: 2026-12-25</div>
        <div>PROFILE: ECOMMERCE</div>
        <div>EXIF POLICY: STRIP ALL</div>
      </div>
    </div>
    <div class="grid">
      <div>
        <div class="label">Source Capture</div>
        <div>Handheld Smartphone Desk Photo (Low Ambient Light)<br/>Zero cloud transfer · Local 127.0.0.1 processing</div>
      </div>
      <div>
        <div class="label">Verification Notes</div>
        <div>Paper white dimmed under overhead shadow falloff.<br/><code>document-scan</code> snaps paper white &amp; sharpens ink text.</div>
      </div>
    </div>
    <table>
      <thead>
        <tr><th>Gate Check</th><th>Policy Target</th><th>Engine</th><th class="num">Status</th></tr>
      </thead>
      <tbody>
        <tr><td>Metadata Strip (EXIF / GPS / XMP)</td><td>0 retained chunks</td><td>Pure Rust</td><td class="num">PASS</td></tr>
        <tr><td>Upscale Risk Guard</td><td>&lt;= 1.35x scale factor</td><td>Deterministic</td><td class="num">PASS</td></tr>
        <tr><td>Byte Budget Enforcement</td><td>&lt;= 500 KB per deliverable</td><td>Strict Gate</td><td class="num">PASS</td></tr>
        <tr><td>Recipe Reproducibility</td><td>Bit-identical SHA-256</td><td>Version 1 JSON</td><td class="num">PASS</td></tr>
      </tbody>
    </table>
    <div class="summary">
      <div class="stamp">VERIFIED · LOCALHOST ONLY</div>
      <div class="barcode">
        <i style="width:3px"></i><i style="width:1px"></i><i style="width:4px"></i><i style="width:2px"></i>
        <i style="width:1px"></i><i style="width:3px"></i><i style="width:2px"></i><i style="width:4px"></i>
        <i style="width:1px"></i><i style="width:2px"></i><i style="width:3px"></i><i style="width:1px"></i>
        <i style="width:4px"></i><i style="width:2px"></i><i style="width:1px"></i><i style="width:3px"></i>
      </div>
      <div class="total">4 / 4 GATES PASSED</div>
    </div>
  </div>
</body></html>`;
}

function buildAvatarFixtureHtml() {
  // Cinematic backlit Leica-style editorial side-profile silhouette portrait against a luminous studio window.
  // Wide 1200x800 frame with architectural framing -> social-avatar center-crops 1:1 to 512x512 & pops tonal drama.
  return `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { width: 1200px; height: 800px; overflow: hidden; background: #1c222c; }
  canvas { display: block; width: 1200px; height: 800px; }
</style></head><body>
<canvas id="c" width="1200" height="800"></canvas>
<script>
const canvas = document.getElementById("c");
const ctx = canvas.getContext("2d");

let seed = 73319;
function rand() {
  seed = (seed * 1664525 + 1013904223) >>> 0;
  return seed / 4294967296;
}

// 1. Atmospheric editorial twilight studio background (deep steel blue -> luminous softbox center)
const bg = ctx.createLinearGradient(0, 0, 1200, 800);
bg.addColorStop(0, "#243040");
bg.addColorStop(0.5, "#334257");
bg.addColorStop(1, "#1b222e");
ctx.fillStyle = bg;
ctx.fillRect(0, 0, 1200, 800);

// Architectural studio window blinds & outer framing (cropped off in 1:1 center-crop!)
ctx.fillStyle = "rgba(15, 20, 28, 0.42)";
ctx.fillRect(0, 0, 195, 800);
ctx.fillRect(1005, 0, 195, 800);

// Soft luminous studio window backlight panel behind the profile subject
ctx.save();
ctx.filter = "blur(26px)";
const winGrad = ctx.createRadialGradient(640, 345, 30, 620, 365, 380);
winGrad.addColorStop(0, "rgba(248, 224, 194, 0.78)");
winGrad.addColorStop(0.42, "rgba(186, 206, 232, 0.44)");
winGrad.addColorStop(0.78, "rgba(86, 114, 152, 0.16)");
winGrad.addColorStop(1, "rgba(24, 32, 44, 0)");
ctx.fillStyle = winGrad;
ctx.fillRect(160, 0, 880, 800);

// Soft diagonal Venetian light shafts across backdrop
ctx.fillStyle = "rgba(252, 235, 212, 0.12)";
for (let y = 70; y < 740; y += 92) {
  ctx.beginPath();
  ctx.moveTo(220, y);
  ctx.lineTo(980, y - 55);
  ctx.lineTo(980, y - 22);
  ctx.lineTo(220, y + 33);
  ctx.closePath();
  ctx.fill();
}

// Shallow depth-of-field lens bokeh circles
const bokehs = [
  [365, 210, 44, "rgba(255, 232, 202, 0.18)"],
  [828, 240, 62, "rgba(186, 214, 246, 0.16)"],
  [795, 535, 48, "rgba(248, 218, 184, 0.14)"],
  [412, 540, 36, "rgba(196, 218, 244, 0.14)"],
];
for (const [bx, by, br, col] of bokehs) {
  ctx.fillStyle = col;
  ctx.beginPath(); ctx.arc(bx, by, br, 0, Math.PI * 2); ctx.fill();
}
ctx.filter = "none";
ctx.restore();

// 2. Sculptural Rim-Lit Side-Profile Portrait (facing right toward the warm studio key light)
//    Authentic photographic silhouette with crisp golden rim-light along brow, nose, lips, chin & collar!
function traceProfilePath() {
  ctx.beginPath();
  // Start bottom-left shoulder
  ctx.moveTo(318, 800);
  // Left back shoulder curve rising to coat collar
  ctx.bezierCurveTo(334, 650, 388, 578, 476, 542);
  // Nape of neck rising into back of head / hair crown
  ctx.bezierCurveTo(494, 514, 496, 476, 486, 446);
  ctx.bezierCurveTo(454, 412, 434, 354, 442, 286);
  ctx.bezierCurveTo(452, 198, 516, 144, 602, 146);
  // Forehead hairline & brow ridge (facing right)
  ctx.bezierCurveTo(668, 148, 704, 188, 712, 242);
  // Forehead down to nasal bridge
  ctx.bezierCurveTo(718, 266, 718, 282, 712, 294);
  // Crisp sculpted nose profile
  ctx.lineTo(738, 344);
  ctx.quadraticCurveTo(744, 356, 730, 362);
  ctx.lineTo(714, 364);
  // Philtrum & sculpted upper/lower lips
  ctx.bezierCurveTo(722, 376, 728, 384, 714, 392);
  ctx.bezierCurveTo(724, 400, 720, 412, 708, 416);
  // Chin & jawline
  ctx.bezierCurveTo(716, 434, 712, 456, 694, 464);
  ctx.bezierCurveTo(672, 474, 646, 474, 628, 472);
  // Throat descending into structured turtleneck / studio coat
  ctx.bezierCurveTo(626, 502, 636, 526, 662, 542);
  // Right front shoulder descending
  ctx.bezierCurveTo(758, 574, 836, 648, 862, 800);
  ctx.closePath();
}

// Golden-amber halo glow wrapping right profile edge
ctx.save();
ctx.filter = "blur(18px)";
ctx.strokeStyle = "rgba(255, 224, 182, 0.55)";
ctx.lineWidth = 10;
traceProfilePath();
ctx.stroke();
ctx.filter = "none";
ctx.restore();

// Fill silhouette with deep chiaroscuro tonal modeling (NOT flat black — subtle warm-cool bounce light)
ctx.save();
traceProfilePath();
const bodyFill = ctx.createLinearGradient(440, 180, 760, 720);
bodyFill.addColorStop(0, "#1c222c");
bodyFill.addColorStop(0.52, "#151922");
bodyFill.addColorStop(0.85, "#232834");
bodyFill.addColorStop(1, "#11141c");
ctx.fillStyle = bodyFill;
ctx.fill();

// Clip inside silhouette for subtle directional light wrap on cheek, jaw, temple & shoulder
ctx.clip();

// Subtle warm rim-light wrapping into the right profile contour
ctx.save();
ctx.filter = "blur(10px)";
ctx.strokeStyle = "rgba(246, 206, 162, 0.78)";
ctx.lineWidth = 11;
traceProfilePath();
ctx.stroke();
ctx.filter = "none";
ctx.restore();

// Soft studio fill light on cheek plane & coat fold
ctx.save();
ctx.filter = "blur(24px)";
ctx.fillStyle = "rgba(148, 122, 104, 0.24)";
ctx.beginPath(); ctx.ellipse(660, 355, 58, 82, 0.1, 0, Math.PI * 2); ctx.fill();
ctx.fillStyle = "rgba(116, 138, 170, 0.18)";
ctx.beginPath(); ctx.ellipse(472, 660, 120, 110, -0.2, 0, Math.PI * 2); ctx.fill();
ctx.filter = "none";
ctx.restore();

// Subtle structured collar seam line
ctx.strokeStyle = "rgba(220, 200, 178, 0.24)";
ctx.lineWidth = 2;
ctx.beginPath();
ctx.moveTo(474, 542);
ctx.quadraticCurveTo(568, 578, 664, 542);
ctx.stroke();

ctx.restore(); // end clip

// Razor-sharp warm rim-light specular edge along forehead, nose, lips & chin
ctx.save();
ctx.strokeStyle = "rgba(255, 236, 208, 0.85)";
ctx.lineWidth = 2.4;
ctx.lineCap = "round";
ctx.beginPath();
ctx.moveTo(646, 158);
ctx.bezierCurveTo(690, 176, 708, 212, 712, 242);
ctx.bezierCurveTo(718, 266, 718, 282, 712, 294);
ctx.lineTo(738, 344);
ctx.quadraticCurveTo(744, 356, 730, 362);
ctx.lineTo(714, 364);
ctx.bezierCurveTo(722, 376, 728, 384, 714, 392);
ctx.bezierCurveTo(724, 400, 720, 412, 708, 416);
ctx.bezierCurveTo(716, 434, 712, 456, 694, 464);
ctx.stroke();
ctx.restore();

// Subtle 3:2 viewfinder framing crop ticks (cropped away in 1:1 avatar!)
ctx.strokeStyle = "rgba(220, 232, 246, 0.26)";
ctx.lineWidth = 1.5;
for (const [x1, y1, dx, dy] of [[44, 44, 34, 34], [1156, 44, -34, 34], [44, 756, 34, -34], [1156, 756, -34, -34]]) {
  ctx.beginPath(); ctx.moveTo(x1, y1 + dy); ctx.lineTo(x1, y1); ctx.lineTo(x1 + dx, y1); ctx.stroke();
}

// 35mm fine film grain + subtle flat RAW haze so Rust social-avatar visibly pops!
const imgData = ctx.getImageData(0, 0, 1200, 800);
const d = imgData.data;
for (let i = 0; i < d.length; i += 4) {
  const n = (rand() - 0.5) * 9;
  d[i]     = Math.min(255, Math.max(0, d[i] * 0.78 + 34 + n));
  d[i + 1] = Math.min(255, Math.max(0, d[i + 1] * 0.78 + 35 + n));
  d[i + 2] = Math.min(255, Math.max(0, d[i + 2] * 0.78 + 38 + n));
}
ctx.putImageData(imgData, 0, 0);
</script>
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
// 4. Real Studio Interactive Demo -> Animated WebP (Light & Dark, <=3MB)
// ---------------------------------------------------------------------------

async function recordStudioDemoWebp(browser, baseUrl, sampleImgPath, outWebpPath, tmpDir, theme = "light") {
  const framesDir = path.join(tmpDir, `demo-frames-${theme}`);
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

  await page.goto(`${baseUrl}/?theme=${theme}`, { waitUntil: "networkidle" });
  await page.waitForSelector("#emptyStage");

  // 1. Brief empty drop stage (shows Cmd+V Paste image shortcut)
  await snap(650);

  // 2. Real Clipboard Paste (Cmd+V) loading the high-detail rangefinder camera PNG
  const imgB64 = fs.readFileSync(sampleImgPath).toString("base64");
  await page.evaluate((b64) => {
    const raw = atob(b64);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
    const file = new File([bytes], "rangefinder-m04.png", { type: "image/png" });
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

  // 3. Focus intent input and progressively type Chinese prompt: "去灰提亮，做成电商白底方图"
  const chunks = ["去灰", "去灰提亮，", "去灰提亮，做成", "去灰提亮，做成电商", "去灰提亮，做成电商白底方图"];
  await page.focus("#intentInput");
  for (const text of chunks) {
    await page.fill("#intentInput", text);
    await snap(190);
  }
  await snap(320);

  // 4. Click Suggest -> shows real SUGGESTED · UNAPPLIED offline recipe review card
  await page.click("#suggestBtn");
  await page.waitForSelector("#suggestionBox:not(.hidden)");
  await page.waitForTimeout(220);
  await snap(1300);

  // 5. Click Apply Suggestion -> Rust executes the pipeline & renders 1080x1080 white padded square
  await page.click("#applySuggestionBtn");
  await page.waitForSelector("#suggestionBox", { state: "hidden" });
  await page.waitForFunction(() => {
    const dims = document.getElementById("metricDims")?.textContent || "";
    return dims.includes("1080");
  });
  await page.waitForTimeout(260);
  await snap(950);

  // 6. Sweep the before/after split slider smoothly so the change is unmistakable
  const sweep = [75, 88, 58, 26, 14, 50];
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
  await snap(550);

  // 7. Click Export -> downloads real PNG & shows clean non-overlapping toast above telemetry bar
  const downloadPromise = page.waitForEvent("download");
  await page.click("#exportBtn");
  const download = await downloadPromise;
  await download.path();
  await page.waitForSelector("#toast:not(.hidden)");
  await page.waitForTimeout(180);
  await snap(1500);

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

    // --- 0. Render high-craft deterministic studio fixtures first ---
    console.log("Rendering high-detail studio fixtures (serum bottle, rangefinder camera, document, portrait)...");
    const cleanBefore = path.join(COMPARE_DIR, "clean-product-before.png");
    const cleanAfter = path.join(COMPARE_DIR, "clean-product-after.png");
    await renderHtmlFixture(browser, buildSerumBottleFixtureHtml(), 1200, 800, cleanBefore);

    const mktBefore = path.join(COMPARE_DIR, "marketplace-square-before.png");
    const mktAfter = path.join(COMPARE_DIR, "marketplace-square-after.png");
    await renderHtmlFixture(browser, buildCameraFixtureHtml(), 1200, 800, mktBefore);

    const docBefore = path.join(COMPARE_DIR, "document-scan-before.png");
    const docAfter = path.join(COMPARE_DIR, "document-scan-after.png");
    await renderHtmlFixture(browser, buildDocumentFixtureHtml(), 1200, 800, docBefore);

    const avatarBefore = path.join(COMPARE_DIR, "social-avatar-before.png");
    const avatarAfter = path.join(COMPARE_DIR, "social-avatar-after.png");
    await renderHtmlFixture(browser, buildAvatarFixtureHtml(), 1200, 800, avatarBefore);

    // --- A. Desktop 1440x900 Studio Captures (100% self-consistent Light, Dark, Export Pack & Audit) ---
    console.log("Capturing 1440x900 desktop Studio (light, dark, export pack)...");
    const rawLight = path.join(DOCS, "studio-screenshot.png");
    const rawDark = path.join(tmpDir, "studio-dark-raw.png");
    const rawBatch = path.join(DOCS, "studio-batch-screenshot.png");
    const studioPrompt = "清理产品图，提亮，稍微锐化，导出 1200px";

    async function captureDesktopStudio(theme, outPath) {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
      await page.goto(`${baseUrl}/?theme=${theme}`, { waitUntil: "networkidle" });
      await page.setInputFiles("#fileInput", cleanBefore);
      await page.waitForSelector("#compareViewport:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      await page.fill("#intentInput", studioPrompt);
      await page.click("#suggestBtn");
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.click("#applySuggestionBtn");
      await page.waitForSelector("#suggestionBox", { state: "hidden" });
      await page.waitForFunction(() => document.getElementById("applyStateBadge")?.textContent === "APPLIED");
      await page.click('.itab[data-tab="history"]');
      await page.waitForTimeout(260);
      await page.screenshot({ path: outPath, type: "png" });
      await page.close();
    }

    await captureDesktopStudio("light", rawLight);
    fs.copyFileSync(rawLight, path.join(SITE_ASSETS, "studio-screenshot.png"));

    await captureDesktopStudio("dark", rawDark);

    // Export Pack & Audit capture (full-width focus, real serum bottle photo, clean contact sheet & PASS/WARN badges)
    {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
      await page.goto(`${baseUrl}/?theme=light`, { waitUntil: "networkidle" });
      await page.setInputFiles("#fileInput", cleanBefore);
      await page.waitForSelector("#compareViewport:not(.hidden)");
      await page.click('.itab[data-tab="presets"]');
      await page.locator(".preset-item").first().click();
      await page.waitForFunction(() => document.getElementById("applyStateBadge")?.textContent === "APPLIED");
      await page.click('[data-surface="batch"]');
      await page.selectOption("#auditProfileSelect", "ecommerce");
      await page.click("#runExportPackBtn");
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
      await page.setInputFiles("#fileInput", avatarBefore);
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

    // --- B. Mobile 390px iPhone Studio Captures (3 distinct, high-impact visual views) ---
    console.log("Capturing 390px mobile Studio views (compare + export + Xiaohongshu 3:4 <=500KB)...");
    const rawMobCompare = path.join(tmpDir, "mobile-compare-raw.png");
    const rawMobExport = path.join(tmpDir, "mobile-export-raw.png");
    const rawMobXhs = path.join(tmpDir, "mobile-xhs-raw.png");

    {
      const page = await browser.newPage({ viewport: { width: 390, height: 760 }, deviceScaleFactor: 2 });
      await page.goto(`${baseUrl}/?theme=light`, { waitUntil: "networkidle" });
      await page.setInputFiles("#fileInput", mktBefore);
      await page.waitForSelector("#compareViewport:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("afterImg")?.naturalWidth > 0);
      await page.fill("#intentInput", "去灰提亮，做成电商白底方图");
      await page.click("#suggestBtn");
      await page.waitForSelector("#suggestionBox:not(.hidden)");
      await page.click("#applySuggestionBtn");
      await page.waitForSelector("#suggestionBox", { state: "hidden" });
      await page.waitForFunction(() => (document.getElementById("metricDims")?.textContent || "").includes("1080"));
      await page.evaluate(() => window.scrollTo(0, 0));
      await page.waitForTimeout(250);
      await page.screenshot({ path: rawMobCompare, type: "png" });
      await page.close();
    }

    {
      const page = await browser.newPage({ viewport: { width: 390, height: 760 }, deviceScaleFactor: 2 });
      await page.goto(`${baseUrl}/?theme=dark`, { waitUntil: "networkidle" });
      await page.setInputFiles("#fileInput", cleanBefore);
      await page.waitForSelector("#compareViewport:not(.hidden)");
      await page.click('.itab[data-tab="presets"]');
      await page.locator(".preset-item").first().click();
      await page.waitForFunction(() => document.getElementById("applyStateBadge")?.textContent === "APPLIED");
      await page.click('[data-surface="batch"]');
      await page.selectOption("#auditProfileSelect", "ecommerce");
      await page.click("#runExportPackBtn");
      await page.waitForSelector("#packResults:not(.hidden)");
      await page.waitForFunction(() => document.getElementById("packSheetImg")?.naturalWidth > 0);
      await page.evaluate(() => {
        const target = document.getElementById("packResults");
        if (target) target.scrollIntoView({ behavior: "instant", block: "start" });
      });
      await page.waitForTimeout(250);
      await page.screenshot({ path: rawMobExport, type: "png" });
      await page.close();
    }

    // Xiaohongshu 3:4 + <=500KB mobile capture:
    // Upper half clearly shows the 3:4 Before/After split comparison of the serum bottle + compression delta;
    // lower half shows the Chinese intent + telemetry + applied History step (no wall of English JSON!).
    const xhsOutput = path.join(tmpDir, "xhs.jpg");
    const xhsPrompt = "提亮去灰，小红书封面 3:4，压到 500KB 以内";
    execFileSync(BIN, ["apply", "--input", cleanBefore, "--output", xhsOutput, "--prompt", xhsPrompt, "--json"]);
    const xhsCliBytes = fs.statSync(xhsOutput).size;
    const xhsBeforeBytes = fs.statSync(cleanBefore).size;
    const xhsDeltaPct = (((xhsCliBytes - xhsBeforeBytes) / xhsBeforeBytes) * 100).toFixed(1);

    {
      const page = await browser.newPage({ viewport: { width: 390, height: 760 }, deviceScaleFactor: 2 });
      await page.goto(`${baseUrl}/?theme=light`, { waitUntil: "networkidle" });
      await page.setInputFiles("#fileInput", cleanBefore);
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
      console.log(`Xiaohongshu JPEG: ${cliImage.length} bytes (${fmtKb(cliImage.length)}, ${xhsDeltaPct}%)`);
      // Keep the 3:4 split image + Chinese intent bar + compression telemetry + compact History step in frame!
      await page.click('.itab[data-tab="history"]');
      await page.evaluate(() => {
        const intent = document.getElementById("intentForm");
        if (intent) intent.scrollIntoView({ behavior: "instant", block: "start" });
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
      caption: `v0.4.7 · 3:4 1080×1440 · ${fmtKb(xhsCliBytes)} (${xhsDeltaPct}%)`,
    });
    fs.copyFileSync(path.join(DOCS, "iphone-xhs-targetkb.png"), path.join(SITE_ASSETS, "iphone-xhs-targetkb.png"));

    // --- C. Real Before/After Comparisons (4 Real Presets) ---
    console.log("Running real pixelpatch apply presets on all 4 studio fixtures...");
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

    // --- D. Real Studio Interactive Workflow Animated WebPs (Light & Dark) ---
    console.log("Recording real Studio workflow animated WebPs (light & dark)...");
    const demoWebpLight = path.join(DOCS, "studio-demo.webp");
    const webpLightBytes = await recordStudioDemoWebp(browser, baseUrl, mktBefore, demoWebpLight, tmpDir, "light");
    fs.copyFileSync(demoWebpLight, path.join(SITE_ASSETS, "studio-demo.webp"));
    console.log(`Generated ${demoWebpLight} (${fmtKb(webpLightBytes)})`);

    const demoWebpDark = path.join(DOCS, "studio-demo-dark.webp");
    const webpDarkBytes = await recordStudioDemoWebp(browser, baseUrl, mktBefore, demoWebpDark, tmpDir, "dark");
    fs.copyFileSync(demoWebpDark, path.join(SITE_ASSETS, "studio-demo-dark.webp"));
    console.log(`Generated ${demoWebpDark} (${fmtKb(webpDarkBytes)})`);

    // --- E. Refresh 1200x630 OG Preview ---
    console.log("Rendering fresh v0.4.7 OG preview card...");
    await renderOgCard(browser, path.join(DOCS, "mac-studio-light.png"), path.join(SITE_ASSETS, "og-preview.png"));

    console.log(
      JSON.stringify(
        {
          demo_webp_light_kb: Number((webpLightBytes / 1024).toFixed(1)),
          demo_webp_dark_kb: Number((webpDarkBytes / 1024).toFixed(1)),
          xhs_jpeg_bytes: xhsCliBytes,
          xhs_jpeg_kb: Number((xhsCliBytes / 1024).toFixed(1)),
          xhs_before_kb: Number((xhsBeforeBytes / 1024).toFixed(1)),
          xhs_delta_pct: xhsDeltaPct,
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
