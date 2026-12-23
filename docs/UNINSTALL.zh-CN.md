# 卸载 RE:Notepad

[English](UNINSTALL.md) · [简体中文](UNINSTALL.zh-CN.md) · [返回 README](../README.zh-CN.md)

**请先打开 RE:Notepad，保存需要保留的文本，然后关闭它的所有窗口。** 应用会为下次启动保留未保存的标签页，因此窗口关闭后，仍可能有未存入任何文件的文本。

## 通过 Windows 设置

打开 *设置 › 应用 › 安装的应用*（Windows 10：*应用和功能*），找到 **RENotepad**，选择 *卸载*。如果是为所有用户安装的，Windows 会要求管理员权限。

## 通过一条命令

在命令提示符中运行，不显示窗口，也不询问：

```cmd
"%LOCALAPPDATA%\Programs\RENotepad\RENotepad.exe" /Uninstall /VERYSILENT
```

为所有用户安装时：

```cmd
"%ProgramFiles%\RENotepad\RENotepad.exe" /Uninstall /ALLUSERS /VERYSILENT
```

除非命令提示符已以管理员身份运行，否则 Windows 会显示管理员提示。如果安装时选择了其他文件夹，请使用该文件夹。出错时仍会显示消息，加上 `/SUPPRESSMSGBOXES` 可一并关闭。退出代码：0 表示完成，1 表示失败，2 表示已取消。

## 便携版

删除它的文件夹即可。如果文件夹中有 `portable.ini`，设置和未保存的文本也在其中，会一起删除。如果没有，它们位于[会保留的内容](#会保留的内容)中的两个位置。

如果您在便携版的 *设置 › 文件关联* 中设置过文件类型，请在删除文件夹之前先在那里清除。

## 会移除的内容

- 应用本身、“开始”菜单项和桌面快捷方式。
- *打开方式*、*默认应用* 和 *使用 RENotepad 编辑* 中的条目。如果 RE:Notepad 曾是某种文件类型的默认应用，下次打开这类文件时，Windows 会让您选择其他应用。请在那里或在 *设置 › 应用 › 默认应用* 中选择记事本。
- 记事本及其跳转列表从未被改动，因此无需恢复。如果您把 RE:Notepad 固定到了任务栏，请自行取消固定。

## 会保留的内容

您的文档保持原样。卸载程序还会保留以下内容，以便重新安装后继续使用：

| 内容 | 位置 |
|---|---|
| 设置、最近打开的文件列表、文件夹面板的文件夹，以及**最近搜索和替换过的文本** | 注册表中的 `HKCU\Software\RENotepad` |
| 打开的标签页，**包括从未保存的文本** | `%LOCALAPPDATA%\RENotepad` |
| `PATH` 中的安装文件夹（如果使用过安装脚本） | “开始”菜单中的 *编辑帐户的环境变量* |

要删除以上所有设置和打开的标签页，请将以下命令粘贴到 PowerShell 中。**此操作无法撤销。**

```powershell
Remove-Item HKCU:\Software\RENotepad -Recurse
Remove-Item "$env:LOCALAPPDATA\RENotepad" -Recurse
```

清理 `PATH`：打开“开始”菜单，输入 *环境变量*，打开 *编辑帐户的环境变量*，选择 *Path* › *编辑*，删除以 `RENotepad` 结尾的那一行。留着它也没有影响。

每个 Windows 帐户都有自己的设置和打开的标签页。为所有用户卸载后，每位用户需自行删除。
