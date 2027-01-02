//! Reads Linux drives: ext2, ext3 and ext4, from a partition of this PC or from a file that holds such a drive. Nothing is ever written to them.
//! The names and files are read in the short-lived helper. Windows lets only an administrator read a partition it does not know, so for those a
//! second small process is started, after Windows has asked; it hands out blocks of Linux partitions and can do nothing else.
use crate::{fs, rt::*, zip::{safe, File, Want}};
use alloc::collections::{BTreeMap, BTreeSet};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Ioctl::*, Pipes::*, Threading::*, IO::DeviceIoControl}, UI::WindowsAndMessaging::*};

type R<T> = Result<T, String>;
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
const PIPE: &str = if TEST { "\\\\.\\pipe\\FeatherLinuxTest" } else { "\\\\.\\pipe\\FeatherLinux" };
const FILES: [&str; 5] = ["img", "ext2", "ext3", "ext4", "dd"];
fn le(b: &[u8], i: usize, n: usize) -> u64 { b.get(i..i + n).map_or(0, |x| x.iter().rev().fold(0, |a, &c| a << 8 | c as u64)) }
fn be(b: &[u8], i: usize, n: usize) -> u64 { b.get(i..i + n).map_or(0, |x| x.iter().fold(0, |a, &c| a << 8 | c as u64)) }
fn cut_short() -> String { String::from("The drive is damaged or cut short.") }

// ---------------------------------------------------------------- where the bytes come from
/// "\\.\Linux 1-2": the second partition of disk 1.
pub fn part_of(p: &[u16]) -> Option<(u32, u32)> { let t = p.strip_prefix(&u("\\\\.\\Linux ")[..])?; let t = String::from_utf16(t.split(|&c| c == 92).next()?).ok()?; let (a, b) = t.split_once('-')?; Some((a.parse().ok()?, b.parse().ok()?)) }
/// A Linux partition, or a file that holds a Linux drive.
pub fn linux(p: &[u16]) -> bool { part_of(p).is_some_and(|_| p.iter().skip(4).all(|&c| c != 92)) || FILES.iter().any(|e| is(ext(p), e)) && File::open(p).is_ok_and(|f| { let n = f.size(); parts(&Src { h: f.0, pipe: None, size: n }).is_ok_and(|v| !v.is_empty()) }) }
/// How a partition is called on screen.
pub fn label(p: &[u16]) -> Option<W> { part_of(p).map(|(d, n)| u(&format!("Linux (disk {}, partition {})", d, n))) }

struct Src { h: HANDLE, pipe: Option<(u32, u32)>, size: u64 }
impl Src {
    fn read(&self, at: u64, b: &mut [u8]) -> R<()> {
        if at.checked_add(b.len() as u64).is_none_or(|e| e > self.size) { return Err(cut_short()); }
        let mut k = 0; while k < b.len() { let n = (b.len() - k).min(1 << 20); let p = at + k as u64; unsafe { match self.pipe { Some(id) => ask(self.h, id, p, &mut b[k..k + n])?, None => at_once(self.h, p, &mut b[k..k + n])? } } k += n; } Ok(())
    }
    fn get(&self, at: u64, n: usize) -> R<Vec<u8>> { let mut b = vec![0; n]; self.read(at, &mut b)?; Ok(b) }
}
unsafe fn at_once(h: HANDLE, at: u64, b: &mut [u8]) -> R<()> { let mut k = 0; if SetFilePointerEx(h, at as i64, null_mut(), FILE_BEGIN) == 0 { return Err(cut_short()); } while k < b.len() { let mut n = 0; if ReadFile(h, b[k..].as_mut_ptr(), (b.len() - k) as u32, &mut n, null_mut()) == 0 { return Err(format!("The drive could not be read. {}", String::from_utf16_lossy(&crate::ui::error_text(GetLastError())))); } if n == 0 { return Err(cut_short()); } k += n as usize; } Ok(()) }
unsafe fn all_out(h: HANDLE, b: &[u8]) -> bool { let mut k = 0; while k < b.len() { let mut n = 0; if WriteFile(h, b[k..].as_ptr(), (b.len() - k) as u32, &mut n, null_mut()) == 0 || n == 0 { return false; } k += n as usize; } true }
unsafe fn all_in(h: HANDLE, b: &mut [u8]) -> bool { let mut k = 0; while k < b.len() { let mut n = 0; if ReadFile(h, b[k..].as_mut_ptr(), (b.len() - k) as u32, &mut n, null_mut()) == 0 || n == 0 { return false; } k += n as usize; } true }
/// One question to the process that may read: disk, partition, place, length. The answer: 8 bytes (all ones if it did not work), then the data.
/// Without a length, the 8 bytes are the size of the partition.
unsafe fn ask(h: HANDLE, id: (u32, u32), at: u64, b: &mut [u8]) -> R<()> { let gone = || Err(String::from("The drive is gone.")); question(h, id, at, b.len() as u32).map_or_else(gone, |_| if all_in(h, b) { Ok(()) } else { gone() }) }
unsafe fn question(h: HANDLE, id: (u32, u32), at: u64, n: u32) -> Option<u64> { let mut q = [0u8; 20]; q[..4].copy_from_slice(&id.0.to_le_bytes()); q[4..8].copy_from_slice(&id.1.to_le_bytes()); q[8..16].copy_from_slice(&at.to_le_bytes()); q[16..].copy_from_slice(&n.to_le_bytes()); let mut a = [0u8; 8]; if !all_out(h, &q) || !all_in(h, &mut a) { return None; } Some(u64::from_le_bytes(a)).filter(|&x| x != u64::MAX) }
fn source(p: &[u16]) -> R<Src> { unsafe {
    let Some(id) = part_of(p) else { let f = File::open(p)?; let size = f.size(); let h = f.0; core::mem::forget(f); return Ok(Src { h, pipe: None, size }) };
    let none = || String::from("The Linux drive is not open. Press F5 and agree when Windows asks."); let n = uz(PIPE); for _ in 0..20 { let h = CreateFileW(n.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, 0, null_mut()); if h != INVALID_HANDLE_VALUE { let Some(size) = question(h, id, 0, 0) else { CloseHandle(h); return Err(String::from("This Linux drive can't be read any more.")) }; return Ok(Src { h, pipe: Some(id), size }); } if GetLastError() != ERROR_PIPE_BUSY { return Err(none()); } WaitNamedPipeW(n.as_ptr(), 500); } Err(none())
} }
impl Drop for Vol { fn drop(&mut self) { unsafe { CloseHandle(self.s.h); } } }

/// Linux partitions of a disk: number, start, length. Reading the table needs no rights.
unsafe fn table(disk: u32, h: HANDLE) -> Vec<(u32, u64, u64)> {
    if TEST { let f = env("FEATHER_LINUX"); return if f.is_empty() || disk != 9 { vec![] } else { File::open(&f).map_or(vec![], |f| vec![(1, 0, f.size())]) }; }
    let mut b = vec![0u64; 8192]; let mut n = 0; if DeviceIoControl(h, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, null(), 0, b.as_mut_ptr() as _, 65536, &mut n, null_mut()) == 0 { return vec![]; }
    let d = &*(b.as_ptr() as *const DRIVE_LAYOUT_INFORMATION_EX); let all = core::slice::from_raw_parts(d.PartitionEntry.as_ptr(), (d.PartitionCount as usize).min(400)); all.iter().filter(|p| p.PartitionNumber > 0 && p.PartitionLength > 0 && match p.PartitionStyle {
        PARTITION_STYLE_MBR => p.Anonymous.Mbr.PartitionType == 0x83,
        // Linux files, root (x64, ARM64), home, server data.
        PARTITION_STYLE_GPT => matches!(p.Anonymous.Gpt.PartitionType.data1, 0x0FC63DAF | 0x4F68BCE3 | 0xB921B045 | 0x933AC7E1 | 0x3B8F8425), _ => false }).map(|p| (p.PartitionNumber, p.StartingOffset as u64, p.PartitionLength as u64)).collect()
}
unsafe fn disk(n: u32, rights: u32) -> HANDLE { CreateFileW(uz(&format!("\\\\.\\PhysicalDrive{}", n)).as_ptr(), rights, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) }
/// The Linux partitions of this PC, with their size.
pub fn drives() -> Vec<(W, u64)> { let mut v = vec![]; for d in 0..16 { unsafe { if TEST { if d == 9 { for (n, _, l) in table(d, null_mut()) { v.push((u(&format!("\\\\.\\Linux {}-{}", d, n)), l)); } } continue; } let h = disk(d, 0); if h == INVALID_HANDLE_VALUE { continue; } for (n, _, l) in table(d, h) { v.push((u(&format!("\\\\.\\Linux {}-{}", d, n)), l)); } CloseHandle(h); } } v }

// ---------------------------------------------------------------- the process with the rights
/// `--linux`: started as administrator. Ends when no file manager is open any more.
pub unsafe fn serve() {
    // Programs of whoever is signed in may connect, but only Feather itself is answered.
    let m = windows_sys::Win32::System::LibraryLoader::LoadLibraryExW(uz("advapi32.dll").as_ptr(), null_mut(), 0x800); let Some(f) = windows_sys::Win32::System::LibraryLoader::GetProcAddress(m, b"ConvertStringSecurityDescriptorToSecurityDescriptorW\0".as_ptr()) else { return }; let f: unsafe extern "system" fn(*const u16, u32, *mut P, *mut u32) -> i32 = core::mem::transmute(f);
    let mut sd: P = null_mut(); if f(uz("D:(A;;GRGW;;;IU)(A;;GA;;;BA)(A;;GA;;;SY)S:(ML;;NW;;;ME)").as_ptr(), 1, &mut sd, null_mut()) == 0 { return; } let sa = windows_sys::Win32::Security::SECURITY_ATTRIBUTES { nLength: 24, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    spawn(|| unsafe { loop { Sleep(3000); if FindWindowW(uz("FeatherMain").as_ptr(), null()).is_null() { ExitProcess(0); } } }); let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        let h = CreateNamedPipeW(uz(PIPE).as_ptr(), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 1 << 16, 1 << 12, 0, &sa); if h == INVALID_HANDLE_VALUE { if first != 0 { return; } Sleep(200); continue; } first = 0;
        if ConnectNamedPipe(h, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED { CloseHandle(h); continue; } let at = h as usize; if !spawn(move || unsafe { answer(at as HANDLE); CloseHandle(at as HANDLE); }) { CloseHandle(h); }
    }
}
unsafe fn answer(h: HANDLE) {
    let mut pid = 0; if GetNamedPipeClientProcessId(h, &mut pid) == 0 || !eqi(&crate::bar::exe_by(pid), &exe()) { return; }
    let mut open: Option<((u32, u32), File, u64, u64)> = None; let mut q = [0u8; 20]; let mut b = vec![];
    while all_in(h, &mut q) {
        let id = (le(&q, 0, 4) as u32, le(&q, 4, 4) as u32); let (at, n) = (le(&q, 8, 8), le(&q, 16, 4)); let no = [255u8; 8];
        if open.as_ref().is_none_or(|o| o.0 != id) { open = None; let d = if TEST { File::open(&env("FEATHER_LINUX")).map(|f| { let h = f.0; core::mem::forget(f); h }).unwrap_or(INVALID_HANDLE_VALUE) } else { disk(id.0, GENERIC_READ) }; if d != INVALID_HANDLE_VALUE { let f = File(d); if let Some(t) = table(id.0, d).into_iter().find(|t| t.0 == id.1) { open = Some((id, f, t.1, t.2)); } } }
        let Some((_, f, start, len)) = &open else { all_out(h, &no); return }; if n == 0 { if !all_out(h, &len.to_le_bytes()) { return; } continue; }
        if n > 1 << 20 || at.checked_add(n).is_none_or(|e| e > *len) { all_out(h, &no); return; }
        // A disk is only read in whole sectors.
        let a = at & !4095; let e = ((at + n + 4095) & !4095).min(*len); b.resize((e - a) as usize, 0); if at_once(f.0, start + a, &mut b).is_err() { all_out(h, &no); return; } if !all_out(h, &n.to_le_bytes()) || !all_out(h, &b[(at - a) as usize..(at - a + n) as usize]) { return; }
    }
}
/// Starts that process if it does not run yet, which makes Windows ask.
pub unsafe fn ready(p: &[u16]) -> Result<(), W> {
    use core::sync::atomic::{AtomicU64, Ordering::Relaxed}; static T0: AtomicU64 = AtomicU64::new(0); let now = windows_sys::Win32::System::SystemInformation::GetTickCount64(); let _ = T0.compare_exchange(0, now, Relaxed, Relaxed); if part_of(p).is_none() { return Ok(()); }
    static mut ONE: SRWLOCK = SRWLOCK_INIT; struct Free; impl Drop for Free { fn drop(&mut self) { unsafe { ReleaseSRWLockExclusive(&raw mut ONE); } } } AcquireSRWLockExclusive(&raw mut ONE); let _free = Free;
    let n = uz(PIPE); let there = || WaitNamedPipeW(n.as_ptr(), 1) != 0 || GetLastError() != ERROR_FILE_NOT_FOUND; if there() { return Ok(()); }
    // Not by itself, for a tab that was open the last time.
    if now - T0.load(Relaxed) < 1500 { return Err(u("Press F5 to open this Linux drive. Windows will ask for an administrator.")); }
    if TEST { crate::shell::me("--linux"); } else if windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), uz("runas").as_ptr(), z(&exe()).as_ptr(), uz("--linux").as_ptr(), null(), SW_HIDE) as isize <= 32 { return Err(u("Windows lets only an administrator read a Linux drive. Press F5 to try again.")); }
    for _ in 0..100 { if there() { return Ok(()); } Sleep(50); } Err(u("The Linux drive could not be opened. Press F5 to try again."))
}

// ---------------------------------------------------------------- the file system
/// Where the Linux drives begin in `s`, and how long they are: the whole of it, or its partitions.
fn parts(s: &Src) -> R<Vec<(u64, u64)>> {
    let is = |at: u64| s.size > at + 2048 && s.get(at + 1080, 2).is_ok_and(|b| b == [0x53, 0xEF]); if is(0) { return Ok(vec![(0, s.size)]); } let m = s.get(0, 512)?; let mut v: Vec<(u64, u64)> = vec![]; if m[510..] != [0x55, 0xAA] { return Ok(v); }
    for sec in [512u64, 4096] {
        let mut add = |at: u64, n: u64| if let (Some(at), Some(n)) = (at.checked_mul(sec), n.checked_mul(sec)) { if at > 0 && at < s.size && is(at) { v.push((at, n.min(s.size - at))); } };
        if let Ok(g) = s.get(sec, 512) { if g.starts_with(b"EFI PART") { let (at, n, z) = (le(&g, 72, 8), le(&g, 80, 4).min(256), le(&g, 84, 4)); if (128..=4096).contains(&z) { if let Some(t) = at.checked_mul(sec).and_then(|at| s.get(at, (n * z) as usize).ok()) { for e in t.chunks_exact(z as usize) { if e[..16] != [0; 16] { let a = le(e, 32, 8); add(a, le(e, 40, 8).saturating_add(1).saturating_sub(a)); } } } } return Ok(v); } }
        for i in 0..4 { let e = &m[446 + i * 16..462 + i * 16]; let (at, n) = (le(e, 8, 4), le(e, 12, 4)); if matches!(e[4], 5 | 0x0F | 0x85) { let mut next = at; for _ in 0..64 { let Ok(l) = s.get(next * sec, 512) else { break }; if l[510..] != [0x55, 0xAA] { break; } let (a, b) = (&l[446..462], &l[462..478]); if a[4] != 0 { add(next + le(a, 8, 4), le(a, 12, 4)); } if b[4] == 0 { break; } next = at + le(b, 8, 4); } } else if e[4] != 0 && e[4] != 0xEE { add(at, n); } } if !v.is_empty() { break; }
    } Ok(v)
}
struct Vol { s: Src, at: u64, size: u64, bs: u64, first: u64, bpg: u64, ipg: u64, inodes: u64, isize: u64, dsize: u64, incompat: u64, compat: u64, ro: u64, meta_bg: u64, backup: [u64; 2], blocks: u64, log: BTreeMap<u64, (u64, u32, bool)>, kept: BTreeMap<u64, Vec<u8>> }
#[derive(Clone)] struct Node { id: u64, mode: u64, size: u64, time: u64, flags: u64, raw: Vec<u8> }
impl Node { fn dir(&self) -> bool { self.mode & 0xF000 == 0x4000 } fn file(&self) -> bool { self.mode & 0xF000 == 0x8000 } fn link(&self) -> bool { self.mode & 0xF000 == 0xA000 } }
/// Blocks that follow each other: the first in the file, how many, and where they are (0: never written, so zeros).
type Run = (u64, u64, u64);
/// A name as Windows can have it.
fn win(n: &[u16]) -> W { let mut w = safe(n).and_then(|v| v.into_iter().next()).unwrap_or_else(|| vec![95]); if reserved(&w) { w.insert(0, 95); } w }
fn reserved(n: &[u16]) -> bool { let s = low(n.split(|&c| c == 46).next().unwrap_or(&[])); let s = String::from_utf16_lossy(&s); matches!(s.as_str(), "con" | "prn" | "aux" | "nul") || s.len() == 4 && (s.starts_with("com") || s.starts_with("lpt")) && matches!(s.as_bytes()[3], b'1'..=b'9') }
impl Vol {
    fn open(s: Src, at: u64, size: u64) -> R<Vol> {
        let stop = |s: Src, e: &str| { unsafe { CloseHandle(s.h); } Err(String::from(e)) }; let b = match s.get(at + 1024, 1024) { Ok(b) => b, Err(e) => return stop(s, &e) };
        if le(&b, 56, 2) != 0xEF53 { let m = s.get(at, 1024).unwrap_or_default(); let x = s.get(at + 65536 + 64, 8).unwrap_or_default(); return stop(s, if m.starts_with(b"LUKS") { "This Linux drive is encrypted (LUKS)." } else if m.get(512..520) == Some(b"LABELONE") { "This drive is managed by LVM, which Feather can't read." } else if m.starts_with(b"XFSB") { "This is an XFS drive. Feather reads ext2, ext3 and ext4." } else if x == b"_BHRfS_M" { "This is a Btrfs drive. Feather reads ext2, ext3 and ext4." } else { "There is no ext2, ext3 or ext4 drive here." }); }
        let (log, inc) = (le(&b, 24, 4), le(&b, 96, 4)); let old = le(&b, 76, 4) == 0; let isize = if old { 128 } else { le(&b, 88, 2) }; let inc = if old { 0 } else { inc }; let wide = inc & 0x80 != 0; let bs = 1024u64 << log.min(20);
        // Known: names with types, journal to replay, groups elsewhere, extents, 64 bit, in use elsewhere, flexible groups, large values, seeds, large folders, small files inside, encryption, letters without case.
        const KNOWN: u64 = 0x2 | 0x4 | 0x10 | 0x40 | 0x80 | 0x100 | 0x200 | 0x400 | 0x2000 | 0x4000 | 0x8000 | 0x10000 | 0x20000;
        let mut v = Vol { at, size, bs, first: le(&b, 20, 4), bpg: le(&b, 32, 4), ipg: le(&b, 40, 4), inodes: le(&b, 0, 4), isize, dsize: if wide { le(&b, 254, 2) } else { 32 }, incompat: inc, compat: le(&b, 92, 4), ro: if old { 0 } else { le(&b, 100, 4) }, meta_bg: le(&b, 260, 4), backup: [le(&b, 0x24C, 4), le(&b, 0x250, 4)], blocks: le(&b, 4, 4) | if wide { le(&b, 0x150, 4) << 32 } else { 0 }, log: BTreeMap::new(), kept: BTreeMap::new(), s };
        if inc & !KNOWN != 0 { return Err(String::from("This Linux drive uses something newer that Feather can't read.")); }
        if log > 6 || v.bpg == 0 || v.ipg == 0 || !(128..=bs).contains(&isize) || !isize.is_power_of_two() || !(32..=1024).contains(&v.dsize) || v.blocks == 0 || v.bpg > bs * 8 { return Err(cut_short()); }
        // Linux notes changes first and then carries them out. What was noted when the drive was pulled out counts as done.
        if inc & 4 != 0 { let j = le(&b, 224, 4); if j != 0 { v.replay(j)?; v.kept.clear(); } } Ok(v)
    }
    fn raw(&self, block: u64, b: &mut [u8]) -> R<()> { let p = block.checked_mul(self.bs).filter(|p| p + b.len() as u64 <= self.size).ok_or_else(cut_short)?; self.s.read(self.at + p, b) }
    /// Blocks as they would be after the journal was carried out.
    fn read(&self, block: u64, b: &mut [u8]) -> R<()> {
        self.raw(block, b)?; if self.log.is_empty() { return Ok(()); } let n = (b.len() as u64).div_ceil(self.bs);
        for (&k, &(from, _, esc)) in self.log.range(block..block + n) { let a = ((k - block) * self.bs) as usize; let e = (a + self.bs as usize).min(b.len()); let mut t = vec![0; self.bs as usize]; self.raw(from, &mut t)?; if esc { t[..4].copy_from_slice(&[0xC0, 0x3B, 0x39, 0x98]); } b[a..e].copy_from_slice(&t[..e - a]); } Ok(())
    }
    fn block(&mut self, n: u64) -> R<Vec<u8>> { if let Some(b) = self.kept.get(&n) { return Ok(b.clone()); } let mut b = vec![0; self.bs as usize]; self.read(n, &mut b)?; if self.kept.len() * self.bs as usize > 2 << 20 { self.kept.clear(); } self.kept.insert(n, b.clone()); Ok(b) }
    fn replay(&mut self, ino: u64) -> R<()> {
        let j = self.node(ino)?; let runs = self.runs(&j)?; let place = |l: u64| runs.iter().find(|r| l >= r.0 && l < r.0 + r.1 && r.2 != 0).map(|r| r.2 + l - r.0); let Some(p) = place(0) else { return Ok(()) }; let s = self.block(p)?; if be(&s, 0, 4) != 0xC03B_3998 || be(&s, 12, 4) != self.bs { return Ok(()); }
        let (most, first, start) = (be(&s, 16, 4), be(&s, 20, 4), be(&s, 28, 4)); let mut seq = be(&s, 24, 4) as u32; let inc = if be(&s, 4, 4) == 4 { be(&s, 40, 4) } else { 0 }; let (wide, v2, v3) = (inc & 2 != 0, inc & 8 != 0, inc & 16 != 0); if start == 0 || first == 0 || most <= first { return Ok(()); }
        let tag = if v3 { 16 } else { 8 + if wide { 4 } else { 0 } + if v2 { 2 } else { 0 } }; let tail = if v2 || v3 { 4 } else { 0 }; let next = |l: u64| if l + 1 >= most { first } else { l + 1 }; let (mut l, mut seen) = (start, 0);
        let mut new: Vec<(u64, u64, bool)> = vec![]; let mut off: Vec<u64> = vec![]; let mut revoked: BTreeMap<u64, u32> = BTreeMap::new(); let mut log: Vec<(u64, u64, u32, bool)> = vec![];
        while seen <= most {
            let Some(p) = place(l) else { break }; let mut b = vec![0; self.bs as usize]; self.raw(p, &mut b)?; if be(&b, 0, 4) != 0xC03B_3998 || be(&b, 8, 4) as u32 != seq { break; } l = next(l); seen += 1;
            match be(&b, 4, 4) {
                1 => { let mut i = 12; while i + tag <= b.len() - tail { let flags = if v3 { be(&b, i + 4, 4) } else { be(&b, i + 6, 2) }; let to = be(&b, i, 4) | if wide { be(&b, i + 8, 4) << 32 } else { 0 }; let Some(p) = place(l) else { return Ok(()) }; new.push((to, p, flags & 1 != 0)); l = next(l); seen += 1; i += tag + if flags & 2 == 0 { 16 } else { 0 }; if flags & 8 != 0 || seen > most { break; } } }
                2 => { for (to, p, e) in new.drain(..) { log.push((to, p, seq, e)); } for o in off.drain(..) { revoked.insert(o, seq); } seq = seq.wrapping_add(1); }
                5 => { let end = (be(&b, 12, 4) as usize).min(b.len()); let w = if wide { 8 } else { 4 }; let mut i = 16; while i + w <= end { off.push(be(&b, i, w)); i += w; } }
                _ => break,
            }
        }
        for (to, p, q, e) in log { if revoked.get(&to).is_none_or(|&r| q.wrapping_sub(r) as i32 > 0) { self.log.insert(to, (p, q, e)); } else { self.log.remove(&to); } } Ok(())
    }
    /// Whether a group has a copy of the main block at its beginning.
    fn copy(&self, g: u64) -> bool { if g == 0 { return true; } if self.compat & 0x200 != 0 { return self.backup.contains(&g); } if self.ro & 1 == 0 || g == 1 { return true; } [3, 5, 7].iter().any(|&p| { let mut x = p; while x < g { x *= p; } x == g }) }
    fn node(&mut self, n: u64) -> R<Node> {
        if n == 0 || n > self.inodes { return Err(cut_short()); } let (g, i) = ((n - 1) / self.ipg, (n - 1) % self.ipg); let per = self.bs / self.dsize; let m = g / per;
        let at = if self.incompat & 0x10 == 0 || m < self.meta_bg { self.first + 1 + m } else { let f = m * per; self.first + f * self.bpg + self.copy(f) as u64 }; let d = self.block(at)?; let o = ((g % per) * self.dsize) as usize; let t = le(&d, o + 8, 4) | if self.dsize >= 64 { le(&d, o + 0x28, 4) << 32 } else { 0 };
        let p = i * self.isize; let b = self.block(t + p / self.bs)?; let o = (p % self.bs) as usize; let r = b.get(o..o + self.isize as usize).ok_or_else(cut_short)?.to_vec(); let extra = if r.len() > 128 { le(&r, 128, 2) as usize } else { 0 };
        // Seconds since 1970; two more bits follow for dates after 2038.
        let x = if extra >= 12 { le(&r, 136, 4) } else { 0 }; let secs = le(&r, 16, 4) as u32 as i32 as i64 + ((x & 3) << 32) as i64; let time = (secs * 10_000_000 + (x >> 2).min(999_999_999) as i64 / 100 + 116_444_736_000_000_000).max(0) as u64;
        Ok(Node { id: n, mode: le(&r, 0, 2), size: le(&r, 4, 4) | le(&r, 108, 4) << 32, time: if secs == 0 { 0 } else { time }, flags: le(&r, 32, 4), raw: r })
    }
    fn runs(&mut self, n: &Node) -> R<Vec<Run>> {
        let mut v: Vec<Run> = vec![]; let i = n.raw[40..100].to_vec(); if n.flags & 0x80000 != 0 { let mut left = 1 << 20; self.extents(&i, 6, &mut v, &mut left)?; v.sort_unstable(); return Ok(v); }
        // The older way: a list of blocks, lists of lists, and lists of those.
        let want = n.size.div_ceil(self.bs); let mut at = 0; for k in 0..15 { if at >= want { break; } let p = le(&i, k * 4, 4); self.lists(p, k.saturating_sub(11) as u32, &mut at, want, &mut v)?; } Ok(v)
    }
    fn lists(&mut self, p: u64, deep: u32, at: &mut u64, want: u64, v: &mut Vec<Run>) -> R<()> {
        if deep == 0 { if p != 0 { match v.last_mut() { Some(r) if r.0 + r.1 == *at && r.2 + r.1 == p => r.1 += 1, _ => v.push((*at, 1, p)) } } *at += 1; return Ok(()); }
        let per = self.bs / 4; if p == 0 { *at = at.saturating_add(per.pow(deep)); return Ok(()); } let b = self.block(p)?; for k in 0..per as usize { if *at >= want { break; } self.lists(le(&b, k * 4, 4), deep - 1, at, want, v)?; } Ok(())
    }
    fn extents(&mut self, b: &[u8], deep: u64, v: &mut Vec<Run>, left: &mut u32) -> R<()> {
        let (n, d) = (le(b, 2, 2) as usize, le(b, 6, 2)); if le(b, 0, 2) != 0xF30A || 12 + n * 12 > b.len() || d >= deep { return Err(cut_short()); }
        for e in b[12..12 + n * 12].chunks_exact(12) { *left = left.checked_sub(1).ok_or_else(cut_short)?; if d == 0 { let l = le(e, 4, 2); let p = le(e, 8, 4) | le(e, 6, 2) << 32; v.push(if l > 32768 { (le(e, 0, 4), l - 32768, 0) } else { (le(e, 0, 4), l, p) }); } else { let b = self.block(le(e, 4, 4) | le(e, 8, 2) << 32)?; self.extents(&b, d, v, left)?; } } Ok(())
    }
    /// What is kept inside the inode itself: 60 bytes, and the rest behind it.
    fn within(&self, n: &Node) -> (Vec<u8>, Vec<u8>) {
        let a = n.raw[40..100].to_vec(); let r = &n.raw; if r.len() <= 128 { return (a, vec![]); } let s = 128 + le(r, 128, 2) as usize; if le(r, s, 4) != 0xEA02_0000 { return (a, vec![]); } let s = s + 4; let mut i = s;
        while i + 16 <= r.len() && le(r, i, 4) != 0 { let l = r[i] as usize; if r[i + 1] == 7 && r.get(i + 16..i + 16 + l) == Some(b"data") { let (o, z) = (s + le(r, i + 2, 2) as usize, le(r, i + 8, 4) as usize); return (a, r.get(o..o.saturating_add(z)).unwrap_or(&[]).to_vec()); } i += (16 + l + 3) & !3; } (a, vec![])
    }
    /// Gives the contents piece by piece: its place in the file, and the bytes. Parts that were never written are left out.
    fn each(&mut self, n: &Node, f: &mut dyn FnMut(u64, &[u8]) -> R<()>) -> R<()> {
        if n.flags & 0x1000_0000 != 0 { let (mut a, b) = self.within(n); a.extend(b); a.truncate(n.size as usize); return f(0, &a); }
        let most = ((1 << 20) / self.bs).max(1); let mut b = vec![]; for (l, c, p) in self.runs(n)? { if p == 0 { continue; } let mut k = 0; while k < c { let at = (l + k) * self.bs; if at >= n.size { break; } let c = (c - k).min(most); b.resize((c * self.bs).min(n.size - at) as usize, 0); self.read(p + k, &mut b)?; f(at, &b)?; k += c; } } Ok(())
    }
    fn whole(&mut self, n: &Node, most: u64) -> R<Vec<u8>> { if n.size > most { return Err(cut_short()); } let mut o = vec![0; n.size as usize]; self.each(n, &mut |at, b| { o[at as usize..at as usize + b.len()].copy_from_slice(b); Ok(()) })?; Ok(o) }
    /// The names in a folder as Windows can show them, all different, with the number of what they stand for.
    fn names(&mut self, n: &Node) -> R<Vec<(W, u64)>> {
        if n.flags & 0x800 != 0 { return Err(String::from("This folder is encrypted.")); } let bs = self.bs as usize; let mut out: Vec<(W, u64)> = vec![]; let mut used: BTreeSet<W> = BTreeSet::new(); let plain = n.flags & 0x1000_0000 == 0;
        let b: Vec<Vec<u8>> = if plain { self.whole(n, 1 << 30)?.chunks(bs).map(|c| c.to_vec()).collect() } else { let (a, b) = self.within(n); vec![a[4..].to_vec(), b] };
        for b in b { let mut i = 0; while i + 8 <= b.len() {
            let (ino, mut l, k) = (le(&b, i, 4), le(&b, i + 4, 2) as usize, b[i + 6] as usize); if bs == 65536 && (l == 65535 || l == 0) { l = 65536; } if l < 8 || l % 4 != 0 { break; } let t = b.get(i + 8..i + 8 + k); i += l; let Some(t) = t else { break }; if ino == 0 || k == 0 || t == b"." || t == b".." { continue; }
            let mut w = win(&utf8(t));
            // Linux keeps "A" and "a" apart.
            if !used.insert(low(&w)) { let e = ext(&w).to_vec(); let s = w[..w.len() - if e.is_empty() { 0 } else { e.len() + 1 }].to_vec(); let mut k = 2; loop { let t = cat(&[&s, &u(&format!(" ({})", k)), if e.is_empty() { &[] } else { &[46] }, &e]); if used.insert(low(&t)) { w = t; break; } k += 1; } } out.push((w, ino));
        } } Ok(out)
    }
    /// The folders from the root down to `d`, itself included.
    fn chain(&mut self, d: &Node) -> R<Vec<u64>> {
        let mut v = vec![d.id]; let mut at = d.clone(); while at.id != 2 { if v.len() > 1000 { return Err(cut_short()); } let up = if at.flags & 0x1000_0000 != 0 { le(&self.within(&at).0, 0, 4) } else { let p = self.runs(&at)?.first().filter(|r| r.0 == 0 && r.2 != 0).map(|r| r.2).ok_or_else(cut_short)?; le(&self.block(p)?, 12, 4) }; v.push(up); at = self.node(up)?; } v.reverse(); Ok(v)
    }
    /// What a link in the folder `d` leads to, if that is on this drive.
    fn follow(&mut self, n: Node, d: &Node) -> R<Node> { let mut left = 40; self.lead(n, d, &mut left) }
    fn lead(&mut self, n: Node, d: &Node, left: &mut u32) -> R<Node> {
        if !n.link() { return Ok(n); } *left = left.checked_sub(1).ok_or_else(|| String::from("Links that lead to each other."))?; let nowhere = || String::from("A link leads to nowhere on this drive."); if n.size > 4096 { return Err(cut_short()); }
        let t = if n.size < 60 && n.flags & 0x1008_0000 == 0 { n.raw[40..40 + n.size as usize].to_vec() } else { self.whole(&n, 4096)? }; let t = utf8(&t); let mut at = if t.first() == Some(&47) { self.node(2)? } else { d.clone() };
        for s in t.split(|&c| c == 47).filter(|s| !s.is_empty() && *s != [46]) { if !at.dir() { return Err(nowhere()); } if s == [46, 46] { let v = self.chain(&at)?; at = self.node(v[v.len().saturating_sub(2)])?; continue; } let v = self.names(&at)?; let w = win(s); let i = v.iter().find(|x| x.0 == w).or_else(|| v.iter().find(|x| eqi(&x.0, &w))).map(|x| x.1).ok_or_else(nowhere)?; let m = self.node(i)?; at = self.lead(m, &at, left)?; } Ok(at)
    }
    /// A path as shown by Feather: what is there, the folder it is in, and how the names are written on the drive.
    fn find(&mut self, p: &[W]) -> R<(Node, Node, Vec<W>)> { let mut n = self.node(2)?; let mut d = n.clone(); let mut real = vec![]; for s in p { n = self.follow(n, &d)?; if !n.dir() { return Err(String::from("This folder is not on the drive.")); } d = n; let x = self.names(&d)?.into_iter().find(|x| eqi(&x.0, s)).ok_or_else(|| String::from("It is not on the drive any more."))?; n = self.node(x.1)?; real.push(x.0); } Ok((n, d, real)) }
}
/// Opens the drive a path leads into: the drive, and the rest of the path. A file with several partitions shows them as folders; then the drive may be missing.
fn enter(p: &[u16], path: &[W]) -> R<(Vec<(u64, u64)>, Option<Vol>, usize)> {
    let s = source(p)?; if s.pipe.is_some() { let n = s.size; return Ok((vec![], Some(Vol::open(s, 0, n)?), 0)); } let v = match parts(&s) { Ok(v) => v, Err(e) => { unsafe { CloseHandle(s.h); } return Err(e); } };
    if v.len() < 2 { let (a, n) = v.first().copied().unwrap_or((0, s.size)); return Ok((vec![], Some(Vol::open(s, a, n)?), 0)); }
    let k = path.first().and_then(|n| (0..v.len()).find(|&i| is(n, &format!("partition {}", i + 1)))); match k { Some(k) => { let (a, n) = v[k]; Ok((v, Some(Vol::open(s, a, n)?), 1)) } None => { unsafe { CloseHandle(s.h); } if path.is_empty() { Ok((v, None, 0)) } else { Err(String::from("This partition is not in the file.")) } } }
}
fn split(d: &[u16]) -> Vec<W> { d.split(|&c| c == 92).filter(|s| !s.is_empty()).map(|s| s.to_vec()).collect() }
/// Calls `f` for what is in a folder, and with `deep` for everything below it.
pub fn list(p: &[u16], dir: &[u16], deep: bool, f: &mut dyn FnMut(&[u16], u32, u64, u64) -> bool) -> R<()> {
    let path = split(dir); let (parts, v, skip) = enter(p, &path)?; let Some(mut v) = v else { for i in 0..parts.len() { f(&u(&format!("Partition {}", i + 1)), fs::DIR, fs::NOSIZE, 0); } return Ok(()) };
    let (n, d, _) = v.find(&path[skip..])?; let n = v.follow(n, &d)?; if !n.dir() { return Err(String::from("This is not a folder.")); } let mut seen: BTreeSet<u64> = BTreeSet::new(); let mut stack = vec![(n, Vec::<u16>::new())];
    while let Some((d, at)) = stack.pop() {
        let names = match v.names(&d) { Ok(x) => x, Err(e) if at.is_empty() => return Err(e), Err(_) => continue };
        for (name, ino) in names {
            let Ok(n) = v.node(ino) else { continue }; let full = join(&at, &name); let real = if n.link() { v.follow(n.clone(), &d).unwrap_or_else(|_| n.clone()) } else { n.clone() };
            if !f(&full, if real.dir() { fs::DIR } else { FILE_ATTRIBUTE_NORMAL }, if real.dir() { fs::NOSIZE } else if real.file() { real.size } else { 0 }, real.time) { return Ok(()); } if deep && n.dir() && seen.insert(ino) { stack.push((n, full)); }
        } if !deep { break; }
    } Ok(())
}
/// Copies what is wanted into the existing folder `out`.
pub fn extract(p: &[u16], out: &[u16], want: &Want) -> R<()> {
    let picks: Vec<Vec<W>> = if want.picks.is_empty() { vec![vec![]] } else { want.picks.iter().map(|p| split(p)).collect() }; let (mut left, mut why, mut count) = (0, String::new(), 0u64); let parts = enter(p, &[])?; let many = parts.1.is_none(); let n = parts.0.len(); drop(parts);
    let picks: Vec<Vec<W>> = if many && picks[0].is_empty() { (0..n).map(|i| vec![u(&format!("Partition {}", i + 1))]).collect() } else { picks }; let mut miss = |e: String| { left += 1; why = e; };
    for path in picks {
        let (_, v, skip) = enter(p, &path)?; let Some(mut v) = v else { continue }; let (n, d, mut real) = match v.find(&path[skip..]) { Ok(x) => x, Err(e) => { miss(e); continue; } }; if skip == 1 { real.insert(0, u(&format!("Partition {}", num(&path[0][10..])))); }
        let mut to = out.to_vec(); let keep = &real[want.skip.min(real.len())..]; for s in &keep[..keep.len().saturating_sub(1)] { to = join(&to, s); unsafe { CreateDirectoryW(lp(&to).as_ptr(), null()); } } if let Some(s) = keep.last() { to = join(&to, s); }
        let n = match v.follow(n, &d) { Ok(n) => n, Err(e) => { miss(e); continue; } }; let mut stack = vec![(n, to)]; let mut seen: BTreeSet<W> = BTreeSet::new();
        while let Some((n, to)) = stack.pop() {
            if n.dir() {
                unsafe { CreateDirectoryW(lp(&to).as_ptr(), null()); } count += 1; if !seen.insert(to.clone()) || to.len() > 30_000 { continue; } let names = match v.names(&n) { Ok(x) => x, Err(e) => { miss(e); continue; } }; 
                for (name, ino) in names { let m = match v.node(ino) { Ok(m) => m, Err(e) => { miss(e); continue; } }; let to = join(&to, &name); let m = if m.link() { match v.follow(m, &n) { Ok(m) if m.dir() => { miss(String::from("Links to folders are not copied along.")); continue; } Ok(m) => m, Err(e) => { miss(e); continue; } } } else { m }; if m.dir() { stack.push((m, to)); } else { match put(&mut v, &m, &to)? { None => count += 1, Some(e) => miss(e) } } }
            } else { match put(&mut v, &n, &to)? { None => count += 1, Some(e) => miss(e) } }
        }
    }
    if left > 0 { Err(format!("{} item(s) left out. {}", left, why)) } else if count == 0 { Err(String::from("It is not on the drive any more.")) } else { Ok(()) }
}
/// Writes one file. An error ends everything (the target is full); a text says why just this one was left out.
fn put(v: &mut Vol, n: &Node, to: &[u16]) -> R<Option<String>> {
    if !n.file() { return Ok(Some(String::from("Devices and connections are not files."))); } if n.flags & 0x800 != 0 { return Ok(Some(String::from("A file is encrypted."))); } let f = File::replace(to)?; let (h, mut pos, mut full, mut thin) = (f.0, 0u64, None, false);
    let r = v.each(n, &mut |at, b| unsafe {
        // Gaps stay gaps, so a large file with little in it stays small.
        if at != pos { if !thin && at > pos + (1 << 20) { let mut n = 0; DeviceIoControl(h, FSCTL_SET_SPARSE, null(), 0, null_mut(), 0, &mut n, null_mut()); thin = true; } SetFilePointerEx(h, at as i64, null_mut(), FILE_BEGIN); } if let Err(e) = f.write(b) { full = Some(e); return Err(String::new()); } pos = at + b.len() as u64; Ok(()) });
    unsafe { if r.is_ok() && pos != n.size { if n.size > pos + (1 << 20) && !thin { let mut k = 0; DeviceIoControl(h, FSCTL_SET_SPARSE, null(), 0, null_mut(), 0, &mut k, null_mut()); } SetFilePointerEx(h, n.size as i64, null_mut(), FILE_BEGIN); if SetEndOfFile(h) == 0 { full = Some(String::from("The target is full.")); } } if n.time > 0 { let t = FILETIME { dwLowDateTime: n.time as u32, dwHighDateTime: (n.time >> 32) as u32 }; SetFileTime(h, null(), null(), &t); } }
    drop(f); if r.is_err() || full.is_some() { unsafe { DeleteFileW(lp(to).as_ptr()); } } match (full, r) { (Some(e), _) => Err(e), (_, Err(e)) => Ok(Some(e)), _ => Ok(None) }
}
