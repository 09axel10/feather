//! Taskbar: pins, open windows, tray, clock. Two ways to run: over the Windows taskbar, which is hidden meanwhile, or as the whole
//! shell (`St::shell`), with Explorer not running at all; shell.rs has that part.
use crate::{helper::{self, add}, ini, panel, rt::*, shell::{self, Toast, WM_ICONS, WM_TOAST}, shellreg, theme::{self, Colors}, tip};
use windows_sys::Win32::{Foundation::*, Globalization::*, Graphics::{Dwm::*, Gdi::*}, Storage::FileSystem::GetFileAttributesW, System::{LibraryLoader::GetModuleHandleW, Threading::*}, UI::{Accessibility::*, Shell::PropertiesSystem::{SHGetPropertyStoreForWindow, SHGetPropertyStoreFromParsingName}, Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

/// `app` tells programs apart: the id a program gave its window, else the path of its .exe.
struct Task { h: HWND, app: W, exe: W, title: W, icon: HICON, mon: HMONITOR, flash: bool }
/// `files`: the File Explorer pin, which opens Feather.
struct Pin { path: W, icon: HICON, name: W, files: bool, id: W, exe: W }
const EXPLORER: &str = "microsoft.windows.explorer";
#[derive(Clone, Copy, PartialEq)]
enum Act { None, Start, Pin(usize), Task(HWND), Tray, Icon(usize), Quick, Clock, Desktop }
struct Bar { h: HWND, mon: HMONITOR, dpi: i32, font: HFONT, glyph: HFONT, hits: Vec<(RECT, Act)>, groups: Vec<(Option<usize>, Vec<HWND>)>, hover: Act, track: bool, reserved: bool }
struct St { main: HWND, bars: Vec<Bar>, tasks: Vec<Task>, pins: Vec<Pin>, dark: bool, active: HWND, peek: bool, hook: u32, created: u32, shell: bool, tray: HWND, mins: Vec<HWND>, mons: Vec<W>, every: bool, titles: bool, show_pins: bool, group: bool }
static mut ST: *mut St = null_mut();
fn st() -> &'static mut St { unsafe { &mut *ST } }
fn colors() -> &'static Colors { if st().dark { &theme::DARK } else { &theme::LIGHT } }
pub fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
const T_LIST: usize = 1;
const T_CLOCK: usize = 2;
const T_SCREENS: usize = 3;
const T_TIP: usize = 4;
/// The Win key was pressed on its own. / The pins were changed by the Start menu.
const WM_WIN: u32 = WM_APP + 22;
const WM_PINS: u32 = WM_APP + 23;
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
unsafe fn listed(h: HWND) -> bool {
    if IsWindowVisible(h) == 0 || GetWindowTextLengthW(h) == 0 { return false; }
    let e = GetWindowLongW(h, GWL_EXSTYLE) as u32; let mut c = 0u32; DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut c as *mut _ as _, 4); if c != 0 { return false; }
    let mut b = [0u16; 40]; let n = GetClassNameW(h, b.as_mut_ptr(), 40); if is(&b[..n as usize], "progman") { return false; }
    e & WS_EX_APPWINDOW != 0 || e & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0 && GetWindow(h, GW_OWNER).is_null()
}
/// Icon, name, id and program of a shortcut or app. Only the short-lived `--icons` process calls this.
pub unsafe fn describe(p: &[u16]) -> (HICON, W, W, W) { let (i, n) = file_info(p); let mut s: P = null_mut(); if SHGetPropertyStoreFromParsingName(z(p).as_ptr(), null_mut(), 0, &STORE, &mut s) < 0 { s = null_mut(); } let (id, exe) = (prop(s, &APP_ID), prop(s, &TARGET)); release(s); (i, n, id, exe) }
/// Icon and display name, also for Store apps ("shell:AppsFolder\\...").
unsafe fn file_info(p: &[u16]) -> (HICON, W) { let mut s: SHFILEINFOW = zeroed(); let id = helper::pidl(p); if id.is_null() { return (null_mut(), vec![]); } SHGetFileInfoW(id as _, 0, &mut s, size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON | SHGFI_DISPLAYNAME); ILFree(id); (s.hIcon, cut(&s.szDisplayName).to_vec()) }
unsafe fn exe_of(h: HWND) -> W {
    let mut pid = 0; GetWindowThreadProcessId(h, &mut pid); let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); if p.is_null() { return u(&format!("{}", pid)); }
    let mut b = [0u16; 512]; let mut n = 512; QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n); CloseHandle(p); cut(&b).to_vec()
}
const STORE: windows_sys::core::GUID = guid(0x886D8EEB, 0x8CF2, 0x4446, [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99]);
/// The id a program or shortcut goes by on the taskbar, and the .exe a shortcut starts.
const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: guid(0x9F4C2855, 0x9F79, 0x4B39, [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3]), pid: 5 };
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: guid(0xB9B4B3FC, 0x2B51, 0x4A42, [0xB5, 0xD8, 0x32, 0x41, 0x46, 0xAF, 0xCF, 0x25]), pid: 2 };
unsafe fn prop(s: P, key: &PROPERTYKEY) -> W {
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
    let s = st(); let mut v: Vec<HWND> = vec![]; EnumWindows(Some(collect), &mut v as *mut _ as isize);
    s.tasks.retain(|t| { let keep = v.contains(&t.h); if !keep { DestroyIcon(t.icon); } keep });
    for h in v.into_iter().rev() {
        let mut b = [0u16; 200]; let n = GetWindowTextW(h, b.as_mut_ptr(), 200) as usize; let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        match s.tasks.iter_mut().find(|t| t.h == h) { Some(t) => { if t.title != b[..n] { t.title = b[..n].to_vec(); (t.app, t.exe) = app_of(h); } t.mon = mon; } None => { let i = icon(h); let (app, exe) = app_of(h); s.tasks.push(Task { h, app, exe, title: b[..n].to_vec(), icon: i, mon, flash: false }); } }
    }
    let f = GetForegroundWindow(); if s.tasks.iter().any(|t| t.h == f) { s.active = f; } else if !s.bars.iter().any(|b| b.h == f) { s.active = null_mut(); }
    for t in &mut s.tasks { if t.h == s.active { t.flash = false; } }
    // Get out of the way of full-screen games and video.
    for b in &s.bars {
        let mut r: RECT = zeroed(); GetWindowRect(f, &mut r); let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(b.mon, &mut m); let q = m.rcMonitor;
        let full = !s.active.is_null() && IsZoomed(f) == 0 && r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom;
        ShowWindow(b.h, if full || s.peek { SW_HIDE } else { SW_SHOWNA });
    }
    layout(); tip::sync(|h| st().tasks.iter().find(|t| t.h == h).map(|t| t.title.clone()));
}
fn saved() -> (Vec<W>, Vec<W>) { let (mut p, mut h) = (vec![], vec![]); for (k, v) in ini::load("bar.ini") { if k == "pin" { p.push(v); } else if k == "hide" { h.push(v); } } (p, h) }
/// Replaces the entries called `keys` in bar.ini and keeps the rest.
fn put(keys: &[&str], new: Vec<(&str, W)>) { let old = ini::load("bar.ini"); let mut kv: Vec<(&str, W)> = old.iter().filter(|o| !keys.contains(&o.0.as_str())).map(|o| (o.0.as_str(), o.1.clone())).collect(); kv.extend(new); if kv.is_empty() { kv.push(("v", u("1"))); } ini::save("bar.ini", &kv); }
fn store(p: Vec<W>, h: Vec<W>) { let mut kv: Vec<(&str, W)> = p.into_iter().map(|v| ("pin", v)).collect(); kv.extend(h.into_iter().map(|v| ("hide", v))); put(&["pin", "hide"], kv); }
/// Which monitors get a bar (none listed = all), and whether each bar lists the windows of all monitors.
/// Also whether windows show their titles, whether pinned apps are shown, and whether a program's windows share one button.
fn options() { let s = st(); s.mons.clear(); s.every = false; s.titles = false; s.show_pins = true; s.group = true; for (k, v) in ini::load("bar.ini") { if k == "monitor" { s.mons.push(v); } else if k == "every" { s.every = is(&v, "1"); } else if k == "titles" { s.titles = is(&v, "1"); } else if k == "pins" { s.show_pins = !is(&v, "0"); } else if k == "group" { s.group = !is(&v, "0"); } } }
unsafe fn set_flag(k: &str, on: bool) { put(&[k], vec![(k, u(if on { "1" } else { "0" }))]); options(); layout(); }
unsafe fn set_options(mons: Vec<W>, every: bool) { let mut kv: Vec<(&str, W)> = mons.into_iter().map(|m| ("monitor", m)).collect(); kv.push(("every", u(if every { "1" } else { "0" }))); put(&["monitor", "every"], kv); options(); SetTimer(st().main, T_SCREENS, 10, None); }
unsafe fn monitor(m: HMONITOR) -> MONITORINFOEXW { let mut i: MONITORINFOEXW = zeroed(); i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32; GetMonitorInfoW(m, &mut i as *mut _ as _); i }
unsafe fn monitors() -> Vec<HMONITOR> { unsafe extern "system" fn f(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 { (*(l as *mut Vec<HMONITOR>)).push(m); 1 } let mut v = vec![]; EnumDisplayMonitors(null_mut(), null(), Some(f), &mut v as *mut _ as isize); v.sort_by_key(|&m| cut(&monitor(m).szDevice).to_vec()); v }
/// Pins made with Feather, by app id. Those made in Windows are read from its own folder.
pub fn pinned(id: &[u16]) -> bool { saved().0.iter().any(|p| eqi(p, id)) }
pub unsafe fn pin(id: &[u16], on: bool) { let (mut p, h) = saved(); p.retain(|x| !eqi(x, id)); if on { p.push(id.to_vec()); } store(p, h); PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_PINS, 0, 0); }
unsafe fn load_pins() {
    let (own, hide) = saved(); for p in st().pins.drain(..) { DestroyIcon(p.icon); }
    let dir = join(&env("APPDATA"), &u("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar")); let mut v = vec![];
    crate::fs::each(&dir, |n, a, _, _, _| { if a & crate::fs::DIR == 0 && is(ext(n), "lnk") { v.push(join(&dir, n)); } true }); v.sort(); v.retain(|p| !hide.iter().any(|h| eqi(h, p)));
    let links = v.len(); v.extend(own.iter().map(|id| cat(&[&u(crate::start::APPS), id]))); let got = crate::icons::fetch(&v, GetSystemMetrics(SM_CXICON).max(32), true); let mut own = own.into_iter();
    for (k, (p, g)) in v.into_iter().zip(got).enumerate() { let icon = g.icon(); if k >= links { let files = own.next().is_some_and(|id| is(&id, EXPLORER)); if !icon.is_null() { st().pins.push(Pin { path: p, icon, name: g.name, files, id: g.id, exe: g.exe }); } continue; } let n = base(&p); let name = n[..n.len() - 4].to_vec(); let files = { let b = crate::fs::read(&p, 1 << 16).unwrap_or_default(); let has = |t: &str| { let q: Vec<u8> = t.encode_utf16().flat_map(|c| c.to_le_bytes()).collect(); b.windows(q.len()).any(|w| w.eq_ignore_ascii_case(&q)) }; has(EXPLORER) || has("\\explorer.exe") }; st().pins.push(Pin { path: p, icon, name, files, id: g.id, exe: g.exe }); }
}
unsafe fn layout() {
    let s = st(); let icons = if s.shell { shell::icons() } else { vec![] };
    let with: Vec<HMONITOR> = s.bars.iter().map(|b| b.mon).collect(); let every = s.every;
    for (nth, b) in s.bars.iter_mut().enumerate() {
        let dpi = b.dpi; let p = |v: i32| v * dpi / 96; let mut c: RECT = zeroed(); GetClientRect(b.h, &mut c); let h = c.bottom; let mut v = vec![]; let mut x = p(6);
        v.push((rc(x, p(4), x + p(40), h - p(4)), Act::Start)); x += p(44);
        let mut r = c.right;
        for (w, a) in [(10, Act::Desktop), (88, Act::Clock), (36, Act::Quick)] { v.push((rc(r - p(w), p(4), r - p(2), h - p(4)), a)); r -= p(w); }
        if s.shell { if nth == 0 { for &i in icons.iter().rev().take(16) { v.push((rc(r - p(28), p(4), r - p(1), h - p(4)), Act::Icon(i))); r -= p(28); } } }
        else { v.push((rc(r - p(30), p(4), r - p(2), h - p(4)), Act::Tray)); r -= p(30); }
        let mut t: Vec<(&W, Option<usize>, Vec<HWND>)> = vec![];
        for k in s.tasks.iter().filter(|t| every || t.mon == b.mon || nth == 0 && !with.contains(&t.mon)) {
            let pin = if s.group && s.show_pins { s.pins.iter().position(|p| same(p, k)) } else { None };
            match t.iter_mut().find(|g| s.group && g.1 == pin && (pin.is_some() || eqi(g.0, &k.app))) { Some(g) => g.2.push(k.h), None => t.push((&k.app, pin, vec![k.h])) }
        }
        b.groups = t.into_iter().map(|g| (g.1, g.2)).collect(); let t = &b.groups; let n = if s.show_pins { s.pins.len() } else { 0 }; let closed = (n - t.iter().filter(|g| g.0.is_some()).count()) as i32;
        let (lo, hi) = if s.titles { (40, 180) } else { (30, 44) }; let w = ((r - x - p(16) - closed * p(42)) / (t.len() as i32).max(1)).clamp(p(lo), p(hi));
        // Pinned apps keep their place; an open one takes the button of its windows.
        for i in 0..n { let g = t.iter().find(|g| g.0 == Some(i)); let w = if g.is_some() && s.titles { w } else { w.min(p(42)) }; if x + w > r { break; } v.push((rc(x, p(4), x + w - p(2), h - p(4)), g.map_or(Act::Pin(i), |g| Act::Task(g.1[0])))); x += w; }
        if n > 0 { x += p(8); }
        for g in t.iter().filter(|g| g.0.is_none()) { if x + w > r { break; } v.push((rc(x, p(4), x + w - p(3), h - p(4)), Act::Task(g.1[0]))); x += w; }
        b.hits = v; InvalidateRect(b.h, null(), 0);
    }
}
pub unsafe fn text(dc: HDC, f: HFONT, t: &[u16], mut r: RECT, c: u32, fl: u32) { if t.is_empty() { return; } SelectObject(dc, f as _); SetTextColor(dc, c); SetBkMode(dc, TRANSPARENT as i32); DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_NOPREFIX | DT_END_ELLIPSIS | fl); }
pub unsafe fn fill(dc: HDC, r: RECT, c: u32) { SetDCBrushColor(dc, c); FillRect(dc, &r, GetStockObject(DC_BRUSH) as _); }
/// Draws an n x n picture at z x z. Shrinking averages the pixels; drawing it small directly would just drop some and look jagged.
/// `bg` is the colour already behind it, `draw` puts the picture at 0,0 in its own size.
pub unsafe fn smooth(dc: HDC, x: i32, y: i32, z: i32, n: i32, bg: u32, draw: impl FnOnce(HDC)) {
    let mem = CreateCompatibleDC(dc); let b = CreateCompatibleBitmap(dc, n, n); let o = SelectObject(mem, b as _); fill(mem, rc(0, 0, n, n), bg); draw(mem);
    SetStretchBltMode(dc, HALFTONE); SetBrushOrgEx(dc, 0, 0, null_mut()); StretchBlt(dc, x, y, z, z, mem, 0, 0, n, n, SRCCOPY); SelectObject(mem, o); DeleteObject(b as _); DeleteDC(mem);
}
unsafe fn draw_icon(dc: HDC, i: HICON, x: i32, y: i32, z: i32, bg: u32) {
    let mut f: ICONINFO = zeroed(); if GetIconInfo(i, &mut f) == 0 { return; } let mut b: BITMAP = zeroed(); GetObjectW(f.hbmMask as _, size_of::<BITMAP>() as i32, &mut b as *mut _ as _); DeleteObject(f.hbmMask as _); if !f.hbmColor.is_null() { DeleteObject(f.hbmColor as _); }
    let n = b.bmWidth; if n <= z { DrawIconEx(dc, x, y, i, z, z, 0, null_mut(), DI_NORMAL); } else { smooth(dc, x, y, z, n, bg, |m| { DrawIconEx(m, 0, 0, i, n, n, 0, null_mut(), DI_NORMAL); }); }
}
unsafe fn paint(b: &Bar, dc: HDC) {
    let s = st(); let k = colors(); let p = |v: i32| v * b.dpi / 96; let mut c: RECT = zeroed(); GetClientRect(b.h, &mut c); let mid = DT_SINGLELINE | DT_VCENTER;
    fill(dc, c, k.panel); fill(dc, rc(0, 0, c.right, 1), k.line);
    for &(r, a) in &b.hits {
        let g: &[HWND] = if let Act::Task(h) = a { mates(b, h) } else { &[] }; let on = g.contains(&s.active);
        if on || a == b.hover { let q = if on { k.sel } else { k.hot }; SetDCBrushColor(dc, q); SetDCPenColor(dc, q); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, r.left, r.top, r.right, r.bottom, p(8), p(8)); }
        let bg = if on { k.sel } else if a == b.hover { k.hot } else { k.panel };
        let ic = |i: HICON, x: i32, z: i32| draw_icon(dc, i, x, (r.top + r.bottom - z) / 2, z, bg);
        match a {
            Act::Start => { let z = p(9); let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2); for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] { let (l, t) = (x - z + i * (z + p(1)), y - z + j * (z + p(1))); fill(dc, rc(l, t, l + z - p(1), t + z - p(1)), k.accent); } }
            Act::Pin(i) => ic(s.pins[i].icon, (r.left + r.right - p(24)) / 2, p(24)),
            Act::Task(h) => if let Some(t) = s.tasks.iter().find(|t| t.h == if on { s.active } else { h }) {
                let flash = s.tasks.iter().any(|t| t.flash && g.contains(&t.h)); let title = if g.len() > 1 { cat(&[&u(&format!("({}) ", g.len())), &t.title]) } else { t.title.clone() };
                let wide = s.titles && r.right - r.left > p(60); let m = if wide { r.left + p(19) } else { (r.left + r.right) / 2 }; let z = if wide { p(20) } else { p(24) }; let i = pin_of(a).map(|i| s.pins[i].icon).filter(|i| !i.is_null()).unwrap_or(t.icon); ic(i, m - z / 2, z); if wide { text(dc, b.font, &title, rc(r.left + p(35), r.top, r.right - p(6), r.bottom), k.text, mid); }
                let w = if on { p(18) } else { p(8) }; let c = if flash { 0x3a8cff } else if on { k.accent } else { k.dim };
                // Several windows: a second, short mark next to the first.
                let more = if g.len() > 1 { p(6) } else { 0 }; let x = m - (w + more) / 2; fill(dc, rc(x, r.bottom - p(3), x + w, r.bottom - p(1)), c); if more > 0 { fill(dc, rc(x + w + p(2), r.bottom - p(3), x + w + more, r.bottom - p(1)), c); }
            },
            Act::Icon(i) => if let Some(t) = shell::icon(i) { let z = p(16); ic(t.icon, (r.left + r.right - z) / 2, z); },
            Act::Tray => text(dc, b.glyph, &[0xE70E], r, k.text, mid | DT_CENTER),
            Act::Quick => text(dc, b.glyph, &[0xE767], r, k.text, mid | DT_CENTER),
            Act::Clock => {
                let mut t = [0u16; 40]; let mut d = [0u16; 40]; GetTimeFormatEx(null(), TIME_NOSECONDS, null(), null(), t.as_mut_ptr(), 40); GetDateFormatEx(null(), DATE_SHORTDATE, null(), null(), d.as_mut_ptr(), 40, null()); let m = (r.top + r.bottom) / 2;
                text(dc, b.font, cut(&t), rc(r.left, r.top, r.right - p(8), m), k.text, DT_SINGLELINE | DT_BOTTOM | DT_RIGHT); text(dc, b.font, cut(&d), rc(r.left, m, r.right - p(8), r.bottom), k.text, DT_SINGLELINE | DT_TOP | DT_RIGHT);
            }
            _ => {}
        }
    }
}
/// Presses Win, or Win + a letter, to open the matching part of Windows.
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
unsafe fn frame(b: &Bar) -> RECT { let mut r: RECT = zeroed(); GetWindowRect(b.h, &mut r); r }
unsafe fn close_popups() -> bool { let mut any = false; for c in ["FeatherStart", "FeatherPanel"] { let w = FindWindowW(uz(c).as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_CLOSE, 0, 0); any = true; } } any }
unsafe fn start_menu() { if close_popups() { return; } if let Some(b) = under() { let r = frame(b); shell::me(&format!("--start {} {}", r.left, r.top)); } }
unsafe fn show_panel(what: &str) { if close_popups() { return; } if let Some(b) = under() { let r = frame(b); shell::me(&format!("--panel {} {} {}", what, r.right, r.top)); } }
/// Minimizes everything, or brings back what the last press minimized.
unsafe fn show_desktop() {
    let s = st(); let open: Vec<HWND> = s.tasks.iter().map(|t| t.h).filter(|&h| IsIconic(h) == 0).collect();
    if open.is_empty() { for h in core::mem::take(&mut s.mins) { if IsIconic(h) != 0 { ShowWindowAsync(h, SW_SHOWNOACTIVATE); } } } else { for &h in &open { ShowWindowAsync(h, SW_SHOWMINNOACTIVE); } s.mins = open.into_iter().rev().collect(); }
}
/// Win + arrow keys.
unsafe fn snap(k: u32) {
    let h = GetForegroundWindow(); if !st().tasks.iter().any(|t| t.h == h) { return; } let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m); let w = m.rcWork;
    match k as u16 {
        VK_UP => { ShowWindowAsync(h, SW_MAXIMIZE); }
        VK_DOWN => { ShowWindowAsync(h, if IsZoomed(h) != 0 { SW_RESTORE } else { SW_MINIMIZE }); }
        _ => { if IsZoomed(h) != 0 { ShowWindow(h, SW_RESTORE); } let (mut o, mut i): (RECT, RECT) = zeroed(); GetWindowRect(h, &mut o); if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut i as *mut _ as _, 16) < 0 { i = o; } let half = (w.right - w.left) / 2; let l = if k as u16 == VK_LEFT { w.left } else { w.left + half };
            SetWindowPos(h, null_mut(), l - (i.left - o.left), w.top - (i.top - o.top), half + (i.left - o.left) + (o.right - i.right), w.bottom - w.top + (i.top - o.top) + (o.bottom - i.bottom), SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); }
    }
}
unsafe fn hotkeys(h: HWND) { for (i, k) in [69u32, 82, 68, 77, 73, 83, 88, 65, 75].into_iter().chain([VK_UP as u32, VK_DOWN as u32, VK_LEFT as u32, VK_RIGHT as u32]).chain(49..58).enumerate() { RegisterHotKey(h, i as i32 + 1, MOD_WIN | MOD_NOREPEAT, k); } RegisterHotKey(h, 90, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, 83); }
unsafe fn hotkey(id: usize, k: u32) {
    let s = st(); if id == 90 { helper::run(s.main, "exec", &[u("snippingtool.exe"), u("/clip")]); return; }
    match k { 69 => { shell::launch(&mut cat(&[&[34], &exe(), &[34, 0]])); } 82 => { helper::run(s.main, "run", &[vec![]]); } 68 | 77 => show_desktop(), 73 => { helper::run(s.main, "open", &[u("control.exe")]); } 83 => start_menu(), 65 | 75 => show_panel("quick"), 88 => menu(Act::None), 49..=57 => { let i = (k - 49) as usize; if i < s.pins.len() { press(i); } } _ => snap(k) }
}
unsafe fn volume(by: i32) {
    windows_sys::Win32::System::Com::CoInitializeEx(null(), 2);
    if let Some((v, _)) = panel::volume() { if by == 0 { panel::toggle_mute(); } else { panel::set_volume(v + by); } }
    if let (Some((v, m)), Some(b)) = (panel::volume(), under()) { let f = frame(b); if let Some((r, _)) = b.hits.iter().find(|q| q.1 == Act::Quick) { tip::show(rc(f.left + r.left, f.top, f.left + r.right, f.bottom), &u(&if m { String::from("Muted") } else { format!("Volume {}%", v) }), null_mut(), b.dpi); tip::fade(1500); } }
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
    let s = st(); let Some(b) = s.bars.iter().filter(|b| mates(b, h).len() > 1).max_by_key(|b| b.track) else { return false }; let Some((r, _)) = b.hits.iter().find(|q| q.1 == Act::Task(h)) else { return false }; let f = frame(b);
    let v = mates(b, h).iter().filter_map(|&h| s.tasks.iter().find(|t| t.h == h)).map(|t| (t.h, t.title.clone())).collect(); tip::list(rc(f.left + r.left, f.top, f.left + r.right, f.bottom), v, b.dpi); true
}
pub unsafe fn activate(h: HWND) { if IsIconic(h) != 0 { ShowWindowAsync(h, SW_RESTORE); } SetForegroundWindow(h); }
unsafe fn show_tip() {
    let s = st(); let Some(b) = s.bars.iter().find(|b| b.track && b.hover != Act::None) else { return }; let Some((r, _)) = b.hits.iter().find(|q| q.1 == b.hover) else { return }; if let Act::Task(h) = b.hover { if choose(h) { return; } } let f = frame(b); let a = rc(f.left + r.left, f.top, f.left + r.right, f.bottom); let mut win = null_mut();
    let t = match b.hover { Act::Start => u("Start"), Act::Pin(i) => s.pins[i].name.clone(), Act::Task(h) => { win = h; s.tasks.iter().find(|t| t.h == h).map_or(vec![], |t| t.title.clone()) } Act::Icon(i) => shell::icon(i).map_or(vec![], |t| t.tip.iter().map(|&c| if c < 32 { 32 } else { c }).collect()), Act::Tray => u("Tray icons"), Act::Quick => panel::volume().map_or(u("Quick settings"), |(v, m)| u(&format!("Volume {}%{}", v, if m { ", muted" } else { "" }))), Act::Clock => { let mut d = [0u16; 80]; GetDateFormatEx(null(), DATE_LONGDATE, null(), null(), d.as_mut_ptr(), 80, null()); cut(&d).to_vec() } Act::Desktop => u("Show desktop"), Act::None => return };
    tip::show(a, &t, win, b.dpi);
}
/// Opens Feather's Start menu when the Win key is pressed on its own; every combination with it passes through untouched.
unsafe extern "system" fn keys(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    static mut ALONE: bool = false; let k = &*(l as *const KBDLLHOOKSTRUCT); let v = k.vkCode as u16;
    if n == 0 && k.flags & LLKHF_INJECTED == 0 {
        let down = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
        if v == VK_LWIN || v == VK_RWIN {
            if down { if GetAsyncKeyState(v as i32) >= 0 { ALONE = true; } }
            else if ALONE {
                // An unused key in between keeps Windows from opening its own menu.
                ALONE = false; let mut i: [INPUT; 3] = zeroed(); for (q, (k, f)) in i.iter_mut().zip([(0xE8, 0), (0xE8, KEYEVENTF_KEYUP), (v, KEYEVENTF_KEYUP)]) { q.r#type = INPUT_KEYBOARD; q.Anonymous.ki.wVk = k; q.Anonymous.ki.dwFlags = f; }
                SendInput(3, i.as_ptr(), size_of::<INPUT>() as i32); PostMessageW(st().main, WM_WIN, 0, 0); return 1;
            }
        } else if down { ALONE = false; }
    }
    CallNextHookEx(null_mut(), n, w, l)
}
unsafe fn click(a: Act) {
    let s = st(); tip::hide(); if let Act::Task(h) = a { if choose(h) { close_popups(); return; } } tip::hide_list(); if !matches!(a, Act::Start | Act::Quick | Act::Clock) { close_popups(); }
    match a {
        Act::Start => start_menu(), Act::Quick => if s.shell { show_panel("quick") } else { win(65) }, Act::Clock => if s.shell { show_panel("clock") } else { win(78) }, Act::Desktop => if s.shell { show_desktop() } else { win(68) }, Act::Tray => peek(true), Act::Icon(_) => {}
        Act::Pin(i) => launch(i),
        Act::Task(h) => { if h == s.active && IsIconic(h) == 0 { ShowWindowAsync(h, SW_MINIMIZE); } else { activate(h); } }
        Act::None => {}
    }
}
unsafe fn menu(a: Act) {
    let s = st(); tip::hide(); tip::hide_list(); if matches!(a, Act::Icon(_)) { return; } let m = CreatePopupMenu(); let mut p = zeroed(); GetCursorPos(&mut p); let mons = monitors(); let here = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST); let pin = pin_of(a);
    match a {
        Act::Task(h) if group(h).len() > 1 => { add(m, 1, "Minimize all"); add(m, 3, &format!("Close all {} windows", group(h).len())); }
        Act::Task(_) => { add(m, 1, "Minimize"); add(m, 2, "Maximize"); add(m, 3, "Close window"); }
        Act::Pin(i) => { add(m, 4, &format!("Open {}", String::from_utf16_lossy(&s.pins[i].name))); add(m, 11, "Run as administrator"); add(m, 12, "Unpin from taskbar"); }
        _ => { add(m, 5, "Task Manager"); add(m, 10, "Run..."); if !s.shell { add(m, 6, "Windows taskbar settings"); } 
            let sub = CreatePopupMenu(); add(sub, 97, "All monitors"); if s.mons.is_empty() { CheckMenuItem(sub, 97, MF_CHECKED); } add(sub, 98, "Only this monitor"); add(sub, 0, "");
            for (k, &h) in mons.iter().enumerate() { let i = monitor(h); let q = i.monitorInfo.rcMonitor; let id = 100 + k as u32; add(sub, id, &format!("Monitor {}: {} x {}{}", k + 1, q.right - q.left, q.bottom - q.top, if i.monitorInfo.dwFlags & 1 != 0 { " (main)" } else { "" })); if s.bars.iter().any(|b| b.mon == h) { CheckMenuItem(sub, id, MF_CHECKED); } }
            add(sub, 0, ""); add(sub, 99, "Every taskbar lists all windows"); if s.every { CheckMenuItem(sub, 99, MF_CHECKED); } AppendMenuW(m, MF_POPUP, sub as usize, uz("Show taskbar on").as_ptr());
            add(m, 13, "Icons only (hide window titles)"); if !s.titles { CheckMenuItem(m, 13, MF_CHECKED); } add(m, 14, "Show pinned apps"); if s.show_pins { CheckMenuItem(m, 14, MF_CHECKED); }
            add(m, 15, "One icon per program"); if s.group { CheckMenuItem(m, 15, MF_CHECKED); }
            add(m, 7, "Start with Windows"); if shellreg::bar_autostart() { CheckMenuItem(m, 7, MF_CHECKED); } add(m, 0, ""); if s.shell { add(m, 8, "Go back to Windows (start Explorer)"); } else { add(m, 9, "Replace Windows completely (stop Explorer)"); add(m, 8, "Go back to the Windows taskbar"); } }
    }
    if let (Act::Task(_), Some(i)) = (a, pin) { add(m, 0, ""); add(m, 16, &format!("Open {} again", String::from_utf16_lossy(&s.pins[i].name))); add(m, 11, "Run as administrator"); add(m, 12, "Unpin from taskbar"); }
    SetForegroundWindow(s.main); let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, p.x, p.y, s.main, null()); DestroyMenu(m); let pin = pin.filter(|&i| i < s.pins.len());
    match (id, a) {
        (16, _) => if let Some(i) = pin { launch(i); },
        (1, Act::Task(h)) => for h in group(h) { ShowWindowAsync(h, SW_MINIMIZE); },
        (2, Act::Task(h)) => { ShowWindowAsync(h, SW_MAXIMIZE); }
        (3, Act::Task(h)) => for h in group(h) { PostMessageW(h, WM_CLOSE, 0, 0); },
        (4, _) => click(a),
        (5, _) => { helper::run(s.main, "open", &[u("taskmgr.exe")]); }
        (6, _) => { helper::run(s.main, "open", &[u("ms-settings:taskbar")]); }
        (7, _) => shellreg::set_bar_autostart(!shellreg::bar_autostart(), s.shell),
        (13, _) => set_flag("titles", !s.titles),
        (15, _) => set_flag("group", !s.group),
        (14, _) => set_flag("pins", !s.show_pins),
        (97, _) => set_options(vec![], s.every),
        (98, _) => set_options(vec![cut(&monitor(here).szDevice).to_vec()], s.every),
        (99, _) => set_options(s.mons.clone(), !s.every),
        (i, _) if i >= 100 && (i as usize - 100) < mons.len() => {
            // From "all", a click picks just that monitor; after that each click adds or removes one. The last one stays.
            let n = cut(&monitor(mons[i as usize - 100]).szDevice).to_vec(); let mut v = s.mons.clone(); if let Some(k) = v.iter().position(|x| *x == n) { if v.len() > 1 { v.remove(k); } } else { v.push(n); } set_options(v, s.every);
        }
        (9, _) => if MessageBoxW(s.main, uz("This stops Windows Explorer and runs Feather's taskbar, Start menu, desktop and tray instead.\n\nOpen Explorer windows close; your other programs stay open. Windows' own Settings app, notifications and some Store apps may not work until you go back.\n\nTo go back: right-click the taskbar and choose \"Go back to Windows\". It also comes back by itself if Feather stops, and after a restart.").as_ptr(), uz("Feather").as_ptr(), MB_OKCANCEL | MB_ICONINFORMATION | MB_SETFOREGROUND) == IDOK { shell::me("--shell"); },
        (10, _) => { helper::run(s.main, "run", &[vec![]]); }
        (11, _) => if let Some(i) = pin { helper::run(s.main, "admin", &[s.pins[i].path.clone()]); }
        (12, _) => if let Some(i) = pin { let p = s.pins[i].path.clone(); let n = crate::start::APPS.len(); if p.len() > n && eqi(&p[..n], &u(crate::start::APPS)) { self::pin(&p[n..], false); } else { let (o, mut h) = saved(); h.push(p); store(o, h); load_pins(); layout(); } }
        (8, _) => { PostMessageW(s.main, WM_CLOSE, 0, 0); }
        _ => {}
    }
}
unsafe fn appbar(h: HWND) -> APPBARDATA { let mut d: APPBARDATA = zeroed(); d.cbSize = size_of::<APPBARDATA>() as u32; d.hWnd = h; d }
unsafe fn unscreens() { for b in core::mem::take(&mut st().bars) { if b.reserved { let mut d = appbar(b.h); SHAppBarMessage(ABM_REMOVE, &mut d); } DestroyWindow(b.h); DeleteObject(b.font as _); DeleteObject(b.glyph as _); } }
unsafe fn screen(m: HMONITOR) {
    let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); let (mut dx, mut dy) = (96, 96); GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); let dpi = dx as i32; let q = i.rcMonitor;
    // The hidden Windows taskbar normally keeps its strip of screen reserved; use exactly that. Otherwise reserve our own.
    let gap = q.bottom - i.rcWork.bottom; let alone = st().shell; let own = alone || gap < 20 * dpi / 96; let hgt = if own { 48 * dpi / 96 } else { gap };
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, uz("FeatherBarView").as_ptr(), null(), WS_POPUP, q.left, q.bottom - hgt, q.right - q.left, hgt, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return; }
    if alone { shell::work_area(&rc(q.left, q.top, q.right, q.bottom - hgt)); }
    else if own { let mut d = appbar(h); if SHAppBarMessage(ABM_NEW, &mut d) != 0 { d.uEdge = ABE_BOTTOM; d.rc = rc(q.left, q.bottom - hgt, q.right, q.bottom); SHAppBarMessage(ABM_SETPOS, &mut d); } }
    let mk = |n: i32, f: &str| CreateFontW(-n * dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(f).as_ptr());
    let glyph = mk(14, glyphs());
    st().bars.push(Bar { h, mon: m, dpi, font: mk(12, "Segoe UI"), glyph, hits: vec![], groups: vec![], hover: Act::None, track: false, reserved: own && !alone });
}
/// One bar per monitor, the main one first.
unsafe fn screens() {
    let s = st(); let all = monitors(); let mut some = false;
    for &m in &all { let i = monitor(m); if s.mons.is_empty() || s.mons.iter().any(|n| n == cut(&i.szDevice)) { some = true; screen(m); } else if s.shell { shell::work_area(&i.monitorInfo.rcMonitor); } }
    // The chosen monitor is not connected right now: use the main one meanwhile.
    if !some { if let Some(&m) = all.iter().find(|&&m| monitor(m).monitorInfo.dwFlags & 1 != 0) { screen(m); } }
    st().bars.sort_by_key(|b| { let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(b.mon, &mut m); m.dwFlags & 1 == 0 }); }
unsafe fn clock() { let mut t = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); SetTimer(st().main, T_CLOCK, (60 - t.wSecond.min(59) as u32) * 1000 + 50, None); for b in &st().bars { InvalidateRect(b.h, null(), 0); } }

unsafe extern "system" fn view(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(b) = (if ST.is_null() { None } else { st().bars.iter_mut().find(|b| b.h == h) }) else { return DefWindowProcW(h, m, w, l) };
    let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); let hit = |b: &Bar| b.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map_or(Act::None, |q| q.1);
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c);
            let mem = CreateCompatibleDC(dc); let bm = CreateCompatibleBitmap(dc, c.right, c.bottom); let o = SelectObject(mem, bm as _); paint(b, mem); BitBlt(dc, 0, 0, c.right, c.bottom, mem, 0, 0, SRCCOPY); SelectObject(mem, o); DeleteObject(bm as _); DeleteDC(mem); EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => { let n = hit(b); if n != b.hover { b.hover = n; InvalidateRect(h, null(), 0); tip::hide(); SetTimer(st().main, T_TIP, 450, None); } if let Act::Icon(i) = n { shell::mouse(i, m); } if !b.track { b.track = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } }
        WM_MOUSELEAVE => { b.track = false; b.hover = Act::None; InvalidateRect(h, null(), 0); tip::hide(); }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONDBLCLK if matches!(hit(b), Act::Icon(_)) => if let Act::Icon(i) = hit(b) { close_popups(); shell::mouse(i, m); },
        WM_MOUSEWHEEL => if b.hover == Act::Quick { volume(if (w >> 16) as i16 > 0 { 2 } else { -2 }); },
        WM_LBUTTONUP | WM_RBUTTONUP if matches!(hit(b), Act::Icon(_)) => if let Act::Icon(i) = hit(b) { tip::hide(); shell::mouse(i, m); },
        WM_LBUTTONUP => { let a = hit(b); match pin_of(a) { Some(i) if w & 4 != 0 => { tip::hide(); tip::hide_list(); launch(i); } _ => click(a) } } // 4: Shift is down
        WM_RBUTTONUP => { let a = hit(b); menu(a); }
        WM_MBUTTONUP => if let Act::Task(t) = hit(b) { if choose(t) { return 0; } PostMessageW(t, WM_CLOSE, 0, 0); },
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if ST.is_null() || st().main.is_null() { return DefWindowProcW(h, m, w, l); } let s = st();
    match m {
        WM_TIMER => { KillTimer(h, w); match w { T_LIST => refresh(), T_TIP => show_tip(), T_CLOCK => { clock(); if s.shell { shell::intruder(h); } if s.shell && FindWindowW(uz("FeatherDesktop").as_ptr(), null()).is_null() { shell::me("--desktop"); } } T_SCREENS => { unscreens(); screens(); if !s.peek && !s.shell { windows_bars(false); } if s.shell { if let Some(b) = s.bars.first() { let r = frame(b); SetWindowPos(s.tray, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); } } refresh(); } _ => {} } }
        WM_DISPLAYCHANGE => { SetTimer(h, T_SCREENS, 700, None); }
        WM_TIMECHANGE => clock(),
        WM_SETTINGCHANGE => { let d = theme::system_dark(); if d != s.dark { s.dark = d; layout(); } }
        WM_CLOSE | WM_ENDSESSION => { windows_bars(true); if m == WM_CLOSE { close_popups(); if s.shell { DestroyWindow(s.tray); } unscreens(); DestroyWindow(h); } }
        WM_DESTROY => PostQuitMessage(0),
        WM_ICONS => layout(),
        // Take back what that Explorer changed: tray icons, desktop, work area, minimized windows.
        shell::WM_ALONE => if w != 0 { SendNotifyMessageW(HWND_BROADCAST, s.created, 0, 0); shell::metrics(); SetTimer(h, T_SCREENS, 300, None); },
         WM_WIN => start_menu(), WM_PINS => { load_pins(); layout(); } WM_HOTKEY => hotkey(w, (l >> 16) as u32 & 0xffff),
        WM_TOAST => { let t = *Box::from_raw(l as *mut Toast); if let Some(b) = s.bars.first() { let r = frame(b); tip::toast(t, r.right, r.top, b.dpi); } }
        // Volume keys: Explorer normally acts on these.
        _ if m == s.hook && w == 12 && s.shell => match (l >> 16) & 0xfff { 8 => { volume(0); return 1; } 9 => { volume(-2); return 1; } 10 => { volume(2); return 1; } _ => {} },
        _ if m == s.created && s.shell => {}
        _ if m == s.created => { if !s.peek { windows_bars(false); } SetTimer(h, T_SCREENS, 1500, None); }
        _ if m == s.hook => { if w == 0x8006 { let a = s.active; if let Some(t) = s.tasks.iter_mut().find(|t| t.h == l as HWND) { t.flash = t.h != a; } } SetTimer(h, T_LIST, 40, None); }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
/// Windows shows its taskbar again now and then (opening Start, for one); hide it unless it was asked for.
unsafe extern "system" fn event(_: HWINEVENTHOOK, e: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != 0 || child != 0 || h.is_null() { return; } let s = st();
    if e == EVENT_SYSTEM_FOREGROUND { if s.peek && listed(h) { peek(false); } SetTimer(s.main, T_LIST, 40, None); } 
    else if e == EVENT_OBJECT_SHOW { if is_tray(h) { if s.shell { shell::intruder(s.main); } if !s.peek && !s.shell && covered(h) { ShowWindowAsync(h, SW_HIDE); } } else if listed(h) { SetTimer(s.main, T_LIST, 40, None); } }
    else if s.tasks.iter().any(|t| t.h == h) { SetTimer(s.main, T_LIST, 40, None); }
}
pub unsafe fn run(alone: bool) {
    let cls = uz("FeatherBar"); if !FindWindowW(cls.as_ptr(), null()).is_null() { return; }
    let cur = LoadCursorW(null_mut(), IDC_ARROW);
    for (n, p) in [("FeatherBar", proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), ("FeatherBarView", view)] { let c = uz(n); let mut wc: WNDCLASSW = zeroed(); wc.style = CS_DBLCLKS; wc.lpfnWndProc = Some(p); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = cur; RegisterClassW(&wc); }
    no_typing(); shell::me(&format!("--guard {}", GetCurrentProcessId())); let alone = alone && (shell::take_over() || FindWindowW(uz("Shell_TrayWnd").as_ptr(), null()).is_null());
    let dark = theme::system_dark(); if dark { theme::dark_menus(); }
    ST = Box::into_raw(Box::new(St { main: null_mut(), bars: vec![], tasks: vec![], pins: vec![], dark, active: null_mut(), peek: false, hook: RegisterWindowMessageW(uz("SHELLHOOK").as_ptr()), created: RegisterWindowMessageW(uz("TaskbarCreated").as_ptr()), shell: alone, tray: null_mut(), mins: vec![], mons: vec![], every: false, titles: false, show_pins: true, group: true })); options();
    let h = CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), cls.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return; }
    st().main = h; load_pins(); screens();
    // Never hide the real taskbar unless ours is there to take its place.
    if st().bars.is_empty() { return; }
    if alone { shell::metrics(); let r = frame(&st().bars[0]); st().tray = shell::host(h, &r); hotkeys(h); shell::me("--desktop"); } else { windows_bars(false); }
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), GetModuleHandleW(null()), 0); shell::me("--index");
    RegisterShellHookWindow(h); for (e, to) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE)] { SetWinEventHook(e, to, null_mut(), Some(event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS); }
    clock(); refresh(); let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
