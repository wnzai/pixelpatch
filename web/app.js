(() => {
  const state = {
    sourceBlob: null,
    sourceName: "sample",
    sourceUrl: null,
    afterUrl: null,
    sourceWidth: 0,
    sourceHeight: 0,
    presets: [],
    activePresetId: null,
    pendingSuggestion: null,
    recipe: {
      version: 1,
      name: "Custom Pipeline",
      strip_metadata: true,
      operations: [],
    },
    viewMode: "split",
    debounceTimer: null,
    processing: false,
    lastReport: null,
  };

  const els = {
    versionPill: document.getElementById("versionPill"),
    intentForm: document.getElementById("intentForm"),
    intentInput: document.getElementById("intentInput"),
    aiSettingsBtn: document.getElementById("aiSettingsBtn"),
    aiDrawer: document.getElementById("aiDrawer"),
    closeAiDrawerBtn: document.getElementById("closeAiDrawerBtn"),
    aiUrlInput: document.getElementById("aiUrlInput"),
    aiModelInput: document.getElementById("aiModelInput"),
    aiKeyInput: document.getElementById("aiKeyInput"),
    fileInput: document.getElementById("fileInput"),
    sampleBtn: document.getElementById("sampleBtn"),
    openFileBtn: document.getElementById("openFileBtn"),
    emptyOpenBtn: document.getElementById("emptyOpenBtn"),
    emptySampleBtn: document.getElementById("emptySampleBtn"),
    exportFormat: document.getElementById("exportFormat"),
    exportBtn: document.getElementById("exportBtn"),
    presetList: document.getElementById("presetList"),
    suggestionBox: document.getElementById("suggestionBox"),
    suggestionSource: document.getElementById("suggestionSource"),
    suggestionRationale: document.getElementById("suggestionRationale"),
    suggestionTags: document.getElementById("suggestionTags"),
    suggestionFallback: document.getElementById("suggestionFallback"),
    applySuggestionBtn: document.getElementById("applySuggestionBtn"),
    dismissSuggestionBtn: document.getElementById("dismissSuggestionBtn"),
    pipelineList: document.getElementById("pipelineList"),
    toggleJsonBtn: document.getElementById("toggleJsonBtn"),
    resetRecipeBtn: document.getElementById("resetRecipeBtn"),
    jsonDrawer: document.getElementById("jsonDrawer"),
    recipeJsonArea: document.getElementById("recipeJsonArea"),
    applyJsonBtn: document.getElementById("applyJsonBtn"),
    copyJsonBtn: document.getElementById("copyJsonBtn"),
    dropStage: document.getElementById("dropStage"),
    fileMeta: document.getElementById("fileMeta"),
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
    activityLog: document.getElementById("activityLog"),
    toast: document.getElementById("toast"),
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
    valExposure: document.getElementById("valExposure"),
    valBrightness: document.getElementById("valBrightness"),
    valContrast: document.getElementById("valContrast"),
    valSaturation: document.getElementById("valSaturation"),
    valTemperature: document.getElementById("valTemperature"),
    valSharpen: document.getElementById("valSharpen"),
  };

  function showToast(msg) {
    els.toast.textContent = msg;
    els.toast.classList.remove("hidden");
    clearTimeout(showToast._t);
    showToast._t = setTimeout(() => els.toast.classList.add("hidden"), 2400);
  }

  function logActivity(text) {
    const li = document.createElement("li");
    const ts = new Date().toLocaleTimeString([], { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
    li.textContent = `[${ts}] ${text}`;
    els.activityLog.prepend(li);
    while (els.activityLog.children.length > 20) {
      els.activityLog.removeChild(els.activityLog.lastChild);
    }
  }

  function formatBytes(bytes) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function init() {
    try {
      const [healthRes, presetsRes] = await Promise.all([
        fetch("/api/health"),
        fetch("/api/presets"),
      ]);
      if (healthRes.ok) {
        const health = await healthRes.json();
        els.versionPill.textContent = `v${health.version}`;
      }
      if (presetsRes.ok) {
        state.presets = await presetsRes.json();
        renderPresets();
      }
    } catch (err) {
      showToast("Failed to connect to local PixelPatch server.");
    }

    bindEvents();
    syncControlsFromRecipe();
    renderPipeline();

    const params = new URLSearchParams(window.location.search);
    if (params.get("demo") === "1") {
      await loadSampleImage();
      const prod = state.presets.find((p) => p.id === "clean-product");
      if (prod) {
        state.activePresetId = prod.id;
        state.recipe = structuredClone(prod.recipe);
        renderPresets();
        syncControlsFromRecipe();
        renderPipeline();
        await runProcess();
        logActivity(`Applied preset: ${prod.label}`);
      }
      els.intentInput.value = "social avatar warm slightly sharpen";
      await requestSuggestion(els.intentInput.value);
    }
  }

  function bindEvents() {
    els.openFileBtn.addEventListener("click", () => els.fileInput.click());
    els.emptyOpenBtn.addEventListener("click", () => els.fileInput.click());
    els.fileInput.addEventListener("change", (e) => {
      const file = e.target.files?.[0];
      if (file) loadImageFile(file);
      e.target.value = "";
    });

    els.sampleBtn.addEventListener("click", loadSampleImage);
    els.emptySampleBtn.addEventListener("click", loadSampleImage);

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
      const file = e.dataTransfer?.files?.[0];
      if (file) loadImageFile(file);
    });

    // Keyboard shortcut Cmd/Ctrl+K focuses intent bar
    window.addEventListener("keydown", (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        els.intentInput.focus();
        els.intentInput.select();
      }
    });

    // Optional AI drawer
    els.aiSettingsBtn.addEventListener("click", () => {
      els.aiDrawer.classList.toggle("hidden");
    });
    els.closeAiDrawerBtn.addEventListener("click", () => {
      els.aiDrawer.classList.add("hidden");
    });

    // Natural-language intent suggestion
    els.intentForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      const prompt = els.intentInput.value.trim();
      if (!prompt) {
        showToast("Enter a repair intent first (e.g. 'clean product photo').");
        return;
      }
      await requestSuggestion(prompt);
    });

    els.applySuggestionBtn.addEventListener("click", () => {
      if (!state.pendingSuggestion) return;
      state.recipe = structuredClone(state.pendingSuggestion.recipe);
      state.activePresetId = null;
      els.suggestionBox.classList.add("hidden");
      state.pendingSuggestion = null;
      renderPresets();
      syncControlsFromRecipe();
      renderPipeline();
      logActivity("Applied suggested recipe");
      scheduleProcess(true);
    });

    els.dismissSuggestionBtn.addEventListener("click", () => {
      state.pendingSuggestion = null;
      els.suggestionBox.classList.add("hidden");
    });

    // JSON recipe editor
    els.toggleJsonBtn.addEventListener("click", () => {
      els.jsonDrawer.classList.toggle("hidden");
      els.recipeJsonArea.value = JSON.stringify(state.recipe, null, 2);
    });

    els.applyJsonBtn.addEventListener("click", () => {
      try {
        const parsed = JSON.parse(els.recipeJsonArea.value);
        state.recipe = parsed;
        state.activePresetId = null;
        renderPresets();
        syncControlsFromRecipe();
        renderPipeline();
        scheduleProcess(true);
        showToast("Applied custom JSON recipe");
      } catch (err) {
        showToast(`Invalid JSON: ${err.message}`);
      }
    });

    els.copyJsonBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(JSON.stringify(state.recipe, null, 2));
        showToast("Recipe JSON copied");
      } catch {
        showToast("Copy failed");
      }
    });

    els.resetRecipeBtn.addEventListener("click", () => {
      state.activePresetId = null;
      state.recipe = {
        version: 1,
        name: "Original",
        strip_metadata: true,
        operations: [],
      };
      renderPresets();
      syncControlsFromRecipe();
      renderPipeline();
      logActivity("Reset recipe pipeline");
      scheduleProcess(true);
    });

    // View mode buttons
    document.querySelectorAll(".seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        document.querySelectorAll(".seg-btn").forEach((b) => b.classList.remove("active"));
        btn.classList.add("active");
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
    ];
    controlEls.forEach((ctrl) => {
      ctrl.addEventListener("input", onControlsChanged);
      ctrl.addEventListener("change", onControlsChanged);
    });

    // Export format change re-renders to reflect accurate JPEG/WebP/PNG size metrics
    els.exportFormat.addEventListener("change", () => scheduleProcess(true));
    els.exportBtn.addEventListener("click", exportImage);
  }

  function renderPresets() {
    els.presetList.innerHTML = "";
    state.presets.forEach((preset) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `preset-item${state.activePresetId === preset.id ? " active" : ""}`;
      btn.innerHTML = `
        <div class="preset-top">
          <span class="preset-title">${escapeHtml(preset.label)}</span>
          <span class="preset-cat">${escapeHtml(preset.category)}</span>
        </div>
        <div class="preset-desc">${escapeHtml(preset.summary)}</div>
      `;
      btn.addEventListener("click", () => {
        state.activePresetId = preset.id;
        state.recipe = structuredClone(preset.recipe);
        renderPresets();
        syncControlsFromRecipe();
        renderPipeline();
        logActivity(`Selected preset: ${preset.label}`);
        scheduleProcess(true);
      });
      els.presetList.appendChild(btn);
    });
  }

  async function requestSuggestion(prompt) {
    try {
      const payload = {
        prompt,
        width: state.sourceWidth || null,
        height: state.sourceHeight || null,
        ai_endpoint: els.aiUrlInput.value.trim() || null,
        ai_model: els.aiModelInput.value.trim() || null,
        ai_api_key: els.aiKeyInput.value.trim() || null,
      };
      const res = await fetch("/api/suggest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!res.ok) throw new Error("Suggestion request failed");
      const suggestion = await res.json();
      state.pendingSuggestion = suggestion;

      els.suggestionSource.textContent = `${suggestion.source} · ${Math.round(suggestion.confidence * 100)}%`;
      els.suggestionRationale.textContent = suggestion.rationale;
      els.suggestionTags.innerHTML = "";
      (suggestion.recipe.operations || []).forEach((op) => {
        const span = document.createElement("span");
        span.className = "tag";
        span.textContent = formatOpLabel(op);
        els.suggestionTags.appendChild(span);
      });
      if (suggestion.fallback_reason) {
        els.suggestionFallback.textContent = suggestion.fallback_reason;
        els.suggestionFallback.classList.remove("hidden");
      } else {
        els.suggestionFallback.classList.add("hidden");
      }

      els.suggestionBox.classList.remove("hidden");
      logActivity(`Suggested recipe (${suggestion.source}) — awaiting apply`);
    } catch (err) {
      showToast(err.message || "Failed to suggest recipe");
    }
  }

  async function loadSampleImage() {
    try {
      const res = await fetch("/api/sample");
      if (!res.ok) throw new Error("Failed to load sample");
      const blob = await res.blob();
      await setSourceImage(blob, "pixelpatch-studio-sample.png");
      logActivity("Loaded deterministic studio sample PNG");
    } catch (err) {
      showToast(err.message);
    }
  }

  async function loadImageFile(file) {
    await setSourceImage(file, file.name);
    logActivity(`Opened local file: ${file.name} (${formatBytes(file.size)})`);
  }

  async function setSourceImage(blob, filename) {
    state.sourceBlob = blob;
    state.sourceName = filename.replace(/\.[^.]+$/, "") || "image";
    if (state.sourceUrl) URL.revokeObjectURL(state.sourceUrl);
    state.sourceUrl = URL.createObjectURL(blob);

    await new Promise((resolve) => {
      els.beforeImg.onload = () => {
        state.sourceWidth = els.beforeImg.naturalWidth;
        state.sourceHeight = els.beforeImg.naturalHeight;
        resolve();
      };
      els.beforeImg.src = state.sourceUrl;
    });

    els.afterImg.src = state.sourceUrl;
    els.emptyStage.classList.add("hidden");
    els.compareViewport.classList.remove("hidden");
    els.exportBtn.disabled = false;
    els.fileMeta.textContent = `${filename} · ${state.sourceWidth}×${state.sourceHeight} · ${formatBytes(blob.size)}`;
    updateComparisonView();
    scheduleProcess(true);
  }

  function onControlsChanged() {
    state.activePresetId = null;
    renderPresets();
    rebuildRecipeFromControls();
    renderPipeline();
    scheduleProcess(false);
  }

  function rebuildRecipeFromControls() {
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
      ops.push({ op: "auto_level", clip_percent: 1.0 });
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
    if (shp > 0.001) ops.push({ op: "sharpen", amount: shp, radius: 1.1 });

    state.recipe = {
      version: 1,
      name: "Custom Pipeline",
      strip_metadata: els.ctrlStripMetadata.checked,
      operations: ops,
    };
  }

  function syncControlsFromRecipe() {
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

    for (const op of state.recipe.operations || []) {
      switch (op.op) {
        case "exposure": els.ctrlExposure.value = op.stops; break;
        case "brightness": els.ctrlBrightness.value = op.delta; break;
        case "contrast": els.ctrlContrast.value = op.amount; break;
        case "saturation": els.ctrlSaturation.value = op.amount; break;
        case "temperature": els.ctrlTemperature.value = op.shift; break;
        case "sharpen": els.ctrlSharpen.value = op.amount; break;
        case "auto_level": els.ctrlAutoLevel.checked = true; break;
        case "grayscale": els.ctrlGrayscale.checked = true; break;
        case "center_crop":
          els.ctrlAspect.value = `${op.aspect_w}:${op.aspect_h}`;
          break;
        case "resize":
          els.ctrlResizeW.value = op.width || "";
          els.ctrlResizeH.value = op.height || "";
          els.ctrlResizeFit.value = op.fit || "contain";
          break;
      }
    }

    els.valExposure.textContent = `${parseFloat(els.ctrlExposure.value) >= 0 ? "+" : ""}${parseFloat(els.ctrlExposure.value).toFixed(2)} EV`;
    els.valBrightness.textContent = `${parseFloat(els.ctrlBrightness.value) >= 0 ? "+" : ""}${parseFloat(els.ctrlBrightness.value).toFixed(2)}`;
    els.valContrast.textContent = `${parseFloat(els.ctrlContrast.value) >= 0 ? "+" : ""}${parseFloat(els.ctrlContrast.value).toFixed(2)}`;
    els.valSaturation.textContent = `${parseFloat(els.ctrlSaturation.value) >= 0 ? "+" : ""}${parseFloat(els.ctrlSaturation.value).toFixed(2)}`;
    els.valTemperature.textContent = `${parseFloat(els.ctrlTemperature.value) >= 0 ? "+" : ""}${parseFloat(els.ctrlTemperature.value).toFixed(2)}`;
    els.valSharpen.textContent = parseFloat(els.ctrlSharpen.value).toFixed(2);
  }

  function renderPipeline() {
    els.pipelineList.innerHTML = "";
    const ops = state.recipe.operations || [];
    if (ops.length === 0) {
      els.pipelineList.innerHTML = `<div class="empty-muted">No pixel operations active${state.recipe.strip_metadata ? " (metadata strip enabled)" : ""}.</div>`;
    } else {
      ops.forEach((op, idx) => {
        const row = document.createElement("div");
        row.className = "pipeline-step";
        row.innerHTML = `
          <div><span class="step-index">${idx + 1}.</span>${escapeHtml(formatOpLabel(op))}</div>
          <button type="button" class="step-remove" title="Remove step">×</button>
        `;
        row.querySelector(".step-remove").addEventListener("click", () => {
          state.recipe.operations.splice(idx, 1);
          syncControlsFromRecipe();
          renderPipeline();
          scheduleProcess(true);
        });
        els.pipelineList.appendChild(row);
      });
    }
    if (!els.jsonDrawer.classList.contains("hidden")) {
      els.recipeJsonArea.value = JSON.stringify(state.recipe, null, 2);
    }
  }

  function formatOpLabel(op) {
    switch (op.op) {
      case "exposure": return `exposure (${op.stops >= 0 ? "+" : ""}${op.stops} EV)`;
      case "brightness": return `brightness (${op.delta >= 0 ? "+" : ""}${op.delta})`;
      case "contrast": return `contrast (${op.amount >= 0 ? "+" : ""}${op.amount})`;
      case "saturation": return `saturation (${op.amount >= 0 ? "+" : ""}${op.amount})`;
      case "temperature": return `temperature (${op.shift >= 0 ? "+" : ""}${op.shift})`;
      case "sharpen": return `sharpen (${op.amount})`;
      case "grayscale": return `grayscale (Rec.709)`;
      case "auto_level": return `auto_level (${op.clip_percent ?? 1}%)`;
      case "center_crop": return `center_crop (${op.aspect_w}:${op.aspect_h})`;
      case "crop": return `crop (${op.width}×${op.height})`;
      case "resize": return `resize (${op.width ?? "auto"}×${op.height ?? "auto"} ${op.fit || "contain"})`;
      default: return op.op;
    }
  }

  function scheduleProcess(immediate) {
    if (!state.sourceBlob) return;
    clearTimeout(state.debounceTimer);
    state.debounceTimer = setTimeout(runProcess, immediate ? 10 : 120);
  }

  async function runProcess() {
    if (!state.sourceBlob) return;
    els.applyStateBadge.textContent = "RUNNING";
    try {
      const form = new FormData();
      form.append("image", state.sourceBlob, `${state.sourceName}.png`);
      form.append("recipe", JSON.stringify(state.recipe));
      form.append("format", els.exportFormat.value);
      form.append("quality", "90");

      const res = await fetch("/api/process", { method: "POST", body: form });
      const data = await res.json();
      if (!res.ok) throw new Error(data.error || "Processing failed");

      els.afterImg.src = `data:${data.mime_type};base64,${data.image_base64}`;
      state.lastReport = data.report;
      renderReport(data.report);
      els.applyStateBadge.textContent = "APPLIED";
    } catch (err) {
      els.applyStateBadge.textContent = "ERROR";
      showToast(err.message);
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
      ? "Identical"
      : r.comparison.psnr_db != null
        ? `${r.comparison.psnr_db} dB`
        : "Resized";
    els.metricTime.textContent = `${r.total_duration_ms.toFixed(1)} ms`;
    els.metricMeta.textContent = r.metadata_stripped ? "Stripped" : "Kept";
    els.alphaBadge.textContent = r.before.has_alpha
      ? (r.alpha_preserved ? "Alpha preserved" : "Alpha flattened")
      : "Opaque";

    els.reportSummary.innerHTML = `
      <div class="stat-tile">
        <div class="stat-tile-label">Luminance</div>
        <div class="stat-tile-val">${r.before.mean_luminance.toFixed(2)} → ${r.after.mean_luminance.toFixed(2)}</div>
      </div>
      <div class="stat-tile">
        <div class="stat-tile-label">Contrast (SD)</div>
        <div class="stat-tile-val">${r.before.luminance_std.toFixed(2)} → ${r.after.luminance_std.toFixed(2)}</div>
      </div>
      <div class="stat-tile">
        <div class="stat-tile-label">Saturation</div>
        <div class="stat-tile-val">${r.before.mean_saturation.toFixed(2)} → ${r.after.mean_saturation.toFixed(2)}</div>
      </div>
      <div class="stat-tile">
        <div class="stat-tile-label">Steps Applied</div>
        <div class="stat-tile-val">${r.applied_operations.length} · ${r.output_format.toUpperCase()}</div>
      </div>
    `;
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

  async function exportImage() {
    if (!state.sourceBlob) return;
    try {
      const form = new FormData();
      form.append("image", state.sourceBlob, `${state.sourceName}.png`);
      form.append("recipe", JSON.stringify(state.recipe));
      form.append("format", els.exportFormat.value);
      form.append("quality", "92");
      form.append("filename", state.sourceName);

      const res = await fetch("/api/export", { method: "POST", body: form });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        throw new Error(err.error || "Export failed");
      }
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      const ext = els.exportFormat.value === "jpeg" ? "jpg" : els.exportFormat.value;
      const a = document.createElement("a");
      a.href = url;
      a.download = `${state.sourceName}-pixelpatch.${ext}`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      logActivity(`Exported ${a.download} (${formatBytes(blob.size)})`);
      showToast(`Exported ${a.download}`);
    } catch (err) {
      showToast(err.message);
    }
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
