//! The home panel above the pill: time, music, timer, to-do list, shelf for files, notifications and calendar. Exists only while open.
use crate::{bar, glass::{pal, rc}, ini, media::{self, Song}, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, HEAD, SMALL}, shell, ui};
use windows_sys::Win32::{Foundation::*, Globalization::*, System::SystemInformation::*, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

#[derive(Clone, Copy, PartialEq)] pub struct Day { y: i32, m: i32, d: i32 }
fn leap(y: i32) -> bool { y % 4 == 0 && y % 100 != 0 || y % 400 == 0 }
fn days(y: i32, m: i32) -> i32 { match m { 2 => if leap(y) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 } }
/// 0 = Monday.
fn weekday(d: Day) -> i32 { let (y, m) = if d.m < 3 { (d.y - 1, d.m + 12) } else { (d.y, d.m) }; (d.d + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400 + 5) % 7 }
fn shift(mut d: Day, n: i32) -> Day { d.d += n; while d.d < 1 { d.m -= 1; if d.m < 1 { d.m = 12; d.y -= 1; } d.d += days(d.y, d.m); } while d.d > days(d.y, d.m) { d.d -= days(d.y, d.m); d.m += 1; if d.m > 12 { d.m = 1; d.y += 1; } } d }
fn key(d: Day) -> String { format!("{:04}{:02}{:02}", d.y, d.m, d.d) }
unsafe fn now() -> SYSTEMTIME { let mut t = zeroed(); GetLocalTime(&mut t); t }
unsafe fn today() -> Day { let t = now(); Day { y: t.wYear as i32, m: t.wMonth as i32, d: t.wDay as i32 } }
unsafe fn date(d: Day, how: &str) -> W { let t = SYSTEMTIME { wYear: d.y as u16, wMonth: d.m as u16, wDayOfWeek: 0, wDay: d.d as u16, wHour: 12, wMinute: 0, wSecond: 0, wMilliseconds: 0 }; let mut b = [0u16; 80]; GetDateFormatEx(null(), 0, &t, uz(how).as_ptr(), b.as_mut_ptr(), 80, null()); cut(&b).to_vec() }
/// The first time such as 13:00 or 9.30 in a text, in minutes.
fn time_in(t: &[u16]) -> Option<i32> { for i in 1..t.len() { if t[i] != 58 && t[i] != 46 { continue; } let dig = |c: Option<&u16>| c.filter(|c| (48..58).contains(*c)).map(|c| *c as i32 - 48); let (Some(a), Some(c), Some(d)) = (dig(t.get(i - 1)), dig(t.get(i + 1)), dig(t.get(i + 2))) else { continue }; if dig(t.get(i + 3)).is_some() { continue; } let h = a + i.checked_sub(2).and_then(|j| dig(t.get(j))).map_or(0, |x| x * 10); if h < 24 && c < 6 { return Some(h * 60 + c * 10 + d); } } None }
/// Whether something that comes back falls on this day of the week.
fn repeats(k: &str, wd: i32) -> bool { match k.strip_prefix('*') { Some("d") => true, Some("w") => wd < 5, Some(n) => n.parse() == Ok(wd + 1), None => false } }
/// Writes down something that comes back: its key and the text.
pub fn often(k: String, t: W) { let mut v = ini::load("events.ini"); v.push((k, t)); store("events.ini", &v); }
/// Called by the bar every minute: what is written down for exactly now.
pub unsafe fn due() -> Option<W> { let t = now(); let n = t.wHour as i32 * 60 + t.wMinute as i32; let k = key(today()); let wd = weekday(today()); ini::load("events.ini").into_iter().filter(|e| match e.0.strip_prefix('~').and_then(|m| m.parse::<i32>().ok()) { Some(m) => m > 0 && n % m == 0, None => (e.0 == k || repeats(&e.0, wd)) && time_in(&e.1) == Some(n) }).map(|e| e.1).reduce(|a, b| cat(&[&a, &u(", "), &b])) }
/// Writes down an event: days from now, and a text that begins with the time.
pub unsafe fn remind(days: i32, t: W) { let mut v = ini::load("events.ini"); v.push((key(shift(today(), days)), t)); v.sort_by_key(|e| (e.0.clone(), time_in(&e.1).unwrap_or(0))); store("events.ini", &v); }
/// Remembers a notification for the list; the newest 30 stay.
pub fn keep(title: &[u16], text: &[u16]) { let one = |t: &[u16]| -> W { t.iter().map(|&c| if c < 32 { 32 } else { c }).collect() }; let mut v = ini::load("notes.ini"); v.insert(0, (String::from("n"), cat(&[&one(title), &[9], &one(text)]))); v.truncate(30); store("notes.ini", &v); }
/// Files dropped on the bar.
pub fn stash(files: Vec<W>) { let mut v = ini::load("stash.ini"); for f in files { if !v.iter().any(|x| eqi(&x.1, &f)) { v.insert(0, (String::from("f"), f)); } } v.truncate(100); store("stash.ini", &v); }
fn store(file: &str, v: &[(String, W)]) { let kv: Vec<(&str, W)> = v.iter().map(|x| (x.0.as_str(), x.1.clone())).collect(); ini::save(file, &kv); }

const WM_SONG: u32 = WM_APP + 1;
const TABS: [&str; 3] = ["To do", "Shelf", "Notifications"];
const FILES: [&str; 3] = ["todo.ini", "stash.ini", "notes.ini"];
struct Home { song: Option<Song>, got: u64, tab: usize, items: [Vec<(String, W)>; 3], events: Vec<(String, W)>, day: Day, month: bool, add: Field, plan: Field, pos: f32, to: f32, first: i32, ticks: u32 }
unsafe fn ask(art: bool) { let h = sheet::window() as usize; spawn(move || { let p = Box::into_raw(Box::new(media::song(art))); if PostMessageW(h as HWND, WM_SONG, art as usize, p as isize) == 0 { drop(Box::from_raw(p)); } }); }
fn clock(ms: i64) -> W { let s = ms / 1000; u(&if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }) }
impl Home {
    fn at(&self) -> i64 { self.song.as_ref().map_or(0, |s| if s.playing { (s.at + unsafe { GetTickCount64() - self.got } as i64).min(s.len.max(0)) } else { s.at }) }
    fn focus(&mut self, plan: bool) { self.add.off = plan; self.plan.off = !plan; }
    fn tops(&self) -> (i32, i32) { let a = if self.song.is_some() { 176 } else { 76 }; (a, a + 52 + 46 + 150) }
    fn of_day(&self) -> Vec<usize> { let k = key(self.day); let wd = weekday(self.day); let now = self.day == unsafe { today() }; (0..self.events.len()).filter(|&i| { let e = &self.events[i].0; *e == k || repeats(e, wd) || now && e.starts_with('~') }).collect() }
    unsafe fn change(&mut self, i: usize, right: bool) {
        let t = self.tab; if i >= self.items[t].len() { return; }
        match t { 0 if !right => { let x = &mut self.items[0][i]; x.0 = String::from(if x.0 == "1" { "0" } else { "1" }); } 1 if !right => { let f = self.items[1][i].1.clone(); crate::helper::run(sheet::window(), "open", &[f]); sheet::close(); return; } _ => { self.items[t].remove(i); } } store(FILES[t], &self.items[t]);
    }
}
impl View for Home {
    fn size(&mut self) -> (i32, i32) { let n = self.of_day().len().min(3) as i32; (454, self.tops().1 + 44 + 24 + if self.month { 6 * 34 } else { 44 } + n * 28 + 60) }
    fn draw(&mut self, g: &mut Ui) { unsafe {
        let k = pal(); let p = sheet::rounded; let (y, cal) = self.tops(); let far = bar::far_time(); g.text(HEAD, &if far.is_empty() { u(bar::greeting()) } else { far }, &g.r(20, 14, 240, 38), k.text); g.text(BODY, &date(today(), "dddd, d MMMM"), &g.r(20, 38, 240, 60), k.dim); g.right((30, 600), &bar::time_text(), &g.r(200, 12, 398, 60), k.text); g.button(15, 0xE713, &g.r(404, 18, 440, 54), 1);
        if let Some(s) = &self.song {
            let c = g.r(16, 70, 438, 164); g.card(&c, 16, 0); let a = g.r(26, 80, 100, 154); match &s.art { Some((w, h, v)) => g.c.pic(v, *w, *h, &a, p(10), 256), None => { g.fill(&a, 10, k.accent, 90); g.sym(26, 0xE8D6, &a, k.text); } }
            g.text(BOLD, &s.title, &g.r(112, 78, 300, 100), k.text); g.text(SMALL, &s.artist, &g.r(112, 98, 300, 118), k.dim); let at = self.at(); let q = g.r(112, 134, 426, 140); g.fill(&q, 3, k.ink, 45); if s.len > 0 { let e = q.left + ((q.right - q.left) as i64 * at / s.len) as i32; g.fill(&rc(q.left, q.top, e.max(q.left + p(4)), q.bottom), 3, k.accent, 256); } g.hit(rc(q.left, q.top - p(6), q.right, q.bottom + p(6)), 5); g.text((11, 400), &clock(at), &g.r(112, 142, 200, 160), k.dim); g.right((11, 400), &clock(s.len), &g.r(300, 142, 426, 160), k.dim);
            let b = g.r(346, 82, 384, 120); g.fill(&b, 20, k.accent, if g.hot == 3 { 225 } else { 256 }); g.hit(b, 3); g.sym(16, if s.playing { 0xE769 } else { 0xE768 }, &b, k.on); g.button(15, 0xE892, &g.r(306, 84, 340, 118), 2); g.button(15, 0xE893, &g.r(390, 84, 424, 118), 4);
        }
        g.sym(16, 0xE916, &g.r(18, y, 46, y + 38), k.dim); g.text(BODY, &u("Timer"), &g.r(50, y, 130, y + 38), k.text); for (i, t) in ["Stop", "5 min", "15 min", "Focus 25"].iter().enumerate() { let x = [138, 200, 270, 346][i]; g.pill(t, &g.r(x, y + 3, [194, 264, 340, 438][i], y + 35), 10 + i as u32, i == 3); }
        let t = y + 52; for (i, n) in TABS.iter().enumerate() { let x = 16 + i as i32 * 112; let c = self.items[i].len(); g.pill(&if c > 0 { format!("{}  {}", n, c) } else { String::from(*n) }, &g.r(x, t, x + 106, t + 34), 20 + i as u32, i == self.tab); } if self.tab > 0 && !self.items[self.tab].is_empty() { g.button(14, 0xE74D, &g.r(402, t, 438, t + 34), 25); if self.tab == 1 { g.button(14, 0xE8C8, &g.r(362, t, 398, t + 34), 26); } }
        let (mut l, e) = (t + 42, t + 190); if self.tab == 0 { g.field(&self.add, "Add something to do", 0xE710, &g.r(16, l, 438, l + 36)); g.hit(g.r(16, l, 438, l + 36), 30); l += 42; }
        let v = g.r(16, l, 438, e); g.clip(Some(v)); let it = core::mem::take(&mut self.items[self.tab]); let off = p(self.pos as i32); if it.is_empty() { g.text(BODY, &u(["Nothing to do", "Drop files on the bar to keep them at hand", "No notifications"][self.tab]), &g.r(24, l, 438, l + 40), k.dim); }
        let h = if self.tab == 2 { 48 } else { 34 }; for (i, x) in it.iter().enumerate() {
            let mut r = g.r(16, l + i as i32 * h, 432, l + (i as i32 + 1) * h - 2); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } g.row(&r, 10, 1000 + i as u32, false); let q = rc(r.left + p(40), r.top, r.right - p(10), r.bottom); let s = rc(r.left + p(6), r.top, r.left + p(34), r.bottom);
            match self.tab { 0 => { let done = x.0 == "1"; g.sym(17, if done { 0xE73D } else { 0xE739 }, &s, if done { k.accent } else { k.dim }); g.text(BODY, &x.1, &q, if done { k.dim } else { k.text }); } 1 => { g.sym(16, 0xE8A5, &s, k.accent); g.text(BODY, base(&x.1), &q, k.text); } _ => { let i = x.1.iter().position(|&c| c == 9).unwrap_or(x.1.len()); g.sym(15, 0xEA8F, &s, k.accent); g.text(BOLD, &x.1[..i], &rc(q.left, q.top + p(3), q.right, q.top + p(23)), k.text); g.text(SMALL, x.1.get(i + 1..).unwrap_or(&[]), &rc(q.left, q.top + p(22), q.right, q.bottom - p(3)), k.dim); } }
        }
        g.clip(None); g.thumb(&g.r(16, l, 444, e), p(it.len() as i32 * h), off); self.items[self.tab] = it;
        let y = cal; g.fill(&g.r(16, y - 6, 438, y - 5), 0, k.ink, 24); g.text(HEAD, &date(self.day, "MMMM yyyy"), &g.r(20, y, 250, y + 36), k.text); g.button(12, 0xE76B, &g.r(326, y, 360, y + 36), 40); g.button(12, if self.month { 0xE70E } else { 0xE70D }, &g.r(364, y, 398, y + 36), 41); g.button(12, 0xE76C, &g.r(402, y, 436, y + 36), 42);
        let y = y + 40; let mut w = shift(self.day, -((weekday(self.day) - self.first + 7) % 7)); for i in 0..7 { let x = 16 + i * 60; let t = date(shift(w, i), "ddd"); g.mid((11, 400), &t, &g.r(x, y, x + 60, y + 20), k.dim); }
        let rows = if self.month { let f = Day { d: 1, ..self.day }; w = shift(f, -((weekday(f) - self.first + 7) % 7)); 6 } else { 1 }; let rh = if self.month { 34 } else { 40 }; let t = today();
        for j in 0..rows { for i in 0..7 { let d = shift(w, j * 7 + i); let (x, yy) = (16 + i * 60, y + 24 + j * rh); let r = g.r(x + 14, yy, x + 46, yy + 32); let id = 2000 + (j * 7 + i) as u32; if d == self.day { g.fill(&r, 16, k.accent, 256); g.hit(r, id); } else { g.row(&r, 16, id, d == t); } let n = u(&format!("{}", d.d)); g.mid(if d == t { BOLD } else { BODY }, &n, &r, if d == self.day { k.on } else if d.m != self.day.m { k.dim } else { k.text }); if self.events.iter().any(|e| e.0 == key(d) || !e.0.starts_with("*d") && repeats(&e.0, weekday(d))) { g.fill(&g.r(x + 28, yy + 27, x + 32, yy + 31), 2, if d == self.day { k.on } else { k.accent }, 256); } } }
        let mut y = y + 24 + rows * rh; for i in self.of_day().into_iter().take(3) { let r = g.r(16, y, 438, y + 26); g.row(&r, 10, 3000 + i as u32, false); g.fill(&g.r(24, y + 6, 27, y + 20), 2, k.accent, 256); let how = crate::extra::often_text(&self.events[i].0); g.text(BODY, &self.events[i].1.clone(), &g.r(36, y, if how.is_empty() { 400 } else { 290 }, y + 26), k.text); if !how.is_empty() { g.right(SMALL, &u(&how), &g.r(290, y, 404, y + 26), k.dim); } if g.hot == 3000 + i as u32 { g.sym(11, 0xE711, &g.r(408, y, 434, y + 26), k.dim); } y += 28; }
        let r = g.r(16, y + 4, 438, y + 40); let hint = if self.day == t { u("Add to today: lunch 13:00") } else { cat(&[&u("Add to "), &date(self.day, "d MMMM")]) }; g.field(&self.plan, &String::from_utf16_lossy(&hint), 0xE787, &r); g.hit(r, 31);
    } }
    fn click(&mut self, id: u32, right: bool) { unsafe {
        let bar = FindWindowW(uz("FeatherBar").as_ptr(), null()); let secs = |s: usize| { PostMessageW(bar, bar::WM_ALARM, s, 0); };
        match id {
            1 => { shell::me("--settings"); sheet::close(); }
            2..=4 => { let w = [media::BACK, media::TOGGLE, media::NEXT][id as usize - 2]; if id == 3 { let at = self.at(); if let Some(s) = &mut self.song { s.at = at; s.playing = !s.playing; } self.got = GetTickCount64(); } spawn(move || media::press(w)); self.ticks = if id == 3 { 0 } else { 100 }; }
            10 => secs(0), 11 => secs(300), 12 => secs(900), 13 => secs(1500), 20..=22 => { self.tab = id as usize - 20; self.pos = 0.0; self.to = 0.0; if self.tab > 0 { self.focus(true); } else { self.focus(false); } }
            25 => { self.items[self.tab].clear(); store(FILES[self.tab], &[]); } 26 => { let v: Vec<W> = self.items[1].iter().map(|f| f.1.clone()).collect(); ui::clip_put(sheet::window(), &v, false); sheet::close(); } 30 => self.focus(false), 31 => self.focus(true),
            40 | 42 => { let d = if id == 40 { -1 } else { 1 }; if self.month { let mut m = Day { d: 1, ..self.day }; m = shift(m, if d < 0 { -1 } else { 31 }); m.d = self.day.d.min(days(m.y, m.m)); self.day = m; } else { self.day = shift(self.day, d * 7); } sheet::resize(); } 41 => { self.month = !self.month; sheet::resize(); }
            1000..=1999 => self.change(id as usize - 1000, right),
            2000..=2999 => { let f = if self.month { Day { d: 1, ..self.day } } else { self.day }; let w = shift(f, -((weekday(f) - self.first + 7) % 7)); self.day = shift(w, id as i32 - 2000); self.focus(true); sheet::resize(); }
            3000.. => { let i = id as usize - 3000; if i < self.events.len() { self.events.remove(i); store("events.ini", &self.events); sheet::resize(); } } _ => {}
        }
    } }
    fn key(&mut self, k: u16) -> bool {
        match k { VK_TAB => { let p = self.plan.off; if p || self.tab == 0 { self.focus(p); } true }
            VK_RETURN => { if !self.plan.off { let t = self.plan.take(); if !t.is_empty() { self.events.push((key(self.day), t)); self.events.sort_by_key(|e| (e.0.clone(), time_in(&e.1).unwrap_or(0))); store("events.ini", &self.events); sheet::resize(); } } else { let t = self.add.take(); if !t.is_empty() { self.items[0].insert(0, (String::from("0"), t)); store(FILES[0], &self.items[0]); } } true }
            k => if self.plan.off { self.add.key(k) } else { self.plan.key(k) } }
    }
    fn ch(&mut self, c: u16) { if self.plan.off { self.add.ch(c); } else { self.plan.ch(c); } }
    fn wheel(&mut self, _: u32, d: i32) { let h = if self.tab == 2 { 48 } else { 34 }; let v = if self.tab == 0 { 106 } else { 148 }; self.to = (self.to as i32 - d * 68).clamp(0, (self.items[self.tab].len() as i32 * h - v).max(0)) as f32; sheet::moving(); }
    fn drags(&self, id: u32) -> bool { id == 5 }
    fn drag(&mut self, _: u32, at: i32, end: bool) { unsafe { if let Some(s) = &mut self.song { s.at = s.len * at as i64 / 1000; self.got = GetTickCount64(); let ms = s.at; if end { spawn(move || media::seek(ms)); } } } }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, l: isize) { unsafe { match m {
        WM_TIMER if w == 2 => { self.ticks += 1; if self.ticks > 100 { self.ticks = 0; ask(true); } else if self.ticks % 3 == 0 { ask(false); } if self.song.as_ref().is_some_and(|s| s.playing) || now().wSecond == 0 { sheet::again(); } }
        WM_SONG => { let mut n = *Box::from_raw(l as *mut Option<Song>); self.got = GetTickCount64(); let had = self.song.is_some(); if w == 0 { if let (Some(n), Some(o)) = (&mut n, &mut self.song) { if n.title == o.title { n.art = o.art.take(); } else { self.ticks = 100; } } else if n.is_some() { self.ticks = 100; } } self.song = n; if had != self.song.is_some() { sheet::resize(); } sheet::again(); }
        _ => {}
    } } }
}
pub unsafe fn run(x: i32, y: i32, w: i32) {
    sheet::run("FeatherPanel", x, y, w, false, || {
        let mut f = 0u32; GetLocaleInfoEx(null(), LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, &mut f as *mut _ as _, 2); ask(true); sheet::timer(2, 1000);
        Box::new(Home { song: None, got: 0, tab: 0, items: [ini::load(FILES[0]), ini::load(FILES[1]), ini::load(FILES[2])], events: ini::load("events.ini"), day: today(), month: false, add: Field::default(), plan: Field { off: true, ..Field::default() }, pos: 0.0, to: 0.0, first: (f % 7) as i32, ticks: 0 })
    });
}
/// Forgets everything the panel keeps (used by the uninstaller).
pub fn files() -> [&'static str; 4] { [FILES[0], FILES[1], FILES[2], "events.ini"] }
