//! What is playing, from any player that tells Windows about it, and its buttons. Windows' media code is loaded only in the short-lived
//! home panel, or in the small `--song` process if music in the pill is switched on.
use crate::{glass, rt::*};
use windows_sys::Win32::{Foundation::*, System::{DataExchange::COPYDATASTRUCT, LibraryLoader::*, SystemInformation::*, Threading::*}, UI::WindowsAndMessaging::*};
use windows_sys::core::GUID;
use core::sync::atomic::{AtomicPtr, Ordering};

/// Times in milliseconds. `art`: the cover, premultiplied.
#[derive(Default)] pub struct Song { pub title: W, pub artist: W, pub playing: bool, pub at: i64, pub len: i64, pub art: Option<(i32, i32, Vec<u32>)> }
pub const NEXT: usize = 16;
pub const BACK: usize = 17;
pub const TOGGLE: usize = 20;
type Get = unsafe extern "system" fn(P, *mut P) -> i32;
unsafe fn f(n: &[u8]) -> Option<unsafe extern "system" fn() -> isize> { GetProcAddress(LoadLibraryExW(uz("combase.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), n.as_ptr()) }
pub unsafe fn get(p: P, slot: usize) -> P { let mut o = null_mut(); if p.is_null() || vt::<Get>(p, slot)(p, &mut o) < 0 { null_mut() } else { o } }
pub unsafe fn string(p: P, slot: usize) -> W { let h = get(p, slot); if h.is_null() { return vec![]; } let mut n = 0u32; let Some(raw) = f(b"WindowsGetStringRawBuffer\0") else { return vec![] }; let t = core::mem::transmute::<_, unsafe extern "system" fn(P, *mut u32) -> *const u16>(raw)(h, &mut n); let r = core::slice::from_raw_parts(t, n as usize).to_vec(); if let Some(d) = f(b"WindowsDeleteString\0") { core::mem::transmute::<_, unsafe extern "system" fn(P) -> i32>(d)(h); } r }
/// Waits up to a second for something Windows does in the background, and returns its result.
pub unsafe fn done(op: P) -> P { let r = if wait(op) { get(op, 8) } else { null_mut() }; release(op); r }
pub unsafe fn wait(op: P) -> bool {
    if op.is_null() { return false; } const INFO: GUID = guid(0x00000036, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]); let mut i: P = null_mut(); let mut st = 0i32;
    if vt::<unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(op, 0)(op, &INFO, &mut i) >= 0 { for _ in 0..200 { vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(i, 7)(i, &mut st); if st != 0 { break; } Sleep(5); } release(i); }
    st == 1
}
pub unsafe fn factory(name: &str, iid: &GUID) -> Option<P> {
    core::mem::transmute::<_, unsafe extern "system" fn(i32) -> i32>(f(b"RoInitialize\0")?)(1); let n = uz(name); let mut h: P = null_mut();
    core::mem::transmute::<_, unsafe extern "system" fn(*const u16, u32, *mut P) -> i32>(f(b"WindowsCreateString\0")?)(n.as_ptr(), n.len() as u32 - 1, &mut h); let mut s: P = null_mut();
    core::mem::transmute::<_, unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(f(b"RoGetActivationFactory\0")?)(h, iid, &mut s); core::mem::transmute::<_, unsafe extern "system" fn(P) -> i32>(f(b"WindowsDeleteString\0")?)(h); if s.is_null() { None } else { Some(s) }
}
pub const WIFI: i32 = 1;
pub const BLUETOOTH: i32 = 3;
/// The computer's radios, by kind, and whether they are on. `set`: switches one kind first.
pub unsafe fn radios(set: Option<(i32, bool)>) -> Vec<(i32, bool)> {
    const STATICS: GUID = guid(0x5fb6a12e, 0x67cb, 0x46ae, [0xaa, 0xe9, 0x65, 0x91, 0x9f, 0x86, 0xef, 0xf4]); let mut out = vec![]; let Some(s) = factory("Windows.Devices.Radios.Radio", &STATICS) else { return out }; let l = done(get(s, 6)); release(s); if l.is_null() { return out; }
    let mut n = 0u32; vt::<unsafe extern "system" fn(P, *mut u32) -> i32>(l, 7)(l, &mut n);
    for i in 0..n { let mut r: P = null_mut(); vt::<unsafe extern "system" fn(P, u32, *mut P) -> i32>(l, 6)(l, i, &mut r); if r.is_null() { continue; } let g = |k: usize| { let mut v = 0i32; vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(r, k)(r, &mut v); v }; let (kind, mut st) = (g(11), g(9));
        if let Some((k, on)) = set { if k == kind { let mut o: P = null_mut(); vt::<unsafe extern "system" fn(P, i32, *mut P) -> i32>(r, 6)(r, if on { 1 } else { 2 }, &mut o); wait(o); release(o); st = g(9); } } out.push((kind, st == 1)); release(r); }
    release(l); out
}
/// Runs `run` on the player Windows considers the current one.
unsafe fn player<R>(run: impl FnOnce(P) -> R) -> Option<R> {
    const STATICS: GUID = guid(0x2050c4ee, 0x11a0, 0x57de, [0xae, 0xd7, 0xc9, 0x7c, 0x70, 0x33, 0x82, 0x45]);
    // The list of players is kept as long as it answers: asking Windows for it anew is most of the work. Two threads may fetch it at once, which only costs a moment.
    static KEPT: AtomicPtr<c_void> = AtomicPtr::new(null_mut()); let init = core::mem::transmute::<_, unsafe extern "system" fn(i32) -> i32>(f(b"RoInitialize\0")?); init(1);
    let mut m = KEPT.swap(null_mut(), Ordering::AcqRel); if m.is_null() { let s = factory("Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager", &STATICS)?; m = done(get(s, 6)); release(s); if m.is_null() { return None; } }
    let mut p = null_mut(); let ok = vt::<Get>(m, 6)(m, &mut p) >= 0; let r = if p.is_null() { None } else { Some(run(p)) }; release(p); if ok { m = KEPT.swap(m, Ordering::AcqRel); } release(m); r
}
pub unsafe fn song(art: bool) -> Option<Song> {
    player(|p| {
        let mut s = Song::default(); let i = get(p, 9); if !i.is_null() { let mut v = 0i32; vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(i, 7)(i, &mut v); s.playing = v == 4; release(i); }
        let t = get(p, 8); if !t.is_null() { let g = |k: usize| { let mut v = 0i64; vt::<unsafe extern "system" fn(P, *mut i64) -> i32>(t, k)(t, &mut v); v }; let (e, at, when) = (g(7), g(10), g(11)); s.len = e / 10_000; s.at = at / 10_000; let mut n: FILETIME = zeroed(); GetSystemTimeAsFileTime(&mut n); let n = (n.dwHighDateTime as i64) << 32 | n.dwLowDateTime as i64; if s.playing && when > 0 && n > when { s.at += (n - when) / 10_000; } s.at = s.at.clamp(0, s.len.max(0)); release(t); }
        let m = done(get(p, 7)); if !m.is_null() { s.title = string(m, 6); s.artist = string(m, 9); if art { let r = get(m, 15); if !r.is_null() { let o = done(get(r, 6)); if !o.is_null() { s.art = cover(o); release(o); } release(r); } } release(m); }
        s
    }).filter(|s| !s.title.is_empty())
}
unsafe fn cover(o: P) -> Option<(i32, i32, Vec<u32>)> {
    const STREAM: GUID = guid(0x0000000c, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]); let g = GetProcAddress(LoadLibraryExW(uz("shcore.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), b"CreateStreamOverRandomAccessStream\0".as_ptr())?;
    let mut s: P = null_mut(); if core::mem::transmute::<_, unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(g)(o, &STREAM, &mut s) < 0 { return None; } let r = glass::picture_in(&[], s, 184, 184, true); release(s); r
}
/// The tests have a player of their own, a file: they must not touch what the user is listening to.
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
fn pretend() -> Option<Song> { let mut s = Song::default(); for (k, v) in crate::ini::load("player.ini") { match &*k { "title" => s.title = v, "artist" => s.artist = v, "playing" => s.playing = is(&v, "1"), _ => {} } } if s.title.is_empty() { None } else { Some(s) } }
pub unsafe fn press(what: usize) {
    if TEST { static mut N: u32 = 0; N += 1; crate::ini::save("presses.ini", &[("n", u(&format!("{}", N)))]); if let Some(s) = pretend() { let on = if what == TOGGLE { !s.playing } else { s.playing }; crate::ini::save("player.ini", &[("title", s.title), ("artist", s.artist), ("playing", u(if on { "1" } else { "0" })), ("last", u(&format!("{}", what)))]); } return; }
    player(|p| { let o = get(p, what); wait(o); release(o); }); }
pub unsafe fn seek(ms: i64) { player(|p| { let mut o: P = null_mut(); vt::<unsafe extern "system" fn(P, i64, *mut P) -> i32>(p, 24)(p, ms * 10_000, &mut o); wait(o); release(o); }); }
const AWAY: u64 = if TEST { 3000 } else { 30_000 };
unsafe fn shown() -> bool { let c = uz("FeatherBarView"); let mut w = null_mut(); loop { w = FindWindowExW(null_mut(), w, c.as_ptr(), null()); if w.is_null() { return false; } if IsWindowVisible(w) != 0 { return true; } } }
/// `--song`: tells the taskbar what is playing, or paused, until the taskbar is gone or does not want to know any more. The first letter is 1
/// while it plays and 2 while it is paused. The taskbar gets this thread's number as well, and posts the button that was pressed to it.
pub unsafe fn watch(first: usize) {
    let me = CreateMutexW(null(), 1, uz("FeatherSong").as_ptr()); if (me.is_null() || GetLastError() == ERROR_ALREADY_EXISTS) && !TEST { return; } let mut last: Option<W> = None; let mut told: HWND = null_mut();
    let mut m: MSG = zeroed(); PeekMessageW(&mut m, null_mut(), 0, 0, PM_NOREMOVE); let push = |w: usize| if [NEXT, BACK, TOGGLE].contains(&w) { press(w); Sleep(150); true } else { false }; push(first); let (mut gone, mut rested) = (0, false);
    loop {
        let bar = FindWindowW(uz("FeatherBar").as_ptr(), null()); if bar.is_null() { return; }
        // A taskbar that has just been started again knows nothing yet.
        if bar != told { told = bar; last = None; } let s = if TEST { pretend() } else { song(false) }; let on = s.is_some(); let t = s.map_or(vec![], |s| { let n = [if s.playing { 1 } else { 2 }]; if s.artist.is_empty() { cat(&[&n, &s.title]) } else { cat(&[&n, &s.title, &u(" \u{00b7} "), &s.artist]) } });
        if last.as_ref() != Some(&t) { let c = COPYDATASTRUCT { dwData: 0xFEA1, cbData: t.len() as u32 * 2, lpData: t.as_ptr() as _ }; let mut r = 0; if SendMessageTimeoutW(bar, WM_COPYDATA, GetCurrentThreadId() as usize, &c as *const _ as isize, SMTO_ABORTIFHUNG, 2000, &mut r) != 0 && r == 0 { return; } last = Some(t); }
        // Nobody is looking: wait without asking, and end after half a minute.
        if !shown() { let t = GetTickCount64(); if gone == 0 { gone = t; } if t - gone >= AWAY { return; } MsgWaitForMultipleObjects(0, null(), 0, (AWAY - (t - gone)) as u32 + 20, QS_POSTMESSAGE); while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { if m.message == WM_APP { push(m.wParam); } } if shown() { gone = 0; } continue; } gone = 0;
        if !rested { rested = true; calm(); }
        // A button wakes it at once; the player needs a moment to say what has changed.
        MsgWaitForMultipleObjects(0, null(), 0, if TEST { 500 } else if on { 2000 } else { 5000 }, QS_POSTMESSAGE);
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { if m.message == WM_APP && push(m.wParam) { last = None; } }
    }
}
