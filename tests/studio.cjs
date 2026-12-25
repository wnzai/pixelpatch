// Run with Node and Playwright Chromium against a release build.
const { chromium } = require(process.env.PLAYWRIGHT_PATH || "playwright");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const assert = require("node:assert/strict");

async function check(page, url) {
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => {
    if (message.type() === "error") errors.push(message.text());
  });
  page.setDefaultTimeout(10000);
  await page.goto(url + "?theme=dark");
  const el = id => page.locator("#" + id);
  const tab = name => page.locator('[data-tab="' + name + '"]');
  const dims = () => el("metricDims").innerText();
  const suggest = async prompt => {
    await el("intentInput").fill(prompt);
    await el("suggestBtn").click();
    await el("suggestionBox").waitFor();
  };
  await page.locator(".preset-item").first().waitFor({state: "attached"});
  await el("sampleBtn").click();
  await page.waitForFunction(() => document.querySelector("#applyStateBadge").textContent === "APPLIED");
  await suggest("证件照换蓝底");
  const hint = await el("suggestionHints").innerText();
  assert.ok(hint && !(await el("suggestionRationale").innerText()).includes(hint));
  const contrast = await el("suggestionHints").evaluate(node => {
    const luminance = color => color.match(/\d+/g).map(c => {
      const v = c / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    }).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
    const style = getComputedStyle(node);
    return [style.backgroundColor, getComputedStyle(document.body).backgroundColor].map(bg =>
      (luminance(style.color) + 0.05) / (luminance(bg) + 0.05));
  });
  console.log("WARN contrast", contrast);
  assert.ok(contrast.every(value => value >= 4.5));
  await page.keyboard.press("Escape");
  assert.ok(await el("suggestionBox").isHidden());
  await suggest("小红书封面 3:4");
  const before = await dims();
  const response = page.waitForResponse(r => r.url().endsWith("/api/process"));
  const immediate = await el("applySuggestionBtn").evaluate(button => {
    button.click();
    return [document.querySelector("#applyStateBadge").textContent, document.querySelector("#metricDims").textContent];
  });
  assert.equal(immediate[0], "RUNNING");
  const report = (await (await response).json()).report;
  assert.deepEqual([report.after.width, report.after.height], [1080, 1440]);
  await page.waitForFunction(() => document.querySelector("#metricDims").textContent.includes("1080×1440"));
  console.log("Dimensions", before, immediate, report.after.width, report.after.height, await dims());
  assert.equal(await el("afterImg").evaluate(async img => {
    await img.decode();
    return img.naturalWidth;
  }), 1080);
  await el("aiSettingsBtn").focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  assert.ok(await el("aiDrawer").isHidden());
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.id), "suggestBtn");
  await page.setViewportSize({width: 390, height: 844});
  for (const item of await page.locator('[role="tab"]:not([data-surface="batch"])').all()) {
    await item.click();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    console.log("tab", await item.innerText(), overflow);
    assert.equal(overflow, 0);
  }
  await tab("history").click();
  for (const id of ["loadRecipeFileBtn", "saveRecipeFileBtn", "copyJsonBtn"]) {
    const box = await el(id).boundingBox();
    assert.ok(box.height >= 32, `${id} tap target ${box.height}px`);
  }
  await page.locator('[data-surface="batch"]').click();
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
  // Audit profile summary formats width-only dimensions cleanly, lists alpha gate on strict, and reflects Max KB override.
  await el("auditProfileSelect").selectOption("web-delivery");
  const webSummary = await el("auditProfileSummary").innerText();
  assert.match(webSummary, /min 320px width/);
  assert.doesNotMatch(webSummary, /320×0px/);
  await el("auditProfileSelect").selectOption("strict");
  assert.match(await el("auditProfileSummary").innerText(), /alpha preserved/);
  await el("auditMaxKbInput").fill("100");
  assert.match(await el("auditProfileSummary").innerText(), /budget ≤100 KB \(override\)/);
  await el("auditMaxKbInput").fill("");
  await el("auditProfileSelect").selectOption("balanced");
  await page.locator('[data-surface="single"]').click();
  await tab("adjust").click();
  await page.setViewportSize({width: 1440, height: 900});
  await suggest("压到 500kb");
  await el("applySuggestionBtn").click();
  assert.equal(await el("ctrlTargetKb").inputValue(), "500");
  assert.equal(await el("exportFormat").inputValue(), "jpeg");
  await suggest("提亮");
  await el("applySuggestionBtn").click();
  assert.equal(await el("ctrlTargetKb").inputValue(), "");
  // The History tab badge tracks the Undo position, not only the entry count.
  const tabCount = () => el("historyTabCount").innerText();
  const counter = () => el("historyCounter").innerText();
  const [step, total] = (await tabCount()).split("/").map(Number);
  assert.ok(total >= 2 && step === total, await tabCount());
  await el("undoBtn").click();
  assert.equal(await el("ctrlTargetKb").inputValue(), "500");
  assert.equal(await tabCount(), `${total - 1}/${total}`);
  assert.equal(await tabCount(), await counter());
  await tab("history").click();
  assert.equal(await page.locator(".history-entry.current").count(), 1);
  assert.equal(await page.locator(".history-entry.future").count(), 1);
  await tab("adjust").click();
  await el("redoBtn").click();
  assert.equal(await el("ctrlTargetKb").inputValue(), "");
  assert.equal(await tabCount(), `${total}/${total}`);
  console.log("history tab", await tabCount());

  const original = await el("recipeJsonArea").inputValue();
  await el("ctrlExposure").evaluate(input => {
    input.value = "1";
    input.dispatchEvent(new Event("input", {bubbles: true}));
    document.querySelector("#undoBtn").click();
  });
  assert.equal(await el("recipeJsonArea").inputValue(), original);
  await el("redoBtn").click();
  assert.equal(await el("ctrlExposure").inputValue(), "1");
  await el("ctrlExposure").focus();
  await page.keyboard.press("ArrowRight");
  await tab("presets").click();
  await page.locator(".preset-item").first().click();
  const preset = JSON.parse(await el("recipeJsonArea").inputValue());
  await tab("adjust").click();
  // Fine-grained 0.01 sliders display exact preset values without snapping (e.g. +0.16 EV, +0.05).
  assert.equal(await el("valExposure").innerText(), "+0.16 EV");
  assert.equal(await el("valSaturation").innerText(), "+0.05");
  // PSNR telemetry always formats to two decimal places matching CLI output.
  await page.waitForFunction(() => /^\d+\.\d{2} dB$/.test(document.querySelector("#metricPsnr").textContent));
  // Imported recipe JSON values outside the visual slider range still display their exact value.
  await tab("history").click();
  await el("recipeJsonArea").fill(JSON.stringify({version: 1, name: "High EV", strip_metadata: true, operations: [{op: "exposure", stops: 3.0}]}));
  await el("applyJsonBtn").click();
  await tab("adjust").click();
  assert.equal(await el("valExposure").innerText(), "+3.00 EV");
  await el("undoBtn").click();
  await el("ctrlContrast").focus();
  await page.keyboard.press("ArrowRight");
  const latest = await el("recipeJsonArea").inputValue();
  const unchanged = ops => ops.filter(op => op.op !== "contrast");
  assert.deepEqual(unchanged(JSON.parse(latest).operations), unchanged(preset.operations));
  await page.evaluate(() => {
    for (let i = 0; i < 3; i++) document.querySelector("#undoBtn").click();
    for (let i = 0; i < 3; i++) document.querySelector("#redoBtn").click();
  });
  assert.equal(await el("recipeJsonArea").inputValue(), latest);
  await el("exportFormat").selectOption("jpeg");
  const download = page.waitForEvent("download");
  await page.route("**/api/export", async route => {
    await el("exportFormat").selectOption("png");
    await route.continue();
  });
  await el("exportBtn").click();
  const file = await download;
  console.log("download", file.suggestedFilename(), errors);
  assert.match(file.suggestedFilename(), /\.jpg$/);
  const data = require("node:fs").readFileSync(await file.path());
  assert.equal(data.subarray(0, 2).toString("hex"), "ffd8");
  await page.waitForFunction(() => document.querySelector("#applyStateBadge").textContent === "APPLIED");
  assert.deepEqual(errors, []);

  // A stopped server surfaces as a bare "Failed to fetch"; Studio must explain it.
  await page.route("**/api/suggest", route => route.abort("connectionrefused"));
  await el("intentInput").fill("提亮");
  await el("suggestBtn").click();
  await el("errorBanner").waitFor();
  const lost = await el("errorBannerText").innerText();
  console.log("server gone", lost);
  assert.match(lost, /Lost connection to the local PixelPatch server/);
  await page.unroute("**/api/suggest");

  // iPhone HEIC: name the format and the fix instead of "corrupted image".
  const heic = Buffer.concat([
    Buffer.from([0, 0, 0, 24]), Buffer.from("ftypheic"), Buffer.alloc(4), Buffer.from("mif1heic"),
  ]);
  await el("fileInput").setInputFiles({name: "IMG_0001.HEIC", mimeType: "image/heic", buffer: heic});
  await page.waitForFunction(() => /HEIC/.test(document.querySelector("#errorBannerText").textContent));
  const heicMsg = await el("errorBannerText").innerText();
  console.log("heic", heicMsg);
  assert.match(heicMsg, /HEIC\/HEIF images are not supported/);
  assert.match(heicMsg, /Convert it to JPEG/);
}

// Studio follows the system light/dark setting until the user picks one,
// then remembers that choice across reloads.
async function checkTheme(browser, url) {
  const theme = page => page.evaluate(() => document.documentElement.dataset.theme);
  const context = await browser.newContext({colorScheme: "dark"});
  const page = await context.newPage();
  await page.goto(url);
  assert.equal(await theme(page), "dark");
  assert.equal(await page.locator("#studioThemeLabel").innerText(), "Light");
  await page.emulateMedia({colorScheme: "light"});
  await page.waitForFunction(() => document.documentElement.dataset.theme === "light");
  await page.emulateMedia({colorScheme: "dark"});
  await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");

  await page.locator("#studioThemeBtn").click();
  assert.equal(await theme(page), "light");
  await page.reload();
  assert.equal(await theme(page), "light");
  await page.emulateMedia({colorScheme: "light"});
  await page.emulateMedia({colorScheme: "dark"});
  assert.equal(await theme(page), "light");
  assert.equal(await page.locator("#studioThemeLabel").innerText(), "Dark");
  await page.goto(url + "?theme=dark");
  assert.equal(await theme(page), "dark");
  await context.close();

  const light = await browser.newContext({colorScheme: "light"});
  const lightPage = await light.newPage();
  await lightPage.goto(url);
  assert.equal(await theme(lightPage), "light");
  await light.close();
  console.log("theme follows system and remembers manual choice");
}

async function main() {
  const server = spawn(process.argv[2] || "target/release/pixelpatch", ["serve", "--port", "0"]);
  let browser;
  try {
    const [data] = await once(server.stdout, "data");
    const url = data.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    browser = await chromium.launch({headless: true});
    await check(await browser.newPage({viewport: {width: 1440, height: 900}}), url);
    await checkTheme(browser, url);
  } finally {
    await browser?.close();
    server.kill();
  }
}
main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
