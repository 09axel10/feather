//! QR codes: the code itself (bytes, error correction M) and the panel that shows it for a typed or copied text. Nothing leaves this PC.
use crate::{clips, glass::{pal, rc}, rt::*, sheet::{self, Field, Ui, View, BODY, SMALL}};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

/// For each size from 1 to 25: bytes of error correction in a block, and the number of blocks.
const EC: [(u8, u8); 25] = [(10, 1), (16, 1), (26, 1), (18, 2), (24, 2), (16, 4), (18, 4), (22, 4), (22, 5), (26, 5), (30, 5), (22, 8), (22, 9), (24, 9), (24, 10), (28, 10), (28, 11), (26, 13), (26, 14), (26, 16), (26, 17), (28, 17), (28, 18), (28, 20), (28, 21)];
pub struct Code { pub n: usize, px: Vec<u8> } // 1: dark, 2: belongs to a fixed pattern
impl Code {
    pub fn dark(&self, x: usize, y: usize) -> bool { self.px[y * self.n + x] & 1 != 0 }
    fn set(&mut self, x: usize, y: usize, on: bool) { let n = self.n; self.px[y * n + x] = on as u8 | 2; }
}
/// Places for data and correction bits in a code of size `v`.
fn room(v: usize) -> usize { let mut r = (16 * v + 128) * v + 64; if v >= 2 { let a = v / 7 + 2; r -= (25 * a - 10) * a - 55; if v >= 7 { r -= 36; } } r }
fn mul(a: u8, b: u8) -> u8 { let mut z = 0u32; for i in (0..8).rev() { z = (z << 1) ^ ((z >> 7) * 0x11D); z ^= (b as u32 >> i & 1) * a as u32; } z as u8 }
/// The remainder that Reed and Solomon's method adds to `d`.
fn rest(d: &[u8], n: usize) -> Vec<u8> {
    let mut g = vec![0u8; n]; g[n - 1] = 1; let mut r = 1; for _ in 0..n { for j in 0..n { g[j] = mul(g[j], r); if j + 1 < n { g[j] ^= g[j + 1]; } } r = mul(r, 2); }
    let mut o = vec![0u8; n]; for &b in d { let f = b ^ o.remove(0); o.push(0); for (x, &c) in o.iter_mut().zip(&g) { *x ^= mul(c, f); } } o
}
/// Nothing if the text is too long (about 990 letters).
pub fn code(t: &[u8]) -> Option<Code> {
    let (v, data) = (1..=25).map(|v| (v, room(v) / 8 - EC[v - 1].0 as usize * EC[v - 1].1 as usize)).find(|&(v, d)| t.len() * 8 + 4 + if v < 10 { 8 } else { 16 } <= d * 8)?;
    let mut bits: Vec<u8> = Vec::with_capacity(data); let (mut acc, mut k) = (0u32, 0); let mut put = |b: u32, n: u32, out: &mut Vec<u8>| { acc = acc << n | b; k += n; while k >= 8 { k -= 8; out.push((acc >> k) as u8); acc &= (1 << k) - 1; } };
    put(4, 4, &mut bits); if v >= 10 { put(t.len() as u32 >> 8, 8, &mut bits); } put(t.len() as u32 & 255, 8, &mut bits); for &b in t { put(b as u32, 8, &mut bits); } put(0, 4, &mut bits); let mut pad = 0xEC; while bits.len() < data { bits.push(pad); pad ^= 0xFD; }
    // In blocks, then one byte of each in turn.
    let (e, blocks) = (EC[v - 1].0 as usize, EC[v - 1].1 as usize); let all = room(v) / 8; let short = all / blocks - e; let few = blocks - all % blocks; let mut at = 0; let mut bl: Vec<(&[u8], Vec<u8>)> = vec![]; for i in 0..blocks { let l = short + (i >= few) as usize; let d = &bits[at..at + l]; at += l; bl.push((d, rest(d, e))); }
    let mut out = Vec::with_capacity(all); for i in 0..=short { for b in &bl { if let Some(&x) = b.0.get(i) { out.push(x); } } } for i in 0..e { for b in &bl { out.push(b.1[i]); } }
    let n = v * 4 + 17; let mut c = Code { n, px: vec![0; n * n] }; for i in 0..n { c.set(6, i, i % 2 == 0); c.set(i, 6, i % 2 == 0); }
    for (cx, cy) in [(3i32, 3i32), (n as i32 - 4, 3), (3, n as i32 - 4)] { for dy in -4i32..=4 { for dx in -4i32..=4 { let (x, y) = (cx + dx, cy + dy); if x >= 0 && y >= 0 && x < n as i32 && y < n as i32 { let d = dx.abs().max(dy.abs()); c.set(x as usize, y as usize, d != 2 && d != 4); } } } }
    if v > 1 { let a = v / 7 + 2; let step = (v * 4 + a * 2 + 1) / (a * 2 - 2) * 2; let p = |i: usize| if i == 0 { 6 } else { n - 7 - (a - 1 - i) * step }; for i in 0..a { for j in 0..a { if (i, j) == (0, 0) || (i, j) == (0, a - 1) || (i, j) == (a - 1, 0) { continue; } for dy in 0..5usize { for dx in 0..5usize { c.set(p(i) + dx - 2, p(j) + dy - 2, dx.abs_diff(2).max(dy.abs_diff(2)) != 1); } } } } }
    if v >= 7 { let mut r = v as u32; for _ in 0..12 { r = (r << 1) ^ ((r >> 11) * 0x1F25); } let b = (v as u32) << 12 | r; for i in 0..18 { let (x, y) = (n - 11 + i % 3, i / 3); c.set(x, y, b >> i & 1 != 0); c.set(y, x, b >> i & 1 != 0); } }
    format(&mut c, 0); let (mut i, mut x) = (0, n as i32 - 1); while x >= 1 { if x == 6 { x = 5; } for k in 0..n { for j in 0..2 { let x = (x - j) as usize; let y = if (x as i32 + j + 1) & 2 == 0 { n - 1 - k } else { k }; if c.px[y * n + x] & 2 == 0 && i < out.len() * 8 { c.px[y * n + x] = out[i >> 3] >> (7 - (i & 7)) & 1; i += 1; } } } x -= 2; }
    let m = (0..8).min_by_key(|&m| { mask(&mut c, m); format(&mut c, m); let p = faults(&c); mask(&mut c, m); p })?; mask(&mut c, m); format(&mut c, m); Some(c)
}
fn format(c: &mut Code, m: usize) {
    let mut r = m as u32; for _ in 0..10 { r = (r << 1) ^ ((r >> 9) * 0x537); } let b = ((m as u32) << 10 | r) ^ 0x5412; let bit = |i: usize| b >> i & 1 != 0; let n = c.n;
    for i in 0..6 { c.set(8, i, bit(i)); } c.set(8, 7, bit(6)); c.set(8, 8, bit(7)); c.set(7, 8, bit(8)); for i in 9..15 { c.set(14 - i, 8, bit(i)); } for i in 0..8 { c.set(n - 1 - i, 8, bit(i)); } for i in 8..15 { c.set(8, n - 15 + i, bit(i)); } c.set(8, n - 8, true);
}
fn mask(c: &mut Code, m: usize) { let n = c.n; for y in 0..n { for x in 0..n { let f = match m { 0 => (x + y) % 2, 1 => y % 2, 2 => x % 3, 3 => (x + y) % 3, 4 => (x / 3 + y / 2) % 2, 5 => x * y % 2 + x * y % 3, 6 => (x * y % 2 + x * y % 3) % 2, _ => ((x + y) % 2 + x * y % 3) % 2 } == 0; if f && c.px[y * n + x] & 2 == 0 { c.px[y * n + x] ^= 1; } } } }
/// How hard a code is to read: long runs, squares, patterns like those in the corners, and too much of one colour.
fn faults(c: &Code) -> usize {
    let n = c.n; let mut p = 0usize; let mut dark = 0usize;
    for turn in [false, true] { for a in 0..n { let (mut run, mut last, mut h) = (0, 2u8, 0u32); for b in 0..n { let d = if turn { c.dark(a, b) } else { c.dark(b, a) }; if d as u8 == last { run += 1; if run == 5 { p += 3; } else if run > 5 { p += 1; } } else { run = 1; last = d as u8; } h = (h << 1 | d as u32) & 0x7FF; if b >= 10 && (h == 0x05D || h == 0x5D0) { p += 40; } if !turn && d { dark += 1; } } } }
    for y in 1..n { for x in 1..n { let d = c.dark(x, y); if d == c.dark(x - 1, y) && d == c.dark(x, y - 1) && d == c.dark(x - 1, y - 1) { p += 3; } } } p + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
}
/// As a picture with `k` dots for each square and the white edge that readers need.
fn picture(c: &Code, k: usize) -> (i32, Vec<u32>) { let w = (c.n + 8) * k; let mut v = vec![0xFFFF_FFFFu32; w * w]; for y in 0..c.n * k { for x in 0..c.n * k { if c.dark(x / k, y / k) { v[(y + 4 * k) * w + x + 4 * k] = 0xFF00_0000; } } } (w as i32, v) }

struct Panel { f: Field, code: Option<Code>, said: &'static str }
impl Panel {
    fn make(&mut self) { self.said = ""; self.code = if self.f.text.is_empty() { None } else { code(String::from_utf16_lossy(&self.f.text).as_bytes()) }; }
    unsafe fn keep(&mut self, file: bool) {
        let Some(c) = &self.code else { return }; let (w, v) = picture(c, 8); if !file { clips::put_image(sheet::window(), w, w, &v); self.said = "Copied as a picture"; sheet::again(); return; }
        use windows_sys::Win32::{System::SystemInformation::GetLocalTime, UI::Shell::*}; let mut t = zeroed(); GetLocalTime(&mut t); let mut b: *mut u16 = null_mut(); let dir = if cfg!(feature = "hidden-desktop-tests") || SHGetKnownFolderPath(&FOLDERID_Pictures, 0, null_mut(), &mut b) < 0 { join(&env("APPDATA"), &u("Feather")) } else { from_ptr(b) };
        self.said = if crate::fs::write(&join(&dir, &u(&format!("QR code {:04}-{:02}-{:02} {:02}{:02}{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond))), &clips::png(w, w, &v)) { "Saved in your Pictures folder" } else { "Could not be saved" }; sheet::again();
    }
}
const W0: i32 = 360;
impl View for Panel {
    fn size(&mut self) -> (i32, i32) { (W0, 486) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); g.field(&self.f, "Text or web address", 0xED14, &g.r(16, 16, W0 - 16, 54)); let r = g.r(30, 68, W0 - 30, 368); g.fill(&r, 14, 0xFFFFFF, 256);
        match &self.code {
            // Whole dots for each square, or the edges would blur.
            Some(c) => { let side = r.right - r.left; let d = (side / (c.n as i32 + 8)).max(1); let o = (side - d * c.n as i32) / 2; for y in 0..c.n { let mut x = 0; while x < c.n { if !c.dark(x, y) { x += 1; continue; } let a = x; while x < c.n && c.dark(x, y) { x += 1; } let (l, t) = (r.left + o, r.top + o + y as i32 * d); unsafe { g.c.fill(&rc(l + a as i32 * d, t, l + x as i32 * d, t + d), 0, 0, 256); } } } }
            None => g.mid(BODY, &u(if self.f.text.is_empty() { "Type something, or paste it with Ctrl+V" } else { "This text is too long for a code" }), &r, 0x606060),
        }
        g.mid(SMALL, &u(if self.said.is_empty() { "Made on this PC. Point a phone's camera at it" } else { self.said }), &g.r(16, 376, W0 - 16, 406), k.dim); g.pill("Copy picture", &g.r(30, 416, 176, 456), 1, self.code.is_some()); g.pill("Save", &g.r(184, 416, W0 - 30, 456), 2, false);
    }
    fn click(&mut self, id: u32, _: bool) { if id == 1 || id == 2 { unsafe { self.keep(id == 2); } } }
    fn key(&mut self, k: u16) -> bool { match k { VK_RETURN => { unsafe { self.keep(GetKeyState(VK_SHIFT as i32) < 0); } true } k => self.f.key(k) } }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { self.make(); } }
}
/// `--qr [text]`: above the taskbar, like the other panels.
pub unsafe fn run(text: &[u16]) {
    let mut r: windows_sys::Win32::Foundation::RECT = zeroed(); SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as _, 0); let (x, y) = ((r.left + r.right) / 2, r.bottom);
    sheet::run("FeatherCode", x, y, 0, false, || { let mut p = Panel { f: Field { text: text.to_vec(), at: text.len(), ..Default::default() }, code: None, said: "" }; p.make(); Box::new(p) });
}
