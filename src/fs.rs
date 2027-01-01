//! Folder listing, natural sort, filtering, multi-threaded search and folder sizes. All of it runs off the UI thread.
use crate::rt::*;
use core::{cmp::Ordering, sync::atomic::{AtomicU32, AtomicUsize, Ordering::*}};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{SystemInformation::GetTickCount64, Threading::*}, UI::WindowsAndMessaging::*};

pub const WM_LOADED: u32 = WM_APP + 1;
pub const WM_FOUND: u32 = WM_APP + 2;
pub const WM_DIRSIZE: u32 = WM_APP + 3;
pub const NOSIZE: u64 = u64::MAX;
pub const DIR: u32 = FILE_ATTRIBUTE_DIRECTORY;
/// Bumped whenever a pane navigates; workers holding an old number stop.
pub static GEN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// Same, for folder-size runs.
pub static SIZEGEN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// 40 bytes per file; the name lives in the listing's shared buffer.
#[derive(Clone, Copy)]
pub struct Ent { pub off: u32, pub len: u16, pub ty: u16, pub attr: u32, pub icon: i32, pub size: u64, pub time: u64 }
#[derive(Default)]
pub struct Listing { pub names: W, pub ents: Vec<Ent>, pub view: Vec<u32> }

impl Listing {
    pub fn name(&self, e: &Ent) -> &[u16] { &self.names[e.off as usize..e.off as usize + e.len as usize] }
    pub fn at(&self, row: usize) -> Option<&Ent> { self.view.get(row).and_then(|&i| self.ents.get(i as usize)) }
    pub fn push(&mut self, n: &[u16], attr: u32, size: u64, time: u64) {
        if n.len() > 0xffff { return; }
        self.ents.push(Ent { off: self.names.len() as u32, len: n.len() as u16, ty: 0, attr, icon: -1, size, time });
        self.names.extend_from_slice(n);
    }
    pub fn absorb(&mut self, o: Listing) {
        let (b, first) = (self.names.len() as u32, self.ents.len() as u32);
        self.names.extend_from_slice(&o.names);
        self.ents.extend(o.ents.iter().map(|e| Ent { off: e.off + b, ..*e }));
        self.view.extend(first..self.ents.len() as u32);
    }
    /// Rebuilds the visible rows: filter, then sort with folders first.
    pub fn arrange(&mut self, filter: &[u16], hidden: bool, col: u8, desc: bool) {
        let pat = low(filter);
        let mut v = core::mem::take(&mut self.view); v.clear();
        v.extend((0..self.ents.len() as u32).filter(|&i| {
            let e = &self.ents[i as usize];
            (hidden || e.attr & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0) && (pat.is_empty() || matches(&pat, self.name(e)))
        }));
        let v2 = &mut v;
        v2.sort_unstable_by(|&a, &b| {
            let (x, y) = (&self.ents[a as usize], &self.ents[b as usize]);
            let d = (y.attr & DIR).cmp(&(x.attr & DIR)); if d != Ordering::Equal { return d; }
            let (n, m) = (self.name(x), self.name(y));
            let o = match col {
                1 => x.size.wrapping_add(1).cmp(&y.size.wrapping_add(1)),
                2 => natcmp(ext(n), ext(m)),
                3 => x.time.cmp(&y.time),
                _ => Ordering::Equal,
            };
            let o = if o == Ordering::Equal { natcmp(n, m).then(n.cmp(m)) } else { o };
            if desc { o.reverse() } else { o }
        });
        self.view = v;
    }
}

/// Explorer-style order: case-insensitive, with digit runs compared as numbers ("file2" before "file10").
pub fn natcmp(a: &[u16], b: &[u16]) -> Ordering {
    let dg = |c: u16| (48..58).contains(&c);
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if dg(a[i]) && dg(b[j]) {
            while i < a.len() && a[i] == 48 { i += 1; } while j < b.len() && b[j] == 48 { j += 1; }
            let (s, t) = (i, j);
            while i < a.len() && dg(a[i]) { i += 1; } while j < b.len() && dg(b[j]) { j += 1; }
            let o = (i - s).cmp(&(j - t)).then_with(|| a[s..i].cmp(&b[t..j]));
            if o != Ordering::Equal { return o; }
        } else {
            let (x, y) = (lower(a[i]), lower(b[j]));
            if x != y { return x.cmp(&y); }
            i += 1; j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// `pat` is lower case. With * or ? it must match the whole name, otherwise it is a substring.
pub fn matches(pat: &[u16], name: &[u16]) -> bool {
    if !pat.iter().any(|&c| c == 42 || c == 63) {
        return name.len() >= pat.len() && (0..=name.len() - pat.len()).any(|i| pat.iter().enumerate().all(|(k, &c)| lower(name[i + k]) == c));
    }
    let (mut p, mut n, mut star, mut mark) = (0, 0, usize::MAX, 0);
    while n < name.len() {
        if p < pat.len() && pat[p] == 42 { star = p; mark = n; p += 1; }
        else if p < pat.len() && (pat[p] == 63 || pat[p] == lower(name[n])) { p += 1; n += 1; }
        else if star != usize::MAX { p = star + 1; mark += 1; n = mark; }
        else { return false; }
    }
    pat[p..].iter().all(|&c| c == 42)
}

/// Calls `f(name, attributes, size, modified, reparse tag)` for each entry; stops when it returns false. Returns the error code (0 = ok).
pub fn each(dir: &[u16], mut f: impl FnMut(&[u16], u32, u64, u64, u32) -> bool) -> u32 {
    unsafe {
        let mut d: WIN32_FIND_DATAW = zeroed();
        let h = FindFirstFileExW(lp(&join(dir, &[42])).as_ptr(), FindExInfoBasic, &mut d as *mut _ as _, FindExSearchNameMatch, null(), FIND_FIRST_EX_LARGE_FETCH);
        if h == INVALID_HANDLE_VALUE { let e = GetLastError(); return if e == ERROR_FILE_NOT_FOUND { 0 } else { e }; }
        loop {
            let n = cut(&d.cFileName);
            if n != [46] && n != [46, 46] {
                let t = (d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64;
                if !f(n, d.dwFileAttributes, (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64, t, d.dwReserved0) { break; }
            }
            if FindNextFileW(h, &mut d) == 0 { break; }
        }
        FindClose(h); 0
    }
}
/// Junctions and symlinks are not followed when walking a tree (cloud placeholders are).
pub fn is_link(attr: u32, tag: u32) -> bool { attr & FILE_ATTRIBUTE_REPARSE_POINT != 0 && tag & 0x2000_0000 != 0 }

pub struct Loaded { pub pane: usize, pub gen: u32, pub list: Listing, pub err: u32, pub why: W, pub watch: usize }
pub struct Order { pub hidden: bool, pub col: u8, pub desc: bool }

pub fn drives() -> Listing {
    let mut l = Listing::default();
    unsafe {
        let m = GetLogicalDrives();
        for i in 0..26u16 { if m >> i & 1 == 1 {
            let root = [65 + i, 58, 92, 0]; let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut());
            l.push(&root[..3], DIR, total, free);
        } }
    }
    l
}

unsafe fn post<T>(hwnd: usize, msg: u32, b: Box<T>) { let p = Box::into_raw(b); if PostMessageW(hwnd as _, msg, 0, p as isize) == 0 { drop(Box::from_raw(p)); } }

pub fn load(hwnd: usize, pane: usize, path: W, filter: W, o: Order) {
    let gen = GEN[pane].load(Relaxed);
    spawn(move || unsafe {
        let mut list = Listing::default(); let mut err = 0; let mut watch = 0usize; let mut why = vec![];
        if path.is_empty() { list = drives(); }
        else if let Some((a, d)) = crate::arc::inside(&path) { match crate::arc::folder(&a, &d, &|| GEN[pane].load(Relaxed) == gen) { Ok(l) => list = l, Err(e) => why = e } }
        else {
            // Watch before listing so nothing slips in between. Removable drives stay unwatched so they can be ejected.
            let removable = path.len() >= 2 && path[1] == 58 && GetDriveTypeW([path[0], 58, 92, 0].as_ptr()) == 2;
            if !removable {
                let h = FindFirstChangeNotificationW(lp(&path).as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE);
                if h != INVALID_HANDLE_VALUE { watch = h as usize; }
                // The watch request belongs to this thread and would fire falsely when it ends. Drop it; the window's thread
                // re-arms the handle, and changes made in between are kept by the system.
                if watch != 0 { windows_sys::Win32::System::IO::CancelIo(h); }
            }
            err = each(&path, |n, a, s, t, _| { list.push(n, a, if a & DIR != 0 { NOSIZE } else { s }, t); GEN[pane].load(Relaxed) == gen });
        }
        list.names.shrink_to_fit(); list.ents.shrink_to_fit();
        list.arrange(&filter, o.hidden, o.col, o.desc);
        let b = Box::new(Loaded { pane, gen, list, err, why, watch });
        let p = Box::into_raw(b);
        if PostMessageW(hwnd as _, WM_LOADED, 0, p as isize) == 0 { drop(Box::from_raw(p)); if watch != 0 { FindCloseChangeNotification(watch as _); } }
    });
}

struct Walk { lock: SRWLOCK, stack: Vec<W>, busy: usize, left: AtomicUsize, refs: AtomicUsize }
struct Ptr(*mut Walk); unsafe impl Send for Ptr {}

pub struct Found { pub pane: usize, pub gen: u32, pub list: Listing, pub done: bool }
pub const MAX_FOUND: usize = 200_000;

/// Recursive search from `root` on several low-priority threads. "text:foo" looks inside files.
pub fn search(hwnd: usize, pane: usize, root: W, query: W, hidden: bool) {
    let gen = GEN[pane].load(Relaxed);
    let q = low(&query);
    let (pat, needle): (W, Vec<u8>) = if q.len() > 5 && is(&q[..5], "text:") { (vec![], String::from_utf16_lossy(&q[5..]).into_bytes()) } else { (q, vec![]) };
    if let Some((a, d)) = crate::arc::inside(&root) { spawn(move || unsafe { let list = if needle.is_empty() { crate::arc::find(&a, &d, &pat, &|| GEN[pane].load(Relaxed) == gen) } else { Listing::default() }; post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list, done: false })); post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list: Listing::default(), done: true })); }); return; }
    unsafe {
        let mut si = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemInfo(&mut si);
        let n = (si.dwNumberOfProcessors as usize).clamp(1, 6);
        let w = Box::into_raw(Box::new(Walk { lock: zeroed(), stack: vec![vec![]], busy: 0, left: AtomicUsize::new(MAX_FOUND), refs: AtomicUsize::new(n) }));
        for _ in 0..n {
            let (p, root, pat, needle) = (Ptr(w), root.clone(), pat.clone(), needle.clone());
            spawn(move || {
                let p = p; let w = p.0;
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                let mut out = Listing::default(); let mut last = GetTickCount64();
                let live = || GEN[pane].load(Relaxed) == gen;
                while live() {
                    AcquireSRWLockExclusive(&mut (*w).lock);
                    let job = (*w).stack.pop(); if job.is_some() { (*w).busy += 1; }
                    let idle = job.is_none() && (*w).busy == 0;
                    ReleaseSRWLockExclusive(&mut (*w).lock);
                    if idle { break; }
                    if let Some(rel) = job {
                        let mut subs = vec![]; let dir = if rel.is_empty() { root.clone() } else { join(&root, &rel) };
                        each(&dir, |n, a, s, t, tag| {
                            if !hidden && a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 { return live(); }
                            let sub = if rel.is_empty() { n.to_vec() } else { join(&rel, n) };
                            let hit = if needle.is_empty() { matches(&pat, n) } else { a & DIR == 0 && a & 0x40_1000 == 0 && s < 32 << 20 && contains(&join(&dir, n), &needle) };
                            if hit && (*w).left.try_update(Relaxed, Relaxed, |x| x.checked_sub(1)).is_ok() { out.push(&sub, a, if a & DIR != 0 { NOSIZE } else { s }, t); }
                            if a & DIR != 0 && !is_link(a, tag) { subs.push(sub); }
                            live()
                        });
                        AcquireSRWLockExclusive(&mut (*w).lock); (*w).stack.append(&mut subs); (*w).busy -= 1; ReleaseSRWLockExclusive(&mut (*w).lock);
                    } else { Sleep(1); }
                    if !out.ents.is_empty() && GetTickCount64() - last > 150 { post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list: core::mem::take(&mut out), done: false })); last = GetTickCount64(); }
                }
                if !out.ents.is_empty() { post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list: out, done: false })); }
                if (*w).refs.fetch_sub(1, AcqRel) == 1 { drop(Box::from_raw(w)); post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list: Listing::default(), done: true })); }
            });
        }
    }
}

/// Replaces a small file of our own.
pub fn write(path: &[u16], b: &[u8]) -> bool {
    unsafe { let d = z(&parent(path)); CreateDirectoryW(d.as_ptr(), null()); let h = CreateFileW(lp(path).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_ALWAYS, 0, null_mut()); if h == INVALID_HANDLE_VALUE { return false; } let mut n = 0; let ok = WriteFile(h, b.as_ptr(), b.len() as u32, &mut n, null_mut()) != 0; CloseHandle(h); ok && n as usize == b.len() }
}
pub fn read(path: &[u16], max: usize) -> Option<Vec<u8>> {
    unsafe {
        let h = CreateFileW(lp(path).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, null_mut());
        if h == INVALID_HANDLE_VALUE { return None; }
        let mut len = 0i64; GetFileSizeEx(h, &mut len);
        let mut b = vec![0u8; (len as usize).min(max)]; let mut got = 0;
        let ok = b.is_empty() || ReadFile(h, b.as_mut_ptr(), b.len() as u32, &mut got, null_mut()) != 0;
        CloseHandle(h); b.truncate(got as usize); if ok { Some(b) } else { None }
    }
}
/// ASCII-case-insensitive search in a file's bytes (needle is lower case).
fn contains(path: &[u16], needle: &[u8]) -> bool {
    let Some(b) = read(path, 32 << 20) else { return false };
    let (f, g) = (needle[0], needle[0].to_ascii_uppercase());
    b.len() >= needle.len() && (0..=b.len() - needle.len()).any(|i| (b[i] == f || b[i] == g) && b[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

pub struct DirSize { pub pane: usize, pub gen: u32, pub idx: u32, pub size: u64 }
pub fn dir_size(path: &[u16], live: &dyn Fn() -> bool) -> u64 {
    let mut stack = vec![path.to_vec()]; let mut sum = 0;
    while let Some(d) = stack.pop() {
        each(&d, |n, a, s, _, tag| { if a & DIR != 0 { if !is_link(a, tag) { stack.push(join(&d, n)); } } else { sum += s; } live() });
        if !live() { break; }
    }
    sum
}
pub fn sizes(hwnd: usize, pane: usize, jobs: Vec<(u32, W)>) {
    let gen = SIZEGEN[pane].load(Relaxed);
    spawn(move || unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        let live = || SIZEGEN[pane].load(Relaxed) == gen;
        for (idx, p) in jobs { let size = dir_size(&p, &live); if !live() { return; } post(hwnd, WM_DIRSIZE, Box::new(DirSize { pane, gen, idx, size })); }
        post(hwnd, WM_DIRSIZE, Box::new(DirSize { pane, gen, idx: u32::MAX, size: 0 }));
    });
}
