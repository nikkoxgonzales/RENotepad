# 构建 RE:Notepad

[English](BUILDING.md) · [简体中文](BUILDING.zh-CN.md) · [返回 README](../README.zh-CN.md)

## 准备工作

- Windows 10 或 11
- [Rust](https://rustup.rs/)（MSVC 工具链）
- Windows SDK，其中的 `rc.exe` 用于将图标与版本信息写入可执行文件

## 构建与测试

```sh
cargo build --release          # target\release\RENotepad.exe
cargo test --locked            # 单元、编码、语法高亮、Markdown 与不变量测试
pwsh scripts/package.ps1       # dist\：安装程序、便携版 zip、SHA256SUMS.txt
```

项目没有单独的安装程序。`RENotepad.exe` 的文件名包含 `-setup` 或使用 `/Install` 参数时，会自行安装。因此 `scripts/package.ps1` 只需构建可执行文件并将其复制为安装文件，其中不打包任何其他内容。

推送 `v*` 标签后，GitHub Actions 会构建并发布 x64 与 ARM64 安装程序、便携版 zip 以及 `SHA256SUMS.txt`。

## UI 测试

`tests/ui/` 中的脚本通过窗口消息驱动真实的可执行文件，不占用焦点和鼠标，运行时您可以照常工作。[tests/ui/README.md](../tests/ui/README.md)（英文）介绍了每个脚本。主要脚本如下：

```sh
pwsh tests/ui/smoke.ps1                     # 查找、替换、转到、对话框、布局、标签页、设置
pwsh tests/ui/menus.ps1                     # 用键盘操作菜单栏
pwsh tests/ui/syntax.ps1                    # 语法高亮（按像素检查）
pwsh tests/ui/editorconfig_whitespace.ps1   # .editorconfig、显示空白字符、保存时清除行尾空白
pwsh tests/ui/preview.ps1                   # Markdown 预览
pwsh tests/ui/folderpane.ps1                # 文件夹面板：目录树、监听、重命名、删除
pwsh tests/ui/recent.ps1                    # 文件 > 最近打开的文件
pwsh tests/ui/scrollbars.ps1                # 窗口大小变化时的滚动条
pwsh tests/ui/repaint.ps1                   # 无闪烁、无多余重绘
pwsh tests/ui/update.ps1                    # 更新检查（需要网络）
pwsh tests/ui/pins.ps1                      # 导入记事本的固定文件
pwsh tests/ui/installer.ps1                 # 安装与卸载
```

`tests/perf/` 用于测量速度，参见 [PERFORMANCE.zh-CN.md](PERFORMANCE.zh-CN.md)。

`scripts/readme-shots.ps1` 使用自行生成的示例文件，重新截取 README 中的所有图片。

<a id="architecture"></a>

## 架构

RE:Notepad 使用 Rust 从零编写，直接基于 Win32 与 GDI（`windows-sys`），不含 Electron、WebView 或 XAML。最终得到一个约 6 MB 的可执行文件，除 Windows 自带的 DLL 外不需要其他 DLL。

核心行为遵循 [WIN10-NOTEPAD-SPEC.md](WIN10-NOTEPAD-SPEC.md)（英文），该文档描述了 Windows 10 22H2 的 `notepad.exe`（10.0.19041.5856）的行为。文档来自逆向分析，代码则不是：其中不包含任何 Microsoft 源码或二进制代码。

- **编码检测：** 首先检查字节顺序标记（BOM）；然后使用 `IsTextUnicode`，并对小于 100 字节的文件采用经典保护规则，避免著名的 “Bush hid the facts” 误判；接着进行严格的 UTF-8 校验；最后回退为 ANSI。
- **换行符：** CRLF、LF 与 CR 原样保留，同一文件混用时也是如此，与 2018 年以后的 Windows 10 记事本一致。
- **经典行为：** `.LOG`、查找、替换与转到的边界情况、自动换行、缩放与打印。
- **窗口：** 带标签页的标题栏、菜单栏、状态栏与对话框由程序自行绘制。文本位于标准的 Win32 `EDIT` 控件中，Markdown 预览使用 RichEdit（`Msftedit.dll`）。
- **PDF：** 仅在打开 PDF 时加载 `windows.data.pdf.dll`，以兼容 Windows 10 22H2 与 LTSC。
- **语法高亮：** 只读取可见的行，结果保留到文本改变为止。
- **查看器：** 表格是虚拟列表（带 `LVS_OWNERDATA` 的 `SysListView32`），因此只读取可见的行。RTF 以流方式载入 RichEdit（`EM_STREAMIN`、`SF_RTF`）。SVG 由 Direct2D 绘制（`ID2D1DeviceContext5::CreateSvgDocument`）。添加到 PDF 的图片用 `/SMask` 保留透明度。
- **跳转列表：** 导入记事本的固定文件时，读取资源管理器未公开的 AutomaticDestinationList。

## 项目结构

| 路径 | 内容 |
|---|---|
| `src/main.rs`、`src/app/` | 启动、消息循环、标签页、菜单、绘制、文件、查找与替换、文件夹面板、分屏窗格 |
| `src/chrome.rs`、`src/status.rs`、`src/gutter.rs` | 标题栏、菜单栏、状态栏、行号 |
| `src/content_dialog.rs`、`src/dialogs.rs` | Windows 11 风格对话框、查找与替换 |
| `src/split.rs`、`src/pane_overlay.rs` | 分屏布局、窗格标题栏、“在此打开”与关闭窗格提示 |
| `src/dragdrop.rs`、`src/drag_picture.rs` | 拖放，以及 Windows 样式的拖动图像 |
| `src/i18n/` | 应用的文本，每种语言一个文件（[翻译说明](TRANSLATING.md)，英文） |
| `src/markdown.rs`、`src/preview.rs`、`src/frontmatter.rs`、`src/mdhtml.rs`、`src/highlight.rs` | 将 Markdown 转为 RTF，以及显示它的只读 RichEdit |
| `src/org.rs`、`src/outline.rs` | Org-mode 与标题大纲 |
| `src/explorer.rs` | 文件夹目录树、后台列出文件、`ReadDirectoryChangesW` 监听 |
| `src/quick_open.rs`、`src/commands.rs` | 快速打开与命令搜索 |
| `src/syntax.rs` | 配置文件与代码文件的语法高亮 |
| `src/encoding.rs`、`src/text.rs`、`src/lines.rs`、`src/json.rs`、`src/undo.rs` | 编码、文本规则、行命令、JSON、撤销 |
| `src/editorconfig.rs`、`src/whitespace.rs`、`src/arrows.rs`、`src/complete.rs`、`src/ngram/`、`src/bookmarks.rs`、`src/vim.rs` | `.editorconfig`、显示空白字符、显示箭头、自动补全、书签、Vim 与 Helix 按键 |
| `src/session.rs`、`src/closed_tabs.rs` | 会话恢复、重新打开关闭的标签页 |
| `src/pdf_view.rs`、`src/pdf_edit.rs` | PDF 查看器与批注 |
| `src/image_view.rs`、`src/image_view/`、`src/image_edit.rs`、`src/ribbon.rs` | 图片与 SVG 查看器、图片编辑器、功能区 |
| `src/table_view.rs`、`src/docx_view.rs`、`src/gate.rs` | CSV、电子表格与 ZIP 表格，Word，二进制与大文件的提示卡片 |
| `src/theme.rs`、`src/smooth_scroll.rs`、`src/print.rs`、`src/filedlg.rs`、`src/settings.rs`、`src/assoc.rs`、`src/jumplist.rs`、`src/ipc.rs` | 深色模式、滚动、打印、文件对话框、设置、文件类型、跳转列表、单窗口打开文件 |
| `src/update.rs`、`src/setup.rs` | 更新程序、安装与卸载程序 |
| `src/invariants.rs`、`src/perf.rs` | 使用可重复随机输入的规则测试，以及内存使用上限 |
| `assets/` | 应用图标、emoji 列表与自动补全的英语单词表，以及生成它们的脚本 |
| `scripts/` | 发布打包、Scoop 与 Winget 清单、测试文件、README 图片 |
| `tests/ui/`、`tests/perf/` | UI 测试与速度测试 |
| `docs/` | 本页、功能列表、性能数据与行为规范 |
| `re/` | 逆向分析脚本 |
