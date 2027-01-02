//! Sticky notes: small windows on the desktop that hold some text. One process has them all and ends with the last one.
use crate::{helper::add, ini, rt::*, theme};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*}, System::LibraryLoader::GetModuleHandleW, UI::{Controls::EM_SETSEL, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

const FILE: &str = "stick.ini";
const WM_NEW: u32 = WM_APP + 1;
/// Paper and ink, and what the menu calls them.
const PAPER: [(u32, u32, &str); 6] = [(0xfff2ab, 0x332f1a, "Yellow"), (0xcbf1c4, 0x1d3319, "Green"), (0xcde9ff, 0x152c3d, "Blue"), (0xffccd9, 0x3d1520, "Pink"), (0xe7d5ff, 0x2a1840, "Purple"), (0x33363d, 0xe8eaf0, "Dark")];
struct Note { h: HWND, e: HWND, paper: usize, top: bool, brush: HBRUSH }
static mut ALL: Vec<Note> = vec![];
static mut FONT: HFONT = null_mut();
fn bgr(c: u32) -> u32 { c >> 16 & 255 | c & 0xff00 | (c & 255) << 16 }
fn darker(c: u32) -> u32 { let f = |s: u32| (c >> s & 255) * 92 / 100; f(16) << 16 | f(8) << 8 | f(0) }
unsafe fn all() -> &'static mut Vec<Note> { &mut *(&raw mut ALL) }
unsafe fn px(h: HWND, v: i32) -> i32 { v * GetDpiForWindow(h).max(96) as i32 / 96 }
unsafe fn words(e: HWND) -> W { let n = GetWindowTextLengthW(e).max(0) as usize; let mut b = vec![0u16; n + 1]; let n = GetWindowTextW(e, b.as_mut_ptr(), b.len() as i32).max(0) as usize; b.truncate(n); b }
/// A line of the file: place, paper, on top, text. A line end inside the text is kept as the sign Unicode has for it.
unsafe fn save() {
    let v: Vec<(&str, W)> = all().iter().map(|n| { let mut r = zeroed(); GetWindowRect(n.h, &mut r); let t: W = words(n.e).into_iter().filter(|&c| c != 13).map(|c| if c == 10 { 0x2028 } else { c }).collect(); ("n", cat(&[&u(&format!("{},{},{},{},{},{}|", r.left, r.top, r.right - r.left, r.bottom - r.top, n.paper, n.top as u8)), &t])) }).collect(); ini::save(FILE, &v);
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_NEW { make(None); return 0; } let Some(i) = all().iter().position(|n| n.h == h) else { return DefWindowProcW(h, m, w, l) }; let n = &mut all()[i]; let bar = px(h, 30);
    match m {
        WM_ERASEBKGND => { let mut r = zeroed(); GetClientRect(h, &mut r); FillRect(w as HDC, &r, n.brush); return 1; }
        WM_PAINT => {
            let mut p: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut p); let mut r = zeroed(); GetClientRect(h, &mut r); let (paper, ink, _) = PAPER[n.paper]; SetDCBrushColor(dc, bgr(darker(paper))); FillRect(dc, &RECT { bottom: bar, ..r }, GetStockObject(DC_BRUSH) as _);
            let o = SelectObject(dc, crate::glass::font(px(h, 11), 0) as _); SetBkMode(dc, TRANSPARENT as i32); SetTextColor(dc, bgr(ink));
            for (k, g) in [(0, 0xE710u16), (1, 0xE712), (2, 0xE711)] { let x = if k == 0 { 0 } else { r.right - bar * (3 - k) }; let mut q = RECT { left: x, top: 0, right: x + bar, bottom: bar }; DrawTextW(dc, &g, 1, &mut q, DT_CENTER | DT_VCENTER | DT_SINGLELINE); } if n.top { let mut q = RECT { left: bar, top: 0, right: bar * 2, bottom: bar }; DrawTextW(dc, &0xE718, 1, &mut q, DT_CENTER | DT_VCENTER | DT_SINGLELINE); } SelectObject(dc, o); EndPaint(h, &p);
        }
        WM_CTLCOLOREDIT => { let (paper, ink, _) = PAPER[n.paper]; SetTextColor(w as _, bgr(ink)); SetBkColor(w as _, bgr(paper)); return n.brush as _; }
        WM_SIZE => { let e = px(h, 10); MoveWindow(n.e, e, bar + px(h, 6), (l as i16 as i32 - 2 * e).max(0), ((l >> 16) as i16 as i32 - bar - px(h, 16)).max(0), 1); InvalidateRect(h, null(), 1); SetTimer(h, 1, 600, None); }
        WM_MOVE => { SetTimer(h, 1, 600, None); }
        WM_COMMAND if (w >> 16) as u32 == EN_CHANGE => { SetTimer(h, 1, 800, None); }
        WM_SETFOCUS => { SetFocus(n.e); }
        WM_TIMER => { KillTimer(h, w); if w == 2 { calm(); } else { save(); SetTimer(h, 2, 8000, None); } }
        WM_GETMINMAXINFO => { let i = &mut *(l as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: px(h, 150), y: px(h, 90) }; }
        // The frame is ours: edges change the size, the strip at the top moves it.
        WM_NCCALCSIZE if w != 0 => return 0,
        WM_NCHITTEST => { let mut r = zeroed(); GetWindowRect(h, &mut r); let (x, y) = (l as i16 as i32 - r.left, (l >> 16) as i16 as i32 - r.top); let (w, t, e) = (r.right - r.left, r.bottom - r.top, px(h, 6)); let (a, b) = (x < e, x >= w - e); if y >= t - e * 2 && x >= w - e * 2 { return HTBOTTOMRIGHT as isize; } if y >= t - e { return if a { HTBOTTOMLEFT } else { HTBOTTOM } as isize; } if a { return HTLEFT as isize; } if b { return HTRIGHT as isize; } return if y < bar && x >= bar && x < w - bar * 2 { HTCAPTION } else { HTCLIENT } as isize; }
        WM_LBUTTONUP => { let mut r = zeroed(); GetClientRect(h, &mut r); let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); if y >= bar { return 0; } if x < bar { make(None); } else if x >= r.right - bar { SendMessageW(h, WM_CLOSE, 0, 0); } else if x >= r.right - bar * 2 { menu(i); } }
        WM_NCRBUTTONUP => menu(i),
        // From the installer: the notes stay as they are and come back.
        WM_CLOSE if w == 1 => { save(); windows_sys::Win32::System::Threading::ExitProcess(0); }
        WM_CLOSE => { if words(n.e).iter().any(|&c| c > 32) && !(cfg!(feature = "hidden-desktop-tests") || MessageBoxW(h, uz("Throw this note away?").as_ptr(), uz("Sticky note").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2) == IDOK) { return 0; } DestroyWindow(h); }
        WM_DESTROY => { if let Some(i) = all().iter().position(|n| n.h == h) { let n = all().remove(i); DeleteObject(n.brush as _); } save(); if all().is_empty() { PostQuitMessage(0); } }
        WM_ENDSESSION => save(),
        _ => return DefWindowProcW(h, m, w, l),
    } 0
}
unsafe fn menu(i: usize) {
    let n = &mut all()[i]; let m = CreatePopupMenu(); for (k, p) in PAPER.iter().enumerate() { add(m, 10 + k as u32, p.2); } CheckMenuItem(m, 10 + n.paper as u32, MF_CHECKED); add(m, 0, ""); add(m, 1, "Keep on top"); if n.top { CheckMenuItem(m, 1, MF_CHECKED); } add(m, 2, "Copy the text"); add(m, 3, "New note"); add(m, 0, ""); add(m, 4, "Hide all notes until they are opened again");
    let h = n.h; let mut p = zeroed(); GetCursorPos(&mut p); let id = TrackPopupMenuEx(m, TPM_RETURNCMD, p.x, p.y, h, null()); DestroyMenu(m);
    match id { 1 => { n.top = !n.top; SetWindowPos(h, if n.top { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } 2 => crate::ui::clip_text(h, &words(n.e)), 3 => make(None), 4 => { save(); PostQuitMessage(0); return; } 10..=15 => { n.paper = id as usize - 10; DeleteObject(n.brush as _); n.brush = CreateSolidBrush(bgr(PAPER[n.paper].0)); InvalidateRect(n.e, null(), 1); } _ => return }
    InvalidateRect(h, null(), 1); save();
}
unsafe fn make(from: Option<(RECT, usize, bool, W)>) {
    let new = from.is_none(); let (mut r, paper, top, text) = from.unwrap_or_else(|| { let mut p: POINT = zeroed(); GetCursorPos(&mut p); let d = GetDpiForSystem() as i32; let k = (all().len() as i32 % 8) * 26; let (x, y) = (p.x - 120 * d / 96 + k, p.y - 260 * d / 96 + k); (RECT { left: x, top: y, right: x + 260 * d / 96, bottom: y + 240 * d / 96 }, all().last().map_or(0, |n| (n.paper + 1) % 5), false, vec![]) });
    // Always wholly on a screen that is there.
    let m = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST); let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); let a = i.rcWork; let (w, t) = ((r.right - r.left).clamp(120, (a.right - a.left).max(121)), (r.bottom - r.top).clamp(80, (a.bottom - a.top).max(81))); r.left = r.left.clamp(a.left, a.right - w); r.top = r.top.clamp(a.top, a.bottom - t);
    let g = GetModuleHandleW(null()); let h = CreateWindowExW(WS_EX_TOOLWINDOW | if top { WS_EX_TOPMOST } else { 0 }, uz("FeatherStick").as_ptr(), uz("Sticky note").as_ptr(), WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN, r.left, r.top, w, t, null_mut(), null_mut(), g, null()); if h.is_null() { return; }
    let e = CreateWindowExW(0, uz("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32, 0, 0, 10, 10, h, null_mut(), g, null()); let text: W = text.into_iter().flat_map(|c| if c == 0x2028 { vec![13, 10] } else { vec![c] }).collect(); SendMessageW(e, WM_SETFONT, FONT as usize, 0); SendMessageW(e, 0xC5, 0, 0); SetWindowTextW(e, z(&text).as_ptr());
    let round = 2i32; DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4); all().push(Note { h, e, paper: paper.min(5), top, brush: CreateSolidBrush(bgr(PAPER[paper.min(5)].0)) });
    SetWindowPos(h, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE); let mut c = zeroed(); GetClientRect(h, &mut c); SendMessageW(h, WM_SIZE, 0, (c.bottom << 16 | c.right & 0xffff) as isize); ShowWindow(h, if new { SW_SHOW } else { SW_SHOWNOACTIVATE }); if new { SetForegroundWindow(h); SetFocus(e); } SetTimer(h, 1, 300, None);
}
/// Whether there are any to show when Feather starts.
pub fn some() -> bool { !ini::load(FILE).is_empty() }
/// `--stick`: a new note, and those of before. With `all` only those.
pub unsafe fn run(only: bool) {
    let old = FindWindowW(uz("FeatherStick").as_ptr(), null()); if !old.is_null() { if !only { let mut p = 0; GetWindowThreadProcessId(old, &mut p); AllowSetForegroundWindow(p); PostMessageW(old, WM_NEW, 0, 0); } return; }
    if theme::system_dark() { theme::dark_menus(); } let d = GetDpiForSystem() as i32; FONT = CreateFontW(-15 * d / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz("Segoe UI").as_ptr());
    let c = uz("FeatherStick"); let mut wc: WNDCLASSW = zeroed(); wc.style = CS_DROPSHADOW; wc.lpfnWndProc = Some(proc); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc);
    for (_, v) in ini::load(FILE) { let Some(i) = v.iter().position(|&c| c == 124) else { continue }; let n: Vec<i32> = v[..i].split(|&c| c == 44).map(|t| num(t) as i32).collect(); let [x, y, w, t, p, top] = n[..] else { continue }; make(Some((RECT { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(t) }, p.max(0) as usize, top == 1, v[i + 1..].to_vec()))); }
    if !only || all().is_empty() { if only { return; } make(None); }
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if m.message == WM_KEYDOWN && GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_MENU as i32) >= 0 { if m.wParam == 65 { SendMessageW(m.hwnd, EM_SETSEL, 0, -1); continue; } if m.wParam == 78 { make(None); continue; } }
        TranslateMessage(&m); DispatchMessageW(&m);
    }
}
