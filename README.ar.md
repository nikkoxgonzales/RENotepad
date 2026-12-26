<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad: محرر نصوص صغير وسريع لنظام Windows"></h1>

**محرر نصوص صغير وسريع لنظامي Windows 10 و11، للملفات التي تفتحها كل يوم.**

[English](README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · **العربية**

[![أحدث إصدار](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=release)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![إجمالي التنزيلات](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=downloads)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![إنشاء CI للفرع main](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![الترخيص: MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=license)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#install)
[![مكتوب بلغة Rust](https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat)](README.md#build-from-source)

<p dir="rtl"><b>6 MB</b> · ملف واحد · <b>بلا ذكاء اصطناعي</b> · <b>بلا حساب</b> · <b>بلا بيانات تتبّع</b></p>

[**تنزيل**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[الميزات](#features) ·
[اختصارات لوحة المفاتيح](#shortcuts) ·
[كل التفاصيل (بالإنجليزية)](README.md) ·
[التغييرات (بالإنجليزية)](CHANGELOG.md)

</div>

<div dir="rtl">

التطبيق متوفر باللغة العربية، ويتبع لغة Windows. لاختيار لغة أخرى، افتح *الإعدادات › اللغة*. نرحّب بتصحيحات الناطقين باللغة: [كيفية تغيير نص (بالإنجليزية)](docs/TRANSLATING.md).

لكتابة النص من اليمين إلى اليسار، اختر *عرض › النص من اليمين إلى اليسار*.

<a id="install"></a>

## التثبيت

الصق هذا السطر في PowerShell. يثبّت RE:Notepad أو يحدّثه، دون أذونات المسؤول:

</div>

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

<div dir="rtl">

أو نزّل برنامج التثبيت (<code dir="ltr">-setup.exe</code>) أو النسخة المحمولة (<code dir="ltr">-portable.zip</code>) من [أحدث إصدار](https://github.com/nikkoxgonzales/RENotepad/releases/latest). كلاهما متوفر لأجهزة x64 وARM64.

لا تحمل الملفات توقيعًا رقميًا للتعليمات البرمجية، لذلك قد يعرض Windows SmartScreen تحذيرًا عند التشغيل الأول: اختر *مزيد من المعلومات › التشغيل على أي حال*.

![RE:Notepad في الوضع الداكن: جزء المجلدات على اليسار، وأربع علامات تبويب، وملف Python مع تمييز بناء الجملة وأرقام الأسطر](docs/screenshots/dark.png)

<a id="features"></a>

## الميزات

- **علامات التبويب وتقسيم العرض:** حتى 4 أجزاء جنبًا إلى جنب.
- **النص من اليمين إلى اليسار:** للعربية والعبرية والفارسية، مع أرقام الأسطر على اليمين.
- **معاينة Markdown:** اكتب في جهة وشاهد الصفحة المنسّقة في الجهة الأخرى. تعمل دون اتصال.
- **تمييز بناء الجملة** لأكثر من 20 لغة برمجة وتكوين.
- **التحرير:** بحث واستبدال بالتعبيرات النمطية، وإشارات مرجعية، وفرز الأسطر، وتنسيق JSON، وتراجع متعدد الخطوات.
- **الإكمال التلقائي:** تظهر بقية الكلمة باللون الرمادي، ويدرجها المفتاح `Tab`. بلا ذكاء اصطناعي وبلا شبكة.
- **وصول سريع:** جزء المجلدات، والفتح السريع، والبحث في الأوامر.
- **أكثر من نص:** حرّر الصور، وأضف التعليقات إلى ملفات PDF، واعرض ملفات CSV وExcel وWord وSVG وZIP.
- **سلوك مألوف:** الترميزات ونهايات الأسطر و`.LOG` كما في المفكرة في Windows 10.
- **كما تفضّل:** الوضع الداكن أو الفاتح، واستعادة الجلسة، ومفاتيح Vim وHelix.

<a id="shortcuts"></a>

## اختصارات لوحة المفاتيح

| المفاتيح | الإجراء |
|---|---|
| `Ctrl+N` أو `Ctrl+T`، `Ctrl+W` | علامة تبويب جديدة، إغلاق علامة التبويب |
| `Ctrl+Shift+T` | إعادة فتح علامة التبويب المغلقة |
| `Ctrl+Tab`، `Ctrl+Shift+Tab` | علامة التبويب التالية، السابقة |
| `Ctrl+Shift+P` | فتح سريع. اكتب `>` للبحث في الأوامر |
| `Ctrl+Shift+O` | الانتقال إلى عنوان (Markdown وOrg) |
| `Ctrl+F`، `Ctrl+H`، `Ctrl+G` | بحث، استبدال، الانتقال إلى |
| `Ctrl+Backspace`، `Ctrl+Delete` | الحذف حتى الكلمة السابقة، حتى الكلمة التالية |
| `Alt+Up`، `Alt+Down` | نقل السطر أو الأسطر المحددة لأعلى أو لأسفل |
| `Ctrl+D` | تكرار السطر |
| `Shift+Alt+F` | تنسيق JSON |
| `Ctrl+F2`، `F2` | تبديل إشارة مرجعية، الانتقال إلى الإشارة التالية |
| `Ctrl+Shift+M`، `Ctrl+Alt+M` | معاينة Markdown، المعاينة المباشرة |
| `Ctrl+Alt+S` | تقسيم العرض |
| `Ctrl+B` | جزء المجلدات |
| `Ctrl+Plus`، `Ctrl+Minus`، `Ctrl+0` | تكبير، تصغير، 100% |

## مزيد من المعلومات

كل الميزات والعارضات والخصوصية والقيود المعروفة وكيفية الإنشاء من التعليمات البرمجية المصدر موجودة في [ملف README بالإنجليزية](README.md) وفي [قائمة الميزات (بالإنجليزية)](docs/FEATURES.md).

## إلغاء التثبيت

ألغِ تثبيت RE:Notepad من *الإعدادات › التطبيقات*، أو احذف مجلد النسخة المحمولة: [كيفية إلغاء التثبيت، وما يبقى على الكمبيوتر (بالإنجليزية)](docs/UNINSTALL.md).

## الترخيص

[MIT](LICENSE) © 2026 Nikko Gonzales

</div>
