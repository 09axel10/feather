//! Every other archive format, through the library Windows ships for it (archiveint.dll, a build of libarchive).
//! It is loaded only inside the short-lived helper, so it costs nothing the rest of the time.
use crate::{ext as linux, fs, helper, rt::*, theme, zip::{safe, File, Want}};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, Storage::FileSystem::*, System::LibraryLoader::*, UI::{Controls::EM_SETPASSWORDCHAR, HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

pub const READ: [&str; 32] = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz", "zst", "tzst", "lzma", "tlz", "lz", "lz4", "z", "taz", "cab", "iso", "jar", "apk", "cbz", "cbr", "cb7", "lzh", "lha", "xar", "cpio", "rpm", "deb"];
/// Only one file inside, without a name of its own.
const SINGLE: [&str; 8] = ["gz", "bz2", "xz", "zst", "lzma", "lz", "lz4", "z"];

struct Lib(HMODULE);
impl Lib {
    unsafe fn load() -> Result<Lib, String> { let m = LoadLibraryExW(uz("archiveint.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { Err(String::from("This version of Windows has no archive library.")) } else { Ok(Lib(m)) } }
    /// `n` is NUL-terminated. A missing function ends the helper instead of jumping to nowhere.
    unsafe fn f<F: Copy>(&self, n: &'static [u8]) -> F {
        match GetProcAddress(self.0, n.as_ptr()) { Some(p) => core::mem::transmute_copy(&p), None => { helper::message("Windows' archive library is missing a function that is needed."); windows_sys::Win32::System::Threading::ExitProcess(3) } }
    }
    unsafe fn p1(&self, n: &'static [u8], a: P) -> i32 { self.f::<unsafe extern "C" fn(P) -> i32>(n)(a) }
    unsafe fn error(&self, a: P) -> String {
        let s = self.f::<unsafe extern "C" fn(P) -> *const u8>(b"archive_error_string\0")(a); if s.is_null() { return String::from("The file is damaged or not a supported archive."); }
        String::from_utf16_lossy(&narrow(s))
    }
}
unsafe fn narrow(s: *const u8) -> W { let mut n = 0; while !s.is_null() && *s.add(n) != 0 { n += 1; } if n == 0 { vec![] } else { utf8(core::slice::from_raw_parts(s, n)) } }
/// "name.part1.rar" also brings the following parts along.
fn volumes(p: &[u16]) -> Vec<W> {
    let mut v = vec![p.to_vec()]; let s = String::from_utf16_lossy(p); let l = s.to_ascii_lowercase();
    let Some(i) = l.rfind(".part").filter(|_| l.ends_with(".rar")) else { return v }; let d = &s[i + 5..s.len() - 4];
    if d.parse::<u32>() == Ok(1) {
        for k in 2..1000 { let q = u(&format!("{}{:0w$}.rar", &s[..i + 5], k, w = d.len())); if unsafe { GetFileAttributesW(lp(&q).as_ptr()) } == INVALID_FILE_ATTRIBUTES { break; } v.push(q); }
    }
    v
}
const UNIX: u64 = 116_444_736_000_000_000;

unsafe fn pass(archive: &[u16], out: &[u16], stem: &[u16], pw: Option<&[u8]>, want: &Want) -> Result<(), String> {
    let l = Lib::load()?; let a: P = l.f::<unsafe extern "C" fn() -> P>(b"archive_read_new\0")();
    let r = unpack(&l, a, archive, out, stem, pw, want); l.p1(b"archive_read_free\0", a); r
}
unsafe fn begin(l: &Lib, a: P, archive: &[u16], pw: Option<&[u8]>) -> Result<bool, String> {
    l.p1(b"archive_read_support_filter_all\0", a); l.p1(b"archive_read_support_format_all\0", a);
    let single = SINGLE.iter().any(|e| is(ext(archive), e)) && !is(ext(&archive[..archive.len() - ext(archive).len() - 1]), "tar");
    if single { l.p1(b"archive_read_support_format_raw\0", a); }
    if let Some(p) = pw { l.f::<unsafe extern "C" fn(P, *const u8) -> i32>(b"archive_read_add_passphrase\0")(a, p.as_ptr()); }
    let v: Vec<W> = volumes(archive).iter().map(|p| lp(p)).collect(); let mut q: Vec<*const u16> = v.iter().map(|p| p.as_ptr()).collect(); q.push(null());
    if l.f::<unsafe extern "C" fn(P, *const *const u16, usize) -> i32>(b"archive_read_open_filenames_w\0")(a, q.as_ptr(), 65536) < -20 { return Err(l.error(a)); }
    Ok(single)
}
unsafe fn unpack(l: &Lib, a: P, archive: &[u16], out: &[u16], stem: &[u16], pw: Option<&[u8]>, want: &Want) -> Result<(), String> {
    let single = begin(l, a, archive, pw)?;
    let next: unsafe extern "C" fn(P, *mut P) -> i32 = l.f(b"archive_read_next_header\0"); let data: unsafe extern "C" fn(P, *mut u8, usize) -> isize = l.f(b"archive_read_data\0");
    let wide: unsafe extern "C" fn(P) -> *const u16 = l.f(b"archive_entry_pathname_w\0"); let plain: unsafe extern "C" fn(P) -> *const u8 = l.f(b"archive_entry_pathname\0");
    let link: unsafe extern "C" fn(P) -> *const u16 = l.f(b"archive_entry_hardlink_w\0"); let kind: unsafe extern "C" fn(P) -> u16 = l.f(b"archive_entry_filetype\0"); let mtime: unsafe extern "C" fn(P) -> i64 = l.f(b"archive_entry_mtime\0");
    let mut b = vec![0u8; 256 << 10]; let mut made: alloc::collections::BTreeSet<W> = Default::default(); let (mut skipped, mut count, mut why) = (0, 0, String::new());
    loop {
        let mut e: P = null_mut(); let r = next(a, &mut e); if r == 1 { break; } if r < -20 { return Err(l.error(a)); }
        let w = wide(e); let mut name = if w.is_null() { narrow(plain(e)) } else { from_ptr(w) };
        if single && is(&name, "data") { name = stem.to_vec(); }
        let Some(mut parts) = safe(&name) else { skipped += 1; why = String::from("An entry pointed outside the folder and was skipped."); continue }; if !want.take(&mut parts) || parts.is_empty() { continue; }
        let (k, hard) = (kind(e), from_ptr(link(e))); let folder = k == 0x4000; let mut p = out.to_vec();
        for d in if folder { &parts[..] } else { &parts[..parts.len() - 1] } { p = join(&p, d); if made.insert(p.clone()) { CreateDirectoryW(lp(&p).as_ptr(), null()); } }
        if folder { count += 1; continue; }
        p = join(&p, &parts[parts.len() - 1]);
        if !hard.is_empty() {
            let from = safe(&hard).and_then(|mut v| want.take(&mut v).then_some(v)).map(|v| v.iter().fold(out.to_vec(), |p, n| join(&p, n)));
            if from.is_none_or(|f| CopyFileW(lp(&f).as_ptr(), lp(&p).as_ptr(), 0) == 0) { skipped += 1; why = String::from("A link could not be followed."); }
            count += 1; continue;
        }
        // Symbolic links and devices are left out on purpose: a link could be used to write outside the folder.
        if k != 0x8000 && k != 0 { skipped += 1; why = String::from("Links are not extracted."); continue; }
        let f = File::replace(&p)?; let mut bad = None;
        loop {
            let n = data(a, b.as_mut_ptr(), b.len()); if n == 0 { break; }
            if n < 0 { if n == -20 { continue; } bad = Some(l.error(a)); break; }
            if let Err(x) = f.write(&b[..n as usize]) { drop(f); DeleteFileW(lp(&p).as_ptr()); return Err(x); }
        }
        if let Some(x) = bad {
            drop(f); DeleteFileW(lp(&p).as_ptr()); if x.contains("assphrase") || count == 0 { return Err(x); }
            skipped += 1; why = format!("{}: {}", String::from_utf16_lossy(&name), x); continue;
        }
        count += 1; let t = mtime(e);
        if t > 0 { let t = (t as u64).wrapping_mul(10_000_000).wrapping_add(UNIX); let t = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; SetFileTime(f.0, null(), null(), &t); }
    }
    if skipped > 0 { Err(format!("{} item(s) left out. {}", skipped, why)) } else if count == 0 { Err(String::from(if want.picks.is_empty() { "The archive is empty." } else { "It is not in the archive any more." })) } else { Ok(()) }
}
/// Extracts into the existing folder `out`, asking for a password when one is needed.
pub unsafe fn extract(archive: &[u16], out: &[u16], stem: &[u16], want: &Want) -> Result<(), String> {
    let mut r = pass(archive, out, stem, None, want); let mut again = false;
    while r.as_ref().is_err_and(|e| e.contains("assphrase")) {
        let hint = if again { "That password didn't work. Try again:" } else { "This archive is password protected. Password:" };
        let Some(p) = ask("Extract", hint, None) else { return Err(String::from("It needs a password.")) };
        let mut b = String::from_utf16_lossy(&p).into_bytes(); b.push(0); r = pass(archive, out, stem, Some(&b), want); again = true;
    }
    r
}

/// The archive a path leads into and the way inside it, when one of its folders is really an archive. Only names that look like one are checked.
pub fn inside(p: &[u16]) -> Option<(W, W)> {
    if linux::part_of(p).is_some() { let e = p[4..].iter().position(|&c| c == 92).map_or(p.len(), |k| k + 4); return Some((p[..e].to_vec(), p.get(e + 1..).unwrap_or(&[]).to_vec())); }
    let mut i = 3; while i < p.len() {
        let e = p[i..].iter().position(|&c| c == 92).map_or(p.len(), |k| i + k);
        if e > i && helper::is_archive(&p[..e]) { let a = unsafe { GetFileAttributesW(lp(&p[..e]).as_ptr()) }; if a != INVALID_FILE_ATTRIBUTES && a & fs::DIR == 0 { return Some((p[..e].to_vec(), p.get(e + 1..).unwrap_or(&[]).to_vec())); } }
        i = e + 1;
    } None
}
unsafe fn names(archive: &[u16]) -> Result<fs::Listing, String> {
    let l = Lib::load()?; let a: P = l.f::<unsafe extern "C" fn() -> P>(b"archive_read_new\0")(); let single = begin(&l, a, archive, None)?; let mut o = fs::Listing::default();
    let next: unsafe extern "C" fn(P, *mut P) -> i32 = l.f(b"archive_read_next_header\0"); let wide: unsafe extern "C" fn(P) -> *const u16 = l.f(b"archive_entry_pathname_w\0"); let plain: unsafe extern "C" fn(P) -> *const u8 = l.f(b"archive_entry_pathname\0");
    let kind: unsafe extern "C" fn(P) -> u16 = l.f(b"archive_entry_filetype\0"); let mtime: unsafe extern "C" fn(P) -> i64 = l.f(b"archive_entry_mtime\0"); let size: unsafe extern "C" fn(P) -> i64 = l.f(b"archive_entry_size\0");
    loop {
        let mut e: P = null_mut(); let r = next(a, &mut e); if r == 1 { break; } if r < -20 { let x = l.error(a); return Err(if x.contains("assphrase") { String::from("The names in this archive are encrypted. Extract it to give the password.") } else { x }); }
        let w = wide(e); let mut name = if w.is_null() { narrow(plain(e)) } else { from_ptr(w) }; if single && is(&name, "data") { name = helper::plain_stem(archive).to_vec(); } let Some(p) = safe(&name) else { continue }; if p.is_empty() { continue; }
        let (k, t) = (kind(e), mtime(e)); let folder = k == 0x4000; o.push(&p.join(&92), if folder { fs::DIR } else { FILE_ATTRIBUTE_NORMAL }, if folder { 0 } else if single { fs::NOSIZE } else { size(e).max(0) as u64 }, if t > 0 { (t as u64).wrapping_mul(10_000_000).wrapping_add(UNIX) } else { 0 });
    } Ok(o)
}
/// `--list <pipe> <archive>`: reads the names in an archive in a process of its own, so a damaged file can't hurt the window.
pub unsafe fn serve(pipe: usize, archive: &[u16], dir: Option<&[u16]>) {
    // Of a Linux drive only one folder, or what is below it, sent while it is read. `dir` begins with 0 or 1 for that.
    if let Some(d) = dir { let mut b: Vec<u8> = vec![]; let out = |b: &mut Vec<u8>| -> bool { let mut at = 0; while at < b.len() { let mut n = 0; if WriteFile(pipe as _, b[at..].as_ptr(), (b.len() - at).min(1 << 16) as u32, &mut n, null_mut()) == 0 { return false; } at += n as usize; } b.clear(); true }; let one = |b: &mut Vec<u8>, attr: u32, size: u64, time: u64, n: &[u16]| { let n = &n[..n.len().min(0xffff)]; b.extend(attr.to_le_bytes()); b.extend(size.to_le_bytes()); b.extend(time.to_le_bytes()); b.extend((n.len() as u16).to_le_bytes()); for c in n { b.extend(c.to_le_bytes()); } };
        let r = linux::list(archive, &d[1..], d[0] == 49, &mut |n, a, s, t| { one(&mut b, a, s, t, n); b.len() < 1 << 15 || out(&mut b) }); one(&mut b, u32::MAX, 0, 0, &r.err().map_or(vec![], |e| u(&e))); out(&mut b); return; }
    let r = if helper::is_zip(archive) { crate::zip::list(archive) } else { names(archive) }; let (l, e) = match r { Ok(l) => (l, vec![]), Err(e) => (Default::default(), u(&e)) };
    let mut b: Vec<u8> = vec![]; let mut one = |attr: u32, size: u64, time: u64, n: &[u16]| { let n = &n[..n.len().min(0xffff)]; b.extend(attr.to_le_bytes()); b.extend(size.to_le_bytes()); b.extend(time.to_le_bytes()); b.extend((n.len() as u16).to_le_bytes()); for c in n { b.extend(c.to_le_bytes()); } };
    for x in &l.ents { one(x.attr, x.size, x.time, l.name(x)); } one(u32::MAX, 0, 0, &e); let mut at = 0; while at < b.len() { let mut n = 0; if windows_sys::Win32::Storage::FileSystem::WriteFile(pipe as _, b[at..].as_ptr(), (b.len() - at).min(1 << 16) as u32, &mut n, null_mut()) == 0 { break; } at += n as usize; }
}
unsafe fn ask_names(archive: &[u16], live: &dyn Fn() -> bool) -> Result<fs::Listing, W> { ask_some(archive, None, live, &|_, _, _, _| true) }
unsafe fn ask_some(archive: &[u16], dir: Option<(&[u16], bool)>, live: &dyn Fn() -> bool, keep: &dyn Fn(&[u16], u32, u64, u64) -> bool) -> Result<fs::Listing, W> {
    use windows_sys::Win32::{Security::SECURITY_ATTRIBUTES, System::{Pipes::*, Threading::*}}; let fail = || Err(u("The archive could not be read.")); let sa = SECURITY_ATTRIBUTES { nLength: 24, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 }; let (mut r, mut w) = (null_mut(), null_mut()); if CreatePipe(&mut r, &mut w, &sa, 1 << 16) == 0 { return fail(); } SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    let mut line = cat(&[&[34], &exe(), &u(&format!("\" --list {} \"", w as usize)), archive, &[34], &dir.map_or(vec![], |d| cat(&[&u(if d.1 { " \"1" } else { " \"0" }), d.0, &[34]])), &[0]]); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; si.dwFlags = STARTF_FORCEOFFFEEDBACK; let mut pi: PROCESS_INFORMATION = zeroed();
    let ok = CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 1, 0, null(), null(), &si, &mut pi) != 0; CloseHandle(w); if !ok { CloseHandle(r); return fail(); }
    let mut o = fs::Listing::default(); let mut b: Vec<u8> = vec![]; let mut part = vec![0u8; 1 << 16]; let mut out = None;
    while out.is_none() {
        let mut n = 0; if PeekNamedPipe(r, null_mut(), 0, null_mut(), &mut n, null_mut()) == 0 { break; } if n == 0 { if !live() { TerminateProcess(pi.hProcess, 1); break; } if WaitForSingleObject(pi.hProcess, 4) == 0 && (PeekNamedPipe(r, null_mut(), 0, null_mut(), &mut n, null_mut()) == 0 || n == 0) { break; } continue; }
        if ReadFile(r, part.as_mut_ptr(), part.len() as u32, &mut n, null_mut()) == 0 { break; } b.extend_from_slice(&part[..n as usize]); let mut i = 0; let g = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap_or_default());
        while i + 22 <= b.len() { let k = b[i + 20] as usize | (b[i + 21] as usize) << 8; if i + 22 + k * 2 > b.len() { break; } let t: W = b[i + 22..i + 22 + k * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(); let a = g(i) as u32; if a == u32::MAX { out = Some(t); break; } if keep(&t, a, g(i + 4), g(i + 12)) && (dir.is_none() || o.ents.len() < fs::MAX_FOUND) { o.push(&t, a, g(i + 4), g(i + 12)); } i += 22 + k * 2; } b.drain(..i);
    }
    for h in [r, pi.hThread, pi.hProcess] { CloseHandle(h); } match out { Some(e) if e.is_empty() => { o.names.shrink_to_fit(); o.ents.shrink_to_fit(); Ok(o) } Some(e) => Err(e), None => fail() }
}
/// The archive looked into last, so that going through its folders does not read it again each time.
struct Kept { path: W, size: u64, time: u64, list: fs::Listing }
static mut KEPT: Option<Kept> = None;
static mut LOCK: windows_sys::Win32::System::Threading::SRWLOCK = windows_sys::Win32::System::Threading::SRWLOCK_INIT;
pub unsafe fn forget() { use windows_sys::Win32::System::Threading::*; if TryAcquireSRWLockExclusive(&raw mut LOCK) { KEPT = None; ReleaseSRWLockExclusive(&raw mut LOCK); } }
/// Calls `f` for everything below `dir` inside the archive, with the rest of its path.
unsafe fn below(archive: &[u16], dir: &[u16], live: &dyn Fn() -> bool, mut f: impl FnMut(&[u16], &fs::Ent)) -> Result<(), W> {
    use windows_sys::Win32::System::Threading::*; struct Free; impl Drop for Free { fn drop(&mut self) { unsafe { ReleaseSRWLockExclusive(&raw mut LOCK); } } } AcquireSRWLockExclusive(&raw mut LOCK); let _free = Free;
    let mut d: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); GetFileAttributesExW(lp(archive).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _); let (size, time) = ((d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64, (d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64);
    let k = &mut *(&raw mut KEPT); if !k.as_ref().is_some_and(|k| k.size == size && k.time == time && eqi(&k.path, archive)) { *k = None; *k = Some(Kept { path: archive.to_vec(), size, time, list: ask_names(archive, live)? }); }
    let Some(k) = k else { return Ok(()) }; let mut any = dir.is_empty();
    for e in &k.list.ents { let n = k.list.name(e); if dir.is_empty() { f(n, e); } else if n.len() >= dir.len() && eqi(&n[..dir.len()], dir) { if n.len() == dir.len() { any |= e.attr & fs::DIR != 0; } else if n[dir.len()] == 92 { any = true; f(&n[dir.len() + 1..], e); } } }
    if any { Ok(()) } else { Err(u("This folder is not in the archive.")) }
}
/// One folder of an archive; its folders show the size of what is in them.
pub unsafe fn folder(archive: &[u16], dir: &[u16], live: &dyn Fn() -> bool) -> Result<fs::Listing, W> {
    if linux::linux(archive) { linux::ready(archive)?; return ask_some(archive, Some((dir, false)), live, &|_, _, _, _| true); }
    let mut m: alloc::collections::BTreeMap<W, (W, u32, u64, u64)> = Default::default();
    below(archive, dir, live, |n, e| { let end = n.iter().position(|&c| c == 92); let own = &n[..end.unwrap_or(n.len())]; let x = m.entry(low(own)).or_insert_with(|| (own.to_vec(), e.attr, 0, 0)); if end.is_some() || e.attr & fs::DIR != 0 { x.1 = fs::DIR; } if e.size == fs::NOSIZE { x.2 = e.size; } else { x.2 = x.2.saturating_add(e.size); } if end.is_none() || x.1 & fs::DIR != 0 && e.time > x.3 { x.3 = e.time; } })?;
    let mut l = fs::Listing::default(); for (_, (n, a, s, t)) in m { l.push(&n, a, s, t); } Ok(l)
}
/// Everything below `dir` whose name fits.
pub unsafe fn find(archive: &[u16], dir: &[u16], q: &fs::Query, live: &dyn Fn() -> bool) -> fs::Listing { if linux::linux(archive) { return ask_some(archive, Some((dir, true)), live, &|n, a, s, t| q.fits(base(n), a, s, t)).unwrap_or_default(); } let mut l = fs::Listing::default(); let _ = below(archive, dir, live, |n, e| if l.ents.len() < fs::MAX_FOUND && q.fits(base(n), e.attr, e.size, e.time) { l.push(n, e.attr, if e.attr & fs::DIR != 0 { fs::NOSIZE } else { e.size }, e.time); }); l }

/// Formats offered besides ZIP: label, extension.
pub const WRITE: [(&str, &str); 6] = [("7z (smallest)", "7z"), ("tar.gz", "tar.gz"), ("tar.xz", "tar.xz"), ("tar.zst (fast)", "tar.zst"), ("tar.bz2", "tar.bz2"), ("tar (not compressed)", "tar")];
pub unsafe fn create(out: &[u16], root: &[u16], items: &[W], format: &str) -> Result<(), String> {
    let l = Lib::load()?; let a: P = l.f::<unsafe extern "C" fn() -> P>(b"archive_write_new\0")();
    let mut r = pack(&l, a, out, root, items, format); if r.is_ok() && l.p1(b"archive_write_close\0", a) < -20 { r = Err(l.error(a)); }
    l.p1(b"archive_write_free\0", a); r
}
unsafe fn pack(l: &Lib, a: P, out: &[u16], root: &[u16], items: &[W], format: &str) -> Result<(), String> {
    if format == "7z" { l.p1(b"archive_write_set_format_7zip\0", a); }
    else { l.p1(b"archive_write_set_format_pax_restricted\0", a); l.f::<unsafe extern "C" fn(P, *const u8) -> i32>(b"archive_write_set_options\0")(a, b"hdrcharset=UTF-8\0".as_ptr()); }
    let r = match format { "tar.gz" => l.p1(b"archive_write_add_filter_gzip\0", a), "tar.xz" => l.p1(b"archive_write_add_filter_xz\0", a), "tar.zst" => l.p1(b"archive_write_add_filter_zstd\0", a), "tar.bz2" => l.p1(b"archive_write_add_filter_bzip2\0", a), _ => 0 };
    if r < -20 || l.f::<unsafe extern "C" fn(P, *const u16) -> i32>(b"archive_write_open_filename_w\0")(a, lp(out).as_ptr()) < -20 { return Err(l.error(a)); }
    let e: P = l.f::<unsafe extern "C" fn() -> P>(b"archive_entry_new\0")(); let clear: unsafe extern "C" fn(P) -> P = l.f(b"archive_entry_clear\0"); let name: unsafe extern "C" fn(P, *const u16) = l.f(b"archive_entry_copy_pathname_w\0");
    let size: unsafe extern "C" fn(P, i64) = l.f(b"archive_entry_set_size\0"); let kind: unsafe extern "C" fn(P, u32) = l.f(b"archive_entry_set_filetype\0"); let perm: unsafe extern "C" fn(P, u16) = l.f(b"archive_entry_set_perm\0"); let time: unsafe extern "C" fn(P, i64, i32) = l.f(b"archive_entry_set_mtime\0");
    let head: unsafe extern "C" fn(P, P) -> i32 = l.f(b"archive_write_header\0"); let data: unsafe extern "C" fn(P, *const u8, usize) -> isize = l.f(b"archive_write_data\0");
    let mut b = vec![0u8; 256 << 10]; let mut todo: Vec<(W, u32, u64)> = vec![];
    for i in items.iter().rev() {
        let mut d: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(lp(i).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _) == 0 { return Err(format!("Could not read {}", String::from_utf16_lossy(i))); }
        todo.push((i.clone(), d.dwFileAttributes, (d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64));
    }
    while let Some((p, attr, t)) = todo.pop() {
        let dir = attr & fs::DIR != 0; let rel = if p.len() > root.len() && eqi(&p[..root.len()], root) { &p[root.len()..] } else { base(&p) };
        let mut n: W = rel.iter().skip_while(|&&c| c == 92).map(|&c| if c == 92 { 47 } else { c }).collect();
        if dir {
            n.push(47); let mut kids = vec![]; if fs::each(&p, |n, a, _, t, tag| { if !fs::is_link(a, tag) { kids.push((join(&p, n), a, t)); } true }) != 0 { return Err(format!("Could not open the folder {}", String::from_utf16_lossy(&p))); }
            kids.reverse(); todo.append(&mut kids);
        }
        let f = if dir { None } else { Some(File::open(&p)?) }; let len = f.as_ref().map_or(0, |f| f.size()); n.push(0);
        clear(e); name(e, n.as_ptr()); kind(e, if dir { 0x4000 } else { 0x8000 }); perm(e, if dir { 0o755 } else { 0o644 }); size(e, len as i64); if t > UNIX { time(e, ((t - UNIX) / 10_000_000) as i64, 0); }
        if head(a, e) < -20 { return Err(l.error(a)); }
        let Some(f) = f else { continue }; let mut left = len;
        while left > 0 {
            let k = f.read(&mut b[..left.min(256 << 10) as usize])?; if k == 0 { return Err(format!("{} changed while it was being compressed.", String::from_utf16_lossy(&p))); }
            if data(a, b.as_ptr(), k) < 0 { return Err(l.error(a)); } left -= k as u64;
        }
    }
    Ok(())
}

// ---- password box ----
static mut HINT: W = vec![];
static mut FONT: HFONT = null_mut();
unsafe extern "system" fn ask_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let k = if theme::system_dark() { &theme::DARK } else { &theme::LIGHT };
    match m {
        WM_ERASEBKGND => {
            let mut r: RECT = zeroed(); GetClientRect(h, &mut r); let dc = w as HDC; SetDCBrushColor(dc, k.panel); FillRect(dc, &r, GetStockObject(DC_BRUSH) as _);
            SelectObject(dc, FONT as _); SetBkMode(dc, TRANSPARENT as i32); SetTextColor(dc, k.text); r.left = r.bottom / 8; r.top = r.bottom / 8; DrawTextW(dc, HINT.as_ptr(), HINT.len() as i32, &mut r, DT_NOPREFIX); 1
        }
        WM_CTLCOLOREDIT => { SetTextColor(w as _, k.text); SetBkColor(w as _, k.field); SetDCBrushColor(w as _, k.field); GetStockObject(DC_BRUSH) as _ }
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => { PostMessageW(null_mut(), WM_APP, 0, 0); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}
/// A one-line input box: a password, or a name that starts as `init`.
pub unsafe fn ask(title: &str, hint: &str, init: Option<&[u16]>) -> Option<W> {
    let d = GetDpiForSystem() as i32; let p = |v: i32| v * d / 96; HINT = u(hint);
    if FONT.is_null() { FONT = CreateFontW(-p(13), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz("Segoe UI").as_ptr()); }
    let c = uz("FeatherPassword"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(ask_proc); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc);
    let (w, g) = (p(420), p(120)); let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - g) / 2);
    let h = CreateWindowExW(WS_EX_DLGMODALFRAME | WS_EX_TOPMOST, c.as_ptr(), uz(title).as_ptr(), WS_POPUP | WS_CAPTION | WS_SYSMENU, x, y, w, g, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return None; }
    theme::apply(h, theme::system_dark());
    let e = CreateWindowExW(0, uz("EDIT").as_ptr(), z(init.unwrap_or(&[])).as_ptr(), WS_CHILD | WS_VISIBLE | WS_BORDER | (ES_AUTOHSCROLL | if init.is_none() { ES_PASSWORD } else { 0 }) as u32, p(12), p(40), p(380), p(24), h, null_mut(), null_mut(), null());
    SendMessageW(e, WM_SETFONT, FONT as usize, 0); if init.is_none() { SendMessageW(e, EM_SETPASSWORDCHAR, 0x25CF, 0); } else { SendMessageW(e, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1); }
    ShowWindow(h, SW_SHOW); SetForegroundWindow(h); SetFocus(e); let mut m: MSG = zeroed(); let mut out = None;
    while IsWindow(h) != 0 && GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if m.message == WM_KEYDOWN && m.wParam == VK_RETURN as usize { let mut b = vec![0u16; GetWindowTextLengthW(e).max(0) as usize + 1]; let n = GetWindowTextW(e, b.as_mut_ptr(), b.len() as i32); b.truncate(n.max(0) as usize); out = Some(b); break; }
        if m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE as usize { break; }
        TranslateMessage(&m); DispatchMessageW(&m);
    }
    DestroyWindow(h); out.filter(|o| !o.is_empty())
}
