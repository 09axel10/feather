//! ZIP writer and reader: UTF-8 names, ZIP64, streaming (about 1 MB of buffers whatever the file size).
use crate::{fs, rt::*};
use miniz_oxide::{deflate::{core::{create_comp_flags_from_zip_params, CompressorOxide}, stream::deflate}, inflate::stream::{inflate, InflateState}, DataFormat, MZError, MZFlush, MZStatus};
use windows_sys::Win32::{Foundation::*, Globalization::*, Storage::FileSystem::*, System::WindowsProgramming::*};

const BUF: usize = 256 << 10;
pub struct File(pub HANDLE);
impl Drop for File { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
type R<T> = Result<T, String>;
fn os(what: &str, p: &[u16]) -> String { let e = unsafe { GetLastError() }; format!("{} {}: {}", what, String::from_utf16_lossy(p), String::from_utf16_lossy(&crate::ui::error_text(e))) }
impl File {
    pub fn open(p: &[u16]) -> R<File> { unsafe { let h = CreateFileW(lp(p).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, null_mut()); if h == INVALID_HANDLE_VALUE { Err(os("Could not read", p)) } else { Ok(File(h)) } } }
    /// Overwrites what is there; only for a folder that was just made for this.
    pub fn replace(p: &[u16]) -> R<File> { unsafe { let h = CreateFileW(lp(p).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, null_mut()); if h == INVALID_HANDLE_VALUE { Err(os("Could not write", p)) } else { Ok(File(h)) } } }
    fn create(p: &[u16]) -> R<File> { unsafe { let h = CreateFileW(lp(p).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_NEW, FILE_ATTRIBUTE_NORMAL, null_mut()); if h == INVALID_HANDLE_VALUE { Err(os("Could not write", p)) } else { Ok(File(h)) } } }
    pub fn read(&self, b: &mut [u8]) -> R<usize> { let mut n = 0; if unsafe { ReadFile(self.0, b.as_mut_ptr(), b.len() as u32, &mut n, null_mut()) } == 0 { Err(os("Read error", &[])) } else { Ok(n as usize) } }
    fn exact(&self, at: u64, n: usize) -> R<Vec<u8>> { self.seek(at)?; let mut b = vec![0; n]; let mut k = 0; while k < n { let r = self.read(&mut b[k..])?; if r == 0 { return Err(String::from("The archive is cut short.")); } k += r; } Ok(b) }
    pub fn write(&self, b: &[u8]) -> R<()> { let mut n = 0; if unsafe { WriteFile(self.0, b.as_ptr(), b.len() as u32, &mut n, null_mut()) } == 0 || n as usize != b.len() { Err(os("Write error", &[])) } else { Ok(()) } }
    fn seek(&self, to: u64) -> R<()> { if unsafe { SetFilePointerEx(self.0, to as i64, null_mut(), FILE_BEGIN) } == 0 { Err(os("Seek error", &[])) } else { Ok(()) } }
    pub fn size(&self) -> u64 { let mut n = 0; unsafe { GetFileSizeEx(self.0, &mut n); } n as u64 }
}

const CRC: [u32; 256] = { let mut t = [0u32; 256]; let mut i = 0; while i < 256 { let mut c = i as u32; let mut k = 0; while k < 8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ c >> 1 } else { c >> 1 }; k += 1; } t[i] = c; i += 1; } t };
fn crc(mut c: u32, b: &[u8]) -> u32 { for &x in b { c = CRC[((c ^ x as u32) & 255) as usize] ^ c >> 8; } c }

fn dos(t: u64) -> u32 { unsafe { let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; let mut l = zeroed(); let (mut d, mut m) = (0u16, 0u16); FileTimeToLocalFileTime(&f, &mut l); if FileTimeToDosDateTime(&l, &mut d, &mut m) == 0 { return 0x21 << 16; } (d as u32) << 16 | m as u32 } }
/// Header fields shared by the local and central records.
fn common(flagver: u16, method: u16, time: u32, crc: u32, comp: u64, size: u64, name: usize, extra: usize) -> Vec<u8> {
    let s = |n: u64| (n.min(0xFFFF_FFFF) as u32).to_le_bytes(); let mut h = vec![];
    h.extend(flagver.to_le_bytes()); h.extend(0x800u16.to_le_bytes()); h.extend(method.to_le_bytes()); h.extend(time.to_le_bytes()); h.extend(crc.to_le_bytes()); h.extend(s(comp)); h.extend(s(size)); h.extend((name as u16).to_le_bytes()); h.extend((extra as u16).to_le_bytes()); h
}

pub fn create(out: &[u16], root: &[u16], items: &[W]) -> R<()> {
    let z = File::create(out)?; let (mut pos, mut count, mut dir) = (0u64, 0u64, vec![]);
    let (mut ib, mut ob) = (vec![0u8; BUF], vec![0u8; BUF]);
    let mut todo: Vec<(W, u32, u64)> = vec![];
    for i in items.iter().rev() { let mut d: WIN32_FILE_ATTRIBUTE_DATA = unsafe { zeroed() }; if unsafe { GetFileAttributesExW(lp(i).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _) } == 0 { return Err(os("Could not read", i)); } todo.push((i.clone(), d.dwFileAttributes, (d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64)); }
    while let Some((p, attr, time)) = todo.pop() {
        let isdir = attr & fs::DIR != 0; let rel = if p.len() > root.len() && eqi(&p[..root.len()], root) { &p[root.len()..] } else { base(&p) };
        let mut name = String::from_utf16_lossy(rel).trim_start_matches('\\').replace('\\', "/"); if isdir { name.push('/'); let mut kids = vec![]; let e = fs::each(&p, |n, a, _, t, tag| { if !fs::is_link(a, tag) { kids.push((join(&p, n), a, t)); } true }); if e != 0 { return Err(format!("Could not open the folder {}", name)); } kids.reverse(); todo.append(&mut kids); }
        if name.len() > 0xffff { return Err(format!("The path is too long: {}", name)); }
        let src = if isdir { None } else { Some(File::open(&p)?) }; let size = src.as_ref().map_or(0, |f| f.size());
        // Already compressed formats are stored as they are.
        let packed = ["jpg", "jpeg", "png", "gif", "webp", "heic", "mp3", "m4a", "aac", "ogg", "flac", "mp4", "mkv", "mov", "avi", "webm", "zip", "7z", "rar", "gz", "xz", "zst", "cab", "jar", "apk", "docx", "xlsx", "pptx"].iter().any(|e| is(ext(&p), e));
        let method = if size == 0 || packed { 0u16 } else { 8 }; let big = size >= 0xF000_0000; let ver = if big { 45 } else { 20 }; let (start, t) = (pos, dos(time));
        let head = |c: u32, comp: u64, size: u64| { let mut h = b"PK\x03\x04".to_vec(); let m = if big { u64::MAX } else { 0 }; h.extend(common(ver, method, t, c, comp | m, size | m, name.len(), if big { 20 } else { 0 })); h.extend(name.bytes()); if big { h.extend([1, 0, 16, 0]); h.extend(size.to_le_bytes()); h.extend(comp.to_le_bytes()); } h };
        let h = head(0, 0, 0); z.write(&h)?; pos += h.len() as u64; let data = pos; let (mut c, mut total) = (!0u32, 0u64);
        if let Some(f) = &src {
            let mut cx = if method == 8 { Some(Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(4, -15, 0)))) } else { None };
            loop {
                let n = f.read(&mut ib)?; c = crc(c, &ib[..n]); total += n as u64;
                match &mut cx {
                    None => { z.write(&ib[..n])?; pos += n as u64; }
                    Some(cx) => { let mut k = 0; loop { let r = deflate(cx, &ib[k..n], &mut ob, if n == 0 { MZFlush::Finish } else { MZFlush::None }); k += r.bytes_consumed; z.write(&ob[..r.bytes_written])?; pos += r.bytes_written as u64; match r.status { Ok(MZStatus::StreamEnd) => break, Ok(_) | Err(MZError::Buf) => if n != 0 && k == n && r.bytes_written < ob.len() { break; }, Err(_) => return Err(String::from("Compression failed.")) } } }
                }
                if n == 0 { break; }
            }
        }
        let comp = pos - data; if !big && total >= 0xFFFF_FFFF { return Err(format!("{} grew while it was being compressed.", name)); }
        let c = !c; z.seek(start)?; z.write(&head(c, comp, total))?; z.seek(pos)?;
        let (o64, extra) = (start >= 0xFFFF_FFFF, { let mut e = vec![]; if big { e.extend(total.to_le_bytes()); e.extend(comp.to_le_bytes()); } if start >= 0xFFFF_FFFF { e.extend(start.to_le_bytes()); } if !e.is_empty() { let mut x = vec![1, 0]; x.extend((e.len() as u16).to_le_bytes()); x.extend(e); e = x; } e });
        let m = if big { u64::MAX } else { 0 };
        dir.extend(b"PK\x01\x02"); dir.extend(45u16.to_le_bytes()); dir.extend(common(if o64 { 45 } else { ver }, method, t, c, comp | m, total | m, name.len(), extra.len())); dir.extend([0u8; 6]); dir.extend((attr & 0x37).to_le_bytes()); dir.extend((start.min(0xFFFF_FFFF) as u32).to_le_bytes()); dir.extend(name.bytes()); dir.extend(extra); count += 1;
    }
    let at = pos; for b in dir.chunks(1 << 24) { z.write(b)?; } let len = dir.len() as u64; let mut e = vec![];
    if at >= 0xFFFF_FFFF || count >= 0xFFFF || len >= 0xFFFF_FFFF {
        e.extend(b"PK\x06\x06"); e.extend(44u64.to_le_bytes()); e.extend([45, 0, 45, 0]); e.extend([0u8; 8]); for v in [count, count, len, at] { e.extend(v.to_le_bytes()); }
        e.extend(b"PK\x06\x07"); e.extend([0u8; 4]); e.extend((at + len).to_le_bytes()); e.extend(1u32.to_le_bytes());
    }
    e.extend(b"PK\x05\x06"); e.extend([0u8; 4]); for _ in 0..2 { e.extend((count.min(0xFFFF) as u16).to_le_bytes()); } e.extend((len.min(0xFFFF_FFFF) as u32).to_le_bytes()); e.extend((at.min(0xFFFF_FFFF) as u32).to_le_bytes()); e.extend([0, 0]); z.write(&e)
}

fn g16(b: &[u8], i: usize) -> usize { b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize) }
fn g32(b: &[u8], i: usize) -> u64 { b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as u64) }
fn g64(b: &[u8], i: usize) -> u64 { g32(b, i) | g32(b, i + 4) << 32 }
/// Turns an archive name into a path below the target, or None if it tries to leave it.
pub fn safe(n: &[u16]) -> Option<Vec<W>> {
    let mut o = vec![];
    for p in n.split(|&c| c == 47 || c == 92) {
        if p.is_empty() || p == [46] { continue; } if p == [46, 46] { return None; }
        let mut q: W = p.iter().map(|&c| if c < 32 || [58, 42, 63, 34, 60, 62, 124].contains(&c) { 95 } else { c }).collect(); while matches!(q.last(), Some(&32) | Some(&46)) { q.pop(); } if q.is_empty() { q.push(95); }
        o.push(q);
    } Some(o)
}
/// Returned when the archive needs a password or a newer compression method; arc.rs handles those.
pub const OTHER: &str = "other";
/// Which entries to extract. `picks`: lower-case names inside the archive, with everything below them; none means all. The first `skip` folders of
/// a name are left off.
#[derive(Default)] pub struct Want { pub skip: usize, pub picks: Vec<W> }
impl Want { pub fn take(&self, v: &mut Vec<W>) -> bool { if self.picks.is_empty() { return true; } let n = low(&v.join(&92)); let ok = self.picks.iter().any(|p| n.starts_with(p) && (n.len() == p.len() || n[p.len()] == 92)); if ok { v.drain(..self.skip.min(v.len())); } ok } }
fn bad() -> String { String::from("This is not a valid ZIP file.") }
fn central(z: &File) -> R<Vec<u8>> {
    let size = z.size(); let tail = z.exact(size.saturating_sub(66000), size.min(66000) as usize)?;
    let e = (0..tail.len().saturating_sub(21)).rev().find(|&i| tail[i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
    let (mut len, mut at) = (g32(&tail, e + 12), g32(&tail, e + 16));
    if e >= 20 && tail[e - 20..].starts_with(b"PK\x06\x07") { let r = z.exact(g64(&tail, e - 12), 56)?; len = g64(&r, 40); at = g64(&r, 48); }
    if at.checked_add(len).is_none_or(|x| x > size) || len > 1 << 30 { return Err(bad()); } z.exact(at, len as usize)
}
fn name_of(name: &[u8], flags: usize) -> W { if flags & 0x800 != 0 { utf8(name) } else { let nl = name.len(); unsafe { let mut w = vec![0u16; nl]; let n = MultiByteToWideChar(CP_OEMCP, 0, name.as_ptr(), nl as i32, w.as_mut_ptr(), nl as i32); w.truncate(n as usize); w } } }
/// Everything in the archive, with whole paths as names.
pub fn list(archive: &[u16]) -> R<fs::Listing> {
    let dir = central(&File::open(archive)?)?; let mut l = fs::Listing::default(); let mut i = 0;
    while dir.get(i..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) {
        let h = &dir[i..]; let (nl, xl) = (g16(h, 28), g16(h, 30)); let mut full = g32(h, 24); let (Some(name), Some(x)) = (h.get(46..46 + nl), h.get(46 + nl..46 + nl + xl)) else { return Err(bad()) }; i += 46 + nl + xl + g16(h, 32);
        let mut k = 0; while k + 4 <= x.len() { if g16(x, k) == 1 && full == 0xFFFF_FFFF { full = g64(x, k + 4); } k += 4 + g16(x, k + 2); }
        let n = name_of(name, g16(h, 8)); let Some(p) = safe(&n) else { continue }; if p.is_empty() { continue; } let folder = matches!(n.last(), Some(&47) | Some(&92)); let t = g32(h, 12); let (mut a, mut b): (FILETIME, FILETIME) = unsafe { zeroed() };
        unsafe { if DosDateTimeToFileTime((t >> 16) as u16, t as u16, &mut a) != 0 { LocalFileTimeToFileTime(&a, &mut b); } } l.push(&p.join(&92), if folder { fs::DIR } else { FILE_ATTRIBUTE_NORMAL }, if folder { 0 } else { full }, (b.dwHighDateTime as u64) << 32 | b.dwLowDateTime as u64);
    } Ok(l)
}
pub fn extract(archive: &[u16], out: &[u16], want: &Want) -> R<()> {
    let z = File::open(archive)?; let dir = central(&z)?; let mut i = 0;
    while dir.get(i..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) { if g16(&dir, i + 8) & 1 != 0 || !matches!(g16(&dir, i + 10), 0 | 8) { return Err(String::from(OTHER)); } i += 46 + g16(&dir, i + 28) + g16(&dir, i + 30) + g16(&dir, i + 32); }
    i = 0; let (mut ib, mut ob) = (vec![0u8; BUF], vec![0u8; BUF]); let mut skipped = 0; let mut why = String::new(); let mut made: alloc::collections::BTreeSet<W> = Default::default();
    while dir.get(i..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) {
        let h = &dir[i..]; let (flags, method, time, sum, mut comp, mut full, nl, xl, cl, mut off) = (g16(h, 8), g16(h, 10), g32(h, 12), g32(h, 16) as u32, g32(h, 20), g32(h, 24), g16(h, 28), g16(h, 30), g16(h, 32), g32(h, 42));
        let (Some(name), Some(x)) = (h.get(46..46 + nl), h.get(46 + nl..46 + nl + xl)) else { return Err(bad()) }; i += 46 + nl + xl + cl;
        let mut k = 0; while k + 4 <= x.len() { let l = g16(x, k + 2); if g16(x, k) == 1 { let mut q = k + 4; for v in [&mut full, &mut comp, &mut off] { if *v == 0xFFFF_FFFF { *v = g64(x, q); q += 8; } } } k += 4 + l; }
        let wide = name_of(name, flags);
        let Some(mut parts) = safe(&wide) else { skipped += 1; why = String::from("An entry pointed outside the folder and was skipped."); continue }; if !want.take(&mut parts) || parts.is_empty() { continue; }
        let folder = wide.last() == Some(&47) || wide.last() == Some(&92); let dirs = if folder { &parts[..] } else { &parts[..parts.len() - 1] }; let mut p = out.to_vec();
        for d in dirs { p = join(&p, d); if made.insert(p.clone()) { unsafe { CreateDirectoryW(lp(&p).as_ptr(), null()); } } } if folder { continue; }
        p = join(&p, parts.last().unwrap());
        let lh = z.exact(off, 30)?; if !lh.starts_with(b"PK\x03\x04") { return Err(bad()); } z.seek(off + 30 + g16(&lh, 26) as u64 + g16(&lh, 28) as u64)?;
        let f = File::create(&p)?; let mut st = if method == 8 { Some(InflateState::new_boxed(DataFormat::Raw)) } else { None }; let (mut left, mut c, mut total, mut ok) = (comp, !0u32, 0u64, true);
        'file: while left > 0 {
            let n = z.read(&mut ib[..left.min(BUF as u64) as usize])?; if n == 0 { ok = false; break; } left -= n as u64;
            match &mut st {
                None => { c = crc(c, &ib[..n]); f.write(&ib[..n])?; total += n as u64; }
                Some(s) => { let mut k = 0; loop { let r = inflate(s, &ib[k..n], &mut ob, MZFlush::None); k += r.bytes_consumed; c = crc(c, &ob[..r.bytes_written]); f.write(&ob[..r.bytes_written])?; total += r.bytes_written as u64; match r.status { Ok(MZStatus::StreamEnd) => break 'file, Ok(_) | Err(MZError::Buf) => if k == n && r.bytes_written < ob.len() { break; }, Err(_) => { ok = false; break 'file; } } if total > full { ok = false; break 'file; } } }
            }
        }
        if ok && !c == sum && total == full { unsafe { let (mut l, mut t): (FILETIME, FILETIME) = zeroed(); if DosDateTimeToFileTime((time >> 16) as u16, time as u16, &mut l) != 0 { LocalFileTimeToFileTime(&l, &mut t); SetFileTime(f.0, null(), null(), &t); } } }
        else { drop(f); unsafe { DeleteFileW(lp(&p).as_ptr()); } skipped += 1; why = format!("{} is damaged.", String::from_utf16_lossy(&wide)); }
    }
    if skipped > 0 { Err(format!("{} item(s) left out. {}", skipped, why)) } else { Ok(()) }
}
