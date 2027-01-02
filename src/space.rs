//! What takes the space on a drive: a map in which every folder is as large as what is in it. Several threads read the folders; only
//! folders are remembered, so even a full drive needs little memory, and all of it is gone when the window closes.
use crate::{fs, glass::{pal, rc}, rt::*, sheet::{self, Ui, View, BODY, BOLD, SMALL}, shell};
use windows_sys::Win32::{System::{SystemInformation::*, Threading::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};

#[derive(Clone)] struct Node { name: Box<[u16]>, up: u32, size: u64 }
/// Folders found so far (a parent always before its children), and those still to be read.
struct Work { nodes: Vec<Node>, todo: Vec<u32> }
struct Shared { lock: SRWLOCK, work: Work, busy: usize }
static mut W_: *mut Shared = null_mut();
static STOP: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicUsize = AtomicUsize::new(0);
fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R { unsafe { let s = &mut *W_; AcquireSRWLockExclusive(&mut s.lock); let r = f(s); ReleaseSRWLockExclusive(&mut s.lock); r } }
fn path(n: &[Node], mut i: u32) -> W { let mut v = vec![]; while i != 0 { v.push(i); i = n[i as usize].up; } let mut p = n[0].name.to_vec(); for i in v.into_iter().rev() { p = join(&p, &n[i as usize].name); } p }
fn scan(root: W) {
    unsafe { if W_.is_null() { W_ = Box::into_raw(Box::new(Shared { lock: SRWLOCK_INIT, work: Work { nodes: vec![], todo: vec![] }, busy: 0 })); } let mut i: SYSTEM_INFO = zeroed(); GetSystemInfo(&mut i); let n = (i.dwNumberOfProcessors as usize).clamp(2, 8);
        STOP.store(false, Relaxed); with(|s| { s.work = Work { nodes: vec![Node { name: root.into(), up: 0, size: 0 }], todo: vec![0] }; s.busy = 0; }); LEFT.store(n, SeqCst);
        for _ in 0..n { spawn(|| {
            while !STOP.load(Relaxed) {
                let job = with(|s| match s.work.todo.pop() { Some(i) => { s.busy += 1; Some(Some((i, path(&s.work.nodes, i)))) } None if s.busy > 0 => Some(None), None => None });
                match job { None => break, Some(None) => Sleep(2), Some(Some((i, p))) => { let mut size = 0; let mut dirs: Vec<Box<[u16]>> = vec![]; fs::each(&p, |n, a, s, _, tag| { if a & fs::DIR != 0 { if !fs::is_link(a, tag) { dirs.push(n.into()); } } else { size += s; } !STOP.load(Relaxed) });
                    with(|s| { s.work.nodes[i as usize].size = size; for d in dirs { s.work.todo.push(s.work.nodes.len() as u32); s.work.nodes.push(Node { name: d, up: i, size: 0 }); } s.busy -= 1; }); } }
            } LEFT.fetch_sub(1, SeqCst);
        }); }
    }
}
/// A tile: name, size, the folder's number (or none for a file) and its place in thousandths of the map.
struct Tile { name: W, size: u64, dir: Option<u32>, r: (f32, f32, f32, f32) }
struct Space { nodes: Vec<Node>, sums: Vec<u64>, at: u32, tiles: Vec<Tile>, done: bool, drives: Vec<W>, root: W, free: (u64, u64), t0: u64, ms: u64 }
const MAP: (i32, i32, i32, i32) = (16, 106, 784, 520);
impl Space {
    unsafe fn start(&mut self, root: W) { STOP.store(true, Relaxed); while LEFT.load(SeqCst) > 0 { Sleep(2); } self.root = root.clone(); self.at = 0; self.done = false; self.nodes = vec![]; self.sums = vec![]; self.tiles = vec![]; self.t0 = GetTickCount64(); windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(z(&root).as_ptr(), &mut self.free.0, &mut self.free.1, null_mut()); scan(root); sheet::timer(2, 400); sheet::again(); }
    fn sum(&mut self) { let mut v: Vec<u64> = self.nodes.iter().map(|n| n.size).collect(); for i in (1..v.len()).rev() { let s = v[i]; v[self.nodes[i].up as usize] += s; } self.sums = v; }
    unsafe fn lay(&mut self) {
        if self.nodes.is_empty() { return; } let at = self.at; let mut v: Vec<Tile> = (1..self.nodes.len()).filter(|&i| self.nodes[i].up == at).map(|i| Tile { name: self.nodes[i].name.to_vec(), size: self.sums[i], dir: Some(i as u32), r: (0.0, 0.0, 0.0, 0.0) }).collect();
        fs::each(&path(&self.nodes, at), |n, a, s, _, _| { if a & fs::DIR == 0 && s > 0 { v.push(Tile { name: n.to_vec(), size: s, dir: None, r: (0.0, 0.0, 0.0, 0.0) }); } true }); v.retain(|t| t.size > 0); v.sort_by_key(|t| u64::MAX - t.size);
        if v.len() > 60 { let rest: u64 = v[59..].iter().map(|t| t.size).sum(); let n = v.len() - 59; v.truncate(59); v.push(Tile { name: u(&format!("{} smaller things", n)), size: rest, dir: None, r: (0.0, 0.0, 0.0, 0.0) }); v.sort_by_key(|t| u64::MAX - t.size); }
        // Rows along the shorter side, each filled for as long as its tiles get closer to squares.
        let all: u64 = v.iter().map(|t| t.size).sum(); let (mut x, mut y, mut w, mut h) = (0f32, 0f32, (MAP.2 - MAP.0) as f32, (MAP.3 - MAP.1) as f32); let k = w * h / all.max(1) as f32; let mut i = 0;
        while i < v.len() && w > 0.5 && h > 0.5 { let side = w.min(h); let (mut n, mut area, mut best) = (0, 0f32, f32::MAX); while i + n < v.len() { let a = area + v[i + n].size as f32 * k; let (big, small) = (v[i].size as f32 * k, (v[i + n].size as f32 * k).max(0.001)); let q = (side * side * big / (a * a)).max(a * a / (side * side * small)); if q > best { break; } best = q; area = a; n += 1; }
            let thick = area / side; let mut o = 0f32; for t in &mut v[i..i + n] { let l = t.size as f32 * k / thick.max(0.001); t.r = if w >= h { (x, y + o, x + thick, y + o + l) } else { (x + o, y, x + o + l, y + thick) }; o += l; } if w >= h { x += thick; w -= thick; } else { y += thick; h -= thick; } i += n; }
        self.tiles = v;
    }
}
impl View for Space {
    fn size(&mut self) -> (i32, i32) { (800, 570) }
    #[allow(unused_unsafe)]
    fn draw(&mut self, g: &mut Ui) { unsafe {
        let k = pal(); let p = sheet::rounded; g.text((17, 600), &u("Disk space"), &g.r(24, 14, 160, 50), k.text); let mut x = 160; for (i, d) in self.drives.iter().enumerate().take(9) { g.pill(&String::from_utf16_lossy(&d[..2]), &g.r(x, 16, x + 52, 48), 10 + i as u32, *d == self.root); x += 58; } g.button(13, 0xE711, &g.r(746, 14, 782, 50), 1);
        if self.at != 0 { g.button(13, 0xE72B, &g.r(16, 60, 50, 94), 2); } let l = if self.at != 0 { 58 } else { 24 }; let here = if self.nodes.is_empty() { self.root.clone() } else { path(&self.nodes, self.at) }; g.text(BOLD, &here, &g.r(l, 60, 470, 94), k.text);
        let t = format!("{}{} free of {}", self.sums.get(self.at as usize).map_or(String::new(), |s| format!("{} here, ", size_text(*s))), size_text(self.free.0), size_text(self.free.1)); g.right(BODY, &u(&t), &g.r(470, 60, 780, 94), k.dim);
        for (i, t) in self.tiles.iter().enumerate() { let q = t.r; let r = g.r(MAP.0, MAP.1, 0, 0); let e = |v: f32| (v * p(960) as f32 / 960.0) as i32; let r = rc(r.left + e(q.0) + 1, r.top + e(q.1) + 1, r.left + e(q.2) - 1, r.top + e(q.3) - 1); if r.right - r.left < 2 || r.bottom - r.top < 2 { continue; } let id = 1000 + i as u32; let hot = g.hot == id; if t.dir.is_some() { g.fill(&r, 8, k.accent, if hot { 190 } else { 150u32.saturating_sub(i as u32 * 4).max(60) }); } else { g.fill(&r, 8, k.ink, if hot { 70 } else { 34 }); } g.hit(r, id);
            if r.right - r.left > p(56) && r.bottom - r.top > p(24) { let c = if t.dir.is_some() && i < 12 && k.dark { 0xffffff } else { k.text }; g.text(BOLD, &t.name, &rc(r.left + p(8), r.top + p(4), r.right - p(6), r.top + p(24)), c); if r.bottom - r.top > p(44) { g.text(SMALL, &u(&size_text(t.size)), &rc(r.left + p(8), r.top + p(22), r.right - p(6), r.top + p(42)), c); } } }
        let t = match self.tiles.get((g.hot as usize).wrapping_sub(1000)) { Some(t) => cat(&[&t.name, &u(&format!("   {}", size_text(t.size)))]), None => u(&if self.done { format!("{} folders in {}.{} s. Click to look inside, right-click to open in Feather.", self.nodes.len(), self.ms / 1000, self.ms / 100 % 10) } else { format!("Reading... {} folders so far", self.nodes.len()) }) }; g.text(SMALL, &t, &g.r(24, 528, 776, 558), k.dim);
    } }
    fn click(&mut self, id: u32, right: bool) { unsafe { match id { 1 => sheet::close(), 2 => { self.at = self.nodes[self.at as usize].up; self.lay(); } 10..=19 => if let Some(d) = self.drives.get(id as usize - 10).cloned() { self.start(d); },
        1000.. => { let Some(t) = self.tiles.get(id as usize - 1000) else { return }; if right { let p = path(&self.nodes, t.dir.unwrap_or(self.at)); let mut l = cat(&[&[34], &exe(), &u("\" \""), p.strip_suffix(&[92]).unwrap_or(&p), &u(if p.ends_with(&[92]) { "\\\\\"" } else { "\"" }), &[0]]); shell::launch(&mut l); } else if let Some(d) = t.dir { self.at = d; self.lay(); } } _ => {} } } }
    fn key(&mut self, k: u16) -> bool { if (k == VK_BACK || k == VK_LEFT) && self.at != 0 { self.click(2, false); return true; } false }
    fn msg(&mut self, m: u32, w: usize, _: isize) { unsafe { if m != WM_TIMER || w != 2 { return; } let end = LEFT.load(SeqCst) == 0; if end { KillTimer(sheet::window(), 2); self.done = true; self.ms = GetTickCount64() - self.t0; } else if GetTickCount64() - self.t0 > 3000 { sheet::timer(2, 1200); }
        self.nodes = with(|s| if end { core::mem::take(&mut s.work.nodes) } else { s.work.nodes.clone() }); self.sum(); self.lay(); sheet::again(); } }
}
/// `--space [folder]`
pub unsafe fn run(at: Option<W>) {
    sheet::run("FeatherSpace", 0, 0, 0, true, || { let l = fs::drives(); let drives: Vec<W> = l.ents.iter().map(|e| l.name(e).to_vec()).filter(|d| !d.starts_with(&[92]) && windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(z(d).as_ptr()) != 5).collect(); let mut s = Space { nodes: vec![], sums: vec![], at: 0, tiles: vec![], done: false, drives, root: vec![], free: (0, 0), t0: 0, ms: 0 }; s.start(at.filter(|a| !a.is_empty()).unwrap_or_else(|| join(&env("SystemDrive"), &[]))); Box::new(s) });
}
