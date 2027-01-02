//! ZIP writer and reader: UTF-8 names, ZIP64, streaming (about 1 MB of buffers whatever the file size).
use crate::{fs, rt::*};
use windows_sys::Win32::Security::Cryptography::*;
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
fn common(flagver: u16, flags: u16, method: u16, time: u32, crc: u32, comp: u64, size: u64, name: usize, extra: usize) -> Vec<u8> {
    let s = |n: u64| (n.min(0xFFFF_FFFF) as u32).to_le_bytes(); let mut h = vec![];
    h.extend(flagver.to_le_bytes()); h.extend((0x800 | flags).to_le_bytes()); h.extend(method.to_le_bytes()); h.extend(time.to_le_bytes()); h.extend(crc.to_le_bytes()); h.extend(s(comp)); h.extend(s(size)); h.extend((name as u16).to_le_bytes()); h.extend((extra as u16).to_le_bytes()); h
}

/// Files and folders on their way into an archive: path, name in the archive, attributes, time. `pre` goes in front of the names.
struct Walk { todo: Vec<(W, u32, u64)>, root: W, pre: String, own: Option<(String, u64)> }
impl Walk {
    fn new(root: &[u16], items: &[W], pre: &str) -> R<Walk> {
        let mut todo: Vec<(W, u32, u64)> = vec![];
        for i in items.iter().rev() { let mut d: WIN32_FILE_ATTRIBUTE_DATA = unsafe { zeroed() }; if unsafe { GetFileAttributesExW(lp(i).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _) } == 0 { return Err(os("Could not read", i)); } todo.push((i.clone(), d.dwFileAttributes, (d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64)); }
        Ok(Walk { todo, root: root.to_vec(), pre: pre.into(), own: None })
    }
    fn next(&mut self) -> R<Option<(W, String, u32, u64)>> {
        if let Some((n, t)) = self.own.take() { return Ok(Some((vec![], n, fs::DIR, t))); } let Some((p, attr, time)) = self.todo.pop() else { return Ok(None) }; let root = &self.root;
        let rel = if p.len() > root.len() && eqi(&p[..root.len()], root) { &p[root.len()..] } else { base(&p) }; let mut name = self.pre.clone() + &String::from_utf16_lossy(rel).trim_start_matches('\\').replace('\\', "/");
        if attr & fs::DIR != 0 { name.push('/'); let mut kids = vec![]; let e = fs::each(&p, |n, a, _, t, tag| { if !fs::is_link(a, tag) { kids.push((join(&p, n), a, t)); } true }); if e != 0 { return Err(format!("Could not open the folder {}", name)); } kids.reverse(); self.todo.append(&mut kids); }
        if name.len() > 0xffff { return Err(format!("The path is too long: {}", name)); } Ok(Some((p, name, attr, time)))
    }
}
/// An archive being written; `dir` is the list that goes at its end.
struct Out { z: File, pos: u64, count: u64, dir: Vec<u8>, key: Option<W> }
pub fn create(out: &[u16], root: &[u16], items: &[W]) -> R<()> { seal(out, root, items, None) }
/// The same, with a password if there is one: what is in the files is encrypted (AES-256, as WinZip does it, which 7-Zip and WinRAR read); their names are not.
pub fn seal(out: &[u16], root: &[u16], items: &[W], key: Option<&[u16]>) -> R<()> { let mut o = Out { z: File::create(out)?, pos: 0, count: 0, dir: vec![], key: key.map(|k| k.to_vec()) }; o.add(&mut Walk::new(root, items, "")?)?; o.finish(&[]) }
/// What encrypts one file: the key for the data, and the sum that shows whether anyone has changed it.
struct Lock { aes: BCRYPT_KEY_HANDLE, mac: BCRYPT_HASH_HANDLE, n: u64, left: Vec<u8> }
impl Drop for Lock { fn drop(&mut self) { unsafe { if !self.aes.is_null() { BCryptDestroyKey(self.aes); } if !self.mac.is_null() { BCryptDestroyHash(self.mac); } } } }
impl Lock {
    /// The lock, and the 18 bytes in front of the data: salt, and two that tell a wrong password.
    fn new(word: &[u16]) -> Option<(Lock, Vec<u8>)> { unsafe {
        let salt = crate::extra::random::<16>()?; let word = String::from_utf16_lossy(word); let mut k = [0u8; 66]; if BCryptDeriveKeyPBKDF2(0xA1 as _, word.as_ptr(), word.len() as u32, salt.as_ptr(), 16, 1000, k.as_mut_ptr(), 66, 0) < 0 { return None; }
        let mut l = Lock { aes: null_mut(), mac: null_mut(), n: 0, left: vec![] }; if BCryptGenerateSymmetricKey(0x1B1 as _, &mut l.aes, null_mut(), 0, k.as_ptr(), 32, 0) < 0 || BCryptCreateHash(0xA1 as _, &mut l.mac, null_mut(), 0, k[32..].as_ptr(), 32, 0) < 0 { return None; } let mut h = salt.to_vec(); h.extend(&k[64..]); Some((l, h))
    } }
    fn run(&mut self, b: &mut [u8]) -> bool { unsafe {
        let mut at = 0; while at < b.len() {
            if self.left.is_empty() { let n = (b.len() - at).div_ceil(16).min(4096); let mut c = vec![0u8; n * 16]; for q in c.chunks_exact_mut(16) { self.n += 1; q[..8].copy_from_slice(&self.n.to_le_bytes()); } let mut got = 0; if BCryptEncrypt(self.aes, c.as_ptr(), c.len() as u32, null(), null_mut(), 0, c.as_mut_ptr(), c.len() as u32, &mut got, 0) < 0 || got as usize != c.len() { return false; } self.left = c; }
            let n = self.left.len().min(b.len() - at); for (x, k) in b[at..at + n].iter_mut().zip(&self.left) { *x ^= k; } self.left.drain(..n); at += n;
        } BCryptHashData(self.mac, b.as_ptr(), b.len() as u32, 0) >= 0
    } }
    fn end(&mut self) -> Option<[u8; 20]> { let mut d = [0u8; 20]; if unsafe { BCryptFinishHash(self.mac, d.as_mut_ptr(), 20, 0) } < 0 { None } else { Some(d) } }
}
impl Out {
fn write(&mut self, b: &[u8]) -> R<()> { self.z.write(b)?; self.pos += b.len() as u64; Ok(()) }
fn add(&mut self, w: &mut Walk) -> R<()> {
    let Out { z, pos, count, dir, key } = self; let (mut ib, mut ob) = (vec![0u8; BUF], vec![0u8; BUF]);
    while let Some((p, name, attr, time)) = w.next()? {
        let isdir = attr & fs::DIR != 0;
        let src = if isdir { None } else { Some(File::open(&p)?) }; let size = src.as_ref().map_or(0, |f| f.size());
        // Already compressed formats are stored as they are.
        let packed = ["jpg", "jpeg", "png", "gif", "webp", "heic", "mp3", "m4a", "aac", "ogg", "flac", "mp4", "mkv", "mov", "avi", "webm", "zip", "7z", "rar", "gz", "xz", "zst", "cab", "jar", "apk", "docx", "xlsx", "pptx"].iter().any(|e| is(ext(&p), e));
        let method = if size == 0 || packed { 0u16 } else { 8 }; let big = size >= 0xF000_0000; let sealed = key.is_some() && !isdir; let ver = if sealed { 51 } else if big { 45 } else { 20 }; let (shown, flag) = if sealed { (99, 1) } else { (method, 0) }; let mut note = vec![]; if sealed { note.extend([1, 0x99, 7, 0, 2, 0, b'A', b'E', 3, method as u8, 0]); } let (start, t) = (*pos, dos(time));
        let head = |c: u32, comp: u64, size: u64| { let mut h = b"PK\x03\x04".to_vec(); let m = if big { u64::MAX } else { 0 }; h.extend(common(ver, flag, shown, t, c, comp | m, size | m, name.len(), if big { 20 } else { 0 } + note.len())); h.extend(name.bytes()); if big { h.extend([1, 0, 16, 0]); h.extend(size.to_le_bytes()); h.extend(comp.to_le_bytes()); } h.extend(&note); h };
        let h = head(0, 0, 0); z.write(&h)?; *pos += h.len() as u64; let data = *pos; let (mut c, mut total) = (!0u32, 0u64); let mut lock = None; if let Some(k) = key.as_ref().filter(|_| sealed) { let (l, h) = Lock::new(k).ok_or_else(|| String::from("Windows could not encrypt this."))?; z.write(&h)?; *pos += 18; lock = Some(l); } let mut seal = |b: &mut [u8]| -> R<()> { if let Some(l) = &mut lock { if !l.run(b) { return Err(String::from("Windows could not encrypt this.")); } } Ok(()) };
        if let Some(f) = &src {
            let mut cx = if method == 8 { Some(Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(4, -15, 0)))) } else { None };
            loop {
                let n = f.read(&mut ib)?; c = crc(c, &ib[..n]); total += n as u64;
                match &mut cx {
                    None => { seal(&mut ib[..n])?; z.write(&ib[..n])?; *pos += n as u64; }
                    Some(cx) => { let mut k = 0; loop { let r = deflate(cx, &ib[k..n], &mut ob, if n == 0 { MZFlush::Finish } else { MZFlush::None }); k += r.bytes_consumed; seal(&mut ob[..r.bytes_written])?; z.write(&ob[..r.bytes_written])?; *pos += r.bytes_written as u64; match r.status { Ok(MZStatus::StreamEnd) => break, Ok(_) | Err(MZError::Buf) => if n != 0 && k == n && r.bytes_written < ob.len() { break; }, Err(_) => return Err(String::from("Compression failed.")) } } }
                }
                if n == 0 { break; }
            }
        }
        if let Some(l) = &mut lock { let d = l.end().ok_or_else(|| String::from("Windows could not encrypt this."))?; z.write(&d[..10])?; *pos += 10; }
        let comp = *pos - data; if !big && total >= 0xFFFF_FFFF { return Err(format!("{} grew while it was being compressed.", name)); }
        let c = if sealed { 0 } else { !c }; z.seek(start)?; z.write(&head(c, comp, total))?; z.seek(*pos)?;
        let (o64, extra) = (start >= 0xFFFF_FFFF, { let mut e = vec![]; if big { e.extend(total.to_le_bytes()); e.extend(comp.to_le_bytes()); } if start >= 0xFFFF_FFFF { e.extend(start.to_le_bytes()); } if !e.is_empty() { let mut x = vec![1, 0]; x.extend((e.len() as u16).to_le_bytes()); x.extend(e); e = x; } e.extend(&note); e });
        let m = if big { u64::MAX } else { 0 };
        dir.extend(b"PK\x01\x02"); dir.extend(45u16.to_le_bytes()); dir.extend(common(if o64 { ver.max(45) } else { ver }, flag, shown, t, c, comp | m, total | m, name.len(), extra.len())); dir.extend([0u8; 6]); dir.extend((attr & 0x37).to_le_bytes()); dir.extend((start.min(0xFFFF_FFFF) as u32).to_le_bytes()); dir.extend(name.bytes()); dir.extend(extra); *count += 1;
    } Ok(())
}
/// Writes the list and the end. `note`: the comment of the archive.
fn finish(&mut self, note: &[u8]) -> R<()> {
    let Out { z, pos, count, dir, .. } = self; let (at, count) = (*pos, *count); for b in dir.chunks(1 << 24) { z.write(b)?; } let len = dir.len() as u64; let mut e = vec![];
    if at >= 0xFFFF_FFFF || count >= 0xFFFF || len >= 0xFFFF_FFFF {
        e.extend(b"PK\x06\x06"); e.extend(44u64.to_le_bytes()); e.extend([45, 0, 45, 0]); e.extend([0u8; 8]); for v in [count, count, len, at] { e.extend(v.to_le_bytes()); }
        e.extend(b"PK\x06\x07"); e.extend([0u8; 4]); e.extend((at + len).to_le_bytes()); e.extend(1u32.to_le_bytes());
    }
    e.extend(b"PK\x05\x06"); e.extend([0u8; 4]); for _ in 0..2 { e.extend((count.min(0xFFFF) as u16).to_le_bytes()); } e.extend((len.min(0xFFFF_FFFF) as u32).to_le_bytes()); e.extend((at.min(0xFFFF_FFFF) as u32).to_le_bytes()); e.extend((note.len() as u16).to_le_bytes()); e.extend(note); z.write(&e)
}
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
fn central(z: &File) -> R<Vec<u8>> { Ok(central_at(z)?.1) }
/// The list at the end, where it begins, and the comment behind it.
fn central_at(z: &File) -> R<(u64, Vec<u8>, Vec<u8>)> {
    let size = z.size(); let tail = z.exact(size.saturating_sub(66000), size.min(66000) as usize)?;
    let e = (0..tail.len().saturating_sub(21)).rev().find(|&i| tail[i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
    let (mut len, mut at) = (g32(&tail, e + 12), g32(&tail, e + 16));
    if e >= 20 && tail[e - 20..].starts_with(b"PK\x06\x07") { let r = z.exact(g64(&tail, e - 12), 56)?; len = g64(&r, 40); at = g64(&r, 48); }
    if at.checked_add(len).is_none_or(|x| x > size) || len > 1 << 30 { return Err(bad()); } Ok((at, z.exact(at, len as usize)?, tail.get(e + 22..e + 22 + g16(&tail, e + 20)).unwrap_or(&[]).to_vec()))
}
fn name_of(name: &[u8], flags: usize) -> W { if flags & 0x800 != 0 { utf8(name) } else { let nl = name.len(); unsafe { let mut w = vec![0u16; nl]; let n = MultiByteToWideChar(CP_OEMCP, 0, name.as_ptr(), nl as i32, w.as_mut_ptr(), nl as i32); w.truncate(n as usize); w } } }
/// What to change in an archive. Names are paths inside it; `cwd` is the folder they are looked at from.
pub enum Edit<'a> { Add(&'a [W]), Delete(&'a [W]), Rename(&'a [u16], &'a [u16]), Folder(&'a [u16]) }
struct Old { key: W, dir: bool, rec: usize, len: usize, off: u64, slot: usize, span: u64, nl: usize }
/// Reads the list of an archive that is to be changed. Anything out of the ordinary is refused: better no change than a lost file.
fn olds(z: &File) -> R<(Vec<Old>, Vec<u8>, Vec<u8>)> {
    let odd = || String::from("This ZIP file is built in an unusual way, so Feather does not change it."); let (at, d, note) = central_at(z)?; let mut v: Vec<Old> = vec![]; let mut i = 0;
    while i < d.len() {
        let h = &d[i..]; if !h.starts_with(b"PK\x01\x02") || g16(h, 34) != 0 { return Err(odd()); } let (nl, xl) = (g16(h, 28), g16(h, 30)); let len = 46 + nl + xl + g16(h, 32); if h.len() < len { return Err(bad()); } let (x, mut off, mut slot) = (&h[46 + nl..46 + nl + xl], g32(h, 42), 0);
        let mut k = 0; while k + 4 <= x.len() { if g16(x, k) == 1 && off == 0xFFFF_FFFF { let q = k + 4 + [20, 24].iter().filter(|&&f| g32(h, f) == 0xFFFF_FFFF).count() * 8; if q + 8 > x.len() { return Err(bad()); } off = g64(x, q); slot = 46 + nl + q; } k += 4 + g16(x, k + 2); } if off == 0xFFFF_FFFF { return Err(odd()); }
        let n = name_of(&h[46..46 + nl], g16(h, 8)); let p = safe(&n).filter(|p| !p.is_empty()).ok_or_else(odd)?; v.push(Old { key: low(&p.join(&92)), dir: matches!(n.last(), Some(&47) | Some(&92)), rec: i, len, off, slot, span: 0, nl: 0 }); i += len;
    }
    // Each file reaches up to where the next one begins; that keeps whatever lies between them.
    let mut by: Vec<usize> = (0..v.len()).collect(); by.sort_by_key(|&i| v[i].off); if by.first().is_some_and(|&i| v[i].off != 0) { return Err(odd()); }
    for k in 0..by.len() { let end = by.get(k + 1).map_or(at, |&j| v[j].off); let o = &mut v[by[k]]; let h = z.exact(o.off, 30)?; o.nl = g16(&h, 26); o.span = end.checked_sub(o.off).ok_or_else(odd)?; let comp = g32(&d, o.rec + 20); if !h.starts_with(b"PK\x03\x04") || o.span < 30 + o.nl as u64 + g16(&h, 28) as u64 + if comp == 0xFFFF_FFFF { 0 } else { comp } { return Err(odd()); } }
    Ok((v, d, note))
}
fn under(k: &[u16], dir: &[u16]) -> bool { k.len() > dir.len() && k.starts_with(dir) && k[dir.len()] == 92 }
/// Changes a ZIP file. The new one is written next to it and read again before it takes the place of the old one, so that stopping half way
/// does no harm. `ask`: may this many files be replaced? Returns false if not.
pub fn edit(archive: &[u16], cwd: &[u16], e: Edit, ask: &mut dyn FnMut(usize) -> bool) -> R<bool> {
    let state = || unsafe { let mut d: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); GetFileAttributesExW(lp(archive).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as _); (d.nFileSizeHigh, d.nFileSizeLow, d.ftLastWriteTime.dwHighDateTime, d.ftLastWriteTime.dwLowDateTime) };
    let was = state(); let z = File::open(archive)?; let (old, d, note) = olds(&z)?; let mut keep = vec![true; old.len()]; let low_cwd = low(cwd); let pre = if cwd.is_empty() { String::new() } else { String::from_utf16_lossy(cwd).replace('\\', "/") + "/" }; let now = || unsafe { let mut f: FILETIME = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut f); (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64 };
    let mut ren: Option<(W, W)> = None; let mut folder: Option<String> = None; let mut add: &[W] = &[]; let taken = |k: &[u16]| old.iter().any(|o| o.key == k || under(&o.key, k));
    match e {
        Edit::Delete(v) => { let v: Vec<W> = v.iter().map(|x| low(x)).collect(); for (i, o) in old.iter().enumerate() { keep[i] = !v.iter().any(|x| o.key == *x || under(&o.key, x)); } if !cwd.is_empty() && !old.iter().zip(&keep).any(|(o, k)| *k && (o.key == low_cwd || under(&o.key, &low_cwd))) { folder = Some(pre.clone()); } }
        Edit::Rename(a, b) => { let (x, y) = (low(a), low(b)); if x != y && taken(&y) { return Err(String::from("That name is taken.")); } if !taken(&x) { return Err(bad()); } ren = Some((x, b.to_vec())); }
        Edit::Folder(n) => { let k = low(&if cwd.is_empty() { n.to_vec() } else { join(cwd, n) }); if taken(&k) { return Err(String::from("That name is taken.")); } folder = Some(format!("{}{}/", pre, String::from_utf16_lossy(n))); }
        Edit::Add(v) => {
            add = v; let mut new: alloc::collections::BTreeSet<W> = Default::default(); let mut hit = 0; let files: alloc::collections::BTreeMap<&[u16], usize> = old.iter().enumerate().map(|(i, o)| (&o.key[..], i)).collect();
            for p in v {
                if eqi(p, archive) || under(&low(archive), &low(p)) { return Err(String::from("An archive can't be put into itself.")); }
                let mut w = Walk::new(&parent(p), &[p.clone()], &pre)?; while let Some((_, name, attr, _)) = w.next()? {
                    let k = low(&u(name.trim_end_matches('/')).iter().map(|&c| if c == 47 { 92 } else { c }).collect::<W>()); let dir = attr & fs::DIR != 0;
                    if let Some(&i) = files.get(&k[..]) { if old[i].dir != dir { return Err(format!("{} is a file on one side and a folder on the other.", name)); } keep[i] = false; if !dir { hit += 1; } } else if !dir && old.iter().any(|o| under(&o.key, &k)) { return Err(format!("{} is a file on one side and a folder on the other.", name)); }
                    let mut up = &k[..]; while let Some(j) = up.iter().rposition(|&c| c == 92) { up = &up[..j]; if files.get(up).is_some_and(|&i| !old[i].dir) { return Err(format!("{} is a file on one side and a folder on the other.", String::from_utf16_lossy(up))); } }
                    if !new.insert(k) { return Err(format!("Two of the items have the same name: {}", name)); }
                }
            }
            if hit > 0 && !ask(hit) { return Ok(false); }
        }
    }
    let tmp = cat(&[archive, &u(&format!(".feather-{}.tmp", unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() }))]);
    let r = (|| -> R<()> {
        let mut o = Out { z: File::create(&tmp)?, pos: 0, count: 0, dir: vec![], key: None }; let mut b = vec![0u8; BUF];
        for (i, x) in old.iter().enumerate() {
            if !keep[i] { continue; } let mut rec = d[x.rec..x.rec + x.len].to_vec(); let start = o.pos; let (mut from, mut left) = (x.off, x.span);
            if let Some((a, n)) = ren.as_ref().filter(|r| x.key == r.0 || under(&x.key, &r.0)) {
                // The whole path as it is written now, with the first part exchanged.
                let whole = safe(&name_of(&rec[46..46 + g16(&rec, 28)], g16(&rec, 8))).ok_or_else(bad)?; let skip = a.split(|&c| c == 92).count(); let mut name = String::from_utf16_lossy(n).replace('\\', "/"); for q in &whole[skip..] { name.push('/'); name += &String::from_utf16_lossy(q); } if x.dir { name.push('/'); } if name.len() > 0xffff { return Err(String::from("The name is too long.")); }
                let mut h = z.exact(x.off, 30)?; h[7] |= 8; h[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes()); o.write(&h)?; o.write(name.as_bytes())?; from += 30 + x.nl as u64; left -= 30 + x.nl as u64;
                let nl = g16(&rec, 28); rec[9] |= 8; rec[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes()); let tail = rec.split_off(46 + nl); rec.truncate(46); rec.extend(name.bytes()); let by = name.len() as isize - nl as isize; rec.extend(tail); offset(&mut rec, if x.slot > 0 { (x.slot as isize + by) as usize } else { 0 }, start)?;
            } else { offset(&mut rec, x.slot, start)?; }
            z.seek(from)?; while left > 0 { let n = z.read(&mut b[..left.min(BUF as u64) as usize])?; if n == 0 { return Err(String::from("The archive is cut short.")); } o.write(&b[..n])?; left -= n as u64; } o.dir.extend(rec); o.count += 1;
        }
        for p in add { o.add(&mut Walk::new(&parent(p), &[p.clone()], &pre)?)?; } if let Some(n) = &folder { o.add(&mut Walk { todo: vec![], root: vec![], pre: String::new(), own: Some((n.clone(), now())) })?; }
        let want = o.count; o.finish(&note)?; if unsafe { FlushFileBuffers(o.z.0) } == 0 { return Err(os("Write error", &tmp)); } drop(o); let (v, ..) = olds(&File::open(&tmp)?)?; if v.len() as u64 != want { return Err(String::from("The new archive did not read back right.")); } Ok(())
    })(); drop(z);
    let r = r.and_then(|_| unsafe { if state() != was { return Err(String::from("Another program changed the archive in the meantime.")); } if ReplaceFileW(lp(archive).as_ptr(), lp(&tmp).as_ptr(), null(), 0, null(), null()) == 0 { return Err(os("Could not replace", archive)); } Ok(true) });
    if r.is_err() { unsafe { DeleteFileW(lp(&tmp).as_ptr()); } } r
}
fn offset(rec: &mut [u8], slot: usize, to: u64) -> R<()> { if slot > 0 { rec[slot..slot + 8].copy_from_slice(&to.to_le_bytes()); } else if to < 0xFFFF_FFFF { rec[42..46].copy_from_slice(&(to as u32).to_le_bytes()); } else { return Err(String::from("The archive is too large to change.")); } Ok(()) }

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
