<div align="center">

<img src="docs/icon.png" width="96" alt="RE:Notepad 图标">

# RE:Notepad

[English](README.md) · **简体中文**

**一款面向 Windows 10 和 Windows 11 的轻量级原生 Win32 增强版记事本，使用 Rust 基于逆向还原的 Windows 10 记事本核心构建，兼具 Windows 11 原生界面与现代开发及文档查看工具。**
默认深色模式，单文件独立可执行程序（约 2.5 MB），无 Copilot、无 Bing、无需登录、无遥测。

[**下载**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[功能特性](#功能特性) ·
[架构设计](#架构设计) ·
[快速安装](#快速安装) ·
[性能基准](#性能基准) ·
[从源码构建](#从源码构建) ·
[更新日志](CHANGELOG.md)

![深色模式下的 RE:Notepad](docs/screenshots/dark.png)

</div>

## 快速安装

目前支持 **Windows 10 / 11（x64 与 ARM64）**，**macOS** 与 **Linux** 支持已列入路线图（敬请期待）。

支持全新安装或原地更新现有版本（无需管理员权限，自动识别 x64/ARM64 架构，校验 SHA-256 哈希，若已是最新版本则自动跳过）。

**PowerShell（`pwsh` 或 Windows PowerShell）：**

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

**命令提示符（`cmd`）：**

```cmd
curl -fsSL https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.cmd -o "%TEMP%\renotepad-install.cmd" && "%TEMP%\renotepad-install.cmd" && del "%TEMP%\renotepad-install.cmd"
```

## 概览

| 能力 | Windows 10 记事本 | Windows 11 记事本 | RE:Notepad |
|---|:---:|:---:|:---:|
| 经典记事本行为（编码检测、`.LOG`、换行符） | ✓ | 部分支持 | ✓ |
| 标签页与标签页列表下拉菜单（`⌄`） | | ✓ | ✓ |
| 深色模式、Mica/Acrylic 背景材质与窗口透明度 | | ✓ | ✓（默认深色） |
| Windows 11 原生界面外观 | | ✓ | ✓ |
| 多窗格分屏视图（5 种布局）与实时 Markdown 预览 | | | ✓（最多 4 窗格） |
| 可选平滑滚动与可选 Vim 模式编辑 | | | ✓（按需开启） |
| 语法高亮与原生 Org-mode（`.org`）支持 | | | ✓（配置、代码与 Org） |
| Markdown 支持 | | 格式化工具栏 | 可编辑实时分屏与预览 |
| 原生查看器（PDF、CSV/Excel、DOCX、RTF、图片/SVG、ZIP） | | | ✓ |
| 文件夹面板与快速打开 | | | ✓（可选） |
| 可选自动保存与会话恢复 | | ✓ | ✓（按需开启） |
| 一键应用内更新（SHA-256 校验） | | 应用商店 | ✓ |
| 界面多语言（English、简体中文） | ✓ | ✓ | ✓（`en`、`zh-CN`） |
| Copilot、Bing 搜索、账号登录、遥测 | | ✓ | 无 |
| 体积占用 | 系统内置 | 商店应用 | 单文件（约 2.5 MB） |

RE:Notepad 不仅仅是对经典记事本的逆向复刻：它将 Windows 10 记事本可靠的文件处理与极速启动体验，与原生 Windows 11 界面（支持可选 Mica/Acrylic 材质与窗口透明度）、灵活的 5 布局分屏视图、可编辑并排 Markdown 实时预览、可选平滑滚动、可选 Vim 模式编辑、原生 Org-mode（`.org`）支持、语法高亮、文件夹面板与快速打开、可选自动保存与会话恢复、单实例资源管理器标签页打开、简体中文（`zh-CN`）本地化、可靠的一键应用内更新器，以及日常文档、表格、图片与压缩包的内置原生查看器融为一体。

## 功能特性

- **原生 Windows 11 界面、背景材质与透明度：** 自绘 Win32/GDI 标签页标题栏、扁平化“文件 / 编辑 / 查看”菜单栏、设置齿轮、状态栏、16 px 编辑器边距、自动隐藏滚动条，以及带系统强调色按钮的 Windows 11 风格对话框。默认启用深色模式，支持一键切换浅色模式。每个工具栏按钮（包括“文件”“编辑”“查看”）都有显示名称与简短说明的工具提示；*设置 › 工具栏按钮* 可逐个隐藏固定、行号与分屏视图按钮（默认全部显示，对应菜单命令保留）。可选 Windows 11 **Mica** 与 **Acrylic** 背景材质（*设置 › Backdrop*，默认 *None (Classic)*）以及 100% 至 70% 窗口透明度（*设置 › Opacity*，默认 *100% (Off)*），让 DWM 材质自然透出标题栏与外框，同时保持文字清晰锐利。
- **标签页、标签页列表与单实例打开：** 未保存的标签页会显示修改圆点指示器；打开已打开的文件会直接切换到对应标签页。新建标签页按钮 `+` 旁的标签页列表下拉按钮（`⌄`）可快速切换任意已打开的标签页。从 Windows 资源管理器或命令行打开文件时，默认直接在现有 RE:Notepad 窗口中以新标签页打开（可在 *设置 › Open files in existing window* 中切换）。
- **灵活的 5 布局分屏视图与可编辑 Markdown 实时预览：** 通过工具栏 `Columns2` 分屏按钮、*查看 › 分屏视图* 子菜单或文件夹面板的 *在分屏视图中显示* 右键菜单，支持最多 4 个窗格的 `多列分屏`、`多行分屏`、`网格 (2×2)`、`二叉分屏 (BSP)` 与 `主次堆叠` 布局（支持垂直/水平分隔条调整）。每个窗格都有标题栏，显示文件名与关闭按钮；指向关闭按钮时窗格会变红提示，关闭后文件仍在其标签页中打开。可将文件或标签页拖入窗格，指针下的窗格会显示“在此打开”。通过 *查看 › Markdown 分屏实时预览*（`Ctrl+Alt+M`）可在左侧持续编辑 Markdown，同时右侧实时刷新格式化预览，输入时保持位置并跟随光标。
- **可选平滑滚动与可选 Vim 模式编辑：** 默认均关闭以保持经典记事本手感。开启 *设置 › 平滑滚动* 可在编辑器与预览窗格中体验缓动鼠标滚轮滚动，每个显示帧移动一步（无论是否开启，触控板的小幅移动都会按比例滚动）；开启 *设置 › 模式编辑 (Vim)* 可使用 `NORMAL` / `INSERT` / `VISUAL` 模式、常用移动与编辑操作、完整撤销/重做集成及状态栏模式指示。
- **原生 Org-mode（`.org`）支持：** 内置语法高亮、无损大纲快捷键（`Ctrl+Enter` / `Shift+Right` 切换 `TODO`/`DONE`、`Alt+Left`/`Alt+Right` 升降级标题、`Alt+Up`/`Alt+Down` 上下移动行）以及 RichEdit 渲染预览。
- **可选自动保存与会话恢复：** 默认关闭以保持经典无状态行为；开启 *设置 › Autosave and restore session* 后，会定期自动保存未保存草稿，并在下次启动时恢复上次打开的标签页。
- **可靠的一键应用内更新器：** 优先通过 `releases/latest` 重定向解析最新版本号（失败时自动回退至 `api.github.com`），避免在共享 IP 下触发 GitHub 每小时 60 次的 REST API 速率限制。点击 **立即更新** 时，会先提示保存所有已修改的标签页，自动识别便携版、当前用户安装版或所有用户安装版，从官方仓库下载匹配 x64/ARM64 架构的安装包并校验 `SHA256SUMS.txt`，安全完成更新（便携版支持 `.bak` 备份与失败自动回滚）；若任何步骤出错，将自动在浏览器中打开 GitHub Releases 页面。
- **多语言界面（`en` 与 `zh-CN`）：** 菜单、对话框、状态栏与提示信息完整支持英文与简体中文（`zh-CN`）。默认自动跟随 Windows 显示语言（*设置 › 语言 › 自动跟随系统*），也可随时手动切换 *English* 或 *简体中文*。
- **文件操作：** 新建标签页、新建窗口、打开、打开文件夹、快速打开（`Ctrl+Shift+P`）、最近打开的文件、保存、另存为（带编码选择）、全部保存、页面设置、打印（内置 Windows 打印对话框，支持文本、图片/SVG 以及可指定页码范围的 PDF）、关闭标签页、重新打开关闭的标签页（`Ctrl+Shift+T`）与关闭窗口。
- **编辑功能：** 多步撤销/重做（`Ctrl+Z` / `Ctrl+Y`）、查找、查找下一个/上一个、替换、转到行、时间/日期（`F5`）、复制当前行（`Ctrl+D`）、格式化 JSON（`Shift+Alt+F`）、括号匹配高亮（`()`、`[]`、`{}`），以及智能缩进 `Tab` / `Shift+Tab`。*设置 › 制表符宽度* 可将编辑器、状态栏列号与打印中的制表符显示为 2、4 或 8 列宽（默认 8，与经典记事本一致）。
- **.editorconfig：** 打开（及重新加载）文件时，从文件所在文件夹向上读取 `.editorconfig`，直到驱动器根目录或首个含 `root = true` 的文件。`indent_style` 与 `indent_size` / `tab_width` 用于标签页缩进，`end_of_line` 用于尚无换行符的文件，`charset` 用于新文件或空文件，`trim_trailing_whitespace` 与 `insert_final_newline` 在保存时生效。您在状态栏缩进菜单中的选择优先；缩进来自 `.editorconfig` 时，缩进标签会显示 `*`（例如 `空格: 2 *`）。
- **显示空白字符：** *查看 › 显示空白字符* 在所有编辑器与分屏窗格中，用浅色箭头标出制表符、用浅色圆点标出空格；文本、复制与保存内容均不变。
- **保存时清除行尾空白：** *设置 › 保存时清除行尾空白* 在保存时删除行尾的空格与制表符，只占一个撤销步骤。Markdown 中以两个空格结尾的行（硬换行）保持不变，CSV、TSV 与 RTF 文件不会被清除。`.editorconfig` 的 `trim_trailing_whitespace` 优先于此设置。
- **自动格式化 JSON：** 打开压缩的 `.json` 文件时自动按两空格缩进美化排版，且不标记标签页为已修改（可在 *设置 › 打开压缩的 JSON 文件时自动格式化* 中开关）。`.jsonl` 文件保持逐行格式不变。
- **语法高亮：** 内置 GitHub 风格的深色与浅色配色方案，覆盖常见配置、标记与编程语言（可在 *查看 › 语法高亮* 中开关）：
  - **配置与标记语言：** JSON（`.json`、`.jsonc`、`.json5`、`.jsonl`、`.ndjson`、`.geojson`、`.har`、`.webmanifest`、`.babelrc`、`.eslintrc`、`.jshintrc`、`.swcrc`）、`.env`（`.env`、`.env.local`、`prod.env`…）、INI（`.ini`、`.cfg`、`.conf`、`.inf`、`.editorconfig`、`.gitconfig`、`.npmrc`）、TOML（`.toml`、`Cargo.lock`）、Java `.properties`、YAML（`.yml`、`.yaml`）以及 XML / HTML（`.xml`、`.html`、`.htm`、`.csproj`、`.svg`、`.xaml`、`.config`、`.manifest`）。
  - **编程语言：** Python（`.py`、`.pyw`、`.pyi`）、Rust（`.rs`）、JavaScript & TypeScript（`.js`、`.mjs`、`.cjs`、`.jsx`、`.ts`、`.mts`、`.cts`、`.tsx`）、C / C++ / C# / Java / Go（`.c`、`.h`、`.cpp`、`.cc`、`.cxx`、`.hpp`、`.hh`、`.cs`、`.java`、`.go`）、Shell & PowerShell（`.sh`、`.bash`、`.zsh`、`.ps1`、`.psm1`、`.psd1`）、SQL（`.sql`）以及 CSS / SCSS（`.css`、`.scss`）。

  仅对可见行进行词法分析，并按文档修订号缓存高亮区间（命中缓存时零堆内存分配），在数兆字节大文件中滚动与重绘依然流畅。Markdown 预览中的代码块同样使用这套配色方案。
- **外部修改检测与日志跟踪：** 窗口重新激活时检测已打开文件在磁盘上的外部变更，并提示重新加载或保留当前内容。*查看 › 实时跟踪尾部* 每 500 毫秒轮询并流式显示追加的日志行。
- **状态栏：** 实时显示光标行/列号、字符数（含选中统计）、标签页的缩进方式（`空格: 4` / `制表符: 8`）、缩放比例、换行符格式与文本编码。点击缩进标签可选择使用空格或制表符缩进、设置制表符宽度，或将整个文件的缩进转换为空格或制表符。
- **编码与换行符：** 严格遵循 Windows 10 记事本的检测规则，完整支持 ANSI、UTF-8、带 BOM 的 UTF-8 以及 UTF-16 LE/BE；原样保留 Windows（CRLF）、Unix（LF）与经典 Mac（CR）换行符，包括同一文件中的混合换行符。
- **`.LOG` 日志记录：** 首行为 `.LOG` 的文件在每次打开时自动追加当前时间戳。
- **命令行参数：** 支持 `RENotepad [/A|/W] [file]`、`RENotepad /P file`（打印到默认打印机），以及 `RENotepad C:\path\to\folder`（直接在文件夹面板中打开指定目录）。

### Markdown 预览

打开 `.md` 文件时，菜单栏会出现 *预览* 按钮（`Ctrl+Shift+M`），可将当前缓冲区内容（包括尚未保存的编辑）渲染为只读格式化视图。点击 *编辑* 或按 `Esc` 返回源码编辑，也可使用 *查看 › Markdown live preview split*（`Ctrl+Alt+M`）开启左右并排实时预览。

| 源码 | 预览 |
|---|---|
| ![Markdown 源码](docs/screenshots/markdown-source.png) | ![Markdown 预览](docs/screenshots/markdown-preview.png) |

- 深色与浅色主题均采用 GitHub 风格排版：支持标题、列表、任务列表、引用块、表格、带语法高亮的围栏代码块（准确处理中日韩等宽字符宽度，避免提前异常换行）、提示块（`> [!NOTE]`）、脚注、`:emoji:` 短代码与自动链接。
- YAML Front Matter 自动渲染为结构化表格。
- 支持安全的 GitHub HTML 元素，包括 `<p align="center">`、`<img>`、可折叠 `<details>`、`<kbd>`、`<sub>` 与 `<sup>`。
- 外部链接在默认浏览器中打开；相对路径的 `.md` 链接在新标签页中打开。
- 默认离线设计：本地图片直接从磁盘加载，远程图片 URL 仅显示替代文本，不发起网络请求。

### 文档与媒体预览

RE:Notepad 内置多种原生只读查看器，无需 Electron、WebView2 或外部 PDF 运行时即可直接打开常见文档、表格、图片与压缩包，并在适用格式中保留即时切换源码的能力。

| 格式 | 模式 | 源码切换 | 原生引擎 |
|---|---|---|---|
| **Markdown**（`.md`） | 可编辑 + 只读 / 实时分屏预览 | 预览 ↔ 编辑（`Ctrl+Shift+M`）/ 实时分屏（`Ctrl+Alt+M`） | `pulldown-cmark` → RichEdit |
| **PDF**（`.pdf`） | 查看、批注与打印 | 文本、手绘、荧光笔、图片/签名、擦除、保存 | 动态加载 `windows.data.pdf.dll` + Direct2D COM + 纯 Rust `lopdf` |
| **CSV / TSV**（`.csv`、`.tsv`） | 只读表格 + 可编辑源码 | 表格 ↔ 纯文本 | 虚拟 `SysListView32`（`LVS_OWNERDATA`） |
| **RTF**（`.rtf`） | 只读预览 + 可编辑源码 | 预览 ↔ 纯文本 | 原生 RichEdit（`EM_STREAMIN` / `SF_RTF`） |
| **图片**（`.png`、`.jpg`、`.bmp`、`.gif`、`.webp`、`.ico`、`.tif`） | 只读查看器 | 查看图片 ↔ 十六进制 | Windows 图像处理组件（WIC） |
| **SVG**（`.svg`、`.svgz`） | 只读矢量 + 可编辑 XML | 查看图片 ↔ 查看代码 | Direct2D（`ID2D1DeviceContext5::CreateSvgDocument`） |
| **电子表格**（`.xlsx`、`.xls`、`.xlsb`、`.ods`） | 只读多工作表视图 | - | 纯 Rust `calamine` → 虚拟 `SysListView32` + 工作表切换栏 |
| **Word**（`.docx`） | 只读格式化预览 | - | 纯 Rust `docx-lite` → RichEdit |
| **ZIP 压缩包**（`.zip`） | 只读条目列表 | - | 纯 Rust `zip` → 虚拟 `SysListView32` |

- **PDF 查看与批注编辑器：** 支持流畅的垂直滚动、清晰锐利的 Direct2D 矢量缩放（通过视口裁剪渲染支持 >400% 缩放）与以光标为中心的 `Ctrl+滚轮` 缩放、页面阴影、适合宽度（`Ctrl+0` / `W`）与适合页面（`F` / `P`）、加密 PDF 密码提示，以及原生批注工具（文本、手绘、荧光笔、擦除，以及带透明通道的 PNG/图片签名上传，支持拖拽、四角等比缩放及 `/SMask` 透明通道持久化保存）。运行时动态加载 `windows.data.pdf.dll`，零静态 PE 导入依赖，确保在 Windows 10 22H2 与 LTSC 版本上稳定启动。
- **虚拟表格查看器：** 自动识别分隔符（`,`、`;`、制表符），数值列自动右对齐，支持点击表头排序、`Ctrl+F` 实时行过滤、`Ctrl+C` 复制行内容、多工作表按需懒加载，以及带横向滚动的主题化底部工作表切换栏。
- **二进制与大文件确认门控：** 遇到未知二进制文件或数兆字节大文本文件时，显示非阻塞确认卡片，可选择以只读文本或十六进制视图即时预览。

#### 查看器效果展示

| 多工作表电子表格（`.xlsx`） | ZIP 压缩包条目列表（`.zip`） |
|---|---|
| ![电子表格查看器](docs/screenshots/viewer-xlsx.png) | ![ZIP 压缩包查看器](docs/screenshots/viewer-zip.png) |

| 原生 PDF 查看器（`.pdf`） | Word 文档预览（`.docx`） |
|---|---|
| ![PDF 查看器](docs/screenshots/viewer-pdf.png) | ![DOCX 查看器](docs/screenshots/viewer-docx.png) |

| Direct2D SVG 查看器（`.svg`） | Markdown 预览（`.md`） |
|---|---|
| ![SVG 查看器](docs/screenshots/viewer-svg.png) | ![Markdown 预览](docs/screenshots/markdown-preview.png) |

### 文件夹面板与快速打开

可选的左侧目录树（`Ctrl+B` 切换显示、`Ctrl+Shift+E` 聚焦、*文件 › 打开文件夹* 或 *查看 › 文件夹面板*），搭配模糊搜索文件切换器（`Ctrl+Shift+P`）。在切换器中输入 `>`（或选择 *查看 › 命令搜索*）可按名称搜索所有菜单命令：每行显示其菜单路径与快捷键，按 Enter 即可运行。

![带文件夹面板的 Markdown 编辑界面](docs/screenshots/folder-pane.png)

- **自定义 28 px 侧边栏标题：** 显示当前根目录名称，并提供 *新建文件*、*新建文件夹*、*全部折叠* 与目录菜单快捷按钮。
- **单击导航：** 单击（或按 `Enter`）即可在标签页中打开文件或展开/折叠文件夹；当前活动文件以粗体高亮，并随标签页切换自动同步。
- **先校验后创建：** *新建文件* 与 *新建文件夹* 会在写入磁盘前弹出带实时文件名校验的输入框，创建后立即打开新文件。
- 自动跟随已打开文件所在目录，除非通过 *文件 › 打开文件夹*、命令行或 *设为根目录* 显式固定根目录。
- 子目录按需懒加载，并基于 `ReadDirectoryChangesW` 实时监听文件系统变化；隐藏项默认不显示，可在菜单中开启 *显示隐藏项*。
- 右键菜单操作：在新窗口中打开、在资源管理器中显示、复制路径、新建文件、新建文件夹、重命名（`F2`）以及删除到回收站（`Del`）。重命名时已打开的标签页会自动更新路径；磁盘上被删除的文件会保持标签页打开并标记为已修改。
- 支持将文件拖拽到编辑器或分屏窗格中打开，并显示 Windows 拖拽图标（拖到文件资源管理器则复制文件）、自由调节侧边栏宽度，并在会话间记忆面板状态。

### 键盘快捷键

| 快捷键 | 功能 |
|---|---|
| `Ctrl+N`、`Ctrl+T` | 新建标签页 |
| `Ctrl+Shift+N` | 新建窗口 |
| `Ctrl+W`、`Ctrl+F4`、中键点击标签页 | 关闭标签页 |
| `Ctrl+Shift+T` | 重新打开关闭的标签页（此窗口最近关闭的 10 个） |
| `Ctrl+Shift+W` | 关闭窗口 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab`、`Ctrl+PgDn` / `Ctrl+PgUp` | 下一个 / 上一个标签页 |
| `Ctrl+O`、`Ctrl+S`、`Ctrl+Shift+S`、`Ctrl+P` | 打开、保存、另存为、打印 |
| `Ctrl+Shift+P` | 在当前文件夹中快速打开文件；输入 `>` 搜索菜单命令 |
| `Ctrl+F`、`Ctrl+H`、`Ctrl+G` | 查找、替换、转到行 |
| `F3` / `Shift+F3` | 查找下一个 / 上一个 |
| `F5` | 插入时间与日期 |
| `Ctrl+D` | 复制当前行 |
| `Shift+Alt+F` | 格式化 JSON |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0`、`Ctrl+滚轮` | 放大 / 缩小 / 恢复默认缩放 |
| `Ctrl+Shift+M` | 切换 Markdown 预览 |
| `Ctrl+Alt+M` | 切换并排 Markdown 实时预览 |
| `Ctrl+Alt+S` | 切换并排分屏视图 |
| `Ctrl+B`、`Ctrl+Shift+E` | 切换 / 聚焦文件夹面板 |
| `F2`、`Del`、`F5`（文件夹面板内） | 重命名、删除、刷新 |

| 浅色模式 | Windows 11 风格对话框 |
|---|---|
| ![浅色模式](docs/screenshots/light.png) | ![保存提示对话框](docs/screenshots/save-prompt.png) |

## 架构设计

RE:Notepad 是完全基于 Win32 与 GDI（`windows-sys`）从零编写的洁净室 Rust 实现，没有任何 Electron、WebView 或 XAML 运行时开销。

核心记事本行为规范记录于 [docs/WIN10-NOTEPAD-SPEC.md](docs/WIN10-NOTEPAD-SPEC.md)，逆向分析自 Windows 10 22H2 `notepad.exe`（10.0.19041.5856）并完全重新实现，不包含任何 Microsoft 源码或二进制代码。

核心兼容性细节：
- **编码检测：** 优先检查 BOM，随后结合经典的 <100 字节保护规则调用 `IsTextUnicode`（避免“Bush hid the facts”误判），再执行严格 UTF-8 校验，最后回退为 ANSI。
- **精确换行符保真：** 完整保留 CRLF、LF 与 CR 换行符（包括混合换行符），与 2018 年后的 Windows 10 记事本行为一致。
- **经典记事本机制：** 还原 `.LOG` 时间戳、查找/替换/转到行的边界行为、自动换行、缩放比例与打印逻辑。
- **原生界面层：** 在标准 Win32 `EDIT` 控件（以及用于 Markdown 预览的 `Msftedit.dll` RichEdit）之上自绘标题栏标签页、菜单栏、状态栏与对话框，编译为约 2.5 MB 的单文件独立可执行程序，无外部 DLL 依赖，并动态加载 `windows.data.pdf.dll` 以兼容 Windows 10 22H2 与 LTSC。

*（RE:Notepad 中的“RE”代表 Reverse Engineered；由于 Windows 文件名不允许冒号，可执行文件与窗口类名使用 `RENotepad`。）*

## 下载

前往 [GitHub Releases](https://github.com/nikkoxgonzales/RENotepad/releases/latest) 获取最新版本（支持 Windows 10 / 11，**x64** 与 **ARM64**）：

- **安装版（推荐）：** `RENotepad-x.y.z-setup.exe`（x64）或 `RENotepad-x.y.z-arm64-setup.exe`（ARM64）。默认按当前用户安装无需管理员权限（同样支持所有用户安装模式），自动注册 *打开方式* 与 *默认应用* 关联，并创建开始菜单与卸载条目。
- **便携版：** `RENotepad-x.y.z-portable.zip`（x64）或 `RENotepad-x.y.z-arm64-portable.zip`（ARM64）。解压至任意目录即可运行 `RENotepad.exe`，配置保存在 `HKCU\Software\RENotepad`。

每个版本均附带 `SHA256SUMS.txt` 供校验。构建溯源已通过 attestation 证明，可使用 `gh attestation verify <file> -R nikkoxgonzales/RENotepad` 验证。本程序的发布版本未进行代码签名，因此 Windows SmartScreen 在首次启动时可能会弹出提示（点击 *更多信息 › 仍要运行* 即可）。

## 设为默认应用

Windows 要求用户手动确认默认应用更改。安装完成后：

- **批量关联文本类型：** 打开 *设置 › 应用 › 默认应用*，搜索 **RENotepad**，为 `.txt`、`.log`、`.ini`、`.md`、`.json`、`.jsonl`、`.csv` 等扩展名指定默认打开方式。安装程序最后一页提供了直达该设置页面的快捷入口。
- **关联单个文件类型：** 右键点击文件 › *打开方式 › 选择其他应用* › 选择 **RENotepad** › **始终**。

安装程序还提供可选的 **Edit with RENotepad** 右键菜单项（在 Windows 11 上位于 *显示更多选项* 中）。

## 跳转列表与最近打开的文件

- **导入记事本固定文件：** 首次安装时或随时可通过 *设置 › 从记事本导入固定文件* 导入 Windows 11（或 Windows 10）记事本任务栏跳转列表中的固定文件。仅读取原记事本记录，绝不修改原数据；缺失的目标路径会被安全跳过并提示。
- **任务栏跳转列表：** 已打开的文件会出现在任务栏 *最近* 列表中（受 Windows *显示最近打开的项目* 开关控制），并可通过 *文件 › 固定到跳转列表* 永久固定。
- **最近打开的文件菜单：** *文件 › 最近打开的文件* 记录最近打开或保存的 10 个文件，首次运行时自动从系统记事本的最近列表中初始化一次。

## 更新与隐私

RE:Notepad 不收集任何遥测数据，绝不上传用户数据或文件内容。唯一的网络功能是可选的更新检查与由用户主动触发的应用内更新：
- **零速率限制更新检查：** 优先向 `https://github.com/nikkoxgonzales/RENotepad/releases/latest` 发起仅携带应用名与版本号的 HTTPS `HEAD`（回退 `GET`）重定向请求以获取最新版本号，避免共享 IP 触发 GitHub REST API 60 次/小时的速率限制，失败时自动回退至 `api.github.com`。
- **用户主动触发更新：** 启动时在后台静默检查，仅在发现新版本时显示被动提示。除非您主动点击 **立即更新**，否则不会下载或安装任何内容；点击后会先提示保存未保存标签页，仅从 `https://github.com/nikkoxgonzales/RENotepad/` 下载安装包，严格校验 `SHA256SUMS.txt`，若出现异常则自动在浏览器中打开 Releases 页面。
- **随时关闭：** 可随时在 *设置 › 启动时自动检查更新* 中关闭自动检查。

## 性能基准

### 启动性能

测试环境：Intel Core i5-13500HX、32 GB 内存、Windows 11（10.0.26300）、Release 构建（使用 `tests/perf/journeys.ps1` 方法统计 9 次冷启动隐藏窗口运行的中位数：`pwsh tests/perf/journeys.ps1 -Exe target\release\RENotepad.exe -Runs 7`）：

| 场景 | v0.18.0 | v0.19.0 | 提升幅度 |
|---|---:|---:|---:|
| 冷启动（空窗口就绪） | 89.6 ms | **86.0 ms**（最低 73.7 ms） | **1.04x** |
| 冷启动并打开小文本文件（4 KB） | 157.8 ms | **85.1 ms**（最低 75.4 ms） | **1.85x**（-46%） |
| 冷启动并打开 5 MB 文本文件 | 220.0 ms | **156.6 ms**（最低 129.9 ms） | **1.40x**（-29%） |

冷启动跳过了非关键子系统的提前初始化：较重的查看器与对话框 DLL（`d2d1.dll`、`d3d11.dll`、`winhttp.dll`、`comdlg32.dll`、`oleaut32.dll`、WinRT）均在首次使用时延迟加载；弹出菜单与文件夹面板 `SysTreeView32` 控件改为按需创建；消除了启动阶段重复的注册表读取与 DPI 绘制工作；资源管理器最近文件通知、文件夹图标加载与更新检查均推迟至首帧渲染之后执行。

### 历史端到端耗时

在 Windows 11 Release 构建下使用 `tests/perf/journeys.ps1` 测得（隐藏窗口，5 次运行中位数）：

| 操作 | 0.7.1 | 0.7.2 | 提升幅度 |
|---|---:|---:|---:|
| 冷启动（空窗口）至就绪 | 44.1 ms | 39.6 ms | 1.11× |
| 冷启动并打开 5 MB 文本文件 | 107.4 ms | 71.9 ms | 1.49× |
| 含 3 MB 图片的 Markdown 预览 | 76.9 ms | 29.4 ms | 2.6× |
| 200 KB README 的 Markdown 预览 | 174.0 ms | 176.6 ms | 持平 |
| 5 MB 文件内的按键延迟 | 1.72 ms | 1.78 ms | 持平 |
| 标签页切换 | 3.35 ms | 3.38 ms | 持平 |

热路径微基准测试（`cargo test --release perf_report -- --ignored --nocapture --test-threads=1`）：

| 热路径 | 耗时 | 内存分配次数 |
|---|---:|---:|
| `syntax_py_500k_full`（全量词法分析 500 KB `.py`） | 5.89 ms | 15 |
| `syntax_py_500k_viewport`（仅分析 500 KB `.py` 中 50 个可见行） | 0.07 ms | 8 |
| `syntax_py_500k_cached`（命中视口缓存重绘） | 0.00 ms | 0 |
| `quick_open_filter_4000`（模糊排序 4,000 条目录路径） | 0.55 ms | 5 |
| `detect_5mb` / `decode_5mb`（5 MB UTF-8 检测与解码） | 0.30 ms / 5.33 ms | 0 / 1 |

稳态语法高亮重绘复用临时缓冲区与视口区间缓存，实现零堆内存分配，并由 `src/perf.rs` 中的分配上限回归测试和 `src/invariants.rs` 中的确定性不变量测试持续守护。

### 查看器基准测试

使用 `pwsh tests/perf/viewers.ps1 -Runs 5` 在 Intel Core i5-13500HX、31.7 GB 内存、Windows 11（10.0.26300）Release 构建下测得（每个样本 5 次独立进程运行中位数，统计打开至首帧绘制耗时、20 步滚动/缩放单步耗时与峰值工作集内存）：

| 查看器与测试文件 | 文件大小 | 打开耗时（`v0.15.1`） | 打开耗时（当前） | 单步操作（当前） | 峰值内存（`v0.15.1` → 当前） |
|---|---:|---:|---:|---:|---:|
| **CSV**（`csv-large.csv`，10 万+ 行） | 13.4 MB | 231.6 ms | **114.4 ms**（2.02×） | 7.39 ms | 178.8 MB → **118.6 MB** |
| **CSV**（`csv-typical.csv`） | 669 KB | 54.9 ms | **41.1 ms**（1.34×） | 7.50 ms | 43.2 MB → **35.1 MB** |
| **XLSX**（`xlsx-large.xlsx`，多工作表） | 1.7 MB | 198.0 ms | **182.1 ms**（1.09×） | 6.65 ms | 63.7 MB → **55.3 MB** |
| **XLSX**（`xlsx-typical.xlsx`） | 176 KB | 57.1 ms | **46.1 ms**（1.24×） | 6.84 ms | 38.0 MB → **31.7 MB** |
| **ZIP**（`zip-large.zip`） | 5.7 MB | 120.4 ms | **93.5 ms**（1.29×） | 5.88 ms | 42.2 MB → **33.4 MB** |
| **PDF**（`pdf-large.pdf`） | 1.6 MB | 22.0 ms | **28.2 ms** | 0.66 ms | 36.7 MB → **31.5 MB** |
| **DOCX**（`docx-large.docx`） | 83 KB | 47.2 ms | **49.3 ms** | 1.88 ms | 43.1 MB → **38.1 MB** |
| **RTF**（`rtf-large.rtf`） | 3.1 MB | 146.2 ms | **146.4 ms** | 1.99 ms | 61.2 MB → **53.8 MB** |
| **Markdown 预览**（`markdown-large.md`） | 308 KB | 174.3 ms | **173.8 ms** | 2.87 ms | 46.4 MB → **41.7 MB** |
| **JPEG**（`image-large.jpg`，6000×4000） | 4.0 MB | 96.3 ms | **87.4 ms**（1.10×） | 1.72 ms | 219.7 MB → **124.1 MB** |
| **SVG**（`svg-small.svg`） | 2.5 KB | 190.6 ms | **34.4 ms**（5.54×） | 1.01 ms | 62.0 MB → **41.2 MB** |
| **SVG**（`svg-typical.svg`） | 278 KB | 197.1 ms | **53.5 ms**（3.68×） | 1.37 ms | 70.1 MB → **45.4 MB** |

## 已知限制

- **查找与替换** 使用经典 Windows 10 非模态对话框，而非内联搜索条。
- **字体与打开/保存对话框** 调用系统标准通用对话框（打开/保存对话框跟随系统主题；字体对话框部分适配深色模式）。
- **页面设置** 使用固定页眉和页脚（文件名 / `Page N`）。
- **字符数统计** 在包含混合换行符的文件中，可能与混合换行符数量存在细微差异。
- **NUL 字节：** 由于 Win32 `EDIT` 控件以 NUL 作为字符串终止符，打开文件时 NUL 字节会转换为空格并按空格保存。
- **无障碍支持：** 屏幕阅读器可朗读自定义对话框标题，但自绘对话框按钮暂未通过 UIA 暴露；全键盘导航（`Tab`、方向键、`Enter`、`Esc`、`Alt+快捷键`）在各处均完整可用。
- **Windows 10** 省略了顶部 1 px 窗口边框。
- **跳转列表导入** 依赖资源管理器未公开的 AutomaticDestinationList 格式；若 Windows 更新调整了该格式，导入会安全失败且不影响编辑器使用。便携版在未注册文件关联前可能不显示跳转列表项。
- **Markdown 预览：** 远程图片仅显示替代文本，引用块不含左侧竖条，代码块底纹仅覆盖文本区域，超宽表格可能出现横向溢出，且“查找”作用于编辑器原文而非预览视图。
- **语法高亮：** 选中文本、超过 65,535 个字符的超长行、含制表符且超过 4,096 个字符的行以及 `U+0300` 以上字符以普通文本颜色渲染；高对比度模式与打印输出保持纯色。
- **文件夹面板：** 单目录最多列出 2,000 个条目；目录联接/符号链接不会内联展开（请使用 *设为根目录*），且文件夹不会加入跳转列表。
- **刻意精简的功能：** 不包含富文本格式工具栏、Copilot 与拼写检查。

## 从源码构建

需要 Rust MSVC 工具链以及 Windows SDK（用于编译图标与版本资源的 `rc.exe`）。

```sh
cargo build --release          # target\release\RENotepad.exe
cargo test --locked            # 单元测试、编码、语法高亮、Markdown 与不变量测试
pwsh scripts/package.ps1       # dist\: 安装程序、便携 zip 与 SHA256SUMS.txt
```

`scripts/package.ps1` 会构建发布版 exe，并将其复制为安装程序：`RENotepad.exe` 的文件名包含 `-setup`（或使用 `/Install` 参数）时会自行安装，因此安装程序没有独立的安装引擎，也不内嵌任何负载。推送 `v*` 标签会自动触发 GitHub Actions 构建并发布 x64 与 ARM64 安装程序、便携 zip 以及 `SHA256SUMS.txt`。

### UI 测试套件

`tests/ui/` 通过 Win32 消息自动化验证编译后的可执行程序，全程不抢占前台焦点。详见 [tests/ui/README.md](tests/ui/README.md)。

```sh
pwsh tests/ui/smoke.ps1      # 查找/替换/转到行、对话框、布局、标签页、设置
pwsh tests/ui/menus.ps1      # 菜单栏键盘导航
pwsh tests/ui/syntax.ps1     # 语法高亮（像素级校验）
pwsh tests/ui/preview.ps1    # Markdown 预览
pwsh tests/ui/folderpane.ps1 # 文件夹面板（目录树、监听、重命名、删除）
pwsh tests/ui/recent.ps1     # 文件 > 最近打开的文件
pwsh tests/ui/scrollbars.ps1 # 窗口缩放下的滚动条适配
pwsh tests/ui/repaint.ps1    # 最小化重绘与无闪烁验证
pwsh tests/ui/update.ps1     # 更新检查（需要网络）
pwsh tests/ui/pins.ps1       # 记事本跳转列表固定项导入
pwsh tests/ui/installer.ps1  # 安装程序注册与卸载验证
```

### 项目结构

- `src/main.rs`、`src/app/`：程序入口、消息循环、标签页、菜单、绘制、文件读写、查找/替换与文件夹面板集成。
- `src/chrome.rs`、`src/status.rs`、`src/content_dialog.rs`：Windows 11 风格标题栏、菜单栏、状态栏与对话框。
- `src/split.rs`、`src/i18n.rs`：并排分屏布局与英文 / 简体中文界面本地化。
- `src/markdown.rs`、`src/preview.rs`、`src/frontmatter.rs`、`src/mdhtml.rs`、`src/highlight.rs`：Markdown 转 RTF 渲染器与只读 RichEdit 预览。
- `src/explorer.rs`：目录树、后台枚举与 `ReadDirectoryChangesW` 文件监听。
- `src/syntax.rs`：配置与编程语言视口词法分析器及 `SpanCache`。
- `src/quick_open.rs`：零分配模糊文件切换器（`Ctrl+Shift+P`）。
- `src/invariants.rs`、`src/perf.rs`：确定性属性测试、回归测试与内存分配上限检查。
- `src/encoding.rs`、`src/text.rs`、`src/lines.rs`、`src/json.rs`、`src/undo.rs`：核心文本、编码与格式化逻辑。
- `src/theme.rs`、`src/print.rs`、`src/filedlg.rs`、`src/settings.rs`、`src/jumplist.rs`、`src/update.rs`：Win32 系统集成模块与一键应用内更新器。
- `assets/`：应用图标与 `make_icon.py` 生成脚本。
- `src/setup.rs`：内置的安装与卸载程序（`RENotepad-<version>-setup.exe` 即 `RENotepad.exe` 的副本）。
- `scripts/package.ps1`、`scripts/gen-manifests.ps1`：x64/ARM64 发布打包与 Scoop/Winget 清单生成。
- `docs/WIN10-NOTEPAD-SPEC.md`：经典记事本行为规范文档。
- `src/pdf_view.rs`、`src/table_view.rs`、`src/image_view.rs`、`src/docx_view.rs`、`src/gate.rs`：原生 PDF、CSV/TSV/电子表格/ZIP 表格、图片/SVG、DOCX 查看器及二进制/大文件门控。
- `re/`：逆向工程分析脚本。
- `tests/ui/`、`tests/perf/`：自动化 UI 与性能测试套件。

![关于 RE:Notepad](docs/screenshots/about.png)

## 隐私

**隐私政策：** 除非用户或安装/操作该程序的人员明确请求，否则本程序不会向任何其他网络系统传输任何信息。RE:Notepad 唯一的网络能力是针对 GitHub Releases 的可选更新检查（优先使用 `releases/latest` 重定向并支持回退至 `api.github.com`），以及由用户主动发起、仅从 `https://github.com/nikkoxgonzales/RENotepad/` 下载的应用内更新；该过程不发送任何个人数据，且可在 *设置 › 启动时自动检查更新* 中关闭。

## 路线图

- **macOS**（Apple Silicon 与 Intel）：敬请期待。
- **Linux**（x64 与 ARM64）：敬请期待。

## 致谢

- Windows 10 记事本核心行为使用 [REA](https://github.com/morluto/rea) 进行逆向分析。
- [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) 提供 Markdown 解析。
- 感谢 Microsoft 打造的经典 Windows 记事本。RE:Notepad 为独立项目，与 Microsoft 无任何关联，亦未获得其认可。Windows 与 Notepad 为 Microsoft Corporation 的商标。

## 许可证

[MIT](LICENSE) © 2026 Nikko Gonzales
