<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad: um bloco de notas pequeno e rápido para Windows"></h1>

**Um bloco de notas pequeno e rápido para Windows 10 e 11, para os arquivos que você abre todos os dias.**

[English](README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Español](README.es.md) · **Português (Brasil)** · [العربية](README.ar.md)

[![Versão mais recente](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=vers%C3%A3o)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![Total de downloads](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=downloads)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![Compilação de CI da main](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![Licença: MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=licen%C3%A7a)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#install)
[![Feito com Rust](https://img.shields.io/badge/feito%20com-Rust-B7410E?style=flat)](README.md#build-from-source)

**6 MB** · um único arquivo · **sem IA** · **sem conta** · **sem telemetria**

[**Baixar**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[Recursos](#features) ·
[Atalhos de teclado](#shortcuts) ·
[Todos os detalhes (em inglês)](README.md) ·
[Alterações (em inglês)](CHANGELOG.md)

</div>

O aplicativo está disponível em português do Brasil. Ele usa o idioma do Windows. Para escolher outro, abra *Configurações › Idioma*. Correções de falantes nativos são bem-vindas: [como alterar um texto (em inglês)](docs/TRANSLATING.md).

<a id="install"></a>

## Instalação

Cole esta linha no PowerShell. Ela instala ou atualiza o RE:Notepad e não precisa de permissão de administrador:

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

Você também pode baixar o instalador (`-setup.exe`) ou a versão portátil (`-portable.zip`) da [versão mais recente](https://github.com/nikkoxgonzales/RENotepad/releases/latest). Os dois estão disponíveis para x64 e ARM64.

Os arquivos não têm assinatura de código, por isso o Windows SmartScreen pode mostrar um aviso na primeira vez: escolha *Mais informações › Executar assim mesmo*.

![RE:Notepad no modo escuro: o painel de pastas à esquerda, quatro guias no alto e um arquivo Python com realce de sintaxe e números de linha](docs/screenshots/dark.png)

<a id="features"></a>

## Recursos

- **Guias e exibição dividida:** até 4 painéis lado a lado.
- **Visualização de Markdown:** escreva à esquerda e veja a página à direita. Funciona offline.
- **Realce de sintaxe** para mais de 20 linguagens de configuração e programação.
- **Edição:** localizar e substituir com expressões regulares, marcadores, classificação de linhas, formatação de JSON e várias etapas de desfazer.
- **Preenchimento automático:** o restante da palavra aparece em cinza e `Tab` o aceita. Sem IA e sem rede.
- **Encontrar rápido:** painel de pastas, abertura rápida e pesquisa de comandos.
- **Mais que texto:** edite imagens, faça anotações em arquivos PDF e veja arquivos CSV, Excel, Word, SVG e ZIP.
- **O comportamento de sempre:** codificações, finais de linha e `.LOG` como no Bloco de Notas do Windows 10.
- **Do seu jeito:** modo escuro ou claro, restauração da sessão e teclas do Vim e do Helix.

<a id="shortcuts"></a>

## Atalhos de teclado

| Atalho | Ação |
|---|---|
| `Ctrl+N` ou `Ctrl+T`, `Ctrl+W` | Nova guia, fechar guia |
| `Ctrl+Shift+T` | Reabrir a guia fechada |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Próxima guia, guia anterior |
| `Ctrl+Shift+P` | Abertura rápida. Digite `>` para pesquisar comandos |
| `Ctrl+Shift+O` | Ir para um título (Markdown e Org) |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Localizar, Substituir, Ir para |
| `Ctrl+Backspace`, `Ctrl+Delete` | Excluir até a palavra anterior, até a próxima palavra |
| `Alt+Seta para cima`, `Alt+Seta para baixo` | Mover a linha ou as linhas selecionadas para cima ou para baixo |
| `Ctrl+D` | Duplicar a linha |
| `Shift+Alt+F` | Formatar JSON |
| `Ctrl+F2`, `F2` | Alternar um marcador, ir para o próximo |
| `Ctrl+Shift+M`, `Ctrl+Alt+M` | Visualização de Markdown, visualização ao vivo |
| `Ctrl+Alt+S` | Exibição dividida |
| `Ctrl+B` | Painel de pastas |
| `Ctrl+Mais`, `Ctrl+Menos`, `Ctrl+0` | Ampliar, reduzir, 100% |

## Mais informações

Todos os recursos, os visualizadores, a privacidade, as limitações conhecidas e a compilação do código-fonte estão no [README em inglês](README.md) e na [lista de recursos (em inglês)](docs/FEATURES.md).

## Desinstalação

Desinstale o RE:Notepad em *Configurações › Aplicativos*, ou exclua a pasta da versão portátil: [como desinstalar e o que fica no computador (em inglês)](docs/UNINSTALL.md).

## Licença

[MIT](LICENSE) © 2026 Nikko Gonzales
