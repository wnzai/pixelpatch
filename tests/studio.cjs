// Run with Node and Playwright Chromium against a release build.
const { chromium } = require(process.env.PLAYWRIGHT_PATH || "playwright");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { execFileSync, spawn } = require("node:child_process");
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
  await page.waitForFunction(() => document.querySelector("#valExposure").textContent === "+3.00 EV");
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
  const data = fs.readFileSync(await file.path());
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

async function checkLanguages(browser, url) {
  for (const [locale, expected, blocked] of [
    ["zh-TW", "zh-CN", false], ["fr-FR", "en", false], ["zh-CN", "zh-CN", true],
  ]) {
    const page = await browser.newPage({locale});
    if (blocked) {
      await page.addInitScript(() => {
        Object.defineProperty(window, "localStorage", {get() { throw new Error("blocked"); }});
      });
    }
    await page.goto(url);
    const language = () => page.locator("html").getAttribute("lang");
    const toggle = page.locator("#studioLanguageBtn");
    assert.equal(await language(), expected);
    await toggle.click();
    const chosen = expected === "en" ? "zh-CN" : "en";
    assert.equal(await language(), chosen);
    await page.reload();
    assert.equal(await language(), blocked ? expected : chosen);
    if (!blocked) {
      await page.evaluate(() => localStorage.setItem("pixelpatch_studio_language", "invalid"));
      await page.reload();
      assert.equal(await language(), expected);
    }
    await page.close();
  }
}

async function checkDynamicLabels(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 390, height: 844}});
  const el = id => page.locator("#" + id);
  const toggle = () => el("studioLanguageBtn").click();
  await page.goto(url);
  await el("intentInput").fill("证件照换蓝底");
  await el("suggestBtn").click();
  await el("suggestionBox").waitFor();
  assert.match(await el("suggestionHints").innerText(), /background replacement/);
  await toggle();
  assert.match(await el("suggestionHints").innerText(), /换底色|更换证件照底色/);
  assert.equal(await el("applySuggestionBtn").innerText(), "暂不支持");
  assert.ok(await el("applySuggestionBtn").isDisabled());
  await el("dismissSuggestionBtn").click();
  await page.locator('[data-surface="batch"]').click();
  await el("auditProfileSelect").selectOption("strict");
  await el("auditMaxKbInput").fill("1");
  const sample = await (await page.request.get(url + "/api/sample")).body();
  const files = [{name: "sample.png", mimeType: "image/png", buffer: sample}];
  await el("batchFilesInput").setInputFiles(files);
  await el("auditFilesInput").setInputFiles(files);
  await el("runWebBatchBtn").click();
  await el("batchResults").waitFor();
  await el("runStandaloneAuditBtn").click();
  await el("standaloneAuditResults").waitFor();
  await page.locator('[data-batch-filter="pass"]').click();
  assert.match(await el("batchItemList").innerText(), /没有|无匹配|暂无/);
  assert.match(await el("standaloneAuditList").innerText(), /体积超限/);
  assert.match(await el("standaloneAuditMeta").innerText(), /严格禁止放大/);
  await toggle();
  assert.equal(await el("auditProfileSelect").inputValue(), "strict");
  assert.equal(await el("auditMaxKbInput").inputValue(), "1");
  assert.match(await el("batchQueueInfo").innerText(), /Queued 1.*sample.png/);
  assert.match(await el("batchItemList").innerText(), /No batch items match/);
  assert.match(await el("standaloneAuditList").innerText(), /File size .* exceeds/);
  assert.match(await el("standaloneAuditMeta").innerText(), /Strict Zero-Upscale/);
  await page.locator('[data-batch-filter="attention"]').click();
  assert.match(await el("batchItemList").innerText(), /sample.png/);
  await page.close();
}

async function checkCrop(browser, url, binary, locale) {
  const page = await browser.newPage({locale, viewport: {width: 1440, height: 900}});
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.setDefaultTimeout(10000);
  const el = id => page.locator("#" + id);
  const click = id => el(id).click();
  const toggle = () => click("studioLanguageBtn");
  const pending = () => page.waitForFunction(() => window.heldResponse);
  const release = () => page.evaluate(() => window.releaseResponse());
  const waitApplied = () => page.waitForFunction(() =>
    ["APPLIED", "已应用"].includes(document.querySelector("#applyStateBadge").textContent));
  const snapshot = () => page.evaluate(() => ({
    before: document.querySelector("#beforeImg").src,
    after: document.querySelector("#afterImg").src,
    history: document.querySelector("#historyCounter").textContent,
    dims: document.querySelector("#metricDims").textContent,
    mode: document.querySelector("[data-mode].active").dataset.mode,
    fields: ["splitSlider", "intentInput", "aiUrlInput", "aiModelInput", "recipeJsonArea",
      "ctrlTargetKb", "ctrlJpegQuality", "exportFormat"].map(id => document.getElementById(id).value),
  }));
  const crop = {op: "crop", x: 0, y: 0, width: 48, height: 32};
  const recipe = (...operations) => JSON.stringify({version: 1, strip_metadata: true, operations});
  const valid = recipe(crop);
  const invalid = recipe(crop, {...crop, x: 80, width: 32});
  const apply = async text => {
    await el("recipeJsonArea").fill(text);
    await click("applyJsonBtn");
  };
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-studio-"));
  const input = path.join(dir, "input.png");
  const output = path.join(dir, "output.jpg");
  const file = path.join(dir, "recipe.json");
  try {
    execFileSync(binary, ["sample", "--width", "96", "--height", "64", "-o", input]);
    fs.writeFileSync(file, valid);
    execFileSync(binary, ["apply", "-i", input, "-o", output, "-r", file, "--quality", "82", "--target-kb", "20"]);
    const expected = fs.readFileSync(output);
    await page.goto(url);
    await page.locator('[data-tab="history"]').click();
    await apply(valid);
    await el("errorBanner").waitFor();
    assert.equal(await el("historyCounter").innerText(), "1/1");
    await el("fileInput").setInputFiles(input);
    await waitApplied();
    await el("exportFormat").selectOption("jpeg");
    await page.locator('[data-tab="adjust"]').click();
    for (const [id, value] of [["ctrlTargetKb", "20"], ["ctrlJpegQuality", "82"]]) {
      await el(id).fill(value);
      await el(id).dispatchEvent("change");
    }
    await waitApplied();
    await page.locator('[data-tab="history"]').click();

    // Hold the real server response so the switch and later edits can race it.
    await page.evaluate(() => {
      const request = window.fetch;
      window.fetch = async (...args) => {
        const response = await request(...args);
        if (args[0] === "/api/process" && !args[1].signal && window.holdNext) {
          window.holdNext = false;
          await new Promise(resolve => {
            window.heldResponse = true;
            window.releaseResponse = () => {
              window.heldResponse = false;
              resolve();
            };
          });
        }
        return response;
      };
    });
    const hold = () => page.evaluate(() => { window.holdNext = true; });
    await hold();
    await apply(valid);
    await pending();
    const beforeCommit = await snapshot();
    assert.ok(await el("toast").isHidden());
    await toggle();
    assert.deepEqual(await snapshot(), beforeCommit);
    await release();
    await el("toast").waitFor();
    assert.match(await el("toast").innerText(), /已校验并应用|Validated & applied/);
    assert.equal(await el("metricDims").innerText(), "96×64 → 48×32");
    assert.equal(await el("afterImg").evaluate(async img => {
      await img.decode();
      return img.naturalWidth;
    }), 48);
    const committed = await snapshot();
    assert.deepEqual(Buffer.from(committed.after.split(",")[1], "base64"), expected);
    await click("aiSettingsBtn");
    await el("aiUrlInput").fill("http://127.0.0.1:11434/v1");
    await el("aiModelInput").fill("draft model");
    await el("intentInput").fill("未提交的 prompt");
    await el("splitSlider").fill("27");
    await page.locator('[data-mode="after"]').click();
    await apply(invalid);
    await el("errorBanner").waitFor();
    assert.ok(await el("toast").isHidden());
    const failed = await snapshot();
    assert.equal(failed.history, committed.history);
    assert.equal(failed.before, committed.before);
    assert.equal(failed.after, committed.after);
    assert.equal(failed.fields[4], invalid);
    assert.ok(await el("redoBtn").isDisabled());
    for (const lang of ["zh-CN", "en"]) {
      if (await page.locator("html").getAttribute("lang") !== lang) await toggle();
      assert.deepEqual(await snapshot(), failed);
      assert.match(await el("errorBannerText").innerText(), lang === "zh-CN"
        ? /裁剪区域.*80, 0, 32×32.*48×32/ : /Invalid crop rectangle.*80, 0, 32x32.*48x32/);
      assert.equal(await el("undoBtn").getAttribute("aria-label"), lang === "zh-CN" ? "撤销配方步骤" : "Undo recipe step");
      assert.match(await page.locator(".history-entry.current").innerText(), lang === "zh-CN" ? /应用自定义/ : /Applied Custom/);
      assert.match(await page.locator(".step-remove").getAttribute("aria-label"), lang === "zh-CN" ? /移除.*裁剪/ : /Remove.*crop/);
      const download = page.waitForEvent("download");
      await click("exportBtn");
      const bytes = fs.readFileSync(await (await download).path());
      assert.deepEqual(bytes, expected);
      console.log(locale, lang, "preview, export and CLI match", bytes.length, createHash("sha256").update(bytes).digest("hex"));
    }
    await el("recipeFileInput").setInputFiles({name: "bad.json", mimeType: "application/json", buffer: Buffer.from(invalid)});
    await page.waitForFunction(() => document.querySelector("#errorBannerText").textContent.includes("bad.json"));
    assert.ok(await el("toast").isHidden());
    assert.deepEqual(await snapshot(), failed);
    await click("undoBtn");
    await waitApplied();
    assert.ok(await el("redoBtn").isEnabled());
    await toggle();
    assert.ok(await el("redoBtn").isEnabled());
    await click("redoBtn");
    await waitApplied();
    assert.equal((await snapshot()).after, committed.after);
    assert.deepEqual(JSON.parse(await el("recipeJsonArea").inputValue()), JSON.parse(valid));
    for (const stale of [invalid, recipe({...crop, width: 24})]) {
      await hold();
      await apply(stale);
      await pending();
      await apply(valid);
      await el("toast").waitFor();
      const current = await snapshot();
      await release();
      // Yield one browser task after releasing the fetch continuation.
      await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
      assert.deepEqual(await snapshot(), current);
      assert.ok(await el("errorBanner").isHidden());
    }
    const resize = {op: "resize", width: 192, height: 128, fit: "exact"};
    await apply(recipe(resize, {...crop, x: 110}));
    await el("toast").waitFor();
    const resized = await snapshot();
    await page.locator(".step-remove").first().click();
    await el("errorBanner").waitFor();
    assert.deepEqual(await snapshot(), resized);
    await page.locator('[data-tab="adjust"]').click();
    await el("ctrlResizeW").fill("96");
    await page.waitForFunction(() => document.querySelector("#ctrlResizeW").value === "192");
    assert.deepEqual(await snapshot(), resized);
    assert.deepEqual(errors, []);
  } finally {
    await page.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}


async function main() {
  const binary = process.argv[2] || "target/release/pixelpatch";
  const server = spawn(binary, ["serve", "--port", "0"]);
  let browser;
  try {
    const [data] = await once(server.stdout, "data");
    const url = data.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    browser = await chromium.launch({headless: true});
    await check(await browser.newPage({viewport: {width: 1440, height: 900}}), url);
    await checkTheme(browser, url);
    await checkLanguages(browser, url);
    await checkDynamicLabels(browser, url);
    for (const locale of ["en-US", "zh-CN"]) await checkCrop(browser, url, binary, locale);
  } finally {
    await browser?.close();
    server.kill();
  }
}
main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
