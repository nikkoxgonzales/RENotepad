<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad：适用于 Windows 的小巧快速的记事本"></h1>

**适用于 Windows 10 与 11 的小巧快速的记事本，为您每天打开的文件而生。**

[English](README.md) · **简体中文** · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [العربية](README.ar.md)

[![最新版本](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![总下载量](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=%E4%B8%8B%E8%BD%BD%E9%87%8F)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![main 分支的 CI 构建](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![许可证：MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=%E8%AE%B8%E5%8F%AF%E8%AF%81)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#下载)
[![使用 Rust 开发](https://img.shields.io/badge/%E5%BC%80%E5%8F%91%E8%AF%AD%E8%A8%80-Rust-B7410E?style=flat)](#从源码构建)

**6 MB** · 单个文件 · **无 AI** · **无账户** · **无遥测**

[**下载**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[功能特性](#功能特性) ·
[查看器](#查看器) ·
[快捷键](#键盘快捷键) ·
[性能](#性能基准) ·
[从源码构建](#从源码构建) ·
[更新日志](CHANGELOG.md)

</div>

## 快速安装

将以下命令粘贴到 PowerShell。它会安装或更新 RE:Notepad，无需管理员权限：

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

也可以从[最新版本](https://github.com/nikkoxgonzales/RENotepad/releases/latest)下载安装程序或便携版 zip。各种选择以及命令提示符的安装方法见[下载](#下载)。

![深色模式下的 RE:Notepad 中文界面：左侧是文件夹面板，上方有四个标签页，正在显示带语法高亮与行号的 Python 文件](docs/screenshots/dark-zh-CN.png)

## 亮点

**分屏视图。** 最多 4 个窗格，5 种布局。每个窗格都有显示文件名的标题栏与关闭按钮。将文件或标签页拖到您想要的窗格即可。

![三个窗格的分屏视图：左侧是 Python 文件，右侧是 TOML 文件与 SQL 文件，每个窗格都有自己的标题栏](docs/screenshots/split-view.png)

**并排编写 Markdown。** 左侧编写，右侧查看页面，可离线使用。

![Markdown 实时预览：左侧是源文本，右侧是排版后的页面，含表格、任务列表与提示块](docs/screenshots/markdown-live.png)

**按名称查找每条命令。** 按 `Ctrl+Shift+P` 并输入 `>`。不输入 `>` 时，同一个输入框用于查找文件。

![命令搜索：输入 split 后，列出菜单命令及其所在菜单与快捷键](docs/screenshots/command-search.png)

**图片编辑器。** 绘制、裁剪、调整大小，添加文本、形状与图层，然后存为 PNG、JPEG 或 BMP。

![图片编辑器：带工具、形状与颜色的功能区，一幅画有红色箭头与圆圈的花园图，以及图层面板](docs/screenshots/image-editor.png)

**可以批注的 PDF。** 高亮、手绘、添加文本、形状或签名，并保存到 PDF 中。

![PDF 查看器：带批注工具的功能区，一句话被高亮，一处用红色圈出](docs/screenshots/viewer-pdf.png)

<a id="概览"></a>

## 对比

| | RE:Notepad | Windows 10 记事本 | Windows 11 记事本 |
|---|:---:|:---:|:---:|
| 编码、换行符、`.LOG` | ✓ | ✓ | ✓ |
| 标签页 | ✓ | | ✓ |
| 深色模式 | ✓（默认） | | ✓ |
| 恢复上次会话 | ✓（按需开启） | | ✓ |
| 拼写检查 | | | ✓ |
| Markdown | 实时预览 | | 格式工具栏 |
| 分屏视图 | ✓（最多 4 个窗格） | | |
| 语法高亮 | ✓ | | |
| 文件夹面板与快速打开 | ✓ | | |
| PDF、电子表格、Word 与 ZIP 查看器 | ✓ | | |
| 图片查看器与编辑器 | ✓ | | |
| Vim 与 Helix 按键 | ✓（按需开启） | | |
| 界面语言 | English、简体中文、日本語、Deutsch、Español、Português (Brasil)、العربية | 多种 | 多种 |
| AI 写作工具 | 无 | | ✓（[需要账户](https://support.microsoft.com/en-us/windows/enhance-your-writing-with-ai-in-notepad-4088b954-c97b-46dc-813f-959be01746d5)） |
| 更新 | 在应用内，或手动 | Windows | Microsoft Store |
| 体积 | 单个可执行文件，约 6 MB | Windows 的一部分 | 商店应用 |

Windows 11 记事本经常变化。此表是我们在 2026 年 12 月所了解的情况。

## 功能特性

包含每项设置与文件类型的完整列表见 [docs/FEATURES.zh-CN.md](docs/FEATURES.zh-CN.md)。

**编辑**
- 多步撤销与重做、查找与替换、书签，以及行操作（排序、移除重复行、清除行尾空格）。
- 查找时标记每个匹配项，并支持正则表达式。
- 20 多种配置与编程语言的语法高亮，深色与浅色均可用。
- 制表符宽度可选 2、4 或 8，可用空格或制表符缩进，并支持 [`.editorconfig`](docs/FEATURES.zh-CN.md#editorconfig)。
- 显示空白字符、保存时清除行尾空白、格式化 JSON。
- 自动补全：输入时以灰色显示单词的其余部分，按 `Tab` 采用。不使用 AI，不联网，也不会为此保存你输入的任何内容。
- 输入的 `->`、`=>` 等显示为真正的箭头，文本内容不变。
- 可选的 Vim 或 Helix 按键。

**窗口与标签页**
- 标签页，以及列出所有已打开标签页的列表。右键菜单可关闭一个、多个或所有标签页。`Ctrl+Shift+T` 可恢复关闭的标签页及其未保存的文本。
- 浅色模式、云母 Mica 或亚克力 Acrylic 背景，以及窗口不透明度。
- 可选的会话恢复与自动保存（关闭窗口时保留未存盘的文本），以及可选的平滑滚动。

<a id="文件夹面板与快速打开"></a>

**文件**
- 带筛选的文件夹面板，以及可打开文件夹中任意文件的快速打开。
- ANSI、UTF-8 与 UTF-16，检测方式与 Windows 10 记事本相同。混用的换行符原样保留。
- 保存时若会覆盖其他程序更改过的文件，会先询问。
- 适合日志文件的 *实时跟踪尾部*，以及文本、图片与 PDF 的打印。

| 浅色模式 | 带筛选的文件夹面板 |
|---|---|
| ![浅色模式下的同一个 Python 文件](docs/screenshots/light.png) | ![文件夹面板：在筛选框中输入 harvest，列出四个匹配的文件，旁边是 Markdown 预览](docs/screenshots/folder-pane.png) |
| **语法高亮** | **显示空白字符** |
| ![带语法高亮的 Rust 文件](docs/screenshots/code-colors.png) | ![Shell 脚本：每个空格显示为圆点，每个制表符显示为箭头。状态栏显示由 .editorconfig 设置的 2 个空格缩进](docs/screenshots/whitespace.png) |

### Markdown 预览

按 `Ctrl+Shift+M` 将 `.md` 文件显示为页面，或按 `Ctrl+Alt+M` 并排编写与查看。外观与 GitHub 相近：表格、任务列表、提示块、脚注、emoji 短代码、front matter 与彩色代码。本地图片会显示。网络图片只显示替代文本，因为预览从不使用网络。[预览的详细说明](docs/FEATURES.zh-CN.md#markdown-预览)

<a id="文档与媒体预览"></a>
<a id="查看器效果展示"></a>

## 查看器

没有浏览器引擎，也无需额外下载：查看器使用 Windows 自带的组件与小型 Rust 库。

| 格式 | 您可以做什么 |
|---|---|
| **PDF** | 查看、打印，添加文本、手绘、高亮、形状、图片与签名 |
| **图片**：PNG、JPEG、BMP、GIF、WebP、ICO、TIFF 等 | 查看与编辑。可保存 PNG、JPEG 与 BMP，其他类型另存为新的 PNG |
| **SVG** | 查看图片，编辑代码 |
| **CSV、TSV** | 以表格查看，以文本编辑 |
| **电子表格**：XLSX、XLSM、XLS、XLSB、ODS | 查看每个工作表，排序、筛选、复制行 |
| **Word**：DOCX | 查看 |
| **RTF** | 查看，编辑代码 |
| **ZIP** | 查看其中的文件列表 |

对于只能显示的文件，查看器绝不会覆盖它。其他二进制文件与超过 10 MB 的文件，会先显示一张卡片，询问如何打开。[查看器的工作方式](docs/FEATURES.zh-CN.md#查看器)

| 电子表格 | CSV |
|---|---|
| ![电子表格查看器：一份种植计划，底部有工作表标签](docs/screenshots/viewer-xlsx.png) | ![以表格显示的 CSV 文件，数字靠右对齐](docs/screenshots/viewer-csv.png) |
| **Word** | **ZIP** |
| ![Word 查看器：一份含标题、表格与脚注的报告，表格位于两段文字之间，正文中有脚注标记](docs/screenshots/viewer-docx.png) | ![ZIP 查看器：压缩包中的文件及其大小、压缩后大小、压缩率与日期](docs/screenshots/viewer-zip.png) |

![SVG 查看器：一幅盆栽植物图，菜单栏中有查看代码按钮](docs/screenshots/viewer-svg.png)

## 键盘快捷键

| 快捷键 | 功能 |
|---|---|
| `Ctrl+N` 或 `Ctrl+T`、`Ctrl+W` | 新建标签页、关闭标签页 |
| `Ctrl+Shift+T` | 重新打开关闭的标签页 |
| `Ctrl+Tab`、`Ctrl+Shift+Tab` | 下一个标签页、上一个标签页 |
| `Ctrl+Shift+P` | 快速打开。输入 `>` 搜索命令 |
| `Ctrl+Shift+O` | 跳转到标题（Markdown 与 Org） |
| `Ctrl+F`、`Ctrl+H`、`Ctrl+G` | 查找、替换、转到 |
| `Ctrl+Backspace`、`Ctrl+Delete` | 删除到上一个单词、删除到下一个单词 |
| `Alt+Up`、`Alt+Down` | 上移或下移当前行或选中的行 |
| `Ctrl+D` | 复制当前行 |
| `Shift+Alt+F` | 格式化 JSON |
| `Ctrl+F2`、`F2` | 设置书签、转到下一个书签 |
| `Ctrl+Shift+M`、`Ctrl+Alt+M` | Markdown 预览、实时预览 |
| `Ctrl+Alt+S` | 分屏视图 |
| `Ctrl+B` | 文件夹面板 |
| `Ctrl+Plus`、`Ctrl+Minus`、`Ctrl+0` | 放大、缩小、100% |

[所有快捷键](docs/FEATURES.zh-CN.md#键盘快捷键)，也包括 PDF、Org-mode 与文件夹面板的快捷键。

## 下载

每个[版本](https://github.com/nikkoxgonzales/RENotepad/releases/latest)提供以下文件，适用于 Windows 10 与 11：

| | x64 | ARM64 |
|---|---|---|
| **安装程序**（推荐） | `RENotepad-x.y.z-setup.exe` | `RENotepad-x.y.z-arm64-setup.exe` |
| **便携版** | `RENotepad-x.y.z-portable.zip` | `RENotepad-x.y.z-arm64-portable.zip` |

- **安装程序：** 可仅为您安装（无需管理员权限），或为所有用户安装。它会添加开始菜单项、文本文件的 *打开方式* 与 *默认应用* 项，以及卸载程序。可选项：桌面快捷方式、文件右键菜单中的 *使用 RENotepad 编辑*，以及导入记事本的固定文件。
- **便携版：** 解压到任意位置，运行 `RENotepad.exe`。设置保存在注册表的 `HKCU\Software\RENotepad`。

文件没有代码签名，因此首次启动时 Windows SmartScreen 可能发出警告：选择 *更多信息 › 仍要运行*。要检查下载的文件，请与 `SHA256SUMS.txt` 比较，或运行 `gh attestation verify <file> -R nikkoxgonzales/RENotepad`。

<details>
<summary>从命令提示符安装，以及安装脚本的作用</summary>

```cmd
curl -fsSL https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.cmd -o "%TEMP%\renotepad-install.cmd" && "%TEMP%\renotepad-install.cmd" && del "%TEMP%\renotepad-install.cmd"
```

两个脚本都会识别您的电脑是 x64 还是 ARM64，下载最新版本，检查 SHA-256 校验和，并覆盖安装旧版本。若已是最新版本，则提前结束。它们还会将安装文件夹加入 `PATH`。

</details>

## 设为默认应用

Windows 只允许您本人更改默认应用：

- **所有文本文件：** 打开 *设置 › 应用 › 默认应用*，搜索 **RENotepad**，并设置您想要的文件类型（`.txt`、`.log`、`.ini`、`.md`、`.json`、`.csv` 等）。安装程序中有一个复选框可打开此页面。
- **单个文件类型：** 右键点击文件 › *打开方式 › 选择其他应用* › **RENotepad** › **始终**。

应用中的 *设置 › 文件关联* 显示已设置的类型，也可添加您自己的类型。*使用 RENotepad 编辑* 是安装程序的可选项，适用于所有文件。在 Windows 11 中，它位于 *显示更多选项* 下。

## 跳转列表与最近打开的文件

- **固定文件：** 使用固定按钮，或 *文件 › 固定到跳转列表*。实心图钉表示文件已固定，再次点击即可取消固定。
- **导入记事本的固定文件：** 在安装程序中，或之后使用 *设置 › 从记事本导入固定文件*。记事本自己的列表不会改变。已不存在的文件会被跳过并告知您。
- **最近打开的文件：** *文件 › 最近打开的文件* 保留最近 10 个文件。首次启动时会导入记事本的最近文件。若 Windows 开启了 *显示最近打开的项目*，文件也会出现在任务栏跳转列表的 *最近* 中。

<a id="更新与隐私"></a>

## 隐私

**隐私政策：** 除非用户或安装、操作本程序的人员明确要求，否则本程序不会向其他联网系统传输任何信息。

唯一使用网络的功能是更新检查：

- 启动时，RE:Notepad 向 `github.com` 查询最新版本号（失败时使用 `api.github.com`）。它只发送应用名称与版本。
- 若有新版本，设置齿轮上会出现一个小圆点。在您点击 **立即更新** 之前不会下载任何内容。
- 要关闭检查，请取消勾选 *设置 › 启动时自动检查更新*。

[更新的过程](docs/FEATURES.zh-CN.md#更新)

<a id="性能"></a>
<a id="启动性能"></a>
<a id="历史端到端耗时"></a>
<a id="查看器基准测试"></a>

## 性能基准

窗口就绪所需的时间，使用 v0.19.0 在 Intel Core i5-13500HX 与 Windows 11 上测得（9 次运行的中位数）：

| 启动 | 时间 |
|---|---:|
| 空窗口 | 86.0 ms |
| 4 KB 文本文件 | 85.1 ms |
| 5 MB 文本文件 | 156.6 ms |

查看器、输入与内存的数据见 [docs/PERFORMANCE.zh-CN.md](docs/PERFORMANCE.zh-CN.md)。

## 已知限制

- 没有拼写检查，也没有格式工具栏。
- 在分屏视图中，只有当前窗格显示语法高亮与行号。
- SVG 查看器不绘制文字。
- 需要密码的 PDF 可以打开，但无法保存更改。添加到 PDF 的文本只能使用英文与西欧字母。保存批注会使数字签名失效。
- 屏幕阅读器读不到自定义对话框中的按钮。键盘在各处均可使用。

[完整列表](docs/FEATURES.zh-CN.md#已知限制)

<a id="ui-测试套件"></a>
<a id="项目结构"></a>

## 从源码构建

需要 Rust（MSVC 工具链）与 Windows SDK。

```sh
cargo build --release     # target\release\RENotepad.exe
cargo test --locked
```

打包、UI 测试、项目结构与[架构](docs/BUILDING.zh-CN.md#architecture)见 [docs/BUILDING.zh-CN.md](docs/BUILDING.zh-CN.md)。

<a id="架构设计"></a>

## 名称的由来

“RE” 表示逆向工程（reverse engineered）。核心遵循一份描述 Windows 10 记事本行为的[书面规范](docs/WIN10-NOTEPAD-SPEC.md)（英文），所有代码都是全新编写的，不包含任何 Microsoft 源码或二进制代码。可执行文件名为 `RENotepad`，因为 Windows 文件名不能包含冒号。

## 路线图

- **macOS**（Apple Silicon 与 Intel）：计划中。
- **Linux**（x64 与 ARM64）：计划中。

## 致谢

- [REA](https://github.com/morluto/rea)，用于逆向分析 Windows 10 记事本的行为。
- [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark)，Markdown 解析器。
- [calamine](https://github.com/tafia/calamine)、[lopdf](https://github.com/J-F-Liu/lopdf)、[zip](https://github.com/zip-rs/zip2)、[quick-xml](https://github.com/tafia/quick-xml) 与 [regex-lite](https://github.com/rust-lang/regex)，用于查看器与搜索。
- 每一位提出想法或报告问题的人。[更新日志](CHANGELOG.md)中列有他们的名字。
- Microsoft，感谢经典的 Windows 记事本。RE:Notepad 是独立项目，与 Microsoft 无关联，也未获其认可。Windows 与 Notepad 是 Microsoft Corporation 的商标。

## 卸载

在 Windows 的 *设置 › 应用* 中卸载 RE:Notepad，便携版则删除其文件夹：[卸载方法以及会保留在电脑上的内容](docs/UNINSTALL.zh-CN.md)。

## 许可证

[MIT](LICENSE) © 2026 Nikko Gonzales

文本文件中的自动补全移植自 [oh-my-pi](https://github.com/can1357/oh-my-pi) 的 n-gram 引擎，© 2025 Mario Zechner，© 2025-2026 Can Bölük，© 2026 Stencil Labs, Inc.，采用 [MIT 许可证](src/ngram/LICENSE.txt)。其单词表（`assets/words-web.bin`）来自 [Peter Norvig 的单词与词对计数](https://norvig.com/ngrams/)，同样采用 MIT 许可证，数据源自 Google Web Trillion Word Corpus。改动：重新打包，并标记冒犯性词语。
