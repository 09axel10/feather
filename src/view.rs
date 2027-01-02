//! Picture viewer. Windows' own picture code decodes at the size that is shown, so a large photo costs as much memory as the window is large;
//! the whole picture is only read when zooming in. Files are never changed: what was cut, turned or mirrored is saved as a new one.
use crate::{fs::{self, DIR}, helper, rt::*, theme, ui};
use alloc::collections::BTreeMap;
use core::sync::atomic::{AtomicU32, Ordering::*};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, System::{Com::*, LibraryLoader::GetModuleHandleW}, UI::{Controls::WM_MOUSELEAVE, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

const KINDS: [&str; 13] = ["jpg", "jpeg", "jfif", "png", "gif", "bmp", "tif", "tiff", "ico", "webp", "heic", "heif", "avif"];
pub fn shows(p: &[u16]) -> bool { let e = ext(p); KINDS.iter().any(|k| is(e, k)) }
pub unsafe fn open(p: &[u16]) { let mut l = cat(&[&[34], &exe(), &u("\" --view \""), p, &[34, 0]]); crate::shell::launch(&mut l); }

/// `w`, `h`: of these pixels; `iw`, `ih`: of the picture itself, already turned.
pub struct Img { pub w: i32, pub h: i32, pub iw: i32, pub ih: i32, pub px: Vec<u32>, pub gen: u32 }
struct View { h: HWND, dir: W, names: Vec<W>, at: usize, img: Option<Img>, bad: bool, turn: u8, zoom: f32, off: (f32, f32), grab: Option<(i32, i32)>, tools: bool, hot: usize, track: bool, full: Option<WINDOWPLACEMENT>, asked: bool, font: HFONT, text: HFONT, dpi: i32, strip: bool, small: BTreeMap<W, Option<(i32, i32, Vec<u32>)>>, busy: bool, show: bool, cut: bool, crop: Option<[f32; 4]>, from: Option<(f32, f32, bool)>, facts: bool, lines: Vec<W>, film: Option<Film>, still: bool, tint: (bool, i32) }
static mut V: *mut View = null_mut();
static GEN: AtomicU32 = AtomicU32::new(0);
const WM_IMG: u32 = WM_APP + 1;
const WM_SMALL: u32 = WM_APP + 2;
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
const BACK: u32 = 0x101010;
const TOOLS: [(u16, &str); 8] = [(0xE72B, "prev"), (0xE72A, "next"), (0xE71F, "out"), (0xE8A3, "in"), (0xE7AD, "turn"), (0xE740, "full"), (0xE8B7, "folder"), (0xE74D, "delete")];

type Size = unsafe extern "system" fn(P, *mut u32, *mut u32) -> i32;
/// Turns pixels: quarter turns to the right, after mirroring them.
fn turned(px: Vec<u32>, w: i32, h: i32, turn: u8, flip: bool) -> (Vec<u32>, i32, i32) {
    if turn & 3 == 0 && !flip { return (px, w, h); } let (a, b) = (w as usize, h as usize); let (nw, nh) = if turn & 1 == 1 { (b, a) } else { (a, b) }; let mut o = vec![0u32; a * b];
    for y in 0..b { for x in 0..a { let sx = if flip { a - 1 - x } else { x }; let (i, j) = match turn & 3 { 1 => (b - 1 - y, x), 2 => (a - 1 - x, b - 1 - y), 3 => (y, a - 1 - x), _ => (x, y) }; o[j * nw + i] = px[y * a + sx]; } } (o, nw as i32, nh as i32)
}
/// Grey, and lighter or darker by tenths; what is white or black stays so.
fn tinted(px: &mut [u32], (grey, l): (bool, i32)) {
    if !grey && l == 0 { return; } for c in px { let a = (*c >> 24) as i32; let mut v = [(*c >> 16 & 255) as i32, (*c >> 8 & 255) as i32, (*c & 255) as i32]; if grey { v = [(v[0] * 77 + v[1] * 150 + v[2] * 29) >> 8; 3]; } if l != 0 { for x in &mut v { *x = if l > 0 { a - (a - *x).max(0) * (10 - l) / 10 } else { *x * (10 + l) / 10 }; } } *c = (a as u32) << 24 | (v[0] as u32) << 16 | (v[1] as u32) << 8 | v[2] as u32; }
}
/// Reads a picture no larger than `mw` x `mh`, the way its camera says it was held, plus `turn`: quarter turns, 4 to mirror it after that, 8 to keep what is see-through.
pub unsafe fn decode(path: &[u16], mw: i32, mh: i32, turn: u8) -> Option<Img> {
    const CLASS: windows_sys::core::GUID = guid(0xCACAF262, 0x9370, 0x4615, [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A]); const IID: windows_sys::core::GUID = guid(0xEC5EC8A9, 0xC395, 0x4314, [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70]); const PBGRA: windows_sys::core::GUID = guid(0x6FDDC324, 0x4E03, 0x4BFE, [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, 0x10]);
    struct Own(P); impl Drop for Own { fn drop(&mut self) { unsafe { release(self.0); } } } type Make = unsafe extern "system" fn(P, *mut P) -> i32; let mut p = null_mut();
    if CoCreateInstance(&CLASS, null_mut(), CLSCTX_INPROC_SERVER, &IID, &mut p) < 0 { return None; } let f = Own(p); let mut p = null_mut();
    if vt::<unsafe extern "system" fn(P, *const u16, *const c_void, u32, u32, *mut P) -> i32>(f.0, 3)(f.0, lp(path).as_ptr(), null(), GENERIC_READ, 0, &mut p) < 0 { return None; } let d = Own(p); let mut p = null_mut();
    if vt::<unsafe extern "system" fn(P, u32, *mut P) -> i32>(d.0, 13)(d.0, 0, &mut p) < 0 { return None; } let frame = Own(p);
    let (mut iw, mut ih) = (0u32, 0u32); if vt::<Size>(frame.0, 3)(frame.0, &mut iw, &mut ih) < 0 || iw == 0 || ih == 0 || iw > 1 << 20 || ih > 1 << 20 { return None; }
    let mut how = 1u16; let mut p = null_mut(); if vt::<Make>(frame.0, 8)(frame.0, &mut p) >= 0 { let q = Own(p); let mut v = [0u64; 3]; if vt::<unsafe extern "system" fn(P, *const u16, *mut u64) -> i32>(q.0, 5)(q.0, uz("System.Photo.Orientation").as_ptr(), v.as_mut_ptr()) >= 0 { if v[0] as u16 == 18 { how = v[1] as u16; } else { StructuredStorage::PropVariantClear(v.as_mut_ptr() as _); } } }
    let (t, flip) = match how { 2 => (0, true), 3 => (2, false), 4 => (2, true), 5 => (3, true), 6 => (1, false), 7 => (1, true), 8 => (3, false), _ => (0, false) }; let t = (t + turn) & 3; let (flop, clear) = (turn & 4 != 0, turn & 8 != 0);
    let (mw, mh) = if t & 1 == 1 { (mh, mw) } else { (mw, mh) }; let mut k = (mw as f32 / iw as f32).min(mh as f32 / ih as f32).min(1.0); let all = iw as f32 * ih as f32 * k * k; if all > 1.2e8 { k *= crate::glass::sqrt(1.2e8 / all); }
    let (w, h) = (((iw as f32 * k + 0.5) as i32).max(1), ((ih as f32 * k + 0.5) as i32).max(1)); let mut src = frame.0; let mut scaler = Own(null_mut());
    if (w as u32, h as u32) != (iw, ih) { if vt::<Make>(f.0, 11)(f.0, &mut scaler.0) < 0 || vt::<unsafe extern "system" fn(P, P, u32, u32, i32) -> i32>(scaler.0, 8)(scaler.0, src, w as u32, h as u32, 3) < 0 { return None; } src = scaler.0; }
    let mut conv = Own(null_mut()); if vt::<Make>(f.0, 10)(f.0, &mut conv.0) < 0 || vt::<unsafe extern "system" fn(P, P, *const windows_sys::core::GUID, i32, P, f64, i32) -> i32>(conv.0, 8)(conv.0, src, &PBGRA, 0, null_mut(), 0.0, 0) < 0 { return None; }
    let mut px = vec![0u32; w as usize * h as usize]; if vt::<unsafe extern "system" fn(P, *const c_void, u32, u32, *mut u8) -> i32>(conv.0, 7)(conv.0, null(), w as u32 * 4, (px.len() * 4) as u32, px.as_mut_ptr() as _) < 0 { return None; }
    // See-through parts lie on the window's own colour.
    if !clear { for c in &mut px { let a = 255 - (*c >> 24); if a != 0 { let b = (BACK & 255) * a / 255; *c += b << 16 | b << 8 | b; *c |= 0xff00_0000; } } }
    let (px, w, h) = turned(px, w, h, t, flip); let (px, w, h) = turned(px, w, h, 0, flop); let (iw, ih) = if t & 1 == 1 { (ih, iw) } else { (iw, ih) }; Some(Img { w, h, iw: iw as i32, ih: ih as i32, px, gen: 0 })
}
/// A moving GIF. Only the picture that is seen exists in full; the next one is made from it when it is due. The file is read into memory, so it can be deleted meanwhile.
struct Film { f: P, s: P, d: P, _b: Vec<u8>, n: u32, at: u32, w: i32, h: i32, px: Vec<u32>, back: Vec<u32>, last: [i32; 4], how: u32 }
impl Drop for Film { fn drop(&mut self) { unsafe { for p in [self.d, self.s, self.f] { if !p.is_null() { release(p); } } } } }
/// A number a GIF says about itself or one of its pictures.
unsafe fn said(from: P, slot: usize, what: &str) -> u32 {
    let mut q = null_mut(); if vt::<unsafe extern "system" fn(P, *mut P) -> i32>(from, slot)(from, &mut q) < 0 { return 0; } let mut v = [0u64; 3]; let r = vt::<unsafe extern "system" fn(P, *const u16, *mut u64) -> i32>(q, 5)(q, uz(what).as_ptr(), v.as_mut_ptr()); release(q); if r < 0 { return 0; }
    match v[0] as u16 { 17 => v[1] as u8 as u32, 18 => v[1] as u16 as u32, _ => { StructuredStorage::PropVariantClear(v.as_mut_ptr() as _); 0 } }
}
impl Film {
    unsafe fn open(p: &[u16]) -> Option<Film> {
        const CLASS: windows_sys::core::GUID = guid(0xCACAF262, 0x9370, 0x4615, [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A]); const IID: windows_sys::core::GUID = guid(0xEC5EC8A9, 0xC395, 0x4314, [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70]); let b = fs::read(p, 256 << 20)?; if !b.starts_with(b"GIF8") { return None; }
        let mut m = Film { f: null_mut(), s: null_mut(), d: null_mut(), _b: b, n: 0, at: 0, w: 0, h: 0, px: vec![], back: vec![], last: [0; 4], how: 0 }; if CoCreateInstance(&CLASS, null_mut(), CLSCTX_INPROC_SERVER, &IID, &mut m.f) < 0 { return None; }
        if vt::<unsafe extern "system" fn(P, *mut P) -> i32>(m.f, 14)(m.f, &mut m.s) < 0 || vt::<unsafe extern "system" fn(P, *const u8, u32) -> i32>(m.s, 16)(m.s, m._b.as_ptr(), m._b.len() as u32) < 0 || vt::<unsafe extern "system" fn(P, P, *const c_void, u32, *mut P) -> i32>(m.f, 4)(m.f, m.s, null(), 0, &mut m.d) < 0 { return None; }
        if vt::<unsafe extern "system" fn(P, *mut u32) -> i32>(m.d, 12)(m.d, &mut m.n) < 0 || m.n < 2 { return None; } (m.w, m.h) = (said(m.d, 8, "/logscrdesc/Width") as i32, said(m.d, 8, "/logscrdesc/Height") as i32); if m.w < 1 || m.h < 1 || m.w as i64 * m.h as i64 > 40_000_000 { return None; } m.px = vec![0; m.w as usize * m.h as usize]; Some(m)
    }
    /// Draws the next picture over the last one; how long it stays, in milliseconds.
    unsafe fn next(&mut self) -> Option<u32> {
        const PBGRA: windows_sys::core::GUID = guid(0x6FDDC324, 0x4E03, 0x4BFE, [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, 0x10]); struct Own(P); impl Drop for Own { fn drop(&mut self) { unsafe { release(self.0); } } } let w = self.w as usize;
        if self.at == 0 { self.px.fill(0); } else if self.how == 2 { let [l, t, r, b] = self.last; for y in t..b { self.px[y as usize * w + l as usize..y as usize * w + r as usize].fill(0); } } else if self.how == 3 && self.back.len() == self.px.len() { self.px.copy_from_slice(&self.back); }
        let mut p = null_mut(); if vt::<unsafe extern "system" fn(P, u32, *mut P) -> i32>(self.d, 13)(self.d, self.at, &mut p) < 0 { return None; } let f = Own(p); let (mut iw, mut ih) = (0u32, 0u32); if vt::<Size>(f.0, 3)(f.0, &mut iw, &mut ih) < 0 || iw == 0 || ih == 0 || iw > 65535 || ih > 65535 || iw as u64 * ih as u64 > 40_000_000 { return None; }
        let (l, t) = (said(f.0, 8, "/imgdesc/Left") as i32, said(f.0, 8, "/imgdesc/Top") as i32); self.how = said(f.0, 8, "/grctlext/Disposal"); let wait = said(f.0, 8, "/grctlext/Delay"); if self.how == 3 { self.back.clone_from(&self.px); } else { self.back = vec![]; }
        let mut p = null_mut(); if vt::<unsafe extern "system" fn(P, *mut P) -> i32>(self.f, 10)(self.f, &mut p) < 0 { return None; } let c = Own(p); if vt::<unsafe extern "system" fn(P, P, *const windows_sys::core::GUID, i32, P, f64, i32) -> i32>(c.0, 8)(c.0, f.0, &PBGRA, 0, null_mut(), 0.0, 0) < 0 { return None; }
        let mut q = vec![0u32; iw as usize * ih as usize]; if vt::<unsafe extern "system" fn(P, *const c_void, u32, u32, *mut u8) -> i32>(c.0, 7)(c.0, null(), iw * 4, (q.len() * 4) as u32, q.as_mut_ptr() as _) < 0 { return None; }
        let (r, b) = ((l + iw as i32).min(self.w), (t + ih as i32).min(self.h)); self.last = [l.min(r), t.min(b), r, b]; for y in t..b { let o = &mut self.px[y as usize * w..][..w]; let s = &q[(y - t) as usize * iw as usize..]; for x in l..r { let c = s[(x - l) as usize]; if c >> 24 != 0 { o[x as usize] = c; } } }
        self.at = (self.at + 1) % self.n; Some(if wait < 2 { 100 } else { wait * 10 })
    }
    /// The picture that is seen, turned like the window shows it. `clear`: what is see-through stays so.
    fn seen(&self, turn: u8, clear: bool, gen: u32) -> Img { let mut px = self.px.clone(); if !clear { for c in &mut px { if *c >> 24 == 0 { *c = 0xff00_0000 | BACK; } } } let (px, w, h) = turned(px, self.w, self.h, turn & 3, false); let (px, w, h) = turned(px, w, h, 0, turn & 4 != 0); Img { w, h, iw: w, ih: h, px, gen } }
}
/// Writes a part of a picture as JPG or PNG, row by row.
pub unsafe fn encode(path: &[u16], jpg: bool, i: &Img, r: [i32; 4]) -> bool {
    use windows_sys::core::GUID; const CLASS: GUID = guid(0xCACAF262, 0x9370, 0x4615, [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A]); const IID: GUID = guid(0xEC5EC8A9, 0xC395, 0x4314, [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70]); const JPG: GUID = guid(0x19E4A5AA, 0x5662, 0x4FC5, [0xA0, 0xC0, 0x17, 0x58, 0x02, 0x8E, 0x10, 0x57]); const PNG: GUID = guid(0x1B7CFAF4, 0x713F, 0x473C, [0xBB, 0xCD, 0x61, 0x37, 0x42, 0x5F, 0xAE, 0xAF]);
    struct Own(P); impl Drop for Own { fn drop(&mut self) { unsafe { release(self.0); } } } type Make = unsafe extern "system" fn(P, *mut P) -> i32; type Plain = unsafe extern "system" fn(P) -> i32; let (w, h) = (r[2] - r[0], r[3] - r[1]); if w < 1 || h < 1 { return false; }
    let rows = || (r[1]..r[3]).map(|y| &i.px[y as usize * i.w as usize + r[0] as usize..][..w as usize]); let solid = jpg || rows().all(|l| l.iter().all(|c| c >> 24 == 255)); let n = if solid { 3 } else { 4 };
    let mut p = null_mut(); if CoCreateInstance(&CLASS, null_mut(), CLSCTX_INPROC_SERVER, &IID, &mut p) < 0 { return false; } let f = Own(p);
    let mut p = null_mut(); if vt::<Make>(f.0, 14)(f.0, &mut p) < 0 { return false; } let s = Own(p); if vt::<unsafe extern "system" fn(P, *const u16, u32) -> i32>(s.0, 15)(s.0, lp(path).as_ptr(), GENERIC_WRITE) < 0 { return false; }
    let mut p = null_mut(); if vt::<unsafe extern "system" fn(P, *const GUID, *const c_void, *mut P) -> i32>(f.0, 8)(f.0, if jpg { &JPG } else { &PNG }, null(), &mut p) < 0 { return false; } let e = Own(p); if vt::<unsafe extern "system" fn(P, P, u32) -> i32>(e.0, 3)(e.0, s.0, 2) < 0 { return false; }
    let mut p = null_mut(); if vt::<unsafe extern "system" fn(P, *mut P, *mut P) -> i32>(e.0, 10)(e.0, &mut p, null_mut()) < 0 { return false; } let a = Own(p); if vt::<unsafe extern "system" fn(P, P) -> i32>(a.0, 3)(a.0, null_mut()) < 0 || vt::<unsafe extern "system" fn(P, u32, u32) -> i32>(a.0, 4)(a.0, w as u32, h as u32) < 0 { return false; }
    let want = guid(0x6FDDC324, 0x4E03, 0x4BFE, [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, if solid { 0x0C } else { 0x0F }]); let mut got = want; if vt::<unsafe extern "system" fn(P, *mut GUID) -> i32>(a.0, 6)(a.0, &mut got) < 0 || got.data1 != want.data1 || got.data4 != want.data4 { return false; }
    let mut row: Vec<u8> = Vec::with_capacity(w as usize * n + 4);
    for l in rows() { row.clear(); for &c in l { let b = c.to_le_bytes(); if solid { row.extend(&b[..3]); } else { let a = b[3] as u32; for k in 0..3 { row.push(if a == 0 { 0 } else { (b[k] as u32 * 255 / a).min(255) as u8 }); } row.push(b[3]); } } if vt::<unsafe extern "system" fn(P, u32, u32, u32, *const u8) -> i32>(a.0, 10)(a.0, 1, row.len() as u32, row.len() as u32, row.as_ptr()) < 0 { return false; } }
    vt::<Plain>(a.0, 12)(a.0) >= 0 && vt::<Plain>(e.0, 11)(e.0) >= 0
}
impl View {
    /// Where the picture begins in the window.
    unsafe fn corner(&self) -> (f32, f32, f32) { let s = self.scale(); let (w, h) = self.area(); let (a, b) = self.img.as_ref().map_or((0.0, 0.0), |i| (i.iw as f32 * s, i.ih as f32 * s)); ((w as f32 - a) / 2.0 + self.off.0, (h as f32 - b) / 2.0 + self.off.1, s) }
    unsafe fn spot(&self, x: i32, y: i32) -> (f32, f32) { let (l, t, s) = self.corner(); ((x as f32 - l) / s, (y as f32 - t) / s) }
    /// The marked part in whole pixels.
    fn part(&self) -> Option<[i32; 4]> { let i = self.img.as_ref()?; let c = self.crop?; let r = [(c[0] + 0.5) as i32, (c[1] + 0.5) as i32, ((c[2] + 0.5) as i32).min(i.iw), ((c[3] + 0.5) as i32).min(i.ih)]; if r[2] > r[0] && r[3] > r[1] { Some(r) } else { None } }
    /// Moves the mouse while a part is being marked.
    unsafe fn mark(&mut self, x: i32, y: i32) {
        let (Some((fx, fy, moves)), Some((iw, ih))) = (self.from, self.img.as_ref().map(|i| (i.iw as f32, i.ih as f32))) else { return }; let (a, b) = self.spot(x, y);
        if moves { if let Some(c) = &mut self.crop { let dx = (a - fx).clamp(-c[0], iw - c[2]); let dy = (b - fy).clamp(-c[1], ih - c[3]); *c = [c[0] + dx, c[1] + dy, c[2] + dx, c[3] + dy]; self.from = Some((fx + dx, fy + dy, true)); } }
        else { let (mut a, mut b) = (a.clamp(0.0, iw), b.clamp(0.0, ih)); if GetKeyState(16) < 0 { let d = (a - fx).abs().min((b - fy).abs()); a = if a < fx { fx - d } else { fx + d }; b = if b < fy { fy - d } else { fy + d }; } self.crop = Some([fx.min(a), fy.min(b), fx.max(a), fy.max(b)]); }
        self.title(); InvalidateRect(self.h, null(), 0);
    }
    /// The next picture of a moving GIF.
    unsafe fn play(&mut self) {
        KillTimer(self.h, 4); let Some(m) = &mut self.film else { return }; if self.still || self.cut || IsIconic(self.h) != 0 { SetTimer(self.h, 4, 250, None); return; }
        match m.next() { Some(t) => { SetTimer(self.h, 4, t, None); let mut i = m.seen(self.turn, false, GEN.load(SeqCst)); tinted(&mut i.px, self.tint); self.img = Some(i); self.asked = true; InvalidateRect(self.h, null(), 0); } None => self.film = None }
    }
    /// The picture in its full size, as it is turned; of a moving one what is seen now.
    unsafe fn full(&self, clear: bool) -> Option<Img> { let mut i = self.raw(clear)?; tinted(&mut i.px, self.tint); Some(i) }
    unsafe fn raw(&self, clear: bool) -> Option<Img> { match &self.film { Some(m) => Some(m.seen(self.turn, clear, 0)), None => decode(&self.path(), i32::MAX, i32::MAX, self.turn | if clear { 8 } else { 0 }) } }
    /// Saves what is seen, or the marked part, next to the picture, and shows it.
    unsafe fn save(&mut self) {
        let p = self.path(); let Some((iw, ih)) = self.img.as_ref().map(|i| (i.iw, i.ih)) else { return }; let c = self.part().unwrap_or([0, 0, iw, ih]); let jpg = ["jpg", "jpeg", "jfif", "heic", "heif", "avif"].iter().any(|e| is(ext(&p), e)); let n = base(&p); let n = &n[..n.len() - ext(n).len() - 1];
        let to = helper::unique(&self.dir, n, &format!(" ({}).{}", if self.cut { "cut" } else { "copy" }, if jpg { "jpg" } else { "png" })); let old = SetCursor(LoadCursorW(null_mut(), IDC_WAIT));
        let done = self.full(!jpg).is_some_and(|i| { let (x, y) = (i.w as f32 / iw as f32, i.h as f32 / ih as f32); let r = [(c[0] as f32 * x) as i32, (c[1] as f32 * y) as i32, ((c[2] as f32 * x + 0.5) as i32).min(i.w), ((c[3] as f32 * y + 0.5) as i32).min(i.h)]; encode(&to, jpg, &i, r) }); SetCursor(old);
        if !done { windows_sys::Win32::Storage::FileSystem::DeleteFileW(lp(&to).as_ptr()); SetWindowTextW(self.h, uz("It could not be saved in this folder").as_ptr()); return; } self.names.insert(self.at + 1, base(&to).to_vec()); let at = self.at + 1; self.step(at);
    }
    /// What the camera noted.
    unsafe fn tell(&mut self) { self.lines = if self.facts { crate::more::noted(&self.path()) } else { vec![] }; }
    fn path(&self) -> W { self.names.get(self.at).map_or(vec![], |n| join(&self.dir, n)) }
    unsafe fn whole(&self) -> (i32, i32) { let mut r = zeroed(); GetClientRect(self.h, &mut r); (r.right.max(1), r.bottom.max(1)) }
    /// Height of the row of small pictures, and the room above it.
    unsafe fn row(&self) -> i32 { if self.strip && self.full.is_none() && self.names.len() > 1 && self.whole().1 > 300 * self.dpi / 96 { 92 * self.dpi / 96 } else { 0 } }
    unsafe fn area(&self) -> (i32, i32) { let (w, h) = self.whole(); (w, (h - self.row()).max(1)) }
    /// The small pictures in sight: first one, how many, left edge, width of each.
    unsafe fn cells(&self) -> (usize, usize, i32, i32) { let (w, s) = (self.whole().0, 88 * self.dpi / 96); let n = ((w / s).max(1) as usize).min(self.names.len()); let first = self.at.saturating_sub(n / 2).min(self.names.len() - n); (first, n, (w - n as i32 * s) / 2, s) }
    /// Makes the next small picture that is missing, one at a time. Those far out of sight are let go.
    unsafe fn fill(&mut self) {
        if self.row() == 0 || self.busy { return; } let (first, n, _, s) = self.cells(); if self.small.len() > n + 60 { let near: Vec<W> = self.names[first..first + n].to_vec(); self.small.retain(|k, _| near.contains(k)); }
        let Some(name) = self.names[first..first + n].iter().find(|x| !self.small.contains_key(*x)).cloned() else { return }; self.busy = true; let (p, h, s) = (join(&self.dir, &name), self.h as usize, s - 10 * self.dpi / 96);
        spawn(move || { CoInitializeEx(null(), COINIT_MULTITHREADED as u32); let i = decode(&p, s, s, 0).map(|i| (i.w, i.h, i.px)); CoUninitialize(); let b = Box::into_raw(Box::new((name, i))); if PostMessageW(h as _, WM_SMALL, 0, b as isize) == 0 { drop(Box::from_raw(b)); } });
    }
    /// Slide show: on full screen, a picture every four seconds, and the screen stays on.
    unsafe fn slides(&mut self, on: bool) { use windows_sys::Win32::System::Power::*; if on == self.show || on && self.names.len() < 2 { return; } self.show = on; SetThreadExecutionState(ES_CONTINUOUS | if on { ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { 0 }); if on { self.tools = false; if self.full.is_none() { self.act("full"); } SetTimer(self.h, 3, 4000, None); } else { KillTimer(self.h, 3); } }
    unsafe fn menu(&mut self) {
        let p = self.path(); if p.is_empty() { return; } let m = CreatePopupMenu(); helper::add(m, 7, "Cut out a part...\tC"); helper::add(m, 8, "Mirror\tH"); helper::add(m, 11, "Grey\tG"); if self.tint.0 { CheckMenuItem(m, 11, MF_CHECKED); } helper::add(m, 12, "Brighter\tB"); helper::add(m, 13, "Darker\tD"); helper::add(m, 9, "Save a copy as it is shown\tCtrl+S"); helper::add(m, 10, "Details\tI"); if self.facts { CheckMenuItem(m, 10, MF_CHECKED); } helper::add(m, 0, ""); helper::add(m, 1, "Copy picture\tCtrl+Shift+C"); helper::add(m, 2, "Copy file\tCtrl+C"); helper::add(m, 0, ""); helper::add(m, 3, "Slide show\tS"); helper::add(m, 4, "Row of small pictures\tT"); if self.strip { CheckMenuItem(m, 4, MF_CHECKED); }
        helper::add(m, 0, ""); if ["jpg", "jpeg", "png", "bmp"].iter().any(|e| is(ext(&p), e)) { helper::add(m, 5, "Use as desktop background"); } helper::add(m, 6, "Show in its folder"); let mut c = zeroed(); GetCursorPos(&mut c); let k = TrackPopupMenuEx(m, TPM_RETURNCMD, c.x, c.y, self.h, null()); DestroyMenu(m);
        match k { 1 => self.act("copy"), 2 => { ui::clip_put(self.h, &[p], false); } 3 => self.slides(true), 4 => self.act("strip"), 5 => if !TEST { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, lp(&p).as_ptr() as _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE); }, 6 => self.act("folder"), 7 => self.act("cut"), 8 => self.act("mirror"), 9 => self.save(), 10 => self.act("facts"), 11 => self.act("grey"), 12 => self.act("light"), 13 => self.act("dark"), _ => {} }
    }
    unsafe fn load(&mut self, whole: bool) {
        if let Some(m) = &self.film { let mut i = m.seen(self.turn, false, GEN.load(SeqCst)); tinted(&mut i.px, self.tint); self.img = Some(i); self.asked = true; self.title(); return; }
        let gen = GEN.fetch_add(1, SeqCst) + 1; let (p, t, h) = (self.path(), self.turn, self.h as usize); let (w, g) = if whole { (i32::MAX, i32::MAX) } else { self.area() }; self.asked = whole; let tint = self.tint;
        spawn(move || { CoInitializeEx(null(), COINIT_MULTITHREADED as u32); let i = if GEN.load(SeqCst) == gen { decode(&p, w, g, t) } else { None }; CoUninitialize(); let b = Box::into_raw(Box::new(i.map(|mut i| { i.gen = gen; tinted(&mut i.px, tint); i }))); if PostMessageW(h as _, WM_IMG, gen as usize, b as isize) == 0 { drop(Box::from_raw(b)); } });
    }
    /// Screen pixels for one pixel of the picture.
    unsafe fn scale(&self) -> f32 { if self.zoom > 0.0 { return self.zoom; } let (w, h) = self.area(); self.img.as_ref().map_or(1.0, |i| (w as f32 / i.iw as f32).min(h as f32 / i.ih as f32).min(1.0)) }
    unsafe fn title(&self) { let t = if self.cut { match self.part() { Some(r) => u(&format!("{} x {}   Enter saves this part as a new picture, Esc stops", r[2] - r[0], r[3] - r[1])), None => u("Drag over the part to keep   Shift makes it square, Esc stops") } } else { match (&self.img, self.names.get(self.at)) { (Some(i), Some(n)) => cat(&[n, &u(&format!("   {} of {}   {} x {}   {}%", self.at + 1, self.names.len(), i.iw, i.ih, (self.scale() * 100.0 + 0.5) as i32))]), (None, Some(n)) => n.clone(), _ => u("Feather") } }; SetWindowTextW(self.h, z(&t).as_ptr()); }
    unsafe fn step(&mut self, to: usize) { if self.names.is_empty() { DestroyWindow(self.h); return; } self.at = to.min(self.names.len() - 1); self.turn = 0; self.tint = (false, 0); self.zoom = 0.0; self.off = (0.0, 0.0); self.bad = false; self.cut = false; self.crop = None; self.from = None; self.film = None; self.still = false; KillTimer(self.h, 4); self.tell(); self.load(false); self.fill(); InvalidateRect(self.h, null(), 0); }
    unsafe fn next(&mut self, d: i32) { let n = self.names.len() as i32; if n > 0 { self.step(((self.at as i32 + d + n) % n) as usize); } }
    /// Zooms so that the point (x, y), counted from the middle, stays where it is.
    unsafe fn zoom(&mut self, k: f32, x: f32, y: f32) {
        let Some(i) = &self.img else { return }; let s = self.scale(); let (w, h) = self.area(); let fit = (w as f32 / i.iw as f32).min(h as f32 / i.ih as f32).min(1.0); let mut n = (s * k).clamp(fit, 32.0f32.max(fit)); if (s < 1.0 && n > 1.0) || (s > 1.0 && n < 1.0) { n = 1.0; }
        if n <= fit * 1.001 { self.zoom = 0.0; self.off = (0.0, 0.0); } else { self.off = (x - (x - self.off.0) * n / s, y - (y - self.off.1) * n / s); self.zoom = n; } self.hold(); self.title(); InvalidateRect(self.h, null(), 0);
    }
    /// Keeps the picture from being pushed out of the window, and asks for the whole picture once the small one is too coarse.
    unsafe fn hold(&mut self) { let s = self.scale(); let (w, h) = self.area(); let Some(i) = &self.img else { return }; let m = |v: f32, size: f32, all: i32| { let d = ((size - all as f32) / 2.0).max(0.0); v.clamp(-d, d) }; self.off = (m(self.off.0, i.iw as f32 * s, w), m(self.off.1, i.ih as f32 * s, h)); if i.w < i.iw && i.iw as f32 * s > i.w as f32 * 1.02 && !self.asked { self.load(true); } }
    unsafe fn act(&mut self, a: &str) {
        match a {
            "prev" => self.next(-1), "next" => self.next(1), "in" => self.zoom(1.5, 0.0, 0.0), "out" => self.zoom(1.0 / 1.5, 0.0, 0.0),
            "cut" => if self.img.is_some() { self.slides(false); self.cut = !self.cut; self.crop = None; self.from = None; self.tools = false; self.title(); InvalidateRect(self.h, null(), 0); },
            "mirror" => { self.cut = false; self.crop = None; self.turn ^= 4; if let Some(i) = self.img.take() { let (px, w, h) = turned(i.px, i.w, i.h, 0, true); self.img = Some(Img { px, w, h, ..i }); } self.off.0 = -self.off.0; let all = self.asked; self.load(all); self.title(); InvalidateRect(self.h, null(), 0); }
            "grey" | "light" | "dark" => { match a { "grey" => self.tint.0 = !self.tint.0, "light" => self.tint.1 = (self.tint.1 + 1).min(7), _ => self.tint.1 = (self.tint.1 - 1).max(-7) } let all = self.asked; self.load(all); InvalidateRect(self.h, null(), 0); }
            "facts" => { self.facts = !self.facts; self.tell(); InvalidateRect(self.h, null(), 0); }
            "turn" => { self.cut = false; self.crop = None; self.turn = self.turn & 4 | (self.turn + if self.turn & 4 != 0 { 3 } else { 1 }) & 3; if let Some(i) = self.img.take() { let (px, w, h) = turned(i.px, i.w, i.h, 1, false); self.img = Some(Img { w, h, iw: i.ih, ih: i.iw, px, gen: i.gen }); } self.zoom = 0.0; self.off = (0.0, 0.0); self.load(false); InvalidateRect(self.h, null(), 0); }
            "strip" => { self.strip = !self.strip; crate::ini::save("view.ini", &[("strip", u(if self.strip { "1" } else { "0" }))]); self.zoom = 0.0; self.off = (0.0, 0.0); if !self.strip { self.small.clear(); } self.load(false); self.fill(); InvalidateRect(self.h, null(), 0); }
            "copy" => { let old = SetCursor(LoadCursorW(null_mut(), IDC_WAIT)); if let Some(i) = self.full(false) { crate::clips::put_image(self.h, i.w, i.h, &i.px); } SetCursor(old); }
            "folder" => { let p = self.path(); let mut l = cat(&[&[34], &exe(), &u("\" \""), &p, &[34, 0]]); crate::shell::launch(&mut l); }
            "delete" => { let p = self.path(); if !p.is_empty() { helper::run(self.h, "delete", &[p]); } }
            "full" => { if let Some(p) = self.full.take() { SetWindowLongW(self.h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as i32); SetWindowPlacement(self.h, &p); SetWindowPos(self.h, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED); }
                else { let mut p: WINDOWPLACEMENT = zeroed(); p.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(self.h, &mut p); self.full = Some(p); let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST), &mut m); let r = m.rcMonitor; SetWindowLongW(self.h, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as i32); SetWindowPos(self.h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED); } }
            _ => {}
        }
    }
    unsafe fn tool(&self, i: usize) -> RECT { let (w, h) = self.area(); let s = 40 * self.dpi / 96; let l = (w - s * TOOLS.len() as i32) / 2 + i as i32 * s; let t = h - s - 18 * self.dpi / 96; RECT { left: l, top: t, right: l + s, bottom: t + s } }
    unsafe fn paint(&self, dc: HDC) {
        let (w, full) = self.whole(); let (_, h) = self.area(); let all = RECT { left: 0, top: 0, right: w, bottom: h }; SetDCBrushColor(dc, BACK); FillRect(dc, &all, GetStockObject(DC_BRUSH) as _); SetBkMode(dc, TRANSPARENT as i32);
        if let Some(i) = &self.img {
            let s = self.scale(); let (dw, dh) = ((i.iw as f32 * s + 0.5) as i32, (i.ih as f32 * s + 0.5) as i32); let (x, y) = ((w - dw) / 2 + self.off.0 as i32, (h - dh) / 2 + self.off.1 as i32); let (kx, ky) = (dw as f32 / i.w as f32, dh as f32 / i.h as f32);
            // Only the part that can be seen is scaled.
            let (sx, sy) = (((-x) as f32 / kx).max(0.0) as i32, ((-y) as f32 / ky).max(0.0) as i32); let (ex, ey) = ((((w - x) as f32 / kx) as i32 + 2).min(i.w), (((h - y) as f32 / ky) as i32 + 2).min(i.h)); let (l, t) = (x + (sx as f32 * kx) as i32, y + (sy as f32 * ky) as i32); let (r, b) = (x + (ex as f32 * kx + 0.5) as i32, y + (ey as f32 * ky + 0.5) as i32);
            if ex > sx && ey > sy { let mut m: BITMAPINFO = zeroed(); m.bmiHeader.biSize = 40; m.bmiHeader.biWidth = i.w; m.bmiHeader.biHeight = -(ey - sy); m.bmiHeader.biPlanes = 1; m.bmiHeader.biBitCount = 32; let p = i.px.as_ptr().add(sy as usize * i.w as usize); SetStretchBltMode(dc, if kx > 2.0 { COLORONCOLOR } else { HALFTONE }); SetBrushOrgEx(dc, 0, 0, null_mut()); StretchDIBits(dc, l, t, r - l, b - t, sx, 0, ex - sx, ey - sy, p as _, &m, DIB_RGB_COLORS, SRCCOPY); }
        } else if self.bad { SelectObject(dc, self.text as _); SetTextColor(dc, 0xa0a0a0); let t = u("Windows can't show this picture. It may be damaged, or need an extension from the Microsoft Store."); let mut r = all; DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS); }
        if self.cut { if let Some(c) = self.crop {
            let (x, y, s) = self.corner(); let r = RECT { left: (x + c[0] * s) as i32, top: (y + c[1] * s) as i32, right: (x + c[2] * s + 0.5) as i32, bottom: (y + c[3] * s + 0.5) as i32 }; let (d, _) = crate::shot::dib(1, 1); let f = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 165, AlphaFormat: 0 };
            for q in [(0, 0, w, r.top), (0, r.bottom, w, h), (0, r.top, r.left, r.bottom), (r.right, r.top, w, r.bottom)] { let (a, b) = (q.0.max(0), q.1.max(0)); let (e, g) = (q.2.min(w) - a, q.3.min(h) - b); if e > 0 && g > 0 { GdiAlphaBlend(dc, a, b, e, g, d, 0, 0, 1, 1, f); } } let b = GetCurrentObject(d, OBJ_BITMAP as u32); DeleteDC(d); DeleteObject(b); SetDCBrushColor(dc, 0xffffff); FrameRect(dc, &r, GetStockObject(DC_BRUSH) as _);
        } }
        if self.facts { if let Some(i) = &self.img {
            let mut v = vec![u(&format!("{} x {}   {}.{} MP", i.iw, i.ih, i.iw as u64 * i.ih as u64 / 1_000_000, i.iw as u64 * i.ih as u64 / 100_000 % 10))]; v.extend(self.lines.iter().cloned()); let p = |n: i32| n * self.dpi / 96; SelectObject(dc, self.text as _); let mut wide = 0; for t in &v { let mut z = zeroed(); GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32, &mut z); wide = wide.max(z.cx); }
            let r = RECT { left: p(14), top: p(14), right: (p(38) + wide).min(w - p(14)), bottom: p(30) + p(21) * v.len() as i32 }; SetDCBrushColor(dc, 0x262220); SetDCPenColor(dc, 0x403a38); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, r.left, r.top, r.right, r.bottom, p(14), p(14)); SetTextColor(dc, 0xf0f0f0);
            for (k, t) in v.iter().enumerate() { let mut q = RECT { left: r.left + p(12), top: r.top + p(8) + p(21) * k as i32, right: r.right - p(10), bottom: r.top + p(29) + p(21) * k as i32 }; DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut q, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX); }
        } }
        if full > h {
            let b = RECT { left: 0, top: h, right: w, bottom: full }; SetDCBrushColor(dc, 0x1a1817); FillRect(dc, &b, GetStockObject(DC_BRUSH) as _); let (first, n, x, s) = self.cells();
            for i in 0..n { let l = x + i as i32 * s; if first + i == self.at { let r = RECT { left: l + 1, top: h + 3, right: l + s - 1, bottom: full - 3 }; SetDCBrushColor(dc, 0xffc24c); FillRect(dc, &r, GetStockObject(DC_BRUSH) as _); let r = RECT { left: r.left + 2, top: r.top + 2, right: r.right - 2, bottom: r.bottom - 2 }; SetDCBrushColor(dc, 0x1a1817); FillRect(dc, &r, GetStockObject(DC_BRUSH) as _); }
                if let Some(Some((a, b, px))) = self.small.get(&self.names[first + i]) { let mut m: BITMAPINFO = zeroed(); m.bmiHeader.biSize = 40; m.bmiHeader.biWidth = *a; m.bmiHeader.biHeight = -*b; m.bmiHeader.biPlanes = 1; m.bmiHeader.biBitCount = 32; StretchDIBits(dc, l + (s - a) / 2, h + (full - h - b) / 2, *a, *b, 0, 0, *a, *b, px.as_ptr() as _, &m, DIB_RGB_COLORS, SRCCOPY); } }
        }
        if self.tools {
            let (a, b) = (self.tool(0), self.tool(TOOLS.len() - 1)); let d = 6 * self.dpi / 96; SetDCBrushColor(dc, 0x262220); SetDCPenColor(dc, 0x403a38); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); let q = b.bottom - b.top + d; RoundRect(dc, a.left - d, a.top - d / 2, b.right + d, b.bottom + d / 2, q, q); SelectObject(dc, self.font as _);
            for (i, t) in TOOLS.iter().enumerate() { let mut r = self.tool(i); if self.hot == i { SetDCBrushColor(dc, 0x4a4240); SetDCPenColor(dc, 0x4a4240); Ellipse(dc, r.left + 2, r.top + 2, r.right - 2, r.bottom - 2); } SetTextColor(dc, 0xf0f0f0); DrawTextW(dc, &t.0, 1, &mut r, DT_SINGLELINE | DT_CENTER | DT_VCENTER); }
        }
    }
    unsafe fn fonts(&mut self) { self.dpi = GetDpiForWindow(self.h) as i32; for f in [self.font, self.text] { if !f.is_null() { DeleteObject(f as _); } } let mk = |s: i32, n: &str| CreateFontW(-s * self.dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(n).as_ptr()); let new = windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(z(&join(&env("WINDIR"), &u("Fonts\\SegoeIcons.ttf"))).as_ptr()) != u32::MAX; (self.font, self.text) = (mk(16, if new { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" }), mk(14, "Segoe UI")); }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if V.is_null() || (*V).h.is_null() { return DefWindowProcW(h, m, w, l); } let v = &mut *V; let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    match m {
        WM_IMG => { let b = *Box::from_raw(l as *mut Option<Img>); if w as u32 == GEN.load(SeqCst) { let was = v.img.is_some(); v.bad = b.is_none(); if b.is_some() || !v.asked { v.img = b; } if v.img.is_some() && v.film.is_none() && is(ext(&v.path()), "gif") { v.film = Film::open(&v.path()); v.play(); } v.hold(); v.title(); InvalidateRect(h, null(), 0); let _ = was; } }
        WM_SMALL => { let (n, i) = *Box::from_raw(l as *mut (W, Option<(i32, i32, Vec<u32>)>)); v.busy = false; v.small.insert(n, i); v.fill(); if v.row() > 0 { InvalidateRect(h, null(), 0); } }
        WM_RBUTTONUP => { v.slides(false); v.menu(); }
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let (a, b) = v.whole(); let mem = CreateCompatibleDC(dc); let bm = CreateCompatibleBitmap(dc, a, b); let o = SelectObject(mem, bm as _); v.paint(mem); BitBlt(dc, 0, 0, a, b, mem, 0, 0, SRCCOPY); SelectObject(mem, o); DeleteObject(bm as _); DeleteDC(mem); EndPaint(h, &ps); }
        WM_ERASEBKGND => return 1,
        WM_SIZE => { if w != SIZE_MINIMIZED as usize { v.hold(); InvalidateRect(h, null(), 0); SetTimer(h, 2, 150, None); v.fill(); } }
        WM_TIMER if w == 4 => v.play(),
        WM_TIMER if w == 3 => if v.show { v.next(1); },
        WM_TIMER => { KillTimer(h, w); if w == 1 { if v.hot == usize::MAX { v.tools = false; InvalidateRect(h, null(), 0); } } else if v.zoom == 0.0 && v.img.as_ref().is_some_and(|i| { let (a, b) = v.area(); let s = v.scale(); (i.w < i.iw || i.w > a || i.h > b) && ((i.iw as f32 * s) as i32 - i.w).abs() > 1 }) { v.load(false); } v.title(); }
        WM_MOUSEMOVE if v.cut => v.mark(x, y),
        WM_MOUSEMOVE => {
            if let Some((gx, gy)) = v.grab { v.off = (v.off.0 + (x - gx) as f32, v.off.1 + (y - gy) as f32); v.grab = Some((x, y)); v.hold(); InvalidateRect(h, null(), 0); return 0; }
            if !v.track { v.track = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); }
            let hot = (0..TOOLS.len()).find(|&i| { let r = v.tool(i); crate::glass::inside(&r, x, y) }).unwrap_or(usize::MAX); if !v.tools || hot != v.hot { v.tools = true; v.hot = hot; InvalidateRect(h, null(), 0); } SetTimer(h, 1, 2200, None);
        }
        WM_MOUSELEAVE => { v.track = false; v.hot = usize::MAX; SetTimer(h, 1, 600, None); }
        WM_LBUTTONDOWN if v.show => v.slides(false),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if y >= v.area().1 => { let (first, n, l, s) = v.cells(); let i = (x - l).div_euclid(s); if i >= 0 && (i as usize) < n { v.step(first + i as usize); } }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if v.cut => if let Some(i) = &v.img { let (a, b) = v.spot(x, y); let inside = v.crop.is_some_and(|c| a > c[0] && a < c[2] && b > c[1] && b < c[3]); v.from = Some((if inside { a } else { a.clamp(0.0, i.iw as f32) }, if inside { b } else { b.clamp(0.0, i.ih as f32) }, inside)); if !inside { v.crop = None; } SetCapture(h); v.title(); InvalidateRect(h, null(), 0); },
        WM_LBUTTONUP if v.cut => { v.from = None; ReleaseCapture(); if v.part().is_none() { v.crop = None; } v.title(); InvalidateRect(h, null(), 0); }
        WM_LBUTTONDOWN => { let hot = (0..TOOLS.len()).find(|&i| { let r = v.tool(i); crate::glass::inside(&r, x, y) }); if let Some(i) = hot { v.tools = true; v.act(TOOLS[i].1); } else if v.zoom > 0.0 { v.grab = Some((x, y)); SetCapture(h); } }
        WM_LBUTTONUP => { if v.grab.take().is_some() { ReleaseCapture(); } }
        WM_CAPTURECHANGED => { v.grab = None; v.from = None; }
        WM_LBUTTONDBLCLK => { if !(0..TOOLS.len()).any(|i| { let r = v.tool(i); crate::glass::inside(&r, x, y) }) { let (a, b) = v.area(); if v.zoom > 0.0 { v.zoom(0.0001, 0.0, 0.0); } else { let s = v.scale(); v.zoom(if s < 1.0 { 1.0 / s } else { 2.0 }, (x - a / 2) as f32, (y - b / 2) as f32); } } }
        WM_MOUSEWHEEL => { let mut p = POINT { x, y }; ScreenToClient(h, &mut p); let (a, b) = v.area(); v.zoom(if (w >> 16) as i16 > 0 { 1.25 } else { 0.8 }, (p.x - a / 2) as f32, (p.y - b / 2) as f32); }
        WM_XBUTTONUP => { v.next(if w >> 16 == 1 { -1 } else { 1 }); return 1; }
        WM_KEYDOWN => { let c = GetKeyState(17) < 0; match w as u16 {
            VK_RETURN if v.cut => if v.part().is_some() { v.save(); }, VK_ESCAPE | 0x43 if v.cut && !c => v.act("cut"), 0x43 if !c => v.act("cut"), 0x48 => v.act("mirror"), 0x47 => v.act("grey"), 0x42 => v.act("light"), 0x44 => v.act("dark"), 0x50 => v.still = !v.still, 0x49 => v.act("facts"), 0x53 if c => v.save(),
            VK_LEFT | VK_PRIOR | VK_BACK => v.next(-1), VK_RIGHT | VK_NEXT | VK_SPACE => v.next(1), VK_HOME => v.step(0), VK_END => v.step(usize::MAX), VK_ADD | VK_OEM_PLUS => v.act("in"), VK_SUBTRACT | VK_OEM_MINUS => v.act("out"), 0x30 | VK_NUMPAD0 => v.zoom(0.0001, 0.0, 0.0), 0x31 | VK_NUMPAD1 => { let s = v.scale(); v.zoom(1.0 / s, 0.0, 0.0); }
            0x52 => v.act("turn"), 0x53 => { let on = !v.show; v.slides(on); } 0x54 => v.act("strip"), VK_DELETE => v.act("delete"), VK_F11 | VK_RETURN | 0x46 => v.act("full"), 0x43 if c && GetKeyState(16) < 0 => v.act("copy"), 0x43 if c => { ui::clip_put(h, &[v.path()], false); } VK_ESCAPE => { v.slides(false); if v.full.is_some() { v.act("full"); } else { DestroyWindow(h); } } _ => {} } }
        helper::WM_HELPER => { let p = v.path(); if !p.is_empty() && windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(lp(&p).as_ptr()) == u32::MAX { v.names.remove(v.at); let at = v.at; v.step(if at >= v.names.len() { 0 } else { at }); } }
        WM_DPICHANGED => { let r = &*(l as *const RECT); SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); v.fonts(); }
        WM_DESTROY => { GEN.fetch_add(1, SeqCst); v.h = null_mut(); PostQuitMessage(0); }
        _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// `--view <picture>`
pub unsafe fn run(p: &[u16]) {
    no_typing(); CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); let hi = GetModuleHandleW(null()); let c = uz("FeatherView"); let mut wc: WNDCLASSW = zeroed(); wc.style = CS_DBLCLKS; wc.lpfnWndProc = Some(proc); wc.hInstance = hi; wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); wc.hIcon = LoadIconW(hi, 1 as _); RegisterClassW(&wc);
    let dir = parent(p); let mut names = vec![]; fs::each(&dir, |n, a, _, _, _| { if a & (DIR | windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN) == 0 && shows(n) { names.push(n.to_vec()); } true }); names.sort_by(|a, b| fs::natcmp(a, b)); let at = names.iter().position(|n| eqi(n, base(p))).unwrap_or_else(|| { names.insert(0, base(p).to_vec()); 0 });
    let mut pt = zeroed(); GetCursorPos(&mut pt); let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut m); let r = m.rcWork; let (w, h) = ((r.right - r.left) * 3 / 4, (r.bottom - r.top) * 4 / 5);
    let win = CreateWindowExW(0, c.as_ptr(), z(base(p)).as_ptr(), WS_OVERLAPPEDWINDOW, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) / 2, w, h, null_mut(), null_mut(), hi, null()); if win.is_null() { return; }
    V = Box::into_raw(Box::new(View { h: win, dir, names, at, img: None, bad: false, turn: 0, zoom: 0.0, off: (0.0, 0.0), grab: None, tools: false, hot: usize::MAX, track: false, full: None, asked: false, font: null_mut(), text: null_mut(), dpi: 96, strip: crate::ini::load("view.ini").iter().any(|k| k.0 == "strip" && is(&k.1, "1")), small: BTreeMap::new(), busy: false, show: false, cut: false, crop: None, from: None, facts: false, lines: vec![], film: None, still: false, tint: (false, 0) })); (*V).fonts(); theme::apply(win, true); (*V).load(false); ShowWindow(win, SW_SHOWNORMAL); SetForegroundWindow(win); (*V).fill();
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
