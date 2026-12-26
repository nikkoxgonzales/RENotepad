<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad: un bloc de notas pequeño y rápido para Windows"></h1>

**Un bloc de notas pequeño y rápido para Windows 10 y 11, para los archivos que abre todos los días.**

[English](README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · **Español** · [Português (Brasil)](README.pt-BR.md) · [العربية](README.ar.md)

[![Última versión](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=versi%C3%B3n)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![Descargas totales](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=descargas)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![Compilación de CI de main](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![Licencia: MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=licencia)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#install)
[![Hecho con Rust](https://img.shields.io/badge/hecho%20con-Rust-B7410E?style=flat)](README.md#build-from-source)

**6 MB** · un solo archivo · **sin IA** · **sin cuenta** · **sin telemetría**

[**Descargar**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[Funciones](#features) ·
[Atajos de teclado](#shortcuts) ·
[Todos los detalles (en inglés)](README.md) ·
[Cambios (en inglés)](CHANGELOG.md)

</div>

La aplicación está disponible en español. Usa el idioma de Windows. Para elegir otro, abra *Configuración › Idioma*. Las correcciones de hablantes nativos son bienvenidas: [cómo cambiar un texto (en inglés)](docs/TRANSLATING.md).

<a id="install"></a>

## Instalación

Pegue esta línea en PowerShell. Instala o actualiza RE:Notepad y no necesita permisos de administrador:

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

También puede descargar el instalador (`-setup.exe`) o la versión portátil (`-portable.zip`) de la [última versión](https://github.com/nikkoxgonzales/RENotepad/releases/latest). Ambos están disponibles para x64 y ARM64.

Los archivos no tienen firma de código, por lo que Windows SmartScreen puede mostrar una advertencia la primera vez: elija *Más información › Ejecutar de todas formas*.

![RE:Notepad en modo oscuro: el panel de carpetas a la izquierda, cuatro pestañas arriba y un archivo de Python con resaltado de sintaxis y números de línea](docs/screenshots/dark.png)

<a id="features"></a>

## Funciones

- **Pestañas y vista dividida:** hasta 4 paneles en paralelo.
- **Vista previa de Markdown:** escriba a la izquierda y vea la página a la derecha. Funciona sin conexión.
- **Resaltado de sintaxis** para más de 20 lenguajes de configuración y programación.
- **Edición:** buscar y reemplazar con expresiones regulares, marcadores, ordenar líneas, dar formato a JSON y deshacer varios pasos.
- **Autocompletar:** el resto de la palabra aparece en gris y `Tab` lo acepta. Sin IA y sin conexión de red.
- **Encontrar rápido:** panel de carpetas, apertura rápida y búsqueda de comandos.
- **Más que texto:** edite imágenes, haga anotaciones en archivos PDF y vea archivos CSV, Excel, Word, SVG y ZIP.
- **El comportamiento de siempre:** codificaciones, finales de línea y `.LOG` como en el Bloc de notas de Windows 10.
- **A su gusto:** modo oscuro o claro, restauración de la sesión y teclas de Vim y Helix.

<a id="shortcuts"></a>

## Atajos de teclado

| Atajo | Acción |
|---|---|
| `Ctrl+N` o `Ctrl+T`, `Ctrl+W` | Nueva pestaña, cerrar pestaña |
| `Ctrl+Mayús+T` | Volver a abrir la pestaña cerrada |
| `Ctrl+Tab`, `Ctrl+Mayús+Tab` | Pestaña siguiente, pestaña anterior |
| `Ctrl+Mayús+P` | Apertura rápida. Escriba `>` para buscar comandos |
| `Ctrl+Mayús+O` | Ir a un encabezado (Markdown y Org) |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Buscar, Reemplazar, Ir a |
| `Ctrl+Retroceso`, `Ctrl+Supr` | Eliminar hasta la palabra anterior, hasta la palabra siguiente |
| `Alt+Flecha arriba`, `Alt+Flecha abajo` | Mover la línea o las líneas seleccionadas hacia arriba o hacia abajo |
| `Ctrl+D` | Duplicar la línea |
| `Mayús+Alt+F` | Dar formato a JSON |
| `Ctrl+F2`, `F2` | Alternar un marcador, ir al siguiente |
| `Ctrl+Mayús+M`, `Ctrl+Alt+M` | Vista previa de Markdown, vista previa en vivo |
| `Ctrl+Alt+S` | Vista dividida |
| `Ctrl+B` | Panel de carpetas |
| `Ctrl+Más`, `Ctrl+Menos`, `Ctrl+0` | Acercar, alejar, 100 % |

## Más información

Todas las funciones, los visores, la privacidad, las limitaciones conocidas y la compilación desde el código fuente están en el [README en inglés](README.md) y en la [lista de funciones (en inglés)](docs/FEATURES.md).

## Desinstalación

Desinstale RE:Notepad en *Configuración › Aplicaciones*, o elimine la carpeta de la versión portátil: [cómo desinstalar y qué queda en el equipo (en inglés)](docs/UNINSTALL.md).

## Licencia

[MIT](LICENSE) © 2026 Nikko Gonzales
