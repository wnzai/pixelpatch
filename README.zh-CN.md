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

**毫秒级本地修图、电商白底方图、目标体积压缩与交付质检——绝不重绘商品文字、图片不上传外部服务、无需下载数 GB 模型，macOS arm64 本地构建仅 6.49 MiB 的单二进制（内置 CLI + 浏览器工作台）。**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#开源协议)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#支持平台与已知边界)
[![Local pixels](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#隐私与安全边界)

**[产品官网](https://wnzai.github.io/pixelpatch/?lang=zh)** · **[为什么不用生成式 AI？](#为什么不用生成式-ai-修图)** · **[30 秒上手](#30-秒上手)** · **[真实前后对比墙](#真实前后对比墙纯-rust-实跑输出)** · **[实测性能](#实测性能与测法)** · **[常见问题](#常见问题-faq)** · **[English](README.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.6.0 本地浏览器工作台实拍截图，展示前后分屏对比、离线中文配方历史与实时版本化 JSON 管线" src="docs/mac-studio-light.png" width="100%" />
</picture>

*`pixelpatch serve`（`v0.6.0`，1440px 桌面端）真实本地无头截屏，随 GitHub 亮暗主题自动切换：前后拖拽分屏对比、离线中英文配方管线、非破坏撤销重做历史与实时 `version: 1` JSON。*

> **macOS arm64 本地构建 6.49 MiB** · **图片不外传** · **比特级一致 JSON 配方** · **目标体积压缩（`--target-kb`）** · **EXIF 自动旋正并剥离** · **完整工作台 ZIP** · **发布前门禁与离线收件核验（`verify-delivery`）**

### v0.6.0 更新

- **离线收件核验（`batch --include-delivery` 与 `verify-delivery`）**：发送方使用 `batch --include-delivery --audit-report <文件>` 在发布的审计报告中记录每项交付状态（`written`、`kept_unverified`、`verified`、`not_written`）、`/` 分隔的 `output_relative_path`、编码后 `sha256` 及 `delivery_counts`。接收方可离线只读运行 `pixelpatch verify-delivery --report <文件> --root <目录>`（可选 `--issues-only` 或 `--json`），逐字节核对清单内的收件文件。
- **旧件说明与发布前保护**：普通续跑保留已有旧件且不与当前配方比对（`kept_unverified`），终端改为明确提示“审计通过不代表旧件匹配当前配方”，不再默认引导 `--overwrite`。使用 `batch --verify-existing` 逐字节重算核验，用 `--issues-only` 在终端聚焦异常项，用 `--fail-on-incomplete-publish` 在发现未完成发布残留时拒绝暂存，或在 `batch` / `export-pack` 启用 `--gate-before-publish` 与 `--fail-on warn|fail` 在发布前整批拦截。
- **单次本地规则建议**：`pixelpatch suggest "..." --local-only` 可单次忽略 `PIXELPATCH_AI_*` 环境变量；工作台同步提供页面级“仅用本地规则”开关。
- **工作台能力升级**：支持完整批次 ZIP 与完整套图 ZIP（离线打包固定上限 64 MiB，计入文件名与 ZIP 头部，与单张图片的 `--target-kb` / `--max-kb` 预算无关）、**未生成**筛选及重跑保留筛选、可选标签页草稿（`sessionStorage`）与离线 `.txt` 载入/保存、带配方标识的 `.json` 文件名、含原序号的独立审计 JSON、`extension_mismatch` 后缀不符提示，以及断线后的上次结果离线下载恢复。
- **升级与诊断增强**：`pixelpatch version` 和 `pixelpatch doctor` 现输出 `build_commit`（仅计已跟踪改动，仅作源码参考）与支持的交付 `capabilities`，`doctor` 还会检查 `PATH` 覆盖冲突而不执行其他副本。已保存的 `version: 1` 配方可直接复用；新增 JSON 字段均为向后兼容的附加/可选字段，但若脚本解析过旧版终端续跑或严格核验摘要文案，请按新版措辞更新。

---

## 为什么不用生成式 AI 修图？

日常 90% 的交付修图需求——商品图去灰提亮、电商 `1080×1080` 白底方图、暗淡文档转清晰扫描、小红书 `3:4` 封面压到 `500KB` 以内——交给扩散模型重绘反而**越修越糟**。

| 真实痛点 | 生成式 AI 修图 | PixelPatch（纯 Rust 引擎） |
| --- | --- | --- |
| **商品文字与细节** | 重绘像素，包装文字变形、Logo 扭曲、边缘发虚 | **确定性像素运算**——绝不重绘、绝不篡改任何文字与细节 |
| **隐私与安全** | 原图上传第三方云端 GPU，存在泄密风险 | **图片不上传外部服务**——工作台默认只监听本机回环 `127.0.0.1`，默认剥离 EXIF/GPS |
| **体积与速度** | 动辄下载数 GB 模型权重、吃显卡、等数秒出图 | **6.49 MiB 单二进制**（macOS arm64），纯 CPU 毫秒级出图 |
| **批量可复现性** | 每次抽卡结果不同，难以接入脚本与 CI 流水线 | **比特级可复现 `version: 1` JSON 配方**——同输入同配方逐字节一致 |

---

## 真实工作台演示（⌘V 粘贴 → 输入中文意图 → 应用 → 导出）

在 `pixelpatch serve` 中直接按 `⌘V` 粘贴剪贴板图片（或拖入文件），输入中文 `去灰提亮，做成电商白底方图`，先审阅仅含 `pad_square`、不裁切商品边缘的 `SUGGESTED · UNAPPLIED` 建议配方，确认后由纯 Rust 确定性执行、分屏检查并一键导出——默认绑定 `127.0.0.1` 时，图片不离开本机：

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/studio-demo-dark.webp" />
  <source media="(prefers-color-scheme: light)" srcset="docs/studio-demo.webp" />
  <img alt="PixelPatch v0.6.0 真实操作演示：⌘V 粘贴图片、输入去灰提亮做成电商白底方图、审阅不裁切白底方图配方建议、应用并分屏对比后导出" src="docs/studio-demo.webp" width="100%" />
</picture>

---

## 30 秒上手

### 1. 安装

安装脚本默认下载最新正式版，Cargo 命令从固定的 `v0.6.0` 标签编译。离线收件核验、发布前保护、本地规则建议、工作台完整 ZIP 与标签页草稿均已包含在 `v0.6.0` 中。

**macOS & Linux**（自动匹配架构、校验 SHA-256 并安装到 `~/.local/bin`）：

```sh
curl -fsSL https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.sh | sh
```

**Windows (PowerShell)**：

```powershell
irm https://raw.githubusercontent.com/wnzai/pixelpatch/main/install.ps1 | iex
```

**从发布标签编译（Rust 1.88+，无需 C 工具链）**：

```sh
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.6.0 --locked
```

**升级**时先退出正在运行的 PixelPatch，再运行对应平台的安装命令；使用 Cargo 时在命令末尾加上 `--force`。如果之前使用过独立的源码检出目录，请切换到 `v0.6.0` 正式版，并用 `pixelpatch version` 和 `pixelpatch doctor` 确认版本号、构建 commit、支持的交付能力以及 `PATH` 解析顺序。已保存的 `version: 1` JSON 配方可直接复用；旧版生成的审计报告不含交付字段，需由发送方重新运行 `batch --include-delivery` 生成新报告后，才能用于 `verify-delivery` 核验。

在 **macOS 和 Linux** 上，请在当前终端运行 `command -v pixelpatch`，与安装器显示的目标路径核对。即使目标目录在 `PATH` 中，排在前面的另一个副本也可能优先。默认安装可直接运行 `"$HOME/.local/bin/pixelpatch" --version` 和 `"$HOME/.local/bin/pixelpatch" doctor`。如果自定义了 `PIXELPATCH_INSTALL_DIR`，请使用安装器输出的目标路径。

以下命令仅在当前终端内将默认目录前置并刷新命令缓存。安装器不会删除其他目录中的副本或修改 shell 配置。如果仍命中其他命令，可用 `type pixelpatch` 检查别名或函数。

```sh
export PATH="$HOME/.local/bin:$PATH"
hash -r
command -v pixelpatch
pixelpatch --version
```

在 **Windows（PowerShell）** 上，安装器默认将缺少的安装目录追加到用户 PATH，传入 `-NoModifyPath` 可跳过这一步。传入 `-InstallDir .\regular` 等相对路径时，安装器会写入绝对目录，方便从其他工作目录运行。现有条目及其顺序都会保留，包括历史相对路径。安装器检查的是安装时的 PowerShell 会话。新终端可加载更新，但排在前面的其他副本、别名或函数仍可能优先。用 `Get-Command pixelpatch -All` 查看实际顺序。以下命令可直接检查默认安装，最后两行可选，仅在当前会话前置目录并核对命令：

```powershell
$bin = Join-Path $env:LOCALAPPDATA 'Programs\PixelPatch\bin'
& "$bin\pixelpatch.exe" --version
& "$bin\pixelpatch.exe" doctor
$env:Path = "$bin;$env:Path"
Get-Command pixelpatch
```

如果自定义了 `-InstallDir`，请使用安装器输出的完整路径命令。如果别名或函数优先，请继续使用完整路径。调整 PATH 仅影响可执行文件查找顺序。

如果安装目录的绝对路径含有分号（`;`），Windows 会将其拆成多个 PATH 条目。安装器仍会安装程序，跳过用户 PATH 更新，并输出带引号的完整路径命令。新开终端后也请使用这些命令；若要通过 PATH 启动，请改用不含分号的目录。

### 2. 30 秒跑通完整本地管线

```sh
# 1. 自检二进制与 Rust 像素引擎
pixelpatch doctor

# 2. 生成确定性本地测试样图（无需下载外部素材）
pixelpatch sample --output product.png --width 1200 --height 800

# 3. 离线解析中文意图生成配方（仅建议，不会修改原图）
pixelpatch suggest "抖音封面 9:16" --json
pixelpatch suggest --prompt "去灰提亮，做成电商白底方图" --output recipe.json

# 4. 应用内置预设、按目标体积压缩（--target-kb），或一键生成带质量审计 + 联系表的 3 规格电商导出包
pixelpatch apply --input product.png --output square.png --preset marketplace-square --json
pixelpatch apply --input product.png --output xhs.jpg --prompt "小红书封面 3:4，压到 500KB 以内" --json
pixelpatch apply --input product.png --output web.jpg --preset clean-product --target-kb 180 --json
pixelpatch export-pack --input product.png --output-dir ./pack --template ecommerce-pack --preset clean-product --audit-profile ecommerce --audit-report ./pack/audit.json --contact-sheet ./pack/sheet.png

# 5. 在本机回环 127.0.0.1 启动内嵌浏览器工作台（支持拖拽与 Cmd/Ctrl+V 剪贴板粘贴）
pixelpatch serve --port 0
```

使用 `--port 0` 时，工作台会打印实际分配的端口。在 `pixelpatch sample`（`1200×800`）上运行上述小红书命令会得到 `1080×1440`、`76,711` 字节（`74.9 KB`）的 JPEG，且工作台与 CLI 输出逐字节一致。

点击工作台标志旁的 **中文** 或 **English** 即时切换界面语言。首次打开时，浏览器首选语言为中文则显示中文，其他语言默认显示英文。工作台会在浏览器本地记住选择。禁用存储时，当前页面仍可切换。切换时保留原图、配方、草稿、撤销和重做历史、预览及导出设置。中英文共用同一套配方 JSON 格式。

应用像素裁剪前请先加载图像。工作台按顺序检查每次裁剪是否超出前面步骤生成的图像尺寸，处理成功后才写入历史。越界时会显示裁剪区域和实际图像尺寸，可继续修改 JSON 草稿或导出上一次有效预览。

换图时，新图处理完成前仍可导出当前预览。新图的历史从原图开始，当前配方适用时会自动沿用。若裁剪或缩放失败，工作台会使用原图并保留导出设置。在**历史**中点击**恢复上一个配方**，即可将保存的配方载入 JSON 编辑器。修改配方或重新打开适用的图像后，点击**校验并应用 JSON**。

工作台会在当前页面的内存中保留编号草稿，离开页面即清除。调整、预设、重置、撤销、重做或恢复配方即将覆盖您输入但尚未应用的 JSON 时，会先把原文保存为**恢复草稿 1**、**恢复草稿 2**等，并记入活动日志。未改动的文本和已应用的文本不会重复保存，拖动滑块不会产生草稿。点击编号即可找回对应原文。草稿不会被存储、校验或自动应用；标签页草稿默认关闭，需要时再手动开启。「保存 .json」和「复制」始终使用已应用的配方。编辑器中的文本与之不同时，下方会出现说明和「保存编辑器原文 (.txt)」，将编辑器里的原文逐字下载为带独立编号的 `.txt` 纯文本文件，未完成、无效、空白或空文本也可保存。该操作不会上传、校验或应用任何内容。恢复配方或草稿只会更新编辑器，应用有效 JSON 后才更新预览和历史。

在同一页面为同名来源保存已应用的配方时，例如来源为 `photo.png`，第一份建议名为 `photo-recipe.json`，不同的 JSON 依次使用 `photo-recipe-2.json`、`photo-recipe-3.json` 等。重复保存相同 JSON（包括撤销或重做后）会复用原建议名。刷新页面后重新编号，其他标签页或磁盘已有文件仍可能重名。

要在其他标签页或刷新后认出配方，可展开**另存带配方标识的 .json**，点击**保存带标识的已应用配方**。例如 `photo-recipe-id-3d1f568097acba01.json` 中的短标识来自已应用的 JSON。同名来源、相同已应用内容会得到相同建议名，顺序、未应用文本和图片字节均不影响标识。此操作可离线使用，无需存储命名记录，也不占用普通保存的编号。标识可能重复，保存前请检查是否有同名文件，以免覆盖。

---

## 批处理核验、离线收件核验与工作台进阶

### 单次建议仅用本地规则

使用 `--local-only` 可让单次 `suggest` 调用严格只走离线规则：

```sh
pixelpatch suggest "提亮" --local-only --json
```

本次调用忽略环境变量 `PIXELPATCH_AI_URL`、`PIXELPATCH_AI_MODEL` 和 `PIXELPATCH_AI_KEY`，也可用 `--prompt` 传入提示词。若同时传入 `--ai-url`、`--ai-model` 或 `--ai-key`，命令会在发起请求或写入文件前退出。后续省略该选项即恢复原有配置。`apply --prompt` 始终使用本地规则。工作台中的本地规则开关仅作用于当前页面。

### 旧件处理、严格核验与发布前保护

**终端批处理状态**按相对于源目录的路径列出每张图。第一个标签表示质量审计结果，第二个表示本次交付状态。例如 `[FAIL] [written] a/cover.png` 表示图片已写入但未通过审计；`[skipped]` 表示保留已有旧件，`[verified]` 表示已有旧件的字节核验通过，`[not written]` 表示处理失败；严格模式回滚或发布前质量门禁拒写时，受影响项标为 `[not published]`。终端在 stderr 逐项列出所有处理错误；使用 `--json` 时完整错误见 stdout 的 `items[].error`。

**普通续跑中的旧件（`kept_unverified`）**。省略 `--overwrite` 时，普通续跑会原样保留已有输出并按现状审计，**不会**与当前配方比对。审计通过并不代表这些旧件匹配当前配方或最新原图——终端提示会明确说明旧件未经比对，而不再默认推荐 `--overwrite`。如需确认旧件是否与当前配方逐字节一致，请使用 `--verify-existing`；如需按新配方全部重出，请改用新的 `--output-dir` 或指定 `--overwrite`。

**核验已有旧件（`--verify-existing`）**。原图或设置可能变化时，使用 `batch --verify-existing`。PixelPatch 按当前原图、解析后的配方、输出格式、JPEG 质量和体积预算重新处理，逐字节比对已有输出。匹配只说明当前结果一致（不同原图或配方也可能生成相同字节）。每张图都需完整处理和编码，体积预算可能触发多次编码。匹配项计入跳过数，JSON 中的 `verified_existing` 给出匹配数量。核验成功后补写缺失图片。若全部旧件匹配、没有新写图片，仍可按需发布请求的附件（`--audit-report` / `--contact-sheet`），终端会显示 `No new images written · Attachments written: ...` 并将每个路径单独列出一次。若重试前已写过附件，请保留已有图片并给被占用的 `--contact-sheet` 或 `--audit-report` 指定新路径（例如 `--contact-sheet retry.png --audit-report retry.json`）。`--verify-existing` 与 `--overwrite` 互斥；质量门禁默认在发布后执行。

**未完成发布警告与 `--fail-on-incomplete-publish`**。暂存前，若图片目标目录中存在已验证且进入发布阶段的事务，CLI 会在 stderr 发出警告（普通续跑、`--overwrite` 和 `--json` 均适用）：目录可能混有新旧图片，跳过已有文件不代表已核验。给 `batch` 加上 `--fail-on-incomplete-publish`（可配合 `--overwrite` 或 `--verify-existing`）后，预检一旦在目标目录发现有效发布标记，即以退出码 `1` 停止，不暂存图片、不补写缺件、不覆盖文件也不写联系表和报告。使用 `--json` 时，stdout 输出单个对象（如 `{"error":"incomplete_publish","transaction_paths":["/work/out/.pixelpatch-ABC123"],"published":false}`），恢复指引输出到 stderr。该检查只观察预检时的状态，无法阻止其他进程后续写入。

**发布前质量门禁（`--gate-before-publish`）**。`batch` 与 `export-pack` 均支持将 `--gate-before-publish` 与 `--fail-on warn` 或 `--fail-on fail` 搭配使用。默认的 `--fail-on` 在发布后检查，退出码 `1` 时旧目标或原地原图可能已被替换；启用 `--gate-before-publish` 后，审计在提交前执行，只要任一项或任一规格达到门槛（`warn` 在警告或失败时停止，`fail` 仅在失败时停止，批处理中被跳过的旧件也可能触发），即拦截整批或整套产物——包括图片/规格、联系表与审计报告——即使传入了 `--overwrite`。拒写时 `--json` 返回 `"error":"quality_gate"`、`"published":false` 及 `not_published`（`batch` 同时为 `succeeded: 0`，`export-pack` 为 `total_output_bytes: 0`），并保留逐项审计原因。

**查找严格核验失败原因与 `--issues-only`**。`--verify-existing` 中止时，stderr 对每个直接原因只列一次，文件列表用 `[cause]` 标出直接原因、用 `[ROLLBACK]` 标出连带回滚项，审计标题显示为 `Quality of verified outputs`（仅统计已核验文件）。末尾错误行同时给出两类计数，单原因时打印其输出路径，多原因时最多列出三个输入路径并附 `(+N more)`。重跑前请处理所有原因。

如需在终端隐藏通过行与回滚行，且不改变处理逻辑、输出文件与审计报告，可附加 `--issues-only`（与 `--json` 互斥）：

```sh
pixelpatch batch -i input -o out --recursive --verify-existing --issues-only
```

JSON 中的 `failed` 仍计入连带回滚项，请改读 `verification_abort.errors` 和 `verification_abort.rolled_back`。若已保存 `--json` 输出为 `result.json`，可离线只提取直接原因：

```sh
python3 -c 'import json,sys; [print(i["input"], "->", i["error"]) for i in json.load(open(sys.argv[1])).get("items", []) if i.get("verification_status") == "error"]' result.json
```

**按原因恢复**：

- **处理出错**（如 `not a recognized image`）：问题在原图或配方，只换输出目录仍会失败。请修复、转换或移出该文件。可先运行只读 `audit` 列出无法读取的原图，不写入文件也不执行配方。
- **输出不匹配**（`output bytes differ`）：保留原相册，沿用同一配方和编码参数，指定新的 `--output-dir` 以及新的报告和联系表路径。核验逐字节比较整个编码文件，等长也可能不匹配；请对照新旧导出后再决定保留哪一份。
- **两类都有**：先处理原图，再一次性输出到新目录。

下面示例中的 `--resize 61x47 --fit exact --format png` 仅代表原有配方与编码参数：

```sh
pixelpatch audit --input input --recursive --allow-metadata
pixelpatch batch -i input -o fresh --recursive --resize 61x47 --fit exact --format png --verify-existing --audit-report fresh-report.json --contact-sheet fresh-sheet.png
```

### 离线收件核验（`--include-delivery` 与 `verify-delivery`）

**发送方**：在写出 `--audit-report` 的 `batch` 命令中加上 `--include-delivery`。请使用从未被其他命令写入的新建空输出目录：接收方只核验报告列出的文件，目录里的其他文件会未经核验一起交出。报告请写到输出目录之外，与图片分开交付：

```sh
pixelpatch batch -i ./input -o ./delivery-out --recursive --preset clean-product --audit-profile ecommerce --audit-report ./delivery.json --include-delivery
```

每条记录包含 `delivery`（`written`、`kept_unverified`、`verified` 或 `not_written`）、`output_relative_path`（相对于 `--output-dir`、以 `/` 分隔的路径；未写入或无法准确表示时为 `null`）与 `sha256`（实际编码字节的摘要；不可读或未写入时为 `null`），顶层另有 `delivery_counts`。`item.status` 与 `overall_status` 仍只代表质量。`kept_unverified` 旧件的 `sha256` 只描述发现时的旧文件，不代表符合当前配方。

**交接**：将整个 `./delivery-out` 目录连同子目录原样发送，例如打成一个压缩包。`delivery.json` 通过收件人信任的渠道单独发送，不要与图片混在一起。收件人只核验自己信任的那份报告，不使用随图片一起到达的副本。

**接收方（离线只读核验）**：把收到的内容解压到 `./received`，使 `./received` 与发送方的 `./delivery-out` 结构一致、子目录不变，并把可信报告放在 `./delivery.json`：

```sh
pixelpatch verify-delivery --report ./delivery.json --root ./received --issues-only
```

去掉 `--issues-only` 可逐项列出全部文件，脚本请用 `--json`。字节核验与质量互相独立：用 `ecommerce` 规则处理 128×128 输入时，两张图都不满足尺寸要求，但字节完全一致，命令仍以 `0` 退出，并在汇总中报告质量失败数。接收前请另行查看报告中的质量问题。

核验边界与退出码：
- **范围**：只读核验，仅检查可信报告中列出的 `output_relative_path`（绝不使用输入 `id`）。`--root` 下的多余文件会被忽略。
- **安全**：拒绝软链接、特殊文件与路径穿越。`not_written` 项及缺少有效路径/摘要证据的项（`no_basis`）无法通过。
- **匹配含义**：退出码 `0` 仅表示清单内所有文件字节与可信报告一致——即使报告里存在质量警告或失败。匹配不证明质量达标、符合当前配方或来源可信，且匹配的 `kept_unverified` 旧件可能早于当前配方。
- **退出码**：`0` = 清单内所有文件字节一致；`1` = 至少有一项无法确认（`mismatch`、`missing`、`unreadable`、`unsafe_path`、`no_basis` 或 `not_written`）；`2` = 报告或收件根目录无效，包括缺少交付字段、输出路径或 SHA-256 的旧版审计报告（请让发送方使用 `batch --include-delivery --audit-report NEW_REPORT.json` 重新生成可信报告）。
- **`--issues-only`**（与 `--json` 互斥）：按建议动作分组显示未确认项（请发送方补发缺失/不一致文件、检查本地读取与路径安全、索取可用核验证据、或请发送方补出未写入图片），并汇总报告质量与 `kept_unverified` 计数，不改变核验逻辑、计数或退出码。

### 标签页草稿

**标签页草稿**默认关闭。在**历史 → 配方 JSON** 中点击**开启标签页草稿**，即可将当前编辑器文本及后续改动保存到此标签页的 `sessionStorage` 中，包括无效 JSON、空白和空文本。保存草稿时不会发起网络请求，也不会从工作台其他位置读取图片、AI 凭据、文件路径或历史记录。编辑器内的所有文字都会保存，请勿输入敏感信息。

在已打开的工作台中，选择「校验并应用 JSON」旁的「载入编辑器原文 (.txt)」，断网也能重新打开 UTF-8 草稿。此操作只替换编辑器原文，可载入空文件、空白、未完成的 JSON 和多行文本。编辑器将换行统一为 LF。若无法按 UTF-8 读取，请保留原件，用文本编辑器另存为 UTF-8 后重试。被替换的未应用文本可通过编号「恢复草稿」找回，离开页面后编号失效。载入会沿用标签页草稿的开关或暂停状态。「加载 .json」会立即校验并应用配方。若要应用 TXT 中的内容，请恢复与本地服务的连接后主动点击「校验并应用 JSON」。

在同一工作台地址刷新后，保存会暂停。点击**恢复并继续保存**可将草稿载入编辑器并继续保存。被替换的编辑内容会作为编号草稿留在当前页面。点击**清除草稿**会删除存储的副本，保留编辑器内容。点击**关闭并清除**会停止保存并删除副本。存储受限、空间已满或草稿损坏时，工作台会显示提示，仍可继续编辑。保存停止后，刷新可能丢失编辑内容或恢复旧副本。请点击「保存编辑器原文 (.txt)」并在刷新前确认文件已写入磁盘，或在编辑器中手动选中原文并复制。「复制」按钮只复制已应用的配方。长期保留配方请保存到磁盘。浏览器通常在关闭标签页时清除存储，但恢复浏览器会话时可能一并恢复。

### 工作台批处理、套图 ZIP 与独立审计

**完整套图 ZIP**：在工作台生成单图多尺寸套图后，点击「下载完整套图 ZIP」，离线即可一次打包所有已生成规格（包含未达标和被筛选隐藏的图片）、审计 JSON 和可用联系表。建议名和包内目录按模板、页面和生成轮次区分，同一结果重复下载名称一致。64 MiB 上限计入文件名和 ZIP 头部，超限时请分别下载各规格、审计与可用联系表。

**多文件队列与独立文件审计**：在「本地批处理」或「独立文件审计」中展开「查看和调整文件」，即可按选择顺序查看每张图片的原始序号、文件名和体积。移除本批文件后，第一张候补图片会自动补位；恢复文件时会按原始顺序重新排队。

在「独立文件审计」中，「下载审计 JSON」保存标准报告，「下载含原序号的审计 JSON」将完整报告 `report`、从 1 开始的批次号 `batch_number` 和原选图序号 `original_positions`（与 `report.items` 逐项对应，包含无法读取的文件）保存到同一文件。手动加入下一批时批次号递增并加上 `-run-2` 等后缀；两种建议名末尾均带本页 12 位标识与成功审计序号（如 `pixelpatch-audit-report-run-2-1a2b3c4d5e6f-3.json` 与 `pixelpatch-audit-positions-run-2-1a2b3c4d5e6f-3.json`），跨标签页、刷新、新选图与重跑各不冲突，同一结果的普通版与含序号版结尾一致。两秒内请求四次审计下载后，按钮下方会提示核对浏览器下载记录，如有缺少稍候再点原按钮。

**后缀与格式不符**：独立 `audit`、`/api/audit` 和工作台「独立文件审计」在可读文件的实际格式与其文件名后缀不一致时给出 `extension_mismatch` 警告（如名为 `b.jpg` 的 PNG，或指向 PNG 的软链 `c.webp`）。仅比较 `png`、`jpg`/`jpeg`、`webp`、`bmp`、`gif`（不区分大小写）。PixelPatch 不会改名或改写原文件；默认退出码不变，`--fail-on warn` 返回 `1`。

**批次 ZIP、筛选与断线恢复**：每次批处理最多 24 张。点击「下载本批完整 ZIP」可离线一次打包所有成功图片、审计 JSON 与可用联系表（64 MiB 上限计入所有文件、文件名与 ZIP 头部；全部失败时仅含审计 JSON）。点击「下载本批 ZIP」则生成纯图片归档（按 64 MiB 自动按原顺序分包，单张超 64 MiB 的图片单独列出）。工作台直接复用已有输出字节离线打包，使用平铺 UTF-8 文件名并以原选图序号开头。

每张结果卡只显示一个状态（「未生成」或审计结果），界面质量计数仅统计已生成图片（下载的审计 JSON 仍保留失败项）。通过「未生成」筛选可聚焦待修复文件，点「显示全部」返回；筛选不影响 ZIP 与下载。重新选图、加入下一批或单项重试会将筛选重置为「全部」，重跑同一批或断线恢复上次结果时保留当前筛选。

清空结果前请在浏览器下载记录中确认保存，再点击「加入下一批并清空当前结果」。若重跑时连接失败或成功响应中断，「本地批处理」和「独立文件审计」支持离线下载同一批文件、相同有效设置下的上次已完成结果。每个队列在页面内存中最多保留一份已完成结果。空闲时改变实际生效的设置会隐藏该结果并停用其下载。输入 0、小数等无效值时，上次提交的值继续生效，已显示的结果保持显示，但不会恢复已隐藏的结果。在同一页面把各项都改回原来的有效值即可恢复。修改文件、除上述连接失败外的任何运行结束、运行中改变设置、改选单项重试、切到下一批或遇到 HTTP 413 等错误会清除该结果，之后改回设置也不会恢复。128 MiB 上限适用于整个 multipart 请求（含文件名、表单字段与分隔符）。

![工作台显示已选 25 张、本批待处理 24 张和第 25 张候补图片](docs/studio-batch-queue-zh.png)

---

## 真实前后对比墙（纯 Rust 实跑输出）

以下每一张 **AFTER** 均为 `./target/release/pixelpatch apply --preset <id>`（`v0.6.0`）在无版权确定性样图上的**真实原始输出**（完整生成脚本见 [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs)），零 P 图、零后期修饰：

![PixelPatch v0.6.0 四大内置预设（clean-product、marketplace-square、document-scan、social-avatar）真实前后对比拼图](docs/presets-before-after.png)

| 内置预设 | 核心处理管线 | 尺寸变化 | 体积变化 | Rust 耗时 | CLI 命令 |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | 自动色阶、+0.16 EV 提亮、微对比与边缘锐化 | `1200×800` | `1203.8 KB → 2376.3 KB` | **57.7 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | 色调清理 + 居中 `1080×1080` 纯白 `#FFFFFF` 8% 留白（不裁切商品边缘） | `1200×800 → 1080×1080` | `1187.3 KB → 1107.4 KB`（`-6.7%`） | **62.4 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% 色阶吸附纸白、Rec. 709 黑白、高对比与锐化 | `1200×800` | `571.6 KB → 705.2 KB` | **52.6 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 居中裁切、Lanczos3 缩放至 `512×512` 与通透度微调 | `1200×800 → 512×512` | `1180.9 KB → 566.7 KB`（`-52.0%`） | **21.0 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

开箱即用的示例配方文件位于 [`examples/clean-product.json`](examples/clean-product.json)、[`examples/marketplace-square.json`](examples/marketplace-square.json)、[`examples/document-scan.json`](examples/document-scan.json) 与 [`examples/social-avatar.json`](examples/social-avatar.json)。

---

## 移动端工作台、目标体积压缩与交付质量审计

内嵌工作台完整适配 `390px` 移动端视口，与 CLI 共用同一套 Rust 引擎——覆盖分屏对比、小红书 `3:4` 封面提亮去灰 + `<=500KB` 目标体积压缩（实测压至 `407.4 KB` / `-66.2%`）、多尺寸导出包、纯 Rust 联系表与 `PASS`/`WARN`/`FAIL` 质量审计门禁：

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.6.0 390px 移动端工作台复古相机电商白底方图前后分屏对比截图" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-xhs-targetkb.png" alt="PixelPatch v0.6.0 390px 移动端小红书 3:4 封面修图前后对比与 407.4 KB（-66.2%）实测压缩结果截图" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.6.0 390px 移动端暗色模式多尺寸导出包、联系表与质量审计卡片截图" width="265" />
</p>

<details>
<summary><strong>展开查看 1440px 桌面端「Export Pack &amp; Audit」全屏视图</strong></summary>

<br />

![PixelPatch v0.6.0 桌面端多尺寸导出包、纯 Rust 联系表与 PASS/FAIL 质量审计卡片截图](docs/studio-batch-screenshot.png)

</details>

---

## 核心能力矩阵（`v0.6.0`）

| 场景 | 命令行 CLI (`pixelpatch`) | 本地浏览器工作台 (`pixelpatch serve`) | 确定性与安全保证 |
| --- | --- | --- | --- |
| **非破坏配方历史** | `--recipe` / `--preset` / `--prompt`（严格互斥校验）+ `--save-recipe` | 撤销/重做（`⌘Z`/`⌘⇧Z`）、历史时间轴、导入/导出 `.json`、配方标识、可选标签页草稿与 `.txt` 草稿 | 版本化 JSON 协议（`version: 1`），Rust 严格校验 |
| **目标体积压缩** | `apply` / `batch` 支持 `--target-kb <KB>`（也可由 `--prompt` 自动建议） | **Target Max Size (KB)** 与 JPEG 质量控制；`/api/process`、`/api/batch` 支持 `target_kb` | 纯 Rust JPEG 质量二分搜索，必要时按比例降分辨率达标 |
| **EXIF 自动旋正与剥离** | 解码自动按 EXIF Orientation（1–8）旋正；默认剥离 EXIF/GPS/IPTC/PNG 文本块 | 上传或粘贴即自动旋正；遥测栏实时显示 `METADATA: Stripped` | 手机竖拍照片不再倒转，同时彻底移除隐私定位信息 |
| **多比例裁切与留白** | `--center-crop` 支持 `1:1`、`3:4`、`4:5`、`4:3`、`3:2`、`2:3`、`16:9`、`9:16` 与 `--pad-square` | Aspect Crop 下拉内置 `3:4 Xiaohongshu`、`9:16 Vertical`、`3:2`、`2:3` 等 | 全链路保留透明通道；不支持的扩展名显式报错不静默吞错 |
| **多尺寸导出包** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` + `--gate-before-publish` | 全宽 **Export Pack & Audit** 视图、单规格下载与「下载完整套图 ZIP」 | 主配方只执行一次；可选发布前质量门禁 |
| **交付质量审计门禁** | `audit -i ./dist --profile ecommerce --report ./audit.json --fail-on fail`（`--profile balanced\|ecommerce\|web-delivery\|strict`，`--fail-on warn\|fail`）；`batch` 与 `export-pack` 支持 `--audit-profile`、`--max-kb`、`--audit-report`、`--fail-on`、`--gate-before-publish`；`--issues-only` 仅用于 `batch` | 实时 `PASS`/`WARN`/`FAIL` 卡片、「未生成」与异常筛选、含原序号审计 JSON 与 `extension_mismatch` 提示 | 纯 Rust 检测过度放大、体积预算、最小分辨率、裁切与 EXIF/XMP/PNG 文本块 |
| **离线收件核验** | 发送方：`batch --include-delivery --audit-report <报告>`。接收方：`verify-delivery --report <报告> --root <目录>`，可加 `--issues-only` **或** `--json`（二者互斥） | 工作台不提供。工作台 ZIP 与审计 JSON 不含交付路径和 SHA-256，请使用 CLI 报告 | 离线只读逐字节 SHA-256 核对清单文件，拒绝软链与路径穿越 |
| **可视化联系表** | `contact-sheet` 及 `batch` / `export-pack` 的 `--contact-sheet` | 在 Export Pack 与 Batch 视图实时渲染并可下载 PNG（或随完整 ZIP 打包） | 纯 Rust 网格排版，零外部字体或网络请求 |
| **便捷输入与批处理** | `batch -i ... -o ... [--recursive] [--verify-existing] [--fail-on-incomplete-publish] [--target-kb <KB>]` | 拖图、选文件、全局 **`⌘V` / `Ctrl+V` 剪贴板粘贴**、本地多文件批处理（≤24 张/次）、完整/分包离线 ZIP | 原子写入、严格字节核验与断线结果恢复 |
| **中英文离线意图解析** | `suggest "..." [--local-only] --json` / `suggest --prompt "..." --json` | 顶部 `⌘K` 意图栏、显式 `SUGGESTED · UNAPPLIED`、本地规则开关与诚实 `unsupported_hints` 提示 | 默认 100% 离线规则；可选的 OpenAI/Ollama 接口只接收提示词文本与可选尺寸 |

### CLI 与 API 速查（`v0.6.0`）

```sh
# 单图或批量目录按目标体积压缩（--target-kb）并启用发布前门禁
pixelpatch apply -i raw.jpg -o ready.jpg --preset clean-product --target-kb 300 --overwrite
pixelpatch batch --input-dir ./raw --output-dir ./dist --preset clean-product --format jpeg --target-kb 500 --audit-profile web-delivery --fail-on fail --gate-before-publish

# 社媒 / 摄影比例裁切（1:1、3:4、4:5、4:3、3:2、2:3、16:9、9:16）与电商白底方图
pixelpatch apply -i photo.jpg -o cover.jpg --center-crop 3:4 --target-kb 500
pixelpatch apply -i photo.png -o mkt.png --pad-square 1080 --pad-percent 8

# 发送方：使用新建的空输出目录（不要混用上面示例的 ./dist），报告写在该目录之外。
# 发送 ./handoff-out 时保留子目录结构；handoff-report.json 通过另一条可信渠道发送。
pixelpatch batch -i ./raw -o ./handoff-out --recursive --preset clean-product --audit-report ./handoff-report.json --include-delivery
# 接收方：解压到 ./received 并保持相同子目录，再用可信报告核验
pixelpatch verify-delivery --report ./handoff-report.json --root ./received --issues-only
```

<details>
<summary><strong>行为边界、容错细节与本地 Studio HTTP API（<code>127.0.0.1</code>）</strong></summary>

- **提示词与默认尺寸**：`suggest` 可直接接收文字或使用 `--prompt`，`apply`、`batch` 和 `export-pack` 需用 `--prompt`；`--recipe`、`--preset`、`--prompt` 三者互斥。小红书 `3:4` 默认 `1080×1440`，抖音 `9:16` 默认 `1080×1920`，显式指定尺寸优先（如 `小红书封面 3:4 宽720`）。
- **硬性体积预算**：`--target-kb` 与 `--max-kb` 按 1 KB = 1024 字节计算。`500k`、`0.5MB`、`1.5 MB` 分别对应 `500`、`512`、`1536` KB；预算是硬上限，无法满足时会报错。`--save-recipe` 只保存像素操作，不保存 `--target-kb`，复用配方时请再次传入。
- **批处理续跑**：不加 `--overwrite` 时，`batch` 跳过已有图片，并只读核对当前原图和已有输出的体积增长与内容缩放比例，执行 `--fail-on` 门禁。任一图片无法读取或解码时，审计将该项标为失败，批处理仍将其计入跳过数。原地批处理必须指定 `--overwrite`。任一图片处理失败时，原地批处理会在写回前放弃所有暂存更改。输出到其他目录时，成功项仍可写出，失败项单独报告。
- **源目录锁**。在 Unix 和 Windows 上，`batch`、`apply` 和 `export-pack` 使用非阻塞源目录锁。读取可以共享锁，原地批处理和 `apply --overwrite` 需要独占锁。同一源目录的 `apply --overwrite` 任务请串行执行，即使目标是不同目录中的新文件。Windows 按卷和目录文件 ID 协调本机进程，暂存前拒绝覆盖只读文件。避免其他机器或工具同时修改文件。
- **活跃或未完成的事务**。PixelPatch 先暂存全部输出，再逐个原子重命名。覆盖需要目标文件系统支持硬链接。重命名失败时会尝试回滚。扫描会跳过已验证的事务数据。中断后可能留下有效的 `preparing` 标记。若可能已部分发布，即使输出到其他位置，也会阻止继续处理受影响的源目录。
- **锁或事务错误后的重试**。先等待所有写入进程退出。若进程正常退出、事务目录已消失且原件和目标核对无误，只重试失败项。若进程异常退出、文件状态不符或仍有事务残留，请停止操作，在原处保留原件、输出和整个事务目录。
- **手动恢复**。仅在确认发生中断并对照原件和输出核实可信备份后，才考虑手动恢复受影响的文件。保持事务目录完整。`old/` 目录可能不存在或为空。同名文件、空占位文件和硬链接无法证明备份来源。标记无效，或无标记的 `.pixelpatch-XXXXXX` 目录同时含有 `new/` 和 `old/` 且任一非空时，扫描会停止。若其中是用户照片或来源不明，请保留原状并另行核对文件清单。
- **目标已存在**。优先选择新路径。等待无法解决同名冲突。只有核对目标并确认要替换它后，才使用 `--overwrite`。
- **CLI 输出保护**：发布文件前，PixelPatch 会检查输入（含配方）、图片、批处理跳过项、变体、拼图和报告是否存在路径别名或硬链冲突。新文件名通过在目标文件系统的临时目录中独占创建来检测别名。冲突时退出，不发布任何产物。替换已有文件须显式传入 `--overwrite`，包括 `sample`、`suggest -o`、`--save-recipe`、`--report` 和 `--audit-report`。仅 `apply` 和 `batch` 允许原地编辑对应原图。续跑时给报告和拼图指定新路径，即可继续跳过已处理的图片。质量门槛仍可能在写入有效输出后返回非零状态。原地批处理遇到指向同一文件的两个输入时，会同时列出两条路径。请改用独立输出目录，或先备份两条路径，再确认两份副本相互独立后重试。
- **目录软链**：`batch`、`audit` 和 `contact-sheet` 扫描时跳过目录内的文件软链和目录软链。直接指定的输入路径可以是软链。输出文件本身不能是软链。批处理和导出包拒绝通过目标根目录下的软链子目录写入。命令运行期间请保持目录结构稳定。
- **严格校验**：手机 JPEG EXIF 方向（`1–8`）在解码阶段自动旋正。完全不支持的指令在执行时报错（`suggest` 返回 `unsupported_hints`）。格式与后缀冲突、图片与配方路径冲突、未传 `--overwrite` 写回输入目录、递归模式输出到输入子目录均会显式报错。
- **本地 Studio HTTP API（`127.0.0.1`）**：
  - `POST /api/suggest`：返回 `recipe`、`status: "suggested_not_applied"`、`confidence`、`rationale`、`suggested_target_kb`、`suggested_format` 与 `unsupported_hints`（按需）。
  - `POST /api/process` 与 `POST /api/batch`：支持 multipart 字段 `target_kb`（`1..=50000`）、`quality`（`1..=100`）、`format`（`png|jpeg|webp`）与严格校验的 `recipe` JSON（拼错字段如 `"radus"` 直接报错）。
  - 所有 `POST /api/*` 仅接受 Studio 页面本身或不带 `Origin` 的客户端（`curl`、脚本），其他来源（含 `127.0.0.1` 其他端口）返回 HTTP `403`。

</details>

<details>
<summary><strong>全部 CLI 参数</strong>（与 <code>pixelpatch &lt;命令&gt; --help</code> 一致）</summary>

- **修图参数**（`apply`、`batch`、`export-pack`）：`--exposure`（EV，-4..4）、`--brightness`（-1..1）、`--contrast`（-1..1）、`--saturation`（-1..2）、`--temperature`（-1 偏冷..1 偏暖）、`--sharpen`（0..3）及 `--sharpen-radius`（0.5..5，默认 1.1）、`--grayscale`、`--auto-level [裁剪百分比]`（默认 1.0）、`--resize WxH` 或单个最长边并配合 `--fit contain|cover|exact`、`--crop X,Y,W,H`、`--center-crop W:H`、`--pad-square 尺寸` 及 `--pad-percent`（0..35，默认 8）、`--keep-metadata`。
- **输出**：`--format png|jpeg|webp`、`--quality`（JPEG 1..100，默认 90）、`--target-kb`（`apply`、`batch`）、`--overwrite`、`--save-recipe`（`apply`）、`--json`。
- **审计门禁与保护**（`batch`、`export-pack`）：`--audit-profile`、`--max-kb`、`--min-width`、`--min-height`、`--max-upscale`（如 `1.0` 表示禁止放大）、`--require-alpha`（透明原图被压成不透明时判失败）、`--audit-report`、`--fail-on warn|fail`、`--gate-before-publish`（达到门槛时在提交前拦截全部产物）。`batch` 还支持 `--verify-existing`、`--fail-on-incomplete-publish`、`--include-delivery`（需配合 `--audit-report`）与 `--issues-only`（与 `--json` 互斥）。独立 `audit` 使用 `--profile`、`--report`、`--recursive`、`--allow-metadata`（仍含元数据的图片不判失败），以及同样的体积与尺寸参数。
- **`verify-delivery`**：`--report <文件>`（可信的 `batch --include-delivery --audit-report`）、`--root <目录>`、`--issues-only`（与 `--json` 互斥）、`--json`。
- **`contact-sheet`**：`--columns`（1..8，默认 4）、`--tile-size`（64..1024 px，默认 260）。联系表固定为 PNG，输出路径必须以 `.png` 结尾。CLI `contact-sheet` 与 `batch --contact-sheet` 单张最多排版 256 张（`batch` 断点续跑时也会包含已跳过的已有输出），超出上限会打印提示。
- **`suggest`**：`--local-only`（单次忽略 `PIXELPATCH_AI_*`，与 `--ai-url`、`--ai-model`、`--ai-key` 互斥）、`--ai-url`、`--ai-model`、`--ai-key`（或环境变量 `PIXELPATCH_AI_URL`、`PIXELPATCH_AI_MODEL`、`PIXELPATCH_AI_KEY`）用于可选接口，该接口只接收提示词文本与可选尺寸；`-o/--output` 保存配方。
- **`version` 与 `doctor`**：`--json` 输出机器可读的 `version`、`build_commit`、`build_tracked_dirty` 与 `capabilities`；`doctor` 同时检测 `PATH` 覆盖冲突而不执行其他副本。
- **`serve`**：`--host`（默认 `127.0.0.1`）、`-p/--port`（默认 7860，`0` 自动选空闲端口）。

</details>

---

## 实测性能与测法

以下数据使用 [`scripts/benchmark.py`](scripts/benchmark.py) 在 **Apple Silicon (`Darwin arm64`)**、**`rustc 1.101.0`** 环境下，直接实测 `cargo build --release --locked`（`lto = "thin"`、`strip = true`）编译出的 `./target/release/pixelpatch`（`v0.6.0`）：

- **本地二进制体积**为 **6.49 MiB**（6,807,312 字节），按上述构建产物的文件大小计量。
- **测量方法**：每个用例先执行 1 次预热，再连续实测 **5 次取中位数**；测试输入均由 `pixelpatch sample` 确定性生成。总耗时包含进程启动、PNG 解码、像素处理、SSIM+PSNR 指标计算、审计检查与编码写盘；峰值常驻内存（Peak RSS）通过 `/usr/bin/time -l` 读取 `maximum resident set size`。内部耗时取报告的 `total_duration_ms` 中位数，独立审计无此字段。

| 测试负载 | 输入 → 输出 | 体积变化 | 中位总耗时 | 内部耗时中位数 | 峰值内存 (RSS) |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **43.99 ms** | **22.60 ms** | **11.6 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **138.03 ms** | **118.01 ms** | **37.6 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` 白底方图 PNG | `401.1 KB → 202.0 KB`（`-49.6%`） | **138.24 ms** | **117.43 ms** | **57.3 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` 黑白扫描 PNG | `401.1 KB → 414.2 KB` | **147.84 ms** | **116.33 ms** | **37.5 MiB** |
| `social-avatar` | `1920×1080` → `512×512` 头像 PNG | `401.1 KB → 106.9 KB`（`-73.3%`） | **52.36 ms** | **30.22 ms** | **37.2 MiB** |
| `export-pack` + `audit` + 联系表 | `1920×1080` → 3 规格 + 联系表 + 审计 JSON | `ecommerce-pack` + `ecommerce` 门禁 | **456.45 ms** | **399.09 ms** | **106.9 MiB** |
| `audit`（独立只读审计） | 3 图目录 → 质量报告 JSON | 只读扫描（不重编码） | **9.26 ms** | — | **9.0 MiB** |

本地复现命令：

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## 隐私与安全边界

- **图片不上传外部服务**：所有解码、EXIF 旋正、像素变换、目标体积压缩、质量审计与编码都在运行 PixelPatch 的机器的 Rust 内存中完成。工作台只通过 HTTP 把图片发给 `pixelpatch serve` 进程。该进程默认只绑定 `127.0.0.1`；如用 `--host` 绑定非回环地址，图片会传到该地址，且不再检查 `Host`。回环监听时拒绝外部 `Host`（防 DNS 重绑定）。服务端无持久化状态，跨域 `POST /api/*` 返回 HTTP `403`（防 CSRF），并发任务上限 2 个以稳控峰值内存。
- **元数据**默认剥离；仅同格式原样透传时 `--keep-metadata` 才能保留元数据，重新编码时会发出警告。
- **可选纯文本 AI 端点**：如主动配置 `PIXELPATCH_AI_URL`（支持本地 Ollama 或任意 OpenAI 兼容接口），仅向该端点发送自然语言提示词与可选宽高数字，**不发送图像像素**，出错自动回退至离线规则。
- **SHA-256 校验**：每个 GitHub Release 均附带独立 `.sha256` 与汇总 `checksums.txt`。

## 支持平台与已知边界

- **预编译目标**：`aarch64-apple-darwin`、`x86_64-apple-darwin`、`x86_64-unknown-linux-gnu`、`x86_64-pc-windows-msvc`（社区未签名二进制，通过 SHA-256 校验；也支持 `cargo install` 从源码编译）。
- **输入格式**：PNG、JPEG、WebP、BMP、GIF。HEIC/HEIF 与 AVIF 会明确报错并给出转 JPEG 命令（`batch` 计为失败而非静默跳过）。超过 2 亿像素的图片在解码前被拒绝以保护内存。
- **WebP 与动图**：纯 Rust `image-webp` 无损导出保持零 C 依赖；动图重新编码仅处理首帧并提示。Web 端 `/api/batch` 与 `/api/audit` 单次上限 24 张（海量目录请使用 CLI）。
- **不吹牛的诚实能力边界（`unsupported_hints`）**：不包含 AI 人像抠图、证件照换底色、文生图/重绘、图层蒙版或 PSD 编辑。输入 `证件照换蓝底` 会直接返回 `unsupported_hints` 并禁用应用按钮，绝不胡改像素：

![PixelPatch v0.6.0 工作台输入证件照换蓝底时展示 unsupported_hints 诚实提示，明确说明不含 AI 人像分割模型且不改动原图](docs/studio-unsupported-hint.png)

---

## 常见问题 (FAQ)

<details>
<summary><strong>PixelPatch 会把我的照片上传到云端或大模型吗？</strong></summary>

不会。CLI 处理图片时不发起网络请求。工作台只把图片发给 `pixelpatch serve` 进程，该进程默认只监听本机回环 `127.0.0.1`；如用 `--host` 绑定到其他地址，图片会传到运行服务的那台机器。只有主动配置 `PIXELPATCH_AI_URL`（如本机 Ollama 或 OpenAI 兼容接口）时，才会发送文本提示词和可选尺寸，不发送图片字节。

</details>

<details>
<summary><strong>它支持 AI 抠图、证件照换蓝底或 Photoshop 图层吗？</strong></summary>

不支持。PixelPatch 的定位是极快、确定性、纯 CPU 的本地修图与交付管线——专注色阶曝光清理、去灰提亮、白底留白电商方图（`pad_square`）、文档扫描增强、`--target-kb` 体积压缩、EXIF 旋正剥离、多尺寸导出包与 CI 质量门禁。输入 `证件照换蓝底` 会触发诚实的 `unsupported_hints` 提示，正因不捆绑数 GB 模型权重，macOS arm64 本地构建的 CLI + Web Studio 才能压在 6.49 MiB 并以毫秒级响应。

</details>

<details>
<summary><strong><code>--target-kb</code> 是怎么把图片精准压到指定 KB 以内的？</strong></summary>

输出 JPEG 时，纯 Rust 引擎会对 JPEG 质量（`1..=100`）做确定性二分搜索，优先在体积预算内保留最高画质；若仅靠质量无法压进目标体积，再按比例安全缩放。输出无损 PNG/WebP 时则在保持无损编码前提下按需等比缩小。如果缩至 1×1 仍超出预算，命令会报错。

</details>

<details>
<summary><strong>怎么在 CI 中自动拦截体积超标或带 EXIF 的图片？</strong></summary>

直接运行 `pixelpatch audit --input ./dist-images --profile ecommerce --fail-on fail --json`（或在 `export-pack` / `batch` 中附加 `--audit-profile ecommerce --fail-on fail`）。一旦触发体积超限、最小尺寸不足、过度放大或 EXIF/XMP 元数据残留，进程即返回非零退出码阻断流水线。

</details>

<details>
<summary><strong>预编译二进制为什么提示未签名？</strong></summary>

目前 GitHub Release 的预编译包为社区未签名构建，但均提供 `checksums.txt` SHA-256 校验。如果你偏好完全自编译，可直接运行 `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.6.0 --locked`。

</details>

---

## Star History

<a href="https://api.star-history.com/svg?repos=wnzai/pixelpatch&type=Date">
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
- [**wnzai/unrattle**](https://github.com/wnzai/unrattle) — 将 Anthropic 的 Rattle 语言（`.rt`）转译为标准 Rust Cargo 工程，支持浏览器 WASM 与离线 CLI 逐行诊断迁移阻断点（[unrattle.online](https://unrattle.online)）。

## 开源协议

本项目采用 [MIT License](LICENSE-MIT) 与 [Apache License, Version 2.0](LICENSE-APACHE) 双协议开源，可任选其一使用。
