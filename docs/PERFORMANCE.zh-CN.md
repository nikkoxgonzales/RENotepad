# 性能

[English](PERFORMANCE.md) · [简体中文](PERFORMANCE.zh-CN.md) · [返回 README](../README.zh-CN.md)

每张表都注明了所测的版本，更新的版本可能更快，也可能更慢。脚本位于 [tests/perf/](../tests/perf/)，您可以在自己的电脑上测量。

## 日常操作（v0.29.0）

Intel Core i5-13500HX、32 GB 内存、Windows 11（10.0.26300）、Release 构建。每个数值为 9 次运行的中位数（不恢复会话的启动为 15 次）。两个版本交替运行，因此电脑上的其他负载对两者影响相同。内存为进程的专用内存。

| 操作 | v0.28.0 | v0.29.0 |
|---|---:|---:|
| 在 5 MB 文件中滚动一格滚轮 | 2.02 ms | 1.84 ms |
| 切换标签页（仅命令） | 3.76 ms | 3.21 ms |
| 切换标签页（含绘制） | 6.43 ms | 6.10 ms |
| 在 20 KB 文本文件中按键 | 1.39 ms | 1.38 ms |
| 同一文件显示在两个窗格时按键 | 5.30 ms | 5.06 ms |
| 在 5 MB 文件中按键 | 2.89 ms | 2.92 ms |
| 启动并恢复 10 个标签页 | 263 ms | 262 ms |
| 启动（空窗口） | 117 ms | 118 ms |
| 启动并打开 5 MB 文件 | 169 ms | 165 ms |
| 打开 5 MB 文件时的内存 | 26.8 MB | 26.9 MB |

各次运行的中间一半波动可达数值的 22%。只有切换标签页命令在两组各 9 次的测量中都确实更快，其余各行没有变化。滚动时，如果新出现的行只含 ASCII 文本且没有选中内容，则只绘制这些行。

对比两个构建：

```sh
pwsh tests/perf/journeys.ps1 -Exe old.exe,new.exe -Runs 9
```

## 启动（v0.19.0）

Intel Core i5-13500HX、32 GB 内存、Windows 11（10.0.26300）、Release 构建。每个数值为 9 次运行的中位数，每次都启动新进程并隐藏窗口。

| 场景 | v0.18.0 | v0.19.0 | 提升幅度 |
|---|---:|---:|---:|
| 冷启动（空窗口就绪） | 89.6 ms | **86.0 ms**（最低 73.7 ms） | **1.04x** |
| 冷启动并打开小文本文件（4 KB） | 157.8 ms | **85.1 ms**（最低 75.4 ms） | **1.85x**（-46%） |
| 冷启动并打开 5 MB 文本文件 | 220.0 ms | **156.6 ms**（最低 129.9 ms） | **1.40x**（-29%） |

启动较快的原因：

- 查看器与对话框所用的 DLL 在首次使用时才加载：`d2d1.dll`、`d3d11.dll`、`winhttp.dll`、`comdlg32.dll`、`oleaut32.dll` 与 WinRT。
- 弹出菜单与文件夹目录树（`SysTreeView32`）在需要时才创建。
- 注册表与屏幕缩放只读取一次。
- 系统的最近文件记录、文件夹图标与更新检查都在首帧显示之后进行。

测量方法：

```sh
pwsh tests/perf/journeys.ps1 -Exe target\release\RENotepad.exe -Runs 9
```

## 查看器（v0.15.2）

Intel Core i5-13500HX、31.7 GB 内存、Windows 11（10.0.26300）、Release 构建。每个数值为 5 次运行的中位数，每次都启动新进程。*打开耗时* 是到首次绘制的时间，*单步操作* 是 20 步滚动或缩放中每一步的时间，*峰值内存* 是工作集的峰值。

| 查看器与测试文件 | 文件大小 | 打开耗时（`v0.15.1`） | 打开耗时（`v0.15.2`） | 单步操作（`v0.15.2`） | 峰值内存（`v0.15.1` → `v0.15.2`） |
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

测量方法：

```sh
pwsh scripts/gen-viewer-fixtures.ps1
pwsh tests/perf/viewers.ps1 -Runs 5
```

## 较早的数据（v0.7.1 与 v0.7.2）

在 Windows 11 上使用 `tests/perf/journeys.ps1` 测得，Release 构建，隐藏窗口，5 次运行的中位数。

| 操作 | 0.7.1 | 0.7.2 | 提升幅度 |
|---|---:|---:|---:|
| 冷启动（空窗口）至就绪 | 44.1 ms | 39.6 ms | 1.11× |
| 冷启动并打开 5 MB 文本文件 | 107.4 ms | 71.9 ms | 1.49× |
| 含 3 MB 图片的 Markdown 预览 | 76.9 ms | 29.4 ms | 2.6× |
| 200 KB README 的 Markdown 预览 | 174.0 ms | 176.6 ms | 持平 |
| 5 MB 文件内的按键延迟 | 1.72 ms | 1.78 ms | 持平 |
| 标签页切换 | 3.35 ms | 3.38 ms | 持平 |

## 热路径（v0.13.0）

`cargo test --release perf_report -- --ignored --nocapture --test-threads=1`

| 热路径 | 耗时 | 内存分配次数 |
|---|---:|---:|
| `syntax_py_500k_full`（全量词法分析 500 KB `.py`） | 5.89 ms | 15 |
| `syntax_py_500k_viewport`（仅分析 500 KB `.py` 中 50 个可见行） | 0.07 ms | 8 |
| `syntax_py_500k_cached`（命中视口缓存重绘） | 0.00 ms | 0 |
| `quick_open_filter_4000`（模糊排序 4,000 条目录路径） | 0.55 ms | 5 |
| `detect_5mb` / `decode_5mb`（5 MB UTF-8 检测与解码） | 0.30 ms / 5.33 ms | 0 / 1 |

语法高亮只读取屏幕上可见的行，结果会保留到文本改变为止。因此重绘已着色的文件不会分配堆内存，数兆字节的文件滚动起来依然流畅。若热路径的内存分配变多，`src/perf.rs` 中的测试会失败；`src/invariants.rs` 则用可重复的随机输入检查相关规则。
