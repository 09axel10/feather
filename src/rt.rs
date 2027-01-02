//! Minimal runtime: allocator, memory intrinsics, threads and UTF-16 helpers. No C runtime, no std.
pub use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
pub use core::{ffi::c_void, mem::zeroed, ptr::{null, null_mut}};
use core::alloc::{GlobalAlloc, Layout};
use windows_sys::Win32::{Foundation::*, Globalization::*, System::{Memory::*, Threading::*}};

struct Heap;
// The process heap aligns to 16 bytes, which covers everything we allocate.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { HeapAlloc(GetProcessHeap(), 0, l.size()) as _ }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, l.size()) as _ }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) { HeapFree(GetProcessHeap(), 0, p as _); }
    unsafe fn realloc(&self, p: *mut u8, _: Layout, n: usize) -> *mut u8 { HeapReAlloc(GetProcessHeap(), 0, p as _, n) as _ }
}
#[global_allocator] static HEAP: Heap = Heap;
#[panic_handler] fn panic(i: &core::panic::PanicInfo) -> ! {
    // The exit code says where: the line, and the file's name as a sum of its letters.
    let c = i.location().map_or(0, |l| (l.file().bytes().fold(0u32, |a, b| a + b as u32) & 0xff) << 16 | l.line() & 0xffff); unsafe { ExitProcess(0x0F00_0000 | c) }
}

#[no_mangle] pub static _fltused: i32 = 0;
#[no_mangle] pub unsafe extern "C" fn memcpy(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    core::arch::asm!("rep movsb", inout("rcx") n => _, inout("rdi") d => _, inout("rsi") s => _, options(nostack, preserves_flags)); d
}
#[no_mangle] pub unsafe extern "C" fn memmove(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    if (d as usize).wrapping_sub(s as usize) >= n { return memcpy(d, s, n); }
    core::arch::asm!("std", "rep movsb", "cld", inout("rcx") n => _, inout("rdi") d.wrapping_add(n).wrapping_sub(1) => _, inout("rsi") s.wrapping_add(n).wrapping_sub(1) => _, options(nostack)); d
}
#[no_mangle] pub unsafe extern "C" fn memset(d: *mut u8, c: i32, n: usize) -> *mut u8 {
    core::arch::asm!("rep stosb", inout("rcx") n => _, inout("rdi") d => _, in("al") c as u8, options(nostack, preserves_flags)); d
}
#[no_mangle] pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n { let (x, y) = (*a.add(i), *b.add(i)); if x != y { return x as i32 - y as i32; } i += 1; }
    0
}
/// Stack probe the compiler calls for frames over one page (normally supplied by the C runtime).
#[unsafe(naked)] #[no_mangle] pub unsafe extern "C" fn __chkstk() {
    core::arch::naked_asm!(
        "push rcx", "push rax", "cmp rax, 0x1000", "lea rcx, [rsp + 24]", "jb 3f",
        "2:", "sub rcx, 0x1000", "test [rcx], rcx", "sub rax, 0x1000", "cmp rax, 0x1000", "ja 2b",
        "3:", "sub rcx, rax", "test [rcx], rcx", "pop rax", "pop rcx", "ret")
}

extern "C" { static __ImageBase: u8; }
/// Finds a function of a delay-loaded library the first time it is called; the linker's stubs come here. Only Windows' own copy is used.
#[no_mangle] pub unsafe extern "system" fn __delayLoadHelper2(d: *const [u32; 8], slot: *mut usize) -> usize {
    use windows_sys::Win32::System::LibraryLoader::*;
    let at = |rva: u32| (&raw const __ImageBase).add(rva as usize); let d = &*d; let module = at(d[2]) as *mut HMODULE;
    if (*module).is_null() { *module = LoadLibraryExA(at(d[1]), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if (*module).is_null() { ExitProcess(102); } }
    let i = (slot as usize - at(d[3]) as usize) / 8; let n = *(at(d[4]) as *const u64).add(i);
    match GetProcAddress(*module, if n >> 63 != 0 { (n & 0xffff) as _ } else { at(n as u32 + 2) }) { Some(f) => { *slot = f as usize; f as usize } None => ExitProcess(103) }
}

/// The command line split by Windows' usual rules, without the program itself. (Windows' own function would load all of shell32.)
pub fn args() -> Vec<W> { split_args(&unsafe { from_ptr(windows_sys::Win32::System::Environment::GetCommandLineW()) }) }
fn split_args(l: &[u16]) -> Vec<W> {
    let (q, blank) = (34u16, |c: u16| c == 32 || c == 9); let mut i = 0; let mut out = vec![];
    if l.first() == Some(&q) { i = 1; while i < l.len() && l[i] != q { i += 1; } i += 1; } else { while i < l.len() && !blank(l[i]) { i += 1; } }
    loop {
        while i < l.len() && blank(l[i]) { i += 1; } if i >= l.len() { return out; }
        let (mut a, mut quoted) = (vec![], false);
        while i < l.len() && (quoted || !blank(l[i])) {
            let s = i; while i < l.len() && l[i] == 92 { i += 1; } let n = i - s;
            if l.get(i) == Some(&q) { a.resize(a.len() + n / 2, 92); i += 1; if n % 2 == 1 { a.push(q); } else if quoted && l.get(i) == Some(&q) { a.push(q); i += 1; quoted = false; } else { quoted = !quoted; } }
            else if n > 0 { a.resize(a.len() + n, 92); } else { a.push(l[i]); i += 1; }
        }
        out.push(a);
    }
}

/// For processes without text fields: no input method. Windows otherwise loads one (3 MB in some cases) when a window gets the keyboard.
pub unsafe fn no_typing() { use windows_sys::Win32::System::LibraryLoader::*; if let Some(f) = GetProcAddress(LoadLibraryExA(b"imm32.dll\0".as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), b"ImmDisableIME\0".as_ptr()) { core::mem::transmute::<_, unsafe extern "system" fn(u32) -> i32>(f)(u32::MAX); } }

/// The same for panels with a text field, unless a keyboard is installed that may need an input method, such as those for Chinese, Japanese or
/// Hindi. Languages that only need keys are listed; anything else keeps it. It is most of what opening a small panel costs.
/// `ime=1` in bar.ini keeps it always.
pub unsafe fn plain_typing() {
    // Arabic to Hebrew, Indonesian and so on: the lower ten bits of a language.
    const KEYS: [u16; 47] = [0x01, 0x02, 0x03, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1f, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x29, 0x2b, 0x2c, 0x2d, 0x2f, 0x36, 0x37, 0x38, 0x3a, 0x3c, 0x3e, 0x52, 0x56];
    let mut l = [null_mut(); 64]; let n = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(64, l.as_mut_ptr()); if n > 0 && l[..(n as usize).min(64)].iter().all(|&h| (h as usize >> 28 & 15) != 14 && KEYS.contains(&(h as usize as u16 & 0x3ff))) { if !crate::ini::load("bar.ini").iter().any(|x| x.0 == "ime" && is(&x.1, "1")) { no_typing(); } }
}
/// Runs a closure on a new thread.
/// Gives back what was only needed until now: free heap pages, and pages nobody has touched since the start. For a process that now waits.
pub unsafe fn calm() { let o = [1u32, 0]; HeapSetInformation(null_mut(), 3, o.as_ptr() as _, 8); SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
/// Mixes `b` into `h`, to notice that something has changed (FNV-1a).
pub fn fnv(h: u64, b: &[u16]) -> u64 { b.iter().fold(h, |h, &c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3)) }
pub fn fnv64(h: u64, n: u64) -> u64 { fnv(h, &[n as u16, (n >> 16) as u16, (n >> 32) as u16, (n >> 48) as u16]) }
/// What sums start with: a new version makes its files again.
pub fn fnv0() -> u64 { fnv(0xcbf2_9ce4_8422_2325, &u(env!("CARGO_PKG_VERSION"))) }
pub fn spawn<F: FnOnce() + Send + 'static>(f: F) -> bool {
    unsafe extern "system" fn tramp(p: *mut c_void) -> u32 { let f = Box::from_raw(p as *mut Box<dyn FnOnce()>); f(); 0 }
    let b: Box<Box<dyn FnOnce()>> = Box::new(Box::new(f));
    unsafe {
        let p = Box::into_raw(b);
        let h = CreateThread(null(), 256 * 1024, Some(tramp), p as _, STACK_SIZE_PARAM_IS_A_RESERVATION, null_mut());
        if h.is_null() { drop(Box::from_raw(p)); } else { CloseHandle(h); } !h.is_null()
    }
}
/// Runs `f` for every number below `jobs` on up to `threads` threads, this one included, and waits for all of it.
pub fn par(jobs: usize, threads: usize, f: &(dyn Fn(usize) + Sync)) {
    use core::sync::atomic::{AtomicUsize, Ordering::*}; struct S<'a> { f: &'a (dyn Fn(usize) + Sync), next: AtomicUsize, jobs: usize, left: AtomicUsize }
    fn work(s: &S) { loop { let i = s.next.fetch_add(1, Relaxed); if i >= s.jobs { break; } (s.f)(i); } }
    let s = S { f, next: AtomicUsize::new(0), jobs, left: AtomicUsize::new(0) }; let p = &s as *const S as usize;
    // `s` outlives the threads: nothing leaves this function before the last one has let go of it.
    for _ in 1..threads.min(jobs) { s.left.fetch_add(1, SeqCst); if !spawn(move || unsafe { let s = &*(p as *const S<'static>); work(s); s.left.fetch_sub(1, SeqCst); }) { s.left.fetch_sub(1, SeqCst); } }
    work(&s); while s.left.load(SeqCst) > 0 { unsafe { Sleep(1); } }
}

pub type W = Vec<u16>;
pub fn u(s: &str) -> W { s.encode_utf16().collect() }
pub fn z(s: &[u16]) -> W { let mut v = Vec::with_capacity(s.len() + 1); v.extend_from_slice(s); v.push(0); v }
pub fn uz(s: &str) -> W { z(&u(s)) }
/// Text up to the first NUL.
pub fn cut(b: &[u16]) -> &[u16] { &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())] }
pub unsafe fn from_ptr(p: *const u16) -> W { let mut n = 0; while !p.is_null() && *p.add(n) != 0 { n += 1; } if n == 0 { vec![] } else { core::slice::from_raw_parts(p, n).to_vec() } }
pub fn cat(p: &[&[u16]]) -> W { p.concat() }
pub fn lower(c: u16) -> u16 {
    match c { 65..=90 => c + 32, 0..=127 => c, _ => unsafe { windows_sys::Win32::UI::WindowsAndMessaging::CharLowerW(c as usize as *mut u16) as usize as u16 } }
}
pub fn low(s: &[u16]) -> W { s.iter().map(|&c| lower(c)).collect() }
pub fn eqi(a: &[u16], b: &[u16]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| lower(x) == lower(y)) }
pub fn is(a: &[u16], b: &str) -> bool { a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&x, y)| lower(x) == y as u16) }
pub fn num(s: &[u16]) -> i64 {
    let (neg, s) = if s.first() == Some(&45) { (true, &s[1..]) } else { (false, s) };
    let mut n = 0i64; for &c in s { if !(48..58).contains(&c) { break; } n = n.wrapping_mul(10).wrapping_add(c as i64 - 48); }
    if neg { -n } else { n }
}
pub fn utf8(b: &[u8]) -> W {
    if b.is_empty() { return vec![]; }
    unsafe {
        let mut f = MB_ERR_INVALID_CHARS; let mut cp = CP_UTF8;
        let mut n = MultiByteToWideChar(cp, f, b.as_ptr(), b.len() as i32, null_mut(), 0);
        if n == 0 { f = 0; cp = CP_ACP; n = MultiByteToWideChar(cp, f, b.as_ptr(), b.len() as i32, null_mut(), 0); }
        let mut v = vec![0u16; n as usize];
        MultiByteToWideChar(cp, f, b.as_ptr(), b.len() as i32, v.as_mut_ptr(), n); v
    }
}

// ---- paths ----
const BS: u16 = 92;
pub fn join(d: &[u16], n: &[u16]) -> W { let mut v = d.to_vec(); if !v.is_empty() && v.last() != Some(&BS) { v.push(BS); } v.extend_from_slice(n); v }
/// Parent folder; empty means "This PC".
pub fn parent(p: &[u16]) -> W {
    let t = if p.last() == Some(&BS) { &p[..p.len() - 1] } else { p };
    match t.iter().rposition(|&c| c == BS) {
        Some(i) if t.starts_with(&[BS, BS]) && t[2..i.max(2)].iter().filter(|&&c| c == BS).count() == 0 => vec![],
        Some(2) if t[1] == 58 => t[..3].to_vec(),
        Some(i) => t[..i].to_vec(),
        None => vec![],
    }
}
pub fn base(p: &[u16]) -> &[u16] {
    let t = if p.len() > 3 && p.last() == Some(&BS) { &p[..p.len() - 1] } else { p };
    match t.iter().rposition(|&c| c == BS) { Some(i) if i + 1 < t.len() => &t[i + 1..], _ => t }
}
/// Extension without the dot (empty if none).
pub fn ext(n: &[u16]) -> &[u16] { let n = base(n); match n.iter().rposition(|&c| c == 46) { Some(i) if i > 0 => &n[i + 1..], _ => &[] } }
/// NUL-terminated path that also works past MAX_PATH.
pub fn lp(p: &[u16]) -> W {
    if p.len() < 240 || p.starts_with(&[BS, BS, 63]) { return z(p); }
    if p.starts_with(&[BS, BS]) { return z(&cat(&[&u("\\\\?\\UNC\\"), &p[2..]])); }
    z(&cat(&[&u("\\\\?\\"), p]))
}
/// For the pictures in the README: test builds can run without showing this PC's names, apps and drives.
pub fn demo() -> bool { cfg!(feature = "hidden-desktop-tests") && !env("FEATHER_DEMO").is_empty() }
pub fn env(name: &str) -> W { unsafe { let mut b = [0u16; 512]; let n = windows_sys::Win32::System::Environment::GetEnvironmentVariableW(uz(name).as_ptr(), b.as_mut_ptr(), 512); b[..(n as usize).min(511)].to_vec() } }
pub fn exe() -> W { unsafe { let mut b = [0u16; 1024]; let n = windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(null_mut(), b.as_mut_ptr(), 1024); b[..n as usize].to_vec() } }

// ---- COM without bindings: call a method by its vtable slot ----
pub type P = *mut c_void;
pub unsafe fn vt<F: Copy>(p: P, slot: usize) -> F { let v = *(p as *const *const P); core::mem::transmute_copy(&*v.add(slot)) }
pub unsafe fn release(p: P) { if !p.is_null() { vt::<unsafe extern "system" fn(P) -> u32>(p, 2)(p); } }
pub const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> windows_sys::core::GUID { windows_sys::core::GUID { data1: a, data2: b, data3: c, data4: d } }

// ---- formatting ----
pub fn size_text(n: u64) -> String {
    if n < 1024 { return format!("{} B", n); }
    let mut v = n; let mut i = 0; while v >= 1024 * 1000 && i < 3 { v >>= 10; i += 1; }
    let t = (v * 10) >> 10; let un = ["KB", "MB", "GB", "TB"][i];
    if t < 100 { format!("{}.{} {}", t / 10, t % 10, un) } else { format!("{} {}", t / 10, un) }
}
/// Referenced by the prebuilt `alloc` library's unwind tables. We abort on panic, so just say "keep searching".
#[no_mangle] pub extern "C" fn __CxxFrameHandler3() -> i32 { 1 }
