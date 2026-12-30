(() => {
  const MAX_HISTORY = 40;
  const BATCH_LIMIT = 24;
  const BATCH_BODY_LIMIT = 128 * 1024 * 1024;
  const TAB_DRAFT_KEY = "pixelpatch_studio_tab_draft";
  const tabDraft = { enabled: false, pending: null, error: null, writeFailed: false };
  const composing = new Map();

  const initialRecipe = () => ({
    version: 1,
    name: "Original",
    strip_metadata: true,
    operations: [],
  });

  const state = {
    sourceBlob: null,
    sourceRequest: null,
    recoveryRecipe: null,
    cropFallback: false,
    editorText: "",
    savedDrafts: [],
    sourceName: "sample",
    sourceFilename: "sample.png",
    sourceUrl: null,
    sourceNumber: 0,
    sourceWidth: 0,
    sourceHeight: 0,
    presets: [],
    exportTemplates: [],
    auditProfiles: [],
    activePresetId: null,
    aiConfigured: null,
    pendingSuggestion: null,
    suggestionPrompt: null,
    suggestionSeq: 0,
    recipe: initialRecipe(),
    history: [
      {
        label: message("Initial (Original)"),
        timestamp: new Date().toLocaleTimeString([], { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" }),
        recipe: initialRecipe(),
        presetId: null,
        targetKb: "",
        quality: "90",
        exportFormat: "png",
      },
    ],
    historyIndex: 0,
    surface: "single",
    viewMode: "split",
    savedViewModeBeforePeek: null,
    debounceTimer: null,
    historyCommitTimer: null,
    processAbortController: null,
    processSeq: 0,
    importSeq: 0,
    pendingEdit: null,
    processStatus: "READY",
    previewFailure: null,
    lastReport: null,
    pack: null,
    lastPackFilter: "all",
    lastBatchFilter: "all",
  };

  const els = {
    versionPill: document.getElementById("versionPill"),
    workbench: document.getElementById("workbench"),
    intentForm: document.getElementById("intentForm"),
    intentInput: document.getElementById("intentInput"),
    suggestionMode: document.getElementById("suggestionMode"),
    drawerSuggestionMode: document.getElementById("drawerSuggestionMode"),
    aiSettingsBtn: document.getElementById("aiSettingsBtn"),
    aiDrawer: document.getElementById("aiDrawer"),
    localRulesOnly: document.getElementById("localRulesOnly"),
    closeAiDrawerBtn: document.getElementById("closeAiDrawerBtn"),
    aiUrlInput: document.getElementById("aiUrlInput"),
    aiModelInput: document.getElementById("aiModelInput"),
    aiKeyInput: document.getElementById("aiKeyInput"),
    undoBtn: document.getElementById("undoBtn"),
    redoBtn: document.getElementById("redoBtn"),
    panelUndoBtn: document.getElementById("panelUndoBtn"),
    panelRedoBtn: document.getElementById("panelRedoBtn"),
    historyCounter: document.getElementById("historyCounter"),
    historyTabCount: document.getElementById("historyTabCount"),
    historyStatusMeta: document.getElementById("historyStatusMeta"),
    historyList: document.getElementById("historyList"),
    fileInput: document.getElementById("fileInput"),
    editorTextInput: document.getElementById("editorTextInput"),
    loadEditorTextBtn: document.getElementById("loadEditorTextBtn"),
    recipeFileInput: document.getElementById("recipeFileInput"),
    sampleBtn: document.getElementById("sampleBtn"),
    openFileBtn: document.getElementById("openFileBtn"),
    emptyOpenBtn: document.getElementById("emptyOpenBtn"),
    emptySampleBtn: document.getElementById("emptySampleBtn"),
    emptyBatchBtn: document.getElementById("emptyBatchBtn"),
    exportFormat: document.getElementById("exportFormat"),
    exportBtn: document.getElementById("exportBtn"),
    studioLanguageBtn: document.getElementById("studioLanguageBtn"),
    studioThemeBtn: document.getElementById("studioThemeBtn"),
    studioThemeLabel: document.getElementById("studioThemeLabel"),
    studioThemeIcon: document.getElementById("studioThemeIcon"),
    errorBanner: document.getElementById("errorBanner"),
    errorBannerText: document.getElementById("errorBannerText"),
    errorDismissBtn: document.getElementById("errorDismissBtn"),
    previewRecovery: document.getElementById("previewRecovery"),
    previewRetryStatus: document.getElementById("previewRetryStatus"),
    retryPreviewBtn: document.getElementById("retryPreviewBtn"),
    surfaceSingle: document.getElementById("surfaceSingle"),
    surfaceBatch: document.getElementById("surfaceBatch"),
    viewModesBar: document.getElementById("viewModesBar"),
    presetList: document.getElementById("presetList"),
    suggestionBox: document.getElementById("suggestionBox"),
    suggestionSource: document.getElementById("suggestionSource"),
    suggestionRationale: document.getElementById("suggestionRationale"),
    suggestionTags: document.getElementById("suggestionTags"),
    suggestionHints: document.getElementById("suggestionHints"),
    suggestionFallback: document.getElementById("suggestionFallback"),
    applySuggestionBtn: document.getElementById("applySuggestionBtn"),
    dismissSuggestionBtn: document.getElementById("dismissSuggestionBtn"),
    pipelineList: document.getElementById("pipelineList"),
    pipelineCountMeta: document.getElementById("pipelineCountMeta"),
    resetRecipeBtn: document.getElementById("resetRecipeBtn"),
    recipeJsonArea: document.getElementById("recipeJsonArea"),
    tabDraftStatus: document.getElementById("tabDraftStatus"),
    enableTabDraft: document.getElementById("enableTabDraft"),
    restoreTabDraft: document.getElementById("restoreTabDraft"),
    clearTabDraft: document.getElementById("clearTabDraft"),
    restoreRecipeBtn: document.getElementById("restoreRecipeBtn"),
    savedDrafts: document.getElementById("savedDrafts"),
    editorDiffers: document.getElementById("editorDiffers"),
    saveEditorTextBtn: document.getElementById("saveEditorTextBtn"),
    applyJsonBtn: document.getElementById("applyJsonBtn"),
    copyJsonBtn: document.getElementById("copyJsonBtn"),
    loadRecipeFileBtn: document.getElementById("loadRecipeFileBtn"),
    saveRecipeIdBtn: document.getElementById("saveRecipeIdBtn"),
    saveRecipeFileBtn: document.getElementById("saveRecipeFileBtn"),
    dropStage: document.getElementById("dropStage"),
    sourceInfoBtn: document.getElementById("sourceInfoBtn"),
    activeRecipePill: document.getElementById("activeRecipePill"),
    emptyStage: document.getElementById("emptyStage"),
    compareViewport: document.getElementById("compareViewport"),
    beforeImg: document.getElementById("beforeImg"),
    afterImg: document.getElementById("afterImg"),
    beforeClip: document.getElementById("beforeClip"),
    splitDivider: document.getElementById("splitDivider"),
    splitSlider: document.getElementById("splitSlider"),
    beforeBadge: document.getElementById("beforeBadge"),
    afterBadge: document.getElementById("afterBadge"),
    metricDims: document.getElementById("metricDims"),
    metricSize: document.getElementById("metricSize"),
    metricSim: document.getElementById("metricSim"),
    metricPsnr: document.getElementById("metricPsnr"),
    metricTime: document.getElementById("metricTime"),
    metricMeta: document.getElementById("metricMeta"),
    applyStateBadge: document.getElementById("applyStateBadge"),
    alphaBadge: document.getElementById("alphaBadge"),
    reportSummary: document.getElementById("reportSummary"),
    stepTimings: document.getElementById("stepTimings"),
    activityLog: document.getElementById("activityLog"),
    toast: document.getElementById("toast"),
    // Batch, Export Pack & Quality Audit
    auditProfileSelect: document.getElementById("auditProfileSelect"),
    auditMaxKbInput: document.getElementById("auditMaxKbInput"),
    auditProfileSummary: document.getElementById("auditProfileSummary"),
    exportTemplateSelect: document.getElementById("exportTemplateSelect"),
    exportTemplateSummary: document.getElementById("exportTemplateSummary"),
    runExportPackBtn: document.getElementById("runExportPackBtn"),
    packResults: document.getElementById("packResults"),
    packAuditStatus: document.getElementById("packAuditStatus"),
    packAuditCounts: document.getElementById("packAuditCounts"),
    packMetaText: document.getElementById("packMetaText"),
    packSheetImg: document.getElementById("packSheetImg"),
    packVariantList: document.getElementById("packVariantList"),
    packActions: document.querySelector("#packAuditBar .audit-bar-actions"),
    packBundleInfo: document.getElementById("packBundleInfo"),
    batchFilesInput: document.getElementById("batchFilesInput"),
    pickBatchFilesBtn: document.getElementById("pickBatchFilesBtn"),
    runWebBatchBtn: document.getElementById("runWebBatchBtn"),
    batchQueueInfo: document.getElementById("batchQueueInfo"),
    batchResults: document.getElementById("batchResults"),
    batchAuditStatus: document.getElementById("batchAuditStatus"),
    batchAuditCounts: document.getElementById("batchAuditCounts"),
    batchMetaText: document.getElementById("batchMetaText"),
    batchSheetImg: document.getElementById("batchSheetImg"),
    batchEmptyFilterNotice: document.getElementById("batchEmptyFilterNotice"),
    batchFilterNote: document.getElementById("batchFilterNote"),
    batchItemList: document.getElementById("batchItemList"),
    downloadBatchZipBtn: document.getElementById("downloadBatchZipBtn"),
    downloadBatchBundleBtn: document.getElementById("downloadBatchBundleBtn"),
    batchBundleInfo: document.getElementById("batchBundleInfo"),
    batchRequests: document.getElementById("batchRequests"),
    batchZipInfo: document.getElementById("batchZipInfo"),
    batchZipParts: document.getElementById("batchZipParts"),
    downloadBatchAuditBtn: document.getElementById("downloadBatchAuditBtn"),
    downloadBatchSheetBtn: document.getElementById("downloadBatchSheetBtn"),
    auditFilesInput: document.getElementById("auditFilesInput"),
    pickAuditFilesBtn: document.getElementById("pickAuditFilesBtn"),
    runStandaloneAuditBtn: document.getElementById("runStandaloneAuditBtn"),
    auditQueueInfo: document.getElementById("auditQueueInfo"),
    standaloneAuditResults: document.getElementById("standaloneAuditResults"),
    standaloneAuditStatus: document.getElementById("standaloneAuditStatus"),
    standaloneAuditCounts: document.getElementById("standaloneAuditCounts"),
    standaloneAuditMeta: document.getElementById("standaloneAuditMeta"),
    standaloneAuditList: document.getElementById("standaloneAuditList"),
    downloadStandaloneAuditBtn: document.getElementById("downloadStandaloneAuditBtn"),
    downloadAuditPositionsBtn: document.getElementById("downloadAuditPositionsBtn"),
    // Controls
    ctrlExposure: document.getElementById("ctrlExposure"),
    ctrlBrightness: document.getElementById("ctrlBrightness"),
    ctrlContrast: document.getElementById("ctrlContrast"),
    ctrlSaturation: document.getElementById("ctrlSaturation"),
    ctrlTemperature: document.getElementById("ctrlTemperature"),
    ctrlSharpen: document.getElementById("ctrlSharpen"),
    ctrlAutoLevel: document.getElementById("ctrlAutoLevel"),
    ctrlGrayscale: document.getElementById("ctrlGrayscale"),
    ctrlStripMetadata: document.getElementById("ctrlStripMetadata"),
    ctrlAspect: document.getElementById("ctrlAspect"),
    ctrlResizeFit: document.getElementById("ctrlResizeFit"),
    ctrlResizeW: document.getElementById("ctrlResizeW"),
    ctrlResizeH: document.getElementById("ctrlResizeH"),
    ctrlPadSquare: document.getElementById("ctrlPadSquare"),
    ctrlPadPercent: document.getElementById("ctrlPadPercent"),
    ctrlTargetKb: document.getElementById("ctrlTargetKb"),
    ctrlJpegQuality: document.getElementById("ctrlJpegQuality"),
    valExposure: document.getElementById("valExposure"),
    valBrightness: document.getElementById("valBrightness"),
    valContrast: document.getElementById("valContrast"),
    valSaturation: document.getElementById("valSaturation"),
    valTemperature: document.getElementById("valTemperature"),
    valSharpen: document.getElementById("valSharpen"),
  };

  const LANGUAGE_KEY = "pixelpatch_studio_language";
  let language = initialLanguage();

  function initialLanguage() {
    try {
      const saved = localStorage.getItem(LANGUAGE_KEY);
      if (saved === "zh-CN" || saved === "en") return saved;
    } catch {
      // The browser may block storage in a private session.
    }
    return /^zh(?:-|$)/i.test(navigator.languages?.[0] || navigator.language) ? "zh-CN" : "en";
  }

  function t(key, ...args) {
    const template = language === "zh-CN" && Object.hasOwn(zh, key) ? zh[key] : key;
    if (!args.length) return template;
    return template.replace(/\{(\d+)\}/g, (_, index) => args[index]);
  }

  // Keep parameters with the message so the same event can be displayed again
  // in another language without parsing filenames, prompts or recipe JSON.
  function message(key, ...args) {
    return () => t(key, ...args.map(arg => typeof arg === "function" ? arg() : arg));
  }

  const batch = createQueue(els.batchQueueInfo, els.runWebBatchBtn, "/api/batch");
  const standalone = createQueue(els.auditQueueInfo, els.runStandaloneAuditBtn, "/api/audit");
  const preview = document.getElementById("queuePreview");
  const previewImage = preview.querySelector("img");
  const cropExportDialog = document.getElementById("cropExportDialog");
  const batchClearDialog = document.getElementById("batchClearDialog");
  const sourceInfoDialog = document.getElementById("sourceInfoDialog");
  let cropConfirmation = null;

  // Capture only the original UI labels. Text nodes keep their surrounding
  // controls, icons, keyboard shortcuts and nested counters intact.
  const staticLabels = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode;
    const key = node.data.trim();
    if (Object.hasOwn(zh, key) && !node.parentElement.closest("code, kbd, output, script, svg")) {
      staticLabels.push(() => { node.data = node.data.replace(node.data.trim(), () => t(key)); });
    }
  }
  for (const el of document.querySelectorAll("[aria-label], [title], [alt], [placeholder]")) {
    for (const attr of ["aria-label", "title", "alt", "placeholder"]) {
      const key = el.getAttribute(attr);
      if (Object.hasOwn(zh, key)) staticLabels.push(() => el.setAttribute(attr, t(key)));
    }
  }

  function renderLanguage() {
    const chinese = language === "zh-CN";
    document.documentElement.lang = language;
    document.title = t("PixelPatch — Local Deterministic Image Studio");
    els.studioLanguageBtn.lang = chinese ? "en" : "zh-CN";
    els.studioLanguageBtn.textContent = chinese ? "English" : "中文";
    els.studioLanguageBtn.setAttribute("aria-label", chinese ? "切换到英文" : "Switch to Chinese");
    els.dropStage.dataset.dropLabel = t("Drop image to open locally (zero upload)");
    staticLabels.forEach(update => update());
    renderSuggestionMode();
    if (cropExportDialog.open) renderCropConfirmation();
    renderThemeLabels();
    renderProcessStatus();
    renderHistory();
    renderDrafts();
    renderTabDraft();
    renderPresets();
    renderPipeline();
    renderExportTemplates();
    renderAuditProfiles();
    renderQueue(batch);
    renderQueue(standalone);
    renderPackVariants();
    renderBatchItems();
    renderStandaloneAudit();
    renderDownloadHelp();
    renderEditorDiffers();
    if (state.lastReport) renderReport(state.lastReport);
    if (state.pendingSuggestion) renderSuggestion();
    if (state.error) els.errorBannerText.textContent = state.error();
    if (state.toast) renderToast();
    for (const entry of els.activityLog.children) entry.textContent = entry.renderMessage();
    for (const button of busyButtons.keys()) renderBusyButton(button);
    for (const option of els.ctrlAspect.querySelectorAll("[data-custom]")) {
      option.textContent = t("{0} Custom", option.value);
    }
  }

  const busyButtons = new Map();

  function renderBusyButton(button) {
    const labels = busyButtons.get(button);
    const text = labels.running || labels.ready;
    button.textContent = typeof text === "function" ? text() : t(text);
    if (button === els.exportBtn) {
      button.setAttribute("aria-label", t(labels.running || "Export processed image"));
    }
  }

  function setBusy(button, ready, running, unavailable = false) {
    button.disabled = !!running || unavailable;
    busyButtons.set(button, { ready, running });
    renderBusyButton(button);
  }

  function nowTs() {
    return new Date().toLocaleTimeString([], { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
  }

  function clearToast() {
    clearTimeout(state.toast?.timer);
    state.toast?.positioning?.abort();
    state.toast = null;
    els.toast.classList.add("hidden");
    els.toast.classList.remove("toast-tight", "toast-silent");
    els.toast.style.translate = "";
    els.toast.style.maxWidth = "";
    els.toast.textContent = "";
  }

  function renderToast() {
    const { message, trigger } = state.toast;
    if (!trigger) {
      els.toast.textContent = message();
      return;
    }
    const detail = document.createElement("span");
    detail.textContent = message();
    const compact = document.createElement("span");
    compact.className = "compact-toast";
    compact.setAttribute("aria-hidden", "true");
    compact.textContent = t(state.toast.compactKey);
    els.toast.replaceChildren(detail, compact);
    if (state.toast.positioning) positionDownloadToast(state.toast);
  }

  function positionDownloadToast(toast, tight = false) {
    // Always try the regular layout first, including after focus or viewport changes.
    els.toast.classList.toggle("toast-tight", tight);
    els.toast.classList.remove("toast-silent");
    // Follow scroll, focus and visual viewport changes only while the notice lives.
    // Touch activation in WebKit can leave focus on a different element.
    const viewport = window.visualViewport;
    const left = viewport.offsetLeft + 12;
    const inset = tight ? 4 : 12;
    const top = viewport.offsetTop + inset;
    const right = left + viewport.width - 24;
    const bottom = viewport.offsetTop + viewport.height - inset;
    const maxWidth = viewport.scale > 1 ? `${viewport.width - 24}px` : "";
    if (els.toast.style.maxWidth !== maxWidth) els.toast.style.maxWidth = maxWidth;
    const box = els.toast.getBoundingClientRect();
    const x = Math.max(left, Math.min(box.left - toast.x, right - box.width));
    const base = box.top - toast.y;
    const preferred = Math.max(top, Math.min(base, bottom - box.height));
    // Keep the download control clear even when focus moves during the request.
    // Leave space for the 2px outline, its 2px offset and rounding.
    const gap = 6;
    const visibleRects = elements => elements
      .filter(el => el?.isConnected && el !== document.body && el !== document.documentElement)
      .map(el => el.getBoundingClientRect())
      .filter(rect => rect.width && rect.height && x < rect.right + gap && x + box.width > rect.left - gap);
    const essential = visibleRects([toast.trigger, document.activeElement, ...downloadTips]);
    const isPack = toast.owner === state.pack?.data;
    let protectedAreas = essential;
    let controls = essential;
    const isRecipe = toast.trigger === els.saveRecipeFileBtn || toast.trigger === els.saveRecipeIdBtn
      || toast.trigger === els.loadEditorTextBtn;
    if (isRecipe) {
      // Touch can leave focus elsewhere. Keep both saves clear in History
      // and the toolbar clear when scrolling back to the top.
      protectedAreas = [...essential, ...visibleRects([
        els.saveRecipeFileBtn, els.saveRecipeIdBtn,
        ...document.querySelectorAll(".topbar button, .topbar input, .topbar select"),
      ])];
      const section = toast.trigger.closest(".panel-section");
      controls = [...protectedAreas, ...visibleRects([...section.querySelectorAll("button, summary")])];
    } else if (isPack) {
      protectedAreas = [...essential, ...visibleRects([
        els.dropStage.querySelector(".stage-toolbar"),
        document.getElementById("packAuditBar"),
      ])];
      controls = [...protectedAreas, ...visibleRects(
        [...els.surfaceBatch.querySelectorAll("button, input, select, summary")]
      )];
    }
    const content = isPack ? [...controls, ...visibleRects([
      els.exportTemplateSummary,
      ...els.packVariantList.children,
      els.packSheetImg,
    ])] : controls;
    const candidates = [preferred, top, bottom - box.height];
    for (const rect of content) {
      candidates.push(rect.bottom + gap, rect.top - gap - box.height);
    }
    // Stay near the current position when scrolling brings a control into view.
    if (isPack) {
      candidates.push(box.top);
      candidates.sort((a, b) => Math.abs(a - box.top) - Math.abs(b - box.top));
    }
    const findPosition = obstacles => candidates.find(pos => pos >= top && pos + box.height <= bottom &&
      obstacles.every(rect => pos + box.height <= rect.top - gap || pos >= rect.bottom + gap));
    const clear = findPosition(content) ?? findPosition(controls) ?? findPosition(protectedAreas)
      ?? findPosition(essential);
    if (clear === undefined && isRecipe && document.activeElement === els.recipeJsonArea) {
      if (!tight) return positionDownloadToast(toast, true);
      // With no room even for the compact line, keep the live status and log
      // without painting over the text. A later scroll or resize can reveal it.
      els.toast.classList.add("toast-silent");
      return;
    }
    const y = clear
      ?? (isRecipe ? findPosition(visibleRects([toast.trigger])) : undefined) ?? preferred;
    const dx = x - (box.left - toast.x);
    const dy = y - base;
    if (toast.x !== dx || toast.y !== dy) {
      els.toast.style.translate = `${dx}px ${dy}px`;
      toast.x = dx;
      toast.y = dy;
    }
  }

  function trackDownloadToast(toast) {
    toast.positioning = new AbortController();
    const options = { signal: toast.positioning.signal };
    const update = () => positionDownloadToast(toast);
    window.addEventListener("focusin", update, options);
    window.addEventListener("scroll", update, { ...options, capture: true });
    window.addEventListener("resize", update, options);
    window.visualViewport.addEventListener("resize", update, options);
    window.visualViewport.addEventListener("scroll", update, options);
    update();
  }

  function showToast(msg, owner = null, trigger = null, compactKey = "Download requested") {
    clearToast();
    const toast = { message: msg, owner, trigger, compactKey, x: 0, y: 0 };
    state.toast = toast;
    renderToast();
    els.toast.classList.remove("hidden");
    if (trigger) trackDownloadToast(toast);
    toast.timer = setTimeout(() => {
      if (state.toast === toast) clearToast();
    }, 2400);
  }

  // Browsers report a refused connection as a bare TypeError ("Failed to fetch",
  // "Load failed", "NetworkError ..."). Explain what happened instead.
  const SERVER_GONE_MESSAGE =
    "Lost connection to the local PixelPatch server. Restart `pixelpatch serve` and reload this page. Nothing was saved or overwritten.";

  function isNetworkFailure(msg) {
    return /(^|: )(Failed to fetch|Load failed|NetworkError when attempting to fetch)/i.test(String(msg || ""));
  }

  class TransferError extends Error {
    constructor(action, interrupted) {
      const key = interrupted
        ? "The response was interrupted. Keep this page open. {0}"
        : "Lost connection to PixelPatch. Keep this page open. Restart the server at the same address. {0}";
      super(key);
      this.recovery = message(key, () => t(action));
    }
  }

  function isInterruptedResponse(err) {
    return err instanceof TypeError || err.name === "NetworkError" ||
      /Content-Length header of network response exceeds response body/i.test(err.message);
  }

  async function requestWithRecovery(url, options, action) {
    let response;
    try {
      response = await fetch(url, options);
    } catch (err) {
      if (err instanceof TypeError && isNetworkFailure(err.message)) throw new TransferError(action, false);
      throw err;
    }
    try {
      if (url === "/api/export" && response.ok) return await response.blob();
      if (response.ok) return await response.json();
      const data = await response.json().catch(() => ({}));
      const fallback = url === "/api/recipe/validate" ? "Invalid recipe JSON"
        : url === "/api/export" ? "Export failed"
        : url === "/api/export-pack" ? "Export pack failed" : "Processing failed";
      const error = new Error(data?.error || fallback);
      error.status = response.status;
      throw error;
    } catch (err) {
      if (response.ok && isInterruptedResponse(err)) {
        throw new TransferError(action, true);
      }
      throw err;
    }
  }

  function errorText(raw, checkConnection = true) {
    if (checkConnection && isNetworkFailure(raw)) return t(SERVER_GONE_MESSAGE);
    const crop = raw.match(/^invalid crop rectangle \((\d+), (\d+), (\d+)x(\d+)\) for (\d+)x(\d+) image$/);
    if (crop) {
      return t("Invalid crop rectangle ({0}, {1}, {2}x{3}) for {4}x{5} image", ...crop.slice(1));
    }
    if (language === "en") return raw;
    if (raw.startsWith("invalid parameter `crop`")) return t("Crop width and height must be positive.");
    if (raw.startsWith("invalid parameter `center_crop`")) return t("Crop aspect ratio must be positive.");
    const budget = raw.match(/cannot encode even a 1x1 image within (\d+) bytes/);
    if (budget) return t("Even a 1×1 image exceeds the {0} byte limit.", budget[1]);
    const upload = raw.match(/upload exceeds maximum allowed size \((\d+) MiB\)/);
    if (upload) return t("Upload exceeds the {0} MiB limit.", upload[1]);
    if (raw.startsWith("invalid recipe: recipe must be")) return t("Invalid recipe: expected a JSON object.");
    if (raw.startsWith("invalid recipe: recipe cannot")) return t("A recipe can contain at most 64 operations.");
    const version = raw.match(/unsupported recipe version (\d+)/);
    if (version) return t("Unsupported recipe version {0}; expected 1.", version[1]);
    const location = raw.match(/at line (\d+) column (\d+)/);
    if (location) return t("Invalid JSON at line {0}, column {1}.", location[1], location[2]);
    const range = raw.match(/invalid parameter `(.+?)`: expected .* in \[(.*), (.*)\], got (.*)/);
    if (range) return t("Invalid parameter {0}: expected {1}–{2}, got {3}.", ...range.slice(1));
    if (raw.startsWith("invalid resize target")) return t("Invalid resize target");
    if (raw.startsWith("image decode/encode error")) return t("Image decode/encode error");
    if (raw.startsWith("invalid parameter `input`")) return t("Invalid input image");
    if (raw.startsWith("JSON error:")) return t("Invalid recipe JSON");
    return t(raw);
  }

  function warningText(raw) {
    const animated = raw.match(/^Animated (\w+) input detected/);
    return animated
      ? t("Animated {0} input detected; only the first frame was processed as a static image.", animated[1])
      : t(raw);
  }

  function showError(msg) {
    state.error = typeof msg === "function" ? msg : () => errorText(msg);
    els.errorBannerText.textContent = state.error();
    els.errorBanner.classList.remove("hidden");
  }

  function clearError() {
    els.errorBanner.classList.add("hidden");
    state.error = null;
    els.errorBannerText.textContent = "";
  }

  function logActivity(text) {
    const li = document.createElement("li");
    const time = nowTs();
    li.renderMessage = () => `[${time}] ${text()}`;
    li.textContent = li.renderMessage();
    els.activityLog.prepend(li);
    while (els.activityLog.children.length > 25) {
      els.activityLog.removeChild(els.activityLog.lastChild);
    }
  }

  function formatBytes(bytes) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  function pushHistory(label, recipe, presetId = null) {
    clearTimeout(state.historyCommitTimer);
    state.historyCommitTimer = null;
    const snap = structuredClone(recipe);
    const targetKb = els.ctrlTargetKb.value.trim();
    const quality = els.ctrlJpegQuality.value;
    const exportFormat = els.exportFormat.value;
    const current = state.history[state.historyIndex];
    if (
      current &&
      JSON.stringify(current.recipe) === JSON.stringify(snap) &&
      current.targetKb === targetKb &&
      current.quality === quality &&
      current.exportFormat === exportFormat
    ) {
      return;
    }
    state.history = state.history.slice(0, state.historyIndex + 1);
    state.history.push({
      label,
      timestamp: nowTs(),
      recipe: snap,
      presetId,
      targetKb,
      quality,
      exportFormat,
    });
    if (state.history.length > MAX_HISTORY) {
      state.history.shift();
    }
    state.historyIndex = state.history.length - 1;
    renderHistory();
  }

  function jumpHistory(index) {
    // Reactivating the selected step after a transfer failure retries the
    // preview only. A history jump would replace the unsubmitted editor text.
    if (index === state.historyIndex && state.previewFailure) {
      retryPreview();
      return;
    }
    if (state.pendingEdit && index === state.historyIndex - 1) {
      cancelProcess();
      syncControlsFromRecipe();
      renderHistory();
      return;
    }
    if (state.historyCommitTimer !== null && index === state.historyIndex - 1) {
      commitControlHistory(message("Adjust parameters"));
      index = state.historyIndex - 1;
    }
    if (index < 0 || index >= state.history.length) return;
    clearTimeout(state.historyCommitTimer);
    state.historyCommitTimer = null;
    state.historyIndex = index;
    const entry = state.history[index];
    state.recipe = structuredClone(entry.recipe);
    state.activePresetId = entry.presetId;
    els.ctrlTargetKb.value = entry.targetKb;
    els.ctrlJpegQuality.value = entry.quality;
    els.exportFormat.value = entry.exportFormat;
    clearError();
    renderHistory();
    renderPresets();
    syncControlsFromRecipe();
    renderPipeline();
    syncJson();
    logActivity(message("History → Step {0}/{1}: {2}", index + 1, state.history.length, entry.label));
    scheduleProcess(true);
  }

  function renderHistory() {
    const total = state.history.length;
    const step = state.historyIndex + 1;
    const canUndo = state.historyIndex > 0;
    const pending = state.historyCommitTimer !== null || state.pendingEdit;
    const canRedo = state.historyIndex < total - 1 && !pending;

    els.undoBtn.disabled = !canUndo && !pending;
    els.redoBtn.disabled = !canRedo;
    els.panelUndoBtn.disabled = !canUndo && !pending;
    els.panelRedoBtn.disabled = !canRedo;
    els.historyCounter.textContent = `${step}/${total}`;
    els.historyTabCount.textContent = `${step}/${total}`;
    els.historyTabCount.title = t("Step {0} of {1}", step, total);
    els.historyStatusMeta.textContent = t("Step {0}/{1}", step, total) +
      (canUndo ? " · " + t("{0} undoable", state.historyIndex) : "");

    els.historyList.innerHTML = "";
    state.history.forEach((entry, idx) => {
      const li = document.createElement("li");
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "history-entry" + (idx === state.historyIndex ? " current" : idx > state.historyIndex ? " future" : "");
      if (idx === state.historyIndex) {
        btn.setAttribute("aria-current", "step");
      }
      const opCount = (entry.recipe.operations || []).length;
      btn.innerHTML = `
        <span>${idx + 1}. ${escapeHtml(entry.label())}</span>
        <span class="history-entry-meta">${t("{0} ops", opCount)} · ${entry.timestamp}</span>
      `;
      btn.addEventListener("click", () => jumpHistory(idx));
      li.appendChild(btn);
      els.historyList.appendChild(li);
    });
  }

  function setInspectorTab(tabName) {
    document.querySelectorAll(".itab").forEach((b) => {
      const active = b.dataset.tab === tabName;
      b.classList.toggle("active", active);
      b.setAttribute("aria-selected", active ? "true" : "false");
    });
    ["adjust", "presets", "history", "report"].forEach((t) => {
      document.getElementById(`tab-${t}`).classList.toggle("hidden", t !== tabName);
    });
  }

  function setSurface(surface) {
    if (surface !== state.surface) {
      cropExportDialog.close();
      batchClearDialog.close();
    }
    if (surface !== "batch" && state.pack?.data && state.toast?.owner === state.pack.data) clearToast();
    state.surface = surface;
    document.querySelectorAll(".mode-btn").forEach((b) => {
      const active = b.dataset.surface === surface;
      b.classList.toggle("active", active);
      b.setAttribute("aria-selected", active ? "true" : "false");
    });
    els.workbench.classList.toggle("surface-batch-active", surface === "batch");
    els.surfaceSingle.classList.toggle("hidden", surface !== "single");
    els.surfaceBatch.classList.toggle("hidden", surface !== "batch");
    els.viewModesBar.classList.toggle("hidden", surface !== "single");
  }

  async function init() {
    const params = new URLSearchParams(window.location.search);
    applyTheme(resolveTheme(params.get("theme")));
    readTabDraft();
    if (tabDraft.pending !== null) setInspectorTab("history");
    renderLanguage();
    bindEvents();
    // Firefox can restore the button's disabled state before init, but the queue starts empty.
    setQueueBusy(batch);
    setQueueBusy(standalone);
    syncControlsFromRecipe();
    // On load, only keep text when the earlier opt-in paths asked for it.
    syncJson(!!state.recoveryRecipe || tabDraft.enabled);
    if (tabDraft.pending !== null) els.tabDraftStatus.scrollIntoView({ block: "nearest" });
    // Without a saved choice, keep following the system setting live.
    if (systemDark.addEventListener) {
      systemDark.addEventListener("change", () => {
        if (!readSavedTheme() && !isThemeName(params.get("theme"))) {
          applyTheme(systemDark.matches ? "dark" : "light");
        }
      });
    }

    try {
      const [, presetsRes, tplRes, auditRes] = await Promise.all([
        loadHealth(),
        fetch("/api/presets"),
        fetch("/api/export-templates"),
        fetch("/api/audit-profiles"),
      ]);
      if (presetsRes.ok) {
        state.presets = await presetsRes.json();
        renderPresets();
      }
      if (tplRes.ok) {
        state.exportTemplates = await tplRes.json();
        renderExportTemplates();
      }
      if (auditRes.ok) {
        state.auditProfiles = await auditRes.json();
        renderAuditProfiles();
      }
    } catch {
      showError("Failed to connect to local PixelPatch server.");
    }


    if (params.get("demo") === "1" && await loadSampleImage()) {
      const prod = state.presets.find((p) => p.id === "clean-product");
      if (prod) {
        state.activePresetId = prod.id;
        state.recipe = structuredClone(prod.recipe);
        pushHistory(message("Preset: {0}", () => t(prod.label)), state.recipe, prod.id);
        renderPresets();
        syncControlsFromRecipe();
        renderPipeline();
        syncJson();
        await runProcess();
      }
      if (params.get("suggest") === "1") {
        els.intentInput.value = "去灰提亮，做成电商白底方图";
        await requestSuggestion(els.intentInput.value);
      }
      if (params.get("tab")) {
        setInspectorTab(params.get("tab"));
      }
      if (params.get("audit_profile")) {
        els.auditProfileSelect.value = params.get("audit_profile");
        updateAuditProfileSummary();
      }
      if (params.get("surface") === "batch") {
        setSurface("batch");
        await runExportPack();
      }
    }
  }

  async function loadHealth() {
    const response = await fetch("/api/health");
    if (!response.ok) return;
    const health = await response.json();
    els.versionPill.textContent = `v${health.version}`;
    if (typeof health.ai_endpoint_configured === "boolean") {
      state.aiConfigured = health.ai_endpoint_configured;
      renderSuggestionMode();
    }
  }

  const THEME_KEY = "pixelpatch_studio_theme";
  const systemDark = window.matchMedia
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : { matches: false };

  function isThemeName(value) {
    return value === "dark" || value === "light";
  }

  function readSavedTheme() {
    try {
      const saved = localStorage.getItem(THEME_KEY);
      return isThemeName(saved) ? saved : null;
    } catch {
      return null;
    }
  }

  // `?theme=` (used by screenshots) wins, then the user's last manual choice,
  // then the operating system's light/dark setting.
  function resolveTheme(paramTheme) {
    if (isThemeName(paramTheme)) return paramTheme;
    return readSavedTheme() || (systemDark.matches ? "dark" : "light");
  }

  function applyTheme(theme) {
    const isDark = theme === "dark";
    document.documentElement.setAttribute("data-theme", theme);
    renderThemeLabels();
    els.studioThemeBtn.setAttribute("aria-pressed", isDark ? "true" : "false");
    els.studioThemeIcon.innerHTML = isDark
      ? '<circle cx="8" cy="8" r="3" stroke="currentColor" stroke-width="1.4" /><path d="M8 1.75V3.1M8 12.9V14.25M1.75 8H3.1M12.9 8H14.25M3.6 3.6L4.55 4.55M11.45 11.45L12.4 12.4M12.4 3.6L11.45 4.55M4.55 11.45L3.6 12.4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />'
      : '<path d="M13.3 9.7A5.6 5.6 0 0 1 6.3 2.7a5.7 5.7 0 1 0 7 7Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />';
  }

  function renderThemeLabels() {
    const isDark = document.documentElement.dataset.theme === "dark";
    const label = t(isDark ? "Switch to light mode" : "Switch to dark mode");
    els.studioThemeLabel.textContent = t(isDark ? "Light" : "Dark");
    els.studioThemeBtn.setAttribute("aria-label", label);
    els.studioThemeBtn.title = label;
  }

  function bindEvents() {
    for (const tip of downloadTips) {
      tip.querySelector("button").addEventListener("click", () => {
        dismissedDownloadHelp = true;
        renderDownloadHelp();
      });
    }
    els.studioLanguageBtn.addEventListener("click", () => {
      language = language === "en" ? "zh-CN" : "en";
      renderLanguage();
      try {
        localStorage.setItem(LANGUAGE_KEY, language);
      } catch {
        // Keep the current page usable even when storage is blocked.
      }
    });

    els.studioThemeBtn.addEventListener("click", () => {
      const next = document.documentElement.getAttribute("data-theme") === "dark" ? "light" : "dark";
      applyTheme(next);
      try {
        localStorage.setItem(THEME_KEY, next);
      } catch {
        // Storage can be disabled; the switch still applies to this page.
      }
    });

    els.errorDismissBtn.addEventListener("click", clearError);
    els.retryPreviewBtn.addEventListener("click", retryPreview);

    // Inspector tabs
    document.querySelectorAll(".itab").forEach((btn) => {
      btn.addEventListener("click", () => setInspectorTab(btn.dataset.tab));
    });

    // Surface switcher
    document.querySelectorAll(".mode-btn").forEach((btn) => {
      btn.addEventListener("click", () => setSurface(btn.dataset.surface));
    });

    // Undo / Redo buttons
    els.undoBtn.addEventListener("click", () => jumpHistory(state.historyIndex - 1));
    els.redoBtn.addEventListener("click", () => jumpHistory(state.historyIndex + 1));
    els.panelUndoBtn.addEventListener("click", () => jumpHistory(state.historyIndex - 1));
    els.panelRedoBtn.addEventListener("click", () => jumpHistory(state.historyIndex + 1));

    // File open & sample
    els.openFileBtn.addEventListener("click", () => els.fileInput.click());
    els.emptyOpenBtn.addEventListener("click", () => els.fileInput.click());
    els.fileInput.addEventListener("change", (e) => {
      const file = e.target.files?.[0];
      if (file) loadImageFile(file);
      e.target.value = "";
    });

    els.sampleBtn.addEventListener("click", loadSampleImage);
    els.emptySampleBtn.addEventListener("click", loadSampleImage);
    if (els.emptyBatchBtn) {
      els.emptyBatchBtn.addEventListener("click", () => setSurface("batch"));
    }

    // Drag and drop on stage
    ["dragenter", "dragover"].forEach((ev) => {
      els.dropStage.addEventListener(ev, (e) => {
        e.preventDefault();
        els.dropStage.classList.add("drag-over");
      });
    });
    ["dragleave", "drop"].forEach((ev) => {
      els.dropStage.addEventListener(ev, (e) => {
        e.preventDefault();
        els.dropStage.classList.remove("drag-over");
      });
    });
    els.dropStage.addEventListener("drop", (e) => {
      const files = Array.from(e.dataTransfer?.files || []);
      if (files.length > 1) {
        setSurface("batch");
        setQueueFiles(batch, files);
      } else if (files[0]) {
        if (state.surface !== "single") {
          setSurface("single");
        }
        loadImageFile(files[0]);
      }
    });

    // Global clipboard image paste (Cmd/Ctrl+V)
    window.addEventListener("paste", (e) => {
      const dt = e.clipboardData;
      if (!dt) return;
      let imageFile = null;
      if (dt.items && dt.items.length > 0) {
        for (const item of dt.items) {
          if (item.kind === "file" && item.type && item.type.startsWith("image/")) {
            imageFile = item.getAsFile();
            if (imageFile) break;
          }
        }
      }
      if (!imageFile && dt.files && dt.files.length > 0) {
        for (const f of dt.files) {
          if (f.type && f.type.startsWith("image/")) {
            imageFile = f;
            break;
          }
        }
      }
      if (!imageFile) return;
      e.preventDefault();
      if (state.surface !== "single") {
        setSurface("single");
      }
      const ext = (imageFile.type.split("/")[1] || "png").replace("jpeg", "jpg");
      const name = imageFile.name && imageFile.name.trim() ? imageFile.name : `pasted-image.${ext}`;
      loadImageFile(imageFile, name, message("Pasted image from clipboard"));
    });

    // A composing Enter can still cause a native submit before compositionend.
    // Let the IME handle the key and guard the form instead.
    let composingEnter = false;
    for (const field of [els.intentInput, els.recipeJsonArea]) {
      field.addEventListener("compositionstart", () => composing.set(field, field.value));
      const finishComposition = event => {
        const previous = composing.get(field);
        composing.delete(field);
        // A field can lose focus without a final composition event. Never
        // carry an unconfirmed candidate into the next submit or draft.
        if ((event.type === "blur" || event.data === "") && previous !== undefined && field.value !== previous) {
          field.value = previous;
        }
        if (event.type === "compositionend" && field === els.recipeJsonArea) saveTabDraft();
        if (field === els.recipeJsonArea) renderEditorDiffers();
        if (field === els.intentInput) checkSuggestionPrompt();
      };
      field.addEventListener("compositionend", finishComposition);
      field.addEventListener("blur", event => {
        if (composing.has(field)) finishComposition(event);
        if (field === els.intentInput) composingEnter = false;
      });
    }

    // Global keyboard shortcuts: Escape, Cmd/Ctrl+K, Cmd/Ctrl+Z, Cmd/Ctrl+Shift+Z, Space peek
    window.addEventListener("keydown", (e) => {
      const composingKey = e.isComposing || e.keyCode === 229 || composing.has(e.target);
      if (e.target === els.intentInput && e.key === "Enter") composingEnter = composingKey;
      if (composingKey) return;
      if (e.target.closest(".queue-jump, .queue-find")) return;
      if (document.querySelector("dialog[open]")) return;
      if (e.key === "Escape") {
        if (!state.pendingSuggestion) clearSuggestion();
        if (!els.aiDrawer.classList.contains("hidden")) {
          e.preventDefault();
          els.aiDrawer.classList.add("hidden");
          els.aiSettingsBtn.setAttribute("aria-expanded", "false");
          els.aiSettingsBtn.focus();
          return;
        }
        if (!els.suggestionBox.classList.contains("hidden")) {
          e.preventDefault();
          clearSuggestion();
          els.intentInput.focus();
          return;
        }
        if (!els.errorBanner.classList.contains("hidden")) {
          e.preventDefault();
          clearError();
          return;
        }
      }

      const tag = (e.target && e.target.tagName) || "";
      const isInput = tag === "TEXTAREA" || (tag === "INPUT" && !["range", "checkbox"].includes(e.target.type));

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        els.intentInput.focus();
        els.intentInput.select();
        return;
      }

      if ((e.metaKey || e.ctrlKey) && !isInput && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) {
          jumpHistory(state.historyIndex + 1);
        } else {
          jumpHistory(state.historyIndex - 1);
        }
        return;
      }

      if ((e.metaKey || e.ctrlKey) && !isInput && e.key.toLowerCase() === "y") {
        e.preventDefault();
        jumpHistory(state.historyIndex + 1);
        return;
      }

      if (e.code === "Space" && state.sourceBlob && state.surface === "single") {
        // Space activates buttons and toggles checkboxes on keyup.
        if (e.defaultPrevented || e.target.closest("button, input, textarea, select, a, summary, [contenteditable], [tabindex]")) return;
        e.preventDefault();
        if (state.savedViewModeBeforePeek === null) {
          state.savedViewModeBeforePeek = state.viewMode;
          state.viewMode = "before";
          updateComparisonView();
        }
      }
    });

    function endPeek() {
      if (state.savedViewModeBeforePeek === null) return;
      state.viewMode = state.savedViewModeBeforePeek;
      state.savedViewModeBeforePeek = null;
      updateComparisonView();
    }

    window.addEventListener("blur", endPeek);
    window.addEventListener("keyup", (e) => {
      if (e.key === "Enter") composingEnter = false;
      if (e.code === "Space") endPeek();
    });

    // Tablist Left/Right arrow keyboard navigation
    document.querySelectorAll('[role="tablist"]').forEach((tablist) => {
      tablist.addEventListener("keydown", (e) => {
        if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
        const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
        const curIdx = tabs.indexOf(document.activeElement);
        if (curIdx === -1 || tabs.length < 2) return;
        e.preventDefault();
        const nextIdx = e.key === "ArrowRight"
          ? (curIdx + 1) % tabs.length
          : (curIdx - 1 + tabs.length) % tabs.length;
        tabs[nextIdx].focus();
        tabs[nextIdx].click();
      });
    });

    // Optional AI drawer
    els.localRulesOnly.addEventListener("change", renderSuggestionMode);
    els.aiUrlInput.addEventListener("input", renderSuggestionMode);
    els.aiSettingsBtn.addEventListener("click", () => {
      const hidden = els.aiDrawer.classList.toggle("hidden");
      els.aiSettingsBtn.setAttribute("aria-expanded", hidden ? "false" : "true");
    });
    els.closeAiDrawerBtn.addEventListener("click", () => {
      els.aiDrawer.classList.add("hidden");
      els.aiSettingsBtn.setAttribute("aria-expanded", "false");
    });

    // Natural-language intent suggestion
    els.intentInput.addEventListener("input", event => {
      if (!event.isComposing && !composing.has(els.intentInput)) checkSuggestionPrompt();
    });
    els.intentForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (composingEnter || composing.has(els.intentInput)) return;
      const prompt = els.intentInput.value.trim();
      if (!prompt) {
        clearSuggestion();
        showToast(message("Enter a repair intent first (EN or 中文)."));
        return;
      }
      await requestSuggestion(prompt);
    });

    // Recipe JSON Validate/Apply + Save/Load file
    els.recipeJsonArea.addEventListener("input", event => {
      state.importSeq++;
      if (!event.isComposing) saveTabDraft();
      renderEditorDiffers();
    });
    els.saveEditorTextBtn.addEventListener("click", saveEditorText);
    els.enableTabDraft.addEventListener("click", () => {
      tabDraft.enabled = true;
      saveTabDraft();
      renderTabDraft();
    });
    els.restoreTabDraft.addEventListener("click", () => {
      if (tabDraft.pending === null) return;
      restoreText(tabDraft.pending);
      tabDraft.pending = null;
      tabDraft.enabled = true;
      renderTabDraft();
    });
    els.clearTabDraft.addEventListener("click", clearTabDraft);
    els.restoreRecipeBtn.addEventListener("click", () => restoreText(state.recoveryRecipe));
    els.applyJsonBtn.addEventListener("click", () => importRecipe(els.recipeJsonArea.value));
    els.copyJsonBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(JSON.stringify(state.recipe, null, 2));
        showToast(message("Recipe JSON copied"));
      } catch {
        showToast(message("Copy failed"));
      }
    });

    // Save .json and Copy keep using the applied recipe. When the editor holds
    // other text, a separate control saves that text verbatim as plain text.
    function saveAppliedRecipe(trigger) {
      const json = JSON.stringify(state.recipe, null, 2);
      const filename = trigger === els.saveRecipeIdBtn
        ? fitDownloadName(state.sourceName, `-recipe-id-${nameDigest(json)}.json`, 252)
        : recipeDownloadName(state.sourceName, json);
      try {
        requestDownload(new Blob([json], { type: "application/json" }), filename, trigger);
      } catch {
        const failure = "Download failed. Try again.";
        showToast(message(failure), null, trigger, failure);
        return;
      }
      showDownloadRequest(filename, null, trigger);
      logActivity(message("Download requested for {0}", filename));
    }
    els.saveRecipeFileBtn.addEventListener("click", event => saveAppliedRecipe(event.currentTarget));
    els.saveRecipeIdBtn.addEventListener("click", event => saveAppliedRecipe(event.currentTarget));

    els.loadEditorTextBtn.addEventListener("click", () => els.editorTextInput.click());
    els.editorTextInput.addEventListener("change", event => {
      const file = event.target.files?.[0];
      event.target.value = "";
      if (file) loadEditorText(file);
    });
    els.loadRecipeFileBtn.addEventListener("click", () => els.recipeFileInput.click());
    els.recipeFileInput.addEventListener("change", (e) => {
      const file = e.target.files?.[0];
      e.target.value = "";
      if (file) importRecipe(file);
    });

    els.resetRecipeBtn.addEventListener("click", () => {
      state.cropFallback = false;
      clearTimeout(state.historyCommitTimer);
      state.historyCommitTimer = null;
      state.activePresetId = null;
      state.recipe = initialRecipe();
      els.ctrlTargetKb.value = "";
      els.ctrlJpegQuality.value = "90";
      pushHistory(message("Reset to Original"), state.recipe, null);
      renderPresets();
      syncControlsFromRecipe();
      renderPipeline();
      syncJson();
      logActivity(message("Reset recipe pipeline"));
      scheduleProcess(true);
    });

    // View modes
    document.querySelectorAll(".seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        document.querySelectorAll(".seg-btn").forEach((b) => {
          b.classList.remove("active");
          b.setAttribute("aria-selected", "false");
        });
        btn.classList.add("active");
        btn.setAttribute("aria-selected", "true");
        state.viewMode = btn.dataset.mode;
        updateComparisonView();
      });
    });

    els.splitSlider.addEventListener("input", updateComparisonView);

    // Parameter controls
    const controlEls = [
      els.ctrlExposure,
      els.ctrlBrightness,
      els.ctrlContrast,
      els.ctrlSaturation,
      els.ctrlTemperature,
      els.ctrlSharpen,
      els.ctrlAutoLevel,
      els.ctrlGrayscale,
      els.ctrlStripMetadata,
      els.ctrlAspect,
      els.ctrlResizeFit,
      els.ctrlResizeW,
      els.ctrlResizeH,
      els.ctrlPadSquare,
      els.ctrlPadPercent,
    ];
    controlEls.forEach((ctrl) => {
      ctrl.addEventListener("input", onControlsChanged);
      ctrl.addEventListener("change", () => commitControlHistory(message("Adjust parameters")));
    });

    const commitExportSettings = () => {
      pushHistory(message("Export settings"), state.recipe, state.activePresetId);
      scheduleProcess(true, state.pendingEdit);
    };
    els.exportFormat.addEventListener("change", commitExportSettings);
    els.ctrlTargetKb.addEventListener("input", () => scheduleProcess(false, state.pendingEdit));
    els.ctrlTargetKb.addEventListener("change", commitExportSettings);
    els.ctrlJpegQuality.addEventListener("input", () => scheduleProcess(false, state.pendingEdit));
    els.ctrlJpegQuality.addEventListener("change", commitExportSettings);
    els.exportBtn.addEventListener("click", () => confirmUncropped(els.exportBtn, exportImage));
    els.sourceInfoBtn.addEventListener("click", () => {
      els.sourceInfoBtn.focus({ preventScroll: true });
      sourceInfoDialog.showModal();
    });
    document.getElementById("cancelCropExport").addEventListener("click", () => cropExportDialog.close());
    document.getElementById("cancelBatchClear").addEventListener("click", () => batchClearDialog.close());

    // Multi-Size Export Pack, Web Batch & Quality Audit
    els.auditProfileSelect.addEventListener("input", checkPackInputs);
    els.auditProfileSelect.addEventListener("input", checkAuditInputs);
    els.exportTemplateSelect.addEventListener("input", checkPackInputs);
    els.auditProfileSelect.addEventListener("change", updateAuditProfileSummary);
    els.auditMaxKbInput.addEventListener("input", updateAuditProfileSummary);
    els.auditMaxKbInput.addEventListener("change", updateAuditProfileSummary);
    els.exportTemplateSelect.addEventListener("change", updateTemplateSummary);
    els.runExportPackBtn.addEventListener("click", runExportPack);

    document.querySelectorAll("[data-pack-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.lastPackFilter = btn.dataset.packFilter;
        document.querySelectorAll("[data-pack-filter]").forEach((b) => b.classList.toggle("active", b === btn));
        renderPackVariants();
      });
    });

    bindQueue(batch, els.pickBatchFilesBtn, els.batchFilesInput);
    bindQueue(standalone, els.pickAuditFilesBtn, els.auditFilesInput);

    document.querySelectorAll("[data-batch-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        batch.emptyFilterAtTop = false;
        setBatchFilter(btn.dataset.batchFilter);
        renderBatchItems();
      });
    });

  }

  let pendingImport = null;

  async function importRecipe(input) {
    const file = typeof input === "string" ? null : input;
    const seq = ++state.importSeq;
    const revision = state.processSeq;
    const draft = els.recipeJsonArea.value;
    const current = () => seq === state.importSeq && revision === state.processSeq &&
      draft === els.recipeJsonArea.value;
    const action = file ? "Choose the recipe file again." : "Retry Validate & Apply JSON.";
    const pending = { current, action };
    pendingImport = pending;
    clearError();
    clearToast();
    try {
      const text = file ? await file.text() : input;
      if (!current()) return;
      const data = await requestWithRecovery("/api/recipe/validate", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: text,
      }, action);
      if (!current()) return;

      // Schema validation cannot check a crop against the image produced by
      // preceding operations. Use the actual Rust result as the preview and
      // only commit after the entire pipeline succeeds.
      const recipe = data.recipe;
      if (!state.sourceBlob && hasPixelCrop(recipe)) {
        throw new Error("Load an image before applying a pixel crop.");
      }
      const preview = state.sourceBlob ? await processRecipe(recipe, undefined, state, action) : null;
      if (!current()) return;
      cancelProcess();
      // A file replaces the editor independently of opt-in tab storage.
      if (file && !tabDraft.enabled) saveDraft();
      // Text applied from the editor is now the recipe, not an unsaved edit.
      if (!file) state.editorText = draft;
      commitRecipe(recipe, file ? message("Loaded: {0}", file.name) : message("Applied Custom JSON"));
      if (preview) displayPreview(preview, null);
      showToast(file ? message("Loaded recipe {0}", file.name) : message("Validated & applied JSON recipe"));
    } catch (err) {
      if (!current() || state.error) return;
      if (err instanceof TransferError) {
        showError(err.recovery);
        return;
      }
      const detail = () => errorText(err.message);
      showError(file ? message("Failed to load recipe {0}: {1}", file.name, detail)
        : message("Recipe JSON error: {0}", detail));
    } finally {
      if (pendingImport === pending) pendingImport = null;
    }
  }

  function hasPixelCrop(recipe) {
    return recipe.operations.some(op => op.op === "crop");
  }

  function commitRecipe(recipe, label) {
    state.cropFallback = false;
    state.recipe = recipe;
    state.activePresetId = null;
    pushHistory(label, recipe);
    renderPresets();
    syncControlsFromRecipe();
    renderPipeline();
    syncJson();
  }

  function renderPresets() {
    els.presetList.innerHTML = "";
    state.presets.forEach((preset) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `preset-item${state.activePresetId === preset.id ? " active" : ""}`;
      btn.innerHTML = `
        <div class="preset-top">
          <span class="preset-title">${escapeHtml(t(preset.label))}</span>
          <span class="preset-cat">${escapeHtml(t(preset.category))}</span>
        </div>
        <div class="preset-desc">${escapeHtml(t(preset.summary))}</div>
      `;
      btn.addEventListener("click", () => {
        state.activePresetId = preset.id;
        state.recipe = structuredClone(preset.recipe);
        state.cropFallback = false;
        pushHistory(message("Preset: {0}", () => t(preset.label)), state.recipe, preset.id);
        renderPresets();
        syncControlsFromRecipe();
        renderPipeline();
        syncJson();
        logActivity(message("Applied preset: {0}", () => t(preset.label)));
        scheduleProcess(true);
      });
      els.presetList.appendChild(btn);
    });
  }

  function renderExportTemplates() {
    const selected = els.exportTemplateSelect.value;
    els.exportTemplateSelect.innerHTML = "";
    state.exportTemplates.forEach((tpl) => {
      const opt = document.createElement("option");
      opt.value = tpl.id;
      opt.textContent = t("{0} ({1} sizes)", t(tpl.label), tpl.variants.length);
      els.exportTemplateSelect.appendChild(opt);
    });
    if (selected) els.exportTemplateSelect.value = selected;
    updateTemplateSummary();
  }

  function updateTemplateSummary() {
    checkPackInputs();
    const id = els.exportTemplateSelect.value;
    const tpl = state.exportTemplates.find((t) => t.id === id);
    if (!tpl) return;
    els.exportTemplateSummary.textContent = t("{0} Variants: {1}", t(tpl.summary), tpl.variants.map(v => t(v.label)).join(" · "));
  }

  function renderAuditProfiles() {
    const selected = els.auditProfileSelect.value;
    els.auditProfileSelect.innerHTML = "";
    state.auditProfiles.forEach((prof) => {
      const opt = document.createElement("option");
      opt.value = prof.id;
      opt.textContent = t(prof.label);
      els.auditProfileSelect.appendChild(opt);
    });
    if (selected) els.auditProfileSelect.value = selected;
    updateAuditProfileSummary();
  }

  function updateAuditProfileSummary() {
    checkPackInputs();
    checkAuditInputs();
    const id = els.auditProfileSelect.value;
    const prof = state.auditProfiles.find((p) => p.id === id);
    if (!prof) return;
    const pol = prof.policy;
    const maxKbRaw = els.auditMaxKbInput.value.trim();
    const customKb = maxKbRaw !== "" ? Number(maxKbRaw) : NaN;
    const hasCustomKb = Number.isInteger(customKb) && customKb >= 1 && customKb <= 50000;
    const budgetText = hasCustomKb
      ? t("budget ≤{0} KB (override)", customKb)
      : pol.max_bytes
        ? t("budget ≤{0} KB", Math.round(pol.max_bytes / 1024))
        : t("no byte cap");
    const dimsText =
      pol.min_width && pol.min_height
        ? t("min {0}×{1}px", pol.min_width, pol.min_height)
        : pol.min_width
          ? t("min {0}px width", pol.min_width)
          : pol.min_height
            ? t("min {0}px height", pol.min_height)
            : t("any dims");
    const rules = [
      t("max upscale {0}×", pol.max_upscale_ratio.toFixed(2)),
      budgetText,
      dimsText,
      ...(pol.require_alpha_preserved ? [t("alpha preserved")] : []),
      pol.require_metadata_stripped ? t("EXIF strip required") : t("metadata optional"),
    ];
    els.auditProfileSummary.textContent = t("{0} Active gates: {1}.", t(prof.summary), rules.join(" · "));
  }

  function appendAuditParams(form, previous = null) {
    if (els.auditProfileSelect.value) {
      form.append("audit_profile", els.auditProfileSelect.value);
    }
    const maxKbRaw = els.auditMaxKbInput.value.trim();
    if (maxKbRaw || els.auditMaxKbInput.validity.badInput) {
      const parsed = Number(maxKbRaw);
      if (!Number.isInteger(parsed) || parsed < 1 || parsed > 50000) {
        if (previous) {
          if (previous.has("max_kb")) form.append("max_kb", previous.get("max_kb"));
          return;
        }
        throw new Error("Audit Max KB must be an integer between 1 and 50000.");
      }
      form.append("max_kb", String(parsed));
    }
  }

  function getValidatedCompressionParams(previous = null) {
    const qText = els.ctrlJpegQuality.value.trim();
    let quality = 90;
    if (qText !== "" || els.ctrlJpegQuality.validity.badInput) {
      const qRaw = Number(qText);
      if (Number.isInteger(qRaw) && qRaw >= 1 && qRaw <= 100) {
        quality = qRaw;
      } else if (previous) {
        quality = Number(previous.get("quality"));
      } else {
        throw new Error("JPEG Quality must be an integer between 1 and 100.");
      }
    }
    const kbRaw = els.ctrlTargetKb.value.trim();
    let targetKb = null;
    if (kbRaw !== "" || els.ctrlTargetKb.validity.badInput) {
      const parsed = Number(kbRaw);
      if (Number.isInteger(parsed) && parsed >= 1 && parsed <= 50000) {
        targetKb = parsed;
      } else if (previous) {
        targetKb = previous.has("target_kb") ? Number(previous.get("target_kb")) : null;
      } else {
        throw new Error("Target Max Size (KB) must be an integer between 1 and 50000.");
      }
    }
    return { quality, targetKb };
  }

  function renderSuggestionMode() {
    // Only a non-empty URL overrides the server. Read the current field even
    // when the health response arrives after the user has opened the drawer.
    const override = els.aiUrlInput.value.trim();
    const configured = override ? true : state.aiConfigured;
    const localOnly = els.localRulesOnly.checked;
    const source = localOnly ? "Local rules only until reload"
      : override ? "Page AI" : configured === null ? "AI status unknown"
      : configured ? "Server AI" : "Local rules";
    const scope = localOnly ? "Only the prompt goes to PixelPatch. No AI service is called."
      : configured === null
      ? "Your prompt and available dimensions may go to a service. No pixels."
      : configured ? "Sends your prompt and available dimensions to the configured service. No pixels."
      : "No prompt, dimensions or pixels sent to an AI service.";
    for (const status of [els.suggestionMode, els.drawerSuggestionMode]) {
      const label = document.createElement("strong");
      label.textContent = t("Next request: {0}", t(source));
      status.replaceChildren(label, " · ", t(scope));
    }
  }

  function clearSuggestion() {
    state.suggestionSeq++;
    state.suggestionPrompt = null;
    state.pendingSuggestion = null;
    els.suggestionBox.classList.add("hidden");
    els.applySuggestionBtn.disabled = true;
  }

  function checkSuggestionPrompt() {
    if (state.suggestionPrompt !== null && els.intentInput.value.trim() !== state.suggestionPrompt) {
      clearSuggestion();
    }
  }

  async function applySuggestion() {
    if (composing.has(els.intentInput)) return;
    checkSuggestionPrompt();
    const suggestion = state.pendingSuggestion;
    if (!suggestion) return;
    if (hasPixelCrop(suggestion.recipe)) {
      const revision = state.processSeq;
      if (!state.sourceBlob) {
        showError("Load an image before applying a pixel crop.");
        return;
      }
      try {
        await processRecipe(suggestion.recipe, undefined, state, "Retry Apply Suggestion.");
      } catch (err) {
        if (revision === state.processSeq && suggestion === state.pendingSuggestion) showError(err.recovery || err.message);
        return;
      }
      if (revision !== state.processSeq || suggestion !== state.pendingSuggestion) return;
    }
    state.recipe = structuredClone(suggestion.recipe);
    state.cropFallback = false;
    state.activePresetId = null;
    els.ctrlTargetKb.value = suggestion.suggested_target_kb ?? "";
    if (suggestion.suggested_format && ["png", "jpeg", "webp"].includes(suggestion.suggested_format)) {
      els.exportFormat.value = suggestion.suggested_format;
    }
    const label = message("Suggestion: {0}", suggestion.prompt.slice(0, 28));
    clearSuggestion();
    pushHistory(label, state.recipe, null);
    renderPresets();
    syncControlsFromRecipe();
    renderPipeline();
    syncJson();
    logActivity(
      suggestion.suggested_target_kb
        ? message("Applied suggested recipe (target <= {0} KB)", suggestion.suggested_target_kb)
        : message("Applied suggested recipe")
    );
    scheduleProcess(true);
  }

  let suggestionError = null;

  async function requestSuggestion(prompt) {
    clearSuggestion();
    state.suggestionPrompt = prompt;
    const seq = state.suggestionSeq;
    const previousError = state.error;
    const localOnly = els.localRulesOnly.checked;
    try {
      const payload = localOnly ? { prompt } : {
        prompt,
        width: state.sourceWidth || null,
        height: state.sourceHeight || null,
        ai_endpoint: els.aiUrlInput.value.trim() || null,
        ai_model: els.aiModelInput.value.trim() || null,
        ai_api_key: els.aiKeyInput.value.trim() || null,
      };
      const res = await fetch(localOnly ? "/api/suggest/local" : "/api/suggest", {
        method: "POST",
        redirect: localOnly ? "error" : "follow",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!res.ok) throw new Error("Suggestion request failed");
      const suggestion = await res.json();
      if (seq !== state.suggestionSeq) return;
      if (localOnly && (suggestion.source !== "offline_rules" || suggestion.fallback_reason)) {
        throw new Error("Suggestion request failed");
      }
      state.pendingSuggestion = suggestion;
      if (previousError && previousError === suggestionError && state.error === previousError) clearError();

      // Keep detached controls from acting on a later response.
      for (const key of ["applySuggestionBtn", "dismissSuggestionBtn"]) {
        const old = els[key];
        els[key] = old.cloneNode(true);
        old.replaceWith(els[key]);
      }
      els.applySuggestionBtn.addEventListener("click", () => {
        if (seq === state.suggestionSeq) applySuggestion();
      });
      els.dismissSuggestionBtn.addEventListener("click", () => {
        if (seq === state.suggestionSeq) clearSuggestion();
      });
      renderSuggestion();
      els.suggestionBox.classList.remove("hidden");
      logActivity(message("Suggested recipe ({0}) — unapplied", () => suggestionSource(suggestion)));
    } catch (err) {
      if (seq === state.suggestionSeq && state.error === previousError && (!previousError || previousError === suggestionError)) {
        showError(localOnly ? "Local rules unavailable. Check the PixelPatch server and retry. No AI request was made."
          : err.message || "Suggestion request failed");
        suggestionError = state.error;
      }
    }
  }

  function suggestionText(raw) {
    if (Object.hasOwn(zh, raw)) return t(raw);
    // The offline parser chooses its hints by prompt language. Reuse the
    // paired translations when the Studio language differs from the prompt.
    const english = Object.keys(zh).find(key => zh[key] === raw);
    return english ? t(english) : raw;
  }

  function isServiceSuggestion(suggestion) {
    return suggestion.source === "open_ai_compatible" || suggestion.source === "openai_compatible";
  }

  function suggestionSource(suggestion) {
    if (suggestion.source === "offline_rules") return t("Local rules");
    return t(isServiceSuggestion(suggestion) ? "OpenAI-compatible service" : suggestion.source);
  }

  function renderSuggestion() {
    const suggestion = state.pendingSuggestion;
    const hints = suggestion.unsupported_hints || [];
    const intents = suggestion.matched_intents || [];
    const ops = suggestion.recipe.operations || [];
    const source = suggestionSource(suggestion);
    els.suggestionSource.textContent = `${t("This suggestion: {0}", source)} · ${Math.round(suggestion.confidence * 100)}%`;
    let rationale = suggestionText(suggestion.rationale);
    if (language === "zh-CN" && suggestion.source === "offline_rules" && intents.length) {
      const matches = intents.map(intent => {
        const aspect = intent.match(/^crop_(\d+)_(\d+)$/);
        return aspect ? t("{0}:{1} crop", ...aspect.slice(1)) : t(intent);
      });
      rationale = t("Offline rule match: {0}.", matches.join("、"));
    } else if (isServiceSuggestion(suggestion)) {
      const model = suggestion.rationale.match(/`([\w.:-]{1,64})`/);
      rationale = model
        ? t("Suggested via OpenAI-compatible model `{0}` (text-only; zero pixels uploaded).", model[1])
        : t("Suggested by an OpenAI-compatible model. No image pixels sent.");
    }
    els.suggestionRationale.textContent = rationale;
    els.suggestionTags.innerHTML = "";
    const tags = ops.map(formatOpLabel);
    if (suggestion.suggested_target_kb) {
      const fmt = (suggestion.suggested_format || "jpeg").toUpperCase();
      tags.push(t("target <= {0} KB ({1})", suggestion.suggested_target_kb, fmt));
    }
    for (const label of tags) {
      const span = document.createElement("span");
      span.className = "tag";
      span.textContent = label;
      els.suggestionTags.appendChild(span);
    }
    els.suggestionHints.textContent = hints.map(suggestionText).join(" ");
    els.suggestionHints.classList.toggle("hidden", !hints.length);
    const unsupported = !tags.length && !intents.length && hints.length > 0;
    els.dismissSuggestionBtn.textContent = t("Dismiss");
    els.applySuggestionBtn.disabled = unsupported;
    els.applySuggestionBtn.textContent = t(unsupported ? "Unsupported" : "Apply Suggestion");
    els.suggestionFallback.textContent = suggestion.fallback_reason
      ? t("The AI request failed. Local rules were used. The service may have received your prompt and dimensions.") : "";
    els.suggestionFallback.classList.toggle("hidden", !suggestion.fallback_reason);
  }

  function loadSampleImage() {
    return loadImageFile(null, "pixelpatch-studio-sample.png");
  }

  async function loadImageFile(file, displayName = null, toastMessage = null) {
    // A pending import must not change the recipe the replacement will reuse.
    const interrupted = pendingImport?.current() ? pendingImport.action : null;
    const seq = ++state.importSeq;
    cropExportDialog.close();
    clearPack();
    // Invalidate an outstanding retry as soon as a replacement is chosen.
    if (state.previewFailure && state.processStatus === "RUNNING") {
      cancelProcess();
      state.processStatus = "ERROR";
      renderProcessStatus();
    }
    state.sourceRequest?.abort();
    const request = new AbortController();
    state.sourceRequest = request;
    const filename = displayName || file?.name || "image.png";
    const revision = state.processSeq;
    const reportError = error => {
      if (request.signal.aborted) return;
      if (interrupted && seq === state.importSeq && revision === state.processSeq) {
        const detail = typeof error === "function" ? error : () => errorText(error);
        const key = state.sourceBlob
          ? "{0} Original image kept. Recipe not applied. {1}"
          : "{0} Recipe not applied. {1}";
        showError(message(key, detail, () => t(interrupted)));
      } else {
        showError(error);
      }
    };
    try {
      let blob = file;
      if (!blob) {
        const res = await fetch("/api/sample", { signal: request.signal });
        if (!res.ok) throw new Error("Failed to load sample");
        blob = await res.blob();
      }
      if (request.signal.aborted) return false;
      if (!await setSourceImage(blob, filename, request.signal, reportError)) return false;
      logActivity(file ? message("Opened local file: {0} ({1})", filename, formatBytes(file.size))
        : message("Loaded deterministic studio sample PNG"));
      if (toastMessage) showToast(toastMessage);
      return true;
    } catch (err) {
      reportError(err.recovery || err.message);
      return false;
    } finally {
      if (state.sourceRequest === request) state.sourceRequest = null;
    }
  }

  // HEIC/HEIF/AVIF from phones: Safari can preview them, but the Rust engine
  // cannot decode them, so say so up front instead of "corrupted image".
  function unsupportedCameraFormat(blob, filename) {
    const ext = (String(filename || "").split(".").pop() || "").toLowerCase();
    const type = String(blob?.type || "").toLowerCase();
    if (["heic", "heif", "hif"].includes(ext) || /image\/hei[cf]/.test(type)) return "HEIC/HEIF";
    if (ext === "avif" || type === "image/avif") return "AVIF";
    return null;
  }

  async function setSourceImage(blob, filename, signal, reportError) {
    const cameraFormat = unsupportedCameraFormat(blob, filename);
    if (cameraFormat) {
      reportError(
        message("{0}: {1} images are not supported. Convert it to JPEG first (macOS: sips -s format jpeg in.heic --out in.jpg), or set iPhone Settings > Camera > Formats to Most Compatible.", filename, cameraFormat)
      );
      return false;
    }
    const tempUrl = URL.createObjectURL(blob);
    try {
      const probe = new Image();
      probe.src = tempUrl;
      try {
        await probe.decode();
      } catch {
        reportError(message("Unsupported or corrupted image file: {0}", filename));
        return false;
      }

      // Keep the current document exportable while the candidate is processed.
      // An edit during the request requires a fresh preview with the latest settings.
      const source = { sourceBlob: blob, sourceFilename: filename };
      while (!signal.aborted) {
        const revision = state.processSeq;
        const recipe = state.recipe;
        const changed = () => revision !== state.processSeq || recipe !== state.recipe;
        let result;
        try {
          result = await previewSource(source, recipe, signal);
        } catch (err) {
          if (!changed()) throw err;
          continue;
        }
        if (signal.aborted) return false;
        if (changed()) continue;
        commitSourceImage(blob, filename, tempUrl, result);
        return true;
      }
      return false;
    } finally {
      if (state.sourceUrl !== tempUrl) URL.revokeObjectURL(tempUrl);
    }
  }

  async function previewSource(source, recipe, signal) {
    try {
      return { preview: await processRecipe(recipe, signal, source, "Open the image again.") };
    } catch (err) {
      // Only image-dependent recipe errors warrant a retry with the original.
      if (signal.aborted || !/^invalid (crop rectangle |resize target:)/.test(err.message)) throw err;
      return {
        preview: await processRecipe(initialRecipe(), signal, source, "Open the image again."),
        incompatibility: err.message,
      };
    }
  }

  function commitSourceImage(blob, filename, tempUrl, { preview, incompatibility }) {
    state.cropFallback = !!incompatibility?.startsWith("invalid crop rectangle ");
    cancelProcess();
    clearSuggestion();
    clearPack();
    if (!state.toast?.owner) clearToast();
    if (state.sourceUrl) URL.revokeObjectURL(state.sourceUrl);
    state.sourceBlob = blob;
    state.sourceFilename = filename;
    state.sourceName = filename.replace(/\.[^.]+$/, "") || "image";
    state.sourceUrl = tempUrl;
    state.sourceNumber++;
    state.sourceWidth = preview.report.before.width;
    state.sourceHeight = preview.report.before.height;

    els.beforeImg.src = state.sourceUrl;
    els.emptyStage.classList.add("hidden");
    els.compareViewport.classList.remove("hidden");
    els.exportBtn.disabled = !!activeExport;
    const dimensions = `${state.sourceWidth}×${state.sourceHeight}`;
    document.getElementById("sourceFilename").textContent = filename;
    document.getElementById("sourceSize").textContent = ` · ${dimensions} · ${formatBytes(blob.size)}`;
    document.getElementById("sourceInfoName").textContent = filename;
    document.getElementById("sourceInfoDimensions").textContent = dimensions + " px";
    document.getElementById("noSource").classList.add("hidden");
    els.sourceInfoBtn.classList.remove("hidden");
    updateComparisonView();
    // Only the original and the successfully processed recipe are known to
    // work on this image. Never carry an unchecked undo or redo branch over.
    state.history = [];
    state.historyIndex = -1;
    pushHistory(message("Initial (Original)"), initialRecipe());
    if (incompatibility) {
      state.recoveryRecipe = JSON.stringify(state.recipe, null, 2);
      saveDraft();
      els.restoreRecipeBtn.classList.remove("hidden");
      state.recipe = initialRecipe();
      state.activePresetId = null;
    } else {
      pushHistory(message("Reused recipe"), state.recipe, state.activePresetId);
    }
    renderPresets();
    syncControlsFromRecipe();
    renderPipeline();
    displayPreview(preview);
    if (incompatibility) {
      showError(message("{0}. Using the original image. Restore the previous recipe as a draft in History.",
        () => errorText(incompatibility)));
    }
  }

  function onControlsChanged(event) {
    const recipe = rebuildRecipeFromControls(event.target);
    if (hasPixelCrop(recipe)) {
      scheduleProcess(false, { recipe, label: message("Adjust parameters") });
      renderHistory();
      return;
    }
    state.recipe = recipe;
    if (recipe.operations.length) state.cropFallback = false;
    state.activePresetId = null;
    renderPresets();
    els.undoBtn.disabled = els.panelUndoBtn.disabled = false;
    els.redoBtn.disabled = els.panelRedoBtn.disabled = true;
    renderPipeline();
    syncJson();
    scheduleProcess(false);
    clearTimeout(state.historyCommitTimer);
    state.historyCommitTimer = setTimeout(() => commitControlHistory(message("Adjust parameters")), 550);
  }

  function commitControlHistory(label) {
    if (state.pendingEdit || state.historyCommitTimer === null) return;
    clearTimeout(state.historyCommitTimer);
    state.historyCommitTimer = null;
    pushHistory(label, state.recipe, null);
  }

  function rebuildRecipeFromControls(control) {
    const changedOp = {
      ctrlExposure: "exposure", ctrlBrightness: "brightness", ctrlContrast: "contrast",
      ctrlSaturation: "saturation", ctrlTemperature: "temperature", ctrlSharpen: "sharpen",
      ctrlAutoLevel: "auto_level", ctrlGrayscale: "grayscale", ctrlAspect: "center_crop",
      ctrlResizeFit: "resize", ctrlResizeW: "resize", ctrlResizeH: "resize",
      ctrlPadSquare: "pad_square", ctrlPadPercent: "pad_square",
    }[control.id];
    const prevOps = (state.pendingEdit?.recipe || state.recipe).operations;
    const prevAutoLevel = prevOps.findLast((o) => o.op === "auto_level");
    const prevSharpen = prevOps.findLast((o) => o.op === "sharpen");
    const prevPad = prevOps.findLast((o) => o.op === "pad_square");

    const ops = [];

    const aspect = els.ctrlAspect.value;
    if (aspect) {
      const [aw, ah] = aspect.split(":").map(Number);
      if (aw > 0 && ah > 0) {
        ops.push({ op: "center_crop", aspect_w: aw, aspect_h: ah });
      }
    }

    const rw = parseInt(els.ctrlResizeW.value, 10);
    const rh = parseInt(els.ctrlResizeH.value, 10);
    if ((Number.isFinite(rw) && rw >= 16) || (Number.isFinite(rh) && rh >= 16)) {
      ops.push({
        op: "resize",
        width: Number.isFinite(rw) && rw >= 16 ? rw : null,
        height: Number.isFinite(rh) && rh >= 16 ? rh : null,
        fit: els.ctrlResizeFit.value || "contain",
      });
    }

    if (els.ctrlAutoLevel.checked) {
      ops.push({ op: "auto_level", clip_percent: prevAutoLevel?.clip_percent ?? 1.0 });
    }

    const exp = parseFloat(els.ctrlExposure.value);
    els.valExposure.textContent = `${exp >= 0 ? "+" : ""}${exp.toFixed(2)} EV`;
    if (Math.abs(exp) > 0.001) ops.push({ op: "exposure", stops: exp });

    const bri = parseFloat(els.ctrlBrightness.value);
    els.valBrightness.textContent = `${bri >= 0 ? "+" : ""}${bri.toFixed(2)}`;
    if (Math.abs(bri) > 0.001) ops.push({ op: "brightness", delta: bri });

    if (els.ctrlGrayscale.checked) {
      ops.push({ op: "grayscale" });
    }

    const con = parseFloat(els.ctrlContrast.value);
    els.valContrast.textContent = `${con >= 0 ? "+" : ""}${con.toFixed(2)}`;
    if (Math.abs(con) > 0.001) ops.push({ op: "contrast", amount: con });

    const temp = parseFloat(els.ctrlTemperature.value);
    els.valTemperature.textContent = `${temp >= 0 ? "+" : ""}${temp.toFixed(2)}`;
    if (Math.abs(temp) > 0.001) ops.push({ op: "temperature", shift: temp });

    const sat = parseFloat(els.ctrlSaturation.value);
    els.valSaturation.textContent = `${sat >= 0 ? "+" : ""}${sat.toFixed(2)}`;
    if (Math.abs(sat) > 0.001) ops.push({ op: "saturation", amount: sat });

    const shp = parseFloat(els.ctrlSharpen.value);
    els.valSharpen.textContent = shp.toFixed(2);
    if (shp > 0.001) ops.push({ op: "sharpen", amount: shp, radius: prevSharpen?.radius ?? 1.1 });

    const padSz = parseInt(els.ctrlPadSquare.value, 10);
    const padPct = parseFloat(els.ctrlPadPercent.value);
    if (Number.isFinite(padSz) && padSz >= 32) {
      ops.push({
        op: "pad_square",
        size: padSz,
        padding_percent: Number.isFinite(padPct) ? Math.min(35, Math.max(0, padPct)) : 8.0,
        background: prevPad?.background ? [...prevPad.background] : [255, 255, 255, 255],
      });
    }

    // Keep the original order and precision of unrelated imported or preset operations.
    const updated = [...prevOps];
    if (changedOp) {
      const replacement = ops.find(op => op.op === changedOp);
      const index = updated.findLastIndex(op => op.op === changedOp);
      if (index !== -1) {
        updated.splice(index, 1, ...(replacement ? [replacement] : []));
      } else if (replacement) {
        const order = ops.map(op => op.op);
        const next = updated.findIndex(op => order.indexOf(op.op) > order.indexOf(changedOp));
        updated.splice(next < 0 ? updated.length : next, 0, replacement);
      }
    }
    return {
      version: 1,
      name: "Custom Pipeline",
      strip_metadata: els.ctrlStripMetadata.checked,
      operations: updated,
    };
  }

  function syncControlsFromRecipe() {
    let expVal = 0;
    let briVal = 0;
    let conVal = 0;
    let satVal = 0;
    let tempVal = 0;
    let shpVal = 0;
    els.ctrlExposure.value = 0;
    els.ctrlBrightness.value = 0;
    els.ctrlContrast.value = 0;
    els.ctrlSaturation.value = 0;
    els.ctrlTemperature.value = 0;
    els.ctrlSharpen.value = 0;
    els.ctrlAutoLevel.checked = false;
    els.ctrlGrayscale.checked = false;
    els.ctrlStripMetadata.checked = state.recipe.strip_metadata !== false;
    els.ctrlAspect.value = "";
    els.ctrlResizeW.value = "";
    els.ctrlResizeH.value = "";
    els.ctrlResizeFit.value = "contain";
    els.ctrlPadSquare.value = "";
    els.ctrlPadPercent.value = 8;

    for (const op of state.recipe.operations || []) {
      switch (op.op) {
        case "exposure": expVal = Number(op.stops) || 0; els.ctrlExposure.value = expVal; break;
        case "brightness": briVal = Number(op.delta) || 0; els.ctrlBrightness.value = briVal; break;
        case "contrast": conVal = Number(op.amount) || 0; els.ctrlContrast.value = conVal; break;
        case "saturation": satVal = Number(op.amount) || 0; els.ctrlSaturation.value = satVal; break;
        case "temperature": tempVal = Number(op.shift) || 0; els.ctrlTemperature.value = tempVal; break;
        case "sharpen": shpVal = Number(op.amount) || 0; els.ctrlSharpen.value = shpVal; break;
        case "auto_level": els.ctrlAutoLevel.checked = true; break;
        case "grayscale": els.ctrlGrayscale.checked = true; break;
        case "center_crop": {
          const val = `${op.aspect_w}:${op.aspect_h}`;
          if (!Array.from(els.ctrlAspect.options).some((opt) => opt.value === val)) {
            const customOpt = document.createElement("option");
            customOpt.value = val;
            customOpt.dataset.custom = "";
            customOpt.textContent = t("{0} Custom", val);
            els.ctrlAspect.appendChild(customOpt);
          }
          els.ctrlAspect.value = val;
          break;
        }
        case "resize":
          els.ctrlResizeW.value = op.width || "";
          els.ctrlResizeH.value = op.height || "";
          els.ctrlResizeFit.value = op.fit || "contain";
          break;
        case "pad_square":
          els.ctrlPadSquare.value = op.size || "";
          els.ctrlPadPercent.value = op.padding_percent ?? 8;
          break;
      }
    }

    els.valExposure.textContent = `${expVal >= 0 ? "+" : ""}${expVal.toFixed(2)} EV`;
    els.valBrightness.textContent = `${briVal >= 0 ? "+" : ""}${briVal.toFixed(2)}`;
    els.valContrast.textContent = `${conVal >= 0 ? "+" : ""}${conVal.toFixed(2)}`;
    els.valSaturation.textContent = `${satVal >= 0 ? "+" : ""}${satVal.toFixed(2)}`;
    els.valTemperature.textContent = `${tempVal >= 0 ? "+" : ""}${tempVal.toFixed(2)}`;
    els.valSharpen.textContent = shpVal.toFixed(2);
  }

  function renderPipeline() {
    updateExportStatus();
    checkPackInputs();
    checkBatchInputs();
    els.pipelineList.innerHTML = "";
    const ops = state.recipe.operations || [];
    const count = t(ops.length === 1 ? "{0} op" : "{0} ops", ops.length);
    els.pipelineCountMeta.textContent = count;
    const metaTag = t(state.recipe.strip_metadata !== false ? "EXIF strip" : "Keep if unchanged");
    els.activeRecipePill.textContent = `${count} · ${metaTag}`;
    if (ops.length === 0) {
      els.pipelineList.innerHTML = `<div class="empty-muted">${t(state.recipe.strip_metadata ? "No pixel operations active (metadata strip enabled)." : "No pixel operations active.")}</div>`;
    } else {
      ops.forEach((op, idx) => {
        const row = document.createElement("div");
        row.className = "pipeline-step";
        const label = formatOpLabel(op);
        row.innerHTML = `
          <div><span class="step-index">${idx + 1}.</span>${escapeHtml(label)}</div>
          <button type="button" class="step-remove" title="${t("Remove step")}" aria-label="${escapeHtml(t("Remove step {0}: {1}", idx + 1, label))}">×</button>
        `;
        row.querySelector(".step-remove").addEventListener("click", () => {
          const removed = () => formatOpLabel(op);
          const recipe = structuredClone(state.recipe);
          recipe.operations.splice(idx, 1);
          const label = message("Removed {0}", removed);
          if (hasPixelCrop(recipe)) {
            scheduleProcess(true, { recipe, label });
          } else {
            commitRecipe(recipe, label);
            scheduleProcess(true);
          }
        });
        els.pipelineList.appendChild(row);
      });
    }
  }

  function readTabDraft() {
    let stored;
    try {
      stored = sessionStorage.getItem(TAB_DRAFT_KEY);
    } catch {
      tabDraft.error = "Tab storage is unavailable. Draft saving is off.";
      return;
    }
    if (stored === null) return;
    // The envelope is a single JSON string. The editor text itself can be
    // empty, unfinished or invalid and must never be parsed as a recipe here.
    try {
      const text = JSON.parse(stored);
      if (typeof text === "string") {
        tabDraft.pending = text;
        return;
      }
    } catch {
      // Leave the damaged entry in place until the user chooses to clear it.
    }
    tabDraft.error = "The stored draft is damaged. Clear it to enable saving again.";
  }

  function saveTabDraft() {
    if (!tabDraft.enabled || composing.has(els.recipeJsonArea)) return;
    try {
      sessionStorage.setItem(TAB_DRAFT_KEY, JSON.stringify(els.recipeJsonArea.value));
    } catch (err) {
      tabDraft.enabled = false;
      tabDraft.writeFailed = true;
      tabDraft.error = err?.name === "QuotaExceededError"
        ? "Draft storage is full. Reloading may restore older text. Copy uses the applied recipe only."
        : "Draft could not be saved. Reloading may restore older text. Copy uses the applied recipe only.";
      renderTabDraft();
    }
  }

  function clearTabDraft() {
    tabDraft.enabled = false;
    try {
      sessionStorage.removeItem(TAB_DRAFT_KEY);
      tabDraft.pending = null;
      tabDraft.writeFailed = false;
      tabDraft.error = null;
    } catch {
      tabDraft.error = "Could not clear the draft. Saving is off. Try clearing it again.";
    }
    renderTabDraft();
  }

  function renderTabDraft() {
    const pending = tabDraft.pending !== null;
    const off = !tabDraft.enabled && !pending && !tabDraft.error;
    els.enableTabDraft.classList.toggle("hidden", !off);
    els.restoreTabDraft.classList.toggle("hidden", !pending);
    els.clearTabDraft.classList.toggle("hidden", off);
    els.clearTabDraft.textContent = t(tabDraft.enabled ? "Turn off & clear" : "Clear draft");
    // Keep one TXT action and its original handler, including on composition blur.
    const save = els.saveEditorTextBtn;
    const home = tabDraft.writeFailed ? els.clearTabDraft.parentElement : els.editorDiffers;
    if (save.parentElement !== home) home.insertBefore(save, tabDraft.writeFailed ? els.clearTabDraft : null);
    save.classList.toggle("btn-secondary", tabDraft.writeFailed);
    save.classList.toggle("btn-ghost", !tabDraft.writeFailed);
    els.tabDraftStatus.classList.toggle("warning", !!tabDraft.error);
    els.tabDraftStatus.textContent = t(tabDraft.error || (pending
      ? "Draft found. Restore it into the editor or clear it. Saving is paused."
      : tabDraft.enabled ? "Saving the current text for reloads in this tab." : "Tab drafts are off."));
  }

  // Keep hand-edited editor text before Studio replaces it. Unchanged synced
  // text and existing drafts are skipped, so slider moves and repeated syncs
  // do not add entries. Whitespace is kept exactly. Drafts stay in page memory.
  function saveDraft() {
    const text = composing.get(els.recipeJsonArea) ?? els.recipeJsonArea.value;
    if (text === state.editorText || state.savedDrafts.includes(text)) return false;
    state.savedDrafts.push(text);
    renderDrafts();
    return true;
  }

  function renderDrafts() {
    els.savedDrafts.replaceChildren();
    state.savedDrafts.forEach((text, index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "btn-secondary btn-sm";
      button.dataset.draft = index + 1;
      button.textContent = t("Restore draft {0}", index + 1);
      button.title = text.slice(0, 160);
      button.addEventListener("click", () => restoreText(text));
      els.savedDrafts.appendChild(button);
    });
  }

  async function loadEditorText(file) {
    const seq = ++state.importSeq;
    const revision = state.processSeq;
    const current = () => seq === state.importSeq && revision === state.processSeq;
    let text;
    try {
      const bytes = await file.arrayBuffer();
      // Preserve even a leading U+FEFF saved from the editor. Invalid bytes
      // must not silently become replacement characters on the next save.
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    } catch {
      if (current()) showToast(message("Could not read this file as UTF-8 text. Try another file."),
        null, els.loadEditorTextBtn, "UTF-8 read failed. Try another file.");
      return;
    }
    if (!current()) return;
    // The textarea exposes LF line endings. Reopening the same text should
    // not add a recovery entry or rewrite a tab draft.
    if (text.replace(/\r\n?/g, "\n") !== els.recipeJsonArea.value) restoreText(text, true);
    showToast(message("Text loaded locally. Apply JSON to update the preview."),
      null, els.loadEditorTextBtn, "Text loaded locally. Not applied.");
  }

  function restoreText(text, fromFile = false) {
    // A previous recovery can be the editor baseline without being applied.
    // Preserve that text too before replacing it with a local file.
    if (fromFile) state.editorText = JSON.stringify(state.recipe, null, 2);
    saveDraft();
    state.importSeq++;
    // While tracking a tab draft, keep the synced recipe as the baseline so
    // a later recipe change also preserves restored text in numbered drafts.
    if (!fromFile && !tabDraft.enabled && tabDraft.pending === null) state.editorText = text;
    els.recipeJsonArea.value = text;
    saveTabDraft();
    renderEditorDiffers();
    els.recipeJsonArea.focus();
    if (fromFile) return;
    showToast(state.savedDrafts.length
      ? message("Loaded into the editor. Your edits are saved under Restore draft.")
      : message("Recipe loaded into the editor. Apply it to update the preview."));
  }

  // An emptied editor is kept like any other edit. At load, callers pass
  // preserve=false, and saveDraft skips text equal to the last synced JSON.
  // Shown only while the editor differs from the applied recipe, so the
  // default layout stays unchanged. Text stays local and is never applied.
  function renderEditorDiffers() {
    const text = composing.get(els.recipeJsonArea) ?? els.recipeJsonArea.value;
    // Compare with the applied recipe itself. A restored draft can become the
    // draft baseline (state.editorText) without being applied.
    const differs = text !== JSON.stringify(state.recipe, null, 2);
    els.editorDiffers.classList.toggle("hidden", !differs);
    const status = els.editorDiffers.querySelector("span");
    const note = differs ? t("Editor text is not applied. Save .json and Copy use the applied recipe.") : "";
    if (status.textContent !== note) status.textContent = note;
    // Replacing the label during composition blur can cancel a WebKit tap.
    const label = t("Save editor text (.txt)");
    if (els.saveEditorTextBtn.textContent !== label) els.saveEditorTextBtn.textContent = label;
  }

  let editorTextNumber = 0;

  function saveEditorText() {
    // Use the confirmed text, never an unconfirmed IME candidate.
    const text = composing.get(els.recipeJsonArea) ?? els.recipeJsonArea.value;
    // Keep long names within browser byte limits, like image exports.
    const filename = imageDownloadName(batchDownloadStem(state.sourceFilename || "pixelpatch"),
      `-editor-text-${pageExportId}-${++editorTextNumber}`, "txt");
    try {
      requestDownload(new Blob([text], { type: "text/plain;charset=utf-8" }), filename, els.saveEditorTextBtn);
    } catch {
      const failure = "Download failed. Try again.";
      showToast(message(failure), null, els.saveEditorTextBtn, failure);
      return;
    }
    showDownloadRequest(filename, null, els.saveEditorTextBtn);
    logActivity(message("Download requested for {0}", filename));
  }

  function syncJson(preserve = true) {
    if (preserve && saveDraft()) {
      logActivity(message("Kept your unapplied JSON as Restore draft {0}", state.savedDrafts.length));
    }
    state.editorText = els.recipeJsonArea.value = JSON.stringify(state.recipe, null, 2);
    saveTabDraft();
    renderEditorDiffers();
  }

  function formatOpLabel(op) {
    switch (op.op) {
      case "exposure": return `${t(op.op)} (${op.stops >= 0 ? "+" : ""}${op.stops} EV)`;
      case "brightness": return `${t(op.op)} (${op.delta >= 0 ? "+" : ""}${op.delta})`;
      case "contrast": return `${t(op.op)} (${op.amount >= 0 ? "+" : ""}${op.amount})`;
      case "saturation": return `${t(op.op)} (${op.amount >= 0 ? "+" : ""}${op.amount})`;
      case "temperature": return `${t(op.op)} (${op.shift >= 0 ? "+" : ""}${op.shift})`;
      case "sharpen": return `${t(op.op)} (${op.amount})`;
      case "grayscale": return `${t(op.op)} (Rec.709)`;
      case "auto_level": return `${t(op.op)} (${op.clip_percent ?? 1}%)`;
      case "center_crop": return `${t(op.op)} (${op.aspect_w}:${op.aspect_h})`;
      case "crop": return `${t(op.op)} (${op.width}×${op.height})`;
      case "resize": return `${t(op.op)} (${op.width ?? t("auto")}×${op.height ?? t("auto")} ${t(op.fit || "contain")})`;
      case "pad_square": return `${t(op.op)} (${op.size}² · ${op.padding_percent ?? 8}% ${t("pad")})`;
      default: return op.op;
    }
  }

  function renderProcessStatus() {
    els.applyStateBadge.textContent = t(state.processStatus);
    const retrying = state.processStatus === "RUNNING";
    const visible = !!state.previewFailure;
    if (!visible && document.activeElement === els.retryPreviewBtn) {
      els.viewModesBar.querySelector('[aria-selected="true"]').focus({ preventScroll: true });
    }
    els.previewRecovery.classList.toggle("hidden", !visible);
    els.retryPreviewBtn.setAttribute("aria-disabled", String(retrying));
    els.previewRetryStatus.textContent = visible
      ? t(retrying ? "Retrying preview…" : "Showing the last successful preview.") : "";
  }

  function retryPreview() {
    if (!state.previewFailure || state.processStatus !== "ERROR" || state.sourceRequest) return;
    state.processSeq++;
    state.processStatus = "RUNNING";
    renderProcessStatus();
    runProcess();
  }

  function cancelProcess() {
    cropExportDialog.close();
    clearTimeout(state.debounceTimer);
    state.processSeq++;
    state.processAbortController?.abort();
    if (state.pendingEdit) {
      state.pendingEdit = null;
      state.processStatus = state.lastReport ? "APPLIED" : "READY";
      renderProcessStatus();
    }
  }

  function scheduleProcess(immediate, edit = null) {
    updateExportStatus();
    checkBatchInputs();
    cancelProcess();
    if (!state.sourceBlob) return;
    state.previewFailure = null;
    state.pendingEdit = edit;
    state.processStatus = "RUNNING";
    renderProcessStatus();
    const largeImage = Math.max(state.sourceWidth, state.sourceHeight) >= 2400;
    const delay = immediate ? 10 : largeImage ? 260 : 120;
    state.debounceTimer = setTimeout(runProcess, delay);
  }

  async function processRecipe(recipe, signal, source = state, action = "Choose Retry preview.") {
    const { quality, targetKb } = getValidatedCompressionParams();
    const form = new FormData();
    form.append("image", source.sourceBlob, source.sourceFilename);
    form.append("recipe", JSON.stringify(recipe));
    form.append("format", els.exportFormat.value);
    form.append("quality", String(quality));
    if (targetKb !== null) form.append("target_kb", String(targetKb));

    return requestWithRecovery("/api/process", { method: "POST", body: form, signal }, action);
  }

  function displayPreview(data, previousError = state.error) {
    if (state.error === previousError && previousError !== batch.error && previousError !== exportError &&
        (!state.previewFailure || previousError === state.previewFailure)) clearError();
    state.previewFailure = null;
    els.afterImg.src = `data:${data.mime_type};base64,${data.image_base64}`;
    state.lastReport = data.report;
    renderReport(data.report);
    for (const warning of data.report.warnings || []) {
      logActivity(message("Note: {0}", () => warningText(warning)));
    }
    state.processStatus = "APPLIED";
    renderProcessStatus();
  }

  async function runProcess() {
    if (!state.sourceBlob) return;
    const controller = new AbortController();
    state.processAbortController = controller;
    const seq = state.processSeq;
    const previousError = state.error;
    try {
      const data = await processRecipe(state.pendingEdit?.recipe || state.recipe, controller.signal);
      if (seq !== state.processSeq) return;
      if (state.pendingEdit) {
        const { recipe, label } = state.pendingEdit;
        state.pendingEdit = null;
        commitRecipe(recipe, label);
      }
      displayPreview(data, previousError);
    } catch (err) {
      if (err.name === "AbortError" || seq !== state.processSeq) return;
      if (state.pendingEdit) {
        state.pendingEdit = null;
        syncControlsFromRecipe();
        renderHistory();
      }
      const retrying = !!state.previewFailure;
      const ownError = previousError === state.previewFailure;
      state.previewFailure = err instanceof TransferError ? err.recovery : null;
      state.processStatus = "ERROR";
      renderProcessStatus();
      if (state.error === previousError && (!previousError ||
          (previousError !== batch.error && previousError !== exportError && (!retrying || ownError)))) {
        showError(err.recovery || err.message);
      }
    } finally {
      if (state.processAbortController === controller) {
        state.processAbortController = null;
      }
    }
  }

  function renderReport(r) {
    const dimsChanged = r.before.width !== r.after.width || r.before.height !== r.after.height;
    els.metricDims.textContent = dimsChanged
      ? `${r.before.width}×${r.before.height} → ${r.after.width}×${r.after.height}`
      : `${r.after.width}×${r.after.height}`;

    const sign = r.comparison.byte_delta_percent > 0 ? "+" : "";
    els.metricSize.textContent = `${formatBytes(r.after.bytes)} (${sign}${r.comparison.byte_delta_percent}%)`;
    els.metricSim.textContent = `${(r.comparison.perceptual_similarity * 100).toFixed(1)}%`;
    els.metricPsnr.textContent = r.comparison.identical_pixels
      ? t("Identical")
      : r.comparison.psnr_db != null
        ? `${Number(r.comparison.psnr_db).toFixed(2)} dB`
        : t("Resized");
    els.metricTime.textContent = `${r.total_duration_ms.toFixed(1)} ms`;
    els.metricMeta.textContent = r.metadata_stripped ? t("Stripped") : t("Kept");
    els.alphaBadge.textContent = r.before.has_alpha
      ? (r.alpha_preserved ? t("Alpha preserved") : t("Alpha flattened"))
      : t("Opaque");

    els.reportSummary.innerHTML = `
      <div class="stat-tile">
        <div class="stat-tile-label">${t("Luminance")}</div>
        <div class="stat-tile-val">${r.before.mean_luminance.toFixed(2)} → ${r.after.mean_luminance.toFixed(2)}</div>
      </div>
      <div class="stat-tile">
        <div class="stat-tile-label">${t("Contrast (SD)")}</div>
        <div class="stat-tile-val">${r.before.luminance_std.toFixed(2)} → ${r.after.luminance_std.toFixed(2)}</div>
      </div>
      <div class="stat-tile">
        <div class="stat-tile-label">${t("Saturation")}</div>
        <div class="stat-tile-val">${r.before.mean_saturation.toFixed(2)} → ${r.after.mean_saturation.toFixed(2)}</div>
      </div>
      <div class="stat-tile">
        <div class="stat-tile-label">${t("Steps Applied")}</div>
        <div class="stat-tile-val">${r.applied_operations.length} · ${r.output_format.toUpperCase()}</div>
      </div>
    `;

    els.stepTimings.innerHTML = "";
    (r.applied_operations || []).forEach((s, i) => {
      const div = document.createElement("div");
      div.className = "timing-row";
      div.innerHTML = `<span>${i + 1}. ${escapeHtml(t(s.op))}</span><span>${s.duration_ms.toFixed(2)} ms</span>`;
      els.stepTimings.appendChild(div);
    });
  }

  function updateComparisonView() {
    const pct = parseFloat(els.splitSlider.value);
    if (state.viewMode === "split") {
      els.beforeClip.classList.remove("hidden");
      els.splitDivider.classList.remove("hidden");
      els.splitSlider.classList.remove("hidden");
      els.beforeBadge.classList.remove("hidden");
      els.afterBadge.classList.remove("hidden");
      els.beforeClip.style.clipPath = `inset(0 ${100 - pct}% 0 0)`;
      els.splitDivider.style.left = `${pct}%`;
    } else if (state.viewMode === "before") {
      els.beforeClip.classList.remove("hidden");
      els.splitDivider.classList.add("hidden");
      els.splitSlider.classList.add("hidden");
      els.beforeBadge.classList.remove("hidden");
      els.afterBadge.classList.add("hidden");
      els.beforeClip.style.clipPath = "inset(0 0 0 0)";
    } else {
      els.beforeClip.classList.add("hidden");
      els.splitDivider.classList.add("hidden");
      els.splitSlider.classList.add("hidden");
      els.beforeBadge.classList.add("hidden");
      els.afterBadge.classList.remove("hidden");
    }
  }

  let exportError = null;

  function renderCropConfirmation() {
    const { trigger } = cropConfirmation;
    const isBatch = trigger === batch.run;
    const isPack = trigger === els.runExportPackBtn;
    document.getElementById("cropExportTitle").textContent = t(isBatch ? "Run the batch without cropping?"
      : isPack ? "Generate an uncropped pack?" : "Export the whole image?");
    document.getElementById("cropExportFilename").textContent = isBatch
      ? t("Current batch: {0} files", batch.files.length) : state.sourceFilename;
    document.getElementById("cropExportRange").textContent = isBatch ? ""
      : `${state.sourceWidth} × ${state.sourceHeight} px` +
        (isPack ? ` · ${els.exportTemplateSelect.selectedOptions[0]?.textContent || ""}` : "");
    document.getElementById("cropExportWarning").textContent = t(isBatch
      ? "The editor crop exceeded the image bounds. Each file in this batch will be processed in full without cropping."
      : isPack ? "The crop exceeded this image’s bounds. The pack will use the whole image without cropping."
      : "The crop exceeded this image’s bounds. Export will include the entire image without cropping.");
    document.getElementById("confirmCropExport").textContent = t(isBatch ? "Run without cropping"
      : isPack ? "Generate uncropped pack" : "Export uncropped");
  }

  function confirmationInputs(trigger) {
    const settings = [state.sourceUrl, state.recipe, state.processSeq];
    if (trigger === els.runExportPackBtn) settings.push(els.exportTemplateSelect.value);
    if (trigger !== els.exportBtn) settings.push(els.auditProfileSelect.value, els.auditMaxKbInput.value);
    if (trigger !== els.runExportPackBtn) {
      settings.push(els.exportFormat.value, els.ctrlJpegQuality.value, els.ctrlTargetKb.value);
    }
    if (trigger === batch.run) settings.push(batch.seq);
    return JSON.stringify(settings);
  }

  function confirmUncropped(trigger, action) {
    if (trigger.disabled || cropExportDialog.open) return;
    if (!state.cropFallback) return action();

    const inputs = confirmationInputs(trigger);
    cropConfirmation = { trigger, inputs };
    // Use a fresh control for each confirmation so an old reference cannot
    // approve a later export, even when the same file is opened again.
    const previous = document.getElementById("confirmCropExport");
    const button = previous.cloneNode(true);
    previous.replaceWith(button);
    button.addEventListener("click", () => {
      if (!cropExportDialog.open || !button.isConnected) return;
      cropExportDialog.close();
      if (state.cropFallback && inputs === confirmationInputs(trigger)) action();
    });
    renderCropConfirmation();
    trigger.focus({ preventScroll: true });
    cropExportDialog.showModal();
  }

  let activeExport = null;
  let exportNumber = 0;
  let packNumber = 0;
  let auditNumber = 0;
  // Counters restart on reload. Keep a separate, non-persistent discriminator
  // for each document without deriving it from the image or the user.
  const pageExportId = Array.from(crypto.getRandomValues(new Uint8Array(6)),
    byte => byte.toString(16).padStart(2, "0")).join("");

  function nameKey(stem) {
    return stem.normalize("NFC").toLowerCase();
  }

  const nameEncoder = new TextEncoder();
  let nameSegmenter;

  // Keep only fixed-size fingerprints and ordinals for this page. The
  // applied JSON can be large, and unsaved editor text never participates.
  const recipeNames = new Map();
  function recipeDownloadName(stem, json) {
    const first = fitDownloadName(stem, "-recipe.json", 252);
    const key = nameKey(first);
    if (!recipeNames.has(key)) recipeNames.set(key, new Map());
    const versions = recipeNames.get(key);
    const digest = nameDigest(json);
    if (!versions.has(digest)) versions.set(digest, versions.size + 1);
    const number = versions.get(digest);
    return number === 1 ? first : fitDownloadName(stem, `-recipe-${number}.json`, 252);
  }

  function nameDigest(text) {
    // Compute FNV-1a in two 32-bit words. The prime is 2^40 + 435,
    // so both intermediate products fit exactly in a JavaScript number.
    let high = 0xcbf29ce4;
    let low = 0x84222325;
    for (const byte of nameEncoder.encode(text)) {
      low = (low ^ byte) >>> 0;
      const product = low * 435;
      high = (high * 435 + low * 256 + Math.floor(product / 0x100000000)) >>> 0;
      low = product >>> 0;
    }
    return high.toString(16).padStart(8, "0") + low.toString(16).padStart(8, "0");
  }

  function imageDownloadName(stem, suffix, ext, prefix = "") {
    // Firefox can truncate names beyond 252 bytes (250 for WebP).
    // Reserve the ASCII ending first and keep whole user-visible characters.
    return fitDownloadName(stem, `-pixelpatch${suffix}.${ext}`, ext === "webp" ? 250 : 252, prefix);
  }

  function fitDownloadName(stem, ending, limit, prefix = "") {
    const encoder = nameEncoder;
    const budget = limit - prefix.length - ending.length;
    if (encoder.encode(stem).length <= budget) return prefix + stem + ending;

    // A 64-bit FNV-1a digest of the full stem distinguishes names whose
    // only difference would be omitted, even when exported independently.
    const marker = `…${nameDigest(nameKey(stem))}…`;
    let remaining = budget - encoder.encode(marker).length;
    // Printable ASCII and unified ideographs each form a separate grapheme
    // in isolation. Keep the full segmenter for combining marks and emoji.
    const simple = /^[ -~\p{Unified_Ideograph}]+$/u.test(stem);
    const parts = simple ? Array.from(stem)
      : Array.from((nameSegmenter ??= new Intl.Segmenter()).segment(stem), part => part.segment);
    const sizeOf = part => simple ? (part.length === 2 ? 4 : part.charCodeAt(0) < 128 ? 1 : 3)
      : encoder.encode(part).length;
    let head = "";
    let tail = "";
    const headBudget = Math.floor(remaining / 2);
    let used = 0;
    for (const part of parts) {
      const size = sizeOf(part);
      if (used + size > headBudget) break;
      head += part;
      used += size;
    }
    remaining -= used;
    for (let i = parts.length - 1; i >= 0; i--) {
      const size = sizeOf(parts[i]);
      if (size > remaining) break;
      tail = parts[i] + tail;
      remaining -= size;
    }
    return prefix + head + marker + tail + ending;
  }

  function exportSettings(previous = null) {
    const { quality, targetKb } = getValidatedCompressionParams(previous);
    const format = els.exportFormat.value;
    // Recipe titles and descriptions do not affect output. Only JPEG uses quality.
    const signature = JSON.stringify([state.recipe.operations, state.recipe.strip_metadata !== false,
      format, targetKb, format === "jpeg" ? quality : null]);
    return { format, quality, targetKb, signature };
  }

  function earlierVersion() {
    return activeExport && activeExport.source === state.sourceUrl &&
      exportSettings(activeExport.form).signature !== activeExport.signature;
  }

  function updateExportStatus() {
    if (!activeExport) return;
    const label = activeExport.source !== state.sourceUrl ? "Exporting previous image…"
      : earlierVersion() ? "Exporting earlier version…" : "Exporting...";
    setBusy(els.exportBtn, "Export", label);
  }

  async function exportImage() {
    if (!state.sourceBlob || els.exportBtn.disabled) return;
    setBusy(els.exportBtn, "Export", "Exporting...");

    const filename = state.sourceName;
    const originalName = state.sourceFilename;
    const source = state.sourceUrl;
    const sourceNumber = state.sourceNumber;
    const previousError = state.error;
    const previousToast = state.toast;
    const revision = state.processSeq;
    const importSeq = state.importSeq;
    const notifyExport = (notice, compactKey) => {
      logActivity(notice);
      if (!state.toast || state.toast === previousToast) {
        showToast(notice, null, els.exportBtn, compactKey);
      }
    };
    try {
      const { quality, targetKb, format, signature } = exportSettings();
      const form = new FormData();
      form.append("image", state.sourceBlob, originalName || `${filename}.png`);
      form.append("recipe", JSON.stringify(state.recipe));
      form.append("format", format);
      form.append("quality", String(quality));
      if (targetKb !== null) {
        form.append("target_kb", String(targetKb));
      }
      form.append("filename", filename);
      activeExport = { source, signature, form, number: ++exportNumber };

      const blob = await requestWithRecovery("/api/export", { method: "POST", body: form }, "Retry Export. Only the applied recipe is used.");
      const ext = format === "jpeg" ? "jpg" : format;
      const previous = state.sourceUrl !== source;
      const earlier = earlierVersion();
      // Compare only the stems: the captured output format supplies both extensions.
      let suffix = "";
      if (previous && nameKey(state.sourceName) === nameKey(filename)) suffix = `-source-${sourceNumber}`;
      if (earlier && format === els.exportFormat.value) suffix = `-version-${activeExport.number}`;
      if (suffix) suffix += `-${pageExportId}`;
      const name = imageDownloadName(filename, suffix, ext);
      requestDownload(blob, name);
      if (previous) {
        notifyExport(message("Download requested for previous image: {0}. Check your browser downloads.", name),
          "Previous image: download requested");
      } else if (earlier) {
        notifyExport(message("Download requested for earlier version: {0}. Check your browser downloads.", name),
          "Earlier version: download requested");
      } else {
        logActivity(message("Download requested for {0} ({1})", name, formatBytes(blob.size)));
        if (previousError && state.error === previousError && previousError === exportError) clearError();
        if (!state.toast || state.toast === previousToast) showDownloadRequest(name, null, els.exportBtn);
      }
    } catch (err) {
      if (state.sourceUrl !== source) {
        notifyExport(message("Export failed for previous image {0}. No download was requested. Select the original image again and retry Export.", originalName),
          "Previous image export failed. No download requested. Reselect to retry.");
      } else if (earlierVersion()) {
        notifyExport(message("Earlier version of {0} failed to export. No download was requested. Export uses current settings. Restore the earlier settings first to retry that version.", originalName),
          "Earlier version failed. No download requested. Export uses current settings. Restore earlier settings to retry that version.");
      } else if (state.error === previousError &&
          revision === state.processSeq && importSeq === state.importSeq) {
        showError(err.recovery || err.message);
        exportError = state.error;
      } else {
        // A failed replacement can leave this image active with its own warning.
        notifyExport(message("Export failed for {0}. No download was requested. Retry Export.", originalName),
          "Export failed. No download requested. Retry Export.");
      }
    } finally {
      activeExport = null;
      setBusy(els.exportBtn, "Export");
    }
  }

  function applyAuditPill(el, status) {
    const s = (status || "pass").toLowerCase();
    el.textContent = t(s.toUpperCase());
    el.className = `audit-pill status-${s}`;
  }

  function auditCountText(passed, warned, failed) {
    return t("{0} pass · {1} warn · {2} fail", passed, warned, failed);
  }

  function auditCounts(audit) {
    return auditCountText(audit.passed, audit.warned, audit.failed);
  }

  function findingText(finding) {
    const raw = finding.message;
    if (finding.code === "processing_failed") return errorText(raw);
    if (language === "en") return raw;
    const values = raw.match(/\d+(?:\.\d+)?(?: [KMG]?B)?/g) || [];
    switch (finding.code) {
      case "upscale_risk": return t("Upscaled {0}× from {1}×{2} to {3}×{4} (limit {5}×)", ...values);
      case "alpha_flattened": return t("Alpha flattened onto an opaque background.");
      case "size_growth": return t("Output grew by {0}% ({1} → {2}) without upscaling", ...values);
      case "size_budget_exceeded": return t("File size {0} exceeds {1} budget (+{2})", ...values);
      case "min_width_unmet": return t("Width {0}px is below minimum {1}px", ...values);
      case "min_height_unmet": return t("Height {0}px is below minimum {1}px", ...values);
      case "metadata_present": {
        const markers = raw.match(/\((.*)\)/);
        return markers ? t("Embedded metadata detected ({0})", markers[1]) : t(raw);
      }
      case "extension_mismatch": {
        // The name may contain digits or punctuation, so match the fixed sentence around it.
        const parts = raw.match(/^File content is (\w+) but the name ends in \.([^.]+)\. Rename it to (.+) \(if that name is taken, choose another unused name ending in \.(\w+); do not replace the existing file\), or convert it to (\w+) to keep the \.[^.]+ name\.$/s);
        return parts ? t("File content is {0} but the name ends in .{1}. Rename it to {2} (if that name is taken, choose another unused name ending in .{3}; do not replace the existing file), or convert it to {4} to keep the .{1} name.", ...parts.slice(1)) : raw;
      }
      case "low_contrast": return t("Very low tonal contrast (luminance SD {0} < {1})", ...values);
      case "underexposed": return t("Mean luminance is very dark ({0})", ...values);
      case "overexposed": return t("Mean luminance is very bright ({0})", ...values);
      case "shadow_clipping": return t("Shadow clipping at {0}% (threshold {1}%)", ...values);
      case "highlight_clipping": return t("Highlight clipping at {0}% (threshold {1}%)", ...values);
      default: return raw;
    }
  }

  function formatFindingsHtml(auditItem, { showExifNote = true } = {}) {
    if (!auditItem || !auditItem.findings || auditItem.findings.length === 0) {
      const exifNote = showExifNote && auditItem?.metadata_stripped !== false ? " · " + t("EXIF clean") : "";
      return `<div class="tile-clean-note">${t("All quality gates passed")}${exifNote}</div>`;
    }
    return `<div class="finding-list">${auditItem.findings
      .map(
        (f) =>
          `<div class="finding-row finding-${escapeHtml(f.severity)}"><span class="finding-code">${escapeHtml(t(f.code))}</span>${escapeHtml(findingText(f))}</div>`
      )
      .join("")}</div>`;
  }

  function matchesFilter(status, filter) {
    if (filter === "attention") return status === "warn" || status === "fail";
    if (filter === "pass") return status === "pass";
    return true;
  }

  const BATCH_FILTER_LABELS = { all: "All", attention: "Attention", "not-generated": "Not generated", pass: "Pass" };

  function setBatchFilter(filter) {
    state.lastBatchFilter = filter;
    document.querySelectorAll("[data-batch-filter]").forEach((b) => {
      const active = b.dataset.batchFilter === filter;
      b.classList.toggle("active", active);
      b.setAttribute("aria-pressed", String(active));
    });
  }

  function matchesBatchFilter(item, status, filter) {
    if (filter === "not-generated") return !item.ok;
    if (filter === "attention") return !item.ok || status === "warn" || status === "fail";
    if (filter === "pass") return item.ok && status === "pass";
    return true;
  }

  function packInputs() {
    return JSON.stringify([state.sourceUrl, state.recipe, els.exportTemplateSelect.value,
      els.auditProfileSelect.value, els.auditMaxKbInput.value]);
  }

  function checkPackInputs() {
    if (cropExportDialog.open && cropConfirmation.inputs !== confirmationInputs(cropConfirmation.trigger)) {
      cropExportDialog.close();
    }
    if (state.pack && state.pack.inputs !== packInputs()) clearPack();
  }

  function currentPack(pack) {
    if (state.pack !== pack) return false;
    checkPackInputs();
    return state.pack === pack;
  }

  function clearPackResults(pack) {
    if (state.toast?.owner === pack.data) clearToast();
    pack.data = null;
    els.packResults.classList.add("hidden");
    els.packSheetImg.removeAttribute("src");
    els.packVariantList.replaceChildren();
    els.packAuditStatus.textContent = "";
    els.packAuditCounts.textContent = "";
    els.packMetaText.textContent = "";
    // A retained button must never act on a newer result.
    els.packActions.querySelectorAll("button[id]").forEach(button => button.remove());
    els.packBundleInfo.parentElement.querySelector("button")?.remove();
    els.packBundleInfo.textContent = "";
  }

  function clearPack() {
    const pack = state.pack;
    if (!pack) return;
    state.pack = null;
    pack.controller?.abort();
    if (pack.error && state.error === pack.error) clearError();
    if (pack.data) clearPackResults(pack);
    setBusy(els.runExportPackBtn, "Generate & Audit");
  }

  async function runExportPack() {
    if (state.pack?.controller || state.sourceRequest) return;
    if (!state.sourceBlob && !await loadSampleImage()) return;
    return confirmUncropped(els.runExportPackBtn, generatePack);
  }

  async function generatePack() {
    clearPack();
    const controller = new AbortController();
    const pack = { inputs: packInputs(), controller };
    state.pack = pack;
    const action = "Retry Generate & Audit.";
    setBusy(els.runExportPackBtn, "Generate & Audit", "Generating...");
    try {
      const form = new FormData();
      form.append("image", state.sourceBlob, `${state.sourceName}.png`);
      form.append("recipe", JSON.stringify(state.recipe));
      form.append("template", els.exportTemplateSelect.value);
      form.append("filename", state.sourceName);
      appendAuditParams(form);

      const data = await requestWithRecovery("/api/export-pack", {
        method: "POST", body: form, signal: controller.signal,
      }, action);
      if (!currentPack(pack)) return;
      pack.data = data;
      const template = els.exportTemplateSelect.value.replace(/[^a-z0-9-]/g, "-");
      const folder = `pixelpatch-${template}-${pageExportId}-${++packNumber}`;
      const stem = batchDownloadStem(state.sourceFilename);
      pack.bundle = {
        folder,
        filename: imageDownloadName(stem, `-${template}-${pageExportId}-${packNumber}`, "zip"),
        plan: batchZip.planPack(data, folder),
      };
      const audit = data.audit;
      if (data.contact_sheet_base64) {
        els.packSheetImg.src = `data:image/png;base64,${data.contact_sheet_base64}`;
      }
      renderPackVariants();
      els.packResults.classList.remove("hidden");
      const templateLabel = data.summary.template_label;
      const auditStatus = audit.overall_status.toUpperCase();
      const auditSummary = [audit.passed, audit.warned, audit.failed];
      logActivity(message("Export pack {0}: {1} ({2})", () => t(templateLabel),
        () => t(auditStatus), () => auditCountText(...auditSummary)));
    } catch (err) {
      if (!currentPack(pack)) return;
      if (pack.data) clearPackResults(pack);
      const detail = () => errorText(err.message, false);
      pack.error = err.recovery || (err.status
        ? message("Export pack failed (HTTP {0}). {1} Keep this page open. {2}", err.status, detail, () => t(action))
        : detail);
      showError(pack.error);
    } finally {
      if (state.pack === pack) {
        pack.controller = null;
        setBusy(els.runExportPackBtn, "Generate & Audit");
      }
    }
  }

  function packDownloadButton(id, label, style, download, container = els.packActions) {
    let button = document.getElementById(id);
    if (!button) {
      const pack = state.pack;
      button = document.createElement("button");
      button.type = "button";
      button.id = id;
      button.className = `${style} btn-sm`;
      button.addEventListener("click", () => {
        if (button.isConnected && pack.data && currentPack(pack)) download(button);
      });
      container.insertBefore(button, container === els.packActions ? null : els.packBundleInfo);
    }
    button.textContent = t(label);
    return button;
  }

  function downloadZip(button, valid, create, filename, owner, complete) {
    if (button.disabled || button.hasAttribute("aria-busy")) return;
    const current = () => button.isConnected && valid();
    const finish = (blob) => {
      // A replacement batch can already be using the same button.
      if (!current()) return;
      const pending = button.hasAttribute("aria-busy");
      button.removeAttribute("aria-busy");
      button.removeAttribute("aria-disabled");
      if (blob) {
        try {
          requestDownload(blob, filename, button);
        } catch {
          blob = null;
        }
      }
      complete(!!blob, pending);
      if (blob) showDownloadRequest(filename, owner, button);
    };
    let result;
    try {
      result = create(current);
    } catch {
      finish(null);
      return;
    }
    if (result instanceof Blob) {
      finish(result);
      return;
    }
    // Keep the button focusable while suppressing duplicate activations.
    button.setAttribute("aria-busy", "true");
    button.setAttribute("aria-disabled", "true");
    showZipProgress(button);
    result.then(finish, () => finish(null));
  }

  function showZipProgress(button) {
    if (!button?.hasAttribute("aria-busy")) return;
    const info = document.getElementById(button.getAttribute("aria-describedby"));
    const status = document.createElement("div");
    const part = button.parentElement === els.batchZipParts;
    status.textContent = part ? t("Preparing ZIP {0}…", [...els.batchZipParts.children].indexOf(button) + 1)
      : t("Preparing ZIP…");
    info.appendChild(status);
  }

  function renderPackBundle(pack) {
    const {bundle, data} = pack;
    const info = els.packBundleInfo;
    const button = packDownloadButton("downloadPackBundleBtn", "Download complete export pack ZIP",
      "btn-secondary", trigger => {
        if (trigger.disabled) return;
        if (state.toast?.owner === data) clearToast();
        downloadZip(trigger, () => currentPack(pack) && pack.data === data,
          current => batchZip.createPack(data, bundle.folder, current), bundle.filename, data, ok => {
            bundle.error = !ok;
            renderPackBundle(pack);
          });
      }, info.parentElement);
    button.setAttribute("aria-describedby", info.id);
    button.disabled = bundle.plan.invalid || bundle.plan.oversized;
    renderDownloadHelp();
    info.classList.toggle("batch-warning", button.disabled || bundle.error);
    if (bundle.plan.oversized) {
      info.textContent = t("Export pack ZIP exceeds 64 MiB. Download each variant, audit JSON and any contact sheet separately.");
    } else if (bundle.plan.invalid || bundle.error) {
      info.textContent = t("Could not create the complete ZIP. Use separate downloads.");
    } else {
      info.textContent = t(data.contact_sheet_base64
        ? "All {0} variants, including audit failures and hidden items · Audit JSON · Contact sheet"
        : "All {0} variants, including audit failures and hidden items · Audit JSON · No contact sheet", data.variants.length);
    }
    showZipProgress(button);
  }

  function renderPackVariants() {
    const pack = state.pack;
    const data = pack?.data;
    if (!data) return;
    renderPackBundle(pack);
    const audit = data.audit;
    packDownloadButton("downloadPackAuditBtn", "Audit JSON", "btn-ghost", button => {
      downloadJson(audit, `${state.sourceName}-export-pack-audit.json`, data, button);
    });
    if (data.contact_sheet_base64) {
      packDownloadButton("downloadPackSheetBtn", "Contact Sheet", "btn-secondary", button => {
        const filename = `${state.sourceName}-export-pack-sheet.png`;
        downloadBase64(data.contact_sheet_base64, "image/png", filename, button,
          () => currentPack(pack) && pack.data === data,
          (ok, trigger) => { if (ok) showDownloadRequest(filename, data, trigger); else showToast(message("Download failed. Try again.")); }, data);
      });
    }
    applyAuditPill(els.packAuditStatus, audit.overall_status);
    els.packAuditCounts.textContent = auditCounts(audit);
    const policy = t("Policy: {0}", auditProfileLabel(audit.policy_id));
    const budget = audit.policy.max_bytes ? t("budget ≤{0} KB", audit.policy.max_bytes / 1024) : t("no byte cap");
    els.packMetaText.textContent = [t(data.summary.template_label), policy, budget,
      formatBytes(data.summary.total_output_bytes), `${data.summary.total_duration_ms.toFixed(1)} ms`].join(" · ");
    const auditMap = new Map((data.audit?.items || []).map((it) => [it.id, it]));
    els.packVariantList.innerHTML = "";
    let shown = 0;

    data.variants.forEach((v) => {
      const auditItem = auditMap.get(v.summary.id);
      const status = auditItem?.status || "pass";
      if (!matchesFilter(status, state.lastPackFilter)) return;
      shown += 1;

      const upscaleText = auditItem?.upscale_ratio && auditItem.upscale_ratio > 1.01
        ? " · " + t("{0}× scale", auditItem.upscale_ratio.toFixed(2))
        : "";
      const tile = document.createElement("div");
      tile.className = `variant-tile tile-${status}`;
      tile.innerHTML = `
        <div class="variant-tile-head">
          <span>${escapeHtml(t(v.summary.label))}</span>
          <div class="tile-head-right">
            <span class="meta-label">${escapeHtml(v.summary.format.toUpperCase())}</span>
            <span class="audit-pill status-${status}">${t(status.toUpperCase())}</span>
          </div>
        </div>
        <div class="variant-tile-meta">${v.summary.width}×${v.summary.height} · ${formatBytes(v.summary.bytes)}${upscaleText}</div>
        ${formatFindingsHtml(auditItem)}
        <button type="button" class="btn-secondary btn-sm" title="${escapeHtml(v.summary.filename)}">${escapeHtml(t("Download {0}", v.summary.format.toUpperCase()))}</button>
      `;
      const button = tile.querySelector("button");
      button.addEventListener("click", () => {
        if (tile.isConnected && currentPack(pack)) {
          downloadBase64(v.image_base64, v.mime_type, v.summary.filename, button,
            () => currentPack(pack),
            (ok, trigger) => { if (ok) showDownloadRequest(v.summary.filename, data, trigger); else showToast(message("Download failed. Try again.")); }, v);
        }
      });
      adoptBase64Download(button, v);
      els.packVariantList.appendChild(tile);
    });

    if (shown === 0) {
      els.packVariantList.innerHTML = `<div class="empty-muted">${t("No variants match the active audit filter.")}</div>`;
    }
  }

  function createQueue(root, run, endpoint) {
    root.appendChild(document.getElementById("queueTemplate").content.cloneNode(true));
    const jump = root.querySelector(".queue-jump");
    const position = jump.querySelector("input");
    const feedback = jump.querySelector('[role="status"]');
    feedback.id = root.id + "JumpFeedback";
    position.setAttribute("aria-describedby", feedback.id);
    const find = root.querySelector(".queue-find");
    const query = find.querySelector("input");
    const matchStatus = find.querySelector('[role="status"]');
    matchStatus.id = root.id + "MatchStatus";
    query.setAttribute("aria-describedby", matchStatus.id);
    return {
      run, endpoint,
      jump, position, feedback,
      find, query, matchStatus, matches: null, matchIndex: 0,
      summary: root.querySelector('[role="status"]'),
      selection: root.querySelector(".queue-selection"),
      advance: root.querySelector(".queue-advance"),
      failures: root.querySelector(".queue-failures"),
      retry: null,
      details: root.querySelector(".queue-details"),
      list: root.querySelector(".queue-list"),
      pages: root.querySelector(".batch-pages"),
      range: root.querySelector(".queue-page"),
      previous: root.querySelector(".queue-previous"),
      next: root.querySelector(".queue-next"),
      entries: [],
      files: [],
      downloadNames: new Map(),
      waiting: 0,
      removed: 0,
      page: 0,
      bytes: 0,
      seq: 0,
      controller: null,
      inputs: null,
      stale: false,
      result: null,
      fallback: null,
      parked: null,
      error: null,
      downloadBindings: new Map(),
    };
  }

  function focusQueueEntry(queue, index) {
    queue.page = Math.floor(index / BATCH_LIMIT);
    renderQueuePage(queue);
    const row = queue.list.children[index % BATCH_LIMIT];
    const view = row.querySelector(".queue-preview");
    row.scrollIntoView({ block: "center", inline: "nearest" });
    view.focus({ preventScroll: true });
    view.scrollIntoView({ block: "nearest" });
  }

  function bindQueueInput(field, submit) {
    field.addEventListener("compositionstart", () => composing.set(field, field.value));
    field.addEventListener("compositionend", () => composing.delete(field));
    field.addEventListener("blur", () => composing.delete(field));
    field.addEventListener("keydown", event => {
      if (event.key !== "Enter" || event.isComposing || event.keyCode === 229 || composing.has(field)) return;
      event.preventDefault();
      if (!event.repeat && !event.ctrlKey && !event.metaKey && !event.altKey) submit();
    });
  }

  function renderQueueMatches(queue) {
    const { find, matches, matchIndex, query, matchStatus } = queue;
    const count = matches?.length || 0;
    const text = count ? t("Match {0}/{1} · #{2}", matchIndex + 1, count, matches[matchIndex].position)
      : matches ? t(query.value.trim() ? "No matching files." : "Enter part of a file name.") : "";
    if (matchStatus.textContent !== text) matchStatus.textContent = text;
    for (const button of find.querySelectorAll(".queue-match-prev, .queue-match-next")) {
      button.classList.toggle("hidden", count < 2);
    }
  }

  function bindQueue(queue, pick, input) {
    pick.addEventListener("click", () => input.click());
    input.addEventListener("change", () => {
      const files = Array.from(input.files);
      input.value = "";
      if (files.length) setQueueFiles(queue, files);
    });
    queue.run.addEventListener("click", event => {
      const keyboard = event.detail === 0;
      if (queue === batch) {
        if (!queue.controller) confirmUncropped(queue.run, () => runQueue(queue, keyboard));
      } else runQueue(queue, keyboard);
    });
    queue.details.addEventListener("toggle", () => {
      // A jump can render the page before the asynchronous toggle arrives.
      if (queue.details.open !== !!queue.list.childElementCount) renderQueuePage(queue);
    });
    const changePage = (delta, event) => {
      queue.matches = null;
      queue.page += delta;
      queue.list.scrollTop = 0;
      renderQueuePage(queue);
      if (event.detail === 0 && event.currentTarget.disabled) queue.list.focus();
    };
    queue.previous.addEventListener("click", event => changePage(-1, event));
    queue.next.addEventListener("click", event => changePage(1, event));
    const field = queue.position;
    const jump = () => {
      const value = field.value.trim();
      const index = Number(value) - 1;
      if (!/^\d+$/.test(value) || index < 0 || index >= queue.entries.length) {
        field.setAttribute("aria-invalid", "true");
        queue.feedback.textContent = t("Enter a whole number from 1 to {0}.", queue.entries.length);
        field.focus();
        return;
      }
      queue.matches = null;
      focusQueueEntry(queue, index);
    };
    field.addEventListener("input", () => {
      field.removeAttribute("aria-invalid");
      queue.feedback.textContent = "";
    });
    bindQueueInput(field, jump);
    queue.jump.querySelector("button").addEventListener("click", jump);
    const moveMatch = delta => {
      const count = queue.matches?.length;
      if (!count) return;
      queue.matchIndex = (queue.matchIndex + delta + count) % count;
      focusQueueEntry(queue, queue.matches[queue.matchIndex].position - 1);
    };
    const search = () => {
      const term = nameKey(queue.query.value.trim());
      queue.matches = term ? queue.entries.filter(entry => nameKey(entry.file.name).includes(term)) : [];
      queue.matchIndex = 0;
      if (queue.matches.length) moveMatch(0);
      else {
        renderQueueMatches(queue);
        queue.query.focus();
      }
    };
    queue.query.addEventListener("input", () => {
      queue.matches = null;
      renderQueueMatches(queue);
    });
    bindQueueInput(queue.query, search);
    queue.find.querySelector(".queue-search").addEventListener("click", search);
    queue.find.querySelector(".queue-match-prev").addEventListener("click", () => moveMatch(-1));
    queue.find.querySelector(".queue-match-next").addEventListener("click", () => moveMatch(1));
    queue.failures.addEventListener("click", () => {
      const failed = queue.entries.filter(entry => entry.failure);
      if (!failed.length) return;
      const current = queue.matches?.[queue.matchIndex];
      queue.details.open = true;
      queue.matches = failed;
      queue.matchIndex = failed.indexOf(current);
      queue.query.value = "";
      moveMatch(1);
    });
    queue.advance.addEventListener("click", event => {
      const advance = () => advanceQueue(queue, event.detail === 0);
      if (queue === batch) confirmBatchClear(queue.advance, advance);
      else advance();
    });
  }

  function advanceQueue(queue, keyboard) {
    queue.matches = null;
    if (queue.result || queue.files.some(file => file.completed)) queue.round++;
    for (const entry of queue.files) entry.status = "finished";
    queue.retry = null;
    if (queue === batch) setBatchFilter("all");
    queue.page = Math.floor(queue.entries.findIndex(entry => entry.status === "waiting") / BATCH_LIMIT);
    queue.details.open = false;
    updateQueue(queue);
    if (keyboard && !queue.run.disabled) queue.run.focus();
    else queue.details.querySelector("summary").focus();
  }

  function queueSettings(queue, previous = queue.inputs) {
    const form = new FormData();
    if (queue === batch) {
      const { quality, targetKb } = getValidatedCompressionParams(previous);
      form.append("recipe", JSON.stringify(state.recipe));
      form.append("format", els.exportFormat.value);
      form.append("quality", String(quality));
      if (targetKb !== null) form.append("target_kb", String(targetKb));
    }
    appendAuditParams(form, previous);
    return form;
  }

  function checkAuditInputs() {
    checkBatchInputs();
    checkQueueInputs(standalone);
  }

  function checkBatchInputs() {
    checkQueueInputs(batch);
    if (batch.entries.length) prepareBatchNames(els.exportFormat.value);
  }

  function effectiveBudget(inputs) {
    if (inputs.has("max_kb")) return Number(inputs.get("max_kb")) * 1024;
    return state.auditProfiles.find(profile => profile.id === inputs.get("audit_profile"))?.policy.max_bytes;
  }

  function sameQueueSettings(current, previous) {
    // Compare the effective fields, preserving the last submitted value for
    // invalid intermediate edits. Only JPEG encoding consumes quality.
    const fields = ["recipe", "format", "target_kb", "audit_profile"];
    if (current.get("format") === "jpeg") fields.push("quality");
    return fields.every(name => current.get(name) === previous.get(name)) &&
      effectiveBudget(current) === effectiveBudget(previous);
  }

  function checkQueueInputs(queue) {
    if (!queue.inputs) {
      restoreParkedResult(queue);
      return;
    }
    if (sameQueueSettings(queueSettings(queue), queue.inputs)) return;
    const focused = document.activeElement;
    const results = queue === batch ? els.batchResults : els.standaloneAuditResults;
    const restoreFocus = results.contains(focused) || queue.advance.contains(focused);
    // An idle, completed result waits for its exact settings to come back.
    // A running request is cancelled and its previous result discarded.
    cancelQueue(queue, !queue.controller && !!queue.result);
    queue.stale = true;
    setQueueBusy(queue);
    renderQueue(queue);
    if (restoreFocus) queue.run.focus();
  }

  function effectiveInputsValid(queue) {
    const valid = (input, max) => {
      const raw = input.value.trim();
      if (input.validity.badInput) return false;
      if (raw === "") return true;
      const value = Number(raw);
      return Number.isInteger(value) && value >= 1 && value <= max;
    };
    if (!valid(els.auditMaxKbInput, 50000)) return false;
    if (queue !== batch) return true;
    // Only JPEG encoding consumes quality, matching sameQueueSettings.
    return valid(els.ctrlTargetKb, 50000) &&
      (els.exportFormat.value !== "jpeg" || valid(els.ctrlJpegQuality, 100));
  }

  function restoreParkedResult(queue) {
    const parked = queue.parked;
    // Same page, same queued entries (by identity), same round, no new request.
    // Invalid fields fall back to the last submitted value while a result is
    // shown. Restoring needs the current effective fields to be valid.
    if (!parked || queue.controller || queue.files !== parked.files || queue.round !== parked.round ||
      !effectiveInputsValid(queue) || !sameQueueSettings(queueSettings(queue, parked.inputs), parked.inputs)) return;
    queue.parked = null;
    queue.stale = false;
    queue.inputs = parked.inputs;
    // Fresh identities keep the retired download and decode callbacks invalid.
    // The large base64 strings are shared, never re-encoded or deep-copied.
    const data = {...parked.result};
    if (queue === batch) data.items = data.items.map(item => ({...item}));
    displayQueueResult(queue, data, queue.files.map(entry => entry.position), parked);
    setQueueBusy(queue);
    renderQueue(queue);
  }

  function clearQueueDownloadBindings(queue) {
    for (const binding of queue.downloadBindings.values()) {
      binding.data = null;
      binding.button.removeEventListener("click", binding.listener);
    }
    queue.downloadBindings.clear();
  }

  function bindQueueDownload(queue, key, download) {
    const previous = els[key];
    const old = queue.downloadBindings.get(key);
    if (old) {
      old.data = null;
      old.button.removeEventListener("click", old.listener);
    }
    const button = previous.cloneNode(true);
    previous.replaceWith(button);
    els[key] = button;
    const binding = {data: queue.result, button, listener: null};
    binding.listener = () => {
      if (queue.result === binding.data && button.isConnected) download(button);
    };
    button.addEventListener("click", binding.listener);
    queue.downloadBindings.set(key, binding);
  }

  function bindBatchDownloads(data, previous) {
    const bind = (key, download) => bindQueueDownload(batch, key, download);
    const suffix = batch.round === 1 ? "" : `-run-${batch.round}`;
    const names = {
      audit: `pixelpatch-batch-audit${suffix}.json`,
      sheet: `pixelpatch-batch-contact-sheet${suffix}.png`,
    };
    const positions = batch.files.map(entry => entry.position);
    batch.bundlePlan = previous?.bundlePlan ?? batchZip.planBundle(data, positions, names);
    batch.requested = batch.bundlePlan.oversized ? previous?.requested ?? new Set() : null;
    batch.bundleError = previous?.bundleError ?? false;
    batch.zipError = previous?.zipError ?? null;
    bind("downloadBatchBundleBtn", button => {
      if (button.disabled) return;
      if (state.toast?.owner === batch) clearToast();
      const filename = `pixelpatch-batch-complete${suffix}.zip`;
      downloadZip(button, () => batch.result === data,
        current => batchZip.createBundle(data, positions, names, current), filename, batch, ok => {
          batch.bundleError = !ok;
          renderBatchBundle(data);
        });
    });
    bind("downloadBatchZipBtn", button => downloadBatchZip(0, button));
    bind("downloadBatchAuditBtn", button => {
      downloadJson(data.audit, names.audit, batch, button);
      recordBatchRequest("audit");
    });
    bind("downloadBatchSheetBtn", button => {
      downloadBase64(data.contact_sheet_base64, "image/png", names.sheet, button,
        () => batch.result === data,
        (ok, trigger) => { if (ok) { recordBatchRequest("sheet"); showDownloadRequest(names.sheet, batch, trigger); } else showToast(message("Download failed. Try again.")); }, data);
    });
  }

  function renderBatchSheet() {
    const sheet = batch.result?.contact_sheet_base64;
    if (sheet) {
      els.batchSheetImg.src = `data:image/png;base64,${sheet}`;
    } else {
      els.batchSheetImg.removeAttribute("src");
    }
    els.batchSheetImg.parentElement.classList.toggle("hidden", !sheet);
    els.downloadBatchSheetBtn.classList.toggle("hidden", !sheet);
    els.downloadBatchSheetBtn.disabled = !sheet;
  }

  function clearQueueResults(queue, saveForRerun = false, park = false) {
    // Only one previous payload per queue, by reference. Detach all controls
    // and previews immediately, including any in-flight ZIP or decode jobs.
    const saved = queue.result ? {
      result: queue.result, round: queue.round, requested: queue.requested,
      bundlePlan: queue.bundlePlan, zipPlan: queue.zipPlan,
      bundleError: queue.bundleError, zipError: queue.zipError,
    } : null;
    queue.fallback = saveForRerun ? saved : null;
    queue.parked = park && saved ? {...saved, inputs: queue.inputs, files: queue.files} : null;
    if (state.toast?.owner === queue) clearToast();
    if (queue.error && state.error === queue.error) clearError();
    clearQueueDownloadBindings(queue);
    queue.result = null;
    queue.error = null;
    queue.inputs = null;
    queue.stale = false;
    if (queue === batch) {
      els.batchResults.classList.add("hidden");
      for (const button of els.batchResults.querySelectorAll("[aria-busy]")) {
        button.removeAttribute("aria-busy");
        button.removeAttribute("aria-disabled");
      }
      els.downloadBatchAuditBtn.disabled = true;
      els.downloadBatchZipBtn.disabled = true;
      els.downloadBatchZipBtn.textContent = "";
      els.downloadBatchBundleBtn.disabled = true;
      els.downloadBatchBundleBtn.textContent = "";
      els.batchBundleInfo.textContent = "";
      batch.bundlePlan = null;
      batch.requested = null;
      batch.pending = [];
      batchClearDialog.close();
      document.getElementById("batchClearPending").replaceChildren();
      els.batchRequests.classList.add("hidden");
      els.batchRequests.textContent = "";
      batch.bundleError = false;
      els.batchZipInfo.replaceChildren();
      els.batchZipParts.replaceChildren();
      batch.zipPlan = null;
      batch.zipError = null;
      els.batchItemList.replaceChildren();
      batch.emptyFilterAtTop = false;
      els.batchEmptyFilterNotice.classList.add("hidden");
      els.batchEmptyFilterNotice.replaceChildren();
      els.batchFilterNote.classList.add("hidden");
      els.batchFilterNote.replaceChildren();
      for (const button of document.querySelectorAll("[data-batch-filter]")) {
        button.textContent = t(BATCH_FILTER_LABELS[button.dataset.batchFilter]);
      }
      els.batchAuditStatus.textContent = "";
      els.batchAuditCounts.textContent = "";
      els.batchMetaText.textContent = "";
      renderBatchSheet();
    } else {
      els.standaloneAuditResults.classList.add("hidden");
      els.standaloneAuditList.replaceChildren();
      els.standaloneAuditStatus.textContent = "";
      els.standaloneAuditCounts.textContent = "";
      els.standaloneAuditMeta.textContent = "";
      els.downloadStandaloneAuditBtn.disabled = true;
      els.downloadAuditPositionsBtn.disabled = true;
      standalone.auditSnapshot = null;
      // Requests for the cleared result must not reopen the tip for a later one.
      for (let i = recentDownloads.length - 1; i >= 0; i--) {
        if (recentDownloads[i].audit) recentDownloads.splice(i, 1);
      }
    }
    renderDownloadHelp();
  }

  function cancelQueue(queue, park = false) {
    if (queue === batch && cropConfirmation?.trigger === queue.run) cropExportDialog.close();
    queue.seq++;
    queue.controller?.abort();
    queue.controller = null;
    clearQueueResults(queue, false, park);
  }

  function setQueueBusy(queue, running = false) {
    const blocked = !queue.files.length || queue.bytes >= BATCH_BODY_LIMIT;
    const ready = queue.retry ? message("Run retry #{0}", queue.retry.position) : queue === batch
      ? (queue.waiting ? "Run 24 & Audit" : "Run & Audit")
      : (queue.waiting ? "Audit 24 files" : "Audit Files");
    // Keep a running button focusable. runQueue guards all activation paths.
    queue.run.disabled = blocked;
    if (running) queue.run.setAttribute("aria-disabled", "true");
    else queue.run.removeAttribute("aria-disabled");
    busyButtons.set(queue.run, { ready, running: running && (queue === batch ? "Running..." : "Auditing...") });
    renderBusyButton(queue.run);
  }

  function batchDownloadStem(name) {
    const leaf = name.split(/[\\/]/).pop();
    const dot = leaf.lastIndexOf(".");
    const stem = (dot > 0 ? leaf.slice(0, dot) : leaf)
      .replace(/[\p{Cc}\p{Bidi_Control}<>:"|?*]/gu, "_")
      .replace(/^[.\s]+|[.\s]+$/gu, "");
    // A device name followed by a dot is still reserved on Windows.
    return /^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])\s*\./i.test(stem) ? "_" + stem : stem || "image";
  }

  function* batchDownloadNames(entries, ext) {
    // Plan the entire selection, including later rounds, with the actual
    // extension and byte budget. Only numbered names have a reserved prefix.
    const names = [];
    const unnumbered = new Map();
    const numbered = [];
    for (const entry of entries) {
      yield;
      if (entry.duplicate) {
        numbered.push(entry);
        continue;
      }
      const name = imageDownloadName(entry.downloadStem, "", ext);
      names[entry.position - 1] = name;
      const key = nameKey(name);
      if (!unnumbered.has(key)) unnumbered.set(key, []);
      unnumbered.get(key).push(entry);
    }
    for (const [key, group] of unnumbered) {
      yield;
      if (group.length > 1) {
        numbered.push(...group);
        unnumbered.delete(key);
      }
    }
    // A numbered name can displace an existing literal "#1-..." name.
    // Its own prefix may displace another, so process each newcomer too.
    for (const entry of numbered) {
      yield;
      const name = imageDownloadName(entry.downloadStem, "", ext, `#${entry.position}-`);
      names[entry.position - 1] = name;
      const key = nameKey(name);
      const displaced = unnumbered.get(key);
      if (displaced) {
        numbered.push(...displaced);
        unnumbered.delete(key);
      }
    }
    return names;
  }

  function prepareBatchNames(format) {
    const ext = format === "jpeg" ? "jpg" : format;
    const plans = batch.downloadNames;
    if (plans.has(ext)) return plans.get(ext);

    const plan = { names: null };
    plans.set(ext, plan);
    const work = batchDownloadNames(batch.entries, ext);
    const step = () => {
      if (plans.get(ext) !== plan) return;
      const deadline = performance.now() + 4;
      do {
        const next = work.next();
        if (next.done) {
          plan.names = next.value;
          for (const button of els.batchItemList.querySelectorAll("button[data-preparing]")) {
            if (button.dataset.preparing !== ext) continue;
            button.textContent = `${t("Download")} #${button.dataset.position}`;
            button.disabled = false;
            delete button.dataset.preparing;
          }
          return;
        }
      } while (performance.now() < deadline);
      setTimeout(step, 0);
    };
    // Small selections are bounded by one batch. Larger ones start outside
    // the picker/response task and yield between slices, even on reselection.
    if (batch.entries.length <= BATCH_LIMIT) step();
    else setTimeout(step, 0);
    return plan;
  }

  function setQueueFiles(queue, files) {
    queue.round = 1;
    queue.retry = null;
    if (queue === batch) setBatchFilter("all");
    queue.downloadNames.clear();
    // Keep existing ASCII collision numbering and also catch equivalent
    // Unicode names across the entire selection, including waiting files.
    const asciiCounts = new Map();
    const nameCounts = new Map();
    queue.entries = files.map((file, index) => {
      const dot = file.name.lastIndexOf(".");
      const stem = dot > 0 ? file.name.slice(0, dot) : file.name;
      const key = stem.replace(/[^a-zA-Z0-9_-]/g, "").slice(0, 48).toLowerCase() || "image";
      const downloadStem = batchDownloadStem(file.name);
      const downloadKey = nameKey(downloadStem);
      asciiCounts.set(key, (asciiCounts.get(key) || 0) + 1);
      nameCounts.set(downloadKey, (nameCounts.get(downloadKey) || 0) + 1);
      return { file, position: index + 1, status: "waiting", key, downloadStem, downloadKey };
    });
    for (const entry of queue.entries) {
      entry.duplicate = asciiCounts.get(entry.key) > 1 || nameCounts.get(entry.downloadKey) > 1;
    }
    queue.page = 0;
    queue.position.value = "";
    queue.query.value = "";
    queue.matches = null;
    renderQueueMatches(queue);
    queue.position.removeAttribute("aria-invalid");
    queue.feedback.textContent = "";
    queue.details.open = false;
    updateQueue(queue);
    if (queue === batch) prepareBatchNames(els.exportFormat.value);
    queue.selection.closest(".batch-card").scrollIntoView({ block: "nearest" });
  }

  function selectBatchRetry(entry) {
    if (batch.controller || !entry.failure || !batch.entries.includes(entry)) return;
    // Retire the last completed batch, including results invalidated by a
    // recipe edit. Unsubmitted files stay available for manual continuation.
    if (batch.files.some(file => file.completed)) batch.round++;
    for (const file of batch.files) {
      if (file.completed || file === batch.retry) file.status = "finished";
    }
    batch.retry = entry;
    entry.completed = false;
    batch.matches = null;
    setBatchFilter("all");
    updateQueue(batch, true);
    batch.run.focus();
  }

  function updateQueue(queue, resetResults = false) {
    const queued = [];
    let waiting = 0;
    queue.removed = 0;
    for (const entry of queue.entries) {
      if (entry.status === "removed") queue.removed++;
      if (entry === queue.retry) {
        entry.status = "queued";
        queued.push(entry);
        continue;
      }
      if (entry.status === "removed" || entry.status === "finished") continue;
      if (!queue.retry && queued.length < BATCH_LIMIT) {
        entry.status = "queued";
        queued.push(entry);
      } else {
        entry.status = "waiting";
        waiting++;
      }
    }
    queue.waiting = waiting;
    // Editing only the waiting list leaves the current request and its downloads valid.
    if (resetResults || queued.length !== queue.files.length || queued.some((entry, i) => entry !== queue.files[i])) {
      cancelQueue(queue);
      queue.files = queued;
      queue.bytes = queued.reduce((sum, entry) => sum + entry.file.size, 0);
    }
    setQueueBusy(queue, !!queue.controller);
    renderQueue(queue);
  }

  function renderQueue(queue) {
    const total = queue.entries.length;
    if (!total) return;
    const queued = queue.files.length;
    const removed = queue.removed;
    const finished = total - queued - queue.waiting - removed;
    const counts = document.createElement("strong");
    const label = queue.result
      ? "Selected {0} · In results {1} · Waiting {2} · Removed {3}"
      : "Selected {0} · Queued {1} · Waiting {2} · Removed {3}";
    counts.textContent = t(label, total, queued, queue.waiting, removed);
    if (finished) counts.textContent += t(" · Processed {0}", finished);
    const summary = queue.summary.cloneNode(false);
    summary.appendChild(counts);
    const note = (text, warning = false) => {
      const line = document.createElement("div");
      line.textContent = text;
      if (warning) line.className = "batch-warning";
      summary.appendChild(line);
    };
    if (queue.result && !queue.error) {
      if (queue === standalone) {
        note(t("Audit complete. {0} files reviewed.", queue.result.total_items));
      } else if (queue.result.succeeded) {
        note(t("Batch complete. {0} succeeded, {1} failed.", queue.result.succeeded, queue.result.failed));
      } else {
        note(t("All files failed. Download Audit JSON or review files and retry."), true);
      }
    } else if (queue.controller) {
      note(t(queue === batch ? "Running..." : "Auditing..."));
    } else if (queue.stale && queue.parked) {
      note(t(queue === batch ? "Batch settings changed. Run & Audit again to create new downloads, or change the settings back to restore the previous results."
        : "Audit settings changed. Run the audit again to download a new report, or change the settings back to restore the previous report."), true);
    } else if (queue.stale) {
      note(t(queue === batch ? "Batch settings changed. Run & Audit again to create new downloads."
        : "Audit settings changed. Run the audit again to download a new report."), true);
    }
    if (queue.retry && !queue.result) note(t("Retry only #{0} with the current applied recipe.", queue.retry.position));
    if (queue.waiting && !queue.retry) {
      note(t("Limit of 24 per run. Waiting files stay here until you queue the next batch."));
    }
    const failures = queue.entries.filter(entry => entry.failure).length;
    queue.failures.classList.toggle("hidden", !failures);
    queue.failures.textContent = t(failures > 1 ? "Next failed file ({0})" : "Review failed files ({0})", failures);
    if (queue.result && (queue.waiting || failures)) note(t("Check your browser downloads before clearing these results."));
    if (queued) {
      const size = (queue.bytes / (1024 * 1024)).toFixed(2);
      note(t("Files {0} MiB · 128 MiB limit including form data", size));
      if (queue.bytes >= BATCH_BODY_LIMIT) {
        note(t("The files alone reach or exceed the limit. Remove files to run this batch."), true);
      } else if (queue.error) note(queue.error(), true);
    }
    // Keep the live region mounted and avoid announcing unchanged counts again.
    if (!summary.isEqualNode(queue.summary)) {
      queue.summary.replaceChildren(...summary.childNodes);
    }
    queue.selection.classList.remove("hidden");
    queue.advance.classList.toggle("hidden", !queue.waiting || (!queue.result && !queue.retry));
    queue.advance.textContent = t(queue.result ? "Queue next batch and clear results" : "Return to waiting files");
    renderQueuePage(queue);
  }

  preview.addEventListener("close", () => {
    if (preview.open) return;
    previewImage.removeAttribute("src");
    previewImage.classList.add("hidden");
  });

  async function previewFile(entry) {
    const status = preview.querySelector('[role="status"]');
    document.getElementById("queuePreviewName").textContent = `#${entry.position} ${entry.file.name}`;
    status.textContent = t("Loading preview…");
    previewImage.classList.add("hidden");
    preview.showModal();
    const url = URL.createObjectURL(entry.file);
    try {
      previewImage.src = url;
      await previewImage.decode();
      if (preview.open && previewImage.src === url) {
        status.textContent = "";
        previewImage.classList.remove("hidden");
      }
    } catch {
      if (preview.open && previewImage.src === url) status.textContent = t("Cannot preview this image.");
    } finally {
      URL.revokeObjectURL(url);
    }
  }

  function renderQueuePage(queue) {
    const active = document.activeElement;
    const focusedRow = queue.list.contains(active) && active.closest("li");
    const focusedIndex = focusedRow && [...queue.list.children].indexOf(focusedRow);
    queue.list.replaceChildren();
    if (!queue.details.open) return;
    const start = queue.page * BATCH_LIMIT;
    const end = Math.min(start + BATCH_LIMIT, queue.entries.length);
    const labels = {
      queued: queue.result ? "In results" : "Queued",
      waiting: "Waiting",
      removed: "Removed",
      finished: "Processed",
    };
    for (let i = start; i < end; i++) {
      const entry = queue.entries[i];
      const row = document.createElement("li");
      const info = document.createElement("div");
      info.className = "queue-file";
      const name = document.createElement("bdi");
      name.textContent = entry.file.name;
      const label = entry.failure && entry.status === "finished" ? "Processing failed" : labels[entry.status];
      info.append(name, `#${entry.position} · ${formatBytes(entry.file.size)} · ${t(label)}`);
      if (entry.failure) {
        const reason = document.createElement("div");
        reason.className = "batch-warning";
        reason.textContent = errorText(entry.failure, false);
        info.appendChild(reason);
      }
      row.appendChild(info);
      const actions = document.createElement("div");
      actions.className = "queue-actions";
      const view = document.createElement("button");
      view.type = "button";
      view.className = "btn-secondary queue-preview";
      view.textContent = t("Preview");
      view.setAttribute("aria-label", `${view.textContent} #${entry.position} ${entry.file.name}`);
      view.addEventListener("click", () => previewFile(entry));
      actions.appendChild(view);
      row.appendChild(actions);
      if (entry.failure && entry !== queue.retry) {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "btn-secondary queue-retry";
        button.textContent = t(queue.result ? "Select only #{0} and clear results" : "Select only #{0} for retry", entry.position);
        button.disabled = !!queue.controller;
        button.addEventListener("click", () => {
          if (button.isConnected) confirmBatchClear(button, () => selectBatchRetry(entry), entry.position);
        });
        actions.appendChild(button);
      } else if (entry.status !== "finished" && entry !== queue.retry) {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "btn-secondary queue-edit";
        button.textContent = t(entry.status === "removed" ? "Restore" : "Remove");
        button.setAttribute("aria-label", `${button.textContent} #${entry.position} ${entry.file.name}`);
        button.addEventListener("click", () => {
          entry.status = entry.status === "removed" ? "waiting" : "removed";
          updateQueue(queue);
          queue.list.children[i - start].querySelector(".queue-edit").focus();
        });
        actions.appendChild(button);
      }
      queue.list.appendChild(row);
    }
    queue.pages.classList.toggle("hidden", queue.entries.length <= BATCH_LIMIT);
    queue.jump.classList.toggle("hidden", queue.entries.length <= BATCH_LIMIT);
    queue.find.classList.toggle("hidden", queue.entries.length <= BATCH_LIMIT);
    renderQueueMatches(queue);
    if (queue.position.hasAttribute("aria-invalid")) {
      queue.feedback.textContent = t("Enter a whole number from 1 to {0}.", queue.entries.length);
    }
    queue.range.textContent = `${start + 1}–${end} / ${queue.entries.length}`;
    queue.previous.disabled = start === 0;
    queue.next.disabled = end === queue.entries.length;
    if (focusedRow) {
      const action = active.matches(".queue-edit") ? ".queue-edit" : ".queue-preview";
      queue.list.children[focusedIndex]?.querySelector(action)?.focus();
    }
  }

  function queueFailure(queue, detail) {
    return () => {
      const failure = t(queue === batch ? "Batch processing failed" : "Audit failed");
      const reason = detail();
      return reason === failure ? failure : `${failure} · ${reason}`;
    };
  }

  function displayQueueResult(queue, data, positions, previous = null) {
    queue.result = data;
    if (queue === batch) {
      data.items.forEach((item, index) => {
        const entry = batch.files[index];
        entry.completed = true;
        entry.failure = item.ok ? null : item.error || "Processing failed";
      });
      batch.zipPlan = previous?.zipPlan ?? batchZip.plan(data.items);
      // A run that leaves the kept filter empty explains it near the run
      // controls. A filter tap explains it next to the list instead.
      batch.emptyFilterAtTop = state.lastBatchFilter !== "all";
      bindBatchDownloads(data, previous);
      els.downloadBatchAuditBtn.disabled = false;
      renderBatchSheet();
      renderBatchItems();
      els.batchResults.classList.remove("hidden");
      if (previous) return;
      const auditStatus = data.audit.overall_status.toUpperCase();
      logActivity(message("Batch {0}/{1}: audit {2}", data.succeeded, data.total_files, () => t(auditStatus)));
    } else {
      bindAuditDownloads(data, queue.round, positions, previous);
      renderStandaloneAudit();
      els.standaloneAuditResults.classList.remove("hidden");
      if (previous) return;
      const profileId = data.policy_id;
      const auditStatus = data.overall_status.toUpperCase();
      logActivity(message("Standalone audit ({0}): {1} on {2} file(s)", () => auditProfileLabel(profileId), () => t(auditStatus), data.total_items));
    }
  }

  async function runQueue(queue, keyboard) {
    if (queue.run.disabled || queue.controller) return;
    const previousInputs = queue.inputs;
    clearQueueResults(queue, true);
    if (queue.retry && queue.retry.completed) {
      queue.round++;
      queue.retry.completed = false;
    }
    const seq = ++queue.seq;
    queue.controller = new AbortController();
    renderQueue(queue);
    setQueueBusy(queue, true);
    let sending = false;
    let readingResponse = false;
    try {
      const form = new FormData();
      const positions = queue.files.map(({ file, position }) => {
        form.append("images", file, file.name);
        return position;
      });
      queue.inputs = queueSettings(queue);
      if (queue.fallback && !sameQueueSettings(queue.inputs, previousInputs)) queue.fallback = null;
      for (const [name, value] of queue.inputs) form.append(name, value);
      sending = true;
      const res = await fetch(queue.endpoint, { method: "POST", body: form, signal: queue.controller.signal });
      sending = false;
      if (seq !== queue.seq) return;
      if (res.status === 413) {
        queue.fallback = null;
        queue.inputs = null;
        queue.error = queueFailure(queue, message("The server rejected the request as too large. Remove files and retry."));
        return;
      }
      readingResponse = res.ok;
      const data = await res.json();
      readingResponse = false;
      if (seq !== queue.seq) return;
      if (!res.ok) throw new Error(data.error || (queue === batch ? "Batch processing failed" : "Audit failed"));

      queue.fallback = null;
      displayQueueResult(queue, data, positions);
    } catch (err) {
      if (seq !== queue.seq) return;
      const retry = () => t(queue === batch ? "this batch" : "this audit");
      const interrupted = readingResponse && isInterruptedResponse(err);
      const disconnected = sending && err instanceof TypeError && isNetworkFailure(err.message);
      const previous = queue.fallback;
      if (previous && (interrupted || disconnected)) {
        queue.fallback = null;
        queue.round = previous.round;
        // Fresh identities keep retired ZIP/decode callbacks invalid. The large
        // base64 strings are shared, never re-encoded or deep-copied.
        const data = {...previous.result};
        if (queue === batch) data.items = data.items.map(item => ({...item}));
        displayQueueResult(queue, data, queue.files.map(entry => entry.position), previous);
      } else {
        clearQueueResults(queue);
      }
      let detail = () => errorText(err.message, false);
      if (interrupted) {
        detail = message("The response was interrupted. Keep this page open and retry {0}. Save edits before reloading. You must select files again and may lose unsaved changes.", retry);
      } else if (disconnected) {
        detail = message("Lost connection to PixelPatch. Keep this page open. Restart the server at the same address, then retry {0}. Save edits before reloading. You must select files again and may lose unsaved changes.", retry);
      }
      if (queue.result) detail = message("Previous results are available to download for the same files and settings. {0}", detail);
      queue.error = queueFailure(queue, detail);
      if (queue === batch) showError(queue.error);
    } finally {
      if (seq === queue.seq) {
        queue.controller = null;
        setQueueBusy(queue);
        renderQueue(queue);
        if (keyboard && queue.result && !queue.error && document.activeElement === queue.run) {
          const download = queue === standalone ? els.downloadStandaloneAuditBtn
            : els.batchResults.querySelector("#downloadBatchZipBtn:enabled, #batchZipParts button:enabled") || els.downloadBatchAuditBtn;
          download.focus();
        }
      }
    }
  }

  function renderBatchItems() {
    const data = batch.result;
    if (!data) return;
    renderBatchZip(data.items);
    renderBatchBundle(data);
    const audit = data.audit;
    const auditItems = data.audit?.items || [];
    const generated = data.succeeded;
    const notGenerated = data.items.filter(item => !item.ok).length;
    let genPass = 0, genWarn = 0, genFail = 0;
    data.items.forEach((item, idx) => {
      if (!item.ok) return;
      const s = auditItems[idx]?.status || "pass";
      if (s === "fail") genFail++;
      else if (s === "warn") genWarn++;
      else genPass++;
    });
    // The pill stays the overall result: a missing file fails the batch.
    applyAuditPill(els.batchAuditStatus, audit.overall_status);
    // One basis per line: delivery counts every file, quality counts only
    // generated images so a missing file is never reported twice.
    els.batchAuditCounts.textContent = generated
      ? t("Generated images: {0} pass · {1} warn · {2} fail", genPass, genWarn, genFail)
      : t("No images generated");
    const delivery = notGenerated
      ? t("{0} generated · {1} not generated", generated, notGenerated)
      : t("{0}/{1} generated", generated, data.total_files);
    els.batchMetaText.textContent = `${delivery} · ${formatBytes(data.total_bytes_before)} → ${formatBytes(data.total_bytes_after)} · ${data.total_duration_ms.toFixed(1)} ms`;
    for (const button of document.querySelectorAll("[data-batch-filter]")) {
      const count = { all: data.items.length, attention: notGenerated + genWarn + genFail,
        "not-generated": notGenerated, pass: genPass }[button.dataset.batchFilter];
      button.textContent = `${t(BATCH_FILTER_LABELS[button.dataset.batchFilter])} ${count}`;
    }
    els.batchItemList.innerHTML = "";
    let shown = 0;

    data.items.forEach((item, idx) => {
      const auditItem = auditItems[idx];
      const status = auditItem?.status || (item.ok ? "pass" : "fail");
      if (!matchesBatchFilter(item, status, state.lastBatchFilter)) return;
      shown += 1;

      const tile = document.createElement("div");
      tile.className = `variant-tile tile-${status}`;
      const entry = batch.files[idx];
      const position = entry.position;
      const name = `<span class="tile-name" title="${escapeHtml(item.filename)}">#${position} <bdi>${escapeHtml(item.filename)}</bdi></span>`;
      if (item.ok) {
        const auditLabel = status === "pass" ? t("PASS") : status === "warn" ? t("Audit WARN") : t("Audit FAIL");
        tile.innerHTML = `
          <div class="variant-tile-head">
            ${name}
            <span class="audit-pill status-${status}">${auditLabel}</span>
          </div>
          <div class="variant-tile-meta">${item.report.after.width}×${item.report.after.height} · ${formatBytes(item.report.after.bytes)}</div>
          ${formatFindingsHtml(auditItem)}
          <button type="button" class="btn-secondary btn-sm">${t("Download")} #${position}</button>
        `;
        const button = tile.querySelector("button");
        button.setAttribute("aria-label", `${button.textContent} ${item.filename}`);
        if (batch.zipPlan.oversized.includes(idx)) button.dataset.oversized = idx;
        const ext = item.output_filename.split(".").pop();
        const plan = prepareBatchNames(ext);
        if (!plan.names) {
          button.disabled = true;
          button.dataset.preparing = ext;
          button.dataset.position = position;
          button.textContent = `${t("Preparing...")} #${position}`;
        }
        button.addEventListener("click", () => {
          if (batch.result !== data || !button.isConnected || !plan.names) return;
          const filename = plan.names[position - 1];
          downloadBase64(item.image_base64, item.mime_type, filename, button,
            () => batch.result === data,
            (ok, trigger) => { if (ok) { if (button.dataset.oversized !== undefined) recordBatchRequest(idx); showDownloadRequest(filename, batch, trigger); } else showToast(message("Download failed. Try again.")); }, item);
        });
        adoptBase64Download(button, item);
      } else {
        tile.classList.add("tile-not-generated");
        tile.innerHTML = `
          <div class="variant-tile-head">
            ${name}
            <span class="audit-pill status-fail">${t("Not generated")}</span>
          </div>
          ${formatFindingsHtml(auditItem || { findings: [{ code: "error", severity: "fail", message: item.error || "Failed" }] })}
        `;
      }
      els.batchItemList.appendChild(tile);
    });

    els.batchEmptyFilterNotice.replaceChildren();
    els.batchFilterNote.replaceChildren();
    const buildShowAllButton = () => {
      const showAll = document.createElement("button");
      showAll.type = "button";
      showAll.className = "btn-ghost btn-sm";
      showAll.dataset.showAll = "";
      showAll.textContent = t("Show all");
      showAll.addEventListener("click", () => {
        batch.emptyFilterAtTop = false;
        setBatchFilter("all");
        renderBatchItems();
        const allBtn = document.querySelector('[data-batch-filter="all"]');
        allBtn.scrollIntoView({ block: "nearest" });
        allBtn.focus();
      });
      return showAll;
    };
    const filtered = state.lastBatchFilter !== "all";
    const atTop = filtered && shown === 0 && batch.emptyFilterAtTop;
    els.batchEmptyFilterNotice.classList.toggle("hidden", !atTop);
    els.batchFilterNote.classList.toggle("hidden", !filtered || atTop);
    if (atTop) {
      const text = document.createElement("span");
      text.textContent = t("{0} matches none of the {1} results. ZIPs and downloads are not filtered.",
        t(BATCH_FILTER_LABELS[state.lastBatchFilter]), data.items.length);
      els.batchEmptyFilterNotice.append(text, buildShowAllButton());
    } else if (filtered) {
      const text = document.createElement("span");
      text.textContent = t("Showing {0} of {1}. ZIPs and downloads are not filtered.", shown, data.items.length);
      els.batchFilterNote.append(text, buildShowAllButton());
    }

    renderBatchRequests();
    if (shown === 0) {
      const emptyMsg = state.lastBatchFilter === "not-generated"
        ? t("Every image in this batch was generated.")
        : t("No batch items match the active audit filter.");
      els.batchItemList.innerHTML = `<div class="empty-muted">${emptyMsg}</div>`;
    }
  }

  function auditProfileLabel(id) {
    return t(state.auditProfiles.find(profile => profile.id === id)?.label || id);
  }

  function bindAuditDownloads(report, round, positions, previous) {
    if (report.items.length !== positions.length) throw new Error("Audit failed");
    const snapshot = { batch_number: round, original_positions: positions, report };
    standalone.auditSnapshot = snapshot;
    // Keep the batch run suffix, then tell results apart across tabs, reloads,
    // reselections and reruns with this page's id and its successful audit count.
    // Both downloads of one result share the same suffix.
    if (!previous) auditNumber++;
    const suffix = `${round === 1 ? "" : `-run-${round}`}-${pageExportId}-${auditNumber}`;
    bindQueueDownload(standalone, "downloadStandaloneAuditBtn", button => {
      downloadJson(report, `pixelpatch-audit-report${suffix}.json`, standalone, button);
    });
    bindQueueDownload(standalone, "downloadAuditPositionsBtn", button => {
      downloadJson(snapshot, `pixelpatch-audit-positions${suffix}.json`, standalone, button);
    });
    els.downloadStandaloneAuditBtn.disabled = false;
    els.downloadAuditPositionsBtn.disabled = false;
  }

  function auditProcessingFailed(item) {
    return item.findings.some(finding => finding.code === "processing_failed");
  }

  function standaloneAuditMeta(item) {
    // Failed reads and decodes have no scan, even though the report uses
    // false for metadata_stripped and zero for the dimensions and bytes.
    if (auditProcessingFailed(item)) {
      return t("Dimensions and size unknown") + " · " + t("Metadata not checked");
    }
    const metadata = t(item.metadata_stripped ? "No metadata detected" : "Metadata found");
    return `${item.width}×${item.height} · ${formatBytes(item.bytes)} · ${metadata}`;
  }

  function renderStandaloneAudit() {
    const audit = standalone.result;
    if (!audit) return;
    els.downloadStandaloneAuditBtn.textContent = t("Download Audit JSON");
    els.downloadAuditPositionsBtn.textContent = t("Audit JSON with positions");
    applyAuditPill(els.standaloneAuditStatus, audit.overall_status);
    els.standaloneAuditCounts.textContent = auditCounts(audit);
    const snapshot = standalone.auditSnapshot;
    const unreadable = audit.items.filter(auditProcessingFailed).length;
    const size = formatBytes(audit.total_bytes);
    const policy = auditProfileLabel(audit.policy_id);
    els.standaloneAuditMeta.textContent = t("Batch {0}", snapshot.batch_number) + " · " +
      (unreadable === audit.items.length ? t("Policy: {0} · Total size unknown", policy)
        : unreadable ? t("Policy: {0} · {1} in readable files", policy, size)
        : t("Policy: {0} · {1} total", policy, size));
    els.standaloneAuditList.innerHTML = "";
    audit.items.forEach((item, idx) => {
      const tile = document.createElement("div");
      tile.className = `variant-tile tile-${item.status}`;
      tile.innerHTML = `
        <div class="variant-tile-head">
          <span>#${snapshot.original_positions[idx]} <bdi>${escapeHtml(item.filename)}</bdi></span>
          <div class="tile-head-right">
            <span class="meta-label">${escapeHtml(item.format === "unknown" ? t("unknown") : item.format.toUpperCase())}</span>
            <span class="audit-pill status-${item.status}">${t(item.status.toUpperCase())}</span>
          </div>
        </div>
        <div class="variant-tile-meta">${standaloneAuditMeta(item)}</div>
        ${formatFindingsHtml(item, { showExifNote: false })}
      `;
      els.standaloneAuditList.appendChild(tile);
    });
  }

  function confirmBatchClear(trigger, action, retryPosition) {
    if (batchClearDialog.open) return;
    if (!batch.requested?.size || !batch.pending.length) return action();
    // A closed dialog stays mounted. Do not retain a previous image payload
    // in its confirm listener after the result has been replaced.
    const seq = batch.seq;
    const previous = document.getElementById("confirmBatchClear");
    const confirm = previous.cloneNode(false);
    previous.replaceWith(confirm);
    confirm.textContent = retryPosition ? t("Skip and select retry #{0}", retryPosition) : t("Skip and queue next batch");
    confirm.addEventListener("click", () => {
      if (!batchClearDialog.open || !confirm.isConnected || batch.seq !== seq || !batch.result) return;
      batchClearDialog.close();
      if (trigger.isConnected && !trigger.classList.contains("hidden")) action();
    });
    document.getElementById("batchClearTitle").textContent = t("Downloads not yet requested");
    document.getElementById("batchClearDetails").textContent = t("Clearing these results removes the download buttons. To get these files later, process this batch again. Check your browser for previous downloads.");
    document.getElementById("cancelBatchClear").textContent = t("Cancel");
    document.getElementById("batchClearPending").replaceChildren(...batch.pending.map(batchRequestLink));
    trigger.focus({preventScroll: true});
    batchClearDialog.showModal();
  }

  function batchRequestLink({key, name, button}) {
    const link = document.createElement("button");
    link.type = "button";
    link.className = "btn-secondary btn-sm";
    link.textContent = t("Go to {0}", name);
    link.addEventListener("click", () => {
      if (!link.isConnected || link.closest("dialog:not([open])") || !batch.result || batch.requested?.has(key)) return;
      batchClearDialog.close();
      if (!button && typeof key === "number") {
        document.querySelector('[data-batch-filter="all"]').click();
        button = els.batchItemList.querySelector(`[data-oversized="${key}"]`);
      }
      button?.scrollIntoView({block: "center"});
      button?.focus({preventScroll: true});
    });
    return link;
  }

  function recordBatchRequest(key) {
    if (!batch.requested || batch.requested.has(key)) return;
    batchClearDialog.close();
    batch.requested.add(key);
    renderBatchRequests();
  }

  function renderBatchRequests() {
    const {parts, oversized} = batch.zipPlan;
    const requested = batch.requested;
    const pending = [];
    function label(button, key, name, shortName = name) {
      const marked = requested?.has(key);
      if (requested && !marked) pending.push({key, name: shortName, button});
      if (button) button.textContent = marked ? name + " · " + t("Requested") : name;
    }
    parts.forEach((_, index) => {
      const button = parts.length === 1 ? els.downloadBatchZipBtn : els.batchZipParts.children[index];
      label(button, `zip-${index}`, button.dataset.label, parts.length === 1 ? "ZIP" : `ZIP ${index + 1}/${parts.length}`);
    });
    label(els.downloadBatchAuditBtn, "audit", t("Audit JSON"));
    if (batch.result.contact_sheet_base64) label(els.downloadBatchSheetBtn, "sheet", t("Contact Sheet"));
    else els.downloadBatchSheetBtn.textContent = t("Contact Sheet");
    for (const index of oversized) {
      const button = els.batchItemList.querySelector(`[data-oversized="${index}"]`);
      const number = "#" + batch.files[index].position;
      label(button, index, button?.disabled ? button.textContent : t("Download") + " " + number, number);
      if (button && !button.disabled) button.setAttribute("aria-label", button.textContent + " " + batch.result.items[index].filename);
    }
    if (!requested) return;
    batch.pending = pending;
    const status = els.batchRequests;
    status.classList.remove("hidden");
    status.textContent = t("Requested {0}/{1} · Check your browser downloads.", requested.size, requested.size + pending.length);
    if (pending.length) status.append(" ", t("Not requested:"), " ", ...pending.map(batchRequestLink));
  }

  function renderBatchBundle(data) {
    const button = els.downloadBatchBundleBtn;
    const info = els.batchBundleInfo;
    const { oversized, invalid } = batch.bundlePlan;
    button.textContent = t("Download complete batch ZIP");
    button.disabled = oversized || invalid;
    renderDownloadHelp();
    info.classList.toggle("batch-warning", button.disabled || batch.bundleError);
    if (oversized) {
      info.textContent = t("Complete ZIP exceeds 64 MiB. Use image ZIPs or individual downloads and download the report and any contact sheet separately.");
    } else if (invalid || batch.bundleError) {
      info.textContent = t("Could not create the complete ZIP. Use separate downloads.");
    } else if (!data.succeeded) {
      info.textContent = t("Audit JSON only. No images succeeded.");
    } else {
      info.textContent = t(data.contact_sheet_base64
        ? "Successful images: {0} · Audit JSON · Contact sheet"
        : "Successful images: {0} · Audit JSON · No contact sheet", data.succeeded);
    }
    showZipProgress(button);
  }

  function renderBatchZip(items) {
    const failed = items.filter(item => !item.ok);
    const {parts, oversized, invalid} = batch.zipPlan;
    const count = parts.reduce((sum, part) => sum + part.indices.length, 0);
    const button = els.downloadBatchZipBtn;
    button.classList.toggle("hidden", parts.length > 1);
    button.textContent = button.dataset.label = count === 1
      ? t("Download current batch ZIP (1 image)")
      : t("Download current batch ZIP ({0} images)", count);
    button.disabled = parts.length !== 1;
    if (parts.length > 1) {
      parts.forEach(({indices}, index) => {
        let part = els.batchZipParts.children[index];
        if (!part) {
          part = document.createElement("button");
          part.type = "button";
          part.className = "btn-primary";
          part.setAttribute("aria-describedby", "batchZipInfo");
          part.addEventListener("click", () => {
            if (batch.result?.items === items && part.isConnected) downloadBatchZip(index, part);
          });
          els.batchZipParts.appendChild(part);
        }
        const first = batch.files[indices[0]].position;
        const last = batch.files[indices.at(-1)].position;
        const range = first === last ? `#${first}` : `#${first}–#${last}`;
        part.dataset.label = indices.length === 1
          ? t("Download ZIP {0}/{1} · {2} · 1 image", index + 1, parts.length, range)
          : t("Download ZIP {0}/{1} · {2} · {3} images", index + 1, parts.length, range, indices.length);
      });
    }
    const info = els.batchZipInfo;
    info.textContent = oversized.length
      ? t("Current batch · {0} images in ZIPs, regardless of filters. Failed: {1}", count, failed.length)
      : t("All successful images in this batch, regardless of filters. Failed: {0}", failed.length);
    for (const item of failed) {
      const name = document.createElement("bdi");
      name.textContent = item.filename;
      info.append(" · ", name);
    }
    if (parts.length > 1) {
      const hint = document.createElement("div");
      hint.textContent = t("Download each ZIP separately (up to 64 MiB each). Numbers refer to the original selection.");
      info.appendChild(hint);
    }
    if (oversized.length) {
      const warning = document.createElement("div");
      warning.className = "batch-warning";
      warning.textContent = t("Over 64 MiB each. Download individually:");
      for (const index of oversized) {
        const name = document.createElement("bdi");
        name.textContent = items[index].filename;
        warning.append(` #${batch.files[index].position} `, name);
      }
      info.appendChild(warning);
    }
    if (failed.length === items.length || invalid || batch.zipError !== null) {
      const detail = document.createElement("div");
      detail.className = "batch-warning";
      if (failed.length === items.length) detail.textContent = t("No successful images to download.");
      else if (parts.length > 1) detail.textContent = t("Could not create ZIP {0}. Try again or download images individually.", batch.zipError + 1);
      else detail.textContent = t("Could not create the ZIP. Try again or download images individually.");
      info.appendChild(detail);
    }
    for (const busy of els.batchResults.querySelectorAll('[aria-describedby="batchZipInfo"][aria-busy]')) {
      showZipProgress(busy);
    }
  }

  function downloadBatchZip(index, trigger) {
    const parts = batch.zipPlan?.parts;
    if (!parts?.[index]) return;
    const data = batch.result;
    const round = batch.round === 1 ? "" : `-run-${batch.round}`;
    const part = parts.length === 1 ? "" : `-${index + 1}-of-${parts.length}`;
    const filename = `pixelpatch-batch${round}${part}.zip`;
    if (state.toast?.owner === batch) clearToast();
    const positions = batch.files.map(entry => entry.position);
    downloadZip(trigger, () => batch.result === data,
      current => batchZip.create(data.items, parts[index].indices, positions, current), filename, batch, (ok, pending) => {
        const previousError = batch.zipError;
        batch.zipError = ok ? null : index;
        if (pending || previousError !== batch.zipError) renderBatchZip(data.items);
        if (ok) recordBatchRequest(`zip-${index}`);
        if (pending || previousError !== batch.zipError) renderBatchRequests();
      });
  }

  function showDownloadRequest(filename, owner, trigger) {
    showToast(message("Download requested for {0}. Check your browser downloads.", filename), owner, trigger);
  }

  function downloadJson(obj, filename, owner, trigger) {
    const blob = new Blob([JSON.stringify(obj, null, 2)], { type: "application/json" });
    requestDownload(blob, filename, trigger);
    showDownloadRequest(filename, owner, trigger);
  }

  // Page-local guidance only. A link click tells us nothing about the browser's
  // download policy or whether it saved a file.
  const downloadTips = document.querySelectorAll(".download-help");
  const recentDownloads = [];
  // Kept apart from the list: clearing one panel's requests must not erase
  // the pause that rearms a dismissed tip.
  let lastDownloadRequest = -Infinity;
  let dismissedDownloadHelp = false;

  // Standalone audit requests show only the audit tip, which never mentions a
  // ZIP. Other requests keep the shared export pack and batch tips.
  function auditDownload(trigger) {
    return els.standaloneAuditResults.contains(trigger);
  }

  function renderDownloadHelp() {
    const show = recentDownloads.length === 4 && !dismissedDownloadHelp;
    const fromAudit = recentDownloads.some(entry => entry.audit);
    const fromOther = recentDownloads.some(entry => !entry.audit);
    for (const tip of downloadTips) {
      const audit = tip.parentElement === els.standaloneAuditResults;
      const zip = tip.parentElement.querySelector("#downloadPackBundleBtn, #downloadBatchBundleBtn");
      const visible = show && (audit ? fromAudit && !!standalone.result
        : fromOther && !!zip && (tip.parentElement === els.packResults || !!batch.result));
      tip.classList.toggle("hidden", !visible);
      const status = tip.querySelector("span");
      let text = visible ? t("Check your browser downloads. If a file is missing, wait a moment and click its original button again.") : "";
      if (visible && zip && !zip.disabled) text += " " + t("For multiple files, prefer one complete ZIP.");
      if (status.textContent !== text) status.textContent = text;
    }
  }

  function recordDownloadRequest(trigger) {
    const now = performance.now();
    const windowMs = 2000;
    if (now - lastDownloadRequest > windowMs) dismissedDownloadHelp = false;
    lastDownloadRequest = now;
    recentDownloads.push({time: now, audit: auditDownload(trigger)});
    while (recentDownloads.length > 4 || now - recentDownloads[0].time > windowMs) recentDownloads.shift();
    // Touch may leave focus elsewhere. Preserve the actual button's screen
    // position, accounting for any scroll anchoring the browser already did.
    const surface = els.surfaceBatch;
    const top = surface.contains(trigger) ? trigger.getBoundingClientRect().top : null;
    renderDownloadHelp();
    if (top === null) return;
    const shift = trigger.getBoundingClientRect().top - top;
    if (Math.abs(shift) < 1) return;
    const scroller = surface.scrollHeight > surface.clientHeight ? surface : window;
    scroller.scrollBy(0, shift);
  }

  function requestDownloadHref(href, filename, trigger, revoke = null) {
    const a = document.createElement("a");
    a.href = href;
    a.download = filename;
    document.body.appendChild(a);
    try {
      a.click();
      recordDownloadRequest(trigger);
    } finally {
      a.remove();
      revoke?.();
    }
  }

  function requestDownload(blob, filename, trigger) {
    const url = URL.createObjectURL(blob);
    requestDownloadHref(url, filename, trigger, () => URL.revokeObjectURL(url));
  }

  // One decode job per result payload, shared by every button that a language
  // or filter redraw creates for it, so a redrawn button cannot start a copy.
  const base64InFlight = new WeakMap();

  function setBase64Busy(trigger, busy) {
    if (busy) {
      trigger.setAttribute("aria-busy", "true");
      trigger.setAttribute("aria-disabled", "true");
    } else {
      trigger.removeAttribute("aria-busy");
      trigger.removeAttribute("aria-disabled");
    }
  }

  // Mark a freshly rendered button busy when its payload is still decoding.
  function adoptBase64Download(trigger, identity) {
    const job = base64InFlight.get(identity);
    if (!job) return;
    job.triggers.add(trigger);
    setBase64Busy(trigger, true);
  }

  function decodeBase64Async(b64, mime, filename, trigger, valid, complete, identity) {
    const job = {triggers: new Set([trigger])};
    base64InFlight.set(identity, job);
    setBase64Busy(trigger, true);
    let offset = 0;
    const chunks = [];
    const current = () => [...job.triggers].reverse().find(button => button.isConnected) || trigger;
    const finish = ok => {
      base64InFlight.delete(identity);
      for (const button of job.triggers) setBase64Busy(button, false);
      // An expired result is cancelled quietly instead of reported as a failure.
      if (ok === null) return;
      complete(ok, current());
    };
    const step = () => {
      if (!valid()) { finish(null); return; }
      const started = performance.now();
      try {
        while (offset < b64.length && performance.now() - started < 7) {
          const end = Math.min(b64.length, offset + 512 * 1024);
          const bin = atob(b64.slice(offset, end));
          const bytes = new Uint8Array(bin.length);
          for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
          chunks.push(bytes);
          offset = end;
        }
        if (offset < b64.length) { setTimeout(step, 0); return; }
        if (!valid()) { finish(null); return; }
        requestDownload(new Blob(chunks, {type: mime}), filename, current());
      } catch {
        finish(false);
        return;
      }
      finish(true);
    };
    setTimeout(step, 0);
  }

  function downloadBase64(b64, mime, filename, trigger, valid = () => trigger?.isConnected !== false,
    complete = () => {}, identity = trigger) {
    if (!valid()) return;
    const job = base64InFlight.get(identity);
    if (job) {
      // Another button for the same payload is already decoding it.
      adoptBase64Download(trigger, identity);
      return;
    }
    if (b64.length > 2 * 1024 * 1024) {
      decodeBase64Async(b64, mime, filename, trigger, valid, complete, identity);
      return;
    }
    let blob;
    try {
      const bin = atob(b64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      blob = new Blob([bytes], { type: mime });
    } catch {
      complete(false, trigger);
      return;
    }
    requestDownload(blob, filename, trigger);
    complete(true, trigger);
  }

  function escapeHtml(str) {
    return String(str)
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;");
  }

  init();
})();
