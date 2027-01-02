//! A small live picture of a window that stays above all others, for a film, a call or a long job. Windows itself draws the picture
//! on the graphics card, so this process only keeps the frame.
use crate::{bar::{fill, rc, text}, glass::font, rt::*, shot::dib};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::LibraryLoader::GetModuleHandleW, UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

/// `zoom`: 1 shows the whole window; `x`, `y`: the middle of the part that is shown, from 0 to 1.
struct Pip { h: HWND, src: HWND, pic: isize, size: SIZE, zoom: f32, x: f32, y: f32, hot: bool, pale: bool, pull: Option<POINT>, name: W, dpi: i32 }
static mut P0: *mut Pip = null_mut();
fn px(v: i32) -> i32 { unsafe { v * (*P0).dpi / 96 } }
fn head() -> i32 { px(26) }
unsafe fn cross() -> RECT { let mut c: RECT = zeroed(); GetClientRect((*P0).h, &mut c); rc(c.right - px(34), 0, c.right, head()) }
/// The part of the window that is shown.
fn part(p: &Pip) -> RECT { let (w, h) = (p.size.cx as f32 / p.zoom, p.size.cy as f32 / p.zoom); let l = (p.x * p.size.cx as f32 - w / 2.0).clamp(0.0, p.size.cx as f32 - w); let t = (p.y * p.size.cy as f32 - h / 2.0).clamp(0.0, p.size.cy as f32 - h); rc(l as i32, t as i32, (l + w) as i32, (t + h) as i32) }
unsafe fn show(p: &mut Pip) {
    let mut c: RECT = zeroed(); GetClientRect(p.h, &mut c); let s = part(p); p.x = (s.left + s.right) as f32 / 2.0 / p.size.cx as f32; p.y = (s.top + s.bottom) as f32 / 2.0 / p.size.cy as f32;
    let mut d: DWM_THUMBNAIL_PROPERTIES = zeroed(); d.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE; d.rcDestination = rc(0, head(), c.right, c.bottom); d.rcSource = s; d.fVisible = 1; DwmUpdateThumbnailProperties(p.pic, &d);
    if cfg!(feature = "hidden-desktop-tests") { crate::fs::write(&join(&env("APPDATA"), &u("Feather\\pip.txt")), format!("{} {} {} {} of {} {} in {} {}", s.left, s.top, s.right, s.bottom, p.size.cx, p.size.cy, c.right, c.bottom - head()).as_bytes()); }
}
fn tall(p: &Pip, w: i32) -> i32 { head() + (w as i64 * p.size.cy as i64 / p.size.cx as i64).max(20) as i32 }
unsafe fn screen(h: HWND) -> RECT { let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m); m.rcWork }
/// A width that fits the screen, with the height that goes with it.
unsafe fn fit(p: &Pip, w: i32) -> (i32, i32) { let s = screen(p.h); let most = (s.right - s.left) * 9 / 10; let high = (s.bottom - s.top) * 9 / 10 - head(); let w = w.min(most).min((high as i64 * p.size.cx as i64 / p.size.cy as i64) as i32).max(px(140)); (w, tall(p, w)) }
/// Another width; the middle stays where it is as far as the screen allows.
unsafe fn resize(p: &mut Pip, w: i32) {
    let mut r: RECT = zeroed(); GetWindowRect(p.h, &mut r); let s = screen(p.h); let (w, h) = fit(p, w); let x = ((r.left + r.right - w) / 2).clamp(s.left, (s.right - w).max(s.left)); let y = ((r.top + r.bottom - h) / 2).clamp(s.top, (s.bottom - h).max(s.top)); SetWindowPos(p.h, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}
unsafe fn measure(p: &mut Pip) -> bool { let mut z: SIZE = zeroed(); DwmQueryThumbnailSourceSize(p.pic, &mut z); if z.cx < 1 || z.cy < 1 || z.cx == p.size.cx && z.cy == p.size.cy { return false; } p.size = z; true }
unsafe fn back(p: &Pip) { if IsIconic(p.src) != 0 { ShowWindowAsync(p.src, SW_RESTORE); } SetForegroundWindow(p.src); DestroyWindow(p.h); }
unsafe fn named(p: &Pip) -> W { let mut b = [0u16; 200]; let n = GetWindowTextW(p.src, b.as_mut_ptr(), 200) as usize; let t = b[..n].to_vec(); if IsIconic(p.src) != 0 { cat(&[&t, &u(" (minimized)")]) } else { t } }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if P0.is_null() || (*P0).h != h { return DefWindowProcW(h, m, w, l); } let p = &mut *P0; let at = |l: LPARAM| POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    match m {
        // Windows moves and sizes it; only the cross, and the picture while Ctrl is held, are handled here.
        WM_NCHITTEST => { let mut q = at(l); ScreenToClient(h, &mut q); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let x = cross(); if crate::glass::inside(&x, q.x, q.y) || GetKeyState(VK_CONTROL as i32) < 0 && p.zoom > 1.0 && q.y > x.bottom { return HTCLIENT as isize; } return if q.x > c.right - px(18) && q.y > c.bottom - px(18) { HTBOTTOMRIGHT } else if q.x < px(18) && q.y > c.bottom - px(18) { HTBOTTOMLEFT } else { HTCAPTION } as isize; }
        WM_SIZING => { let r = &mut *(l as *mut RECT); let (w2, h2) = fit(p, r.right - r.left); if w as u32 == WMSZ_BOTTOMLEFT { r.left = r.right - w2; } else { r.right = r.left + w2; } r.bottom = r.top + h2; return 1; }
        WM_SIZE => { show(p); InvalidateRect(h, null(), 0); }
        WM_NCLBUTTONDBLCLK => back(p),
        WM_MOUSEWHEEL => {
            let up = (w >> 16) as i16 > 0; if w & 8 != 0 {
                // The place under the mouse stays under it.
                let mut q = at(l); ScreenToClient(h, &mut q); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let (fx, fy) = ((q.x as f32 / c.right.max(1) as f32).clamp(0.0, 1.0) - 0.5, ((q.y - head()) as f32 / (c.bottom - head()).max(1) as f32).clamp(0.0, 1.0) - 0.5); let (a, b) = (p.x + fx / p.zoom, p.y + fy / p.zoom); p.zoom = (p.zoom * if up { 1.25 } else { 0.8 }).clamp(1.0, 10.0); if p.zoom < 1.05 { p.zoom = 1.0; } p.x = a - fx / p.zoom; p.y = b - fy / p.zoom; show(p);
            } else { let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); let w = r.right - r.left; resize(p, if up { w * 11 / 10 } else { w * 10 / 11 }); }
        }
        WM_LBUTTONDOWN => { let q = at(l); if q.y > head() { p.pull = Some(q); SetCapture(h); } }
        WM_MOUSEMOVE | 0xA0 => {
            if let (Some(o), WM_MOUSEMOVE) = (p.pull, m) { let q = at(l); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); p.x -= (q.x - o.x) as f32 / c.right.max(1) as f32 / p.zoom; p.y -= (q.y - o.y) as f32 / (c.bottom - head()).max(1) as f32 / p.zoom; p.pull = Some(q); show(p); }
            let on = m == WM_MOUSEMOVE && crate::glass::inside(&cross(), at(l).x, at(l).y); if on != p.hot { p.hot = on; InvalidateRect(h, null(), 0); if on { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } } if m != WM_MOUSEMOVE { return DefWindowProcW(h, m, w, l); }
        }
        0x2A3 => { p.hot = false; InvalidateRect(h, null(), 0); }
        WM_LBUTTONUP => { if p.pull.take().is_some() { ReleaseCapture(); } else { let q = at(l); if crate::glass::inside(&cross(), q.x, q.y) { DestroyWindow(h); } } }
        WM_CAPTURECHANGED => p.pull = None,
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            let m = CreatePopupMenu(); use crate::helper::add; add(m, 1, "Go to the window"); add(m, 2, "See-through"); if p.pale { CheckMenuItem(m, 2, MF_CHECKED); } if p.zoom > 1.0 { add(m, 3, "Show the whole window"); } add(m, 0, ""); add(m, 4, "Close"); let mut q = zeroed(); GetCursorPos(&mut q); SetForegroundWindow(h); let id = TrackPopupMenuEx(m, TPM_RETURNCMD, q.x, q.y, h, null()); DestroyMenu(m);
            match id { 1 => back(p), 2 => { p.pale = !p.pale; SetLayeredWindowAttributes(h, 0, if p.pale { 150 } else { 255 }, LWA_ALPHA); } 3 => { p.zoom = 1.0; show(p); } 4 => { DestroyWindow(h); } _ => {} }
        }
        WM_TIMER => { if IsWindow(p.src) == 0 { DestroyWindow(h); return 0; } if measure(p) { let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let w = c.right; resize(p, w); show(p); } let n = named(p); if n != p.name { p.name = n; InvalidateRect(h, null(), 0); } if w == 2 { KillTimer(h, 2); calm(); } }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let t = head(); let (b, _) = dib(c.right.max(1), t); let x = cross(); fill(b, rc(0, 0, c.right, t), 0x1b1311); if p.hot { fill(b, x, 0x3c3cf0); }
            text(b, font(px(12), 400), &p.name, rc(px(10), 0, x.left - px(4), t), 0xe6e6e6, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX); text(b, font(px(10), 0), &[0xE711], x, 0xffffff, DT_SINGLELINE | DT_VCENTER | DT_CENTER); BitBlt(dc, 0, 0, c.right, t, b, 0, 0, SRCCOPY); let o = GetCurrentObject(b, OBJ_BITMAP as u32); DeleteDC(b); DeleteObject(o); fill(dc, rc(0, t, c.right, c.bottom), 0x1b1311); EndPaint(h, &ps);
        }
        WM_DPICHANGED => { p.dpi = (w & 0xffff) as i32; let r = &*(l as *const RECT); let (w, hh) = fit(p, r.right - r.left); SetWindowPos(h, null_mut(), r.left, r.top, w, hh, SWP_NOZORDER | SWP_NOACTIVATE); }
        WM_KEYDOWN if w == VK_ESCAPE as usize => { DestroyWindow(h); }
        WM_ERASEBKGND => return 1, WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize, WM_DESTROY => { DwmUnregisterThumbnail(p.pic); PostQuitMessage(0); } _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// `--pip window`. The same window again closes its picture.
pub unsafe fn run(src: HWND) {
    let c = uz("FeatherPip"); if IsWindow(src) == 0 { return; } let mut n = 0; let mut old = null_mut(); loop { old = FindWindowExW(null_mut(), old, c.as_ptr(), null()); if old.is_null() { break; } n += 1; if GetWindowLongPtrW(old, GWLP_USERDATA) == src as isize { PostMessageW(old, WM_CLOSE, 0, 0); return; } }
    no_typing(); let hi = GetModuleHandleW(null()); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.hInstance = hi; wc.lpszClassName = c.as_ptr(); wc.style = CS_DBLCLKS; wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc); let s = screen(src);
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, c.as_ptr(), uz("Live picture").as_ptr(), WS_POPUP, s.left, s.top, 10, 10, null_mut(), null_mut(), hi, null()); if h.is_null() { return; } SetWindowLongPtrW(h, GWLP_USERDATA, src as isize); SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA); let v = 2i32; DwmSetWindowAttribute(h, 33, &v as *const _ as _, 4);
    let mut pic = 0; if DwmRegisterThumbnail(h, src, &mut pic) < 0 { DestroyWindow(h); crate::helper::message("Windows gives no live picture of this window."); return; }
    P0 = Box::into_raw(Box::new(Pip { h, src, pic, size: SIZE { cx: 16, cy: 9 }, zoom: 1.0, x: 0.5, y: 0.5, hot: false, pale: false, pull: None, name: vec![], dpi: GetDpiForWindow(h).max(96) as i32 })); let p = &mut *P0; measure(p); p.name = named(p);
    // At the bottom right; the next ones a little further up.
    let (w, t) = fit(p, px(400)); let gap = px(16); let up = n * (head() + gap); SetWindowPos(h, HWND_TOPMOST, s.right - w - gap, (s.bottom - t - gap - up).max(s.top), w, t, SWP_NOACTIVATE | SWP_SHOWWINDOW); show(p); SetTimer(h, 1, 1000, None); SetTimer(h, 2, 3000, None);
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { DispatchMessageW(&m); }
}
