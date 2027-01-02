//! "Go to or run": one box for the folders used before and for everything the menus can do. A process of its own that ends when it closes;
//! the file manager window it was opened from gets the choice as a message.
use crate::{cmd, fs, glass::{pal, rc}, ini, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::DataExchange::*, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

/// WM_COPYDATA: go to this folder; the next number opens it in a new tab, the third is the folder chosen for waiting files.
pub const GO: usize = 0xFEA2;
pub const FILE: &str = "folders.ini";
const KEEP: usize = 200;

/// Adds visited folders (the last one most recent) to the list: how often, and the path, most recent first.
pub fn remember(seen: Vec<W>) {
    if seen.is_empty() { return; } let mut v = ini::load(FILE);
    for p in seen { let n = match v.iter().position(|x| eqi(&x.1, &p)) { Some(i) => v.remove(i).0.parse::<u32>().unwrap_or(0), None => 0 }; v.insert(0, (format!("{}", n.saturating_add(1)), p)); }
    v.truncate(KEEP); ini::save(FILE, &v.iter().map(|x| (x.0.as_str(), x.1.clone())).collect::<Vec<_>>());
}
fn letter(c: u16) -> bool { c > 127 || (48..58).contains(&c) || (97..123).contains(&c) || (65..91).contains(&c) }
/// How well `q` (lower case) fits `t`; more is better. Found in one piece, it beats letters that are only in the right order.
pub fn fuzzy(q: &[u16], t: &[u16]) -> Option<i32> {
    if q.is_empty() { return Some(0); } if q.len() > t.len() { return None; } let t: W = low(t); let start = |i: usize| i == 0 || !letter(t[i - 1]); let len = t.len().min(200) as i32;
    if let Some(i) = (0..=t.len() - q.len()).filter(|&i| t[i..i + q.len()] == *q).max_by_key(|&i| (start(i), core::cmp::Reverse(i))) { return Some(1000 + if i == 0 { 300 } else if start(i) { 200 } else { 0 } + if q.len() == t.len() { 300 } else { 0 } - len); }
    // In order, each letter as early as possible, but at the start of a word if the rest still fits after that.
    let fits = |q: &[u16], t: &[u16]| { let mut k = 0; for &c in t { if k < q.len() && q[k] == c { k += 1; } } k == q.len() };
    let (mut at, mut score, mut last) = (0, 400, usize::MAX);
    for (k, &c) in q.iter().enumerate() {
        let near = (at..t.len()).find(|&i| t[i] == c)?; let far = (near..t.len()).find(|&i| t[i] == c && start(i) && fits(&q[k + 1..], &t[i + 1..]));
        let i = if last != usize::MAX && near == last + 1 { near } else { far.unwrap_or(near) }; score += if start(i) { 40 } else if last != usize::MAX && i == last + 1 { 25 } else { -10 }; last = i; at = i + 1;
    } Some(score - len)
}
#[derive(Clone)] enum What { Cmd(u32), Dir(W), Forget }
#[derive(Clone)] struct Row { text: W, side: W, glyph: u16, what: What, base: i32 }
struct Go { to: usize, files: usize, all: Vec<Row>, show: Vec<Row>, f: Field, sel: usize, pos: f32, goal: f32 }
const H: i32 = 40;
const VIEW: i32 = 400;
impl Go {
    fn find(&mut self) {
        let t = self.f.text.clone(); let q = low(&t); let parts: Vec<&[u16]> = q.split(|&c| c == 32).filter(|p| !p.is_empty()).collect(); self.sel = 0; self.goal = 0.0; self.pos = 0.0;
        let mut v: Vec<(i32, usize)> = self.all.iter().enumerate().filter_map(|(i, r)| {
            let mut s = 0; for p in &parts { s += match (fuzzy(p, &r.text), &r.what) { (Some(k), _) => k, (None, What::Dir(d)) => fuzzy(p, d).filter(|k| *k > 700)? - 500, _ => return None }; } Some((if parts.is_empty() { 0 } else { s + r.base }, i)) }).collect();
        v.sort_by_key(|x| (-x.0, x.1)); self.show = v.into_iter().take(100).map(|(_, i)| self.all[i].clone()).collect();
        // A path that is typed in full goes first.
        if t.len() > 2 && (t[1] == 58 || t.starts_with(&[92, 92])) { let a = unsafe { GetFileAttributesW(lp(&t).as_ptr()) }; if a != u32::MAX && a & fs::DIR != 0 { self.show.insert(0, Row { text: base(&t).to_vec(), side: t.clone(), glyph: 0xE8B7, what: What::Dir(t), base: 0 }); } } sheet::again();
    }
    fn act(&mut self, i: usize, tab: bool) { unsafe {
        let Some(r) = self.show.get(i) else { return }; let h = self.to as HWND;
        match &r.what {
            What::Forget => { DeleteFileW(z(&join(&join(&env("APPDATA"), &u("Feather")), &u(FILE))).as_ptr()); }
            What::Cmd(id) => { SetForegroundWindow(h); PostMessageW(h, WM_COMMAND, *id as usize, 0); }
            What::Dir(d) => { SetForegroundWindow(h); let c = COPYDATASTRUCT { dwData: GO + if self.files > 0 { 2 } else { tab as usize }, cbData: d.len() as u32 * 2, lpData: d.as_ptr() as _ }; SendMessageTimeoutW(h, WM_COPYDATA, sheet::window() as usize, &c as *const _ as isize, SMTO_ABORTIFHUNG, 3000, null_mut()); }
        } sheet::close();
    } }
    fn max(&self) -> f32 { (self.show.len() as i32 * H - VIEW).max(0) as f32 }
}
impl View for Go {
    fn size(&mut self) -> (i32, i32) { (600, 512) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.field(&self.f, match self.files { 0 => "Go to a folder or run a command", n if n & 1 == 1 => "Move to which folder?", _ => "Copy to which folder?" }, 0xE721, &g.r(16, 16, 584, 54)); let v = g.r(12, 64, 588, 64 + VIEW); let off = p(self.pos as i32); g.clip(Some(v));
        for (i, r) in self.show.iter().enumerate() {
            let mut q = g.r(12, 64 + i as i32 * H, 580, 64 + i as i32 * H + H - 2); q.top -= off; q.bottom -= off; if q.bottom < v.top || q.top > v.bottom { continue; } let sel = i == self.sel; g.row(&q, 10, 1000 + i as u32, sel); if sel { g.fill(&rc(q.left, q.top + p(11), q.left + p(3), q.bottom - p(11)), 2, k.accent, 256); }
            let dir = matches!(r.what, What::Dir(_)); g.sym(15, r.glyph, &rc(q.left + p(6), q.top, q.left + p(40), q.bottom), if dir { k.accent } else { k.dim }); let w = g.wide(BOLD, &r.text).min(p(300)); g.text(BOLD, &r.text, &rc(q.left + p(46), q.top, q.left + p(50) + w, q.bottom), k.text);
            let s = rc(q.left + p(62) + w, q.top, q.right - p(12), q.bottom); if dir { g.text(SMALL, &r.side, &s, k.dim); } else { g.right(SMALL, &r.side, &s, k.dim); }
        }
        g.clip(None); g.thumb(&g.r(12, 64, 592, 64 + VIEW), p(self.show.len() as i32 * H), off); if self.show.is_empty() { g.mid(BODY, &u("Nothing fits"), &g.r(40, 220, 560, 260), k.dim); }
        g.text(SMALL, &if self.files > 0 { u(&format!("{} item{}. Type a few letters or a whole path, then Enter", self.files / 2, if self.files / 2 == 1 { "" } else { "s" })) } else { u("Enter goes there, Ctrl+Enter opens a new tab") }, &g.r(24, 470, 576, 504), k.dim);
    }
    fn click(&mut self, id: u32, right: bool) { if id >= 1000 { self.act(id as usize - 1000, right); } }
    fn key(&mut self, k: u16) -> bool { let n = self.show.len() as i32; match k {
        VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR => { if n > 0 { let d = match k { VK_DOWN => 1, VK_UP => -1, VK_NEXT => 9, _ => -9 }; self.sel = (self.sel as i32 + d).clamp(0, n - 1) as usize; let y = (self.sel as i32 * H) as f32; self.goal = self.goal.clamp(y - (VIEW - H) as f32, y).max(0.0); sheet::moving(); } }
        VK_RETURN => self.act(self.sel, unsafe { GetKeyState(17) } < 0), k => return self.f.key(k) } true }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { self.find(); } }
    fn wheel(&mut self, _: u32, d: i32) { self.goal = (self.goal - d as f32 * 120.0).clamp(0.0, self.max()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.goal) }
}
/// `--go <window> <x> <y> <width> <files>`. `files`: 0, or how many are to be put into the folder, times 2, plus 1 to move them.
pub unsafe fn run(to: usize, x: i32, y: i32, w: i32, files: usize) {
    sheet::run("FeatherGo", x, y, w, false, || {
        let mut all: Vec<Row> = vec![]; let mut dir = |p: W, base_: i32, glyph: u16| { if !p.is_empty() && !all.iter().any(|r| matches!(&r.what, What::Dir(d) if eqi(d, &p))) { all.push(Row { text: base(&p).to_vec(), side: p.clone(), glyph, what: What::Dir(p), base: base_ }); } };
        let seen = ini::load(FILE); let some = !seen.is_empty(); for (i, (n, p)) in seen.into_iter().enumerate() { dir(p, n.parse::<i32>().unwrap_or(0).min(30) * 8 + 60 - i.min(60) as i32, 0xE8B7); }
        for (k, v) in ini::load("feather.ini") { if k == "pin" { dir(v, 80, 0xE718); } }
        let me = env("USERPROFILE"); for n in ["Desktop", "Downloads", "Documents", "Pictures", "Music", "Videos"] { let p = join(&me, &u(n)); if GetFileAttributesW(z(&p).as_ptr()) != u32::MAX { dir(p, 40, 0xE8B7); } } dir(me, 30, 0xE77B);
        let d = fs::drives(); for e in &d.ents { dir(d.name(e).to_vec(), 20, 0xEDA2); }
        for (id, t) in cmd::ITEMS.into_iter().chain(cmd::MORE) { if files == 0 && id != 0 && id != cmd::GOTO { let (a, b) = t.split_once('\t').unwrap_or((t, "")); all.push(Row { text: u(a), side: u(b), glyph: 0xE756, what: What::Cmd(id), base: 0 }); } }
        if some && files == 0 { all.push(Row { text: u("Forget the folders I visited"), side: vec![], glyph: 0xE74D, what: What::Forget, base: -100 }); }
        let mut g = Go { to, files, all, show: vec![], f: Field::default(), sel: 0, pos: 0.0, goal: 0.0 }; g.find(); Box::new(g) });
}
