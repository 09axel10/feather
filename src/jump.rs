//! What a program itself offers in the menu of its taskbar button, such as "New window": Windows keeps that in a file per program.
//! Read by a process of its own, which hands the lines over through a pipe and ends.
use crate::{bar, fs, rt::*};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, Pipes::*, Threading::*}, UI::Shell::*};
use windows_sys::{core::GUID, Win32::Foundation::PROPERTYKEY};

/// What the line says, the program, and what it is started with.
pub type Line = (W, W, W);
const LINK: GUID = guid(0x00021401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// The name of a program's file: a checksum of its id.
fn name(id: &[u16]) -> W {
    let mut r = !0u64; for c in String::from_utf16_lossy(id).to_uppercase().encode_utf16() { for b in c.to_le_bytes() { r ^= b as u64; for _ in 0..8 { r = if r & 1 != 0 { (r >> 1) ^ 0x92C6_4265_D321_39A4 } else { r >> 1 }; } } } u(&format!("{:x}.customDestinations-ms", r))
}
/// Programs without an id of their own go by their path, with Windows' folders written as ids.
fn known(id: &[u16]) -> W {
    for (v, g) in [("ProgramFiles(x86)", "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"), ("ProgramFiles", "{6D809377-6AF0-444B-8957-A3773F02200E}"), ("SystemRoot", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}")] {
        let d = env(v); let d = if v == "SystemRoot" { let s = join(&d, &u("System32")); if id.len() > s.len() && eqi(&id[..s.len()], &s) { return cat(&[&u("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"), &id[s.len()..]]); } d } else { d };
        if !d.is_empty() && id.len() > d.len() && id[d.len()] == 92 && eqi(&id[..d.len()], &d) { return cat(&[&u(g), &id[d.len()..]]); }
    } id.to_vec()
}
unsafe fn read(id: &[u16]) -> Vec<Line> {
    const STREAM: GUID = guid(0x00000109, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]); const ILINK: GUID = guid(0x000214F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    let mut out: Vec<Line> = vec![]; let dir = join(&env("APPDATA"), &u("Microsoft\\Windows\\Recent\\CustomDestinations")); let Some(b) = fs::read(&join(&dir, &name(&known(id))), 4 << 20) else { return out };
    let g: [u8; 16] = core::mem::transmute(LINK); let mut i = 0;
    // Each entry is the id of Windows' link object, then the link, which starts with its size and the same id.
    while i + 36 <= b.len() && out.len() < 12 {
        if b[i..i + 16] != g || b[i + 16..i + 20] != [0x4C, 0, 0, 0] || b[i + 20..i + 36] != g { i += 1; continue; } i += 16;
        // Links that want administrator rights are left out: the menu has a line for that, and starting them without would be a lie.
        if b.get(i + 21).is_some_and(|f| f & 0x20 != 0) { continue; }
        let s = SHCreateMemStream(b[i..].as_ptr(), (b.len() - i) as u32) as P; let (mut l, mut p): (P, P) = (null_mut(), null_mut());
        if !s.is_null() && CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &ILINK, &mut l) >= 0 && query(l, &STREAM, &mut p) && vt::<unsafe extern "system" fn(P, P) -> i32>(p, 5)(p, s) >= 0 { if let Some(x) = line(l) { if !out.contains(&x) { out.push(x); } } }
        release(p); release(l); release(s);
    } out
}
unsafe fn query(p: P, id: &GUID, to: &mut P) -> bool { vt::<unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(p, 0)(p, id, to) >= 0 && !to.is_null() }
unsafe fn line(l: P) -> Option<Line> {
    let mut s: P = null_mut(); if !query(l, &bar::STORE, &mut s) { return None; } let mut t = bar::prop(s, &bar::TITLE); let app = bar::prop(s, &bar::APP_ID);
    // Store apps have no program to start, only an id with a "!", and they keep their title and arguments elsewhere.
    let store = app.contains(&33); let own = |pid| bar::prop(s, &PROPERTYKEY { pid, ..bar::APP_ID }); let given = if store { own(20) } else { vec![] }; if store && t.is_empty() { t = own(27); } release(s);
    let mut b = vec![0u16; 4096]; if t.first() == Some(&64) { if SHLoadIndirectString(z(&t).as_ptr(), b.as_mut_ptr(), 4096, null()) < 0 { return None; } t = cut(&b).to_vec(); }
    b[0] = 0; vt::<unsafe extern "system" fn(P, *mut u16, i32, P, u32) -> i32>(l, 3)(l, b.as_mut_ptr(), 4096, null_mut(), 0); let p = cut(&b).to_vec();
    b[0] = 0; vt::<unsafe extern "system" fn(P, *mut u16, i32) -> i32>(l, 10)(l, b.as_mut_ptr(), 4096); let a = cut(&b).to_vec();
    let (p, a) = if store { (cat(&[&u(STORE), &app]), if given.is_empty() { a } else { given }) } else { (p, a) }; if store && a.contains(&34) { return None; }
    if t.is_empty() || p.is_empty() || !store && GetFileAttributesW(lp(&p).as_ptr()) == INVALID_FILE_ATTRIBUTES || [&t, &p, &a].iter().any(|x| x.iter().any(|&c| c < 32)) { None } else { t.truncate(60); Some((t, p, a)) }
}
const STORE: &str = "app:";
/// Starts what was picked.
pub unsafe fn start(h: HWND, p: W, a: W) {
    let n = STORE.len(); if p.len() > n && is(&p[..n], STORE) { crate::shell::launch(&mut cat(&[&[34], &exe(), &u("\" --activate \""), &p[n..], &u("\" \""), &a, &[34, 0]])); } else { crate::helper::run(h, "exec", &[p, a]); }
}
/// `--activate <id> <arguments>`: has Windows start a Store app.
pub unsafe fn activate(id: &[u16], a: &[u16]) {
    const CLASS: GUID = guid(0x45BA127D, 0x10A8, 0x46EA, [0x8A, 0xB7, 0x56, 0xEA, 0x90, 0x78, 0x94, 0x3C]); const IID: GUID = guid(0x2E941141, 0x7F97, 0x4756, [0xBA, 0x1D, 0x9D, 0xEC, 0xDE, 0x89, 0x4A, 0x3D]);
    CoInitializeEx(null(), 2); let mut m: P = null_mut(); if CoCreateInstance(&CLASS, null_mut(), CLSCTX_LOCAL_SERVER, &IID, &mut m) < 0 { return; } CoAllowSetForegroundWindow(m, null()); let mut pid = 0u32;
    vt::<unsafe extern "system" fn(P, *const u16, *const u16, i32, *mut u32) -> i32>(m, 3)(m, z(id).as_ptr(), z(a).as_ptr(), 0, &mut pid); release(m);
}
/// `--jumps <pipe> <id>`
pub unsafe fn serve(pipe: usize, id: &[u16]) {
    CoInitializeEx(null(), 2); let mut o: W = vec![]; for (t, p, a) in read(id) { for (x, e) in [(&t, 9), (&p, 9), (&a, 10)] { o.extend_from_slice(x); o.push(e); } } if o.len() * 2 > ROOM as usize { return; }
    let mut n = 0; WriteFile(pipe as _, o.as_ptr() as _, o.len() as u32 * 2, &mut n, null_mut());
}
const ROOM: u32 = 1 << 18;
/// The lines of the program with this id. Gives up after a quarter of a second, so the menu never waits for long.
pub unsafe fn lines(id: &[u16]) -> Vec<Line> {
    if id.is_empty() || id.contains(&34) { return vec![]; } let sa = windows_sys::Win32::Security::SECURITY_ATTRIBUTES { nLength: 24, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 }; let (mut r, mut w) = (null_mut(), null_mut()); if CreatePipe(&mut r, &mut w, &sa, ROOM) == 0 { return vec![]; } SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    let mut l = cat(&[&[34], &exe(), &u(&format!("\" --jumps {} \"", w as usize)), id, &[34, 0]]); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; si.dwFlags = STARTF_FORCEOFFFEEDBACK; let mut pi: PROCESS_INFORMATION = zeroed(); let mut out = vec![];
    if CreateProcessW(null(), l.as_mut_ptr(), null(), null(), 1, 0, null(), null(), &si, &mut pi) != 0 {
        if WaitForSingleObject(pi.hProcess, 250) == WAIT_OBJECT_0 { let mut n = 0; if PeekNamedPipe(r, null_mut(), 0, null_mut(), &mut n, null_mut()) != 0 && n > 1 { let mut b = vec![0u16; n as usize / 2]; if ReadFile(r, b.as_mut_ptr() as _, n, &mut n, null_mut()) != 0 {
            out = b[..n as usize / 2].split(|&c| c == 10).filter_map(|l| { let mut f = l.split(|&c| c == 9); Some((f.next()?.to_vec(), f.next()?.to_vec(), f.next()?.to_vec())) }).collect(); } } } else { TerminateProcess(pi.hProcess, 1); }
        CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
    }
    CloseHandle(r); CloseHandle(w); out
}

