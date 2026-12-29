// Run with Node and Playwright Chromium against a release build.
// Pass a browser name after the binary path to run only the batch checks.
const { chromium, firefox, webkit } = require(process.env.PLAYWRIGHT_PATH || "playwright");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { execFileSync, spawn } = require("node:child_process");
const { once } = require("node:events");
const { fileURLToPath } = require("node:url");
const assert = require("node:assert/strict");

// Each run gets its own downloads folder; main() creates and removes it.
let downloadsDir = null;
const FIREFOX_SAVE_MS = 10000;
// Overridable so the cleanup self-test can exercise timeouts quickly.
let CLOSE_MS = Number(process.env.PIXELPATCH_STUDIO_CLOSE_MS) || 15000;
const EXIT_GRACE_MS = Number(process.env.PIXELPATCH_STUDIO_EXIT_GRACE_MS) || 5000;

// Fail with a labelled error instead of waiting forever. The original promise
// keeps running, so a later rejection is observed to avoid an unhandled error.
async function bounded(promise, ms, label) {
  promise.catch(() => {});
  let timer;
  try {
    return await Promise.race([promise, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(`Timed out after ${ms} ms: ${label}`)), ms);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

// Run `body`, then every cleanup in order, each within CLOSE_MS. All cleanups
// are attempted even when the body or an earlier cleanup fails. The first
// failure always wins: a body error is rethrown unchanged with any cleanup
// failures attached, and cleanup failures alone are thrown after all ran.
async function runWithCleanup(body, cleanups) {
  let primary = null;
  let result;
  try {
    result = await body();
  } catch (error) {
    primary = error instanceof Error ? error : new Error(String(error));
  }
  const secondary = [];
  for (const [label, cleanup] of cleanups) {
    try {
      await bounded(Promise.resolve().then(cleanup), CLOSE_MS, label);
    } catch (error) {
      secondary.push(new Error(`Cleanup ${label} failed: ${String(error?.message ?? error).split("\n")[0]}`, {cause: error}));
    }
  }
  if (primary) {
    if (secondary.length) {
      primary.cleanupErrors = secondary.map(error => error.message);
      if (typeof primary.stack === "string") {
        primary.stack += "\n  Cleanup after this failure also failed:\n" + primary.cleanupErrors.map(text => "    " + text).join("\n");
      }
    }
    throw primary;
  }
  if (secondary.length === 1) throw secondary[0];
  if (secondary.length) throw new AggregateError(secondary, secondary.map(error => error.message).join("; "));
  return result;
}

function savedWebpFiles() {
  return fs.readdirSync(downloadsDir).filter(name => name.endsWith(".webp")).sort();
}

// Move checked files aside so a later save of the same name is not renamed by Firefox.
let checkedWebp = 0;
function archiveCheckedWebp(file) {
  const archive = path.join(downloadsDir, "checked");
  fs.mkdirSync(archive, {recursive: true});
  fs.renameSync(path.join(downloadsDir, file), path.join(archive, `${++checkedWebp}-${file}`));
}

// Firefox saves WebP straight into the downloads folder and opens the file in
// a new tab instead of emitting a download event. Start listening before the
// click so the saved file can be checked rather than only the suggested name.
function watchFirefoxWebpSave(page) {
  assert.ok(downloadsDir, "Firefox WebP checks need the per-run downloads folder");
  return {before: savedWebpFiles(), opening: page.context().waitForEvent("page", {timeout: FIREFOX_SAVE_MS})};
}

async function firefoxSavedWebp(page, watch, name, expected, reset) {
  const label = `Firefox WebP save of ${name}`;
  let tab = null;
  return runWithCleanup(async () => {
    try {
      tab = await watch.opening;
    } catch (error) {
      throw new Error(`${label}: no tab opened for a saved file (${error.message.split("\n")[0]})`);
    }
    assert.equal(await tab.opener(), page, `${label}: the file tab belongs to another page`);
    await tab.waitForURL(/^file:/, {timeout: FIREFOX_SAVE_MS});
    const shown = fileURLToPath(tab.url());
    assert.equal(fs.realpathSync(path.dirname(shown)), fs.realpathSync(downloadsDir), `${label}: saved outside the run folder`);
    // Exactly one new WebP file, under the suggested name, with the expected bytes.
    const deadline = Date.now() + FIREFOX_SAVE_MS;
    let added = [];
    let bytes = null;
    while (Date.now() < deadline) {
      added = savedWebpFiles().filter(file => !watch.before.includes(file));
      if (added.length === 1) {
        bytes = fs.readFileSync(path.join(downloadsDir, added[0]));
        if (bytes.length === expected.length) break;
      }
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.equal(added.length, 1, `${label}: expected one new WebP file, found ${JSON.stringify(added)}`);
    assert.equal(added[0].normalize("NFC"), name.normalize("NFC"), `${label}: saved under another name`);
    assert.equal(path.basename(shown).normalize("NFC"), name.normalize("NFC"), `${label}: tab shows another file`);
    assert.ok(bytes.equals(expected), `${label}: saved ${bytes.length} bytes that differ from the ${expected.length}-byte preview`);
    archiveCheckedWebp(added[0]);
    return bytes;
  }, [
    [`closing the file tab for ${name}`, () => tab?.close()],
    // Clear the navigation Firefox leaves pending on the exporting page.
    [`reloading the page that exported ${name}`, () => page.goto(reset)],
  ]);
}

// Deterministic checks of runWithCleanup and the Firefox WebP helper with fakes.
async function checkCleanupOrdering() {
  const saved = downloadsDir;
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-cleanup-selftest-"));
  const savedClose = CLOSE_MS;
  const savedChecked = checkedWebp;
  try {
    downloadsDir = dir;
    CLOSE_MS = 200;
    const attempts = [];
    const fake = (failing, hang) => {
      const page = {goto: async () => { attempts.push("goto"); if (failing.includes("reload")) throw new Error("reload failed"); }};
      const tab = {
        opener: async () => page, waitForURL: async () => {},
        url: () => require("node:url").pathToFileURL(path.join(dir, "a.webp")).href,
        close: () => { attempts.push("close"); if (hang) return new Promise(() => {}); if (failing.includes("close")) throw new Error("close failed"); },
      };
      return {page, watch: {opening: Promise.resolve(tab), before: []}};
    };
    const run = async (bytes, expected, failing, hang = false) => {
      attempts.length = 0;
      fs.rmSync(path.join(dir, "checked"), {recursive: true, force: true});
      fs.writeFileSync(path.join(dir, "a.webp"), bytes);
      const {page, watch} = fake(failing, hang);
      try {
        return {value: await firefoxSavedWebp(page, watch, "a.webp", Buffer.from(expected), "reset"), attempts: [...attempts]};
      } catch (error) {
        return {error, attempts: [...attempts]};
      }
    };
    const byteError = /saved 1 bytes that differ from the 1-byte preview/;
    // A body failure stays primary whatever the cleanup does, and every cleanup still runs.
    for (const [failing, hang, notes] of [
      [[], false, []],
      [["close"], false, [/closing the file tab for a\.webp failed: close failed/]],
      [["reload"], false, [/reloading the page that exported a\.webp failed: reload failed/]],
      [["close", "reload"], false, [/close failed/, /reload failed/]],
      [[], true, [/closing the file tab for a\.webp failed: Timed out after 200 ms/]],
    ]) {
      const result = await run("A", "B", failing, hang);
      assert.ok(result.error instanceof assert.AssertionError, `body failure must stay primary with ${failing} ${hang}`);
      assert.match(result.error.message, byteError);
      assert.deepEqual(result.attempts, ["close", "goto"], "every cleanup must be attempted");
      assert.equal((result.error.cleanupErrors || []).length, notes.length);
      notes.forEach((note, i) => assert.match(result.error.cleanupErrors[i], note));
      if (notes.length) assert.match(result.error.stack, /Cleanup after this failure also failed/);
    }
    // Only cleanup fails: the passing body does not hide it.
    const close = await run("A", "A", ["close"]);
    assert.match(close.error.message, /^Cleanup closing the file tab for a\.webp failed: close failed$/);
    assert.deepEqual(close.attempts, ["close", "goto"]);
    const both = await run("A", "A", ["close", "reload"]);
    assert.ok(both.error instanceof AggregateError);
    assert.equal(both.error.errors.length, 2);
    const hung = await run("A", "A", [], true);
    assert.match(hung.error.message, /Timed out after 200 ms: closing the file tab/);
    // A clean run still checks strictly and returns the bytes.
    const ok = await run("A", "A", []);
    assert.equal(ok.error, undefined);
    assert.deepEqual(ok.value, Buffer.from("A"));
    console.log("Cleanup keeps the first failure, reports cleanup-only failures and bounds hung cleanup");
  } finally {
    CLOSE_MS = savedClose;
    checkedWebp = savedChecked;
    downloadsDir = saved;
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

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
  assert.match(await el("toast").innerText(), /Download requested for .*jpg.*Check/);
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

const tabDraftKey = "pixelpatch_studio_tab_draft";

async function checkComposition(browser, url, localOnly = false) {
  for (const [locale, theme, width] of [["zh-CN", "dark", 320], ["en-US", "light", 1440]]) {
    if (localOnly && width !== 320) continue;
    const page = await browser.newPage({locale, viewport: {width, height: 844}});
    const el = id => page.locator("#" + id);
    const prompt = el("intentInput");
    const editor = el("recipeJsonArea");
    const warning = el("errorBanner");
    const suggestion = el("suggestionBox");
    const stored = () => page.evaluate(key => JSON.parse(sessionStorage.getItem(key)), tabDraftKey);
    const draft = '{"名称":"海报", "operations": [';
    const candidate = "春日候选";
    const requests = [];
    page.on("request", r => {
      if (r.url().endsWith(localOnly ? "/api/suggest/local" : "/api/suggest")) requests.push(r.postDataJSON().prompt);
    });
    try {
      await page.goto(url + "?theme=" + theme);
      if (localOnly) {
        await el("aiSettingsBtn").click();
        await el("localRulesOnly").check();
        await el("closeAiDrawerBtn").click();
      }
      const cdp = browser.browserType().name() === "chromium" ? await page.context().newCDPSession(page) : null;
      // CDP exercises native defaults. Other engines can only simulate DOM events.
      const begin = async field => {
        await field.focus();
        await field.evaluate(node => node.setSelectionRange(node.value.length, node.value.length));
        if (cdp) {
          await cdp.send("Input.imeSetComposition", {text: candidate, selectionStart: candidate.length, selectionEnd: candidate.length});
        } else {
          await field.evaluate((node, text) => {
            node.dispatchEvent(new CompositionEvent("compositionstart", {bubbles: true}));
            node.value += text;
            node.dispatchEvent(new InputEvent("input", {bubbles: true, isComposing: true, inputType: "insertCompositionText", data: text}));
          }, candidate);
        }
      };
      const finish = async (field, text) => {
        if (cdp) {
          if (text) await cdp.send("Input.insertText", {text});
          else await cdp.send("Input.imeSetComposition", {text: "", selectionStart: 0, selectionEnd: 0});
        } else {
          await field.evaluate((node, data) => node.dispatchEvent(new CompositionEvent("compositionend", {bubbles: true, data})), text);
        }
      };
      await page.locator('[data-tab="history"]').click();
      await editor.fill(draft);
      await begin(editor);
      await finish(editor, candidate);
      assert.equal(await stored(), null);
      await editor.fill(draft);
      await el("enableTabDraft").click();
      await el("applyJsonBtn").click();
      await warning.waitFor();
      await prompt.fill("提亮 ");
      await begin(prompt);
      await page.keyboard.press("Enter");
      await page.keyboard.press("Escape");
      assert.ok(await warning.isVisible());
      assert.ok(await suggestion.isHidden());
      assert.deepEqual(requests, []);
      await finish(prompt, "");
      assert.equal(await prompt.inputValue(), "提亮 ");
      await begin(prompt);
      await finish(prompt, candidate);
      await page.keyboard.press("Enter");
      await suggestion.waitFor();
      assert.deepEqual(requests, ["提亮 " + candidate]);
      await begin(prompt);
      await page.keyboard.press("Escape");
      assert.ok(await suggestion.isVisible());
      await finish(prompt, "");
      assert.ok(await suggestion.isVisible());
      await begin(prompt);
      await finish(prompt, candidate);
      assert.ok(await suggestion.isHidden());
      assert.deepEqual(requests, ["提亮 " + candidate]);
      await prompt.press("Enter");
      await suggestion.waitFor();
      await page.keyboard.press("Escape");
      assert.ok(await suggestion.isHidden());
      await el("applyJsonBtn").click();
      await warning.waitFor();
      await begin(editor);
      assert.equal(await stored(), draft);
      await page.keyboard.press("Escape");
      assert.ok(await warning.isVisible());
      await finish(editor, "");
      assert.equal(await editor.inputValue(), draft);
      await begin(editor);
      await finish(editor, candidate);
      assert.equal(await stored(), draft + candidate);
      await begin(editor);
      assert.equal(await stored(), draft + candidate);
      await page.reload();
      await el("restoreTabDraft").click();
      assert.equal(await editor.inputValue(), draft + candidate);
      if (localOnly) {
        assert.ok(!await el("localRulesOnly").isChecked());
        assert.match(await el("suggestionMode").innerText(), /下次请求：本地规则 ·/);
        assert.equal(requests.length, 2);
        await el("aiSettingsBtn").click();
        await el("localRulesOnly").check();
        await el("closeAiDrawerBtn").click();
      }
      await prompt.fill("去灰");
      // Missing compositionend on focus transfer must not leak the candidate.
      await prompt.evaluate(node => {
        node.dispatchEvent(new CompositionEvent("compositionstart"));
        node.value += "候选";
      });
      await editor.focus();
      await prompt.press("Enter");
      await suggestion.waitFor();
      assert.deepEqual(requests, ["提亮 " + candidate, "提亮 " + candidate + candidate, "去灰"]);
    } finally {
      await page.close();
    }
  }
}

async function checkKeepColor(browser, url) {
  const bytes = Buffer.from(await (await fetch(url + "/api/sample")).arrayBuffer());
  for (const [locale, theme, keep, mono] of [
    ["zh-CN", "dark", "别转成黑白，请保持彩色", "不要锐化，转成黑白"],
    ["en-US", "light", "Don't make it black and white, keep it in color", "Don’t sharpen, make it monochrome"],
  ]) {
    const page = await browser.newPage({locale, viewport: {width: 320, height: 844}});
    const el = id => page.locator("#" + id);
    const requests = [];
    page.on("request", request => {
      const path = new URL(request.url()).pathname;
      if (path.startsWith("/api/suggest")) requests.push(path);
    });
    try {
      await page.goto(url + "?theme=" + theme);
      await el("aiSettingsBtn").click();
      await el("localRulesOnly").check();
      await el("closeAiDrawerBtn").click();
      await el("fileInput").setInputFiles({name: "sample.png", mimeType: "image/png", buffer: bytes});
      await page.waitForSelector("#exportBtn:enabled");
      for (const [index, prompt] of [keep, mono].entries()) {
        await el("intentInput").fill(prompt);
        await el("intentInput").press("Enter");
        await el("suggestionBox").waitFor();
        const preserve = prompt === keep;
        assert.match(await el("suggestionRationale").innerText(),
          preserve ? /保留色彩|kept color/ : /灰度|monochrome/);
        assert.equal(await el("suggestionTags").locator(".tag").count(), preserve ? 0 : 2);
        await el("applySuggestionBtn").click();
        await page.waitForFunction(step => document.querySelector("#historyCounter").textContent === step &&
          ["APPLIED", "已应用"].includes(document.querySelector("#applyStateBadge").textContent),
          (index + 2) + "/" + (index + 2));
        const preview = await el("afterImg").getAttribute("src");
        const expected = Buffer.from(preview.split(",")[1], "base64");
        const pixels = await page.evaluate(async () => {
          const read = async id => {
            const image = document.getElementById(id);
            await image.decode();
            const canvas = document.createElement("canvas");
            canvas.width = image.naturalWidth;
            canvas.height = image.naturalHeight;
            const ctx = canvas.getContext("2d");
            ctx.drawImage(image, 0, 0);
            return ctx.getImageData(0, 0, canvas.width, canvas.height).data;
          };
          const before = await read("beforeImg");
          const after = await read("afterImg");
          return {
            unchanged: before.length === after.length && before.every((v, i) => v === after[i]),
            color: after.some((v, i) => i % 4 === 0 && (v !== after[i + 1] || v !== after[i + 2])),
          };
        });
        assert.deepEqual(pixels, {unchanged: preserve, color: preserve});
        const downloaded = page.waitForEvent("download");
        await el("exportBtn").click();
        assert.deepEqual(fs.readFileSync(await (await downloaded).path()), expected);
      }
      assert.deepEqual(requests, ["/api/suggest/local", "/api/suggest/local"]);
    } finally {
      await page.close();
    }
  }
}

async function checkLocalSuggestion(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}, hasTouch: true});
  const el = id => page.locator("#" + id);
  const toggle = el("localRulesOnly");
  const prompt = el("intentInput");
  const mode = el("suggestionMode");
  const requests = [];
  const endpoint = "http://127.0.0.1:1/v1";
  let release;
  const pending = new Promise(resolve => { release = resolve; });
  try {
    await page.route("**/api/health", route => route.fulfill({json: {version: "test", ai_endpoint_configured: true}}));
    await page.route("**/api/suggest", async route => {
      const body = route.request().postDataJSON();
      requests.push(["configured", body.ai_endpoint === endpoint, body.ai_model === "local-mock"]);
      await pending;
      return route.fulfill({json: {
        source: "open_ai_compatible", confidence: 0.9, recipe: {version: 1, operations: []},
        rationale: "Suggested via OpenAI-compatible model `local-mock` (text-only; zero pixels uploaded).",
      }});
    });
    await page.route("**/api/suggest/local", route => {
      requests.push(Object.keys(route.request().postDataJSON()));
      return route.continue();
    });
    await page.goto(url + "?theme=dark");
    await page.waitForFunction(() => document.getElementById("suggestionMode").textContent.includes("Server AI"));
    await el("aiSettingsBtn").tap();
    await el("aiUrlInput").fill(endpoint);
    await el("aiModelInput").fill("local-mock");
    await toggle.press("Space");
    assert.match(await mode.innerText(), /Next request: Local rules only until reload.*No AI service/);
    assert.equal(await el("drawerSuggestionMode").innerText(), await mode.innerText());
    await el("studioLanguageBtn").tap();
    assert.match(await mode.innerText(), /本页仅用本地规则.*刷新.*不调用 AI/);
    await el("closeAiDrawerBtn").tap();
    await prompt.fill("提亮");
    await el("suggestBtn").tap();
    await el("suggestionBox").waitFor();
    assert.match(await el("suggestionSource").innerText(), /本次来源：本地规则/);
    await prompt.press("Enter");
    await el("suggestionBox").waitFor();
    assert.deepEqual(requests, [["prompt"], ["prompt"]]);
    await el("aiSettingsBtn").tap();
    await toggle.uncheck();
    assert.match(await mode.innerText(), /页面地址/);
    assert.equal(await el("aiUrlInput").inputValue(), endpoint);
    assert.equal(await el("aiModelInput").inputValue(), "local-mock");
    await el("closeAiDrawerBtn").tap();
    const sent = page.waitForRequest("**/api/suggest");
    await prompt.press("Enter");
    await sent;
    await el("aiSettingsBtn").tap();
    await toggle.check();
    assert.match(await mode.innerText(), /本页仅用本地规则/);
    release();
    await el("suggestionBox").waitFor();
    assert.match(await el("suggestionSource").innerText(), /OpenAI/);
    await el("closeAiDrawerBtn").tap();
    for (const status of [404, 503, 0]) {
      await page.route("**/api/suggest/local", route => {
        requests.push(Object.keys(route.request().postDataJSON()));
        return status ? route.fulfill({status}) : route.abort("connectionrefused");
      }, {times: 1});
      await prompt.press("Enter");
      await el("errorBanner").waitFor();
      assert.match(await el("errorBannerText").innerText(), /本地规则不可用/);
      assert.ok(await el("suggestionBox").isHidden());
      await el("errorDismissBtn").click();
    }
    assert.deepEqual(requests, [["prompt"], ["prompt"], ["configured", true, true], ["prompt"], ["prompt"], ["prompt"]]);
    assert.equal(await page.evaluate(() => sessionStorage.length), 0);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);
    await page.reload();
    await page.locator(".preset-item").first().waitFor({state: "attached"});
    assert.ok(!await toggle.isChecked());
    const restored = (await el("aiUrlInput").inputValue()).trim();
    assert.match(await mode.innerText(), restored ? /下次请求：页面地址/ : /下次请求：服务端已配置/);
    assert.equal(requests.length, 6);
  } finally {
    release();
    await page.close();
  }
}

async function checkSuggestionMode(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}, hasTouch: true});
  const el = id => page.locator("#" + id);
  const mode = el("suggestionMode");
  const endpoint = el("aiUrlInput");
  const prompt = el("intentInput");
  const calls = [];
  let releaseHealth;
  const held = new Promise(resolve => { releaseHealth = resolve; });
  const service = source => ({
    source, confidence: 0.9, recipe: {version: 1, operations: []},
    rationale: "Suggested via OpenAI-compatible model `local-mock` (text-only; zero pixels uploaded).",
  });
  const replies = [
    service("open_ai_compatible"),
    {source: "offline_rules", confidence: 0.8, recipe: {version: 1, operations: []},
      rationale: "Offline rule match: grayscale.", fallback_reason: "Controlled failure"},
    service("openai_compatible"),
  ];
  try {
    await page.route("**/api/health", async route => {
      await held;
      await route.fulfill({json: {version: "test", ai_endpoint_configured: true}});
    }, {times: 1});
    await page.route("**/api/suggest", route => {
      const body = route.request().postDataJSON();
      calls.push([!!body.ai_endpoint, body.width, body.height]);
      return route.fulfill({json: replies.shift()});
    });
    await page.goto(url);
    assert.match(await mode.innerText(), /Next request:.*unknown.*may go.*No pixels/);
    await el("aiSettingsBtn").tap();
    await el("aiModelInput").fill("local-mock");
    assert.match(await mode.innerText(), /unknown/);
    await endpoint.fill("http://127.0.0.1:1/v1");
    assert.match(await mode.innerText(), /Page AI.*prompt.*dimensions.*No pixels/);
    assert.equal(await mode.innerText(), await el("drawerSuggestionMode").innerText());
    releaseHealth();
    await page.waitForFunction(() => document.getElementById("versionPill").textContent === "vtest");
    assert.match(await mode.innerText(), /Page AI/);
    await el("studioLanguageBtn").tap();
    assert.match(await mode.innerText(), /下次请求：页面地址.*提示词.*宽高.*像素/);
    assert.doesNotMatch(await mode.innerText(), /127\.0\.0\.1|local-mock/);
    await endpoint.fill("   ");
    assert.match(await mode.innerText(), /服务端已配置/);
    await el("closeAiDrawerBtn").tap();
    assert.deepEqual(calls, []);
    await prompt.fill("转黑白");
    const submit = async () => {
      await prompt.press("Enter");
      await el("suggestionBox").waitFor();
    };
    await submit();
    assert.match(await el("suggestionSource").innerText(), /本次来源：OpenAI 兼容接口/);
    assert.match(await el("suggestionRationale").innerText(), /OpenAI 兼容模型.*local-mock/);
    await el("studioLanguageBtn").tap();
    assert.match(await el("suggestionSource").innerText(), /This suggestion: OpenAI-compatible service/);
    await submit();
    assert.match(await el("suggestionSource").innerText(), /This suggestion: Local rules/);
    assert.match(await el("suggestionFallback").innerText(), /may have received/);
    await submit();
    assert.ok(await el("suggestionFallback").isHidden());
    assert.match(await el("suggestionSource").innerText(), /OpenAI-compatible service/);
    assert.deepEqual(calls, Array(3).fill([false, null, null]));
    assert.equal(await el("historyCounter").innerText(), "1/1");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);
    await page.route("**/api/health", route => route.fulfill({status: 503}), {times: 1});
    await page.reload();
    await page.locator(".preset-item").first().waitFor({state: "attached"});
    assert.match(await mode.innerText(), /unknown/);
    await page.route("**/api/health", route => route.fulfill({json: {version: "test", ai_endpoint_configured: false}}), {times: 1});
    await page.reload();
    await page.waitForFunction(() => document.getElementById("suggestionMode").textContent.includes("Local rules"));
    await el("aiSettingsBtn").tap();
    await endpoint.fill("http://127.0.0.1:1/v1");
    await endpoint.fill("");
    assert.match(await mode.innerText(), /Local rules.*No prompt/);
    assert.equal(calls.length, 3);

    // Changing the endpoint affects future requests, not the submitted suggestion.
    const switches = [];
    let releaseSuggestion;
    const waiting = new Promise(resolve => { releaseSuggestion = resolve; });
    const local = {source: "offline_rules", confidence: 0.8, recipe: {version: 1, operations: []},
      rationale: "Offline rule match: grayscale."};
    await page.route("**/api/suggest", async route => {
      const override = !!route.request().postDataJSON().ai_endpoint;
      switches.push(override);
      if (switches.length === 1) await waiting;
      await route.fulfill({json: override ? service("open_ai_compatible") : local});
    });
    await endpoint.fill("http://127.0.0.1:1/v1");
    await el("closeAiDrawerBtn").tap();
    await prompt.fill("grayscale");
    const sent = page.waitForRequest("**/api/suggest");
    await prompt.press("Enter");
    await sent;
    await el("aiSettingsBtn").tap();
    await endpoint.fill("");
    assert.match(await mode.innerText(), /Next request: Local rules/);
    assert.equal(await mode.innerText(), await el("drawerSuggestionMode").innerText());
    await el("closeAiDrawerBtn").tap();
    releaseSuggestion();
    await el("suggestionBox").waitFor();
    assert.match(await el("suggestionSource").innerText(), /This suggestion: OpenAI-compatible service/);
    await el("studioLanguageBtn").tap();
    assert.match(await mode.innerText(), /下次请求：本地规则/);
    assert.match(await el("suggestionSource").innerText(), /本次来源：OpenAI 兼容接口/);
    assert.ok(await el("applySuggestionBtn").isEnabled());
    await submit();
    await el("aiSettingsBtn").tap();
    await endpoint.fill("http://127.0.0.1:1/v1");
    assert.match(await mode.innerText(), /下次请求：页面地址/);
    assert.match(await el("suggestionSource").innerText(), /本次来源：本地规则/);
    await el("closeAiDrawerBtn").tap();
    await submit();
    await el("aiSettingsBtn").tap();
    await endpoint.fill("");
    assert.match(await mode.innerText(), /下次请求：本地规则/);
    assert.match(await el("suggestionSource").innerText(), /本次来源：OpenAI 兼容接口/);
    assert.deepEqual(switches, [true, false, true]);
    assert.equal(await el("historyCounter").innerText(), "1/1");
  } finally {
    releaseHealth();
    await page.close();
  }
}

async function checkSuggestionValidity(browser, url) {
  const page = await browser.newPage({locale: "zh-CN", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  const prompt = el("intentInput");
  const card = el("suggestionBox");
  const requests = [];
  page.on("request", request => {
    if (request.url().endsWith("/api/suggest")) requests.push(request.postDataJSON().prompt);
  });
  const submit = async text => {
    await prompt.fill(text);
    await prompt.press("Enter");
    await card.waitFor();
  };
  const hold = async () => {
    // Delay delivery of the parsed local response, including the failure path.
    await page.evaluate(() => {
      const fetch = window.fetch;
      window.fetch = async (...args) => {
        if (args[0] !== "/api/suggest") return fetch(...args);
        window.fetch = fetch;
        const response = await fetch(...args);
        const data = await response.json();
        const fail = await new Promise(resolve => { window.releaseSuggestion = resolve; });
        if (fail) throw new Error("Late suggestion failure");
        return {ok: true, json: () => data};
      };
    });
    await prompt.fill("提亮");
    await prompt.press("Enter");
    await page.waitForFunction(() => window.releaseSuggestion);
  };
  const release = fail => page.evaluate(async fail => {
    window.releaseSuggestion(fail);
    window.releaseSuggestion = null;
    await new Promise(resolve => requestAnimationFrame(resolve));
  }, fail);
  try {
    await page.goto(url + "?theme=dark");
    await el("sampleBtn").click();
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-tab="history"]').click();
    const draft = '{"operations": [';
    await el("recipeJsonArea").fill(draft);
    await el("enableTabDraft").click();
    await el("applyJsonBtn").click();
    await el("errorBanner").waitFor();
    const warning = await el("errorBannerText").innerText();
    await submit("提亮");
    const old = await el("applySuggestionBtn").elementHandle();
    const dismiss = await el("dismissSuggestionBtn").elementHandle();
    await prompt.fill(" 提亮 ");
    await el("studioLanguageBtn").click();
    assert.ok(await card.isVisible());
    await el("studioLanguageBtn").click();
    await prompt.fill("转黑白");
    await prompt.fill("提亮");
    assert.ok(await card.isHidden());
    await prompt.fill("");
    await prompt.press("Enter");
    assert.deepEqual(requests, ["提亮"]);
    await hold();
    await prompt.fill("转黑白");
    await prompt.fill("提亮");
    await release(false);
    assert.ok(await card.isHidden());
    await hold();
    await submit("转黑白");
    await release(true);
    await old.evaluate(button => button.dispatchEvent(new MouseEvent("click")));
    await dismiss.evaluate(button => button.click());
    assert.ok(await card.isVisible());
    assert.equal(await el("errorBannerText").innerText(), warning);
    assert.equal(await el("historyCounter").innerText(), "1/1");
    assert.equal(await el("recipeJsonArea").inputValue(), draft);
    assert.equal(await page.evaluate(key => JSON.parse(sessionStorage.getItem(key)), tabDraftKey), draft);
    assert.deepEqual(requests, ["提亮", "提亮", "提亮", "转黑白"]);
    await el("applySuggestionBtn").click();
    assert.equal(await el("historyCounter").innerText(), "2/2");
    assert.ok(JSON.parse(await el("recipeJsonArea").inputValue()).operations.some(op => op.op === "grayscale"));
  } finally {
    await page.close();
  }
}

// Subscribe before navigation. Playwright enables native chooser interception
// asynchronously on the first listener and disables it after the last one.
// Keep it enabled across consecutive selections, including keyboard activation.
function trackTextChooser(page) {
  let opened = 0;
  page.on("filechooser", () => { opened++; });
  return async activate => {
    const before = opened;
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), activate()]);
    assert.equal(await chooser.element().getAttribute("id"), "editorTextInput");
    assert.match(await chooser.element().getAttribute("accept"), /\.txt/);
    assert.equal(opened, before + 1, "one chooser per TXT activation");
    return chooser;
  };
}

// The editor text can differ from the applied recipe. Save .json and Copy keep
// using the applied recipe; a separate control saves the editor text verbatim.
async function checkEditorTextLoad(browser, url, locale, theme, width) {
  const touch = browser.browserType().name() === "webkit";
  const context = await browser.newContext({locale, hasTouch: touch, viewport: {width, height: 568}});
  const page = await context.newPage();
  const el = id => page.locator("#" + id);
  const editor = el("recipeJsonArea");
  const drafts = page.locator("#savedDrafts button");
  const load = el("loadEditorTextBtn");
  const activate = target => touch ? target.tap() : target.click();
  const choose = trackTextChooser(page);
  const pick = async (buffer, keyboard = false) => {
    const chooser = await choose(() => keyboard ? page.keyboard.press("Enter") : activate(load));
    await chooser.setFiles({name: "原文.txt", mimeType: "text/plain", buffer});
  };
  const open = async (text, keyboard = false) => {
    await pick(Buffer.from(text), keyboard);
    await page.waitForFunction(value => document.querySelector("#recipeJsonArea").value === value, text);
  };
  const stored = () => page.evaluate(key => sessionStorage.getItem(key), tabDraftKey);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  try {
    await page.goto(url + "?theme=" + theme);
    await activate(page.locator('[data-tab="history"]'));
    assert.ok(await load.isVisible(), "load TXT even when the editor matches the recipe");
    const rect = await load.boundingBox();
    assert.ok(rect.x >= 0 && rect.x + rect.width <= width && rect.height >= 44);
    assert.match(await load.innerText(), locale === "zh-CN" ? /载入.*原文/ : /Load.*text/i);
    const before = await el("historyList").innerHTML();
    const requests = [];
    page.on("request", request => { if (request.url().startsWith("http")) requests.push(request.url()); });
    await context.setOffline(true);
    await editor.fill("C");
    // WebKit uses Option+Tab for button traversal with full keyboard access off.
    const tab = touch ? "Alt+Tab" : "Tab";
    for (const id of ["recipeJsonArea", "saveEditorTextBtn", "loadEditorTextBtn"]) {
      if (id !== "recipeJsonArea") await page.keyboard.press(tab);
      assert.equal(await page.evaluate(() => document.activeElement.id), id);
    }
    const values = ["C", "  D 🌿\n未完成\n", '{"E":', "", "  \n\t "];
    for (const [index, value] of values.slice(1).entries()) {
      await open(value, index === 0);
      assert.equal(await drafts.count(), index + 1);
      assert.equal(await stored(), null);
      const download = page.waitForEvent("download");
      await activate(el("saveEditorTextBtn"));
      assert.deepEqual(fs.readFileSync(await (await download).path()), Buffer.from(value));
    }
    await activate(el("resetRecipeBtn"));
    assert.equal(await drafts.count(), values.length);
    for (const [index, text] of values.entries()) {
      await activate(drafts.nth(index));
      assert.equal(await editor.inputValue(), text);
    }
    await activate(el("enableTabDraft"));
    await open("D again");
    await open("E again");
    await open("E again");
    assert.equal(await stored(), JSON.stringify("E again"));
    assert.equal(await drafts.count(), values.length + 1);
    await pick(Buffer.from([0xc3, 0x28]));
    await page.waitForFunction(() => /UTF-8/.test(document.querySelector("#toast").textContent));
    assert.equal(await editor.inputValue(), "E again");
    assert.equal(await stored(), JSON.stringify("E again"));
    assert.equal(await drafts.count(), values.length + 1);
    // A cancelled chooser has no file. A read failure must not create a draft.
    await el("editorTextInput").setInputFiles([]);
    await page.evaluate(() => {
      const read = File.prototype.arrayBuffer;
      File.prototype.arrayBuffer = function () {
        File.prototype.arrayBuffer = read;
        return Promise.reject(new DOMException("gone", "NotReadableError"));
      };
      document.querySelector("#toast").textContent = "";
    });
    await pick(Buffer.from("unreadable"));
    await page.waitForFunction(() => /UTF-8/.test(document.querySelector("#toast").textContent));
    assert.equal(await editor.inputValue(), "E again");
    assert.equal(await stored(), JSON.stringify("E again"));
    assert.equal(await drafts.count(), values.length + 1);
    // Hold the file contents until a later edit or a second choice has won.
    const holdRead = () => page.evaluate(() => {
      delete window.finishRead;
      const read = File.prototype.arrayBuffer;
      File.prototype.arrayBuffer = function () {
        File.prototype.arrayBuffer = read;
        return read.call(this).then(bytes => new Promise(resolve => {
          window.finishRead = () => resolve(bytes);
        }));
      };
    });
    await holdRead();
    await pick(Buffer.from("late"));
    await page.waitForFunction(() => !!window.finishRead);
    await editor.fill("typed later");
    await page.evaluate(() => window.finishRead());
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
    assert.equal(await editor.inputValue(), "typed later");
    await holdRead();
    await pick(Buffer.from("old selection"));
    await page.waitForFunction(() => !!window.finishRead);
    await open("new selection");
    await page.evaluate(() => window.finishRead());
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
    assert.equal(await editor.inputValue(), "new selection");
    assert.equal(await stored(), JSON.stringify("new selection"));
    await activate(el("clearTabDraft"));
    assert.equal(await stored(), null);
    assert.equal(await el("historyList").innerHTML(), before);
    assert.deepEqual(requests, []);
    await context.setOffline(false);
    await activate(el("enableTabDraft"));
    await page.reload();
    await el("restoreTabDraft").waitFor();
    await open("while paused");
    assert.equal(await stored(), JSON.stringify("new selection"));
    await activate(el("restoreTabDraft"));
    assert.equal(await editor.inputValue(), "new selection");
    await activate(drafts.first());
    assert.equal(await editor.inputValue(), "while paused");
    assert.deepEqual(errors, []);
    console.log("Editor TXT load passed", locale, theme, width);
  } finally {
    await context.close();
  }
}

async function checkEditorTextSave(browser, url, binary, locale, theme, width) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-editor-text-"));
  const touch = browser.browserType().name() === "webkit";
  const context = await browser.newContext({locale, viewport: {width, height: 844}, acceptDownloads: true, hasTouch: touch});
  await context.addInitScript(() => {
    let copied;
    Object.defineProperty(navigator, "clipboard", {value: {
      writeText: async text => { copied = text; },
      readText: async () => copied,
    }});
  });
  const page = await context.newPage();
  const activate = target => touch ? target.tap() : target.click();
  const el = id => page.locator("#" + id);
  const editor = el("recipeJsonArea");
  const note = el("editorDiffers");
  const save = el("saveEditorTextBtn");
  const zh = locale === "zh-CN";
  await runWithCleanup(async () => {
    const requests = [];
    page.on("request", request => { if (request.url().includes("/api/")) requests.push(request.url()); });
    await page.goto(url + "?theme=" + theme);
    const source = path.join(dir, "source.png");
    execFileSync(binary, ["sample", "--width", "96", "--height", "64", "-o", source]);
    const input = fs.readFileSync(source);
    await el("fileInput").setInputFiles(source);
    await page.waitForSelector("#exportBtn:enabled");
    await activate(page.locator('[data-tab="history"]'));
    const applied = await editor.inputValue();
    assert.ok(await note.isHidden(), "the note is hidden while the editor matches the recipe");
    const names = new Set();
    let last = 0;
    const download = async (trigger, kind) => {
      await page.waitForTimeout(Math.max(0, last + 1000 - Date.now()));
      const event = page.waitForEvent("download", {timeout: 10000});
      if (kind === "key") {
        await trigger.focus();
        await page.keyboard.press("Enter");
      } else {
        await activate(trigger);
      }
      last = Date.now();
      const file = await event;
      return {name: file.suggestedFilename(), bytes: fs.readFileSync(await file.path())};
    };
    const gray = '{"version":1,"operations":[{"op":"grayscale"}]}';
    const cases = [gray, '{"version":1,"operations":[{"op":"crop","x":', "{bad json", "  \n\t  ", "", "中文 草稿 🍏\r\n末尾"];
    const before = await el("historyCounter").innerText();
    requests.length = 0;
    for (const [i, text] of cases.entries()) {
      await editor.fill(text);
      assert.ok(await note.isVisible(), `note shown for case ${i}`);
      assert.match(await note.locator("span").innerText(), zh
        ? /^编辑器中的文本尚未应用。「保存 \.json」和「复制」使用的是已应用的配方。$/
        : /^Editor text is not applied\. Save \.json and Copy use the applied recipe\.$/);
      assert.equal(await save.innerText(), zh ? "保存编辑器原文 (.txt)" : "Save editor text (.txt)");
      // WebKit can retain CRLF. Only accept the original or its LF normalization.
      const shown = await editor.inputValue();
      assert.ok(shown === text || shown === text.replace(/\r\n/g, "\n"));
      const file = await download(save, i % 2 ? "key" : "click");
      assert.deepEqual(file.bytes, Buffer.from(shown), `case ${i} saved verbatim`);
      assert.match(file.name, /^source-pixelpatch-editor-text-[a-f0-9]{12}-\d+\.txt$/);
      assert.ok(!names.has(file.name), "each save gets its own name");
      names.add(file.name);
      fs.writeFileSync(path.join(dir, file.name), file.bytes, {flag: "wx"});
      assert.equal(await editor.inputValue(), shown, "saving does not change the editor");
    }
    // Save .json and Copy still use the applied recipe, under the recipe name.
    await editor.fill(gray);
    const json = await download(el("saveRecipeFileBtn"), "click");
    assert.equal(json.name, "source-recipe.json");
    assert.ok(!names.has(json.name));
    assert.deepEqual(JSON.parse(json.bytes.toString("utf8")), JSON.parse(applied));
    await activate(el("copyJsonBtn"));
    const copied = await page.evaluate(() => navigator.clipboard.readText());
    assert.deepEqual(JSON.parse(copied), JSON.parse(applied), "Copy uses the applied recipe");
    // Nothing was applied, uploaded or stored.
    assert.equal(await el("historyCounter").innerText(), before);
    assert.ok(!requests.some(r => r.includes("/api/recipe/validate") || r.includes("/api/process")), "saving never validates or processes");
    assert.equal(await page.evaluate(() => sessionStorage.length), 0);
    // Language switch keeps the note and translates it.
    await activate(el("studioLanguageBtn"));
    assert.match(await note.locator("span").innerText(), zh ? /^Editor text is not applied/ : /^编辑器中的文本尚未应用/);
    await activate(el("studioLanguageBtn"));
    // IME composition: an unconfirmed candidate is not saved.
    await editor.fill('{"name":"');
    await editor.evaluate(node => {
      node.dispatchEvent(new CompositionEvent("compositionstart", {data: ""}));
      node.value += "zhong";
      node.dispatchEvent(new InputEvent("input", {isComposing: true, data: "zhong"}));
    });
    const composingSave = await download(save, "click");
    assert.equal(composingSave.bytes.toString("utf8"), '{"name":"', "an unconfirmed IME candidate is not saved");
    // Leaving the editor discarded the candidate; a confirmed one is saved.
    assert.equal(await editor.inputValue(), '{"name":"');
    await editor.evaluate(node => {
      node.focus();
      node.dispatchEvent(new CompositionEvent("compositionstart", {data: ""}));
      node.value += "zhong";
      node.value = node.value.replace("zhong", "中");
      node.dispatchEvent(new CompositionEvent("compositionend", {data: "中"}));
      node.dispatchEvent(new InputEvent("input", {data: "中"}));
    });
    assert.equal((await download(save, "click")).bytes.toString("utf8"), '{"name":"中');
    // Applying the text, restoring a draft and adjusting all update the note.
    await editor.fill(gray);
    await activate(el("applyJsonBtn"));
    await page.waitForFunction(() => document.querySelector("#editorDiffers").classList.contains("hidden"));
    await editor.fill("{after apply");
    assert.ok(await note.isVisible());
    await activate(page.locator('[data-tab="adjust"]'));
    await activate(el("ctrlGrayscale"));
    assert.ok(!await el("ctrlGrayscale").isChecked());
    await page.waitForFunction(() => document.querySelector("#editorDiffers").classList.contains("hidden"));
    await activate(page.locator('[data-tab="history"]'));
    const drafts = el("savedDrafts").locator("button");
    const titles = await drafts.evaluateAll(nodes => nodes.map(node => node.title));
    await activate(drafts.nth(titles.indexOf("{after apply")));
    assert.ok(await note.isVisible(), "a restored draft shows the note");
    // Restoring an earlier draft that differs from the applied recipe keeps the
    // save control, and saving it preserves its exact text.
    const restoredSave = await download(save, "click");
    assert.equal(restoredSave.bytes.toString("utf8"), "{after apply");
    // Layout: no overflow and the save control fits.
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
    const box = await save.boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= width && box.height >= 44);
    // Exported image still matches the CLI, and the input is unchanged.
    const recipeFile = path.join(dir, "recipe.json");
    await activate(page.locator('[data-tab="adjust"]'));
    await activate(el("ctrlGrayscale"));
    assert.ok(await el("ctrlGrayscale").isChecked());
    await page.waitForFunction(() => document.querySelector("#editorDiffers").classList.contains("hidden"));
    fs.writeFileSync(recipeFile, await editor.inputValue());
    const cliFile = path.join(dir, "cli.png");
    execFileSync(binary, ["apply", "-i", source, "-o", cliFile, "-r", recipeFile]);
    const expected = fs.readFileSync(cliFile);
    await page.waitForFunction(b64 => document.querySelector("#afterImg").src === "data:image/png;base64," + b64
      && !document.querySelector("#exportBtn").disabled, expected.toString("base64"), {timeout: 10000});
    const exported = await download(el("exportBtn"), "click");
    assert.deepEqual(exported.bytes, expected, "export matches the CLI");
    assert.deepEqual(fs.readFileSync(source), input, "the input is unchanged");
    // A long Chinese source name is shortened within the byte limit, keeping
    // the .txt ending and a unique suffix.
    // Pass the name in memory: it is longer than many file systems allow.
    await el("fileInput").setInputFiles({name: "海岸".repeat(60) + "末尾.png", mimeType: "image/png", buffer: input});
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent.startsWith("96×64"));
    await activate(page.locator('[data-tab="history"]'));
    const longText = "长名 " + "草".repeat(20);
    const longFiles = [];
    for (let i = 0; i < 2; i++) {
      await editor.fill(longText + i);
      const file = await download(save, "click");
      assert.equal(file.bytes.toString("utf8"), longText + i);
      assert.ok(Buffer.byteLength(file.name) <= 252, `${Buffer.byteLength(file.name)} bytes`);
      assert.match(file.name, /-pixelpatch-editor-text-[a-f0-9]{12}-\d+\.txt$/);
      assert.match(file.name, /^海岸/);
      longFiles.push(file.name);
      fs.writeFileSync(path.join(dir, file.name), file.bytes, {flag: "wx"});
    }
    assert.notEqual(longFiles[0], longFiles[1]);
    // A is applied, B is stored, and C cannot replace B. Fill the real quota
    // after B so even engines with a larger quota exercise the native error.
    await page.setViewportSize({width, height: 568});
    const stored = "stored B";
    const draft = "未完成 C 🌅\n  {\n" + " ".repeat(8192) + "\n";
    const appliedBeforeFailure = await download(el("saveRecipeFileBtn"), "click");
    await editor.fill(stored);
    await activate(el("enableTabDraft"));
    const saved = () => page.evaluate(key => JSON.parse(sessionStorage.getItem(key)), tabDraftKey);
    assert.equal(await saved(), stored);
    await page.evaluate(() => {
      let size = 0;
      for (let step = 4194304; step >= 1; step >>= 1) {
        try {
          sessionStorage.setItem("quota-fixture", "x".repeat(size + step));
          size += step;
        } catch (error) {
          if (error.name !== "QuotaExceededError") throw error;
        }
      }
    });
    await el("editorTextInput").setInputFiles({name: "quota.txt", mimeType: "text/plain", buffer: Buffer.from(draft)});
    await page.waitForFunction(text => document.querySelector("#recipeJsonArea").value === text, draft);
    const rescue = page.locator(".tab-draft #saveEditorTextBtn");
    assert.ok(await rescue.isVisible(), "offer editor TXT in the failed write warning");
    assert.ok(await editor.evaluate(node => node === document.activeElement));
    assert.match(await el("tabDraftStatus").innerText(), zh ? /已满.*刷新.*复制.*已应用/ : /full.*reload.*Copy.*applied/is);
    await el("copyJsonBtn").scrollIntoViewIfNeeded();
    assert.ok(await rescue.evaluate(node => {
      const rect = node.getBoundingClientRect();
      const clear = document.querySelector("#clearTabDraft").getBoundingClientRect();
      return rect.top >= 0 && rect.bottom <= innerHeight && rect.left >= 0 && rect.right <= innerWidth
        && (rect.right <= clear.left || rect.bottom <= clear.top);
    }), "TXT is fully visible before Clear at the Copy position");
    await activate(el("studioLanguageBtn"));
    assert.match(await rescue.innerText(), zh ? /Save editor/ : /原文/);
    await activate(el("studioLanguageBtn"));
    await context.setOffline(true);
    assert.deepEqual((await download(rescue, "click")).bytes, Buffer.from(draft));
    assert.equal(await saved(), stored);
    await editor.evaluate(node => {
      node.focus();
      node.dispatchEvent(new CompositionEvent("compositionstart", {data: ""}));
      node.value += "zhong";
      node.dispatchEvent(new InputEvent("input", {isComposing: true, data: "zhong"}));
    });
    assert.deepEqual((await download(rescue, "click")).bytes, Buffer.from(draft));
    assert.equal(await editor.inputValue(), draft);
    const prior = await download(el("saveRecipeFileBtn"), "click");
    await activate(el("copyJsonBtn"));
    assert.equal(prior.bytes.toString(), await page.evaluate(() => navigator.clipboard.readText()));
    assert.deepEqual(prior.bytes, appliedBeforeFailure.bytes);
    await page.evaluate(() => {
      const create = URL.createObjectURL;
      URL.createObjectURL = blob => {
        URL.createObjectURL = create;
        throw new Error("download blocked");
      };
    });
    await activate(rescue);
    assert.match(await el("toast").innerText(), zh ? /下载失败/ : /Download failed/);
    for (const value of ["", "  \n\t"]) {
      await editor.fill(value);
      assert.deepEqual((await download(rescue, "click")).bytes, Buffer.from(value));
    }
    await editor.fill(draft);
    await page.evaluate(() => sessionStorage.removeItem("quota-fixture"));
    await activate(el("clearTabDraft"));
    assert.ok(await rescue.isHidden());
    assert.equal(await editor.inputValue(), draft);
    await activate(el("enableTabDraft"));
    assert.equal(await saved(), draft);
    await activate(el("clearTabDraft"));
    // A valid TXT still needs explicit application. Compare the actual API
    // preview and downloaded bytes against the same source and CLI recipe.
    const cropText = JSON.stringify({version: 1, operations: [{op: "crop", x: 1, y: 2, width: 32, height: 24}]});
    const requestCount = requests.length;
    await el("editorTextInput").setInputFiles({name: "valid.txt", mimeType: "text/plain", buffer: Buffer.from(cropText)});
    await page.waitForFunction(text => document.querySelector("#recipeJsonArea").value === text, cropText);
    assert.equal(requests.length, requestCount);
    assert.deepEqual((await download(el("saveRecipeFileBtn"), "click")).bytes, appliedBeforeFailure.bytes);
    await context.setOffline(false);
    const processing = page.waitForResponse("**/api/process");
    await activate(el("applyJsonBtn"));
    const api = await (await processing).json();
    fs.writeFileSync(recipeFile, cropText);
    const cropped = path.join(dir, "loaded.png");
    execFileSync(binary, ["apply", "-i", source, "-o", cropped, "-r", recipeFile]);
    const cropBytes = fs.readFileSync(cropped);
    assert.deepEqual(Buffer.from(api.image_base64, "base64"), cropBytes);
    await page.waitForFunction(b64 => document.querySelector("#afterImg").src === "data:image/png;base64," + b64
      && !document.querySelector("#exportBtn").disabled, cropBytes.toString("base64"));
    assert.deepEqual((await download(el("exportBtn"), "click")).bytes, cropBytes);
    assert.deepEqual(fs.readFileSync(source), input);
    console.log("Editor text save and quota recovery", locale, theme, width, "passed");
  }, [
    ["checkEditorTextSave context.close", () => context.close()],
    ["checkEditorTextSave removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

// Hand-edited JSON survives every editor overwrite as a numbered in-memory
// draft, without tab storage and without adding drafts for unchanged syncs.
async function checkEditorDraftsBeforeSync(browser, url, binary, locale, theme, width) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-editor-drafts-"));
  const page = await browser.newPage({locale, viewport: {width, height: 844}, acceptDownloads: true});
  const el = id => page.locator("#" + id);
  const editor = el("recipeJsonArea");
  const drafts = el("savedDrafts").locator("button");
  const zh = locale === "zh-CN";
  await runWithCleanup(async () => {
    const titles = () => drafts.evaluateAll(nodes => nodes.map(node => node.title));
    const restore = async text => {
      const index = (await titles()).indexOf(text.slice(0, 160));
      assert.ok(index >= 0, `missing draft ${JSON.stringify(text)}`);
      await drafts.nth(index).click();
      assert.equal(await editor.inputValue(), text);
    };
    const counter = () => el("historyCounter").innerText();
    const history = () => page.locator('[data-tab="history"]').click();
    const requests = [];
    page.on("request", request => { if (request.url().includes("/api/recipe/validate")) requests.push(request.postData()); });

    // Empty page: Reset keeps both a half-typed and a valid unapplied recipe.
    await page.goto(url + "?theme=" + theme);
    await history();
    assert.equal(await drafts.count(), 0, "loading the page adds no draft");
    const partial = '{"name":';
    const valid = JSON.stringify({version: 1, name: "灰色🍏", strip_metadata: true, operations: [{op: "grayscale"}]});
    for (const [i, text] of [partial, valid].entries()) {
      await editor.fill(text);
      await el("resetRecipeBtn").click();
      assert.equal(await drafts.count(), i + 1, "Reset keeps the unapplied text");
    }
    await restore(partial);
    await restore(valid);
    assert.equal(await counter(), "1/1", "a valid unapplied recipe is not applied");
    assert.deepEqual(requests, [], "restoring never validates or applies");

    // Opt-in tab drafts: text typed before restoring a stored draft is kept
    // exactly, including empty and whitespace-only text. Stored drafts are
    // cleared afterwards so the default (off) is unchanged.
    for (const raw of ["", "  \n ", "  {\n"]) {
      await editor.fill('{"old":');
      await el("enableTabDraft").click();
      await page.reload();
      await history();
      assert.equal(await drafts.count(), 0, "a reload with a stored draft adds no draft by itself");
      await editor.fill(raw);
      await el("restoreTabDraft").click();
      assert.equal(await editor.inputValue(), '{"old":');
      await restore(raw);
      await el("clearTabDraft").click();
      assert.equal(await page.evaluate(() => sessionStorage.length), 0);
    }
    // With tab drafts on, clearing the synced JSON and pressing Reset keeps
    // the empty text as a draft, as do whitespace and partial text.
    for (const raw of ["", "  \n", '{"draft":']) {
      await page.reload();
      await history();
      await el("enableTabDraft").click();
      const before = await drafts.count();
      await editor.fill(raw);
      await el("resetRecipeBtn").click();
      assert.equal(await drafts.count(), before + 1, `Reset keeps ${JSON.stringify(raw)}`);
      await restore(raw);
      await el("clearTabDraft").click();
      assert.equal(await page.evaluate(() => sessionStorage.length), 0);
    }
    // Tab drafts on: clear the editor, change exposure, restore the empty
    // draft, reload, and restore the stored tab draft; it is still empty.
    await page.reload();
    await history();
    await el("enableTabDraft").click();
    await editor.fill("");
    await page.locator('[data-tab="adjust"]').click();
    await el("ctrlExposure").fill("0.5");
    await page.waitForFunction(() => document.querySelector("#recipeJsonArea").value.includes('"exposure"'));
    await history();
    await restore("");
    assert.equal(await page.evaluate(() => JSON.parse(sessionStorage.getItem("pixelpatch_studio_tab_draft"))), "");
    await page.reload();
    await history();
    await el("restoreTabDraft").click();
    assert.equal(await editor.inputValue(), "", "the stored tab draft is still the empty text");
    await el("clearTabDraft").click();
    assert.equal(await page.evaluate(() => sessionStorage.length), 0);
    // Without tab drafts, an emptied editor is kept too; an unchanged one is not.
    await page.reload();
    await history();
    await editor.fill("");
    await el("resetRecipeBtn").click();
    assert.equal(await drafts.count(), 1, "Reset keeps an emptied editor");
    await restore("");
    await page.reload();
    await history();
    await el("resetRecipeBtn").click();
    assert.equal(await drafts.count(), 0, "Reset on unchanged synced JSON adds no draft");
    await page.reload();
    await history();
    assert.ok(await el("enableTabDraft").isVisible(), "tab drafts stay off");
    assert.equal(await drafts.count(), 0, "an untouched empty editor adds no draft on load");

    // With an image: adjustments, presets, undo, redo and a new image each keep the edit.
    const source = path.join(dir, "source.png");
    const replacement = path.join(dir, "replacement.png");
    execFileSync(binary, ["sample", "--width", "96", "--height", "64", "-o", source]);
    execFileSync(binary, ["sample", "--width", "80", "--height", "48", "-o", replacement]);
    const inputs = [source, replacement].map(file => fs.readFileSync(file));
    await el("fileInput").setInputFiles(source);
    await page.waitForSelector("#exportBtn:enabled");
    const startDrafts = await drafts.count();
    const unfinished = '{"version":1,"operations":[{"op":"crop","x":123,';
    const edits = [];
    const edit = async (text, action, label) => {
      await history();
      await editor.fill(text);
      const before = await drafts.count();
      await action();
      await history();
      assert.equal(await drafts.count(), before + 1, `${label} keeps the edit`);
      assert.notEqual(await editor.inputValue(), text, `${label} replaced the editor`);
      edits.push(text);
    };
    await edit(unfinished, async () => {
      await page.locator('[data-tab="adjust"]').click();
      await el("ctrlGrayscale").check();
      await page.waitForFunction(() => document.querySelector("#historyCounter").textContent === "2/2");
    }, "an adjustment");
    // Moving a slider repeatedly adds no further drafts.
    await page.locator('[data-tab="adjust"]').click();
    const slider = el("ctrlBrightness");
    for (const value of ["0.05", "0.1", "0.15"]) {
      await slider.fill(value);
      await page.waitForFunction(v => JSON.parse(document.querySelector("#recipeJsonArea").value).operations
        .some(op => op.op === "brightness" && op.delta === Number(v)), value);
    }
    await history();
    assert.equal(await drafts.count(), startDrafts + 1, "slider moves and automatic syncs add no drafts");
    await edit("  \n\t", async () => el("undoBtn").click(), "undo");
    await edit('{"version":1,"operations":[]}', async () => el("redoBtn").click(), "redo");
    await edit('{"version":1,"name":"pending",', async () => {
      await page.locator('[data-tab="presets"]').click();
      await page.locator(".preset-item").first().click();
      await page.waitForFunction(() => document.querySelector(".preset-item.active"));
    }, "a preset");
    // A compatible new image does not touch the editor, so the edit stays in place.
    const kept = '{"version":1,"name":"before new image",';
    await history();
    await editor.fill(kept);
    const beforeImage = await drafts.count();
    await el("fileInput").setInputFiles(replacement);
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent.startsWith("80×48"));
    await history();
    assert.equal(await editor.inputValue(), kept, "a new image keeps the edit in the editor");
    assert.equal(await drafts.count(), beforeImage);
    edits.push(kept);
    // The next overwrite after the new image still keeps it.
    await page.locator('[data-tab="adjust"]').click();
    await el("ctrlGrayscale").check();
    await page.waitForFunction(() => document.querySelector("#ctrlGrayscale").checked);
    await history();
    assert.equal(await drafts.count(), beforeImage + 1);
    // Restoring, then editing again, keeps both the restored text and the new edit.
    await restore(edits[0]);
    await editor.fill(edits[0] + "继续");
    await page.locator('[data-tab="adjust"]').click();
    await el("ctrlGrayscale").uncheck();
    await page.waitForFunction(() => !document.querySelector("#ctrlGrayscale").checked);
    await history();
    for (const text of [...edits, edits[0] + "继续"]) await restore(text);
    // A successful Apply does not add a draft for the applied text.
    const applied = JSON.stringify({version: 1, strip_metadata: true, operations: [{op: "crop", x: 8, y: 4, width: 40, height: 24}]});
    await editor.fill(applied);
    const beforeApply = await drafts.count();
    await el("applyJsonBtn").click();
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent.endsWith("40×24"));
    await page.locator('[data-tab="adjust"]').click();
    await el("ctrlGrayscale").check();
    // Recipes with a pixel crop sync to the editor after processing finishes.
    await page.waitForFunction(() => JSON.parse(document.querySelector("#recipeJsonArea").value).operations
      .some(op => op.op === "grayscale"));
    await history();
    assert.equal(await drafts.count(), beforeApply, "applied text is not kept as a draft");
    // Bilingual labels and the activity note.
    assert.match(await drafts.first().innerText(), zh ? /^恢复草稿 1$/ : /^Restore draft 1$/);
    assert.match(await el("activityLog").innerText(), zh ? /未应用的 JSON 已保留为「恢复草稿 \d+」/ : /Kept your unapplied JSON as Restore draft \d+/);
    // Exported bytes match the CLI for the committed recipe; drafts were never stored or applied.
    const recipeFile = path.join(dir, "recipe.json");
    fs.writeFileSync(recipeFile, await editor.inputValue());
    const cliFile = path.join(dir, "cli.png");
    execFileSync(binary, ["apply", "-i", replacement, "-o", cliFile, "-r", recipeFile]);
    await el("exportFormat").selectOption("png");
    // Wait for the preview of the committed recipe before comparing bytes.
    const expected = fs.readFileSync(cliFile);
    await page.waitForFunction(b64 => document.querySelector("#afterImg").src === "data:image/png;base64," + b64
      && !document.querySelector("#exportBtn").disabled, expected.toString("base64"), {timeout: 10000});
    const download = page.waitForEvent("download");
    await el("exportBtn").click();
    assert.deepEqual(fs.readFileSync(await (await download).path()), expected, "export matches the CLI");
    assert.equal(await page.evaluate(() => sessionStorage.length), 0, "tab storage stays off");
    assert.ok(await el("enableTabDraft").isVisible());
    assert.ok(requests.every(body => !edits.includes(body)), "drafts are never validated or applied automatically");
    [source, replacement].forEach((file, i) => assert.deepEqual(fs.readFileSync(file), inputs[i], "inputs stay unchanged"));
    console.log("Editor drafts before sync", locale, theme, width, "passed;", await drafts.count(), "drafts");
  }, [
    ["checkEditorDraftsBeforeSync page.close", () => page.close()],
    ["checkEditorDraftsBeforeSync removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

async function checkTabDraft(browser, url, locale, theme, width) {
  const context = await browser.newContext({locale, viewport: {width, height: 844}});
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const el = id => page.locator("#" + id);
  const editor = el("recipeJsonArea");
  const status = el("tabDraftStatus");
  const stored = () => page.evaluate(key => sessionStorage.getItem(key), tabDraftKey);
  const draft = ' \t{\n  "名称": "春日🌸",\n  "operations": [\n  ';
  const chinese = locale === "zh-CN";
  try {
    await page.goto(url + "?theme=" + theme);
    await page.locator('[data-tab="history"]').click();
    const original = await editor.inputValue();
    await editor.fill(draft);
    assert.equal(await stored(), null);
    await page.reload();
    await page.locator('[data-tab="history"]').click();
    assert.equal(await editor.inputValue(), original);
    assert.match(await status.innerText(), chinese ? /已关闭/ : /off/);
    await el("aiSettingsBtn").click();
    await el("aiKeyInput").fill("private-key");
    await el("closeAiDrawerBtn").click();
    await el("sampleBtn").click();
    await page.waitForFunction(() => document.querySelector("#afterImg").src.startsWith("data:"));
    await editor.fill(draft);
    await el("enableTabDraft").click();
    assert.equal(await stored(), JSON.stringify(draft));
    assert.deepEqual(await page.evaluate(() => Object.keys(sessionStorage)), [tabDraftKey]);
    assert.equal(await page.evaluate(key => localStorage.getItem(key), tabDraftKey), null);
    const other = await context.newPage();
    await other.goto(url);
    assert.equal(await other.evaluate(key => sessionStorage.getItem(key), tabDraftKey), null);
    await other.close();

    for (const text of ["", " \n\t ", draft]) {
      await editor.fill(text);
      await page.reload();
      await el("restoreTabDraft").waitFor();
      assert.equal(await editor.inputValue(), original);
      assert.equal(await stored(), JSON.stringify(text));
      assert.match(await status.innerText(), chinese ? /暂停/ : /paused/);
      assert.ok(await el("enableTabDraft").isHidden());
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
      for (const id of ["restoreTabDraft", "clearTabDraft"]) {
        assert.ok((await el(id).boundingBox()).height >= 32);
      }
      if (text !== draft) {
        await el("restoreTabDraft").click();
        assert.equal(await editor.inputValue(), text);
      }
    }
    // A pending draft must survive new edits and recipe changes until a choice.
    await el("sampleBtn").click();
    await page.waitForFunction(() => document.querySelector("#afterImg").src.startsWith("data:"));
    await page.locator('[data-tab="presets"]').click();
    await page.locator(".preset-item").first().click();
    await page.waitForFunction(() => document.querySelector("#historyCounter").textContent === "2/2" &&
      ["APPLIED", "已应用"].includes(document.querySelector("#applyStateBadge").textContent));
    await page.locator('[data-tab="history"]').click();
    const applied = await editor.inputValue();
    const current = " \n新的草稿\t ";
    await holdNextProcess(page, true);
    await editor.fill(original);
    await el("applyJsonBtn").click();
    await page.waitForFunction(() => window.heldResponse);
    await editor.fill(current);
    await el("studioLanguageBtn").click();
    assert.match(await status.innerText(), chinese ? /paused/ : /暂停/);
    assert.equal(await stored(), JSON.stringify(draft));
    const snapshot = () => page.evaluate(() => ({
      history: document.querySelector("#historyList").innerHTML,
      preview: document.querySelector("#afterImg").src,
      pipeline: document.querySelector("#pipelineList").innerHTML,
      settings: document.querySelector("#exportFormat").value,
    }));
    const before = await snapshot();
    const requests = [];
    page.on("request", request => requests.push(request.url()));
    await el("restoreTabDraft").click();
    await page.evaluate(() => window.releaseResponse());
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
    assert.equal(await editor.inputValue(), draft);
    assert.deepEqual(await snapshot(), before);
    await el("savedDrafts").locator("button").click();
    assert.equal(await editor.inputValue(), current);
    assert.equal(await stored(), JSON.stringify(current));
    assert.deepEqual(requests, []);
    await el("resetRecipeBtn").click();
    assert.equal(await stored(), JSON.stringify(await editor.inputValue()));
    await el("savedDrafts").locator("button").first().click();
    assert.equal(await editor.inputValue(), current);
    await editor.fill(applied);
    assert.equal(await stored(), JSON.stringify(applied));
    await page.reload();
    await el("restoreTabDraft").click();
    assert.equal(await editor.inputValue(), applied);
    assert.equal(await el("historyCounter").innerText(), "1/1");
    await el("clearTabDraft").click();
    assert.equal(await stored(), null);
    await editor.fill(draft);
    assert.equal(await stored(), null);
    await el("enableTabDraft").click();
    await page.reload();
    await editor.fill(current);
    await el("clearTabDraft").click();
    assert.equal(await editor.inputValue(), current);
    assert.equal(await stored(), null);
    await page.reload();
    assert.ok(await el("restoreTabDraft").isHidden());
    assert.deepEqual(errors, []);
    console.log("tab drafts", locale, theme, width);
  } finally {
    await context.close();
  }
}

async function checkTabDraftFailures(browser, url, locale) {
  const page = await browser.newPage({locale});
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const el = id => page.locator("#" + id);
  const editor = el("recipeJsonArea");
  const status = el("tabDraftStatus");
  const chinese = locale === "zh-CN";
  try {
    await page.goto(url);
    for (const value of ["{", '{"draft":"unexpected"}', "null"]) {
      await page.evaluate(([key, text]) => sessionStorage.setItem(key, text), [tabDraftKey, value]);
      await page.reload();
      await page.locator('[data-tab="history"]').click();
      assert.match(await status.innerText(), chinese ? /损坏/ : /damaged/);
      assert.ok(await el("restoreTabDraft").isHidden());
      await editor.fill("still editable");
      assert.equal(await page.evaluate(key => sessionStorage.getItem(key), tabDraftKey), value);
      await el("clearTabDraft").click();
      assert.equal(await editor.inputValue(), "still editable");
    }
    await el("enableTabDraft").click();
    await page.evaluate(() => {
      Storage.prototype.setItem = () => { throw new DOMException("full", "QuotaExceededError"); };
      Storage.prototype.removeItem = () => { throw new DOMException("blocked", "SecurityError"); };
    });
    await editor.fill("new edit");
    assert.match(await status.innerText(), chinese ? /已满/ : /full/);
    await el("clearTabDraft").click();
    assert.match(await status.innerText(), chinese ? /无法清除/ : /Could not clear/);
    assert.ok(await page.locator(".tab-draft #saveEditorTextBtn").isVisible());
    await editor.fill("next edit");
    assert.equal(await page.evaluate(key => sessionStorage.getItem(key), tabDraftKey), JSON.stringify("still editable"));
    await page.reload();
    await el("clearTabDraft").click();
    await page.evaluate(() => {
      Storage.prototype.setItem = () => { throw new DOMException("blocked", "SecurityError"); };
    });
    await el("enableTabDraft").click();
    assert.match(await status.innerText(), chinese ? /无法保存/ : /could not be saved/);
    assert.ok(await page.locator(".tab-draft #saveEditorTextBtn").isVisible());
    await page.addInitScript(() => {
      Object.defineProperty(window, "sessionStorage", {get() { throw new DOMException("blocked", "SecurityError"); }});
    });
    await page.reload();
    await page.locator('[data-tab="history"]').click();
    assert.match(await status.innerText(), chinese ? /无法访问/ : /unavailable/);
    await editor.fill("editable");
    assert.equal(await editor.inputValue(), "editable");
    assert.deepEqual(errors, []);
  } finally {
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
  assert.match(await el("batchQueueInfo").innerText(), /Selected 1 · In results 1 · Waiting 0 · Removed 0/);
  await el("batchQueueInfo").locator(".queue-details").locator("summary").click();
  await el("batchQueueInfo").locator(".queue-list").locator("li").first().waitFor();
  assert.match(await el("batchQueueInfo").locator(".queue-list").innerText(), /sample.png.*In results/s);
  assert.match(await el("batchItemList").innerText(), /No batch items match/);
  assert.match(await el("standaloneAuditList").innerText(), /File size .* exceeds/);
  assert.match(await el("standaloneAuditMeta").innerText(), /Strict Zero-Upscale/);
  await page.locator('[data-batch-filter="attention"]').click();
  assert.match(await el("batchItemList").innerText(), /sample.png/);
  await page.close();
}

async function checkQueueJump(browser, url, locale = "en-US", width = 320, theme = "dark") {
  const page = await browser.newPage({locale, hasTouch: true, viewport: {width, height: 844}});
  const zh = locale === "zh-CN";
  const el = id => page.locator("#" + id);
  const requests = [];
  page.on("request", request => {
    if (request.url().includes("/api/")) requests.push(request.url());
  });
  try {
    await page.goto(url + "?theme=" + theme);
    await page.locator('[data-tab="history"]').click();
    await el("recipeJsonArea").fill('{"draft": ');
    await page.locator('[data-surface="batch"]').click();
    const bytes = await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      canvas.width = 32;
      canvas.height = 24;
      return canvas.toDataURL().split(",")[1];
    });
    const files = Array.from({length: 2000}, (_, i) => ({
      name: `photo-${i + 1}.png`, mimeType: "image/png", buffer: Buffer.from(bytes, "base64"),
    }));
    files[24].name = files[48].name = "北岸 MiXeD灯塔.png";
    files[25].name = "Café.png";
    files[26].name = "Cafe\u0301.png";
    files[1999].name = "98765.png";
    const history = await el("historyCounter").textContent();
    const draft = await el("recipeJsonArea").inputValue();
    for (const audit of [false, true]) {
      const queue = el(audit ? "auditQueueInfo" : "batchQueueInfo");
      const other = el(audit ? "batchQueueInfo" : "auditQueueInfo");
      const otherState = await other.innerText();
      const picker = el(audit ? "auditFilesInput" : "batchFilesInput");
      const run = el(audit ? "runStandaloneAuditBtn" : "runWebBatchBtn");
      const jump = queue.locator(".queue-jump");
      const find = queue.locator(".queue-find");
      const query = find.locator("input");
      const match = find.locator('[role="status"]');
      const search = async term => {
        await query.fill(term);
        if (audit) await find.locator(".queue-search").tap();
        else await query.press("Enter");
      };
      const input = jump.locator("input");
      const status = jump.locator('[role="status"]');
      const row = queue.locator(".queue-list li").filter({has: page.locator(".queue-preview:focus")});
      const before = requests.length;
      const open = async selection => {
        await picker.setInputFiles(selection);
        await queue.locator("summary").press("Enter");
        await queue.locator(".queue-list li").first().waitFor();
      };
      const go = async (position, touch = false) => {
        await input.fill(String(position));
        if (touch) await jump.locator("button").tap();
        else await input.press("Enter");
        assert.equal(await row.locator("bdi").textContent(), files[position - 1].name);
        assert.ok(await row.locator(".queue-preview").evaluate((button, n) => {
          const box = button.getBoundingClientRect();
          const list = button.closest("ol").getBoundingClientRect();
          return getComputedStyle(button).outlineStyle === "solid" &&
            button.getAttribute("aria-label").includes("#" + n + " ") &&
            box.top >= Math.max(list.top, 0) && box.bottom <= Math.min(list.bottom, innerHeight);
        }, position));
        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
      };
      await open(files.slice(0, 24));
      assert.ok(await jump.isHidden());
      assert.ok(await find.isHidden());
      await open(files.slice(0, 25));
      await search("mIxEd灯");
      assert.match(await match.innerText(), /1\/1 · #25/);
      assert.ok(await find.locator(".queue-match-next").isHidden());
      assert.equal(await input.inputValue(), "");
      assert.equal(await jump.locator("label span").innerText(), zh ? "原序号" : "Original #");
      assert.equal(await jump.locator("button").innerText(), zh ? "跳转" : "Go");
      await go(25, true);
      await go(24);
      await go(1);
      for (const value of ["", "0", "-1", "1.5", "1e1", "26"]) {
        await input.fill(value);
        await input.press("Enter");
        assert.equal(await input.getAttribute("aria-invalid"), "true");
        assert.match(await status.innerText(), /1.*25/);
        assert.ok(await input.evaluate(el => el === document.activeElement));
      }
      await open(files);
      assert.equal(await query.inputValue(), "");
      assert.equal(await match.textContent(), "");
      await search(" ");
      assert.match(await match.innerText(), zh ? /请输入/ : /Enter part/);
      await search("not-in-the-queue");
      assert.match(await match.innerText(), zh ? /没有匹配/ : /No matching/);
      assert.ok(await query.evaluate(el => el === document.activeElement));
      await query.fill("mIxEd灯");
      await query.evaluate(el => el.dispatchEvent(new CompositionEvent("compositionstart")));
      await query.press("Enter");
      assert.equal(await match.textContent(), "");
      await query.evaluate(el => el.dispatchEvent(new CompositionEvent("compositionend")));
      await query.press("Enter");
      assert.match(await match.innerText(), /1\/2 · #25/);
      assert.match(await row.innerText(), /#25 /);
      await find.locator(".queue-match-next").tap();
      assert.match(await match.innerText(), /2\/2 · #49/);
      assert.match(await row.innerText(), /#49 /);
      await find.locator(".queue-match-prev").press("Enter");
      assert.match(await row.innerText(), /#25 /);
      await search("CAFÉ");
      assert.match(await match.innerText(), /1\/2 · #26/);
      await find.locator(".queue-match-next").click();
      assert.match(await match.innerText(), /2\/2 · #27/);
      await search("98765");
      assert.match(await match.innerText(), /1\/1 · #2000/);
      assert.match(await row.innerText(), /#2000 /);
      assert.equal(await status.textContent(), "");
      assert.equal(await input.inputValue(), "");
      await input.fill("1900");
      await input.press("Control+k");
      assert.ok(await input.evaluate(el => el === document.activeElement));
      await input.evaluate(el => el.dispatchEvent(new CompositionEvent("compositionstart")));
      await input.press("Enter");
      assert.ok(await input.evaluate(el => el === document.activeElement));
      await input.evaluate(el => el.dispatchEvent(new CompositionEvent("compositionend")));
      await go(1900, audit);
      assert.equal(await match.textContent(), "");
      assert.match(await queue.locator(".queue-page").innerText(), /1897.*1920.*2000/);
      await page.keyboard.press("Enter");
      await el("queuePreview").locator("img").waitFor();
      assert.equal(await el("queuePreviewName").innerText(), "#1900 photo-1900.png");
      await page.keyboard.press("Escape");
      await row.waitFor();
      const target = queue.locator(".queue-list li").filter({hasText: "photo-1900.png"});
      await target.locator(".queue-edit").tap();
      assert.match(await target.innerText(), zh ? /已移除/ : /Removed/);
      await search("photo-1900");
      assert.match(await row.innerText(), zh ? /已移除/ : /Removed/);
      await target.locator(".queue-edit").press("Enter");
      assert.match(await target.innerText(), zh ? /候补/ : /Waiting/);
      await go(2000);
      assert.equal(requests.length, before);
      const result = page.waitForResponse("**/api/" + (audit ? "audit" : "batch"));
      await run.click();
      const data = await (await result).json();
      await queue.locator(".queue-advance").waitFor();
      const count = requests.length;
      await page.context().setOffline(true);
      await search("photo-1900");
      await target.locator(".queue-edit").click();
      await target.locator(".queue-edit").click();
      await go(1);
      assert.match(await row.innerText(), zh ? /结果/ : /In results/);
      assert.equal(requests.length, count);
      const pending = page.waitForEvent("download");
      await el(audit ? "downloadAuditPositionsBtn" : "downloadBatchZipBtn").click();
      const path = await (await pending).path();
      if (audit) {
        assert.deepEqual(JSON.parse(fs.readFileSync(path)), {
          batch_number: 1, original_positions: Array.from({length: 24}, (_, i) => i + 1), report: data,
        });
      } else {
        const hashes = JSON.parse(execFileSync("python3", ["-c", `
import hashlib,json,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    print(json.dumps([hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist()]))
`, path]));
        assert.deepEqual(hashes, data.items.map(item => createHash("sha256").update(item.image_base64, "base64").digest("hex")));
      }
      await queue.locator(".queue-advance").click();
      await queue.locator("summary").click();
      await search("photo-1.png");
      assert.equal(await row.locator(".queue-edit").count(), 0);
      await search("灯塔");
      assert.match(await row.innerText(), zh ? /本批待处理/ : /Queued/);
      assert.equal(requests.length, count);
      await page.context().setOffline(false);
      const next = page.waitForResponse("**/api/" + (audit ? "audit" : "batch"));
      await run.click();
      const continued = await (await next).json();
      await queue.locator(".queue-advance").waitFor();
      assert.equal(continued.items[0].filename, files[24].name);
      await search("灯塔");
      assert.match(await match.innerText(), /1\/2 · #25/);
      assert.equal(await other.innerText(), otherState);
      assert.equal(requests.length, count + 1);
    }
    assert.equal(await el("historyCounter").textContent(), history);
    assert.equal(await el("recipeJsonArea").inputValue(), draft);
    console.log("Queue jump, original positions, keyboard, touch and downloads passed", locale, width, theme);
  } finally {
    await page.close();
  }
}

async function checkQueueKeyboard(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 740}});
  try {
    await page.addInitScript(() => {
      const create = URL.createObjectURL;
      const revoke = URL.revokeObjectURL;
      window.previewURLs = [];
      URL.createObjectURL = file => {
        const url = create(file);
        if (file instanceof File) window.previewURLs.push(url);
        return url;
      };
      URL.revokeObjectURL = url => {
        window.previewURLs = window.previewURLs.filter(value => value !== url);
        revoke(url);
      };
    });
    await page.goto(url + "?theme=dark");
    await page.locator('[data-surface="batch"]').click();
    // Double the fixed-size text without changing the viewport or button dimensions.
    await page.addStyleTag({content: `
      .batch-queue, .variant-tile-head, .toast { font-size: 24px }
      .batch-queue button, .batch-controls button, .batch-results button { font-size: 25px }
    `});
    const colors = await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 32;
      const ctx = canvas.getContext("2d");
      return ["red", "blue"].map(color => {
        ctx.fillStyle = color;
        ctx.fillRect(0, 0, 32, 32);
        return canvas.toDataURL().split(",")[1];
      });
    });
    const buffer = Buffer.from(colors[0], "base64");
    const name = "catalogue_".repeat(9);
    const files = Array.from({length: 25}, (_, i) => ({
      name: name + i + ".png", mimeType: "image/png", buffer,
    }));
    const preview = page.locator("#queuePreview");
    const checkPreview = async (picker, card) => {
      // Encoders vary by browser. Pad past the PNG end marker to match file sizes.
      const twins = colors.map(png => {
        const buffer = Buffer.alloc(1024);
        buffer.write(png, "base64");
        return {name: "same.png", mimeType: "image/png", buffer};
      });
      await picker.setInputFiles([...twins, {...twins[0], buffer: Buffer.from("bad")}]);
      await card.locator("summary").press("Enter");
      const buttons = card.locator(".queue-preview");
      assert.equal(await preview.locator("img").getAttribute("src"), null);
      const requests = [];
      const record = request => {
        if (!request.url().startsWith("blob:")) requests.push(request.url());
      };
      page.on("request", record);
      for (const i of [0, 2, 1]) {
        const button = buttons.nth(i);
        await button.press("Enter");
        assert.equal(await preview.locator("strong").innerText(), `#${i + 1} same.png`);
        if (i === 2) {
          await preview.getByText(/Cannot preview|无法预览/).waitFor();
        } else {
          const img = preview.locator("img");
          await img.waitFor();
          const pixel = await img.evaluate(image => {
            const canvas = document.createElement("canvas");
            const ctx = canvas.getContext("2d");
            ctx.drawImage(image, 0, 0);
            return [...ctx.getImageData(0, 0, 1, 1).data];
          });
          assert.deepEqual(pixel, i ? [0, 0, 255, 255] : [255, 0, 0, 255]);
        }
        await page.keyboard.press("Escape");
        await page.waitForFunction(() => !document.querySelector("#queuePreview img").hasAttribute("src"));
        assert.ok(await button.evaluate(el => el === document.activeElement));
        assert.deepEqual(await page.evaluate(() => window.previewURLs), []);
      }
      page.off("request", record);
      assert.deepEqual(requests, []);
    };
    const checkLayout = async card => {
      const overflow = await card.evaluate(root => [...root.querySelectorAll("button, .queue-list, .variant-tile")]
        .filter(el => el.scrollWidth > el.clientWidth + 1 ||
          (el.matches("button") && el.scrollHeight > el.clientHeight + 1))
        .map(el => el.textContent));
      assert.deepEqual(overflow, []);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    };
    for (const [input, download] of [["batchFilesInput", "downloadBatchZipBtn"], ["auditFilesInput", "downloadStandaloneAuditBtn"]]) {
      const picker = page.locator("#" + input);
      const card = page.locator(".batch-card").filter({has: picker});
      await checkPreview(picker, card);
      await picker.setInputFiles(files);
      await card.locator("summary").press("Enter");
      const row = card.locator(".queue-list li").first();
      await row.locator(".queue-edit").press("Enter");
      assert.ok(await row.locator(".queue-edit").evaluate(button => button === document.activeElement));
      assert.equal(await row.locator("bdi").innerText(), files[0].name);
      await checkLayout(card);
      await card.locator(".batch-controls .btn-primary").press("Enter");
      await page.waitForFunction(id => document.activeElement.id === id, download, {timeout: 5000});
      assert.match(await card.locator(".variant-tile-head").first().innerText(), /^#2 .*1\.png/);
      const downloaded = page.waitForEvent("download");
      await page.keyboard.press("Enter");
      await downloaded;
      assert.ok((await page.locator("#toast").boundingBox()).height < 60);
      if (input === "batchFilesInput") {
        const file = page.waitForEvent("download");
        await card.locator(".variant-tile button").first().press("Enter");
        assert.equal((await file).suggestedFilename(), `#2-${name}1-pixelpatch.png`);
      }
      await checkLayout(card);
      await page.setViewportSize({width: 360, height: 740});
      await page.locator("#studioLanguageBtn").click();
      await checkLayout(card);
    }
  } finally {
    await page.close();
  }
}

async function checkToastFocus(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 740}});
  try {
    await page.goto(url + "?theme=light");
    await page.locator('[data-surface="batch"]').click();
    await page.addStyleTag({content: `
      .batch-queue, .variant-tile-head, .toast { font-size: 24px }
      .batch-queue button, .batch-controls button, .batch-results button { font-size: 25px }
    `});
    const png = await page.evaluate(() => document.createElement("canvas").toDataURL().split(",")[1]);
    const buffer = Buffer.from(png, "base64");
    await page.locator("#auditFilesInput").setInputFiles([{name: "sample.png", mimeType: "image/png", buffer}]);
    await page.locator("#auditQueueInfo summary").press("Enter");
    await page.locator("#runStandaloneAuditBtn").press("Enter");
    const report = page.locator("#downloadStandaloneAuditBtn");
    await page.waitForFunction(() => document.activeElement.id === "downloadStandaloneAuditBtn");
    const download = async () => {
      const file = page.waitForEvent("download");
      await page.keyboard.press("Enter");
      assert.match((await file).suggestedFilename(), /^pixelpatch-audit-report-[a-f0-9]{12}-1\.json$/);
    };
    const check = async target => {
      const result = await target.evaluate(async button => {
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        const toast = document.querySelector("#toast");
        const box = toast.getBoundingClientRect();
        const rect = button.getBoundingClientRect();
        const gap = 4;
        return {
          focused: document.activeElement === button,
          visible: box.width > 0 && box.height > 0 && box.top >= 0 && box.bottom <= innerHeight &&
            box.left >= 0 && box.right <= innerWidth,
          overlaps: box.left < rect.right + gap && box.right > rect.left - gap &&
            box.top < rect.bottom + gap && box.bottom > rect.top - gap,
          pointer: getComputedStyle(toast).pointerEvents,
        };
      });
      assert.deepEqual(result, {focused: true, visible: true, overlaps: false, pointer: "none"});
    };
    await download();
    await check(report);
    await page.keyboard.press("End");
    await page.waitForFunction(() => window.scrollY + innerHeight >= document.documentElement.scrollHeight - 1);
    await check(report);
    const modifier = browser.browserType().name() === "webkit" ? "Alt+" : "";
    await page.keyboard.press(modifier + "Shift+Tab");
    await check(page.locator("#auditQueueInfo .queue-edit"));
    await page.keyboard.press(modifier + "Tab");
    await check(report);
    await download();
    await check(report);
    await report.evaluate(button => button.scrollIntoView({block: "end"}));
    await check(report);
    await page.setViewportSize({width: 390, height: 650});
    await check(report);
    await page.locator("#toast").waitFor({state: "hidden"});
    assert.ok(await report.evaluate(button => button === document.activeElement));
  } finally {
    await page.close();
  }
}

async function checkExportNotice(browser, url) {
  const engine = browser.browserType().name();
  for (const locale of ["en-US", "zh-CN"]) {
    const page = await browser.newPage({
      locale, viewport: {width: 320, height: 780}, hasTouch: true, isMobile: engine !== "firefox",
    });
    try {
      await page.goto(url + "?theme=" + (locale === "en-US" ? "light" : "dark"));
      await page.addStyleTag({content: ".error-banner, .toast { font-size: 24px }"});
      const button = page.locator("#exportBtn");
      const format = page.locator("#exportFormat");
      const toast = page.locator("#toast");
      await page.locator("#sampleBtn").click();
      await page.waitForSelector("#exportBtn:enabled");
      await format.selectOption("jpeg");
      await page.waitForFunction(() => document.querySelector("#afterImg").src.startsWith("data:image/jpeg"));
      const jpeg = await page.locator("#afterImg").evaluate(img => img.src.split(",")[1]);
      await page.evaluate(() => {
        const request = window.fetch;
        window.fetch = async (...args) => {
          if (args[0] !== "/api/export") return request(...args);
          window.fetch = request;
          const response = await request(...args);
          await new Promise(resolve => { window.releaseExport = resolve; });
          return response;
        };
      });
      const result = page.waitForEvent("download");
      await button.tap();
      await page.waitForFunction(() => window.releaseExport);
      await page.route("**/api/process", route => route.abort("connectionrefused"), {times: 1});
      await format.selectOption("png");
      await page.locator("#errorBanner").waitFor();
      assert.match(await button.innerText(), locale === "en-US" ? /earlier version/ : /先前版本/);
      const warning = await page.locator("#errorBannerText").innerText();
      const focus = page.locator("#errorDismissBtn");
      await focus.focus();
      await page.evaluate(() => window.releaseExport());
      const file = await result;
      assert.deepEqual(fs.readFileSync(await file.path()), Buffer.from(jpeg, "base64"));
      assert.equal(await page.locator("#errorBannerText").innerText(), warning);
      assert.ok((await toast.ariaSnapshot()).includes(file.suggestedFilename()));
      assert.equal(await toast.locator(".compact-toast").innerText(),
        locale === "en-US" ? "Earlier version: download requested" : "已请求下载先前版本");
      const check = async () => {
        const state = await page.evaluate(async () => {
          await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
          const rect = document.querySelector("#toast").getBoundingClientRect();
          const viewport = visualViewport;
          const clear = el => {
            const b = el.getBoundingClientRect();
            return rect.right <= b.left - 4 || rect.left >= b.right + 4 ||
              rect.bottom <= b.top - 4 || rect.top >= b.bottom + 4;
          };
          return {
            visible: rect.width > 0 && rect.height > 0 && rect.left >= viewport.offsetLeft &&
              rect.top >= viewport.offsetTop && rect.right <= viewport.offsetLeft + viewport.width &&
              rect.bottom <= viewport.offsetTop + viewport.height,
            focus: document.activeElement.id,
            clearFocus: clear(document.activeElement),
            clearButton: clear(document.querySelector("#exportBtn")),
          };
        });
        assert.deepEqual(state, {visible: true, focus: "errorDismissBtn", clearFocus: true, clearButton: true});
      };
      await check();
      if (engine === "chromium") {
        const session = await page.context().newCDPSession(page);
        await session.send("Emulation.setPageScaleFactor", {pageScaleFactor: 2});
        await check();
        await session.send("Emulation.setPageScaleFactor", {pageScaleFactor: 1});
      }
      await page.setViewportSize({width: 390, height: 650});
      await check();
      const bounds = await button.boundingBox();
      const next = page.waitForEvent("download");
      await page.touchscreen.tap(bounds.x + 4, bounds.y + 4);
      assert.match((await next).suggestedFilename(), /\.png$/);
    } finally {
      await page.close();
    }
  }
}

async function checkPageExportNames(browser, url) {
  const context = await browser.newContext({locale: "zh-CN", viewport: {width: 320, height: 844}});
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-page-names-"));
  const stem = "海岸".repeat(38) + "é";
  const ids = new Set();
  try {
    const first = await context.newPage();
    const second = await context.newPage();
    const exportBoth = async (page, color) => {
      const el = id => page.locator("#" + id);
      const button = el("exportBtn");
      const pick = async (fill, name) => {
        const data = await page.evaluate(fill => {
          const canvas = document.createElement("canvas");
          canvas.width = 56;
          canvas.height = 40;
          const ctx = canvas.getContext("2d");
          ctx.fillStyle = fill;
          ctx.fillRect(0, 0, 56, 40);
          return canvas.toDataURL().split(",")[1];
        }, fill);
        const old = await el("afterImg").getAttribute("src");
        await el("fileInput").setInputFiles({name, mimeType: "image/png", buffer: Buffer.from(data, "base64")});
        await page.waitForFunction(src => {
          const img = document.querySelector("#afterImg");
          return img.src.startsWith("data:") && img.src !== src;
        }, old);
      };
      const collect = async (change, type) => {
        const bytes = Buffer.from((await el("afterImg").getAttribute("src")).split(",")[1], "base64");
        await holdNextResponse(page, "/api/export");
        await button.click();
        await page.waitForFunction(() => window.heldResponse === 200);
        await change();
        const download = page.waitForEvent("download");
        await page.evaluate(() => window.releaseResponse());
        const file = await download;
        const name = file.suggestedFilename();
        const match = name.match(/-(version|source)-1-([a-f0-9]{12})\.png$/);
        assert.equal(match?.[1], type);
        assert.ok((await el("toast").ariaSnapshot()).normalize("NFC").includes(name.normalize("NFC")));
        assert.ok((await el("activityLog").locator("li").first().innerText()).normalize("NFC").includes(name.normalize("NFC")));
        const output = path.join(dir, name);
        fs.writeFileSync(output, fs.readFileSync(await file.path()), {flag: "wx"});
        assert.deepEqual(fs.readFileSync(output), bytes);
        return match[2];
      };
      await pick(color, stem + ".png");
      const version = await collect(async () => {
        const old = await el("afterImg").getAttribute("src");
        await el("ctrlGrayscale").check();
        await page.waitForFunction(src => document.querySelector("#afterImg").src !== src, old);
      }, "version");
      const source = await collect(() => pick("yellow", stem.normalize("NFD") + ".png"), "source");
      assert.equal(source, version);
      assert.ok(!ids.has(version));
      ids.add(version);
      assert.equal(await page.evaluate(key => sessionStorage.getItem(key), tabDraftKey), null);
    };
    await first.goto(url + "?theme=dark");
    await second.goto(url + "?theme=light");
    await exportBoth(first, "red");
    await first.reload();
    await exportBoth(first, "blue");
    await exportBoth(second, "cyan");
    assert.equal(fs.readdirSync(dir).length, 6);
    const downloads = [];
    second.on("download", file => downloads.push(file.suggestedFilename()));
    await context.setOffline(true);
    await second.locator("#exportBtn").click();
    await second.locator("#errorBanner").waitFor();
    assert.deepEqual(downloads, []);
    await context.setOffline(false);
    const retry = second.waitForEvent("download");
    await second.locator("#exportBtn").click();
    const file = await retry;
    assert.equal(file.suggestedFilename().normalize("NFC"), stem + "-pixelpatch.png");
    assert.ok(await second.locator("#errorBanner").isHidden());
    assert.deepEqual(fs.readFileSync(await file.path()), Buffer.from(
      (await second.locator("#afterImg").getAttribute("src")).split(",")[1], "base64"));
  } finally {
    await context.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkLongExportNames(browser, url) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-long-names-"));
  const page = await browser.newPage({locale: "zh-CN", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  const bytes = await (await page.request.get(url + "/api/sample")).body();
  const ascii = length => "a".repeat(length - 2) + "AB";
  const cases = [
    ...[214, 217, 218, 228, 228].map(length => [ascii(length), "png"]),
    ["海岸".repeat(40) + "甲", "jpeg"],
    ["海岸".repeat(40) + "乙", "jpeg"],
    ["e\u0301".repeat(79) + "末尾", "png"],
    ["🌅".repeat(60) + "AB", "webp"],
  ];
  await runWithCleanup(async () => {
    await page.goto(url + "?theme=dark");
    for (const [stem, format] of cases) {
      const ext = format === "jpeg" ? "jpg" : format;
      await el("fileInput").setInputFiles({name: stem + ".png", mimeType: "image/png", buffer: bytes});
      await page.waitForSelector("#exportBtn:enabled");
      if (await el("exportFormat").inputValue() !== format) await el("exportFormat").selectOption(format);
      await page.waitForFunction(format => document.querySelector("#afterImg").src.startsWith("data:image/" + format), format);
      const preview = await el("afterImg").getAttribute("src");
      await holdNextResponse(page, "/api/export");
      await el("exportBtn").click();
      await page.waitForFunction(() => window.heldResponse === 200);
      await el("ctrlGrayscale").check();
      await page.waitForFunction(src => document.querySelector("#afterImg").src !== src, preview);
      // Firefox saves WebP directly without a Playwright download event.
      const diskOnly = format === "webp" && browser.browserType().name() === "firefox";
      const event = diskOnly ? null : page.waitForEvent("download");
      const watch = diskOnly ? watchFirefoxWebpSave(page) : null;
      await page.evaluate(() => window.releaseResponse());
      await page.waitForFunction(() => !document.querySelector("#exportBtn").disabled);
      const file = event && await event;
      const name = file ? file.suggestedFilename() : await page.evaluate(() =>
        document.querySelector("#toast span").textContent.match(/：(.+?\.webp)/)[1]);
      const normalized = name.normalize("NFC");
      assert.ok(Buffer.byteLength(name) <= (format === "webp" ? 250 : 252));
      assert.match(normalized, new RegExp("-pixelpatch-version-1-[a-f0-9]{12}\\." + ext + "$"));
      assert.ok(normalized.startsWith(Array.from(stem.normalize("NFC"))[0]));
      assert.ok(normalized.includes(stem.slice(-1) + "-pixelpatch"));
      assert.equal(normalized.includes("…"), stem.length !== 214);
      const messages = await page.evaluate(() => [
        document.querySelector("#toast").textContent,
        document.querySelector("#activityLog li").textContent,
      ]);
      assert.ok(messages.every(text => text.normalize("NFC").includes(normalized)));
      const saved = file ? fs.readFileSync(await file.path())
        : await firefoxSavedWebp(page, watch, name, Buffer.from(preview.split(",")[1], "base64"), url + "?theme=dark");
      const output = path.join(dir, name);
      fs.writeFileSync(output, saved, {flag: "wx"});
      assert.deepEqual(fs.readFileSync(output), Buffer.from(preview.split(",")[1], "base64"));
      if (!diskOnly) await page.reload();
    }
  }, [
    ["checkLongExportNames page.close", () => page.close()],
    ["checkLongExportNames removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

async function checkMiddleExportNames(browser, url) {
  const context = await browser.newContext({locale: "zh-CN", viewport: {width: 320, height: 844}});
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-middle-"));
  const stem = middle => "海".repeat(39) + "e\u0301" + middle + "潮".repeat(39) + "尾";
  const first = stem("甲");
  const second = stem("乙");
  const names = new Map();
  await runWithCleanup(async () => {
    await context.addInitScript(() => {
      for (const key of ["sessionStorage", "localStorage"]) {
        Object.defineProperty(window, key, {get() { throw new DOMException("Unavailable", "SecurityError"); }});
      }
      document.addEventListener("click", event => {
        if (event.target.matches("a[download]")) window.suggested = event.target.download;
      }, true);
    });
    const a = await context.newPage();
    const b = await context.newPage();
    const exportFile = async (page, format, input, color) => {
      const el = id => page.locator("#" + id);
      const png = await page.evaluate(color => {
        const canvas = document.createElement("canvas");
        canvas.width = 56;
        canvas.height = 40;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = color;
        ctx.fillRect(0, 0, 56, 40);
        return canvas.toDataURL().split(",")[1];
      }, color);
      const old = await el("afterImg").getAttribute("src");
      await el("fileInput").setInputFiles({name: input + ".png", mimeType: "image/png", buffer: Buffer.from(png, "base64")});
      await page.waitForFunction(src => {
        const img = document.querySelector("#afterImg");
        return img.src.startsWith("data:") && img.src !== src;
      }, old);
      if (await el("exportFormat").inputValue() !== format) await el("exportFormat").selectOption(format);
      await page.waitForFunction(format => document.querySelector("#afterImg").src.startsWith("data:image/" + format), format);
      const expected = Buffer.from((await el("afterImg").getAttribute("src")).split(",")[1], "base64");
      const diskOnly = format === "webp" && browser.browserType().name() === "firefox";
      const event = diskOnly ? null : page.waitForEvent("download");
      const watch = diskOnly ? watchFirefoxWebpSave(page) : null;
      if (diskOnly) {
        // Firefox can leave a pending navigation after saving WebP.
        const box = await el("exportBtn").boundingBox();
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      } else {
        await el("exportBtn").click();
      }
      await page.waitForFunction(() => window.suggested && !document.querySelector("#exportBtn").disabled);
      const file = event && await event;
      const name = (file ? file.suggestedFilename() : await page.evaluate(() => window.suggested)).normalize("NFC");
      const ext = format === "jpeg" ? "jpg" : format;
      assert.ok(name.endsWith("潮尾-pixelpatch." + ext));
      assert.match(name, /^海+…[a-f0-9]{16}…潮+尾/);
      assert.ok(Buffer.byteLength(name) <= (format === "webp" ? 250 : 252));
      const messages = await page.evaluate(() => [
        document.querySelector("#toast").textContent,
        document.querySelector("#activityLog li").textContent,
      ]);
      assert.ok(messages.every(text => text.normalize("NFC").includes(name)));
      const bytes = file ? fs.readFileSync(await file.path())
        : await firefoxSavedWebp(page, watch, name, expected, page.url());
      assert.deepEqual(bytes, expected);
      return {name, bytes};
    };
    for (const format of ["png", "jpeg", "webp"]) {
      await a.goto(url + "?theme=dark");
      await b.goto(url + "?theme=light");
      const red = await exportFile(a, format, first, "red");
      const blue = await exportFile(b, format, second, "blue");
      assert.notEqual(red.name, blue.name);
      const digest = red.name.split("…")[1];
      if (names.size) assert.equal(digest, names.get("png"));
      names.set(format, digest);
      for (const order of [[red, blue], [blue, red]]) {
        const folder = fs.mkdtempSync(path.join(dir, "pair-"));
        for (const file of order) fs.writeFileSync(path.join(folder, file.name), file.bytes, {flag: "wx"});
        for (const file of order) assert.deepEqual(fs.readFileSync(path.join(folder, file.name)), file.bytes);
      }
      if (format === "png") {
        const sequential = await exportFile(a, format, second, "blue");
        assert.equal(sequential.name, blue.name);
        await a.reload();
        const repeated = await exportFile(a, format, first.normalize("NFC"), "green");
        assert.equal(repeated.name, red.name);
      }
    }
  }, [
    ["checkMiddleExportNames context.close", () => context.close()],
    ["checkMiddleExportNames removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

async function checkExportRevision(browser, url) {
  for (const locale of ["en-US", "zh-CN"]) {
    const zh = locale === "zh-CN";
    const page = await browser.newPage({locale, viewport: {width: 320, height: 844}});
    const el = id => page.locator("#" + id);
    const button = el("exportBtn");
    const editor = el("recipeJsonArea");
    const preview = () => el("afterImg").getAttribute("src");
    const history = () => page.locator('[data-tab="history"]').click();
    const downloads = [];
    page.on("download", file => downloads.push(file.suggestedFilename()));
    const start = async () => {
      const bytes = Buffer.from((await preview()).split(",")[1], "base64");
      await holdNextResponse(page, "/api/export");
      await button.click();
      await page.waitForFunction(() => window.heldResponse === 200);
      return bytes;
    };
    const finish = async bytes => {
      const event = page.waitForEvent("download");
      await page.evaluate(() => window.releaseResponse());
      const file = await event;
      assert.deepEqual(fs.readFileSync(await file.path()), bytes);
      return file.suggestedFilename();
    };
    const apply = async op => {
      await history();
      const previous = await preview();
      await editor.fill(JSON.stringify({version: 1, strip_metadata: true, operations: [op]}));
      await el("applyJsonBtn").click();
      await page.waitForFunction(src => document.querySelector("#afterImg").src !== src, previous);
    };
    const earlier = zh ? /先前版本/ : /earlier version/i;
    const activity = () => el("activityLog").locator("li").first().innerText();
    try {
      await page.goto(url + "?theme=" + (zh ? "dark" : "light"));
      await el("sampleBtn").click();
      await page.waitForSelector("#exportBtn:enabled");
      await history();
      await el("enableTabDraft").click();
      const base = await start();
      await editor.fill('{"draft": ');
      await el("studioLanguageBtn").click();
      await el("studioLanguageBtn").click();
      await page.locator('[data-tab="adjust"]').click();
      await el("ctrlJpegQuality").fill("32");
      await el("ctrlJpegQuality").press("Tab");
      assert.doesNotMatch(await button.innerText(), earlier);
      const ordinary = await finish(base);
      assert.match(ordinary, /-pixelpatch\.png$/);
      const color = await start();
      await apply({op: "grayscale"});
      assert.match(await button.innerText(), earlier);
      const newer = await el("toast").innerText();
      const old = await finish(color);
      assert.match(old, /-pixelpatch-version-\d+-[a-f0-9]{12}\.png$/);
      assert.match(await activity(), earlier);
      assert.ok((await activity()).includes(old));
      assert.equal(await el("toast").innerText(), newer);
      await apply({op: "crop", x: 8, y: 6, width: 80, height: 60});
      const crop = await start();
      await el("undoBtn").click();
      await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "760×500");
      assert.match(await button.innerText(), earlier);
      assert.match(await finish(crop), /-version-\d+-[a-f0-9]{12}\.png$/);
      await el("exportFormat").selectOption("jpeg");
      await page.waitForFunction(() => document.querySelector("#afterImg").src.startsWith("data:image/jpeg"));
      const jpeg = await start();
      await page.locator('[data-tab="adjust"]').click();
      await el("ctrlJpegQuality").fill("90");
      await el("ctrlJpegQuality").press("Tab");
      assert.match(await button.innerText(), earlier);
      assert.match(await finish(jpeg), /-version-\d+-[a-f0-9]{12}\.jpg$/);
      assert.match(await el("toast").innerText(), earlier);
      const count = downloads.length;
      await page.evaluate(() => {
        const fetch = window.fetch;
        window.fetch = async (...args) => {
          if (args[0] !== "/api/export") return fetch(...args);
          window.fetch = fetch;
          const response = await fetch(...args);
          await new Promise(resolve => { window.releaseFailure = resolve; });
          response.blob = async () => { throw new TypeError("Interrupted response"); };
          return response;
        };
      });
      await button.click();
      await page.waitForFunction(() => window.releaseFailure);
      await el("exportFormat").selectOption("png");
      await page.waitForFunction(() => document.querySelector("#afterImg").src.startsWith("data:image/png"));
      await page.evaluate(() => window.releaseFailure());
      await page.waitForSelector("#exportBtn:enabled");
      assert.equal(downloads.length, count);
      assert.match(await activity(), zh ? /未发起下载.*当前设置.*恢复/ : /No download.*current settings.*Restore/);
      const current = page.waitForEvent("download");
      await button.click();
      const file = await current;
      assert.equal(file.suggestedFilename(), ordinary);
      assert.deepEqual(fs.readFileSync(await file.path()), Buffer.from((await preview()).split(",")[1], "base64"));
    } finally {
      await page.close();
    }
  }
}

async function checkPreviousExport(browser, url) {
  for (const [locale, theme, width] of [["zh-CN", "dark", 320], ["en-US", "light", 390]]) {
    const page = await browser.newPage({locale, viewport: {width, height: 844}, hasTouch: true});
    const el = id => page.locator("#" + id);
    const button = el("exportBtn");
    const toast = el("toast");
    const zh = locale === "zh-CN";
    const pick = async (buffer, name = "same.png") => {
      const preview = await el("afterImg").getAttribute("src");
      await el("fileInput").setInputFiles({name, mimeType: "image/png", buffer});
      await page.waitForFunction(src => {
        const img = document.querySelector("#afterImg");
        return img.src.startsWith("data:") && img.src !== src;
      }, preview);
    };
    const start = async () => {
      await holdNextResponse(page, "/api/export");
      const download = page.waitForEvent("download", file => file.suggestedFilename().endsWith(".png"));
      await button.tap();
      await page.waitForFunction(() => window.heldResponse === 200);
      return async () => {
        await page.evaluate(() => window.releaseResponse());
        return download;
      };
    };
    const preview = async () => Buffer.from((await el("afterImg").getAttribute("src")).split(",")[1], "base64");
    try {
      await page.goto(url + "?theme=" + theme);
      await page.addStyleTag({content: ".toast {font-size:24px}"});
      const [red, cyan] = await page.evaluate(() => ["red", "cyan"].map(color => {
        const canvas = document.createElement("canvas");
        canvas.width = 56;
        canvas.height = 40;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = color;
        ctx.fillRect(0, 0, 56, 40);
        return canvas.toDataURL().split(",")[1];
      })).then(images => images.map(data => Buffer.from(data, "base64")));
      await pick(red);
      const old = await preview();
      const finish = await start();
      await pick(cyan, "other.png");
      await pick(red, "intermediate.png");
      await pick(cyan);
      assert.ok(await button.isDisabled());
      assert.match(await button.innerText(), zh ? /先前图片/ : /previous image/);
      await el("sourceInfoBtn").focus();
      const first = await finish();
      assert.match(first.suggestedFilename(), /^same-pixelpatch-source-1-[a-f0-9]{12}\.png$/);
      assert.deepEqual(fs.readFileSync(await first.path()), old);
      assert.notDeepEqual(await preview(), old);
      assert.ok((await toast.ariaSnapshot()).includes(first.suggestedFilename()));
      assert.match(await toast.locator(".compact-toast").innerText(), zh ? /先前图片/ : /previous image/i);
      assert.ok(await page.evaluate(() => {
        const box = document.querySelector("#toast").getBoundingClientRect();
        return document.activeElement.id === "sourceInfoBtn" && box.width > 0 && box.right <= innerWidth &&
          [document.activeElement, document.querySelector("#exportBtn")].every(node => {
            const rect = node.getBoundingClientRect();
            return box.top >= rect.bottom + 4 || box.bottom <= rect.top - 4;
          });
      }));
      await el("studioLanguageBtn").click();
      assert.match(await toast.locator(".compact-toast").innerText(), zh ? /previous image/i : /先前图片/);
      const next = page.waitForEvent("download");
      await button.tap();
      const current = await next;
      assert.equal(current.suggestedFilename(), "same-pixelpatch.png");
      assert.deepEqual(fs.readFileSync(await current.path()), await preview());
      const finishSame = await start();
      await el("fileInput").setInputFiles([]);
      await el("fileInput").setInputFiles({name: "bad.png", mimeType: "image/png", buffer: Buffer.from("bad")});
      await el("errorBanner").waitFor();
      const warning = await el("errorBannerText").innerText();
      assert.doesNotMatch(await button.innerText(), /先前图片|previous image/);
      assert.equal((await finishSame()).suggestedFilename(), "same-pixelpatch.png");
      assert.equal(await el("errorBannerText").innerText(), warning);
      await el("errorDismissBtn").click();
      const finishOther = await start();
      await pick(red, "different.png");
      await page.locator('[data-tab="history"]').click();
      const recipe = page.waitForEvent("download");
      await el("saveRecipeFileBtn").click();
      const saved = await recipe;
      assert.equal((await finishOther()).suggestedFilename(), "same-pixelpatch.png");
      assert.ok((await toast.ariaSnapshot()).includes(saved.suggestedFilename()));
      const downloads = [];
      page.on("download", file => downloads.push(file.suggestedFilename()));
      const interrupt = async () => {
        await holdNextResponse(page, "/api/export");
        await page.evaluate(() => {
          const request = window.fetch;
          window.fetch = async (...args) => {
            if (args[0] !== "/api/export") return request(...args);
            const response = await request(...args);
            response.blob = async () => { throw new TypeError("Interrupted response"); };
            return response;
          };
        });
        await button.tap();
        await page.waitForFunction(() => window.heldResponse === 200);
      };
      const releaseFailure = async () => {
        await page.evaluate(() => window.releaseResponse());
        await page.waitForSelector("#exportBtn:enabled");
      };
      await interrupt();
      await pick(cyan, "middle.png");
      await pick(red, "latest.png");
      await pick(cyan);
      await el("fileInput").setInputFiles({name: "broken.png", mimeType: "image/png", buffer: Buffer.from("bad")});
      await el("errorBanner").waitFor();
      const currentError = await el("errorBannerText").innerText();
      await el("errorDismissBtn").focus();
      await releaseFailure();
      assert.equal(await el("errorBannerText").innerText(), currentError);
      assert.deepEqual(await preview(), fs.readFileSync(await current.path()));
      assert.deepEqual(downloads, []);
      assert.equal(await page.evaluate(() => document.activeElement.id), "errorDismissBtn");
      const notice = zh ? /previous image different.png.*No download.*Select the original image again/ :
        /先前图片 different.png.*未发起下载.*重新选择原图/;
      assert.match(await toast.ariaSnapshot(), notice);
      assert.match(await el("activityLog").locator("li").first().textContent(), notice);
      await el("studioLanguageBtn").click();
      assert.match(await toast.ariaSnapshot(), zh ? /未发起下载/ : /No download was requested/);
      await el("errorDismissBtn").click();
      await interrupt();
      await pick(red, "different.png");
      const newer = page.waitForEvent("download");
      await el("saveRecipeFileBtn").click();
      const newerFile = await newer;
      await releaseFailure();
      assert.ok((await toast.ariaSnapshot()).includes(newerFile.suggestedFilename()));
      assert.match(await el("activityLog").locator("li").first().textContent(), zh ? /未发起下载/ : /No download was requested/);
      assert.deepEqual(downloads, [newerFile.suggestedFilename()]);
      assert.ok(await el("errorBanner").isHidden());
      await interrupt();
      await releaseFailure();
      assert.match(await el("errorBannerText").innerText(), zh ? /响应传输中断/ : /response was interrupted/);
      assert.deepEqual(downloads, [newerFile.suggestedFilename()]);
      await el("errorDismissBtn").click();
      await interrupt();
      await el("fileInput").setInputFiles({name: "bad.png", mimeType: "image/png", buffer: Buffer.from("bad")});
      await el("errorBanner").waitFor();
      const damaged = await el("errorBannerText").innerText();
      await releaseFailure();
      assert.equal(await el("errorBannerText").innerText(), damaged);
      assert.match(await toast.ariaSnapshot(), zh ? /different.png.*未发起下载.*导出/ :
        /different.png.*No download.*Retry Export/);
      assert.doesNotMatch(await toast.innerText(), /先前图片|previous image/i);
      assert.deepEqual(downloads, [newerFile.suggestedFilename()]);
      await el("errorDismissBtn").click();
      // Use browser File names to retain the exact code points before download.
      for (const [a, b, collision] of [
        ["海岸\uF900", "海岸\u8C48", true],
        ["海岸é", "海岸e\u0301", true],
        ["海岸ABC", "海岸abc", true],
        ["海岸A", "海岸B", false],
      ]) {
        await pick(cyan, a + ".png");
        const oldBytes = await preview();
        const finishOld = await start();
        await pick(red, b + ".png");
        assert.equal(await el("sourceFilename").innerText(), b + ".png");
        const previousFile = await finishOld();
        const nextFile = page.waitForEvent("download");
        await button.tap();
        const currentFile = await nextFile;
        const oldName = previousFile.suggestedFilename().normalize("NFC");
        const suffix = /-source-\d+-[a-f0-9]{12}\.png$/;
        assert.equal(oldName.replace(suffix, ".png"), a.normalize("NFC") + "-pixelpatch.png");
        assert.equal(suffix.test(oldName), collision);
        assert.equal(currentFile.suggestedFilename().normalize("NFC"), b.normalize("NFC") + "-pixelpatch.png");
        const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-names-"));
        try {
          for (const [file, bytes] of [[previousFile, oldBytes], [currentFile, await preview()]]) {
            const pathOnDisk = path.join(dir, file.suggestedFilename());
            fs.writeFileSync(pathOnDisk, fs.readFileSync(await file.path()), {flag: "wx"});
            assert.deepEqual(fs.readFileSync(pathOnDisk), bytes);
          }
          assert.equal(fs.readdirSync(dir).length, 2);
        } finally {
          fs.rmSync(dir, {recursive: true, force: true});
        }
      }
    } finally {
      await page.close();
    }
  }
}

// Only a transport failure on the same effective request can bring back the
// previous downloads. Exercise a later round so names and positions matter.
async function checkQueueRerun(browser, url) {
  const touch = browser.browserType().name() === "webkit";
  const page = await browser.newPage({locale: "en-US", hasTouch: true, viewport: {width: 365, height: 740}});
  const el = id => page.locator("#" + id);
  const activate = button => touch ? button.tap() : button.click();
  const download = async button => {
    const pending = page.waitForEvent("download", {timeout: 10000});
    await activate(button);
    const file = await pending;
    return {name: file.suggestedFilename(), bytes: fs.readFileSync(await file.path())};
  };
  try {
    await page.goto(url + "?theme=light");
    const buffer = await (await page.request.get(url + "/api/sample")).body();
    const files = Array.from({length: 27}, (_, i) => ({name: "source-" + (i + 1) + ".png", mimeType: "image/png", buffer}));
    await el("fileInput").setInputFiles(files[0]);
    await page.waitForSelector("#exportBtn:enabled");
    await activate(page.locator('[data-surface="batch"]'));
    for (const audit of [false, true]) {
      const endpoint = audit ? "/api/audit" : "/api/batch";
      const picker = el(audit ? "auditFilesInput" : "batchFilesInput");
      const run = el(audit ? "runStandaloneAuditBtn" : "runWebBatchBtn");
      const results = el(audit ? "standaloneAuditResults" : "batchResults");
      const summary = el(audit ? "auditSummary" : "batchSummary");
      const queue = el(audit ? "auditQueueInfo" : "batchQueueInfo");
      const report = el(audit ? "downloadStandaloneAuditBtn" : "downloadBatchAuditBtn");
      const submit = async () => {
        const response = page.waitForResponse("**" + endpoint);
        await activate(run);
        const data = await (await response).json();
        await results.waitFor();
        return data;
      };
      await picker.setInputFiles(files);
      await submit();
      await activate(queue.locator(".queue-advance"));
      const data = await submit();
      const expected = audit ? data : data.audit;
      assert.equal(expected.items.length, 3);
      // Disconnect with zero downloads so this also covers unclaimed output.
      let before, positions;
      const stale = await report.elementHandle();
      for (const interrupted of [false, true]) {
        let release;
        const gate = new Promise(resolve => { release = resolve; });
        const entered = page.waitForRequest("**" + endpoint, {timeout: 10000});
        let requests = 0;
        const handle = async route => {
          requests++;
          await gate;
          if (interrupted) await route.continue();
          else await route.abort("connectionrefused");
        };
        if (interrupted) await page.evaluate(() => {
          const fetch = window.fetch;
          window.fetch = async (...args) => {
            window.fetch = fetch;
            const response = await fetch(...args);
            response.json = async () => { throw new TypeError("Failed to fetch"); };
            return response;
          };
        });
        await page.route("**" + endpoint, handle);
        try {
          await run.press("Enter");
          await entered;
          await page.waitForFunction(() => document.activeElement.hasAttribute("aria-disabled"), null, {timeout: 5000});
          assert.ok(await results.isHidden());
          await run.evaluate(button => button.click());
          await stale.evaluate(button => button.click());
          assert.equal(requests, 1);
        } finally {
          release();
        }
        await summary.locator(".batch-warning").waitFor({timeout: 10000});
        await page.unroute("**" + endpoint, handle);
        assert.equal(requests, 1);
        assert.ok(await results.isVisible(), "the previous result remains available after a transport failure");
        assert.match(await summary.innerText(), /previous.*download/is);
        assert.match(await summary.innerText(), interrupted ? /response was interrupted/i : /lost connection/i);
        assert.doesNotMatch(await summary.innerText(), /Batch complete|Audit complete/);
        assert.ok(await run.evaluate(button => button === document.activeElement));
        await activate(el("studioLanguageBtn"));
        assert.match(await summary.innerText(), /可下载.*上次结果/s);
        await activate(el("studioLanguageBtn"));
        await page.context().setOffline(true);
        try {
          const recovered = await download(report);
          assert.deepEqual(JSON.parse(recovered.bytes), expected);
          before ??= recovered;
          assert.deepEqual(recovered, before);
          if (audit) {
            const paired = await download(el("downloadAuditPositionsBtn"));
            positions ??= paired;
            assert.deepEqual(paired, positions);
            assert.equal(paired.name, recovered.name.replace("audit-report", "audit-positions"));
            assert.deepEqual(JSON.parse(paired.bytes), {batch_number: 2, original_positions: [25, 26, 27], report: data});
          } else {
            const image = await download(el("batchItemList").locator("button").first());
            assert.deepEqual(image.bytes, Buffer.from(data.items[0].image_base64, "base64"));
            const zip = await download(el("downloadBatchZipBtn"));
            assert.equal(zip.name, "pixelpatch-batch-run-2.zip");
            assert.equal(zip.bytes.readUInt32LE(0), 0x04034b50);
          }
        } finally {
          await page.context().setOffline(false);
        }
      }
      await submit();
      assert.equal(await summary.locator(".batch-warning").count(), 0);
      if (audit) {
        const fresh = await download(el("downloadAuditPositionsBtn"));
        assert.match(fresh.name, /-run-2-[a-f0-9]{12}-3\.json$/);
      }
      // A held body can still reject after the user edits a setting and
      // changes it back. The expired request must never restore its snapshot.
      await page.evaluate(endpoint => {
        const fetch = window.fetch;
        window.fetch = async (url, options) => {
          if (url !== endpoint) return fetch(url, options);
          window.fetch = fetch;
          const response = await fetch(url, options);
          response.json = () => new Promise((resolve, reject) => {
            window.rejectOldBody = () => reject(new TypeError("Failed to fetch"));
          });
          return response;
        };
      }, endpoint);
      await activate(run);
      await page.waitForFunction(() => !!window.rejectOldBody, null, {timeout: 10000});
      assert.ok(await results.isHidden());
      if (audit) {
        await el("auditMaxKbInput").fill("37");
        await el("auditMaxKbInput").fill("");
      } else {
        const format = el("exportFormat");
        const original = await format.inputValue();
        await format.selectOption(original === "png" ? "jpeg" : "png");
        await format.selectOption(original);
      }
      await page.evaluate(() => {
        window.rejectOldBody();
        delete window.rejectOldBody;
      });
      await page.waitForFunction(el => !el.hasAttribute("aria-disabled"), await run.elementHandle(), {timeout: 5000});
      assert.ok(await results.isHidden());
      assert.doesNotMatch(await summary.innerText(), /previous results/i);
      await submit();
      // A server refusal must discard the old result even with unchanged inputs.
      await page.route("**" + endpoint, route => route.fulfill({status: 413}), {times: 1});
      await activate(run);
      await summary.locator(".batch-warning").waitFor();
      assert.ok(await results.isHidden());
      assert.match(await summary.innerText(), /too large/);
      await submit();
      await page.route("**" + endpoint, route => route.abort("connectionrefused"), {times: 1});
      await activate(run);
      await summary.locator(".batch-warning").waitFor();
      await picker.setInputFiles(files.slice(0, 1));
      assert.ok(await results.isHidden());
      assert.equal(await summary.locator(".batch-warning").count(), 0);
    }
    console.log("Batch and standalone audit rerun recovery passed");
  } finally {
    await page.close();
  }
}

async function checkQueueStatus(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 740}});
  try {
    await page.goto(url + "?theme=dark");
    await page.locator('[data-surface="batch"]').click();
    const png = await page.evaluate(() => document.createElement("canvas").toDataURL().split(",")[1]);
    const file = {name: "same.png", mimeType: "image/png", buffer: Buffer.from(png, "base64")};
    const tab = browser.browserType().name() === "webkit" ? "Alt+Tab" : "Tab";
    for (const audit of [false, true]) {
      const endpoint = audit ? "/api/audit" : "/api/batch";
      const picker = page.locator(audit ? "#auditFilesInput" : "#batchFilesInput");
      const run = page.locator(audit ? "#runStandaloneAuditBtn" : "#runWebBatchBtn");
      const summary = page.locator(audit ? "#auditSummary" : "#batchSummary");
      const card = page.locator(".batch-card").filter({has: picker});
      const focused = el => el.evaluate(node => node === document.activeElement);
      await picker.setInputFiles([file, file]);
      await card.locator("summary").press("Enter");
      await summary.evaluate(node => {
        window.queueLog = [];
        new MutationObserver(() => window.queueLog.push(node.innerText))
          .observe(node, {childList: true, subtree: true});
      });
      for (const status of [0, "interrupted", 413, 500, 200]) {
        let release, started;
        const gate = new Promise(resolve => { release = resolve; });
        const entered = new Promise(resolve => { started = resolve; });
        let requests = 0;
        const handler = async route => {
          requests++;
          started();
          await gate;
          if (status === 0) await route.abort("connectionrefused");
          else if (status === 200 || status === "interrupted") await route.continue();
          else await route.fulfill({status, json: {error: "Failed to fetch"}});
        };
        await page.route("**" + endpoint, handler);
        if (status === "interrupted") {
          await page.evaluate(() => {
            const request = window.fetch;
            window.fetch = async (...args) => {
              window.fetch = request;
              const response = await request(...args);
              response.json = async () => { throw new TypeError("Failed to fetch"); };
              return response;
            };
          });
        }
        await run.press("Enter");
        await entered;
        assert.ok(await focused(run));
        assert.match(await run.ariaSnapshot(), /\[disabled\]/);
        assert.match(await summary.ariaSnapshot(), audit ? /审计中/ : /Running/);
        await page.keyboard.press("Enter");
        await page.keyboard.press("Space");
        await run.evaluate(button => button.click());
        const row = card.locator(".queue-preview").first();
        if (status === 500) {
          const single = page.locator('[data-surface="single"]');
          await single.press("Enter");
          release();
          await page.waitForFunction(id => !document.getElementById(id).hasAttribute("aria-disabled"), await run.getAttribute("id"));
          assert.ok(await focused(single));
          await page.locator('[data-surface="batch"]').press("Enter");
        }
        if (status === 200) {
          for (let i = 0; i < 3; i++) await page.keyboard.press(tab);
          assert.ok(await focused(row));
        }
        release();
        await page.waitForFunction(id => !document.getElementById(id).hasAttribute("aria-disabled"), await run.getAttribute("id"));
        await page.unroute("**" + endpoint, handler);
        assert.equal(requests, 1);
        if (status !== 500) assert.ok(await focused(status === 200 ? row : run));
        const log = await page.evaluate(() => window.queueLog.splice(0));
        assert.equal(log.length, 2);
        assert.match(log[0], audit ? /审计中/ : /Running/);
        assert.match(log[1], status === 200 ? (audit ? /审计完成/ : /Batch complete/) : (audit ? /审计失败/ : /Batch processing failed/));
        if (status === 413) assert.match(log[1], /too large|体积超限/);
        if (status === 0) {
          const banner = page.locator("#errorBannerText");
          const checkRecovery = async chinese => {
            const warning = await summary.locator(".batch-warning").innerText();
            assert.match(warning, chinese
              ? /保留本页.*原地址重启.*手动重试.*刷新前.*保存.*重新选择文件.*可能丢失/
              : /Keep this page open.*same address.*retry.*Save edits before reloading.*select files again.*may lose unsaved changes/);
            assert.ok(warning.includes(chinese ? (audit ? "本次审计" : "本批处理") : (audit ? "this audit" : "this batch")));
            if (audit) assert.ok(await banner.isHidden());
            else assert.equal(await banner.innerText(), warning);
            assert.ok((await summary.ariaSnapshot()).includes(warning));
          };
          await checkRecovery(audit);
          const language = page.locator("#studioLanguageBtn");
          await language.click();
          await checkRecovery(!audit);
          await language.click();
          await page.evaluate(() => window.queueLog.splice(0));
          assert.equal(requests, 1);
        } else if (status === "interrupted") {
          assert.match(log[1], audit ? /响应传输中断.*重新选择文件/ : /response was interrupted.*select files again/);
          assert.doesNotMatch(log[1], /Restart|重启/);
          if (!audit) assert.equal(await page.locator("#errorBannerText").innerText(), await summary.locator(".batch-warning").innerText());
        } else {
          assert.doesNotMatch(log[1], /same address|原地址重启|reload this page|刷新页面/);
          if (status === 413) assert.ok(await page.locator("#errorBanner").isHidden());
        }
      }
      if (!audit) {
        const toast = page.locator("#toast");
        const zip = page.locator("#downloadBatchZipBtn");
        const image = card.locator(".variant-tile button").first();
        await toast.evaluate(node => {
          window.requests = [];
          new MutationObserver(() => {
            if (!node.classList.contains("hidden")) window.requests.push(node.firstElementChild.textContent);
          }).observe(node, {childList: true});
        });
        const names = [];
        for (const control of [zip, image, image]) {
          const file = page.waitForEvent("download");
          await control.press("Enter");
          const name = (await file).suggestedFilename();
          names.push(name);
          assert.ok((await toast.ariaSnapshot()).includes(name));
          assert.ok(await focused(control));
        }
        assert.deepEqual(names, ["pixelpatch-batch.zip", "#1-same-pixelpatch.png", "#1-same-pixelpatch.png"]);
        assert.deepEqual(await page.evaluate(() => window.requests),
          names.map(name => `Download requested for ${name}. Check your browser downloads.`));
      }
      await page.locator("#studioLanguageBtn").click();
    }
    const run = page.locator("#runWebBatchBtn");
    const zip = page.locator("#downloadBatchZipBtn");
    await page.locator("#batchFilesInput").setInputFiles([{...file, buffer: Buffer.from("bad")}]);
    await run.press("Enter");
    await page.waitForFunction(() => document.activeElement.id === "downloadBatchAuditBtn");
    assert.ok(await zip.isDisabled());
    assert.match(await page.locator("#batchSummary").ariaSnapshot(), /All files failed.*Download Audit JSON/);
  } finally {
    await page.close();
  }
}

async function checkSingleRecovery(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 780}});
  const el = id => page.locator("#" + id);
  const banner = el("errorBannerText");
  const run = el("exportBtn");
  const editor = el("recipeJsonArea");
  const draft = '  {"version":1,"strip_metadata":true,"operations":[{"op":"brightness","delta":0.16}]}\n  ';
  const fail = endpoint => page.route("**/api/" + endpoint, route => route.abort("connectionrefused"), {times: 1});
  const download = async () => {
    const file = page.waitForEvent("download");
    await run.click();
    const result = await file;
    await run.waitFor();
    return fs.readFileSync(await result.path());
  };
  try {
    await page.goto(url + "?theme=dark");
    await el("sampleBtn").click();
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-tab="history"]').click();
    await el("enableTabDraft").click();
    await editor.fill(draft);
    const preview = await el("afterImg").getAttribute("src");
    const history = await el("historyCounter").innerText();
    await fail("recipe/validate");
    await el("applyJsonBtn").click();
    await el("errorBanner").getByText(/Retry Validate & Apply JSON/).waitFor();
    assert.match(await banner.innerText(), /same address/);
    assert.doesNotMatch(await banner.innerText(), /Recipe JSON error|reload/);
    await el("studioLanguageBtn").click();
    assert.match(await banner.innerText(), /原地址.*校验并应用 JSON/);
    await el("studioLanguageBtn").click();
    assert.equal(await editor.inputValue(), draft);
    assert.equal(await page.evaluate(key => JSON.parse(sessionStorage.getItem(key)), tabDraftKey), draft);
    assert.equal(await el("historyCounter").innerText(), history);
    assert.equal(await el("afterImg").getAttribute("src"), preview);
    await fail("export");
    await run.click();
    await el("errorBanner").getByText(/Retry Export/).waitFor();
    assert.deepEqual(await download(), Buffer.from(preview.split(",")[1], "base64"));
    assert.ok(await el("errorBanner").isHidden());

    // The headers arrived, but the body could not be read.
    for (const endpoint of ["recipe/validate", "export", "process"]) {
      await page.evaluate(endpoint => {
        const request = window.fetch;
        window.fetch = async (...args) => {
          if (args[0] !== "/api/" + endpoint) return request(...args);
          window.fetch = request;
          const response = await request(...args);
          const method = endpoint === "export" ? "blob" : "json";
          response[method] = async () => {
            if (endpoint === "recipe/validate") throw new Error("Content-Length header of network response exceeds response Body.");
            throw new TypeError("Load failed");
          };
          return response;
        };
      }, endpoint);
      if (await el("errorDismissBtn").isVisible()) await el("errorDismissBtn").click();
      if (endpoint === "recipe/validate") await el("applyJsonBtn").click();
      if (endpoint === "export") await run.click();
      if (endpoint === "process") {
        await page.locator('[data-tab="adjust"]').click();
        await el("ctrlJpegQuality").press("ArrowDown");
      }
      await el("errorBanner").getByText(/response was interrupted/).waitFor();
      assert.doesNotMatch(await banner.innerText(), /Restart|reload|Recipe JSON error/);
    }
    const previewError = await banner.innerText();
    assert.match(previewError, /Retry preview/);
    await download();
    assert.equal(await banner.innerText(), previewError);
    assert.equal(await editor.inputValue(), draft);
    assert.equal(await el("afterImg").getAttribute("src"), preview);

    await fail("export");
    await run.click();
    await el("errorBanner").getByText(/Retry Export/).waitFor();
    const exportError = await banner.innerText();
    await el("retryPreviewBtn").press("Enter");
    await page.waitForFunction(() => document.querySelector("#applyStateBadge").textContent === "APPLIED");
    assert.equal(await banner.innerText(), exportError);
    await download();
    assert.ok(await el("errorBanner").isHidden());

    // A later queue error owns the banner even if an earlier export completes last.
    const png = await page.evaluate(() => document.createElement("canvas").toDataURL().split(",")[1]);
    for (const success of [true, false]) {
      await page.evaluate(success => {
        const request = window.fetch;
        window.fetch = async (...args) => {
          if (args[0] !== "/api/export") return request(...args);
          window.fetch = request;
          const response = await request(...args);
          await new Promise(resolve => { window.releaseExport = resolve; });
          if (!success) throw new TypeError("Failed to fetch");
          return response;
        };
      }, success);
      const result = success && page.waitForEvent("download");
      await run.click();
      await page.waitForFunction(() => window.releaseExport);
      await page.locator('[data-surface="batch"]').click();
      await el("batchFilesInput").setInputFiles({name: "batch.png", mimeType: "image/png", buffer: Buffer.from(png, "base64")});
      await fail("batch");
      await el("runWebBatchBtn").click();
      await el("errorBanner").getByText(/retry this batch/).waitFor();
      const queueError = await banner.innerText();
      await page.evaluate(() => {
        window.releaseExport();
        window.releaseExport = null;
      });
      if (success) await result;
      await page.waitForSelector("#exportBtn:enabled");
      assert.equal(await banner.innerText(), queueError);
      await page.locator('[data-surface="single"]').click();
    }
  } finally {
    await page.close();
  }
}

async function checkPreviewRetry(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 780}});
  const el = id => page.locator("#" + id);
  const retry = el("retryPreviewBtn");
  const draft = '  {"version":1,"strip_metadata":true,"operations":[{"op":"brightness","delta":0.16}]}\n  ';
  const snapshot = () => page.evaluate(key => ({
    history: document.querySelector("#historyList").textContent,
    editor: document.querySelector("#recipeJsonArea").value,
    stored: sessionStorage.getItem(key),
    quality: document.querySelector("#ctrlJpegQuality").value,
    format: document.querySelector("#exportFormat").value,
    target: document.querySelector("#ctrlTargetKb").value,
    image: document.querySelector("#afterImg").src,
  }), tabDraftKey);
  const failPreview = async format => {
    await page.route("**/api/process", route => route.abort("connectionrefused"), {times: 1});
    await el("exportFormat").selectOption(format);
    await retry.waitFor();
  };
  const release = () => page.evaluate(() => {
    window.releaseResponse();
    return new Promise(resolve => setTimeout(resolve, 0));
  });
  try {
    await page.goto(url + "?theme=dark");
    await el("sampleBtn").click();
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-tab="history"]').click();
    await el("enableTabDraft").click();
    await el("recipeJsonArea").fill(draft);
    await page.addStyleTag({content: ".preview-recovery, .preview-recovery button, .error-banner { font-size: 24px }"});
    const requests = [];
    page.on("request", request => {
      if (request.method() === "POST") requests.push(new URL(request.url()).pathname);
    });
    await failPreview("jpeg");
    assert.match(await retry.ariaSnapshot(), /Retry preview/);
    await el("studioLanguageBtn").click();
    assert.match(await retry.ariaSnapshot(), /重试预览/);
    const before = await snapshot();
    assert.equal(before.editor, draft);
    assert.equal(JSON.parse(before.stored), draft);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    await el("errorDismissBtn").click();
    await holdNextProcess(page);
    await retry.press("Enter");
    await page.waitForFunction(() => window.heldResponse === 200);
    assert.ok(await retry.isDisabled());
    assert.match(await el("previewRetryStatus").ariaSnapshot(), /正在重试预览/);
    await page.keyboard.press("Enter");
    await page.keyboard.press("Space");
    await retry.evaluate(button => button.click());
    assert.deepEqual(requests, ["/api/process", "/api/process"]);
    assert.deepEqual(await snapshot(), before);
    await release();
    await retry.waitFor({state: "hidden"});
    const after = await snapshot();
    assert.match(after.image, /^data:image\/jpeg/);
    assert.deepEqual({...after, image: before.image}, before);
    assert.ok(await el("errorBanner").isHidden());

    // Re-selecting the current history entry is a retry, even with tab drafts off.
    const current = page.locator(".history-entry.current");
    for (const enabled of [false, true]) {
      await el(enabled ? "enableTabDraft" : "clearTabDraft").click();
      await failPreview(enabled ? "jpeg" : "png");
      const before = await snapshot();
      const count = requests.length;
      await holdNextProcess(page);
      await current.press("Enter");
      await page.waitForFunction(() => window.heldResponse === 200);
      await current.press("Enter");
      assert.equal(requests.length, count + 1);
      assert.deepEqual(await snapshot(), before);
      const text = before.editor + "\t  ";
      await el("recipeJsonArea").fill(text);
      await release();
      await retry.waitFor({state: "hidden"});
      const after = await snapshot();
      assert.deepEqual(after, {
        ...before, editor: text, stored: enabled ? JSON.stringify(text) : null, image: after.image,
      });
      assert.match(after.image, enabled ? /^data:image\/jpeg/ : /^data:image\/png/);
      assert.ok(await el("recipeJsonArea").evaluate(node => node === document.activeElement));
      assert.equal(await page.locator("#savedDrafts button").count(), 0);
    }

    // A newer edit and a replacement image each supersede a held retry.
    for (const change of ["edit", "image"]) {
      await failPreview("png");
      await holdNextProcess(page);
      await retry.press("Enter");
      await page.waitForFunction(() => window.heldResponse === 200);
      if (change === "edit") {
        await el("exportFormat").selectOption("jpeg");
        await page.waitForFunction(() => document.querySelector("#applyStateBadge").textContent === "已应用");
      } else {
        const png = await page.evaluate(() => document.createElement("canvas").toDataURL().split(",")[1]);
        await el("fileInput").setInputFiles({name: "new.png", mimeType: "image/png", buffer: Buffer.from(png, "base64")});
        await page.waitForFunction(() => document.querySelector("#fileMeta").textContent.startsWith("new.png"));
      }
      const latest = await snapshot();
      await release();
      assert.deepEqual(await snapshot(), latest);
      assert.ok(await retry.isHidden());
    }
  } finally {
    await page.close();
  }
}

async function checkDownloadHelp(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}, hasTouch: true});
  const el = id => page.locator("#" + id);
  const tip = el("packResults").locator(".download-help");
  const batchTip = el("batchResults").locator(".download-help");
  try {
    await page.goto(url + "?theme=dark");
    const sample = await (await page.request.get(url + "/api/sample")).body();
    const source = {name: "sample.png", mimeType: "image/png", buffer: sample};
    await el("fileInput").setInputFiles(source);
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-surface="batch"]').click();
    await el("exportTemplateSelect").selectOption("web-responsive");
    await el("runExportPackBtn").click();
    await el("downloadPackBundleBtn").waitFor();
    await el("batchFilesInput").setInputFiles([source, {...source, name: "second.png"}]);
    await el("runWebBatchBtn").click();
    await el("batchResults").waitFor();
    await page.context().setOffline(true);
    // Control the clock and count link activations independently of browser download policy.
    await page.evaluate(() => {
      window.now = 0;
      performance.now = () => window.now;
      window.links = [];
      HTMLAnchorElement.prototype.click = function () { window.links.push(this.download); };
    });
    const request = async (id, time) => {
      await page.evaluate(now => { window.now = now; }, time);
      await el(id).press("Enter");
      assert.ok(await el(id).evaluate(button => document.activeElement === button));
    };
    for (const time of [0, 1000, 2000, 3000]) {
      await request("downloadPackAuditBtn", time);
      assert.ok(await tip.isHidden());
    }
    await request("downloadBatchZipBtn", 3100);
    await page.evaluate(() => {
      const create = batchZip.createPack;
      batchZip.createPack = () => {
        batchZip.createPack = create;
        throw new Error("ZIP failure");
      };
    });
    await request("downloadPackBundleBtn", 3200);
    assert.ok(await tip.isHidden());
    assert.match(await el("packBundleInfo").innerText(), /Could not create/);
    await request("downloadBatchAuditBtn", 3300);
    assert.match(await tip.innerText(), /Check your browser downloads.*wait a moment.*original button.*complete ZIP/);
    assert.match(await batchTip.innerText(), /complete ZIP/);
    assert.match(await el("packBundleInfo").innerText(), /Could not create/);
    await el("studioLanguageBtn").tap();
    assert.match(await tip.innerText(), /核对浏览器下载记录.*稍候再点原下载按钮/);
    await batchTip.getByRole("button", {name: "关闭下载提示"}).tap();
    await request("downloadPackBundleBtn", 3400);
    assert.ok(await tip.isHidden() && await batchTip.isHidden());
    for (const time of [6000, 6100, 6200, 6300]) await request("downloadBatchAuditBtn", time);
    assert.ok(await batchTip.isVisible());
    assert.equal(await page.evaluate(() => window.links.length), 11);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);

    // A locator follows the button after a layout shift. Keep the original
    // screen coordinates for both taps, including when focus stays elsewhere.
    for (const [list, time] of [["packVariantList", 9000], ["batchItemList", 12000]]) {
      if (list === "batchItemList") {
        await page.evaluate(() => { document.documentElement.style.fontSize = "150%"; });
      }
      for (const offset of [0, 100, 200]) await request("downloadPackAuditBtn", time + offset);
      assert.ok(await tip.isHidden() && await batchTip.isHidden());
      const target = el(list).locator("button").first();
      await target.evaluate(button => button.scrollIntoView({block: "center"}));
      const point = await target.evaluate(button => {
        const rect = button.getBoundingClientRect();
        return {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
      });
      const hit = () => target.evaluate((button, {x, y}) => button.contains(document.elementFromPoint(x, y)), point);
      assert.ok(await hit());
      const before = await target.boundingBox();
      const adjacent = el(list).locator("button").nth(1);
      const neighbor = await adjacent.boundingBox();
      const count = await page.evaluate(() => window.links.length);
      await page.touchscreen.tap(point.x, point.y);
      assert.ok(await tip.isVisible() && await batchTip.isVisible());
      assert.ok(await hit());
      assert.ok(Math.abs((await target.boundingBox()).y - before.y) < 1);
      assert.ok(Math.abs((await adjacent.boundingBox()).y - neighbor.y) < 1);
      await page.touchscreen.tap(point.x, point.y);
      const links = await page.evaluate(start => window.links.slice(start), count);
      assert.equal(links.length, 2);
      assert.equal(links[0], links[1]);
      assert.match(links[0], list === "packVariantList" ? /webp$/ : /pixelpatch\.png$/);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);
    }
    await el("exportTemplateSelect").selectOption("document-pack");
    assert.ok(await tip.isHidden());
    console.log("Download guidance: normal, mixed, failed generation, dismissal and rearm passed");
  } finally {
    await page.close();
  }
}

async function checkStandaloneAuditDownloadHelp(browser, url) {
  for (const [theme, width] of [["dark", 320], ["light", 365]]) {
    const page = await browser.newPage({locale: "en-US", viewport: {width, height: 844}, hasTouch: true, acceptDownloads: true});
    const el = id => page.locator("#" + id);
    const tip = el("standaloneAuditResults").locator(".download-help");
    const packTip = el("packResults").locator(".download-help");
    const batchTip = el("batchResults").locator(".download-help");
    const english = /^Check your browser downloads\. If a file is missing, wait a moment and click its original button again\.$/;
    const chinese = /^请核对浏览器下载记录。如有缺少，稍候再点原下载按钮。$/;
    await runWithCleanup(async () => {
      await page.goto(url + "?theme=" + theme);
      const sample = await (await page.request.get(url + "/api/sample")).body();
      const source = {name: "sample.png", mimeType: "image/png", buffer: sample};
      await page.locator('[data-surface="batch"]').click();
      const audit = async files => {
        await el("auditFilesInput").setInputFiles(files);
        const response = page.waitForResponse("**/api/audit");
        await el("runStandaloneAuditBtn").click();
        const data = await (await response).json();
        await page.waitForSelector("#downloadStandaloneAuditBtn:enabled");
        return data;
      };
      const data = await audit(source);

      // Real downloads with normal spacing: every click gives an event and a saved file.
      const saved = [];
      for (const id of ["downloadStandaloneAuditBtn", "downloadAuditPositionsBtn"]) {
        await page.waitForTimeout(1000);
        const event = page.waitForEvent("download", {timeout: 10000});
        await el(id).click();
        const file = await event;
        const json = JSON.parse(fs.readFileSync(await file.path(), "utf8"));
        assert.deepEqual(id === "downloadStandaloneAuditBtn" ? json : json.report, data);
        saved.push(file.suggestedFilename());
      }
      assert.ok(await tip.isHidden(), "two spaced downloads must not show the tip");

      // Control the clock and count link activations separately from browser downloads.
      await page.evaluate(() => {
        window.now = 10000;
        performance.now = () => window.now;
        window.links = [];
        HTMLAnchorElement.prototype.click = function () { window.links.push(this.download); };
      });
      const request = async (id, time) => {
        await page.evaluate(now => { window.now = now; }, time);
        // Measure after any scroll Playwright needs, so only the tip could move it.
        await el(id).scrollIntoViewIfNeeded();
        const before = await el(id).boundingBox();
        await el(id).press("Enter");
        assert.ok(await el(id).evaluate(button => document.activeElement === button), `${id} keeps focus`);
        const after = await el(id).boundingBox();
        assert.ok(Math.abs(after.y - before.y) < 1, `${id} must not move when the tip appears`);
      };
      for (const time of [20000, 20500, 21000]) await request("downloadStandaloneAuditBtn", time);
      assert.ok(await tip.isHidden());
      await request("downloadAuditPositionsBtn", 21500);
      assert.ok(await tip.isVisible(), "four requests within two seconds show the tip");
      assert.match(await tip.locator("span").innerText(), english);
      assert.doesNotMatch(await tip.innerText(), /ZIP|saved|已保存/i);
      assert.ok(await packTip.isHidden() && await batchTip.isHidden(), "other panels without results stay quiet");
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
      const box = await tip.boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= width);
      // No automatic retry: only the four clicks produced links.
      assert.equal(await page.evaluate(() => window.links.length), 4);
      await page.waitForTimeout(500);
      assert.equal(await page.evaluate(() => window.links.length), 4);

      // Switching language translates the tip in place.
      await el("studioLanguageBtn").click();
      assert.match(await tip.locator("span").innerText(), chinese);
      await el("studioLanguageBtn").click();
      assert.match(await tip.locator("span").innerText(), english);

      // Close hides it until a new burst after a quiet gap.
      await tip.getByRole("button", {name: "Close download tip"}).click();
      assert.ok(await tip.isHidden());
      for (const time of [22000, 22100, 22200, 22300]) await request("downloadStandaloneAuditBtn", time);
      assert.ok(await tip.isHidden(), "dismissal holds during the same burst");
      for (const time of [30000, 30100, 30200, 30300]) await request("downloadAuditPositionsBtn", time);
      assert.ok(await tip.isVisible(), "a new burst after a gap shows the tip again");

      // Invalidating the result hides the tip; a new result does not bring it back by itself.
      await el("auditMaxKbInput").fill("1");
      await page.waitForFunction(() => document.querySelector("#downloadStandaloneAuditBtn").disabled);
      assert.ok(await tip.isHidden(), "stale results hide the tip");
      await el("auditMaxKbInput").fill("");
      await audit(source);
      assert.ok(await tip.isHidden());

      // With batch and export pack results on the page too, audit-only bursts
      // show only the audit tip, and pack-only bursts show only the ZIP tips.
      await el("fileInput").setInputFiles(source);
      await page.waitForSelector("#exportBtn:enabled");
      await page.locator('[data-surface="batch"]').click();
      await el("runExportPackBtn").click();
      await el("downloadPackBundleBtn").waitFor();
      await el("batchFilesInput").setInputFiles([source, {...source, name: "second.png"}]);
      await el("runWebBatchBtn").click();
      await el("batchResults").waitFor();
      const visibleTips = () => page.evaluate(() => [...document.querySelectorAll(".download-help")]
        .filter(tip => !tip.classList.contains("hidden")).map(tip => tip.parentElement.id));
      for (const time of [40000, 40500, 41000, 41500]) {
        await request(time % 1000 ? "downloadAuditPositionsBtn" : "downloadStandaloneAuditBtn", time);
      }
      assert.deepEqual(await visibleTips(), ["standaloneAuditResults"], "audit-only bursts must not open ZIP tips");
      const inView = await tip.evaluate(node => { const r = node.getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight; });
      assert.ok(inView, "the audit tip is on screen next to its buttons");
      await el("studioLanguageBtn").click();
      assert.deepEqual(await visibleTips(), ["standaloneAuditResults"]);
      assert.match(await tip.locator("span").innerText(), chinese);
      await el("studioLanguageBtn").click();
      for (const time of [50000, 50100, 50200, 50300]) await request("downloadPackAuditBtn", time);
      assert.deepEqual((await visibleTips()).sort(), ["batchResults", "packResults"], "pack-only bursts must not open the audit tip");
      assert.match(await packTip.innerText(), /complete ZIP/);
      // A mixed burst shows each panel's own tip.
      for (const time of [60000, 60100]) await request("downloadPackAuditBtn", time);
      for (const time of [60200, 60300]) await request("downloadStandaloneAuditBtn", time);
      assert.deepEqual((await visibleTips()).sort(), ["batchResults", "packResults", "standaloneAuditResults"]);
      assert.doesNotMatch(await tip.innerText(), /ZIP/);
      await tip.getByRole("button", {name: "Close download tip"}).click();
      assert.deepEqual(await visibleTips(), [], "one close dismisses every tip, as before");
      // A manual continuation starts without the earlier tip or its requests.
      for (const time of [70000, 70100, 70200]) await request("downloadStandaloneAuditBtn", time);
      const run = async () => {
        const response = page.waitForResponse("**/api/audit");
        await el("runStandaloneAuditBtn").click();
        const result = await (await response).json();
        await page.waitForSelector("#downloadStandaloneAuditBtn:enabled");
        return result;
      };
      const first = await audit([...Array(25)].map((_, i) => ({...source, name: `n${i}.png`})));
      assert.equal(first.items.length, 24);
      assert.deepEqual(await visibleTips(), []);
      for (const time of [70300, 70400, 70500]) await request("downloadStandaloneAuditBtn", time);
      await el("auditQueueInfo").locator(".queue-advance").click();
      assert.deepEqual(await visibleTips(), [], "queuing the next batch clears the audit tip");
      assert.equal((await run()).items.length, 1);
      await request("downloadStandaloneAuditBtn", 70600);
      assert.deepEqual(await visibleTips(), [], "earlier requests must not count toward the next batch");
      for (const time of [70700, 70800, 70900]) await request("downloadAuditPositionsBtn", time);
      assert.deepEqual(await visibleTips(), ["standaloneAuditResults"]);

      // Close, then clear the result: a later burst after a pause must still rearm
      // the tip, needing four requests again. Checked for both a continuation and
      // a reselection, and with a pack tip whose requests must survive the clear.
      const recent = () => page.evaluate(() => document.querySelectorAll("#standaloneAuditResults .download-help:not(.hidden)").length);
      const rearm = async (label, clear, start) => {
        await tip.getByRole("button", {name: "Close download tip"}).click();
        assert.deepEqual(await visibleTips(), [], `${label}: closed`);
        // Still inside the closed burst: under two seconds since the last request.
        await request("downloadStandaloneAuditBtn", start);
        assert.equal(await recent(), 0, `${label}: closing holds within the same burst`);
        await clear();
        assert.deepEqual(await visibleTips(), [], `${label}: clearing hides the tip`);
        // More than two seconds after the last request.
        const next = start + 2600;
        for (const [i, time] of [next, next + 100, next + 200].entries()) {
          await request(i % 2 ? "downloadAuditPositionsBtn" : "downloadStandaloneAuditBtn", time);
          assert.equal(await recent(), 0, `${label}: request ${i + 1} of the new burst must not show the tip`);
        }
        await request("downloadStandaloneAuditBtn", next + 300);
        assert.deepEqual(await visibleTips(), ["standaloneAuditResults"], `${label}: the fourth request shows the tip again`);
        return next + 300;
      };
      let clock = await rearm("continuation", async () => {
        await audit([...Array(25)].map((_, i) => ({...source, name: `m${i}.png`})));
        await el("auditQueueInfo").locator(".queue-advance").click();
        assert.equal((await run()).items.length, 1);
      }, 71000);
      clock = await rearm("reselection", async () => {
        await audit({...source, name: "other.png"});
      }, clock + 100);
      // Mixed: pack requests made before an audit clear still count afterwards.
      await tip.getByRole("button", {name: "Close download tip"}).click();
      clock += 2600;
      for (const time of [clock, clock + 100, clock + 200]) await request("downloadPackAuditBtn", time);
      await audit({...source, name: "third.png"});
      await request("downloadPackAuditBtn", clock + 300);
      assert.deepEqual((await visibleTips()).sort(), ["batchResults", "packResults"], "an audit clear keeps other panels' requests");
      console.log("Standalone audit download tip", theme, width, "passed; real downloads", saved.length);
    }, [["checkStandaloneAuditDownloadHelp page.close", () => page.close()]]);
  }
}

async function checkZipResponsiveness(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  try {
    await page.goto(url + "?theme=dark");
    const image = await (await page.request.get(url + "/api/sample")).body();
    const file = {name: "sample.png", mimeType: "image/png", buffer: image};
    await el("fileInput").setInputFiles(file);
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-surface="batch"]').click();
    await el("runExportPackBtn").click();
    await el("downloadPackBundleBtn").waitFor();
    await el("batchFilesInput").setInputFiles(file);
    await el("runWebBatchBtn").click();
    await el("batchResults").waitFor();
    await page.context().setOffline(true);
    await page.evaluate(() => {
      window.links = [];
      HTMLAnchorElement.prototype.click = function () { window.links.push(this.download); };
      // Pause the actual large writer at its first task boundary, independent
      // of the machine's throughput. Keep the original small API result.
      const create = batchZip.create;
      const bytes = 3 * 1024 * 1024;
      const item = {ok: true, filename: "large.png", mime_type: "image/png",
        report: {after: {bytes}}, image_base64: "AAAA".repeat(bytes / 3)};
      window.starts = 0;
      batchZip.create = (items, indices, positions, current) => {
        window.starts++;
        const clock = performance.now;
        const timer = window.setTimeout;
        let time = 0;
        performance.now = () => { time += 10; return time; };
        window.setTimeout = resolve => { window.resume = resolve; };
        try {
          return create([item], indices, positions, current);
        } finally {
          performance.now = clock;
          window.setTimeout = timer;
        }
      };
      for (const method of ["createPack", "createBundle"]) {
        const original = batchZip[method];
        batchZip[method] = (...args) => new Promise((resolve, reject) => {
          window.resume = () => resolve(original(...args));
          window.fail = reject;
        });
      }
    });
    const zip = el("downloadBatchZipBtn");
    await zip.press("Enter");
    assert.equal(await zip.getAttribute("aria-busy"), "true");
    assert.match(await el("batchZipInfo").innerText(), /Preparing ZIP/);
    await zip.press("Enter");
    assert.equal(await page.evaluate(() => window.starts), 1);
    await page.keyboard.press(browser.browserType().name() === "webkit" ? "Alt+Tab" : "Tab");
    assert.ok(await el("downloadBatchBundleBtn").evaluate(b => document.activeElement === b));
    assert.deepEqual(await page.evaluate(() => window.links), []);
    await page.evaluate(() => window.resume());
    await page.waitForFunction(() => window.links.length === 1);
    assert.equal(await zip.getAttribute("aria-busy"), null);
    const pack = el("downloadPackBundleBtn");
    await pack.press("Enter");
    await el("studioLanguageBtn").click();
    assert.match(await el("packBundleInfo").innerText(), /正在打包 ZIP/);
    await el("exportTemplateSelect").selectOption("document-pack");
    await page.evaluate(() => window.resume());
    assert.equal(await pack.count(), 0);
    const bundle = el("downloadBatchBundleBtn");
    await bundle.press("Enter");
    await page.evaluate(() => window.fail(new Error("ZIP failure")));
    assert.match(await el("batchBundleInfo").innerText(), /无法创建完整 ZIP/);
    assert.equal(await bundle.getAttribute("aria-disabled"), null);
    await bundle.press("Enter");
    await page.evaluate(() => window.resume());
    assert.deepEqual(await page.evaluate(() => window.links), ["pixelpatch-batch.zip", "pixelpatch-batch-complete.zip"]);
    await zip.press("Enter");
    await page.evaluate(() => { window.resumeOld = window.resume; });
    await el("batchFilesInput").setInputFiles({...file, name: "replacement.png"});
    assert.ok(await el("batchResults").isHidden());
    // The next run reuses the same button while the old writer is paused.
    await page.context().setOffline(false);
    await el("runWebBatchBtn").click();
    await el("batchResults").waitFor();
    await page.context().setOffline(true);
    await zip.press("Enter");
    await page.evaluate(() => window.resumeOld());
    assert.equal(await zip.getAttribute("aria-busy"), "true");
    await zip.press("Enter");
    assert.equal(await page.evaluate(() => window.starts), 3);
    assert.equal(await page.evaluate(() => window.links.length), 2);
    await page.evaluate(() => window.resume());
    await page.waitForFunction(() => window.links.length === 3);
    assert.equal(await zip.getAttribute("aria-busy"), null);
    console.log("ZIP yield, focus, duplicate suppression, invalidation and retry passed");
  } finally {
    await page.close();
  }
}

async function checkPackBundle(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  const button = el("downloadPackBundleBtn");
  const info = el("packBundleInfo");
  let requests = 0;
  page.on("request", r => { if (r.method() === "POST") requests++; });
  try {
    await page.goto(url + "?theme=dark");
    const sample = await (await page.request.get(url + "/api/sample")).body();
    const source = {name: "海".repeat(80) + "尾.png", mimeType: "image/png", buffer: sample};
    await el("fileInput").setInputFiles(source);
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-surface="batch"]').click();
    await el("exportTemplateSelect").selectOption("document-pack");
    await el("auditMaxKbInput").fill("1");
    const generate = async () => {
      const pending = page.waitForResponse("**/api/export-pack");
      await el("runExportPackBtn").click();
      const data = await (await pending).json();
      await button.waitFor();
      assert.ok(await button.isEnabled());
      return data;
    };
    const data = await generate();
    assert.ok(data.audit.failed > 0);
    const limits = await page.evaluate(data => {
      const folder = "pixelpatch-document-pack-test-1";
      const plan = () => batchZip.planPack(data, folder);
      const withoutSheet = {...data, contact_sheet_base64: null};
      const missing = {...data, variants: data.variants.slice(1)};
      const item = data.variants[0];
      const filename = item.summary.filename;
      item.summary.filename = "../escape.png";
      const unsafe = plan();
      item.summary.filename = filename;
      const cap = 64 * 1024 * 1024;
      const overhead = plan().size - item.summary.bytes;
      const resize = bytes => {
        item.summary.bytes = item.summary.report.after.bytes = bytes;
        item.image_base64 = "AAAA".repeat(Math.floor(bytes / 3)) + ["", "AA==", "AAA="][bytes % 3];
      };
      resize(cap - overhead);
      const exact = plan();
      resize(cap - overhead + 1);
      let denied = false;
      try {
        batchZip.createPack(data, folder);
      } catch {
        denied = true;
      }
      return [batchZip.planPack(withoutSheet, folder).invalid, batchZip.planPack(missing, folder).invalid,
        unsafe.invalid, exact.size, exact.oversized, plan().size, plan().oversized, denied];
    }, data);
    const cap = 64 * 1024 * 1024;
    assert.deepEqual(limits, [false, true, true, cap, false, cap + 1, true, true]);
    await page.locator('[data-pack-filter="pass"]').click();
    assert.equal(await el("packVariantList").locator("button").count(), 0);
    assert.match(await info.innerText(), /All 2 variants.*audit failures.*hidden.*Audit JSON.*Contact sheet/);
    assert.equal(await button.getAttribute("aria-describedby"), "packBundleInfo");
    await el("studioLanguageBtn").click();
    assert.match(await info.innerText(), /全部 2 个规格.*未达标.*隐藏.*审计 JSON.*联系表/);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);
    const before = requests;
    await page.context().setOffline(true);
    const download = async () => {
      const pending = page.waitForEvent("download");
      await button.press("Enter");
      const file = await pending;
      const name = file.suggestedFilename();
      assert.match(name, /-document-pack-[0-9a-f]{12}-\d+\.zip$/);
      assert.ok(Buffer.byteLength(name) <= 252);
      assert.ok((await el("toast").ariaSnapshot()).includes(name));
      return {name, path: await file.path()};
    };
    const first = await download();
    const again = await download();
    assert.equal(first.name, again.name);
    assert.deepEqual(fs.readFileSync(first.path), fs.readFileSync(again.path));
    assert.equal(requests, before);
    const expected = Object.fromEntries(data.variants.map(v => [v.summary.filename, v.image_base64]));
    expected["audit.json"] = Buffer.from(JSON.stringify(data.audit, null, 2)).toString("base64");
    expected["contact-sheet.png"] = data.contact_sheet_base64;
    execFileSync("python3", ["-c", `
import sys, json, zipfile, base64
expected = json.load(sys.stdin)
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    names = z.namelist()
    assert len(names) == len(expected)
    folders = {n.split('/')[0] for n in names}
    assert len(folders) == 1 and next(iter(folders)).startswith('pixelpatch-document-pack-')
    for n in names:
        folder, leaf = n.split('/')
        assert z.read(n) == base64.b64decode(expected[leaf])
`, first.path], {input: JSON.stringify(expected)});
    await page.evaluate(() => {
      const create = batchZip.createPack;
      batchZip.createPack = () => {
        batchZip.createPack = create;
        throw new Error("ZIP failure");
      };
    });
    await button.press("Enter");
    assert.match(await info.innerText(), /无法创建完整 ZIP/);
    assert.equal((await download()).name, first.name);
    await page.context().setOffline(false);
    await generate();
    assert.notEqual((await download()).name, first.name);
    const stale = await button.elementHandle();
    await el("exportTemplateSelect").selectOption("web-responsive");
    assert.equal(await button.count(), 0);
    assert.ok(await el("toast").isHidden());
    await stale.evaluate(b => b.click());
    assert.ok(await el("toast").isHidden());
    await page.evaluate(() => {
      const plan = batchZip.planPack;
      batchZip.planPack = (...args) => {
        batchZip.planPack = plan;
        return {...plan(...args), oversized: true};
      };
    });
    await el("runExportPackBtn").click();
    await button.waitFor();
    assert.ok(await button.isDisabled());
    assert.match(await info.innerText(), /超过 64 MiB/);
    assert.ok(await el("downloadPackAuditBtn").isEnabled());
    assert.ok(await el("downloadPackSheetBtn").isEnabled());
  } finally {
    await page.close();
  }
}

async function checkPackNotice(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-notice-"));
  const source = path.join(dir, "long-name-" + "x".repeat(70) + ".png");
  try {
    execFileSync(binary, ["sample", "--width", "320", "--height", "240", "-o", source]);
    for (const locale of ["en-US", "zh-CN"]) {
      const chinese = locale === "zh-CN";
      const page = await browser.newPage({locale, hasTouch: true, viewport: {width: 320, height: 780}});
      try {
        await page.goto(url + "?theme=" + (chinese ? "dark" : "light"));
        await page.locator("#fileInput").setInputFiles(source);
        await page.waitForSelector("#exportBtn:enabled");
        await page.locator('[data-surface="batch"]').click();
        await page.addStyleTag({content: ".toast, #packResults button { font-size: 24px }"});
        const template = page.locator("#exportTemplateSelect");
        await template.locator("option").first().waitFor({state: "attached"});
        await template.selectOption("document-pack");
        const response = page.waitForResponse("**/api/export-pack");
        await page.locator("#runExportPackBtn").click();
        const data = await (await response).json();
        const toast = page.locator("#toast");
        const check = async button => {
          const geometry = await button.evaluate(async target => {
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
            const notice = document.querySelector("#toast");
            const box = notice.getBoundingClientRect();
            const controls = [target, document.activeElement, document.querySelector(".stage-toolbar"),
              document.querySelector("#packAuditBar"), document.querySelector("#exportTemplateSummary")];
            return {
              visible: box.width > 0 && box.height > 0 && box.top >= 0 && box.bottom <= innerHeight &&
                box.left >= 0 && box.right <= innerWidth,
              overlaps: controls.filter(el => el !== document.body).some(el => {
                const rect = el.getBoundingClientRect();
                return box.left < rect.right + 4 && box.right > rect.left - 4 &&
                  box.top < rect.bottom + 4 && box.bottom > rect.top - 4;
              }),
              pointer: getComputedStyle(notice).pointerEvents,
            };
          });
          assert.deepEqual(geometry, {visible: true, overlaps: false, pointer: "none"});
        };
        const stem = path.basename(source, ".png");
        const downloads = [
          ["#downloadPackAuditBtn", stem + "-export-pack-audit.json", Buffer.from(JSON.stringify(data.audit, null, 2))],
          ["#downloadPackSheetBtn", stem + "-export-pack-sheet.png", Buffer.from(data.contact_sheet_base64, "base64")],
          ...data.variants.map((variant, i) => [
            "#packVariantList .variant-tile:nth-child(" + (i + 1) + ") button",
            variant.summary.filename, Buffer.from(variant.image_base64, "base64"),
          ]),
        ];
        for (const [selector, filename, bytes] of downloads) {
          const button = page.locator(selector);
          await button.evaluate(el => el.scrollIntoView({block: "end"}));
          const pending = page.waitForEvent("download");
          if (chinese) {
            await page.locator("[data-pack-filter=all]").focus();
            const box = await button.boundingBox();
            await page.touchscreen.tap(box.x + box.width - 3, box.y + box.height - 3);
          } else {
            await button.press("Enter");
            assert.ok(await button.evaluate(el => el === document.activeElement));
          }
          const file = await pending;
          assert.equal(file.suggestedFilename(), filename);
          assert.ok((await toast.ariaSnapshot()).includes(filename));
          assert.equal(await toast.locator(".compact-toast").innerText(), chinese ? "已请求下载" : "Download requested");
          await check(button);
          if (!chinese && selector === "#downloadPackAuditBtn") {
            const modifier = browser.browserType().name() === "webkit" ? "Alt+" : "";
            await page.keyboard.press(modifier + "Shift+Tab");
            assert.equal(await page.evaluate(() => document.activeElement.dataset.packFilter), "pass");
            await check(button);
          }
          if (selector !== downloads.at(-1)[0]) await page.locator("[data-pack-filter=all]").focus();
          const scroll = await page.locator("#packAuditBar").evaluate(el => {
            el.scrollIntoView({block: "end"});
            return scrollY;
          });
          await check(button);
          assert.equal(await page.evaluate(() => scrollY), scroll);
          await page.setViewportSize({width: 390, height: 650});
          await check(button);
          await page.setViewportSize({width: 320, height: 780});
          assert.deepEqual(fs.readFileSync(await file.path()), bytes);
        }
        if (!chinese) {
          // Tap the unfocused controls after scrolling the second variant out of view.
          await page.locator("#packAuditBar").evaluate(el => el.scrollIntoView({block: "end"}));
          await check(page.locator(downloads.at(-1)[0]));
          for (const [selector, filename, bytes] of downloads.slice(0, 2)) {
            const button = page.locator(selector);
            const box = await button.boundingBox();
            const scroll = await page.evaluate(() => scrollY);
            const pending = page.waitForEvent("download");
            await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
            const file = await pending;
            assert.equal(file.suggestedFilename(), filename);
            assert.deepEqual(fs.readFileSync(await file.path()), bytes);
            assert.equal(await page.evaluate(() => scrollY), scroll);
            await check(button);
          }
        }
        if (!chinese) {
          await page.locator('[data-surface="single"]').click();
          assert.ok(await toast.isHidden());
          await page.locator('[data-surface="batch"]').click();
          assert.ok(await page.locator("#packResults").isVisible());
          await page.locator("#downloadPackAuditBtn").press("Enter");
          assert.ok(await toast.isVisible());
        }
        await template.selectOption("social-pack");
        assert.ok(await toast.isHidden());
        assert.equal(await toast.textContent(), "");
      } finally {
        await page.close();
      }
    }
  } finally {
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkPackValidity(browser, url, binary) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 780}});
  const el = id => page.locator("#" + id);
  const surface = name => page.locator('[data-surface="' + name + '"]').click();
  const run = el("runExportPackBtn");
  const results = el("packResults");
  const editor = el("recipeJsonArea");
  const template = el("exportTemplateSelect");
  const policy = el("auditProfileSelect");
  const banner = el("errorBannerText");
  const endpoint = "**/api/export-pack";
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-pack-"));
  const source = path.join(dir, "sample.png");
  const draft = '  {"version":1,"operations":[{"op":"grayscale"}]}\n  ';
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  let requests = 0;
  page.on("request", req => { if (req.url().endsWith("/api/export-pack")) requests++; });
  const generate = async () => {
    const response = page.waitForResponse(endpoint);
    await run.click();
    const data = await (await response).json();
    await results.waitFor();
    await page.waitForSelector("#runExportPackBtn:enabled");
    assert.equal(await el("packSheetImg").getAttribute("src"), "data:image/png;base64," + data.contact_sheet_base64);
    assert.equal(await el("packVariantList").locator("button").count(), data.variants.length);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    return data;
  };
  const retain = () => page.evaluate(() => {
    window.oldPackButtons = [...document.querySelectorAll("#packVariantList button, #downloadPackSheetBtn, #downloadPackAuditBtn, #downloadPackBundleBtn")];
    if (!window.oldPackButtons.length) throw new Error("Missing download controls");
  });
  const stale = async () => {
    assert.ok(await results.isHidden());
    assert.equal(await el("packSheetImg").getAttribute("src"), null);
    assert.equal(await el("packMetaText").textContent(), "");
    assert.equal(await page.locator("#packVariantList button, #downloadPackSheetBtn, #downloadPackAuditBtn").count(), 0);
    await page.evaluate(() => window.oldPackButtons.forEach(button => button.click()));
    assert.equal(await page.evaluate(() => window.packDownloads), 0);
  };
  try {
    execFileSync(binary, ["sample", "--width", "320", "--height", "240", "-o", source]);
    await page.goto(url + "?theme=light");
    await el("fileInput").setInputFiles(source);
    await page.waitForSelector("#exportBtn:enabled");
    await surface("batch");
    await template.locator("option").first().waitFor({state: "attached"});
    await template.selectOption("web-responsive");
    await page.evaluate(() => {
      window.packDownloads = 0;
      const click = HTMLAnchorElement.prototype.click;
      HTMLAnchorElement.prototype.click = function () {
        if (this.download) window.packDownloads++;
        return click.call(this);
      };
    });
    const original = await generate();
    await retain();
    await surface("single");
    await page.locator('[data-tab="history"]').click();
    await editor.fill(draft);
    await surface("batch");
    assert.ok(await results.isVisible());
    assert.equal(requests, 1);
    const regenerated = await generate();
    assert.equal(regenerated.contact_sheet_base64, original.contact_sheet_base64);
    assert.deepEqual(regenerated.audit, original.audit);
    assert.equal(await editor.inputValue(), draft);
    await page.evaluate(() => window.oldPackButtons.forEach(button => button.click()));
    assert.equal(await page.evaluate(() => window.packDownloads), 0);
    await template.selectOption("ecommerce-pack");
    await stale();
    const color = await generate();
    await retain();
    await surface("single");
    await el("applyJsonBtn").click();
    await page.waitForFunction(() => document.querySelectorAll(".history-entry").length === 2);
    await surface("batch");
    await stale();
    const mono = await generate();
    assert.notEqual(mono.contact_sheet_base64, color.contact_sheet_base64);
    for (const [id, expected] of [["undoBtn", color], ["redoBtn", mono]]) {
      await retain();
      await el(id).click();
      await stale();
      assert.equal((await generate()).contact_sheet_base64, expected.contact_sheet_base64);
    }
    await retain();
    await el("auditMaxKbInput").fill("100");
    await stale();
    assert.equal((await generate()).audit.policy.max_bytes, 102400);
    assert.match(await el("packMetaText").innerText(), /Balanced Review.*100 KB/);
    await retain();
    await policy.selectOption("strict");
    await stale();
    await template.selectOption("document-pack");
    const strict = await generate();
    assert.match(await el("packMetaText").innerText(), /Strict Zero-Upscale.*100 KB/);
    await el("studioLanguageBtn").click();
    assert.match(await el("packMetaText").innerText(), /策略：严格禁止放大.*100 KB/);
    await el("studioLanguageBtn").click();
    assert.ok(await results.isVisible());

    // Simulate a transport that delivers an already buffered response despite abort.
    const hold = async status => {
      await page.evaluate(status => {
        window.releasePack = null;
        window.packDelivered = false;
        const request = window.fetch;
        window.fetch = async (url, options) => {
          if (url !== "/api/export-pack") return request(url, options);
          window.fetch = request;
          const response = await request(url, {...options, signal: null});
          const body = await response.text();
          await new Promise(resolve => { window.releasePack = resolve; });
          const held = new Response(body, {status});
          held.json = async () => {
            setTimeout(() => { window.packDelivered = true; }, 0);
            return JSON.parse(body);
          };
          return held;
        };
      }, status);
      await run.click();
      await page.waitForFunction(() => !!window.releasePack);
    };
    const release = async () => {
      await page.evaluate(() => window.releasePack());
      await page.waitForFunction(() => window.packDelivered);
    };
    await retain();
    await hold(200);
    await stale();
    assert.ok(await run.isDisabled());
    await policy.selectOption("balanced");
    await policy.selectOption("strict");
    assert.ok(await run.isEnabled());
    await generate();
    const meta = await el("packMetaText").innerText();
    await release();
    assert.equal(await el("packMetaText").innerText(), meta);
    assert.ok(await el("errorBanner").isHidden());

    await retain();
    await hold(500);
    await template.selectOption("web-responsive");
    await template.selectOption("document-pack");
    await generate();
    await release();
    assert.ok(await el("errorBanner").isHidden());
    assert.ok(await results.isVisible());

    for (const status of [413, 500, 200, 0]) {
      await retain();
      const count = requests;
      if (status === 200) {
        await page.evaluate(() => {
          const request = window.fetch;
          window.fetch = async (url, options) => {
            if (url !== "/api/export-pack") return request(url, options);
            window.fetch = request;
            const response = await request(url, options);
            response.json = async () => { throw new TypeError("Load failed"); };
            return response;
          };
        });
      } else {
        await page.route(endpoint, route => status
          ? route.fulfill({status, json: {error: "Controlled HTTP failure"}})
          : route.abort("connectionrefused"), {times: 1});
      }
      await run.click();
      await el("errorBanner").waitFor();
      await stale();
      assert.equal(requests, count + 1);
      const error = await banner.innerText();
      assert.match(error, /Keep this page open.*Retry Generate & Audit/);
      assert.doesNotMatch(error, /reload/);
      if (status === 0) assert.match(error, /same address/);
      else {
        assert.doesNotMatch(error, /Restart/);
        assert.ok(error.includes(status === 200 ? "interrupted" : "HTTP " + status));
      }
      await el("studioLanguageBtn").click();
      assert.match(await banner.innerText(), /保留本页.*生成并审计/);
      assert.doesNotMatch(await banner.innerText(), /刷新/);
      await el("studioLanguageBtn").click();
      const retry = await generate();
      assert.equal(retry.contact_sheet_base64, strict.contact_sheet_base64);
      assert.deepEqual(retry.audit, strict.audit);
      assert.ok(await el("errorBanner").isHidden());
      assert.equal(requests, count + 2);
    }
    await retain();
    await el("fileInput").setInputFiles(source);
    await stale();
    assert.deepEqual(errors, []);
    console.log("Export pack validity passed", requests);
  } finally {
    await page.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkBatchDownloadNames(browser, url) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-names-"));
  const stem = middle => "海".repeat(39) + middle + "潮".repeat(39) + "尾";
  const digests = new Map();
  try {
    for (const format of ["png", "jpeg", "webp"]) {
      const chinese = format !== "jpeg";
      const page = await browser.newPage({
        locale: chinese ? "zh-CN" : "en-US", hasTouch: true,
        viewport: {width: chinese ? 320 : 390, height: 844},
      });
      try {
        // Firefox can navigate to the downloaded WebP without a download
        // event. Read the requested blob before the app revokes its URL.
        const firefoxWebp = format === "webp" && browser.browserType().name() === "firefox";
        await page.addInitScript(intercept => {
          window.links = [];
          document.addEventListener("click", event => {
            if (!event.target.download) return;
            window.links.push(event.target.download);
            if (intercept) {
              event.preventDefault();
              window.downloadBytes = fetch(event.target.href).then(response => response.arrayBuffer())
                .then(bytes => Array.from(new Uint8Array(bytes)));
            }
          }, true);
        }, firefoxWebp);
        await page.goto(url + (chinese ? "?theme=dark" : "?theme=light"));
        await page.locator("#exportFormat").selectOption(format);
        await page.locator('[data-surface="batch"]').click();
        const picker = page.locator("#batchFilesInput");
        const buttons = page.locator("#batchItemList button");
        const toast = page.locator("#toast");
        const ext = format === "jpeg" ? "jpg" : format;
        const inputs = await page.evaluate(() => ["red", "blue"].map(color => {
          const canvas = document.createElement("canvas");
          canvas.width = canvas.height = 32;
          const ctx = canvas.getContext("2d");
          ctx.fillStyle = color;
          ctx.fillRect(0, 0, 32, 32);
          return canvas.toDataURL().split(",")[1];
        }));
        const files = ["甲", "乙"].map((letter, i) => ({
          name: stem(letter) + ".png", mimeType: "image/png", buffer: Buffer.from(inputs[i], "base64"),
        }));
        const submit = async selection => {
          if (selection) await picker.setInputFiles(selection);
          assert.ok(await toast.isHidden());
          const response = page.waitForResponse("**/api/batch");
          await page.locator("#runWebBatchBtn").tap();
          const {items} = await (await response).json();
          await page.locator("#batchResults").waitFor();
          return items;
        };
        const download = async (index, item) => {
          const pending = firefoxWebp ? null : page.waitForEvent("download");
          const count = await page.evaluate(() => window.links.length);
          await buttons.nth(index).tap();
          const file = pending && await pending;
          await page.waitForFunction(before => window.links.length === before + 1, count);
          const name = await page.evaluate(() => window.links.at(-1));
          if (file) assert.equal(file.suggestedFilename().normalize("NFC"), name.normalize("NFC"));
          const bytes = file ? fs.readFileSync(await file.path()) : Buffer.from(await page.evaluate(() => window.downloadBytes));
          assert.deepEqual(bytes, Buffer.from(item.image_base64, "base64"));
          assert.ok((await toast.ariaSnapshot()).includes(name));
          assert.ok(Buffer.byteLength(name) <= (format === "webp" ? 250 : 252));
          assert.ok(name.endsWith("-pixelpatch." + ext));
          return {name, bytes};
        };
        const singles = [];
        for (const input of files) {
          const [item] = await submit([input]);
          assert.equal(item.output_filename, "image-pixelpatch." + ext);
          const result = await download(0, item);
          assert.match(result.name, /^海+…[0-9a-f]{16}…潮+尾-pixelpatch\./);
          const digest = result.name.split("…")[1];
          if (digests.has(input.name)) assert.equal(digest, digests.get(input.name));
          digests.set(input.name, digest);
          singles.push(result);
        }
        assert.notEqual(singles[0].name, singles[1].name);
        assert.notDeepEqual(singles[0].bytes, singles[1].bytes);
        for (const order of [singles, [...singles].reverse()]) {
          const folder = fs.mkdtempSync(path.join(dir, "pair-"));
          for (const file of order) fs.writeFileSync(path.join(folder, file.name), file.bytes, {flag: "wx"});
          for (const file of order) assert.deepEqual(fs.readFileSync(path.join(folder, file.name)), file.bytes);
        }
        const old = await buttons.first().elementHandle();
        const mixed = {...files[0], name: "独立 A.01 (收).png"};
        const items = await submit([files[0], {...files[0], buffer: Buffer.from("bad")}, files[1], mixed]);
        assert.equal(items[1].ok, false);
        assert.equal(await buttons.count(), 3);
        await old.evaluate(button => button.click());
        assert.equal(await page.evaluate(() => window.links.length), 2);
        assert.ok(await toast.isHidden());
        for (const [i, index] of [0, 2].entries()) {
          const result = await download(i, items[index]);
          assert.ok(result.name.startsWith(`#${index + 1}-海`));
          assert.equal(result.name.split("…")[1], singles[i].name.split("…")[1]);
          assert.deepEqual(result.bytes, singles[i].bytes);
        }
        assert.equal((await download(2, items[3])).name, "独立 A.01 (收)-pixelpatch." + ext);
        if (format === "png") {
          // The two spellings have different ASCII keys. Count their NFC
          // equivalents before the first run, including the waiting file.
          const first = {...files[0], name: "海".repeat(39) + "CAFÉ" + "潮".repeat(39) + "尾.png"};
          const last = {...files[1], name: first.name.toLowerCase().normalize("NFD")};
          const middle = Array.from({length: 23}, (_, i) => ({...files[0], name: `item-${i}.png`}));
          const front = await submit([first, ...middle, last]);
          assert.equal(front.length, 24);
          const a = await download(0, front[0]);
          assert.match(a.name, /^#1-海/);
          const stale = await buttons.first().elementHandle();
          await page.locator("#batchQueueInfo .queue-advance").tap();
          assert.ok(await toast.isHidden());
          const tail = await submit();
          assert.equal(tail.length, 1);
          const b = await download(0, tail[0]);
          assert.match(b.name, /^#25-海/);
          assert.equal(a.name.split("…")[1], b.name.split("…")[1]);
          assert.notDeepEqual(a.bytes, b.bytes);
          await stale.evaluate(button => button.click());
          assert.equal(await page.evaluate(() => window.links.length), 7);
          assert.ok((await toast.ariaSnapshot()).includes(b.name));
        }
      } finally {
        await page.close();
      }
    }
    console.log("Batch Unicode names, independent selections, stale buttons and output formats passed");
  } finally {
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkNumberedBatchDownloads(browser, url) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-numbered-"));
  const page = await browser.newPage({locale: "en-US", viewport: {width: 390, height: 844}});
  try {
    await page.goto(url + "?theme=dark");
    await page.locator("#exportFormat").selectOption("png");
    await page.locator('[data-surface="batch"]').click();
    const names = ["same.png", "same.jpg", "#1-same.png", "#3-#1-same.png", "#4-#3-#1-SAME.png", "#15-same.png"];
    const inputs = await page.evaluate(names => names.map((name, i) => {
      const canvas = document.createElement("canvas");
      canvas.width = 32 + i;
      canvas.height = 24;
      const ctx = canvas.getContext("2d");
      ctx.fillStyle = ["red", "blue", "green", "orange", "pink", "cyan"][i];
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      const mimeType = name.endsWith(".jpg") ? "image/jpeg" : "image/png";
      return {name, mimeType, bytes: canvas.toDataURL(mimeType).split(",")[1]};
    }), names);
    const files = inputs.map(({name, mimeType, bytes}) => ({name, mimeType, buffer: Buffer.from(bytes, "base64")}));
    const submit = async selection => {
      if (selection) await page.locator("#batchFilesInput").setInputFiles(selection);
      const response = page.waitForResponse("**/api/batch");
      await page.locator("#runWebBatchBtn").click();
      const {items} = await (await response).json();
      await page.locator("#batchResults").waitFor();
      return items;
    };
    const download = async (items, index, stem) => {
      const pending = page.waitForEvent("download");
      await page.locator("#batchItemList button").nth(index).click();
      const file = await pending;
      const name = file.suggestedFilename();
      assert.equal(name, stem + "-pixelpatch.png");
      assert.ok((await page.locator("#toast").ariaSnapshot()).includes(name));
      const bytes = fs.readFileSync(await file.path());
      assert.deepEqual(bytes, Buffer.from(items[index].image_base64, "base64"));
      return {name, bytes};
    };
    const checkWrites = downloads => {
      for (const order of [downloads, [...downloads].reverse()]) {
        const folder = fs.mkdtempSync(path.join(dir, "order-"));
        for (const {name, bytes} of order) fs.writeFileSync(path.join(folder, name), bytes, {flag: "wx"});
        for (const {name, bytes} of order) assert.deepEqual(fs.readFileSync(path.join(folder, name)), bytes);
      }
    };
    const same = await submit(files);
    assert.deepEqual(same.slice(0, 3).map(item => item.output_filename),
      ["same-pixelpatch.png", "same-pixelpatch.png", "1-same-pixelpatch.png"]);
    const expected = ["#1-same", "#2-same", "#3-#1-same", "#4-#3-#1-same", "#5-#4-#3-#1-SAME", "#15-same"];
    const downloads = [];
    for (const [index, stem] of expected.entries()) downloads.push(await download(same, index, stem));
    checkWrites(downloads);

    const waiting = {...files[2], name: "#1-SAME.png"};
    const fillers = Array.from({length: 22}, (_, i) => ({...files[0], name: `fill-${i}.png`}));
    // Hold the initial task, not the server response. A completed result
    // must not download with provisional names or replay a blocked click.
    await page.evaluate(() => {
      const schedule = window.setTimeout;
      window.heldPlans = [];
      window.downloads = 0;
      document.addEventListener("click", event => {
        if (event.target.download) window.downloads++;
      }, true);
      window.setTimeout = (callback, delay, ...args) => {
        if (delay === 0 && window.heldPlans) return window.heldPlans.push(callback);
        return schedule(callback, delay, ...args);
      };
    });
    await page.locator("#batchFilesInput").setInputFiles([...fillers, ...files]);
    const front = await submit([files[0], files[1], ...fillers, waiting]);
    assert.equal(front.length, 24);
    const button = page.locator("#batchItemList button").first();
    assert.ok(await button.isDisabled());
    assert.match(await button.innerText(), /Preparing/);
    await button.evaluate(el => el.click());
    await page.evaluate(() => {
      const callbacks = window.heldPlans;
      window.heldPlans = null;
      window.releasePlan = callbacks[1];
      callbacks[0]();
    });
    assert.ok(await button.isDisabled());
    assert.equal(await page.evaluate(() => window.downloads), 0);
    await page.evaluate(() => window.releasePlan());
    await button.waitFor();
    await page.waitForFunction(() => !document.querySelector("#batchItemList button").disabled);
    assert.equal(await page.evaluate(() => window.downloads), 0);
    const first = await download(front, 0, "#1-same");
    await page.locator("#batchQueueInfo .queue-advance").click();
    const tail = await submit();
    assert.equal(tail.length, 1);
    const last = await download(tail, 0, "#25-#1-SAME");
    checkWrites([first, last]);
    assert.notDeepEqual(first.bytes, last.bytes);
    const fresh = await submit([waiting]);
    await download(fresh, 0, "#1-SAME");
    console.log("Numbered batch download collisions, continuation and reselection passed");
  } finally {
    await page.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkBatchRetry(browser, url) {
  const page = await browser.newPage({locale: "en-US", hasTouch: true, viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  const queue = el("batchQueueInfo");
  const run = el("runWebBatchBtn");
  const failures = queue.locator(".queue-failures");
  const row = position => queue.locator("li").nth((position - 1) % 24);
  const requests = [];
  page.on("request", request => {
    if (request.url().endsWith("/api/batch")) requests.push(request);
  });
  try {
    const image = async width => {
      const data = await page.evaluate(width => {
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = 80;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = width === 96 ? "red" : "blue";
        ctx.fillRect(0, 0, width, 80);
        return canvas.toDataURL().split(",")[1];
      }, width);
      return {name: "same.png", mimeType: "image/png", buffer: Buffer.from(data, "base64")};
    };
    const good = await image(96);
    const small = await image(80);
    const bad = {...good, buffer: Buffer.from("bad")};
    const surface = name => page.locator('[data-surface="' + name + '"]').click();
    const apply = async width => {
      await surface("single");
      await page.locator('[data-tab="history"]').click();
      await el("recipeJsonArea").fill(JSON.stringify({version: 1, strip_metadata: true,
        operations: [{op: "crop", x: 8, y: 8, width, height: 64}]}));
      await el("applyJsonBtn").click();
      await page.waitForFunction(w => document.querySelector("#metricDims").innerText.includes(w + "×64"), width);
      await surface("batch");
    };
    const submit = async count => {
      const before = requests.length;
      const response = page.waitForResponse("**/api/batch");
      await run.press("Enter");
      const data = await (await response).json();
      await el("batchResults").waitFor();
      assert.equal(requests.length, before + 1);
      assert.equal(data.items.length, count);
      return data;
    };
    const download = async (button, name) => {
      const event = page.waitForEvent("download");
      await button.click();
      const file = await event;
      assert.equal(file.suggestedFilename(), name);
      return fs.readFileSync(await file.path());
    };
    await page.goto(url + "?theme=dark");
    await el("fileInput").setInputFiles(good);
    await el("exportBtn").waitFor();
    await page.waitForSelector("#exportBtn:enabled");
    await el("exportFormat").selectOption("png");
    await apply(88);
    await el("auditProfileSelect").selectOption("strict");
    await el("batchFilesInput").setInputFiles([good, small, bad, ...Array(22).fill(good)]);
    const first = await submit(24);
    assert.equal(first.failed, 2);
    assert.equal(first.items[0].ok, true);
    assert.equal(first.audit.items[0].status, "fail");
    await queue.locator(".queue-advance").click();
    await submit(1);
    await download(el("downloadBatchZipBtn"), "pixelpatch-batch-run-2.zip");
    await failures.tap();
    assert.match(await row(2).innerText(), /Processing failed.*crop/is);
    assert.equal(await row(1).locator(".queue-retry").count(), 0);
    assert.equal(await row(2).locator(".queue-retry").count(), 1);
    const old = await el("downloadBatchZipBtn").elementHandle();
    await row(2).locator(".queue-retry").press("Enter");
    assert.equal(requests.length, 2);
    assert.ok(await el("batchResults").isHidden());
    assert.ok(await run.evaluate(button => button === document.activeElement));
    await old.evaluate(button => button.click());
    assert.ok(await el("toast").isHidden());
    await page.context().setOffline(true);
    await run.click();
    await el("batchSummary").locator(".batch-warning").waitFor();
    await page.context().setOffline(false);
    const retryResult = await submit(1);
    assert.equal(retryResult.failed, 1);
    await page.context().setOffline(true);
    try {
      await run.press("Enter");
      await el("batchSummary").locator(".batch-warning").waitFor();
      assert.deepEqual(JSON.parse(await download(el("downloadBatchAuditBtn"), "pixelpatch-batch-audit-run-3.json")), retryResult.audit);
    } finally {
      await page.context().setOffline(false);
    }
    await apply(72);
    const corrected = await submit(1);
    assert.equal(corrected.items[0].report.after.width, 72);
    assert.match(await el("batchItemList").innerText(), /^#2 /);
    assert.deepEqual(await download(el("batchItemList").locator("button"), "#2-same-pixelpatch.png"),
      Buffer.from(corrected.items[0].image_base64, "base64"));
    const report = await download(el("downloadBatchAuditBtn"), "pixelpatch-batch-audit-run-4.json");
    assert.deepEqual(JSON.parse(report), corrected.audit);
    await failures.tap();
    assert.match(await row(3).innerText(), /Processing failed/);
    assert.equal(await row(2).locator(".queue-retry").count(), 0);
    await row(3).locator(".queue-retry").tap();
    assert.equal((await submit(1)).failed, 1);
    assert.ok(await el("downloadBatchZipBtn").isDisabled());
    await failures.tap();
    assert.match(await row(3).innerText(), /Processing failed|In results/);
    await surface("single");
    const draft = '{"unfinished": ';
    await el("recipeJsonArea").fill(draft);
    await el("fileInput").setInputFiles(await image(72));
    await el("errorBanner").waitFor();
    await surface("batch");
    const before = requests.length;
    await run.press("Enter");
    await el("cropExportDialog").waitFor();
    assert.match(await el("cropExportFilename").innerText(), /1 files/);
    await page.keyboard.press("Escape");
    assert.equal(requests.length, before);
    assert.equal(await el("recipeJsonArea").inputValue(), draft);
    assert.ok(await failures.isVisible());
    await el("batchFilesInput").setInputFiles([good]);
    assert.ok(await failures.isHidden());
    assert.ok(await el("batchResults").isHidden());
    await apply(60);
    await el("batchFilesInput").setInputFiles([bad]);
    assert.equal((await submit(1)).failed, 1);
    await failures.tap();
    const count = requests.length;
    await row(1).locator(".queue-retry").tap();
    assert.ok(await el("batchResults").isHidden());
    assert.equal(requests.length, count);
    const retry = await submit(1);
    assert.equal(retry.failed, 1);
    assert.deepEqual(JSON.parse(await download(el("downloadBatchAuditBtn"), "pixelpatch-batch-audit-run-2.json")), retry.audit);
    console.log("Batch failed-item retries, isolation and delivery names passed");
  } finally {
    await page.close();
  }
}

async function checkQueueDownloadLifecycle(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 760, height: 600}});
  const el = id => page.locator("#" + id);
  try {
    await page.addInitScript(() => {
      window.__queueBindingRemovals = [];
      window.__queueActivityReads = [];
      window.__queueCleared = false;
      const remove = EventTarget.prototype.removeEventListener;
      EventTarget.prototype.removeEventListener = function (type, listener, options) {
        if (type === "click" && /^downloadBatch(?:Zip|Bundle|Audit|Sheet)Btn$/.test(this.id)) {
          window.__queueBindingRemovals.push(this.id);
        }
        return remove.call(this, type, listener, options);
      };
      const json = Response.prototype.json;
      Response.prototype.json = async function () {
        const value = await json.call(this);
        if (!this.url.endsWith("/api/batch")) return value;
        const audit = value.audit;
        value.audit = new Proxy(audit, {
          get(target, key, receiver) {
            if (window.__queueCleared) window.__queueActivityReads.push(String(key));
            return Reflect.get(target, key, receiver);
          },
        });
        return value;
      };
      const click = HTMLAnchorElement.prototype.click;
      HTMLAnchorElement.prototype.click = function () {
        window.__queueDownloads = (window.__queueDownloads || 0) + 1;
        return click.call(this);
      };
    });
    await page.goto(url + "?theme=dark");
    const image = await (await page.request.get(url + "/api/sample")).body();
    const file = {name: "lifecycle.png", mimeType: "image/png", buffer: image};
    await el("fileInput").setInputFiles(file);
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-surface="batch"]').click();
    await el("batchFilesInput").setInputFiles(file);
    await el("runWebBatchBtn").click();
    await el("batchResults").waitFor();
    const stale = await el("downloadBatchBundleBtn").elementHandle();
    await el("batchFilesInput").setInputFiles({...file, name: "replacement.png"});
    await page.waitForFunction(() => document.querySelector("#batchResults").classList.contains("hidden"));
    await page.evaluate(() => { window.__queueCleared = true; });
    await el("studioLanguageBtn").click();
    assert.deepEqual(await page.evaluate(() => window.__queueActivityReads), [], "cleared activity must not read old audit payload");
    const removals = await page.evaluate(() => [...new Set(window.__queueBindingRemovals)]);
    assert.deepEqual(removals.sort(), ["downloadBatchAuditBtn", "downloadBatchBundleBtn", "downloadBatchSheetBtn", "downloadBatchZipBtn"].sort());
    await stale.evaluate(button => button.click());
    assert.equal(await page.evaluate(() => window.__queueDownloads || 0), 0, "stale detached button must remain inert");
    await el("runWebBatchBtn").click();
    await el("batchResults").waitFor();
    assert.equal(await el("downloadBatchBundleBtn").isEnabled(), true, "new result must rebind downloads");
    console.log("Queue download lifecycle, scalar activity logs and stale invalidation passed");
  } finally {
    await page.close();
  }
}

async function checkAsyncBase64Lifecycle(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  const links = () => page.evaluate(() => window.links.slice());
  const toast = () => el("toast").evaluate(node => node.classList.contains("hidden") ? "" : node.textContent);
  const idle = () => page.waitForFunction(() => !document.querySelector("#batchResults [aria-busy]"), null, {timeout: 20000});
  // Two task turns past the last observed decode slice, so a late copy would have shown up.
  const settle = () => page.evaluate(() => new Promise(resolve => setTimeout(() => setTimeout(resolve, 50), 50)));
  try {
    await page.goto(url);
    await page.locator('[data-surface="batch"]').click();
    const noise = seed => page.evaluate(seed => {
      const c = document.createElement("canvas"); c.width = 900; c.height = 800;
      const g = c.getContext("2d"), data = g.createImageData(900, 800); let x = seed;
      for (let i = 0; i < data.data.length; i++) { x = Math.imul(1664525, x) + 1013904223 >>> 0; data.data[i] = i % 4 === 3 ? 255 : x >>> 24; }
      g.putImageData(data, 0, 0); return c.toDataURL().split(",")[1];
    }, seed);
    const files = [{name: "seed.png", mimeType: "image/png", buffer: Buffer.from(await noise(9), "base64")},
      {name: "other.png", mimeType: "image/png", buffer: Buffer.from(await noise(11), "base64")}];
    await el("batchFilesInput").setInputFiles(files);
    const response = page.waitForResponse("**/api/batch");
    await el("runWebBatchBtn").click();
    const items = (await (await response).json()).items;
    assert.ok(items.every(item => item.image_base64.length > 2 * 1024 * 1024), "both items must take the async path");
    await el("batchResults").waitFor();
    await page.waitForFunction(() => document.querySelectorAll("#batchItemList button:enabled").length === 2);
    await page.context().setOffline(true);
    await page.evaluate(() => {
      window._atob = window.atob; window.links = [];
      HTMLAnchorElement.prototype.click = function () { window.links.push(this.download); };
    });

    // Two clicks in one task, a language redraw, then the redrawn button for the same item.
    const state = await page.evaluate(() => {
      const old = document.querySelector("#batchItemList button");
      old.click(); old.click();
      const oldBusy = old.getAttribute("aria-busy");
      document.querySelector("#studioLanguageBtn").click();
      const redrawn = document.querySelector("#batchItemList button");
      const adopted = redrawn.getAttribute("aria-busy");
      redrawn.click();
      return {oldBusy, replaced: !old.isConnected && redrawn !== old, adopted, busy: redrawn.getAttribute("aria-busy"),
        lang: document.documentElement.lang, links: window.links.length};
    });
    assert.deepEqual(state, {oldBusy: "true", replaced: true, adopted: "true", busy: "true", lang: "zh-CN", links: 0});
    await idle();
    await settle();
    assert.deepEqual(await links(), ["seed-pixelpatch.png"], "one item, redrawn mid-decode, must request exactly one download");
    assert.match(await toast(), /已请求下载 seed-pixelpatch\.png/);

    // Different items decode independently and neither blocks the other.
    // Read busy in the same task as the clicks; a fast engine can finish both decodes before a second evaluate.
    const busy = await page.evaluate(() => {
      const buttons = [...document.querySelectorAll("#batchItemList button")];
      buttons[1].click(); buttons[0].click();
      return buttons.map(button => button.getAttribute("aria-busy"));
    });
    assert.deepEqual(busy, ["true", "true"]);
    await idle();
    await settle();
    assert.deepEqual((await links()).slice(1).sort(), ["other-pixelpatch.png", "seed-pixelpatch.png"]);

    // A real decode failure reports in the current language, clears busy and allows a retry.
    await page.evaluate(() => { window.atob = () => { throw new Error("injected decode failure"); }; });
    const item = el("batchItemList").locator("button").first();
    await item.click();
    await idle();
    await settle();
    assert.equal((await links()).length, 3, "a failed decode must not request a download");
    assert.equal(await item.getAttribute("aria-busy"), null);
    assert.match(await toast(), /^下载失败，请重试。/);
    await el("studioLanguageBtn").click();
    assert.match(await toast(), /^Download failed\. Try again\./, "failure notice must follow the language switch");
    await page.evaluate(() => { window.atob = window._atob; });
    await el("batchItemList").locator("button").first().click();
    await idle();
    await settle();
    assert.deepEqual((await links()).slice(3), ["seed-pixelpatch.png"], "retry after failure must request exactly one download");
    assert.match(await toast(), /Download requested for seed-pixelpatch\.png/);

    // Reject before the pending decode gets its next timer turn. A restored
    // result is downloadable, but must not revive the old click or busy state.
    await page.evaluate(() => {
      const fetch = window.fetch;
      window.fetch = async () => {
        window.fetch = fetch;
        throw new TypeError("Failed to fetch");
      };
      const old = document.querySelector("#batchItemList button");
      old.click();
      document.querySelector("#runWebBatchBtn").click();
    });
    await el("batchSummary").locator(".batch-warning").waitFor();
    await el("batchResults").waitFor();
    await settle();
    assert.equal((await links()).length, 4, "recovery must not finish the old decode");
    assert.equal(await item.getAttribute("aria-busy"), null);
    await item.click();
    await idle();
    await settle();
    assert.deepEqual((await links()).slice(4), ["seed-pixelpatch.png"]);

    // A result that expires mid-decode cancels quietly: no download and no failure notice.
    const expired = await page.evaluate(() => {
      const button = document.querySelector("#batchItemList button");
      button.click();
      const busy = button.getAttribute("aria-busy");
      window.__toastsAfterExpiry = [];
      new MutationObserver(() => window.__toastsAfterExpiry.push(document.querySelector("#toast").textContent))
        .observe(document.querySelector("#toast"), {childList: true, characterData: true, subtree: true});
      // Replace the selection in the same task so the decode cannot finish first.
      const input = document.querySelector("#batchFilesInput"), transfer = new DataTransfer();
      transfer.items.add(new File([new Uint8Array(8)], "replacement.png", {type: "image/png"}));
      input.files = transfer.files;
      input.dispatchEvent(new Event("change", {bubbles: true}));
      return {busy, hidden: document.querySelector("#batchResults").classList.contains("hidden")};
    });
    assert.deepEqual(expired, {busy: "true", hidden: true});
    await page.waitForTimeout(1500);
    assert.equal((await links()).length, 5, "an expired decode must not request a download");
    assert.ok(!(await page.evaluate(() => window.__toastsAfterExpiry)).some(text => /failed|失败/i.test(text)),
      "an expired decode must not report a failure");
    assert.ok(!/failed|失败/i.test(await toast()));
    console.log("Async Base64 lifecycle, language redraw, independent items, expiry, retry and failure recovery passed");
  } finally { await page.close(); }
}

async function batchBundleEntries(file) {
  return JSON.parse(execFileSync("python3", ["-c", `
import hashlib,json,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    print(json.dumps([[item.filename, hashlib.sha256(z.read(item)).hexdigest()] for item in z.infolist()]))
`, await file.path()]));
}

async function checkBatchFormatReturn(browser, url) {
  // Losing the preview connection must not require a second batch just to
  // download an already completed result. Only an untouched queue can return.
  for (const scenario of ["reselect", "advance", "submit", "restore"]) {
    const page = await browser.newPage({
      locale: "zh-CN", viewport: {width: 320, height: 844}, hasTouch: true,
    });
    const el = id => page.locator("#" + id);
    const format = el("exportFormat");
    const bundle = el("downloadBatchBundleBtn");
    const results = el("batchResults");
    let batches = 0;
    page.on("request", r => { if (r.url().endsWith("/api/batch")) batches++; });
    try {
      await page.goto(url + "?theme=dark");
      const pixels = await page.evaluate(() => ["red", "green", "blue"].map((color, i) => {
        const canvas = document.createElement("canvas");
        canvas.width = 96;
        canvas.height = 64;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = color;
        if (i === 2) ctx.globalAlpha = 0.5;
        ctx.fillRect(0, 0, 96, 64);
        return canvas.toDataURL(i === 1 ? "image/jpeg" : "image/png").split(",")[1];
      }));
      const files = pixels.map((data, i) => ({
        name: ["01 晚霞.png", "02 summer.jpg", "03 透明.png"][i],
        mimeType: i === 1 ? "image/jpeg" : "image/png", buffer: Buffer.from(data, "base64"),
      }));
      await el("fileInput").setInputFiles(files[0]);
      await page.waitForSelector("#exportBtn:enabled");
      await page.locator('[data-surface="batch"]').tap();
      assert.equal(await format.inputValue(), "png");
      const selection = scenario === "advance" ? Array(25).fill(files[0]) : files;
      await el("batchFilesInput").setInputFiles(selection);
      const processed = page.waitForResponse("**/api/process");
      await page.evaluate(() => {
        for (const [id, value] of [["ctrlBrightness", 0.32], ["ctrlGrayscale", true]]) {
          const input = document.getElementById(id);
          if (input.type === "checkbox") input.checked = value;
          else input.value = value;
          for (const type of ["input", "change"]) input.dispatchEvent(new Event(type, {bubbles: true}));
        }
      });
      assert.ok((await processed).ok());
      const response = page.waitForResponse("**/api/batch");
      await el("runWebBatchBtn").tap();
      const data = await (await response).json();
      await results.waitFor();
      assert.equal(data.succeeded, Math.min(selection.length, 24));
      assert.ok(data.contact_sheet_base64);
      const download = async () => {
        const event = page.waitForEvent("download");
        await bundle.tap();
        const file = await event;
        assert.equal(file.suggestedFilename(), "pixelpatch-batch-complete.zip");
        return batchBundleEntries(file);
      };
      const original = await download();
      assert.deepEqual(original.slice(-2).map(([name]) => name),
        ["pixelpatch-batch-audit.json", "pixelpatch-batch-contact-sheet.png"]);
      const sha = bytes => createHash("sha256").update(bytes).digest("hex");
      assert.deepEqual(original.map(([, hash]) => hash), [
        ...data.items.map(item => sha(Buffer.from(item.image_base64, "base64"))),
        sha(JSON.stringify(data.audit, null, 2)), sha(Buffer.from(data.contact_sheet_base64, "base64")),
      ]);
      assert.equal(batches, 1);
      await page.context().setOffline(true);
      const change = async value => {
        const failed = page.waitForEvent("requestfailed", r => r.url().endsWith("/api/process"));
        await format.selectOption(value);
        await failed;
        assert.equal(await format.inputValue(), value);
      };
      const unavailable = async () => {
        assert.ok(await results.isHidden(), scenario);
        assert.ok(await bundle.isHidden() && await bundle.isDisabled(), scenario);
        assert.equal(await el("batchBundleInfo").textContent(), "", scenario);
        for (const id of ["downloadBatchAuditBtn", "downloadBatchSheetBtn", "downloadBatchZipBtn"]) {
          assert.ok(await el(id).isDisabled(), id + " must not expose the previous batch");
        }
        assert.equal(await el("batchItemList").locator("button").count(), 0, scenario);
      };
      if (scenario === "advance") await el("batchQueueInfo").locator(".queue-advance").tap();
      await change("jpeg");
      await unavailable();
      assert.equal(batches, 1);
      if (scenario === "reselect") {
        // Preserve names and order, replace only the first image's bytes.
        await el("batchFilesInput").setInputFiles([{...files[0], buffer: files[2].buffer}, ...files.slice(1)]);
      } else if (scenario === "submit") {
        const failed = page.waitForEvent("requestfailed", r => r.url().endsWith("/api/batch"));
        await el("runWebBatchBtn").tap();
        await failed;
        await el("batchSummary").locator(".batch-warning").waitFor();
        await unavailable();
      }
      await change("png");
      assert.equal(batches, scenario === "submit" ? 2 : 1, scenario);
      if (scenario === "restore") {
        assert.ok(await results.isVisible(), "Returning to PNG offline must restore the completed batch");
        assert.ok(await bundle.isVisible() && await bundle.isEnabled());
        assert.deepEqual(await download(), original, "Complete ZIP member names, order and SHA-256 changed");
        assert.equal(batches, 1, "Offline restore and download must not rerun the batch");
      } else {
        await unavailable();
      }
      console.log("Offline batch format return passed", scenario);
    } finally {
      await page.close();
    }
  }
}

async function checkQueueIdleRestore(browser, url) {
  // An idle result returns only for the same page, entries, round and
  // effective inputs. Requests, retries, server errors and new files retire it.
  const touch = browser.browserType().name() === "webkit";
  const page = await browser.newPage({locale: "en-US", hasTouch: true, viewport: {width: 365, height: 740}});
  const el = id => page.locator("#" + id);
  const activate = button => touch ? button.tap() : button.click();
  let posts = 0;
  page.on("request", r => { if (/\/api\/(batch|audit)$/.test(r.url()) && r.method() === "POST") posts++; });
  try {
    await page.goto(url + "?theme=dark");
    const sample = await (await page.request.get(url + "/api/sample")).body();
    const good = {name: "good.png", mimeType: "image/png", buffer: sample};
    const bad = {name: "bad.png", mimeType: "image/png", buffer: Buffer.from("broken")};
    await el("fileInput").setInputFiles(good);
    await page.waitForSelector("#exportBtn:enabled");
    await activate(page.locator('[data-surface="batch"]'));
    await page.evaluate(() => {
      window.links = [];
      const click = HTMLAnchorElement.prototype.click;
      HTMLAnchorElement.prototype.click = function () {
        if (this.download) window.links.push(this.download);
        return click.call(this);
      };
    });

    // Standalone audit: max KB round trip restores the same report.
    const auditRun = el("runStandaloneAuditBtn");
    const auditResults = el("standaloneAuditResults");
    const auditReport = el("downloadStandaloneAuditBtn");
    const maxKb = el("auditMaxKbInput");
    await el("auditFilesInput").setInputFiles([good, bad]);
    let response = page.waitForResponse("**/api/audit");
    await activate(auditRun);
    const audit = await (await response).json();
    await auditResults.waitFor();
    const auditText = await el("standaloneAuditList").innerText();
    const before = posts;
    const retired = await auditReport.elementHandle();
    await maxKb.fill("7");
    assert.ok(await auditResults.isHidden());
    assert.ok(await auditReport.isDisabled());
    assert.match(await el("auditSummary").innerText(), /change the settings back to restore the previous report/);
    await retired.evaluate(button => button.click());
    assert.deepEqual(await page.evaluate(() => window.links), [], "retired audit button stays inert");
    await maxKb.fill("");
    await auditResults.waitFor();
    assert.equal(await el("standaloneAuditList").innerText(), auditText);
    assert.doesNotMatch(await el("auditSummary").innerText(), /settings changed/i);
    const pending = page.waitForEvent("download");
    await activate(auditReport);
    const restored = JSON.parse(fs.readFileSync(await (await pending).path(), "utf8"));
    assert.deepEqual(restored, audit, "restored report bytes match the original response");
    await retired.evaluate(button => button.click());
    assert.equal(await page.evaluate(() => window.links.length), 1, "pre-restore button stays inert");
    assert.equal(posts, before, "restoring must not send a request");
    // A 413 retires the parked report even when inputs return afterwards.
    await maxKb.fill("7");
    await page.route("**/api/audit", route => route.fulfill({status: 413}), {times: 1});
    await activate(auditRun);
    await el("auditSummary").getByText(/too large/).waitFor();
    await maxKb.fill("");
    await page.waitForTimeout(300);
    assert.ok(await auditResults.isHidden(), "413 must not revive the earlier report");
    // A refused connection after a change cannot revive it either.
    response = page.waitForResponse("**/api/audit");
    await activate(auditRun);
    await (await response).json();
    await auditResults.waitFor();
    await maxKb.fill("7");
    await page.route("**/api/audit", route => route.abort("connectionrefused"), {times: 1});
    await activate(auditRun);
    await el("auditSummary").locator(".batch-warning").waitFor();
    await maxKb.fill("");
    await page.waitForTimeout(300);
    assert.ok(await auditResults.isHidden(), "a failed rerun with other inputs must not revive it");
    assert.doesNotMatch(await el("auditSummary").innerText(), /Previous results/);

    // Batch: the filter and downloads survive a format round trip.
    const run = el("runWebBatchBtn");
    const results = el("batchResults");
    const format = el("exportFormat");
    const summary = el("batchSummary");
    await el("batchFilesInput").setInputFiles([good, bad]);
    response = page.waitForResponse("**/api/batch");
    await activate(run);
    const data = await (await response).json();
    await results.waitFor();
    await activate(page.locator('[data-batch-filter="not-generated"]'));
    const list = await el("batchItemList").innerText();
    const count = posts;
    await el("downloadBatchAuditBtn").focus();
    await format.selectOption("jpeg");
    assert.ok(await results.isHidden());
    assert.match(await summary.innerText(), /change the settings back to restore the previous results/);
    assert.ok(await run.evaluate(button => document.activeElement === button), "focus moves to Run & Audit");
    // JPEG quality only matters for JPEG; under PNG it must not block restore.
    await surfaceQuality(page, "70");
    await format.selectOption("png");
    await results.waitFor();
    assert.equal(posts, count);
    assert.equal(await page.locator('[data-batch-filter="not-generated"]').getAttribute("aria-pressed"), "true");
    assert.equal(await el("batchItemList").innerText(), list);
    assert.ok(await el("downloadBatchAuditBtn").isEnabled());
    const audits = page.waitForEvent("download");
    await activate(el("downloadBatchAuditBtn"));
    const report = JSON.parse(fs.readFileSync(await (await audits).path(), "utf8"));
    assert.deepEqual(report, data.audit);
    // Selecting a retry starts a new round, so the parked batch cannot return.
    await format.selectOption("jpeg");
    await activate(el("batchQueueInfo").locator(".queue-failures"));
    await activate(el("batchQueueInfo").locator(".queue-retry").first());
    await format.selectOption("png");
    await page.waitForTimeout(300);
    assert.ok(await results.isHidden(), "a retry selection must not revive the earlier batch");
    assert.match(await summary.innerText(), /Retry only #2/);
    assert.equal(posts, count);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    console.log("Queue idle restore, audit boundaries, filter and retry passed");
  } finally {
    await page.close();
  }
}

async function checkQueueRestoreNeedsValidInputs(browser, url) {
  // Invalid effective fields keep a shown result (the previous value stays in
  // force) but never restore a parked one. Only the original valid values do.
  const page = await browser.newPage({locale: "en-US", viewport: {width: 365, height: 740}});
  const el = id => page.locator("#" + id);
  let posts = 0;
  page.on("request", r => { if (/\/api\/(batch|audit)$/.test(r.url()) && r.method() === "POST") posts++; });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const surfaces = {auditMaxKbInput: "batch", ctrlTargetKb: "single", ctrlJpegQuality: "single"};
  const set = async (id, value) => {
    await page.locator(`[data-surface="${surfaces[id]}"]`).click();
    if (surfaces[id] === "single") await page.locator('[data-tab="adjust"]').click();
    const input = el(id);
    if (value === "badInput") {
      await input.fill("");
      await input.focus();
      await page.keyboard.type("1e");
      assert.ok(await input.evaluate(node => node.validity.badInput), id + " badInput");
    } else {
      await input.fill(value);
    }
    await input.dispatchEvent("change");
    await page.waitForTimeout(150);
  };
  const state = () => page.evaluate(() => [
    ["batchResults", "downloadBatchBundleBtn"], ["standaloneAuditResults", "downloadStandaloneAuditBtn"],
  ].map(([results, button]) => !document.getElementById(results).classList.contains("hidden") &&
    !document.getElementById(button).disabled));
  const expect = async (batchShown, auditShown, label) => {
    assert.deepEqual(await state(), [batchShown, auditShown], label);
  };
  const run = async (button, endpoint) => {
    await page.locator('[data-surface="batch"]').click();
    const response = page.waitForResponse("**" + endpoint);
    await el(button).click();
    assert.ok((await response).ok());
    await page.waitForTimeout(150);
  };
  const invalid = ["0", "50001", "1.5", "badInput"];
  try {
    await page.goto(url + "?theme=light");
    const sample = await (await page.request.get(url + "/api/sample")).body();
    const good = {name: "good.png", mimeType: "image/png", buffer: sample};
    await el("fileInput").setInputFiles(good);
    await page.waitForSelector("#exportBtn:enabled");
    await page.locator('[data-surface="batch"]').click();
    await el("batchFilesInput").setInputFiles([good]);
    await el("auditFilesInput").setInputFiles([good]);

    // Both queues share the audit budget. Use a non-default value.
    await set("auditMaxKbInput", "147");
    await run("runWebBatchBtn", "/api/batch");
    await run("runStandaloneAuditBtn", "/api/audit");
    let count = posts;
    await expect(true, true, "both results shown at 147");
    await set("auditMaxKbInput", "0");
    await expect(true, true, "147 → 0 keeps the shown results");
    await set("auditMaxKbInput", "147");
    await set("auditMaxKbInput", "153");
    await expect(false, false, "153 hides both");
    for (const value of [...invalid, ""]) {
      await set("auditMaxKbInput", value);
      await expect(false, false, "147 → 153 → " + value + " must stay hidden");
    }
    await set("auditMaxKbInput", "147");
    await expect(true, true, "returning to 147 restores both");
    assert.equal(posts, count);

    // Batch target size: a non-default value, then invalid entries.
    await set("ctrlTargetKb", "300");
    await expect(false, true, "target change hides only the batch");
    await run("runWebBatchBtn", "/api/batch");
    count = posts;
    await set("ctrlTargetKb", "0");
    await expect(true, true, "300 → 0 keeps the shown batch");
    await set("ctrlTargetKb", "300");
    await set("ctrlTargetKb", "301");
    await expect(false, true, "301 hides the batch");
    for (const value of invalid) {
      await set("ctrlTargetKb", value);
      await expect(false, true, "target 301 → " + value + " must stay hidden");
    }
    await set("ctrlTargetKb", "300");
    await expect(true, true, "returning to 300 restores the batch");
    assert.equal(posts, count);

    // JPEG quality is effective for JPEG output.
    await el("exportFormat").selectOption("jpeg");
    await set("ctrlJpegQuality", "77");
    await run("runWebBatchBtn", "/api/batch");
    count = posts;
    await set("ctrlJpegQuality", "0");
    await expect(true, true, "77 → 0 keeps the shown JPEG batch");
    await set("ctrlJpegQuality", "77");
    await set("ctrlJpegQuality", "78");
    await expect(false, true, "78 hides the JPEG batch");
    for (const value of ["0", "101", "1.5", "badInput"]) {
      await set("ctrlJpegQuality", value);
      await expect(false, true, "quality 78 → " + value + " must stay hidden");
    }
    await set("ctrlJpegQuality", "77");
    await expect(true, true, "returning to 77 restores the JPEG batch");
    assert.equal(posts, count);

    // Under PNG, quality is not effective: it neither hides nor blocks restore.
    await el("exportFormat").selectOption("png");
    await run("runWebBatchBtn", "/api/batch");
    count = posts;
    await set("ctrlJpegQuality", "78");
    await expect(true, true, "PNG ignores a quality change");
    await set("ctrlTargetKb", "301");
    await expect(false, true, "PNG target change hides the batch");
    await set("ctrlJpegQuality", "0");
    await set("ctrlTargetKb", "badInput");
    await expect(false, true, "invalid target stays hidden under PNG");
    await set("ctrlTargetKb", "300");
    await expect(true, true, "PNG restores despite an unused invalid quality");
    assert.equal(posts, count);
    await set("ctrlJpegQuality", "90");
    assert.deepEqual(errors, []);
    console.log("Queue restore requires valid effective inputs for both queues passed");
  } finally {
    await page.close();
  }
}

async function surfaceQuality(page, value) {
  await page.locator('[data-surface="single"]').click();
  await page.locator('[data-tab="adjust"]').click();
  await page.locator("#ctrlJpegQuality").fill(value);
  await page.locator("#ctrlJpegQuality").dispatchEvent("change");
  await page.locator('[data-surface="batch"]').click();
}

async function checkBatchBundle(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}, hasTouch: true});
  const el = id => page.locator("#" + id);
  const bundle = el("downloadBatchBundleBtn");
  const info = el("batchBundleInfo");
  const requests = [];
  page.on("request", r => { if (r.url().includes("/api/")) requests.push(r.url()); });
  try {
    await page.goto(url + "?theme=dark");
    const home = el("emptyBatchBtn");
    const picker = el("pickBatchFilesBtn");
    const checkHint = async (button, id, text) => {
      assert.equal(await button.getAttribute("aria-describedby"), id);
      assert.match(await el(id).innerText(), text);
      const box = await button.boundingBox();
      assert.ok(box.y >= 0 && box.y + box.height <= 844);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 320);
    };
    const english = /Complete batch ZIP.*Successful images.*audit JSON.*contact sheet if available.*64 MiB total/s;
    const chinese = /本批完整 ZIP.*成功输出的图片.*审计 JSON.*可用的联系表.*整包上限 64 MiB/s;
    await checkHint(home, "emptyBatchHint", english);
    assert.match(await page.locator(".empty-pillars").innerText(), /Single-image export packs/);
    await home.press("Enter");
    await picker.evaluate(button => button.scrollIntoView({block: "center"}));
    await checkHint(picker, "batchHint", english);
    assert.ok(await bundle.isHidden());
    assert.ok(await el("runWebBatchBtn").isDisabled());
    await el("studioLanguageBtn").tap();
    await picker.evaluate(button => button.scrollIntoView({block: "center"}));
    await checkHint(picker, "batchHint", chinese);
    await page.locator('[data-surface="single"]').tap();
    await checkHint(home, "emptyBatchHint", chinese);
    await home.tap();
    await el("studioLanguageBtn").tap();
    assert.ok(await el("batchResults").isHidden());
    assert.equal(await el("batchFilesInput").evaluate(input => input.files.length), 0);
    assert.ok(!requests.some(url => url.endsWith("/api/batch")));
    await page.evaluate(() => {
      window.links = [];
      document.addEventListener("click", e => {
        if (e.target.download) window.links.push(e.target.download);
      }, true);
    });
    const sample = await (await page.request.get(url + "/api/sample")).body();
    const good = {name: "海".repeat(65) + "尾.png", mimeType: "image/png", buffer: sample};
    const bad = {name: "bad.png", mimeType: "image/png", buffer: Buffer.from("broken")};
    const select = files => el("batchFilesInput").setInputFiles(files);
    const run = async () => {
      const response = page.waitForResponse("**/api/batch");
      await el("runWebBatchBtn").click();
      const data = await (await response).json();
      await el("batchResults").waitFor();
      return data;
    };
    const check = async (data, positions, suffix = "") => {
      const before = requests.length;
      const links = await page.evaluate(() => window.links.length);
      const event = page.waitForEvent("download");
      await bundle.tap();
      const file = await event;
      const name = "pixelpatch-batch-complete" + suffix + ".zip";
      assert.equal(file.suggestedFilename(), name);
      assert.ok((await el("toast").ariaSnapshot()).includes(name));
      assert.deepEqual(await page.evaluate(i => window.links.slice(i), links), [name]);
      assert.equal(requests.length, before);
      const entries = await batchBundleEntries(file);
      const sha = bytes => createHash("sha256").update(bytes).digest("hex");
      const images = data.items.flatMap((item, i) => item.ok ? [[positions[i], sha(Buffer.from(item.image_base64, "base64"))]] : []);
      const report = ["pixelpatch-batch-audit" + suffix + ".json", sha(JSON.stringify(data.audit, null, 2))];
      const extras = [report];
      if (data.contact_sheet_base64) extras.push(["pixelpatch-batch-contact-sheet" + suffix + ".png",
        sha(Buffer.from(data.contact_sheet_base64, "base64"))]);
      assert.deepEqual(entries.slice(images.length), extras);
      assert.deepEqual(entries.slice(0, images.length).map(([name, hash]) => [Number(name.split("-")[0]), hash]), images);
      assert.ok(entries.every(([name]) => !name.includes("/") && !name.includes("\\")));
    };
    await el("auditMaxKbInput").fill("1");
    await select([bad, good, good]);
    const mixed = await run();
    assert.ok(await el("batchRequests").isHidden());
    assert.equal(mixed.succeeded, 2);
    assert.equal(mixed.audit.items[1].status, "fail");
    await page.locator('[data-batch-filter="pass"]').click();
    await el("studioLanguageBtn").click();
    assert.match(await info.innerText(), /成功图片 2 张.*审计 JSON.*联系表/);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    await page.context().setOffline(true);
    await check(mixed, [1, 2, 3]);
    await page.context().setOffline(false);
    await el("studioLanguageBtn").click();
    const stale = await bundle.elementHandle();
    await select([bad]);
    assert.ok(await bundle.isDisabled());
    const failed = await run();
    assert.match(await info.innerText(), /Audit JSON only/);
    assert.ok(await el("downloadBatchZipBtn").isDisabled());
    await check(failed, [1]);
    const count = await page.evaluate(() => window.links.length);
    await stale.evaluate(button => button.click());
    assert.equal(await page.evaluate(() => window.links.length), count);
    await select([good]);
    const one = await run();
    delete one.contact_sheet_base64;
    await page.route("**/api/batch", route => route.fulfill({json: one}), {times: 1});
    await run();
    assert.match(await info.innerText(), /No contact sheet/);
    await check(one, [1]);
    await el("exportFormat").selectOption("jpeg");
    assert.ok(await bundle.isDisabled());
    assert.equal(await info.textContent(), "");
    await select([...Array(24).fill(good), bad, good]);
    await run();
    await el("batchQueueInfo").locator(".queue-advance").click();
    await check(await run(), [25, 26], "-run-2");
    console.log("Complete batch ZIP, report-only, offline and continuation passed");
  } finally {
    await page.close();
  }
}

async function checkBatchResults(browser, url, binary) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 390, height: 844}});
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const el = id => page.locator("#" + id);
  const run = el("runWebBatchBtn");
  const sheet = el("batchSheetImg");
  const download = el("downloadBatchSheetBtn");
  const zip = el("downloadBatchZipBtn");
  const zipInfo = el("batchZipInfo");
  const editor = el("recipeJsonArea");
  const draft = ' \t{\n  "名称": "未完成",\n  ';
  const stored = () => page.evaluate(key => sessionStorage.getItem(key), tabDraftKey);
  const select = files => el("batchFilesInput").setInputFiles(files);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-batch-"));
  let requests = 0;
  page.on("request", request => {
    if (request.url().endsWith("/api/batch")) requests++;
  });
  const submit = async () => {
    const before = requests;
    const response = page.waitForResponse("**/api/batch");
    await run.click();
    const data = await (await response).json();
    await page.waitForSelector("#runWebBatchBtn:enabled");
    assert.equal(requests, before + 1);
    return data;
  };
  const checkSheet = async data => {
    await sheet.evaluate(img => img.decode());
    const bytes = Buffer.from(data.contact_sheet_base64, "base64");
    assert.deepEqual(Buffer.from((await sheet.getAttribute("src")).split(",")[1], "base64"), bytes);
    const file = page.waitForEvent("download");
    await download.click();
    assert.deepEqual(fs.readFileSync(await (await file).path()), bytes);
  };
  const checkNoSheet = async () => {
    assert.equal(await sheet.evaluate(img => img.hasAttribute("src")), false);
    assert.ok(await sheet.locator("..").isHidden());
    assert.ok(await download.isHidden());
    assert.ok(await download.isDisabled());
    if (await el("batchResults").isHidden()) {
      assert.ok(await zip.isDisabled());
      assert.equal(await zipInfo.textContent(), "");
    }
  };
  const checkZip = async (data, keyboard = false, round = 1) => {
    const successful = data.items.filter(item => item.ok);
    assert.ok(await zip.isEnabled());
    if (await page.locator("html").getAttribute("lang") === "zh-CN") {
      assert.equal(await zip.innerText(), `下载本批 ZIP（${successful.length} 张）`);
      assert.match(await zipInfo.innerText(), new RegExp(`处理失败 ${data.failed} 张`));
    } else {
      assert.equal(await zip.innerText(), `Download current batch ZIP (${successful.length} image${successful.length === 1 ? "" : "s"})`);
      assert.match(await zipInfo.innerText(), new RegExp(`Failed: ${data.failed}`));
    }
    const suffix = round === 1 ? "" : "-run-" + round;
    return checkArchive(zip, "pixelpatch-batch" + suffix + ".zip", successful, keyboard);
  };
  const archives = [];
  const checkArchive = async (button, filename, successful, keyboard = false) => {
    const links = await page.evaluate(() => window.downloadLinks.length);
    const before = requests;
    const file = page.waitForEvent("download");
    if (keyboard) {
      await button.focus();
      await page.keyboard.press("Enter");
    } else {
      await button.click();
    }
    const archive = await file;
    assert.equal(archive.suggestedFilename(), filename);
    assert.equal(requests, before);
    assert.deepEqual(await page.evaluate(start => window.downloadLinks.slice(start), links), [filename]);
    assert.ok((await el("toast").innerText()).includes(filename));
    // Use an independent ZIP reader to verify CRC, UTF-8, entry order and bytes.
    const filePath = await archive.path();
    const entries = JSON.parse(execFileSync("python3", ["-c", `
import hashlib, json, pathlib, re, stat, subprocess, sys, tempfile, unicodedata, zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    assert archive.testzip() is None
    assert all(info.flag_bits & 0x800 and info.compress_type == zipfile.ZIP_STORED
               for info in archive.infolist())
    assert all(info.create_system == 3 and info.external_attr == 0o100600 << 16
               for info in archive.infolist())
    names = archive.namelist()
    for name in names:
        assert len(name.encode()) <= 255
        assert not re.match(r'(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])([.]|$)', name, re.I)
        assert '/' not in name and chr(92) not in name and ':' not in name
    for form in ('NFC', 'NFD', 'NFKC'):
        assert len({unicodedata.normalize(form, name).casefold() for name in names}) == len(names)
    with tempfile.TemporaryDirectory() as tmp:
        archive.extractall(tmp)
        assert len(list(pathlib.Path(tmp).iterdir())) == len(names)
        print(json.dumps([(name, hashlib.sha256((pathlib.Path(tmp) / name).read_bytes()).hexdigest())
                          for name in names]))
    # Unlike zipfile, unzip restores Unix attributes. Inspect files before any
    # permission changes, including when the caller has a restrictive umask.
    for mask in (0o022, 0o077):
        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run(['unzip', '-q', sys.argv[1], '-d', tmp], check=True, umask=mask)
            assert len(list(pathlib.Path(tmp).iterdir())) == len(names)
            for name in names:
                file = pathlib.Path(tmp) / name
                mode = file.lstat().st_mode
                assert stat.S_ISREG(mode) and stat.S_IMODE(mode) == 0o600, (name, oct(mode))
                assert file.read_bytes() == archive.read(name)
`, filePath]));
    assert.deepEqual(entries.map(([, digest]) => digest), successful.map(item =>
      createHash("sha256").update(Buffer.from(item.image_base64, "base64")).digest("hex")));
    const names = entries.map(([name]) => name);
    for (const name of names) assert.match(name, /^\d{2,}-[\p{L}\p{M}\p{N}_-]+-pixelpatch\.(png|jpg|webp)$/u);
    archives.push({filePath, entries});
    return names;
  };
  const checkCombined = () => {
    const entries = archives.flatMap(archive => archive.entries);
    assert.equal(new Set(entries.map(([name]) => name)).size, entries.length);
    for (const order of [archives, [...archives].reverse()]) {
      const output = fs.mkdtempSync(path.join(dir, "combined-"));
      for (const {filePath} of order) {
        execFileSync("unzip", ["-n", "-q", filePath, "-d", output]);
      }
      assert.equal(fs.readdirSync(output).length, entries.length);
      for (const [name, digest] of entries) {
        assert.equal(createHash("sha256").update(fs.readFileSync(path.join(output, name))).digest("hex"), digest);
      }
    }
    archives.length = 0;
  };
  // Pause after decoding the response so a replacement request can finish first.
  const hold = async (status, endpoint = "/api/batch", button = run) => {
    await page.evaluate(endpoint => {
      const request = window.fetch;
      window.fetch = async (...args) => {
        if (args[0] !== endpoint) return request(...args);
        window.fetch = request;
        const response = await request(...args);
        const json = response.json.bind(response);
        response.json = async () => {
          const data = await json();
          window.heldResponses ??= {};
          await new Promise(resolve => { window.heldResponses[response.status] = resolve; });
          return data;
        };
        return response;
      };
    }, endpoint);
    await button.click();
    await page.waitForFunction(status => window.heldResponses?.[status], status);
    assert.ok(await button.isDisabled());
    return () => page.evaluate(status => {
      window.heldResponses[status]();
      delete window.heldResponses[status];
      return new Promise(resolve => setTimeout(resolve, 0));
    }, status);
  };
  try {
    await page.addInitScript(() => {
      window.downloadLinks = [];
      document.addEventListener("click", event => {
        if (event.target.download) window.downloadLinks.push(event.target.download);
      }, true);
    });
    await page.goto(url);
    await page.locator('[data-surface="batch"]').click();
    // Reuse a single encoded string to test the aggregate cap without a large upload.
    const limitCheck = await page.evaluate(() => {
      const bytes = 4 * 1024 * 1024;
      const item = {ok: true, report: {after: {bytes}}, image_base64: "AAAA".repeat((bytes - 1) / 3) + "AA=="};
      const items = Array(16).fill(item);
      const extra = {ok: true, report: {after: {bytes: 1}}, image_base64: "AA=="};
      const oversized = [...items, extra];
      let blocked = false;
      try {
        batchZip.create(oversized);
      } catch (err) {
        blocked = err.message === "Invalid ZIP size";
      }
      const plan = batchZip.plan(oversized);
      const large = {ok: true, report: {after: {bytes: bytes * 16 + 1}}, image_base64: "AAAA".repeat(Math.floor(bytes * 16 / 3)) + "AAA="};
      return [plan.parts.map(p => p.bytes), plan.parts[1].indices, blocked,
        batchZip.plan([large, extra]).oversized];
    });
    assert.deepEqual(limitCheck, [[64 * 1024 * 1024, 1], [16], true, [0]]);
    // Test the real byte cap with shared payloads, including UTF-8 names,
    // a report and a sheet. The image-only limit excludes ZIP overhead.
    const boundary = await page.evaluate(async () => {
      const cap = 64 * 1024 * 1024;
      const image = bytes => ({
        ok: true, filename: "海.png", mime_type: "image/png", report: {after: {bytes}},
        image_base64: "AAAA".repeat(Math.floor(bytes / 3)) + ["", "AA==", "AAA="][bytes % 3],
      });
      const chunk = cap / 16;
      const items = Array(16).fill(image(chunk));
      const data = {items, audit: {message: "海"}, succeeded: 16, contact_sheet_base64: "AA=="};
      const names = {audit: "audit.json", sheet: "sheet.png"};
      const positions = items.map((_, i) => i + 1);
      const plan = () => batchZip.planBundle(data, positions, names);
      const create = () => batchZip.createBundle(data, positions, names);
      const imageOnly = (await batchZip.create(items)).size;
      const overhead = plan().size - cap;
      items[15] = image(chunk - overhead);
      const exact = [plan(), (await create()).size];
      items[15] = image(chunk - overhead + 1);
      let error;
      try {
        create();
      } catch (err) {
        error = err.message;
      }
      return {imageOnly, exact, extra: plan(), error};
    });
    const capBytes = 64 * 1024 * 1024;
    assert.ok(boundary.imageOnly > capBytes);
    assert.deepEqual(boundary.exact, [{size: capBytes, oversized: false, invalid: false}, capBytes]);
    assert.deepEqual(boundary.extra, {size: capBytes + 1, oversized: true, invalid: false});
    assert.equal(boundary.error, "Invalid ZIP size");
    console.log("ZIP byte boundaries passed", JSON.stringify(boundary));
    const sample = await (await page.request.get(url + "/api/sample")).body();
    const good = {name: "good.png", mimeType: "image/png", buffer: sample};
    const bad = {name: "bad.png", mimeType: "image/png", buffer: Buffer.from("broken")};
    assert.ok(await run.isDisabled());
    await select([good]);
    assert.ok(await run.isEnabled());
    await page.locator('[data-surface="single"]').click();
    await page.locator('[data-tab="history"]').click();
    await editor.fill(draft);
    assert.equal(await stored(), null);
    await el("enableTabDraft").click();
    await page.reload();
    await el("restoreTabDraft").waitFor();
    assert.notEqual(await editor.inputValue(), draft);
    await page.locator('[data-surface="batch"]').click();
    assert.equal(await el("batchFilesInput").evaluate(input => input.files.length), 0);
    assert.match(await el("batchQueueInfo").innerText(), /No batch files selected/);
    await run.evaluate(button => button.click());
    assert.equal(requests, 0);
    assert.ok(await run.isDisabled());
    assert.ok(await el("batchResults").isHidden());
    await select([good, bad]);
    assert.ok(await run.isEnabled());
    const mixed = await submit();
    assert.equal(mixed.succeeded, 1);
    assert.equal(mixed.failed, 1);
    // Recover the text with both queues populated. Only the editor should change.
    await el("auditFilesInput").setInputFiles(good);
    const results = () => page.evaluate(() => ({
      batch: document.querySelector("#batchSummary").textContent,
      audit: document.querySelector("#auditSummary").textContent,
      items: document.querySelector("#batchItemList").textContent,
      sheet: document.querySelector("#batchSheetImg").src,
      history: document.querySelector("#historyCounter").textContent,
    }));
    const beforeRestore = await results();
    await page.locator('[data-surface="single"]').click();
    await editor.fill("new edit");
    await el("studioLanguageBtn").click();
    assert.match(await el("tabDraftStatus").innerText(), /暂停/);
    assert.equal(await stored(), JSON.stringify(draft));
    await el("restoreTabDraft").click();
    assert.equal(await editor.inputValue(), draft);
    assert.equal(await el("savedDrafts").locator("button").getAttribute("title"), "new edit");
    await el("studioLanguageBtn").click();
    await page.locator('[data-surface="batch"]').click();
    assert.deepEqual(await results(), beforeRestore);
    assert.equal(requests, 1);
    await checkSheet(mixed);
    await page.locator('[data-batch-filter="attention"]').click();
    assert.match(await zipInfo.innerText(), /regardless of filters.*bad.png/);
    await page.setViewportSize({width: 320, height: 700});
    await el("studioThemeBtn").click();
    await el("studioLanguageBtn").click();
    assert.equal(await zip.innerText(), "下载本批 ZIP（1 张）");
    assert.match(await zipInfo.innerText(), /处理失败 1 张.*bad.png/);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    assert.ok((await zip.boundingBox()).height >= 44);
    await el("studioLanguageBtn").click();
    await el("studioThemeBtn").click();
    await page.setViewportSize({width: 390, height: 844});
    await checkZip(mixed, true);
    await el("studioLanguageBtn").click();
    assert.match(await el("toast").innerText(), /已请求下载 pixelpatch-batch.zip.*确认/);
    await el("studioLanguageBtn").click();
    await page.locator('[data-batch-filter="all"]').click();
    const imageDownload = page.waitForEvent("download");
    await el("batchItemList").getByRole("button").click();
    assert.deepEqual(fs.readFileSync(await (await imageDownload).path()), Buffer.from(mixed.items[0].image_base64, "base64"));

    await select([bad]);
    assert.ok(await el("batchResults").isHidden());
    await checkNoSheet();
    const failed = await submit();
    assert.equal(failed.succeeded, 0);
    assert.ok(await zip.isDisabled());
    assert.match(await zipInfo.innerText(), /Failed: 1.*bad.png.*No successful/s);
    assert.ok(await el("toast").isHidden());
    assert.ok(await el("batchResults").isVisible());
    assert.match(await el("batchItemList").innerText(), /bad\.png\s*NOT GENERATED.*recognized image/s);
    await checkNoSheet();
    const audit = page.waitForEvent("download");
    await el("downloadBatchAuditBtn").click();
    assert.deepEqual(JSON.parse(fs.readFileSync(await (await audit).path())), failed.audit);
    assert.match(await el("toast").innerText(), /Download requested for pixelpatch-batch-audit.*Check/);

    await select([good]);
    assert.ok(await el("toast").isHidden());
    const single = await submit();
    await checkSheet(single);
    // WebKit's route.fetch() can drop multipart file bytes. Replay the same batch without its sheet.
    delete single.contact_sheet_base64;
    await page.route("**/api/batch", route => route.fulfill({json: single}), {times: 1});
    assert.equal((await submit()).succeeded, 1);
    await checkNoSheet();
    assert.ok(await zip.isEnabled());
    assert.ok(await el("batchItemList").getByRole("button").isVisible());

    const lastResult = await submit();
    await checkSheet(lastResult);
    await page.route("**/api/batch", route => route.abort("connectionrefused"), {times: 1});
    await run.click();
    await el("errorBanner").waitFor();
    assert.ok(await run.isEnabled());
    assert.ok(await el("batchResults").isVisible());
    assert.match(await el("batchSummary").innerText(), /previous results/i);
    await checkSheet(lastResult);

    const releaseSuccess = await hold(200);
    await select([bad]);
    assert.ok(await el("batchResults").isHidden());
    await page.locator('[data-surface="single"]').click();
    await editor.fill(" \n后续编辑\t ");
    assert.equal(await stored(), JSON.stringify(await editor.inputValue()));
    await page.locator('[data-surface="batch"]').click();
    await submit();
    await releaseSuccess();
    await checkNoSheet();
    assert.ok(await zip.isDisabled());
    assert.match(await el("batchItemList").innerText(), /bad\.png/);

    await page.route("**/api/batch", route => route.fulfill({
      status: 400, json: {error: "Old request failed"}
    }), {times: 1});
    const releaseError = await hold(400);
    await select([good, {...good, name: "second.png"}]);
    assert.ok(await run.isEnabled());
    const recovered = await submit();
    assert.equal(recovered.succeeded, 2);
    await releaseError();
    assert.ok(await el("errorBanner").isHidden());
    assert.ok(await zip.isEnabled());
    await checkSheet(recovered);
    // A malformed payload must never trigger a partial ZIP or reuse an earlier one.
    const corrupt = structuredClone(recovered);
    corrupt.items[1].image_base64 = "!" + corrupt.items[1].image_base64.slice(1);
    await page.route("**/api/batch", route => route.fulfill({json: corrupt}), {times: 1});
    await submit();
    const linkCount = await page.evaluate(() => window.downloadLinks.length);
    await zip.click();
    assert.match(await zipInfo.innerText(), /Could not create the ZIP/);
    assert.equal(await page.evaluate(() => window.downloadLinks.length), linkCount);
    assert.ok(await el("toast").isHidden());
    assert.ok(await el("batchItemList").getByRole("button").first().isEnabled());
    console.log("Batch results, sheet downloads, errors and recovery passed");

    const image = (width, name) => {
      const file = path.join(dir, width + ".png");
      execFileSync(binary, ["sample", "--width", String(width), "--height", "24", "-o", file]);
      return {name, mimeType: "image/png", buffer: fs.readFileSync(file)};
    };
    // Different pixels even when names collide after sanitizing or truncation.
    const longName = "长".repeat(90);
    const inputs = [
      "same.png", "SAME.png", "春天.png", "春天.png", "café.png", "cafe\u0301.png",
      "A.png", "Ａ.png", "a b.png", "a?b.png", "a:b.png", "a*b.png",
      longName + "甲.png", longName + "乙.png", "CON.png", "con.png", "NUL.png", "AUX.png",
      "PRN.png", "COM1.png", "LPT9.png", "file.txt.png", "file\u202e.png", "…png", "same.png",
    ];
    const files = inputs.map((name, i) => image(i + 32, name));
    const summary = () => el("batchSummary").innerText();
    const review = async () => {
      await el("batchQueueInfo").locator(".queue-details").locator("summary").click();
      await rows.first().waitFor();
    };
    const rows = el("batchQueueInfo").locator(".queue-list").locator("li");
    const edit = index => rows.nth(index).locator(".queue-edit").click();
    const next = el("batchQueueInfo").locator(".queue-advance");
    const toggle = () => el("studioLanguageBtn").click();
    const widths = data => data.items.map(item => item.report.before.width);
    const before = requests;
    await select(files.slice(0, 24));
    assert.match(await summary(), /Queued 24 · Waiting 0/);
    await select(files);
    assert.match(await summary(), /Selected 25 · Queued 24 · Waiting 1 · Removed 0.*Limit of 24/s);
    assert.equal(await run.innerText(), "Run 24 & Audit");
    assert.ok(await next.isHidden());
    await review();
    assert.equal(await rows.count(), 24);
    await el("batchQueueInfo").locator(".queue-next").press("Enter");
    assert.ok(await el("batchQueueInfo").locator(".queue-list").evaluate(list => list === document.activeElement));
    assert.match(await rows.first().innerText(), /same.png.*#25.*Waiting/s);
    await toggle();
    assert.match(await summary(), /已选 25 · 本批待处理 24 · 候补 1 · 已移除 0.*最多 24/s);
    assert.match(await rows.first().innerText(), /same.png.*候补/s);
    await edit(0);
    assert.match(await summary(), /候补 0 · 已移除 1/);
    await edit(0);
    await el("batchQueueInfo").locator(".queue-previous").click();
    await rows.nth(1).locator(".queue-edit").press("Enter");
    assert.equal(await page.evaluate(() => document.activeElement.getAttribute("aria-label")), "恢复 #2 SAME.png");
    assert.match(await summary(), /本批待处理 24 · 候补 0 · 已移除 1/);
    await toggle();
    assert.equal(requests, before);
    assert.deepEqual(widths(await submit()), files.map((_, i) => i + 32).filter(w => w !== 33));
    assert.match(await el("batchItemList").locator(".variant-tile-head").nth(1).innerText(), /^#3 春天.png/);
    await edit(1);
    assert.ok(await el("batchResults").isHidden());
    await checkNoSheet();
    const first = await submit();
    assert.deepEqual(widths(first), files.slice(0, 24).map((_, i) => i + 32));
    const duplicate = el("batchItemList").getByRole("button", {name: "Download #4 春天.png", exact: true});
    const imageFile = page.waitForEvent("download");
    await duplicate.press("Enter");
    const duplicateDownload = await imageFile;
    assert.equal(duplicateDownload.suggestedFilename(), "#4-春天-pixelpatch.png");
    assert.match(await el("toast").ariaSnapshot(), /Download requested for #4-春天-pixelpatch.png.*Check/);
    assert.deepEqual(fs.readFileSync(await duplicateDownload.path()), Buffer.from(first.items[3].image_base64, "base64"));
    assert.ok(await next.isVisible());
    assert.match(await summary(), /Check your browser downloads/);
    await el("batchQueueInfo").locator(".queue-next").click();
    await edit(0);
    assert.ok(await zip.isEnabled());
    await edit(0);
    await page.context().setOffline(true);
    archives.length = 0;
    const names = await checkZip(first);
    await page.context().setOffline(false);
    assert.deepEqual(names.slice(2, 4), ["03-春天-pixelpatch.png", "04-春天-pixelpatch.png"]);
    assert.equal(names[4].slice(3), names[5].slice(3));
    assert.equal(names[12].slice(3), names[13].slice(3));
    assert.ok(names.every(name => name.endsWith(".png")));
    await next.press("Enter");
    assert.ok(await run.evaluate(button => button === document.activeElement));
    assert.ok(await el("toast").isHidden());
    assert.equal(requests, before + 2);
    assert.match(await summary(), /Queued 1 · Waiting 0 · Removed 0 · Processed 24/);
    await review();
    assert.match(await rows.first().innerText(), /same.png.*#25.*Queued/s);
    await checkNoSheet();
    const last = await submit();
    assert.deepEqual(widths(last), [56]);
    assert.match(await el("batchItemList").innerText(), /^#25 same.png/);
    const lastDownload = page.waitForEvent("download");
    await el("batchItemList").getByRole("button").press("Enter");
    assert.equal((await lastDownload).suggestedFilename(), "#25-same-pixelpatch.png");
    assert.deepEqual(await checkZip(last, false, 2), ["25-same-pixelpatch.png"]);
    checkCombined();

    // Same names with different pixels, a restored slot, a removed slot and
    // one failed image must keep their original positions across three runs.
    const repeated = Array.from({length: 53}, (_, i) => image(100 + i, "同名.png"));
    for (const n of [2, 25, 51]) repeated[n - 1] = {...bad, name: "同名.png"};
    await select(repeated);
    await review();
    await edit(4);
    await edit(4);
    await edit(6);
    await el("batchQueueInfo").locator(".queue-next").click();
    await edit(1);
    await edit(1);
    await el("batchQueueInfo").locator(".queue-next").click();
    await edit(0);
    const expected = Array.from({length: 53}, (_, i) => i + 1).filter(n => ![2, 7, 25, 49, 51].includes(n));
    const extracted = [];
    for (let round = 1; round <= 3; round++) {
      if (round > 1) {
        const links = await page.evaluate(() => window.downloadLinks.length);
        await next.press("Enter");
        assert.equal(await page.evaluate(() => window.downloadLinks.length), links);
      }
      const result = await submit();
      assert.equal(result.failed, [2, 0, 1][round - 1]);
      if (round === 2) await toggle();
      extracted.push(...await checkZip(result, true, round));
      if (round === 2) await toggle();
    }
    assert.deepEqual(extracted, expected.map(n => String(n).padStart(2, "0") + "-同名-pixelpatch.png"));
    checkCombined();
    console.log("Three batches extracted in both orders with original positions and exact bytes");

    // A queue edit must supersede the held request even without a new picker event.
    await select(files.slice(0, 2));
    await review();
    const late = await hold(200);
    await edit(0);
    const replacement = await submit();
    assert.deepEqual(widths(replacement), [33]);
    await late();
    await checkZip(replacement);
    assert.doesNotMatch(await el("batchItemList").innerText(), /same.png/);
    await edit(1);
    assert.ok(await run.isDisabled());
    assert.match(await summary(), /Queued 0 · Waiting 0 · Removed 2/);
    await edit(0);
    assert.ok(await run.isEnabled());

    await page.locator('[data-surface="single"]').click();
    await el("fileInput").setInputFiles(files[0]);
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "32×24");
    const preview = await el("afterImg").getAttribute("src");
    await el("dropStage").evaluate(stage => {
      const dataTransfer = new DataTransfer();
      for (let i = 0; i < 1000; i++) {
        dataTransfer.items.add(new File(["x"], i === 0 ? "<img>" + "a".repeat(200) + ".png" : i + ".png"));
      }
      stage.dispatchEvent(new DragEvent("drop", {dataTransfer, bubbles: true}));
    });
    assert.match(await summary(), /Selected 1000 · Queued 24 · Waiting 976/);
    await review();
    assert.equal(await rows.count(), 24);
    assert.match(await rows.first().innerText(), /<img>/);
    assert.equal(await rows.locator("img").count(), 0);
    await el("studioThemeBtn").click();
    await toggle();
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    await page.locator('[data-surface="single"]').click();
    assert.equal(await el("afterImg").getAttribute("src"), preview);
    await page.locator('[data-surface="batch"]').click();
    assert.match(await summary(), /候补 976/);
    await toggle();
    console.log("Batch selection, ordering, duplicate names, manual continuation, stale requests and drop passed");

    const limit = 128 * 1024 * 1024;
    const large = path.join(dir, "large.png");
    fs.writeFileSync(large, "");
    fs.truncateSync(large, limit);
    const small = path.join(dir, "32.png");
    await select(small);
    await submit();
    const previous = page.waitForEvent("download");
    await el("downloadBatchAuditBtn").click();
    await previous;
    assert.ok(await el("toast").isVisible());
    await select([large, small]);
    assert.ok(await el("toast").isHidden());
    assert.ok(await run.isDisabled());
    assert.match(await summary(), /reach or exceed/);
    await select(large);
    assert.ok(await run.isDisabled());
    fs.truncateSync(large, limit - 1);
    await select([large, small]);
    await review();
    await edit(1);
    assert.ok(await run.isEnabled());
    assert.match(await summary(), /including form data/);
    // Exercise the real multipart limit once without buffering a huge response.
    if (browser.browserType().name() === "chromium") {
      const oversized = page.waitForResponse("**/api/batch");
      await run.click();
      assert.equal((await oversized).status(), 413);
    } else {
      await page.route("**/api/batch", route => route.fulfill({status: 413, body: "Too large"}), {times: 1});
      await run.click();
    }
    await page.waitForSelector("#runWebBatchBtn:enabled");
    assert.match(await summary(), /rejected the request/);
    assert.ok(await el("toast").isHidden());
    await toggle();
    assert.match(await summary(), /体积超限/);
    await edit(0);
    await edit(1);
    assert.doesNotMatch(await summary(), /体积超限/);
    assert.deepEqual(widths(await submit()), [32]);
    console.log("Batch preflight, 413 recovery and language switching passed");
    await checkStandaloneAudit(page, hold, files, large, small);
    await el("runStandaloneAuditBtn").click();
    await el("standaloneAuditResults").waitFor();
    await page.locator('[data-surface="single"]').click();
    assert.equal(await stored(), JSON.stringify(" \n审计期间编辑\t "));
    await el("clearTabDraft").click();
    assert.equal(await stored(), null);
    assert.equal(await editor.inputValue(), " \n审计期间编辑\t ");
    const surface = name => page.locator('[data-surface="' + name + '"]').click();
    const standaloneResults = el("standaloneAuditResults");
    const auditText = await standaloneResults.textContent();
    assert.ok(auditText.includes("same.png"));
    const retain = () => page.evaluate(() => {
      window.oldBatchButtons = [...document.querySelectorAll(
        "#batchItemList button, #downloadBatchSheetBtn, #downloadBatchAuditBtn, #downloadBatchZipBtn, #downloadBatchBundleBtn"
      )];
      if (window.oldBatchButtons.length < 4) throw new Error("Missing batch downloads");
    });
    const probe = async () => {
      const count = await page.evaluate(() => window.downloadLinks.length);
      await page.evaluate(() => window.oldBatchButtons.forEach(button => button.click()));
      assert.equal(await page.evaluate(() => window.downloadLinks.length), count);
    };
    const invalidated = async () => {
      assert.ok(await el("batchResults").isHidden());
      assert.ok(await el("downloadBatchAuditBtn").isDisabled());
      assert.equal(await el("batchItemList").locator("button").count(), 0);
      assert.equal(await el("batchMetaText").textContent(), "");
      await checkNoSheet();
      await probe();
    };
    await el("fileInput").setInputFiles(small);
    await page.waitForSelector("#exportBtn:enabled");
    await surface("batch");
    await select(files);
    const color = await submit();
    await retain();
    await surface("single");
    await page.locator('[data-tab="history"]').click();
    const mono = '{"version":1,"strip_metadata":true,"operations":[{"op":"grayscale"}]}';
    await editor.fill(mono);
    await surface("batch");
    assert.ok(await el("batchResults").isVisible());
    await checkZip(color);
    await surface("single");
    await el("applyJsonBtn").click();
    await page.waitForFunction(() => document.querySelector("#historyCounter").textContent === "2/2");
    await surface("batch");
    await invalidated();
    assert.match(await summary(), /Queued 24 · Waiting 1.*Run & Audit again/s);
    assert.ok(await next.isHidden());
    await toggle();
    assert.match(await summary(), /候补 1.*重新点击/s);
    await toggle();
    const gray = await submit();
    assert.notEqual(gray.items[0].image_base64, color.items[0].image_base64);
    await probe();
    for (const [id, expected] of [["undoBtn", color], ["redoBtn", gray]]) {
      await retain();
      await el(id).click();
      await invalidated();
      assert.equal((await submit()).items[0].image_base64, expected.items[0].image_base64);
      await probe();
    }
    await retain();
    await surface("single");
    await page.locator('[data-tab="adjust"]').click();
    await el("ctrlJpegQuality").fill("85");
    await surface("batch");
    assert.ok(await el("batchResults").isVisible());
    assert.equal(await standaloneResults.textContent(), auditText);
    await el("exportFormat").selectOption("jpeg");
    await invalidated();
    const jpeg = await submit();
    assert.equal(jpeg.items[0].mime_type, "image/jpeg");
    await retain();
    await surface("single");
    await el("ctrlJpegQuality").fill("80");
    await surface("batch");
    await invalidated();
    await submit();
    await retain();
    await el("auditMaxKbInput").fill("0");
    assert.ok(await el("batchResults").isVisible());
    await el("auditProfileSelect").selectOption("strict");
    await invalidated();
    assert.ok(await standaloneResults.isHidden());
    assert.match(await el("auditSummary").innerText(), /Run the audit again/);
    await el("auditMaxKbInput").fill("100");
    assert.equal((await submit()).audit.policy.max_bytes, 102400);
    await retain();
    const release = await hold(200);
    await invalidated();
    await el("auditMaxKbInput").fill("101");
    await el("auditMaxKbInput").fill("100");
    assert.ok(await run.isEnabled());
    const current = await submit();
    const metadata = await el("batchMetaText").textContent();
    await release();
    assert.equal(await el("batchMetaText").textContent(), metadata);
    await probe();
    await retain();
    await page.route("**/api/batch", route => route.fulfill({status: 500, json: {error: "Controlled failure"}}), {times: 1});
    await run.click();
    await el("batchSummary").getByText(/Controlled failure/).waitFor();
    await invalidated();
    assert.deepEqual((await submit()).audit, current.audit);
    await probe();
    assert.ok(await standaloneResults.isHidden());
    assert.ok(await next.isVisible());
    assert.equal(await el("batchQueueInfo").locator(".queue-advance").count(), 1);
    console.log("Batch delivery validity, history, effective settings and late responses passed");
    // Exercise the same browser code with a small cap and real image bytes.
    const cap = first.items[2].report.after.bytes + first.items[3].report.after.bytes;
    const script = await (await page.request.get(url + "/assets/app.js")).text();
    const scaled = script.replace("const limit = 64 * 1024 * 1024;", `const limit = ${cap};`);
    assert.notEqual(scaled, script);
    await page.route("**/assets/app.js", route => route.fulfill({
      contentType: "application/javascript", body: scaled,
    }), {times: 1});
    await page.reload();
    await page.locator('[data-surface="batch"]').click();
    await el("exportFormat").selectOption("png");
    await page.setViewportSize({width: 320, height: 740});
    await page.evaluate(() => {
      window.builtZips = [];
      const create = batchZip.create;
      batchZip.create = (items, indices, positions) => {
        window.builtZips.push(indices);
        return create(items, indices, positions);
      };
    });
    const parts = el("batchZipParts").getByRole("button");
    const progress = el("batchRequests");
    await select([files[2], bad, files[3], {...files[4], name: "春天.png"}, good]);
    const split = await submit();
    assert.ok(split.items[4].report.after.bytes > cap);
    assert.ok(await el("downloadBatchBundleBtn").isDisabled());
    assert.match(await el("batchBundleInfo").innerText(), /64 MiB.*individual/);
    assert.match(await progress.textContent(), /Requested 0\/5.*ZIP 1\/2.*ZIP 2\/2.*Audit JSON.*Contact Sheet.*#5/);
    assert.ok(await zip.isHidden());
    assert.deepEqual(await parts.allTextContents(), [
      "Download ZIP 1/2 · #1–#3 · 2 images", "Download ZIP 2/2 · #4 · 1 image",
    ]);
    assert.match(await zipInfo.innerText(), /Failed: 1.*bad.png.*Download individually: #5 good.png/s);
    await page.locator('[data-batch-filter="attention"]').click();
    await toggle();
    assert.match(await zipInfo.innerText(), /处理失败 1 张.*逐张下载.*#5 good.png/s);
    assert.match(await parts.first().innerText(), /下载 ZIP 1\/2.*2 张/);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    await toggle();
    await page.context().setOffline(true);
    assert.deepEqual(await page.evaluate(() => window.builtZips), []);
    const beforeDownloads = await page.evaluate(() => window.downloadLinks.length);
    const requestsBeforeDownloads = requests;
    await page.evaluate(() => {
      const create = batchZip.create;
      batchZip.create = () => {
        batchZip.create = create;
        throw new Error("Controlled ZIP failure");
      };
    });
    await parts.last().press("Enter");
    assert.match(await zipInfo.innerText(), /Could not create ZIP 2/);
    assert.match(await progress.textContent(), /Requested 0\/5/);
    assert.equal(await page.evaluate(() => window.downloadLinks.length), beforeDownloads);
    const tail = await checkArchive(parts.last(), "pixelpatch-batch-2-of-2.zip", [split.items[3]], true);
    assert.deepEqual(await page.evaluate(() => window.builtZips), [[3]]);
    assert.ok(await parts.last().evaluate(button => button === document.activeElement));
    assert.equal(requests, requestsBeforeDownloads);
    await page.context().setOffline(true);
    try {
      await run.press("Enter");
      await el("batchSummary").locator(".batch-warning").waitFor();
      assert.match(await progress.textContent(), /Requested 1\/5/);
      assert.match(await parts.last().ariaSnapshot(), /ZIP 2\/2.*Requested/);
    } finally {
      await page.context().setOffline(false);
    }
    const requestsAfterRerun = requests;
    await toggle();
    await el("toast").waitFor({state: "hidden"});
    assert.match(await progress.textContent(), /已请求 1\/5.*ZIP 1\/2.*审计 JSON.*联系表.*#5/);
    assert.doesNotMatch(await progress.textContent(), /ZIP 2\/2/);
    assert.match(await parts.last().ariaSnapshot(), /ZIP 2\/2.*已请求/);
    const dialog = el("batchClearDialog");
    const cancel = el("cancelBatchClear");
    const skip = el("confirmBatchClear");
    const queue = el("batchQueueInfo");
    await queue.locator(".queue-failures").click();
    const retry = queue.locator(".queue-retry");
    await retry.press("Enter");
    assert.ok(await dialog.isVisible());
    assert.match(await dialog.innerText(), /重新处理本批.*ZIP 1\/2.*审计 JSON.*联系表.*#5.*重试 #2/s);
    assert.ok(await cancel.evaluate(button => button === document.activeElement));
    const oldSkip = await skip.elementHandle();
    await page.keyboard.press("Escape");
    assert.ok(await retry.evaluate(button => button === document.activeElement));
    await retry.press("Enter");
    await oldSkip.evaluate(button => button.click());
    assert.ok(await dialog.isVisible());
    await cancel.click();
    assert.ok(await retry.evaluate(button => button === document.activeElement));
    await retry.press("Enter");
    await dialog.getByRole("button", {name: "定位 #5"}).press("Enter");
    assert.ok(await dialog.isHidden());
    assert.match(await page.evaluate(() => document.activeElement.getAttribute("aria-label")), /#5 good.png/);
    assert.equal(await page.evaluate(() => window.downloadLinks.length), beforeDownloads + 1);
    assert.equal(requests, requestsAfterRerun);
    await toggle();
    const repeat = page.waitForEvent("download");
    await parts.last().press("Enter");
    assert.equal((await repeat).suggestedFilename(), "pixelpatch-batch-2-of-2.zip");
    assert.match(await progress.textContent(), /Requested 1\/5/);
    const head = await checkArchive(parts.first(), "pixelpatch-batch-1-of-2.zip", [split.items[0], split.items[2]]);
    assert.deepEqual(await page.evaluate(() => window.builtZips), [[3], [3], [0, 2]]);
    for (const id of ["downloadBatchAuditBtn", "downloadBatchSheetBtn"]) {
      const event = page.waitForEvent("download");
      await el(id).click();
      await event;
      assert.match(await el(id).ariaSnapshot(), /Requested/);
    }
    assert.match(await progress.textContent(), /Requested 4\/5.*Not requested: Go to #5/);
    await page.locator('[data-batch-filter="all"]').click();
    const largeButton = el("batchItemList").getByRole("button", {name: /#5 .*good\.png/});
    const largeDownload = page.waitForEvent("download");
    await largeButton.click();
    assert.equal((await largeDownload).suggestedFilename(), "good-pixelpatch.png");
    assert.match(await largeButton.ariaSnapshot(), /#5.*Requested.*good.png/);
    assert.match(await progress.textContent(), /Requested 5\/5.*Check your browser/);
    assert.doesNotMatch(await progress.textContent(), /Not requested/);
    await page.locator('[data-batch-filter="attention"]').click();
    await page.locator('[data-batch-filter="all"]').click();
    assert.match(await largeButton.ariaSnapshot(), /#5.*Requested.*good.png/);
    assert.equal(requests, requestsAfterRerun);
    await page.context().setOffline(false);
    assert.deepEqual([...head, ...tail], ["01-春天-pixelpatch.png", "03-春天-pixelpatch.png", "04-春天-pixelpatch.png"]);
    const stale = await parts.first().elementHandle();
    await el("auditProfileSelect").selectOption("strict");
    assert.equal(await parts.count(), 0);
    assert.ok(await el("toast").isHidden());
    await stale.evaluate(button => button.click());
    assert.deepEqual(await page.evaluate(() => window.builtZips), [[3], [3], [0, 2]]);
    assert.equal(await progress.textContent(), "");
    await select([good]);
    assert.equal(await parts.count(), 0);
    assert.ok(await el("toast").isHidden());
    const oversized = await submit();
    assert.ok(await zip.isDisabled());
    assert.match(await progress.textContent(), /Requested 0\/3.*#1/);
    assert.match(await zipInfo.innerText(), /Download individually/);
    await page.locator('[data-batch-filter="all"]').click();
    const individual = page.waitForEvent("download");
    await el("batchItemList").getByRole("button").click();
    assert.equal((await individual).suggestedFilename(), "good-pixelpatch.png");
    delete oversized.contact_sheet_base64;
    await page.route("**/api/batch", route => route.fulfill({json: oversized}), {times: 1});
    await submit();
    assert.match(await progress.textContent(), /Requested 0\/2.*Audit JSON.*#1/);
    assert.doesNotMatch(await progress.textContent(), /Contact Sheet/);
    await select([files[2], good]);
    await submit();
    assert.ok(await zip.isEnabled());
    assert.match(await progress.textContent(), /Requested 0\/4.*ZIP.*#2/);
    assert.match(await zip.innerText(), /1 image/);
    const links = await page.evaluate(() => window.downloadLinks.length);
    await stale.evaluate(button => button.click());
    assert.equal(await page.evaluate(() => window.downloadLinks.length), links);
    archives.length = 0;
    await select([...Array(24).fill(files[2]), files[2], bad, files[3], {...files[4], name: "春天.png"}]);
    await submit();
    await next.click();
    const continuation = await submit();
    assert.match(await progress.textContent(), /Requested 0\/4/);
    await toggle();
    assert.match(await parts.first().innerText(), /#25–#27/);
    assert.match(await zipInfo.innerText(), /最初选图顺序/);
    const firstPart = await checkArchive(parts.first(), "pixelpatch-batch-run-2-1-of-2.zip",
      [continuation.items[0], continuation.items[2]]);
    const secondPart = await checkArchive(parts.last(), "pixelpatch-batch-run-2-2-of-2.zip", [continuation.items[3]]);
    assert.deepEqual([...firstPart, ...secondPart], ["25-春天-pixelpatch.png", "27-春天-pixelpatch.png", "28-春天-pixelpatch.png"]);
    checkCombined();
    await select([files[2], bad, ...Array(23).fill(files[2])]);
    await submit();
    const request = page.waitForEvent("download");
    await parts.last().press("Enter");
    await request;
    await next.press("Enter");
    assert.ok(await dialog.isVisible());
    assert.match(await skip.innerText(), /下一批/);
    const staleConfirm = await skip.elementHandle();
    await page.keyboard.press("Escape");
    assert.ok(await next.evaluate(button => button === document.activeElement));
    await queue.locator(".queue-failures").click();
    await retry.press("Enter");
    assert.ok(await dialog.isVisible());
    await skip.press("Enter");
    assert.ok(await dialog.isHidden());
    assert.ok(await el("batchResults").isHidden());
    assert.match(await run.innerText(), /#2/);
    assert.equal(await progress.textContent(), "");
    await staleConfirm.evaluate(button => button.click());
    assert.match(await run.innerText(), /#2/);
    await select([files[2], bad, ...Array(23).fill(files[2])]);
    await submit();
    await el("downloadBatchAuditBtn").press("Enter");
    await next.press("Enter");
    assert.ok(await dialog.isVisible());
    const expired = await skip.elementHandle();
    await select([good]);
    assert.ok(await dialog.isHidden());
    await expired.evaluate(button => button.click());
    assert.ok(await run.isEnabled());
    assert.equal(await progress.textContent(), "");
    console.log("Split ZIPs, oversized images, offline clicks and stale controls passed");
    assert.deepEqual(errors, []);
  } finally {
    await page.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

function tagPng(clean) {
    // Insert a valid PNG text chunk immediately after IHDR, leaving pixels intact.
    return execFileSync("python3", ["-c", `
import struct, sys, zlib
data = sys.stdin.buffer.read()
assert data[12:16] == b'IHDR'
chunk = b'tEXtAuthor\\0PixelPatch'
sys.stdout.buffer.write(data[:33] + struct.pack('>I', len(chunk) - 4) + chunk +
                        struct.pack('>I', zlib.crc32(chunk)) + data[33:])
`], {input: clean});
}

async function checkExifOrientationRecovery(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-orientation-"));
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  const sha = bytes => createHash("sha256").update(bytes).digest("hex");
  try {
    // Replace the fixture's GPS APP1 segment with a valid APP1 holding only Orientation 7.
    const base = fs.readFileSync(path.join(__dirname, "fixtures", "synthetic-gps.jpg"));
    assert.equal(base.readUInt16BE(2), 0xffe1);
    const app = Buffer.from("ffe1002245786966000049492a0008000000010012010300010000000000000000000000", "hex");
    assert.equal(app.length, 36);
    app.writeUInt16LE(7, 28);
    const source = path.join(dir, "orientation-7.jpg");
    fs.writeFileSync(source, Buffer.concat([base.subarray(0, 2), app, base.subarray(4 + base.readUInt16BE(4))]));
    const small = path.join(dir, "small.png");
    execFileSync(binary, ["sample", "--width", "20", "--height", "20", "-o", small]);
    const inputs = [source, small].map(file => sha(fs.readFileSync(file)));
    const crop = {op: "crop", x: 37, y: 91, width: 40, height: 30};
    const recipe = {version: 1, strip_metadata: true, operations: [crop]};
    const recipeFile = path.join(dir, "recipe.json");
    fs.writeFileSync(recipeFile, JSON.stringify(recipe));
    const cliFile = path.join(dir, "cli.png");
    execFileSync(binary, ["apply", "-i", source, "-o", cliFile, "-r", recipeFile]);
    const cli = fs.readFileSync(cliFile);
    // One more pixel either way overflows the upright 77x121 image.
    for (const [x, y] of [[38, 91], [37, 92]]) {
      fs.writeFileSync(recipeFile, JSON.stringify({...recipe, operations: [{...crop, x, y}]}));
      assert.throws(() => execFileSync(binary, ["apply", "-i", source, "-o", path.join(dir, "bad.png"), "-r", recipeFile], {stdio: "pipe"}),
        error => String(error.stderr).includes(`invalid crop rectangle (${x}, ${y}, 40x30) for 77x121 image`));
    }
    const dims = text => page.waitForFunction(text => document.querySelector("#metricDims").textContent === text, text);
    const apply = async () => {
      const response = page.waitForResponse("**/api/process");
      await el("applyJsonBtn").click();
      const result = await response;
      assert.equal(result.status(), 200);
      const api = Buffer.from((await result.json()).image_base64, "base64");
      assert.ok(api.equals(cli), "Studio API PNG must match the CLI");
      await dims("77×121 → 40×30");
      const download = page.waitForEvent("download");
      await el("exportBtn").click();
      const file = await download;
      assert.ok(file.suggestedFilename().endsWith(".png"));
      const exported = fs.readFileSync(await file.path());
      assert.ok(exported.equals(cli), "exported PNG must match the CLI");
      return exported;
    };
    await page.goto(url + "?theme=dark");
    await el("fileInput").setInputFiles(source);
    await page.waitForSelector("#exportBtn:enabled");
    await dims("77×121");
    await page.locator('[data-tab="history"]').click();
    await el("recipeJsonArea").fill(JSON.stringify(recipe));
    const before = await apply();
    // The crop cannot fit the replacement image; the server rejects it.
    const rejected = page.waitForResponse(r => r.url().endsWith("/api/process"));
    await el("fileInput").setInputFiles(small);
    assert.equal((await rejected).status(), 400);
    await dims("20×20");
    await el("errorBanner").waitFor();
    assert.equal(await el("historyCounter").innerText(), "1/1");
    // Selecting the original again and restoring the recipe produces the same output.
    await el("fileInput").setInputFiles(source);
    await dims("77×121");
    await el("recipeJsonArea").fill("changed");
    await el("restoreRecipeBtn").click();
    assert.deepEqual(JSON.parse(await el("recipeJsonArea").inputValue()).operations, [crop]);
    const restored = await apply();
    assert.ok(restored.equals(before));
    assert.deepEqual([source, small].map(file => sha(fs.readFileSync(file))), inputs, "inputs must stay unchanged");
    console.log("Studio EXIF orientation 7 edge crop, rejected replacement and recipe recovery passed", sha(cli));
  } finally {
    await page.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkMetadataSuggestions(browser, url) {
  const tagged = tagPng(Buffer.from(await (await fetch(url + "/api/sample")).arrayBuffer()));
  const gps = fs.readFileSync(path.join(__dirname, "fixtures", "synthetic-gps.jpg"));
  // Confirm the fixture has an EXIF GPS IFD before checking its removal.
  assert.equal(gps.toString("ascii", 6, 12), "Exif\0\0");
  assert.equal(gps.readUInt16LE(34), 0x8825);
  assert.equal(gps.readUInt16LE(12 + gps.readUInt32LE(42)), 5);
  for (const [locale, prompt, strip, kept, jpeg = false] of [
    ["zh-CN", "别去掉元数据", false, true],
    ["zh-CN", "不要保留元数据", true, false],
    ["en-US", "Don’t keep metadata", true, false],
    ["en-US", "Do not remove metadata", false, true],
    ["en-US", "Don't strip metadata, remove GPS", true, false],
    ["zh-CN", "黑白，别去掉元数据", false, false],
    ["zh-CN", "别去掉元数据，但删掉 GPS", true, false, true],
    ["en-US", "Keep metadata, remove GPS: location", true, false, true],
    ["en-US", "Keep EXIF but remove geotags", true, false, true],
    ["zh-CN", "保留元数据，不要删掉 GPS", false, true, true],
    ["en-US", "Keep metadata, do not remove GPS", false, true, true],
  ]) {
    const page = await browser.newPage({locale, viewport: {width: 320, height: 844}});
    const el = id => page.locator("#" + id);
    try {
      await page.goto(url);
      if (jpeg) await el("exportFormat").selectOption("jpeg");
      const buffer = jpeg ? gps : tagged;
      await el("fileInput").setInputFiles({
        name: jpeg ? "marked.jpg" : "marked.png",
        mimeType: jpeg ? "image/jpeg" : "image/png",
        buffer,
      });
      await page.waitForSelector("#exportBtn:enabled");
      await el("aiSettingsBtn").click();
      await el("localRulesOnly").check();
      await el("closeAiDrawerBtn").click();
      await el("intentInput").fill(prompt);
      const suggested = page.waitForResponse("**/api/suggest/local");
      await el("intentInput").press("Enter");
      assert.equal((await (await suggested).json()).recipe.strip_metadata, strip);
      await el("suggestionBox").waitFor();
      if (jpeg && strip) assert.match(await el("suggestionHints").innerText(), /冲突|Conflicting/);
      await el("applySuggestionBtn").click();
      await page.waitForFunction(() => document.querySelector("#historyCounter").textContent === "2/2" &&
        ["APPLIED", "已应用"].includes(document.querySelector("#applyStateBadge").textContent));
      assert.match(await el("metricMeta").innerText(), kept ? /Kept|已保留/ : /Stripped|已移除/);
      if (!strip) assert.match(await el("activeRecipePill").innerText(), /Keep if unchanged|原样输出时保留/);
      const download = page.waitForEvent("download");
      await el("exportBtn").click();
      const bytes = fs.readFileSync(await (await download).path());
      assert.equal(bytes.includes(jpeg ? "Exif\0\0" : "tEXtAuthor"), kept);
      assert.equal(bytes.equals(buffer), kept);
      assert.deepEqual(bytes, Buffer.from((await el("afterImg").getAttribute("src")).split(",")[1], "base64"));
    } finally {
      await page.close();
    }
  }
}

async function checkExtensionMismatch(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}, acceptDownloads: true});
  const el = id => page.locator("#" + id);
  try {
    await page.goto(url + "?theme=dark");
    await page.locator('[data-surface="batch"]').click();
    const png = await (await page.request.get(url + "/api/sample")).body();
    // Encode the JPEG on the server; browser canvas encoders differ in embedded metadata.
    const encoded = await page.request.post(url + "/api/export", {multipart: {
      image: {name: "sample.png", mimeType: "image/png", buffer: png},
      recipe: JSON.stringify({version: 1, strip_metadata: true, operations: []}), format: "jpeg"}});
    assert.equal(encoded.status(), 200);
    const jpeg = await encoded.body();
    assert.equal(jpeg.readUInt16BE(0), 0xffd8);
    const file = (name, buffer) => ({name, buffer, mimeType: "application/octet-stream"});
    const run = async files => {
      await el("auditFilesInput").setInputFiles(files);
      const response = page.waitForResponse("**/api/audit");
      await el("runStandaloneAuditBtn").click();
      const data = await (await response).json();
      await el("standaloneAuditResults").waitFor();
      return data;
    };
    const rows = el("standaloneAuditList").locator(".variant-tile");
    const data = await run([file("right.PNG", png), file("wrong.jpg", png), file("photo 2.png", jpeg),
      file("plain", jpeg), file("broken.jpg", Buffer.from("broken"))]);
    assert.deepEqual(data.items.map(item => [item.filename, item.status, item.findings.map(f => f.code)]), [
      ["right.PNG", "pass", []],
      ["wrong.jpg", "warn", ["extension_mismatch"]],
      ["photo 2.png", "warn", ["extension_mismatch"]],
      ["plain", "pass", []],
      ["broken.jpg", "fail", ["processing_failed"]],
    ]);
    const english = [
      /extension_mismatch\s*File content is PNG but the name ends in \.jpg\. Rename it to wrong\.png \(if that name is taken, choose another unused name ending in \.png; do not replace the existing file\), or convert it to JPEG to keep the \.jpg name\./,
      /extension_mismatch\s*File content is JPEG but the name ends in \.png\. Rename it to photo 2\.jpg \(if that name is taken, choose another unused name ending in \.jpg; do not replace the existing file\), or convert it to PNG to keep the \.png name\./,
    ];
    const chinese = [
      /后缀与格式不符\s*文件实际是 PNG 格式，但文件名后缀为 \.jpg。请改名为 wrong\.png（若该名称已被占用，请另选一个未使用的 \.png 文件名，不要替换已有文件），或转换为 JPEG 格式以保留 \.jpg 后缀。/,
      /后缀与格式不符\s*文件实际是 JPEG 格式，但文件名后缀为 \.png。请改名为 photo 2\.jpg（若该名称已被占用，请另选一个未使用的 \.jpg 文件名，不要替换已有文件），或转换为 PNG 格式以保留 \.png 后缀。/,
    ];
    // English, switch to Chinese, then back to English.
    for (const [lang, patterns, other] of [["en", english, chinese], ["zh-CN", chinese, english], ["en", english, chinese]]) {
      if (await page.evaluate(() => document.documentElement.lang) !== lang) await el("studioLanguageBtn").click();
      assert.equal(await page.evaluate(() => document.documentElement.lang), lang);
      for (const [i, pattern] of patterns.entries()) {
        const text = await rows.nth(i + 1).innerText();
        assert.match(text, pattern);
        assert.doesNotMatch(text, other[i]);
      }
      for (const i of [0, 3, 4]) assert.doesNotMatch(await rows.nth(i).innerText(), /extension_mismatch|后缀与格式不符/);
    }
    // The downloaded report carries the same finding for the user-visible name.
    const download = page.waitForEvent("download");
    await el("downloadStandaloneAuditBtn").click();
    const report = JSON.parse(fs.readFileSync(await (await download).path(), "utf8"));
    assert.equal(report.items[1].filename, "wrong.jpg");
    assert.equal(report.items[1].findings[0].code, "extension_mismatch");
    // When the suggested name already exists, the advice says to pick another unused name.
    const collision = await run([file("cover.jpg", png), file("cover.png", jpeg)]);
    assert.deepEqual(collision.items.map(item => [item.filename, item.findings.map(f => f.code)]),
      [["cover.jpg", ["extension_mismatch"]], ["cover.png", ["extension_mismatch"]]]);
    assert.match(await rows.nth(0).innerText(), /Rename it to cover\.png \(if that name is taken, choose another unused name ending in \.png; do not replace the existing file\)/);
    await el("studioLanguageBtn").click();
    assert.match(await rows.nth(0).innerText(), /请改名为 cover\.png（若该名称已被占用，请另选一个未使用的 \.png 文件名，不要替换已有文件）/);
    await el("studioLanguageBtn").click();
    // After the suggested renames the same bytes pass.
    const fixed = await run([file("wrong.png", png), file("photo 2.jpg", jpeg)]);
    assert.deepEqual(fixed.items.map(item => [item.status, item.findings.length]), [["pass", 0], ["pass", 0]]);
    console.log("Standalone audit extension mismatch, bilingual guidance, report and renamed retry passed");
  } finally { await page.close(); }
}

async function checkStandaloneAuditNames(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-audit-names-"));
  const context = await browser.newContext({locale: "en-US", viewport: {width: 320, height: 844}, acceptDownloads: true});
  const pattern = /^pixelpatch-audit-(report|positions)(-run-(\d+))?-([a-f0-9]{12})-(\d+)\.json$/;
  return runWithCleanup(async () => {
    const files = [];
    for (const [name, width] of [["a.png", 32], ["b.png", 40], ["c.png", 48]]) {
      const file = path.join(dir, name);
      execFileSync(binary, ["sample", "--width", String(width), "--height", "24", "-o", file]);
      files.push(file);
    }
    const inputs = files.map(file => createHash("sha256").update(fs.readFileSync(file)).digest("hex"));
    const open = async () => {
      const page = await context.newPage();
      await page.goto(url + "?theme=dark");
      await page.locator('[data-surface="batch"]').click();
      return page;
    };
    const run = async page => {
      const response = page.waitForResponse("**/api/audit");
      await page.locator("#runStandaloneAuditBtn").click();
      const data = await (await response).json();
      await page.waitForSelector("#downloadAuditPositionsBtn:enabled");
      return data;
    };
    // Download both JSON files of the current result, check content and return the shared suffix.
    // Each click waits for its own download event, with no automatic retry.
    // Chromium can drop download events for anchor clicks about 30 ms apart
    // (16 clicks gave 11 events locally), so space clicks by one second.
    let clicks = 0;
    let lastClick = 0;
    const save = async (page, data, round = 1, repeat = false) => {
      const names = {};
      for (const [kind, id] of [["positions", "downloadAuditPositionsBtn"], ["report", "downloadStandaloneAuditBtn"]]) {
        await page.waitForTimeout(Math.max(0, lastClick + 1000 - Date.now()));
        const event = page.waitForEvent("download", {timeout: 10000});
        await page.locator("#" + id).click();
        lastClick = Date.now();
        clicks++;
        let file;
        try {
          file = await event;
        } catch (error) {
          throw new Error(`No download event for ${kind} click ${clicks}: ${error.message.split("\n")[0]}`);
        }
        const name = file.suggestedFilename();
        const match = name.match(pattern);
        assert.ok(match && match[1] === kind, name);
        assert.equal(Number(match[3] || 1), round, name);
        const json = JSON.parse(fs.readFileSync(await file.path(), "utf8"));
        assert.deepEqual(kind === "report" ? json : json.report, data);
        if (kind === "positions") assert.equal(json.batch_number, round);
        // Distinct results are saved side by side without replacing one another.
        // A repeat download of the same result reuses its name with identical bytes.
        const bytes = fs.readFileSync(await file.path());
        const target = path.join(dir, name);
        if (repeat) assert.deepEqual(fs.readFileSync(target), bytes, `${name}: repeat download changed content`);
        else fs.writeFileSync(target, bytes, {flag: "wx"});
        names[kind] = name;
      }
      const suffix = names.report.replace(/^pixelpatch-audit-report/, "").replace(/\.json$/, "");
      assert.equal(names.positions, "pixelpatch-audit-positions" + suffix + ".json", "both files of one result must pair");
      return suffix;
    };
    const seen = new Set();
    const fresh = suffix => { assert.ok(!seen.has(suffix), `suffix reused: ${suffix}`); seen.add(suffix); return suffix; };
    const id = suffix => suffix.match(/-([a-f0-9]{12})-\d+$/)?.[1];

    // Two open tabs audit different files, one after the other.
    const a = await open();
    const b = await open();
    await a.locator("#auditFilesInput").setInputFiles(files[0]);
    await b.locator("#auditFilesInput").setInputFiles(files[1]);
    const [ra, rb] = [await run(a), await run(b)];
    assert.notEqual(ra.items[0].width, rb.items[0].width);
    const sa = fresh(await save(a, ra));
    const sb = fresh(await save(b, rb));
    assert.notEqual(id(sa), id(sb), "tabs must use their own page id");
    assert.match(sa, /-1$/);
    assert.match(sb, /-1$/);
    // Repeat clicks and a language switch keep the same names for the same result.
    assert.equal(await save(a, ra, 1, true), sa);
    await a.locator("#studioLanguageBtn").click();
    assert.equal(await save(a, ra, 1, true), sa);
    assert.match(await a.locator("#toast").innerText(), /已请求下载 pixelpatch-audit-report/);
    await a.locator("#studioLanguageBtn").click();
    // Reselecting on the same page and rerunning the same selection both get new names.
    await a.locator("#auditFilesInput").setInputFiles(files[2]);
    const reselected = await run(a);
    const sr = fresh(await save(a, reselected));
    assert.equal(id(sr), id(sa));
    assert.match(sr, /^-[a-f0-9]{12}-2$/);
    const rerun = await run(a);
    assert.match(fresh(await save(a, rerun)), /^-[a-f0-9]{12}-3$/);
    // A cancelled request does not use a number; recovery gets the next one.
    await a.locator("#auditFilesInput").setInputFiles(files);
    await holdNextResponse(a, "/api/audit");
    await a.locator("#runStandaloneAuditBtn").click();
    await a.waitForFunction(() => window.heldResponse === 200);
    await a.locator("#auditMaxKbInput").fill("1");
    await a.evaluate(() => window.releaseResponse());
    await a.waitForFunction(() => document.querySelector("#downloadAuditPositionsBtn").disabled);
    assert.ok(await a.locator("#downloadStandaloneAuditBtn").isDisabled());
    await a.locator("#auditMaxKbInput").fill("");
    const recovered = await run(a);
    assert.match(fresh(await save(a, recovered)), /^-[a-f0-9]{12}-4$/);
    // A manual continuation keeps the batch number in front of the result suffix.
    await a.locator("#auditFilesInput").setInputFiles([...Array(25)].map((_, i) => ({
      name: `n${i}.png`, mimeType: "image/png", buffer: fs.readFileSync(files[i % 3])})));
    const first = await run(a);
    assert.equal(first.items.length, 24);
    assert.match(fresh(await save(a, first)), /^-[a-f0-9]{12}-5$/);
    await a.locator("#auditQueueInfo .queue-advance").click();
    const second = await run(a);
    assert.equal(second.items.length, 1);
    assert.match(fresh(await save(a, second, 2)), /^-run-2-[a-f0-9]{12}-6$/);
    // A reload starts a new page id.
    await b.reload();
    await b.locator('[data-surface="batch"]').click();
    await b.locator("#auditFilesInput").setInputFiles(files[1]);
    const reloaded = fresh(await save(b, await run(b)));
    assert.notEqual(id(reloaded), id(sb));
    assert.match(reloaded, /-1$/);
    assert.deepEqual(files.map(file => createHash("sha256").update(fs.readFileSync(file)).digest("hex")), inputs);
    console.log("Standalone audit names across tabs, reselection, reruns, cancellation, continuation and reloads passed", seen.size, "results", clicks, "clicks");
  }, [
    ["checkStandaloneAuditNames context.close", () => context.close()],
    ["checkStandaloneAuditNames removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

async function checkStandaloneMetadata(browser, url) {
  const page = await browser.newPage({locale: "en-US", viewport: {width: 320, height: 844}});
  const el = id => page.locator("#" + id);
  try {
    await page.goto(url + "?theme=dark");
    await page.locator('[data-surface="batch"]').click();
    const clean = await (await page.request.get(url + "/api/sample")).body();
    const tagged = tagPng(clean);
    const files = [
      {name: "clean.png", buffer: clean},
      {name: "tagged.png", buffer: tagged},
      {name: "broken.png", buffer: Buffer.from("not a valid png")},
      {name: "truncated.png", buffer: clean.subarray(0, 40)},
    ].map(file => ({...file, mimeType: "image/png"}));
    const rows = el("standaloneAuditList").locator(".variant-tile");
    const language = el("studioLanguageBtn");
    for (const selection of [files, files.slice(2)]) {
      await el("auditFilesInput").setInputFiles(selection);
      const response = page.waitForResponse("**/api/audit");
      await el("runStandaloneAuditBtn").click();
      const data = await (await response).json();
      await el("standaloneAuditResults").waitFor();
      assert.equal(data.failed, selection.length === 4 ? 3 : 2);
      for (const zh of [false, true]) {
        if (zh) await language.click();
        const summary = await el("standaloneAuditMeta").innerText();
        assert.match(summary, selection.length === 4
          ? (zh ? /可读文件共/ : /in readable files/)
          : (zh ? /总体积未知/ : /Total size unknown/));
        for (const [index, item] of data.items.entries()) {
          const row = rows.nth(index);
          const meta = await row.locator(".variant-tile-meta").innerText();
          if (item.filename === "clean.png") {
            assert.equal(item.metadata_stripped, true);
            assert.match(meta, zh ? /未发现元数据/ : /No metadata detected/);
            assert.doesNotMatch(await row.innerText(), /EXIF clean|无 EXIF/);
          } else if (item.filename === "tagged.png") {
            assert.equal(item.metadata_stripped, false);
            assert.ok(item.findings.some(f => f.code === "metadata_present"));
            assert.match(meta, zh ? /发现元数据/ : /Metadata found/);
            assert.match(await row.innerText(), /PNG:tEXt/);
          } else {
            assert.equal(item.metadata_stripped, false);
            assert.equal(item.findings[0].code, "processing_failed");
            assert.match(meta, zh ? /尺寸和体积未知 · 未检测元数据/ : /Dimensions and size unknown · Metadata not checked/);
            assert.doesNotMatch(meta, /0×0|0 B|Metadata found|发现元数据/);
            assert.match(await row.innerText(), zh ? /处理失败/ : /processing_failed/);
            if (!zh) assert.ok((await row.innerText()).includes(item.findings[0].message));
          }
        }
      }
      await language.click();
      for (const id of ["downloadStandaloneAuditBtn", "downloadAuditPositionsBtn"]) {
        const event = page.waitForEvent("download");
        await el(id).click();
        const downloaded = JSON.parse(fs.readFileSync(await (await event).path()));
        assert.deepEqual(downloaded, id === "downloadStandaloneAuditBtn" ? data : {
          batch_number: 1, original_positions: selection.map((_, i) => i + 1), report: data,
        });
      }
    }
    console.log("Standalone audit metadata, decode failures and report compatibility passed");
  } finally {
    await page.close();
  }
}

async function checkStandaloneAudit(page, hold, files, large, small) {
  const el = id => page.locator("#" + id);
  const select = files => el("auditFilesInput").setInputFiles(files);
  const run = el("runStandaloneAuditBtn");
  const report = el("downloadStandaloneAuditBtn");
  const positioned = el("downloadAuditPositionsBtn");
  const toast = el("toast");
  const queue = el("auditQueueInfo");
  const summary = el("auditSummary");
  const rows = queue.locator(".queue-list li");
  const review = async () => {
    await queue.locator("summary").click();
    await rows.first().waitFor();
  };
  const hash = data => createHash("sha256").update(data).digest("hex");
  const unavailable = async () => {
    assert.ok(await el("standaloneAuditResults").isHidden());
    assert.equal(await el("standaloneAuditList").textContent(), "");
    for (const id of ["standaloneAuditStatus", "standaloneAuditCounts", "standaloneAuditMeta"]) {
      assert.equal(await el(id).textContent(), "");
    }
    assert.ok(await report.isDisabled());
    assert.ok(await positioned.isDisabled());
  };
  let paired = null;
  const submit = async (expectedWidths, positions, round = 1) => {
    const before = await page.evaluate(() => window.downloadLinks.length);
    const response = page.waitForResponse("**/api/audit");
    await run.click();
    const data = await (await response).json();
    await page.waitForSelector("#downloadStandaloneAuditBtn:enabled");
    assert.deepEqual(data.items.map(item => item.width), expectedWidths);
    assert.equal(await page.evaluate(() => window.downloadLinks.length), before);
    if (positions) {
      const event = page.waitForEvent("download");
      await positioned.press("Enter");
      const file = await event;
      const suffix = round === 1 ? "" : "-run-" + round;
      const match = file.suggestedFilename().match(/^pixelpatch-audit-positions(-run-\d+)?(-[a-f0-9]{12}-\d+)\.json$/);
      assert.ok(match, file.suggestedFilename());
      assert.equal(match[1] || "", suffix);
      paired = match[2];
      const snapshot = JSON.parse(fs.readFileSync(await file.path()));
      assert.deepEqual(snapshot, {batch_number: round, original_positions: positions, report: data});
      assert.ok((await toast.ariaSnapshot()).includes(file.suggestedFilename()));
      assert.equal(await page.evaluate(() => window.downloadLinks.length), before + 1);
    }
    const download = page.waitForEvent("download");
    await report.click();
    const plain = await download;
    if (positions) {
      const suffix = round === 1 ? "" : "-run-" + round;
      // The plain report pairs with the positions file of the same result.
      assert.equal(plain.suggestedFilename(), "pixelpatch-audit-report" + suffix + paired + ".json");
    }
    const downloaded = fs.readFileSync(await plain.path());
    const digest = hash(downloaded);
    assert.equal(digest, hash(JSON.stringify(data, null, 2)));
    return digest;
  };
  const original = files[0];
  const replacement = files[24];
  await el("studioLanguageBtn").click();
  await select([original, replacement]);
  const first = await submit([32, 56]);
  assert.match(await toast.innerText(), /Download requested for pixelpatch-audit-report.*Check/);
  await review();
  await rows.first().locator(".queue-edit").click();
  assert.ok(await toast.isHidden());
  await unavailable();
  const second = await submit([56]);
  assert.notEqual(first, second);
  await select(original);
  await unavailable();
  const lateSuccess = await hold(200, "/api/audit", run);
  await select(replacement);
  assert.ok(await run.isEnabled());
  assert.equal(await submit([56]), second);
  await page.locator('[data-surface="single"]').click();
  await el("recipeJsonArea").fill(" \n审计期间编辑\t ");
  await page.locator('[data-surface="batch"]').click();
  await lateSuccess();
  assert.ok(await toast.isVisible());
  assert.match(await el("standaloneAuditList").innerText(), /56×24/);
  assert.doesNotMatch(await el("standaloneAuditList").innerText(), /32×24/);

  // An unchanged audit can still deliver its previous report after a disconnect.
  await page.route("**/api/audit", route => route.abort("connectionrefused"), {times: 1});
  await run.click();
  await summary.locator(".batch-warning").waitFor();
  assert.ok(await toast.isHidden());
  assert.ok(await el("standaloneAuditResults").isVisible());
  assert.match(await summary.innerText(), /previous results/i);
  assert.ok(await run.isEnabled());
  assert.equal(await submit([56]), second);
  assert.equal(await summary.locator(".batch-warning").count(), 0);

  await page.route("**/api/audit", route => route.fulfill({
    status: 400, json: {error: "Old audit failed"}
  }), {times: 1});
  const lateError = await hold(400, "/api/audit", run);
  await unavailable();
  await select(original);
  const current = await hold(200, "/api/audit", run);
  await lateError();
  assert.ok(await run.isDisabled());
  await unavailable();
  assert.doesNotMatch(await summary.innerText(), /Old audit failed/);
  await current();
  await page.waitForSelector("#downloadStandaloneAuditBtn:enabled");
  assert.match(await el("standaloneAuditList").innerText(), /32×24/);

  await select(files);
  assert.match(await summary.innerText(), /Selected 25 · Queued 24 · Waiting 1/);
  assert.equal(await run.innerText(), "Audit 24 files");
  await submit(files.slice(0, 24).map((_, i) => i + 32), files.slice(0, 24).map((_, i) => i + 1));
  assert.match(await el("standaloneAuditList").locator(".variant-tile-head").nth(3).innerText(), /^#4 春天.png/);
  await queue.locator(".queue-advance").press("Enter");
  assert.ok(await run.evaluate(button => button === document.activeElement));
  await unavailable();
  assert.equal(await submit([56], [25], 2), second);
  assert.match(await el("standaloneAuditList").innerText(), /^#25 same.png/);

  const budget = el("auditMaxKbInput");
  const profile = el("auditProfileSelect");
  const old = await report.elementHandle();
  const oldPositions = await positioned.elementHandle();
  let requests = 0;
  page.on("request", req => { if (req.url().endsWith("/api/audit")) requests++; });
  await profile.selectOption("ecommerce");
  await unavailable();
  assert.ok(await toast.isHidden());
  assert.match(await summary.innerText(), /Processed 24.*Run the audit again/s);
  await submit([56]);
  await budget.fill("500");
  assert.ok(await report.isEnabled());
  await budget.fill("0");
  assert.ok(await report.isEnabled());
  await budget.fill("2");
  await unavailable();
  const limited = await submit([56]);
  await budget.fill("20");
  await unavailable();
  assert.ok(await budget.evaluate(input => input === document.activeElement));
  assert.ok(await toast.isHidden());
  assert.equal(requests, 2);
  await el("studioLanguageBtn").click();
  assert.match(await summary.innerText(), /已处理 24.*重新运行审计/s);
  await el("studioLanguageBtn").click();
  const updated = await submit([56]);
  assert.notEqual(updated, limited);
  const links = await page.evaluate(() => window.downloadLinks.length);
  await old.evaluate(button => button.click());
  await oldPositions.evaluate(button => button.click());
  assert.equal(await page.evaluate(() => window.downloadLinks.length), links);
  const lateBudget = await hold(200, "/api/audit", run);
  await budget.fill("2");
  await budget.fill("20");
  await unavailable();
  assert.ok(await run.isEnabled());
  assert.equal(await submit([56]), updated);
  await lateBudget();
  assert.ok(await report.isEnabled());
  await page.route("**/api/audit", route => route.fulfill({
    status: 500, json: {error: "Superseded audit"}
  }), {times: 1});
  const lateFailure = await hold(500, "/api/audit", run);
  await profile.selectOption("strict");
  await profile.selectOption("ecommerce");
  await unavailable();
  await lateFailure();
  assert.doesNotMatch(await summary.innerText(), /Superseded audit/);
  assert.equal(requests, 6);
  await budget.fill("");
  await profile.selectOption("balanced");
  console.log("Standalone audit effective policy, budget and continuation validity passed");

  const same = files.map(file => ({...file, name: "同名.png"}));
  same.push(...files.slice(0, 5).map(file => ({...file, name: "同名.png"})));
  for (const index of [2, 25]) {
    same[index] = {name: "同名.png", mimeType: "image/png", buffer: Buffer.from("broken " + index)};
  }
  await select(same);
  await review();
  for (const index of [4, 4, 3]) await rows.nth(index).locator(".queue-edit").click();
  const firstPositions = Array.from({length: 25}, (_, i) => i + 1).filter(n => n !== 4);
  await submit(firstPositions.map(n => n === 3 ? 0 : n + 31), firstPositions);
  await queue.locator(".queue-advance").press("Enter");
  await page.route("**/api/audit", route => route.abort("connectionrefused"), {times: 1});
  await run.click();
  await summary.locator(".batch-warning").waitFor();
  await unavailable();
  await el("studioLanguageBtn").click();
  await submit([0, 33, 34, 35, 36], [26, 27, 28, 29, 30], 2);
  assert.match(await positioned.innerText(), /原序号/);
  assert.match(await el("standaloneAuditMeta").innerText(), /第 2 批/);
  await el("studioLanguageBtn").click();
  await select([same[29], same[0]]);
  await submit([36, 32], [1, 2]);
  console.log("Standalone audit positions, damaged files, continuation retry and reselection passed");

  await select([large, small]);
  assert.ok(await toast.isHidden());
  await unavailable();
  assert.ok(await run.isDisabled());
  assert.match(await summary.innerText(), /reach or exceed/);
  await review();
  await rows.nth(1).locator(".queue-edit").click();
  if (page.context().browser().browserType().name() !== "chromium") {
    await page.route("**/api/audit", route => route.fulfill({status: 413, body: "Too large"}), {times: 1});
  }
  const oversized = page.waitForResponse("**/api/audit");
  await run.click();
  assert.equal((await oversized).status(), 413);
  await page.waitForSelector("#runStandaloneAuditBtn:enabled");
  await unavailable();
  const warning = summary.locator(".batch-warning");
  assert.match(await warning.innerText(), /rejected the request/);
  assert.ok(await toast.isHidden());
  assert.ok(await warning.evaluate(el => {
    const rect = el.getBoundingClientRect();
    return rect.top >= 0 && rect.bottom <= innerHeight;
  }));
  await el("studioLanguageBtn").click();
  assert.match(await warning.innerText(), /体积超限/);
  await rows.first().locator(".queue-edit").click();
  await rows.nth(1).locator(".queue-edit").click();
  assert.equal(await warning.count(), 0);
  const recovered = await submit([32]);
  assert.notEqual(recovered, second);
  assert.match(await toast.innerText(), /已请求下载 pixelpatch-audit-report.*确认/);
  await el("batchFilesInput").setInputFiles(original);
  assert.ok(await toast.isVisible());
  await el("studioLanguageBtn").click();
  assert.match(await toast.innerText(), /Download requested for pixelpatch-audit-report.*Check/);

  // Exercise a delayed timeout deterministically, even if the browser canceled it.
  await page.evaluate(() => {
    const schedule = window.setTimeout;
    window.setTimeout = (callback, delay, ...args) => {
      if (delay === 2400) {
        window.previousToast = callback;
        window.setTimeout = schedule;
      }
      return schedule(callback, delay, ...args);
    };
  });
  await report.click();
  await select(original);
  assert.ok(await toast.isHidden());
  await submit([32]);
  await page.evaluate(() => window.previousToast());
  assert.match(await toast.innerText(), /Download requested for pixelpatch-audit-report.*Check/);
  await el("suggestBtn").click();
  assert.match(await toast.innerText(), /Enter a repair intent/);
  await select(replacement);
  assert.match(await toast.innerText(), /Enter a repair intent/);
  console.log("Standalone audit stale responses, local errors and report SHA-256 recovery passed", second, recovered);
}

// Hold a real response after the server has processed the request.
async function holdNextProcess(page, importing = false) {
  await holdNextResponse(page, "/api/process", importing);
}

async function holdNextResponse(page, endpoint, importing = false) {
  await page.evaluate(({endpoint, importing}) => {
    const request = window.fetch;
    window.fetch = async (...args) => {
      if (args[0] !== endpoint || (importing && args[1].signal)) return request(...args);
      window.fetch = request;
      const response = await request(...args);
      await new Promise(resolve => {
        window.heldResponse = response.status;
        window.releaseResponse = () => {
          window.heldResponse = null;
          resolve();
        };
      });
      return response;
    };
  }, {endpoint, importing});
}

async function checkSourceDetails(browser, url) {
  for (const [locale, width, theme] of [
    ["zh-CN", 320, "dark"], ["en-US", 390, "light"], ["en-US", 1440, "dark"],
  ]) {
    const page = await browser.newPage({locale, viewport: {width, height: 844}, hasTouch: true});
    const el = id => page.locator("#" + id);
    const button = el("sourceInfoBtn");
    const dialog = el("sourceInfoDialog");
    const file = el("sourceFilename");
    const zh = locale === "zh-CN";
    const prefix = "Open 中文 {0} " + "delivery-".repeat(13);
    const load = async (name, buffer) => {
      await el("fileInput").setInputFiles({name, buffer, mimeType: "image/png"});
      await page.waitForFunction(name => document.querySelector("#sourceFilename").textContent === name, name);
    };
    const checkSuffix = async () => {
      // Check the rendered glyphs, not just the full text retained in the DOM.
      assert.ok(await file.evaluate(node => {
        const text = node.firstChild;
        const range = document.createRange();
        range.setStart(text, text.length - 5);
        range.setEnd(text, text.length);
        const suffix = range.getBoundingClientRect();
        const clip = node.parentElement.getBoundingClientRect();
        return suffix.left >= clip.left - 1 && suffix.right <= clip.right + 1;
      }));
    };
    try {
      await page.goto(url + "?theme=" + theme);
      assert.ok(await button.isHidden());
      assert.equal(await el("noSource").innerText(), zh ? "尚未加载图像" : "No image loaded");
      const bytes = await (await page.request.get(url + "/api/sample")).body();
      await load("a.png", bytes);
      assert.ok(await file.evaluate(node => node.parentElement.scrollWidth <= node.parentElement.clientWidth));
      await page.locator('[data-tab="history"]').click();
      const draft = '{"unfinished": ';
      await el("recipeJsonArea").fill(draft);
      for (const suffix of ["A", "B"]) {
        const name = prefix + suffix + ".png";
        await load(name, bytes);
        await checkSuffix();
        assert.ok(await page.getByRole("button", {name: new RegExp(suffix + "\\.png.*" + (zh ? "详情" : "Details"))}).isVisible());
        if (suffix === "A") await button.tap();
        else await button.press("Enter");
        assert.equal(await el("sourceInfoName").innerText(), name);
        assert.equal(await el("sourceInfoDimensions").innerText(), await el("beforeImg").evaluate(img =>
          img.naturalWidth + "×" + img.naturalHeight + " px"));
        assert.equal(await el("sourceInfoTitle").innerText(), zh ? "文件详情" : "File details");
        if (suffix === "A") await page.keyboard.press("Escape");
        else await dialog.locator("button").click();
        assert.ok(await dialog.isHidden());
        assert.ok(await button.evaluate(node => node === document.activeElement));
        const download = page.waitForEvent("download");
        await el("exportBtn").press("Enter");
        const saved = await download;
        assert.equal(saved.suggestedFilename(), prefix + suffix + "-pixelpatch.png");
        assert.deepEqual(fs.readFileSync(await saved.path()), Buffer.from((await el("afterImg").getAttribute("src")).split(",")[1], "base64"));
      }
      await el("fileInput").setInputFiles({name: "bad.png", buffer: Buffer.from("bad"), mimeType: "image/png"});
      await el("errorBanner").waitFor();
      await el("studioLanguageBtn").click();
      assert.equal(await el("recipeJsonArea").inputValue(), draft);
      await page.addStyleTag({content: ".stage-status-wrap *, #sourceInfoDialog * {font-size: 23px !important}"});
      await checkSuffix();
      const previous = page.locator('[data-surface="batch"]');
      await previous.focus();
      await page.keyboard.press("Tab");
      // macOS WebKit skips buttons with Tab under its default keyboard settings.
      if (browser.browserType().name() === "webkit" && !await button.evaluate(node => node === document.activeElement)) {
        await previous.focus();
        await page.keyboard.press("Alt+Tab");
      }
      assert.ok(await button.evaluate(node => node === document.activeElement));
      await page.keyboard.down("Space");
      assert.ok(await el("afterBadge").isVisible());
      await page.keyboard.up("Space");
      assert.ok(await dialog.isVisible());
      await page.keyboard.press("Escape");
      assert.ok(await dialog.isHidden());
      assert.ok(await button.evaluate(node => node === document.activeElement));
      await button.press("Space");
      assert.ok(await dialog.isVisible());
      assert.equal(await el("sourceInfoName").innerText(), prefix + "B.png");
      assert.equal(await el("sourceInfoTitle").innerText(), zh ? "File details" : "文件详情");
      assert.ok(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth && document.documentElement.scrollWidth <= innerWidth));
      await page.keyboard.press("Space");
      assert.ok(await dialog.isHidden());
      assert.ok(await button.evaluate(node => node === document.activeElement));

      await page.locator('[data-mode="after"]').press("Space");
      assert.ok(await el("beforeBadge").isHidden());
      await el("intentInput").press("Space");
      assert.equal(await el("intentInput").inputValue(), " ");
      await page.locator('[data-tab="adjust"]').press("Space");
      await el("ctrlAutoLevel").press("Space");
      assert.ok(await el("ctrlAutoLevel").isChecked());
      await el("ctrlExposure").focus();
      await page.keyboard.down("Space");
      assert.ok(await el("beforeBadge").isHidden());
      await page.keyboard.up("Space");

      await el("canvasFrame").click({position: {x: 2, y: 2}});
      await page.keyboard.down("Space");
      assert.ok(await el("beforeBadge").isVisible());
      assert.ok(await el("afterBadge").isHidden());
      await page.keyboard.up("Space");
      assert.ok(await el("beforeBadge").isHidden());
      assert.ok(await el("afterBadge").isVisible());
      await page.keyboard.down("Space");
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      assert.ok(await el("beforeBadge").isHidden());
      await page.keyboard.up("Space");
    } finally {
      await page.close();
    }
  }
}

async function checkCropFallback(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-fallback-"));
  const sample = (name, width, height) => {
    const input = path.join(dir, name + ".png");
    execFileSync(binary, ["sample", "--width", String(width), "--height", String(height), "-o", input]);
    return input;
  };
  try {
    const edge = sample("edge", 96, 72);
    const short = sample("照片-" + "a".repeat(120) + "-short", 95, 72);
    const low = sample("low", 96, 71);
    const recipe = width => JSON.stringify({version: 1, strip_metadata: true,
      operations: [{op: "crop", x: 16, y: 12, width, height: 60}]});
    for (const locale of ["en-US", "zh-CN"]) {
      const chinese = locale === "zh-CN";
      const page = await browser.newPage({locale, viewport: {width: 320, height: 780}});
      const el = id => page.locator("#" + id);
      const dialog = el("cropExportDialog");
      const editor = el("recipeJsonArea");
      const run = el("exportBtn");
      const confirm = el("confirmCropExport");
      const cancel = el("cancelCropExport");
      let requests = 0;
      let downloads = 0;
      const deliveries = [];
      page.on("request", r => {
        if (r.url().endsWith("/api/export")) requests++;
        if (/\/api\/(batch|export-pack)$/.test(r.url())) deliveries.push(new URL(r.url()).pathname);
      });
      page.on("download", () => downloads++);
      const load = async file => {
        await el("fileInput").setInputFiles(file);
        await page.waitForFunction(name => document.querySelector("#fileMeta").textContent.startsWith(name + " ·"),
          path.basename(file));
      };
      const apply = async width => {
        await editor.fill(recipe(width));
        await el("applyJsonBtn").click();
        await page.waitForFunction(width => document.querySelector("#metricDims").textContent.includes("→ " + width + "×60"), width);
      };
      const checkCancel = async (trigger, surface) => {
        const before = [requests, deliveries.length, downloads];
        const queue = await el("batchSummary").textContent();
        const draft = await editor.inputValue();
        for (const key of ["Escape", "Enter", null]) {
          await trigger.click();
          await dialog.waitFor();
          assert.equal(await cancel.innerText(), chinese ? "Cancel" : "取消");
          assert.ok(await cancel.evaluate(button => button === document.activeElement));
          if (key) await page.keyboard.press(key);
          else await cancel.click();
          assert.ok(await dialog.isHidden());
          assert.equal(await page.locator('[data-surface][aria-selected="true"]').getAttribute("data-surface"), surface);
          assert.ok(await trigger.evaluate(button => button === document.activeElement));
          assert.deepEqual([requests, deliveries.length, downloads], before);
          assert.equal(await el("batchSummary").textContent(), queue);
          assert.equal(await editor.inputValue(), draft);
        }
      };
      const approve = async endpoint => {
        // Keep the real response pending across the second key press, even on fast local servers.
        await holdNextResponse(page, endpoint);
        await confirm.press("Enter");
        await page.waitForFunction(() => window.heldResponse === 200);
        const before = [requests, deliveries.length, downloads];
        await page.keyboard.press("Enter");
        assert.ok(await dialog.isHidden());
        assert.deepEqual([requests, deliveries.length, downloads], before);
        await page.evaluate(() => window.releaseResponse());
      };
      const exportFile = async button => {
        const event = page.waitForEvent("download");
        if (button === confirm) await approve("/api/export");
        else await button.press("Enter");
        const file = await event;
        const bytes = fs.readFileSync(await file.path());
        assert.deepEqual(bytes, Buffer.from((await el("afterImg").getAttribute("src")).split(",")[1], "base64"));
        await page.waitForSelector("#exportBtn:enabled");
      };
      try {
        await page.goto(url + "?theme=" + (chinese ? "dark" : "light"));
        await page.locator('[data-tab="history"]').click();
        await load(edge);
        await apply(80);
        await exportFile(run);
        const draft = '{"unfinished": ';
        await editor.fill(draft);
        await load(short);
        await el("errorDismissBtn").click();
        await el("studioLanguageBtn").click();
        await run.press("Enter");
        await dialog.waitFor();
        assert.equal(await el("cropExportFilename").innerText(), path.basename(short));
        assert.match(await dialog.innerText(), chinese ? /95 × 72.*without cropping/s : /95 × 72.*不做裁剪/s);
        assert.equal(await cancel.innerText(), chinese ? "Cancel" : "取消");
        assert.ok(await cancel.evaluate(button => button === document.activeElement));
        assert.ok(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth));
        await page.keyboard.press("Control+z");
        await page.keyboard.press("Escape");
        assert.ok(await dialog.isHidden());
        assert.ok(await run.evaluate(button => button === document.activeElement));
        await checkCancel(run, "single");
        assert.equal(requests, 1);
        assert.equal(downloads, 1);
        assert.equal(await editor.inputValue(), draft);
        assert.equal(await el("historyCounter").innerText(), "1/1");
        await run.click();
        await exportFile(confirm);
        assert.equal(requests, 2);
        assert.equal(downloads, 2);
        await page.locator('[data-surface="batch"]').click();
        await el("batchFilesInput").setInputFiles([edge, short, low]);
        await el("exportTemplateSelect").selectOption("document-pack");
        const pack = el("runExportPackBtn");
        const batch = el("runWebBatchBtn");
        await checkCancel(pack, "batch");
        await checkCancel(batch, "batch");
        await pack.press("Enter");
        assert.match(await dialog.innerText(), chinese ? /Document Delivery Pack/ : /文档交付套图/);
        assert.equal(await el("cropExportFilename").innerText(), path.basename(short));
        const previousPack = await confirm.elementHandle();
        await el("exportTemplateSelect").evaluate(select => {
          select.value = "social-pack";
          select.dispatchEvent(new Event("change"));
        });
        assert.ok(await dialog.isHidden());
        await pack.press("Enter");
        await previousPack.evaluate(button => button.click());
        assert.ok(await dialog.isVisible());
        await page.keyboard.press("Enter");
        assert.ok(await dialog.isHidden());
        assert.deepEqual(deliveries, []);
        await el("exportTemplateSelect").selectOption("document-pack");
        await pack.click();
        await approve("/api/export-pack");
        await el("packResults").waitFor();
        assert.deepEqual(deliveries, ["/api/export-pack"]);
        await batch.press("Enter");
        assert.match(await dialog.innerText(), chinese ? /Current batch: 3 files/ : /本批共 3 个文件/);
        assert.doesNotMatch(await dialog.innerText(), /short.png/);
        await page.keyboard.press("Enter");
        assert.ok(await dialog.isHidden());
        assert.deepEqual(deliveries, ["/api/export-pack"]);
        await batch.click();
        const previousBatch = await confirm.elementHandle();
        await el("batchFilesInput").setInputFiles([low, short]);
        assert.ok(await dialog.isHidden());
        await batch.click();
        await previousBatch.evaluate(button => button.click());
        assert.ok(await dialog.isVisible());
        await approve("/api/batch");
        await el("batchResults").waitFor();
        assert.deepEqual(deliveries, ["/api/export-pack", "/api/batch"]);
        assert.equal(await el("batchItemList").locator("button").count(), 2);
        assert.equal(downloads, 2);
        await el("auditFilesInput").setInputFiles([short]);
        await el("runStandaloneAuditBtn").click();
        await el("standaloneAuditResults").waitFor();
        assert.ok(await dialog.isHidden());
        await page.locator('[data-surface="single"]').click();
        assert.equal(await editor.inputValue(), draft);
        await run.click();
        const old = await confirm.elementHandle();
        await load(low);
        assert.ok(await dialog.isHidden());
        await old.evaluate(button => button.click());
        assert.equal(requests, 2);
        await exportFile(run);
        await load(edge);
        await apply(80);
        await load(short);
        await run.click();
        const stale = await confirm.elementHandle();
        await page.keyboard.press("Escape");
        await apply(79);
        await stale.evaluate(button => button.click());
        assert.equal(requests, 3);
        await exportFile(run);
        await el("resetRecipeBtn").click();
        await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "95×72");
        await exportFile(run);
        assert.equal(requests, 5);
        assert.equal(downloads, 5);
      } finally {
        await page.close();
      }
    }
  } finally {
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

// A touch can leave focus elsewhere. Keep both the actual save button and
// the focused control readable while the user scrolls back to the toolbar.
async function checkRecipeToast(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-recipe-toast-"));
  const context = await browser.newContext({
    hasTouch: true, isMobile: browser.browserType().name() === "webkit",
    viewport: {width: 320, height: 568}, locale: "zh-CN",
  });
  const page = await context.newPage();
  const choose = trackTextChooser(page);
  const scrollToEdge = y => page.evaluate(position => {
    window.scrollTo(0, position);
    return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }, y);
  const checkPosition = async selector => {
    const result = await page.evaluate(trigger => {
      const toast = document.querySelector("#toast");
      const box = toast.getBoundingClientRect();
      const controls = [document.querySelector(trigger), document.activeElement,
        ...document.querySelectorAll(".topbar button, .topbar input, .topbar select"),
        ...document.querySelectorAll("#loadRecipeFileBtn, #saveRecipeFileBtn, #copyJsonBtn, " +
          "#loadEditorTextBtn, #applyJsonBtn, .recipe-id summary, #saveRecipeIdBtn")];
      return {
        visible: box.width > 0 && box.height > 0 && box.left >= 0 && box.right <= innerWidth &&
          box.top >= 0 && box.bottom <= innerHeight,
        covered: controls.filter(el => {
          if (el === document.body || !el.getClientRects().length) return false;
          const r = el.getBoundingClientRect();
          if (r.bottom <= 0 || r.top >= innerHeight) return false;
          return box.left < r.right + 4 && box.right > r.left - 4 &&
            box.top < r.bottom + 4 && box.bottom > r.top - 4;
        }).map(el => el.id),
        pointer: getComputedStyle(toast).pointerEvents,
      };
    }, selector);
    assert.deepEqual(result, {visible: true, covered: [], pointer: "none"});
  };
  await runWithCleanup(async () => {
    const file = path.join(dir, "sample.png");
    execFileSync(binary, ["sample", "--width", "96", "--height", "64", "-o", file]);
    const buffer = fs.readFileSync(file);
    await page.goto(url + "?theme=light");
    let applied;
    for (const [width, name] of [[320, "cat.png"], [365, "南山竹雨杏花".repeat(13) + ".png"]]) {
      await page.setViewportSize({width, height: 568});
      await page.setInputFiles("#fileInput", {name, mimeType: "image/png", buffer});
      await page.waitForSelector("#exportBtn:enabled");
      await page.press('[data-tab="history"]', "Enter");
      await page.waitForFunction(stem => document.querySelector("#sourceFilename").textContent === stem, name);
      // A source change can keep the unfinished draft in the editor.
      applied ??= await page.inputValue("#recipeJsonArea");
      if (width === 365) await page.fill("#recipeJsonArea", "{unfinished");
      if (width === 365) await page.press("#studioThemeBtn", "Enter");
      await page.press(".recipe-id summary", "Enter");
      for (const selector of ["#saveRecipeFileBtn", "#saveRecipeIdBtn"]) {
        const button = page.locator(selector);
        if (width === 320) {
          // Stay at the end of History. Centering the trigger hides its neighbour.
          await scrollToEdge(await page.evaluate(() => document.documentElement.scrollHeight));
          for (const id of ["#saveRecipeFileBtn", "#saveRecipeIdBtn"]) {
            const bounds = await page.locator(id).boundingBox();
            const center = bounds.y + bounds.height / 2;
            assert.ok(center > 0 && center < 568, id);
          }
        } else {
          await button.evaluate(el => el.scrollIntoView({block: "center"}));
        }
        // Simulate a rejected link click once, then retry through the same control.
        if (width === 365) {
          const before = await page.textContent("#activityLog");
          await page.evaluate(() => {
            const click = HTMLAnchorElement.prototype.click;
            HTMLAnchorElement.prototype.click = function () {
              HTMLAnchorElement.prototype.click = click;
              throw new Error("Download refused");
            };
          });
          await button.press("Enter");
          assert.match(await page.innerText("#toast"), /Download failed|下载失败/);
          assert.equal(await page.textContent("#activityLog"), before);
          await checkPosition(selector);
        }
        const pending = page.waitForEvent("download", {timeout: 10000});
        await button.tap();
        const download = await pending;
        const filename = download.suggestedFilename();
        assert.match(filename, selector === "#saveRecipeIdBtn" ? /-recipe-id-[0-9a-f]{16}\.json$/ : /-recipe\.json$/);
        assert.deepEqual(fs.readFileSync(await download.path()), Buffer.from(applied));
        const toast = page.locator("#toast");
        await checkPosition(selector);
        await scrollToEdge(0);
        assert.equal(await page.evaluate(() => scrollY), 0);
        await checkPosition(selector);
        assert.ok((await toast.locator("span:first-child").textContent()).includes(filename));
        assert.ok((await page.locator("#activityLog li").first().textContent()).includes(filename));
        assert.equal(await toast.locator(".compact-toast").getAttribute("aria-hidden"), "true");
        const language = page.locator("#studioLanguageBtn");
        await language.focus();
        await checkPosition(selector);
        const previous = await toast.locator(".compact-toast").innerText();
        await language.press("Enter");
        assert.notEqual(await toast.locator(".compact-toast").innerText(), previous);
        assert.ok((await toast.locator("span:first-child").textContent()).includes(filename));
        await checkPosition(selector);
        // Scroll back with focus in the editor, leaving the save control at the bottom.
        await page.focus("#recipeJsonArea");
        await scrollToEdge(await page.evaluate(() => document.documentElement.scrollHeight));
        await checkPosition(selector);
      }
      await page.press(".recipe-id summary", "Enter");
    }
    await page.waitForSelector("#toast.hidden", {state: "attached", timeout: 4000});
    // In a short landscape viewport, tab back from Save with ID to the
    // unapplied draft. The last line must stay readable while typing.
    await page.setViewportSize({width: 568, height: 240});
    await page.goto(url + "?theme=light");
    const preview = async action => {
      const pending = page.waitForResponse("**/api/process", {timeout: 10000});
      await action();
      const {image_base64} = await (await pending).json();
      await page.waitForFunction(src => document.querySelector("#afterImg").src.endsWith(src), image_base64);
    };
    await preview(() => page.setInputFiles("#fileInput", {
      name: "南山竹雨杏花".repeat(13) + ".png", mimeType: "image/png", buffer,
    }));
    await page.press('[data-tab="history"]', "Enter");
    const editor = page.locator("#recipeJsonArea");
    await editor.fill(JSON.stringify({
      version: 1, name: "测试A", strip_metadata: true, operations: [{op: "grayscale"}],
    }));
    await preview(() => page.press("#applyJsonBtn", "Enter"));
    await page.press(".recipe-id summary", "Enter");
    const draft = '{"operations":[\n' + '  {"op":"exposure","stops":1.1},\n'.repeat(65);
    await editor.fill(draft);
    await page.waitForSelector("#toast.hidden", {state: "attached", timeout: 4000});
    const pending = page.waitForEvent("download", {timeout: 10000});
    await page.press("#saveRecipeIdBtn", "Enter");
    const saved = await pending;
    // The ID disclosure is open, the draft differs, and no recovery is pending.
    // WebKit can skip buttons when full keyboard access is disabled.
    const active = () => page.evaluate(() => document.activeElement.matches(".recipe-id summary")
      ? "recipe ID summary" : document.activeElement.id || document.activeElement.tagName);
    const pathBack = [await active()];
    const expected = ["saveRecipeIdBtn", "recipe ID summary", "applyJsonBtn", "loadEditorTextBtn",
      "saveEditorTextBtn", "recipeJsonArea"];
    while (pathBack.length < expected.length) {
      await page.keyboard.press("Shift+Tab");
      pathBack.push(await active());
      if (pathBack.at(-1) === "recipeJsonArea") break;
    }
    console.log("Recipe Shift+Tab", pathBack.join(" → "));
    if (browser.browserType().name() === "webkit" && !pathBack.includes("applyJsonBtn")) {
      assert.deepEqual(pathBack, ["saveRecipeIdBtn", "recipe ID summary", "recipeJsonArea"]);
    } else {
      assert.deepEqual(pathBack, expected);
    }
    assert.ok(await editor.evaluate(el => el === document.activeElement));
    await page.keyboard.press("Control+End");
    if (browser.browserType().name() === "webkit") {
      // Control+End can move to the start on WebKit.
      await page.keyboard.press("Meta+ArrowDown");
    }
    const typed = "USER-" + "0123456789".repeat(5);
    await page.keyboard.type(typed);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    assert.equal(await editor.inputValue(), draft + typed);
    const toast = page.locator("#toast");
    assert.ok((await toast.textContent()).includes(saved.suggestedFilename()));
    assert.ok((await page.locator("#activityLog li").first().textContent()).includes(saved.suggestedFilename()));
    await checkPosition("#saveRecipeIdBtn");
    assert.equal(await toast.evaluate(el => getComputedStyle(el).opacity), "1");
    // If the viewport is shorter than the editor, keep the status accessible
    // and restore the normal notice as soon as room returns.
    await page.setViewportSize({width: 568, height: 140});
    await editor.evaluate(el => el.scrollIntoView({block: "center"}));
    const waitForOpacity = value => page.waitForFunction(
      expected => getComputedStyle(document.querySelector("#toast")).opacity === expected,
      value, {timeout: 1800},
    );
    await waitForOpacity("0");
    assert.equal(await toast.getAttribute("role"), "status");
    assert.equal(await toast.getAttribute("aria-live"), "polite");
    assert.ok((await toast.textContent()).includes(saved.suggestedFilename()));
    await page.setViewportSize({width: 568, height: 320});
    await waitForOpacity("1");
    assert.ok(await editor.evaluate(el => el === document.activeElement));
    assert.equal(await editor.inputValue(), draft + typed);
    // Open the TXT chooser from the keyboard while the ID disclosure stays
    // open. Keep typing at the top before the local status expires.
    await page.setViewportSize({width: 568, height: 240});
    const webkit = browser.browserType().name() === "webkit";
    const chooseText = async bytes => {
      for (const id of ["saveEditorTextBtn", "loadEditorTextBtn"]) {
        await page.keyboard.press(webkit ? "Alt+Tab" : "Tab");
        assert.equal(await active(), id);
      }
      const chooser = await choose(() => page.keyboard.press("Enter"));
      await chooser.setFiles({name: "multi.txt", mimeType: "text/plain", buffer: bytes});
    };
    const chinese = await page.evaluate(() => document.documentElement.lang.startsWith("zh"));
    const loaded = chinese ? /原文已在本地载入。应用 JSON 后才更新预览。/ : /Text loaded locally. Apply JSON to update the preview./;
    const failed = chinese ? /无法按 UTF-8 读取原文，请换一个文件重试。/ : /Could not read this file as UTF-8 text. Try another file./;
    const checkTyping = async (text, notice) => {
      assert.equal(await active(), "recipeJsonArea");
      await page.keyboard.press(webkit ? "Meta+ArrowUp" : "Control+Home");
      // Some hosts handle Control+Home as a page shortcut.
      if (await editor.evaluate(el => el.selectionStart !== 0)) {
        for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowUp");
        await page.keyboard.press("Home");
      }
      assert.equal(await editor.evaluate(el => el.selectionStart), 0);
      const first = "首行 Focus-ABCDE";
      const second = "第二行 abcdefghijk TESTING-0123456789";
      await page.keyboard.insertText(first);
      await page.keyboard.press("Enter");
      await page.keyboard.insertText(second);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      assert.equal(await editor.inputValue(), first + "\n" + second + text);
      assert.equal(await editor.evaluate(el => el.selectionStart), first.length + 1 + second.length);
      assert.equal(await active(), "recipeJsonArea");
      assert.equal(await toast.getAttribute("role"), "status");
      assert.equal(await toast.getAttribute("aria-live"), "polite");
      assert.match(await toast.textContent(), notice);
      assert.doesNotMatch(await toast.textContent(), /download|下载/i);
      const overlap = await page.evaluate(() => {
        const r = document.querySelector("#recipeJsonArea").getBoundingClientRect();
        const toast = document.querySelector("#toast");
        const b = toast.getBoundingClientRect();
        if (getComputedStyle(toast).opacity === "0") return 0;
        return Math.max(0, Math.min(r.right, b.right) - Math.max(r.left, b.left))
          * Math.max(0, Math.min(r.bottom, b.bottom) - Math.max(r.top, b.top));
      });
      assert.equal(overlap, 0, "TXT status covers the focused editor");
      assert.match(await toast.locator("span:first-child").textContent(), notice);
      assert.equal(await toast.locator(".compact-toast").getAttribute("aria-hidden"), "true");
      assert.match(await toast.locator(".compact-toast").textContent(), notice === loaded
        ? /Not applied|尚未应用/ : /UTF-8 read failed|UTF-8 读取失败/);
    };
    const multi = "绿 🌱\nfirst\nlast";
    await chooseText(Buffer.from(multi));
    await page.waitForFunction(value => document.querySelector("#recipeJsonArea").value === value, multi);
    await checkTyping(multi, loaded);
    await page.setViewportSize({width: 568, height: 140});
    await editor.evaluate(el => el.scrollIntoView({block: "center"}));
    await waitForOpacity("0");
    assert.match(await toast.textContent(), loaded);
    await page.setViewportSize({width: 568, height: 320});
    await waitForOpacity("1");
    const unchanged = await editor.inputValue();
    await page.setViewportSize({width: 568, height: 240});
    await chooseText(Buffer.from([0xc3, 0x28]));
    await page.waitForFunction(() => document.querySelector("#toast").textContent.includes("UTF-8"));
    assert.equal(await editor.inputValue(), unchanged);
    assert.equal(await active(), "loadEditorTextBtn");
    for (const id of ["saveEditorTextBtn", "recipeJsonArea"]) {
      await page.keyboard.press(webkit ? "Alt+Shift+Tab" : "Shift+Tab");
      assert.equal(await active(), id);
    }
    await checkTyping(unchanged, failed);
    await page.waitForSelector("#toast.hidden", {state: "attached", timeout: 4000});
    assert.equal(await active(), "recipeJsonArea");
    console.log("TXT keyboard success and read failure keep the first two lines clear");
    console.log("Recipe toast passed both saves, editor typing at 568×240 and short viewport recovery");
  }, [
    ["recipe toast context.close", () => context.close()],
    ["recipe toast removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

// Keep the recipe suffix and distinguish independently downloaded sources
// even when the browser would truncate the differing part of the name.
async function checkRecipeDownloadNames(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-recipe-names-"));
  const touch = browser.browserType().name() === "webkit";
  const context = await browser.newContext({hasTouch: touch, locale: "zh-CN", viewport: {width: 320, height: 844}});
  const page = await context.newPage();
  const activate = selector => touch ? page.tap(selector) : page.click(selector);
  await runWithCleanup(async () => {
    await page.goto(url);
    const sample = path.join(dir, "sample.png");
    execFileSync(binary, ["sample", "--width", "96", "--height", "64", "-o", sample]);
    const original = fs.readFileSync(sample);
    const preview = async action => {
      const response = page.waitForResponse("**/api/process", {timeout: 10000});
      await action();
      const {image_base64} = await (await response).json();
      await page.waitForFunction(src => document.querySelector("#afterImg").src.endsWith(src), image_base64);
      return Buffer.from(image_base64, "base64");
    };
    const cluster = "x\u0301";
    const stems = [
      "photo.v1", "林".repeat(80), "林".repeat(80) + "a",
      "林".repeat(82) + "雁", "林".repeat(82) + "雀",
      ...["雁", "雀"].map(c => cluster.repeat(41) + c + cluster.repeat(41)),
    ];
    const files = [];
    for (const [i, stem] of stems.entries()) {
      const source = path.join(dir, stem + ".png");
      fs.writeFileSync(source, original, {flag: "wx"});
      await preview(() => page.setInputFiles("#fileInput", source));
      await activate('[data-tab="history"]');
      const recipe = {
        version: 1, name: "测试" + i, strip_metadata: true,
        operations: [i % 2 ? {op: "exposure", stops: 1.15} : {op: "grayscale"}],
      };
      await page.fill("#recipeJsonArea", JSON.stringify(recipe));
      const pixels = await preview(() => activate("#applyJsonBtn"));
      const applied = await page.inputValue("#recipeJsonArea");
      assert.equal(JSON.parse(applied).name, recipe.name);
      const pending = page.waitForEvent("download", {timeout: 10000});
      await activate("#saveRecipeFileBtn");
      const download = await pending;
      const name = download.suggestedFilename();
      const file = path.join(dir, i + ".json");
      await download.saveAs(file);
      const bytes = fs.readFileSync(file);
      assert.deepEqual(bytes, Buffer.from(applied));
      assert.ok(Buffer.byteLength(name) <= 252);
      if (Buffer.byteLength(stem) <= 240) {
        assert.equal(name, stem + "-recipe.json");
      } else {
        const [, head, digest, tail] = name.match(/^(.+)…([a-f0-9]{16})…(.+)-recipe\.json$/u);
        assert.ok(stem.startsWith(head) && stem.endsWith(tail));
        if (stem.startsWith(cluster)) {
          assert.equal(head, cluster.repeat(36));
          assert.equal(tail, cluster.repeat(36));
        }
        assert.ok(!files.some(item => item.digest === digest));
        files.push({name, bytes, digest, pixels});
      }
      assert.ok((await page.textContent("#toast")).includes(name));
      assert.ok((await page.locator("#activityLog li").first().textContent()).includes(name));
      const output = path.join(dir, i + ".png");
      execFileSync(binary, ["apply", "-i", source, "-o", output, "-r", file]);
      assert.deepEqual(fs.readFileSync(output), pixels);
      assert.deepEqual(fs.readFileSync(source), original);
    }
    for (const order of [files, files.slice().reverse()]) {
      const folder = fs.mkdtempSync(path.join(dir, "order-"));
      for (const {name, bytes} of order) fs.writeFileSync(path.join(folder, name), bytes, {flag: "wx"});
      for (const {name, bytes} of order) assert.deepEqual(fs.readFileSync(path.join(folder, name)), bytes);
    }
    assert.notDeepEqual(files[1].pixels, files[2].pixels);
    // Reuse assignments across edits, history navigation and source changes.
    const alternate = path.join(fs.mkdtempSync(path.join(dir, "other-")), "sample.png");
    execFileSync(binary, ["sample", "--width", "80", "--height", "56", "-o", alternate]);
    const alternateBytes = fs.readFileSync(alternate);
    assert.notDeepEqual(alternateBytes, original);
    const saveApplied = async (name, json) => {
      const pending = page.waitForEvent("download", {timeout: 10000});
      await activate("#saveRecipeFileBtn");
      const download = await pending;
      assert.equal(download.suggestedFilename(), name);
      const bytes = fs.readFileSync(await download.path());
      assert.deepEqual(bytes, Buffer.from(json));
      assert.ok((await page.textContent("#toast")).includes(name));
      assert.ok((await page.locator("#activityLog li").first().textContent()).includes(name));
      return {name, bytes};
    };
    const apply = async operations => {
      await page.fill("#recipeJsonArea", JSON.stringify({version: 1, name: "A", strip_metadata: true, operations}));
      const pixels = await preview(() => activate("#applyJsonBtn"));
      return {pixels, json: await page.inputValue("#recipeJsonArea")};
    };
    const gray = [{op: "grayscale"}];
    const bright = [{op: "exposure", stops: 1.15}];
    await preview(() => page.setInputFiles("#fileInput", sample));
    await activate('[data-tab="history"]');
    const a = await apply(gray);
    a.download = await saveApplied("sample-recipe.json", a.json);
    await page.fill("#recipeJsonArea", "{unfinished");
    await saveApplied("sample-recipe.json", a.json);
    await activate("#studioLanguageBtn");
    await saveApplied("sample-recipe.json", a.json);
    const b = await apply(bright);
    b.download = await saveApplied("sample-recipe-2.json", b.json);
    await preview(() => activate("#undoBtn"));
    await saveApplied("sample-recipe.json", a.json);
    await preview(() => activate("#redoBtn"));
    await saveApplied("sample-recipe-2.json", b.json);
    await preview(() => page.setInputFiles("#fileInput", alternate));
    await activate('[data-tab="history"]');
    await saveApplied("sample-recipe-2.json", b.json);
    const c = await apply([{op: "exposure", stops: -0.5}]);
    c.download = await saveApplied("sample-recipe-3.json", c.json);
    const versions = [a, b, c];
    for (const order of [[0, 1, 2], [2, 1, 0]]) {
      const folder = fs.mkdtempSync(path.join(dir, "versions-"));
      for (const i of order) {
        const {name, bytes} = versions[i].download;
        fs.writeFileSync(path.join(folder, name), bytes, {flag: "wx"});
      }
      for (const i of order) {
        const file = path.join(folder, versions[i].download.name);
        assert.deepEqual(fs.readFileSync(file), versions[i].download.bytes);
        const output = path.join(folder, i + ".png");
        execFileSync(binary, ["apply", "-i", i === 2 ? alternate : sample, "-o", output, "-r", file]);
        assert.deepEqual(fs.readFileSync(output), versions[i].pixels);
      }
    }
    assert.deepEqual(fs.readFileSync(sample), original);
    assert.deepEqual(fs.readFileSync(alternate), alternateBytes);
    await preview(() => page.setInputFiles("#fileInput", path.join(dir, stems.at(-1) + ".png")));
    await activate('[data-tab="history"]');
    const long = await apply(gray);
    const marker = files.at(-1).digest;
    await saveApplied(cluster.repeat(36) + "…" + marker + "…" + cluster.repeat(36) + "-recipe-2.json", long.json);
    // The ID is independent of ordinary saves, including on a fresh page.
    const saveId = async (tab, json, keyboard = false) => {
      const button = tab.locator("#saveRecipeIdBtn");
      const pending = tab.waitForEvent("download", {timeout: 10000});
      if (keyboard) await button.press("Enter");
      else if (touch) await button.tap();
      else await button.click();
      const download = await pending;
      const name = download.suggestedFilename();
      assert.match(name, /-recipe-id-[0-9a-f]{16}\.json$/);
      assert.ok(Buffer.byteLength(name) <= 252);
      const bytes = fs.readFileSync(await download.path());
      assert.deepEqual(bytes, Buffer.from(json));
      assert.ok((await tab.textContent("#toast")).includes(name));
      assert.ok((await tab.locator("#activityLog li").first().textContent()).includes(name));
      return {name, bytes};
    };
    const openId = async tab => {
      const summary = tab.locator(".recipe-id summary");
      if (touch) await summary.tap();
      else await summary.press("Enter");
      const button = tab.locator("#saveRecipeIdBtn");
      await button.waitFor({state: "visible"});
      const box = await button.boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= 320 && box.height >= 32);
      assert.equal(await tab.evaluate(() => document.documentElement.scrollWidth), 320);
    };
    await openId(page);
    assert.equal(await page.textContent(".recipe-id summary"), "Save .json with a recipe ID");
    await activate("#studioLanguageBtn");
    assert.equal(await page.textContent(".recipe-id summary"), "另存带配方标识的 .json");
    const longId = await saveId(page, long.json);
    assert.match(longId.name, /^(x\u0301)+…[a-f0-9]{16}…(x\u0301)+-recipe-id-/u);
    await preview(() => page.setInputFiles("#fileInput", sample));
    await activate('[data-tab="history"]');
    const importSaved = async (tab, item) => {
      const response = tab.waitForResponse("**/api/process", {timeout: 10000});
      await tab.setInputFiles("#recipeFileInput", {name: item.name, mimeType: "application/json", buffer: item.bytes});
      const {image_base64} = await (await response).json();
      assert.deepEqual(Buffer.from(image_base64, "base64"), item.pixels);
      await tab.waitForFunction(json => document.querySelector("#recipeJsonArea").value === json, item.json);
    };
    await importSaved(page, {...a, ...a.download});
    await page.fill("#recipeJsonArea", "{unfinished");
    await activate("#studioLanguageBtn");
    const requests = [];
    const record = request => requests.push(request.url());
    page.on("request", record);
    await context.setOffline(true);
    const first = await saveId(page, a.json, true);
    await context.setOffline(false);
    page.off("request", record);
    assert.deepEqual(requests, []);
    assert.equal(await page.inputValue("#recipeJsonArea"), "{unfinished");
    assert.equal(first.name, "sample-recipe-id-" + longId.name.split("-recipe-id-").at(-1));
    await importSaved(page, {...b, ...b.download});
    const second = await saveId(page, b.json);
    assert.notEqual(first.name, second.name);
    for (const tab of [await context.newPage(), page]) {
      if (tab === page) await tab.reload();
      else await tab.goto(url);
      const ready = tab.waitForResponse("**/api/process", {timeout: 10000});
      await tab.setInputFiles("#fileInput", sample);
      await ready;
      await tab.waitForSelector("#exportBtn:enabled");
      if (touch) await tab.tap('[data-tab="history"]');
      else await tab.click('[data-tab="history"]');
      await openId(tab);
      await importSaved(tab, {...b, ...second});
      assert.equal((await saveId(tab, b.json)).name, second.name);
      await importSaved(tab, {...a, ...first});
      assert.equal((await saveId(tab, a.json)).name, first.name);
    }
    await saveApplied("sample-recipe.json", a.json);
    await importSaved(page, {...b, ...second});
    await saveApplied("sample-recipe-2.json", b.json);
    console.log("Recipe download names passed", stems.length, "sources in both orders");
  }, [
    ["recipe names context.close", () => context.close()],
    ["recipe names removing its folder", () => fs.rmSync(dir, {recursive: true, force: true})],
  ]);
}

async function checkRecipeFiles(browser, url, binary) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-import-"));
  const sample = (name, width, height) => {
    const file = path.join(dir, name + ".png");
    execFileSync(binary, ["sample", "--width", String(width), "--height", String(height), "-o", file]);
    return file;
  };
  const recipe = (...operations) => JSON.stringify({version: 1, strip_metadata: true, operations});
  const crop = recipe({op: "crop", x: 0, y: 0, width: 24, height: 16});
  const gray = recipe({op: "grayscale"});
  const draft = '  {\n "名称":"草稿",\n "operations": [\n  ';
  try {
    const first = sample("first", 96, 64);
    const second = sample("second", 80, 48);
    const damaged = path.join(dir, "bad.png");
    fs.writeFileSync(damaged, "broken");
    const file = path.join(dir, "same.json");
    const original = fs.readFileSync(second);
    for (const [locale, theme, width] of [["zh-CN", "dark", 320], ["en-US", "light", 390]]) {
      const page = await browser.newPage({locale, viewport: {width, height: 844}});
      const el = id => page.locator("#" + id);
      const editor = el("recipeJsonArea");
      const input = el("recipeFileInput");
      const validations = [];
      page.on("request", request => {
        if (request.url().endsWith("/api/recipe/validate")) validations.push(request.postData());
      });
      const choose = async text => {
        fs.writeFileSync(file, text);
        await input.setInputFiles(file);
        assert.equal(await input.inputValue(), "");
      };
      const load = async file => {
        await el("fileInput").setInputFiles(file);
        await page.waitForFunction(name => document.querySelector("#sourceFilename").textContent === name, path.basename(file));
      };
      const holdRead = async () => {
        await page.evaluate(() => {
          const read = File.prototype.text;
          File.prototype.text = async function () {
            File.prototype.text = read;
            const text = await read.call(this);
            await new Promise(resolve => { window.releaseRead = resolve; });
            return text;
          };
        });
        await choose(crop);
        await page.waitForFunction(() => window.releaseRead);
      };
      const release = key => page.evaluate(async key => {
        window[key]();
        window[key] = null;
        await new Promise(resolve => requestAnimationFrame(resolve));
      }, key);
      const snapshot = () => page.evaluate(key => ({
        source: document.querySelector("#sourceFilename").textContent,
        history: document.querySelector("#historyCounter").textContent,
        editor: document.querySelector("#recipeJsonArea").value,
        saved: JSON.parse(sessionStorage.getItem(key)),
        preview: document.querySelector("#afterImg").src,
        warning: document.querySelector("#errorBannerText").textContent,
      }), tabDraftKey);
      try {
        await page.goto(url + "?theme=" + theme);
        await load(first);
        await page.locator('[data-tab="history"]').click();
        await editor.fill(draft);
        await choose("{bad");
        await el("errorBanner").waitFor();
        assert.equal(await editor.inputValue(), draft);
        assert.equal(await el("savedDrafts").locator("button").count(), 0);
        await choose(gray);
        await el("toast").waitFor();
        const drafts = el("savedDrafts").locator("button");
        assert.equal(await drafts.count(), 1);
        await drafts.first().click();
        assert.equal(await editor.inputValue(), draft);
        assert.equal(await page.evaluate(key => sessionStorage.getItem(key), tabDraftKey), null);
        await page.reload();
        await load(first);
        await page.locator('[data-tab="history"]').click();
        assert.equal(await drafts.count(), 0);
        assert.ok(await el("enableTabDraft").isVisible());
        validations.length = 0;
        await editor.fill(draft);
        await el("enableTabDraft").click();
        await holdRead();
        await choose(gray);
        await el("toast").waitFor();
        const committed = await snapshot();
        assert.equal(committed.history, "2/2");
        assert.deepEqual(JSON.parse(committed.editor).operations, JSON.parse(gray).operations);
        await release("releaseRead");
        assert.deepEqual(await snapshot(), committed);
        assert.deepEqual(validations, [gray]);
        await el("savedDrafts").locator("button").first().click();
        assert.equal(await editor.inputValue(), draft);
        await holdNextResponse(page, "/api/recipe/validate");
        await choose(crop);
        await page.waitForFunction(() => window.heldResponse === 200);
        await editor.fill(draft + "继续编辑");
        const edited = await snapshot();
        await release("releaseResponse");
        assert.deepEqual(await snapshot(), edited);
        await choose("{bad");
        await el("errorBanner").waitFor();
        assert.equal(await editor.inputValue(), edited.editor);
        await choose(gray);
        await el("toast").waitFor();
        assert.ok(await el("errorBanner").isHidden());
        await editor.fill(draft);
        await holdRead();
        await holdNextProcess(page);
        await el("fileInput").setInputFiles(second);
        await page.waitForFunction(() => window.heldResponse === 200);
        const pending = await snapshot();
        await release("releaseRead");
        assert.deepEqual(await snapshot(), pending);
        assert.deepEqual(validations, [gray, crop, "{bad", gray]);
        await release("releaseResponse");
        await page.waitForFunction(() => document.querySelector("#sourceFilename").textContent === "second.png");
        const result = await snapshot();
        assert.equal(result.editor, draft);
        assert.equal(result.saved, draft);
        assert.equal(result.history, "2/2");
        const download = page.waitForEvent("download");
        await el("exportBtn").click();
        const bytes = fs.readFileSync(await (await download).path());
        const output = path.join(dir, "expected.png");
        fs.writeFileSync(file, gray);
        execFileSync(binary, ["apply", "-i", second, "-o", output, "-r", file, "--overwrite"]);
        assert.deepEqual(bytes, fs.readFileSync(output));
        assert.deepEqual(bytes, Buffer.from(result.preview.split(",")[1], "base64"));
        assert.deepEqual(fs.readFileSync(second), original);

        const failReplacement = async () => {
          await el("fileInput").setInputFiles(damaged);
          await el("errorBanner").waitFor();
          return el("errorBannerText").innerText();
        };
        assert.doesNotMatch(await failReplacement(), /未应用|not applied/);
        await holdRead();
        const before = await snapshot();
        const warning = await failReplacement();
        assert.match(warning, locale === "zh-CN" ? /原图已保留.*未应用.*重新选择配方文件/ :
          /Original image kept.*not applied.*Choose the recipe file again/);
        await release("releaseRead");
        assert.deepEqual(await snapshot(), {...before, warning});
        assert.deepEqual(validations, [gray, crop, "{bad", gray]);
        await choose(crop);
        await el("toast").waitFor();
        assert.ok(await el("errorBanner").isHidden());
        await editor.fill(gray);
        await holdNextProcess(page, true);
        await el("applyJsonBtn").click();
        await page.waitForFunction(() => window.heldResponse === 200);
        assert.match(await failReplacement(), locale === "zh-CN" ? /未应用.*校验并应用 JSON/ :
          /not applied.*Retry Validate & Apply JSON/);
        await release("releaseResponse");
        assert.equal(await editor.inputValue(), gray);
        await el("applyJsonBtn").click();
        await el("toast").waitFor();
        assert.ok(await el("errorBanner").isHidden());
        assert.equal(await el("historyCounter").innerText(), "4/4");
        await holdRead();
        await editor.fill(draft);
        assert.doesNotMatch(await failReplacement(), /未应用|not applied/);
        await release("releaseRead");
        await holdRead();
        await el("fileInput").setInputFiles([]);
        await release("releaseRead");
        await el("toast").waitFor();
        assert.equal(await el("historyCounter").innerText(), "5/5");
        assert.deepEqual(validations, [gray, crop, "{bad", gray, crop, gray, gray, crop]);
      } finally {
        await page.close();
      }
    }
  } finally {
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

async function checkSourceChange(browser, url, binary, locale) {
  const chinese = locale === "zh-CN";
  const page = await browser.newPage({locale, viewport: {width: 1440, height: 900}});
  const el = id => page.locator("#" + id);
  const click = id => el(id).click();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-source-"));
  const sample = (name, width, height) => {
    const input = path.join(dir, name + ".png");
    execFileSync(binary, ["sample", "--width", String(width), "--height", String(height), "-o", input]);
    return input;
  };
  const crop = {op: "crop", x: 0, y: 0, width: 48, height: 32};
  const recipe = (...operations) => JSON.stringify({version: 1, strip_metadata: true, operations});
  const valid = recipe(crop);
  const original = recipe();
  const state = () => page.evaluate(() => ({
    file: document.querySelector("#fileMeta").textContent,
    before: document.querySelector("#beforeImg").src,
    after: document.querySelector("#afterImg").src,
    dims: document.querySelector("#metricDims").textContent,
    history: document.querySelector("#historyCounter").textContent,
    draft: document.querySelector("#recipeJsonArea").value,
    pipeline: document.querySelector("#pipelineList").textContent,
    steps: document.querySelector("#stepTimings").childElementCount,
    status: document.querySelector("#applyStateBadge").textContent,
    settings: ["ctrlTargetKb", "ctrlJpegQuality", "exportFormat"].map(id => document.getElementById(id).value),
  }));
  const load = async input => {
    await el("fileInput").setInputFiles(input);
    await page.waitForFunction(name => document.querySelector("#fileMeta").textContent.startsWith(name + " ·") &&
      ["APPLIED", "已应用"].includes(document.querySelector("#applyStateBadge").textContent), path.basename(input));
  };
  const checkBytes = async (input, json, dims, history, fallback = false) => {
    const current = await state();
    const [target, quality, format] = current.settings;
    const ext = format === "jpeg" ? "jpg" : format;
    const output = path.join(dir, "output." + ext);
    const file = path.join(dir, "recipe.json");
    fs.writeFileSync(file, json);
    const args = ["apply", "-i", input, "-o", output, "-r", file, "--overwrite", "--quality", quality];
    if (target) args.push("--target-kb", target);
    execFileSync(binary, args);
    const expected = fs.readFileSync(output);
    assert.equal(current.dims, dims);
    assert.equal(current.history, history);
    assert.equal(current.steps, JSON.parse(json).operations.length);
    assert.deepEqual(Buffer.from(current.after.split(",")[1], "base64"), expected);
    assert.deepEqual(await el("beforeImg").evaluate(async img => {
      await img.decode();
      return [img.naturalWidth, img.naturalHeight];
    }), dims.split(" → ")[0].split("×").map(Number));
    const download = page.waitForEvent("download");
    await click("exportBtn");
    if (fallback) await click("confirmCropExport");
    const saved = await download;
    assert.equal(saved.suggestedFilename(), path.parse(input).name + "-pixelpatch." + ext);
    assert.deepEqual(fs.readFileSync(await saved.path()), expected);
    console.log(locale, dims, history, "preview, export and CLI match", createHash("sha256").update(expected).digest("hex"));
  };
  const pause = async input => {
    await holdNextProcess(page);
    await el("fileInput").setInputFiles(input);
    await page.waitForFunction(() => window.heldResponse);
    return page.evaluate(() => window.heldResponse);
  };
  const release = () => page.evaluate(async () => {
    window.releaseResponse();
    await new Promise(resolve => setTimeout(resolve, 0));
  });
  try {
    const large = sample("large", 96, 64);
    const small = sample("small", 32, 32);
    const compatible = sample("wide", 80, 48);
    await page.goto(url);
    await page.locator('[data-tab="history"]').click();
    await load(large);
    await el("recipeJsonArea").fill(valid);
    await click("applyJsonBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "96×64 → 48×32");
    const cropped = await state();
    assert.equal(await pause(small), 400);
    assert.deepEqual(await state(), cropped);
    await checkBytes(large, valid, "96×64 → 48×32", "2/2");
    await release();
    await el("errorBanner").waitFor();
    assert.match(await el("errorBannerText").innerText(), chinese ? /裁剪区域.*32×32.*草稿/ : /Invalid crop rectangle.*32x32.*draft/);
    assert.match(await el("restoreRecipeBtn").innerText(), chinese ? /恢复上一个配方/ : /Restore previous recipe/);
    assert.ok(await el("undoBtn").isDisabled());
    assert.ok(await el("redoBtn").isDisabled());
    assert.deepEqual(JSON.parse((await state()).draft).operations, [crop]);
    assert.deepEqual((await state()).settings, cropped.settings);
    await checkBytes(small, original, "32×32", "1/1", true);
    await click("studioLanguageBtn");
    assert.match(await el("errorBannerText").innerText(), chinese ? /draft/ : /草稿/);
    assert.match(await el("restoreRecipeBtn").innerText(), chinese ? /Restore previous recipe/ : /恢复上一个配方/);
    await click("studioLanguageBtn");
    await click("applyJsonBtn");
    await page.waitForFunction(() => /Recipe JSON error|配方 JSON 错误/.test(document.querySelector("#errorBannerText").textContent));
    await checkBytes(small, original, "32×32", "1/1", true);
    await load(large);
    await el("recipeJsonArea").fill("new draft");
    await click("restoreRecipeBtn");
    assert.deepEqual(JSON.parse((await state()).draft).operations, [crop]);
    await click("applyJsonBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "96×64 → 48×32");
    await load(compatible);
    await checkBytes(compatible, valid, "80×48 → 48×32", "2/2");
    await click("undoBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "80×48");
    await checkBytes(compatible, original, "80×48", "1/2");
    await click("redoBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "80×48 → 48×32");
    for (const [stale, status] of [[small, 400], [large, 200]]) {
      assert.equal(await pause(stale), status);
      await load(stale === large ? compatible : large);
      const latest = await state();
      await release();
      assert.deepEqual(await state(), latest);
      assert.ok(await el("errorBanner").isHidden());
    }
    const stable = await state();
    await el("fileInput").setInputFiles({name: "broken.png", mimeType: "image/png", buffer: Buffer.from("broken")});
    await el("errorBanner").waitFor();
    assert.deepEqual(await state(), stable);
    await page.route("**/api/process", route => route.abort("connectionrefused"), {times: 1});
    await el("fileInput").setInputFiles(large);
    await page.waitForFunction(() => /PixelPatch/.test(document.querySelector("#errorBannerText").textContent));
    assert.deepEqual(await state(), stable);
    // A failed fallback must leave the previous source and crop exportable.
    await click("errorDismissBtn");
    assert.equal(await pause(small), 400);
    await page.route("**/api/process", route => route.abort("connectionrefused"), {times: 1});
    await release();
    await page.waitForFunction(() => /PixelPatch/.test(document.querySelector("#errorBannerText").textContent));
    assert.deepEqual(await state(), stable);
    await checkBytes(compatible, valid, "80×48 → 48×32", "2/2");
    await load(large);
    await checkBytes(large, valid, "96×64 → 48×32", "2/2");
    // A newer edit on the old source supersedes an in-flight crop failure.
    assert.equal(await pause(small), 400);
    const revised = recipe({...crop, width: 24});
    await el("recipeJsonArea").fill(revised);
    await click("applyJsonBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "96×64 → 24×32");
    await release();
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "32×32 → 24×32");
    await checkBytes(small, revised, "32×32 → 24×32", "2/2");
    assert.ok(await el("errorBanner").isHidden());
    // A redo branch valid on the old source must never be offered on a new one.
    await load(large);
    await el("recipeJsonArea").fill(valid);
    await click("applyJsonBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "96×64 → 48×32");
    await click("undoBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "96×64 → 24×32");
    assert.ok(await el("redoBtn").isEnabled());
    await load(small);
    assert.ok(await el("redoBtn").isDisabled());
    await checkBytes(small, revised, "32×32 → 24×32", "2/2");
    await load(large);
    await el("exportFormat").selectOption("jpeg");
    await page.locator('[data-tab="adjust"]').click();
    for (const [id, value] of [["ctrlTargetKb", "20"], ["ctrlJpegQuality", "82"]]) {
      await el(id).fill(value);
      await el(id).dispatchEvent("change");
    }
    await page.locator('[data-tab="history"]').click();
    await el("recipeJsonArea").fill(valid);
    await click("applyJsonBtn");
    await page.waitForFunction(() => document.querySelector("#metricDims").textContent === "96×64 → 48×32");
    await el("recipeJsonArea").fill("unfinished JSON");
    await load(small);
    assert.equal((await state()).draft, "unfinished JSON");
    assert.deepEqual((await state()).settings, ["20", "82", "jpeg"]);
    await checkBytes(small, original, "32×32", "1/1", true);
    // A late recipe import cannot apply a crop validated against the old image.
    await load(large);
    await holdNextProcess(page, true);
    await el("recipeJsonArea").fill(valid);
    await click("applyJsonBtn");
    await page.waitForFunction(() => window.heldResponse === 200);
    await load(small);
    const latest = await state();
    await release();
    assert.deepEqual(await state(), latest);
    assert.ok(await el("errorBanner").isHidden());
    await checkBytes(small, original, "32×32", "1/1");
    assert.deepEqual(errors, []);

    // Restore both versions in either order, including after another edit.
    const shortCrop = recipe({...crop, x: 4, y: 5, width: 16, height: 12});
    const draft = " \n" + JSON.stringify(JSON.parse(shortCrop), null, "\t") + "\n  ";
    const unfinished = " \t{\n  \"operations\": [\n  ";
    const edit = el("recipeJsonArea");
    const restoreDraft = async text => {
      const button = el("savedDrafts").locator("button");
      const index = (await button.evaluateAll(nodes => nodes.map(node => node.title))).indexOf(text);
      assert.ok(index >= 0);
      await button.nth(index).click();
      assert.equal(await edit.inputValue(), text);
    };
    const applyFor = async dims => {
      await click("applyJsonBtn");
      await page.waitForFunction(expected => document.querySelector("#metricDims").textContent === expected, dims);
    };
    await el("exportFormat").selectOption("png");
    await load(large);
    await edit.fill(valid);
    await applyFor("96×64 → 48×32");
    for (const recipeFirst of [true, false]) {
      await edit.fill(draft);
      await load(small);
      assert.equal(await edit.inputValue(), draft);
      if (recipeFirst) {
        const before = await state();
        await click("restoreRecipeBtn");
        assert.deepEqual(JSON.parse(await edit.inputValue()).operations, [crop]);
        await click("applyJsonBtn");
        await page.waitForFunction(() => /Recipe JSON error|配方 JSON 错误/.test(document.querySelector("#errorBannerText").textContent));
        await edit.fill(unfinished);
        await click("restoreRecipeBtn");
        await click("restoreRecipeBtn");
        await click("studioLanguageBtn");
        await restoreDraft(unfinished);
        await edit.fill("   ");
        await restoreDraft(draft);
        await restoreDraft("   ");
        await restoreDraft(draft);
        await click("studioLanguageBtn");
        assert.deepEqual(await state(), before);
        await checkBytes(small, original, "32×32", "1/1", true);
      }
      await applyFor("32×32 → 16×12");
      await checkBytes(small, shortCrop, "32×32 → 16×12", "2/2");
      await load(large);
      await click("restoreRecipeBtn");
      await applyFor("96×64 → 48×32");
      await checkBytes(large, valid, "96×64 → 48×32", "3/3");
      await restoreDraft(draft);
      await restoreDraft(unfinished);
      await click("restoreRecipeBtn");
    }
    assert.deepEqual(errors, []);
  } finally {
    await page.close();
    fs.rmSync(dir, {recursive: true, force: true});
  }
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

    const hold = () => holdNextProcess(page, true);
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


async function checkBatchOutcomeFilter(browser, url) {
  const page = await browser.newPage({locale: "zh-CN", viewport: {width: 365, height: 740}, hasTouch: true});
  const el = id => page.locator("#" + id);
  const requests = [];
  page.on("request", r => { if (r.url().includes("/api/")) requests.push(r.url()); });
  try {
    await page.goto(url);
    await page.locator('[data-surface="batch"]').tap();
    // Scope guard: Export Pack keeps its 3 filters and Standalone Audit stays untouched.
    assert.equal(await page.locator("[data-pack-filter]").count(), 3);
    assert.equal(await page.locator("#standaloneAuditResults [data-batch-filter]").count(), 0);

    const sample = await (await page.request.get(url + "/api/sample")).body();
    const cover = {name: "封面.png", mimeType: "image/png", buffer: sample};
    const bad = {name: "第36张.png", mimeType: "image/png", buffer: Buffer.from("bad")};
    const select = files => el("batchFilesInput").setInputFiles(files);
    const run = async () => {
      const response = page.waitForResponse("**/api/batch");
      await el("runWebBatchBtn").tap();
      const data = await (await response).json();
      await el("batchResults").waitFor();
      return data;
    };

    await el("auditMaxKbInput").fill("1");
    await el("auditMaxKbInput").press("Tab");
    await select([cover, cover, bad]);
    const mixed = await run();
    assert.equal(mixed.succeeded, 2);
    assert.equal(mixed.failed, 1);
    assert.equal(mixed.audit.failed, 3);
    assert.equal(await el("batchAuditCounts").innerText(), "已生成图片：0 通过 · 0 警告 · 2 失败");
    assert.match(await el("batchMetaText").innerText(), /^已生成 2 张 · 未生成 1 张 · /);
    assert.equal(await el("batchAuditStatus").innerText(), "失败");
    assert.deepEqual(await page.locator("[data-batch-filter]").allInnerTexts(), ["全部 3", "需关注 3", "未生成 1", "通过 0"]);
    assert.ok(await el("batchFilterNote").isHidden());
    // Each card carries exactly one status and never restates it.
    assert.deepEqual(await el("batchItemList").locator(".variant-tile").evaluateAll(tiles =>
      tiles.map(tile => tile.querySelectorAll(".audit-pill, .batch-outcome").length)), [1, 1, 1]);
    assert.deepEqual(await el("batchItemList").locator(".audit-pill").allInnerTexts(), ["审计未通过", "审计未通过", "未生成"]);
    assert.doesNotMatch(await el("batchItemList").innerText(), /未生成输出|已生成/);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);

    // Attention keeps both generated-but-audit-failed (downloadable) and not-generated items distinct.
    await page.locator('[data-batch-filter="attention"]').tap();
    assert.equal(await page.locator('[data-batch-filter="attention"]').getAttribute("aria-pressed"), "true");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 3);
    assert.equal(await el("batchItemList").locator(".variant-tile.tile-not-generated").count(), 1);
    assert.equal(await el("batchItemList").locator("button").count(), 2);
    const attentionText = await el("batchItemList").innerText();
    assert.match(attentionText, /#1 封面\.png.*审计未通过.*下载 #1/s);
    assert.match(attentionText, /#2 封面\.png.*审计未通过.*下载 #2/s);
    assert.match(attentionText, /#3 第36张\.png.*未生成.*处理失败/s);
    assert.match(await el("batchFilterNote").innerText(), /^显示 3\/3 项。ZIP 和下载不受筛选影响。\s*显示全部$/);

    // Keyboard activation of "Not generated" preserves focus, original #3, and excludes generated cards from view only.
    const notGenBtn = page.locator('[data-batch-filter="not-generated"]');
    await notGenBtn.focus();
    await notGenBtn.press("Enter");
    assert.equal(await page.evaluate(() => document.activeElement?.dataset?.batchFilter), "not-generated");
    assert.equal(await notGenBtn.getAttribute("aria-pressed"), "true");
    assert.equal(await page.locator('[data-batch-filter="attention"]').getAttribute("aria-pressed"), "false");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 1);
    assert.equal(await el("batchItemList").locator("button").count(), 0);
    assert.match(await el("batchItemList").innerText(), /^#3 第36张\.png/s);
    assert.doesNotMatch(await el("batchItemList").innerText(), /封面\.png/);
    assert.match(await el("batchFilterNote").innerText(), /^显示 1\/3 项/);

    // Show all restores the full list and moves focus to the All filter.
    await el("batchFilterNote").locator("[data-show-all]").tap();
    assert.equal(await page.evaluate(() => document.activeElement?.dataset?.batchFilter), "all");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 3);
    assert.ok(await el("batchFilterNote").isHidden());

    // Review failed files keeps the chosen results filter.
    await el("batchQueueInfo").locator(".queue-failures").tap();
    assert.equal(await page.locator('[data-batch-filter="all"]').getAttribute("aria-pressed"), "true");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 3);

    // A long name stays on one line, keeps its badge visible and exposes the full name.
    const longName = "订单-" + "超长文件名".repeat(12) + ".png";
    await select([{...cover, name: longName}, bad]);
    await run();
    await page.locator('[data-batch-filter="all"]').tap();
    const head = el("batchItemList").locator(".variant-tile-head").first();
    assert.equal(await head.locator(".tile-name").getAttribute("title"), longName);
    const fits = await head.evaluate(node => {
      const box = node.getBoundingClientRect(), pill = node.querySelector(".audit-pill").getBoundingClientRect();
      const name = node.querySelector(".tile-name");
      return {pillInside: pill.right <= box.right + 0.5 && pill.left >= box.left,
        oneRow: Math.abs(pill.top - name.getBoundingClientRect().top) < 12, clipped: name.scrollWidth > name.clientWidth};
    });
    assert.deepEqual(fits, {pillInside: true, oneRow: true, clipped: true});
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    await select([cover, cover, bad]);
    await run();
    await notGenBtn.tap();

    // Offline language switch, dark theme at 320px, and ZIP download unchanged by active filter.
    const beforeOffline = requests.length;
    await page.context().setOffline(true);
    await el("studioLanguageBtn").tap();
    await el("studioThemeBtn").tap();
    await page.setViewportSize({width: 320, height: 740});
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
    assert.equal(await el("batchAuditCounts").innerText(), "Generated images: 0 pass · 0 warn · 2 fail");
    assert.match(await el("batchMetaText").innerText(), /^2 generated · 1 not generated · /);
    assert.deepEqual(await page.locator("[data-batch-filter]").allInnerTexts(), ["All 3", "Attention 3", "Not generated 1", "Pass 0"]);
    assert.match(await el("batchItemList").innerText(), /^#3 第36张\.png\s*Not generated\s*processing_failed/is);
    assert.match(await el("batchFilterNote").innerText(), /^Showing 1 of 3\. ZIPs and downloads are not filtered\.\s*Show all$/);
    assert.match(await el("batchBundleInfo").innerText(), /^Successful images: 2 · Audit JSON · Contact sheet$/);

    const zipEvent = page.waitForEvent("download");
    await el("downloadBatchZipBtn").tap();
    const zipEntries = JSON.parse(execFileSync("python3", ["-c", `
import json,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    print(json.dumps(z.namelist()))
`, await (await zipEvent).path()]));
    assert.equal(zipEntries.length, 2);
    assert.ok(zipEntries.every(name => !name.includes("36")));

    // Switch back to Attention offline: generated audit-failed items are still downloadable.
    await page.locator('[data-batch-filter="attention"]').tap();
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 3);
    assert.equal(await el("batchItemList").locator("button").count(), 2);
    assert.match(await el("batchItemList").innerText(), /#1 封面\.png.*Audit FAIL.*Download #1/is);
    assert.equal(requests.length, beforeOffline);
    await page.context().setOffline(false);

    // New selection resets the batch filter to All so unrelated tasks never inherit a stale filter.
    await notGenBtn.tap();
    await select([cover, cover]);
    await run();
    assert.equal(await page.locator('[data-batch-filter="all"]').getAttribute("aria-pressed"), "true");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 2);
    assert.ok(await el("batchFilterNote").isHidden());
    assert.ok(await el("batchEmptyFilterNotice").isHidden());

    // Empty state on "Not generated" when all items generated (even though all failed audit).
    await notGenBtn.tap();
    assert.equal(await el("batchItemList").innerText(), "Every image in this batch was generated.");
    assert.match(await el("batchFilterNote").innerText(), /^Showing 0 of 2\./);
    // A filter tap explains the empty list beside the list, never twice.
    assert.ok(await el("batchEmptyFilterNotice").isHidden());
    assert.equal(await el("batchResults").locator("[data-show-all]:visible").count(), 1);
    // The action keeps one line while the note wraps beside it at 320px.
    const action = el("batchFilterNote").locator("[data-show-all]");
    assert.deepEqual(await action.evaluate(node => {
      const range = document.createRange();
      range.selectNodeContents(node);
      const lines = new Set([...range.getClientRects()].map(rect => Math.round(rect.top)));
      return {lines: lines.size, fits: node.scrollWidth <= node.clientWidth};
    }), {lines: 1, fits: true});
    await el("studioLanguageBtn").tap();
    assert.equal(await el("batchItemList").innerText(), "本批图片全部已生成。");
    assert.ok(await el("batchEmptyFilterNotice").isHidden());
    await page.locator('[data-batch-filter="attention"]').tap();
    assert.ok(await el("batchEmptyFilterNotice").isHidden());
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 2);
    assert.equal(await el("batchItemList").locator("button").count(), 2);

    // Continuation batch resets filter to All and preserves original #25 / #26 positions.
    await notGenBtn.tap();
    await select([...Array(24).fill(cover), cover, bad]);
    await run();
    await notGenBtn.tap();
    await el("batchQueueInfo").locator(".queue-advance").tap();
    const cont = await run();
    assert.equal(cont.succeeded, 1);
    assert.equal(cont.failed, 1);
    assert.equal(await page.locator('[data-batch-filter="all"]').getAttribute("aria-pressed"), "true");
    assert.ok(await el("batchEmptyFilterNotice").isHidden());
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 2);
    assert.match(await el("batchItemList").innerText(), /#25 封面\.png.*审计未通过.*下载 #25/s);
    assert.match(await el("batchItemList").innerText(), /#26 第36张\.png.*未生成.*处理失败/s);
    await notGenBtn.tap();
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 1);
    assert.match(await el("batchItemList").innerText(), /^#26 第36张\.png/s);
    assert.match(await el("batchFilterNote").innerText(), /^显示 1\/2 项/);
    assert.ok(await el("batchEmptyFilterNotice").isHidden());

    // Continuation batch where all files pass starts directly on All (no 0/2 empty list).
    await select([cover, bad, ...Array(22).fill(cover), cover, cover]);
    await run();
    await notGenBtn.tap();
    await el("batchQueueInfo").locator(".queue-advance").tap();
    const contPass = await run();
    assert.equal(contPass.succeeded, 2);
    assert.equal(contPass.failed, 0);
    assert.equal(await page.locator('[data-batch-filter="all"]').getAttribute("aria-pressed"), "true");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 2);
    assert.match(await el("batchItemList").innerText(), /#25 封面\.png.*#26 封面\.png/s);

    // Same-batch offline disconnect recovery preserves active filter and original positions.
    await select([cover, bad]);
    const sameMixed = await run();
    await notGenBtn.tap();
    await page.context().setOffline(true);
    try {
      for (let i = 0; i < 2; i++) {
        const failedReq = page.waitForEvent("requestfailed", r => r.url().endsWith("/api/batch"));
        await el("runWebBatchBtn").tap();
        await failedReq;
        await el("batchResults").waitFor();
        assert.equal(await notGenBtn.getAttribute("aria-pressed"), "true");
        assert.equal(await el("batchItemList").locator(".variant-tile").count(), 1);
        assert.match(await el("batchItemList").innerText(), /^#2 第36张\.png/s);
      }
      const offlineZip = page.waitForEvent("download");
      await el("downloadBatchZipBtn").tap();
      const offlineNames = JSON.parse(execFileSync("python3", ["-c", `
import json,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    print(json.dumps(z.namelist()))
`, await (await offlineZip).path()]));
      assert.equal(offlineNames.length, 1);
      assert.equal(Number(offlineNames[0].split("-")[0]), 1);
    } finally {
      await page.context().setOffline(false);
    }

    // Recoverable crop failure: (a) single-item retry resets filter to All; (b) same-batch rerun keeps filter with reachable top Show all.
    await page.setViewportSize({width: 320, height: 632});
    await el("fileInput").setInputFiles(cover);
    await el("exportBtn").waitFor();
    await page.waitForSelector("#exportBtn:enabled");
    const smallB64 = await page.evaluate(async () => {
      const resp = await fetch("/api/sample");
      const fd = new FormData();
      fd.append("image", await resp.blob(), "small.png");
      fd.append("recipe", JSON.stringify({version: 1, name: "s", operations: [{op: "resize", width: 120, height: 90, fit: "exact"}], strip_metadata: true}));
      const r = await fetch("/api/process", {method: "POST", body: fd});
      return (await r.json()).image_base64;
    });
    const smallImg = {name: "小图.png", mimeType: "image/png", buffer: Buffer.from(smallB64, "base64")};
    const applyOps = async ops => {
      await page.locator('[data-surface="single"]').tap();
      await page.locator('[data-tab="history"]').tap();
      await el("recipeJsonArea").fill(JSON.stringify({version: 1, name: "r", operations: ops, strip_metadata: true}));
      const proc = page.waitForResponse("**/api/process");
      await el("applyJsonBtn").tap();
      await proc;
      await page.locator('[data-surface="batch"]').tap();
    };

    // (a) Single-item retry after selecting Not generated shows #2 immediately when retry succeeds.
    await applyOps([{op: "crop", x: 0, y: 0, width: 200, height: 200}]);
    await select([cover, smallImg]);
    const cropRun = await run();
    assert.equal(cropRun.succeeded, 1);
    assert.equal(cropRun.failed, 1);
    await notGenBtn.tap();
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 1);
    await el("batchQueueInfo").locator(".queue-failures").tap();
    await el("batchQueueInfo").locator(".queue-retry").first().tap();
    await applyOps([{op: "resize", width: 100, height: 80, fit: "exact"}]);
    const retryOk = await run();
    assert.equal(retryOk.succeeded, 1);
    assert.equal(await page.locator('[data-batch-filter="all"]').getAttribute("aria-pressed"), "true");
    assert.ok(await el("batchEmptyFilterNotice").isHidden());
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 1);
    assert.match(await el("batchItemList").innerText(), /^#2 小图\.png.*下载 #2/s);

    // (b) Same-batch in-place rerun preserves Not generated filter and surfaces reachable Show all at top of results.
    await applyOps([{op: "crop", x: 0, y: 0, width: 200, height: 200}]);
    await select([cover, smallImg]);
    await run();
    await notGenBtn.tap();
    await applyOps([{op: "resize", width: 100, height: 80, fit: "exact"}]);
    const inPlaceOk = await run();
    assert.equal(inPlaceOk.succeeded, 2);
    assert.equal(await notGenBtn.getAttribute("aria-pressed"), "true");
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 0);
    assert.ok(await el("batchEmptyFilterNotice").isVisible());
    assert.match(await el("batchEmptyFilterNotice").innerText(), /^「未生成」筛选在 2 项结果中没有匹配。ZIP 和下载不受筛选影响。\s*显示全部$/);
    // One notice and one action: the list note stays hidden while the top notice explains the run.
    assert.ok(await el("batchFilterNote").isHidden());
    assert.equal(await el("batchResults").locator("[data-show-all]:visible").count(), 1);
    const topAction = el("batchEmptyFilterNotice").locator("[data-show-all]");
    assert.deepEqual(await topAction.evaluate(node => {
      const range = document.createRange();
      range.selectNodeContents(node);
      return new Set([...range.getClientRects()].map(rect => Math.round(rect.top))).size;
    }), 1);
    const topPos = await el("batchEmptyFilterNotice").evaluate(node => {
      const r = node.getBoundingClientRect();
      return {top: Math.round(r.top), bottom: Math.round(r.bottom), vh: innerHeight, overflow: document.documentElement.scrollWidth - innerWidth};
    });
    assert.equal(topPos.overflow, 0);
    assert.ok(topPos.top >= 0 && topPos.bottom <= topPos.vh, `expected top notice in viewport, got ${JSON.stringify(topPos)}`);
    // Switching language redraws the same notice in place without moving it below the list or adding a second action.
    await el("studioLanguageBtn").tap();
    assert.match(await el("batchEmptyFilterNotice").innerText(), /^Not generated matches none of the 2 results\. ZIPs and downloads are not filtered\.\s*Show all$/);
    await el("studioLanguageBtn").tap();
    assert.ok(await el("batchFilterNote").isHidden());
    // Offline keyboard Show all from top notice restores all cards and focuses All filter.
    await page.context().setOffline(true);
    const beforeTopShowAll = requests.length;
    const topShowAll = el("batchEmptyFilterNotice").locator("[data-show-all]");
    await topShowAll.focus();
    await topShowAll.press("Enter");
    assert.equal(requests.length, beforeTopShowAll);
    assert.equal(await page.evaluate(() => document.activeElement?.dataset?.batchFilter), "all");
    assert.ok(await el("batchEmptyFilterNotice").isHidden());
    assert.ok(await el("batchFilterNote").isHidden());
    assert.equal(await el("batchItemList").locator(".variant-tile").count(), 2);
    assert.match(await el("batchItemList").innerText(), /#1 封面\.png.*#2 小图\.png/s);
    await page.context().setOffline(false);
    console.log("Batch outcome badges, not-generated filter, offline ZIP, empty state, retry reset and top Show all passed");
  } finally {
    await page.close();
  }
}

async function main() {
  const binary = process.argv[2] || "target/release/pixelpatch";
  const server = spawn(binary, ["serve", "--port", "0"]);
  let browser;
  await runWithCleanup(async () => {
    await checkCleanupOrdering();
    const [data] = await once(server.stdout, "data");
    const url = data.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    const engine = process.argv[3];
    const browserType = engine ? {chromium, firefox, webkit}[engine] : chromium;
    downloadsDir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-studio-downloads-"));
    browser = await browserType.launch({headless: true, downloadsPath: downloadsDir});
    // Self-test hooks: make browser.close hang, with or without an earlier failure.
    const selftest = process.env.PIXELPATCH_STUDIO_SELFTEST;
    if (selftest) {
      browser.close = () => new Promise(() => {});
      if (selftest === "failure-and-hung-close") throw new Error("Self-test primary failure");
      return;
    }
    console.log(browserType.name(), browser.version());
    await checkBatchResults(browser, url, binary);
    await checkBatchOutcomeFilter(browser, url);
    await checkQueueDownloadLifecycle(browser, url);
    await checkAsyncBase64Lifecycle(browser, url);
    await checkBatchBundle(browser, url);
    await checkStandaloneMetadata(browser, url);
    await checkStandaloneAuditNames(browser, url, binary);
    await checkExtensionMismatch(browser, url);
    await checkExifOrientationRecovery(browser, url, binary);
    await checkMetadataSuggestions(browser, url);
    await checkBatchRetry(browser, url);
    await checkQueueJump(browser, url);
    await checkQueueKeyboard(browser, url);
    await checkToastFocus(browser, url);
    await checkExportNotice(browser, url);
    await checkExportRevision(browser, url);
    await checkPageExportNames(browser, url);
    await checkLongExportNames(browser, url);
    await checkMiddleExportNames(browser, url);
    await checkPreviousExport(browser, url);
    await checkQueueStatus(browser, url);
    await checkQueueRerun(browser, url);
    await checkSingleRecovery(browser, url);
    await checkPreviewRetry(browser, url);
    await checkPackNotice(browser, url, binary);
    await checkDownloadHelp(browser, url);
    await checkStandaloneAuditDownloadHelp(browser, url);
    await checkZipResponsiveness(browser, url);
    await checkPackBundle(browser, url);
    await checkPackValidity(browser, url, binary);
    await checkCropFallback(browser, url, binary);
    await checkSourceDetails(browser, url);
    await checkComposition(browser, url);
    await checkComposition(browser, url, true);
    await checkLocalSuggestion(browser, url);
    await checkKeepColor(browser, url);
    await checkSuggestionMode(browser, url);
    await checkSuggestionValidity(browser, url);
    await checkRecipeFiles(browser, url, binary);
    await checkRecipeToast(browser, url, binary);
    await checkRecipeDownloadNames(browser, url, binary);
    await checkBatchDownloadNames(browser, url);
    await checkNumberedBatchDownloads(browser, url);
    await checkEditorTextLoad(browser, url, "zh-CN", "dark", 320);
    await checkEditorTextLoad(browser, url, "en-US", "light", 365);
    if (engine === "firefox") await checkEditorTextSave(browser, url, binary, "en-US", "light", 365);
    if (engine === "webkit") await checkEditorTextSave(browser, url, binary, "zh-CN", "dark", 320);
    await checkBatchFormatReturn(browser, url);
    await checkQueueIdleRestore(browser, url);
    await checkQueueRestoreNeedsValidInputs(browser, url);
    if (engine) return;
    await check(await browser.newPage({viewport: {width: 1440, height: 900}}), url);
    await checkTheme(browser, url);
    await checkLanguages(browser, url);
    await checkDynamicLabels(browser, url);
    for (const locale of ["en-US", "zh-CN"]) {
      await checkTabDraft(browser, url, locale, "light", 1440);
      await checkTabDraft(browser, url, locale, "dark", 320);
      await checkTabDraftFailures(browser, url, locale);
      await checkSourceChange(browser, url, binary, locale);
      await checkEditorDraftsBeforeSync(browser, url, binary, locale, locale === "zh-CN" ? "dark" : "light", 365);
      await checkEditorTextSave(browser, url, binary, locale, locale === "zh-CN" ? "dark" : "light", locale === "zh-CN" ? 320 : 365);
      await checkCrop(browser, url, binary, locale);
    }
  }, [
    ["browser.close", () => browser?.close()],
    ["stopping the PixelPatch server", () => { server.kill(); }],
    ["removing the downloads folder", () => downloadsDir && fs.rmSync(downloadsDir, {recursive: true, force: true})],
  ]);
}
main().catch(error => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  // A hung browser can keep handles open after main settles. Exit within a
  // bound; Playwright stops the browsers it launched when the process exits.
  setTimeout(() => {
    console.error(`Forcing exit ${EXIT_GRACE_MS} ms after the run settled`);
    process.exit(process.exitCode ?? 1);
  }, EXIT_GRACE_MS).unref();
});
