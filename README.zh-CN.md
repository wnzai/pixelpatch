<p align="right">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/logo-light.svg" />
    <img alt="PixelPatch" src="docs/logo-light.svg" width="208" height="40" />
  </picture>
</p>

# AI 给配方，Rust 做像素。

**毫秒级本地修图、电商白底方图、文档扫描清理与交付质检——单个 5.6 MB 原生二进制，零上传、零云账号、零 GPU 依赖。**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#开源协议)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#支持平台与已知边界)
[![Zero Upload](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#隐私与安全边界)

**[产品官网](https://wnzai.github.io/pixelpatch/?lang=zh)** · **[30 秒上手](#30-秒上手)** · **[真实前后对比墙](#真实前后对比墙纯-rust-实跑输出)** · **[实测性能](#实测性能与测法)** · **[常见问题](#常见问题-faq)** · **[English](README.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.3.1 本地浏览器工作台实拍截图，展示前后分屏对比、离线中文配方建议、撤销重做历史与版本化 JSON 管线" src="docs/mac-studio-light.png" width="100%" />
</picture>

*`pixelpatch serve`（`v0.3.1`，1440px 桌面端）真实本地无头截屏，随 GitHub 亮/暗主题自动切换：前后拖拽对比、显式 `SUGGESTED · UNAPPLIED` 中英文离线配方审阅、非破坏撤销重做历史与实时版本化 JSON 管线。*

> **5.55 MiB 单二进制** · **图片 100% 留在本机** · **比特级一致 JSON 配方** · **中英文离线自然语言解析** · **多尺寸导出包 / 联系表 / CI 质量门禁** · **默认剥离 EXIF/GPS**

---

## 真实工作台演示（拖图 → 输入中文意图 → 应用 → 导出）

在 `pixelpatch serve` 中拖入图片，输入中文 `去灰提亮，做成电商白底方图`，先审阅 `SUGGESTED · UNAPPLIED` 建议配方，确认后由纯 Rust 确定性执行、分屏检查并一键导出——全程零字节离开 `127.0.0.1`：

![PixelPatch v0.3.1 真实操作演示：拖入图片、输入去灰提亮做成电商白底方图、审阅离线配方建议、应用并分屏对比后导出](docs/studio-demo.webp)

---

## 30 秒上手

### 1. 安装

**macOS & Linux**（自动匹配架构、校验 SHA-256 并安装到 `~/.local/bin`）：

```sh
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
```

**Windows (PowerShell)**：

```powershell
irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex
```

**源码编译（Rust 1.85+，无需 C 工具链）**：

```sh
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.3.1
```

### 2. 30 秒跑通完整本地管线

```sh
# 1. 自检二进制与 Rust 像素引擎
pixelpatch doctor

# 2. 生成确定性本地测试样图（无需下载外部素材）
pixelpatch sample --output product.png --width 1200 --height 800

# 3. 离线解析中文意图生成配方（仅建议，不会修改原图）
pixelpatch suggest --prompt "去灰提亮，做成电商白底方图" --output recipe.json

# 4. 应用内置预设，或一键生成带质量审计 + 联系表的 3 规格电商导出包
pixelpatch apply --input product.png --output square.png --preset marketplace-square --json
pixelpatch export-pack --input product.png --output-dir ./pack --template ecommerce-pack --preset clean-product --audit-profile ecommerce --audit-report ./pack/audit.json --contact-sheet ./pack/sheet.png

# 5. 启动内嵌零上传浏览器工作台（仅监听 127.0.0.1）
pixelpatch serve --port 7860
```

---

## 真实前后对比墙（纯 Rust 实跑输出）

以下每一张 **AFTER** 均为 `./target/release/pixelpatch apply --preset <id>` 在无版权确定性样图上的**真实原始输出**（完整生成脚本见 [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs)），零 P 图、零后期修饰：

![PixelPatch v0.3.1 四大内置预设（clean-product、marketplace-square、document-scan、social-avatar）真实前后对比拼图](docs/presets-before-after.png)

| 内置预设 | 核心处理管线 | 尺寸变化 | 体积变化 | 实测耗时 | CLI 命令 |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | 自动色阶、+0.16 EV 提亮、微对比与边缘锐化 | `1200×800` | `250.6 KB → 274.8 KB` | **54.8 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | 色调清理 + 居中 `1080×1080` 纯白 `#FFFFFF` 8% 留白（不裁切商品边缘） | `1200×800 → 1080×1080` | `458.9 KB → 685.9 KB` | **59.8 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% 色阶吸附纸白、Rec. 709 黑白、高对比与锐化 | `1200×800` | `505.9 KB → 701.0 KB` | **51.5 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 居中裁切、Lanczos3 缩放至 `512×512` 与通透度微调 | `1200×800 → 512×512` | `263.5 KB → 166.3 KB` (`-36.9%`) | **17.7 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

开箱即用的示例配方文件位于 [`examples/clean-product.json`](examples/clean-product.json)、[`examples/marketplace-square.json`](examples/marketplace-square.json)、[`examples/document-scan.json`](examples/document-scan.json) 与 [`examples/social-avatar.json`](examples/social-avatar.json)。

---

## 移动端工作台与交付质量审计

内嵌工作台完整适配 390px 移动端视口，与 CLI 共用同一套 Rust 像素与交付审计引擎，实时检测过度放大、体积超标、透明通道拍平与 EXIF 残留：

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.3.1 390px 移动端工作台前后分屏对比截图" width="320" />
  &nbsp;&nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.3.1 390px 移动端暗色模式多尺寸导出包、联系表与质量审计卡片截图" width="320" />
</p>

<details>
<summary><strong>展开查看 1440px 桌面端「Export Pack &amp; Audit」全屏视图</strong></summary>

<br />

![PixelPatch v0.3.1 桌面端多尺寸导出包、纯 Rust 联系表与 PASS/WARN 质量审计卡片截图](docs/studio-batch-screenshot.png)

</details>

---

## 核心能力矩阵（`v0.3.1`）

| 场景 | 命令行 CLI (`pixelpatch`) | 本地浏览器工作台 (`pixelpatch serve`) | 确定性与隐私保证 |
| --- | --- | --- | --- |
| **非破坏配方历史** | `--recipe` / `--save-recipe` | 撤销/重做（`⌘Z`/`⌘⇧Z`）、历史时间轴回退、导入/导出 `.json` | 版本化 JSON 协议（`version: 1`），Rust 严格校验 |
| **10 个内置预设** | `--preset clean-product \| marketplace-square \| document-scan \| social-avatar` 等 | Presets 面板一键实时预览并写入历史 | 比特级一致 RGBA 计算；PNG/WebP 保留透明通道 |
| **多尺寸导出包** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | **Export Pack & Audit** 视图一键生成与下载各规格 | 主配方只执行一次，确定性派生全套交付尺寸 |
| **交付质量审计门禁** | `audit` 及内联 `--audit-profile`、`--max-kb`、`--audit-report`、`--fail-on warn\|fail` | 实时 `PASS`/`WARN`/`FAIL` 卡片、异常筛选、下载 Audit JSON | 纯 Rust 检测过度放大、体积预算、最小分辨率、裁切与 EXIF/XMP/PNG 文本块 |
| **可视化联系表** | `contact-sheet` 及 `batch` / `export-pack` 的 `--contact-sheet` | 在 Export Pack 与 Batch 视图实时渲染并可下载 PNG | 纯 Rust 网格排版，零外部字体或网络请求 |
| **批量目录处理** | `batch --input-dir ... --output-dir ... [--recursive]` | 浏览器本地多文件批处理（单次最多 24 张）+ 体积变化统计 | CLI 防误覆盖保护；Web 端纯内存无状态 |
| **中英文离线意图解析** | `suggest --prompt "..."` | 顶部 `⌘K` 意图栏，显式区分 `SUGGESTED · UNAPPLIED` 待审阅状态 | 默认 100% 离线规则；可选仅传文本的 OpenAI/Ollama 接口 |

---

## 实测性能与测法

以下数据使用 [`scripts/benchmark.py`](scripts/benchmark.py) 在 **Apple Silicon (`Darwin arm64`)**、**`rustc 1.100.1`** 环境下，直接实测 `cargo build --release --locked`（`lto = "thin"`、`strip = true`）编译出的 `./target/release/pixelpatch`（`v0.3.1`）：

- **Strip 后单二进制体积**：**5.55 MiB**（`5,824,096` 字节）——已内嵌完整 CLI、Rust 像素管线、质量审计引擎、联系表渲染器与 Web Studio 前端。
- **测量方法**：每个用例先执行 1 次预热，再连续实测 **5 次取中位数**；测试输入均由 `pixelpatch sample` 确定性生成。总耗时包含进程启动、PNG 解码、像素处理、SSIM+PSNR 指标计算、审计检查与编码写盘；峰值常驻内存（Peak RSS）通过 `/usr/bin/time -l` 读取 `maximum resident set size`。

| 测试负载 | 输入 → 输出 | 体积变化 | 中位总耗时 | 峰值内存 (RSS) |
| --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **25.9 ms** | **18.5 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **118.8 ms** | **68.8 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` 白底方图 PNG | `401.1 KB → 202.0 KB`（`-49.6%`） | **119.3 ms** | **88.5 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` 黑白扫描 PNG | `401.1 KB → 414.2 KB` | **116.7 ms** | **68.8 MiB** |
| `social-avatar` | `1920×1080` → `512×512` 头像 PNG | `401.1 KB → 106.9 KB`（`-73.3%`） | **33.2 ms** | **36.6 MiB** |
| `export-pack` + `audit` + 联系表 | `1920×1080` → 3 规格 + 联系表 + 审计 JSON | `ecommerce-pack` + `ecommerce` 门禁 | **388.4 ms** | **118.0 MiB** |
| `audit`（独立只读审计） | 3 图目录 → 质量报告 JSON | 只读扫描（不重编码） | **8.9 ms** | **13.3 MiB** |

本地复现命令：

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## 隐私与安全边界

- **图片零上传**：所有解码、像素变换、质量审计与编码都在本机 Rust 内存中完成。`pixelpatch serve` 默认只绑定 `127.0.0.1` 且服务端无持久化状态。
- **默认剥离敏感元数据**：重编码产物默认移除 EXIF、GPS 定位、相机序列号、IPTC 及 PNG `tEXt` 文本块（仅当直通未改图且显式传入 `--keep-metadata` 时保留）。
- **可选纯文本 AI 端点**：如主动配置 `PIXELPATCH_AI_URL`（支持本地 Ollama 或任意 OpenAI 兼容接口），仅发送自然语言提示词与可选宽高数字，**绝不发送图像像素**，出错自动回退至离线规则。
- **SHA-256 校验**：每个 GitHub Release 均附带独立 `.sha256` 与汇总 `checksums.txt`。

## 支持平台与已知边界

- **预编译目标**：`aarch64-apple-darwin`、`x86_64-apple-darwin`、`x86_64-unknown-linux-gnu`、`x86_64-pc-windows-msvc`（社区未签名二进制，通过 SHA-256 校验；也支持 `cargo install` 从源码编译）。
- **WebP 无损模式**：为保持零 C 依赖编译，当前 WebP 编码使用纯 Rust `image-webp` 无损模式。
- **浏览器批处理上限**：Web 端 `/api/batch` 与 `/api/audit` 单次上限 24 张；海量目录请使用 `pixelpatch batch` 或 `pixelpatch audit` CLI。
- **非生成式 / 非图层软件**：不包含 AI 抠图、文生图/重绘、图层蒙版或 PSD 编辑。

---

## 常见问题 (FAQ)

<details>
<summary><strong>PixelPatch 会把我的照片上传到云端或大模型吗？</strong></summary>

绝对不会。默认状态下 100% 离线运行，无任何外网请求。即使你主动配置了 `PIXELPATCH_AI_URL`（如本机 Ollama 或 OpenAI 兼容接口），也只传输文本提示词和可选尺寸字符串，图片字节永远不会离开你的电脑。

</details>

<details>
<summary><strong>它支持 AI 抠图、扩图或 Photoshop 图层吗？</strong></summary>

不支持。PixelPatch 的定位是极快、确定性、纯 CPU 的本地修图与交付管线——专注色阶曝光清理、白底留白电商方图（`pad_square`）、文档扫描增强、EXIF 剥离、多尺寸导出包与 CI 质量门禁。正因不捆绑数 GB 模型权重，整个 CLI + Web Studio 才能压在 5.6 MB 并以毫秒级响应。

</details>

<details>
<summary><strong>和 ImageMagick 或在线修图网站相比有什么区别？</strong></summary>

ImageMagick 是优秀的通用命令行套件；PixelPatch 提供开箱即用的单二进制方案：内置版本化 JSON 配方协议（`version: 1`）、电商/文档常用预设、带撤销重做和分屏对比的零上传本地 Web Studio、离线中英文意图解析，以及可直接接入 CI 的交付质量门禁（`--fail-on fail`）。

</details>

<details>
<summary><strong>怎么在 CI 中自动拦截体积超标或带 EXIF 的图片？</strong></summary>

直接运行 `pixelpatch audit --input ./dist-images --profile ecommerce --fail-on fail --json`（或在 `export-pack` / `batch` 中附加 `--audit-profile ecommerce --fail-on fail`）。一旦触发体积超限、最小尺寸不足、过度放大或 EXIF/XMP 元数据残留，进程即返回非零退出码阻断流水线。

</details>

<details>
<summary><strong>预编译二进制为什么提示未签名？</strong></summary>

目前 GitHub Release 的预编译包为社区未签名构建，但均提供 `checksums.txt` SHA-256 校验。如果你偏好完全自编译，可直接运行 `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.3.1`。

</details>

---

## Star History

<a href="https://www.star-history.com/#wnzai/pixelpatch&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date" />
    <img alt="wnzai/pixelpatch Star History 曲线" src="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date" width="100%" />
  </picture>
</a>

---

## 欢迎贡献

欢迎提交 Issue、新预设建议或 Pull Request！请保持零外部前端构建链（无 npm 打包与重型运行时依赖）的理念，提交 PR 前请在本地运行完整检查：

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
python3 scripts/check_assets.py
```

发版流程请参阅 [RELEASING.md](RELEASING.md)。

---

## 相关项目推荐

如果你喜欢轻量、专注、本地优先的开源开发与 AI 工具，欢迎顺手看看这些关联项目：

- [**qybaihe/skyphone**](https://github.com/qybaihe/skyphone) — 一句话配置电脑端，用语音通过 ChatGPT Skydive（WebRTC）实时控制 Android 手机；单二进制 Rust CLI、MCP 服务、桌面端与独立 Android APK（[skyphone.dev](https://skyphone.dev)）。
- [**qybaihe/mu**](https://github.com/qybaihe/mu) — 编程 Agent 的大多数决策并不是写代码；将 40 类是非判断交给轻量小模型处理，显著减少 Token 浪费与无效中断（[usemu.dev](https://usemu.dev)）。
- [**wnzai/magpie-rust**](https://github.com/wnzai/magpie-rust) — 超轻量 Rust 本地双向 OpenAI ↔ Anthropic 网关，面向 Claude Code、Codex 与 OpenCode，支持单任务预算、死循环熔断、故障转移与桌面托盘。
- [**wnzai/unrattle**](https://github.com/wnzai/unrattle) — 将 Anthropic 的 Rattle 语言（`.rt`）转译为标准 Rust Cargo 工程，支持浏览器 WASM 与离线 CLI 逐行诊断迁移阻断点。

## 开源协议

本项目采用 [MIT License](LICENSE-MIT) 与 [Apache License, Version 2.0](LICENSE-APACHE) 双协议开源，可任选其一使用。
