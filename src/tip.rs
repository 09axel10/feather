//! Small pop-ups of the taskbar: labels, live window previews and tray notifications.
use crate::{bar::{self, fill, rc, text}, rt::*, shell::{self, Toast}, theme};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, UI::WindowsAndMessaging::*};

struct Tip { level: HWND, sound: (u16, W, i32, HFONT, i32), h: HWND, text: W, pic: isize, font: HFONT, bold: HFONT, toast: HWND, msg: Option<Toast>, dpi: i32 }
static mut T: Tip = Tip { level: null_mut(), sound: (0, vec![], 0, null_mut(), 0), h: null_mut(), text: vec![], pic: 0, font: null_mut(), bold: null_mut(), toast: null_mut(), msg: None, dpi: 96 };

unsafe fn round(dc: HDC, r: &RECT, c: u32, d: i32) { SetDCBrushColor(dc, c); SetDCPenColor(dc, c); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d); }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let k = if theme::system_dark() { &theme::DARK } else { &theme::LIGHT }; let p = |v: i32| v * T.dpi / 96; let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); fill(dc, c, k.panel);
            if h == T.level {
                let (g, t, v, f, d) = &T.sound; let p = |v: i32| v * d / 96; let mid = (c.top + c.bottom) / 2; text(dc, *f, &[*g], rc(p(12), c.top, p(40), c.bottom), k.text, DT_SINGLELINE | DT_VCENTER);
                let (a, b) = (p(46), c.right - p(62)); SelectObject(dc, GetStockObject(NULL_PEN)); round(dc, &rc(a, mid - p(2), b, mid + p(2)), k.hot, p(4)); if *v > 0 { round(dc, &rc(a, mid - p(2), a + (b - a) * v / 100, mid + p(2)), k.accent, p(4)); }
                text(dc, T.font, t, rc(b + p(4), c.top, c.right - p(12), c.bottom), k.text, DT_SINGLELINE | DT_VCENTER | DT_RIGHT);
            } else if h == T.toast { if let Some(t) = &T.msg { text(dc, T.bold, &t.title, rc(p(14), p(10), c.right - p(14), p(32)), k.text, DT_SINGLELINE | DT_VCENTER); text(dc, T.font, &t.text, rc(p(14), p(34), c.right - p(14), c.bottom - p(8)), k.text, DT_WORDBREAK | DT_EDITCONTROL); } }
            else { text(dc, T.font, &T.text, rc(p(10), p(4), c.right - p(10), p(28)), k.text, DT_SINGLELINE | DT_VCENTER); }
            EndPaint(h, &ps); 0
        }
        WM_LBUTTONUP if h == T.toast => { let f = T.msg.as_ref().map_or(0, |t| t.from); ShowWindow(h, SW_HIDE); shell::toast_clicked(f); 0 }
        WM_RBUTTONUP if h == T.toast => { ShowWindow(h, SW_HIDE); 0 }
        WM_TIMER => { KillTimer(h, w); ShowWindow(h, SW_HIDE); 0 }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe fn window(click: bool) -> HWND {
    let c = uz("FeatherTip"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc);
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | if click { 0 } else { WS_EX_TRANSPARENT }, c.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), null_mut(), null()); let v = 2i32; DwmSetWindowAttribute(h, 33, &v as *const _ as _, 4); h
}
unsafe fn fonts(dpi: i32) { if T.font.is_null() || T.dpi != dpi { DeleteObject(T.font as _); DeleteObject(T.bold as _); T.dpi = dpi; let mk = |w: i32| CreateFontW(-12 * dpi / 96, 0, 0, 0, w, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz("Segoe UI").as_ptr()); T.font = mk(400); T.bold = mk(600); } }
/// Where something `h` high goes: above `over`, or below it if that is at the top of the screen.
fn beside(over: &RECT, top: i32, h: i32, gap: i32) -> i32 { if over.top - h - gap < top { over.bottom + gap } else { over.top - h - gap } }
// ---------------------------------------------------------------- the windows of one program
/// `rows`: too many for pictures, so titles only. `out`: how long the mouse has been elsewhere, in timer ticks.
struct List { h: HWND, over: RECT, items: Vec<(HWND, W, isize)>, rows: bool, hot: usize, x: bool, out: u32, glyph: HFONT, dpi: i32 }
static mut L: List = List { h: null_mut(), over: RECT { left: 0, top: 0, right: 0, bottom: 0 }, items: vec![], rows: false, hot: usize::MAX, x: false, out: 0, glyph: null_mut(), dpi: 96 };
unsafe fn cell(i: usize) -> RECT { let p = |v: i32| v * L.dpi / 96; let i = i as i32; if L.rows { rc(p(4), p(4) + i * p(34), p(324), p(4) + (i + 1) * p(34)) } else { rc(p(4) + i * p(204), p(4), p(4) + (i + 1) * p(204), p(164)) } }
/// The button that closes a window, at the right of its title.
unsafe fn cross(r: &RECT) -> RECT { let p = |v: i32| v * L.dpi / 96; rc(r.right - p(32), r.top + p(3), r.right - p(4), r.top + p(31)) }
pub unsafe fn visible() -> bool { !L.h.is_null() && IsWindowVisible(L.h) != 0 }
/// Tests run on a desktop without a mouse and give its position as a window property instead.
unsafe fn mouse() -> Option<POINT> { if cfg!(feature = "hidden-desktop-tests") { let v = GetPropW(L.h, uz("mouse").as_ptr()) as isize; return if v == 0 { None } else { Some(POINT { x: v as i16 as i32, y: (v >> 16) as i16 as i32 }) }; } let mut p = zeroed(); if GetCursorPos(&mut p) != 0 { Some(p) } else { None } }
unsafe extern "system" fn list_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let inside = |r: &RECT, x: i32, y: i32| x >= r.left && x < r.right && y >= r.top && y < r.bottom; let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    let at = || (0..L.items.len()).find(|&i| inside(&cell(i), x, y));
    match m {
        WM_PAINT => {
            let k = if theme::system_dark() { &theme::DARK } else { &theme::LIGHT }; let p = |v: i32| v * L.dpi / 96; let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let mid = DT_SINGLELINE | DT_VCENTER;
            let mem = CreateCompatibleDC(dc); let b = CreateCompatibleBitmap(dc, c.right, c.bottom); let o = SelectObject(mem, b as _); fill(mem, c, k.panel);
            for (i, t) in L.items.iter().enumerate() {
                let r = cell(i); let hot = i == L.hot; if hot { round(mem, &r, k.hot, p(8)); } text(mem, T.font, &t.1, rc(r.left + p(10), r.top, r.right - if hot { p(34) } else { p(10) }, r.top + p(34)), k.text, mid);
                if hot { let q = cross(&r); if L.x { round(mem, &q, 0x2311e8, p(6)); } text(mem, L.glyph, &[0xE8BB], q, if L.x { 0xffffff } else { k.text }, mid | DT_CENTER); }
            }
            BitBlt(dc, 0, 0, c.right, c.bottom, mem, 0, 0, SRCCOPY); SelectObject(mem, o); DeleteObject(b as _); DeleteDC(mem); EndPaint(h, &ps); 0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => { let i = at().unwrap_or(usize::MAX); let c = i != usize::MAX && inside(&cross(&cell(i)), x, y); if (i, c) != (L.hot, L.x) { L.hot = i; L.x = c; InvalidateRect(h, null(), 0); } 0 }
        WM_LBUTTONUP | WM_MBUTTONUP => { if let Some(i) = at() { let t = L.items[i].0; if m == WM_MBUTTONUP || inside(&cross(&cell(i)), x, y) { PostMessageW(t, WM_CLOSE, 0, 0); } else { hide_list(); bar::activate(t); } } 0 }
        // Closes once the mouse has left both the list and its taskbar button. The gap between them counts as inside.
        WM_TIMER => {
            if let Some(p) = mouse() { let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); let gap = rc(L.over.left, r.top.min(L.over.top), L.over.right, r.bottom.max(L.over.bottom)); let list = if r.top > L.over.top { rc(r.left, L.over.bottom, r.right, r.bottom) } else { rc(r.left, r.top, r.right, L.over.top) };
                if inside(&list, p.x, p.y) || inside(&gap, p.x, p.y) { L.out = 0; if !inside(&r, p.x, p.y) && L.hot != usize::MAX { L.hot = usize::MAX; InvalidateRect(h, null(), 0); } } else { L.out += 1; if L.out >= 3 { hide_list(); } } }
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
/// Shows the windows in `v` above the button at `over` (screen coordinates): live pictures side by side, or titles below each other if there are many.
pub unsafe fn list(over: RECT, v: Vec<(HWND, W)>, dpi: i32) {
    hide(); L.out = 0; if visible() && L.over.left == over.left && L.over.top == over.top && L.items.iter().map(|i| i.0).eq(v.iter().map(|i| i.0)) { return; }
    hide_list(); fonts(dpi); let p = |v: i32| v * dpi / 96;
    if L.h.is_null() { let c = uz("FeatherList"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(list_proc); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc); L.h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, c.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), null_mut(), null()); let r = 2i32; DwmSetWindowAttribute(L.h, 33, &r as *const _ as _, 4); }
    if L.glyph.is_null() || L.dpi != dpi { DeleteObject(L.glyph as _); L.glyph = CreateFontW(-10 * dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(bar::glyphs()).as_ptr()); }
    let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromRect(&over, MONITOR_DEFAULTTONEAREST), &mut m); let s = m.rcMonitor;
    L.dpi = dpi; L.over = over; L.hot = usize::MAX; L.x = false; L.rows = p(8) + v.len() as i32 * p(204) > s.right - s.left - p(8); L.items = v.into_iter().map(|(h, t)| (h, t, 0)).collect();
    if L.rows { L.items.truncate(((((over.top - s.top).max(s.bottom - over.bottom) - p(24)) / p(34)).max(1)) as usize); }
    let r = cell(L.items.len() - 1); let (w, h) = (r.right + p(4), r.bottom + p(4));
    if !L.rows { for i in 0..L.items.len() {
        let c = cell(i); let t = &mut L.items[i]; if DwmRegisterThumbnail(L.h, t.0, &mut t.2) < 0 { t.2 = 0; continue; } let mut z: SIZE = zeroed(); DwmQueryThumbnailSourceSize(t.2, &mut z); if z.cx <= 0 || z.cy <= 0 { continue; }
        let k = (p(188) as f32 / z.cx as f32).min(p(118) as f32 / z.cy as f32); let (tw, th) = ((z.cx as f32 * k) as i32, (z.cy as f32 * k) as i32); let (x, y) = ((c.left + c.right - tw) / 2, c.top + p(34) + (p(118) - th) / 2);
        let mut d: DWM_THUMBNAIL_PROPERTIES = zeroed(); d.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE; d.rcDestination = rc(x, y, x + tw, y + th); d.fVisible = 1; DwmUpdateThumbnailProperties(t.2, &d);
    } }
    let x = ((over.left + over.right - w) / 2).clamp(s.left + p(4), (s.right - w - p(4)).max(s.left + p(4)));
    SetWindowPos(L.h, HWND_TOPMOST, x, beside(&over, s.top, h, p(8)), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); InvalidateRect(L.h, null(), 0); SetTimer(L.h, 1, 120, None);
}
pub unsafe fn hide_list() { if L.h.is_null() { return; } KillTimer(L.h, 1); ShowWindow(L.h, SW_HIDE); for t in L.items.drain(..) { if t.2 != 0 { DwmUnregisterThumbnail(t.2); } } }
/// Drops windows that are gone from an open list. `title` gives the current title of those that are still there.
pub unsafe fn sync(title: impl Fn(HWND) -> Option<W>) {
    if !visible() { return; } let v: Vec<(HWND, W)> = L.items.iter().filter_map(|i| title(i.0).map(|t| (i.0, t))).collect();
    if v.is_empty() { hide_list(); } else if v.len() != L.items.len() { let (o, d) = (L.over, L.dpi); list(o, v, d); } else { for (i, n) in L.items.iter_mut().zip(v) { if i.1 != n.1 { i.1 = n.1; InvalidateRect(L.h, null(), 0); } } }
}
/// Shows a label above `a` (screen coordinates), with a live picture of `win` if there is one.
pub unsafe fn show(a: RECT, label: &[u16], win: HWND, dpi: i32) {
    if label.is_empty() { return; } hide(); hide_list(); fonts(dpi); if T.h.is_null() { T.h = window(false); } T.text = label.to_vec(); let p = |v: i32| v * dpi / 96;
    let dc = GetDC(T.h); SelectObject(dc, T.font as _); let mut z: SIZE = zeroed(); GetTextExtentPoint32W(dc, label.as_ptr(), label.len() as i32, &mut z); ReleaseDC(T.h, dc); let (mut w, mut h) = ((z.cx + p(22)).min(p(420)), p(32));
    if !win.is_null() && DwmRegisterThumbnail(T.h, win, &mut T.pic) >= 0 {
        let mut s: SIZE = zeroed(); DwmQueryThumbnailSourceSize(T.pic, &mut s);
        if s.cx > 0 && s.cy > 0 {
            let k = (p(240) as f32 / s.cx as f32).min(p(150) as f32 / s.cy as f32); let (tw, th) = ((s.cx as f32 * k) as i32, (s.cy as f32 * k) as i32); w = tw + p(16); h = p(32) + th + p(8);
            let mut d: DWM_THUMBNAIL_PROPERTIES = zeroed(); d.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE; d.rcDestination = rc(p(8), p(32), p(8) + tw, p(32) + th); d.fVisible = 1; DwmUpdateThumbnailProperties(T.pic, &d);
        }
    }
    let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromRect(&a, MONITOR_DEFAULTTONEAREST), &mut m); let x = ((a.left + a.right - w) / 2).clamp(m.rcMonitor.left + p(4), (m.rcMonitor.right - w - p(4)).max(m.rcMonitor.left + p(4)));
    SetWindowPos(T.h, HWND_TOPMOST, x, beside(&a, m.rcMonitor.top, h, p(8)), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); InvalidateRect(T.h, null(), 0);
}
pub unsafe fn hide() { if T.pic != 0 { DwmUnregisterThumbnail(T.pic); T.pic = 0; } if !T.h.is_null() { ShowWindow(T.h, SW_HIDE); } }
/// How loud it is, for a screen without a visible taskbar.
pub unsafe fn level(glyph: u16, t: &[u16], v: i32, mon: RECT, dpi: i32) {
    fonts(dpi); if T.level.is_null() { T.level = window(false); } if T.sound.3.is_null() || T.sound.4 != dpi { DeleteObject(T.sound.3 as _); T.sound.3 = CreateFontW(-17 * dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(bar::glyphs()).as_ptr()); T.sound.4 = dpi; }
    T.sound.0 = glyph; T.sound.1 = t.to_vec(); T.sound.2 = v.clamp(0, 100); let p = |v: i32| v * dpi / 96; let (w, h) = (p(260), p(46)); SetWindowPos(T.level, HWND_TOPMOST, (mon.left + mon.right - w) / 2, mon.bottom - h - p(72), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); InvalidateRect(T.level, null(), 0); SetTimer(T.level, 1, 1500, None);
}
/// A program's notification, above the pill.
pub unsafe fn toast(t: Toast, over: &RECT, mon: RECT, dpi: i32) {
    fonts(dpi); if T.toast.is_null() { T.toast = window(true); } T.msg = Some(t); let p = |v: i32| v * dpi / 96; let (w, h) = (p(340), p(96));
    let x = ((over.left + over.right - w) / 2).clamp(mon.left + p(10), (mon.right - w - p(10)).max(mon.left + p(10))); SetWindowPos(T.toast, HWND_TOPMOST, x, beside(over, mon.top, h, p(10)), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); InvalidateRect(T.toast, null(), 0); SetTimer(T.toast, 1, 7000, None);
}
