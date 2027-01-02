//! Jobs of the helper process for whole folders and for pictures: ZIP with a password, backups, lists, icons, GIFs, text out of pictures.
use crate::{fs, helper::{self, message, unique}, rt::*, table::{self, Table}, view};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, SystemInformation::GetLocalTime}};

fn s(t: &[u16]) -> String { String::from_utf16_lossy(t) }
fn stem(p: &[u16]) -> &[u16] { let n = base(p); let e = ext(n).len(); if e == 0 { n } else { &n[..n.len() - e - 1] } }
unsafe fn is_dir(p: &[u16]) -> bool { let a = GetFileAttributesW(lp(p).as_ptr()); a != INVALID_FILE_ATTRIBUTES && a & fs::DIR != 0 }
unsafe fn name_for(a: &[W]) -> W { if a.len() == 1 { if is_dir(&a[0]) { base(&a[0]).to_vec() } else { stem(&a[0]).to_vec() } } else { base(&parent(&a[0])).iter().copied().filter(|&c| c != 58 && c != 92).collect() } }

/// A ZIP that needs a password. It is asked for twice: one that was mistyped could never be opened again.
pub unsafe fn sealed(a: &[W]) -> bool {
    let (x, y) = if cfg!(feature = "hidden-desktop-tests") && !env("FEATHER_WORD").is_empty() { (env("FEATHER_WORD"), env("FEATHER_WORD")) } else {
        let Some(x) = crate::arc::ask("ZIP with a password", "Password (the names of the files stay readable without it):", None) else { return true }; let Some(y) = crate::arc::ask("ZIP with a password", "The same password once more:", None) else { return true }; (x, y) };
    if x != y { message("The two passwords are not the same. Nothing was written."); return false; } let dir = parent(&a[0]); let out = unique(&dir, &name_for(a), ".zip");
    match crate::zip::seal(&out, &dir, a, Some(&x)) { Ok(()) => true, Err(e) => { DeleteFileW(lp(&out).as_ptr()); message(&format!("Could not create the ZIP file.\n\n{}", e)); false } }
}
/// A copy of how things are now, in a ZIP with the date in its name, next to them.
pub unsafe fn backup(a: &[W]) -> bool {
    let mut t = zeroed(); GetLocalTime(&mut t); let dir = parent(&a[0]); if dir.is_empty() { message("Choose a folder, not a whole drive."); return false; } let out = unique(&dir, &cat(&[&name_for(a), &u(&format!(" {:04}-{:02}-{:02} {:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute))]), ".zip");
    match crate::zip::create(&out, &dir, a) { Ok(()) => true, Err(e) => { DeleteFileW(lp(&out).as_ptr()); message(&format!("The backup could not be written.\n\n{}", e)); false } }
}

// ---------------------------------------------------------------- folders
/// Everything below `d` but links; false from `f` stops it.
fn walk(d: &[u16], f: &mut dyn FnMut(&[u16], u32, u64, u64) -> bool) -> bool {
    let mut dirs = vec![d.to_vec()]; while let Some(q) = dirs.pop() { let mut go = true; fs::each(&q, |n, a, size, time, tag| { let p = join(&q, n); go = f(&p, a, size, time); if a & fs::DIR != 0 && !fs::is_link(a, tag) { dirs.push(p); } go }); if !go { return false; } } true
}
/// What kinds of files are below a folder, and what each kind takes.
pub unsafe fn kinds(d: &[u16]) {
    let mut m: alloc::collections::BTreeMap<W, (u64, u64, u64, W)> = Default::default(); let (mut all, mut count) = (0u64, 0u64);
    walk(d, &mut |p, a, size, _| { if a & fs::DIR == 0 { let n = m.entry(low(ext(p))).or_default(); n.0 += 1; n.1 += size; if size >= n.2 { n.2 = size; n.3 = p.to_vec(); } all += size; count += 1; } true });
    if count == 0 { return message("There are no files here."); } let mut v: Vec<_> = m.into_iter().collect(); v.sort_by(|a, b| b.1.1.cmp(&a.1.1)); let mut t = Table::new(&format!("Kinds of files in {}", s(base(d))), &["Ending", "Files", "Size", "Share", "Largest file"], Some(4), &format!("{} in {} files", size_text(all), count));
    for (e, (n, size, _, big)) in &v { let share = size * 1000 / all.max(1); t.add(&[&if e.is_empty() { u("(none)") } else { e.clone() }, &u(&format!("{}", n)), &u(&size_text(*size)), &u(&format!("{}.{}%", share / 10, share % 10)), big]); } table::show(t);
}
/// The folders and files below `d` as text with lines, on the clipboard.
pub unsafe fn tree(d: &[u16]) -> Option<(W, usize)> {
    fn down(d: &[u16], pre: &str, o: &mut W, n: &mut usize) { let mut v: Vec<(bool, W, bool)> = vec![]; fs::each(d, |m, a, _, _, tag| { if a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0 { v.push((a & fs::DIR == 0, m.to_vec(), fs::is_link(a, tag))); } true }); v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| fs::natcmp(&a.1, &b.1)));
        let all = v.len(); for (i, (file, m, link)) in v.into_iter().enumerate() { if *n >= 20_000 { return; } *n += 1; let last = i + 1 == all; o.extend([13, 10]); o.extend(u(pre)); o.extend(u(if last { "\u{2514}\u{2500} " } else { "\u{251C}\u{2500} " })); o.extend_from_slice(&m); if !file { o.push(92); if !link && pre.len() < 400 { down(&join(d, &m), &format!("{}{}", pre, if last { "   " } else { "\u{2502}  " }), o, n); } } } }
    let mut o = base(d).to_vec(); let mut n = 0; down(d, "", &mut o, &mut n); if n == 0 { None } else { Some((o, n)) }
}
/// Compares two folders, or two files, byte by byte.
pub unsafe fn exact(a: &[u16], b: &[u16]) {
    let list = |d: &[u16]| { let mut m: alloc::collections::BTreeMap<W, (W, u64)> = Default::default(); let k = d.len() + (d.last() != Some(&92)) as usize; walk(d, &mut |p, at, size, _| { if at & fs::DIR == 0 { m.insert(low(&p[k..]), (p[k..].to_vec(), size)); } true }); m };
    let (x, y) = (list(a), list(b)); let mut t = Table::new("Byte by byte", &["File", "What", "Where"], Some(2), ""); let both: Vec<(&(W, u64), &(W, u64))> = x.iter().filter_map(|(k, v)| y.get(k).map(|w| (v, w))).collect(); let mut same = vec![0u8; both.len()]; let p = same.as_mut_ptr() as usize;
    par(both.len(), 4, &|i| { let (v, w) = both[i]; let r = if v.1 != w.1 { 1 } else { match equal(&join(a, &v.0), &join(b, &w.0)) { Some(true) => 0, Some(false) => 2, None => 3 } }; *(p as *mut u8).add(i) = r; });
    for (i, r) in same.iter().enumerate() { if *r > 0 { let f = &both[i].0.0; t.add(&[f, &u(["", "Another size", "Same size, other content", "Could not be read"][*r as usize]), &join(a, f)]); } }
    for (k, v) in &x { if !y.contains_key(k) { t.add(&[&v.0, &u("Only in the first"), &join(a, &v.0)]); } } for (k, v) in &y { if !x.contains_key(k) { t.add(&[&v.0, &u("Only in the second"), &join(b, &v.0)]); } }
    let good = same.iter().filter(|r| **r == 0).count(); if t.len() == 0 { return message(&format!("Both folders hold exactly the same: {} file(s), compared byte by byte.", good)); } t.note(&format!("{} file(s) are the same", good)); table::show(t);
}
fn equal(a: &[u16], b: &[u16]) -> Option<bool> { let (x, y) = (crate::zip::File::open(a).ok()?, crate::zip::File::open(b).ok()?); let (mut p, mut q) = (vec![0u8; 256 << 10], vec![0u8; 256 << 10]); let fill = |f: &crate::zip::File, b: &mut [u8]| -> Option<usize> { let mut k = 0; while k < b.len() { let n = f.read(&mut b[k..]).ok()?; if n == 0 { break; } k += n; } Some(k) }; loop { let (n, m) = (fill(&x, &mut p)?, fill(&y, &mut q)?); if n != m || p[..n] != q[..m] { return Some(false); } if n == 0 { return Some(true); } } }
/// Shortcuts below `d` to something that is no longer there. On drives that are not there now nobody can know, so those are left out.
pub unsafe fn dead(d: &[u16]) {
    use crate::links::*; let mut v = vec![]; walk(d, &mut |p, a, _, _| { if a & fs::DIR == 0 && is(ext(p), "lnk") { v.push(p.to_vec()); } v.len() < 50_000 }); let all = v.len(); let mut t = Table::new("Broken shortcuts", &["Shortcut", "Went to", "Where it is"], Some(2), &format!("of {} looked at; Enter shows one in its folder", all));
    let mut l: P = null_mut(); if CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_LINK, &mut l) < 0 { return; } let mut f: P = null_mut(); if vt::<unsafe extern "system" fn(P, *const windows_sys::core::GUID, *mut P) -> i32>(l, 0)(l, &IID_FILE, &mut f) < 0 { release(l); return; }
    for p in v { if vt::<unsafe extern "system" fn(P, *const u16, u32) -> i32>(f, 5)(f, z(&p).as_ptr(), 0) < 0 { continue; } let mut b = [0u16; 1024]; if vt::<unsafe extern "system" fn(P, *mut u16, i32, P, u32) -> i32>(l, 3)(l, b.as_mut_ptr(), 1024, null_mut(), 0) != 0 { continue; } let g = cut(&b);
        if g.len() < 4 || g[1] != 58 || GetDriveTypeW([g[0], 58, 92, 0].as_ptr()) != 3 || GetFileAttributesW(lp(g).as_ptr()) != INVALID_FILE_ATTRIBUTES || !matches!(GetLastError(), ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) { continue; } t.add(&[stem(&p), g, &p]); }
    release(f); release(l); if t.len() == 0 { return message(&format!("All {} shortcut(s) here lead somewhere.", all)); } table::show(t);
}

// ---------------------------------------------------------------- pictures
/// The picture with its true colours on `back` instead of see-through parts, if `back` is given.
fn flat(px: &mut [u32], back: Option<u32>) { if let Some(b) = back { for c in px { let a = 255 - (*c >> 24); if a != 0 { let m = |s: u32| ((*c >> s & 255) + (b >> s & 255) * a / 255).min(255) << s; *c = 0xff00_0000 | m(16) | m(8) | m(0); } } } }
/// A Windows icon with the usual sizes. What is not square gets see-through edges.
pub unsafe fn icon(files: &[W]) {
    let mut bad = 0; for f in files {
        let mut parts: Vec<(i32, Vec<u8>)> = vec![]; let tmp = join(&env("TEMP"), &u(&format!("Feather {}.png", windows_sys::Win32::System::Threading::GetCurrentProcessId())));
        for n in [16, 24, 32, 48, 64, 256] { let Some(i) = view::decode(f, n, n, 8) else { break }; let mut px = vec![0u32; (n * n) as usize]; let (x, y) = ((n - i.w) / 2, (n - i.h) / 2); for r in 0..i.h { for c in 0..i.w { px[((r + y) * n + c + x) as usize] = i.px[(r * i.w + c) as usize]; } }
            if n == 256 { let q = view::Img { w: n, h: n, iw: n, ih: n, px, gen: 0 }; if view::encode(&tmp, false, &q, [0, 0, n, n]) { if let Some(b) = fs::read(&tmp, 4 << 20) { parts.push((n, b)); } } DeleteFileW(lp(&tmp).as_ptr()); continue; }
            // Smaller ones are plain dots from the bottom up, with a mask that all programs still expect.
            let mut b: Vec<u8> = vec![]; for v in [40u32, n as u32, n as u32 * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] { b.extend(v.to_le_bytes()); } for r in (0..n).rev() { for c in 0..n { let v = px[(r * n + c) as usize]; let a = v >> 24; let m = |s: u32| if a == 0 { 0 } else { ((v >> s & 255) * 255 / a).min(255) as u8 }; b.extend([m(0), m(8), m(16), a as u8]); } } let line = (n as usize).div_ceil(32) * 4; for r in (0..n).rev() { let mut l = vec![0u8; line]; for c in 0..n { if px[(r * n + c) as usize] >> 24 == 0 { l[c as usize / 8] |= 128 >> (c % 8); } } b.extend(l); } parts.push((n, b)); }
        if parts.len() < 6 { bad += 1; continue; } let mut o: Vec<u8> = vec![0, 0, 1, 0, parts.len() as u8, 0]; let mut at = 6 + 16 * parts.len() as u32; for (n, b) in &parts { o.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]); o.extend((b.len() as u32).to_le_bytes()); o.extend(at.to_le_bytes()); at += b.len() as u32; } for (_, b) in parts { o.extend(b); }
        if !fs::write(&unique(&parent(f), stem(f), ".ico"), &o) { bad += 1; }
    } if bad > 0 { message(&format!("{} of {} picture(s) could not be made into an icon.", bad, files.len())); }
}
/// One GIF that shows the pictures one after the other, `each` hundredths of a second long, as large as the first but no more than 800 dots.
pub unsafe fn film(each: u64, files: &[W]) -> bool {
    let Some(a) = view::decode(&files[0], 800, 800, 8) else { message("The first picture could not be read."); return false }; let (w, h) = (a.w, a.h); let to = unique(&parent(&files[0]), stem(&files[0]), ".gif"); let Ok(f) = crate::zip::File::replace(&to) else { message("Could not write in this folder."); return false };
    let (mut g, head) = crate::rec::Gif::new(w as usize, h as usize); let mut ok = f.write(&head).is_ok(); let mut n = 0u64; let mut first = Some(a);
    for p in files { let i = match first.take() { Some(i) => i, None => match view::decode(p, w, h, 8) { Some(i) => i, None => continue } }; let mut px = vec![0u32; (w * h) as usize]; let (x, y) = ((w - i.w) / 2, (h - i.h) / 2); for r in 0..i.h { let t = ((r + y) * w + x) as usize; px[t..t + i.w as usize].copy_from_slice(&i.px[(r * i.w) as usize..((r + 1) * i.w) as usize]); } flat(&mut px, Some(0xffffff)); for c in &mut px { *c &= 0xffffff; } ok = ok && f.write(&g.add(&px, n * each)).is_ok(); n += 1; }
    ok = ok && f.write(&g.flush(n * each)).is_ok() && f.write(&[0x3B]).is_ok(); drop(f); if !ok { DeleteFileW(lp(&to).as_ptr()); message("The GIF could not be written."); } else if (n as usize) < files.len() { message(&format!("{} picture(s) could not be read and are not in the GIF.", files.len() - n as usize)); } ok
}
/// Puts pictures next to each other (`down`: below each other) in one new picture, all as high, or as wide, as the smallest.
pub unsafe fn together(down: bool, files: &[W]) -> bool {
    let size: Vec<i32> = files.iter().filter_map(|f| view::decode(f, 32, 32, 0)).map(|i| if down { i.iw } else { i.ih }).collect(); if size.len() < files.len() || size.len() < 2 { message("Not all of these pictures could be read."); return false; } let m = size.iter().copied().min().unwrap_or(1).min(8000);
    let v: Vec<view::Img> = files.iter().filter_map(|f| if down { view::decode(f, m, i32::MAX, 8) } else { view::decode(f, i32::MAX, m, 8) }).collect(); let long: i64 = v.iter().map(|i| if down { i.h } else { i.w } as i64).sum(); if v.len() < files.len() || long > 60_000 || long * m as i64 > 200_000_000 { message("Together they would be too large. Make smaller copies first."); return false; }
    let (w, h) = if down { (m, long as i32) } else { (long as i32, m) }; let mut px = vec![0u32; w as usize * h as usize]; let mut at = 0; for i in &v { for r in 0..i.h.min(h) { let (x, y) = if down { (0, at + r) } else { (at, r) }; let t = (y * w + x) as usize; let n = i.w.min(w - x) as usize; px[t..t + n].copy_from_slice(&i.px[(r * i.w) as usize..][..n]); } at += if down { i.h } else { i.w }; } drop(v);
    let jpg = files.iter().all(|f| ["jpg", "jpeg", "jfif", "heic", "heif", "avif"].iter().any(|e| is(ext(f), e))); flat(&mut px, if jpg { Some(0xffffff) } else { None }); let to = unique(&parent(&files[0]), &cat(&[stem(&files[0]), &u(" (joined)")]), if jpg { ".jpg" } else { ".png" }); let i = view::Img { w, h, iw: w, ih: h, px, gen: 0 };
    let ok = view::encode(&to, jpg, &i, [0, 0, w, h]); if !ok { DeleteFileW(lp(&to).as_ptr()); message("The picture could not be written."); } ok
}
/// The text in pictures, on the clipboard, one below the other.
pub unsafe fn words(files: &[W]) {
    let mut t: W = vec![]; for f in files { let Some(i) = view::decode(f, 6000, 6000, 0) else { continue }; match crate::ocr::read(i.w, i.h, &i.px) { None => { crate::ocr::missing(); return; } Some(w) => if !w.is_empty() { if !t.is_empty() { t.extend([13, 10, 13, 10]); } t.extend(w); } } }
    if t.is_empty() { return message("There is no text in it that Windows can read."); } crate::ui::clip_text(helper::window(), &t); let n = t.iter().filter(|&&c| c == 10).count() + 1; let short: W = t.iter().copied().take(600).collect(); message(&format!("Copied {} line(s):\n\n{}{}", n, s(&short), if t.len() > 600 { "..." } else { "" }));
}

// ---------------------------------------------------------------- names
/// The names a pattern stands for: `Week {01..10}`, `{a,b}`, several apart with ;. Nothing if it is not written right or gives more than 1000.
pub fn names(t: &str) -> Option<Vec<String>> {
    fn open(t: &str, out: &mut Vec<String>) -> Option<()> {
        let Some(a) = t.find('{') else { if t.contains('}') { return None; } out.push(String::from(t)); return if out.len() > 1000 { None } else { Some(()) } }; let b = a + t[a..].find('}')?; let (pre, mid, rest) = (&t[..a], &t[a + 1..b], &t[b + 1..]);
        if let Some((x, y)) = mid.split_once("..") { let (n, m): (i64, i64) = (x.trim().parse().ok()?, y.trim().parse().ok()?); if (n - m).abs() > 1000 { return None; } let w = if x.trim().starts_with('0') { x.trim().len() } else { 1 }; let mut i = n; loop { open(&format!("{}{:0w$}{}", pre, i, rest, w = w), out)?; if i == m { break; } i += if m > n { 1 } else { -1 }; } }
        else { for w in mid.split(',') { open(&format!("{}{}{}", pre, w.trim(), rest), out)?; } } Some(())
    }
    let mut out = vec![]; for p in t.split(';').map(|p| p.trim()).filter(|p| !p.is_empty()) { open(&p.replace('/', "\\"), &mut out)?; } out.dedup(); if out.is_empty() { None } else { Some(out) }
}
