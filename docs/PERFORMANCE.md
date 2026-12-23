# Performance

[English](PERFORMANCE.md) · [简体中文](PERFORMANCE.zh-CN.md) · [Back to the README](../README.md)

Each table names the version that it measured. A newer version can be faster or slower. The scripts are in [tests/perf/](../tests/perf/), so you can measure your own PC.

## Everyday actions (v0.29.0)

Intel Core i5-13500HX, 32 GB RAM, Windows 11 (10.0.26300), release build. Each number is the median of 9 runs (15 for the starts with no session). The runs of the two versions alternate, so other work on the PC hits both. Memory is the private memory of the process.

| Action | v0.28.0 | v0.29.0 |
|---|---:|---:|
| One wheel notch in a 5 MB file | 2.02 ms | 1.84 ms |
| Switch tab, the command alone | 3.76 ms | 3.21 ms |
| Switch tab, with the paint | 6.43 ms | 6.10 ms |
| Key press in a 20 KB text file | 1.39 ms | 1.38 ms |
| Key press with the file in two panes | 5.30 ms | 5.06 ms |
| Key press in a 5 MB file | 2.89 ms | 2.92 ms |
| Start with a restored session of 10 tabs | 263 ms | 262 ms |
| Start, empty window | 117 ms | 118 ms |
| Start with a 5 MB file | 169 ms | 165 ms |
| Memory with a 5 MB file | 26.8 MB | 26.9 MB |

The middle half of the runs spreads over up to 22 % of a number. Only the tab switch command got faster by more than that in two series of 9 runs. The other rows did not change. A scroll paints only the lines that it brings in, when they hold only ASCII text and nothing is selected.

To measure two builds against each other:

```sh
pwsh tests/perf/journeys.ps1 -Exe old.exe,new.exe -Runs 9
```

## Startup (v0.19.0)

Intel Core i5-13500HX, 32 GB RAM, Windows 11 (10.0.26300), release build. Each number is the median of 9 runs. Each run starts a fresh process with a hidden window.

| Scenario | v0.18.0 | v0.19.0 | Improvement |
|---|---:|---:|---:|
| Cold start (empty window to ready) | 89.6 ms | **86.0 ms** (min 73.7 ms) | **1.04x** |
| Cold start with small text file (4 KB) | 157.8 ms | **85.1 ms** (min 75.4 ms) | **1.85x** (-46%) |
| Cold start with 5 MB text file | 220.0 ms | **156.6 ms** (min 129.9 ms) | **1.40x** (-29%) |

What makes the start short:

- The viewer and dialog DLLs load at their first use: `d2d1.dll`, `d3d11.dll`, `winhttp.dll`, `comdlg32.dll`, `oleaut32.dll` and WinRT.
- The popup menus and the folder tree (`SysTreeView32`) are made when they are needed.
- The registry and the screen scale are read once, not twice.
- The shell's recent-file entry, the folder icons and the update check wait until the first frame is on the screen.

To measure it:

```sh
pwsh tests/perf/journeys.ps1 -Exe target\release\RENotepad.exe -Runs 9
```

## Viewers (v0.15.2)

Intel Core i5-13500HX, 31.7 GB RAM, Windows 11 (10.0.26300), release build. Each number is the median of 5 runs, each in a fresh process. *Open* is the time to the first paint. *Step* is one of 20 scroll or zoom steps. *Peak memory* is the peak working set.

| Viewer & Fixture | File Size | Open (`v0.15.1`) | Open (`v0.15.2`) | Step (`v0.15.2`) | Peak Memory (`v0.15.1` → `v0.15.2`) |
|---|---:|---:|---:|---:|---:|
| **CSV** (`csv-large.csv`, 100k+ rows) | 13.4 MB | 231.6 ms | **114.4 ms** (2.02×) | 7.39 ms | 178.8 MB → **118.6 MB** |
| **CSV** (`csv-typical.csv`) | 669 KB | 54.9 ms | **41.1 ms** (1.34×) | 7.50 ms | 43.2 MB → **35.1 MB** |
| **XLSX** (`xlsx-large.xlsx`, multi-sheet) | 1.7 MB | 198.0 ms | **182.1 ms** (1.09×) | 6.65 ms | 63.7 MB → **55.3 MB** |
| **XLSX** (`xlsx-typical.xlsx`) | 176 KB | 57.1 ms | **46.1 ms** (1.24×) | 6.84 ms | 38.0 MB → **31.7 MB** |
| **ZIP** (`zip-large.zip`) | 5.7 MB | 120.4 ms | **93.5 ms** (1.29×) | 5.88 ms | 42.2 MB → **33.4 MB** |
| **PDF** (`pdf-large.pdf`) | 1.6 MB | 22.0 ms | **28.2 ms** | 0.66 ms | 36.7 MB → **31.5 MB** |
| **DOCX** (`docx-large.docx`) | 83 KB | 47.2 ms | **49.3 ms** | 1.88 ms | 43.1 MB → **38.1 MB** |
| **RTF** (`rtf-large.rtf`) | 3.1 MB | 146.2 ms | **146.4 ms** | 1.99 ms | 61.2 MB → **53.8 MB** |
| **Markdown preview** (`markdown-large.md`) | 308 KB | 174.3 ms | **173.8 ms** | 2.87 ms | 46.4 MB → **41.7 MB** |
| **JPEG** (`image-large.jpg`, 6000×4000) | 4.0 MB | 96.3 ms | **87.4 ms** (1.10×) | 1.72 ms | 219.7 MB → **124.1 MB** |
| **SVG** (`svg-small.svg`) | 2.5 KB | 190.6 ms | **34.4 ms** (5.54×) | 1.01 ms | 62.0 MB → **41.2 MB** |
| **SVG** (`svg-typical.svg`) | 278 KB | 197.1 ms | **53.5 ms** (3.68×) | 1.37 ms | 70.1 MB → **45.4 MB** |

To measure it:

```sh
pwsh scripts/gen-viewer-fixtures.ps1
pwsh tests/perf/viewers.ps1 -Runs 5
```

## Older timings (v0.7.1 and v0.7.2)

`tests/perf/journeys.ps1` on Windows 11, release build, hidden window, median of 5 runs.

| Operation | 0.7.1 | 0.7.2 | Improvement |
|---|---:|---:|---:|
| Cold start (empty) to ready | 44.1 ms | 39.6 ms | 1.11× |
| Cold start with 5 MB text file | 107.4 ms | 71.9 ms | 1.49× |
| Markdown preview with 3 MB image | 76.9 ms | 29.4 ms | 2.6× |
| Markdown preview of 200 KB README | 174.0 ms | 176.6 ms | Same |
| Keystroke latency in 5 MB file | 1.72 ms | 1.78 ms | Same |
| Tab switch | 3.35 ms | 3.38 ms | Same |

## Hot paths (v0.13.0)

`cargo test --release perf_report -- --ignored --nocapture --test-threads=1`

| Hot path | Time | Allocations |
|---|---:|---:|
| `syntax_py_500k_full` (lex 500 KB `.py` end-to-end) | 5.89 ms | 15 |
| `syntax_py_500k_viewport` (lex 50 visible lines in 500 KB `.py`) | 0.07 ms | 8 |
| `syntax_py_500k_cached` (cached viewport repaint hit) | 0.00 ms | 0 |
| `quick_open_filter_4000` (fuzzy-rank 4,000 folder paths) | 0.55 ms | 5 |
| `detect_5mb` / `decode_5mb` (UTF-8 detect + decode) | 0.30 ms / 5.33 ms | 0 / 1 |

Only the lines on the screen are read for colors, and the result is kept until the text changes. So a repaint of a colored file allocates no heap memory, and scrolling stays quick in a file of several megabytes. The tests in `src/perf.rs` fail when a hot path starts to allocate more, and `src/invariants.rs` checks the rules behind it on random but repeatable input.
