//! Clipboard list (Win+V). Each copy is saved to a small file by a process that lives for a moment, so the list costs no memory.
//! What is not kept on purpose is deleted when the taskbar starts again. Things that password managers mark as private are never saved.
use crate::{fs, glass::{self, pal, rc}, rt::*, sheet::{self, Field, Ui, View, BODY, SMALL}, shell, ui};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, Storage::FileSystem::*, System::{DataExchange::*, Memory::*, SystemInformation::*, Threading::Sleep}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

const TEXT: u32 = 13;
const DIB: u32 = 8;
const FILES: u32 = 15;
fn dir() -> W { join(&join(&env("APPDATA"), &u("Feather")), &u("clips")) }
unsafe fn format(n: &str) -> u32 { RegisterClipboardFormatW(uz(n).as_ptr()) }
/// Names of the saved copies, newest first. A name is its time, `k` (kept) or `r`, and the kind as extension.
fn saved() -> Vec<W> { let mut v: Vec<W> = vec![]; fs::each(&dir(), |n, _, _, _, _| { if n.len() == 21 { v.push(n.to_vec()); } true }); v.sort(); v.reverse(); v }
fn kept(n: &[u16]) -> bool { n.get(16) == Some(&107) }
fn stamp(keep: bool, kind: &str) -> W { unsafe { let mut t: FILETIME = zeroed(); GetSystemTimeAsFileTime(&mut t); u(&format!("{:08x}{:08x}{}.{}", t.dwHighDateTime, t.dwLowDateTime, if keep { "k" } else { "r" }, kind)) } }
unsafe fn drop_file(n: &[u16]) { DeleteFileW(z(&join(&dir(), n)).as_ptr()); }
/// The taskbar has seen a new copy.
pub unsafe fn noticed() {
    if IsClipboardFormatAvailable(format("ExcludeClipboardContentFromMonitorProcessing")) != 0 || IsClipboardFormatAvailable(format("Clipboard Viewer Ignore")) != 0 || ![TEXT, DIB, FILES].iter().any(|&f| IsClipboardFormatAvailable(f) != 0) { return; } shell::me("--clip");
}
/// Deletes everything that was not kept.
pub unsafe fn forget() { for n in saved() { if !kept(&n) { drop_file(&n); } } }
unsafe fn open() -> bool { for _ in 0..20 { if OpenClipboard(sheet::window()) != 0 { return true; } Sleep(15); } false }
unsafe fn bytes(f: u32) -> Vec<u8> { let h = GetClipboardData(f); if h.is_null() { return vec![]; } let p = GlobalLock(h) as *const u8; if p.is_null() { return vec![]; } let v = core::slice::from_raw_parts(p, GlobalSize(h).min(256 << 20)).to_vec(); GlobalUnlock(h); v }
/// `--clip`: saves what is on the clipboard now.
pub unsafe fn save() {
    if !open() { return; } let may = format("CanIncludeInClipboardHistory"); if IsClipboardFormatAvailable(may) != 0 && bytes(may).iter().take(4).all(|&b| b == 0) { CloseClipboard(); return; }
    let (kind, b): (&str, Vec<u8>) = if IsClipboardFormatAvailable(FILES) != 0 { let h = GetClipboardData(FILES); let v = if h.is_null() { vec![] } else { ui::dropped(h as _) }; let mut t: W = vec![]; for f in v { t.extend(f); t.push(10); } ("lst", t.iter().flat_map(|c| c.to_le_bytes()).collect()) }
    else if IsClipboardFormatAvailable(TEXT) != 0 { let b = bytes(TEXT); let n = b.chunks_exact(2).position(|c| c == [0, 0]).map_or(b.len() / 2, |n| n); ("txt", b[..(n * 2).min(4 << 20)].to_vec()) }
    else { ("png", image()) }; CloseClipboard();
    if b.is_empty() || kind == "txt" && b.chunks_exact(2).all(|c| u16::from_le_bytes([c[0], c[1]]) <= 32) { return; }
    let all = saved(); if let Some(o) = all.iter().find(|o| is(ext(o), kind) && fs::read(&join(&dir(), o), 256 << 20).as_ref() == Some(&b)) { MoveFileW(z(&join(&dir(), o)).as_ptr(), z(&join(&dir(), &stamp(kept(o), kind))).as_ptr()); return; }
    CreateDirectoryW(z(&parent(&dir())).as_ptr(), null()); fs::write(&join(&dir(), &stamp(false, kind)), &b); for o in all.iter().filter(|o| !kept(o)).skip(39) { drop_file(o); }
    let w = FindWindowW(uz("FeatherClips").as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_APP + 1, 0, 0); }
}
unsafe fn image() -> Vec<u8> {
    let b = GetClipboardData(2); let mut m: BITMAP = zeroed(); if b.is_null() || GetObjectW(b as _, size_of::<BITMAP>() as i32, &mut m as *mut _ as _) == 0 { return vec![]; } let (w, h) = (m.bmWidth, m.bmHeight); if w < 1 || h < 1 || w as i64 * h as i64 > 60_000_000 { return vec![]; }
    let mut v = vec![0u32; (w * h) as usize]; let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; let dc = GetDC(null_mut()); GetDIBits(dc, b as _, 0, h as u32, v.as_mut_ptr() as _, &mut i, DIB_RGB_COLORS); ReleaseDC(null_mut(), dc); png(w, h, &v)
}
/// A PNG file without transparency.
pub fn png(w: i32, h: i32, px: &[u32]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(px.len() * 3 + h as usize); for row in px.chunks_exact(w as usize) { // Each byte as the difference from its left neighbour, which packs far better.
        raw.push(1u8); let mut l = 0u32; for &c in row { for s in [16, 8, 0] { raw.push(((c >> s) as u8).wrapping_sub((l >> s) as u8)); } l = c; } }
    let z = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 3); let mut t = [0u32; 256]; for (i, e) in t.iter_mut().enumerate() { let mut c = i as u32; for _ in 0..8 { c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }; } *e = c; }
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec(); let mut part = |k: &[u8; 4], d: &[u8]| { o.extend((d.len() as u32).to_be_bytes()); let s = o.len(); o.extend(k); o.extend(d); let mut c = u32::MAX; for b in &o[s..] { c = t[((c ^ *b as u32) & 255) as usize] ^ (c >> 8); } o.extend((!c).to_be_bytes()); };
    let mut head = vec![]; head.extend((w as u32).to_be_bytes()); head.extend((h as u32).to_be_bytes()); head.extend([8, 2, 0, 0, 0]); part(b"IHDR", &head); part(b"IDAT", &z); part(b"IEND", &[]); o
}
/// Puts a picture on the clipboard.
pub unsafe fn put_image(h: HWND, w: i32, g: i32, px: &[u32]) {
    // The clipboard is the same on every desktop, so tests must not touch it.
    if cfg!(feature = "hidden-desktop-tests") { fs::write(&join(&env("APPDATA"), &u("Feather\\copied.png")), &png(w, g, px)); return; }
    let m = GlobalAlloc(GMEM_MOVEABLE, 40 + px.len() * 4); let p = GlobalLock(m) as *mut u8; if p.is_null() { return; } let mut i: BITMAPINFOHEADER = zeroed(); i.biSize = 40; i.biWidth = w; i.biHeight = g; i.biPlanes = 1; i.biBitCount = 32; *(p as *mut BITMAPINFOHEADER) = i;
    for y in 0..g as usize { memcpy(p.add(40 + (g as usize - 1 - y) * w as usize * 4), px[y * w as usize..].as_ptr() as _, w as usize * 4); } GlobalUnlock(m); if OpenClipboard(h) != 0 { EmptyClipboard(); SetClipboardData(DIB, m); CloseClipboard(); }
}

struct Item { name: W, kind: u8, text: W, small: Option<(i32, i32, Vec<u32>)> }
struct Clips { all: Vec<Item>, show: Vec<usize>, f: Field, tab: usize, sel: usize, pos: f32, to: f32, big: Option<(W, (i32, i32, Vec<u32>))>, back: usize }
const TABS: [&str; 4] = ["All", "Pictures", "Texts", "Files"];
fn words(b: &[u8]) -> W { b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() }
impl Clips {
    unsafe fn load(&mut self) {
        let mut v: Vec<Item> = saved().into_iter().map(|n| { let p = join(&dir(), &n); let kind = if is(ext(&n), "png") { 1 } else if is(ext(&n), "txt") { 2 } else { 3 }; let (text, small) = if kind == 1 { (u("Picture"), glass::picture(&p, 120, 88, true)) } else { (words(&fs::read(&p, 16 << 10).unwrap_or_default()), None) }; Item { name: n, kind, text, small } }).collect(); v.sort_by_key(|i| !kept(&i.name)); self.all = v; self.filter();
    }
    fn filter(&mut self) { let q = low(&self.f.text); let t = self.tab as u8; self.show = (0..self.all.len()).filter(|&i| { let a = &self.all[i]; (t == 0 || a.kind == t) && (q.is_empty() || low(&a.text).windows(q.len()).any(|w| w == q)) }).collect(); self.sel = self.sel.min(self.show.len().saturating_sub(1)); self.pos = 0.0; self.to = 0.0; sheet::again(); }
    fn step(&mut self, d: i32) { let n = self.show.len() as i32; if n == 0 { return; } self.sel = (self.sel as i32 + d).clamp(0, n - 1) as usize; let y = self.sel as i32 * 62; if y < self.to as i32 { self.to = y as f32; } else if y + 62 > self.to as i32 + 368 { self.to = (y + 62 - 368) as f32; } sheet::moving(); }
    unsafe fn act(&mut self, what: u8) {
        let Some(&i) = self.show.get(self.sel) else { return }; let n = self.all[i].name.clone(); let p = join(&dir(), &n);
        match what { 1 => { drop_file(&n); self.load(); } 2 => { let mut m = n.clone(); m[16] = if kept(&n) { 114 } else { 107 }; MoveFileW(z(&p).as_ptr(), z(&join(&dir(), &m)).as_ptr()); self.load(); self.sel = self.show.iter().position(|&i| self.all[i].name == m).unwrap_or(0); }
            _ => { let h = sheet::window(); match self.all[i].kind { 1 => if let Some((w, g, v)) = glass::picture(&p, 30000, 30000, false) { put_image(h, w, g, &v); }, 2 => ui::clip_text(h, &words(&fs::read(&p, 64 << 20).unwrap_or_default())), _ => { let t = words(&fs::read(&p, 4 << 20).unwrap_or_default()); let v: Vec<W> = t.split(|&c| c == 10).filter(|f| !f.is_empty()).map(|f| f.to_vec()).collect(); ui::clip_put(h, &v, false); } }
                ShowWindow(h, SW_HIDE); let b = self.back as HWND; if IsWindow(b) != 0 && !cfg!(feature = "hidden-desktop-tests") { SetForegroundWindow(b); Sleep(60); if GetForegroundWindow() == b { let mut k: [INPUT; 4] = zeroed(); for (q, (v, f)) in k.iter_mut().zip([(VK_CONTROL, 0), (86, 0), (86, KEYEVENTF_KEYUP), (VK_CONTROL, KEYEVENTF_KEYUP)]) { q.r#type = INPUT_KEYBOARD; q.Anonymous.ki.wVk = v; q.Anonymous.ki.dwFlags = f; } SendInput(4, k.as_ptr(), size_of::<INPUT>() as i32); } } sheet::close(); } }
    }
}
impl View for Clips {
    fn size(&mut self) -> (i32, i32) { (798, 562) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.text((17, 600), &u("Clipboard"), &g.r(24, 16, 200, 52), k.text); g.field(&self.f, "Search", 0xE721, &g.r(210, 16, 728, 52)); g.button(15, 0xE74D, &g.r(738, 16, 774, 52), 1);
        for (i, t) in TABS.iter().enumerate() { let x = 20 + i as i32 * 89; g.pill(t, &g.r(x, 64, x + 84, 98), 10 + i as u32, i == self.tab); }
        let v = g.r(16, 110, 372, 494); let off = p(self.pos as i32); g.clip(Some(v)); if self.show.is_empty() { g.text(BODY, &u(if self.all.is_empty() { "Copy something and it appears here" } else { "Nothing fits" }), &g.r(28, 112, 372, 150), k.dim); }
        for (n, &i) in self.show.iter().enumerate() {
            let a = &self.all[i]; let mut r = g.r(16, 110 + n as i32 * 62, 366, 110 + n as i32 * 62 + 58); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } g.row(&r, 14, 1000 + n as u32, n == self.sel); if n == self.sel { unsafe { g.c.ring(&r, p(14), p(2) as f32, k.accent, 256); } }
            let q = rc(r.left + p(8), r.top + p(7), r.left + p(68), r.bottom - p(7)); match &a.small { Some((w, h, v)) => unsafe { g.c.pic(v, *w, *h, &q, p(8), 256); }, None => { g.fill(&q, 8, k.ink, k.card); g.sym(17, if a.kind == 2 { 0xE8D2 } else { 0xE8A5 }, &q, k.accent); } }
            let one: W = if a.kind == 3 { let f: Vec<&[u16]> = a.text.split(|&c| c == 10).filter(|f| !f.is_empty()).collect(); let first = f.first().map_or(vec![], |f| base(f).to_vec()); if f.len() > 1 { cat(&[&first, &u(&format!(" and {} more", f.len() - 1))]) } else { first } } else { a.text.iter().copied().skip_while(|&c| c <= 32).take(200).map(|c| if c < 32 { 32 } else { c }).collect() };
            let t = rc(r.left + p(78), r.top, r.right - p(if kept(&a.name) { 36 } else { 10 }), r.bottom); g.text(BODY, &one, &t, k.text); if kept(&a.name) { g.sym(13, 0xE718, &rc(r.right - p(34), r.top, r.right - p(8), r.bottom), k.accent); }
        }
        g.clip(None); g.thumb(&g.r(16, 110, 376, 494), p(self.show.len() as i32 * 62), off); let c = g.r(388, 64, 782, 494); g.card(&c, 18, 0);
        if let Some(&i) = self.show.get(self.sel) {
            let n = self.all[i].name.clone(); let q = g.r(404, 80, 766, 432);
            if self.all[i].kind == 1 { if self.big.as_ref().is_none_or(|b| b.0 != n) { self.big = unsafe { glass::picture(&join(&dir(), &n), q.right - q.left, q.bottom - q.top, false) }.map(|b| (n.clone(), b)); } if let Some((_, (w, h, v))) = &self.big { let (l, t) = ((q.left + q.right - w) / 2, (q.top + q.bottom - h) / 2); unsafe { g.c.pic(v, *w, *h, &rc(l, t, l + w, t + h), p(10), 256); } } }
            else { let t = self.all[i].text.clone(); g.wrap(BODY, &t[..t.len().min(3000)], &q, k.text); }
            g.pill("Paste", &g.r(650, 444, 766, 480), 2, true); g.button(15, if kept(&n) { 0xE77A } else { 0xE718 }, &g.r(404, 444, 440, 480), 3); g.button(15, 0xE74D, &g.r(446, 444, 482, 480), 4); g.text(SMALL, &u(["", "Picture", "Text", "Files"][self.all[i].kind as usize]), &g.r(494, 444, 640, 480), k.dim);
        }
        let mut x = 24; for (key, t) in [("Enter", "paste"), ("Ctrl+P", "keep"), ("Del", "delete"), ("Tab", "kind"), ("Esc", "close")] { let w = g.wide((11, 600), &u(key)) * 96 / p(96) + 14; let r = g.r(x, 512, x + w, 536); g.card(&r, 7, 0); g.mid((11, 600), &u(key), &r, k.text); g.text(SMALL, &u(t), &g.r(x + w + 7, 512, x + w + 90, 536), k.dim); x += w + 22 + g.wide(SMALL, &u(t)) * 96 / p(96); }
    }
    fn click(&mut self, id: u32, right: bool) { unsafe { match id { 1 => { forget(); self.load(); } 2 => self.act(0), 3 => self.act(2), 4 => self.act(1), 10..=13 => { self.tab = id as usize - 10; self.sel = 0; self.filter(); } 1000.. => { let n = (id - 1000) as usize; if right { self.sel = n; self.act(2); } else if self.sel == n { self.act(0); } else { self.sel = n; } } _ => {} } } }
    fn key(&mut self, k: u16) -> bool { unsafe { match k { VK_DOWN => self.step(1), VK_UP => self.step(-1), VK_NEXT => self.step(6), VK_PRIOR => self.step(-6), VK_RETURN => self.act(0), VK_DELETE if self.f.at >= self.f.text.len() && !self.f.all => self.act(1), VK_TAB => { self.tab = (self.tab + if GetKeyState(VK_SHIFT as i32) < 0 { 3 } else { 1 }) % 4; self.sel = 0; self.filter(); } k => return self.f.key(k) } true } }
    fn ch(&mut self, c: u16) { if c == 16 { unsafe { self.act(2); } sheet::again(); } else if self.f.ch(c) { self.sel = 0; self.filter(); } }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to as i32 - d * 93).clamp(0, (self.show.len() as i32 * 62 - 384).max(0)) as f32; sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, _: usize, _: isize) { if m == WM_APP + 1 { unsafe { self.load(); } } }
}
pub unsafe fn run(x: i32, y: i32, w: i32) { let back = GetForegroundWindow() as usize; sheet::run("FeatherClips", x, y, w, false, || { let mut c = Clips { all: vec![], show: vec![], f: Field::default(), tab: 0, sel: 0, pos: 0.0, to: 0.0, big: None, back }; c.load(); Box::new(c) }); }
/// Removes the list, kept entries included (used by the uninstaller).
pub unsafe fn wipe() { for n in saved() { drop_file(&n); } RemoveDirectoryW(z(&dir()).as_ptr()); }
