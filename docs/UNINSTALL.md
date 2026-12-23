# Uninstall RE:Notepad

[English](UNINSTALL.md) · [简体中文](UNINSTALL.zh-CN.md) · [Back to the README](../README.md)

**First, open RE:Notepad, save the text that you want to keep, and close all its windows.** The app keeps unsaved tabs for the next start, so a closed window can still hold text that is in no file.

## With Windows Settings

Open *Settings › Apps › Installed apps* (Windows 10: *Apps & features*), find **RENotepad**, and choose *Uninstall*. For an install for all users, Windows asks for an administrator.

## With one command

Command Prompt, with no window and no question:

```cmd
"%LOCALAPPDATA%\Programs\RENotepad\RENotepad.exe" /Uninstall /VERYSILENT
```

For an install for all users:

```cmd
"%ProgramFiles%\RENotepad\RENotepad.exe" /Uninstall /ALLUSERS /VERYSILENT
```

Windows shows the administrator prompt, unless the Command Prompt already runs as administrator. If you chose another folder at the install, use that folder. An error still shows a message: add `/SUPPRESSMSGBOXES` to turn that off too. The exit code is 0 for done, 1 for failed and 2 for cancelled.

## A portable copy

Delete its folder. If `portable.ini` is in the folder, the settings and the unsaved text are there too and go with it. If not, they are in the two places under [What stays](#what-stays).

Did you set file types in *Settings › File associations* of the portable copy? Clear them there before you delete the folder.

## What goes away

- The app, its Start menu entry and its desktop shortcut.
- Its entries in *Open with*, *Default apps* and *Edit with RENotepad*. If RE:Notepad was your default app for a file type, Windows asks for another app when you open such a file. Choose Notepad there, or in *Settings › Apps › Default apps*.
- Notepad and its own jump list were never changed, so there is nothing to put back. If you pinned RE:Notepad to the taskbar, unpin it yourself.

## What stays

Your documents stay where they are. The uninstaller also leaves these, so that a new install finds them again:

| What | Where |
|---|---|
| Settings, the list of recent files, the folder of the folder pane, and **the last texts that you searched for or typed in Replace** | `HKCU\Software\RENotepad` in the registry |
| Open tabs, **also text that you never saved** | `%LOCALAPPDATA%\RENotepad` |
| The install folder in your `PATH`, if you used the install script | *Edit environment variables for your account* in the Start menu |

To delete all of these settings and the open tabs, paste this into PowerShell. **It cannot be undone.**

```powershell
Remove-Item HKCU:\Software\RENotepad -Recurse
Remove-Item "$env:LOCALAPPDATA\RENotepad" -Recurse
```

For the `PATH`: press Start, type *environment*, open *Edit environment variables for your account*, choose *Path* › *Edit*, and delete the line that ends with `RENotepad`. An old line there does no harm.

Each Windows account has its own settings and open tabs. After an uninstall for all users, each user deletes their own.
