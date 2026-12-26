<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad: Windows 用の軽くて速いメモ帳"></h1>

**毎日開くファイルのための、軽くて速い Windows 10 / 11 用のメモ帳です。**

[English](README.md) · [简体中文](README.zh-CN.md) · **日本語** · [Deutsch](README.de.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [العربية](README.ar.md)

[![最新リリース](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=%E3%83%AA%E3%83%AA%E3%83%BC%E3%82%B9)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![総ダウンロード数](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=%E3%83%80%E3%82%A6%E3%83%B3%E3%83%AD%E3%83%BC%E3%83%89)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![main ブランチの CI ビルド](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![ライセンス: MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=%E3%83%A9%E3%82%A4%E3%82%BB%E3%83%B3%E3%82%B9)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#install)
[![Rust で開発](https://img.shields.io/badge/%E9%96%8B%E7%99%BA%E8%A8%80%E8%AA%9E-Rust-B7410E?style=flat)](README.md#build-from-source)

**6 MB** · 1 つのファイル · **AI なし** · **アカウント不要** · **利用状況の収集なし**

[**ダウンロード**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[主な機能](#features) ·
[ショートカット](#shortcuts) ·
[詳しい説明 (英語)](README.md) ·
[変更履歴 (英語)](CHANGELOG.md)

</div>

アプリの表示は日本語に対応しています。言語は Windows の設定に従います。変更するには、*設定 › 言語* を開きます。翻訳の間違いや不自然な表現があれば、ぜひお知らせください。ネイティブ スピーカーの方の修正を歓迎します。[翻訳の手引き (英語)](docs/TRANSLATING.md)

<a id="install"></a>

## インストール

次の行を PowerShell に貼り付けます。RE:Notepad をインストールまたは更新します。管理者権限は不要です。

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

[最新リリース](https://github.com/nikkoxgonzales/RENotepad/releases/latest)から、インストーラー (`-setup.exe`) またはポータブル版 (`-portable.zip`) をダウンロードすることもできます。どちらも x64 版と ARM64 版があります。

ファイルにはコード署名がないため、初回の起動時に Windows SmartScreen の警告が表示されることがあります。その場合は、*詳細情報 › 実行* を選びます。

![ダーク モードの RE:Notepad: 左にフォルダー ウィンドウ、上に 4 つのタブ、中央に構文の色分けと行番号の付いた Python ファイル](docs/screenshots/dark.png)

<a id="features"></a>

## 主な機能

- **タブと分割表示:** 最大 4 つの分割ウィンドウを並べて表示できます。
- **Markdown プレビュー:** 書きながら、横でページを確認できます。オフラインで動作します。
- **構文の色分け:** 20 種類を超える設定ファイルとプログラミング言語に対応しています。
- **編集:** 正規表現での検索と置換、ブックマーク、行の並べ替え、JSON の整形、元に戻す/やり直し。
- **入力候補:** 単語の残りを灰色で表示し、`Tab` キーで確定します。AI もネットワークも使いません。
- **ファイルとコマンドの検索:** フォルダー ウィンドウ、クイック オープン、コマンドの検索。
- **ビューアーとエディター:** 画像の編集、PDF への注釈、CSV、Excel、Word、SVG、ZIP の表示。
- **メモ帳と同じ動作:** 文字コード、改行コード、`.LOG` は Windows 10 のメモ帳と同じように扱います。
- **好みの設定:** ダーク モードとライト モード、セッションの復元、Vim と Helix のキー操作。

<a id="shortcuts"></a>

## キーボード ショートカット

| ショートカット | 操作 |
|---|---|
| `Ctrl+N` または `Ctrl+T`、`Ctrl+W` | 新しいタブ、タブを閉じる |
| `Ctrl+Shift+T` | 閉じたタブを開く |
| `Ctrl+Tab`、`Ctrl+Shift+Tab` | 次のタブ、前のタブ |
| `Ctrl+Shift+P` | クイック オープン。`>` を入力するとコマンドを検索できます |
| `Ctrl+Shift+O` | 見出しへ移動 (Markdown と Org) |
| `Ctrl+F`、`Ctrl+H`、`Ctrl+G` | 検索、置換、行へ移動 |
| `Ctrl+Backspace`、`Ctrl+Delete` | 前の単語まで削除、次の単語まで削除 |
| `Alt+↑`、`Alt+↓` | 行または選択した行を上下に移動 |
| `Ctrl+D` | 行を複製 |
| `Shift+Alt+F` | JSON を整形 |
| `Ctrl+F2`、`F2` | ブックマークの設定/解除、次のブックマーク |
| `Ctrl+Shift+M`、`Ctrl+Alt+M` | Markdown プレビュー、左右に並べてプレビュー |
| `Ctrl+Alt+S` | 分割表示 |
| `Ctrl+B` | フォルダー ウィンドウ |
| `Ctrl+プラス`、`Ctrl+マイナス`、`Ctrl+0` | 拡大、縮小、100% |

## 詳しい説明

すべての機能、ビューアー、プライバシー、制限事項、ソースからのビルドについては、[英語の README](README.md) と[機能の一覧 (英語)](docs/FEATURES.md) をご覧ください。

## アンインストール

Windows の [設定] › [アプリ] から RE:Notepad をアンインストールします。ポータブル版はフォルダーを削除します。[アンインストールの方法と PC に残るもの (英語)](docs/UNINSTALL.md) をご覧ください。

## ライセンス

[MIT](LICENSE) © 2026 Nikko Gonzales
