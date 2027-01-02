//! A light text editor for notes, settings files and code. The text box is the one that is part of Windows; what this adds is that a file
//! comes back exactly as it was: its encoding, its line ends, and its place on the disk with all rights and links.
use crate::{glass::font, helper::add, ini, shape, rt::*, theme::{self, Colors}, ui::error_text};
use windows_sys::Win32::{Foundation::*, Globalization::*, Graphics::Gdi::*, Storage::FileSystem::*, System::{LibraryLoader::*, SystemInformation::GetLocalTime}, UI::{Controls::{*, Dialogs::*}, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

// The rich text box of msftedit.dll, as far as it is used here.
#[repr(C)] struct CHARRANGE { cpMin: i32, cpMax: i32 }
#[repr(C)] struct SETTEXTEX { flags: u32, codepage: u32 }
#[repr(C)] struct GETTEXTLENGTHEX { flags: u32, codepage: u32 }
#[repr(C, packed(4))] struct GETTEXTEX { cb: u32, flags: u32, codepage: u32, other: [usize; 2] }
#[repr(C)] struct CHARFORMATW { cbSize: u32, dwMask: u32, dwEffects: u32, yHeight: i32, yOffset: i32, crTextColor: u32, kind: [u8; 2], szFaceName: [u16; 32] }
const EM_EXGETSEL: u32 = WM_USER + 52; const EM_EXLIMITTEXT: u32 = WM_USER + 53; const EM_EXSETSEL: u32 = WM_USER + 55; const EM_SETBKGNDCOLOR: u32 = WM_USER + 67; const EM_SETCHARFORMAT: u32 = WM_USER + 68; const EM_SETEVENTMASK: u32 = WM_USER + 69; const EM_SETTARGETDEVICE: u32 = WM_USER + 72;
const EM_SETUNDOLIMIT: u32 = WM_USER + 82; const EM_REDO: u32 = WM_USER + 84; const EM_SETTEXTMODE: u32 = WM_USER + 89; const EM_GETTEXTEX: u32 = WM_USER + 94; const EM_GETTEXTLENGTHEX: u32 = WM_USER + 95; const EM_SETTEXTEX: u32 = WM_USER + 97;
const EN_SELCHANGE: u32 = 0x702; const ENM_CHANGE: u32 = 1; const ENM_SELCHANGE: u32 = 0x80000; const TM_PLAINTEXT: u32 = 1; const TM_MULTILEVELUNDO: u32 = 8; const TM_MULTICODEPAGE: u32 = 32; const SCF_DEFAULT: u32 = 0; const SCF_ALL: u32 = 4;
const CFM_COLOR: u32 = 0x4000_0000; const CFM_FACE: u32 = 0x2000_0000; const CFM_SIZE: u32 = 0x8000_0000; const GTL_PRECISE: u32 = 2; const GTL_NUMCHARS: u32 = 8; const ST_DEFAULT: u32 = 0;

const TEST: bool = cfg!(feature = "hidden-desktop-tests");
const MOST: u64 = 32 << 20;
#[derive(Clone, Copy, PartialEq)] pub enum Code { Utf8, Bom, Le, Be, Ansi }
use Code::*;
const CODES: [(Code, &str); 5] = [(Utf8, "UTF-8"), (Bom, "UTF-8 with mark"), (Le, "UTF-16"), (Be, "UTF-16 BE"), (Ansi, "ANSI")];
const ENDS: [(&str, &str); 3] = [("\r\n", "Windows lines"), ("\n", "Unix lines"), ("\r", "Old Mac lines")];
/// `wrap`: long lines continue below. `time`: of the file when it was read or written last. `starts`: where the lines begin.
struct Ed { h: HWND, t: HWND, find: HWND, repl: HWND, path: W, code: Code, end: usize, locked: bool, wrap: bool, bar: u8, exact: bool, size: i32, note: W, time: u64, told: u64, starts: Vec<u32>, stale: bool, dark: bool, k: Colors, dpi: i32, brush: HBRUSH, hits: Vec<(RECT, u32)>, follow: bool, size_was: u64 }
static mut E: *mut Ed = null_mut();
fn ed() -> &'static mut Ed { unsafe { &mut *E } }
unsafe fn send(h: HWND, m: u32, w: usize, l: isize) -> isize { SendMessageW(h, m, w, l) }

/// The text in `b`, how it was written, and with which line ends (and whether all are the same). Inside the editor a line ends with 13.
pub fn decode(b: &[u8]) -> (W, Code, usize, bool) {
    let (t, code) = match b { [0xEF, 0xBB, 0xBF, r @ ..] => (utf8(r), Bom), [0xFF, 0xFE, r @ ..] => (r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(), Le), [0xFE, 0xFF, r @ ..] => (r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect(), Be), _ => (utf8(b), if core::str::from_utf8(b).is_ok() { Utf8 } else { Ansi }) };
    let (mut n, mut o, mut i) = ([0usize; 3], Vec::with_capacity(t.len()), 0); while i < t.len() { let c = t[i]; if c == 13 && t.get(i + 1) == Some(&10) { n[0] += 1; i += 1; o.push(13); } else if c == 10 { n[1] += 1; o.push(13); } else { if c == 13 { n[2] += 1; } o.push(c); } i += 1; }
    let m = (0..3).rev().max_by_key(|&i| n[i]).unwrap_or(0); (o, code, if n[m] == 0 { 0 } else { m }, n.iter().filter(|&&c| c > 0).count() < 2)
}
/// Back to bytes; nothing if `code` has no signs for some of it.
pub fn encode(t: &[u16], code: Code, end: usize) -> Option<Vec<u8>> {
    let e = u(ENDS[end].0); let mut o: W = Vec::with_capacity(t.len() + t.len() / 30); for &c in t { if c == 13 { o.extend(&e); } else { o.push(c); } }
    Some(match code {
        Utf8 => String::from_utf16(&o).ok()?.into_bytes(), Bom => cat8(&[0xEF, 0xBB, 0xBF], String::from_utf16(&o).ok()?.as_bytes()), Le => cat8(&[0xFF, 0xFE], &o.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>()), Be => cat8(&[0xFE, 0xFF], &o.iter().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>()),
        Ansi => unsafe { if o.is_empty() { return Some(vec![]); } let mut lost = 0; let n = WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, o.as_ptr(), o.len() as i32, null_mut(), 0, null(), &mut lost); if n <= 0 || lost != 0 { return None; } let mut b = vec![0u8; n as usize]; WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, o.as_ptr(), o.len() as i32, b.as_mut_ptr(), n, null(), null_mut()); b },
    })
}
fn cat8(a: &[u8], b: &[u8]) -> Vec<u8> { let mut v = a.to_vec(); v.extend_from_slice(b); v }
unsafe fn about(p: &[u16]) -> Option<(u64, u64)> { let mut a: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(lp(p).as_ptr(), GetFileExInfoStandard, &mut a as *mut _ as _) == 0 || a.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 { return None; } Some(((a.ftLastWriteTime.dwHighDateTime as u64) << 32 | a.ftLastWriteTime.dwLowDateTime as u64, (a.nFileSizeHigh as u64) << 32 | a.nFileSizeLow as u64)) }
/// Writes over what is there, so that rights, links and marks of the file stay. Until that is done a second copy lies next to it.
pub unsafe fn store(p: &[u16], b: &[u8]) -> Result<(), u32> {
    let put = |p: &[u16], how: u32| -> Result<(), u32> { let h = CreateFileW(lp(p).as_ptr(), GENERIC_WRITE, FILE_SHARE_READ, null(), how, FILE_ATTRIBUTE_NORMAL, null_mut()); if h == INVALID_HANDLE_VALUE { return Err(GetLastError()); } let (mut at, mut ok) = (0, true); while at < b.len() && ok { let mut n = 0; ok = WriteFile(h, b[at..].as_ptr(), (b.len() - at) as u32, &mut n, null_mut()) != 0 && n > 0; at += n as usize; } ok = ok && SetEndOfFile(h) != 0; let e = GetLastError(); CloseHandle(h); if ok { Ok(()) } else { Err(e) } };
    if about(p).is_none() { return put(p, CREATE_NEW); } let spare = cat(&[p, &u(".feather-save")]);
    match put(&spare, CREATE_NEW) { Err(e) if e == ERROR_DISK_FULL || e == ERROR_HANDLE_DISK_FULL => { DeleteFileW(lp(&spare).as_ptr()); return Err(e); } Err(_) => return put(p, OPEN_EXISTING), Ok(()) => {} }
    let r = put(p, OPEN_EXISTING); if r.is_ok() || about(p).is_some_and(|a| a.1 == 0) && MoveFileExW(lp(&spare).as_ptr(), lp(p).as_ptr(), MOVEFILE_REPLACE_EXISTING) != 0 { DeleteFileW(lp(&spare).as_ptr()); return Ok(()); }
    // Nothing was written yet if it could not even be opened.
    if matches!(r, Err(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)) { DeleteFileW(lp(&spare).as_ptr()); } r
}

unsafe fn text() -> W { let l = GETTEXTLENGTHEX { flags: GTL_NUMCHARS | GTL_PRECISE, codepage: 1200 }; let n = send(ed().t, EM_GETTEXTLENGTHEX, &l as *const _ as usize, 0).max(0) as usize; let mut b = vec![0u16; n + 1]; let mut g: GETTEXTEX = zeroed(); g.cb = (b.len() * 2) as u32; g.codepage = 1200; let n = send(ed().t, EM_GETTEXTEX, &mut g as *mut _ as usize, b.as_mut_ptr() as isize).max(0) as usize; b.truncate(n); b }
unsafe fn put(t: &[u16]) { let t = z(t); let s = SETTEXTEX { flags: ST_DEFAULT, codepage: 1200 }; send(ed().t, EM_SETTEXTEX, &s as *const _ as usize, t.as_ptr() as isize); }
unsafe fn sel() -> (i32, i32) { let mut c: CHARRANGE = zeroed(); send(ed().t, EM_EXGETSEL, 0, &mut c as *mut _ as isize); (c.cpMin, c.cpMax) }
unsafe fn pick(a: i32, b: i32) { let c = CHARRANGE { cpMin: a, cpMax: b }; send(ed().t, EM_EXSETSEL, 0, &c as *const _ as isize); send(ed().t, EM_SCROLLCARET, 0, 0); }
unsafe fn changed() -> bool { send(ed().t, EM_GETMODIFY, 0, 0) != 0 }
unsafe fn say(t: &str) { ed().note = u(t); SetTimer(ed().h, 2, 6000, None); strip(); }
unsafe fn strip() { let mut r = zeroed(); GetClientRect(ed().h, &mut r); r.top = r.bottom - px(28); InvalidateRect(ed().h, &r, 0); }
unsafe fn name() -> W { let s = ed(); if s.path.is_empty() { u("New text") } else { base(&s.path).to_vec() } }
unsafe fn title() { let t = cat(&[if changed() { &[0x25CF, 32] } else { &[] }, &name(), &[0]]); let mut b = [0u16; 300]; let n = GetWindowTextW(ed().h, b.as_mut_ptr(), 300) as usize; if b[..n] != t[..t.len() - 1] { SetWindowTextW(ed().h, t.as_ptr()); } }
fn px(v: i32) -> i32 { v * ed().dpi / 96 }
unsafe fn colours() {
    let s = ed(); let mut f: CHARFORMATW = zeroed(); f.cbSize = size_of::<CHARFORMATW>() as u32; f.dwMask = CFM_COLOR | CFM_FACE | CFM_SIZE; f.crTextColor = s.k.text; f.yHeight = s.size * 20; for (a, b) in f.szFaceName.iter_mut().zip(u("Consolas")) { *a = b; }
    send(s.t, EM_SETBKGNDCOLOR, 0, s.k.bg as isize); send(s.t, EM_SETCHARFORMAT, SCF_DEFAULT as usize, &f as *const _ as isize); send(s.t, EM_SETCHARFORMAT, SCF_ALL as usize, &f as *const _ as isize);
}
unsafe fn load(p: &[u16]) -> bool {
    let s = ed(); let Some((time, size)) = about(p) else { return false }; if size > MOST { warn(&format!("This file is too large for the editor ({}).", size_text(size))); return false; }
    let Some(b) = crate::fs::read(p, MOST as usize) else { warn(&String::from_utf16_lossy(&error_text(GetLastError()))); return false }; let (t, code, end, same) = decode(&b); if t.contains(&0) { warn("This is not a text file."); return false; }
    send(s.t, EM_SETREADONLY, 0, 0); put(&t); colours(); send(s.t, EM_EMPTYUNDOBUFFER, 0, 0); send(s.t, EM_SETMODIFY, 0, 0); (s.path, s.code, s.end, s.time, s.told, s.stale) = (p.to_vec(), code, end, time, 0, true); pick(0, 0);
    // Whatever the text box can't hold would be lost when saving.
    s.locked = text() != t || code == Ansi && encode(&t, Ansi, end).is_none_or(|e| same && e != b) || matches!(code, Le | Be) && b.len() % 2 != 0; if s.locked { send(s.t, EM_SETREADONLY, 1, 0); say("Only for reading: this file has signs the editor could not write back"); } else if !same { say(&format!("Mixed line ends: saving makes them all {}", ENDS[end].1)); } else { s.note = vec![]; }
    title(); strip(); SetTimer(s.h, 1, 20, None); true
}
unsafe fn warn(t: &str) { MessageBoxW(ed().h, uz(t).as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND); }
/// Windows' own window for picking a file. Its library is loaded only now.
unsafe fn ask_file(save: bool) -> Option<W> { let n = if !save { vec![] } else if ed().path.is_empty() { u("New text.txt") } else { ed().path.clone() }; pick_file(ed().h, save, &n, "All files\0*.*\0Text\0*.txt;*.md;*.log;*.ini\0\0") }
pub unsafe fn pick_file(owner: HWND, save: bool, n: &[u16], kinds: &str) -> Option<W> {
    let t = env("FEATHER_ASKED"); if TEST && !t.is_empty() { return Some(t); } let m = LoadLibraryExW(uz("comdlg32.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let f = GetProcAddress(m, if save { b"GetSaveFileNameW\0".as_ptr() } else { b"GetOpenFileNameW\0".as_ptr() })?;
    let mut b = vec![0u16; 2048]; b[..n.len().min(2000)].copy_from_slice(&n[..n.len().min(2000)]); let kinds: W = u(kinds); let mut o: OPENFILENAMEW = zeroed(); o.lStructSize = size_of::<OPENFILENAMEW>() as u32; o.hwndOwner = owner; o.lpstrFilter = kinds.as_ptr(); o.lpstrFile = b.as_mut_ptr(); o.nMaxFile = 2048; let txt = uz("txt"); o.lpstrDefExt = txt.as_ptr();
    o.Flags = OFN_EXPLORER | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | if save { OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST } else { OFN_FILEMUSTEXIST }; if core::mem::transmute::<_, unsafe extern "system" fn(*mut OPENFILENAMEW) -> i32>(f)(&mut o) != 0 { Some(cut(&b).to_vec()) } else { None }
}
/// False if nothing was saved.
unsafe fn save(other: bool) -> bool {
    let s = ed(); if s.locked && !other { say("Only for reading"); return false; } let (to, new) = if other || s.path.is_empty() { match ask_file(true) { Some(p) => { let n = !eqi(&p, &s.path); (p, n) } None => return false } } else { (s.path.clone(), false) };
    if !new && about(&to).is_some_and(|a| a.0 != s.time) && MessageBoxW(s.h, uz("Another program has changed this file since you opened it. Replace it with your text?").as_ptr(), uz("Feather").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES { return false; }
    let t = text(); let mut b = encode(&t, s.code, s.end); if b.is_none() && s.code == Ansi { s.code = Utf8; b = encode(&t, Utf8, s.end); say("Saved as UTF-8: the old encoding has no signs for some of this"); } let Some(b) = b else { warn("The text has a broken sign that can't be saved in this encoding. Choose UTF-16 in the menu."); return false };
    if let Err(e) = store(&to, &b) { warn(&format!("Could not save {}. {}", String::from_utf16_lossy(base(&to)), String::from_utf16_lossy(&error_text(e)))); return false; }
    s.path = to; s.time = about(&s.path).map_or(0, |a| a.0); send(s.t, EM_SETMODIFY, 0, 0); if s.note.is_empty() || new { say("Saved"); } title(); true
}
/// Asks about unsaved text; true: go on.
unsafe fn leave() -> bool { if !changed() { return true; } match MessageBoxW(ed().h, uz(&format!("Save the changes to {}?", String::from_utf16_lossy(&name()))).as_ptr(), uz("Feather").as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION) { IDYES => save(false), IDNO => true, _ => false } }
/// Reads a file again that has become longer, and goes to its end.
unsafe fn grown() { let s = ed(); if s.path.is_empty() || changed() { return; } let now = about(&s.path); if let Some(a) = now.filter(|a| (a.0, a.1) != (s.time, s.size_was)) { let p = s.path.clone(); if a.1 <= MOST && load(&p) { s.size_was = a.1; pick(i32::MAX, i32::MAX); } } }
unsafe fn outside() {
    let s = ed(); if s.path.is_empty() { return; } let now = about(&s.path).map_or(0, |a| a.0); if now == s.time || now == s.told { return; } s.told = now; if now == 0 { say("The file is gone. Ctrl+S writes it again"); return; }
    if changed() { say("Another program has changed the file. Ctrl+R reads it again"); } else { let (a, b) = sel(); let p = s.path.clone(); let y = send(s.t, EM_GETFIRSTVISIBLELINE, 0, 0); if load(&p) { pick(a, b); let n = send(s.t, EM_GETFIRSTVISIBLELINE, 0, 0); send(s.t, EM_LINESCROLL, 0, y - n); say("Read again: another program has changed the file"); } }
}

unsafe fn word(h: HWND) -> W { let n = GetWindowTextLengthW(h) as usize; let mut b = vec![0u16; n + 1]; let n = GetWindowTextW(h, b.as_mut_ptr(), n as i32 + 1) as usize; b.truncate(n); b }
fn same(a: &[u16], b: &[u16], exact: bool) -> bool { if exact { a == b } else { eqi(a, b) } }
fn next(t: &[u16], q: &[u16], from: usize, exact: bool) -> Option<usize> { if q.is_empty() || q.len() > t.len() { return None; } let c = lower(q[0]); (from..=t.len() - q.len()).find(|&i| lower(t[i]) == c && same(&t[i..i + q.len()], q, exact)) }
unsafe fn seek(back: bool) {
    let s = ed(); let q = word(s.find); if q.is_empty() { return; } if q[0] == 58 { let n = num(&q[1..]).max(1) as usize; starts(); let n = n.min(s.starts.len()); let a = s.starts[n - 1] as i32; pick(a, a); return; }
    let t = text(); let (a, b) = sel(); let r = if back { (0..a as usize).rev().find(|&i| i + q.len() <= t.len() && same(&t[i..i + q.len()], &q, s.exact)).or_else(|| (0..(t.len() + 1).saturating_sub(q.len())).rev().find(|&i| same(&t[i..i + q.len()], &q, s.exact))) } else { next(&t, &q, if a == b { a } else { a + 1 } as usize, s.exact).or_else(|| next(&t, &q, 0, s.exact)) };
    match r { Some(i) => { pick(i as i32, (i + q.len()) as i32); if !s.note.is_empty() { s.note = vec![]; strip(); } } None => { say("Not found"); windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0); } }
}
unsafe fn swap(all: bool) {
    let s = ed(); if s.locked { return; } let (q, r) = (word(s.find), word(s.repl)); if q.is_empty() || q[0] == 58 { return; } let t = text(); let (a, b) = sel(); let (a, b) = (a as usize, (b as usize).min(t.len()));
    if !all { if same(&t[a.min(b)..b], &q, s.exact) { send(s.t, EM_REPLACESEL, 1, z(&r).as_ptr() as isize); } seek(false); return; }
    let (mut o, mut i, mut n) = (Vec::with_capacity(t.len()), 0, 0); while let Some(k) = next(&t, &q, i, s.exact) { o.extend_from_slice(&t[i..k]); o.extend_from_slice(&r); i = k + q.len(); n += 1; } if n == 0 { say("Not found"); return; } o.extend_from_slice(&t[i..]);
    // In one piece, so that one Ctrl+Z takes all of it back.
    send(s.t, WM_SETREDRAW, 0, 0); pick(0, -1); send(s.t, EM_REPLACESEL, 1, z(&o).as_ptr() as isize); pick(a.min(o.len()) as i32, a.min(o.len()) as i32); send(s.t, WM_SETREDRAW, 1, 0); InvalidateRect(s.t, null(), 1); say(&format!("{} replaced", n));
}
/// Changes what is marked, or everything if nothing is; in one piece, so that one Ctrl+Z takes it back.
unsafe fn tidy(id: u32) {
    let s = ed(); let t = text(); let n = t.len(); let (a, b) = sel(); let (mut a, mut b) = ((a.max(0) as usize).min(n), (b.max(0) as usize).min(n)); if id == 82 { let t = if a < b { &t[a..b] } else { &t[..] }; say(&shape::count(t)); return; } if s.locked { say("Only for reading"); return; }
    let first = |i: usize| t[..i].iter().rposition(|&c| c == 13).map_or(0, |i| i + 1); let last = |i: usize| t[i..].iter().position(|&c| c == 13).map_or(n, |k| i + k); let (x, y);
    let new = if (83..=86).contains(&id) {
        // Whole lines; one that is only touched by the end of what is marked does not count.
        let (p, q) = (first(a), last(if b > a && t[b - 1] == 13 { b - 1 } else { b })); match id {
            83 => { let o = cat(&[&t[p..q], &[13], &t[p..q]]); let d = q - p + 1; (x, y) = (a + d, b + d); (a, b) = (p, q); o }
            84 => { if p == 0 { return; } let w = first(p - 1); let d = p - w; (x, y) = (a - d, b - d); let o = cat(&[&t[p..q], &[13], &t[w..p - 1]]); (a, b) = (w, q); o }
            85 => { if q == n { return; } let w = last(q + 1); let d = w - q; (x, y) = (a + d, b + d); let o = cat(&[&t[q + 1..w], &[13], &t[p..q]]); (a, b) = (p, w); o }
            _ => { (a, b) = if q < n { (p, q + 1) } else { (p.saturating_sub(1), q) }; (x, y) = (p.min(n - (b - a)), p.min(n - (b - a))); vec![] }
        }
    } else {
        let all = a == b; let was = a; if all { (a, b) = (0, n); } else if shape::lines(id) { a = first(a); if t[b - 1] != 13 { b = last(b); } } let Some(o) = shape::shape(id, &t[a..b]) else { say(match id { 80 | 81 => "This is not valid JSON", 94 => "This is not a web address in this form", _ => "This is not Base64 of a text" }); return }; if o == t[a..b] { say("Nothing to change"); return; } (x, y) = if all { (was.min(o.len()), was.min(o.len())) } else { (a, a + o.len()) }; o
    };
    send(s.t, WM_SETREDRAW, 0, 0); pick(a as i32, b as i32); send(s.t, EM_REPLACESEL, 1, z(&new).as_ptr() as isize); pick(x as i32, y as i32); send(s.t, WM_SETREDRAW, 1, 0); InvalidateRect(s.t, null(), 1);
}
unsafe fn starts() { let s = ed(); if s.stale { s.stale = false; s.starts.clear(); s.starts.push(0); let t = text(); s.starts.extend(t.iter().enumerate().filter(|c| *c.1 == 13).map(|c| c.0 as u32 + 1)); } }
/// `n`: 0 hides the search strip, 1 shows it, 2 with replacing.
unsafe fn bar(n: u8, with: Option<&str>) {
    let s = ed(); s.bar = n; if n > 0 { match with { Some(t) => { SetWindowTextW(s.find, uz(t).as_ptr()); } None => { let (a, b) = sel(); if b > a && b - a < 200 { let t = text(); let t = &t[a as usize..(b as usize).min(t.len())]; if !t.contains(&13) { SetWindowTextW(s.find, z(t).as_ptr()); } } } } }
    ShowWindow(s.find, if n > 0 { SW_SHOW } else { SW_HIDE }); ShowWindow(s.repl, if n > 1 { SW_SHOW } else { SW_HIDE }); place(); if n > 0 { SetFocus(s.find); send(s.find, EM_SETSEL, if with.is_some() { usize::MAX } else { 0 }, -1); } else { SetFocus(s.t); } InvalidateRect(s.h, null(), 0);
}
unsafe fn place() { let s = ed(); let mut r: RECT = zeroed(); GetClientRect(s.h, &mut r); let top = if s.bar > 0 { px(44) } else { 0 }; MoveWindow(s.t, px(8), top + px(4), r.right - px(8), r.bottom - top - px(32), 1); MoveWindow(s.find, px(22), px(13), px(210), px(20), 1); MoveWindow(s.repl, px(266), px(13), px(190), px(20), 1); }
const ACTS: [(u32, &str); 22] = [(1, "New\tCtrl+N"), (2, "Open...\tCtrl+O"), (3, "Save\tCtrl+S"), (4, "Save as...\tCtrl+Shift+S"), (5, "Read again\tCtrl+R"), (0, ""), (10, "Undo\tCtrl+Z"), (11, "Redo\tCtrl+Y"), (12, "Cut\tCtrl+X"), (13, "Copy\tCtrl+C"), (14, "Paste\tCtrl+V"), (15, "Select all\tCtrl+A"), (0, ""),
    (20, "Find...\tCtrl+F"), (21, "Replace...\tCtrl+H"), (22, "Go to line...\tCtrl+G"), (23, "Date and time\tF5"), (0, ""), (30, "Wrap long lines\tAlt+Z"), (31, "Larger\tCtrl++"), (32, "Smaller\tCtrl+-"), (33, "Follow a file that grows")];
unsafe fn menu(x: i32, y: i32, what: u8) {
    let s = ed(); let m = CreatePopupMenu(); if what != 1 && what != 2 { for (i, t) in ACTS { add(m, i, t); } CheckMenuItem(m, 30, if s.wrap { MF_CHECKED } else { 0 }); CheckMenuItem(m, 33, if s.follow { MF_CHECKED } else { 0 }); add(m, 0, ""); }
    let sub = |from: u32, v: &mut dyn Iterator<Item = (&str, bool)>, to: HMENU| for (i, (t, on)) in v.enumerate() { add(to, from + i as u32, t); if on { CheckMenuItem(to, from + i as u32, MF_CHECKED); } };
    if what == 1 { sub(40, &mut CODES.iter().map(|c| (c.1, c.0 == s.code)), m); } else if what == 2 { sub(50, &mut ENDS.iter().enumerate().map(|(i, e)| (e.1, i == s.end)), m); } else { let a = CreatePopupMenu(); sub(40, &mut CODES.iter().map(|c| (c.1, c.0 == s.code)), a); AppendMenuW(m, MF_POPUP, a as usize, uz("Save as encoding").as_ptr()); let a = CreatePopupMenu(); sub(50, &mut ENDS.iter().enumerate().map(|(i, e)| (e.1, i == s.end)), a); AppendMenuW(m, MF_POPUP, a as usize, uz("Save with line ends").as_ptr()); let a = CreatePopupMenu(); for (i, t) in shape::ACTS { add(a, i, t); } AppendMenuW(m, MF_POPUP, a as usize, uz("Change the text").as_ptr()); }
    let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, s.h, null()) as u32; DestroyMenu(m); act(id);
}
unsafe fn act(id: u32) {
    let s = ed(); let f = GetFocus(); let f = if f == s.find || f == s.repl { f } else { s.t };
    match id {
        1 => { crate::shell::launch(&mut cat(&[&[34], &exe(), &u("\" --edit"), &[0]])); } 2 => if leave() { if let Some(p) = ask_file(false) { load(&p); } } 3 => { save(false); } 4 => { save(true); } 5 => if !s.path.is_empty() && leave() { let p = s.path.clone(); load(&p); },
        10 => { send(f, EM_UNDO, 0, 0); } 11 => { send(f, EM_REDO, 0, 0); } 12 => { send(f, WM_CUT, 0, 0); } 13 => { send(f, WM_COPY, 0, 0); } 14 => { send(f, WM_PASTE, 0, 0); } 15 => { if f == s.t { let c = CHARRANGE { cpMin: 0, cpMax: -1 }; send(f, EM_EXSETSEL, 0, &c as *const _ as isize); } else { send(f, EM_SETSEL, 0, -1); } }
        20 => bar(1, None), 21 => bar(2, None), 22 => bar(1, Some(":")), 24 => seek(false), 25 => seek(true), 26 => swap(false), 27 => swap(true), 29 => bar(0, None), 28 => { s.exact = !s.exact; InvalidateRect(s.h, null(), 0); }
        23 => { let mut t = zeroed(); GetLocalTime(&mut t); let (mut a, mut b) = ([0u16; 80], [0u16; 80]); GetTimeFormatEx(null(), TIME_NOSECONDS, &t, null(), a.as_mut_ptr(), 80); GetDateFormatEx(null(), DATE_SHORTDATE, &t, null(), b.as_mut_ptr(), 80, null()); send(s.t, EM_REPLACESEL, 1, cat(&[cut(&a), &[32], cut(&b), &[0]]).as_ptr() as isize); }
        30 => { s.wrap = !s.wrap; send(s.t, EM_SETTARGETDEVICE, 0, !s.wrap as isize); ini::save("edit.ini", &[("wrap", u(if s.wrap { "1" } else { "0" })), ("size", u(&format!("{}", s.size)))]); }
        31 | 32 => { let n = (s.size + if id == 31 { 1 } else { -1 }).clamp(6, 40); if n != s.size { s.size = n; let m = changed(); colours(); send(s.t, EM_SETMODIFY, m as usize, 0); ini::save("edit.ini", &[("wrap", u(if s.wrap { "1" } else { "0" })), ("size", u(&format!("{}", n)))]); } }
        70..=86 | 90..=96 => tidy(id), 33 => { s.follow = !s.follow; if s.follow { SetTimer(s.h, 4, 1000, None); say("Following: new lines at the end show up by themselves"); pick(i32::MAX, i32::MAX); } else { KillTimer(s.h, 4); say("No longer following"); } }
        40..=44 | 50..=52 => { if s.locked { return; } if id < 50 { s.code = CODES[id as usize - 40].0; } else { s.end = id as usize - 50; } send(s.t, EM_SETMODIFY, 1, 0); title(); strip(); } _ => {}
    }
}
unsafe fn paint(dc: HDC) {
    let s = ed(); let k = &s.k; let mut c: RECT = zeroed(); GetClientRect(s.h, &mut c); SetBkMode(dc, TRANSPARENT as i32); SelectObject(dc, font(px(12), 400) as _); s.hits.clear(); let fill = |r: RECT, c: u32| { SetDCBrushColor(dc, c); FillRect(dc, &r, GetStockObject(DC_BRUSH) as _); }; let rc = |left, top, right, bottom| RECT { left, top, right, bottom };
    fill(rc(0, 0, c.right, c.bottom - px(28)), k.bg);
    let mut put = |t: &[u16], x: i32, r: i32, y: i32, h: i32, id: u32, hi: bool| -> i32 { let mut z: SIZE = zeroed(); GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32, &mut z); let w = z.cx + px(20); let x = if r > 0 { r - w } else { x }; let mut q = rc(x, y, x + w, y + h); if hi { fill(rc(q.left + px(2), q.top + px(3), q.right - px(2), q.bottom - px(3)), k.sel); } SetTextColor(dc, if id > 0 { k.text } else { k.dim }); if id > 0 { s.hits.push((q, id)); } DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut q, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX); if r > 0 { x } else { x + w } };
    if s.bar > 0 { fill(rc(0, 0, c.right, px(44)), k.panel); for (a, b, on) in [(14, 240, true), (258, 464, s.bar > 1)] { if on { fill(rc(px(a), px(8), px(b), px(36)), k.field); } } let mut x = px(if s.bar > 1 { 466 } else { 242 }); if s.bar > 1 { x = put(&u("Replace"), x, 0, px(8), px(28), 26, false); x = put(&u("All"), x, 0, px(8), px(28), 27, false); } x = put(&[0x2191], x, 0, px(8), px(28), 25, false); x = put(&[0x2193], x, 0, px(8), px(28), 24, false); x = put(&u("Aa"), x, 0, px(8), px(28), 28, s.exact); put(&[0x2715], x, 0, px(8), px(28), 29, false); }
    let y = c.bottom - px(28); fill(rc(0, y, c.right, c.bottom), k.panel); let h = px(28); starts(); let (a, b) = sel(); let n = s.starts.partition_point(|&p| p as i32 <= b).max(1); let mut x = put(&u("\u{2261}"), px(4), 0, y, h, 60, false); x = put(&u(&format!("Line {} of {}, column {}{}", n, s.starts.len(), b - s.starts[n - 1] as i32 + 1, if b > a { format!("   {} selected", b - a) } else { String::new() })), x, 0, y, h, 0, false);
    let r = put(&u(ENDS[s.end].1), 0, c.right - px(6), y, h, 62, false); let r = put(&u(CODES.iter().find(|q| q.0 == s.code).map_or("", |q| q.1)), 0, r, y, h, 61, false); if !s.note.is_empty() && r > x { let mut q = rc(x + px(8), y, r, c.bottom); SetTextColor(dc, k.accent); DrawTextW(dc, s.note.as_ptr(), s.note.len() as i32, &mut q, DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS); }
}
unsafe fn theme_now() { let s = ed(); s.dark = theme::system_dark(); s.k = theme::colors(s.dark, false); theme::apply(s.h, s.dark); for h in [s.t, s.find, s.repl] { theme::control(h, s.dark, "DarkMode_Explorer"); } if !s.brush.is_null() { DeleteObject(s.brush as _); } s.brush = CreateSolidBrush(s.k.field); for h in [s.find, s.repl] { send(h, WM_SETFONT, font(px(13), 400) as usize, 1); } }
/// Keys that belong to the editor, whichever box has the keyboard.
unsafe fn key(k: u16, on: HWND) -> bool {
    let d = |k: u16| GetKeyState(k as i32) < 0; let (c, sh, alt) = (d(VK_CONTROL), d(VK_SHIFT), d(VK_MENU)); let s = ed(); let find = on == s.find || on == s.repl;
    let id = match (k, c, sh, alt) { (0x4E, true, _, false) => 1, (0x4F, true, _, false) => 2, (0x53, true, false, false) => 3, (0x53, true, true, false) => 4, (0x52, true, _, false) => 5, (0x46, true, _, false) => 20, (0x48, true, _, false) => 21, (0x47, true, _, false) => 22, (VK_F3, _, sh, false) => if s.bar == 0 && word(s.find).is_empty() { 20 } else if sh { 25 } else { 24 }, (VK_F5, ..) => 23, (0x5A, false, _, true) => 30, (0x55, true, sh, false) if !find => if sh { 70 } else { 71 }, (0x44, true, false, false) if !find => 83, (VK_UP, false, false, true) if !find => 84, (VK_DOWN, false, false, true) if !find => 85, (0x4B, true, true, false) if !find => 86, (VK_OEM_PLUS | VK_ADD, true, ..) => 31, (VK_OEM_MINUS | VK_SUBTRACT, true, ..) => 32,
        // The text box has keys of its own for these that make no sense in plain text.
        (0x45 | 0x4A | 0x4C | 0x31 | 0x32 | 0x35, true, _, false) if !find => return true,
        (0x57, true, _, false) => { PostMessageW(s.h, WM_CLOSE, 0, 0); return true; } (VK_ESCAPE, ..) if s.bar > 0 => { bar(0, None); return true; } (0x41, true, _, false) if find => 15, (VK_TAB, false, ..) if find => { SetFocus(if on == s.find && s.bar > 1 { s.repl } else { s.find }); return true; } (VK_RETURN, c, sh, false) if find => if on == s.repl { if c { 27 } else { 26 } } else if sh { 25 } else { 24 }, _ => return false };
    act(id); if id == 24 && find && word(s.find).first() == Some(&58) { bar(0, None); } true
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if E.is_null() || ed().t.is_null() { return DefWindowProcW(h, m, w, l); } let s = ed();
    match m {
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let to = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let dc = CreateCompatibleDC(to); let b = CreateCompatibleBitmap(to, c.right.max(1), c.bottom.max(1)); let old = SelectObject(dc, b as _); paint(dc); BitBlt(to, 0, 0, c.right, c.bottom, dc, 0, 0, SRCCOPY); SelectObject(dc, old); DeleteObject(b as _); DeleteDC(dc); EndPaint(h, &ps); }
        WM_ERASEBKGND => return 1, WM_SIZE => { place(); InvalidateRect(h, null(), 0); } WM_SETFOCUS => { SetFocus(if s.bar > 0 { s.find } else { s.t }); } WM_ACTIVATE => { if w & 0xffff != 0 { SetTimer(h, 3, 50, None); } return DefWindowProcW(h, m, w, l); }
        WM_CTLCOLOREDIT => { SetTextColor(w as _, s.k.text); SetBkColor(w as _, s.k.field); return s.brush as isize; }
        WM_COMMAND if (w >> 16) as u32 == EN_CHANGE && l as HWND == s.t => { s.stale = true; SetTimer(h, 1, 120, None); } WM_COMMAND if l == 0 => act(w as u32 & 0xffff),
        WM_NOTIFY => { let n = &*(l as *const NMHDR); if n.code == EN_SELCHANGE { SetTimer(h, 1, 30, None); } }
        WM_TIMER if w == 4 => grown(), WM_TIMER => { KillTimer(h, w); match w { 1 => { title(); strip(); } 2 => { s.note = vec![]; strip(); } _ => outside() } }
        WM_LBUTTONUP => { let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); if let Some(&(r, id)) = s.hits.iter().find(|(r, _)| crate::glass::inside(r, x, y)) { match id { 60..=62 => { let mut p = POINT { x: r.left, y: r.top }; ClientToScreen(h, &mut p); menu(p.x, p.y, (id - 60) as u8); } _ => act(id) } } }
        WM_CONTEXTMENU => { let (mut x, mut y) = (l as i16 as i32, (l >> 16) as i16 as i32); if l == -1 { let mut r = zeroed(); GetWindowRect(s.t, &mut r); x = r.left + px(40); y = r.top + px(40); } menu(x, y, 0); }
        WM_GETMINMAXINFO => { let i = &mut *(l as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: px(420), y: px(220) }; }
        WM_SETTINGCHANGE => { if theme::system_dark() != s.dark { let m = changed(); theme_now(); colours(); send(s.t, EM_SETMODIFY, m as usize, 0); InvalidateRect(h, null(), 0); } }
        WM_DPICHANGED => { let r = &*(l as *const RECT); s.dpi = (w & 0xffff) as i32; SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); theme_now(); place(); }
        WM_DROPFILES => { let v = crate::ui::dropped(w as _); windows_sys::Win32::UI::Shell::DragFinish(w as _); if let Some(p) = v.first() { if leave() { load(p); } } }
        WM_QUERYENDSESSION => return leave() as isize, WM_CLOSE => if leave() { DestroyWindow(h); }, WM_DESTROY => PostQuitMessage(0), _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// Whether "Edit text" is offered for a file.
pub fn takes(p: &[u16]) -> bool { let e = low(ext(p)); let e = String::from_utf16_lossy(&e); ["txt", "md", "log", "ini", "cfg", "conf", "csv", "tsv", "srt", "nfo", "reg", "bat", "cmd", "ps1", "psm1", "inf", "env", "gitignore", "properties", "svg", "xaml", "tex", "me"].contains(&&*e) || crate::fs::KINDS.iter().any(|k| k.0 == "code" && k.1.split(' ').any(|x| x == e)) }
pub unsafe fn open(p: &[u16]) { crate::shell::launch(&mut cat(&[&[34], &exe(), &u("\" --edit \""), p, &[34, 0]])); }
/// `--edit [file]`
pub unsafe fn run(p: &[u16]) {
    if LoadLibraryExW(uz("msftedit.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32).is_null() { return; } let hi = GetModuleHandleW(null()); let c = uz("FeatherEdit"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.hInstance = hi; wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); wc.hIcon = LoadIconW(hi, 1 as _); RegisterClassW(&wc);
    let mut pt = zeroed(); GetCursorPos(&mut pt); let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut i); let r = i.rcWork;
    let win = CreateWindowExW(0, c.as_ptr(), null(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, r.left, r.top, 400, 300, null_mut(), null_mut(), hi, null()); if win.is_null() { return; } let dpi = GetDpiForWindow(win) as i32; let (w, h) = ((820 * dpi / 96).min(r.right - r.left), (620 * dpi / 96).min(r.bottom - r.top)); SetWindowPos(win, null_mut(), r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) / 2, w, h, SWP_NOZORDER);
    let box_ = |c: &str, s: u32| CreateWindowExW(0, uz(c).as_ptr(), null(), WS_CHILD | s, 0, 0, 10, 10, win, null_mut(), hi, null()); let set = ini::load("edit.ini"); let get = |k: &str| set.iter().find(|x| x.0 == k).map(|x| num(&x.1));
    // 8: no dragging of its own, so that files dropped here arrive at the window.
    let one = ES_AUTOHSCROLL as u32; let t = box_("RICHEDIT50W", WS_VISIBLE | WS_VSCROLL | WS_HSCROLL | (ES_MULTILINE | ES_NOHIDESEL | ES_AUTOVSCROLL | 8) as u32); if t.is_null() { return; }
    E = Box::into_raw(Box::new(Ed { h: win, t, find: box_("EDIT", one), repl: box_("EDIT", one), path: vec![], code: Utf8, end: 0, locked: false, wrap: get("wrap") != Some(0), bar: 0, exact: false, size: get("size").unwrap_or(11).clamp(6, 40) as i32, note: vec![], time: 0, told: 0, starts: vec![0], stale: true, follow: false, size_was: 0, dark: false, k: theme::DARK, dpi, brush: null_mut(), hits: vec![] })); let s = ed();
    send(t, EM_SETTEXTMODE, (TM_PLAINTEXT | TM_MULTILEVELUNDO | TM_MULTICODEPAGE) as usize, 0); send(t, EM_EXLIMITTEXT, 0, (MOST * 2) as isize); send(t, EM_SETUNDOLIMIT, 500, 0); send(t, EM_SETTARGETDEVICE, 0, !s.wrap as isize); theme_now(); colours(); send(t, EM_SETEVENTMASK, 0, (ENM_CHANGE | ENM_SELCHANGE) as isize); send(t, EM_SETMODIFY, 0, 0);
    windows_sys::Win32::UI::Shell::DragAcceptFiles(win, 1); if !p.is_empty() && about(p).is_some() { if !load(p) { return; } } else if !p.is_empty() { s.path = p.to_vec(); say("A new file: it is written when you save"); } title(); place(); ShowWindow(win, SW_SHOWNORMAL); SetForegroundWindow(win); SetFocus(t);
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { if (m.message == WM_KEYDOWN || m.message == WM_SYSKEYDOWN) && key(m.wParam as u16, m.hwnd) { continue; } if m.message == WM_CHAR && (m.hwnd == s.find || m.hwnd == s.repl) && matches!(m.wParam, 9 | 13 | 27) { continue; } TranslateMessage(&m); DispatchMessageW(&m); }
}
