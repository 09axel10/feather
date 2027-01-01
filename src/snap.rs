//! Win+Z: ways to divide the screen. Click a part to put the window there; right-click puts the other open windows into the rest as well.
use crate::{glass::{pal, rc}, rt::*, sheet::{self, Ui, View, HEAD, SMALL}};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

/// Parts in twelfths of the screen: left, top, right, bottom. On an upright screen they are turned.
const WAYS: [&[(i32, i32, i32, i32)]; 8] = [&[(0, 0, 6, 12), (6, 0, 12, 12)], &[(0, 0, 8, 12), (8, 0, 12, 12)], &[(0, 0, 4, 12), (4, 0, 12, 12)], &[(0, 0, 4, 12), (4, 0, 8, 12), (8, 0, 12, 12)],
    &[(0, 0, 3, 12), (3, 0, 9, 12), (9, 0, 12, 12)], &[(0, 0, 6, 12), (6, 0, 12, 6), (6, 6, 12, 12)], &[(0, 0, 6, 6), (6, 0, 12, 6), (0, 6, 6, 12), (6, 6, 12, 12)], &[(0, 0, 3, 12), (3, 0, 6, 12), (6, 0, 9, 12), (9, 0, 12, 12)]];
/// Puts the visible frame of a window exactly at `r`; Windows counts an unseen border around it too.
pub unsafe fn fit(h: HWND, r: &RECT, front: bool) {
    if IsIconic(h) != 0 || IsZoomed(h) != 0 { ShowWindow(h, SW_SHOWNOACTIVATE); } let (mut o, mut i): (RECT, RECT) = zeroed(); GetWindowRect(h, &mut o); if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut i as *mut _ as _, 16) < 0 { i = o; }
    let size = if GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME == 0 { SWP_NOSIZE } else { 0 } | if front { 0 } else { SWP_NOZORDER };
    SetWindowPos(h, null_mut(), r.left - (i.left - o.left), r.top - (i.top - o.top), r.right - r.left + (i.left - o.left) + (o.right - i.right), r.bottom - r.top + (i.top - o.top) + (o.bottom - i.bottom), size | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
}
struct Snap { wins: Vec<HWND>, work: RECT, tall: bool, sel: usize }
impl Snap {
    fn part(&self, w: usize, z: usize) -> (i32, i32, i32, i32) { let q = WAYS[w][z]; if self.tall { (q.1, q.0, q.3, q.2) } else { q } }
    /// Way and part of the n-th part of all.
    fn which(&self, mut n: usize) -> (usize, usize) { for (i, w) in WAYS.iter().enumerate() { if n < w.len() { return (i, n); } n -= w.len(); } (0, 0) }
    unsafe fn go(&self, w: usize, z: usize, all: bool) {
        let a = self.work; let at = |z: usize| { let q = self.part(w, z); let (x, y) = (|v: i32| a.left + (a.right - a.left) * v / 12, |v: i32| a.top + (a.bottom - a.top) * v / 12); rc(x(q.0), y(q.1), x(q.2), y(q.3)) };
        if all { for (h, k) in self.wins[1..].iter().zip((0..WAYS[w].len()).filter(|&k| k != z)) { if IsWindow(*h) != 0 { fit(*h, &at(k), true); } } } let h = self.wins[0]; if IsWindow(h) != 0 { fit(h, &at(z), true); SetForegroundWindow(h); } sheet::close();
    }
}
impl View for Snap {
    fn size(&mut self) -> (i32, i32) { if self.tall { (420, 366) } else { (596, 218) } }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let (w, h) = (if self.tall { 88 } else { 131 }, if self.tall { 134 } else { 60 }); let right = if self.tall { 396 } else { 572 }; g.text(HEAD, &u("Place the window"), &g.r(24, 12, right, 44), k.text); let mut n = 0;
        for i in 0..WAYS.len() { let (l, t) = (24 + (i as i32 % 4) * (w + 8), 52 + (i as i32 / 4) * (h + 12)); let c = g.r(l, t, l + w, t + h); let p = sheet::rounded;
            for z in 0..WAYS[i].len() { let q = self.part(i, z); let (x, y) = (|v: i32| c.left + (c.right - c.left) * v / 12, |v: i32| c.top + (c.bottom - c.top) * v / 12); let r = rc(x(q.0) + p(2), y(q.1) + p(2), x(q.2) - p(2), y(q.3) - p(2)); let id = 100 + i as u32 * 10 + z as u32; let on = g.hot == id || g.hot == 0 && self.sel == n; g.fill(&r, 7, if on { k.accent } else { k.ink }, if on { 256 } else { k.hot }); g.hit(r, id); n += 1; } }
        let b = self.size().1; g.text(SMALL, &u(if self.wins.len() > 1 { "Right-click: your other windows fill the rest" } else { "Click where it should go" }), &g.r(24, b - 34, right, b - 8), k.dim);
    }
    fn click(&mut self, id: u32, right: bool) { if id >= 100 { let (w, z) = ((id as usize - 100) / 10, (id as usize - 100) % 10); if w < WAYS.len() && z < WAYS[w].len() { unsafe { self.go(w, z, right); } } } }
    fn key(&mut self, k: u16) -> bool {
        let n: usize = WAYS.iter().map(|w| w.len()).sum(); let (w, z) = self.which(self.sel); let to = |w: usize, z: usize| WAYS[..w].iter().map(|w| w.len()).sum::<usize>() + z.min(WAYS[w].len() - 1);
        match k { VK_LEFT => self.sel = (self.sel + n - 1) % n, VK_RIGHT | VK_TAB => self.sel = (self.sel + 1) % n, VK_UP | VK_DOWN => self.sel = to((w + 4) % 8, z), 0x31..=0x38 => self.sel = to(k as usize - 0x31, 0), VK_RETURN => unsafe { self.go(w, z, GetKeyState(VK_SHIFT as i32) < 0); }, _ => return false } true
    }
}
/// `--snap <window> <others>...`: the first is placed, the others can fill the rest.
pub unsafe fn run(a: &[W]) {
    let wins: Vec<HWND> = a.iter().map(|w| num(w) as usize as HWND).filter(|&h| IsWindow(h) != 0).collect(); if wins.is_empty() { return; } let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(wins[0], MONITOR_DEFAULTTONEAREST), &mut m); let r = m.rcWork;
    sheet::run("FeatherSnap", r.left, r.top + 1, r.right - r.left, false, || Box::new(Snap { wins, work: r, tall: r.bottom - r.top > r.right - r.left, sel: 0 }));
}
