(() => {
  const I18N = {
    en: {
      pageTitle: "PixelPatch — Local image repair CLI and browser studio",
      pageDesc:
        "Repair images locally with PixelPatch. Review offline recipes, compress each image to a KB budget (1 KB = 1,024 bytes), export multi-size packs and ZIPs, audit files, and verify batch deliveries offline.",
      skip: "Skip to content",
      "nav.home": " home",
      "shot.local": "LOCALHOST ONLY",
      "pipeline.status": "SUGGESTED · UNAPPLIED",
      "nav.compare": "Before / After",
      "nav.devices": "Studio",
      "nav.pipeline": "Recipes",
      "nav.benchmarks": "Benchmarks",
      "nav.privacy": "Privacy",
      "nav.releases": "Releases",
      "hero.eyebrow": "PURE RUST · LOCAL PIXEL PROCESSING",
      "hero.title": "AI suggests.<br />Rust applies.",
      "hero.lead":
        "Repair product photos, clean up scans and crop to any aspect ratio. Review offline recipes in English or Chinese, compress each image to a KB budget, export complete ZIPs, and verify received batches offline. Pixels are processed on your machine.",
      "hero.upgrade":
        "Upgrading? Rerun the installer, then check <code>pixelpatch doctor</code>. <a id=\"heroUpgradeLink\" href=\"https://github.com/wnzai/pixelpatch/blob/main/README.md#1-install\">Upgrade notes</a>",
      "hero.download": "Download v0.7.0",
      "hero.tryCompare": "Inspect Outputs",
      "hero.docs": "Docs",
      "spec.binaryK": "macOS arm64 local build",
      "spec.binaryD": "CLI + embedded Studio + audit engine",
      "spec.speedK": "1080p · local build",
      "spec.speedD": "marketplace-square · 57.3 MiB RSS",
      "spec.auditK": "Audit · local build",
      "spec.auditD": "3 files · read-only quality checks",
      "spec.privacyK": "External image uploads",
      "spec.privacyD": "Default 127.0.0.1 binding · EXIF auto-rotated & stripped",
      "shot.demo": "Demo",
      "shot.workbench": "Light",
      "shot.dark": "Dark",
      "shot.pack": "Export",
      "compare.kicker": "UNMODIFIED RUST CLI OUTPUTS",
      "compare.title": "Compare the original and processed images",
      "compare.sub":
        "Drag the slider to compare the original with the output of <code>pixelpatch apply --preset &lt;id&gt;</code>. Each preset uses a different sample image.",
      "compare.before": "BEFORE",
      "compare.after": "AFTER · RUST",
      "compare.dims": "Dimensions",
      "compare.size": "Size Delta",
      "compare.time": "Rust time",
      "compare.cliLabel": "CLI command",
      "preset.mktDesc": "1080×1080 white padded catalog square without cropping product edges",
      "preset.cleanDesc": "Auto-level, +0.16 EV lift, crisp micro-contrast & unsharp mask",
      "preset.docDesc": "High-legibility monochrome scan cleanup for dim paper photos",
      "preset.avatarDesc": "1:1 center-crop & Lanczos3 512px resize with tonal polish",
      "devices.kicker": "EMBEDDED LOOPBACK STUDIO",
      "devices.title": "The local studio on desktop and mobile",
      "devices.sub":
        "Run <code>pixelpatch serve</code> and open <code>127.0.0.1:7860</code>. Switch EN/中文 without losing preview or history. Download complete batch or export-pack ZIPs (fixed 64 MiB cap including file names and ZIP headers, separate from per-image KB budgets), filter <strong>Not generated</strong> items, enable opt-in tab drafts with <code>.txt</code> load/save, export recipe IDs, or inspect files with positioned audit JSON and extension-mismatch warnings.",
      "devices.macLight": "macOS Desktop · Light Studio (1440px)",
      "devices.macDark": "macOS Desktop · Obsidian Dark (1440px)",
      "devices.phoneCompare": "390px Mobile · Split Compare & Telemetry",
      "devices.xhsSample": "Running the Xiaohongshu 3:4 <=500 KB prompt in Studio and CLI produces byte-identical 1080×1440 JPEGs (407.4 KB / -66.2% on the 1200×800 product shot; 76,711 bytes on <code>pixelpatch sample</code>).",
      "devices.phoneXhs": "3:4 · 1080×1440 · 407.4 KB (-66.2%)",
      "devices.phoneExport": "390px Mobile · Export Pack & Audit Gate",
      "pipeline.kicker": "TRANSPARENT CONTRACT",
      "pipeline.title": "Review the recipe before applying it",
      "pipeline.sub":
        "Pass text directly to <code>suggest</code> or use <code>--prompt</code>, and add <code>--local-only</code> to ignore <code>PIXELPATCH_AI_*</code> for one call. For <code>apply</code>, <code>batch</code> and <code>export-pack</code>, pass text with <code>--prompt</code>. Xiaohongshu 3:4 defaults to 1080×1440 and Douyin 9:16 to 1080×1920. Explicit dimensions take priority.",
      "pipeline.step1": "01 · OFFLINE INTENT PARSER",
      "pipeline.step2": "02 · SUGGESTION JSON",
      "pipeline.step3": "03 · WHAT THE RECIPE DOES",
      "pipeline.cliLabel": "CLI command",
      "pipeline.guarantee":
        "<code>500k</code>, <code>0.5MB</code> and <code>1.5 MB</code> mean 500, 512 and 1536 KB. If compression and downscaling cannot meet the limit, processing fails.",
      "bench.kicker": "MEASURED PERFORMANCE",
      "bench.title": "1080p processing on Apple Silicon",
      "bench.sub":
        "Local v0.7.0 build with <code>cargo build --release --locked</code> on macOS arm64 (rustc 1.101.0, 6,924,624 bytes). <code>python3 scripts/benchmark.py</code> runs one warmup and takes the median of five runs. The first time includes process startup. Rust time uses <code>total_duration_ms</code>, unavailable for standalone audit. Peak RSS comes from <code>/usr/bin/time -l</code>.",
      "bench.thWorkload": "Workload",
      "bench.thIO": "Input → Output",
      "bench.thSize": "Size Delta",
      "bench.thTime": "Median Wall / Rust Time",
      "bench.thMem": "Peak RSS",
      "bench.ioMkt": "1920×1080 → 1080×1080 white PNG",
      "bench.ioDoc": "1920×1080 → 1920×1080 mono PNG",
      "bench.ioPack": "1920×1080 → 3 sizes + sheet + JSON",
      "bench.wkAudit": "<code>audit</code> (standalone)",
      "bench.ioAudit": "3-file folder → quality JSON",
      "bench.szAudit": "Read-only (no re-encode)",
      "privacy.kicker": "PRIVACY & SECURITY",
      "privacy.title": "Your photos stay on your machine by default",
      "privacy.p1":
        "<strong>No external image uploads:</strong> All decoding, EXIF auto-orientation, pixel transforms, target-KB search, metrics, and encoding run in Rust memory on the machine running PixelPatch. Studio sends images only to the <code>pixelpatch serve</code> process, which listens on <code>127.0.0.1</code> by default. A non-loopback <code>--host</code> sends images to that address.",
      "privacy.p2":
        "<strong>Metadata and animation</strong> — <code>--keep-metadata</code> preserves metadata on unchanged same-format files. Re-encoding strips it and warns when this option is set. Animated inputs yield the first frame with a warning when re-encoded.",
      "privacy.p3":
        "<strong>Optional text-only AI:</strong> Configuring <code>PIXELPATCH_AI_URL</code> sends only your text prompt and optional dimensions to that endpoint, never image bytes, with automatic offline fallback. Use <code>suggest --local-only</code> or Studio's local-rules switch to bypass it.",
      "privacy.p4":
        "<strong>Studio access</strong> — <code>serve --port 0</code> prints the assigned port. Loopback listeners reject external Host headers to prevent DNS rebinding, and API writes from other origins, including other localhost ports, are refused. Binding to a non-loopback address prints a network exposure warning.",
      "privacy.p5":
        "<strong>Offline delivery verification</strong> — <code>batch --include-delivery --audit-report report.json</code> records per-item delivery (<code>written</code>, <code>kept_unverified</code>, <code>verified</code>, <code>not_written</code>), <code>output_relative_path</code>, and encoded <code>sha256</code>. Write the report outside the output folder and send it over a separate trusted channel. Recipients run <code>pixelpatch verify-delivery --report report.json --root ./received</code> with <code>--issues-only</code> or <code>--json</code> (not both), offline and read-only. Entries without a usable path or digest (<code>no_basis</code>) cannot pass. Studio ZIPs carry no delivery report. By default only listed files are checked. Add <code>--reject-extra</code> to flag unlisted files, including attachments. Symlinks and path traversal are rejected. A byte match does not prove quality, recipe, or origin (<code>kept_unverified</code> may predate the recipe).",
      "scope.kicker": "HONEST SCOPE & LIMITATIONS",
      "scope.title": "Clear boundaries, no hype",
      "scope.s1":
        "<strong>Unsupported edits</strong> — <code>suggest</code> returns <code>unsupported_hints</code> for review. Executing a wholly unsupported request such as <code>证件照换蓝底</code> fails.",
      "scope.s2":
        "<strong>Kept outputs &amp; pre-publication guards</strong> — Ordinary resume keeps existing outputs unchanged without comparing them to the current recipe (<code>kept_unverified</code>); a passing audit does not prove kept files match. Use <code>batch --verify-existing</code> to recompute and compare bytes before publishing, <code>--issues-only</code> to focus terminal output on findings, <code>--fail-on-incomplete-publish</code> to stop on partial-publication markers, and <code>--gate-before-publish</code> with <code>--fail-on warn|fail</code> on <code>batch</code> or <code>export-pack</code> to withhold outputs before commit. Format/extension mismatches, hard-link conflicts, and nested recursive output directories are rejected. WebP export is lossless.",
      "scope.s3":
        "<strong>Unsigned community binaries:</strong> Prebuilt macOS/Windows/Linux release artifacts are currently unsigned and verified by SHA-256; you can also build locally with <code>cargo install</code>.",
      "scope.figCap":
        "Real Studio response to <code>证件照换蓝底</code>: explicit <code>unsupported_hints</code> notice, disabled Apply button, untouched pixels.",
      "stars.kicker": "OPEN SOURCE MOMENTUM",
      "stars.title": "Star History",
      "stars.cta": "Star on GitHub",
      "eco.kicker": "RELATED PROJECTS",
      "eco.title": "Built in the same spirit",
      "eco.skyphone":
        "Single-binary Rust CLI & app to control Android by voice over WebRTC with ChatGPT Skydive.",
      "eco.mu":
        "Hands 40 kinds of yes/no coding-agent decisions to a small model for fewer wasted tokens.",
      "eco.magpie":
        "Ultra-light Rust bidirectional OpenAI ↔ Anthropic local gateway with per-task budgets & loop guard.",
      "eco.unrattle":
        "Transpile Anthropic's Rattle (.rt) into standard Rust Cargo projects in browser WASM or offline CLI.",
      "footer.license": "<strong>PixelPatch</strong> · Dual-licensed under MIT OR Apache-2.0",
      "footer.contributing": "Contributing",
    },
    zh: {
      pageTitle: "PixelPatch — 本地图像修复 CLI 与浏览器工作台",
      pageDesc:
        "本地优先的确定性 Rust 图像修复 CLI 与本机回环浏览器工作台：中英文离线配方建议、--target-kb 单图体积预算（1 KB = 1024 字节）、EXIF 自动旋正剥离、多尺寸导出包与完整 ZIP、交付质量门禁与离线收件核验。",
      skip: "跳到正文",
      "nav.home": " 首页",
      "shot.local": "仅限本机",
      "pipeline.status": "建议尚未应用",
      "nav.compare": "前后对比",
      "nav.devices": "工作台",
      "nav.pipeline": "配方引擎",
      "nav.benchmarks": "实测性能",
      "nav.privacy": "隐私边界",
      "nav.releases": "版本下载",
      "hero.eyebrow": "纯 Rust · 像素本机处理",
      "hero.title": "AI 给配方，<br />Rust 做像素。",
      "hero.lead":
        "修复商品图、增强文档扫描件、按比例裁切。离线审阅中英文配方，按 KB 预算压缩单张图片，导出完整 ZIP，并可离线核验收到的交付文件。像素在本机处理。",
      "hero.upgrade":
        "升级：重新运行安装命令后用 <code>pixelpatch doctor</code> 核对。<a id=\"heroUpgradeLink\" href=\"https://github.com/wnzai/pixelpatch/blob/main/README.zh-CN.md#1-安装\">升级说明</a>",
      "hero.download": "下载 v0.7.0",
      "hero.tryCompare": "查看前后对比",
      "hero.docs": "中文文档",
      "spec.binaryK": "macOS arm64 本地构建",
      "spec.binaryD": "内嵌 CLI + Web 工作台 + 质检引擎",
      "spec.speedK": "1080p · 本地构建",
      "spec.speedD": "电商白底方图中位数 · 峰值 57.3 MiB",
      "spec.auditK": "审计 · 本地构建",
      "spec.auditD": "3 个文件 · 只读质量检查",
      "spec.privacyK": "外网像素上传",
      "spec.privacyD": "默认绑定 127.0.0.1 · EXIF 自动旋正并剥离",
      "shot.demo": "演示",
      "shot.workbench": "亮色",
      "shot.dark": "暗色",
      "shot.pack": "导出",
      "compare.kicker": "纯 RUST CLI 原始输出 · 零 P 图",
      "compare.title": "对比处理前后的图片",
      "compare.sub":
        "每个预设使用不同的样图。拖动滑块，对比原图和 <code>pixelpatch apply --preset &lt;id&gt;</code> 的输出。",
      "compare.before": "处理前",
      "compare.after": "处理后 · RUST",
      "compare.dims": "尺寸变化",
      "compare.size": "体积变化",
      "compare.time": "Rust 耗时",
      "compare.cliLabel": "复现 CLI 命令",
      "preset.mktDesc": "1080×1080 白底方图，保留商品边缘",
      "preset.cleanDesc": "自动色阶、+0.16 EV 提亮、微对比与锐化清理",
      "preset.docDesc": "暗淡纸质文档/发票高对比黑白扫描增强",
      "preset.avatarDesc": "1:1 居中裁切 + Lanczos3 512px 缩放与色调优化",
      "devices.kicker": "内嵌本机回环工作台",
      "devices.title": "桌面端精密掌控，移动端顺畅可用",
      "devices.sub":
        "执行 <code>pixelpatch serve</code> 并打开 <code>127.0.0.1:7860</code>。切换中英文保留预览和历史。支持下载完整批次/套图 ZIP（固定上限 64 MiB，计入文件名与 ZIP 头部，与单张图片的 KB 预算无关）、筛选<strong>未生成</strong>项、可选开启标签页草稿并读写 <code>.txt</code>、导出带标识的配方，以及独立审计含原序号 JSON 和后缀不符提示。",
      "devices.macLight": "macOS 桌面端 · 亮色工作台 (1440px)",
      "devices.macDark": "macOS 桌面端 · 黑曜石暗色 (1440px)",
      "devices.phoneCompare": "390px 移动端 · 分屏对比与遥测",
      "devices.xhsSample": "在工作台和 CLI 中执行小红书 3:4 ≤500 KB 提示会生成逐字节一致的 1080×1440 JPEG（1200×800 商品样图压至 407.4 KB / -66.2%，<code>pixelpatch sample</code> 样图为 76,711 字节）。",
      "devices.phoneXhs": "小红书 3:4 · 1080×1440 · 407.4 KB (-66.2%)",
      "devices.phoneExport": "390px 移动端 · 导出包与质量门禁",
      "pipeline.kicker": "透明可控的配方协议",
      "pipeline.title": "改任何一个像素前，先看清完整配方",
      "pipeline.sub":
        "<code>suggest</code> 支持直接输入文字或使用 <code>--prompt</code>，加 <code>--local-only</code> 可单次忽略 <code>PIXELPATCH_AI_*</code> 配置。<code>apply</code>、<code>batch</code> 和 <code>export-pack</code> 用 <code>--prompt</code> 传入文字。小红书 3:4 默认 1080×1440，抖音 9:16 默认 1080×1920，显式尺寸优先。",
      "pipeline.step1": "01 · 离线意图解析",
      "pipeline.step2": "02 · 建议 JSON",
      "pipeline.step3": "03 · 配方操作",
      "pipeline.cliLabel": "对应 CLI 命令",
      "pipeline.guarantee":
        "<code>500k</code>、<code>0.5MB</code> 和 <code>1.5 MB</code> 分别表示 500、512 和 1536 KB。压缩和缩小图片后仍无法满足上限时，处理会报错。",
      "bench.kicker": "实测性能与内存",
      "bench.title": "Apple Silicon 上的 1080p 图像处理",
      "bench.sub":
        "在 macOS arm64 上用 <code>cargo build --release --locked</code> 本地编译 v0.7.0（rustc 1.101.0，6,924,624 字节）。<code>python3 scripts/benchmark.py</code> 预热一次，实测五次取中位数。总耗时包含进程启动，Rust 耗时取自 <code>total_duration_ms</code>，独立审计无此字段。峰值内存取自 <code>/usr/bin/time -l</code>。",
      "bench.thWorkload": "测试负载",
      "bench.thIO": "输入 → 输出",
      "bench.thSize": "体积变化",
      "bench.thTime": "总耗时 / Rust 耗时中位数",
      "bench.thMem": "峰值内存 (RSS)",
      "bench.ioMkt": "1920×1080 → 1080×1080 白底方图 PNG",
      "bench.ioDoc": "1920×1080 → 1920×1080 黑白扫描 PNG",
      "bench.ioPack": "1920×1080 → 3 规格 + 联系表 + 审计 JSON",
      "bench.wkAudit": "<code>audit</code>（独立只读审计）",
      "bench.ioAudit": "3 图目录 → 质量报告 JSON",
      "bench.szAudit": "只读扫描（不重编码）",
      "privacy.kicker": "隐私与安全边界",
      "privacy.title": "照片默认留在本机",
      "privacy.p1":
        "<strong>图片不上传外部服务：</strong>解码、EXIF 自动旋正、像素运算、目标体积压缩与编码均在运行 PixelPatch 的机器的 Rust 内存中完成。工作台只把图片发给 <code>pixelpatch serve</code> 进程，它默认监听 <code>127.0.0.1</code>；用 <code>--host</code> 绑定非回环地址时，图片会发到该地址。",
      "privacy.p2":
        "<strong>元数据与动图</strong> — <code>--keep-metadata</code> 仅在同格式原样透传时保留元数据。重新编码会剥离元数据，使用该参数时会警告。动图重新编码只处理首帧并提示。",
      "privacy.p3":
        "<strong>可选纯文本 AI 端点：</strong>配置 <code>PIXELPATCH_AI_URL</code> 时仅向该端点发送文本意图和可选宽高，不传输图片字节，失败自动回退离线规则。可用 <code>suggest --local-only</code> 或工作台本地规则开关单次跳过。",
      "privacy.p4":
        "<strong>工作台访问</strong> — <code>serve --port 0</code> 打印实际端口。回环监听拒绝外部 Host，防止 DNS 重绑定；来自其他来源（包括本机其他端口）的 API 写请求会被拒绝。显式绑定非回环地址会提示网络可达。",
      "privacy.p5":
        "<strong>离线收件核验</strong> — 发送方使用 <code>batch --include-delivery --audit-report report.json</code> 记录每项交付状态（<code>written</code>、<code>kept_unverified</code>、<code>verified</code>、<code>not_written</code>）、<code>output_relative_path</code> 与编码后 <code>sha256</code>。报告写到输出目录之外，通过另一条可信渠道发送。接收方离线只读运行 <code>pixelpatch verify-delivery --report report.json --root ./received</code>，可加 <code>--issues-only</code> 或 <code>--json</code>（二者互斥）。缺少可用路径或摘要的条目（<code>no_basis</code>）不能通过。工作台 ZIP 不含交付报告。默认仅核对报告列出的文件，加上 <code>--reject-extra</code> 会检查清单外文件，包括附件。核验会拒绝软链与路径穿越；字节一致不代表质量达标、符合当前配方或来源可信（<code>kept_unverified</code> 可能是更早版本的旧件）。",
      "scope.kicker": "清晰的能力边界",
      "scope.title": "不吹牛，诚实说明范围",
      "scope.s1":
        "<strong>不支持的编辑</strong> — <code>suggest</code> 返回 <code>unsupported_hints</code> 供审阅。执行完全不支持的需求（如 <code>证件照换蓝底</code>）会报错。",
      "scope.s2":
        "<strong>旧件与发布前保护</strong> — 普通续跑保留已有旧件且不与当前配方比对（<code>kept_unverified</code>），审计通过不代表旧件匹配当前配方。用 <code>batch --verify-existing</code> 逐字节核验后再发布，用 <code>--issues-only</code> 在终端聚焦异常项，用 <code>--fail-on-incomplete-publish</code> 在检测到未完成发布标记时停止暂存，或在 <code>batch</code> / <code>export-pack</code> 启用 <code>--gate-before-publish</code> 与 <code>--fail-on warn|fail</code> 在发布前整批拦截。格式与后缀不符、硬链接冲突及递归嵌套输出目录都会报错。WebP 输出为无损编码。",
      "scope.s3":
        "<strong>社区未签名构建：</strong>预编译发布包目前未做代码签名，可通过 SHA-256 校验或使用 <code>cargo install</code> 本地自编译。",
      "scope.figCap":
        "输入 <code>证件照换蓝底</code> 的工作台实拍：明确输出 <code>unsupported_hints</code>，按钮置灰，原图零改动。",
      "stars.kicker": "开源社区增长",
      "stars.title": "Star History",
      "stars.cta": "去 GitHub 点 Star",
      "eco.kicker": "相关项目推荐",
      "eco.title": "同样克制、本地优先的生态工具",
      "eco.skyphone":
        "单二进制 Rust CLI 与桌面/Android 应用，通过 WebRTC + ChatGPT Skydive 语音控制手机。",
      "eco.mu":
        "把编程 Agent 的 40 类是非决策交给轻量小模型，显著减少 Token 浪费与无效审批打断。",
      "eco.magpie":
        "超轻量 Rust 本地双向 OpenAI ↔ Anthropic 网关，支持单任务预算、死循环熔断与桌面托盘。",
      "eco.unrattle":
        "将 Anthropic Rattle（.rt）转译为标准 Rust Cargo 工程，支持浏览器 WASM 与离线 CLI。",
      "footer.license": "<strong>PixelPatch</strong> · 采用 MIT OR Apache-2.0 双开源协议",
      "footer.contributing": "参与贡献",
    },
  };

  const INSTALL_TABS = {
    unix: {
      cmd: "curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh",
      note: {
        en: "Detects macOS (arm64/x86_64) or Linux (x86_64), verifies SHA-256, and installs to ~/.local/bin. Prebuilt community binaries are unsigned.",
        zh: "自动识别 macOS (arm64/x86_64) 或 Linux (x86_64)，校验 SHA-256 并安装到 ~/.local/bin（社区未签名构建）。",
      },
    },
    windows: {
      cmd: "irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex",
      note: {
        en: "Downloads x86_64 Windows zip from the latest release, verifies SHA-256, and installs to %LOCALAPPDATA%\\Programs\\PixelPatch\\bin.",
        zh: "从最新 Release 下载 Windows x86_64 压缩包，校验 SHA-256 并安装到 %LOCALAPPDATA%\\Programs\\PixelPatch\\bin。",
      },
    },
    cargo: {
      cmd: "cargo install --git https://github.com/wnzai/pixelpatch --tag v0.7.0 --locked",
      note: {
        en: "Builds the tagged release from source (requires Rust 1.88+). No C toolchain needed.",
        zh: "从指定发布标签编译（需 Rust 1.88+），无需 C 工具链。",
      },
    },
  };

  const HERO_SHOTS = {
    demo: {
      src: "assets/studio-demo.webp",
      srcDark: "assets/studio-demo-dark.webp",
      width: 1120,
      height: 690,
      altZh: "粘贴图片，输入中文意图，审阅白底方图配方并应用、对比和导出",
      alt: "Real PixelPatch v0.7.0 studio workflow recording: paste image via Cmd+V, type Chinese intent, review no-crop suggestion, apply in Rust, and export",
      caption: {
        en: 'Real recording of <code>pixelpatch serve</code> (v0.7.0): paste via <code>⌘V</code> → type <code>去灰提亮，做成电商白底方图</code> (no-crop <code>pad_square</code>) → review <code>SUGGESTED · UNAPPLIED</code> → apply in Rust → scrub split → export.',
        zh: '<code>pixelpatch serve</code>（v0.7.0）真实操作录屏：<code>⌘V</code> 剪贴板粘贴 → 输入 <code>去灰提亮，做成电商白底方图</code>（纯 <code>pad_square</code> 不裁切）→ 审阅建议 → 纯 Rust 应用 → 分屏对比 → 导出。',
      },
    },
    workbench: {
      src: "assets/studio-screenshot.png",
      width: 1440,
      height: 900,
      altZh: "亮色工作台中的分屏对比、配方建议和撤销历史",
      alt: "PixelPatch v0.7.0 light local browser studio showing before/after split comparison, offline suggestion review, and undo/redo history",
      caption: {
        en: 'Real 1440px light capture of <code>pixelpatch serve</code>: before/after split compare, offline EN/中文 suggestion review, Undo/Redo history, and live JSON recipe.',
        zh: '<code>pixelpatch serve</code> 1440px 亮色实拍：前后分屏对比、离线中英文配方审阅、非破坏撤销重做历史与实时 JSON 配方。',
      },
    },
    dark: {
      src: "assets/mac-studio-dark.png",
      width: 1536,
      height: 1020,
      altZh: "暗色工作台的分屏对比和配方历史",
      alt: "PixelPatch v0.7.0 obsidian dark local browser studio inside a macOS window frame",
      caption: {
        en: 'Obsidian dark mode (<code>#0B0B0E</code>) capture of <code>pixelpatch serve</code> with crisp silver-white typography and identical Rust telemetry.',
        zh: '黑曜石暗色模式（<code>#0B0B0E</code>）实拍，银白高对比排版与实时 Rust 像素遥测。',
      },
    },
    pack: {
      src: "assets/studio-batch-screenshot.png",
      width: 1440,
      height: 900,
      altZh: "多尺寸导出、质量审计和联系表",
      alt: "PixelPatch v0.7.0 Export Pack and Quality Audit view showing 3 e-commerce deliverables, PASS/WARN quality gates, and pure-Rust contact sheet",
      caption: {
        en: '<strong>Export Pack &amp; Audit</strong>: one recipe rendered into 3 <code>ecommerce-pack</code> sizes with live <code>PASS</code>/<code>WARN</code> quality gates, complete ZIP export, Audit JSON, and a pure-Rust contact sheet.',
        zh: '<strong>导出包与质量审计</strong>：单图一键生成 3 规格 <code>ecommerce-pack</code>、实时 <code>PASS</code>/<code>WARN</code> 门禁卡片、完整套图 ZIP、Audit JSON 与纯 Rust 联系表。',
      },
    },
  };

  const COMPARE_PRESETS = {
    "marketplace-square": {
      before: "assets/compare/marketplace-square-before.png",
      after: "assets/compare/marketplace-square-after.png",
      beforeW: 1200,
      beforeH: 800,
      afterW: 1080,
      afterH: 1080,
      dims: "1200×800 → 1080×1080",
      size: "1187.3 KB → 1107.4 KB (-6.7%)",
      time: "62.4 ms",
      cli: "pixelpatch apply -i photo.png -o out.png --preset marketplace-square",
    },
    "clean-product": {
      before: "assets/compare/clean-product-before.png",
      after: "assets/compare/clean-product-after.png",
      beforeW: 1200,
      beforeH: 800,
      afterW: 1200,
      afterH: 800,
      dims: "1200×800",
      size: "1203.8 KB → 2376.3 KB (+97.4%)",
      time: "57.7 ms",
      cli: "pixelpatch apply -i photo.png -o out.png --preset clean-product",
    },
    "document-scan": {
      before: "assets/compare/document-scan-before.png",
      after: "assets/compare/document-scan-after.png",
      beforeW: 1200,
      beforeH: 800,
      afterW: 1200,
      afterH: 800,
      dims: "1200×800",
      size: "571.6 KB → 705.2 KB (+23.4%)",
      time: "52.6 ms",
      cli: "pixelpatch apply -i photo.png -o out.png --preset document-scan",
    },
    "social-avatar": {
      before: "assets/compare/social-avatar-before.png",
      after: "assets/compare/social-avatar-after.png",
      beforeW: 1200,
      beforeH: 800,
      afterW: 512,
      afterH: 512,
      dims: "1200×800 → 512×512",
      size: "1180.9 KB → 566.7 KB (-52.0%)",
      time: "21.0 ms",
      cli: "pixelpatch apply -i photo.png -o out.png --preset social-avatar",
    },
  };

  // Captured from the release binary (`pixelpatch suggest --prompt "..." --json`)
  const FLOW_EXAMPLES = {
    marketplace: {
      prompt: "去灰提亮，做成电商白底方图",
      confidence: 0.91,
      intents: ["marketplace_square", "dehaze", "brighten"],
      rationale: "Offline rule match: framed 1080x1080 white padded marketplace square without cropping edges; removed haziness via auto-level, midtone contrast, and micro-clarity; lifted exposure for brighter midtones.",
      rationaleZh: "去灰提亮，调整中间调对比度和清晰度，并添加白边生成 1080×1080 电商方图，保留原图边缘。",
      operations: [
        {op: "auto_level", clip_percent: 1.2},
        {op: "exposure", stops: 0.45},
        {op: "brightness", delta: 0.03},
        {op: "contrast", amount: 0.18},
        {op: "saturation", amount: 0.08},
        {op: "sharpen", amount: 0.45, radius: 1.0},
        {op: "pad_square", size: 1080, padding_percent: 8.0, background: [255, 255, 255, 255]},
      ],
      ops: {
        en: [
          "1. auto_level (1.2%) + exposure (+0.45 EV) + brightness (+0.03)",
          "2. contrast (+0.18) + saturation (+0.08) + sharpen (0.45)",
          "3. pad_square (1080×1080 white #FFFFFF, 8% margin — no edge crop)",
          "4. EXIF auto-orient on decode + strip metadata on export",
        ],
        zh: [
          "1. auto_level (1.2%) + 曝光 (+0.45 EV) + 亮度 (+0.03)",
          "2. 对比度 (+0.18) + 饱和度 (+0.08) + 锐化 (0.45)",
          "3. pad_square（1080×1080 纯白 #FFFFFF，8% 留白不裁切边缘）",
          "4. 解码自动 EXIF 旋正，导出默认剥离元数据",
        ],
      },
    },
    xhs: {
      prompt: "小红书封面 3:4，压到 500KB 以内",
      confidence: 0.86,
      intents: ["crop_3_4", "target_size_kb"],
      rationale: "Offline rule match: center-cropped to 3:4; sized to standard 1080x1440 cover; configured target file size budget <= 500 KB (JPEG).",
      rationaleZh: "居中裁切为 3:4，调整至 1080×1440，建议输出不超过 500 KB 的 JPEG。",
      extra: { suggested_target_kb: 500, suggested_format: "jpeg" },
      operations: [
        {op: "center_crop", aspect_w: 3, aspect_h: 4},
        {op: "resize", width: 1080, height: 1440, fit: "cover"},
      ],
      ops: {
        en: [
          "1. center_crop 3:4 · resize 1080×1440 (cover)",
          "2. JPEG quality search to meet the 500 KB limit",
          "3. fallback proportional downscale if needed to hit budget",
          "4. strip EXIF / GPS / PNG text chunks",
        ],
        zh: [
          "1. center_crop 3:4 居中裁切 · resize 1080×1440",
          "2. 纯 Rust JPEG 质量二分搜索，目标不超过 500 KB",
          "3. 仅当质量不足以达标时按比例缩小",
          "4. 自动剥离 EXIF / GPS / PNG 文本元数据块",
        ],
      },
    },
    "cn-product": {
      prompt: "清理产品图，提亮，稍微锐化，导出 1200px",
      confidence: 0.96,
      intents: ["clean_product_photo", "brighten", "sharpen", "resize"],
      rationale: "Offline rule match: applied balanced product cleanup (auto-level, lift, contrast, sharpen); lifted exposure for brighter midtones; added unsharp-mask edge sharpening; resized target to 1200x1200 (Contain).",
      rationaleZh: "调整色阶、曝光、对比度和锐度，将图像等比缩放至 1200×1200 范围内。",
      operations: [
        {op: "resize", width: 1200, height: 1200, fit: "contain"},
        {op: "auto_level", clip_percent: 1.0},
        {op: "exposure", stops: 0.29},
        {op: "brightness", delta: 0.02},
        {op: "contrast", amount: 0.1},
        {op: "saturation", amount: 0.05},
        {op: "sharpen", amount: 0.36, radius: 1.1},
      ],
      ops: {
        en: [
          "1. resize 1200x1200 (contain · Lanczos3)",
          "2. auto_level (1.0% percentile stretch)",
          "3. exposure (+0.29 EV linear-light) + brightness (+0.02)",
          "4. contrast (+0.10) + saturation (+0.05) + sharpen (0.36)",
        ],
        zh: [
          "1. resize 1200×1200（contain · Lanczos3 缩放）",
          "2. auto_level（1.0% 百分位色阶拉伸）",
          "3. 曝光 (+0.29 EV 线性光) + 亮度 (+0.02)",
          "4. 对比度 (+0.10) + 饱和度 (+0.05) + 锐化 (0.36)",
        ],
      },
    },
    unsupported: {
      prompt: "证件照换蓝底",
      confidence: 0.2,
      intents: [],
      rationale: "当前需求包含暂不支持的能力或冲突指令，未生成像素修改。",
      rationaleZh: "暂不支持人像抠图或更换证件照底色。可尝试白底留白方图、比例裁切或亮度和白平衡调整。",
      extra: { unsupported_hints: ["暂不支持 AI 抠图或更换证件照底色：PixelPatch 为纯本地确定性像素引擎，不含 AI 人像分割模型。支持白底留白方图（电商白底方图）、比例裁切（如 3:4 / 1:1）及亮度/白平衡调整。"] },
      operations: [],
      ops: {
        en: [
          "1. Returns explicit unsupported_hints instead of fabricating edits",
          "2. Studio disables Apply button and leaves pixels 100% untouched",
          "3. Suggests real supported workflows (pad_square, 3:4 / 1:1 crop, tone)",
        ],
        zh: [
          "1. 显式返回 unsupported_hints，绝不伪造不支持的修图",
          "2. 工作台禁用应用按钮，原图像素 100% 保持不动",
          "3. 明确指引可用能力（白底留白方图、3:4/1:1 裁切、影调修复）",
        ],
      },
    },
  };

  // State
  const params = new URLSearchParams(window.location.search);
  let activeInstallTab = "unix";
  let activeHeroShot = "demo";
  let activeFlowKey = "marketplace";
  let activeLang = "en";

  function savePreference(key, value) {
    try {
      localStorage.setItem(key, value);
    } catch {
      // The URL still preserves the preference when storage is blocked.
    }
  }

  const paramLang = params.get("lang");
  let savedLang, savedTheme;
  try {
    savedLang = localStorage.getItem("pixelpatch_lang");
    savedTheme = localStorage.getItem("pixelpatch_theme");
  } catch {
    // Use the query string or browser defaults.
  }
  if (paramLang === "zh" || paramLang === "en") {
    activeLang = paramLang;
  } else if (savedLang === "zh" || savedLang === "en") {
    activeLang = savedLang;
  } else if ((navigator.language || "").toLowerCase().startsWith("zh")) {
    activeLang = "zh";
  }

  // DOM Elements
  const langBtn = document.getElementById("langToggle");
  const langLabel = document.getElementById("langLabel");
  const themeBtn = document.getElementById("themeToggle");
  const themeLabel = document.getElementById("themeLabel");
  const themeIcon = document.getElementById("themeIcon");
  const menuBtn = document.getElementById("menuToggle");
  const menuIcon = document.getElementById("menuIcon");
  const mobileDrawer = document.getElementById("mobileDrawer");
  const starHistoryImg = document.getElementById("starHistoryImg");
  const heroDocsLink = document.getElementById("heroDocsLink");
  const footerReadmeLink = document.getElementById("footerReadmeLink");

  const heroShotImg = document.getElementById("heroShotImg");
  const heroShotCaption = document.getElementById("heroShotCaption");
  const installCmd = document.getElementById("installCmd");
  const installNote = document.getElementById("installNote");
  const copyBtn = document.getElementById("copyInstallBtn");

  const compareStage = document.getElementById("compareStage");
  const compareBeforeImg = document.getElementById("compareBeforeImg");
  const compareAfterImg = document.getElementById("compareAfterImg");
  const compareBeforeWrap = document.getElementById("compareBeforeWrap");
  const compareDivider = document.getElementById("compareDivider");
  const compareRange = document.getElementById("compareRange");
  const compareDims = document.getElementById("compareDims");
  const compareSize = document.getElementById("compareSize");
  const compareTime = document.getElementById("compareTime");
  const compareCli = document.getElementById("compareCli");

  const flowPrompt = document.getElementById("flowPrompt");
  const flowConfidence = document.getElementById("flowConfidence");
  const flowRationale = document.getElementById("flowRationale");
  const flowCli = document.getElementById("flowCli");
  const flowJson = document.getElementById("flowJson");
  const flowOps = document.getElementById("flowOps");

  // Theme handling
  const paramTheme = params.get("theme");
  const prefersDark = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches;
  const initialTheme =
    paramTheme === "dark" || paramTheme === "light"
      ? paramTheme
      : savedTheme === "light" || savedTheme === "dark" ? savedTheme : (prefersDark ? "dark" : "light");

  function syncThemeControls(theme) {
    const isDark = theme === "dark";
    if (activeLang === "zh") {
      const label = isDark ? "亮色" : "暗色";
      themeLabel.textContent = label;
      themeBtn.setAttribute("aria-label", `${label}主题切换`);
      themeBtn.title = isDark ? "切换到亮色模式" : "切换到黑曜石暗色模式";
    } else {
      const label = isDark ? "Light" : "Dark";
      themeLabel.textContent = label;
      themeBtn.setAttribute("aria-label", `${label} mode`);
      themeBtn.title = isDark ? "Switch to light mode" : "Switch to obsidian dark mode";
    }
  }

  function renderHeroShot(key) {
    const shot = HERO_SHOTS[key];
    if (!shot) return;
    activeHeroShot = key;
    const isDark = document.documentElement.getAttribute("data-theme") === "dark";
    const resolvedSrc = isDark && shot.srcDark ? shot.srcDark : shot.src;
    if (heroShotImg.getAttribute("src") !== resolvedSrc) {
      heroShotImg.src = resolvedSrc;
    }
    heroShotImg.width = shot.width;
    heroShotImg.height = shot.height;
    heroShotImg.alt = activeLang === "zh" ? shot.altZh : shot.alt;
    heroShotCaption.innerHTML = shot.caption[activeLang];
  }

  function applyTheme(theme) {
    const isDark = theme === "dark";
    document.documentElement.setAttribute("data-theme", theme);
    syncThemeControls(theme);
    themeBtn.setAttribute("aria-pressed", isDark ? "true" : "false");
    themeIcon.innerHTML = isDark
      ? '<circle cx="8" cy="8" r="3" stroke="currentColor" stroke-width="1.4" /><path d="M8 1.75V3.1M8 12.9V14.25M1.75 8H3.1M12.9 8H14.25M3.6 3.6L4.55 4.55M11.45 11.45L12.4 12.4M12.4 3.6L11.45 4.55M4.55 11.45L3.6 12.4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />'
      : '<path d="M13.3 9.7A5.6 5.6 0 0 1 6.3 2.7a5.7 5.7 0 1 0 7 7Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />';
    const chartUrl = isDark
      ? "https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date&theme=dark"
      : "https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date";
    if (starHistoryImg.src !== chartUrl) starHistoryImg.src = chartUrl;
    starHistoryImg.closest("a").href = chartUrl;
    renderHeroShot(activeHeroShot);
  }

  // Mobile drawer handling
  function setDrawerOpen(open) {
    mobileDrawer.hidden = !open;
    menuBtn.setAttribute("aria-expanded", open ? "true" : "false");
    menuBtn.setAttribute(
      "aria-label",
      open
        ? activeLang === "zh" ? "关闭导航菜单" : "Close navigation menu"
        : activeLang === "zh" ? "打开导航菜单" : "Open navigation menu"
    );
    menuIcon.innerHTML = open
      ? '<path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />'
      : '<path d="M2.5 4.25h11M2.5 8h11M2.5 11.75h11" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />';
  }

  menuBtn.addEventListener("click", () => {
    setDrawerOpen(mobileDrawer.hidden);
  });

  mobileDrawer.querySelectorAll("a").forEach((link) => {
    link.addEventListener("click", () => setDrawerOpen(false));
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !mobileDrawer.hidden) {
      setDrawerOpen(false);
      menuBtn.focus();
    }
  });

  window.addEventListener("resize", () => {
    if (window.innerWidth > 960 && !mobileDrawer.hidden) {
      setDrawerOpen(false);
    }
  });

  document.addEventListener("focusin", (event) => {
    if (!mobileDrawer.hidden && !event.target.closest(".nav")) setDrawerOpen(false);
  });
  document.addEventListener("click", (event) => {
    // The menu icon is replaced during the click, so use the original event path.
    if (!mobileDrawer.hidden && !event.composedPath().includes(menuBtn.closest(".nav"))) {
      setDrawerOpen(false);
    }
  });

  // Language switching (persisted in localStorage)
  function applyLang(lang) {
    activeLang = lang === "zh" ? "zh" : "en";
    const dict = I18N[activeLang];

    document.documentElement.lang = activeLang === "zh" ? "zh-CN" : "en";
    document.title = dict.pageTitle;
    const isZh = activeLang === "zh";
    const canonical = document.querySelector('link[rel="canonical"]');
    canonical.href = "https://wnzai.github.io/pixelpatch/" + (isZh ? "?lang=zh" : "");
    for (const [selector, content] of [
      ['meta[name="description"]', dict.pageDesc],
      ['meta[property="og:title"]', dict.pageTitle],
      ['meta[name="twitter:title"]', dict.pageTitle],
      ['meta[property="og:description"]', dict.pageDesc],
      ['meta[name="twitter:description"]', dict.pageDesc],
      ['meta[property="og:url"]', canonical.href],
      ['meta[property="og:locale"]', isZh ? "zh_CN" : "en_US"],
      ['meta[property="og:locale:alternate"]', isZh ? "en_US" : "zh_CN"],
    ]) {
      document.querySelector(selector).content = content;
    }
    langLabel.lang = isZh ? "en" : "zh-CN";
    langBtn.title = isZh ? "Switch to English" : "切换至简体中文";
    document.querySelector(".nav-links").setAttribute("aria-label", isZh ? "主导航" : "Primary navigation");
    mobileDrawer.setAttribute("aria-label", isZh ? "移动端导航" : "Mobile navigation");
    compareRange.setAttribute("aria-label", isZh ? "处理前后对比" : "Compare before and after");
    document.querySelector(".install-tabs").setAttribute("aria-label", isZh ? "安装平台" : "Installation platform");
    document.querySelector(".shot-tabs").setAttribute("aria-label", isZh ? "工作台展示" : "Studio showcase views");
    document.querySelector(".compare-preset-list").setAttribute("aria-label", isZh ? "预设对比" : "Built-in preset comparisons");
    document.querySelector(".intent-pills").setAttribute("aria-label", isZh ? "修图意图示例" : "Sample repair intents");

    const nextLangText = activeLang === "zh" ? "EN" : "中文";
    langLabel.textContent = nextLangText;
    langBtn.setAttribute(
      "aria-label",
      activeLang === "zh" ? "EN — Switch to English" : "中文 — 切换至简体中文"
    );

    copyBtn.textContent = activeLang === "zh" ? "复制" : "Copy";
    copyBtn.setAttribute("aria-label", activeLang === "zh" ? "复制安装命令" : "Copy install command");

    heroDocsLink.href =
      activeLang === "zh"
        ? "https://github.com/wnzai/pixelpatch/blob/main/README.zh-CN.md"
        : "https://github.com/wnzai/pixelpatch/blob/main/README.md";

    footerReadmeLink.href =
      activeLang === "zh"
        ? "https://github.com/wnzai/pixelpatch/blob/main/README.md"
        : "https://github.com/wnzai/pixelpatch/blob/main/README.zh-CN.md";
    footerReadmeLink.textContent = activeLang === "zh" ? "English README" : "中文 README";

    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n");
      if (dict[key] !== undefined) {
        el.innerHTML = dict[key];
      }
    });

    const installEntry = INSTALL_TABS[activeInstallTab];
    showInstallCommand(installEntry.cmd);
    installNote.textContent = installEntry.note[activeLang];

    renderHeroShot(activeHeroShot);

    syncThemeControls(document.documentElement.getAttribute("data-theme") || initialTheme);
    setDrawerOpen(!mobileDrawer.hidden);
    renderFlow(activeFlowKey);
    selectComparePreset(compareStage.dataset.preset || "marketplace-square");
  }

  langBtn.addEventListener("click", () => {
    const next = activeLang === "zh" ? "en" : "zh";
    params.set("lang", next);
    history.replaceState(null, "", "?" + params + location.hash);
    savePreference("pixelpatch_lang", next);
    applyLang(next);
  });

  themeBtn.addEventListener("click", () => {
    const next = document.documentElement.getAttribute("data-theme") === "dark" ? "light" : "dark";
    params.set("theme", next);
    history.replaceState(null, "", "?" + params + location.hash);
    savePreference("pixelpatch_theme", next);
    applyTheme(next);
  });

  // Hero screenshot switcher
  document.querySelectorAll(".shot-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".shot-tab").forEach((b) => {
        b.classList.remove("active");
        b.setAttribute("aria-pressed", "false");
      });
      btn.classList.add("active");
      btn.setAttribute("aria-pressed", "true");
      renderHeroShot(btn.dataset.shot);
    });
  });

  function showInstallCommand(command) {
    installCmd.replaceChildren();
    for (const part of command.split(/(?<=\/)/)) {
      installCmd.append(part, document.createElement("wbr"));
    }
  }

  // Install tabs
  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".tab-btn").forEach((b) => {
        b.classList.remove("active");
        b.setAttribute("aria-pressed", "false");
      });
      btn.classList.add("active");
      btn.setAttribute("aria-pressed", "true");
      activeInstallTab = btn.dataset.tab;
      const entry = INSTALL_TABS[activeInstallTab];
      showInstallCommand(entry.cmd);
      installNote.textContent = entry.note[activeLang];
    });
  });

  copyBtn.addEventListener("click", async () => {
    const text = installCmd.textContent || "";
    let copied = false;
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
        copied = true;
      }
    } catch {
      copied = false;
    }
    if (!copied) {
      try {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        copied = document.execCommand("copy");
        document.body.removeChild(ta);
      } catch {
        copied = false;
      }
    }
    copyBtn.textContent = copied
      ? (activeLang === "zh" ? "已复制" : "Copied")
      : (activeLang === "zh" ? "复制失败" : "Failed");
    setTimeout(() => {
      copyBtn.textContent = activeLang === "zh" ? "复制" : "Copy";
    }, 1500);
  });

  // Interactive Before/After Slider
  function setComparePosition(pct) {
    const clamped = Math.max(0, Math.min(100, Number(pct)));
    compareBeforeWrap.style.clipPath = `inset(0 ${100 - clamped}% 0 0)`;
    compareDivider.style.left = `${clamped}%`;
    compareRange.value = String(clamped);
    compareRange.setAttribute("aria-valuetext", activeLang === "zh"
      ? "原图 " + clamped + "%，处理后 " + (100 - clamped) + "%"
      : clamped + "% before, " + (100 - clamped) + "% after");
  }

  function selectComparePreset(key) {
    const preset = COMPARE_PRESETS[key];
    if (!preset) return;
    compareBeforeImg.alt = activeLang === "zh" ? key + " 原图" : key + " input";
    compareAfterImg.alt = activeLang === "zh" ? key + " 处理结果" : key + " output";
    compareBeforeImg.src = preset.before;
    compareBeforeImg.width = preset.beforeW;
    compareBeforeImg.height = preset.beforeH;
    compareAfterImg.src = preset.after;
    compareAfterImg.width = preset.afterW;
    compareAfterImg.height = preset.afterH;
    compareDims.textContent = preset.dims;
    compareSize.textContent = preset.size;
    compareTime.textContent = preset.time;
    compareCli.textContent = preset.cli;
    setComparePosition(compareStage.dataset.preset === key ? compareRange.value : 50);
    compareStage.setAttribute("data-preset", key);
  }

  compareRange.addEventListener("input", (e) => {
    setComparePosition(e.target.value);
  });

  document.querySelectorAll(".preset-card").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".preset-card").forEach((b) => {
        b.classList.remove("active");
        b.setAttribute("aria-pressed", "false");
      });
      btn.classList.add("active");
      btn.setAttribute("aria-pressed", "true");
      selectComparePreset(btn.dataset.compare);
    });
  });

  // Interactive recipe flow
  function renderFlow(key) {
    activeFlowKey = key;
    const ex = FLOW_EXAMPLES[key];
    flowPrompt.textContent = `"${ex.prompt}"`;
    flowConfidence.textContent = "offline_rules · " + Math.round(ex.confidence * 100) + "%";
    flowRationale.textContent = activeLang === "zh" ? ex.rationaleZh : ex.rationale;
    flowRationale.lang = activeLang === "zh" || key === "unsupported" ? "zh-CN" : "en";
    flowCli.textContent = `pixelpatch suggest --prompt "${ex.prompt}" --json`;
    const suggestion = {
      prompt: ex.prompt,
      source: "offline_rules",
      status: "suggested_not_applied",
      confidence: ex.confidence,
      matched_intents: ex.intents,
      rationale: ex.rationale,
      ...ex.extra,
      recipe: {
        version: 1,
        name: "Suggestion: " + ex.prompt,
        description: ex.rationale,
        strip_metadata: true,
        operations: ex.operations,
      },
    };
    flowJson.textContent = JSON.stringify(suggestion, null, 2);
    flowJson.parentElement.scrollTop = 0;
    flowOps.innerHTML = "";
    const opsList = ex.ops[activeLang] || ex.ops.en;
    opsList.forEach((line) => {
      const li = document.createElement("li");
      li.textContent = line;
      flowOps.appendChild(li);
    });
  }

  document.querySelectorAll(".pill-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".pill-btn").forEach((b) => {
        b.classList.remove("active");
        b.setAttribute("aria-pressed", "false");
      });
      btn.classList.add("active");
      btn.setAttribute("aria-pressed", "true");
      renderFlow(btn.dataset.example);
    });
  });

  // Boot
  applyTheme(initialTheme);
  applyLang(activeLang);
})();
