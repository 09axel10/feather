//! What all floating panels share: the glass sheet itself, buttons, a text field, keyboard and mouse. A panel is a process of its own that
//! ends when it closes. Panels describe themselves in units of 1/96 inch from their top left corner; scaling happens here.
use crate::{glass::{self, font, inside, pal, rc, width, Canvas}, rt::*, theme};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, System::{Com::*, DataExchange::*, Memory::*}, UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

pub trait View {
    fn size(&mut self) -> (i32, i32);
    fn draw(&mut self, g: &mut Ui);
    /// `id` is 0 for a click beside everything.
    fn click(&mut self, _id: u32, _right: bool) {}
    /// True if the key was used.
    fn key(&mut self, _k: u16) -> bool { false }
    fn ch(&mut self, _c: u16) {}
    fn wheel(&mut self, _id: u32, _d: i32) {}
    /// Pressing on a part for which this gives true keeps sending positions (0-1000 across it) until the button is let go.
    fn drags(&self, _id: u32) -> bool { false }
    fn drag(&mut self, _id: u32, _at: i32, _end: bool) {}
    /// One step of a movement; false when it has ended.
    fn tick(&mut self) -> bool { false }
    fn msg(&mut self, _m: u32, _w: usize, _l: isize) {}
}
struct Sheet { h: HWND, dpi: i32, mon: RECT, body: RECT, hits: Vec<(RECT, u32)>, hot: u32, down: u32, track: bool, keep: bool, dirty: bool, below: bool }
static mut S: Sheet = Sheet { h: null_mut(), dpi: 96, mon: RECT { left: 0, top: 0, right: 0, bottom: 0 }, body: RECT { left: 0, top: 0, right: 0, bottom: 0 }, hits: vec![], hot: 0, down: 0, track: false, keep: false, dirty: false, below: false };
static mut V: Option<Box<dyn View>> = None;
const EDGE: i32 = 26;
fn px(v: i32) -> i32 { unsafe { v * S.dpi / 96 } }
pub fn window() -> HWND { unsafe { S.h } }
pub fn close() { unsafe { PostMessageW(S.h, WM_CLOSE, 0, 0); } }
pub fn timer(id: usize, ms: u32) { unsafe { SetTimer(S.h, id, ms, None); } }
/// Starts a movement: `tick` is called until it gives false.
pub fn moving() { timer(1, 10); }
/// Draws again after the current message.
pub fn again() { unsafe { S.dirty = true; } }
pub fn rounded(v: i32) -> i32 { px(v) }

/// Text is one of these sizes: size and weight.
pub const BODY: (i32, i32) = (13, 400);
pub const BOLD: (i32, i32) = (13, 600);
pub const SMALL: (i32, i32) = (12, 400);
pub const HEAD: (i32, i32) = (15, 600);
pub struct Ui { pub c: Canvas, pub hot: u32, pub down: u32, hits: Vec<(RECT, u32)> }
impl Ui {
    pub fn r(&self, l: i32, t: i32, r: i32, b: i32) -> RECT { let m = px(EDGE); rc(m + px(l), m + px(t), m + px(r), m + px(b)) }
    pub fn hit(&mut self, r: RECT, id: u32) { let k = self.c.clip; self.hits.push((rc(r.left.max(k.left), r.top.max(k.top), r.right.min(k.right), r.bottom.min(k.bottom)), id)); }
    pub fn text(&mut self, f: (i32, i32), t: &[u16], r: &RECT, c: u32) { unsafe { self.c.line(font(px(f.0), f.1), t, r, c); } }
    pub fn mid(&mut self, f: (i32, i32), t: &[u16], r: &RECT, c: u32) { unsafe { self.c.mid(font(px(f.0), f.1), t, r, c); } }
    pub fn right(&mut self, f: (i32, i32), t: &[u16], r: &RECT, c: u32) { unsafe { self.c.text(font(px(f.0), f.1), t, r, c, 256, DT_SINGLELINE | DT_VCENTER | DT_RIGHT); } }
    pub fn wrap(&mut self, f: (i32, i32), t: &[u16], r: &RECT, c: u32) { unsafe { self.c.text(font(px(f.0), f.1), t, r, c, 256, DT_WORDBREAK | DT_EDITCONTROL); } }
    /// Width in pixels.
    pub fn wide(&self, f: (i32, i32), t: &[u16]) -> i32 { unsafe { width(font(px(f.0), f.1), t) } }
    pub fn sym(&mut self, size: i32, g: u16, r: &RECT, c: u32) { unsafe { self.c.mid(font(px(size), 0), &[g], r, c); } }
    pub fn fill(&mut self, r: &RECT, rad: i32, c: u32, a: u32) { unsafe { self.c.fill(r, px(rad), c, a); } }
    /// A lighter surface; brighter under the pointer if it can be clicked.
    pub fn card(&mut self, r: &RECT, rad: i32, id: u32) { let k = pal(); let a = if id != 0 && id == self.down { k.card + 6 } else if id != 0 && id == self.hot { k.hot } else { k.card }; self.fill(r, rad, k.ink, a); if id != 0 { self.hit(*r, id); } }
    /// Shows only something while the pointer is on it.
    pub fn row(&mut self, r: &RECT, rad: i32, id: u32, sel: bool) { let k = pal(); if sel || id == self.hot { self.fill(r, rad, k.ink, if id == self.hot { k.hot } else { k.card }); } self.hit(*r, id); }
    /// A round symbol button.
    pub fn button(&mut self, size: i32, g: u16, r: &RECT, id: u32) { self.row(r, 40, id, false); self.sym(size, g, r, pal().text); }
    /// A pill-shaped button with text; `on` fills it with the accent.
    pub fn pill(&mut self, t: &str, r: &RECT, id: u32, on: bool) { let k = pal(); if on { self.fill(r, 40, k.accent, if id == self.hot { 230 } else { 256 }); self.hit(*r, id); } else { self.card(r, 40, id); } self.mid(BOLD, &u(t), r, if on { k.on } else { k.text }); }
    /// A thick slider with a symbol in it; `v` is 0-100.
    pub fn slider(&mut self, g: u16, v: i32, r: &RECT, id: u32) {
        let k = pal(); let h = r.bottom - r.top; self.fill(r, 40, k.ink, k.card + if id == self.hot { 8 } else { 0 }); let e = r.left + h + (r.right - r.left - h) * v.clamp(0, 100) / 100; self.fill(&rc(r.left, r.top, e, r.bottom), 40, k.accent, 256); self.sym(16, g, &rc(r.left, r.top, r.left + h, r.bottom), k.on);
        self.right(BOLD, &u(&format!("{}", v)), &rc(r.left, r.top, r.right - px(16), r.bottom), if v > 90 { k.on } else { k.dim }); self.hit(*r, id);
    }
    pub fn field(&mut self, f: &Field, hint: &str, g: u16, r: &RECT) {
        let k = pal(); let h = r.bottom - r.top; self.fill(r, 40, k.ink, k.card); self.sym(14, g, &rc(r.left + px(2), r.top, r.left + h, r.bottom), k.dim); let l = r.left + h + px(2); let q = rc(l, r.top, r.right - px(14), r.bottom); let c = self.wide(BODY, &f.text[..f.at.min(f.text.len())]); let off = (c - (q.right - q.left) + px(4)).max(0);
        let old = self.c.clip; self.c.clip = q; if f.text.is_empty() { self.text(BODY, &u(hint), &rc(q.left + px(4), q.top, q.right, q.bottom), k.dim); } else { let w = self.wide(BODY, &f.text); if f.all { self.fill(&rc(l, r.top + px(8), l + w + px(2), r.bottom - px(8)), 4, k.accent, 120); } self.text(BODY, &f.text, &rc(l - off, r.top, l - off + w + px(8), r.bottom), k.text); }
        self.c.clip = old; if !f.off { self.fill(&rc(l + c - off, r.top + px(10), l + c - off + px(1).max(1) + 1, r.bottom - px(10)), 1, k.accent, 256); }
    }
    /// A thin bar at the right that shows how far a list is scrolled.
    pub fn thumb(&mut self, r: &RECT, all: i32, at: i32) { let h = r.bottom - r.top; if all <= h { return; } let g = (h * h / all).max(px(24)); let y = r.top + (h - g) * at.clamp(0, all - h) / (all - h).max(1); self.fill(&rc(r.right - px(4), y, r.right, y + g), 2, pal().ink, 60); }
    pub fn clip(&mut self, r: Option<RECT>) { match r { Some(r) => self.c.clip = r, None => self.c.no_clip() } }
}

/// One line of typing. `off`: does not have the keyboard.
#[derive(Default)] pub struct Field { pub text: W, pub at: usize, pub all: bool, pub off: bool }
impl Field {
    fn drop_all(&mut self) { if self.all { self.text.clear(); self.at = 0; self.all = false; } }
    /// True if the text changed.
    pub fn ch(&mut self, c: u16) -> bool {
        match c {
            8 => { if self.all { self.drop_all(); } else if self.at > 0 { self.at -= 1; self.text.remove(self.at); } else { return false; } }
            127 => { if self.all { self.drop_all(); } while self.at > 0 && self.text[self.at - 1] == 32 { self.at -= 1; self.text.remove(self.at); } while self.at > 0 && self.text[self.at - 1] != 32 { self.at -= 1; self.text.remove(self.at); } }
            1 => { self.all = !self.text.is_empty(); again(); return false; }
            22 => { let t: W = unsafe { pasted() }; self.drop_all(); for c in t.into_iter().filter(|&c| c >= 32).take(500) { self.text.insert(self.at, c); self.at += 1; } }
            0..=31 => return false,
            c => { self.drop_all(); if self.text.len() < 500 { self.text.insert(self.at, c); self.at += 1; } }
        }
        again(); true
    }
    /// Moves the caret; true if the key was used.
    pub fn key(&mut self, k: u16) -> bool { let n = self.text.len(); match k { VK_LEFT if n > 0 => self.at = self.at.saturating_sub(1), VK_RIGHT if n > 0 => self.at = (self.at + 1).min(n), VK_HOME => self.at = 0, VK_END => self.at = n, VK_DELETE if self.all => self.drop_all(), VK_DELETE if self.at < n => { self.text.remove(self.at); } _ => return false } self.all = false; again(); true }
    pub fn take(&mut self) -> W { self.at = 0; self.all = false; core::mem::take(&mut self.text) }
}
unsafe fn pasted() -> W { if OpenClipboard(S.h) == 0 { return vec![]; } let h = GetClipboardData(13); let mut v = vec![]; if !h.is_null() { let p = GlobalLock(h as _) as *const u16; if !p.is_null() { v = from_ptr(p); GlobalUnlock(h as _); } } CloseClipboard(); v }

unsafe fn frame() -> (Canvas, RECT) {
    let m = px(EDGE); let b = S.body; let mut c = Canvas::new(b.right - b.left + 2 * m, b.bottom - b.top + 2 * m, b.left - m, b.top - m, S.mon); let r = rc(m, m, m + b.right - b.left, m + b.bottom - b.top); c.glass(&r, px(26), px(24));
    let mut g = Ui { c, hot: S.hot, down: S.down, hits: vec![] }; if let Some(v) = (*(&raw mut V)).as_mut() { v.draw(&mut g); } g.c.no_clip(); S.hits = g.hits; S.dirty = false;
    if cfg!(feature = "hidden-desktop-tests") { let mut c = [0u16; 40]; let n = GetClassNameW(S.h, c.as_mut_ptr(), 40); let t: String = S.hits.iter().map(|(r, i)| format!("{} {} {}\n", i, (r.left + r.right) / 2, (r.top + r.bottom) / 2)).collect(); crate::fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &cat(&[&c[..n as usize], &u(".txt")])), t.as_bytes()); }
    (g.c, r)
}
unsafe fn draw() { let (c, _) = frame(); c.show(S.h, 255); }
/// After the panel's own size has changed: grows or shrinks away from the edge that is next to the bar.
pub fn resize() { unsafe { if let Some(v) = (*(&raw mut V)).as_mut() { let (w, h) = v.size(); let c = (S.body.left + S.body.right) / 2; let t = if S.below { S.body.top } else { S.body.bottom - px(h) }; S.body = rc(c - px(w) / 2, t, c - px(w) / 2 + px(w), t + px(h)); } again(); } }
fn part(x: i32, y: i32) -> u32 { unsafe { S.hits.iter().rev().find(|h| inside(&h.0, x, y)).map_or(0, |h| h.1) } }
unsafe fn slide(v: &mut Box<dyn View>, x: i32, end: bool) { if let Some(r) = S.hits.iter().find(|h| h.1 == S.down).map(|h| h.0) { let k = r.bottom - r.top; v.drag(S.down, ((x - r.left - k / 2) * 1000 / (r.right - r.left - k).max(1)).clamp(0, 1000), end); S.dirty = true; } }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(v) = (*(&raw mut V)).as_mut() else { return DefWindowProcW(h, m, w, l) }; if S.h.is_null() { return DefWindowProcW(h, m, w, l); } let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    match m {
        WM_MOUSEMOVE => { if S.down != 0 && v.drags(S.down) { slide(v, x, false); } else { let p = part(x, y); if p != S.hot { S.hot = p; S.dirty = true; } } if !S.track { S.track = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } }
        windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => { S.track = false; S.hot = 0; S.dirty = true; }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { S.down = part(x, y); S.dirty = true; if S.down == 0 { if S.keep { ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0); let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); let e = px(EDGE); S.body = rc(r.left + e, r.top + e, r.right - e, r.bottom - e); } } else { SetCapture(h); if v.drags(S.down) { slide(v, x, false); } } }
        WM_LBUTTONUP => { let d = S.down; if d != 0 && v.drags(d) { slide(v, x, true); } S.down = 0; ReleaseCapture(); if d == part(x, y) && !v.drags(d) { v.click(d, false); } S.dirty = true; }
        WM_RBUTTONUP => { let p = part(x, y); v.click(p, true); S.dirty = true; }
        WM_MOUSEWHEEL => { v.wheel(S.hot, (w >> 16) as i16 as i32 / 120); S.dirty = true; }
        WM_CHAR => { v.ch(w as u16); }
        WM_KEYDOWN => { if v.key(w as u16) { S.dirty = true; } else if w == VK_ESCAPE as usize { DestroyWindow(h); return 0; } }
        WM_ACTIVATE => { if w & 0xffff == 0 && !S.keep { PostMessageW(h, WM_CLOSE, 0, 0); } }
        WM_TIMER if w == 1 => { KillTimer(h, 1); if v.tick() { SetTimer(h, 1, 10, None); } S.dirty = true; }
        WM_TIMER | WM_APP..=0xBFFF => { v.msg(m, w, l); }
        WM_CLOSE => { if !S.keep { glass::fade(h); } DestroyWindow(h); return 0; }
        WM_DESTROY => { S.h = null_mut(); PostQuitMessage(0); return 0; }
        _ => return DefWindowProcW(h, m, w, l),
    }
    if S.dirty && !S.h.is_null() { draw(); } 0
}
/// Shows a panel above the part of the bar at `x`, `y` that is `w` wide (below it in the upper half of the screen), or closes it if it is open. `keep`: a window that stays, in the middle of the screen.
pub unsafe fn run(class: &str, x: i32, y: i32, w: i32, keep: bool, view: impl FnOnce() -> Box<dyn View>) {
    let old = FindWindowW(uz(class).as_ptr(), null()); if !old.is_null() { if keep { SetForegroundWindow(old); } else { PostMessageW(old, WM_CLOSE, 0, 0); } return; } if matches!(class, "FeatherBeam" | "FeatherSnap") { no_typing(); } else { plain_typing(); } // Only some panels talk to parts of Windows that need this.
    if !matches!(class, "FeatherBeam" | "FeatherSnap" | "FeatherCode" | "FeatherClips" | "FeatherGo" | "FeatherStart") { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); } if theme::system_dark() { theme::dark_menus(); }
    let mut at = POINT { x: x + w / 2, y: y - 1 }; if keep { GetCursorPos(&mut at); } let mon = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST); let (mut dx, mut dy) = (96, 96); GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(mon, &mut mi);
    S.dpi = dx as i32; S.mon = mi.rcMonitor; S.keep = keep; let h = glass::window(class, proc, true); if h.is_null() { return; } if keep { SetWindowLongW(h, GWL_EXSTYLE, (WS_EX_LAYERED | WS_EX_APPWINDOW) as i32); }
    S.h = h; V = Some(view()); let Some(v) = (*(&raw mut V)).as_mut() else { return }; let (bw, bh) = v.size(); let (bw, bh) = (px(bw), px(bh)); let m = mi.rcMonitor; S.below = !keep && y - m.top < m.bottom - y;
    let (l, b) = if keep { ((m.left + m.right - bw) / 2, (m.top + m.bottom + bh) / 2) } else { ((x + w / 2 - bw / 2).clamp(m.left + px(12), (m.right - bw - px(12)).max(m.left + px(12))), if S.below { (y + px(12) + bh).min(m.bottom - px(8)) } else { (y - px(12)).max(m.top + bh + px(8)).min(m.bottom) }) }; S.body = rc(l, b - bh, l + bw, b);
    let (c, r) = frame(); let mid = (r.left + r.right) / 2; let q = if keep { glass::inset(&r, px(24)) } else if S.below { rc(mid - bw / 4, r.top, mid + bw / 4, r.top + px(46)) } else { rc(mid - bw / 4, r.bottom - px(46), mid + bw / 4, r.bottom) }; glass::grow(h, &c, &q, &r, px(26), px(24)); drop(c); if keep { SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); } SetForegroundWindow(h); SetFocus(h);
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
/// Eases `at` towards `to`; true while there is still way to go.
pub fn ease(at: &mut f32, to: f32) -> bool { let d = to - *at; if (d < 0.6 && d > -0.6) || unsafe { !glass::moves() } { *at = to; return false; } *at += d * 0.26; true }
