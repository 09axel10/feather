//! A small music player. Windows does the playing, so it takes every format Windows knows, and the song shows up in the taskbar with its
//! buttons like that of any other player.
use crate::{fs, glass::{pal, rc}, media::{factory, get}, rt::*, sheet::{self, Ui, View, BODY, BOLD, SMALL}};
use windows_sys::{core::GUID, Win32::{System::{LibraryLoader::*, SystemInformation::GetTickCount64, Threading::Sleep}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const KINDS: [&str; 10] = ["mp3", "m4a", "flac", "wav", "wma", "aac", "ogg", "opus", "aiff", "aif"];
pub fn plays(p: &[u16]) -> bool { KINDS.iter().any(|k| is(ext(p), k)) }
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
const PLAYER: GUID = guid(0x381a83cb, 0x6fff, 0x499b, [0x8d, 0x64, 0x28, 0x85, 0xdf, 0xc1, 0x24, 0x9e]);
const PLAYER2: GUID = guid(0x3c841218, 0x2123, 0x4fc5, [0x90, 0x82, 0x2f, 0x88, 0x3f, 0x77, 0xbd, 0xf5]);
const PLAYER3: GUID = guid(0xee0660da, 0x031b, 0x4feb, [0xbd, 0x9b, 0x92, 0xe0, 0xa0, 0xa8, 0xd2, 0x99]);
const URI: GUID = guid(0x44a9796f, 0x723e, 0x4fdf, [0xa2, 0x18, 0x03, 0x3e, 0x75, 0xb0, 0xc0, 0x84]);
const ROW: i32 = 34;
const SEEN: i32 = 272;
/// The buttons of the taskbar or the keyboard, sent on from the thread Windows tells them on.
const WM_PRESS: u32 = WM_APP + 9;

unsafe fn core_fn(n: &[u8]) -> Option<unsafe extern "system" fn() -> isize> { GetProcAddress(LoadLibraryExW(uz("combase.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), n.as_ptr()) }
/// Calls `f` with the text in the form these parts of Windows want it in.
unsafe fn with<R>(t: &[u16], f: impl FnOnce(P) -> R) -> Option<R> {
    let make = core::mem::transmute::<_, unsafe extern "system" fn(*const u16, u32, *mut P) -> i32>(core_fn(b"WindowsCreateString\0")?); let drop = core::mem::transmute::<_, unsafe extern "system" fn(P) -> i32>(core_fn(b"WindowsDeleteString\0")?);
    let mut h: P = null_mut(); if make(t.as_ptr(), t.len() as u32, &mut h) < 0 { return None; } let r = f(h); drop(h); Some(r)
}
unsafe fn ask(p: P, iid: &GUID) -> P { let mut o: P = null_mut(); if p.is_null() || vt::<unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(p, 0)(p, iid, &mut o) < 0 { null_mut() } else { o } }
unsafe fn set<T>(p: P, slot: usize, v: T) { if !p.is_null() { vt::<unsafe extern "system" fn(P, T) -> i32>(p, slot)(p, v); } }

/// What Windows calls when a button is pressed. It lives as long as the process, so nobody counts who holds it.
#[repr(C)] struct Ear { table: *const [usize; 4] }
unsafe impl Sync for Ear {}
unsafe extern "system" fn ear_ask(me: P, iid: *const GUID, o: *mut P) -> i32 { const MARSHAL: u32 = 3; if (*iid).data1 == MARSHAL { *o = null_mut(); return 0x8000_4002u32 as i32; } *o = me; 0 }
unsafe extern "system" fn ear_count(_: P) -> u32 { 2 }
unsafe extern "system" fn ear_call(_: P, _: P, args: P) -> i32 { let mut b = -1i32; vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(args, 6)(args, &mut b); PostMessageW(sheet::window(), WM_PRESS, b as usize, 0); 0 }

struct Play { songs: Vec<W>, names: Vec<(W, W)>, at: usize, p: P, smtc: P, show: P, on: bool, pos: i64, len: i64, vol: i32, since: u64, again: bool, mix: bool, order: Vec<usize>, seek: Option<i32>, off: f32, to: f32, bad: usize }
impl Play {
    unsafe fn new(songs: Vec<W>, at: usize) -> Option<Play> {
        let init = core::mem::transmute::<_, unsafe extern "system" fn(i32) -> i32>(core_fn(b"RoInitialize\0")?); init(1); let make = core::mem::transmute::<_, unsafe extern "system" fn(P, *mut P) -> i32>(core_fn(b"RoActivateInstance\0")?);
        let o = with(&u("Windows.Media.Playback.MediaPlayer"), |h| { let mut o: P = null_mut(); make(h, &mut o); o })?; let p = ask(o, &PLAYER); release(o); if p.is_null() { return None; }
        let (p2, p3) = (ask(p, &PLAYER2), ask(p, &PLAYER3)); set(p2, 8, 3i32); let smtc = get(p2, 6); release(p2);
        // Its own way of telling the taskbar knows nothing of the other songs, so that is done here.
        let m = get(p3, 17); set(m, 7, 0u8); release(m); release(p3); let t: *const [usize; 4] = Box::into_raw(Box::new([ear_ask as *const () as usize, ear_count as *const () as usize, ear_count as *const () as usize, ear_call as *const () as usize])); let ear = Box::into_raw(Box::new(Ear { table: t })); let mut token = 0i64;
        let mut show = null_mut(); if !smtc.is_null() { vt::<unsafe extern "system" fn(P, P, *mut i64) -> i32>(smtc, 32)(smtc, ear as P, &mut token); for s in [13, 17, 25, 27] { set(smtc, s, 1u8); } set(smtc, 11, !TEST as u8); show = get(smtc, 8); }
        let vol = crate::ini::load("play.ini").iter().find(|k| k.0 == "volume").map_or(80, |k| num(&k.1).clamp(0, 100) as i32); set(p, 23, if TEST { 0.0 } else { vol as f64 / 100.0 }); let n = songs.len(); Some(Play { names: vec![(vec![], vec![]); n], songs, at, p, smtc, show, on: false, pos: 0, len: 0, vol, since: 0, again: false, mix: false, order: (0..n).collect(), seek: None, off: 0.0, to: 0.0, bad: 0 })
    }
    /// Title and artist; those of a song that does not say are its file name.
    unsafe fn name(&mut self, i: usize) -> (W, W) { if self.names[i].0.is_empty() { let f = &self.songs[i]; let t = crate::ui::music(f, "song").unwrap_or_else(|| { let n = base(f); n[..n.len() - ext(n).len() - 1].to_vec() }); let a = crate::ui::music(f, "artist").unwrap_or_default(); self.names[i] = (t, a); } self.names[i].clone() }
    unsafe fn start(&mut self, i: usize) {
        self.at = i.min(self.songs.len() - 1); let f = self.songs[self.at].clone(); let mut t = String::from(if f.starts_with(&[92, 92]) { "file:" } else { "file:///" }); for b in String::from_utf16_lossy(&f).bytes() { match b { b'\\' => t.push('/'), b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b':' | b'.' | b'-' | b'_' => t.push(b as char), _ => t += &format!("%{:02X}", b) } }
        if let Some(s) = factory("Windows.Foundation.Uri", &URI) { let mut o: P = null_mut(); with(&u(&t), |h| vt::<unsafe extern "system" fn(P, P, *mut P) -> i32>(s, 6)(s, h, &mut o)); release(s); if !o.is_null() { set(self.p, 47, o); release(o); } }
        self.since = GetTickCount64(); (self.pos, self.len) = (0, 0); self.play(true); let (a, b) = self.name(self.at); if !self.show.is_null() { set(self.show, 7, 1i32); let m = get(self.show, 12); with(&a, |h| set(m, 7, h)); with(&b, |h| set(m, 11, h)); release(m); vt::<unsafe extern "system" fn(P) -> i32>(self.show, 17)(self.show); }
        SetWindowTextW(sheet::window(), z(&a).as_ptr()); let y = (self.order.iter().position(|&i| i == self.at).unwrap_or(0) as i32 * ROW) as f32; self.to = self.to.clamp((y - (SEEN - ROW) as f32).max(0.0), y); sheet::moving();
    }
    unsafe fn play(&mut self, on: bool) { self.on = on; vt::<unsafe extern "system" fn(P) -> i32>(self.p, if on { 45 } else { 46 })(self.p); set(self.smtc, 7, if on { 3i32 } else { 4 }); sheet::again(); }
    unsafe fn step(&mut self, by: i32, end: bool) { let n = self.order.len() as i32; let k = self.order.iter().position(|&i| i == self.at).unwrap_or(0) as i32 + by; if end && k >= n && !self.again { self.play(false); self.seek_to(0); return; } let i = self.order[k.rem_euclid(n) as usize]; self.start(i); }
    unsafe fn seek_to(&mut self, ms: i64) { self.pos = ms.clamp(0, self.len); set(self.p, 10, self.pos * 10_000); }
    unsafe fn look(&mut self) {
        let g = |k: usize| { let mut v = 0i64; vt::<unsafe extern "system" fn(P, *mut i64) -> i32>(self.p, k)(self.p, &mut v); v / 10_000 }; let (len, pos) = (g(8), g(9)); let mut st = 0i32; vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(self.p, 12)(self.p, &mut st); self.len = len.max(0); if self.seek.is_none() { self.pos = pos.clamp(0, self.len); }
        if self.len > 0 { self.bad = 0; } let gone = GetTickCount64() - self.since; if self.on && self.len > 0 && st == 4 && self.pos + 400 >= self.len && gone > 500 { self.step(1, true); }
        // A song Windows can't play gives no length. If that is all of them, stop.
        else if self.on && self.len == 0 && gone > 4000 { self.bad += 1; if self.bad >= self.songs.len() { self.play(false); } else { self.step(1, true); } }
    }
    unsafe fn loud(&mut self, v: i32) { self.vol = v.clamp(0, 100); set(self.p, 23, if TEST { 0.0 } else { self.vol as f64 / 100.0 }); }
    unsafe fn shuffle(&mut self) { self.mix = !self.mix; self.order = (0..self.songs.len()).collect(); if self.mix { for i in (1..self.order.len()).rev() { let r = crate::extra::random::<4>().map_or(0, u32::from_le_bytes) as usize % (i + 1); self.order.swap(i, r); } if let Some(k) = self.order.iter().position(|&i| i == self.at) { self.order.swap(0, k); } } self.to = 0.0; sheet::moving(); }
    fn most(&self) -> f32 { (self.order.len() as i32 * ROW - SEEN).max(0) as f32 }
}
fn clock(ms: i64) -> W { let s = ms / 1000; u(&if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }) }
impl View for Play {
    fn size(&mut self) -> (i32, i32) { (400, 540) }
    fn draw(&mut self, g: &mut Ui) { unsafe {
        let k = pal(); let p = sheet::rounded; g.button(12, 0xE921, &g.r(312, 12, 344, 44), 2); g.button(12, 0xE711, &g.r(350, 12, 382, 44), 1); let (t, a) = self.name(self.at); let c = g.r(20, 18, 68, 66); g.fill(&c, 14, k.accent, 256); g.sym(22, 0xE8D6, &c, k.on);
        g.text((16, 600), &t, &g.r(82, 16, 306, 42), k.text); g.text(SMALL, &if a.is_empty() { u(&format!("{} of {}", self.at + 1, self.songs.len())) } else { a }, &g.r(82, 42, 306, 66), k.dim);
        // How far it is, as a line to drag along.
        let r = g.r(20, 82, 380, 102); let m = (r.top + r.bottom) / 2; let at = match self.seek { Some(v) => v as i64, None => if self.len > 0 { self.pos * 1000 / self.len } else { 0 } }; let h = r.bottom - r.top; let x = r.left + h / 2 + ((r.right - r.left - h) as i64 * at / 1000) as i32; g.fill(&rc(r.left, m - p(2), r.right, m + p(2)), 2, k.ink, 50); g.fill(&rc(r.left, m - p(2), x, m + p(2)), 2, k.accent, 256); let d = if g.hot == 10 || self.seek.is_some() { p(7) } else { p(5) }; g.fill(&rc(x - d, m - d, x + d, m + d), 8, k.accent, 256); g.hit(r, 10);
        let now = match self.seek { Some(v) => self.len * v as i64 / 1000, None => self.pos }; g.text(SMALL, &clock(now), &g.r(20, 100, 120, 122), k.dim); g.right(SMALL, &clock(self.len), &g.r(280, 100, 380, 122), k.dim);
        let b = |g: &mut Ui, x: i32, s: u16, id: u32, on: bool| { let r = g.r(x, 126, x + 40, 166); g.row(&r, 40, id, false); g.sym(16, s, &r, if on { k.accent } else { k.text }); }; b(g, 84, 0xE8B1, 3, self.mix); b(g, 130, 0xE892, 4, false); let c = g.r(180, 126, 220, 166); g.fill(&c, 40, k.accent, if g.hot == 5 { 230 } else { 256 }); g.hit(c, 5); g.sym(16, if self.on { 0xE769 } else { 0xE768 }, &c, k.on); b(g, 230, 0xE893, 6, false); b(g, 276, 0xE8EE, 7, self.again);
        g.slider(if self.vol == 0 { 0xE74F } else { 0xE767 }, self.vol, &g.r(20, 178, 380, 210), 11);
        let v = g.r(12, 222, 386, 222 + SEEN); let off = p(self.off as i32); g.clip(Some(v)); let from = (off / p(ROW).max(1)) as usize;
        for n in from..self.order.len().min(from + (SEEN / ROW) as usize + 2) { let i = self.order[n]; let (t, a) = self.name(i); let y = v.top + p(n as i32 * ROW) - off; let q = rc(g.r(12, 0, 0, 0).left, y, g.r(0, 0, 380, 0).right, y + p(ROW - 2)); g.row(&q, 10, 1000 + n as u32, i == self.at); let w = q.right - q.left; g.text(if i == self.at { BOLD } else { BODY }, &t, &rc(q.left + p(12), q.top, q.left + w * 64 / 100, q.bottom), if i == self.at { k.accent } else { k.text }); g.right(SMALL, &a, &rc(q.left + w * 66 / 100, q.top, q.right - p(12), q.bottom), k.dim); }
        g.clip(None); g.thumb(&g.r(12, 222, 390, 222 + SEEN), p(self.order.len() as i32 * ROW), off); g.mid(SMALL, &u(&format!("{} song{} in this folder", self.songs.len(), if self.songs.len() == 1 { "" } else { "s" })), &g.r(20, 502, 380, 530), k.dim);
        if TEST { fs::write(&join(&env("APPDATA"), &u("Feather\\play.txt")), format!("{}|{}|{}|{}|{}|{}|{}", String::from_utf16_lossy(&t), self.on, self.pos, self.len, self.at, self.again, !self.show.is_null()).as_bytes()); }
    } }
    fn click(&mut self, id: u32, _: bool) { unsafe { match id { 1 => sheet::close(), 2 => { ShowWindow(sheet::window(), SW_MINIMIZE); } 3 => self.shuffle(), 4 => if self.pos > 4000 { self.seek_to(0); } else { self.step(-1, false); }, 5 => { let on = !self.on; self.play(on); } 6 => self.step(1, false), 7 => self.again = !self.again, 1000.. => if let Some(&i) = self.order.get(id as usize - 1000) { self.start(i); }, _ => {} } } }
    fn drags(&self, id: u32) -> bool { id == 10 || id == 11 }
    fn drag(&mut self, id: u32, at: i32, end: bool) { unsafe { if id == 11 { self.loud(at / 10); if end { crate::ini::save("play.ini", &[("volume", u(&format!("{}", self.vol)))]); } } else if end { self.seek = None; let t = self.len * at as i64 / 1000; self.seek_to(t); } else { self.seek = Some(at); } } }
    fn key(&mut self, k: u16) -> bool { unsafe { match k { VK_SPACE => self.click(5, false), VK_LEFT => { let t = self.pos - 5000; self.seek_to(t); } VK_RIGHT => { let t = self.pos + 5000; self.seek_to(t); } VK_UP => { let v = self.vol + 5; self.loud(v); } VK_DOWN => { let v = self.vol - 5; self.loud(v); } 0x4E | VK_NEXT => self.step(1, false), 0x50 | VK_PRIOR => self.step(-1, false), 0x53 => self.shuffle(), 0x52 => self.again = !self.again, _ => return false } true } }
    fn wheel(&mut self, id: u32, d: i32) { if id == 11 { unsafe { let v = self.vol + d * 5; self.loud(v); } return; } self.to = (self.to - (d * ROW * 3) as f32).clamp(0.0, self.most()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.off, self.to) }
    fn msg(&mut self, m: u32, w: usize, _: isize) { unsafe { match m { WM_TIMER if w == 2 => { self.look(); if IsIconic(sheet::window()) == 0 { sheet::again(); } } WM_TIMER if w == 3 => { KillTimer(sheet::window(), 3); let i = self.at; self.start(i); sheet::timer(2, 500); } WM_PRESS => { match w { 0 => self.play(true), 1 => self.play(false), 6 => self.step(1, false), 7 => self.click(4, false), _ => {} } } _ => {} } } }
}
/// `--play <file or folder>..`: one file brings the others of its folder with it.
pub unsafe fn run(a: &[W]) {
    let all = |d: &[u16]| { let mut v = vec![]; fs::each(d, |n, at, _, _, _| { if at & fs::DIR == 0 && plays(n) && v.len() < 5000 { v.push(join(d, n)); } true }); v.sort_by(|a: &W, b: &W| fs::natcmp(a, b)); v }; let Some(f) = a.first() else { return };
    let (v, at) = if a.len() > 1 { (a.iter().filter(|f| plays(f)).cloned().collect(), 0) } else if plays(f) { let v = all(&parent(f)); let i = v.iter().position(|x| eqi(x, f)).unwrap_or(0); (if v.is_empty() { vec![f.clone()] } else { v }, i) } else { (all(f), 0) }; if v.is_empty() { return crate::helper::message("There is no music here that Windows can play."); }
    // Another one that is open makes room.
    for _ in 0..40 { let w = FindWindowW(uz("FeatherPlay").as_ptr(), null()); if w.is_null() { break; } PostMessageW(w, WM_CLOSE, 0, 0); Sleep(50); } let Some(p) = Play::new(v, at) else { return crate::helper::message("Windows' player could not be started. On an N edition of Windows, install the Media Feature Pack.") };
    sheet::run("FeatherPlay", 0, 0, 0, true, move || { sheet::timer(3, 60); Box::new(p) });
}
