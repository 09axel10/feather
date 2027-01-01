//! Win+P: which screens show the picture.
use crate::{glass::{pal, rc}, rt::*, sheet::{self, Ui, View, BODY, BOLD, HEAD, SMALL}};
use windows_sys::Win32::{Devices::Display::*, UI::Input::KeyboardAndMouse::*};
/// Windows' number for each way, and what it is called.
const WAYS: [(u32, u16, &str, &str); 4] = [(1, 0xE7F4, "Main screen only", "The others go dark"), (2, 0xE8C8, "Duplicate", "The same picture on all"), (4, 0xE7F9, "Extend", "One desktop across all"), (8, 0xEBC6, "Second screen only", "The main screen goes dark")];
struct Beam { now: u32, sel: usize, bad: bool }
unsafe fn now() -> u32 { let (mut p, mut m, mut t) = (0, 0, 0); if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut p, &mut m) != 0 { return 0; } let mut a: Vec<DISPLAYCONFIG_PATH_INFO> = vec![zeroed(); p as usize]; let mut b: Vec<DISPLAYCONFIG_MODE_INFO> = vec![zeroed(); m as usize]; if QueryDisplayConfig(QDC_DATABASE_CURRENT, &mut p, a.as_mut_ptr(), &mut m, b.as_mut_ptr(), &mut t) != 0 { return 0; } t as u32 }
impl Beam { unsafe fn go(&mut self, i: usize) {
    let Some(w) = WAYS.get(i) else { return }; self.sel = i; if w.0 != self.now {
        // The tests only note what would have been done.
        let ok = if cfg!(feature = "hidden-desktop-tests") { crate::ini::save("beam.ini", &[("way", u(&format!("{}", w.0)))]); true } else { SetDisplayConfig(0, null(), 0, null(), SDC_APPLY | w.0) == 0 };
        if !ok { self.bad = true; sheet::again(); return; } } sheet::close();
} }
impl View for Beam {
    fn size(&mut self) -> (i32, i32) { (340, 318) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.text(HEAD, &u("Screens"), &g.r(24, 12, 320, 44), k.text);
        for (i, w) in WAYS.iter().enumerate() { let t = 52 + i as i32 * 56; let r = g.r(14, t, 326, t + 52); g.row(&r, 14, 100 + i as u32, i == self.sel); if i == self.sel { unsafe { g.c.ring(&r, p(14), p(2) as f32, k.accent, 256); } } let on = w.0 == self.now;
            g.sym(20, w.1, &rc(r.left + p(8), r.top, r.left + p(52), r.bottom), if on { k.accent } else { k.text }); g.text(BOLD, &u(w.2), &rc(r.left + p(60), r.top + p(6), r.right - p(40), r.top + p(28)), k.text); g.text(SMALL, &u(w.3), &rc(r.left + p(60), r.top + p(26), r.right - p(40), r.bottom - p(4)), k.dim); if on { g.sym(14, 0xE73E, &rc(r.right - p(40), r.top, r.right - p(10), r.bottom), k.accent); } }
        g.text(BODY, &u(if self.bad { "Windows could not do that with these screens" } else { "" }), &g.r(24, 280, 320, 312), k.dim);
    }
    fn click(&mut self, id: u32, _: bool) { if id >= 100 { unsafe { self.go(id as usize - 100); } } }
    fn key(&mut self, k: u16) -> bool { match k { VK_DOWN | VK_TAB | 0x50 => self.sel = (self.sel + 1) % 4, VK_UP => self.sel = (self.sel + 3) % 4, 0x31..=0x34 => unsafe { self.go(k as usize - 0x31) }, VK_RETURN => unsafe { self.go(self.sel) }, _ => return false } true }
}
pub unsafe fn run(x: i32, y: i32, w: i32) { sheet::run("FeatherBeam", x, y, w, false, || { let n = now(); Box::new(Beam { now: n, sel: WAYS.iter().position(|w| w.0 == n).unwrap_or(0), bad: false }) }); }
