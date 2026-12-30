//! Tiling window manager: a hidden window, a tray icon, global hotkeys and system events. No polling.
//! Tiling starts switched off, so running this never rearranges anything until it is asked to.
use crate::{cmd, helper::add, ini, rt::*, shellreg, theme};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64, Threading::*}, UI::{Accessibility::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

struct Win { h: HWND, ws: usize, float: bool, orig: RECT, tiled: bool }
struct Wm { h: HWND, wins: Vec<Win>, ws: usize, last: [HWND; 10], layout: [u8; 10], ratio: [i32; 10], tiling: bool, gap: i32, modk: u32, settle: u64, lit: HWND, failed: usize, tbmsg: u32 }
static mut ST: *mut Wm = null_mut();
fn st() -> &'static mut Wm { unsafe { &mut *ST } }
const WM_TRAY: u32 = WM_APP + 1;
const LAYOUTS: [&str; 4] = ["main + stack", "columns", "spiral", "full screen"];
const T_TILE: i32 = 20; const T_NEXT: i32 = 21; const T_PREV: i32 = 22; const T_MNEXT: i32 = 23; const T_MPREV: i32 = 24; const T_MAIN: i32 = 25; const T_GROW: i32 = 26; const T_SHRINK: i32 = 27; const T_LAYOUT: i32 = 28; const T_FLOAT: i32 = 29; const T_CLOSE: i32 = 30; const T_FILES: i32 = 31;
/// The window shortcuts act on. Hidden test desktops have no foreground window, so tests use the topmost one.
unsafe fn fg() -> HWND { if cfg!(feature = "hidden-desktop-tests") { let mut h = GetTopWindow(null_mut()); while !h.is_null() && !manageable(h) { h = GetWindow(h, GW_HWNDNEXT); } h } else { GetForegroundWindow() } }
fn prop() -> W { uz("FeatherWorkspace") }

unsafe fn cloaked(h: HWND) -> bool { let mut c = 0u32; DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut c as *mut _ as _, 4); c != 0 }
unsafe fn class(h: HWND) -> W { let mut b = [0u16; 80]; let n = GetClassNameW(h, b.as_mut_ptr(), 80); b[..n as usize].to_vec() }
/// Normal application windows only: no tool windows, dialogs, shell surfaces or untitled helpers.
unsafe fn manageable(h: HWND) -> bool {
    if IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() || GetWindowTextLengthW(h) == 0 || cloaked(h) { return false; }
    let (s, e) = (GetWindowLongW(h, GWL_STYLE) as u32, GetWindowLongW(h, GWL_EXSTYLE) as u32);
    if e & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 || s & WS_CHILD != 0 || s & (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME) == 0 { return false; }
    let c = class(h); !["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].iter().any(|x| u(x) == c)
}
unsafe extern "system" fn each_window(h: HWND, _: LPARAM) -> i32 {
    if manageable(h) && !st().wins.iter().any(|w| w.h == h) {
        let mut r = zeroed(); GetWindowRect(h, &mut r); let fixed = GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME == 0;
        st().wins.push(Win { h, ws: st().ws, float: fixed, orig: r, tiled: false });
    } 1
}
unsafe fn sync() {
    let s = st(); let settled = GetTickCount64() > s.settle; let (cur, p) = (s.ws, prop());
    s.wins.retain_mut(|w| {
        if IsWindow(w.h) == 0 { return false; }
        let vis = IsWindowVisible(w.h) != 0;
        if w.ws == cur {
            if vis { RemovePropW(w.h, p.as_ptr()); return true; }
            // Hidden by us but slow to come back: ask again. Hidden by the app itself: forget it.
            if !GetPropW(w.h, p.as_ptr()).is_null() { if settled { ShowWindowAsync(w.h, SW_SHOWNA); } return true; }
            return false;
        }
        // An app that shows itself from another workspace comes to this one.
        if vis && settled { w.ws = cur; RemovePropW(w.h, p.as_ptr()); }
        true
    });
    EnumWindows(Some(each_window), 0);
}
unsafe fn place(w: &mut Win, r: RECT) -> bool {
    // Windows have invisible resize borders; grow the target by them so the visible edges line up.
    let (mut o, mut v): (RECT, RECT) = zeroed(); GetWindowRect(w.h, &mut o);
    if DwmGetWindowAttribute(w.h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut v as *mut _ as _, 16) < 0 || v.right <= v.left { v = o; }
    let t = RECT { left: r.left - (v.left - o.left), top: r.top - (v.top - o.top), right: r.right + (o.right - v.right), bottom: r.bottom + (o.bottom - v.bottom) };
    if !w.tiled { w.orig = o; w.tiled = true; }
    if (t.left, t.top, t.right, t.bottom) == (o.left, o.top, o.right, o.bottom) { return true; }
    SetWindowPos(w.h, null_mut(), t.left, t.top, t.right - t.left, t.bottom - t.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS) != 0
}
/// Where window `i` of `n` goes inside area `a`.
fn slot(layout: u8, i: i32, n: i32, a: RECT, g: i32, ratio: i32) -> RECT {
    let (w, h) = (a.right - a.left, a.bottom - a.top);
    if n == 1 || layout == 3 { return a; }
    match layout {
        1 => RECT { left: a.left + (w + g) * i / n, right: a.left + (w + g) * (i + 1) / n - g, ..a },
        2 => {
            let mut r = a;
            for k in 0..=i {
                if k == n - 1 { break; }
                let wide = r.right - r.left >= r.bottom - r.top; let pc = if k == 0 { ratio } else { 50 };
                let cut = if wide { r.left + (r.right - r.left - g) * pc / 100 } else { r.top + (r.bottom - r.top - g) * pc / 100 };
                match (k == i, wide) { (true, true) => r.right = cut, (true, false) => r.bottom = cut, (false, true) => r.left = cut + g, (false, false) => r.top = cut + g }
            } r
        }
        _ => { let m = a.left + (w - g) * ratio / 100; if i == 0 { RECT { right: m, ..a } } else { let k = n - 1; RECT { left: m + g, top: a.top + (h + g) * (i - 1) / k, bottom: a.top + (h + g) * i / k - g, ..a } } }
    }
}
unsafe fn arrange() {
    let s = st(); if !s.tiling { return; } let (cur, g) = (s.ws, s.gap); let mut mons: Vec<(HMONITOR, Vec<usize>)> = vec![];
    for (i, w) in s.wins.iter().enumerate() {
        if w.ws != cur || w.float || IsWindowVisible(w.h) == 0 || IsIconic(w.h) != 0 || IsZoomed(w.h) != 0 || cloaked(w.h) || IsHungAppWindow(w.h) != 0 { continue; }
        let m = MonitorFromWindow(w.h, MONITOR_DEFAULTTONEAREST); match mons.iter_mut().find(|x| x.0 == m) { Some(x) => x.1.push(i), None => mons.push((m, vec![i])) }
    }
    let mut again = false;
    for (m, v) in mons {
        let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut mi); let a = mi.rcWork; let a = RECT { left: a.left + g, top: a.top + g, right: a.right - g, bottom: a.bottom - g };
        // Windows running as administrator can't be moved by a normal program; leave them floating.
        for (k, &i) in v.iter().enumerate() { if !place(&mut s.wins[i], slot(s.layout[cur], k as i32, v.len() as i32, a, g, s.ratio[cur])) { s.wins[i].float = true; again = true; } }
    }
    if again { arrange(); }
}
unsafe fn light() {
    let s = st(); let f = fg(); let on = s.tiling && s.wins.iter().any(|w| w.h == f && w.ws == s.ws); if f == s.lit && on { return; }
    if !s.lit.is_null() { let c = DWMWA_COLOR_DEFAULT; DwmSetWindowAttribute(s.lit, DWMWA_BORDER_COLOR as u32, &c as *const _ as _, 4); s.lit = null_mut(); }
    if on { let c = 0x00ff_c24cu32; DwmSetWindowAttribute(f, DWMWA_BORDER_COLOR as u32, &c as *const _ as _, 4); s.lit = f; }
}
unsafe fn update() { sync(); arrange(); light(); }

unsafe fn hide(w: &Win) { SetPropW(w.h, prop().as_ptr(), w.ws as _); ShowWindowAsync(w.h, SW_HIDE); }
unsafe fn switch(to: usize) {
    sync(); let s = st(); if to == s.ws { return; }
    s.last[s.ws] = fg(); s.settle = GetTickCount64() + 1500; let from = s.ws; s.ws = to;
    for w in &s.wins { if w.ws == to { ShowWindowAsync(w.h, SW_SHOWNA); } }
    for w in &s.wins { if w.ws == from && IsWindowVisible(w.h) != 0 { hide(w); } }
    let f = s.last[to]; let f = if s.wins.iter().any(|w| w.h == f && w.ws == to) { f } else { s.wins.iter().find(|w| w.ws == to).map_or(null_mut(), |w| w.h) };
    if !f.is_null() { SetForegroundWindow(f); }
    tray(NIM_MODIFY); SetTimer(s.h, 1, 120, None);
}
unsafe fn send_to(ws: usize) {
    sync(); let s = st(); let f = fg(); if ws == s.ws { return; } s.settle = GetTickCount64() + 1500;
    if let Some(w) = s.wins.iter_mut().find(|w| w.h == f) { w.ws = ws; hide(w); } SetTimer(s.h, 1, 60, None);
}
unsafe fn set_tiling(on: bool) {
    let s = st(); s.tiling = on; sync();
    if on { for w in &s.wins { if w.ws == s.ws && !w.float && IsZoomed(w.h) != 0 { ShowWindowAsync(w.h, SW_SHOWNOACTIVATE); } } SetTimer(s.h, 1, 150, None); }
    else { restore(); }
    light(); tray(NIM_MODIFY); save();
}
/// Puts tiled windows back where they were.
unsafe fn restore() { for w in &mut st().wins { if w.tiled { w.tiled = false; let r = w.orig; SetWindowPos(w.h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); } } }
unsafe fn step(d: i32, carry: bool) {
    sync(); let s = st(); let v: Vec<usize> = (0..s.wins.len()).filter(|&i| s.wins[i].ws == s.ws && IsIconic(s.wins[i].h) == 0 && !(carry && s.wins[i].float)).collect(); if v.is_empty() { return; }
    let f = fg(); let at = v.iter().position(|&i| s.wins[i].h == f); let n = v.len() as i32;
    let to = v[at.map_or(0, |a| (a as i32 + d).rem_euclid(n)) as usize];
    if carry { if let Some(a) = at { s.wins.swap(v[a], to); arrange(); } } else { SetForegroundWindow(s.wins[to].h); }
}
unsafe fn act(id: i32) {
    let s = st(); let f = fg();
    match id {
        1..=9 => switch(id as usize), 11..=19 => send_to(id as usize - 10),
        T_TILE => set_tiling(!s.tiling), T_NEXT => step(1, false), T_PREV => step(-1, false), T_MNEXT => step(1, true), T_MPREV => step(-1, true),
        T_MAIN => { sync(); let a = s.wins.iter().position(|w| w.h == f); let b = s.wins.iter().position(|w| w.ws == s.ws && !w.float); if let (Some(a), Some(b)) = (a, b) { s.wins.swap(a, b); arrange(); } }
        T_GROW | T_SHRINK => { let r = &mut s.ratio[s.ws]; *r = (*r + if id == T_GROW { 5 } else { -5 }).clamp(15, 85); arrange(); }
        T_LAYOUT => { s.layout[s.ws] = (s.layout[s.ws] + 1) % 4; arrange(); tray(NIM_MODIFY); }
        T_FLOAT => { sync(); if let Some(w) = s.wins.iter_mut().find(|w| w.h == f) { w.float = !w.float; if w.float && w.tiled { w.tiled = false; let r = w.orig; SetWindowPos(f, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_ASYNCWINDOWPOS); } } arrange(); }
        T_CLOSE => if s.wins.iter().any(|w| w.h == f) { PostMessageW(f, WM_CLOSE, 0, 0); },
        T_FILES => { let mut l = cat(&[&[34], &exe(), &[34, 0]]); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed(); if CreateProcessW(null(), l.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi) != 0 { AllowSetForegroundWindow(pi.dwProcessId); CloseHandle(pi.hThread); CloseHandle(pi.hProcess); } }
        _ => {}
    }
}
const KEYS: &str = "+T\ttiling on / off\n+S\tnext layout\n+J, K\tfocus next, previous window\n+M\tmake this the main window\n+L, H\tgrow, shrink the main area\n+1 ... 9\tgo to workspace\n\nWith Shift as well:\n+1 ... 9\tsend window to workspace\n+J, K\tmove window in the order\n+Space\tfloat / tile this window\n+Q\tclose window\n+E\topen Feather\n\nDrag a tiled window onto another to swap them.\nSettings: %APPDATA%\\Feather\\wm.ini (mod = alt, winalt or ctrlalt; gap = pixels)";
unsafe fn hotkeys() {
    let s = st(); let m = s.modk; let mut reg = |id: i32, m: u32, k: u32| if RegisterHotKey(s.h, id, m, k) == 0 { s.failed += 1; };
    for i in 1..=9 { reg(i, m, 48 + i as u32); reg(10 + i, m | MOD_SHIFT, 48 + i as u32); }
    for (id, sh, k) in [(T_TILE, 0, 84), (T_NEXT, 0, 74), (T_PREV, 0, 75), (T_MNEXT, 1, 74), (T_MPREV, 1, 75), (T_MAIN, 0, 77), (T_GROW, 0, 76), (T_SHRINK, 0, 72), (T_LAYOUT, 0, 83), (T_FLOAT, 1, 32), (T_CLOSE, 1, 81), (T_FILES, 1, 69)] { reg(id, m | if sh == 1 { MOD_SHIFT } else { 0 }, k); }
}
unsafe fn tray(op: u32) {
    let s = st(); let mut n: NOTIFYICONDATAW = zeroed(); n.cbSize = size_of::<NOTIFYICONDATAW>() as u32; n.hWnd = s.h; n.uID = 1; n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; n.uCallbackMessage = WM_TRAY; n.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as _);
    let t = u(&format!("Feather: workspace {}, {}", s.ws, if s.tiling { LAYOUTS[s.layout[s.ws] as usize] } else { "tiling off" })); n.szTip[..t.len()].copy_from_slice(&t); Shell_NotifyIconW(op, &n);
}
fn save() { let s = st(); ini::save("wm.ini", &[("mod", u(match s.modk { MOD_ALT => "alt", 9 => "winalt", _ => "ctrlalt" })), ("gap", u(&format!("{}", s.gap))), ("tiling", u(if s.tiling { "1" } else { "0" }))]); }
unsafe fn tray_menu() {
    let s = st(); let m = CreatePopupMenu(); add(m, 20, "Tile windows"); add(m, 28, &format!("Next layout (now: {})", LAYOUTS[s.layout[s.ws] as usize])); add(m, 0, ""); for i in 1..=9usize { let c = s.wins.iter().filter(|w| w.ws == i).count(); if c > 0 || i <= 4 { add(m, i as u32, &if c > 0 { format!("Workspace {} ({} open)", i, c) } else { format!("Workspace {}", i) }); } }
    add(m, 0, ""); add(m, 31, "Open Feather"); add(m, cmd::KEYS, "Keyboard shortcuts"); add(m, cmd::DEFAULT, "Start with Windows"); add(m, cmd::CLOSETAB, "Exit");
    if s.tiling { CheckMenuItem(m, 20, MF_CHECKED); } CheckMenuItem(m, s.ws as u32, MF_CHECKED); if shellreg::autostart() { CheckMenuItem(m, cmd::DEFAULT, MF_CHECKED); }
    let mut p = zeroed(); GetCursorPos(&mut p); SetForegroundWindow(s.h); let id = TrackPopupMenuEx(m, TPM_RETURNCMD, p.x, p.y, s.h, null()) as u32; DestroyMenu(m);
    match id { 0 => {} cmd::KEYS => { let mut t = String::from(KEYS); t = t.replace('+', match s.modk { MOD_ALT => "Alt+", 9 => "Win+Alt+", _ => "Ctrl+Alt+" }); if s.failed > 0 { t += &format!("\n\n{} shortcut(s) are taken by another program.", s.failed); } MessageBoxW(null_mut(), uz(&t).as_ptr(), uz("Feather window manager").as_ptr(), MB_SETFOREGROUND); } cmd::DEFAULT => shellreg::set_autostart(!shellreg::autostart()), cmd::CLOSETAB => { PostMessageW(s.h, WM_CLOSE, 0, 0); } _ => act(id as i32) }
}
/// Shows every window hidden by a workspace, including ones left behind by a crash.
unsafe fn rescue() { unsafe extern "system" fn f(h: HWND, _: LPARAM) -> i32 { let p = prop(); if !GetPropW(h, p.as_ptr()).is_null() { RemovePropW(h, p.as_ptr()); ShowWindowAsync(h, SW_SHOWNA); } 1 } EnumWindows(Some(f), 0); }

unsafe extern "system" fn event(_: HWINEVENTHOOK, e: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if h.is_null() || obj != 0 || child != 0 { return; } let s = st();
    if e == EVENT_SYSTEM_FOREGROUND { light(); }
    else if e == EVENT_SYSTEM_MOVESIZEEND {
        let mut p = zeroed(); GetCursorPos(&mut p);
        if s.tiling { let over = s.wins.iter().position(|w| { let mut r: RECT = zeroed(); GetWindowRect(w.h, &mut r); w.h != h && w.ws == s.ws && !w.float && IsIconic(w.h) == 0 && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }); if let (Some(o), Some(m)) = (over, s.wins.iter().position(|w| w.h == h && !w.float)) { s.wins.swap(o, m); } }
    } else if GetAncestor(h, GA_ROOT) != h && e != EVENT_OBJECT_DESTROY { return; }
    else if e == EVENT_OBJECT_DESTROY && !s.wins.iter().any(|w| w.h == h) { return; }
    SetTimer(s.h, 1, 60, None);
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if ST.is_null() || st().h.is_null() { return DefWindowProcW(h, m, w, l); }
    match m {
        WM_HOTKEY => act(w as i32), WM_TIMER => { KillTimer(h, 1); update(); } WM_DISPLAYCHANGE => { SetTimer(h, 1, 500, None); }
        WM_TRAY => match l as u32 { WM_RBUTTONUP | WM_LBUTTONUP => tray_menu(), _ => {} },
        WM_CLOSE | WM_ENDSESSION => { save(); restore(); st().tiling = false; light(); rescue(); tray(NIM_DELETE); if m == WM_CLOSE { DestroyWindow(h); } }
        WM_DESTROY => PostQuitMessage(0),
        _ => { if m == st().tbmsg { tray(NIM_ADD); } return DefWindowProcW(h, m, w, l); }
    } 0
}
pub unsafe fn stop() { let w = FindWindowW(uz("FeatherWM").as_ptr(), null()); if w.is_null() { rescue(); } else { PostMessageW(w, WM_CLOSE, 0, 0); } }
pub unsafe fn run() {
    let cls = uz("FeatherWM"); if !FindWindowW(cls.as_ptr(), null()).is_null() { return; } rescue();
    let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.lpszClassName = cls.as_ptr(); RegisterClassW(&wc); if theme::system_dark() { theme::dark_menus(); }
    let c = ini::load("wm.ini"); let g = |k: &str| c.iter().find(|x| x.0 == k).map(|x| x.1.clone()).unwrap_or_default(); let gap = if g("gap").is_empty() { 8 } else { num(&g("gap")).clamp(0, 100) as i32 };
    let modk = if is(&g("mod"), "winalt") { MOD_WIN | MOD_ALT } else if is(&g("mod"), "ctrlalt") { MOD_CONTROL | MOD_ALT } else { MOD_ALT };
    ST = Box::into_raw(Box::new(Wm { h: null_mut(), wins: vec![], ws: 1, last: [null_mut(); 10], layout: [0; 10], ratio: [55; 10], tiling: false, gap, modk, settle: 0, lit: null_mut(), failed: 0, tbmsg: RegisterWindowMessageW(uz("TaskbarCreated").as_ptr()) }));
    st().h = CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), cls.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null());
    hotkeys(); tray(NIM_ADD);
    for (a, b) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE), (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED)] { SetWinEventHook(a, b, null_mut(), Some(event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS); }
    if num(&g("tiling")) == 1 { set_tiling(true); } else { save(); sync(); }
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
