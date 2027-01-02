//! Win+. : emoji and signs to put into whatever is being typed in. The pictures come from Windows' own colour font, drawn only when they
//! come into view; the names are packed into the program (see res/make-emoji.py).
use crate::{glass::{pal, rc}, goto::fuzzy, ini, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}, ui};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::*, SystemInformation::GetTickCount64, Threading::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

static NAMES: &[u8] = include_bytes!("../res/emoji.bin");
pub const FILE: &str = "emoji.ini";
const COLS: usize = 10;
const CELL: i32 = 44;
const VIEW: i32 = CELL * 7;
const TABS: [(&str, u16); 9] = [("Used lately", 0xE81C), ("Smileys", 0xE76E), ("People", 0xE77B), ("Nature", 0xE706), ("Food", 0xEC32), ("Places", 0xE804), ("Things", 0xE719), ("Signs", 0xE734), ("Letters", 0xE8D2)];
struct Sign { t: W, name: W, tab: u8 }
struct Emoji { all: Vec<Sign>, pics: Vec<Option<Vec<u32>>>, pen: Option<Option<Pen>>, kept: Option<Kept>, px: i32, f: Field, tab: usize, show: Vec<usize>, used: Vec<W>, sel: usize, pos: f32, to: f32, more: W, back: HWND }

/// The pictures drawn so far, in a file next to the wallpaper's: drawing them takes long and brings in 20 MB of Windows. It starts with a key
/// and a table that says for each sign at which place its picture is (0: none yet); new ones are added at the end.
pub fn kept() -> W { join(&parent(&crate::desk::kept()), &u("emoji.bin")) }
struct Kept { f: HANDLE, at: Vec<u16>, last: u16, size: usize }
impl Kept {
    unsafe fn open(size: i32, n: usize) -> Option<Kept> {
        use windows_sys::Win32::Storage::FileSystem::*; let path = kept(); CreateDirectoryW(z(&parent(&path)).as_ptr(), null());
        // Another size on the screen, other names or another font: start over.
        let mut a: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); GetFileAttributesExW(z(&join(&env("SystemRoot"), &u("Fonts\\seguiemj.ttf"))).as_ptr(), GetFileExInfoStandard, &mut a as *mut _ as _); let e = NAMES.len(); let sum = u32::from_be_bytes([NAMES[e - 4], NAMES[e - 3], NAMES[e - 2], NAMES[e - 1]]);
        let key = [(n as u64) << 32 | size as u64, (sum as u64) << 32 | a.nFileSizeLow as u64, (a.ftLastWriteTime.dwHighDateTime as u64) << 32 | a.ftLastWriteTime.dwLowDateTime as u64];
        let f = CreateFileW(z(&path).as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_ALWAYS, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, null_mut()); if f == INVALID_HANDLE_VALUE { return None; }
        let mut k = Kept { f, at: vec![0; n], last: 0, size: (size * size) as usize }; let mut old = [0u64; 3];
        let t = k.at.as_mut_ptr(); if !(k.io(0, old.as_mut_ptr() as _, 24, false) && old == key && k.io(24, t as _, n * 2, false)) { k.at.fill(0); SetFilePointerEx(f, 0, null_mut(), FILE_BEGIN); SetEndOfFile(f); if !k.io(0, key.as_ptr() as _, 24, true) || !k.save() { return None; } }
        k.last = k.at.iter().copied().max().unwrap_or(0); Some(k)
    }
    unsafe fn io(&self, at: usize, p: *mut u8, n: usize, write: bool) -> bool { use windows_sys::Win32::Storage::FileSystem::*; let mut d = 0; SetFilePointerEx(self.f, at as i64, null_mut(), FILE_BEGIN) != 0 && (if write { WriteFile(self.f, p, n as u32, &mut d, null_mut()) } else { ReadFile(self.f, p, n as u32, &mut d, null_mut()) }) != 0 && d as usize == n }
    fn place(&self, k: u16) -> usize { 24 + self.at.len() * 2 + (k as usize - 1) * self.size * 4 }
    /// One that can't be read loses its place: the file may grow over it, and then it would be blank.
    unsafe fn get(&mut self, i: usize) -> Option<Vec<u32>> { let k = self.at[i]; if k == 0 || k as usize > self.at.len() { return None; } let mut v = vec![0u32; self.size]; if self.io(self.place(k), v.as_mut_ptr() as _, self.size * 4, false) { Some(v) } else { self.at[i] = 0; None } }
    unsafe fn put(&mut self, i: usize, v: &[u32]) { if v.len() == self.size && (self.last as usize) < self.at.len() && self.io(self.place(self.last + 1), v.as_ptr() as _, self.size * 4, true) { self.last += 1; self.at[i] = self.last; } }
    /// The table goes last: what it points to is there by then.
    unsafe fn save(&self) -> bool { self.io(24, self.at.as_ptr() as _, self.at.len() * 2, true) }
}
impl Drop for Kept { fn drop(&mut self) { unsafe { CloseHandle(self.f); } } }

/// Direct2D, by its method numbers: the only part of Windows that draws this font in colour. Everything is done by the processor, which
/// needs far less memory than waking up the graphics driver.
/// How many signs are drawn at a time.
const MANY: usize = 16;
struct Pen { rt: P, brush: P, format: P, dc: HDC, bmp: HBITMAP, px: *mut u32, size: i32 }
impl Pen {
    unsafe fn new(size: i32) -> Option<Pen> {
        let get = |dll: &str, name: &[u8]| GetProcAddress(LoadLibraryExW(uz(dll).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), name.as_ptr());
        let d2: unsafe extern "system" fn(u32, *const windows_sys::core::GUID, *const c_void, *mut P) -> i32 = core::mem::transmute(get("d2d1.dll", b"D2D1CreateFactory\0")?);
        let dw: unsafe extern "system" fn(u32, *const windows_sys::core::GUID, *mut P) -> i32 = core::mem::transmute(get("dwrite.dll", b"DWriteCreateFactory\0")?);
        let (mut a, mut b): (P, P) = (null_mut(), null_mut()); if d2(0, &guid(0x06152247, 0x6f50, 0x465a, [0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07]), null(), &mut a) < 0 || dw(0, &guid(0xb859ee5a, 0xd838, 0x4b5b, [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48]), &mut b) < 0 { return None; }
        // Software, 32 bits with transparency, 96 dpi so that a unit is a pixel.
        let want: [u32; 7] = [1, 87, 1, 96f32.to_bits(), 96f32.to_bits(), 0, 0]; let mut rt: P = null_mut(); if vt::<unsafe extern "system" fn(P, *const u32, *mut P) -> i32>(a, 16)(a, want.as_ptr(), &mut rt) < 0 { return None; }
        let mut format: P = null_mut(); if vt::<unsafe extern "system" fn(P, *const u16, P, u32, u32, u32, f32, *const u16, *mut P) -> i32>(b, 15)(b, uz("Segoe UI Emoji").as_ptr(), null_mut(), 400, 0, 5, size as f32 * 0.74, uz("en-us").as_ptr(), &mut format) < 0 { return None; }
        for slot in [3, 4] { vt::<unsafe extern "system" fn(P, u32) -> i32>(format, slot)(format, 2); }
        let mut brush: P = null_mut(); let white = [1f32; 4]; if vt::<unsafe extern "system" fn(P, *const f32, P, *mut P) -> i32>(rt, 8)(rt, white.as_ptr(), null_mut(), &mut brush) < 0 { return None; }
        let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = size * 2 * MANY as i32; i.bmiHeader.biHeight = -size; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; let mut px = null_mut(); let dc = CreateCompatibleDC(null_mut()); let bmp = CreateDIBSection(null_mut(), &i, DIB_RGB_COLORS, &mut px, null_mut(), 0); if px.is_null() { return None; } SelectObject(dc, bmp as _);
        Some(Pen { rt, brush, format, dc, bmp, px: px as _, size })
    }
    /// Up to MANY signs in one go, which takes much less than one after the other.
    unsafe fn draw(&self, t: &[&[u16]]) -> Option<Vec<Vec<u32>>> {
        let n = self.size; let w = n * 2 * MANY as i32; let all = rc(0, 0, w, n); if vt::<unsafe extern "system" fn(P, HDC, *const RECT) -> i32>(self.rt, 57)(self.rt, self.dc, &all) < 0 { return None; }
        vt::<unsafe extern "system" fn(P)>(self.rt, 48)(self.rt); let none = [0f32; 4]; vt::<unsafe extern "system" fn(P, *const f32)>(self.rt, 47)(self.rt, none.as_ptr());
        for (i, t) in t.iter().take(MANY).enumerate() { let x = (i as i32 * 2 * n) as f32; let n = n as f32; let at = [x - n, 0.0, x + n * 2.0, n]; vt::<unsafe extern "system" fn(P, *const u16, u32, P, *const f32, P, u32, u32)>(self.rt, 27)(self.rt, t.as_ptr(), t.len() as u32, self.format, at.as_ptr(), self.brush, 4, 0); }
        let ok = vt::<unsafe extern "system" fn(P, *mut u64, *mut u64) -> i32>(self.rt, 49)(self.rt, null_mut(), null_mut()) >= 0; GdiFlush(); let px = core::slice::from_raw_parts(self.px, (w * n) as usize); ok.then(|| (0..t.len().min(MANY)).map(|i| (0..n).flat_map(|y| { let a = (y * w + i as i32 * 2 * n) as usize; px[a..a + n as usize].iter().copied() }).collect()).collect())
    }
}
impl Drop for Pen { fn drop(&mut self) { unsafe { release(self.brush); release(self.format); release(self.rt); DeleteDC(self.dc); DeleteObject(self.bmp as _); } } }

fn list() -> Vec<Sign> {
    let b = miniz_oxide::inflate::decompress_to_vec_zlib(&NAMES[4..]).unwrap_or_default(); let t = core::str::from_utf8(&b).unwrap_or(""); let mut tab = 0; let mut v = vec![];
    for l in t.split('\n') { if l.starts_with('#') { tab += 1; } else if let Some((c, n)) = l.split_once('\t') { v.push(Sign { t: u(c), name: u(n), tab }); } } v
}
impl Emoji {
    fn find(&mut self) {
        let q = low(&self.f.text); self.sel = 0; self.pos = 0.0; self.to = 0.0;
        if q.is_empty() { self.show = if self.tab == 0 { self.used.iter().filter_map(|t| self.all.iter().position(|s| s.t == *t)).collect() } else { (0..self.all.len()).filter(|&i| self.all[i].tab as usize == self.tab).collect() }; }
        else { let mut v: Vec<(i32, usize)> = self.all.iter().enumerate().filter_map(|(i, s)| { let mut n = 0; for p in q.split(|&c| c == 32).filter(|p| !p.is_empty()) { n += fuzzy(p, &s.name).filter(|&k| k > 700)?; } Some((n + if self.used.contains(&s.t) { 100 } else { 0 }, i)) }).collect(); v.sort_by_key(|x| (-x.0, x.1)); self.show = v.into_iter().map(|x| x.1).collect(); }
        sheet::again();
    }
    fn max(&self) -> f32 { (self.show.len().div_ceil(COLS) as i32 * CELL - VIEW).max(0) as f32 }
    fn step(&mut self, d: i32) { let n = self.show.len() as i32; if n == 0 { return; } let to = self.sel as i32 + d; if to >= 0 && (to < n || d == 1) { self.sel = to.min(n - 1) as usize; } else if d > 1 && (n - 1) / COLS as i32 > self.sel as i32 / COLS as i32 { self.sel = n as usize - 1; } let y = (self.sel / COLS) as f32 * CELL as f32; self.to = self.to.clamp(y - (VIEW - CELL) as f32, y).max(0.0); sheet::moving(); }
    /// Notes a sign as used and, unless more are to follow, types all of them into the window that was in front.
    unsafe fn pick(&mut self, n: usize, stay: bool) {
        if let Some(&i) = self.show.get(n) { let t = self.all[i].t.clone(); self.more.extend(&t); self.used.retain(|x| *x != t); self.used.insert(0, t); self.used.truncate(COLS * 5); if self.tab == 0 && self.f.text.is_empty() { self.sel = 0; self.show = self.used.iter().filter_map(|t| self.all.iter().position(|s| s.t == *t)).collect(); } } if stay || self.more.is_empty() { sheet::again(); return; }
        ini::save(FILE, &self.used.iter().map(|t| ("e", t.clone())).collect::<Vec<_>>()); let h = sheet::window(); let t = core::mem::take(&mut self.more); ShowWindow(h, SW_HIDE);
        if cfg!(feature = "hidden-desktop-tests") { ini::save("typed.ini", &[("t", t)]); sheet::close(); return; }
        let b = self.back; if IsWindow(b) != 0 { SetForegroundWindow(b); Sleep(80); }
        if !b.is_null() && GetForegroundWindow() == b { let v: Vec<INPUT> = t.iter().flat_map(|&c| [0, KEYEVENTF_KEYUP].map(|f| { let mut q: INPUT = zeroed(); q.r#type = INPUT_KEYBOARD; q.Anonymous.ki.wScan = c; q.Anonymous.ki.dwFlags = KEYEVENTF_UNICODE | f; q })).collect(); SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32); } else { ui::clip_text(h, &t); } sheet::close();
    }
}
impl View for Emoji {
    fn size(&mut self) -> (i32, i32) { (COLS as i32 * CELL + 36, 486) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; let w = COLS as i32 * CELL + 36; g.field(&self.f, "Search emoji and signs", 0xE721, &g.r(16, 16, w - 16, 54)); let t = (w - 32) / TABS.len() as i32;
        for (i, (_, s)) in TABS.iter().enumerate() { let x = 16 + i as i32 * t; let r = g.r(x + 3, 62, x + t - 3, 96); let on = self.f.text.is_empty() && i == self.tab; g.row(&r, 10, 10 + i as u32, on); g.sym(16, *s, &r, if on { k.accent } else { k.dim }); }
        let v = g.r(16, 104, w - 12, 104 + VIEW); let off = p(self.pos as i32); g.clip(Some(v)); let size = p(30); if self.px != size { self.px = size; self.pics = self.all.iter().map(|_| None).collect(); self.pen = None; self.kept = None; self.kept = unsafe { Kept::open(size, self.all.len()) }; } let (start, mut rest) = (unsafe { GetTickCount64() }, false);
        // What can be seen and has no picture yet.
        let first = (self.pos.max(0.0) as i32 / CELL) as usize * COLS; let seen = self.show.iter().skip(first).take((VIEW / CELL + 2) as usize * COLS); let mut need: Vec<usize> = seen.copied().filter(|&i| self.pics[i].is_none() && self.all[i].tab != 8).collect();
        if let Some(k) = &mut self.kept { need.retain(|&i| { self.pics[i] = unsafe { k.get(i) }; self.pics[i].is_none() }); } let new = !need.is_empty();
        if new && self.pen.is_none() { self.pen = Some(unsafe { Pen::new(size) }); }
        if let Some(Some(d)) = &self.pen { for v in need.chunks(MANY) { if unsafe { GetTickCount64() } - start > 20 { rest = true; break; } let t: Vec<&[u16]> = v.iter().map(|&i| &self.all[i].t[..]).collect(); let p = unsafe { d.draw(&t) }; match p { Some(p) => for (&i, p) in v.iter().zip(p) { if let Some(k) = &mut self.kept { unsafe { k.put(i, &p); } } self.pics[i] = Some(p); }, None => break } } }
        if new { if let Some(k) = &self.kept { unsafe { k.save(); } } }
        for (n, &i) in self.show.iter().enumerate() {
            let (x, y) = (16 + (n % COLS) as i32 * CELL, 104 + (n / COLS) as i32 * CELL); let mut r = g.r(x, y, x + CELL - 2, y + CELL - 2); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } g.row(&r, 10, 1000 + n as u32, n == self.sel); if n == self.sel { unsafe { g.c.ring(&r, p(10), p(2) as f32, k.accent, 256); } }
            if self.all[i].tab == 8 { g.mid((20, 400), &self.all[i].t, &r, k.text); continue; } if rest && self.pics[i].is_none() { continue; }
            let (l, t) = ((r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2); match &self.pics[i] { Some(b) => unsafe { g.c.pic(b, size, size, &rc(l, t, l + size, t + size), 0, 256); }, None => g.mid((20, 400), &self.all[i].t, &r, k.text) }
        }
        // Each picture takes a few milliseconds, so the panel shows at once and the rest of them follow.
        if rest { sheet::timer(2, 1); } g.clip(None); g.thumb(&g.r(16, 104, w - 8, 104 + VIEW), p(self.show.len().div_ceil(COLS) as i32 * CELL), off); if self.show.is_empty() { g.mid(BODY, &u(if self.f.text.is_empty() { "What you use appears here" } else { "Nothing fits" }), &g.r(40, 220, w - 40, 260), k.dim); }
        let n = if g.hot >= 1000 { g.hot as usize - 1000 } else { self.sel }; let name = if (10..19).contains(&g.hot) { u(TABS[g.hot as usize - 10].0) } else { self.show.get(n).map_or(vec![], |&i| { let mut t: W = self.all[i].name.iter().copied().take_while(|&c| c != 124).collect(); if let Some(c) = t.first_mut() { if (97..123).contains(c) { *c -= 32; } } t }) };
        if self.more.is_empty() { g.text(BOLD, &name, &g.r(24, 420, w - 20, 446), k.text); g.text(SMALL, &u("Enter types it, right-click or Shift+Enter collects several"), &g.r(24, 446, w - 20, 474), k.dim); }
        else { g.text(BOLD, &name, &g.r(24, 420, w - 130, 446), k.text); g.text(SMALL, &u(&format!("{} collected", self.count())), &g.r(24, 446, w - 130, 474), k.dim); g.pill("Type them", &g.r(w - 124, 428, w - 16, 466), 2, true); }
    }
    fn click(&mut self, id: u32, right: bool) { unsafe { match id { 2 => self.pick(usize::MAX, false), 10..=18 => { self.tab = id as usize - 10; self.f.take(); self.find(); } 1000.. => { self.sel = id as usize - 1000; self.pick(self.sel, right); } _ => {} } } }
    fn key(&mut self, k: u16) -> bool { let (c, shift) = (COLS as i32, unsafe { GetKeyState(VK_SHIFT as i32) < 0 }); match k {
        VK_RIGHT => self.step(1), VK_LEFT => self.step(-1), VK_DOWN => self.step(c), VK_UP => self.step(-c), VK_NEXT => for _ in 0..6 { self.step(c) }, VK_PRIOR => for _ in 0..6 { self.step(-c) },
        VK_TAB => { self.f.take(); self.tab = (self.tab + if shift { TABS.len() - 1 } else { 1 }) % TABS.len(); self.find(); } VK_RETURN => unsafe { self.pick(self.sel, shift) }, k => return self.f.key(k) } true }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { self.find(); } }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to - d as f32 * CELL as f32 * 2.0).clamp(0.0, self.max()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, _: isize) { if m == WM_TIMER && w == 2 { unsafe { KillTimer(sheet::window(), 2); } sheet::again(); } }
}
impl Emoji { fn count(&self) -> usize { let (mut t, mut n) = (&self.more[..], 0); while !t.is_empty() { let l = self.all.iter().filter(|s| t.starts_with(&s.t)).map(|s| s.t.len()).max().unwrap_or(1); t = &t[l..]; n += 1; } n } }
pub unsafe fn run(x: i32, y: i32, w: i32) {
    let back = GetForegroundWindow();
    sheet::run("FeatherEmoji", x, y, w, false, || { let used: Vec<W> = ini::load(FILE).into_iter().map(|x| x.1).collect(); let mut e = Emoji { all: list(), pics: vec![], pen: None, kept: None, px: 0, f: Field::default(), tab: used.is_empty() as usize, show: vec![], used, sel: 0, pos: 0.0, to: 0.0, more: vec![], back }; e.find(); Box::new(e) });
}
