<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad: ein kleiner, schneller Editor für Windows"></h1>

**Ein kleiner, schneller Texteditor für Windows 10 und 11, für die Dateien, die Sie jeden Tag öffnen.**

[English](README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · **Deutsch** · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [العربية](README.ar.md)

[![Neueste Version](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=Version)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![Downloads insgesamt](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=Downloads)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![CI-Build von main](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![Lizenz: MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=Lizenz)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#install)
[![Entwickelt mit Rust](https://img.shields.io/badge/entwickelt%20mit-Rust-B7410E?style=flat)](README.md#build-from-source)

**6 MB** · eine Datei · **keine KI** · **kein Konto** · **keine Telemetrie**

[**Download**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[Funktionen](#features) ·
[Tastenkombinationen](#shortcuts) ·
[Alle Details (Englisch)](README.md) ·
[Änderungen (Englisch)](CHANGELOG.md)

</div>

Die App ist auf Deutsch verfügbar. Sie folgt der Sprache von Windows. Unter *Einstellungen › Sprache* können Sie eine andere Sprache wählen. Korrekturen von Muttersprachlern sind willkommen: [So ändern Sie einen Text (Englisch)](docs/TRANSLATING.md).

<a id="install"></a>

## Installation

Fügen Sie diese Zeile in PowerShell ein. Sie installiert oder aktualisiert RE:Notepad, ohne Administratorrechte:

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

Oder laden Sie das Installationsprogramm (`-setup.exe`) oder die portable Version (`-portable.zip`) von der [neuesten Version](https://github.com/nikkoxgonzales/RENotepad/releases/latest) herunter. Beide gibt es für x64 und ARM64.

Die Dateien haben keine Codesignatur. Deshalb kann Windows SmartScreen beim ersten Start warnen: Wählen Sie *Weitere Informationen › Trotzdem ausführen*.

![RE:Notepad im dunklen Modus: links der Ordnerbereich, oben vier Registerkarten, in der Mitte eine Python-Datei mit Syntaxhervorhebung und Zeilennummern](docs/screenshots/dark.png)

<a id="features"></a>

## Funktionen

- **Registerkarten und geteilte Ansicht:** bis zu 4 Bereiche nebeneinander.
- **Markdown-Vorschau:** links schreiben, rechts die fertige Seite sehen. Funktioniert offline.
- **Syntaxhervorhebung** für mehr als 20 Konfigurations- und Programmiersprachen.
- **Bearbeiten:** Suchen und Ersetzen mit regulären Ausdrücken, Lesezeichen, Zeilen sortieren, JSON formatieren, Rückgängig in vielen Schritten.
- **AutoVervollständigen:** Der Rest eines Worts erscheint in Grau, und `Tab` übernimmt ihn. Ohne KI und ohne Netzwerk.
- **Schnell finden:** Ordnerbereich, Schnell öffnen und Befehlssuche.
- **Mehr als Text:** Bilder bearbeiten, PDF-Dateien mit Anmerkungen versehen, CSV-, Excel-, Word-, SVG- und ZIP-Dateien ansehen.
- **Vertrautes Verhalten:** Codierungen, Zeilenenden und `.LOG` wie im Editor von Windows 10.
- **Nach Ihren Wünschen:** dunkler oder heller Modus, Sitzung wiederherstellen, Vim- und Helix-Tasten.

<a id="shortcuts"></a>

## Tastenkombinationen

| Tasten | Aktion |
|---|---|
| `Strg+N` oder `Strg+T`, `Strg+W` | Neue Registerkarte, Registerkarte schließen |
| `Strg+Umschalt+T` | Geschlossene Registerkarte wieder öffnen |
| `Strg+Tab`, `Strg+Umschalt+Tab` | Nächste, vorherige Registerkarte |
| `Strg+Umschalt+P` | Schnell öffnen. Geben Sie `>` ein, um Befehle zu suchen |
| `Strg+Umschalt+O` | Zu einer Überschrift gehen (Markdown und Org) |
| `Strg+F`, `Strg+H`, `Strg+G` | Suchen, Ersetzen, Gehe zu |
| `Strg+Rücktaste`, `Strg+Entf` | Bis zum vorherigen, bis zum nächsten Wort löschen |
| `Alt+Nach-oben`, `Alt+Nach-unten` | Zeile oder markierte Zeilen nach oben oder unten verschieben |
| `Strg+D` | Zeile duplizieren |
| `Umschalt+Alt+F` | JSON formatieren |
| `Strg+F2`, `F2` | Lesezeichen umschalten, nächstes Lesezeichen |
| `Strg+Umschalt+M`, `Strg+Alt+M` | Markdown-Vorschau, Livevorschau |
| `Strg+Alt+S` | Geteilte Ansicht |
| `Strg+B` | Ordnerbereich |
| `Strg+Plus`, `Strg+Minus`, `Strg+0` | Vergrößern, verkleinern, 100 % |

## Weitere Informationen

Alle Funktionen, die Viewer, der Datenschutz, bekannte Einschränkungen und das Erstellen aus dem Quellcode stehen in der [englischen README](README.md) und in der [Funktionsliste (Englisch)](docs/FEATURES.md).

## Deinstallation

Deinstallieren Sie RE:Notepad unter *Einstellungen › Apps*, oder löschen Sie den Ordner der portablen Version: [Anleitung und was auf dem PC bleibt (Englisch)](docs/UNINSTALL.md).

## Lizenz

[MIT](LICENSE) © 2026 Nikko Gonzales
