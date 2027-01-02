# Feather By Bori3Design

A superlight file manager, taskbar, Start menu, desktop and tiling window manager for Windows 10/11 in one small Rust program.
About 2.1 megabytes, a few megabytes of memory, no runtime, framework or services. It only goes online when you press a button for it: looking for updates.

![The Start menu, the file manager and the taskbar](docs/desktop.webp)

**Tested on a real Windows 11 PC**, where it runs in place of Explorer: taskbar, Start menu, desktop, panels, settings, file manager and update checks. The file manager is the safest part to start with; replacing Explorer is the biggest step.

## Pictures
Taken from the running program with demo files, then placed on a plain background.

![Taskbar](docs/taskbar.webp)

| Start menu, and a sum typed into it | Home panel and quick settings |
| --- | --- |
| ![Start menu](docs/start.webp) | ![Panels](docs/panels.webp) |
| **Two folders side by side** | **Preview** |
| ![Two folders](docs/files-two.webp) | ![Preview](docs/files-preview.webp) |
| **All shortcuts, one Win+F1 away** | **Emoji, and finding files on all drives** |
| ![All shortcuts](docs/settings-help.webp) | ![Emoji and search](docs/emoji-search.webp) |

<details><summary><b>The settings window, page by page</b></summary>

| | |
| --- | --- |
| ![Taskbar look](docs/settings-look.webp) | ![Taskbar parts](docs/settings-parts.webp) |
| ![Taskbar apps](docs/settings-pins.webp) | ![Taskbar behaviour](docs/settings-behave.webp) |
| ![Shortcuts and corners](docs/settings-keys.webp) | ![Files and tiling](docs/settings-files.webp) |
| ![Background and effects](docs/settings-personal.webp) | ![Mouse and keyboard](docs/settings-input.webp) |
| ![Power](docs/settings-power.webp) | ![Accessibility](docs/settings-access.webp) |

There are more pages for display, sound, network, Bluetooth, apps, storage, time and language, privacy, environment variables, updates, and about this PC.

</details>

## Install
Download **FeatherSetup.exe** from the [latest release](../../releases/latest) and run it. It installs for your account only
(`%LOCALAPPDATA%\Programs\Feather`), needs no administrator rights, and asks which parts you want:

- File manager only
- File manager, taskbar and Start menu (Explorer keeps running underneath)
- Replace Windows Explorer (experimental)

The program is not code-signed, so Windows may show a warning for an unknown publisher. `SHA256SUMS.txt` in the release has the checksum.
To update, use Settings > Updates > Look for updates, or run a newer FeatherSetup.exe; both keep your settings. For use without installing, take `feather.exe` instead.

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
    feather.exe --tasks      task manager
    feather.exe --vitals     load, temperatures, clock, memory, network and drives
    feather.exe --board      the same as a dashboard for a side screen
    feather.exe --table "C:\list.csv"   CSV file as a table
    feather.exe --play       music player (files or folders may follow)
    feather.exe --stick      new sticky note
    feather.exe --ports      which program uses the network
    feather.exe --space      what takes the space on a drive or in a folder
    feather.exe --seek       find files and folders on all drives (a text to look for may follow)
    feather.exe --same       duplicate files in a folder
    feather.exe --view       show a picture (its path follows)
    feather.exe --settings   all settings (a page may follow: look, parts, pins, behave, keys, help, display, sound, ...)
    feather.exe --edit       text editor (the path of a file may follow)
    feather.exe --shot       screenshot of an area (a number after it: seconds to wait)
    feather.exe --gif        record an area of the screen as a GIF; the same again stops it
    feather.exe --diff       compare two text files (both paths follow)
    feather.exe --ruler      measure on the screen in pixels
    feather.exe --qr         QR code of a text (the text may follow)
    feather.exe --stopwatch  start or stop the stopwatch in the taskbar
    feather.exe --wm         tiling window manager (tray icon)
    feather.exe --wm-stop    stop it, and bring back any hidden windows

## File manager
- Tabs, dual pane, sidebar with pins and drive usage, saved session. Drag a tab to move it, also to the other pane; right-click it to copy it or close the others
- The path in parts: click one to go there, the arrow behind it for the folders in it, or drop files on it. Click the rest of the box (or Ctrl+L) to type
- Themes: as Windows, dark, light, or coloured after your wallpaper (`...` menu)
- Details, list and large-icon views; natural sort; folders refresh themselves
- Each folder remembers its view and sorting (`%APPDATA%\Feather\views.ini`). `...` menu > Use this view for all folders sets one for all and forgets the rest
- Paste a copied picture or text into a folder and it becomes a file
- Large icons show what is in pictures, videos, music covers and PDFs, as far as Windows can. They are made by a process that ends again
- Copy or move to any folder by typing a few letters of its name (Shift+F7, Shift+F8; without a second pane F7 and F8 do the same). Ctrl+Z takes a move back
- Go to or run (Ctrl+P): type a few letters of a folder you have been in, or of any command. `hopo` finds `Holiday Photos`
- Filter as you type; Enter searches subfolders on several threads; `*` `?` wildcards; `text:word` looks inside files
- Show only some files (Ctrl+J), or type it: `kind:picture`, `size:>10mb`, `size:1mb-5mb`, `date:week`, `date:2026-05`, `date:<2025`, `ext:jpg;png`, `not:copy`. They can be combined, and work in subfolder searches too
- Copy, cut, paste and drag and drop that work with Explorer and other programs; undo/redo for moves, renames and deletions
- Rename in place, or several files at once by pattern (`Trip ###`, `old => new`), with the new names shown while you type. `<date>`, `<time>`, `<taken>` (when a photo was taken), `<upper>`, `<lower>`, `<title>`, `<folder>` and `<1-4>` (letters of the old name) stand for what they say
- Compare two text files side by side (select both, or one in each pane, then right-click > File tools): the changed part of each line is marked. It can show only the differences and ignore spaces. Up to 16 MB each; nothing is written
- The real Windows right-click menu, plus open in tab, copy path, archives, SHA-256
- Archives open like folders: look around, search, open files, copy them out
- ZIP files can be changed from inside: paste or drop files in, delete, rename, new folder. The new archive is written next to the old one and read back before it takes its place, which needs room for both. Unusual ZIP files, such as self-extracting ones, and all other formats stay read-only
- Extracts zip, 7z, rar, tar, gz, bz2, xz, zst, cab, iso and more, with a password where needed; creates zip, 7z and tar.*
- Linux drives: ext2, ext3 and ext4 partitions are listed under This PC, and disk images of them (`.img`, `.dd`, `.ext2`, `.ext3`, `.ext4`, also with several partitions) open like folders. Look around, search, open files, copy them out. They are only read, never written to. Windows lets only an administrator read such a partition, so it asks once; a small process with those rights then hands out blocks of Linux partitions, answers only Feather, and ends with the last file manager window. A drive that was pulled out while in use is shown as its journal says it should be. Not read: encrypted drives (LUKS), LVM, RAID, Btrfs, XFS. Tested with disk images only so far, not yet with a real Linux partition
- Find on all drives (Ctrl+Shift+F, or Win+F with the taskbar): reads the drives when asked, so there is no index and nothing runs in between
- Find duplicate files: compares whole contents, always keeps one copy, and moves the others to the Recycle Bin. Hidden folders are left out
- Picture viewer: arrows for the next one, wheel to zoom, R to turn, H to mirror, C to cut out a part, Ctrl+S to save a copy as it is shown, I for size, date and camera, F11 full screen, S for a slide show, P to stop a moving GIF, T for a row of small pictures, Ctrl+Shift+C to copy the picture itself. Right-click for these and for using it as desktop background. `...` menu > Open pictures in Feather turns it off. The picture itself is never changed: cut, turned and mirrored ones become new files next to it, without what the camera noted
- Copy pictures without private details (right-click > Pictures): the place, camera, time, names and hidden videos in the file are left out, the picture stays the same bit for bit. JPG, PNG and WebP
- Copies many small files on several threads; anything unusual, such as a name that is taken, is left to Windows' own copying
- Permanent deletion (Shift+Delete) runs on several threads, asks once, and never follows links
- Preview pane (Space): text, pictures, and anything Windows can make a thumbnail of, with what is known about it: size, length, camera, artist, number of pages. For a folder: how many files, how large, and the largest ones (it stops counting after 4 seconds). For an archive: what is in it (formats other than ZIP up to 64 MB)
- Colour marks for files and folders (right-click > Colour)
- Compare both panes (Ctrl+Shift+D): selects what the other side lacks or has in an older version
- "What takes the space here": a map of the biggest folders
- Remove empty folders (right-click the background, or `Ctrl+P`, then `empty folders`): lists them and asks first. Folders with any file in them, hidden folders, links, `.git` and `node_modules` are left alone
- Replace text in files (right-click > File tools): type `old text => new text`. It says how often it is in which file and asks first, leaves everything else in the files as it is, and keeps the old files in `Before replacing.zip`
- Bring files out of subfolders (right-click a folder > File tools, or `Ctrl+P`, then `bring files`): taken names get a number, and Ctrl+Z puts everything back
- Put the selected files into a new folder (Ctrl+G), and select by name or pattern such as `*.jpg; *.png` (Ctrl+Shift+A)
- Paste copied files as shortcuts (Ctrl+Shift+V), or as links: the same file in two places without using space twice, or a folder that opens another one. Nothing needs an administrator; a link to a file on another drive needs Windows' developer mode
- Sort files into folders (`Ctrl+P`, then `sort files`): by kind, month, year or file ending; the selected files, or all that are shown. It asks first, never replaces a file, and Ctrl+Z brings them back
- SHA-256 of a file (right-click). If you copied a checksum from a download page, it says whether the file matches (MD5, SHA-1, SHA-256, SHA-512)
- Sets of tabs (`...` menu): save the open tabs under a name and open them again later. The mouse wheel over the tabs switches between them
- What is using this? (right-click): the programs that have a file open, and asks them to close if you want
- Make smaller copies (right-click pictures): any number at once, turned upright, next to the originals
- Pictures to JPG or PNG, or all of them into one PDF with a page for each (right-click > Pictures). A file that is there already is never replaced
- Right-click > File tools: change the date of files (typed, now, or when a photo was taken), split a large file into parts and join them, write a `SHA256SUMS.txt` for a folder and check one. All of these are in `Ctrl+P` too, as are a copy of the file list for a spreadsheet and a QR code
- Bring the other pane up to date (`Ctrl+P`, then `update`): copies what is new or newer from this folder to the other one. It says what it would do first, and deletes nothing
- The preview shows files that are not text as bytes, and the status line shows the Git branch of the folder
- Text editor (Ctrl+E, or right-click > Edit text; "text editor" in Start): dark and light, find and replace, go to a line, undo of every step, zoom with Ctrl and the wheel. "Change the text" in its menu sorts lines, removes repeated or empty ones, changes upper and lower case, checks and indents JSON, and counts words; Alt+Up and Down move a line. A file is saved the way it was: same encoding, line ends, rights and links. It tells you when another program changes the file, and refuses files that are not text. Up to 32 MB
- CSV files as a table: sort by any column, search, sums; 200,000 lines open in about 0.1 seconds
- Music player for files and folders, with next, repeat and mixing
- ZIP files with a password (AES-256), a backup of a folder with the date in its name, many new folders at once, new files from templates
- Notes on files, and a list of all of them; marks for read-only, hidden and "from the internet"; folder comparison by content; shortcuts that lead nowhere
- Pictures to icons or a moving GIF, two pictures side by side, and the text in a picture
- Folder sizes (F6), hidden files, terminal here, empty Recycle Bin

Files opened from an archive are read-only copies in `%TEMP%\Feather opened`. Those older than a day are removed the next time you open one.

Ctrl+P remembers the last 200 folders you visited in `%APPDATA%\Feather\folders.ini`, on this PC only. Type `forget` in the box to clear the list.

All shortcuts: `...` menu > Keyboard shortcuts.

## Window manager
Four layouts (main + stack, columns, spiral, full screen), nine workspaces, several monitors, floating windows,
drag to swap. Tiling is off until you press Alt+T. Right-click the tray icon for the shortcuts.
Settings: `%APPDATA%\Feather\wm.ini`.

## Taskbar and Start menu
The taskbar is a row of floating islands: processor, memory, status and clock, a pill, your apps, free disk space, desktop. Its colours come from your
wallpaper. Everything about it is set in Settings (Win+I). Right-click an empty part for that, the Task Manager and pinning an app; right-click an app to pin or unpin it.
Left click on an app switches or minimizes, middle click closes, right click pins, and dragging puts pins in another order. A pinned app and its open windows share one icon.
Turn the mouse wheel over an app to change the volume of that app only. Win+Ctrl+T keeps the current window above all others, or lets it go.
Right-click an app for what it offers itself, such as "New window", as on the Windows taskbar; the file manager lists the folders you used last.
"Move to the other monitor" is there too. The clock can show seconds; that draws it once a second, so it is off at first.
The wheel over the desktop button goes to the next virtual desktop. Without Explorer, Feather has its own: see below.
The taskbar can hide until the mouse is at the edge of the screen, and hardly anything runs while it waits. It comes up by itself for a reminder, a timer that has ended, or a low battery.

- **Pill**: click for the home panel with timer, to-do list, a shelf for files (drop them on the bar), notifications, calendar and your own events, and the playing song
- **Start** (Win key): all apps as tiles in their folders, or as a list; search for apps, settings, files and commands; type a sum, or `5 km in miles`, to get the result; `timer 10` or `timer 1h 30` starts a timer. Also `time in tokyo`, `days until 25 dec`, `in 45 days`, `password 20`, `uuid`, `#ff8800`, `255 in hex`, `20% of 80`, `roll dice`, `flip a coin`, `base64 some text`, `count some text`: Enter copies the answer. Passwords are made on this PC and kept out of the clipboard lists. `remind me in 20 min to eat` or `remind me tomorrow 9:30 dentist` puts it in the calendar and tells you at that time, while the taskbar is running. Commands work too: `lock`, `sleep`, `restart`, `shut down` (asks first), `empty recycle bin`.
  A web address opens in your browser, as does a web search if you pick it (Google; `search=https://...%s` in `%APPDATA%\Feather\start.ini` sets another). Nothing typed is sent before that. The power button can also shut the PC down later
- **Settings** (Win+I, the gear, or right-click the taskbar > Settings): one window with a search over everything, usable with the keyboard.
  - *Taskbar*: six ready-made styles (islands, classic strip, dock, compact, clear, blocks); size, icon size, room, round corners, see-through, light or dark, accent colour; which parts are shown and in which order; pinned apps and their order; clock and date; the home pill's text; hiding, screens, previews, keys, starting with Windows
  - *Windows*: screens (resolution, rate, scale, HDR, turning, arranging, night light; goes back by itself after 15 seconds unless you keep it), sound devices and the level of each app, Wi-Fi with passwords for new networks, proxy, Bluetooth, background, effects, mouse, keyboard, power, installed apps, drives, time zone, formats, privacy, accessibility, about this PC
  - *Virus protection*: what Microsoft Defender says about this PC, quick and full scans, new definitions, and what it has found. Windows Security leads here while Explorer is not running; nothing on this page can switch protection off
  - *Updates*: looks for Windows updates and installs them, all or one by one, without Explorer. Installing needs an administrator, so Windows asks. Updates with terms to accept open Windows' own page. Below it, a button looks for a newer Feather on GitHub, loads its setup program, compares it with the published checksum and opens it
  - What only an administrator can change, and what has no public way in (VPN, new languages, PIN), opens the matching window of Windows. A few of those need Explorer
- **Vitals** (click processor, memory or graphics): load with a chart, temperature, clock, watts and fan of the graphics card, memory, network, drives and the busiest programs. This is [Vitals By Bori3Design](https://github.com/09axel10/vitals-by-bori3design), built in
  - "Side screen" opens it as a dashboard of its own. Right-click it for full screen (F11), always on top, dim (D), colours and see-through. It comes back with Feather until you close it, and draws nothing while it is covered or the screen is off
  - The temperature of the processor needs the [PawnIO](https://pawnio.eu) driver and an administrator. "Show temperature" starts a small helper for it, which ends with Feather; Windows asks each time
  - Asking a graphics card for its load wakes it up. While it rests, the taskbar asks only once a minute
- **Sticky notes** (`sticky note` in Start): small notes on the desktop that come back with Feather
- **Window places** (`remember` in Start): keep where all windows are, and put them back later
- **Second time zone** in the home panel, reminders that repeat (`remind every 30 min drink`), and a short note when Caps Lock or Num Lock changes or a program starts to use the microphone or camera
- **Saving power**: while Windows' battery saver is on, animations stop and the meters change every 10 seconds instead of 2. Settings > Taskbar behaviour can make that always or never
- **Dark in the evening** (Settings > Background and effects): Windows changes to dark in the evening and back in the morning, while the taskbar is running; off at first
- **Settings in one file** (Settings > Taskbar behaviour): save the taskbar, pins, keys, file manager, colour marks and tiling, and bring them back later or on another PC. History, notes and passwords are not in it. Use only files you trust: they also set which programs your pins and keys open
- **All shortcuts** (Win+F1, or Settings): every key and mouse move in one list, your own keys first. The search box at the top finds one by what it does or by its key
- **Shortcuts and corners** (Settings): rest the mouse in a corner of the screen to open Start, show the desktop, lock the PC and more; off until you choose something, and quiet during full-screen games and films. Give Feather's tools and any program a key of their own with Ctrl+Alt. On keyboards with AltGr, Windows treats that key as Ctrl+Alt, so avoid letters you type with it
- **Moving windows**: hold Win and drag anywhere in a window; the right button changes its size. Let go at the top edge for full size, at a side for half. The mouse is only followed while Win is held
- **Alt and the key above Tab** goes to the next window of the same program. Win+Home (without Explorer) minimizes all other windows, and brings them back
- **Programs open where they were** (off at first): the first window of a program gets the place and size of its last one, if that screen is still there. Kept in `%APPDATA%\Feather\places.ini`, on this PC only
- **Quick settings** (Win+A): Wi-Fi, Bluetooth, sound, power plan, brightness, volume, quiet mode, focus timer, dark mode, screenshot, colour picker, microphone mute, auto-hide, and "Stay awake", which keeps the PC and screen on until you turn it off or Feather restarts
- **Screenshots**: a window, an area or everything, to the clipboard and Pictures\Screenshots. Hold Shift when you let go of the mouse to draw on it first: pen, box, arrow, text, or blocks that hide what is below, in six colours
- **Live mini picture** (right-click an app): a small picture of that window that stays on top and keeps moving, for a film or a long job. The wheel changes its size, Ctrl and the wheel zoom in, a double-click goes to the window. It can have a key of its own. Some programs stop drawing while they are minimized, so leave the window open behind others
- **Record the screen** (`gif` in Start): mark an area, and it is saved as a moving GIF in Pictures\Screenshots and copied. 10 pictures a second, 10 minutes at most, no sound; large areas at half size. Click the small bar to stop
- **Volume** shows in the pill when you change it, or at the bottom of the screen if the taskbar is hidden. The pill also tells you once when the Windows drive is almost full
- **Screen ruler** (`ruler` in Start): drag to measure in pixels; the size goes to the clipboard
- **QR code** (`qr` and a text in Start, such as `qr https://example.org`): made on this PC; copy it or save it as a picture
- **Stopwatch** (`stopwatch` in Start): runs in the pill next to timers
- **Copy text from the screen** (Win+Shift+T without Explorer, or "copy text" in Start): mark an area or click a window, and the text in it is on the clipboard. Windows' own recognition reads it, on this PC. If that is missing, Feather offers to have Windows install it
- **Several desktops** (without Explorer, up to 9): Win+Ctrl+D for a new one, Win+Ctrl+Left and Right to change, with Shift to take the window along, Win+Ctrl+F4 to close one and keep its windows. Right-click the desktop button for the list, or an app to move it. Empty ones disappear by themselves. Windows that run as administrator stay visible on all
- **What is playing**, in the pill, with buttons for previous, play or pause, and next. It stays while paused, for as long as the player is open. Scroll over it for the volume, click the title for more. Works with every player that tells Windows about its music, browsers too; off in Settings > Taskbar parts
- **Startup apps**: what starts with Windows, with a switch for each (Task Manager > Startup apps, or type "startup" in Start). Nothing is deleted, and Windows' own Task Manager shows the same. Entries for all users need an administrator
- **Win+.** emoji and signs with search by name; right-click collects several. **Win+P** chooses the screens. Both replace Windows' own only while Explorer is not running; they are in Start under "emoji" and "choose screens" too
- **Network speed** island: off at first; Settings > Taskbar parts
- **Clipboard** (Win+V): what you copied, with search, previews, and entries to keep
- **Alt+Tab**: live pictures of the open windows; 1 to 9 goes straight to one, letters leave only the windows with that in their title, Delete closes one
- **Place on the screen** (right-click an app; Win+Z without Explorer): halves, thirds, quarters and more, also for upright screens. Right-click a part, or Shift+Enter, and your other windows on that screen fill the rest
- **All windows** (Win+Tab without Explorer): the same pictures as Alt+Tab, but they stay until you pick one. Your desktops are on top: click one to go there, or drag a window onto one
- **Desktop** (without Explorer): drag icons where you want them, or onto a folder or the Recycle Bin. Right-click > Line up the icons sorts them again
- **Bluetooth devices**: quick settings shows the lowest battery of those connected, and the pill warns once at 15%. Only for devices that tell Windows their level

The panels are separate processes that exist only while they are open.

The clipboard list is stored as ordinary, unencrypted files in `%APPDATA%\Feather\clips`. Entries you did not keep are removed when Feather starts.
Copies that a program marks as private, as password managers do, are not stored.

With `--bar`, Explorer keeps running and `^` swaps in its taskbar for the tray icons.
With the taskbar at the top or hidden, and Explorer still running, Feather gives your windows the strip that the hidden Windows taskbar keeps free.
With `--shell`, Explorer is asked to exit and Feather shows the tray, notifications of tray programs, desktop, volume, Wi-Fi and
calendar itself. A guard process starts Explorer again when Feather exits.
If Explorer gets stuck while it closes, Feather ends it after a few seconds.
If the taskbar crashes or hangs, the guard starts it again; if that happens within a minute of starting, it goes back to Windows instead.
What happened is noted in `%APPDATA%\Feather\log.txt`, on this PC only. Windows' shell setting is never
changed, so a restart gives normal Windows (then Feather, if "Start with Windows" is on).

## Using it instead of Explorer
`...` menu > Default file manager opens folders, drives and Win+E in Feather, for your account only.
The same item puts Explorer back, as does `feather.exe --default-off` (`--default-on` turns it on). Without the installer, turn it off before moving or deleting feather.exe.

## Not included
Without Explorer (`--shell`), a few apps can't draw their windows: Windows Settings, Windows Security, the Microsoft Store and some other Store apps. When you open one, Feather starts Explorer under its own taskbar and asks it to leave again once the app is closed. The change takes a few seconds each way. App notifications may not work without Explorer.
Weather, and searching the web from Feather itself. Creating RAR files, changing archives other than ZIP, encrypted 7z/rar, FTP, phone (MTP) browsing.
A move that replaced or merged existing files is not undoable for those files.
Undoing a deletion takes the files out of the Recycle Bin, so it can't help after a permanent deletion or once the bin is emptied. It never replaces a file that has the same name now.

## Memory
Taskbar, desktop and guard: measured with 0.5.0 (this version uses the same), about 25 seconds after starting, as shell with the music helper off. File manager window and emoji panel: after 0.5.0. Everything else: after 0.2.0. All on one Windows 11 PC;
your numbers will depend on pins, icons and monitors. Settings > About shows what Feather uses at that moment.

"Reserved" is what Feather has asked Windows for. "Private RAM in use" is the part that is in memory right now: at rest, Feather hands back what it only needed for starting, and it grows again while you use it.

| | Reserved | Private RAM in use |
|---|---|---|
| Taskbar | 1.8 MB | 0.4 MB |
| Desktop | 1.5 MB | 0.2 MB |
| Guard | 0.8 MB | 0.2 MB |
| File manager window | 4.6 MB | 2.1 MB |
| Emoji panel, while open (32 MB the first time, while it draws them) | 2.3 MB | 1.8 MB |
| The same file manager, after scrolling through 300 pictures as large icons | 10.2 MB | 7.0 MB |
| Go to or run, while open | 1.8 MB | 1.3 MB |
| Start menu, while open | 3.5 MB | 3.0 MB |
| Quick settings, while open | 4.1 MB | 3.5 MB |
| Home panel, clipboard, task manager, while open | 1.8 to 2.3 MB | 1.3 to 1.7 MB |
| Vitals panel or dashboard, while open | 5.5 MB | 4.6 MB |
| Duplicate finder, after a small folder | 4.9 MB | 3.6 MB |
| Picture viewer, 24 megapixel photo fitted to the window | 11.3 MB | 10.1 MB |
| Picture viewer, the same photo at full size | 96 MB | 95 MB |
| Find on all drives, 782,000 names, while open | 40 MB | 39 MB |
| Disk map of a 475 GB drive, while open | 17.5 MB | 14 MB |

While the taskbar is hidden, its meters, clock with seconds and song title stop, and the helper for the music ends. The list of apps and the colours are only read again when something
has changed, or after a week. The desktop keeps your wallpaper, scaled to your screens, in `%LOCALAPPDATA%\Feather\wallpaper.bin` (three bytes per pixel, 26 MB for the two screens of this PC),
so it is not made again at every start. The emoji you have
looked at are kept next to it in `emoji.bin` (about 0.3 MB for one page), so the panel opens at once. The uninstaller removes both.

Windows loads its input methods into every window, which takes more than the rest of a small panel. Feather leaves them out if all your keyboards only need keys. If dictation or another typing tool
misses Feather's fields, turn on Settings > Taskbar behaviour > Full input methods. With a Chinese, Japanese, Korean or similar keyboard they are always there. The text editor always has them.

Dragging files off the desktop loads more of Windows, which stays loaded until Feather restarts.

## Building
`cargo +stable-x86_64-pc-windows-msvc build --release`. The setup program is the same file, renamed to FeatherSetup.exe. No Windows SDK or C++ runtime needed. `res/make-res.ps1` rebuilds the icon and manifest.

Shell menus, file copying, archives and opening files run in a short-lived second `feather.exe`, so the memory they
need is given back and a crashing shell extension can't take the window down. Icons for the taskbar and desktop are fetched the same way.

## Thanks
The look of the taskbar and panels follows [Smooth](https://github.com/fursonek/smooth); it is drawn by Feather's own code. Ideas for features came from
[WinRust](https://github.com/HuhDept/WinRust) and [RustyFiles](https://github.com/gelenmedya/rustyfiles), and later from
[Arke](https://github.com/Koimsurai/Arke), [Atlas](https://github.com/neondeex/atlas-filemanager), [Cajonera](https://github.com/javicordero/cajonera), [Strata](https://github.com/lgse/strata),
[GlassShell](https://github.com/leqsiii/GlassShell) [OpenTaskbar](https://github.com/alztrk/opentaskbar), [ToysRust](https://github.com/iagoesteevezz/toysRust),
[BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor), [Favnyr](https://github.com/GlitchAwakened/Favnyr), [Solis](https://github.com/canraenn9/solis) [Wisp](https://github.com/SumirSeth/wisp) and [Rust Explorer](https://github.com/Kertik-Creative/rust-explorer). No code was taken from any of them.

## Third-party code
microsoft/windows-rs (`windows-sys`, `windows-link`), `miniz_oxide` and `adler2`; and two modules of PawnIO for the processor's temperature; see THIRD-PARTY-LICENSES.txt.
