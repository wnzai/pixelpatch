(() => {
  const INSTALL_TABS = {
    unix: {
      cmd: "curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh",
      note: "Detects macOS (arm64/x86_64) or Linux (x86_64), verifies SHA-256, and installs to ~/.local/bin. Prebuilt community binaries are unsigned.",
    },
    windows: {
      cmd: "irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex",
      note: "Downloads x86_64 Windows zip from the latest release, verifies SHA-256, and installs to %LOCALAPPDATA%\\Programs\\PixelPatch\\bin. Unsigned binary; Cargo source fallback also supported.",
    },
    cargo: {
      cmd: "cargo install --git https://github.com/wnzai/pixelpatch --tag v0.2.0",
      note: "Builds natively from audited Rust source (requires Rust 1.85+). Zero C toolchain needed.",
    },
  };

  const FLOW_EXAMPLES = {
    "cn-product": {
      prompt: "清理产品图，提亮，稍微锐化，导出 1200px",
      confidence: "offline_rules · 96%",
      rationale: "Offline rule match: balanced product cleanup (auto-level, lift, contrast, sharpen); lifted exposure for brighter midtones; unsharp-mask sharpening; resized target to 1200x1200 (Contain).",
      cli: 'pixelpatch suggest --prompt "清理产品图，提亮，稍微锐化，导出 1200px"',
      recipe: {
        version: 1,
        strip_metadata: true,
        operations: [
          { op: "resize", width: 1200, height: 1200, fit: "contain" },
          { op: "auto_level", clip_percent: 1.0 },
          { op: "exposure", stops: 0.29 },
          { op: "brightness", delta: 0.02 },
          { op: "contrast", amount: 0.1 },
          { op: "saturation", amount: 0.05 },
          { op: "sharpen", amount: 0.36, radius: 1.1 },
        ],
      },
      ops: [
        "1. resize 1200x1200 (contain · Lanczos3)",
        "2. auto_level (1.0% percentile stretch)",
        "3. exposure (+0.29 EV linear-light) + brightness (+0.02)",
        "4. contrast (+0.10) + saturation (+0.05)",
        "5. sharpen (unsharp mask 0.36, radius 1.1) + strip EXIF",
      ],
    },
    marketplace: {
      prompt: "电商白底方图",
      confidence: "offline_rules · 81%",
      rationale: "Offline rule match: framed 1080x1080 white padded marketplace square without cropping product edges.",
      cli: "pixelpatch apply --input product.png --output square.png --preset marketplace-square",
      recipe: {
        version: 1,
        strip_metadata: true,
        operations: [
          { op: "auto_level", clip_percent: 1.0 },
          { op: "exposure", stops: 0.14 },
          { op: "contrast", amount: 0.1 },
          { op: "sharpen", amount: 0.45, radius: 1.0 },
          { op: "pad_square", size: 1080, padding_percent: 8.0, background: [255, 255, 255, 255] },
        ],
      },
      ops: [
        "1. auto_level (1.0%) + exposure (+0.14 EV)",
        "2. contrast (+0.10) + sharpen (0.45)",
        "3. pad_square (1080×1080 white #FFFFFF, 8% margin)",
        "4. strip EXIF / GPS / PNG text chunks",
      ],
    },
    docscan: {
      prompt: "文档扫描件",
      confidence: "offline_rules · 81%",
      rationale: "Offline rule match: high-legibility monochrome document scan cleanup.",
      cli: "pixelpatch apply --input photo.jpg --output scan.png --preset document-scan",
      recipe: {
        version: 1,
        strip_metadata: true,
        operations: [
          { op: "auto_level", clip_percent: 2.5 },
          { op: "grayscale" },
          { op: "exposure", stops: 0.18 },
          { op: "contrast", amount: 0.36 },
          { op: "sharpen", amount: 0.55, radius: 1.0 },
        ],
      },
      ops: [
        "1. auto_level (2.5% clip to snap paper white)",
        "2. grayscale (Rec. 709 monochrome)",
        "3. exposure (+0.18 EV) + contrast (+0.36)",
        "4. sharpen (0.55) + strip EXIF",
      ],
    },
    avatar: {
      prompt: "social avatar 1:1",
      confidence: "offline_rules · 86%",
      rationale: "Offline rule match: framed 1:1 512px avatar with subtle tonal polish and stripped metadata.",
      cli: 'pixelpatch apply --input photo.png --output avatar.png --preset social-avatar',
      recipe: {
        version: 1,
        strip_metadata: true,
        operations: [
          { op: "center_crop", aspect_w: 1, aspect_h: 1 },
          { op: "resize", width: 512, height: 512, fit: "cover" },
          { op: "auto_level", clip_percent: 0.8 },
          { op: "contrast", amount: 0.08 },
          { op: "sharpen", amount: 0.35, radius: 1.0 },
        ],
      },
      ops: [
        "1. center_crop 1:1 square",
        "2. resize 512x512 (cover · Lanczos3)",
        "3. auto_level (0.8%) + contrast (+0.08)",
        "4. sharpen (0.35) + strip EXIF",
      ],
    },
    "cn-mono": {
      prompt: "黑白高对比，去元数据",
      confidence: "offline_rules · 91%",
      rationale: "Offline rule match: converted to Rec. 709 monochrome; increased tonal contrast; stripped EXIF/GPS/container metadata.",
      cli: 'pixelpatch suggest --prompt "黑白高对比，去元数据"',
      recipe: {
        version: 1,
        strip_metadata: true,
        operations: [
          { op: "grayscale" },
          { op: "contrast", amount: 0.2 },
        ],
      },
      ops: [
        "1. grayscale (Rec. 709 luminance, alpha preserved)",
        "2. contrast (+0.20 around neutral midpoint)",
        "3. clean re-encode with EXIF/GPS stripped",
      ],
    },
  };

  // Theme toggle
  const themeBtn = document.getElementById("themeToggle");
  const themeLabel = document.getElementById("themeLabel");
  const savedTheme = localStorage.getItem("pixelpatch_theme");
  const prefersDark = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches;
  const initialTheme = savedTheme || (prefersDark ? "dark" : "light");

  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme);
    themeLabel.textContent = theme === "dark" ? "Light" : "Dark";
  }
  applyTheme(initialTheme);

  themeBtn.addEventListener("click", () => {
    const next = document.documentElement.getAttribute("data-theme") === "dark" ? "light" : "dark";
    applyTheme(next);
    localStorage.setItem("pixelpatch_theme", next);
  });

  // Install tabs
  const installCmd = document.getElementById("installCmd");
  const installNote = document.getElementById("installNote");
  const copyBtn = document.getElementById("copyInstallBtn");

  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".tab-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      const entry = INSTALL_TABS[btn.dataset.tab];
      installCmd.textContent = entry.cmd;
      installNote.textContent = entry.note;
    });
  });

  copyBtn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(installCmd.textContent);
      copyBtn.textContent = "Copied";
      setTimeout(() => (copyBtn.textContent = "Copy"), 1600);
    } catch {
      copyBtn.textContent = "Copy failed";
    }
  });

  // Interactive recipe flow
  const flowPrompt = document.getElementById("flowPrompt");
  const flowConfidence = document.getElementById("flowConfidence");
  const flowRationale = document.getElementById("flowRationale");
  const flowCli = document.getElementById("flowCli");
  const flowJson = document.getElementById("flowJson");
  const flowOps = document.getElementById("flowOps");

  function renderFlow(key) {
    const ex = FLOW_EXAMPLES[key];
    flowPrompt.textContent = `"${ex.prompt}"`;
    flowConfidence.textContent = ex.confidence;
    flowRationale.textContent = ex.rationale;
    flowCli.textContent = ex.cli;
    flowJson.textContent = JSON.stringify(ex.recipe, null, 2);
    flowOps.innerHTML = "";
    ex.ops.forEach((line) => {
      const li = document.createElement("li");
      li.textContent = line;
      flowOps.appendChild(li);
    });
  }

  document.querySelectorAll(".pill-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".pill-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      renderFlow(btn.dataset.example);
    });
  });

  renderFlow("cn-product");
})();
