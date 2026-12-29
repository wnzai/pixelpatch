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

**毫秒级本地修图、电商白底方图、目标体积压缩与交付质检——绝不重绘商品文字、零上传、无需下载数 GB 模型，macOS arm64 本地构建仅 6.06 MiB 的单二进制（内置 CLI + 浏览器工作台）。**

[![CI](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml/badge.svg)](https://github.com/wnzai/pixelpatch/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/wnzai/pixelpatch?color=0A0A0A)](https://github.com/wnzai/pixelpatch/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A.svg)](#开源协议)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-0A0A0A.svg)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-0A0A0A.svg)](#支持平台与已知边界)
[![Zero Upload](https://img.shields.io/badge/pixels-100%25%20localhost-0A0A0A.svg)](#隐私与安全边界)

**[产品官网](https://wnzai.github.io/pixelpatch/?lang=zh)** · **[为什么不用生成式 AI？](#为什么不用生成式-ai-修图)** · **[30 秒上手](#30-秒上手)** · **[真实前后对比墙](#真实前后对比墙纯-rust-实跑输出)** · **[实测性能](#实测性能与测法)** · **[常见问题](#常见问题-faq)** · **[English](README.md)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mac-studio-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/mac-studio-light.png" />
  <img alt="PixelPatch v0.5.1 本地浏览器工作台实拍截图，展示前后分屏对比、离线中文配方历史与实时版本化 JSON 管线" src="docs/mac-studio-light.png" width="100%" />
</picture>

*`pixelpatch serve`（`v0.5.1`，1440px 桌面端）真实本地无头截屏，随 GitHub 亮暗主题自动切换：前后拖拽分屏对比、离线中英文配方管线、非破坏撤销重做历史与实时 `version: 1` JSON。*

> **macOS arm64 本地构建 6.06 MiB** · **0 字节上传** · **比特级一致 JSON 配方** · **目标体积压缩（`--target-kb`）** · **EXIF 自动旋正并剥离** · **`⌘V` 剪贴板粘贴** · **多尺寸导出包 / 联系表 / CI 质量门禁**

### v0.5.1 更新

- **批处理续跑**会对跳过的已有输出执行与新写入文件相同的 `size_growth` 检查。未放大内容时，若输出超过 64 KiB 且大于原图体积的两倍，就会产生警告。即使全部跳过，`--fail-on warn` 也会返回退出码 1。
- 审计以续跑时的源图为准，并依据当前配方估算内容缩放比例。输入或设置改变后，审计结果也可能变化。需要重新生成时，请使用新目录或指定 `--overwrite`。
- **安装测试**新增 Linux 和 Windows 公网安装及升级的 CI 验证。安装脚本保持原样。

---

## 为什么不用生成式 AI 修图？

日常 90% 的交付修图需求——商品图去灰提亮、电商 `1080×1080` 白底方图、暗淡文档转清晰扫描、小红书 `3:4` 封面压到 `500KB` 以内——交给扩散模型重绘反而**越修越糟**。

| 真实痛点 | 生成式 AI 修图 | PixelPatch（纯 Rust 引擎） |
| --- | --- | --- |
| **商品文字与细节** | 重绘像素，包装文字变形、Logo 扭曲、边缘发虚 | **确定性像素运算**——绝不重绘、绝不篡改任何文字与细节 |
| **隐私与安全** | 原图上传第三方云端 GPU，存在泄密风险 | **0 字节上传**——100% 本机 `127.0.0.1` 内存处理，默认剥离 EXIF/GPS |
| **体积与速度** | 动辄下载数 GB 模型权重、吃显卡、等数秒出图 | **6.06 MiB 单二进制**（macOS arm64），纯 CPU 毫秒级出图 |
| **批量可复现性** | 每次抽卡结果不同，难以接入脚本与 CI 流水线 | **比特级可复现 `version: 1` JSON 配方**——同输入同配方逐字节一致 |

---

## 真实工作台演示（⌘V 粘贴 → 输入中文意图 → 应用 → 导出）

在 `pixelpatch serve` 中直接按 `⌘V` 粘贴剪贴板图片（或拖入文件），输入中文 `去灰提亮，做成电商白底方图`，先审阅仅含 `pad_square`、不裁切商品边缘的 `SUGGESTED · UNAPPLIED` 建议配方，确认后由纯 Rust 确定性执行、分屏检查并一键导出——全程零字节离开 `127.0.0.1`：

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/studio-demo-dark.webp" />
  <source media="(prefers-color-scheme: light)" srcset="docs/studio-demo.webp" />
  <img alt="PixelPatch v0.5.1 真实操作演示：⌘V 粘贴图片、输入去灰提亮做成电商白底方图、审阅不裁切白底方图配方建议、应用并分屏对比后导出" src="docs/studio-demo.webp" width="100%" />
</picture>

---

## 30 秒上手

### 1. 安装

安装脚本默认下载最新正式版，Cargo 命令从固定的 `v0.5.1` 标签编译。正式版支持普通批处理续跑、标准审计 JSON 和当前页面的编号草稿。完整批次 ZIP 等[固定预览功能](#试用固定预览功能)需单独构建。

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
cargo install --git https://github.com/wnzai/pixelpatch --tag v0.5.1 --locked
```

**升级**时先退出正在运行的 PixelPatch，再运行对应平台的安装命令。使用 Cargo 时，在上面的命令末尾加上 `--force`。运行 `pixelpatch --version` 查看版本号。已保存的 `version: 1` JSON 配方可直接复用。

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

# 5. 启动内嵌零上传浏览器工作台（支持拖拽与 Cmd/Ctrl+V 剪贴板粘贴）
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

## 试用固定预览功能

正式版 `v0.5.1` 和下方固定预览都显示 `0.5.1`。正式版没有「下载本批完整 ZIP」，固定预览 `fb46aa3ac531c3dfb7cf41885e61c45253c94a0d` 包含完整套图 ZIP、本地规则建议与写前保护。

在 macOS 或 Linux 上安装 Git 和 Rust 1.88+，从任意目录完整执行下面的命令。若仍在旧预览目录，先用 Ctrl+C 停止旧服务。每次执行都会在新临时目录中检出固定提交并运行其中的程序，保留正式安装和旧预览。退出服务后，终端仍在这次的新源码目录。

```sh
work=$(mktemp -d) &&
git clone --no-checkout https://github.com/wnzai/pixelpatch.git "$work/source" &&
cd "$work/source" &&
git checkout --detach fb46aa3ac531c3dfb7cf41885e61c45253c94a0d &&
cargo build --release --locked --target-dir target &&
./target/release/pixelpatch batch --help | grep -F -- '--verify-existing' &&
mkdir -p "$work/input/a" "$work/input/b" "$work/out/a" &&
./target/release/pixelpatch sample -o "$work/input/a/cover.png" --width 96 --height 72 &&
cp "$work/input/a/cover.png" "$work/input/b/cover.png" &&
cp "$work/input/a/cover.png" "$work/out/a/cover.png" &&
./target/release/pixelpatch batch -i "$work/input" -o "$work/out" --recursive > "$work/batch.txt" &&
grep -F -- '[skipped] a/cover.png' "$work/batch.txt" &&
grep -F -- '[written] b/cover.png' "$work/batch.txt" &&
./target/release/pixelpatch serve --port 0
```

确认帮助列出 `--verify-existing`，批处理显示 `[skipped] a/cover.png` 和 `[written] b/cover.png`。示例将同一张样图复制到两个输入目录，只预先放入第一张输出。再打开工作台打印的地址。历史面板应提供「开启标签页草稿」。在独立文件审计中选择图片并运行审计后，应看到「下载含原序号的审计 JSON」。

在「本地批处理」中选择示例生成的 `$work/input/a/cover.png`，点击「处理并审计」。处理成功后，结果区应出现「下载本批完整 ZIP」。点击一次后在浏览器中确认下载，解压检查图片、审计 JSON 和联系表。

### 单次建议仅用本地规则

固定预览和当前 `main` 构建支持 `--local-only`。正式版 `v0.5.1` 不含此选项。可从任意目录执行以下命令，包括固定预览目录。命令会在新的临时目录构建并检查该程序，再运行示例，保留原安装和固定预览。

如果已执行上面的固定预览构建并保留 `$work`，可直接复用该隔离二进制，无需再次 clone 或编译：

```sh
"$work/source/target/release/pixelpatch" suggest "提亮" --local-only --json
```

只有尚未构建固定预览，或已关闭原终端时，才选择下面的独立路径。

```sh
next=$(mktemp -d) &&
git clone --no-checkout https://github.com/wnzai/pixelpatch.git "$next/source" &&
cd "$next/source" &&
git checkout --detach fb46aa3ac531c3dfb7cf41885e61c45253c94a0d &&
cargo build --release --locked --target-dir "$next/target" &&
"$next/target/release/pixelpatch" suggest --help | grep -F -- '--local-only' &&
"$next/target/release/pixelpatch" suggest "提亮" --local-only --json
```

本次调用忽略环境变量 `PIXELPATCH_AI_URL`、`PIXELPATCH_AI_MODEL` 和 `PIXELPATCH_AI_KEY`。也可用 `--prompt` 传入提示词。若同时传入 `--ai-url`、`--ai-model` 或 `--ai-key`，命令会在发起请求或写入文件前退出。后续调用省略该选项即可沿用原配置。`apply --prompt` 始终使用本地规则。工作台开关仅作用于当前页面。

### 核验已有输出

**终端批处理状态**按相对于源目录的路径列出每张图。第一个标签表示质量审计结果，第二个表示本次交付状态。例如 `[FAIL] [written] a/cover.png` 表示图片已写入，但未通过审计。 `[skipped]` 表示保留已有文件，`[verified]` 表示已有文件的字节核验通过，`[not written]` 表示处理失败。严格模式撤销发布时，受影响的图片标为 `[not published]`。普通终端在 stderr 逐项列出所有处理错误。使用 `--json` 时，完整错误见 stdout 的 `items[].error`。

**核验已有输出**：原图或设置可能变化时，可用 `batch --verify-existing`。PixelPatch 按当前原图、解析后的配方、输出格式、JPEG 质量和体积预算重新处理，逐字节比对已有输出。匹配只说明当前结果一致，不同原图或配方也可能生成相同字节。每张图都需完整处理和编码，体积预算可能触发多次编码。匹配项计入跳过数，JSON 中的 `verified_existing` 给出匹配数量。字节差异、读取或处理失败会逐项提示并以非零状态退出，放弃本次暂存的全部图片、联系表和报告。核验成功后补写缺失的图片。重试时保留旧文件，只需为错误提示中列出的选项（`--contact-sheet` 或 `--audit-report`）指定新路径。两者都已存在时，例如改用 `--contact-sheet retry.png --audit-report retry.json`。此选项与 `--overwrite` 互斥，质量门禁默认在发布后执行。

**批处理输出可能只发布了一部分**。暂存前，若图片目标目录中有已验证且进入发布阶段的事务，CLI 会在标准错误流提示。普通续跑、`--overwrite` 和 `--json` 均会收到提示。目录里可能混有新旧图片，跳过已有文件不代表已核验。`--verify-existing` 会逐项比较已有文件与当前处理结果，并报告差异。先等待其他写入进程退出。若进程异常或事务仍有残留，请保留现场，使用可信副本在新输出目录恢复。明确指定覆盖时，本次运行仍可替换文件。

**可选写前保护**。固定预览和当前 `main` 构建都可给 `batch` 加上 `--fail-on-incomplete-publish`，可与 `--overwrite` 或 `--verify-existing` 一起使用。预检若在本批图片的实际目标目录发现有效发布标记，命令会以退出码 1 停止，此时尚未暂存图片、补写缺件、覆盖文件或写入联系表和报告。使用 `--json` 时，这类拒写会在标准输出返回一个对象，例如 `{"error":"incomplete_publish","transaction_paths":["/work/out/.pixelpatch-ABC123"],"published":false}`。事务目录路径按顺序列出，恢复指引写入标准错误流。此选项只检查预检时的状态，无法阻止其他进程后续写入。未启用时仍只提示警告。

**发布前质量门禁**。固定预览和当前 `main` 构建支持 `batch --gate-before-publish --fail-on warn` 或 `--fail-on fail`，正式版 v0.5.1 不含此选项。请用运行程序的 `batch --help` 确认。默认情况下，`--fail-on` 在发布后检查质量，退出码 1 时旧目标或原地原图可能已被替换。启用后，审计在提交前执行。达到门槛时放弃整批，包括新图、补件、覆盖、报告和联系表。`warn` 在警告或失败时停止，`fail` 仅在失败时停止。跳过的图片也可能触发门禁。

使用 `--json` 时，质量门禁拒写返回 `"error":"quality_gate"`、`"published":false`、`succeeded: 0`，`not_published` 记录未发布的图片数量。审计保留逐项原因，`failed` 统计处理失败项。发布残留保护仍返回 `incomplete_publish`。严格核验失败时优先保留逐项错误并中止。

**工作台完整套图 ZIP**。用固定预览或当前 `main` 构建生成单图套图后，点击「下载完整套图 ZIP」。正式版 v0.5.1 不含此入口。离线时也可一次请求所有已生成规格，包括未达标和被筛选隐藏的图片，以及审计 JSON 和可用联系表。建议名和包内目录按模板、页面和生成轮次区分，同一结果重复下载名称一致。整包上限为 64 MiB，计入文件名和 ZIP 头部。超限时请分别下载各规格、审计和可用联系表。

**套图质量门禁**。固定预览和当前 `main` 构建支持 `export-pack --gate-before-publish --fail-on warn` 或 `--fail-on fail`。正式版 v0.5.1 不含此选项，请用实际程序的 `export-pack --help` 确认。默认的 `--fail-on` 在发布后检查，退出码 1 时整套旧件可能已被替换。启用后，任一规格达到门槛就停止发布所有规格、联系表和审计报告，即使指定了 `--overwrite`。同名冲突仍须改用新目标或明确授权覆盖。拒写时 `--json` 返回 `"error":"quality_gate"`、`"published":false`、`not_published` 和 `total_output_bytes: 0`。各规格大小及 `rendered_bytes` 表示渲染结果，审计保留逐规格原因。

**查找核验失败的原因**。v0.5.1 不含 `--verify-existing`。固定预览中，核验失败时每张被放弃的图片都报告相同的 `Not published because the verified batch failed`，与真实原因混在一起。当前 `main` 构建会区分两者：stderr 中每个原因只列一次，文件列表标为 `[cause]`，被放弃的图片显示为 `[ROLLBACK]` 行。审计标题显示为 `Quality of verified outputs`，因为它只统计已核验的文件。最后的错误行给出两类计数。只有一个原因时写出它的输出路径，多个原因时最多列出三个输入路径，其余显示为 `(+N more)`。重跑前请处理所有原因，否则下一次仍会停在漏掉的那一项。

如需隐藏通过行和连带回滚行，请把 `pp` 设为当前 `main` 构建的程序，并给批处理命令加上 `--issues-only`。此选项只改变终端显示，并与 `--json` 互斥。固定预览会在写入任何文件前拒绝此选项。

```sh
"${pp:?set pp to a current main build}" batch -i input -o out --recursive --verify-existing --issues-only
```

JSON 中的 `failed` 仍包含连带回滚项，请改读 `verification_abort.errors` 和 `verification_abort.rolled_back`。如果已把当前 `main` 的 `--json` 结果保存为 `result.json`，下面的命令无需重跑批处理，只打印原因：

```sh
python3 -c 'import json,sys; [print(i["input"], "->", i["error"]) for i in json.load(open(sys.argv[1])).get("items", []) if i.get("verification_status") == "error"]' result.json
```

**按原因恢复**：

- **处理出错**，例如 `not a recognized image`：问题在原图或配方，只换输出目录会再次失败。请修复、转换或移出该文件。下方只读审计会列出无法读取的原图，不写入文件，不执行配方，也不比对输出。
- **输出不匹配**（`output bytes differ`）：保留原相册，沿用同一配方和编码参数，指定新的 `--output-dir`，并为需要生成的报告和联系表指定新路径。核验逐字节比较整个编码文件，文件等长也可能不匹配。设置、像素、元数据或压缩方式的变化都可能影响字节，单凭不匹配无法判断原因。对照新旧导出后再决定保留哪一份。
- **两类都有**：先处理原图，再一次性输出到新目录。

下面示例中的 `--resize 61x47 --fit exact --format png` 仅代表原有参数。请沿用失败那次的配方和编码参数。

```sh
"$work/source/target/release/pixelpatch" audit --input input --recursive --allow-metadata
```

```sh
"$work/source/target/release/pixelpatch" batch -i input -o fresh --recursive --resize 61x47 --fit exact --format png --verify-existing --audit-report fresh-report.json --contact-sheet fresh-sheet.png
```

### 标签页草稿

**标签页草稿**默认关闭。在**历史 → 配方 JSON** 中点击**开启标签页草稿**，即可将当前编辑器文本及后续改动保存到此标签页的 `sessionStorage` 中，包括无效 JSON、空白和空文本。保存草稿时不会发起网络请求，也不会从工作台其他位置读取图片、AI 凭据、文件路径或历史记录。编辑器内的所有文字都会保存，请勿输入敏感信息。

在已打开的工作台中，选择「校验并应用 JSON」旁的「载入编辑器原文 (.txt)」，断网也能重新打开 UTF-8 草稿。此操作只替换编辑器原文，可载入空文件、空白、未完成的 JSON 和多行文本。编辑器将换行统一为 LF。若无法按 UTF-8 读取，请保留原件，用文本编辑器另存为 UTF-8 后重试。被替换的未应用文本可通过编号「恢复草稿」找回，离开页面后编号失效。载入会沿用标签页草稿的开关或暂停状态。「加载 .json」会立即校验并应用配方。若要应用 TXT 中的内容，请恢复与本地服务的连接后主动点击「校验并应用 JSON」。

在同一工作台地址刷新后，保存会暂停。点击**恢复并继续保存**可将草稿载入编辑器并继续保存。被替换的编辑内容会作为编号草稿留在当前页面。点击**清除草稿**会删除存储的副本，保留编辑器内容。点击**关闭并清除**会停止保存并删除副本。存储受限、空间已满或草稿损坏时，工作台会显示提示，仍可继续编辑。保存停止后，刷新可能丢失编辑内容或恢复旧副本。请点击「保存编辑器原文 (.txt)」并在刷新前确认文件已写入磁盘，或在编辑器中手动选中原文并复制。「复制」按钮只复制已应用的配方。长期保留配方请保存到磁盘。浏览器通常在关闭标签页时清除存储，但恢复浏览器会话时可能一并恢复。

### 在工作台中分批处理多张图片

在「本地批处理」或「独立文件审计」中展开「查看和调整文件」，即可按选择顺序查看每张图片的原始序号、文件名和体积。移除本批文件后，第一张候补图片会自动补位。恢复文件时会按原始顺序重新排队。

在「独立文件审计」中，「下载审计 JSON」保存标准报告。「下载含原序号的审计 JSON」将完整报告 `report`、从 1 开始的批次号 `batch_number` 和原选图序号 `original_positions` 保存到同一文件。序号与 `report.items` 逐项对应，包含无法读取的图片。手动加入下一批时批次号递增，两种建议名都会加上类似 `-run-2` 的后缀。重试沿用当前批次号，重新选图从 1 开始。两种建议名末尾还会带上本页 12 位标识和本页成功审计的序号，例如 `pixelpatch-audit-report-run-2-1a2b3c4d5e6f-3.json` 与 `pixelpatch-audit-positions-run-2-1a2b3c4d5e6f-3.json`。其他标签页、刷新后、重新选图或重跑的结果都会得到不同的名称，同一结果的普通版与含序号版结尾相同，便于配对。重复下载同一结果或切换语言时名称不变。取消或失败的审计不占用序号。两秒内请求四次审计下载后，按钮下方会提示核对浏览器下载记录，如有缺少稍候再点原按钮。发起下载请求不代表浏览器已保存文件。此提示不提供 ZIP，也不会自动重试。关闭后，请求停顿两秒前不再显示。

**后缀与格式不符**。独立 `audit`、`/api/audit` 和 Studio 的「独立文件审计」在可读文件的实际格式与其文件名后缀不一致时给出 `extension_mismatch` 警告，例如名为 `b.jpg` 的 PNG，或指向 PNG 的软链接 `c.webp`。说明会写明实际格式、当前后缀，并建议改为一个未被占用、扩展名正确的文件名，或转换格式，不会提示替换已有文件。仅比较 `png`、`jpg`/`jpeg`、`webp`、`bmp` 和 `gif`，不区分大小写。无后缀、其他后缀和无法读取的文件不会产生此警告。PixelPatch 不会改名或改写原文件。默认退出码不变，`--fail-on warn` 时返回 1。批处理和套图输出按其文件名对应的格式写入，因此不做此检查。

每次最多处理 24 张。在「本地批处理」中点击「下载本批 ZIP」，即可请求下载本次处理成功的图片。筛选后隐藏的图片、审计有警告或未通过的图片也会打包。工作台会单独列出处理失败的文件。图片 ZIP 不包含这些失败文件、候补文件、联系表和审计 JSON。当前 `main` 构建中，每张结果卡只显示一个状态（「未生成」或审计结果），界面上的质量计数只统计已生成的图片，下载的审计 JSON 仍包含处理失败项。选择「未生成」筛选可列出需要处理的文件，点「显示全部」返回。筛选不影响 ZIP 和下载。重新选图、加入下一批或单项重试时，筛选从「全部」开始。重跑同一批会保留当前筛选，断线后恢复上次结果时也一样。若重跑后筛选没有匹配项，带「显示全部」的提示会出现在下载按钮上方。

在上方固定预览中，点击「下载本批完整 ZIP」可一次请求上述图片、审计 JSON 和可用联系表。全部处理失败时，完整 ZIP 仅含审计 JSON。完整 ZIP 上限为 64 MiB，计入所有文件、文件名和 ZIP 头部。超过上限时，请使用图片分包或逐张下载，再分别下载报告和可用联系表。

每个图片 ZIP 最多包含 64 MiB 的图片数据。总量超过上限时，工作台会按原顺序分包，并显示每包的编号、图片数量和原选图序号范围。请分别点击需要的 ZIP，每包都能独立解压。单张超过 64 MiB 的图片会单独列出，供逐张下载，其余图片仍可打包。没有可打包的图片时，图片 ZIP 按钮会停用。

工作台只在点击时离线生成所选的 ZIP，直接使用已有的输出字节，无需重新编码或上传。图片平铺在 ZIP 根目录，使用 UTF-8 文件名，开头保留首次选图时的序号，手动续批后仍沿用该序号。后续批次的归档建议名包含批次号，例如 `pixelpatch-batch-run-2.zip`。

工作台只能请求下载。清空结果前，请在浏览器的下载记录中确认文件已保存。接着点击「加入下一批并清空当前结果」，再手动启动下一次处理。重新选图会替换整个队列。重新提交期间，旧下载暂时停用。在当前工作台构建中，如果连接失败或成功响应在传输中中断，「本地批处理」和「独立文件审计」会提示此次失败，并允许离线下载同一批文件、相同有效设置下的上次已完成结果。工作台不会自动重试或下载。

重跑时，每个队列最多在当前页面内存中暂留一份上次结果。处理大批次时，旧输出和正在接收的新响应可能同时占用内存。重跑完成后用新结果替换旧结果。调整本批文件、重新选图、切到下一批、改选单项重试或改变实际生效的设置都会清除旧结果，改回也不会恢复。HTTP 413 等服务器错误也会清除旧结果。请在离开本页前下载所需文件。

128 MiB 上限适用于整个 multipart 请求，包括文件名、表单字段和分隔符。仅文件体积就达到上限时，工作台会阻止提交。若服务器返回 HTTP 413，可在当前选择中移除部分文件后重试。

![工作台显示已选 25 张、本批待处理 24 张和第 25 张候补图片](docs/studio-batch-queue-zh.png)

---

## 真实前后对比墙（纯 Rust 实跑输出）

以下每一张 **AFTER** 均为 `./target/release/pixelpatch apply --preset <id>`（`v0.5.1`）在无版权确定性样图上的**真实原始输出**（完整生成脚本见 [`scripts/capture_showcase.mjs`](scripts/capture_showcase.mjs)），零 P 图、零后期修饰：

![PixelPatch v0.5.1 四大内置预设（clean-product、marketplace-square、document-scan、social-avatar）真实前后对比拼图](docs/presets-before-after.png)

| 内置预设 | 核心处理管线 | 尺寸变化 | 体积变化 | Rust 耗时 | CLI 命令 |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | 自动色阶、+0.16 EV 提亮、微对比与边缘锐化 | `1200×800` | `1203.8 KB → 2376.3 KB` | **61.5 ms** | `pixelpatch apply -i in.png -o out.png --preset clean-product` |
| `marketplace-square` | 色调清理 + 居中 `1080×1080` 纯白 `#FFFFFF` 8% 留白（不裁切商品边缘） | `1200×800 → 1080×1080` | `1187.3 KB → 1107.4 KB`（`-6.7%`） | **67.7 ms** | `pixelpatch apply -i in.png -o out.png --preset marketplace-square` |
| `document-scan` | 2.5% 色阶吸附纸白、Rec. 709 黑白、高对比与锐化 | `1200×800` | `571.6 KB → 705.2 KB` | **56.3 ms** | `pixelpatch apply -i in.png -o out.png --preset document-scan` |
| `social-avatar` | 1:1 居中裁切、Lanczos3 缩放至 `512×512` 与通透度微调 | `1200×800 → 512×512` | `1180.9 KB → 566.7 KB`（`-52.0%`） | **24.7 ms** | `pixelpatch apply -i in.png -o out.png --preset social-avatar` |

开箱即用的示例配方文件位于 [`examples/clean-product.json`](examples/clean-product.json)、[`examples/marketplace-square.json`](examples/marketplace-square.json)、[`examples/document-scan.json`](examples/document-scan.json) 与 [`examples/social-avatar.json`](examples/social-avatar.json)。

---

## 移动端工作台、目标体积压缩与交付质量审计

内嵌工作台完整适配 `390px` 移动端视口，与 CLI 共用同一套 Rust 引擎——覆盖分屏对比、小红书 `3:4` 封面提亮去灰 + `<=500KB` 目标体积压缩（实测压至 `407.4 KB` / `-66.2%`）、多尺寸导出包、纯 Rust 联系表与 `PASS`/`WARN`/`FAIL` 质量审计门禁：

<p align="center">
  <img src="docs/iphone-compare.png" alt="PixelPatch v0.5.1 390px 移动端工作台复古相机电商白底方图前后分屏对比截图" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-xhs-targetkb.png" alt="PixelPatch v0.5.1 390px 移动端小红书 3:4 封面修图前后对比与 407.4 KB（-66.2%）实测压缩结果截图" width="265" />
  &nbsp;&nbsp;
  <img src="docs/iphone-export.png" alt="PixelPatch v0.5.1 390px 移动端暗色模式多尺寸导出包、联系表与质量审计卡片截图" width="265" />
</p>

<details>
<summary><strong>展开查看 1440px 桌面端「Export Pack &amp; Audit」全屏视图</strong></summary>

<br />

![PixelPatch v0.5.1 桌面端多尺寸导出包、纯 Rust 联系表与 PASS/FAIL 质量审计卡片截图](docs/studio-batch-screenshot.png)

</details>

---

## 核心能力矩阵（`v0.5.1`）

| 场景 | 命令行 CLI (`pixelpatch`) | 本地浏览器工作台 (`pixelpatch serve`) | 确定性与安全保证 |
| --- | --- | --- | --- |
| **非破坏配方历史** | `--recipe` / `--preset` / `--prompt`（严格互斥校验）+ `--save-recipe` | 撤销/重做（`⌘Z`/`⌘⇧Z`）、历史时间轴回退、导入/导出 `.json` | 版本化 JSON 协议（`version: 1`），Rust 严格校验 |
| **目标体积压缩** | `apply` / `batch` 支持 `--target-kb <KB>`（也可由 `--prompt` 自动建议） | **Target Max Size (KB)** 与 JPEG 质量控制；`/api/process`、`/api/batch` 支持 `target_kb` | 纯 Rust JPEG 质量二分搜索，必要时按比例降分辨率达标 |
| **EXIF 自动旋正与剥离** | 解码自动按 EXIF Orientation（1–8）旋正；默认剥离 EXIF/GPS/IPTC/PNG 文本块 | 上传或粘贴即自动旋正；遥测栏实时显示 `METADATA: Stripped` | 手机竖拍照片不再倒转，同时彻底移除隐私定位信息 |
| **多比例裁切与留白** | `--center-crop` 支持 `1:1`、`3:4`、`4:5`、`4:3`、`3:2`、`2:3`、`16:9`、`9:16` 与 `--pad-square` | Aspect Crop 下拉内置 `3:4 Xiaohongshu`、`9:16 Vertical`、`3:2`、`2:3` 等 | 全链路保留透明通道；不支持的扩展名显式报错不静默吞错 |
| **多尺寸导出包** | `export-pack --template ecommerce-pack \| social-pack \| web-responsive \| document-pack` | 全宽 **Export Pack & Audit** 视图一键生成与下载各规格 | 主配方只执行一次，确定性派生全套交付尺寸 |
| **交付质量审计门禁** | `audit` 及内联 `--audit-profile`、`--max-kb`、`--audit-report`、`--fail-on warn\|fail` | 实时 `PASS`/`WARN`/`FAIL` 卡片、异常筛选、下载 Audit JSON | 纯 Rust 检测过度放大、体积预算、最小分辨率、裁切与 EXIF/XMP/PNG 文本块 |
| **可视化联系表** | `contact-sheet` 及 `batch` / `export-pack` 的 `--contact-sheet` | 在 Export Pack 与 Batch 视图实时渲染并可下载 PNG | 纯 Rust 网格排版，零外部字体或网络请求 |
| **便捷输入与批处理** | `batch --input-dir ... --output-dir ... [--recursive] [--target-kb <KB>]` | 拖图、选文件、全局 **`⌘V` / `Ctrl+V` 剪贴板粘贴**、本地多文件批处理（≤24 张/次） | 原子写入与断点续跑；Web 端纯内存无状态 |
| **中英文离线意图解析** | `suggest "..." --json` / `suggest --prompt "..." --json` | 顶部 `⌘K` 意图栏，显式区分 `SUGGESTED · UNAPPLIED` 与诚实 `unsupported_hints` 提示 | 默认 100% 离线规则；可选仅传文本的 OpenAI/Ollama 接口 |

### CLI 与 API 速查（`v0.5.1`）

```sh
# 单图或批量目录按目标体积压缩（--target-kb）
pixelpatch apply -i raw.jpg -o ready.jpg --preset clean-product --target-kb 300 --overwrite
pixelpatch batch --input-dir ./raw --output-dir ./dist --preset clean-product --format jpeg --target-kb 500 --audit-profile web-delivery --fail-on fail

# 社媒 / 摄影比例裁切（1:1、3:4、4:5、4:3、3:2、2:3、16:9、9:16）与电商白底方图
pixelpatch apply -i photo.jpg -o cover.jpg --center-crop 3:4 --target-kb 500
pixelpatch apply -i photo.png -o mkt.png --pad-square 1080 --pad-percent 8
```

<details>
<summary><strong>行为边界、容错细节与本地 Studio HTTP API（<code>127.0.0.1</code>）</strong></summary>

- **提示词与默认尺寸**：`suggest` 可直接接收文字或使用 `--prompt`，`apply`、`batch` 和 `export-pack` 需用 `--prompt`；`--recipe`、`--preset`、`--prompt` 三者互斥。小红书 `3:4` 默认 `1080×1440`，抖音 `9:16` 默认 `1080×1920`，显式指定尺寸优先（如 `小红书封面 3:4 宽720`）。
- **硬性体积预算**：`500k`、`0.5MB`、`1.5 MB` 分别对应 `500`、`512`、`1536` KB；预算是硬上限，无法满足时会报错。`--save-recipe` 只保存像素操作，不保存 `--target-kb`，复用配方时请再次传入。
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
- **审计门禁**（`batch`、`export-pack`）：`--audit-profile`、`--max-kb`、`--min-width`、`--min-height`、`--max-upscale`（如 `1.0` 表示禁止放大）、`--require-alpha`（透明原图被压成不透明时判失败）、`--audit-report`、`--fail-on warn|fail`。独立 `audit` 使用 `--profile`、`--report`、`--recursive`、`--allow-metadata`（仍含元数据的图片不判失败），以及同样的体积与尺寸参数。
- **`contact-sheet`**：`--columns`（1..8，默认 4）、`--tile-size`（64..1024 px，默认 260）。联系表固定为 PNG，输出路径必须以 `.png` 结尾。CLI `contact-sheet` 与 `batch --contact-sheet` 单张最多排版 256 张（`batch` 断点续跑时也会包含已跳过的已有输出），超出上限会打印提示。
- **`suggest`**：`--ai-url`、`--ai-model`、`--ai-key`（或环境变量 `PIXELPATCH_AI_URL`、`PIXELPATCH_AI_MODEL`、`PIXELPATCH_AI_KEY`）用于可选的纯文本接口；`-o/--output` 保存配方。
- **`serve`**：`--host`（默认 `127.0.0.1`）、`-p/--port`（默认 7860，`0` 自动选空闲端口）。

</details>

---

## 实测性能与测法

以下数据使用 [`scripts/benchmark.py`](scripts/benchmark.py) 在 **Apple Silicon (`Darwin arm64`)**、**`rustc 1.100.1`** 环境下，直接实测 `cargo build --release --locked`（`lto = "thin"`、`strip = true`）编译出的 `./target/release/pixelpatch`（`v0.5.1`）：

- **本地二进制体积**为 **6.06 MiB**（6,358,800 字节），按上述构建产物的文件大小计量。
- **测量方法**：每个用例先执行 1 次预热，再连续实测 **5 次取中位数**；测试输入均由 `pixelpatch sample` 确定性生成。总耗时包含进程启动、PNG 解码、像素处理、SSIM+PSNR 指标计算、审计检查与编码写盘；峰值常驻内存（Peak RSS）通过 `/usr/bin/time -l` 读取 `maximum resident set size`。内部耗时取报告的 `total_duration_ms` 中位数，独立审计无此字段。

| 测试负载 | 输入 → 输出 | 体积变化 | 中位总耗时 | 内部耗时中位数 | 峰值内存 (RSS) |
| --- | --- | --- | --- | --- | --- |
| `clean-product` | `760×500` → `760×500` PNG | `128.0 KB → 144.6 KB` | **43.82 ms** | **24.63 ms** | **11.6 MiB** |
| `clean-product` | `1920×1080` → `1920×1080` PNG | `401.1 KB → 433.0 KB` | **153.08 ms** | **132.55 ms** | **37.5 MiB** |
| `marketplace-square` | `1920×1080` → `1080×1080` 白底方图 PNG | `401.1 KB → 202.0 KB`（`-49.6%`） | **148.23 ms** | **127.93 ms** | **57.2 MiB** |
| `document-scan` | `1920×1080` → `1920×1080` 黑白扫描 PNG | `401.1 KB → 414.2 KB` | **141.22 ms** | **120.07 ms** | **37.4 MiB** |
| `social-avatar` | `1920×1080` → `512×512` 头像 PNG | `401.1 KB → 106.9 KB`（`-73.3%`） | **53.59 ms** | **32.90 ms** | **37.0 MiB** |
| `export-pack` + `audit` + 联系表 | `1920×1080` → 3 规格 + 联系表 + 审计 JSON | `ecommerce-pack` + `ecommerce` 门禁 | **473.36 ms** | **430.70 ms** | **104.7 MiB** |
| `audit`（独立只读审计） | 3 图目录 → 质量报告 JSON | 只读扫描（不重编码） | **11.40 ms** | — | **8.9 MiB** |

本地复现命令：

```sh
cargo build --release --locked
python3 scripts/benchmark.py
```

---

## 隐私与安全边界

- **图片零上传**：所有解码、EXIF 旋正、像素变换、目标体积压缩、质量审计与编码都在本机 Rust 内存中完成。`pixelpatch serve` 默认只绑定 `127.0.0.1` 且服务端无持久化状态，回环监听拒绝外部 `Host`（防 DNS 重绑定），跨域 `POST /api/*` 返回 HTTP `403`（防 CSRF），并发任务上限 2 个以稳控峰值内存。
- **元数据**默认剥离；仅同格式原样透传时 `--keep-metadata` 才能保留元数据，重新编码时会发出警告。
- **可选纯文本 AI 端点**：如主动配置 `PIXELPATCH_AI_URL`（支持本地 Ollama 或任意 OpenAI 兼容接口），仅发送自然语言提示词与可选宽高数字，**绝不发送图像像素**，出错自动回退至离线规则。
- **SHA-256 校验**：每个 GitHub Release 均附带独立 `.sha256` 与汇总 `checksums.txt`。

## 支持平台与已知边界

- **预编译目标**：`aarch64-apple-darwin`、`x86_64-apple-darwin`、`x86_64-unknown-linux-gnu`、`x86_64-pc-windows-msvc`（社区未签名二进制，通过 SHA-256 校验；也支持 `cargo install` 从源码编译）。
- **输入格式**：PNG、JPEG、WebP、BMP、GIF。HEIC/HEIF 与 AVIF 会明确报错并给出转 JPEG 命令（`batch` 计为失败而非静默跳过）。超过 2 亿像素的图片在解码前被拒绝以保护内存。
- **WebP 与动图**：纯 Rust `image-webp` 无损导出保持零 C 依赖；动图重新编码仅处理首帧并提示。Web 端 `/api/batch` 与 `/api/audit` 单次上限 24 张（海量目录请使用 CLI）。
- **不吹牛的诚实能力边界（`unsupported_hints`）**：不包含 AI 人像抠图、证件照换底色、文生图/重绘、图层蒙版或 PSD 编辑。输入 `证件照换蓝底` 会直接返回 `unsupported_hints` 并禁用应用按钮，绝不胡改像素：

![PixelPatch v0.5.1 工作台输入证件照换蓝底时展示 unsupported_hints 诚实提示，明确说明不含 AI 人像分割模型且不改动原图](docs/studio-unsupported-hint.png)

---

## 常见问题 (FAQ)

<details>
<summary><strong>PixelPatch 会把我的照片上传到云端或大模型吗？</strong></summary>

绝对不会。默认状态下 100% 离线运行，无任何外网请求。即使你主动配置了 `PIXELPATCH_AI_URL`（如本机 Ollama 或 OpenAI 兼容接口），也只传输文本提示词和可选尺寸字符串，图片字节永远不会离开你的电脑。

</details>

<details>
<summary><strong>它支持 AI 抠图、证件照换蓝底或 Photoshop 图层吗？</strong></summary>

不支持。PixelPatch 的定位是极快、确定性、纯 CPU 的本地修图与交付管线——专注色阶曝光清理、去灰提亮、白底留白电商方图（`pad_square`）、文档扫描增强、`--target-kb` 体积压缩、EXIF 旋正剥离、多尺寸导出包与 CI 质量门禁。输入 `证件照换蓝底` 会触发诚实的 `unsupported_hints` 提示，正因不捆绑数 GB 模型权重，macOS arm64 本地构建的 CLI + Web Studio 才能压在 6.06 MiB 并以毫秒级响应。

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

目前 GitHub Release 的预编译包为社区未签名构建，但均提供 `checksums.txt` SHA-256 校验。如果你偏好完全自编译，可直接运行 `cargo install --git https://github.com/wnzai/pixelpatch --tag v0.5.1 --locked`。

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
