//! Copies many files at once. Windows' own copying does one after the other, which is slow for folders full of small files. This is used only
//! where nothing can clash: new names, a local drive, enough room, no links. Everything else is left to Windows and its questions.
use crate::{fs::{self, DIR}, helper::message, rt::*};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering::*};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, Ioctl::*, SystemInformation::GetTickCount64, Threading::*, IO::DeviceIoControl}};

/// Hard disks with a moving head get slower when several files are read at once.
pub fn spins(p: &[u16]) -> bool {
    unsafe {
        if p.get(1) != Some(&58) { return true; } let h = CreateFileW(z(&cat(&[&u("\\\\.\\"), &p[..2]])).as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()); if h == INVALID_HANDLE_VALUE { return true; }
        let mut q: STORAGE_PROPERTY_QUERY = zeroed(); q.PropertyId = StorageDeviceSeekPenaltyProperty; q.QueryType = PropertyStandardQuery; let mut d: DEVICE_SEEK_PENALTY_DESCRIPTOR = zeroed(); let mut n = 0;
        let ok = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q as *const _ as _, size_of_val(&q) as u32, &mut d as *mut _ as _, size_of_val(&d) as u32, &mut n, null_mut()) != 0; CloseHandle(h); !ok || d.IncursSeekPenalty as u8 != 0
    }
}
struct Job { dirs: Vec<(W, W)>, files: Vec<(u32, W, u64)>, stop: AtomicBool, cancel: AtomicI32, over: AtomicBool, done: AtomicU64, count: AtomicUsize, bad: AtomicUsize, first: AtomicU64, swap: usize }
struct One<'a> { job: &'a Job, last: u64 }
unsafe extern "system" fn step(_: i64, moved: i64, _: i64, _: i64, _: u32, _: u32, _: HANDLE, _: HANDLE, d: *const c_void) -> u32 { let o = &mut *(d as *mut One); o.job.done.fetch_add(moved as u64 - o.last, Relaxed); o.last = moved as u64; if o.job.stop.load(Relaxed) { 1 } else { 0 } }
const ODD: u32 = FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_ENCRYPTED | 0x40_1000;
/// `a`: the folder to copy to, then what to copy. None: not a case for this, and nothing has been touched.
pub unsafe fn fast(a: &[W]) -> Option<bool> {
    let to = &a[0]; if to.get(1) != Some(&58) || !matches!(GetDriveTypeW([to[0], 58, 92, 0].as_ptr()), 2 | 3) { return None; }
    let mut j = Job { dirs: vec![(vec![], to.clone())], files: vec![], stop: AtomicBool::new(false), cancel: AtomicI32::new(0), over: AtomicBool::new(false), done: AtomicU64::new(0), count: AtomicUsize::new(0), bad: AtomicUsize::new(0), first: AtomicU64::new(0), swap: usize::MAX };
    let mut names: alloc::collections::BTreeSet<W> = Default::default(); let mut total = 0u64; let from = parent(a.get(1)?);
    for f in &a[1..] {
        // One folder as the source keeps the paths short; Windows takes care of a mixed selection.
        let n = base(f); if !eqi(&parent(f), &from) || n.is_empty() || !names.insert(low(n)) || GetFileAttributesW(lp(&join(to, n)).as_ptr()) != INVALID_FILE_ATTRIBUTES { return None; }
        let (t, s) = (low(&join(to, &[])), low(&join(f, &[]))); if t.starts_with(&s) { return None; }
        let mut d: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(lp(f).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _) == 0 || d.dwFileAttributes & ODD != 0 { return None; }
        if d.dwFileAttributes & DIR != 0 { j.dirs.push((f.clone(), join(to, n))); } else { let s = (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64; total += s; j.files.push((0, n.to_vec(), s)); }
    }
    j.dirs[0].0 = from.clone(); let mut i = 1;
    while i < j.dirs.len() { let (s, t) = j.dirs[i].clone(); let mut odd = false; let e = fs::each(&s, |n, a, size, _, _| { if a & ODD != 0 { odd = true; return false; } if a & DIR != 0 { j.dirs.push((join(&s, n), join(&t, n))); } else { total += size; j.files.push((i as u32, n.to_vec(), size)); } true }); if e != 0 || odd { return None; } i += 1; }
    let mut free = 0; if j.files.len() < 12 || GetDiskFreeSpaceExW(z(to).as_ptr(), &mut free, null_mut(), null_mut()) == 0 || free < total + total / 50 + (64 << 20) { return None; }
    let probe = crate::helper::unique(to, &u("~feather"), ".tmp"); let h = CreateFileW(lp(&probe).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE, null_mut()); if h == INVALID_HANDLE_VALUE { return None; } CloseHandle(h);
    for (s, t) in &j.dirs[1..] { if CreateDirectoryExW(lp(s).as_ptr(), lp(t).as_ptr(), null()) == 0 && CreateDirectoryW(lp(t).as_ptr(), null()) == 0 { j.bad.fetch_add(1, Relaxed); } }
    let threads = if spins(&from) || spins(to) { 1 } else { let mut i: windows_sys::Win32::System::SystemInformation::SYSTEM_INFO = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemInfo(&mut i); (i.dwNumberOfProcessors as usize).clamp(2, 8) };
    // This thread shows the progress, so the work runs on others; `j` stays here until they are done.
    let p = &j as *const Job as usize; let n = j.files.len(); let work = move || { let r = &*(p as *const Job); par(n, threads, &|i| one(&*(p as *const Job), i)); r.over.store(true, SeqCst); };
    if !spawn(work) { return None; } progress(&j, total, "Copying");
    if j.stop.load(SeqCst) { return Some(false); } let bad = j.bad.load(SeqCst); if bad > 0 { message(&format!("{} of {} could not be copied.\n\n{}", bad, n, { let f = j.first.load(Relaxed); if f == 0 { String::from("A folder could not be made.") } else { format!("{}: {}", String::from_utf16_lossy(&j.files[(f >> 32) as usize].1), String::from_utf16_lossy(&crate::ui::error_text(f as u32))) } })); } Some(bad == 0)
}
unsafe fn one(j: &Job, i: usize) {
    if j.stop.load(Relaxed) { return; } let (d, n, size) = &j.files[i]; let (s, t) = &j.dirs[*d as usize]; let mut o = One { job: j, last: 0 };
    // Files from `swap` on take the place of an older one, and only once they are complete.
    let to = join(t, n); let new = if i >= j.swap { cat(&[&to, &u(".~feather")]) } else { to.clone() };
    let mut ok = CopyFileExW(lp(&join(s, n)).as_ptr(), lp(&new).as_ptr(), if *size > 1 << 20 { Some(step) } else { None }, &mut o as *mut _ as _, &j.cancel as *const _ as _, COPY_FILE_FAIL_IF_EXISTS) != 0;
    if ok && i >= j.swap && MoveFileExW(lp(&new).as_ptr(), lp(&to).as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 { let e = GetLastError(); SetFileAttributesW(lp(&new).as_ptr(), FILE_ATTRIBUTE_NORMAL); DeleteFileW(lp(&new).as_ptr()); SetLastError(e); ok = false; }
    if ok { if o.last == 0 { j.done.fetch_add(*size, Relaxed); } } else if !j.stop.load(Relaxed) { let e = GetLastError(); if j.bad.fetch_add(1, Relaxed) == 0 { j.first.store((i as u64) << 32 | e as u64, Relaxed); } } j.count.fetch_add(1, Relaxed);
}
/// Brings the folder `to` up to date with `from`: copies what it lacks and what is newer in `from`, folders included. Nothing is deleted, and
/// a file that is newer in `to` stays. Links are left out. It says what will happen and asks first.
pub unsafe fn update(from: &[u16], to: &[u16]) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*; let (a, b) = (low(&join(from, &[])), low(&join(to, &[]))); if a.starts_with(&b) || b.starts_with(&a) { return message("One of the two folders is inside the other, or they are the same."); }
    let mut j = Job { dirs: vec![(from.to_vec(), to.to_vec())], files: vec![], stop: AtomicBool::new(false), cancel: AtomicI32::new(0), over: AtomicBool::new(false), done: AtomicU64::new(0), count: AtomicUsize::new(0), bad: AtomicUsize::new(0), first: AtomicU64::new(0), swap: 0 };
    let (mut old, mut made, mut total, mut kept, mut odd, mut i) = (vec![], vec![], 0u64, 0, 0, 0);
    while i < j.dirs.len() {
        let (s, t) = j.dirs[i].clone(); let mut there: alloc::collections::BTreeMap<W, (u32, u64, u64)> = Default::default(); fs::each(&t, |n, a, size, time, _| { there.insert(low(n), (a, size, time)); true });
        let e = fs::each(&s, |n, a, size, time, _| {
            let o = there.get(&low(n)); if a & ODD != 0 || o.is_some_and(|o| o.0 & ODD != 0 || (o.0 ^ a) & DIR != 0) { odd += 1; return true; }
            if a & DIR != 0 { j.dirs.push((join(&s, n), join(&t, n))); if o.is_none() { made.push(j.dirs.len() - 1); } return true; }
            // Two seconds of difference are normal: some drives keep the time no more exactly than that.
            match o { None => { total += size; j.files.push((i as u32, n.to_vec(), size)); } Some(o) if time > o.2 + 20_000_000 => { total += size; old.push((i as u32, n.to_vec(), size)); } Some(o) => if o.2 > time + 20_000_000 { kept += 1; } } true });
        if e != 0 { odd += 1; } i += 1;
    }
    j.swap = j.files.len(); let (new, late) = (j.swap, old.len()); j.files.extend(old); let more = format!("{}{}", if kept > 0 { format!("\n{} are newer there and stay.", kept) } else { String::new() }, if odd > 0 { format!("\n{} links, online-only files or folders that can't be read are left out.", odd) } else { String::new() });
    if j.files.is_empty() && made.is_empty() { return message(&format!("Everything is up to date already.{}", more)); }
    let mut free = 0; if GetDiskFreeSpaceExW(z(to).as_ptr(), &mut free, null_mut(), null_mut()) != 0 && free < total + (16 << 20) { return message(&format!("There is not enough room: {} are needed, {} are free.", size_text(total), size_text(free))); }
    let t = format!("Update this folder?\n\n{}\n\nNew files: {}\nNewer files that replace older ones: {}\nTogether: {}{}\n\nNothing is deleted. Replaced files can't be brought back.", String::from_utf16_lossy(to), new, late, size_text(total), more); if MessageBoxW(null_mut(), uz(&t).as_ptr(), uz("Feather").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND | if late > 0 { MB_DEFBUTTON2 } else { 0 }) != IDOK { return; }
    for k in made { if CreateDirectoryW(lp(&j.dirs[k].1).as_ptr(), null()) == 0 { j.bad.fetch_add(1, Relaxed); } }
    let threads = if spins(from) || spins(to) { 1 } else { 4 }; let p = &j as *const Job as usize; let n = j.files.len(); if n == 0 { return; } if !spawn(move || { let r = &*(p as *const Job); par(n, threads, &|i| one(&*(p as *const Job), i)); r.over.store(true, SeqCst); }) { return; } progress(&j, total, "Updating");
    if j.stop.load(SeqCst) { return message("Stopped. Files that were finished stay."); } let bad = j.bad.load(SeqCst); if bad > 0 { let f = j.first.load(Relaxed); message(&format!("{} could not be copied.{}", bad, if f == 0 { String::new() } else { format!("\n\n{}: {}", String::from_utf16_lossy(&j.files[(f >> 32) as usize].1), String::from_utf16_lossy(&crate::ui::error_text(f as u32))) })); }
}
/// Deletes for good, after asking once. Many files at a time; links are removed, never followed. What is left, such as files that need
/// an administrator or are in use, goes to Windows, which says why.
pub unsafe fn wipe(a: &[W]) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if a.iter().any(|f| f.len() < 4 || base(f).is_empty()) { return crate::helper::file_op("purge", a); }
    let what = if a.len() == 1 { cat(&[&u("Permanently delete \""), base(&a[0]), &u("\"?")]) } else { u(&format!("Permanently delete these {} items?", a.len())) };
    if MessageBoxW(null_mut(), z(&cat(&[&what, &u("\n\nThis can't be undone.")])).as_ptr(), uz("Feather").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND) != IDYES { return false; }
    let mut j = Job { dirs: vec![], files: vec![], stop: AtomicBool::new(false), cancel: AtomicI32::new(0), over: AtomicBool::new(false), done: AtomicU64::new(0), count: AtomicUsize::new(0), bad: AtomicUsize::new(0), first: AtomicU64::new(0), swap: usize::MAX }; let (mut links, mut total, mut i) = (vec![], 0u64, 0);
    for f in a {
        let mut d: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(lp(f).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _) == 0 { continue; } let t = d.dwFileAttributes;
        if t & DIR == 0 { let s = (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64; total += s; j.files.push((u32::MAX, f.clone(), s)); } else if t & FILE_ATTRIBUTE_REPARSE_POINT != 0 { links.push(f.clone()); } else { j.dirs.push((f.clone(), vec![])); }
    }
    while i < j.dirs.len() { let s = j.dirs[i].0.clone(); fs::each(&s, |n, a, size, _, _| { if a & DIR == 0 { total += size; j.files.push((i as u32, n.to_vec(), size)); } else if a & FILE_ATTRIBUTE_REPARSE_POINT != 0 { links.push(join(&s, n)); } else { j.dirs.push((join(&s, n), vec![])); } true }); i += 1; }
    let threads = if spins(&a[0]) { 1 } else { 8 }; let p = &j as *const Job as usize; let n = j.files.len();
    let work = move || { let r = &*(p as *const Job); par(n, threads, &|i| gone(&*(p as *const Job), i)); r.over.store(true, SeqCst); }; if !spawn(work) { return crate::helper::file_op("finish", a); } progress(&j, total, "Deleting");
    if j.stop.load(SeqCst) { return false; }
    let plain = |p: &[u16]| { let q = lp(p); if RemoveDirectoryW(q.as_ptr()) == 0 && GetFileAttributesW(q.as_ptr()) & FILE_ATTRIBUTE_READONLY != 0 { SetFileAttributesW(q.as_ptr(), FILE_ATTRIBUTE_NORMAL); RemoveDirectoryW(q.as_ptr()); } };
    for l in &links { plain(l); } for (d, _) in j.dirs.iter().rev() { plain(d); }
    let left: Vec<W> = a.iter().filter(|f| GetFileAttributesW(lp(f).as_ptr()) != INVALID_FILE_ATTRIBUTES).cloned().collect(); left.is_empty() || crate::helper::file_op("finish", &left)
}
unsafe fn gone(j: &Job, i: usize) {
    if j.stop.load(Relaxed) { return; } let (d, n, size) = &j.files[i]; let p = if *d == u32::MAX { lp(n) } else { lp(&join(&j.dirs[*d as usize].0, n)) };
    if DeleteFileW(p.as_ptr()) == 0 && GetLastError() == ERROR_ACCESS_DENIED { let t = GetFileAttributesW(p.as_ptr()); if t != INVALID_FILE_ATTRIBUTES && t & FILE_ATTRIBUTE_READONLY != 0 { SetFileAttributesW(p.as_ptr(), FILE_ATTRIBUTE_NORMAL); DeleteFileW(p.as_ptr()); } }
    j.done.fetch_add(*size, Relaxed); j.count.fetch_add(1, Relaxed);
}
/// Windows' own progress window, once it is clear that this takes a moment.
unsafe fn progress(j: &Job, total: u64, title: &str) {
    const CLASS: windows_sys::core::GUID = guid(0xF8383852, 0xFCD3, 0x11D1, [0xA6, 0xB9, 0, 0x60, 0x97, 0xDF, 0x5B, 0xD4]); const IID: windows_sys::core::GUID = guid(0xEBBC7C04, 0x315E, 0x11D2, [0xB6, 0x2F, 0, 0x60, 0x97, 0xDF, 0x5B, 0xD4]);
    let t0 = GetTickCount64(); let mut d: P = null_mut();
    while !j.over.load(SeqCst) {
        Sleep(if GetTickCount64() - t0 < 300 { 2 } else { 60 });
        if d.is_null() && GetTickCount64() - t0 > 900 && j.done.load(Relaxed) < total / 10 * 9 { if CoCreateInstance(&CLASS, null_mut(), CLSCTX_ALL, &IID, &mut d) >= 0 && !d.is_null() { vt::<unsafe extern "system" fn(P, *const u16) -> i32>(d, 5)(d, uz(title).as_ptr()); vt::<unsafe extern "system" fn(P, HWND, P, u32, *const c_void) -> i32>(d, 3)(d, null_mut(), null_mut(), 2, null()); } else { d = null_mut(); } }
        if !d.is_null() { let c = j.count.load(Relaxed); vt::<unsafe extern "system" fn(P, u64, u64) -> i32>(d, 9)(d, j.done.load(Relaxed), total.max(1)); vt::<unsafe extern "system" fn(P, u32, *const u16, i32, *const c_void) -> i32>(d, 10)(d, 1, uz(&format!("{} of {} files, {} of {}", c, j.files.len(), size_text(j.done.load(Relaxed)), size_text(total))).as_ptr(), 0, null()); if vt::<unsafe extern "system" fn(P) -> i32>(d, 7)(d) != 0 { j.stop.store(true, SeqCst); j.cancel.store(1, SeqCst); } }
    }
    if !d.is_null() { vt::<unsafe extern "system" fn(P) -> i32>(d, 4)(d); release(d); }
}
