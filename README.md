# Feather

A superlight file manager, taskbar, Start menu, desktop and tiling window manager for Windows 10/11 in one small Rust program.
About half a megabyte, a few megabytes of memory, no runtime, framework, services or network access.

**Early version.** It has been tested on one Windows 11 PC. The file manager is the safest part to start with; replacing Explorer is experimental.

## Install
Download **FeatherSetup.exe** from the [latest release](../../releases/latest) and run it. It installs for your account only
(`%LOCALAPPDATA%\Programs\Feather`), needs no administrator rights, and asks which parts you want:

- File manager only
- File manager, taskbar and Start menu (Explorer keeps running underneath)
- Replace Windows Explorer (experimental)

The program is not code-signed, so Windows may show a warning for an unknown publisher. `SHA256SUMS.txt` in the release has the checksum.
Running a newer FeatherSetup.exe updates it. For use without installing, take `feather.exe` instead.

Silent install: `FeatherSetup.exe --quiet`, with `--bar` or `--shell`, and `--default` to open folders with Feather.

**Uninstall** from Windows' list of installed apps. That puts back the Windows taskbar and folder windows.

**If the screen is stuck without a taskbar:** Ctrl+Shift+Esc > Run new task >
`%LOCALAPPDATA%\Programs\Feather\feather.exe --bar-stop`, or run `explorer.exe`.

## Commands

    feather.exe              file manager (restores your tabs)
    feather.exe "C:\folder"  one folder in its own window
    feather.exe --bar        taskbar and Start menu, over the Windows ones
    feather.exe --shell      the same plus desktop and tray, with Explorer stopped
    feather.exe --bar-stop   back to Windows from either of these
    feather.exe --wm         tiling window manager (tray icon)
    feather.exe --wm-stop    stop it, and bring back any hidden windows

## File manager
- Tabs, dual pane, sidebar with pins and drive usage, saved session, light/dark theme
- Details, list and large-icon views; natural sort; folders refresh themselves
- Filter as you type; Enter searches subfolders on several threads; `*` `?` wildcards; `text:word` looks inside files
- Copy, cut, paste and drag and drop that work with Explorer and other programs; undo/redo for moves and renames
- Rename in place, or several files at once by pattern (`Trip ###`, `old => new`)
- The real Windows right-click menu, plus open in tab, copy path, archives, SHA-256
- Extracts zip, 7z, rar, tar, gz, bz2, xz, zst, cab, iso and more, with a password where needed; creates zip, 7z and tar.*
- Preview pane (Space): text, pictures, and anything Windows can make a thumbnail of
- Folder sizes (F6), hidden files, terminal here, empty Recycle Bin

All shortcuts: `...` menu > Keyboard shortcuts.

## Window manager
Four layouts (main + stack, columns, spiral, full screen), nine workspaces, several monitors, floating windows,
drag to swap. Tiling is off until you press Alt+T. Right-click the tray icon for the shortcuts.
Settings: `%APPDATA%\Feather\wm.ini`.

## Taskbar and Start menu
Pins, open windows with live previews, clock. Left click switches or minimizes, middle click closes. Right-click an empty spot
for options: which monitors show it, icons only or with window titles, one icon per program or per window, show or hide pinned apps, start with Windows, stop Explorer, go back.
The Win key opens Feather's Start menu: all apps in their folders, search (apps, settings, files, commands), power.
It is a separate process that exists only while it is open.
Right-click an app to pin it to the taskbar. A pinned app and its open windows share one icon.

With `--bar`, Explorer keeps running and `^` swaps in its taskbar for the tray icons.
With `--shell`, Explorer is asked to exit and Feather shows the tray, notifications of tray programs, desktop, volume, Wi-Fi and
calendar itself. A guard process starts Explorer again when Feather exits, crashes or hangs. Windows' shell setting is never
changed, so a restart gives normal Windows (then Feather, if "Start with Windows" is on).

## Using it instead of Explorer
`...` menu > Default file manager opens folders, drives and Win+E in Feather, for your account only.
The same item puts Explorer back, as does `feather.exe --default-off` (`--default-on` turns it on). Without the installer, turn it off before moving or deleting feather.exe.

## Not included
Without Explorer (`--shell`): the Windows Settings app, app notifications, Task View and some Store apps may not work; classic control
panels open instead. Joining a new Wi-Fi network needs Windows; saved ones work. Desktop icons are sorted, not placed by hand.
Creating RAR files, opening archives like folders, encrypted 7z/rar, FTP, phone (MTP) browsing, thumbnails in the file list.
A move that replaced or merged existing files is not undoable for those files.

## Memory
Measured with version 0.2.0 on one Windows 11 PC, at rest. Your numbers will depend on pins, icons and monitors.

| | Reserved | Private RAM in use |
|---|---|---|
| Taskbar | 1.4 MB | 0.9 MB |
| Desktop | 2.4 MB | 1.9 MB |
| Guard | 0.9 MB | 0.5 MB |
| File manager window | 6.5 MB | 3.7 MB |

Dragging files off the desktop loads more of Windows, which stays loaded until Feather restarts.

## Building
`cargo +stable-x86_64-pc-windows-msvc build --release`. The setup program is the same file, renamed to FeatherSetup.exe. No Windows SDK or C++ runtime needed. `res/make-res.ps1` rebuilds the icon and manifest.

Shell menus, file copying, archives and opening files run in a short-lived second `feather.exe`, so the memory they
need is given back and a crashing shell extension can't take the window down. Icons for the taskbar and desktop are fetched the same way.

## Third-party code
microsoft/windows-rs (`windows-sys`, `windows-link`), `miniz_oxide` and `adler2`; see THIRD-PARTY-LICENSES.txt.
