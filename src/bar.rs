//! Taskbar: pins, open windows, tray, clock. Two ways to run: over the Windows taskbar, which is hidden meanwhile, or as the whole
//! shell (`St::shell`), with Explorer not running at all; shell.rs has that part.
use crate::{extras, clips, desks, home, glass::{self, font, pal, width, Canvas}, helper::{self, add}, ini, panel, rt::*, shell::{self, Toast, WM_ICONS, WM_TOAST}, switch, theme, tip};
use crate::{gauge::{self, Gpu}, icons::Got};
use windows_sys::Win32::{Foundation::*, Globalization::*, Graphics::{Dwm::*, Gdi::*}, Storage::FileSystem::GetFileAttributesW, System::{LibraryLoader::GetModuleHandleW, Threading::*}, UI::{Accessibility::*, Shell::PropertiesSystem::{SHGetPropertyStoreForWindow, SHGetPropertyStoreFromParsingName}, Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

/// `app` tells programs apart: the id a program gave its window, else the path of its .exe.
struct Task { h: HWND, app: W, exe: W, title: W, icon: Vec<u32>, mon: HMONITOR, flash: bool }
/// `files`: the File Explorer pin, which opens Feather.
struct Pin { path: W, icon: Got, name: W, files: bool, id: W, exe: W }
const EXPLORER: &str = "microsoft.windows.explorer";
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act { None, Start, Pin(usize), Task(HWND), Tray, Icon(usize), Quick, Clock, Desktop, Pill, Back, Play, Next, Cpu, Mem, Disk, Net, Gpu }
/// `isles`: the pieces of glass. `at`: where the window is on the screen; `strip`: the part of the screen kept free for the bar.
/// `lift`: how far each icon has grown under the pointer (0-1), and which way it is going.
struct Bar { h: HWND, mon: HMONITOR, dpi: i32, area: RECT, strip: i32, at: RECT, isles: Vec<RECT>, hits: Vec<(RECT, Act)>, groups: Vec<(Option<usize>, Vec<HWND>)>, hover: Act, down: Act, track: bool, reserved: bool, hidden: bool, near: bool, edge: HWND, lift: Vec<(Act, f32)> }
/// What the pill says for a moment: symbol, text, and a level (volume) if there is one.
struct Note { glyph: u16, text: W, level: Option<i32> }
/// Which islands are left out, and other choices, as they are called in bar.ini.
/// How the bar looks, from bar.ini. Sizes are percent or units of 1/96 inch. `align`: 0 middle, 1 left, 2 right. `says`: what the pill shows when nothing else is going on.
struct Look { align: u8, full: bool, scale: i32, icon: i32, pad: i32, gap: i32, round: i32, alpha: u32, hours: u8, date: u8, says: u8, word: W, tips: bool, delay: u32, linger: u32, grow: bool, mark: u8, keys: bool, order: Vec<W> }
/// The islands in their usual order, and what the settings call them.
pub const ROW: [(&str, &str); 9] = [("cpu", "Processor"), ("gpu", "Graphics card"), ("mem", "Memory"), ("quick", "Status and clock"), ("pill", "Home pill"), ("apps", "Apps"), ("tray", "Tray icons"), ("disk", "Free disk space"), ("net", "Network speed")];
const LOOK: Look = Look { align: 0, full: false, scale: 100, icon: 100, pad: 0, gap: 4, round: 100, alpha: 256, hours: 0, date: 0, says: 0, word: vec![], tips: true, delay: 450, linger: 400, grow: true, mark: 0, keys: true, order: vec![] };
/// The saved order; a part that is new since then stands next to its neighbour.
pub fn order(v: &[(String, W)]) -> Vec<W> { let mut o: Vec<W> = v.iter().filter(|x| x.0 == "row" && ROW.iter().any(|r| is(&x.1, r.0))).map(|x| x.1.clone()).collect(); for (i, r) in ROW.iter().enumerate() { if !o.iter().any(|x| is(x, r.0)) { let at = if i == 0 { 0 } else { o.iter().position(|x| is(x, ROW[i - 1].0)).map_or(o.len(), |p| p + 1) }; o.insert(at, u(r.0)); } } o }
struct St { look: Look, main: HWND, bars: Vec<Bar>, tasks: Vec<Task>, pins: Vec<Pin>, dark: bool, active: HWND, peek: bool, hook: u32, created: u32, shell: bool, tray: HWND, mins: Vec<HWND>, mons: Vec<W>, every: bool, titles: bool, show_pins: bool, group: bool, off: Vec<W>, tabs: bool, clip: bool, music: bool, quiet: bool, top: bool, hide: bool, secs: bool, roomy: bool, net: bool, flow: (u64, u64, u64, u32, u32), awake: bool, since: u64, dusk: u8, dim: Option<bool>, moved: bool, fights: u32, loud: (W, i32), carry: bool, low: Vec<W>, note: Option<Note>, song: W, playing: bool, player: u32, alarm: u64, focus: bool, pill: f32, cpu: Vec<u8>, times: (u64, u64), mem: (u32, u64), disk: (u32, u64), online: bool, battery: Option<(u32, bool)>, small: Vec<(usize, Vec<u32>)>, names: bool, lit: bool, lock: u16, locks: bool, sense: bool, gpu: Option<Gpu>, sought: bool, heat: i32 }
static mut ST: *mut St = null_mut();
fn st() -> &'static mut St { unsafe { &mut *ST } }
pub fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
const T_LIST: usize = 1;
const T_CLOCK: usize = 2;
const T_SCREENS: usize = 3;
const T_TIP: usize = 4;
const T_MOVE: usize = 5;
const T_NOTE: usize = 6;
const T_STATS: usize = 7;
const T_ALARM: usize = 8;
const T_CLIP: usize = 9;
const T_LOUD: usize = 10;
const T_HIDE: usize = 11;
const T_WORK: usize = 12;
const T_DESK: usize = 30;
const T_SECS: usize = 13;
const T_REST: usize = 14;
const T_NAMES: usize = 15;
const T_LOCK: usize = 16;
/// Sent by the home panel: a timer of so many seconds (0 stops it).
pub const WM_ALARM: u32 = WM_APP + 31;
const WM_SEEK: u32 = WM_APP + 32;
/// Windows are written down (1) or put back (0).
pub const WM_LAYOUT: u32 = WM_APP + 34;
const WM_SNAP: u32 = WM_APP + 33;
/// Icons are kept as plain pictures of this size.
pub unsafe fn icon_size() -> i32 { GetSystemMetrics(SM_CXICON).max(32) }
unsafe fn picture_of(i: HICON) -> Vec<u32> { if i.is_null() { return vec![]; } let v = glass::of_icon(i, icon_size()); DestroyIcon(i); v }
/// The Win key was pressed on its own. / The pins were changed by the Start menu.
const WM_WIN: u32 = WM_APP + 22;
pub const WM_PINS: u32 = WM_APP + 23;
/// From the panels: the settings changed. / Say something short in the pill.
pub const WM_OPTIONS: u32 = WM_APP + 28;
const WM_SET: u32 = WM_APP + 47;
const WM_HELP: u32 = WM_APP + 46;
pub const WM_SAY: u32 = WM_APP + 29;
/// Tests have no sound to change: shows a level, with `l` = 1 for muted.
#[cfg(feature = "hidden-desktop-tests")] const WM_LEVEL: u32 = WM_APP + 61;
const WM_CLIPS: u32 = WM_APP + 25;
const WM_QUICK: u32 = WM_APP + 26;
const WM_HOME: u32 = WM_APP + 27;
/// Windows 11 icon font, or the Windows 10 one with the same symbols.
pub fn glyphs() -> &'static str { if unsafe { GetFileAttributesW(z(&join(&env("WINDIR"), &u("Fonts\\SegoeIcons.ttf"))).as_ptr()) } != u32::MAX { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" } }

unsafe fn is_tray(h: HWND) -> bool { let mut b = [0u16; 40]; let n = GetClassNameW(h, b.as_mut_ptr(), 40); let c = &b[..n as usize]; is(c, "shell_traywnd") || is(c, "shell_secondarytraywnd") }
/// Whether Feather has a bar on the monitor of this window.
unsafe fn covered(h: HWND) -> bool { if ST.is_null() { return true; } let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST); st().bars.iter().any(|b| b.mon == m) }
/// Shows or hides the Windows taskbars (one per monitor), but not the stand-in Feather makes for tray icons.
/// Only those Feather's own bar takes the place of are hidden.
pub unsafe fn windows_bars(show: bool) {
    unsafe extern "system" fn f(h: HWND, l: LPARAM) -> i32 { let mut p = 0; GetWindowThreadProcessId(h, &mut p); if is_tray(h) && p != GetCurrentProcessId() { ShowWindowAsync(h, if l != 0 || !covered(h) { SW_SHOWNA } else { SW_HIDE }); } 1 }
    EnumWindows(Some(f), show as isize);
}
/// The same windows Alt+Tab shows.
pub unsafe fn listed(h: HWND) -> bool {
    if IsWindowVisible(h) == 0 || GetWindowTextLengthW(h) == 0 { return false; }
    let e = GetWindowLongW(h, GWL_EXSTYLE) as u32; let mut c = 0u32; DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut c as *mut _ as _, 4); if c != 0 { return false; }
    let mut b = [0u16; 40]; let n = GetClassNameW(h, b.as_mut_ptr(), 40); if is(&b[..n as usize], "progman") { return false; }
    e & WS_EX_APPWINDOW != 0 || e & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0 && GetWindow(h, GW_OWNER).is_null()
}
/// Icon, name, id and program of a shortcut or app. Only the short-lived `--icons` process calls this.
pub unsafe fn describe(p: &[u16]) -> (HICON, W, W, W) { let (i, n) = file_info(p); let mut s: P = null_mut(); if SHGetPropertyStoreFromParsingName(z(p).as_ptr(), null_mut(), 0, &STORE, &mut s) < 0 { s = null_mut(); } let (id, exe) = (prop(s, &APP_ID), prop(s, &TARGET)); release(s); (i, n, id, exe) }
/// Icon and display name, also for Store apps ("shell:AppsFolder\\...").
unsafe fn file_info(p: &[u16]) -> (HICON, W) { let mut s: SHFILEINFOW = zeroed(); let id = helper::pidl(p); if id.is_null() { return (null_mut(), vec![]); } SHGetFileInfoW(id as _, 0, &mut s, size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON | SHGFI_DISPLAYNAME); ILFree(id); (s.hIcon, cut(&s.szDisplayName).to_vec()) }
unsafe fn exe_of(h: HWND) -> W { let mut pid = 0; GetWindowThreadProcessId(h, &mut pid); exe_by(pid) }
pub unsafe fn exe_by(pid: u32) -> W {
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); if p.is_null() { return u(&format!("{}", pid)); }
    let mut b = [0u16; 512]; let mut n = 512; QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n); CloseHandle(p); cut(&b).to_vec()
}
pub const STORE: windows_sys::core::GUID = guid(0x886D8EEB, 0x8CF2, 0x4446, [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99]);
/// The id a program or shortcut goes by on the taskbar, and the .exe a shortcut starts.
pub const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: guid(0x9F4C2855, 0x9F79, 0x4B39, [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3]), pid: 5 };
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: guid(0xB9B4B3FC, 0x2B51, 0x4A42, [0xB5, 0xD8, 0x32, 0x41, 0x46, 0xAF, 0xCF, 0x25]), pid: 2 };
/// What a link is called in such a menu.
pub const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: guid(0xF29F85E0, 0x4FF9, 0x1068, [0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9]), pid: 2 };
pub unsafe fn prop(s: P, key: &PROPERTYKEY) -> W {
    // A PROPVARIANT: type 31 is a string, whose address is in the second half.
    let mut v = [0u64; 3]; if s.is_null() || vt::<unsafe extern "system" fn(P, *const PROPERTYKEY, *mut u64) -> i32>(s, 5)(s, key, v.as_mut_ptr()) < 0 || v[0] as u16 != 31 || v[1] == 0 { return vec![]; }
    let t = v[1] as *const u16; let r = core::slice::from_raw_parts(t, lstrlenW(t) as usize).to_vec(); windows_sys::Win32::System::Com::CoTaskMemFree(t as _); r
}
/// The program a shortcut or installed app starts.
pub unsafe fn target(p: &[u16]) -> W { let mut s: P = null_mut(); if SHGetPropertyStoreFromParsingName(z(p).as_ptr(), null_mut(), 0, &STORE, &mut s) < 0 { return vec![]; } let r = prop(s, &TARGET); release(s); r }
/// What tells programs apart (the window's own id, a Store app's id, or else the .exe), and the .exe.
unsafe fn app_of(h: HWND) -> (W, W) {
    let exe = exe_of(h); let mut s: P = null_mut(); if SHGetPropertyStoreForWindow(h, &STORE, &mut s) < 0 { s = null_mut(); } let mut id = prop(s, &APP_ID); release(s);
    if id.is_empty() { let mut pid = 0; GetWindowThreadProcessId(h, &mut pid); let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); if !p.is_null() { let mut b = [0u16; 200]; let mut n = 200; if windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(p, &mut n, b.as_mut_ptr()) == 0 { id = self::cut(&b).to_vec(); } CloseHandle(p); } }
    (if id.is_empty() { exe.clone() } else { id }, exe)
}
/// Whether a window belongs to a pinned app. Ids decide if both have one; Brave and a web app of it share an .exe but not an id.
fn same(p: &Pin, t: &Task) -> bool {
    if p.files && (eqi(&t.exe, &exe()) || is(base(&t.exe), "explorer.exe")) { return true; }
    if !p.id.is_empty() && eqi(&p.id, &t.app) { return true; } (p.id.is_empty() || eqi(&t.app, &t.exe)) && !p.exe.is_empty() && eqi(&p.exe, &t.exe)
}
/// A private copy of the window's icon; a hung program is given 50 ms.
unsafe fn icon(h: HWND) -> HICON {
    for k in [ICON_BIG, ICON_SMALL2] { let mut r = 0usize; if SendMessageTimeoutW(h, WM_GETICON, k as usize, 0, SMTO_ABORTIFHUNG, 50, &mut r) != 0 && r != 0 { return CopyIcon(r as _); } }
    let c = GetClassLongPtrW(h, GCLP_HICON); if c != 0 { return CopyIcon(c as _); }
    let mut i: HICON = null_mut(); let mut id = 0; let mut b = [0u16; 260]; let e = exe_of(h); if e.len() < 260 { b[..e.len()].copy_from_slice(&e); PrivateExtractIconsW(b.as_ptr(), 0, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), &mut i, &mut id, 1, 0); }
    if i.is_null() { CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION)) } else { i }
}
unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> i32 { if listed(h) { (*(l as *mut Vec<HWND>)).push(h); } 1 }
unsafe fn refresh() {
    let s = st(); if s.shell { desks::settle(); } let mut v: Vec<HWND> = vec![]; EnumWindows(Some(collect), &mut v as *mut _ as isize);
    s.tasks.retain(|t| v.contains(&t.h));
    for h in v.into_iter().rev() {
        let mut b = [0u16; 200]; let n = GetWindowTextW(h, b.as_mut_ptr(), 200) as usize; let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        match s.tasks.iter_mut().find(|t| t.h == h) { Some(t) => { if t.title != b[..n] { t.title = b[..n].to_vec(); (t.app, t.exe) = app_of(h); } t.mon = mon; } None => { let i = picture_of(icon(h)); let (app, exe) = app_of(h); s.tasks.push(Task { h, app, exe, title: b[..n].to_vec(), icon: i, mon, flash: false }); } }
    }
    if extras::places_on() { let v: Vec<(HWND, W)> = s.tasks.iter().map(|t| (t.h, t.app.clone())).collect(); extras::places(&v); }
    let f = GetForegroundWindow(); if s.tasks.iter().any(|t| t.h == f) { s.active = f; } else if !s.bars.iter().any(|b| b.h == f) { s.active = null_mut(); }
    for t in &mut s.tasks { if t.h == s.active { t.flash = false; } }
    // Get out of the way of full-screen games and video.
    for b in &mut s.bars {
        let mut r: RECT = zeroed(); GetWindowRect(f, &mut r); let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(b.mon, &mut m); let q = m.rcMonitor;
        let full = !s.active.is_null() && IsZoomed(f) == 0 && r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom;
        b.hidden = full || s.peek || s.hide && !b.near; if b.hidden { ShowWindow(b.h, SW_HIDE); }
    }
    // Seen again: go on with everything that had stopped.
    let was = core::mem::replace(&mut s.lit, seen()); if was && !s.lit { SetTimer(s.main, T_REST, 60_000, None); } if !was && s.lit { s.online = connected(); measure(); if s.net { traffic(); } meters(); second(); sing(); if s.alarm > 0 || s.since > 0 { SetTimer(s.main, T_ALARM, 10, None); } }
    layout(); if s.active != switch::front() { switch::noted(s.active); } tip::sync(|h| st().tasks.iter().find(|t| t.h == h).map(|t| t.title.clone()));
}
/// Before, "hide" stood for hiding the bar as well as for programs that are not to be pinned.
fn old_hide(v: &[u16]) -> bool { is(v, "0") || is(v, "1") }
pub fn hides() -> bool { let v = ini::load("bar.ini"); v.iter().rev().find(|o| o.0 == "autohide").or(v.iter().rev().find(|o| o.0 == "hide" && old_hide(&o.1))).is_some_and(|o| is(&o.1, "1")) }
fn saved() -> (Vec<W>, Vec<W>) { let (mut p, mut h) = (vec![], vec![]); for (k, v) in ini::load("bar.ini") { if k == "pin" { p.push(v); } else if k == "hide" && !old_hide(&v) { h.push(v); } } (p, h) }
/// Replaces the entries called `keys` in bar.ini and keeps the rest.
pub fn put(keys: &[&str], new: Vec<(&str, W)>) { let old = ini::load("bar.ini"); let mut kv: Vec<(&str, W)> = old.iter().filter(|o| !keys.contains(&o.0.as_str())).map(|o| (o.0.as_str(), o.1.clone())).collect(); kv.extend(new); if kv.is_empty() { kv.push(("v", u("1"))); } ini::save("bar.ini", &kv); }
fn store(p: Vec<W>, h: Vec<W>) { let mut kv: Vec<(&str, W)> = p.into_iter().map(|v| ("pin", v)).collect(); kv.extend(h.into_iter().map(|v| ("hide", v))); let old = ini::load("bar.ini"); if !old.iter().any(|o| o.0 == "autohide") { if let Some(o) = old.iter().rev().find(|o| o.0 == "hide" && old_hide(&o.1)) { kv.push(("autohide", o.1.clone())); } } put(&["pin", "hide"], kv); }
/// Which monitors get a bar (none listed = all), and whether each bar lists the windows of all monitors.
/// Also whether windows show their titles, whether pinned apps are shown, and whether a program's windows share one button.
fn options() {
    let s = st(); let v = ini::load("bar.ini"); let n = |k: &str, d: i64, lo: i64, hi: i64| v.iter().rev().find(|x| x.0 == k && !x.1.is_empty()).map_or(d, |x| num(&x.1)).clamp(lo, hi);
    s.look = Look { align: n("align", 0, 0, 2) as u8, full: n("full", 0, 0, 1) == 1, scale: n("scale", 100, 70, 160) as i32, icon: n("icon", 100, 60, 125) as i32, pad: n("pad", 0, 0, 24) as i32, gap: n("gap", 4, 0, 30) as i32, round: n("round", 100, 0, 100) as i32, alpha: (n("solid", 100, 20, 100) * 256 / 100) as u32, hours: n("hours", 0, 0, 2) as u8, date: n("date", 0, 0, 4) as u8, says: n("says", 0, 0, 3) as u8, word: v.iter().rev().find(|x| x.0 == "word").map_or(vec![], |x| x.1.clone()),
        tips: n("tips", 1, 0, 1) == 1, delay: n("tipwait", 450, 50, 2000) as u32, linger: n("linger", 400, 100, 5000) as u32, grow: n("grow", 1, 0, 1) == 1, mark: n("mark", 0, 0, 3) as u8, keys: n("winkeys", 1, 0, 1) == 1, order: order(&v) };
    let s = st(); s.mons.clear(); s.every = false; s.titles = false; s.show_pins = true; s.group = true; s.off.clear(); s.tabs = true; s.clip = true; s.music = true; s.quiet = false; s.top = false; s.hide = false; s.secs = false; s.roomy = false; s.net = false; let mut told = false; let was = s.awake; s.awake = false; for (k, v) in ini::load("bar.ini") { if k == "monitor" { s.mons.push(v); } else if k == "every" { s.every = is(&v, "1"); } else if k == "titles" { s.titles = is(&v, "1"); } else if k == "pins" { s.show_pins = !is(&v, "0"); } else if k == "group" { s.group = !is(&v, "0"); } else if k == "off" { s.off.push(v); } else if k == "tabs" { s.tabs = !is(&v, "0"); } else if k == "clipboard" { s.clip = !is(&v, "0"); } else if k == "top" { s.top = is(&v, "1"); } else if k == "roomy" { s.roomy = is(&v, "1"); } else if k == "autohide" { s.hide = is(&v, "1"); told = true; } else if k == "hide" && !told && old_hide(&v) { s.hide = is(&v, "1"); } else if k == "seconds" { s.secs = is(&v, "1"); } else if k == "net" { s.net = is(&v, "1"); } else if k == "awake" { s.awake = is(&v, "1"); } else if k == "music" { s.music = !is(&v, "0"); } else if k == "quiet" { s.quiet = is(&v, "1"); } }
    s.locks = n("locks", 1, 0, 1) == 1; s.sense = n("sense", 1, 0, 1) == 1;
    let d = n("dusk", 0, 0, 5) as u8; if d != s.dusk { s.dusk = d; s.dim = None; unsafe { dusk(); } }
    if s.awake != was { unsafe { use windows_sys::Win32::System::Power::*; SetThreadExecutionState(ES_CONTINUOUS | if s.awake { ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { 0 }); } }
}
/// The strip at the edge that brings a hidden bar back: as good as invisible, and nothing has to keep looking where the mouse is.
unsafe extern "system" fn edge_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE { return MA_NOACTIVATE as isize; }
    if m == WM_MOUSEMOVE && !ST.is_null() { if let Some(b) = st().bars.iter_mut().find(|b| b.edge == h && !b.near) { b.near = true; SetTimer(st().main, T_HIDE, st().look.linger, None); refresh(); } }
    DefWindowProcW(h, m, w, l)
}
unsafe fn edge_window(b: &mut Bar) {
    let c = uz("FeatherEdge"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(edge_proc); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); RegisterClassW(&wc); let q = b.area; let y = if st().top { q.top } else { q.bottom - 2 };
    b.edge = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, c.as_ptr(), null(), WS_POPUP, q.left, y, q.right - q.left, 2, null_mut(), null_mut(), null_mut(), null()); SetLayeredWindowAttributes(b.edge, 0, 1, LWA_ALPHA); ShowWindow(b.edge, SW_SHOWNA);
}
/// Hides the bars again that the mouse has left, unless something that belongs to them is open.
unsafe fn leave() {
    let s = st(); let mut p: POINT = zeroed(); GetCursorPos(&mut p); if cfg!(feature = "hidden-desktop-tests") { let v = GetPropW(s.main, uz("mouse").as_ptr()) as isize; p = POINT { x: v as i16 as i32, y: (v >> 16) as i16 as i32 }; }
    let open = ["FeatherStart", "FeatherPanel", "FeatherClips", "FeatherList", "#32768"].iter().any(|c| { let w = FindWindowW(uz(c).as_ptr(), null()); !w.is_null() && IsWindowVisible(w) != 0 }); let mut left = false; let mut gone = false;
    for b in &mut s.bars { if !b.near { continue; } let mut r = frame(b); if s.top { r.bottom += 12; } else { r.top -= 12; } if open || p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom { left = true; } else { b.near = false; gone = true; } }
    if gone { tip::hide(); refresh(); } if left { SetTimer(s.main, T_HIDE, s.look.linger, None); }
}
/// Gives windows the room that the hidden Windows taskbar still claims. Windows takes it back now and then, so this is asked for again, but not for ever.
unsafe fn work() {
    let s = st(); if s.fights > 8 { return; }
    // Without Explorer all of it is Feather's to keep: an Explorer that closes late puts back what it had set itself.
    if s.shell { for m in monitors() { let i = monitor(m).monitorInfo; let (w, q) = (i.rcWork, i.rcMonitor); let n = s.bars.iter().find(|b| b.mon == m && !s.hide).map_or(0, |b| b.strip); let (t, e) = if s.top { (q.top + n, q.bottom) } else { (q.top, q.bottom - n) }; if (w.left, w.top, w.right, w.bottom) != (q.left, t, q.right, e) { s.fights += 1; shell::work_area(&rc(q.left, t, q.right, e)); } } return; }
    if !(s.top || s.hide) { return; }
    for b in &s.bars { let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(b.mon, &mut m); let (w, q) = (m.rcWork, b.area); let t = if s.top && !s.hide { q.top + b.strip } else { q.top }; if w.top != t || w.bottom != q.bottom { s.moved = true; s.fights += 1; shell::work_area(&rc(w.left, t, w.right, q.bottom)); } }
}
/// Puts the room of the Windows taskbars aside again.
pub unsafe fn give_back() {
    use windows_sys::Win32::UI::Shell::*; let mut d: APPBARDATA = zeroed(); d.cbSize = size_of::<APPBARDATA>() as u32; if SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 & ABS_AUTOHIDE != 0 { return; }
    unsafe extern "system" fn f(h: HWND, _: LPARAM) -> i32 {
        if is_tray(h) { let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m); let (w, q) = (m.rcWork, m.rcMonitor); if w.bottom == q.bottom && r.bottom == q.bottom && r.top > q.top + (q.bottom - q.top) / 2 { shell::work_area(&rc(w.left, q.top, w.right, r.top)); } } 1
    }
    EnumWindows(Some(f), 0);
}
unsafe fn set_flag(k: &str, on: bool) { put(&[k], vec![(k, u(if on { "1" } else { "0" }))]); options(); layout(); }
unsafe fn monitor(m: HMONITOR) -> MONITORINFOEXW { let mut i: MONITORINFOEXW = zeroed(); i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32; GetMonitorInfoW(m, &mut i as *mut _ as _); i }
pub unsafe fn monitors() -> Vec<HMONITOR> { unsafe extern "system" fn f(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 { (*(l as *mut Vec<HMONITOR>)).push(m); 1 } let mut v = vec![]; EnumDisplayMonitors(null_mut(), null(), Some(f), &mut v as *mut _ as isize); v.sort_by_key(|&m| cut(&monitor(m).szDevice).to_vec()); v }
/// Pins made with Feather, by app id. Those made in Windows are read from its own folder.
pub fn pinned(id: &[u16]) -> bool { saved().0.iter().any(|p| eqi(p, id)) }
pub unsafe fn pin(id: &[u16], on: bool) { let (mut p, h) = saved(); p.retain(|x| !eqi(x, id)); if on { p.push(id.to_vec()); } store(p, h); PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_PINS, 0, 0); }
/// Takes a pin away, whoever made it. Those made in Windows stay there and are only left out here.
pub unsafe fn unpin(p: &[u16]) { let n = crate::start::APPS.len(); if p.len() > n && eqi(&p[..n], &u(crate::start::APPS)) { pin(&p[n..], false); } else if pinned(p) { pin(p, false); } else { let (o, mut h) = saved(); h.push(p.to_vec()); store(o, h); PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_PINS, 0, 0); } }
/// Pins the program a window belongs to: as the app Start knows it by, or else as its .exe.
unsafe fn pin_window(h: HWND) {
    let Some(t) = st().tasks.iter().find(|t| t.h == h) else { return }; if eqi(&t.exe, &exe()) || is(base(&t.exe), "explorer.exe") { return pin(&u(EXPLORER), true); } let v = crate::start::names(); let tail = cat(&[&[92], base(&t.exe)]);
    let known = v.iter().find(|a| eqi(&a.1, &t.app)).or_else(|| {
        // Many ids are the path with a code for its folder. What that stands for is asked in the helper process, like the icons.
        let c: Vec<&(W, W)> = v.iter().filter(|a| a.1.len() > tail.len() && eqi(&a.1[a.1.len() - tail.len()..], &tail)).collect(); let p: Vec<W> = c.iter().map(|a| cat(&[&u(crate::start::APPS), &a.1])).collect(); let i = crate::icons::fetch(&p, 32, crate::icons::APP).iter().position(|g| eqi(&g.exe, &t.exe))?; Some(c[i])
    });
    let id = known.map_or(t.exe.clone(), |a| a.1.clone()); if id.len() > 3 { pin(&id, true); }
}
fn in_order(mut v: Vec<W>) -> Vec<W> { let o: Vec<W> = ini::load("bar.ini").into_iter().filter(|o| o.0 == "order").map(|o| o.1).collect(); if !o.is_empty() { v.sort_by_key(|p| o.iter().position(|o| eqi(o, p)).unwrap_or(usize::MAX)); } v }
/// What is pinned, as paths: first what Windows has, then Feather's own, and how many are of the first kind.
fn pin_paths() -> (Vec<W>, usize) {
    let (own, hide) = saved(); let dir = join(&env("APPDATA"), &u("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar")); let mut v = vec![];
    crate::fs::each(&dir, |n, a, _, _, _| { if a & crate::fs::DIR == 0 && is(ext(n), "lnk") { v.push(join(&dir, n)); } true }); v.sort(); v.retain(|p| !hide.iter().any(|h| eqi(h, p)));
    let n = v.len(); v.extend(own.iter().map(|id| if id.get(1) == Some(&58) { id.clone() } else { cat(&[&u(crate::start::APPS), id]) })); (v, n)
}
fn stem(p: &[u16]) -> &[u16] { let n = base(p); let e = ext(n).len(); if e > 0 { &n[..n.len() - e - 1] } else { n } }
/// The pins from left to right.
pub fn pins() -> Vec<W> { in_order(pin_paths().0) }
/// Keeps the order of the pins.
pub fn set_order(v: Vec<W>) { put(&["order"], v.into_iter().map(|p| ("order", p)).collect()); unsafe { PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_PINS, 0, 0); } }
unsafe fn load_pins() {
    let (own, _) = saved(); st().pins.clear();
    let (v, links) = pin_paths(); let got = crate::icons::fetch(&v, icon_size(), crate::icons::APP); let mut own = own.into_iter();
    for (k, (p, g)) in v.into_iter().zip(got).enumerate() { let icon = Got { px: g.px, w: g.w, h: g.h, name: vec![], id: vec![], exe: vec![] }; if k >= links { let files = own.next().is_some_and(|id| is(&id, EXPLORER)); let plain = p.get(1) == Some(&58); let name = if plain { stem(&p).to_vec() } else { g.name }; let exe = if plain && is(ext(&p), "exe") { p.clone() } else { g.exe }; if !icon.px.is_empty() { st().pins.push(Pin { path: p, icon, name, files, id: g.id, exe }); } continue; } let n = base(&p); let name = n[..n.len() - 4].to_vec(); let files = { let b = crate::fs::read(&p, 1 << 16).unwrap_or_default(); let has = |t: &str| { let q: Vec<u8> = t.encode_utf16().flat_map(|c| c.to_le_bytes()).collect(); b.windows(q.len()).any(|w| w.eq_ignore_ascii_case(&q)) }; has(EXPLORER) || has("\\explorer.exe") }; st().pins.push(Pin { path: p, icon, name, files, id: g.id, exe: g.exe }); }
    // The order they were dragged into. New ones go last.
    let v = in_order(st().pins.iter().map(|p| p.path.clone()).collect()); st().pins.sort_by_key(|p| v.iter().position(|o| *o == p.path));
}
/// Moves the held pin to where the mouse is, once it is past the middle of the one there. True while a pin is held over another.
unsafe fn carry(b: &mut Bar, over: Act, x: i32) -> bool {
    let (Some(i), Some(j)) = (pin_of(b.down), pin_of(over)) else { return false }; if i == j { return false; } let Some(r) = b.hits.iter().find(|h| h.1 == over).map(|h| h.0) else { return false }; let mid = (r.left + r.right) / 2;
    if if j > i { x > mid } else { x < mid } { let s = st(); let p = s.pins.remove(i); s.pins.insert(j, p); s.carry = true; tip::hide(); layout(); let a = b.hits.iter().map(|h| h.1).find(|&a| pin_of(a) == Some(j)).unwrap_or(Act::None); b.down = a; b.hover = a; layout(); } true
}
unsafe fn dropped() -> bool { let s = st(); if !core::mem::take(&mut s.carry) { return false; } put(&["order"], s.pins.iter().map(|p| ("order", p.path.clone())).collect()); true }
/// The processor's share of work since the last look, memory in use, and free space on the system drive.
unsafe fn measure() {
    use windows_sys::Win32::System::{Power::*, SystemInformation::*}; let s = st(); let (mut i, mut k, mut u_): (FILETIME, FILETIME, FILETIME) = zeroed(); GetSystemTimes(&mut i, &mut k, &mut u_); let t = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    let (idle, all) = (t(&i), t(&k) + t(&u_)); let (di, da) = (idle.wrapping_sub(s.times.0), all.wrapping_sub(s.times.1).max(1)); if s.times.1 != 0 { if s.cpu.len() >= 24 { s.cpu.remove(0); } s.cpu.push((100 - (di * 100 / da).min(100)) as u8); } s.times = (idle, all);
    let mut b: SYSTEM_POWER_STATUS = zeroed(); GetSystemPowerStatus(&mut b); s.battery = if b.BatteryFlag & 128 != 0 || b.BatteryLifePercent > 100 { None } else { Some((b.BatteryLifePercent as u32, b.ACLineStatus == 1)) };
    let mut m: MEMORYSTATUSEX = zeroed(); m.dwLength = size_of::<MEMORYSTATUSEX>() as u32; GlobalMemoryStatusEx(&mut m); s.mem = (m.dwMemoryLoad, m.ullTotalPhys - m.ullAvailPhys);
    // Free space changes slowly: every fifth time will do.
    static mut TURN: u32 = 0; TURN += 1; if s.disk.1 != 0 && TURN % 5 != 0 { return; }
    let (mut free, mut total) = (0u64, 0u64); windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(z(&join(&env("SystemDrive"), &[])).as_ptr(), &mut free, &mut total, null_mut()); s.disk = ((free * 100 / total.max(1)) as u32, free);
    // Said once, and again only after there was room in between.
    static mut TOLD: bool = false; if cfg!(feature = "hidden-desktop-tests") { if env("FEATHER_FULL").is_empty() { return; } (free, total) = (3 << 30, 200 << 30); } let few = total > 0 && (free < 2 << 30 || free < 10 << 30 && free * 100 / total < 5);
    if few && !TOLD { announce(0xEDA2, &format!("Drive {} is almost full: {} left", String::from_utf16_lossy(&env("SystemDrive")), size_text(free)), 10_000); TOLD = true; } else if free > 12 << 30 || !few && total < 40 << 30 { TOLD = false; }
}
/// Whether Windows sees a way to the internet. Small: one question to a library that is let go again.
unsafe fn connected() -> bool { use windows_sys::Win32::System::LibraryLoader::*; let m = LoadLibraryExW(uz("iphlpapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return true; } let r = GetProcAddress(m, b"GetNetworkConnectivityHint\0".as_ptr()).is_none_or(|f| { let mut h = [0u32; 3]; core::mem::transmute::<_, unsafe extern "system" fn(*mut u32) -> u32>(f)(h.as_mut_ptr()) != 0 || h[0] > 2 }); FreeLibrary(m); r }
fn on(k: &str) -> bool { !st().off.iter().any(|o| is(o, k)) }
/// The graphics card, looked for once if it is to be shown, and the temperature of the processor if something reads it.
unsafe fn card() { let s = st(); if !on("gpu") { s.gpu = None; s.sought = false; } else if let Some(g) = &mut s.gpu { g.look(60_000); } else if !s.sought { s.sought = true; s.gpu = Gpu::open(); } s.heat = gauge::heat().map_or(0, |h| (h.0 + 5) / 10); }
fn gpu_text() -> (W, W) { st().gpu.as_ref().map_or((vec![], vec![]), |g| (u(&format!("{}%", g.load)), u(&if g.temp > 0 { format!("{}\u{b0}", (g.temp + 5) / 10) } else { String::from("GPU") }))) }
/// Bytes per second in and out, over all real network adapters. The library stays loaded only for those who want this island.
unsafe fn traffic() {
    use windows_sys::Win32::{NetworkManagement::IpHelper::*, System::{LibraryLoader::*, SystemInformation::GetTickCount64}}; static mut LIB: HMODULE = null_mut(); let s = st(); if !s.net { if !LIB.is_null() { FreeLibrary(LIB); LIB = null_mut(); s.flow = (0, 0, 0, 0, 0); } return; }
    if LIB.is_null() { LIB = LoadLibraryExW(uz("iphlpapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); } let (Some(get), Some(free)) = (GetProcAddress(LIB, c"GetIfTable2".as_ptr() as _), GetProcAddress(LIB, c"FreeMibTable".as_ptr() as _)) else { return };
    let get: unsafe extern "system" fn(*mut *mut MIB_IF_TABLE2) -> u32 = core::mem::transmute(get); let free: unsafe extern "system" fn(*const core::ffi::c_void) = core::mem::transmute(free); let mut t = null_mut(); if get(&mut t) != 0 { return; }
    let (mut i, mut o) = (0u64, 0u64); for r in core::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize) { if r.InterfaceAndOperStatusFlags._bitfield & 3 == 1 && r.OperStatus == 1 { i += r.InOctets; o += r.OutOctets; } } free(t as _);
    let now = GetTickCount64(); let (a, b, then, ..) = s.flow; let ms = now.saturating_sub(then).max(1); let per = |x: u64, y: u64| if then == 0 || x < y { 0 } else { ((x - y) * 1000 / ms).min(u32::MAX as u64) as u32 }; s.flow = (i, o, now, per(i, a), per(o, b));
}
/// Whether any taskbar can be seen. If not, because it hides itself or a game fills the screen, nothing is measured or drawn.
fn seen() -> bool { st().bars.iter().any(|b| !b.hidden) }
/// Asks what is playing, by starting `--song` or waking it. It ends by itself once no taskbar has been seen for a while.
unsafe fn sing() { let s = st(); if s.music && seen() && !tune(0) { shell::me("--song"); } }
/// Tells `--song` which button was pressed; false if it is not running.
unsafe fn tune(w: usize) -> bool { if s_gone() { return false; } PostThreadMessageW(st().player, WM_APP, w, 0) != 0 }
unsafe fn s_gone() -> bool { if st().player == 0 { return true; } if cfg!(feature = "hidden-desktop-tests") { return false; } let m = OpenMutexW(0x10_0000, 0, uz("FeatherSong").as_ptr()); if m.is_null() { st().player = 0; return true; } CloseHandle(m); false }
/// The meters may be up to half a second late, so that Windows can do several things in one go and sleep longer.
unsafe fn meters() { let s = st(); if seen() && (on("cpu") || on("mem") || on("disk") || on("gpu") || s.net) { let slow = glass::thrifty(); SetCoalescableTimer(s.main, T_STATS, if slow { 10_000 } else { 2000 }, None, if slow { 2000 } else { 500 }); } else { KillTimer(s.main, T_STATS); } }
fn spent(ms: u64) -> String { let t = ms / 1000; if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) } }
/// `--stopwatch`: starts it, or stops it and says how long it ran.
pub unsafe fn stopwatch() { PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_ALARM, 0, 2); }
/// Symbol, text and level in the pill: the last short note, else a running timer or stopwatch, else the music, else a greeting.
unsafe fn pill_says() -> (u16, W, Option<i32>) {
    use windows_sys::Win32::System::SystemInformation::*; let s = st(); if let Some(n) = &s.note { return (n.glyph, n.text.clone(), n.level); }
    if s.alarm == 0 && s.since > 0 { return (0xE916, u(&spent(GetTickCount64() - s.since)), None); }
    if s.alarm > 0 { let t = (s.alarm.saturating_sub(GetTickCount64()) + 999) / 1000; return (0xE916, u(&if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }), None); }
    if s.music && !s.song.is_empty() { return (0xE8D6, s.song.clone(), None); }
    (0, match s.look.says { 1 => { let mut d = [0u16; 80]; GetDateFormatEx(null(), DATE_LONGDATE, null(), null(), d.as_mut_ptr(), 80, null()); cut(&d).to_vec() } 2 => s.look.word.clone(), 3 => vec![], _ => u(greeting()) }, None)
}
pub unsafe fn greeting() -> &'static str { let mut t = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); match t.wHour { 5..=11 => "Good morning", 12..=17 => "Good afternoon", 18..=22 => "Good evening", _ => "Good night" } }
/// The time as Windows writes it, with seconds if the clock shows them.
unsafe fn clock_text() -> W {
    let s = st(); if s.look.hours == 0 { return time(if s.secs { 0 } else { TIME_NOSECONDS }); } let mut t = [0u16; 40];
    GetTimeFormatEx(null(), 0, null(), uz(match (s.look.hours, s.secs) { (1, false) => "HH:mm", (1, true) => "HH:mm:ss", (_, false) => "h:mm tt", _ => "h:mm:ss tt" }).as_ptr(), t.as_mut_ptr(), 40); cut(&t).to_vec()
}
/// The time in the second zone that was chosen, such as "London 14:30"; worked out once a minute.
pub unsafe fn far_time() -> W {
    static mut KEPT: (u16, W, W) = (99, vec![], vec![]); let c = ini::load("bar.ini").into_iter().rev().find(|x| x.0 == "zone").map_or(vec![], |x| x.1); if c.is_empty() { return c; } let mut t = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); let k = &mut *(&raw mut KEPT);
    if k.0 != t.wMinute || k.1 != c { let w = crate::extra::elsewhere(String::from_utf16_lossy(&low(&c)).trim()).unwrap_or_default(); let w = w.strip_suffix(&u(", today")[..]).map_or(w.clone(), |w| w.to_vec()); *k = (t.wMinute, c.clone(), if w.is_empty() { vec![] } else { cat(&[&c, &[32], &w]) }); } k.2.clone()
}
pub unsafe fn time_text() -> W { time(TIME_NOSECONDS) }
unsafe fn time(how: u32) -> W { let mut t = [0u16; 40]; GetTimeFormatEx(null(), how, null(), null(), t.as_mut_ptr(), 40); cut(&t).to_vec() }
unsafe fn day_text() -> W {
    let mut d = [0u16; 80]; let f = match st().look.date { 1 => "ddd d MMM", 2 => "", 3 => "dddd, d MMMM", 4 => return vec![], _ => "ddd d" }; let f = if f.is_empty() { None } else { Some(uz(f)) };
    GetDateFormatEx(null(), if f.is_some() { 0 } else { DATE_SHORTDATE }, null(), f.as_ref().map_or(null(), |f| f.as_ptr()), d.as_mut_ptr(), 80, null()); cut(&d).to_vec()
}
/// Shows something in the pill for a moment.
pub unsafe fn note(glyph: u16, text: &str, level: Option<i32>, ms: u32) { #[cfg(feature = "hidden-desktop-tests")] crate::fs::write(&join(&env("APPDATA"), &u("Feather\\note.txt")), text.as_bytes()); st().note = Some(Note { glyph, text: u(text), level }); SetTimer(st().main, T_NOTE, ms, None); SetTimer(st().main, T_MOVE, 15, None); }
/// A note that must not be missed, such as a reminder: a taskbar that hides itself comes up for as long as it lasts. Not over a full-screen program.
unsafe fn announce(glyph: u16, text: &str, ms: u32) {
    let s = st(); note(glyph, text, None, ms); if !s.hide || s.bars.iter().any(|b| b.near) { return; } let mut p = zeroed(); GetCursorPos(&mut p); let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST); let i = s.bars.iter().position(|b| b.mon == m).unwrap_or(0);
    if let Some(b) = s.bars.get_mut(i) { b.near = true; SetTimer(s.main, T_HIDE, ms, None); refresh(); }
}
unsafe fn pill_width(dpi: i32) -> i32 { let p = |v: i32| v * dpi / 96; let (g, t, l) = pill_says(); if t.is_empty() && g == 0 { return 0; } (width(font(p(14), 600), &t).min(p(260)) + if g != 0 { p(28) } else { 0 } + if l.is_some() { p(104) } else { 0 } + p(40)).max(p(84)) }

/// Works out where everything is, then draws it. All islands stand in one row in the middle.
unsafe fn layout() { arrange(None); }
/// `parts`: all that has changed. As long as nothing moves, only their islands are drawn.
unsafe fn arrange(parts: Option<&[Act]>) {
    let s = st(); if s.bars.is_empty() { return; } let icons = if s.shell { shell::icons() } else { vec![] }; let with: Vec<HMONITOR> = s.bars.iter().map(|b| b.mon).collect(); let every = s.every;
    s.small = icons.iter().rev().take(16).rev().filter_map(|&i| shell::icon(i).map(|t| (i, glass::of_icon(t.icon, 16 * s.bars[0].dpi / 96)))).collect();
    if s.pill <= 0.0 { s.pill = pill_width(96) as f32; }
    for (nth, b) in s.bars.iter_mut().enumerate() {
        let dpi = b.dpi; let p = |v: i32| v * dpi / 96; let (f, f2) = (font(p(13), 600), font(p(13), 400));
        let mut t: Vec<(&W, Option<usize>, Vec<HWND>)> = vec![];
        for k in s.tasks.iter().filter(|t| every || t.mon == b.mon || nth == 0 && !with.contains(&t.mon)) {
            let pin = if s.group && s.show_pins { s.pins.iter().position(|p| same(p, k)) } else { None };
            match t.iter_mut().find(|g| s.group && g.1 == pin && (pin.is_some() || eqi(g.0, &k.app))) { Some(g) => g.2.push(k.h), None => t.push((&k.app, pin, vec![k.h])) }
        }
        b.groups = t.into_iter().map(|g| (g.1, g.2)).collect();
        // The groups are needed for the keys, and a place once, for notices above it; the rest only when it can be seen.
        if b.hidden && b.at.right > b.at.left { continue; }
        let n = if s.show_pins { s.pins.len() } else { 0 }; let bw = p(16 + 26 * s.look.icon / 100 + s.look.pad); let mut names = vec![]; let mut apps: Vec<(Act, bool)> = vec![];
        // Pinned apps keep their place; an open one takes the button of its windows.
        for i in 0..n { apps.push(b.groups.iter().find(|g| g.0 == Some(i)).map_or((Act::Pin(i), false), |g| (Act::Task(g.1[0]), true))); } let split = n;
        for g in b.groups.iter().filter(|g| g.0.is_none()) { apps.push((Act::Task(g.1[0]), true)); }
        // Each island: its height, and its parts as (width, what it is).
        let mut isles: Vec<(i32, Vec<(i32, Act)>)> = vec![];
        if on("cpu") { names.push("cpu"); isles.push((38, vec![(p(if s.heat > 0 { 172 } else { 140 }), Act::Cpu)])); }
        if on("gpu") && s.gpu.is_some() { names.push("gpu"); isles.push((38, vec![(p(56) + width(f, &u("100%")) + width(f2, &gpu_text().1), Act::Gpu)])); }
        if on("mem") { names.push("mem"); isles.push((38, vec![(p(52) + width(f, &u("100%")) + width(f2, &u(&size_text(s.mem.1))), Act::Mem)])); }
        let mut q = vec![]; if !s.shell { q.push((p(34), Act::Tray)); } if on("status") { q.push((p(if s.battery.is_some() { 118 } else { 70 }), Act::Quick)); } if on("clock") { let d = day_text(); q.push((width(f2, &d) + width(font(p(14), 600), &clock_text()) + p(if d.is_empty() { 28 } else { 36 }), Act::Clock)); } if !q.is_empty() { names.push("quick"); isles.push((38, q)); }
        let pill = (s.pill * dpi as f32 / 96.0) as i32; let mut v = vec![(pill, Act::Pill)]; if !on("pill") || pill < p(30) { v.clear(); } if s.music && !s.song.is_empty() { v.extend([(p(30), Act::Back), (p(30), Act::Play), (p(30), Act::Next), (p(8), Act::None)]); } if !v.is_empty() { names.push("pill"); isles.push((if s.roomy { 46 } else { 38 }, v)); } names.push("apps"); isles.push((38, vec![]));
        if s.shell && nth == 0 && !s.small.is_empty() && on("tray") { names.push("tray"); let mut v = vec![(p(6), Act::None)]; v.extend(s.small.iter().map(|i| (p(28), Act::Icon(i.0)))); v.push((p(6), Act::None)); isles.push((38, v)); }
        if on("disk") { names.push("disk"); isles.push((38, vec![(p(48) + width(f, &u(&size_text(s.disk.1))) + width(f2, &u("free")), Act::Disk)])); }
        if s.net { names.push("net"); isles.push((38, vec![(p(56) + 2 * width(f2, &u("888 KB")), Act::Net)])); }
        let mut z: Vec<_> = names.into_iter().zip(isles).collect(); z.sort_by_key(|x| s.look.order.iter().position(|o| is(o, x.0)).unwrap_or(9)); let mut row = z.iter().position(|x| x.0 == "apps").unwrap_or(0); let pilly = z.iter().position(|x| x.0 == "pill"); let mut isles: Vec<(i32, Vec<(i32, Act)>)> = z.into_iter().map(|x| x.1).collect();
        let alone = if on("desktop") { p(40) } else { 0 };
        let was = (b.at, core::mem::take(&mut b.isles)); let q = b.area; let (gap, half) = if s.roomy { (p(s.look.gap + 6), p(23)) } else { (p(s.look.gap), p(19)) }; let rest: i32 = isles.iter().map(|i| i.1.iter().map(|x| x.0).sum::<i32>() + gap).sum::<i32>() + p(44 + 14 + 9 + 24) + alone; let mut room = q.right - q.left - rest;
        // On a narrow screen the apps come first: the buttons of the player, the graphics card and the free space make room.
        if let Some(i) = pilly { if room < bw * apps.len() as i32 && isles[i].1.len() > 3 && isles[i].1[0].1 == Act::Pill { isles[i].1.truncate(1); room += p(98); } }
        for a in [Act::Gpu, Act::Disk] { if room < bw * apps.len() as i32 { if let Some(i) = isles.iter().position(|x| x.1.first().is_some_and(|y| y.1 == a)) { room += isles.remove(i).1[0].0 + gap; if i < row { row -= 1; } } } }
        let each = |open: bool| if open && s.titles { p(168) } else { bw };
        let want: i32 = apps.iter().map(|a| each(a.1)).sum(); let max = if want > room && s.titles { ((room / (apps.len() as i32).max(1)).max(bw), true) } else { (p(168), false) }; let mut v = vec![]; if on("start") { v.push((p(44), Act::Start)); } let mut left = room;
        for (k, &(a, open)) in apps.iter().enumerate() { let w = each(open).min(max.0); if w > left { break; } left -= w; if k == split && k > 0 { v.push((p(9), Act::None)); } v.push((w, a)); } v.push((p(6), Act::None)); isles[row].1 = v;
        let all: i32 = isles.iter().map(|i| i.1.iter().map(|x| x.0).sum::<i32>() + gap).sum::<i32>() - gap; let m = p(26); let edge = if s.look.full || s.look.gap == 0 { 0 } else { p(8) }; let end = q.right - edge - if alone > 0 { alone + p(8) + gap } else { 0 };
        let (x0, cy) = (match s.look.align { 1 => q.left + edge, 2 => (end - all).max(q.left), _ => (q.left + q.right - all) / 2 }, if s.top { q.top + b.strip / 2 } else { q.bottom - b.strip / 2 }); let top = if s.top { q.top } else { cy - half - m };
        let full = s.look.full; let l = if full { q.left } else { (x0 - m).max(q.left) }; b.at = rc(l, top, if alone > 0 || full { q.right } else { (x0 + all + m).min(q.right) }, if s.top { cy + half + m } else { q.bottom }); let mut x = x0 - l; b.isles.clear(); b.hits.clear(); let mid = cy - top; let wide = |v: &[(i32, Vec<(i32, Act)>)]| v.iter().map(|i| i.1.iter().map(|x| x.0).sum::<i32>() + gap).sum::<i32>(); let (before, mine) = (wide(&isles[..row]), wide(&isles[row..row + 1])); let after = end - l - wide(&isles[row + 1..]);
        for (i, (h, parts)) in isles.into_iter().enumerate() { if full { if i == 0 { x = 0; } if i == row { x = match s.look.align { 1 => before, 2 => after - mine, _ => (q.right - q.left - mine) / 2 }.clamp(before, (after - mine).max(before)); } if i == row + 1 { x = after; } }
            let (y, l) = (mid - p(h) / 2, x); for (w, a) in parts { if a != Act::None { b.hits.push((rc(x, y, x + w, y + p(h)), a)); } x += w; } b.isles.push(rc(l, y, x, y + p(h))); x += gap; }
        // Alone in the corner of the screen, as far from the edge as from the bottom.
        if alone > 0 { let e = b.at.right - b.at.left - p(8); let r = rc(e - alone, mid - p(19), e, mid + p(19)); b.hits.push((r, Act::Desktop)); b.isles.push(r); }
        let same = |a: &RECT, b: &RECT| a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom; match parts { Some(v) if same(&was.0, &b.at) && was.1.len() == b.isles.len() && was.1.iter().zip(&b.isles).all(|(x, y)| same(x, y)) => redraw(b, v), _ => draw(b) }
    }
}
/// Draws again only the islands that hold one of `parts`. The canvas is as large as the window, but memory that is not touched costs nothing.
unsafe fn redraw(b: &Bar, parts: &[Act]) {
    if b.hidden { return; } let r: Vec<RECT> = b.isles.iter().filter(|i| b.hits.iter().any(|h| parts.contains(&h.1) && h.0.left >= i.left && h.0.right <= i.right)).copied().collect(); if r.is_empty() { return; }
    let mut c = Canvas::new(b.at.right - b.at.left, b.at.bottom - b.at.top, b.at.left, b.at.top, b.area); for i in &r { c.clip = *i; paint(b, &mut c); c.show_part(b.h, i); }
}
unsafe fn draw(b: &Bar) { if b.hidden { return; } let mut c = Canvas::new(b.at.right - b.at.left, b.at.bottom - b.at.top, b.at.left, b.at.top, b.area); paint(b, &mut c); c.show(b.h, 255); if cfg!(feature = "hidden-desktop-tests") { let t: String = b.hits.iter().map(|(r, a)| format!("{:?} {} {}\n", a, (r.left + r.right) / 2, (r.top + r.bottom) / 2)).collect(); crate::fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &u(&format!("FeatherBarView{}.txt", b.at.left))), t.as_bytes()); } if IsWindowVisible(b.h) == 0 { ShowWindow(b.h, SW_SHOWNA); } }
/// One step of everything that moves on its own: icons under the pointer and the width of the pill. The timer stops when all is still.
unsafe fn step() {
    let s = st(); let still = !glass::moves(); let mut more = false; let want = pill_width(96) as f32; let d = want - s.pill; let wide = d > 0.6 || d < -0.6; if wide { s.pill = if still { want } else { s.pill + d * 0.28 }; more = true; }
    for b in &mut s.bars { let h = b.hover; let mut moved: Vec<Act> = vec![]; if h != Act::None && !b.lift.iter().any(|l| l.0 == h) { b.lift.push((h, 0.0)); }
        for l in &mut b.lift { let to = if l.0 == h { 1.0 } else { 0.0 }; let d = to - l.1; if d > 0.02 || d < -0.02 { l.1 = if still { to } else { l.1 + d * 0.3 }; moved.push(l.0); } else if l.1 != to { l.1 = to; moved.push(l.0); } } b.lift.retain(|l| l.1 > 0.0 || l.0 == h); if !moved.is_empty() { more = true; if !wide { redraw(b, &moved); } } }
    if wide || s.note.is_some() && !more { layout(); } if more { SetTimer(s.main, T_MOVE, 15, None); }
}
pub unsafe fn text(dc: HDC, f: HFONT, t: &[u16], mut r: RECT, c: u32, fl: u32) { if t.is_empty() { return; } SelectObject(dc, f as _); SetTextColor(dc, c); SetBkMode(dc, TRANSPARENT as i32); DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_NOPREFIX | DT_END_ELLIPSIS | fl); }
pub unsafe fn fill(dc: HDC, r: RECT, c: u32) { SetDCBrushColor(dc, c); FillRect(dc, &r, GetStockObject(DC_BRUSH) as _); }
/// Draws an n x n picture at z x z. Shrinking averages the pixels; drawing it small directly would just drop some and look jagged.
/// `bg` is the colour already behind it, `draw` puts the picture at 0,0 in its own size.
unsafe fn paint(b: &Bar, c: &mut Canvas) {
    let s = st(); let k = pal(); let p = |v: i32| v * b.dpi / 96; let (f, f2, big, sym) = (font(p(13), 600), font(p(13), 400), font(p(14), 600), font(p(15), 0)); let blue = k.accent;
    let round = |r: &RECT| (r.bottom - r.top) / 2 * s.look.round / 100;
    if s.look.full { let h = c.h; let mid = b.isles.first().map_or(h / 2, |r| (r.top + r.bottom) / 2); let e = b.strip / 2 + 1; c.glass_at(&rc(-2, if s.top { -2 } else { mid - e }, b.at.right - b.at.left + 2, if s.top { mid + e } else { h + 2 }), 0, 0, s.look.alpha); } else { for r in &b.isles { c.glass_at(r, round(r), if s.look.gap == 0 { 0 } else { p(24) }, s.look.alpha); } }
    for &(r, a) in &b.hits {
        let up = b.lift.iter().find(|l| l.0 == a).map_or(0.0, |l| l.1); let my = (r.top + r.bottom) / 2; let g: &[HWND] = if let Act::Task(h) = a { mates(b, h) } else { &[] }; let on = g.contains(&s.active); let app = matches!(a, Act::Pin(_) | Act::Task(_) | Act::Start | Act::Icon(_) | Act::Tray);
        let hot = (up * k.hot as f32) as u32; if on || hot > 0 { let q = if app { rc(r.left + p(2), r.top + p(4), r.right - p(2), r.bottom - p(4)) } else { glass::inset(&r, p(3)) }; let rad = if app { p(10) * s.look.round / 100 } else { round(&q) }; c.fill(&q, rad, k.ink, hot.max(if on { k.card } else { 0 })); }
        // Icons grow under the pointer and give way when pressed.
        let pic = |c: &mut Canvas, v: &[u32], n: i32, x: i32, z: i32| { let z = (z as f32 * (1.0 + if s.look.grow { up * 0.14 } else { 0.0 } - if a == b.down { 0.18 } else { 0.0 })) as i32; let y = my - z / 2 - (up * p(2) as f32) as i32; c.pic(v, n, n, &rc(x - z / 2, y, x - z / 2 + z, y + z), 0, 256); };
        let ring = |c: &mut Canvas, part: u32, col: u32| { let x = r.left + p(20); c.arc(x, my, p(11), p(3), 256, k.ink, 40); c.arc(x, my, p(11), p(3), part as i32 * 256 / 100, col, 256); };
        match a {
            Act::Start => { let (x, z, g) = ((r.left + r.right) / 2 + p(1), p(7) + (up * p(1) as f32) as i32, p(1)); for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] { let (l, t) = (x - z - g + i * (z + 2 * g), my - z - g + j * (z + 2 * g)); c.fill(&rc(l, t, l + z, t + z), z / 2 - p(1) + 1, if i == 1 && j == 0 { k.text } else { blue }, 256); } }
            Act::Pin(i) => { let q = &s.pins[i].icon; pic(c, &q.px, q.w, (r.left + r.right) / 2, p(26 * s.look.icon / 100)) }
            Act::Task(h) => if let Some(t) = s.tasks.iter().find(|t| t.h == if on { s.active } else { h }) {
                let flash = s.tasks.iter().any(|t| t.flash && g.contains(&t.h)); let wide = s.titles && r.right - r.left > p(60); let m = if wide { r.left + p(22) } else { (r.left + r.right) / 2 }; let z = if wide { p(22) } else { p(26 * s.look.icon / 100) }; if flash { c.fill(&rc(r.left + p(2), r.top + p(4), r.right - p(2), r.bottom - p(4)), p(10), 0xf5b93a, 90); }
                match pin_of(a).map(|i| &s.pins[i].icon).filter(|i| !i.px.is_empty()) { Some(i) => pic(c, &i.px, i.w, m, z), None => pic(c, &t.icon, icon_size(), m, z) }
                if wide { let title = if g.len() > 1 { cat(&[&u(&format!("({}) ", g.len())), &t.title]) } else { t.title.clone() }; c.line(f2, &title, &rc(r.left + p(40), r.top, r.right - p(8), r.bottom), k.text); }
                // A bar below the one in front, a dot below the others, and a second dot for several windows.
                let mk = s.look.mark; let w = if on && mk != 1 || mk == 2 { p(16) } else { p(4) }; let more = if g.len() > 1 && mk != 2 { p(6) } else { 0 }; let x = m - (w + more) / 2; let y = r.bottom - p(4); let col = if flash { 0xf5b93a } else if on { blue } else { k.ink }; let s = if on || flash { 256 } else { 130 };
                if mk != 3 || flash { c.fill(&rc(x, y, x + w, y + p(3)), p(2), col, s); } if more > 0 && mk != 3 { c.fill(&rc(x + w + p(2), y, x + w + more, y + p(3)), p(2), col, s); }
            },
            Act::Icon(i) => if let Some(t) = s.small.iter().find(|t| t.0 == i) { let n = sqrt_i(t.1.len()); pic(c, &t.1, n, (r.left + r.right) / 2, p(16)) },
            Act::Tray => c.mid(font(p(11), 0), &[0xE70E], &r, k.text),
            Act::Quick => {
                let vol = panel::last(); let mut x = r.left + p(6); for g in [if s.online { 0xE701 } else { 0xF384 }, if vol { 0xE74F } else { 0xE767 }] { c.mid(sym, &[g], &rc(x, r.top, x + p(28), r.bottom), k.text); x += p(29); }
                if let Some((v, ac)) = s.battery { let q = rc(x + p(2), my - p(5), x + p(18), my + p(5)); c.ring(&q, p(3), p(1).max(1) as f32, k.ink, 170); let i = glass::inset(&q, p(2)); c.fill(&rc(i.left, i.top, i.left + (i.right - i.left) * v as i32 / 100, i.bottom), p(1), if v < 20 && !ac { 0xf2605c } else { k.text }, 256); c.line(f2, &u(&format!("{}%", v)), &rc(x + p(22), r.top, r.right, r.bottom), k.dim); }
            }
            Act::Clock => { let t = clock_text(); let w = width(big, &t); c.line(f2, &day_text(), &rc(r.left + p(8), r.top, r.right, r.bottom), k.dim); c.line(big, &t, &rc(r.right - p(16) - w, r.top, r.right, r.bottom), k.text); }
            Act::Cpu => { c.mid(sym, &[0xE950], &rc(r.left + p(8), r.top, r.left + p(32), r.bottom), k.dim); c.line(f, &u(&format!("{}%", s.cpu.last().copied().unwrap_or(0))), &rc(r.left + p(36), r.top, r.right, r.bottom), k.text); if s.heat > 0 { c.line(f2, &u(&format!("{}\u{b0}", s.heat)), &rc(r.left + p(74), r.top, r.right, r.bottom), if s.heat >= 90 { 0xf2605c } else { k.dim }); } c.spark(&rc(r.right - p(66), my - p(9), r.right - p(14), my + p(9)), &s.cpu, blue, p(3) as f32 / 1.6); }
            Act::Mem => { let m = s.mem.0; ring(c, m, if m > 90 { 0xf2605c } else if m > 80 { 0xf5b93a } else { blue }); let t = u(&format!("{}%", m)); let w = width(f, &t); c.line(f, &t, &rc(r.left + p(38), r.top, r.right, r.bottom), k.text); c.line(f2, &u(&size_text(s.mem.1)), &rc(r.left + p(38) + w + p(8), r.top, r.right, r.bottom), k.dim); }
            Act::Gpu => { let (a, b) = gpu_text(); let (v, t) = s.gpu.as_ref().map_or((0, 0), |g| (g.load, g.temp)); ring(c, v, blue); let w = width(f, &a); c.line(f, &a, &rc(r.left + p(38), r.top, r.right, r.bottom), k.text); c.line(f2, &b, &rc(r.left + p(38) + w + p(8), r.top, r.right, r.bottom), if t >= 850 { 0xf2605c } else { k.dim }); }
            Act::Net => { let w = width(f2, &u("888 KB")); let mut x = r.left + p(10); for (g, v) in [(0xE74B, s.flow.3), (0xE74A, s.flow.4)] { c.mid(font(p(11), 0), &[g], &rc(x, r.top, x + p(14), r.bottom), if v > 20_000 { blue } else { k.dim }); c.line(f2, &u(&size_text(v as u64 & !if v < 1024 { 1023 } else { 0 })), &rc(x + p(18), r.top, x + p(20) + w, r.bottom), k.text); x += w + p(22); } }
            Act::Disk => { ring(c, 100 - s.disk.0, if s.disk.0 < 8 { 0xf2605c } else { blue }); let t = u(&size_text(s.disk.1)); let w = width(f, &t); c.line(f, &t, &rc(r.left + p(38), r.top, r.right, r.bottom), k.text); c.line(f2, &u("free"), &rc(r.left + p(38) + w + p(6), r.top, r.right, r.bottom), k.dim); }
            Act::Desktop => if s.shell && desks::now() > 1 { c.mid(font(p(15), 600), &[48 + desks::now() as u16], &r, k.text); } else { c.mid(font(p(16), 0), &[0xE7F4], &r, k.text); },
            Act::Pill => {
                let (g, t, l) = pill_says(); let mut q = rc(r.left + p(20), r.top, r.right - p(16), r.bottom); if g != 0 { c.mid(font(p(16), 0), &[g], &rc(r.left + p(14), r.top, r.left + p(38), r.bottom), blue); q.left += p(26); }
                if let Some(v) = l { let y = my - p(3); let e = q.left + p(92); if e < r.right - p(20) { c.fill(&rc(q.left, y, e, y + p(6)), p(3), k.ink, 50); c.fill(&rc(q.left, y, q.left + p(92) * v.clamp(0, 100) / 100, y + p(6)), p(3), blue, 256); q.left = e + p(12); } }
                if g == 0 { c.mid(big, &t, &rc(r.left + p(8), r.top, r.right - p(8), r.bottom), k.text); } else { c.line(big, &t, &q, k.text); }
            }
            Act::Back | Act::Play | Act::Next => c.mid(font(p(if a == Act::Play { 16 } else { 13 }), 0), &[match a { Act::Back => 0xE892, Act::Next => 0xE893, _ if s.playing => 0xE769, _ => 0xE768 }], &r, k.text),
            Act::None => {}
        }
    }
}
fn sqrt_i(n: usize) -> i32 { let mut i = 0; while (i * i) < n { i += 1; } i as i32 }
/// Presses Win, or Win + a letter, to open the matching part of Windows.
/// Goes to the virtual desktop on the left or right.
unsafe fn desktop(left: bool) { if cfg!(feature = "hidden-desktop-tests") { return; } let k = if left { VK_LEFT } else { VK_RIGHT }; let v: Vec<INPUT> = [(VK_LWIN, 0), (VK_CONTROL, 0), (k, 1), (k, 3), (VK_CONTROL, 2), (VK_LWIN, 2)].iter().map(|&(k, f)| { let mut i: INPUT = zeroed(); i.r#type = INPUT_KEYBOARD; i.Anonymous.ki.wVk = k; i.Anonymous.ki.dwFlags = f; i }).collect(); SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32); }
unsafe fn win(k: u16) {
    let mut v: Vec<INPUT> = vec![];
    let mut key = |k: u16, up: bool| { let mut i: INPUT = zeroed(); i.r#type = INPUT_KEYBOARD; i.Anonymous.ki.wVk = k; if up { i.Anonymous.ki.dwFlags = KEYEVENTF_KEYUP; } v.push(i); };
    key(VK_LWIN, false); if k != 0 { key(k, false); key(k, true); } key(VK_LWIN, true); SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32);
}
/// Swaps in the real taskbar so its tray icons can be used; it goes away once another window is used.
unsafe fn peek(on: bool) {
    let s = st(); let t = FindWindowW(uz("Shell_TrayWnd").as_ptr(), null()); if on && t.is_null() { return; }
    s.peek = on; windows_bars(on); if on { SetForegroundWindow(t); } SetTimer(s.main, T_LIST, 60, None);
}
/// The bar on the monitor with the mouse.
unsafe fn under() -> Option<&'static Bar> { let mut p = zeroed(); GetCursorPos(&mut p); let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST); st().bars.iter().find(|b| b.mon == m).or(st().bars.first()) }
/// A part of the bar in screen coordinates.
unsafe fn place(b: &Bar, r: &RECT) -> RECT { rc(b.at.left + r.left, b.at.top + r.top, b.at.left + r.right, b.at.top + r.bottom) }
unsafe fn part(b: &Bar, a: Act) -> RECT { b.hits.iter().find(|h| h.1 == a).map_or(b.at, |h| place(b, &h.0)) }
/// The edge that faces the rest of the screen, where panels open.
fn edge(r: &RECT) -> i32 { if st().top { r.bottom } else { r.top } }
unsafe fn frame(b: &Bar) -> RECT { if st().top { return rc(b.area.left, b.area.top, b.area.right, b.area.top + b.strip); } rc(b.area.left, b.area.bottom - b.strip, b.area.right, b.area.bottom) }
unsafe fn close_popups() -> bool { let mut any = false; for c in ["FeatherStart", "FeatherPanel", "FeatherClips", "FeatherVitals"] { let w = FindWindowW(uz(c).as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_CLOSE, 0, 0); any = true; } } any }
unsafe fn start_menu() { if close_popups() { return; } if let Some(b) = under() { let r = part(b, Act::Start); shell::me(&format!("--start {} {} {}", r.left, edge(&r), r.right - r.left)); } }
unsafe fn show_panel(what: &str) { if close_popups() { return; } if let Some(b) = under() { let r = part(b, if what == "quick" { Act::Quick } else { Act::Pill }); shell::me(&format!("--panel {} {} {} {}", what, r.left, edge(&r), r.right - r.left)); } }
/// Where a panel goes that belongs to no button: the lower edge of the screen with `h`, or with the mouse.
pub unsafe fn bottom(h: HWND) -> String { let m = if h.is_null() { let mut p: POINT = zeroed(); GetCursorPos(&mut p); MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) } else { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }; let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); let r = i.rcWork; format!(" {} {} {}", r.left, r.bottom, r.right - r.left) }
unsafe fn show_clips() { if close_popups() { return; } if let Some(b) = under() { let r = part(b, Act::Pill); shell::me(&format!("--clips {} {} {}", r.left, edge(&r), r.right - r.left)); } }
/// Minimizes everything, or brings back what the last press minimized.
unsafe fn show_desktop() {
    let s = st(); let open: Vec<HWND> = s.tasks.iter().map(|t| t.h).filter(|&h| IsIconic(h) == 0).collect();
    if open.is_empty() { for h in core::mem::take(&mut s.mins) { if IsIconic(h) != 0 && !desks::away(h) { ShowWindowAsync(h, SW_SHOWNOACTIVATE); } } } else { for &h in &open { ShowWindowAsync(h, SW_SHOWMINNOACTIVE); } s.mins = open.into_iter().rev().collect(); }
}
/// Goes to another desktop, with `h` if there is one.
pub unsafe fn desk_to(n: usize, h: HWND) { if n < 1 || n > desks::MOST { return; } if n != desks::now() { close_popups(); switch::end(false); st().mins.clear(); desks::go(n, h); } desk_says(); }
/// How many there are to choose from; none while Explorer runs, which has its own.
pub unsafe fn desk_count() -> usize { if st().shell { desks::count() } else { 0 } }
pub unsafe fn desk_give(h: HWND, n: usize) { desks::send(h, n); note(0xE7F4, &format!("Moved to desktop {}", n), None, 1800); SetTimer(st().main, T_LIST, 120, None); }
unsafe fn desk_says() { let (n, c) = (desks::now(), desks::count()); note(0xE7F4, &if c > 1 { format!("Desktop {} of {}", n, c) } else { String::from("Desktop 1") }, None, 1400); SetTimer(st().main, T_DESK, desks::SETTLE as u32 + 100, None); SetTimer(st().main, T_LIST, 120, None); }
/// A new, empty one comes after the last; an empty one that is left is gone again.
unsafe fn desk_new(h: HWND) { let n = desks::count(); if n == desks::MOST { note(0xE7F4, "There are 9 desktops already", None, 1800); } else if h.is_null() && desks::open(n) == 0 { desk_to(n, h); } else { desk_to(n + 1, h); } }
/// The next one to the left or right; with a window, also a new one.
unsafe fn desk_step(by: i32, h: HWND) { let (n, c) = (desks::now() as i32 + by, desks::count() as i32); if n < 1 || n > c && (h.is_null() || desks::open(c as usize) < 2) { desk_says(); } else { desk_to(n as usize, h); } }
/// Win + arrow keys.
/// Looks at the windows again once they have had time to move.
pub unsafe fn look_again() { SetTimer(st().main, T_LIST, 250, None); }
unsafe fn snap(k: u32) {
    if extras::places_on() { look_again(); }
    let h = GetForegroundWindow(); if !st().tasks.iter().any(|t| t.h == h) { return; } let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m); let w = m.rcWork;
    match k as u16 {
        VK_UP => { ShowWindowAsync(h, SW_MAXIMIZE); }
        VK_DOWN => { ShowWindowAsync(h, if IsZoomed(h) != 0 { SW_RESTORE } else { SW_MINIMIZE }); }
        _ => { let half = (w.left + w.right) / 2; crate::snap::fit(h, &if k as u16 == VK_LEFT { rc(w.left, w.top, half, w.bottom) } else { rc(half, w.top, w.right, w.bottom) }, false); }
    }
}
unsafe fn hotkeys(h: HWND) { RegisterHotKey(h, 104, MOD_WIN | MOD_NOREPEAT, VK_HOME as u32); for (i, k) in [69u32, 82, 68, 77, 73, 83, 88, 65, 75].into_iter().chain([VK_UP as u32, VK_DOWN as u32, VK_LEFT as u32, VK_RIGHT as u32]).chain(49..58).enumerate() { RegisterHotKey(h, i as i32 + 1, MOD_WIN | MOD_NOREPEAT, k); } RegisterHotKey(h, 90, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, 83); RegisterHotKey(h, 103, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, 84); for (i, m, k) in [(97, 0, 68), (98, 0, VK_LEFT), (99, 0, VK_RIGHT), (100, 0, VK_F4), (101, MOD_SHIFT, VK_LEFT), (102, MOD_SHIFT, VK_RIGHT)] { RegisterHotKey(h, i, MOD_WIN | MOD_CONTROL | m | MOD_NOREPEAT, k as u32); } for (i, k) in [(94, VK_OEM_PERIOD), (95, VK_OEM_1), (96, 80)] { RegisterHotKey(h, i, MOD_WIN | MOD_NOREPEAT, k as u32); } for (i, k) in [(92, VK_LEFT), (93, VK_RIGHT)] { RegisterHotKey(h, i, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, k as u32); } }
unsafe fn desk_close() { if desks::close() { switch::end(false); } desk_says(); }
/// Ways to divide the screen for `h`. The windows used last on the same monitor can fill the rest.
unsafe fn snaps(h: HWND) {
    let s = st(); let open = |h: HWND| s.tasks.iter().any(|t| t.h == h); if !open(h) { return; } close_popups(); let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST); let mut v = vec![h]; v.extend(switch::recent().iter().copied().filter(|&o| o != h && open(o) && IsIconic(o) == 0 && MonitorFromWindow(o, MONITOR_DEFAULTTONEAREST) == m).take(3));
    let t: String = v.iter().map(|&h| format!(" {}", h as usize)).collect(); shell::me(&format!("--snap{}", t));
}
/// A small live picture of a window that stays on top, or no longer.
unsafe fn live(h: HWND) { shell::me(&format!("--pip {}", h as usize)); }
/// Keeps a window above all others, or lets it go again.
unsafe fn on_top(h: HWND) {
    if !st().tasks.iter().any(|t| t.h == h) { return; } let was = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0; let ok = SetWindowPos(h, if was { HWND_NOTOPMOST } else { HWND_TOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) != 0;
    note(0xE718, if !ok { "Windows does not allow that" } else if was { "No longer on top" } else { "Stays on top" }, None, 1800);
}
unsafe fn hotkey(id: usize, k: u32) {
    if id >= 200 { extras::key(st().main, id as u32 - 200); return; } if id == 104 { let v: Vec<HWND> = st().tasks.iter().map(|t| t.h).collect(); let f = GetForegroundWindow(); if v.contains(&f) { extras::others(&v, f); } return; }
    if id == 91 { on_top(GetForegroundWindow()); return; } let s = st(); if id == 92 || id == 93 { let h = GetForegroundWindow(); if s.tasks.iter().any(|t| t.h == h) { other_screen(h, if id == 92 { -1 } else { 1 }); } return; } if id == 90 { shell::me("--shot"); return; } if id == 103 { shell::me("--words"); return; } if (97..=102).contains(&id) { let f = GetForegroundWindow(); let f = if s.tasks.iter().any(|t| t.h == f) { f } else { null_mut() }; match id { 97 => desk_new(null_mut()), 98 => desk_step(-1, null_mut()), 99 => desk_step(1, null_mut()), 100 => desk_close(), _ if f.is_null() => {} 101 => desk_step(-1, f), _ => desk_step(1, f) } return; } if (94..=96).contains(&id) { close_popups(); shell::me(&format!("{}{}", if id == 96 { "--screens" } else { "--emoji" }, bottom(GetForegroundWindow()))); return; }
    match k { 69 => { shell::launch(&mut cat(&[&[34], &exe(), &[34, 0]])); } 82 => { helper::run(s.main, "run", &[vec![]]); } 68 | 77 => show_desktop(), 73 => { helper::run(s.main, "open", &[u("control.exe")]); } 83 => start_menu(), 65 | 75 => show_panel("quick"), 88 => menu(Act::None), 49..=57 => { let i = (k - 49) as usize; if i < s.pins.len() { press(i); } } _ => snap(k) }
}
unsafe fn volume(by: i32) {
    windows_sys::Win32::System::Com::CoInitializeEx(null(), 2);
    if let Some((v, _)) = panel::volume() { if by == 0 { panel::toggle_mute(); } else { panel::set_volume(v + by); } }
    if let Some((v, m)) = panel::volume() { level(v, m); }
}
/// In the pill, and low in the middle of the screen if no taskbar can be seen there.
unsafe fn level(v: i32, m: bool) {
    let (g, t, v) = (if m { 0xE74F } else { 0xE767 }, if m { String::from("Muted") } else { format!("{}%", v) }, if m { 0 } else { v }); note(g, &t, Some(v), 1500);
    let mut p = zeroed(); GetCursorPos(&mut p); let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST); if st().bars.iter().any(|b| b.mon == m && !b.hidden) { return; }
    let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); let dpi = st().bars.iter().find(|b| b.mon == m).or(st().bars.first()).map_or(96, |b| b.dpi); tip::level(g, &u(&t), v, i.rcMonitor, dpi);
}
/// The windows behind the button that stands for `h`.
fn mates(b: &Bar, h: HWND) -> &[HWND] { b.groups.iter().find(|g| g.1[0] == h).map_or(&[], |g| &g.1) }
/// The pinned app a button belongs to, if any.
fn pin_of(a: Act) -> Option<usize> { match a { Act::Pin(i) => Some(i), Act::Task(h) => st().bars.iter().flat_map(|b| &b.groups).find(|g| g.1[0] == h).and_then(|g| g.0), _ => None }.filter(|&i| i < st().pins.len()) }
unsafe fn launch(i: usize) { let p = &st().pins[i]; if p.files { shell::me(""); } else { helper::run(st().main, "open", &[p.path.clone()]); } }
/// Win + a number: starts the pinned app, or goes to its window; again for the next window.
unsafe fn press(i: usize) {
    let s = st(); let here = under().map(|b| b.h); let g = s.bars.iter().filter(|b| b.groups.iter().any(|g| g.0 == Some(i))).max_by_key(|b| Some(b.h) == here).and_then(|b| b.groups.iter().find(|g| g.0 == Some(i)));
    match g { None => click(Act::Pin(i)), Some(g) if g.1.len() == 1 => click(Act::Task(g.1[0])), Some(g) => activate(g.1[g.1.iter().position(|&h| h == s.active).map_or(0, |k| (k + 1) % g.1.len())]) }
}
fn group(h: HWND) -> Vec<HWND> { st().bars.iter().map(|b| mates(b, h)).find(|g| !g.is_empty()).map_or(vec![], |g| g.to_vec()) }
/// Shows all windows of a shared button to pick from. False if there is only one.
unsafe fn choose(h: HWND) -> bool {
    let s = st(); let Some(b) = s.bars.iter().filter(|b| mates(b, h).len() > 1).max_by_key(|b| b.track) else { return false }; let Some((r, _)) = b.hits.iter().find(|q| q.1 == Act::Task(h)) else { return false }; let v = mates(b, h).iter().filter_map(|&h| s.tasks.iter().find(|t| t.h == h)).map(|t| (t.h, t.title.clone())).collect(); tip::list(place(b, r), v, b.dpi); true
}
/// Open windows of all monitors, and a window's title and picture.
pub unsafe fn windows() -> Vec<HWND> { st().tasks.iter().map(|t| t.h).collect() }
pub unsafe fn about(h: HWND) -> (W, Vec<u32>) { st().tasks.iter().find(|t| t.h == h).map_or((vec![], vec![]), |t| (t.title.clone(), t.icon.clone())) }
pub unsafe fn activate(h: HWND) { if IsIconic(h) != 0 { ShowWindowAsync(h, SW_RESTORE); } SetForegroundWindow(h); }
unsafe fn show_tip() {
    let s = st(); let Some(b) = s.bars.iter().find(|b| b.track && b.hover != Act::None) else { return }; let Some((r, _)) = b.hits.iter().find(|q| q.1 == b.hover) else { return }; if let Act::Task(h) = b.hover { if choose(h) { return; } } let a = place(b, r); let mut win = null_mut();
    let t = match b.hover { Act::Start => u("Start"), Act::Pin(i) => s.pins[i].name.clone(), Act::Task(h) => { win = h; s.tasks.iter().find(|t| t.h == h).map_or(vec![], |t| t.title.clone()) } Act::Icon(i) => shell::icon(i).map_or(vec![], |t| t.tip.iter().map(|&c| if c < 32 { 32 } else { c }).collect()), Act::Tray => u("Tray icons"), Act::Quick => panel::volume().map_or(u("Quick settings"), |(v, m)| u(&format!("Volume {}%{}", v, if m { ", muted" } else { "" }))), Act::Clock => { let mut d = [0u16; 80]; GetDateFormatEx(null(), DATE_LONGDATE, null(), null(), d.as_mut_ptr(), 80, null()); let far = far_time(); cat(&[cut(&d), &if far.is_empty() { vec![] } else { cat(&[&u("     "), &far]) }, &u(&extras::listening().replace('\n', "     "))]) } Act::Desktop => if s.shell { u(&format!("Show desktop {}. Wheel: other desktops", desks::now())) } else { u("Show desktop") }, Act::Cpu => u("Processor: see how the PC is doing"), Act::Mem => u("Memory: see how the PC is doing"), Act::Gpu => s.gpu.as_ref().map_or(vec![], |g| cat(&[&g.name, &u(": load and temperature")])), Act::Disk => u("Free space: see what takes it"), Act::Net => u("Network: received and sent per second"), Act::Back => u("Previous"), Act::Play => u(if s.playing { "Pause" } else { "Play" }), Act::Next => u("Next"), Act::Pill if s.music && !s.song.is_empty() && s.note.is_none() => s.song.clone(), Act::Pill | Act::None => return };
    tip::show(a, &t, win, b.dpi);
}
/// The timer from the home panel: shown in the pill second by second, then a sound and a note.
unsafe fn alarm() {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64; let s = st(); if s.alarm == 0 && s.since == 0 { SetTimer(s.main, T_MOVE, 10, None); return; }
    if s.alarm > 0 && GetTickCount64() >= s.alarm { s.alarm = 0; if s.focus { s.focus = false; set_flag("quiet", false); } windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONEXCLAMATION); announce(0xEA8F, "Time is up", 15_000); return; }
    // Nobody sees the seconds while the taskbar is hidden: then it only wakes for the end.
    if !seen() { if s.alarm > 0 { SetTimer(s.main, T_ALARM, (s.alarm - GetTickCount64()).clamp(10, 1 << 30) as u32, None); } return; }
    SetTimer(s.main, T_ALARM, 1000, None); let w = pill_width(96) as f32; if w - s.pill > 0.6 || s.pill - w > 0.6 { step(); } else { arrange(Some(&[Act::Pill])); }
}
/// Opens Feather's Start menu when the Win key is pressed on its own; every combination with it passes through untouched.
/// True from the moment the Windows key goes down until something else is pressed with it.
static mut ALONE: bool = false;
/// An unused key, so that neither Start nor a menu opens when Win or Alt is let go.
unsafe fn blank() { let mut i: [INPUT; 2] = zeroed(); for (q, f) in i.iter_mut().zip([0, KEYEVENTF_KEYUP]) { q.r#type = INPUT_KEYBOARD; q.Anonymous.ki.wVk = 0xE8; q.Anonymous.ki.dwFlags = f; } SendInput(2, i.as_ptr(), size_of::<INPUT>() as i32); }
/// The Windows key was held for the mouse.
pub unsafe fn win_used() { ALONE = false; blank(); }
/// The windows of the program in front.
unsafe fn kin() -> Vec<HWND> { let f = GetForegroundWindow(); let s = st(); let Some(t) = s.tasks.iter().find(|t| t.h == f) else { return vec![] }; let mut v: Vec<HWND> = s.tasks.iter().filter(|o| eqi(&o.app, &t.app)).map(|o| o.h).collect(); v.sort(); v }
/// What a corner of the screen or one of the user's own keys does; the names are in extras.rs.
pub unsafe fn perform(what: &[u16]) {
    let s = st(); let w = String::from_utf16_lossy(what); if matches!(w.as_str(), "lock" | "dark") && crate::settings::done(&w) { return; }
    match w.as_str() {
        "start" => start_menu(), "windows" => if s.shell { close_popups(); tip::hide(); switch::view(); } else { win(VK_TAB) }, "desktop" => if s.shell { show_desktop() } else { win(68) }, "quick" => show_panel("quick"), "home" => show_panel("home"), "clips" => show_clips(),
        "files" => extras::open(""), "seek" => extras::open("--seek"), "tasks" => extras::open("--tasks"), "shot" => extras::open("--shot"), "film" => extras::open("--gif"), "edit" => extras::open("--edit"), "qr" => extras::open("--qr"), "ruler" => extras::open("--ruler"), "live" => { let h = GetForegroundWindow(); if s.tasks.iter().any(|t| t.h == h) { live(h); } } "watch" => stopwatch(), "stick" => extras::open("--stick"), "keepall" => extras::layout(true), "putall" => extras::layout(false), "colour" => extras::open("--colour"), "lock" => crate::start::power_do(1), "dark" => { DefWindowProcW(s.main, WM_SYSCOMMAND, SC_MONITORPOWER as usize, 2); } _ => {}
    }
}
unsafe extern "system" fn keys(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let k = &*(l as *const KBDLLHOOKSTRUCT); let v = k.vkCode as u16;
    if n == 0 && k.flags & LLKHF_INJECTED == 0 {
        let down = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
        if (st().tabs || switch::stays()) && switch::keys(st().main, v, down, k.flags & LLKHF_ALTDOWN != 0) { return 1; }
        if v == VK_LWIN || v == VK_RWIN {
            extras::win(down); if down { if GetAsyncKeyState(v as i32) >= 0 { ALONE = true; } }
            else if ALONE {
                // An unused key in between keeps Windows from opening its own menu.
                ALONE = false; let mut i: [INPUT; 3] = zeroed(); for (q, (k, f)) in i.iter_mut().zip([(0xE8, 0), (0xE8, KEYEVENTF_KEYUP), (v, KEYEVENTF_KEYUP)]) { q.r#type = INPUT_KEYBOARD; q.Anonymous.ki.wVk = k; q.Anonymous.ki.dwFlags = f; }
                SendInput(3, i.as_ptr(), size_of::<INPUT>() as i32); PostMessageW(st().main, WM_WIN, 0, 0); return 1;
            }
        } else if !down && (v == VK_CAPITAL || v == VK_NUMLOCK) { if st().locks { PostMessageW(st().main, WM_SAY, 10, v as isize); } }
        else if down {
            // Alt and the key above Tab: the next window of the same program.
            if v == VK_OEM_3 && k.flags & LLKHF_ALTDOWN != 0 && extras::same() && !switch::stays() && GetAsyncKeyState(VK_CONTROL as i32) >= 0 && kin().len() > 1 { PostMessageW(st().main, extras::WM_SAME, (GetAsyncKeyState(VK_SHIFT as i32) < 0) as usize, 0); blank(); return 1; }
            let win = ALONE || GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0; ALONE = false; let free = [VK_CONTROL, VK_MENU, VK_SHIFT].iter().all(|&k| GetAsyncKeyState(k as i32) >= 0);
            // Win + V, A, N and F open Feather's own panels. The unused key keeps Start closed when Win is let go.
            if win && free { let m = match v { 86 if st().clip => WM_CLIPS, 65 => WM_QUICK, 78 => WM_HOME, 70 => WM_SEEK, 73 if st().look.keys => WM_SET, VK_F1 => WM_HELP, VK_TAB if st().shell => switch::WM_VIEW, 90 if st().shell => WM_SNAP, _ => 0 }; if m != 0 { PostMessageW(st().main, m, 0, 0); blank(); return 1; } }
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}
unsafe fn click(a: Act) {
    let s = st(); if s.hide { SetTimer(s.main, T_HIDE, 400, None); } tip::hide(); if let Act::Task(h) = a { if choose(h) { close_popups(); return; } } tip::hide_list(); if !matches!(a, Act::Start | Act::Quick | Act::Clock | Act::Pill | Act::Cpu | Act::Mem | Act::Gpu) { close_popups(); }
    match a {
        Act::Start => start_menu(), Act::Quick => show_panel("quick"), Act::Clock | Act::Pill => show_panel("home"),
        // Shown as done at once; the player's own answer follows.
        Act::Back | Act::Play | Act::Next => { let w = match a { Act::Back => crate::media::BACK, Act::Next => crate::media::NEXT, _ => { s.playing = !s.playing; crate::media::TOGGLE } }; if !tune(w) { shell::me(&format!("--song {}", w)); } layout(); } Act::Cpu | Act::Mem | Act::Gpu => if !close_popups() { if let Some(b) = under() { let r = part(b, a); shell::me(&format!("--vitals {} {} {}", r.left, edge(&r), r.right - r.left)); } }, Act::Net => { shell::me("--settings network"); } Act::Disk => { shell::me("--space"); } Act::Desktop => if s.shell { show_desktop() } else { win(68) }, Act::Tray => peek(true), Act::Icon(_) => {}
        Act::Pin(i) => launch(i),
        Act::Task(h) => { if h == s.active && IsIconic(h) == 0 { ShowWindowAsync(h, SW_MINIMIZE); } else { activate(h); } }
        Act::None => {}
    }
}
/// Lines for the top of a button's menu: title, program (none for a folder of ours) and what it gets.
unsafe fn offers(a: Act, pin: Option<usize>) -> Vec<crate::jump::Line> {
    let s = st(); let id = match (a, pin) { (_, Some(i)) if s.pins[i].files => return ini::load(crate::goto::FILE).into_iter().take(8).map(|(_, p)| (if p.len() <= 3 { p.clone() } else { base(&p).to_vec() }, vec![], p)).collect(), (_, Some(i)) => s.pins[i].id.clone(), (Act::Task(h), _) => s.tasks.iter().find(|t| t.h == h).map_or(vec![], |t| t.app.clone()), _ => vec![] };
    crate::jump::lines(&id)
}
/// Moves a window to the next or previous monitor, to the same place there.
unsafe fn other_screen(h: HWND, by: i32) {
    let v = monitors(); let n = v.len() as i32; if n < 2 || GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD != 0 { return; } let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST); let i = v.iter().position(|&x| x == m).unwrap_or(0) as i32; let (a, b) = (monitor(m).monitorInfo.rcWork, monitor(v[(i + by).rem_euclid(n) as usize]).monitorInfo.rcWork);
    let full = IsZoomed(h) != 0; if IsIconic(h) != 0 { ShowWindowAsync(h, SW_RESTORE); return; }
    // The size a maximized window goes back to, and where that is on its monitor.
    let mut r = zeroed(); if full { let mut p: WINDOWPLACEMENT = zeroed(); p.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(h, &mut p); r = p.rcNormalPosition; ShowWindowAsync(h, SW_RESTORE); } else { GetWindowRect(h, &mut r); }
    let fit = |from: i32, to: i32, a0: i32, a1: i32, b0: i32, b1: i32| { let w = (to - from).min(b1 - b0); let free = (a1 - a0 - (to - from)).max(1); (b0 + ((from - a0).clamp(0, free) as i64 * (b1 - b0 - w) as i64 / free as i64) as i32, w) };
    let ((x, w), (y, t)) = (fit(r.left, r.right, a.left, a.right, b.left, b.right), fit(r.top, r.bottom, a.top, a.bottom, b.top, b.bottom)); let size = if GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME == 0 { SWP_NOSIZE } else { 0 };
    SetWindowPos(h, null_mut(), x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | size); if full { ShowWindowAsync(h, SW_MAXIMIZE); }
}
/// How much of a window is seen, of 255.
const SHEER: [u8; 4] = [255, 217, 179, 128];
/// Lets what is behind a window shine through. Only windows that draw in the usual way can do that, and only those made so here are made solid again.
unsafe fn sheer(h: HWND, a: u8) -> bool {
    let p = uz("FeatherSheer"); let x = GetWindowLongW(h, GWL_EXSTYLE) as u32; let ours = !GetPropW(h, p.as_ptr()).is_null(); if x & WS_EX_LAYERED != 0 && !ours { return false; } if a == 255 { if ours { SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA); SetWindowLongW(h, GWL_EXSTYLE, (x & !WS_EX_LAYERED) as i32); RemovePropW(h, p.as_ptr()); } return true; }
    if !ours && SetPropW(h, p.as_ptr(), 1 as _) == 0 { return false; } SetWindowLongW(h, GWL_EXSTYLE, (x | WS_EX_LAYERED) as i32); SetLayeredWindowAttributes(h, 0, a, LWA_ALPHA) != 0
}
/// The less usual things for the windows behind a button.
unsafe fn more_of(m: HMENU, h: HWND) {
    let sub = CreatePopupMenu(); let see = CreatePopupMenu(); for (i, t) in ["Solid", "A little", "Half", "Much"].iter().enumerate() { add(see, 40 + i as u32, t); } let mut a = 255u8; if !GetPropW(h, uz("FeatherSheer").as_ptr()).is_null() { GetLayeredWindowAttributes(h, null_mut(), &mut a, null_mut()); } if let Some(i) = SHEER.iter().position(|&x| x == a) { CheckMenuItem(see, 40 + i as u32, MF_CHECKED); } AppendMenuW(sub, MF_POPUP, see as usize, uz("See through it").as_ptr());
    add(sub, 44, "Mute this app, or not"); add(sub, 45, "Show where the program is"); add(sub, 0, ""); add(sub, 46, "End task..."); AppendMenuW(m, MF_POPUP, sub as usize, uz("More").as_ptr());
}
unsafe fn menu(a: Act) {
    let s = st(); tip::hide(); tip::hide_list(); if matches!(a, Act::Icon(_)) { return; } let m = CreatePopupMenu(); let mut p = zeroed(); GetCursorPos(&mut p); let pin = pin_of(a);
    // First what the program itself offers, or the folders used last.
    let more = offers(a, pin); for (i, l) in more.iter().enumerate() { add(m, 200 + i as u32, &String::from_utf16_lossy(&l.0).replace('&', "&&")); } if !more.is_empty() { add(m, 0, ""); }
    if s.shell && a == Act::Desktop { let c = desks::count(); for n in 1..=c { let w = desks::open(n); add(m, 140 + n as u32, &format!("Desktop {} ({})", n, match w { 0 => String::from("empty"), 1 => String::from("1 window"), w => format!("{} windows", w) })); } CheckMenuItem(m, 140 + desks::now() as u32, MF_CHECKED); if c < desks::MOST { add(m, 160, "New desktop\tWin+Ctrl+D"); } if c > 1 { add(m, 161, "Close this desktop, keep its windows\tWin+Ctrl+F4"); } add(m, 0, ""); }
    match a {
        Act::Task(h) if group(h).len() > 1 => { add(m, 1, "Minimize all"); add(m, 3, &format!("Close all {} windows", group(h).len())); more_of(m, h); }
        Act::Task(_) => { add(m, 1, "Minimize"); add(m, 2, "Maximize"); add(m, 18, "Keep on top\tWin+Ctrl+T"); if let Act::Task(h) = a { if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 { CheckMenuItem(m, 18, MF_CHECKED); } } add(m, 27, "Live mini picture"); add(m, 23, if s.shell { "Place on the screen...\tWin+Z" } else { "Place on the screen..." }); if monitors().len() > 1 { add(m, 20, "Move to the other monitor"); } add(m, 3, "Close window"); if let Act::Task(h) = a { more_of(m, h); } }
        Act::Pin(i) => { add(m, 4, &format!("Open {}", String::from_utf16_lossy(&s.pins[i].name))); add(m, 11, "Run as administrator"); add(m, 12, "Unpin from taskbar"); }
        // Everything that can be set is in the settings window; only what is needed often is here.
        _ => { add(m, 26, "Pin an app..."); add(m, 0, ""); add(m, 5, "Task Manager"); add(m, 24, "Settings...\tWin+I"); }
    }
    if s.shell && matches!(a, Act::Task(_)) { let sub = CreatePopupMenu(); for n in (1..=desks::count()).filter(|&n| n != desks::now()) { add(sub, 150 + n as u32, &format!("Desktop {}", n)); } if desks::count() < desks::MOST { add(sub, 162, "New desktop"); } AppendMenuW(m, MF_POPUP, sub as usize, uz("Move to desktop").as_ptr()); }
    if let (Act::Task(_), Some(i)) = (a, pin) { add(m, 0, ""); add(m, 16, &format!("Open {} again", String::from_utf16_lossy(&s.pins[i].name))); add(m, 11, "Run as administrator"); add(m, 12, "Unpin from taskbar"); }
    if let (Act::Task(_), None) = (a, pin) { add(m, 0, ""); add(m, 25, "Pin to taskbar"); }
    SetForegroundWindow(s.main); let id = TrackPopupMenuEx(m, TPM_RETURNCMD | if s.top { TPM_TOPALIGN } else { TPM_BOTTOMALIGN }, p.x, p.y, s.main, null()); DestroyMenu(m); let pin = pin.filter(|&i| i < s.pins.len());
    match (id, a) {
        (16, _) => if let Some(i) = pin { launch(i); },
        (1, Act::Task(h)) => for h in group(h) { ShowWindowAsync(h, SW_MINIMIZE); },
        (2, Act::Task(h)) => { ShowWindowAsync(h, SW_MAXIMIZE); }
        (3, Act::Task(h)) => for h in group(h) { PostMessageW(h, WM_CLOSE, 0, 0); },
        (4, _) => click(a),
        (25, Act::Task(h)) => pin_window(h), (26, _) => { shell::me("--settings pins"); }
        (5, _) => { shell::me("--tasks"); } (24, _) => { shell::me(if a == Act::None { "--settings look" } else { "--settings" }); }
        (i, _) if (141..150).contains(&i) => desk_to(i as usize - 140, null_mut()),
        (i, Act::Task(h)) if (151..160).contains(&i) || i == 162 => { let n = if i == 162 { desks::count() + 1 } else { i as usize - 150 }; for h in group(h) { desk_give(h, n); } }
        (160, _) => desk_new(null_mut()), (161, _) => desk_close(),
        (40..=43, Act::Task(h)) => { let ok = group(h).into_iter().fold(false, |o, h| sheer(h, SHEER[id as usize - 40]) | o); if !ok { note(0xE7B3, "Windows does not allow that", None, 1800); } }
        (44, Act::Task(h)) => if let Some(t) = s.tasks.iter().find(|t| t.h == h) { shell::me(&format!("--loud \"{}\" {}", String::from_utf16_lossy(&t.exe), 100 + crate::panel::HUSH)); },
        (45, Act::Task(h)) => { let p = exe_of(h); if p.is_empty() { note(0xE7B3, "Windows does not tell where it is", None, 2000); } else { shell::launch(&mut cat(&[&[34], &exe(), &u("\" \""), &p, &[34, 0]])); } }
        (46, Act::Task(h)) => { let mut v: Vec<u32> = group(h).iter().map(|&h| { let mut p = 0; GetWindowThreadProcessId(h, &mut p); p }).collect(); v.sort(); v.dedup(); let t: String = v.iter().map(|p| format!(" {}", p)).collect(); extras::open(&format!("--end{}", t)); }
        (18, Act::Task(h)) => on_top(h), (27, Act::Task(h)) => live(h),
        (23, Act::Task(h)) => { if IsIconic(h) != 0 { ShowWindowAsync(h, SW_RESTORE); } snaps(h); }
        (20, Act::Task(h)) => for h in group(h) { other_screen(h, 1); },
        (i, _) if i >= 200 && (i as usize - 200) < more.len() => { let (_, p, x) = more[i as usize - 200].clone(); if p.is_empty() { shell::launch(&mut cat(&[&[34], &exe(), &u("\" "), &if x.contains(&32) { cat(&[&[34], &x, &[34]]) } else { x }, &[0]])); } else { crate::jump::start(s.main, p, x); } }
        (11, _) => if let Some(i) = pin { helper::run(s.main, "admin", &[s.pins[i].path.clone()]); }
        (12, _) => if let Some(i) = pin { unpin(&s.pins[i].path); }
        _ => {}
    }
}
unsafe fn appbar(h: HWND) -> APPBARDATA { let mut d: APPBARDATA = zeroed(); d.cbSize = size_of::<APPBARDATA>() as u32; d.hWnd = h; d }
unsafe fn unscreens() { for b in core::mem::take(&mut st().bars) { if b.reserved { let mut d = appbar(b.h); SHAppBarMessage(ABM_REMOVE, &mut d); } DestroyWindow(b.h); if !b.edge.is_null() { DestroyWindow(b.edge); } } if st().moved { st().moved = false; give_back(); } glass::drop_fonts(); }
unsafe fn screen(m: HMONITOR) {
    let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); let (mut dx, mut dy) = (96, 96); GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); let dpi = dx as i32 * st().look.scale / 100; let q = i.rcMonitor;
    // The hidden Windows taskbar normally keeps its strip of screen reserved; only what the islands need beyond that is added.
    let gap = q.bottom - i.rcWork.bottom; let alone = st().shell; let (top, hide) = (st().top, st().hide); let gap = if alone || top || hide || gap < 20 * dpi / 96 { 0 } else { gap }; let hgt = gap.max(if st().roomy { 62 } else { 40 } * dpi / 96); let own = !hide && (alone || gap < hgt);
    let h = { let h = glass::window("FeatherBarView", view, false); windows_sys::Win32::UI::Shell::DragAcceptFiles(h, 1); h }; if h.is_null() { return; }
    if alone { shell::work_area(&if hide { q } else if top { rc(q.left, q.top + hgt, q.right, q.bottom) } else { rc(q.left, q.top, q.right, q.bottom - hgt) }); }
    else if own { let mut d = appbar(h); if SHAppBarMessage(ABM_NEW, &mut d) != 0 { d.uEdge = if top { ABE_TOP } else { ABE_BOTTOM }; d.rc = if top { rc(q.left, q.top, q.right, q.top + hgt) } else { rc(q.left, q.bottom - hgt, q.right, q.bottom - gap) }; SHAppBarMessage(ABM_SETPOS, &mut d); } }
    st().bars.push(Bar { h, mon: m, dpi, area: q, strip: hgt, at: q, isles: vec![], hits: vec![], groups: vec![], hover: Act::None, down: Act::None, track: false, reserved: own && !alone, hidden: hide, near: false, edge: null_mut(), lift: vec![] }); if hide { if let Some(b) = st().bars.last_mut() { edge_window(b); } }
}
/// One bar per monitor, the main one first.
unsafe fn screens() {
    let s = st(); let all = monitors(); let mut some = false;
    for &m in &all { let i = monitor(m); if s.mons.is_empty() || s.mons.iter().any(|n| n == cut(&i.szDevice)) { some = true; screen(m); } else if s.shell { shell::work_area(&i.monitorInfo.rcMonitor); } }
    // The chosen monitor is not connected right now: use the main one meanwhile.
    if !some { if let Some(&m) = all.iter().find(|&&m| monitor(m).monitorInfo.dwFlags & 1 != 0) { screen(m); } }
    st().bars.sort_by_key(|b| { let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(b.mon, &mut m); m.dwFlags & 1 == 0 }); }
/// Only while the clock shows seconds: draws it again, just after the second has changed.
unsafe fn second() { let s = st(); if !s.secs || !seen() { return; } let mut t = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); SetTimer(s.main, T_SECS, 1005 - t.wMilliseconds.min(999) as u32, None); if s.bars.iter().any(|b| !b.hidden) { arrange(Some(&[Act::Clock])); } }
/// Whether a Bluetooth device has told how full its battery is since this was last asked.
static mut HEARD: bool = true;
/// Asks for the batteries of Bluetooth devices every ten minutes, or once an hour if there are none that tell.
unsafe fn levels(minute: u16) { if (minute == 0 || minute % 10 == 0 && HEARD) && !cfg!(feature = "hidden-desktop-tests") { HEARD = false; shell::me("--levels"); } }
/// From when to when it is dark, for each choice in the settings.
const DUSK: [(u16, u16); 5] = [(18, 7), (19, 7), (20, 7), (21, 7), (22, 6)];
/// Dark mode in the evening. It only acts when the time comes, so that it can still be changed by hand.
unsafe fn dusk() { let s = st(); if s.dusk == 0 { return; } let mut t = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); let (a, b) = DUSK[s.dusk as usize - 1]; let on = t.wHour >= a || t.wHour < b; if s.dim == Some(on) { return; } s.dim = Some(on); if crate::theme::system_dark() != on && !crate::settings::done(if on { "dark" } else { "light" }) { panel::dark(on); } }
/// Says when a program begins to use the microphone or the camera.
unsafe fn sense() { if let Some((cam, n)) = extras::sensed(st().sense) { announce(if cam { 0xE722 } else { 0xE720 }, &format!("{} in use: {}", if cam { "Camera" } else { "Microphone" }, String::from_utf16_lossy(&n)), 4000); } }
unsafe fn clock() { sense(); let mut t = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); SetTimer(st().main, T_CLOCK, (60 - t.wSecond.min(59) as u32) * 1000 + 50, None); levels(t.wMinute); dusk(); if seen() { st().online = connected(); measure_if_idle(); let s = st(); if s.music && s.player != 0 && s_gone() { sing(); } } if let Some(t) = home::due() { announce(0xE787, &String::from_utf16_lossy(&t), 20_000); windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONEXCLAMATION); } layout(); }
unsafe fn measure_if_idle() { let s = st(); if s.times.1 == 0 || !(on("cpu") || on("mem") || on("disk")) { measure(); } }

unsafe extern "system" fn view(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(b) = (if ST.is_null() { None } else { st().bars.iter_mut().find(|b| b.h == h) }) else { return DefWindowProcW(h, m, w, l) };
    let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); let hit = |b: &Bar| b.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map_or(Act::None, |q| q.1);
    match m {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => { let n = hit(b); if w & 1 != 0 && carry(b, n, x) { return 0; } if n != b.hover { dropped(); b.hover = n; if n != b.down { b.down = Act::None; } SetTimer(st().main, T_MOVE, 10, None); tip::hide(); if st().look.tips { SetTimer(st().main, T_TIP, st().look.delay, None); } } if let Act::Icon(i) = n { shell::mouse(i, m); } if !b.track && !(cfg!(feature = "hidden-desktop-tests") && w & 1 != 0) { b.track = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } }
        WM_MOUSELEAVE => { dropped(); b.track = false; b.hover = Act::None; b.down = Act::None; SetTimer(st().main, T_MOVE, 10, None); tip::hide(); }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONDBLCLK if matches!(hit(b), Act::Icon(_)) => if let Act::Icon(i) = hit(b) { close_popups(); shell::mouse(i, m); },
        WM_DROPFILES => { let v = crate::ui::dropped(w as _); windows_sys::Win32::UI::Shell::DragFinish(w as _); let n = v.len(); home::stash(v); note(0xE8A5, &if n == 1 { String::from("1 file on the shelf") } else { format!("{} files on the shelf", n) }, None, 2500); }
        WM_LBUTTONDOWN => { b.down = hit(b); redraw(b, &[b.down]); }
        WM_MOUSEWHEEL => if matches!(b.hover, Act::Quick | Act::Pill | Act::Back | Act::Play | Act::Next) { volume(if (w >> 16) as i16 > 0 { 2 } else { -2 }); } else if b.hover == Act::Desktop { if st().shell { desk_step(if (w >> 16) as i16 > 0 { -1 } else { 1 }, null_mut()); } else { desktop((w >> 16) as i16 > 0); } } else if let Act::Task(t) = b.hover { if let Some(t) = st().tasks.iter().find(|q| q.h == t) { let s = st(); if s.loud.0 != t.exe { s.loud = (t.exe.clone(), 0); } s.loud.1 += if (w >> 16) as i16 > 0 { 5 } else { -5 }; SetTimer(s.main, T_LOUD, 60, None); } },
        WM_LBUTTONUP | WM_RBUTTONUP if matches!(hit(b), Act::Icon(_)) => if let Act::Icon(i) = hit(b) { tip::hide(); shell::mouse(i, m); },
        WM_LBUTTONUP => { let a = hit(b); if dropped() { b.down = Act::None; layout(); return 0; } if b.down != Act::None { let d = b.down; b.down = Act::None; redraw(b, &[d]); } match pin_of(a) { Some(i) if w & 4 != 0 => { tip::hide(); tip::hide_list(); launch(i); } _ => click(a) } } // 4: Shift is down
        WM_RBUTTONUP => { let a = hit(b); menu(a); }
        WM_MBUTTONUP => if let Act::Task(t) = hit(b) { if choose(t) { return 0; } PostMessageW(t, WM_CLOSE, 0, 0); },
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if ST.is_null() || st().main.is_null() { return DefWindowProcW(h, m, w, l); } let s = st();
    match m {
        WM_TIMER => { KillTimer(h, w); match w { T_LIST => refresh(), T_TIP => show_tip(), T_MOVE => step(), T_NOTE => { s.note = None; step(); } T_REST => calm(), T_LOCK => { let on = GetKeyState(s.lock as i32) & 1 != 0; note(if on { 0xE72E } else { 0xE785 }, &format!("{} {}", if s.lock == VK_CAPITAL { "Caps Lock" } else { "Num Lock" }, if on { "on" } else { "off" }), None, 1400); } T_NAMES => { s.names = false; refresh(); } T_STATS => { sense(); if seen() { meters(); let old = (s.mem.0, s.mem.1 >> 27, s.disk.1 >> 27, s.cpu.clone()); let hot = (gpu_text(), s.heat); measure(); card(); let mut v = vec![]; if s.cpu != old.3 || s.heat != hot.1 { v.push(Act::Cpu); } if (s.heat > 0) != (hot.1 > 0) || (gpu_text().1.len() != hot.0.1.len()) { layout(); } else if gpu_text() != hot.0 { v.push(Act::Gpu); } if (old.0, old.1) != (s.mem.0, s.mem.1 >> 27) { v.push(Act::Mem); } if old.2 != s.disk.1 >> 27 { v.push(Act::Disk); } if s.net { let old = (s.flow.3, s.flow.4); traffic(); if old != (s.flow.3, s.flow.4) { v.push(Act::Net); } } if v.is_empty() {} else if v.iter().all(|a| matches!(a, Act::Cpu | Act::Gpu)) { for b in &s.bars { redraw(b, &v); } } else { arrange(Some(&v)); } } } T_LOUD => { let (a, n) = core::mem::take(&mut s.loud); if n != 0 { shell::me(&format!("--loud \"{}\" {}", String::from_utf16_lossy(&a), (n + 100).clamp(0, 200))); } } T_HIDE => leave(), T_DESK => { desks::settle(); refresh(); } T_WORK => work(), T_SECS => second(), T_ALARM => alarm(), T_CLIP => clips::noticed(), T_CLOCK => { clock(); if extras::places_on() { refresh(); } if s.shell { shell::intruder(h); work(); } if s.shell && FindWindowW(uz("FeatherDesktop").as_ptr(), null()).is_null() { shell::me("--desktop"); } } T_SCREENS => { s.fights = 0; unscreens(); screens(); extras::corners(); SetTimer(h, T_WORK, 600, None); if !s.peek && !s.shell { windows_bars(false); } if s.shell { if let Some(b) = s.bars.first() { let r = frame(b); SetWindowPos(s.tray, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); } } refresh(); } _ => {} } }
        WM_DISPLAYCHANGE => { SetTimer(h, T_SCREENS, 700, None); }
        WM_TIMECHANGE => clock(),
        WM_SETTINGCHANGE => { if w == SPI_SETDESKWALLPAPER as usize { shell::me("--glass"); } if w == SPI_SETWORKAREA as usize && (s.top || s.hide) { SetTimer(h, T_WORK, 600, None); } let d = theme::system_dark(); if d != s.dark { s.dark = d; glass::reload(); layout(); } }
        glass::WM_GLASS => { glass::reload(); layout(); }
        WM_ALARM if l == 2 => { use windows_sys::Win32::System::SystemInformation::GetTickCount64; if s.since > 0 { let t = GetTickCount64() - s.since; s.since = 0; announce(0xE916, &format!("Stopwatch {}.{}", spent(t), t / 100 % 10), 15_000); } else { s.since = GetTickCount64(); announce(0xE916, "Stopwatch started", 1200); SetTimer(h, T_ALARM, 1200, None); } }
        WM_ALARM => { s.focus = l != 0; if l != 0 { options(); } s.alarm = if w == 0 { 0 } else { windows_sys::Win32::System::SystemInformation::GetTickCount64() + w as u64 * 1000 }; SetTimer(h, T_ALARM, 10, None); }
        WM_COPYDATA => { let c = &*(l as *const windows_sys::Win32::System::DataExchange::COPYDATASTRUCT); if c.dwData == 0xFEA1 && s.music && c.cbData < 4000 { let t = if c.cbData < 4 { &[][..] } else { core::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2) }; s.player = w as u32; s.playing = t.first() == Some(&1); s.song = t.get(1..).map_or(vec![], |t| t.to_vec()); layout(); SetTimer(h, T_MOVE, 10, None); return 1; } if c.dwData == crate::tools::LEVELS && c.cbData > 2 && c.cbData < 1000 { let t = core::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2); let (l, n) = (t[0], t[1..].to_vec()); HEARD = true; if l >= 30 { s.low.retain(|x| *x != n); } else if l <= 15 && !s.low.contains(&n) { announce(0xE851, &format!("{}: {}% left", String::from_utf16_lossy(&n), l), 10_000); s.low.push(n); } return 1; } }
        WM_CLIPBOARDUPDATE => if s.clip { SetTimer(h, T_CLIP, 200, None); },
        WM_LAYOUT => { let v: Vec<(HWND, W, W)> = s.tasks.iter().map(|t| (t.h, t.app.clone(), t.title.clone())).collect(); if w == 1 { let n = extras::keep_all(&v); note(0xE8A9, &if n == 0 { String::from("There are no windows to remember") } else { format!("Remembered where {} window{} are", n, if n == 1 { "" } else { "s" }).replace("window are", "window is") }, None, 2500); } else { note(0xE8A9, &match extras::put_all(&v) { None => String::from("No places are remembered yet"), Some(1) => String::from("1 window is back in place"), Some(n) => format!("{} windows are back in place", n) }, None, 2500); } }
        WM_OPTIONS => { let now = || { let s = st(); (s.hide, s.top, s.roomy, s.look.scale, s.mons.clone()) }; let (was, song, clip, secs) = (now(), s.music, s.clip, s.secs); glass::ask_thrift(); options(); extras::options(h); if extras::places_on() { refresh(); } meters(); if s.net { traffic(); } if s.music && !song { sing(); } if !s.clip && clip { clips::forget(); } if s.secs && !secs { second(); } glass::reload(); if now() != was { s.fights = 0; SetTimer(h, T_SCREENS, 10, None); } s.pill = pill_width(96) as f32; layout(); }
        #[cfg(feature = "hidden-desktop-tests")] WM_LEVEL => level(w as i32, l == 1),
        WM_SAY if w == 8 => note(0xE714, "Recording saved and copied", None, 2800),
        WM_SAY if w == 3 => { if l < 0 { note(0xE74F, "No sound from this app", None, 1500); } else { note(0xE767, &format!("App {}%", l), Some(l as i32), 1500); } }
        WM_SAY if w == 4 || w == 6 => note(0xE8D2, if w == 4 { "Text copied" } else { "No text found there" }, None, 2800),
        WM_SAY if w == 9 => note(if l == 1 { 0xE74F } else { 0xE767 }, match l { 1 => "This app is muted", 0 => "This app is no longer muted", _ => "No sound from this app" }, None, 1800),
        // The state is asked for a moment later, when the key has done its work.
        WM_SAY if w == 10 => { s.lock = l as u16; SetTimer(h, T_LOCK, 60, None); }
        WM_SAY if w == 11 => note(0xE71D, "Explorer runs while this app is open", None, 4000),
        WM_SAY if w == 7 => note(0xED5E, "Size copied", None, 2500),
        gauge::WM_HEAT => { gauge::heard(w, l); }
        WM_SAY => note(if w == 1 { 0xE722 } else { 0xEF3C }, if w == 1 { "Screenshot copied" } else { "Colour copied" }, None, 2500),
        WM_CLIPS => show_clips(), WM_QUICK => show_panel("quick"), WM_HOME => show_panel("home"), WM_SEEK => { shell::me("--seek"); } WM_SET => { shell::me("--settings"); } WM_HELP => { shell::me("--settings help"); } WM_SNAP => snaps(GetForegroundWindow()), switch::WM_VIEW => { close_popups(); tip::hide(); switch::view(); } switch::WM_STEP => switch::step(w as i32, l as i32), switch::WM_KEY => switch::key(w as u16), switch::WM_END => switch::end(true),
        // Programs may have to ask whether to save: their windows must be there for that.
        WM_QUERYENDSESSION => { desks::rescue(); return 1; }
        WM_CLOSE | WM_ENDSESSION => { desks::rescue(); windows_bars(true); if m == WM_CLOSE { close_popups(); if s.shell { DestroyWindow(s.tray); } unscreens(); DestroyWindow(h); } }
        WM_DESTROY => PostQuitMessage(0),
        extras::WM_SAME => { let v = kin(); if let Some(i) = v.iter().position(|&x| x == GetForegroundWindow()) { let n = v.len(); activate(v[if w == 0 { (i + 1) % n } else { (i + n - 1) % n }]); } }
        extras::WM_HAND if cfg!(feature = "hidden-desktop-tests") => return extras::hand(w as u32, POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 }, true) as isize,
        WM_ICONS => layout(),
        // Take back what that Explorer changed: tray icons, desktop, work area, minimized windows.
        shell::WM_ALONE => if w != 0 { SendNotifyMessageW(HWND_BROADCAST, s.created, 0, 0); shell::metrics(); SetTimer(h, T_SCREENS, 300, None); },
         WM_WIN => if switch::stays() { switch::end(false); } else { start_menu(); }, WM_PINS => { load_pins(); layout(); } WM_HOTKEY => hotkey(w, (l >> 16) as u32 & 0xffff),
        WM_TOAST => { let t = *Box::from_raw(l as *mut Toast); home::keep(&t.title, &t.text); if s.quiet { return 0; } if let Some(b) = s.bars.first() { let r = part(b, Act::Pill); tip::toast(t, &r, b.area, b.dpi); } }
        // Volume keys: Explorer normally acts on these.
        _ if m == s.hook && w == 12 && s.shell => match (l >> 16) & 0xfff { 8 => { volume(0); return 1; } 9 => { volume(-2); return 1; } 10 => { volume(2); return 1; } _ => {} },
        _ if m == s.created && s.shell => {}
        _ if m == s.created => { if !s.peek { windows_bars(false); } SetTimer(h, T_SCREENS, 1500, None); }
        _ if m == s.hook => { if w == 0x8006 { let a = s.active; if let Some(t) = s.tasks.iter_mut().find(|t| t.h == l as HWND) { t.flash = t.h != a; } }
            // Only a title or icon has changed. Some programs do that many times a second; it can wait a moment, and until the taskbar is seen again.
            if w == 6 && !tip::visible() { if s.titles { SetTimer(h, T_LIST, 40, None); } else if seen() && !s.names { s.names = true; SetTimer(h, T_NAMES, 700, None); } return 0; } SetTimer(h, T_LIST, 40, None); }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
/// Windows shows its taskbar again now and then (opening Start, for one); hide it unless it was asked for.
unsafe extern "system" fn event(_: HWINEVENTHOOK, e: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != 0 || child != 0 || h.is_null() { return; } let s = st();
    if e == EVENT_SYSTEM_FOREGROUND { if s.peek && listed(h) { peek(false); } SetTimer(s.main, T_LIST, 40, None); } 
    else if e == EVENT_SYSTEM_MOVESIZEEND { if extras::places_on() { SetTimer(s.main, T_LIST, 40, None); } }
    else if e == EVENT_OBJECT_SHOW { if is_tray(h) { if s.shell { shell::intruder(s.main); } if !s.peek && !s.shell && covered(h) { ShowWindowAsync(h, SW_HIDE); } } else if listed(h) { SetTimer(s.main, T_LIST, 40, None); } }
    else if s.tasks.iter().any(|t| t.h == h) { SetTimer(s.main, T_LIST, 40, None); }
}
pub unsafe fn run(alone: bool) {
    let cls = uz("FeatherBar"); if !FindWindowW(cls.as_ptr(), null()).is_null() || !shell::only("FeatherOne", 6000) { return; }
    let cur = LoadCursorW(null_mut(), IDC_ARROW);
    { let (n, p) = ("FeatherBar", proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT); let c = uz(n); let mut wc: WNDCLASSW = zeroed(); wc.style = CS_DBLCLKS; wc.lpfnWndProc = Some(p); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = cur; RegisterClassW(&wc); }
    desks::rescue(); no_typing(); shell::me(&format!("--guard {}", GetCurrentProcessId())); let alone = alone && (shell::take_over() || FindWindowW(uz("Shell_TrayWnd").as_ptr(), null()).is_null());
    let dark = theme::system_dark(); if dark { theme::dark_menus(); }
    ST = Box::into_raw(Box::new(St { look: LOOK, main: null_mut(), bars: vec![], tasks: vec![], pins: vec![], dark, active: null_mut(), peek: false, hook: RegisterWindowMessageW(uz("SHELLHOOK").as_ptr()), created: RegisterWindowMessageW(uz("TaskbarCreated").as_ptr()), shell: alone, tray: null_mut(), mins: vec![], mons: vec![], every: false, titles: false, show_pins: true, group: true, off: vec![], tabs: true, clip: true, music: true, quiet: false, top: false, hide: false, secs: false, roomy: false, net: false, flow: (0, 0, 0, 0, 0), awake: false, since: 0, dusk: 0, dim: None, moved: false, fights: 0, loud: (vec![], 0), carry: false, low: vec![], note: None, song: vec![], playing: false, player: 0, alarm: 0, focus: false, pill: 0.0, cpu: vec![], times: (0, 0), mem: (0, 0), disk: (0, 0), online: true, battery: None, small: vec![], names: false, lit: false, lock: 0, locks: true, sense: true, gpu: None, sought: false, heat: 0 })); put(&["awake"], vec![]); options();
    let h = CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), cls.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return; }
    st().main = h; RegisterHotKey(h, 91, MOD_WIN | MOD_CONTROL | MOD_NOREPEAT, 84); SetTimer(h, T_WORK, 1500, None); measure(); card(); load_pins(); screens();
    // Never hide the real taskbar unless ours is there to take its place.
    if st().bars.is_empty() { return; }
    if alone { shell::metrics(); let r = frame(&st().bars[0]); st().tray = shell::host(h, &r); hotkeys(h); shell::me("--desktop"); } else { windows_bars(false); }
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), GetModuleHandleW(null()), 0); if crate::start::stale() { shell::me("--index"); } if glass::stale() { shell::me("--glass"); } clips::forget(); if panel::flag("night") { panel::night(true); } windows_sys::Win32::System::DataExchange::AddClipboardFormatListener(h); meters(); sing(); SetTimer(h, T_REST, 20_000, None); if crate::stick::some() { shell::me("--stick all"); } if crate::vitals::wanted() { shell::me("--board"); }
    RegisterShellHookWindow(h); for (e, to) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND), (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE)] { SetWinEventHook(e, to, null_mut(), Some(event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS); }
    extras::options(h); clock(); second(); refresh(); let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
