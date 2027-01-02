//! More jobs of the helper process: pictures in another format or in a PDF, dates of files, files in parts, and lists of checksums.
use crate::{fs, helper::message, rt::*};
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, Storage::FileSystem::*, System::{LibraryLoader::*, SystemInformation::*, Time::*}};
use windows_sys::core::GUID;

fn gone(p: &[u16]) -> bool { unsafe { GetFileAttributesW(lp(p).as_ptr()) == INVALID_FILE_ATTRIBUTES } }
/// A path in `dir` that is not taken: "stem.end", else "stem (2).end" and so on.
fn free(dir: &[u16], stem: &[u16], end: &str) -> W { let mut c = 1; loop { let t = join(dir, &cat(&[stem, &u(&if c == 1 { String::from(end) } else { format!(" ({}){}", c, end) })])); if gone(&t) { return t; } c += 1; } }
fn stem(p: &[u16]) -> &[u16] { let n = base(p); let e = ext(n).len(); if e == 0 { n } else { &n[..n.len() - e - 1] } }
fn s(t: &[u16]) -> String { String::from_utf16_lossy(t) }

// ---------------------------------------------------------------- pictures
type Open = unsafe extern "system" fn(*const u16, *mut P) -> i32; type Size = unsafe extern "system" fn(P, *mut f32, *mut f32) -> i32; type Turn = unsafe extern "system" fn(P, i32) -> i32; type Blank = unsafe extern "system" fn(i32, i32, i32, i32, *mut u32, *mut P) -> i32;
type On = unsafe extern "system" fn(P, *mut P) -> i32; type Clear = unsafe extern "system" fn(P, u32) -> i32; type Draw = unsafe extern "system" fn(P, P, i32, i32, i32, i32, i32, i32, i32, i32, i32, P, P, P) -> i32; type Save = unsafe extern "system" fn(P, *const u16, *const GUID, *const c_void) -> i32;
type Drop1 = unsafe extern "system" fn(P) -> i32; type NoteSize = unsafe extern "system" fn(P, u32, *mut u32) -> i32; type Note = unsafe extern "system" fn(P, u32, u32, *mut u8) -> i32;
struct Gp { open: Open, size: Size, turn: Turn, blank: Blank, on: On, clear: Clear, draw: Draw, save: Save, drop_i: Drop1, drop_g: Drop1, note_size: NoteSize, note: Note }
impl Gp {
    unsafe fn new() -> Option<Gp> {
        let m = LoadLibraryExW(uz("gdiplus.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return None; }
        macro_rules! f { ($n:literal, $t:ty) => { core::mem::transmute::<_, $t>(GetProcAddress(m, concat!($n, "\0").as_ptr())?) }; }
        let mut t = 0usize; if f!("GdiplusStartup", unsafe extern "system" fn(*mut usize, *const [usize; 3], *mut c_void) -> i32)(&mut t, &[1, 0, 0], null_mut()) != 0 { return None; }
        Some(Gp { open: f!("GdipLoadImageFromFile", Open), size: f!("GdipGetImageDimension", Size), turn: f!("GdipImageRotateFlip", Turn), blank: f!("GdipCreateBitmapFromScan0", Blank), on: f!("GdipGetImageGraphicsContext", On), clear: f!("GdipGraphicsClear", Clear), draw: f!("GdipDrawImageRectRectI", Draw), save: f!("GdipSaveImageToFile", Save), drop_i: f!("GdipDisposeImage", Drop1), drop_g: f!("GdipDeleteGraphics", Drop1), note_size: f!("GdipGetPropertyItemSize", NoteSize), note: f!("GdipGetPropertyItem", Note) })
    }
    /// What a camera noted in the picture: the bytes of the entry `id`, if there are not more than 180.
    unsafe fn tag(&self, i: P, id: u32) -> Option<Vec<u8>> { let mut n = 0; let mut b = [0u64; 26]; if (self.note_size)(i, id, &mut n) != 0 || !(25..=204).contains(&n) || (self.note)(i, id, n, b.as_mut_ptr() as _) != 0 { return None; } let l = (b[0] >> 32) as usize; let at = b[2] as usize; let from = b.as_ptr() as usize; if at < from || at + l > from + n as usize { return None; } Some(core::slice::from_raw_parts(at as *const u8, l).to_vec()) }
    /// Writes `from`, upright, to `to`: as JPEG on white, or as PNG.
    unsafe fn remake(&self, from: &[u16], to: &[u16], jpg: bool) -> bool {
        const QUALITY: GUID = guid(0x1D5BE4B5, 0xFA4A, 0x452D, [0x9C, 0xDD, 0x5D, 0xB3, 0x51, 0x05, 0xE7, 0xEB]); #[repr(C)] struct Best { n: usize, what: GUID, count: u32, kind: u32, value: *const u32 } let q = 92u32; let best = Best { n: 1, what: QUALITY, count: 1, kind: 4, value: &q };
        let mut i = null_mut(); if (self.open)(lp(from).as_ptr(), &mut i) != 0 { return false; }
        if let Some(v) = self.tag(i, 0x112).and_then(|b| b.first().copied()).filter(|v| (2..=8).contains(v)) { (self.turn)(i, [4, 2, 6, 5, 1, 7, 3][v as usize - 2]); }
        let (mut w, mut h) = (0f32, 0f32); (self.size)(i, &mut w, &mut h); let (w, h) = (w as i32, h as i32); let (mut b, mut g) = (null_mut(), null_mut()); let mut ok = false;
        if w > 0 && h > 0 && (self.blank)(w, h, 0, if jpg { 0x21808 } else { 0x26200A }, null_mut(), &mut b) == 0 { if (self.on)(b, &mut g) == 0 { (self.clear)(g, if jpg { 0xFFFF_FFFF } else { 0 }); ok = (self.draw)(g, i, 0, 0, w, h, 0, 0, w, h, 2, null_mut(), null_mut(), null_mut()) == 0; (self.drop_g)(g); }
            ok = ok && (self.save)(b, lp(to).as_ptr(), &guid(if jpg { 0x557CF401 } else { 0x557CF406 }, 0x1A04, 0x11D3, [0x9A, 0x73, 0, 0, 0xF8, 0x1E, 0xF3, 0x2E]), if jpg { &best as *const _ as _ } else { null() }) == 0; (self.drop_i)(b); if !ok { DeleteFileW(lp(to).as_ptr()); } }
        (self.drop_i)(i); ok
    }
}
fn is_jpg(p: &[u16]) -> bool { ["jpg", "jpeg", "jfif"].iter().any(|e| is(ext(p), e)) }
/// Writes each picture as JPG or PNG next to it, under a free name. Those that have the format are left out.
pub unsafe fn convert(jpg: bool, files: &[W]) {
    let Some(g) = Gp::new() else { return message("Windows' picture library could not be loaded.") }; let (mut made, mut had) = (0, 0);
    for f in files { if if jpg { is_jpg(f) } else { is(ext(f), "png") } { had += 1; } else if g.remake(f, &free(&parent(f), stem(f), if jpg { ".jpg" } else { ".png" }), jpg) { made += 1; } }
    let n = files.len(); let bad = n - made - had; if made < n { message(&format!("{} of {} pictures written as {}.{}{}", made, n, if jpg { "JPG" } else { "PNG" }, if had > 0 { format!(" {} had that format already.", had) } else { String::new() }, if bad > 0 { format!(" {} could not be read or saved.", bad) } else { String::new() })); }
}
/// How a camera was held, from what it noted; 1 is upright.
fn held(t: &[u8]) -> usize {
    let little = t.starts_with(b"II"); let n = |o: usize, l: usize| -> Option<usize> { let x = t.get(o..o.checked_add(l)?)?; Some(x.iter().enumerate().fold(0, |a, (k, &c)| a | (c as usize) << if little { 8 * k } else { 8 * (l - 1 - k) })) };
    let Some(at) = n(4, 4) else { return 1 }; (0..n(at, 2).unwrap_or(0)).map(|k| at + 2 + k * 12).find(|&e| n(e, 2) == Some(0x112)).and_then(|e| n(e + 8, 2)).filter(|v| (1..9).contains(v)).unwrap_or(1)
}
/// The same picture, bit for bit, without what else is in the file: place, camera, time, names, small previews, hidden videos. Colours and how it was held stay.
pub fn bare(b: &[u8]) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(b.len());
    if b.starts_with(&[0xFF, 0xD8]) {
        o.extend(&b[..2]); let mut i = 2; let mut way = 1;
        // What is kept of the notes has to come first, so they are looked through once before.
        let mut k = 2; while let (Some(0xFF), Some(&m)) = (b.get(k), b.get(k + 1)) { if m == 0xFF { k += 1; continue; } if m == 0xDA || m == 0xD9 { break; } let l = (*b.get(k + 2)? as usize) << 8 | *b.get(k + 3)? as usize; let d = b.get(k + 4..k + 2 + l)?; if m == 0xE1 && d.starts_with(b"Exif\0\0") { way = held(&d[6..]); } k += 2 + l; }
        let note = |o: &mut Vec<u8>| if way > 1 { o.extend(b"\xFF\xE1\0\x22Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0"); o.extend(&[way as u8, 0, 0, 0, 0, 0, 0]); }; let mut noted = false;
        loop {
            if *b.get(i)? != 0xFF { return None; } let m = *b.get(i + 1)?; if m == 0xFF { i += 1; continue; } if m != 0xE0 && !noted { note(&mut o); noted = true; } if m == 0xD9 { o.extend(&[0xFF, 0xD9]); return Some(o); }
            let l = (*b.get(i + 2)? as usize) << 8 | *b.get(i + 3)? as usize; if l < 2 { return None; } let d = b.get(i + 4..i + 2 + l)?; if match m { 0xE0 => d.starts_with(b"JFIF"), 0xE2 => d.starts_with(b"ICC_PROFILE"), 0xEE => d.starts_with(b"Adobe"), 0xE1..=0xEF | 0xFE => false, _ => true } { o.extend(&b[i..i + 2 + l]); } i += 2 + l;
            if m == 0xDA { let s = i; loop { if *b.get(i)? == 0xFF && !matches!(*b.get(i + 1)?, 0 | 0xD0..=0xD7) { break; } i += 1; } o.extend(&b[s..i]); }
        }
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        o.extend(&b[..8]); let mut i = 8; loop { let l = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize; let e = i.checked_add(l)?.checked_add(12)?; let c = b.get(i..e)?; let t = &c[4..8]; if t == b"eXIf" && held(&c[8..8 + l]) > 1 { return None; } if t[0] & 32 == 0 || [b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"cICP", b"sBIT", b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT"].iter().any(|k| t == *k) { o.extend(c); } i = e; if t == b"IEND" { return Some(o); } }
    }
    if b.starts_with(b"RIFF") && b.get(8..12)? == b"WEBP" {
        o.extend(&b[..12]); let end = (u32::from_le_bytes(b[4..8].try_into().ok()?) as usize).checked_add(8)?.min(b.len()); let mut i = 12;
        while i + 8 <= end { let l = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize; let e = i.checked_add(8)?.checked_add(l)?; let c = b.get(i..e)?; let t = &c[..4]; if t == b"EXIF" { let d = &c[8..]; if held(d.strip_prefix(b"Exif\0\0").unwrap_or(d)) > 1 { return None; } } if [b"VP8X", b"VP8 ", b"VP8L", b"ALPH", b"ANIM", b"ANMF", b"ICCP"].iter().any(|k| t == *k) { let at = o.len(); o.extend(c); if l & 1 == 1 { o.push(0); } if t == b"VP8X" && l > 0 { o[at + 8] &= !0x0C; } } i = e + (l & 1); }
        let n = (o.len() - 8) as u32; o[4..8].copy_from_slice(&n.to_le_bytes()); return Some(o);
    } None
}
/// Writes each picture once more, without what it says about its maker.
pub unsafe fn clean(files: &[W]) {
    let (mut made, mut cant) = (0, 0); for f in files { match crate::fs::read(f, 512 << 20).and_then(|b| bare(&b)) { Some(b) => { let p = free(&parent(f), stem(f), &format!(" (clean).{}", String::from_utf16_lossy(ext(f)))); if crate::fs::write(&p, &b) { made += 1; } } None => cant += 1 } }
    let n = files.len(); message(&format!("{} of {} pictures copied without place, camera, time and other notes. The originals are as they were.{}{}", made, n, if cant > 0 { format!("\n\n{} could not be done: this works for JPG, PNG and WebP. \"Write as JPG\" makes one of most others.", cant) } else { String::new() }, if made + cant < n { "\n\nSome could not be saved." } else { "" }));
}
/// `b` with every `old` changed to `new`, and how often; only whole signs where a sign has two bytes. The rest stays byte for byte.
fn swapped(b: &[u8], old: &[u16], new: &[u16]) -> Option<(Vec<u8>, usize)> {
    use crate::edit::{decode, encode, Code}; let (t, code, _, _) = decode(b); if t.contains(&0) { return None; } let (skip, step) = match code { Code::Bom => (3, 1), Code::Le | Code::Be => (2, 2), _ => (0, 1) };
    let (Some(x), y) = (encode(old, code, 0), encode(new, code, 0)) else { return Some((vec![], 0)) }; let x = &x[skip..]; let (mut o, mut i, mut n) = (Vec::with_capacity(b.len()), skip, 0); o.extend(&b[..skip]); let fits = y.as_ref().map(|y| &y[skip..]);
    while i < b.len() { if b[i..].starts_with(x) { o.extend(fits?); i += x.len(); n += 1; } else { let e = (i + step).min(b.len()); o.extend(&b[i..e]); i = e; } } Some((o, n))
}
/// "old => new" in several text files, after saying what was found. What they were before is kept in a ZIP.
pub unsafe fn swap(how: &[u16], files: &[W]) {
    let t = s(how); let Some((old, new)) = t.split_once(" =>") else { return }; let (old, new) = (u(old), u(new.strip_prefix(' ').unwrap_or(new))); let (mut hits, mut all, mut odd) = (vec![], 0, 0);
    for f in files { match fs::read(f, 64 << 20).and_then(|b| swapped(&b, &old, &new)) { Some((_, 0)) => {} Some((_, n)) => { all += n; hits.push((f.clone(), n)); } None => odd += 1 } } let left = if odd > 0 { format!("\n\n{} file(s) are left out: not text, larger than 64 MB, not readable, or without signs for the new text.", odd) } else { String::new() };
    if hits.is_empty() { return message(&format!("The text is in none of the {} file(s).{}", files.len() - odd, left)); }
    let mut dir = parent(&hits[0].0); while dir.len() > 3 && !hits.iter().all(|h| h.0.len() > dir.len() && h.0.starts_with(&dir) && (dir.ends_with(&[92]) || h.0[dir.len()] == 92)) { dir = parent(&dir); } let skip = dir.len() + !dir.ends_with(&[92]) as usize;
    let mut t = format!("Found {} time(s) in {} file(s):\n", all, hits.len()); for h in hits.iter().take(12) { t += &format!("\n{}   {}", String::from_utf16_lossy(h.0.get(skip..).unwrap_or(&h.0)), h.1); } if hits.len() > 12 { t += &format!("\n... and {} more", hits.len() - 12); } t += &left; t += "\n\nReplace all of them? The files as they are now go into \"Before replacing.zip\" first.";
    use windows_sys::Win32::UI::WindowsAndMessaging::*; if MessageBoxW(core::ptr::null_mut(), uz(&t).as_ptr(), uz("Replace text in files").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND) != IDOK { return; }
    let zip = free(&dir, &u("Before replacing"), ".zip"); let v: Vec<W> = hits.iter().map(|h| h.0.clone()).collect(); if let Err(e) = crate::zip::create(&zip, &dir, &v) { DeleteFileW(lp(&zip).as_ptr()); return message(&format!("Nothing was changed: the old files could not be put into a ZIP.\n\n{}", e)); }
    let mut bad = String::new(); let mut n = 0; for f in &v { if fs::read(f, 64 << 20).and_then(|b| swapped(&b, &old, &new)).is_some_and(|(b, k)| k > 0 && crate::edit::store(f, &b).is_ok()) { n += 1; } else { bad += "\n"; bad += &String::from_utf16_lossy(base(f)); } }
    if !bad.is_empty() { message(&format!("{} of {} file(s) changed. These could not be saved:\n{}", n, v.len(), bad)); }
}
/// What a file and its camera say about a picture, a line each.
pub unsafe fn noted(f: &[u16]) -> Vec<W> {
    let mut v = vec![]; let mut a: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(lp(f).as_ptr(), GetFileExInfoStandard, &mut a as *mut _ as _) != 0 { v.push(cat(&[&u(&size_text((a.nFileSizeHigh as u64) << 32 | a.nFileSizeLow as u64)), &u("   changed "), &crate::ui::date((a.ftLastWriteTime.dwHighDateTime as u64) << 32 | a.ftLastWriteTime.dwLowDateTime as u64)])); }
    let Some(g) = Gp::new() else { return v }; let mut i = null_mut(); if (g.open)(lp(f).as_ptr(), &mut i) != 0 { return v; }
    let word = |id| g.tag(i, id).map(|b| String::from(String::from_utf8_lossy(&b).trim_end_matches(' ').trim())).filter(|t| !t.is_empty()); let part = |id| g.tag(i, id).and_then(|b| Some((u32::from_le_bytes(b.get(..4)?.try_into().ok()?), u32::from_le_bytes(b.get(4..8)?.try_into().ok()?)))).filter(|p| p.0 > 0 && p.1 > 0); let tenth = |p: (u32, u32)| { let n = (p.0 as u64 * 10 + p.1 as u64 / 2) / p.1 as u64; if n % 10 == 0 { format!("{}", n / 10) } else { format!("{}.{}", n / 10, n % 10) } };
    if let Some(t) = word(0x9003).and_then(|t| when(&t)) { v.push(cat(&[&u("Taken "), &crate::ui::date(t)])); }
    match (word(0x10F), word(0x110)) { (Some(a), Some(b)) => v.push(u(&if b.starts_with(&*a) { b } else { format!("{} {}", a, b) })), (a, b) => if let Some(t) = a.or(b) { v.push(u(&t)); } } if let Some(t) = word(0xA434) { v.push(u(&t)); }
    let mut how = String::new(); if let Some(p) = part(0x829A) { how += &if p.0 < p.1 { format!("1/{} s   ", (p.1 as u64 + p.0 as u64 / 2) / p.0 as u64) } else { format!("{} s   ", tenth(p)) }; } if let Some(p) = part(0x829D) { how += &format!("f/{}   ", tenth(p)); } if let Some(b) = g.tag(i, 0x8827).filter(|b| b.len() > 1) { how += &format!("ISO {}   ", b[0] as u32 | (b[1] as u32) << 8); } if let Some(p) = part(0x920A) { how += &format!("{} mm", tenth(p)); } if !how.is_empty() { v.push(u(how.trim_end())); }
    if g.tag(i, 2).is_some() && g.tag(i, 4).is_some() { v.push(u("The place it was taken is in the file")); } (g.drop_i)(i); v
}
/// Width, height, and number of colours of a JPEG that may go into a PDF as it is; nothing if it has to be written anew (turned, CMYK, or not understood).
pub fn jpeg(b: &[u8]) -> Option<(u32, u32, u8)> {
    if !b.starts_with(&[0xFF, 0xD8]) { return None; } let mut i = 2;
    loop {
        while *b.get(i)? == 0xFF && *b.get(i + 1)? == 0xFF { i += 1; } if b[i] != 0xFF { return None; } let m = b[i + 1]; let l = (*b.get(i + 2)? as usize) << 8 | *b.get(i + 3)? as usize; let d = b.get(i + 4..i + 2 + l)?;
        match m {
            0xE1 if d.starts_with(b"Exif\0\0") => {
                let t = &d[6..]; let little = t.starts_with(b"II"); let n = |o: usize, l: usize| -> Option<usize> { let x = t.get(o..o + l)?; Some(x.iter().enumerate().fold(0, |a, (k, &c)| a | (c as usize) << if little { 8 * k } else { 8 * (l - 1 - k) })) };
                if let Some(at) = n(4, 4) { for k in 0..n(at, 2).unwrap_or(0) { let e = at + 2 + k * 12; if n(e, 2) == Some(0x112) && n(e + 8, 2)? > 1 { return None; } } }
            }
            0xC0..=0xC2 => { if *d.first()? != 8 { return None; } let c = *d.get(5)?; if c != 1 && c != 3 { return None; } return Some(((d[3] as u32) << 8 | d[4] as u32, (d[1] as u32) << 8 | d[2] as u32, c)).filter(|x| x.0 > 0 && x.1 > 0); }
            0xC3..=0xC7 | 0xC9..=0xCF | 0xD0..=0xDA => return None, _ => {}
        }
        i += 2 + l;
    }
}
/// When a JPEG photo was taken, as the camera noted it: "2026-05-01 14.30.59".
pub fn taken(b: &[u8]) -> Option<String> {
    if !b.starts_with(&[0xFF, 0xD8]) { return None; } let mut i = 2;
    loop {
        if *b.get(i)? != 0xFF { return None; } let m = *b.get(i + 1)?; if m == 0xFF { i += 1; continue; } if m == 0xDA { return None; } let l = (*b.get(i + 2)? as usize) << 8 | *b.get(i + 3)? as usize; let d = b.get(i + 4..i + 2 + l)?;
        if m == 0xE1 && d.starts_with(b"Exif\0\0") {
            let t = &d[6..]; let little = t.starts_with(b"II"); let n = |o: usize, l: usize| -> Option<usize> { let x = t.get(o..o.checked_add(l)?)?; Some(x.iter().enumerate().fold(0, |a, (k, &c)| a | (c as usize) << if little { 8 * k } else { 8 * (l - 1 - k) })) };
            let find = |at: usize, tag: usize| (0..n(at, 2).unwrap_or(0)).map(|k| at + 2 + k * 12).find(|&e| n(e, 2) == Some(tag)).and_then(|e| n(e + 8, 4)); let first = n(4, 4)?; let v = find(find(first, 0x8769)?, 0x9003)?;
            let s = t.get(v..v.checked_add(19)?)?; if s.iter().enumerate().any(|(k, c)| match k { 4 | 7 | 13 | 16 => *c != b':', 10 => *c != b' ', _ => !c.is_ascii_digit() }) || s.starts_with(b"0000") { return None; } return Some(s.iter().enumerate().map(|(k, &c)| match k { 4 | 7 => '-', 13 | 16 => '.', _ => c as char }).collect());
        }
        i += 2 + l;
    }
}
struct Out { h: HANDLE, n: u64, ok: bool }
impl Out {
    unsafe fn new(p: &[u16]) -> Option<Out> { let h = CreateFileW(lp(p).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_NEW, 0, null_mut()); if h == INVALID_HANDLE_VALUE { None } else { Some(Out { h, n: 0, ok: true }) } }
    unsafe fn put(&mut self, b: &[u8]) { for c in b.chunks(1 << 24) { let mut n = 0; self.ok &= WriteFile(self.h, c.as_ptr(), c.len() as u32, &mut n, null_mut()) != 0 && n as usize == c.len(); } self.n += b.len() as u64; }
}
/// One PDF with a page for each picture, 297 mm on its long side. A JPEG goes in as it is, without losing anything.
pub unsafe fn pdf(files: &[W]) {
    let Some(g) = Gp::new() else { return message("Windows' picture library could not be loaded.") }; let to = free(&parent(&files[0]), stem(&files[0]), ".pdf"); let Some(mut o) = Out::new(&to) else { return message("Could not write in this folder.") };
    o.put(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n"); let mut at: Vec<u64> = vec![0, 0]; let mut bad = 0; let tmp = join(&env("TEMP"), &u(&format!("Feather {}.jpg", windows_sys::Win32::System::Threading::GetCurrentProcessId())));
    for f in files {
        let mut b = if is_jpg(f) { fs::read(f, 256 << 20).unwrap_or_default() } else { vec![] }; let mut i = jpeg(&b);
        if i.is_none() { b = vec![]; if g.remake(f, &tmp, true) { b = fs::read(&tmp, 256 << 20).unwrap_or_default(); i = jpeg(&b); } DeleteFileW(lp(&tmp).as_ptr()); }
        // A whole file ends with this mark; one that was cut off would make a broken page.
        let Some((w, h, c)) = i.filter(|_| b.len() < 256 << 20) else { bad += 1; continue }; let long = w.max(h) as u64; let pt = |v: u32| ((v as u64 * 84189 + long / 2) / long).max(100); let (pw, ph) = (pt(w), pt(h)); let (pw, ph) = (format!("{}.{:02}", pw / 100, pw % 100), format!("{}.{:02}", ph / 100, ph % 100)); let n = at.len() + 1;
        at.push(o.n); o.put(format!("{} 0 obj\n<</Type/Page/Parent 2 0 R/MediaBox[0 0 {} {}]/Contents {} 0 R/Resources<</XObject<</I {} 0 R>>>>>>\nendobj\n", n, pw, ph, n + 1, n + 2).as_bytes());
        let t = format!("q {} 0 0 {} 0 0 cm /I Do Q", pw, ph); at.push(o.n); o.put(format!("{} 0 obj\n<</Length {}>>\nstream\n{}\nendstream\nendobj\n", n + 1, t.len(), t).as_bytes());
        at.push(o.n); o.put(format!("{} 0 obj\n<</Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace/{}/BitsPerComponent 8/Filter/DCTDecode/Length {}>>\nstream\n", n + 2, w, h, if c == 1 { "DeviceGray" } else { "DeviceRGB" }, b.len()).as_bytes()); o.put(&b); o.put(b"\nendstream\nendobj\n"); if !o.ok { break; }
    }
    let pages = (at.len() - 2) / 3; at[0] = o.n; o.put(b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n"); at[1] = o.n; let kids: String = (0..pages).map(|k| format!("{} 0 R ", 3 + k * 3)).collect(); o.put(format!("2 0 obj\n<</Type/Pages/Count {}/Kids[{}]>>\nendobj\n", pages, kids).as_bytes());
    let x = o.n; o.put(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).as_bytes()); for a in &at { o.put(format!("{:010} 00000 n \n", a).as_bytes()); } o.put(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{}\n%%EOF\n", at.len() + 1, x).as_bytes()); let ok = o.ok; CloseHandle(o.h);
    if !ok || pages == 0 { DeleteFileW(lp(&to).as_ptr()); return message(if pages == 0 { "None of these pictures could be read." } else { "The PDF could not be written. Is the disk full?" }); } if bad > 0 { message(&format!("The PDF has {} page(s). {} picture(s) could not be read.", pages, bad)); }
}

// ---------------------------------------------------------------- dates
/// "2026-05-01", with "14:30" or "14:30:59" after it if wanted, as a time here: in Windows' count, world time.
pub fn when(t: &str) -> Option<u64> {
    let mut p = t.split([' ', 'T']).filter(|x| !x.is_empty()); let d: Vec<u16> = p.next()?.split(['-', ':', '/', '.']).map(|x| x.parse().ok()).collect::<Option<_>>()?; let [y, m, d] = d[..] else { return None }; if !(1601..9000).contains(&y) { return None; }
    let c: Vec<u16> = match p.next() { None => vec![0, 0], Some(c) => c.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()? }; if p.next().is_some() || c.len() < 2 || c.len() > 3 { return None; }
    unsafe { let mut l: SYSTEMTIME = zeroed(); (l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond) = (y, m, d, c[0], c[1], c.get(2).copied().unwrap_or(0)); let mut g = zeroed(); let mut f: FILETIME = zeroed(); if TzSpecificLocalTimeToSystemTime(null(), &l, &mut g) == 0 || SystemTimeToFileTime(&g, &mut f) == 0 { return None; } Some((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) }
}
/// Sets when the files were changed last: to a date, "now", or for photos "taken", the moment the camera noted.
pub unsafe fn redate(how: &[u16], files: &[W]) {
    let taken = is(how, "taken"); let fixed = if taken { None } else if is(how, "now") { let mut f: FILETIME = zeroed(); GetSystemTimeAsFileTime(&mut f); Some((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) } else { match when(&s(how)) { Some(t) => Some(t), None => return message("That is not a date. Type it like 2026-05-01 14:30, or type now, or taken for photos.") } };
    let g = if taken { let Some(g) = Gp::new() else { return message("Windows' picture library could not be loaded.") }; Some(g) } else { None }; let (mut n, mut none) = (0, 0);
    for f in files {
        let t = if let Some(g) = &g { let mut i = null_mut(); let mut t = None; if (g.open)(lp(f).as_ptr(), &mut i) == 0 { t = g.tag(i, 0x9003).and_then(|b| when(String::from_utf8_lossy(&b).trim_end_matches('\0').trim())); (g.drop_i)(i); } t } else { fixed }; let Some(t) = t else { none += 1; continue };
        let h = CreateFileW(lp(f).as_ptr(), FILE_WRITE_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, null_mut()); if h == INVALID_HANDLE_VALUE { continue; } let t = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; if SetFileTime(h, null(), null(), &t) != 0 { n += 1; } CloseHandle(h);
    }
    let bad = files.len() - n - none; if n < files.len() { message(&format!("The date of {} of {} was changed.{}{}", n, files.len(), if none > 0 { format!(" {} have no note of when they were taken.", none) } else { String::new() }, if bad > 0 { format!(" {} could not be changed.", bad) } else { String::new() })); }
}

// ---------------------------------------------------------------- parts
unsafe fn reader(p: &[u16]) -> Option<(HANDLE, u64)> { let h = CreateFileW(lp(p).as_ptr(), GENERIC_READ, FILE_SHARE_READ, null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, null_mut()); if h == INVALID_HANDLE_VALUE { return None; } let mut n = 0; if GetFileSizeEx(h, &mut n) == 0 { CloseHandle(h); return None; } Some((h, n as u64)) }
/// Copies up to `most` bytes; false if reading or writing failed.
unsafe fn pour(from: HANDLE, o: &mut Out, mut most: u64, b: &mut [u8]) -> bool { while most > 0 { let mut n = 0; if ReadFile(from, b.as_mut_ptr(), (b.len() as u64).min(most) as u32, &mut n, null_mut()) == 0 { return false; } if n == 0 { break; } o.put(&b[..n as usize]); if !o.ok { return false; } most -= n as u64; } true }
fn part(p: &[u16], i: u64) -> W { cat(&[p, &u(&format!(".{:03}", i))]) }
/// Cuts a file into `name.001`, `name.002`... of `each` bytes. 7-Zip and `copy /b` can put them together too.
pub unsafe fn split(f: &[u16], each: u64) {
    let Some((h, size)) = reader(f) else { return message("Could not open the file. Is another program using it?") }; let n = size.div_ceil(each.max(1)); let stop = |t: &str| { CloseHandle(h); message(t) };
    if n < 2 { return stop("The file is not larger than one part."); } if n > 999 { return stop("That would be more than 999 parts. Choose a larger size."); } if (1..=n).any(|i| !gone(&part(f, i))) { return stop("There are parts of this file here already. Move them away first."); }
    let mut b = vec![0u8; 1 << 20]; for i in 1..=n { let p = part(f, i); let ok = match Out::new(&p) { Some(mut o) => { let ok = pour(h, &mut o, each, &mut b) && o.n == each.min(size - (i - 1) * each); CloseHandle(o.h); ok } None => false }; if !ok { for k in 1..=i { DeleteFileW(lp(&part(f, k)).as_ptr()); } return stop("The parts could not be written. Is the disk full?"); } }
    CloseHandle(h);
}
pub fn is_part(p: &[u16]) -> bool { is(ext(p), "001") && stem(p).len() > 0 }
/// Puts `name.001` and those after it together as `name`, under a free name.
pub unsafe fn unite(f: &[u16]) {
    let whole = &f[..f.len() - 4]; let n = (1..1000).take_while(|&i| !gone(&part(whole, i))).count() as u64; if let Some(i) = (n + 2..n + 12).find(|&i| !gone(&part(whole, i))) { return message(&format!("Part {} is missing, but part {} is here.", n + 1, i)); } if n < 2 { return message("There is only one part here. Put the others next to it."); }
    let name = base(whole); let e = ext(name); let to = free(&parent(f), stem(name), &if e.is_empty() { String::new() } else { format!(".{}", s(e)) }); let Some(mut o) = Out::new(&to) else { return message("Could not write in this folder.") }; let mut b = vec![0u8; 1 << 20]; let (mut first, mut why) = (0, String::new());
    for i in 1..=n { let Some((h, size)) = reader(&part(whole, i)) else { why = format!("Part {} could not be opened.", i); break }; if i == 1 { first = size; } let was = o.n; let ok = pour(h, &mut o, size, &mut b) && o.n - was == size; CloseHandle(h); if !ok { why = format!("Part {} could not be copied. Is the disk full?", i); break; } if i > 1 && (size > first || i < n && size != first) { why = format!("Part {} has another size than the first one: it is damaged or incomplete.", i); break; } }
    CloseHandle(o.h); if !why.is_empty() { DeleteFileW(lp(&to).as_ptr()); message(&why); }
}

// ---------------------------------------------------------------- checksums
const KINDS: [(usize, usize); 4] = [(0x21, 16), (0x31, 20), (0x41, 32), (0x61, 64)];
/// The checksum of a file with one of the methods above, in hex.
unsafe fn sum(f: &[u16], k: (usize, usize)) -> Option<String> {
    let (h, _) = reader(f)?; let mut c = null_mut(); let mut ok = BCryptCreateHash(k.0 as _, &mut c, null_mut(), 0, null(), 0, 0) >= 0; let mut b = vec![0u8; 1 << 18];
    while ok { let mut n = 0; ok = ReadFile(h, b.as_mut_ptr(), b.len() as u32, &mut n, null_mut()) != 0; if n == 0 { break; } BCryptHashData(c, b.as_ptr(), n, 0); } CloseHandle(h);
    let mut d = [0u8; 64]; ok = ok && BCryptFinishHash(c, d.as_mut_ptr(), k.1 as u32, 0) >= 0; BCryptDestroyHash(c); if ok { Some(d[..k.1].iter().map(|x| format!("{:02x}", x)).collect()) } else { None }
}
/// The sums of many files at once, in their order. More than four at a time would only make the disk busier.
unsafe fn sums_of(v: &[(W, (usize, usize))]) -> Vec<Option<String>> { let mut out: Vec<Option<String>> = vec![None; v.len()]; let p = out.as_mut_ptr() as usize; par(v.len(), 4, &|i| { *(p as *mut Option<String>).add(i) = sum(&v[i].0, v[i].1); }); out }
/// Writes SHA256SUMS.txt for the files, and those in the folders, as `sha256sum` does.
pub unsafe fn list(items: &[W]) {
    const MOST: usize = 50_000; let dir = parent(&items[0]); let mut v: Vec<W> = vec![]; for i in items { let a = GetFileAttributesW(lp(i).as_ptr()); if a != INVALID_FILE_ATTRIBUTES && a & fs::DIR != 0 { crate::tools::below(i, &mut v, MOST); } else { v.push(i.clone()); } }
    if v.is_empty() { return message("There are no files in there."); } if v.len() >= MOST { return message(&format!("That is more than {} files. Choose fewer.", MOST)); } let skip = dir.len() + (dir.last() != Some(&92)) as usize; let jobs: Vec<_> = v.into_iter().map(|f| (f, KINDS[2])).collect();
    let r = sums_of(&jobs); let mut t = String::new(); let mut bad = 0; for ((f, _), h) in jobs.iter().zip(&r) { match h { Some(h) => t += &format!("{} *{}\n", h, s(&f[skip..]).replace('\\', "/")), None => bad += 1 } }
    let to = free(&dir, &u("SHA256SUMS"), ".txt"); if bad == jobs.len() || !fs::write(&to, t.as_bytes()) { return message("The list could not be written."); } message(&format!("{} holds the SHA-256 checksums of {} file(s).{}", s(base(&to)), jobs.len() - bad, if bad > 0 { format!(" {} could not be read and are not in it.", bad) } else { String::new() }));
}
/// Whether a file looks like a list of checksums, by its name.
pub fn is_list(p: &[u16]) -> bool { ["sha256", "sha512", "sha1", "md5"].iter().any(|e| is(ext(p), e)) || { let n = s(&low(base(p))); n.contains("sums") && (n.ends_with("sums") || n.ends_with(".txt")) } }
/// The sum and the name in a line such as "9f86... *folder/file", if the name stays below the list's own folder.
pub fn entry(l: &str) -> Option<(String, String)> {
    let (h, n) = l.trim_end_matches('\r').split_once([' ', '\t'])?; if !KINDS.iter().any(|k| k.1 * 2 == h.len()) || !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None; } let n = n.trim_start(); let n = n.strip_prefix('*').unwrap_or(n).replace('/', "\\"); let n = String::from(n.strip_prefix(".\\").unwrap_or(&n));
    if n.is_empty() || n.starts_with('\\') || n.contains(':') || n.split('\\').any(|x| x == "..") { return None; } Some((h.to_lowercase(), n))
}
/// Checks the files named in a list against their sums.
pub unsafe fn verify(f: &[u16]) {
    let t = s(&utf8(&fs::read(f, 32 << 20).unwrap_or_default())); let dir = parent(f); let v: Vec<(String, String)> = t.trim_start_matches('\u{feff}').lines().filter_map(entry).collect(); if v.is_empty() { return message("There are no checksums with file names in this file."); }
    let jobs: Vec<_> = v.iter().map(|(h, n)| (join(&dir, &u(n)), KINDS[KINDS.iter().position(|k| k.1 * 2 == h.len()).unwrap_or(2)])).collect(); let r = sums_of(&jobs); let mut bad = vec![]; let mut lost = vec![]; for (((h, n), (p, _)), g) in v.iter().zip(&jobs).zip(&r) { match g { Some(g) if g == h => {} Some(_) => bad.push(n), None => if gone(p) { lost.push(n) } else { bad.push(n) } } }
    if bad.is_empty() && lost.is_empty() { return message(&format!("All {} file(s) MATCH their checksums.", v.len())); } let some = |t: &str, v: &[&String]| if v.is_empty() { String::new() } else { format!("\n\n{}:\n{}{}", t, v.iter().take(15).map(|x| x.as_str()).collect::<Vec<_>>().join("\n"), if v.len() > 15 { format!("\nand {} more", v.len() - 15) } else { String::new() }) };
    message(&format!("{} of {} file(s) match.{}{}", v.len() - bad.len() - lost.len(), v.len(), some("Changed, or not readable", &bad), some("Not here", &lost)));
}

/// The start of a file as numbers and letters, for the preview.
pub fn hex(b: &[u8]) -> W {
    let mut o = String::new(); for (i, l) in b.chunks(8).enumerate() { o += &format!("{:04x} ", i * 8); for k in 0..8 { match l.get(k) { Some(c) => o += &format!("{:02x}", c), None => o += "  " } if k % 2 == 1 { o.push(' '); } } for &c in l { o.push(if (32..127).contains(&c) { c as char } else { '.' }); } o += "\r\n"; } u(&o)
}
/// The branch a folder is on, from the nearest `.git` above it; for a commit without a branch its first letters. Only reads two small files.
pub fn branch(dir: &[u16]) -> Option<(W, String)> {
    let mut d = dir.to_vec(); let git = loop { if d.len() < 2 { return None; } let g = join(&d, &u(".git")); let a = unsafe { GetFileAttributesW(lp(&g).as_ptr()) }; if a != INVALID_FILE_ATTRIBUTES { if a & fs::DIR != 0 { break g; } let t = s(&utf8(&fs::read(&g, 2048)?)); let p = u(&t.strip_prefix("gitdir:")?.trim().replace('/', "\\")); if p.starts_with(&[92, 92]) { return None; } break if p.get(1) == Some(&58) { p } else { join(&d, &p) }; } let up = parent(&d); if up.len() >= d.len() { return None; } d = up; };
    let h = join(&git, &u("HEAD")); let b = head(&h)?; Some((h, b))
}
pub fn head(h: &[u16]) -> Option<String> { let t = s(&utf8(&fs::read(h, 1024)?)); let t = t.trim(); Some(match t.strip_prefix("ref: ") { Some(r) => String::from(r.strip_prefix("refs/heads/").unwrap_or(r)), None => t.chars().take(7).collect() }) }
