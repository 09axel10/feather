//! Finding files on all drives by name, and finding files that are there twice. Both read every folder with several threads into one compact
//! list that exists only while the window is open: no index on the disk, no service.
use crate::{fs::{self, DIR}, glass::{pal, rc}, helper, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}, shell};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, Storage::FileSystem::*, System::{SystemInformation::*, Threading::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

/// A name in the shared text and the folder it is in (a number in `dirs`).
#[derive(Clone, Copy)] struct Rec { up: u32, off: u32, len: u16 }
struct Store { lock: SRWLOCK, text: Vec<u8>, dirs: Vec<Rec>, files: Vec<Rec>, sizes: Vec<u64>, todo: Vec<u32>, busy: usize }
static mut D: *mut Store = null_mut();
static STOP: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicUsize = AtomicUsize::new(0);
const TOP: u32 = u32::MAX;
fn with<R>(f: impl FnOnce(&mut Store) -> R) -> R { unsafe { let s = &mut *D; AcquireSRWLockExclusive(&mut s.lock); let r = f(s); ReleaseSRWLockExclusive(&mut s.lock); r } }
impl Store {
    fn name(&self, r: &Rec) -> &[u8] { &self.text[r.off as usize..r.off as usize + r.len as usize] }
    fn dir(&self, mut i: u32) -> W { let mut v = vec![]; while i != TOP { let r = &self.dirs[i as usize]; v.push(utf8(self.name(r))); i = r.up; } let mut p = v.pop().unwrap_or_default(); for n in v.into_iter().rev() { p = join(&p, &n); } p }
}
fn add(t: &mut Vec<u8>, up: u32, n: &[u16]) -> Rec { let off = t.len(); for c in char::decode_utf16(n.iter().copied()) { let mut b = [0; 4]; t.extend_from_slice(c.unwrap_or('\u{FFFD}').encode_utf8(&mut b).as_bytes()); } Rec { up, off: off as u32, len: (t.len() - off) as u16 } }
fn cores() -> usize { unsafe { let mut i: SYSTEM_INFO = zeroed(); GetSystemInfo(&mut i); (i.dwNumberOfProcessors as usize).clamp(2, 8) } }
/// Reads everything below `roots`. `twice`: also keep sizes, and leave out hidden folders, empty files and files that are only online.
unsafe fn read(roots: &[W], twice: bool) {
    let mut s = Box::new(Store { lock: SRWLOCK_INIT, text: vec![], dirs: vec![], files: vec![], sizes: vec![], todo: vec![], busy: 0 }); for r in roots { let d = add(&mut s.text, TOP, r); s.todo.push(s.dirs.len() as u32); s.dirs.push(d); }
    D = Box::into_raw(s); let n = cores(); LEFT.store(n, SeqCst);
    for _ in 0..n { if !spawn(move || {
        while !STOP.load(Relaxed) {
            let job = with(|s| match s.todo.pop() { Some(i) => { s.busy += 1; Some(Some((i, s.dir(i)))) } None if s.busy > 0 => Some(None), None => None });
            let Some(job) = job else { break }; let Some((i, p)) = job else { Sleep(2); continue };
            let (mut text, mut dirs, mut files, mut sizes): (Vec<u8>, Vec<Rec>, Vec<Rec>, Vec<u64>) = Default::default();
            fs::each(&p, |n, a, size, _, tag| {
                if a & DIR != 0 { if fs::is_link(a, tag) || twice && a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 || is(n, "$recycle.bin") || is(n, "winsxs") { return true; } dirs.push(add(&mut text, i, n)); }
                else if !twice { files.push(add(&mut text, i, n)); } else if size > 0 && a & (0x40_1000 | FILE_ATTRIBUTE_REPARSE_POINT) == 0 { files.push(add(&mut text, i, n)); sizes.push(size); } !STOP.load(Relaxed) });
            with(|s| { let o = s.text.len() as u32; s.text.extend_from_slice(&text); let up = |r: Rec| Rec { off: r.off + o, ..r }; for d in dirs { s.todo.push(s.dirs.len() as u32); s.dirs.push(up(d)); } s.files.extend(files.into_iter().map(up)); s.sizes.extend(sizes); s.busy -= 1; });
        } LEFT.fetch_sub(1, SeqCst);
    }) { LEFT.fetch_sub(1, SeqCst); } }
}
fn count(n: usize) -> String { let s = format!("{}", n); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push(','); } o.push(c); } o }
/// Opens a folder in Feather, or the folder of a file with the file selected.
unsafe fn show(p: &[u16]) { let mut l = cat(&[&[34], &exe(), &u("\" \""), p.strip_suffix(&[92]).unwrap_or(p), &u(if p.ends_with(&[92]) { "\\\\\"" } else { "\"" }), &[0]]); shell::launch(&mut l); }

// ---------------------------------------------------------------- by name
struct Hit { name: W, dir: W, folder: bool }
struct Seek { f: Field, hits: Vec<Hit>, total: usize, sel: usize, pos: f32, to: f32, t0: u64, ms: u64, done: bool, seen: usize, last: W }
const SHOWN: usize = 400;
const ROW: i32 = 46;
/// How well a name fits (less is better), or none. All parts must be in it; one with * or ? describes the whole name.
fn fits(n: &[u8], parts: &[Vec<u8>]) -> Option<u32> {
    let mut best = 0; for p in parts {
        if p.iter().any(|&c| c == 42 || c == 63) { if !fs::matches(&utf8(p), &utf8(n)) { return None; } continue; }
        let at = if p.is_ascii() { let (a, b) = (p[0], p[0].to_ascii_uppercase()); if n.len() < p.len() { return None; } (0..=n.len() - p.len()).find(|&i| (n[i] == a || n[i] == b) && n[i..i + p.len()].eq_ignore_ascii_case(p))? } else { let (n, p) = (low(&utf8(n)), low(&utf8(p))); n.windows(p.len()).position(|w| w == p)? };
        best += if at == 0 { if n.len() == p.len() { 0 } else { 1 } } else if !n.get(at.wrapping_sub(1)).is_some_and(|c| c.is_ascii_alphanumeric()) { 2 } else { 4 };
    } Some(best * 1000 + n.len().min(999) as u32)
}
impl Seek {
    fn find(&mut self) {
        let q = String::from_utf16_lossy(&low(&self.f.text)); let parts: Vec<Vec<u8>> = q.split(' ').filter(|p| !p.is_empty()).map(|p| p.as_bytes().to_vec()).collect(); let old = if self.f.text == self.last { self.hits.get(self.sel).map(|h| join(&h.dir, &h.name)) } else { self.to = 0.0; None };
        self.last = self.f.text.clone(); self.hits.clear(); self.total = 0; self.seen = with(|s| s.files.len() + s.dirs.len()); if !parts.is_empty() {
            let (hits, total) = with(|s| { let mut v: Vec<(u32, u32)> = vec![]; let nd = s.dirs.len() as u32; for (i, r) in s.dirs.iter().chain(&s.files).enumerate() { if r.up != TOP { if let Some(k) = fits(s.name(r), &parts) { v.push((k, i as u32)); } } }
                let n = v.len(); if n > SHOWN { v.select_nth_unstable(SHOWN); v.truncate(SHOWN); } v.sort_unstable(); (v.into_iter().map(|(_, i)| { let r = if i < nd { &s.dirs[i as usize] } else { &s.files[(i - nd) as usize] }; Hit { name: utf8(s.name(r)), dir: s.dir(r.up), folder: i < nd } }).collect(), n) }); self.hits = hits; self.total = total; }
        self.sel = old.and_then(|o| self.hits.iter().position(|h| join(&h.dir, &h.name) == o)).unwrap_or(0); sheet::again();
    }
    fn go(&self, i: usize, there: bool) { unsafe { if let Some(h) = self.hits.get(i) { let p = join(&h.dir, &h.name); if h.folder || there { show(&p); } else if crate::view::shows(&p) { crate::view::open(&p); } else { helper::run(null_mut(), "open", &[p]); } } } }
    fn max(&self) -> f32 { (self.hits.len() as i32 * ROW - 450).max(0) as f32 }
}
impl View for Seek {
    fn size(&mut self) -> (i32, i32) { (760, 580) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.field(&self.f, "Find a file or folder on this PC", 0xE721, &g.r(18, 16, 694, 54)); g.button(13, 0xE711, &g.r(706, 17, 742, 53), 1); let v = g.r(16, 66, 744, 520); let off = p(self.pos as i32); g.clip(Some(v));
        for (i, h) in self.hits.iter().enumerate() {
            let mut r = g.r(16, 66 + i as i32 * ROW, 736, 66 + i as i32 * ROW + ROW - 2); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } let sel = i == self.sel; g.row(&r, 10, 1000 + i as u32, sel); if sel { g.fill(&rc(r.left, r.top + p(12), r.left + p(3), r.bottom - p(12)), 2, k.accent, 256); }
            g.sym(16, if h.folder { 0xE8B7 } else if crate::view::shows(&h.name) { 0xE8B9 } else { 0xE8A5 }, &rc(r.left + p(6), r.top, r.left + p(44), r.bottom), if h.folder { k.accent } else { k.dim }); g.text(BOLD, &h.name, &rc(r.left + p(50), r.top + p(3), r.right - p(12), r.top + p(24)), k.text); g.text(SMALL, &h.dir, &rc(r.left + p(50), r.top + p(22), r.right - p(12), r.bottom - p(3)), k.dim);
        }
        g.clip(None); g.thumb(&g.r(16, 66, 748, 520), p(self.hits.len() as i32 * ROW), off); if self.hits.is_empty() { let t = if self.f.text.is_empty() { "Type part of a name. Several words can be in any order; * and ? work too." } else if self.done { "Nothing on this PC has a name like that" } else { "Nothing found yet" }; g.mid(BODY, &u(t), &g.r(40, 240, 720, 280), k.dim); }
        let t = if self.f.text.is_empty() || self.total == 0 { String::new() } else if self.total > SHOWN { format!("Best {} of {}.  ", SHOWN, count(self.total)) } else { format!("{} found.  ", self.total) }; let s = if self.done { format!("{} names read in {}.{} s", count(self.seen), self.ms / 1000, self.ms / 100 % 10) } else { format!("Reading the drives... {} names so far", count(self.seen)) }; g.text(SMALL, &u(&(t + &s)), &g.r(26, 530, 430, 566), k.dim); g.right(SMALL, &u("Enter opens, Ctrl+Enter or right-click shows the folder"), &g.r(430, 530, 734, 566), k.dim);
    }
    fn click(&mut self, id: u32, right: bool) { match id { 1 => sheet::close(), 1000.. => { let i = id as usize - 1000; if i == self.sel || right { self.go(i, right); } self.sel = i; } _ => {} } }
    fn key(&mut self, k: u16) -> bool { let n = self.hits.len() as i32; match k {
        VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR => { if n > 0 { let d = match k { VK_DOWN => 1, VK_UP => -1, VK_NEXT => 9, _ => -9 }; self.sel = (self.sel as i32 + d).clamp(0, n - 1) as usize; let y = (self.sel as i32 * ROW) as f32; self.to = self.to.clamp(y - 450.0 + ROW as f32, y).max(0.0); sheet::moving(); } }
        VK_RETURN => self.go(self.sel, unsafe { GetKeyState(17) } < 0), k => return self.f.key(k) } true }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { self.find(); } }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to - d as f32 * 120.0).clamp(0.0, self.max()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, _: isize) { unsafe { if m == WM_TIMER && w == 2 { self.done = LEFT.load(SeqCst) == 0; self.ms = GetTickCount64() - self.t0; if self.done { KillTimer(sheet::window(), 2); with(|s| { s.text.shrink_to_fit(); s.dirs.shrink_to_fit(); s.files.shrink_to_fit(); s.todo = vec![]; }); } self.find(); } } }
}
/// `--seek [text]`
pub unsafe fn run(text: Option<W>) {
    sheet::run("FeatherSeek", 0, 0, 0, true, || {
        let l = fs::drives(); let v: Vec<W> = if cfg!(feature = "hidden-desktop-tests") && !env("FEATHER_SEEK").is_empty() { vec![env("FEATHER_SEEK")] } else { l.ents.iter().map(|e| l.name(e).to_vec()).filter(|d| matches!(GetDriveTypeW(z(d).as_ptr()), 2 | 3)).collect() }; read(&v, false); let text = text.unwrap_or_default();
        sheet::timer(2, 250); Box::new(Seek { f: Field { at: text.len(), text, ..Default::default() }, hits: vec![], total: 0, sel: 0, pos: 0.0, to: 0.0, t0: GetTickCount64(), ms: 0, done: false, seen: 0, last: vec![] }) }); STOP.store(true, SeqCst);
}

// ---------------------------------------------------------------- the same file twice
struct Copy { path: W, time: u64, on: bool }
struct Group { size: u64, v: Vec<Copy> }
struct Same { root: W, all: Vec<Group>, rows: Vec<(usize, usize)>, min: u64, pos: f32, to: f32, t0: u64, ms: u64, note: W, state: u8, sure: bool }
static FOUND: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static mut OUT: Option<Vec<Group>> = None;
const HEAD: usize = usize::MAX;
const SIZES: [(&str, u64); 3] = [("All", 0), ("Over 1 MB", 1 << 20), ("Over 100 MB", 100 << 20)];
const START: u64 = 64 << 10;
/// SHA-256 of the first `max` bytes, with the file's number on its drive and its time.
unsafe fn digest(p: &[u16], max: u64) -> Option<([u8; 32], (u32, u64), u64)> {
    let h = CreateFileW(lp(p).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, null_mut()); if h == INVALID_HANDLE_VALUE { return None; }
    let mut i: BY_HANDLE_FILE_INFORMATION = zeroed(); GetFileInformationByHandle(h, &mut i); let mut c = null_mut(); BCryptCreateHash(0x41 as _, &mut c, null_mut(), 0, null(), 0, 0); let mut b = vec![0u8; if max > START { 1 << 20 } else { START as usize }]; let (mut left, mut ok) = (max, true);
    while left > 0 { let mut n = 0; if STOP.load(Relaxed) || ReadFile(h, b.as_mut_ptr(), left.min(b.len() as u64) as u32, &mut n, null_mut()) == 0 { ok = false; break; } if n == 0 { break; } BCryptHashData(c, b.as_ptr(), n, 0); left -= n as u64; BYTES.fetch_add(n as u64, Relaxed); }
    let mut d = [0u8; 32]; ok &= BCryptFinishHash(c, d.as_mut_ptr(), 32, 0) >= 0; BCryptDestroyHash(c); CloseHandle(h); if ok { Some((d, (i.dwVolumeSerialNumber, (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64), (i.ftLastWriteTime.dwHighDateTime as u64) << 32 | i.ftLastWriteTime.dwLowDateTime as u64)) } else { None }
}
struct Cand { size: u64, path: W, hash: [u8; 32], id: (u32, u64), time: u64, ok: bool }
/// Sorts by size and hash and keeps only what is there at least twice.
fn sift(v: &mut Vec<Cand>) { v.retain(|c| c.ok); v.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.hash.cmp(&b.hash)).then(a.id.cmp(&b.id))); v.dedup_by(|a, b| a.id == b.id && a.size == b.size && a.id.1 != 0); let same = |a: &Cand, b: &Cand| a.size == b.size && a.hash == b.hash; let keep: Vec<bool> = (0..v.len()).map(|i| i > 0 && same(&v[i], &v[i - 1]) || i + 1 < v.len() && same(&v[i], &v[i + 1])).collect(); let mut i = 0; v.retain(|_| { i += 1; keep[i - 1] }); }
/// Same size first, then the same beginning, then the same content: only the few files left at the end are read whole.
unsafe fn compare(slow: bool) {
    let mut v = with(|s| { let mut o: Vec<u32> = (0..s.files.len() as u32).collect(); o.sort_unstable_by_key(|&i| s.sizes[i as usize]); let z = |i: usize| s.sizes[o[i] as usize]; let v: Vec<Cand> = (0..o.len()).filter(|&i| i > 0 && z(i) == z(i - 1) || i + 1 < o.len() && z(i) == z(i + 1)).map(|i| { let r = &s.files[o[i] as usize]; Cand { size: z(i), path: join(&s.dir(r.up), &utf8(s.name(r))), hash: [0; 32], id: (0, 0), time: 0, ok: false } }).collect(); s.text = vec![]; s.dirs = vec![]; s.files = vec![]; s.sizes = vec![]; v });
    let threads = if slow { 1 } else { cores() };
    for whole in [false, true] { let p = v.as_mut_ptr() as usize; par(v.len(), threads, &|i| { let c = &mut *(p as *mut Cand).add(i); if whole && c.size <= START { return; } if !STOP.load(Relaxed) { match digest(&c.path, if whole { u64::MAX } else { START }) { Some((h, id, t)) => { c.hash = h; c.id = id; c.time = t; c.ok = true; } None => c.ok = false } } }); sift(&mut v); FOUND.store(v.len(), Relaxed); }
    let mut g: Vec<Group> = vec![]; let mut last: Option<(u64, [u8; 32])> = None; for c in v { if last != Some((c.size, c.hash)) { g.push(Group { size: c.size, v: vec![] }); last = Some((c.size, c.hash)); } if let Some(q) = g.last_mut() { q.v.push(Copy { path: c.path, time: c.time, on: false }); } }
    g.sort_by_key(|g| u64::MAX - g.size * (g.v.len() as u64 - 1)); OUT = Some(g); LEFT.store(0, SeqCst);
}
impl Same {
    fn lay(&mut self) { self.rows.clear(); for (i, g) in self.all.iter().enumerate() { if g.size >= self.min { self.rows.push((i, HEAD)); for k in 0..g.v.len() { self.rows.push((i, k)); } } } self.to = self.to.clamp(0.0, self.max()); self.pos = self.to; }
    fn max(&self) -> f32 { (self.rows.len() as i32 * 34 - 400).max(0) as f32 }
    fn on(&self) -> (usize, u64) { self.all.iter().filter(|g| g.size >= self.min).flat_map(|g| g.v.iter().filter(|c| c.on).map(|_| g.size)).fold((0, 0), |a, s| (a.0 + 1, a.1 + s)) }
    /// Ticks all but one of each: 0 none, 1 keeps the newest, 2 keeps the oldest.
    fn tick_all(&mut self, how: u8) { let min = self.min; for g in &mut self.all { for c in &mut g.v { c.on = false; } if how == 0 || g.size < min { continue; } let k = (0..g.v.len()).max_by_key(|&i| if how == 1 { g.v[i].time } else { u64::MAX - g.v[i].time }).unwrap_or(0); for (i, c) in g.v.iter_mut().enumerate() { c.on = i != k; } } }
    unsafe fn remove(&mut self) {
        let mut v = vec![]; let mut changed = 0; for g in self.all.iter().filter(|g| g.size >= self.min && g.v.iter().any(|c| c.on)) {
            // One that stays has to be there still, unchanged, before any other of the group goes.
            let there = |c: &Copy| { let mut d: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); GetFileAttributesExW(lp(&c.path).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _) != 0 && (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64 == g.size && (d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64 == c.time };
            if g.v.iter().any(|c| !c.on && there(c)) { for c in g.v.iter().filter(|c| c.on) { if there(c) { v.push(c.path.clone()); } else { changed += 1; } } } else { changed += 1; } }
        self.note = if changed > 0 { u(&format!("{} left alone: changed or gone since they were compared", changed)) } else { vec![] }; if !v.is_empty() { helper::run(sheet::window(), "delete", &v); }
    }
}
impl View for Same {
    fn size(&mut self) -> (i32, i32) { (800, 590) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.text((17, 600), &u("Duplicate files"), &g.r(24, 12, 200, 48), k.text); g.text(BODY, &self.root, &g.r(200, 12, 730, 48), k.dim); g.button(13, 0xE711, &g.r(746, 12, 782, 48), 1);
        let mut x = 18; for (i, (t, s)) in SIZES.iter().enumerate() { let w = [60, 100, 112][i]; g.pill(t, &g.r(x, 54, x + w, 86), 10 + i as u32, self.min == *s); x += w + 6; } let mut x = 782; for (i, (t, w)) in [("Tick none", 88), ("Keep the oldest", 124), ("Keep the newest", 126)].iter().enumerate() { g.pill(t, &g.r(x - w, 54, x, 86), 20 + i as u32, false); x -= w + 6; }
        let v = g.r(16, 96, 784, 500); let off = p(self.pos as i32); g.clip(Some(v));
        for (n, &(i, c)) in self.rows.iter().enumerate() {
            let mut r = g.r(16, 96 + n as i32 * 34, 776, 96 + n as i32 * 34 + 32); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } let q = &self.all[i];
            if c == HEAD { let t = format!("{} times {}", q.v.len(), size_text(q.size)); g.text(BOLD, &cat(&[base(&q.v[0].path), &u(&format!("   {}", t))]), &rc(r.left + p(10), r.top + p(6), r.right, r.bottom), k.text); continue; }
            let c = &q.v[c]; g.row(&r, 8, 1000 + n as u32, c.on); let b = rc(r.left + p(12), r.top + p(8), r.left + p(28), r.top + p(24)); if c.on { g.fill(&b, 5, k.accent, 256); g.sym(10, 0xE73E, &b, k.on); } else { g.fill(&b, 5, k.ink, 40); } g.text(BODY, &c.path, &rc(r.left + p(40), r.top, r.right - p(140), r.bottom), if c.on { k.dim } else { k.text }); g.right(SMALL, &crate::ui::date(c.time), &rc(r.right - p(136), r.top, r.right - p(12), r.bottom), k.dim);
        }
        g.clip(None); g.thumb(&g.r(16, 96, 788, 500), p(self.rows.len() as i32 * 34), off); if self.rows.is_empty() { let t = if self.state < 2 { "Looking..." } else { "No file is there twice" }; g.mid(BODY, &u(t), &g.r(40, 260, 760, 300), k.dim); }
        let (n, sum) = self.on(); let waste: u64 = self.all.iter().filter(|g| g.size >= self.min).map(|g| g.size * (g.v.len() as u64 - 1)).sum(); let files = with(|s| s.files.len());
        let t = if !self.note.is_empty() { self.note.clone() } else { u(&match self.state { 0 => format!("Reading folders... {} files so far", count(files)), 1 => format!("Comparing... {} read", size_text(BYTES.load(Relaxed))), _ => format!("{} could be freed. Done in {}.{} s, hidden folders left out.", size_text(waste), self.ms / 1000, self.ms / 100 % 10) }) }; g.text(SMALL, &t, &g.r(26, 520, 470, 566), k.dim);
        if n > 0 { g.pill(&if self.sure { format!("Really move {} files?", count(n)) } else { format!("Move {} to the Recycle Bin ({})", count(n), size_text(sum)) }, &g.r(478, 524, 782, 562), 2, true); }
    }
    fn click(&mut self, id: u32, right: bool) { unsafe {
        let sure = core::mem::take(&mut self.sure); self.note = vec![];
        match id { 1 => sheet::close(), 2 => if sure { self.remove(); } else { self.sure = true; }, 10..=12 => { self.min = SIZES[id as usize - 10].1; self.lay(); } 20 => self.tick_all(0), 21 => self.tick_all(2), 22 => self.tick_all(1),
            1000.. => if let Some(&(i, c)) = self.rows.get(id as usize - 1000) { if c == HEAD { return; } let g = &mut self.all[i]; if right { show(&g.v[c].path); } else if g.v[c].on { g.v[c].on = false; } else if g.v.iter().filter(|c| !c.on).count() > 1 { g.v[c].on = true; } else { self.note = u("One of each always stays"); } } _ => {} } } }
    fn key(&mut self, k: u16) -> bool { let d = match k { VK_DOWN => 34.0, VK_UP => -34.0, VK_NEXT => 390.0, VK_PRIOR => -390.0, VK_HOME => -1e9, VK_END => 1e9, _ => return false }; self.to = (self.to + d).clamp(0.0, self.max()); sheet::moving(); true }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to - d as f32 * 102.0).clamp(0.0, self.max()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, _: isize) { unsafe {
        // What the Recycle Bin took is gone from the list; a group of one is no duplicate any more.
        if m == helper::WM_HELPER { for g in &mut self.all { if g.v.iter().any(|c| c.on) { g.v.retain(|c| !c.on || GetFileAttributesW(lp(&c.path).as_ptr()) != INVALID_FILE_ATTRIBUTES); } } self.all.retain(|g| g.v.len() > 1); self.lay(); sheet::again(); return; }
        if m != WM_TIMER || w != 2 { return; } let left = LEFT.load(SeqCst); if self.state == 0 && left == 0 { self.state = 1; LEFT.store(1, SeqCst); let slow = crate::copy::spins(&self.root); if !spawn(move || compare(slow)) { LEFT.store(0, SeqCst); } } else if self.state == 1 && left == 0 { self.state = 2; KillTimer(sheet::window(), 2); self.ms = GetTickCount64() - self.t0; self.all = (*(&raw mut OUT)).take().unwrap_or_default(); self.lay(); } sheet::again(); } }
}
/// `--same [folder]`
pub unsafe fn same(at: Option<W>) {
    sheet::run("FeatherSame", 0, 0, 0, true, || { let root = at.filter(|a| !a.is_empty()).unwrap_or_else(|| env("USERPROFILE")); read(&[root.clone()], true); sheet::timer(2, 200); Box::new(Same { root, all: vec![], rows: vec![], min: 0, pos: 0.0, to: 0.0, t0: GetTickCount64(), ms: 0, note: vec![], state: 0, sure: false }) }); STOP.store(true, SeqCst);
}
