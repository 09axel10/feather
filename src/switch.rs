//! Alt+Tab: a sheet of glass with live pictures of the open windows. It lives in the taskbar because it must be there at once, but its
//! window and pictures exist only while it is open.
use crate::{bar, glass::{self, font, inside, pal, rc, Canvas}, rt::*};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::LibraryLoader::GetModuleHandleW, UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

/// To the taskbar's main window: move on by wparam (opens the sheet), another key, Alt was let go.
pub const WM_STEP: u32 = WM_APP + 40;
pub const WM_KEY: u32 = WM_APP + 41;
pub const WM_END: u32 = WM_APP + 42;
/// Win+Tab: the same sheet, but it stays until something is picked.
pub const WM_VIEW: u32 = WM_APP + 43;
struct Card { no: usize, h: HWND, title: W, icon: Vec<u32>, pic: isize, r: RECT }
/// `up`: Alt+Tab is on, as the keyboard hook sees it. `order`: windows by last use.
/// `desks`: how many desktops the row on top shows (0: none), `grab`: the window being dragged onto one; `hot` counts them from ROW on.
/// `find`: what was typed, and `rest` the windows it does not fit.
struct Sw { h: HWND, live: HWND, cards: Vec<Card>, rest: Vec<Card>, find: W, sel: usize, up: bool, stay: bool, order: Vec<HWND>, at: (i32, i32), size: (i32, i32), mon: RECT, dpi: i32, hot: usize, desks: usize, grab: HWND }
const ROW: usize = 1000;
static mut S: Sw = Sw { h: null_mut(), live: null_mut(), cards: vec![], rest: vec![], find: vec![], sel: 0, up: false, stay: false, order: vec![], at: (0, 0), size: (0, 0), mon: RECT { left: 0, top: 0, right: 0, bottom: 0 }, dpi: 96, hot: usize::MAX, desks: 0, grab: null_mut() };
pub unsafe fn recent() -> &'static [HWND] { &(*(&raw const S)).order }
pub unsafe fn stays() -> bool { S.stay }
pub unsafe fn view() { if S.stay && !S.h.is_null() { step(1, 0); return; } if !S.h.is_null() { return; } S.up = true; S.stay = true; S.desks = bar::desk_count(); step(0, 0); if S.h.is_null() { S.stay = false; } else { SetTimer(S.h, 1, 60, None); } }
pub unsafe fn front() -> HWND { S.order.first().copied().unwrap_or(null_mut()) }
pub unsafe fn noted(h: HWND) { if h.is_null() { return; } S.order.retain(|&o| o != h && IsWindow(o) != 0); S.order.insert(0, h); }
/// From the keyboard hook: true if the key belongs to the switcher.
pub unsafe fn keys(main: HWND, v: u16, down: bool, alt: bool) -> bool {
    if v == VK_TAB && down && alt && GetAsyncKeyState(VK_CONTROL as i32) >= 0 {
        if !S.up { S.up = true; // Without another key in between, letting Alt go would open the menu of the program in front.
            let mut i: [INPUT; 2] = zeroed(); for (q, f) in i.iter_mut().zip([0, KEYEVENTF_KEYUP]) { q.r#type = INPUT_KEYBOARD; q.Anonymous.ki.wVk = 0xE8; q.Anonymous.ki.dwFlags = f; } SendInput(2, i.as_ptr(), size_of::<INPUT>() as i32); }
        PostMessageW(main, WM_STEP, if GetAsyncKeyState(VK_SHIFT as i32) < 0 { usize::MAX } else { 1 }, 0); return true;
    }
    if !S.up { return false; }
    // While it stays, only its own keys are taken: nothing together with Win, Ctrl or Alt.
    if S.stay && v != VK_TAB && (alt || [VK_LWIN, VK_RWIN, VK_CONTROL].iter().any(|&k| GetAsyncKeyState(k as i32) < 0)) { return false; } if S.stay && matches!(v, VK_MENU | VK_LMENU | VK_RMENU) { return false; }
    if matches!(v, VK_MENU | VK_LMENU | VK_RMENU) { if !down { S.up = false; PostMessageW(main, WM_END, 0, 0); } return false; }
    if matches!(v, VK_ESCAPE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE | VK_RETURN | VK_TAB | VK_BACK | VK_SPACE | 0x30..=0x39 | 0x41..=0x5A) { if down { PostMessageW(main, WM_KEY, v as usize, 0); } return true; } false
}
fn px(v: i32) -> i32 { unsafe { v * S.dpi / 96 } }
unsafe fn cols() -> i32 { let n = S.cards.len() as i32; let most = ((S.mon.right - S.mon.left - px(80)) / px(320)).max(1); let mut c = n.min(most); if n > most { while c > 1 && (n + c - 2) / (c - 1) == (n + c - 1) / c { c -= 1; } } c.max(1) }
unsafe fn open() -> bool {
    let all = bar::windows(); if all.is_empty() && S.desks < 2 { return false; } let mut v: Vec<HWND> = S.order.iter().copied().filter(|h| all.contains(h)).collect(); v.extend(all.iter().filter(|h| !S.order.contains(h)));
    let mut p = zeroed(); GetCursorPos(&mut p); let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST); let (mut dx, mut dy) = (96, 96); GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut mi); S.dpi = dx as i32; S.mon = mi.rcMonitor;
    S.cards = v.into_iter().enumerate().map(|(no, h)| { let (title, icon) = bar::about(h); Card { no, h, title, icon, pic: 0, r: zeroed() } }).collect(); let fit = { let c = ((S.mon.right - S.mon.left - px(80)) / px(320)).max(1); let r = ((S.mon.bottom - S.mon.top - px(160)) / px(242)).max(1); (c * r) as usize }; S.cards.truncate(fit);
    S.h = glass::window("FeatherSwitch", proc, false); let c = uz("FeatherLive"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(DefWindowProcW); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); RegisterClassW(&wc);
    // Live pictures can't be drawn into a see-through window, so they go into an empty one lying exactly on top.
    S.live = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED, c.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), null_mut(), null()); SetLayeredWindowAttributes(S.live, 0, 255, LWA_ALPHA); place(); S.sel = 0; true
}
/// Room for what was typed.
unsafe fn head() -> i32 { (if S.find.is_empty() { 0 } else { px(40) }) + if S.desks > 0 { px(54) } else { 0 } }
/// The desktops, and a last one that makes another.
unsafe fn chips() -> usize { if S.desks == 0 { 0 } else { (S.desks + 1).min(crate::desks::MOST) } }
unsafe fn chip(i: usize) -> RECT { let w = px(132); let x = (S.size.0 - chips() as i32 * w) / 2 + i as i32 * w; rc(x + px(4), px(26 + 10), x + w - px(4), px(26 + 46)) }
/// Keeps only the windows with `t` in their title. A letter that would leave none is not taken.
unsafe fn narrow(t: W) {
    let mut all: Vec<Card> = S.cards.drain(..).chain(S.rest.drain(..)).collect(); all.sort_by_key(|c| c.no); let fits = |c: &Card, t: &W| t.is_empty() || low(&c.title).windows(t.len()).any(|w| w == &t[..]); let t = if all.iter().any(|c| fits(c, &t)) { t } else { S.find.clone() };
    for c in all { if fits(&c, &t) { S.cards.push(c); } else { if c.pic != 0 { let mut d: DWM_THUMBNAIL_PROPERTIES = zeroed(); d.dwFlags = DWM_TNP_VISIBLE; DwmUpdateThumbnailProperties(c.pic, &d); } S.rest.push(c); } } S.find = t; S.sel = 0; S.hot = usize::MAX; place(); draw(false);
}
/// Finds a place for each card and for its live picture.
unsafe fn place() {
    let n = S.cards.len() as i32; let c = cols(); let rows = (n + c - 1) / c; let e = px(26); let wide = c * px(320) + px(20); let (w, h) = (wide.max(chips() as i32 * px(132) + px(40)), rows * px(242) + px(20) + head()); S.size = (w + 2 * e, h + 2 * e); S.at = ((S.mon.left + S.mon.right - S.size.0) / 2, (S.mon.top + S.mon.bottom - S.size.1) / 2);
    SetWindowPos(S.live, HWND_TOPMOST, S.at.0, S.at.1, S.size.0, S.size.1, SWP_NOACTIVATE);
    for (i, k) in S.cards.iter_mut().enumerate() {
        let i = i as i32; let row = i / c; let short = if row == rows - 1 { (c - (n - row * c)) * px(320) / 2 } else { 0 }; let (x, y) = (e + (w - wide) / 2 + px(16) + short + (i % c) * px(320), e + px(12) + head() + row * px(242)); k.r = rc(x, y, x + px(308), y + px(234));
        if k.pic == 0 && DwmRegisterThumbnail(S.live, k.h, &mut k.pic) < 0 { k.pic = 0; } if k.pic == 0 { continue; } let mut z: SIZE = zeroed(); DwmQueryThumbnailSourceSize(k.pic, &mut z); if z.cx < 1 || z.cy < 1 { continue; }
        let (aw, ah) = (px(292), px(184)); let f = (aw as f32 / z.cx as f32).min(ah as f32 / z.cy as f32); let (tw, th) = ((z.cx as f32 * f) as i32, (z.cy as f32 * f) as i32); let (tx, ty) = (x + px(8) + (aw - tw) / 2, y + px(40) + (ah - th) / 2);
        let mut d: DWM_THUMBNAIL_PROPERTIES = zeroed(); d.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE; d.rcDestination = rc(tx, ty, tx + tw, ty + th); d.fVisible = 1; DwmUpdateThumbnailProperties(k.pic, &d);
    }
}
unsafe fn cross(r: &RECT) -> RECT { rc(r.right - px(34), r.top + px(6), r.right - px(8), r.top + px(32)) }
unsafe fn draw(first: bool) {
    let k = pal(); let mut c = Canvas::new(S.size.0, S.size.1, S.at.0, S.at.1, S.mon); let e = px(26); let r = rc(e, e, S.size.0 - e, S.size.1 - e); c.glass(&r, px(28), px(24));
    if !S.find.is_empty() { c.mid(font(px(15), 600), &S.find, &rc(r.left, r.top + head() - px(30), r.right, r.top + head() + px(4)), k.text); }
    for i in 0..chips() { let r = chip(i); let here = i + 1 == crate::desks::now(); c.fill(&r, px(12), k.ink, if here || S.hot == ROW + i { k.hot } else { k.card }); if here { c.ring(&r, px(12), px(2) as f32, k.accent, 256); } let t = if i == S.desks { String::from("New desktop") } else { match crate::desks::open(i + 1) { 0 => format!("Desktop {}", i + 1), n => format!("Desktop {} ({})", i + 1, n) } }; c.mid(font(px(13), 600), &u(&t), &r, k.text); }
    for (i, a) in S.cards.iter().enumerate() {
        let r = a.r; let sel = i == S.sel; c.fill(&r, px(16), k.ink, if sel || i == S.hot { k.hot } else { k.card }); if sel { c.ring(&r, px(16), px(2) as f32, k.accent, 256); }
        let n = bar::icon_size(); c.pic(&a.icon, n, n, &rc(r.left + px(12), r.top + px(9), r.left + px(34), r.top + px(31)), 0, 256); c.line(font(px(13), 600), &a.title, &rc(r.left + px(42), r.top + px(4), r.right - px(40), r.top + px(36)), k.text);
        let q = cross(&r); if sel || i == S.hot { c.mid(font(px(11), 0), &[0xE711], &q, k.text); } else if i < 9 { c.mid(font(px(12), 400), &u(&format!("{}", i + 1)), &q, k.dim); }
        if a.pic == 0 || IsIconic(a.h) != 0 { c.pic(&a.icon, n, n, &rc((r.left + r.right) / 2 - px(24), r.top + px(108), (r.left + r.right) / 2 + px(24), r.top + px(156)), 0, 256); }
    }
    if first { let m = (r.top + r.bottom) / 2; glass::grow(S.h, &c, &rc(r.left + (r.right - r.left) / 8, m - (r.bottom - r.top) * 3 / 8, r.right - (r.right - r.left) / 8, m + (r.bottom - r.top) * 3 / 8), &r, px(28), px(24)); SetWindowPos(S.live, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); } else { c.show(S.h, 255); }
}
/// `by` steps on; `row`: whole rows.
pub unsafe fn step(by: i32, row: i32) { let first = S.h.is_null(); if first && !open() { S.up = false; return; } let n = S.cards.len() as i32; if n == 0 { if first { draw(true); } return; } S.sel = (S.sel as i32 + by + row * cols()).rem_euclid(n) as usize; draw(first); if first && !S.up && !cfg!(feature = "hidden-desktop-tests") { end(true); } }
pub unsafe fn key(v: u16) { if S.h.is_null() { return; } match v { VK_LEFT => step(-1, 0), VK_RIGHT | VK_TAB => step(1, 0), VK_UP => step(0, -1), VK_DOWN => step(0, 1), VK_RETURN => { S.up = false; end(true); } VK_DELETE => shut(S.sel), VK_BACK => { let mut t = S.find.clone(); if t.pop().is_some() { narrow(t); } } 0x41..=0x5A | 0x30 => { let mut t = S.find.clone(); if v != 0x30 || !t.is_empty() { t.push(if v == 0x30 { v } else { v + 32 }); narrow(t); } } VK_SPACE => if !S.find.is_empty() { let mut t = S.find.clone(); t.push(32); narrow(t); }, 0x31..=0x39 => { let i = v as usize - 0x31; if i < S.cards.len() { S.sel = i; S.up = false; end(true); } } _ => { S.up = false; end(false); } } }
unsafe fn shut(i: usize) { let Some(c) = S.cards.get(i) else { return }; PostMessageW(c.h, WM_CLOSE, 0, 0); if c.pic != 0 { DwmUnregisterThumbnail(c.pic); } S.cards.remove(i); if S.cards.is_empty() { if S.rest.is_empty() { S.up = false; end(false); } else { narrow(vec![]); } return; } S.sel = S.sel.min(S.cards.len() - 1); place(); draw(false); }
pub unsafe fn end(go: bool) {
    if S.stay { S.up = false; S.stay = false; } if S.h.is_null() { return; } let to = S.cards.get(S.sel).map_or(null_mut(), |c| c.h); for c in S.cards.drain(..).chain(S.rest.drain(..)) { if c.pic != 0 { DwmUnregisterThumbnail(c.pic); } } DestroyWindow(S.live); DestroyWindow(S.h); S.h = null_mut(); S.live = null_mut(); S.cards = vec![]; S.rest = vec![]; S.find = vec![]; S.hot = usize::MAX; S.desks = 0; S.grab = null_mut();
    if go && !to.is_null() { bar::activate(to); noted(to); }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); let at = || S.cards.iter().position(|c| inside(&c.r, x, y)); let top = || (0..chips()).find(|&i| inside(&chip(i), x, y));
    match m { WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        // It never gets the keyboard, so a click beside it has to be looked for.
        WM_TIMER => { let mut p = zeroed(); GetCursorPos(&mut p); let mut r = zeroed(); GetWindowRect(h, &mut r); if !cfg!(feature = "hidden-desktop-tests") && S.stay && !inside(&r, p.x, p.y) && (GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0) { end(false); } 0 } WM_MOUSEMOVE => { let n = at().or_else(|| top().map(|i| ROW + i)).unwrap_or(usize::MAX); if n != S.hot { S.hot = n; draw(false); } 0 } WM_LBUTTONDOWN => { S.grab = at().map_or(null_mut(), |i| S.cards[i].h); 0 }
        WM_LBUTTONUP if top().is_some() => { let n = top().unwrap_or(0) + 1; let g = core::mem::replace(&mut S.grab, null_mut()); if g.is_null() { end(false); bar::desk_to(n, null_mut()); } else if n != crate::desks::now() { bar::desk_give(g, n); if let Some(i) = S.cards.iter().position(|c| c.h == g) { let c = S.cards.remove(i); if c.pic != 0 { DwmUnregisterThumbnail(c.pic); } } S.desks = S.desks.max(n); S.sel = S.sel.min(S.cards.len().saturating_sub(1)); place(); draw(false); } 0 }
        WM_LBUTTONUP | WM_MBUTTONUP => { if let Some(i) = at() { if m == WM_MBUTTONUP || inside(&cross(&S.cards[i].r), x, y) { shut(i); } else { S.sel = i; S.up = false; end(true); } } 0 } _ => DefWindowProcW(h, m, w, l) }
}
