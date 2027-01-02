//! Screenshots and the colour picker. The screen is frozen once, then a part of it, a window or everything goes to the clipboard and into
//! Pictures\Screenshots, or only the text in it to the clipboard. A process of its own, gone when the picture is taken.
use crate::{bar::{fill, rc}, clips, fs, glass::pal, rt::*, ui};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::{LibraryLoader::*, SystemInformation::GetLocalTime}, UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

struct Shot { h: HWND, dc: HDC, dim: HDC, px: *mut u32, w: i32, g: i32, at: POINT, from: Option<POINT>, wins: Vec<RECT>, colour: bool, words: bool, ruler: bool, film: bool, over: POINT, mark: Option<RECT>, tool: u8, done: Vec<Mark>, ink: usize, typing: bool, now: Vec<POINT> }
static mut S: *mut Shot = null_mut();
pub unsafe fn dib(w: i32, h: i32) -> (HDC, *mut u32) { let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; let mut p = null_mut(); let dc = CreateCompatibleDC(null_mut()); let b = CreateDIBSection(null_mut(), &i, DIB_RGB_COLORS, &mut p, null_mut(), 0); SelectObject(dc, b as _); (dc, p as _) }
/// How far it is from the pointer, each way, until the colour changes: the room between two lines, or the size of a button.
unsafe fn span(s: &Shot) -> RECT {
    let (x, y) = (s.over.x.clamp(0, s.w - 1), s.over.y.clamp(0, s.g - 1)); let at = |x: i32, y: i32| *s.px.add((y * s.w + x) as usize); let c = at(x, y); let same = |d: u32| [0, 8, 16].iter().map(|k| (c >> k & 255).abs_diff(d >> k & 255)).sum::<u32>() <= 24;
    let (mut l, mut r, mut t, mut b) = (x, x + 1, y, y + 1); while l > 0 && same(at(l - 1, y)) { l -= 1; } while r < s.w && same(at(r, y)) { r += 1; } while t > 0 && same(at(x, t - 1)) { t -= 1; } while b < s.g && same(at(x, b)) { b += 1; } rc(l, t, r, b)
}
/// What the ruler measures: what was dragged, or else up to where the colour changes.
unsafe fn measured(s: &Shot) -> (RECT, bool) { let p = s.over; if let Some(f) = s.from { if f.x.abs_diff(p.x) > 2 || f.y.abs_diff(p.y) > 2 { return (rc(f.x.min(p.x), f.y.min(p.y), f.x.max(p.x) + 1, f.y.max(p.y) + 1), true); } } (span(s), false) }
/// What would be taken now: the drawn frame, or the window under the pointer.
unsafe fn area(s: &Shot) -> RECT { if let Some(r) = s.mark { return r; } let p = s.over; if let Some(f) = s.from { let r = rc(f.x.min(p.x), f.y.min(p.y), f.x.max(p.x), f.y.max(p.y)); if r.right - r.left > 4 && r.bottom - r.top > 4 { return r; } } s.wins.iter().find(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom).copied().unwrap_or(rc(0, 0, s.w, s.g)) }
unsafe fn hex(s: &Shot) -> (u32, String) { let p = s.over; let c = *s.px.add((p.y.clamp(0, s.g - 1) * s.w + p.x.clamp(0, s.w - 1)) as usize) & 0xffffff; (c, format!("#{:06x}", c)) }
fn bgr(c: u32) -> u32 { (c & 255) << 16 | c & 0xff00 | c >> 16 & 255 }
/// Something drawn: with which button, its colour, where, and what was typed.
struct Mark { tool: u8, ink: usize, at: Vec<POINT>, text: W }
const INKS: [u32; 6] = [0x3c3cf0, 0x1ec8ff, 0x50c83c, 0xff8c32, 0xffffff, 0x101010];
/// Drawing on the picture: what the buttons under it do. 0 to 4 are kept with their points until the picture is taken.
const TOOLS: [u16; 9] = [0xE70F, 0xE739, 0xE72A, 0xED1A, 0xE8D2, 0xE91F, 0xE7A7, 0xE73E, 0xE711];
fn buttons(s: &Shot, r: &RECT) -> RECT { let w = TOOLS.len() as i32 * 44; let x = ((r.left + r.right - w) / 2).clamp(0, (s.w - w).max(0)); let y = if r.bottom + 56 < s.g { r.bottom + 10 } else if r.top > 56 { r.top - 54 } else { r.bottom - 54 }; rc(x, y, x + w, y + 44) }
unsafe fn stroke(dc: HDC, area: &RECT, tool: u8, ink: usize, p: &[POINT], text: &[u16]) {
    let (Some(&a), Some(&b)) = (p.first(), p.last()) else { return }; let keep = SaveDC(dc); IntersectClipRect(dc, area.left, area.top, area.right, area.bottom); let red = INKS[ink]; let pen = CreatePen(PS_SOLID, 4, red); SelectObject(dc, pen as _); let r = rc(a.x.min(b.x).max(area.left), a.y.min(b.y).max(area.top), a.x.max(b.x).min(area.right), a.y.max(b.y).min(area.bottom));
    match tool {
        0 => { Polyline(dc, p.as_ptr(), p.len() as i32); MoveToEx(dc, b.x, b.y, null_mut()); LineTo(dc, b.x + 1, b.y); }
        1 => { SelectObject(dc, GetStockObject(NULL_BRUSH)); Rectangle(dc, r.left, r.top, r.right, r.bottom); }
        2 => { let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32); let n = crate::glass::sqrt(dx * dx + dy * dy); if n > 4.0 { let (dx, dy) = (dx / n, dy / n); let at = |l: f32, q: f32| POINT { x: b.x - (dx * l + dy * q) as i32, y: b.y - (dy * l - dx * q) as i32 }; let e = at(16.0, 0.0); MoveToEx(dc, a.x, a.y, null_mut()); LineTo(dc, e.x, e.y); let f = CreateSolidBrush(red); let old = SelectObject(dc, f as _); let t = [b, at(20.0, 8.0), at(20.0, -8.0)]; Polygon(dc, t.as_ptr(), 3); SelectObject(dc, old); DeleteObject(f as _); } }
        4 => { SelectObject(dc, crate::glass::font(26, 600) as _); SetTextColor(dc, red); SetBkMode(dc, TRANSPARENT as i32); TextOutW(dc, a.x, a.y - 18, text.as_ptr(), text.len() as i32); }
        // Squares of 14 points, each of one colour, so that nothing can be read any more.
        _ => { let (w, h) = (r.right - r.left, r.bottom - r.top); if w > 0 && h > 0 { let (x, y) = ((w / 14).max(1), (h / 14).max(1)); let (t, _) = dib(x, y); SetStretchBltMode(t, HALFTONE); StretchBlt(t, 0, 0, x, y, dc, r.left, r.top, w, h, SRCCOPY); SetStretchBltMode(dc, COLORONCOLOR); StretchBlt(dc, r.left, r.top, w, h, t, 0, 0, x, y, SRCCOPY); let b = GetCurrentObject(t, OBJ_BITMAP as u32); DeleteDC(t); DeleteObject(b); } }
    }
    RestoreDC(dc, keep); DeleteObject(pen as _);
}
unsafe fn strokes(s: &Shot, dc: HDC, r: &RECT) { for (i, m) in s.done.iter().enumerate() { if s.typing && i + 1 == s.done.len() { stroke(dc, r, 4, m.ink, &m.at, &cat(&[&m.text, &[124]])); } else { stroke(dc, r, m.tool, m.ink, &m.at, &m.text); } } if !s.now.is_empty() { stroke(dc, r, s.tool, s.ink, &s.now, &[]); } }
unsafe fn typed(s: &mut Shot) { if s.typing { s.typing = false; if s.done.last().is_some_and(|m| m.text.is_empty()) { s.done.pop(); } InvalidateRect(s.h, null(), 0); } }
/// What a press does while drawing; false: the picture is finished or given up.
unsafe fn press(s: &mut Shot, r: RECT, p: POINT) -> bool {
    typed(s); let b = buttons(s, &r); if p.x >= b.left && p.x < b.right && p.y >= b.top && p.y < b.bottom { match (p.x - b.left) / 44 { i @ 0..=4 => s.tool = i as u8, 5 => s.ink = (s.ink + 1) % INKS.len(), 6 => { s.done.pop(); } 7 => { take(s, r); return false; } _ => return false } } else if p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom { if s.tool == 4 { s.done.push(Mark { tool: 4, ink: s.ink, at: vec![p], text: vec![] }); s.typing = true; InvalidateRect(s.h, null(), 0); return true; } s.now = vec![p]; SetCapture(s.h); } InvalidateRect(s.h, null(), 0); true
}
unsafe fn paint(s: &Shot, dc: HDC) {
    let (m, _) = dib(s.w, s.g); let k = pal(); let line = bgr(k.accent);
    if s.colour {
        BitBlt(m, 0, 0, s.w, s.g, s.dc, 0, 0, SRCCOPY); let (z, n) = (11, 13); let side = z * n; let (x, y) = (if s.over.x + side + 40 > s.w { s.over.x - side - 24 } else { s.over.x + 24 }, if s.over.y + side + 70 > s.g { s.over.y - side - 60 } else { s.over.y + 24 }); let (c, t) = hex(s);
        fill(m, rc(x - 3, y - 3, x + side + 3, y + side + 37), 0x1b1311); SetStretchBltMode(m, COLORONCOLOR); StretchBlt(m, x, y, side, side, s.dc, s.over.x - n / 2, s.over.y - n / 2, n, n, SRCCOPY); let q = rc(x + z * (n / 2), y + z * (n / 2), x + z * (n / 2 + 1), y + z * (n / 2 + 1)); let b = CreateSolidBrush(line); FrameRect(m, &q, b); DeleteObject(b as _);
        fill(m, rc(x + 6, y + side + 8, x + 30, y + side + 30), bgr(c)); crate::bar::text(m, crate::glass::font(14, 600), &u(&t), rc(x + 40, y + side + 2, x + side, y + side + 36), 0xffffff, DT_SINGLELINE | DT_VCENTER);
    } else if s.ruler {
        BitBlt(m, 0, 0, s.w, s.g, s.dc, 0, 0, SRCCOPY); let (r, drawn) = measured(s); let p = s.over; let red = 0x3c3cf0; if drawn { let b = CreateSolidBrush(red); FrameRect(m, &r, b); DeleteObject(b as _); } else { fill(m, rc(r.left, p.y, r.right, p.y + 1), red); fill(m, rc(p.x, r.top, p.x + 1, r.bottom), red); for x in [r.left, r.right - 1] { fill(m, rc(x, p.y - 5, x + 1, p.y + 6), red); } for y in [r.top, r.bottom - 1] { fill(m, rc(p.x - 5, y, p.x + 6, y + 1), red); } }
        let t = format!("{} x {}", r.right - r.left, r.bottom - r.top); let (x, y) = (if p.x + 150 > s.w { p.x - 138 } else { p.x + 14 }, if p.y + 50 > s.g { p.y - 40 } else { p.y + 14 }); fill(m, rc(x, y, x + 124, y + 28), 0x1b1311); crate::bar::text(m, crate::glass::font(14, 600), &u(&t), rc(x, y, x + 124, y + 28), 0xffffff, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    } else { let r = area(s); BitBlt(m, 0, 0, s.w, s.g, s.dim, 0, 0, SRCCOPY); BitBlt(m, r.left, r.top, r.right - r.left, r.bottom - r.top, s.dc, r.left, r.top, SRCCOPY); let b = CreateSolidBrush(line); for i in 0..2 { FrameRect(m, &rc(r.left - i, r.top - i, r.right + i, r.bottom + i), b); } DeleteObject(b as _);
        if s.mark.is_some() {
            strokes(s, m, &r); let b = buttons(s, &r); fill(m, b, 0x1b1311); for (i, g) in TOOLS.iter().enumerate() { let q = rc(b.left + i as i32 * 44, b.top, b.left + (i as i32 + 1) * 44, b.bottom); if i == s.tool as usize { fill(m, rc(q.left + 4, q.top + 4, q.right - 4, q.bottom - 4), 0x4a3a34); } crate::bar::text(m, crate::glass::font(18, 0), &[*g], q, if i == 5 { INKS[s.ink] } else if i == s.tool as usize { line } else { 0xffffff }, DT_SINGLELINE | DT_VCENTER | DT_CENTER); }
            BitBlt(dc, 0, 0, s.w, s.g, m, 0, 0, SRCCOPY); let b = GetCurrentObject(m, OBJ_BITMAP as u32); DeleteDC(m); DeleteObject(b); return;
        }
        let t = if s.words { u("Copies the text in here") } else if s.film { u(&format!("{} x {}   Records in here", r.right - r.left, r.bottom - r.top)) } else { u(&format!("{} x {}   Shift: draw on it", r.right - r.left, r.bottom - r.top)) }; let y = if r.top > 34 { r.top - 32 } else { r.top + 6 }; let l = r.left.max(0); fill(m, rc(l, y, l + 230, y + 26), 0x1b1311); crate::bar::text(m, crate::glass::font(13, 600), &t, rc(l + 10, y, l + 228, y + 26), 0xffffff, DT_SINGLELINE | DT_VCENTER); }
    BitBlt(dc, 0, 0, s.w, s.g, m, 0, 0, SRCCOPY); let b = GetCurrentObject(m, OBJ_BITMAP as u32); DeleteDC(m); DeleteObject(b);
}
/// Where pictures of the screen go.
pub unsafe fn folder() -> W { let mut b: *mut u16 = null_mut(); if cfg!(feature = "hidden-desktop-tests") || SHGetKnownFolderPath(&FOLDERID_Pictures, 0, null_mut(), &mut b) < 0 { join(&env("APPDATA"), &u("Feather")) } else { let d = from_ptr(b); join(&d, &u("Screenshots")) } }
unsafe fn take(s: &mut Shot, r: RECT) {
    let r = rc(r.left.max(0), r.top.max(0), r.right.min(s.w), r.bottom.min(s.g)); let (w, h) = (r.right - r.left, r.bottom - r.top); if w < 1 || h < 1 { return; } if s.film { s.mark = Some(r); ShowWindow(s.h, SW_HIDE); return; } typed(s); strokes(s, s.dc, &r); GdiFlush(); let mut v = Vec::with_capacity((w * h) as usize); for y in r.top..r.bottom { v.extend(core::slice::from_raw_parts(s.px.add((y * s.w + r.left) as usize), w as usize).iter().map(|c| c | 0xff00_0000)); } ShowWindow(s.h, SW_HIDE);
    if s.words { match crate::ocr::read(w, h, &v) { None => crate::ocr::missing(), Some(t) if t.is_empty() => say(6), Some(t) => { ui::clip_text(s.h, &t); say(4); } } return; }
    clips::put_image(s.h, w, h, &v); let mut t = zeroed(); GetLocalTime(&mut t); let dir = folder();
    fs::write(&join(&dir, &u(&format!("Screenshot {:04}-{:02}-{:02} {:02}{:02}{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond))), &clips::png(w, h, &v)); say(1);
}
unsafe fn tell(s: &Shot) { let r = measured(s).0; ui::clip_text(s.h, &u(&format!("{} x {}", r.right - r.left, r.bottom - r.top))); say(7); }
unsafe fn say(what: usize) { let b = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !b.is_null() { PostMessageW(b, crate::bar::WM_SAY, what, 0); } }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if S.is_null() { return DefWindowProcW(h, m, w, l); } let s = &mut *S; let p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    match m {
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); paint(s, dc); EndPaint(h, &ps); } WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => { s.over = p; if s.mark.is_some() { if s.now.is_empty() { return 0; } if s.tool > 0 { s.now.truncate(1); } s.now.push(p); } InvalidateRect(h, null(), 0); }
        WM_LBUTTONDOWN => if let Some(r) = s.mark { if !press(s, r, p) { DestroyWindow(h); } } else if !s.colour { s.from = Some(p); SetCapture(h); },
        WM_LBUTTONUP if s.mark.is_some() => if !s.now.is_empty() { ReleaseCapture(); let v = core::mem::take(&mut s.now); s.done.push(Mark { tool: s.tool, ink: s.ink, at: v, text: vec![] }); InvalidateRect(h, null(), 0); },
        WM_LBUTTONUP if !s.colour && !s.words && !s.ruler && !s.film && w & 4 != 0 => { s.over = p; ReleaseCapture(); let r = area(s); s.mark = Some(rc(r.left.max(0), r.top.max(0), r.right.min(s.w), r.bottom.min(s.g))); InvalidateRect(h, null(), 0); }
        WM_LBUTTONUP => { s.over = p; if s.colour { ui::clip_text(h, &u(&hex(s).1)); say(2); } else if s.ruler { ReleaseCapture(); tell(s); } else { ReleaseCapture(); take(s, area(s)); } DestroyWindow(h); }
        WM_RBUTTONUP => { DestroyWindow(h); }
        WM_CHAR if s.typing => { if w >= 32 { if let Some(m) = s.done.last_mut() { m.text.push(w as u16); } InvalidateRect(h, null(), 0); } }
        WM_KEYDOWN if s.typing => match w as u16 { VK_ESCAPE | VK_RETURN => typed(s), VK_BACK => { if let Some(m) = s.done.last_mut() { m.text.pop(); } InvalidateRect(h, null(), 0); } _ => {} },
        WM_KEYDOWN => match w as u16 { VK_ESCAPE => { DestroyWindow(h); } VK_BACK | 0x5A if s.mark.is_some() => { s.done.pop(); InvalidateRect(h, null(), 0); } VK_RETURN | VK_SPACE if s.ruler => { tell(s); DestroyWindow(h); } VK_RETURN | VK_SPACE if !s.colour => { take(s, s.mark.unwrap_or(rc(0, 0, s.w, s.g))); DestroyWindow(h); } VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => { let mut c = zeroed(); GetCursorPos(&mut c); let (x, y) = match w as u16 { VK_LEFT => (-1, 0), VK_RIGHT => (1, 0), VK_UP => (0, -1), _ => (0, 1) }; SetCursorPos(c.x + x, c.y + y); } _ => {} },
        WM_ACTIVATE => if w & 0xffff == 0 && IsWindowVisible(h) != 0 { PostMessageW(h, WM_CLOSE, 0, 0); },
        WM_DESTROY => PostQuitMessage(0), _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// `--shot [seconds to wait]`, `--colour`, `--words` `--ruler` and `--gif`: 0 to 4.
pub unsafe fn run(what: u8, wait: u32) {
    let (colour, words, ruler, film) = (what == 1, what == 2, what == 3, what == 4); if film && crate::rec::running() { return; }
    windows_sys::Win32::System::Threading::Sleep(wait.min(60) * 1000);     windows_sys::Win32::System::Threading::Sleep(if cfg!(feature = "hidden-desktop-tests") { 0 } else { 180 }); let at = POINT { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN) }; let (w, g) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    let sc = GetDC(null_mut()); let (dc, px) = dib(w, g); BitBlt(dc, 0, 0, w, g, sc, at.x, at.y, SRCCOPY | CAPTUREBLT); let t = env("FEATHER_SCREEN"); if cfg!(feature = "hidden-desktop-tests") && !t.is_empty() { let b = LoadImageW(null_mut(), z(&t).as_ptr(), IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE); let c = CreateCompatibleDC(dc); SelectObject(c, b as _); BitBlt(dc, 0, 0, w, g, c, 0, 0, SRCCOPY); } ReleaseDC(null_mut(), sc); GdiFlush(); let (dim, q) = if colour || ruler { (null_mut(), null_mut()) } else { dib(w, g) }; if !q.is_null() { for i in 0..(w * g) as usize { let c = *px.add(i); *q.add(i) = (c & 0xfefefe) >> 1; } }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 { let mut c = 0u32; DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut c as *mut _ as _, 4); if IsWindowVisible(h) != 0 && IsIconic(h) == 0 && c == 0 && GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE) == 0 { let mut r: RECT = zeroed(); if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut _ as _, 16) >= 0 && r.right - r.left > 20 { (*(l as *mut Vec<RECT>)).push(r); } } 1 }
    let mut wins: Vec<RECT> = vec![]; EnumWindows(Some(each), &mut wins as *mut _ as isize); for r in &mut wins { OffsetRect(r, -at.x, -at.y); }
    let mut over = zeroed(); GetCursorPos(&mut over); over.x -= at.x; over.y -= at.y; S = Box::into_raw(Box::new(Shot { h: null_mut(), dc, dim, px, w, g, at, from: None, wins, colour, words, ruler, film, over, mark: None, tool: 0, done: vec![], ink: 0, typing: false, now: vec![] }));
    plain_typing(); let c = uz("FeatherShot"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS); RegisterClassW(&wc); let s = &mut *S; s.h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, c.as_ptr(), null(), WS_POPUP, s.at.x, s.at.y, w, g, null_mut(), null_mut(), null_mut(), null());
    ShowWindow(s.h, SW_SHOW); SetForegroundWindow(s.h); let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
    // The frozen screen is not needed while it records.
    if film { if let Some(mut r) = s.mark { for d in [s.dc, s.dim] { let b = GetCurrentObject(d, OBJ_BITMAP as u32); DeleteDC(d); DeleteObject(b); } OffsetRect(&mut r, s.at.x, s.at.y); crate::rec::run(r); } }
}
