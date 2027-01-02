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
        let q = Query::new(filter); let all = filter.is_empty();
        let mut v = core::mem::take(&mut self.view); v.clear();
        v.extend((0..self.ents.len() as u32).filter(|&i| {
            let e = &self.ents[i as usize];
            (hidden || e.attr & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0) && (all || q.fits(self.name(e), e.attr, e.size, e.time))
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

/// What the filter box asks for: a part of the name, and `size:`, `date:`, `kind:`, `ext:`, `not:` and `text:` in any mix.
#[derive(Clone, Default)]
pub struct Query { pat: W, pub needle: Vec<u8>, not: Vec<W>, size: Option<(u64, u64)>, time: Option<(u64, u64)>, kind: Option<usize>, exts: Vec<String>, bad: bool }
/// Kinds of files, each with its endings. Without endings: folders.
pub const KINDS: [(&str, &str); 8] = [("picture", "jpg jpeg jfif png gif bmp tif tiff ico webp heic heif avif svg psd raw cr2 nef arw dng"), ("video", "mp4 mkv avi mov wmv webm m4v mpg mpeg flv ts 3gp"), ("music", "mp3 flac wav ogg opus m4a aac wma mid aiff"),
    ("document", "pdf doc docx odt rtf txt md xls xlsx ods csv ppt pptx odp epub"), ("archive", "zip rar 7z tar gz xz bz2 zst tgz txz cab iso jar"), ("program", "exe msi bat cmd ps1 appx msix com scr"), ("code", "rs c h cpp hpp cs java js ts py go rb php lua sh html css json xml yaml yml toml sql"), ("folder", "")];
/// "10mb" or "1.5g" in bytes.
fn bytes(s: &str) -> Option<u64> {
    let n = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(s.len()); let by = match &s[n..] { "" | "b" => 0, "k" | "kb" => 10, "m" | "mb" => 20, "g" | "gb" => 30, "t" | "tb" => 40, _ => return None };
    let (a, b) = s[..n].split_once(['.', ',']).unwrap_or((&s[..n], "")); if a.len() > 9 || b.len() > 3 || a.is_empty() || b.contains(['.', ',']) { return None; } let (mut f, mut d) = (0u64, 1u64); for c in b.bytes() { f = f * 10 + (c - 48) as u64; d *= 10; }
    Some((a.parse::<u64>().ok()? << by) + (f << by) / d)
}
/// From and up to (not with) for ">10mb", "<1kb", "1mb-5mb" or "10mb" (that much and more).
fn span(v: &str) -> Option<(u64, u64)> {
    if let Some(r) = v.strip_prefix(">=") { return Some((bytes(r)?, u64::MAX)); } if let Some(r) = v.strip_prefix('>') { return Some((bytes(r)? + 1, u64::MAX)); } if let Some(r) = v.strip_prefix("<=") { return Some((0, bytes(r)? + 1)); } if let Some(r) = v.strip_prefix('<') { return Some((0, bytes(r)?)); }
    if let Some((a, b)) = v.split_once('-') { return Some((bytes(a)?, bytes(b)? + 1)); } Some((bytes(v)?, u64::MAX))
}
/// "today", "week", "30d", "2026", "2026-05", ">2026-05-31": a stretch of time, in the units files use.
fn times(v: &str) -> Option<(u64, u64)> {
    use windows_sys::Win32::System::{SystemInformation::GetLocalTime, Time::*}; const DAY: u64 = 864_000_000_000;
    unsafe fn ticks(s: &SYSTEMTIME) -> Option<u64> { let mut f: FILETIME = unsafe { zeroed() }; if unsafe { SystemTimeToFileTime(s, &mut f) } == 0 { None } else { Some((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) } }
    unsafe fn utc(t: u64) -> Option<u64> { unsafe { let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; let (mut a, mut b): (SYSTEMTIME, SYSTEMTIME) = zeroed(); if FileTimeToSystemTime(&f, &mut a) == 0 || TzSpecificLocalTimeToSystemTime(null(), &a, &mut b) == 0 { return None; } ticks(&b) } }
    unsafe {
        let mut n: SYSTEMTIME = zeroed(); GetLocalTime(&mut n); let now = ticks(&n)?; let day = now - now % DAY; let last = |d: u64| Some((utc(day.checked_sub(d * DAY)?)?, u64::MAX));
        for (w, d) in [("today", 0), ("week", 6), ("month", 30), ("year", 365)] { if w.starts_with(v) { return last(d); } } if "yesterday".starts_with(v) { return Some((utc(day - DAY)?, utc(day)?)); } if let Some(d) = v.strip_suffix('d') { return last(d.parse::<u16>().ok()? as u64); }
        let d = v.trim_start_matches(['<', '>', '=']); let mut p = [0u16; 3]; let mut k = 0; for x in d.split('-') { if k > 2 { return None; } p[k] = x.parse().ok()?; k += 1; } if p[0] < 1700 || p[0] > 9000 || k > 1 && !(1..=12).contains(&p[1]) { return None; }
        let at = |y: u16, m: u16, d: u16| { let mut s: SYSTEMTIME = zeroed(); s.wYear = y; s.wMonth = m; s.wDay = d; ticks(&s) }; let a = at(p[0], p[1].max(1), if k > 2 { p[2] } else { 1 })?; let b = match k { 1 => at(p[0] + 1, 1, 1)?, 2 => if p[1] == 12 { at(p[0] + 1, 1, 1)? } else { at(p[0], p[1] + 1, 1)? }, _ => a + DAY }; let (a, b) = (utc(a)?, utc(b)?);
        Some(match &v[..v.len() - d.len()] { "" | "=" => (a, b), ">" => (b, u64::MAX), ">=" => (a, u64::MAX), "<" => (0, a), "<=" => (0, b), _ => return None })
    }
}
impl Query {
    pub fn new(t: &[u16]) -> Query {
        let mut q = Query::default(); if !t.contains(&58) { q.pat = low(t); return q; }
        let t = String::from_utf16_lossy(&low(t)); let mut rest = &t[..]; let mut name: Vec<&str> = vec![];
        while !rest.is_empty() {
            if let Some(n) = rest.strip_prefix("text:") { q.needle = n.as_bytes().to_vec(); break; } let (w, r) = rest.split_once(' ').unwrap_or((rest, "")); rest = r;
            let Some((k, v)) = w.split_once(':').filter(|x| ["size", "date", "kind", "ext", "not"].contains(&x.0)) else { name.push(w); continue };
            if v.trim_matches(['<', '>', '=']).is_empty() { continue; } // still being typed
            match k { "size" => { q.size = span(v); q.bad |= q.size.is_none(); } "date" => { q.time = times(v); q.bad |= q.time.is_none(); } "kind" => { q.kind = KINDS.iter().position(|x| x.0.starts_with(v.strip_suffix('s').unwrap_or(v))); q.bad |= q.kind.is_none(); } "ext" => q.exts.extend(v.split([';', ',']).map(|e| e.trim_start_matches(['*', '.']).into()).filter(|e: &String| !e.is_empty())), _ => q.not.push(u(v)) }
        }
        q.pat = u(name.join(" ").trim()); q
    }
    /// `name` is only the last part of the path.
    pub fn fits(&self, name: &[u16], attr: u32, size: u64, time: u64) -> bool {
        let dir = attr & DIR != 0; !self.bad && (self.pat.is_empty() || matches(&self.pat, name)) && !self.not.iter().any(|n| matches(n, name)) && self.size.is_none_or(|(a, b)| !dir && size >= a && (size < b || b == u64::MAX)) && self.time.is_none_or(|(a, b)| time > 0 && time >= a && time < b)
            && self.kind.is_none_or(|k| if KINDS[k].1.is_empty() { dir } else { !dir && KINDS[k].1.split(' ').any(|e| is(ext(name), e)) }) && (self.exts.is_empty() || !dir && self.exts.iter().any(|e| is(ext(name), e)))
    }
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
        let m = if demo() { 4 } else { GetLogicalDrives() };
        for i in 0..26u16 { if m >> i & 1 == 1 {
            let root = [65 + i, 58, 92, 0]; let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut());
            l.push(&root[..3], DIR, total, free);
        } }
    }
    // Nothing is known of them before they are opened but their size.
    for (p, n) in crate::ext::drives() { l.push(&p, DIR, n, n); } l
}

unsafe fn post<T>(hwnd: usize, msg: u32, b: Box<T>) { let p = Box::into_raw(b); if PostMessageW(hwnd as _, msg, 0, p as isize) == 0 { drop(Box::from_raw(p)); } }

pub fn load(hwnd: usize, pane: usize, path: W, filter: W, o: Order) {
    unsafe { let _ = crate::ext::ready(&[]); } // Notes when the first folder was shown.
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

/// Recursive search from `root` on several low-priority threads. See `Query` for what can be asked.
pub fn search(hwnd: usize, pane: usize, root: W, query: W, hidden: bool) {
    let gen = GEN[pane].load(Relaxed);
    let q = Query::new(&query);
    if let Some((a, d)) = crate::arc::inside(&root) { spawn(move || unsafe { let list = if q.needle.is_empty() { crate::arc::find(&a, &d, &q, &|| GEN[pane].load(Relaxed) == gen) } else { Listing::default() }; post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list, done: false })); post(hwnd, WM_FOUND, Box::new(Found { pane, gen, list: Listing::default(), done: true })); }); return; }
    unsafe {
        let mut si = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemInfo(&mut si);
        let n = (si.dwNumberOfProcessors as usize).clamp(1, 6);
        let w = Box::into_raw(Box::new(Walk { lock: zeroed(), stack: vec![vec![]], busy: 0, left: AtomicUsize::new(MAX_FOUND), refs: AtomicUsize::new(n) }));
        for _ in 0..n {
            let (p, root, q) = (Ptr(w), root.clone(), q.clone());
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
                            let hit = q.fits(n, a, s, t) && (q.needle.is_empty() || a & DIR == 0 && a & 0x40_1000 == 0 && s < 32 << 20 && contains(&join(&dir, n), &q.needle));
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
/// Files, folders and bytes below a folder, and its largest files.
pub fn tally(path: &[u16], live: &dyn Fn() -> bool) -> (u64, u64, u64, Vec<(u64, W)>) {
    let mut stack = vec![path.to_vec()]; let (mut files, mut dirs, mut sum) = (0, 0, 0); let mut top: Vec<(u64, W)> = vec![];
    while let Some(d) = stack.pop() { each(&d, |n, a, s, _, tag| { if a & DIR != 0 { dirs += 1; if !is_link(a, tag) { stack.push(join(&d, n)); } } else { files += 1; sum += s; if s > 0 && (top.len() < 8 || s > top[7].0) { let k = top.partition_point(|x| x.0 >= s); top.insert(k, (s, join(&d, n)[path.len()..].to_vec())); top.truncate(8); } } live() }); if !live() { break; } }
    (files, dirs, sum, top)
}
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
