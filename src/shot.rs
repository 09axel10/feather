//! Screenshots and the colour picker. The screen is frozen once, then a part of it, a window or everything goes to the clipboard and into
//! Pictures\Screenshots. A process of its own, gone when the picture is taken.
use crate::{bar::{fill, rc}, clips, fs, glass::pal, rt::*, ui};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::{LibraryLoader::*, SystemInformation::GetLocalTime}, UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

struct Shot { h: HWND, dc: HDC, dim: HDC, px: *mut u32, w: i32, g: i32, at: POINT, from: Option<POINT>, wins: Vec<RECT>, colour: bool, over: POINT }
static mut S: *mut Shot = null_mut();
unsafe fn dib(w: i32, h: i32) -> (HDC, *mut u32) { let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; let mut p = null_mut(); let dc = CreateCompatibleDC(null_mut()); let b = CreateDIBSection(null_mut(), &i, DIB_RGB_COLORS, &mut p, null_mut(), 0); SelectObject(dc, b as _); (dc, p as _) }
/// What would be taken now: the drawn frame, or the window under the pointer.
unsafe fn area(s: &Shot) -> RECT { let p = s.over; if let Some(f) = s.from { let r = rc(f.x.min(p.x), f.y.min(p.y), f.x.max(p.x), f.y.max(p.y)); if r.right - r.left > 4 && r.bottom - r.top > 4 { return r; } } s.wins.iter().find(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom).copied().unwrap_or(rc(0, 0, s.w, s.g)) }
unsafe fn hex(s: &Shot) -> (u32, String) { let p = s.over; let c = *s.px.add((p.y.clamp(0, s.g - 1) * s.w + p.x.clamp(0, s.w - 1)) as usize) & 0xffffff; (c, format!("#{:06x}", c)) }
fn bgr(c: u32) -> u32 { (c & 255) << 16 | c & 0xff00 | c >> 16 & 255 }
unsafe fn paint(s: &Shot, dc: HDC) {
    let (m, _) = dib(s.w, s.g); let k = pal(); let line = bgr(k.accent);
    if s.colour {
        BitBlt(m, 0, 0, s.w, s.g, s.dc, 0, 0, SRCCOPY); let (z, n) = (11, 13); let side = z * n; let (x, y) = (if s.over.x + side + 40 > s.w { s.over.x - side - 24 } else { s.over.x + 24 }, if s.over.y + side + 70 > s.g { s.over.y - side - 60 } else { s.over.y + 24 }); let (c, t) = hex(s);
        fill(m, rc(x - 3, y - 3, x + side + 3, y + side + 37), 0x1b1311); SetStretchBltMode(m, COLORONCOLOR); StretchBlt(m, x, y, side, side, s.dc, s.over.x - n / 2, s.over.y - n / 2, n, n, SRCCOPY); let q = rc(x + z * (n / 2), y + z * (n / 2), x + z * (n / 2 + 1), y + z * (n / 2 + 1)); let b = CreateSolidBrush(line); FrameRect(m, &q, b); DeleteObject(b as _);
        fill(m, rc(x + 6, y + side + 8, x + 30, y + side + 30), bgr(c)); crate::bar::text(m, crate::glass::font(14, 600), &u(&t), rc(x + 40, y + side + 2, x + side, y + side + 36), 0xffffff, DT_SINGLELINE | DT_VCENTER);
    } else { let r = area(s); BitBlt(m, 0, 0, s.w, s.g, s.dim, 0, 0, SRCCOPY); BitBlt(m, r.left, r.top, r.right - r.left, r.bottom - r.top, s.dc, r.left, r.top, SRCCOPY); let b = CreateSolidBrush(line); for i in 0..2 { FrameRect(m, &rc(r.left - i, r.top - i, r.right + i, r.bottom + i), b); } DeleteObject(b as _);
        let t = u(&format!("{} x {}", r.right - r.left, r.bottom - r.top)); let y = if r.top > 34 { r.top - 32 } else { r.top + 6 }; let l = r.left.max(0); fill(m, rc(l, y, l + 110, y + 26), 0x1b1311); crate::bar::text(m, crate::glass::font(13, 600), &t, rc(l + 10, y, l + 108, y + 26), 0xffffff, DT_SINGLELINE | DT_VCENTER); }
    BitBlt(dc, 0, 0, s.w, s.g, m, 0, 0, SRCCOPY); let b = GetCurrentObject(m, OBJ_BITMAP as u32); DeleteDC(m); DeleteObject(b);
}
unsafe fn take(s: &Shot, r: RECT) {
    let r = rc(r.left.max(0), r.top.max(0), r.right.min(s.w), r.bottom.min(s.g)); let (w, h) = (r.right - r.left, r.bottom - r.top); if w < 1 || h < 1 { return; } let mut v = Vec::with_capacity((w * h) as usize); for y in r.top..r.bottom { v.extend(core::slice::from_raw_parts(s.px.add((y * s.w + r.left) as usize), w as usize).iter().map(|c| c | 0xff00_0000)); } ShowWindow(s.h, SW_HIDE);
    clips::put_image(s.h, w, h, &v); let mut t = zeroed(); GetLocalTime(&mut t); let mut b: *mut u16 = null_mut(); let dir = if cfg!(feature = "hidden-desktop-tests") || SHGetKnownFolderPath(&FOLDERID_Pictures, 0, null_mut(), &mut b) < 0 { join(&env("APPDATA"), &u("Feather")) } else { let d = from_ptr(b); join(&d, &u("Screenshots")) };
    fs::write(&join(&dir, &u(&format!("Screenshot {:04}-{:02}-{:02} {:02}{:02}{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond))), &clips::png(w, h, &v)); say(1);
}
unsafe fn say(what: usize) { let b = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !b.is_null() { PostMessageW(b, crate::bar::WM_SAY, what, 0); } }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if S.is_null() { return DefWindowProcW(h, m, w, l); } let s = &mut *S; let p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    match m {
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); paint(s, dc); EndPaint(h, &ps); } WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => { s.over = p; InvalidateRect(h, null(), 0); }
        WM_LBUTTONDOWN => if !s.colour { s.from = Some(p); SetCapture(h); },
        WM_LBUTTONUP => { s.over = p; if s.colour { ui::clip_text(h, &u(&hex(s).1)); say(2); } else { ReleaseCapture(); take(s, area(s)); } DestroyWindow(h); }
        WM_RBUTTONUP => { DestroyWindow(h); }
        WM_KEYDOWN => match w as u16 { VK_ESCAPE => { DestroyWindow(h); } VK_RETURN | VK_SPACE if !s.colour => { take(s, rc(0, 0, s.w, s.g)); DestroyWindow(h); } VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => { let mut c = zeroed(); GetCursorPos(&mut c); let (x, y) = match w as u16 { VK_LEFT => (-1, 0), VK_RIGHT => (1, 0), VK_UP => (0, -1), _ => (0, 1) }; SetCursorPos(c.x + x, c.y + y); } _ => {} },
        WM_ACTIVATE => if w & 0xffff == 0 { PostMessageW(h, WM_CLOSE, 0, 0); },
        WM_DESTROY => PostQuitMessage(0), _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// `--shot` and `--colour`.
pub unsafe fn run(colour: bool) {
    windows_sys::Win32::System::Threading::Sleep(if cfg!(feature = "hidden-desktop-tests") { 0 } else { 180 }); let at = POINT { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN) }; let (w, g) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    let sc = GetDC(null_mut()); let (dc, px) = dib(w, g); BitBlt(dc, 0, 0, w, g, sc, at.x, at.y, SRCCOPY | CAPTUREBLT); ReleaseDC(null_mut(), sc); GdiFlush(); let (dim, q) = if colour { (null_mut(), null_mut()) } else { dib(w, g) }; if !q.is_null() { for i in 0..(w * g) as usize { let c = *px.add(i); *q.add(i) = (c & 0xfefefe) >> 1; } }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 { let mut c = 0u32; DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut c as *mut _ as _, 4); if IsWindowVisible(h) != 0 && IsIconic(h) == 0 && c == 0 && GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE) == 0 { let mut r: RECT = zeroed(); if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut _ as _, 16) >= 0 && r.right - r.left > 20 { (*(l as *mut Vec<RECT>)).push(r); } } 1 }
    let mut wins: Vec<RECT> = vec![]; EnumWindows(Some(each), &mut wins as *mut _ as isize); for r in &mut wins { OffsetRect(r, -at.x, -at.y); }
    let mut over = zeroed(); GetCursorPos(&mut over); over.x -= at.x; over.y -= at.y; S = Box::into_raw(Box::new(Shot { h: null_mut(), dc, dim, px, w, g, at, from: None, wins, colour, over }));
    let c = uz("FeatherShot"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS); RegisterClassW(&wc); let s = &mut *S; s.h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, c.as_ptr(), null(), WS_POPUP, s.at.x, s.at.y, w, g, null_mut(), null_mut(), null_mut(), null());
    ShowWindow(s.h, SW_SHOW); SetForegroundWindow(s.h); let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
