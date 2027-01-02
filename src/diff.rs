//! Two text files side by side, with what is different. A panel of its own; nothing is written.
use crate::{fs, glass::{pal, rc}, rt::*, sheet::{self, Ui, View, BODY, BOLD, SMALL}};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

/// The font with letters of one width.
const MONO: (i32, i32) = (13, 1);
const LINE: i32 = 19;
const NONE: u32 = u32::MAX;
const TOP: i32 = 92;
#[derive(Clone, Copy, PartialEq)] enum Kind { Same, Changed, Left, Right, Gap }
/// A line of the picture. For a gap, `a` is how many lines are left out.
#[derive(Clone, Copy)] struct Row { a: u32, b: u32, kind: Kind }
struct Side { path: W, text: W, lines: Vec<(usize, usize)>, ok: bool }
struct Diff { s: [Side; 2], all: Vec<Row>, rows: Vec<Row>, starts: Vec<usize>, short: bool, loose: bool, pos: f32, to: f32, off: usize, w: i32, h: i32, same: bool, at: usize }

fn side(p: &[u16]) -> Side {
    let b = fs::read(p, 16 << 20); let big = b.as_ref().is_some_and(|b| b.len() >= 16 << 20); let t = b.map(|b| crate::edit::decode(&b).0); let ok = !big && t.as_ref().is_some_and(|t| !t.contains(&0)); let text = if ok { t.unwrap_or_default() } else { vec![] };
    let mut lines = vec![]; let mut a = 0; for (i, &c) in text.iter().enumerate() { if c == 13 { lines.push((a, i)); a = i + 1; } } if a < text.len() { lines.push((a, text.len())); } Side { path: p.to_vec(), text, lines, ok }
}
/// Eugene Myers' way to the fewest changes; nothing if there are more than `most`.
fn myers(a: &[u32], b: &[u32], most: usize) -> Option<Vec<(u32, u32)>> {
    let (n, m) = (a.len() as i32, b.len() as i32); let most = most.min(a.len() + b.len()) as i32; let mut v = vec![0i32; 2 * most as usize + 3]; let mid = most + 1; let mut trail: Vec<Vec<i32>> = vec![];
    for d in 0..=most {
        // Only the part that this round looks at is kept.
        trail.push(v[(mid - d - 1) as usize..=(mid + d + 1) as usize].to_vec()); let mut k = -d;
        while k <= d {
            let i = (mid + k) as usize; let mut x = if k == -d || k != d && v[i - 1] < v[i + 1] { v[i + 1] } else { v[i - 1] + 1 }; let mut y = x - k; while x < n && y < m && a[x as usize] == b[y as usize] { x += 1; y += 1; } v[i] = x;
            if x >= n && y >= m {
                let mut out = vec![]; let (mut x, mut y) = (n, m);
                for d in (0..=d).rev() { let t = &trail[d as usize]; let at = |k: i32| t[(k + d + 1) as usize]; let k = x - y; let from = if k == -d || k != d && at(k - 1) < at(k + 1) { k + 1 } else { k - 1 }; let px = if d == 0 { 0 } else { at(from) }; let py = if d == 0 { 0 } else { px - from }; while x > px && y > py { x -= 1; y -= 1; out.push((x as u32, y as u32)); } x = px; y = py; }
                out.reverse(); return Some(out);
            } k += 2;
        }
    } None
}
/// Which lines belong together. Very different files are first held together by lines that are there only once in each.
fn pairs(a: &[u32], b: &[u32], (oa, ob): (u32, u32), out: &mut Vec<(u32, u32)>, deep: u32) {
    let p = a.iter().zip(b).take_while(|x| x.0 == x.1).count(); for i in 0..p as u32 { out.push((oa + i, ob + i)); } let (a2, b2) = (&a[p..], &b[p..]); let s = a2.iter().rev().zip(b2.iter().rev()).take_while(|x| x.0 == x.1).count(); let (a2, b2) = (&a2[..a2.len() - s], &b2[..b2.len() - s]); let (qa, qb) = (oa + p as u32, ob + p as u32);
    if !a2.is_empty() && !b2.is_empty() {
        if let Some(v) = myers(a2, b2, 1200) { out.extend(v.iter().map(|x| (qa + x.0, qb + x.1))); } else if deep < 40 {
            let mut n: alloc::collections::BTreeMap<u32, [u32; 4]> = Default::default(); for (i, &x) in a2.iter().enumerate() { let e = n.entry(x).or_default(); e[0] += 1; e[1] = i as u32; } for (i, &x) in b2.iter().enumerate() { let e = n.entry(x).or_default(); e[2] += 1; e[3] = i as u32; }
            let mut once: Vec<(u32, u32)> = n.values().filter(|e| e[0] == 1 && e[2] == 1).map(|e| (e[1], e[3])).collect(); once.sort_unstable();
            // The longest row of them that is in order on both sides.
            let mut ends: Vec<usize> = vec![]; let mut back = vec![usize::MAX; once.len()]; for (i, x) in once.iter().enumerate() { let k = ends.partition_point(|&e| once[e].1 < x.1); if k > 0 { back[i] = ends[k - 1]; } if k == ends.len() { ends.push(i); } else { ends[k] = i; } }
            let mut keep = vec![]; let mut i = ends.last().copied().unwrap_or(usize::MAX); while i != usize::MAX { keep.push(once[i]); i = back[i]; } keep.reverse();
            if !keep.is_empty() { let (mut x, mut y) = (0u32, 0u32); for (i, j) in keep { pairs(&a2[x as usize..i as usize], &b2[y as usize..j as usize], (qa + x, qb + y), out, deep + 1); out.push((qa + i, qb + j)); x = i + 1; y = j + 1; } pairs(&a2[x as usize..], &b2[y as usize..], (qa + x, qb + y), out, deep + 1); }
        }
    }
    let (ea, eb) = (oa + (a.len() - s) as u32, ob + (b.len() - s) as u32); for i in 0..s as u32 { out.push((ea + i, eb + i)); }
}
/// As it is shown: a tab reaches to the next fourth place, other signs without a shape become spaces.
fn plain(t: &[u16]) -> W { let mut o = Vec::with_capacity(t.len()); for &c in t.iter().take(20_000) { if c == 9 { loop { o.push(32); if o.len() % 4 == 0 { break; } } } else { o.push(if c < 32 { 32 } else { c }); } } o }
impl Diff {
    fn line(&self, k: usize, i: u32) -> &[u16] { let s = &self.s[k]; s.lines.get(i as usize).map_or(&[], |l| &s.text[l.0..l.1]) }
    fn compare(&mut self) {
        let mut ids: alloc::collections::BTreeMap<W, u32> = Default::default(); let v: [Vec<u32>; 2] = [0, 1].map(|k| (0..self.s[k].lines.len() as u32).map(|i| { let l = self.line(k, i); let key: W = if self.loose { l.iter().copied().filter(|&c| c != 32 && c != 9 && c != 160).collect() } else { l.to_vec() }; let n = ids.len() as u32; *ids.entry(key).or_insert(n) }).collect()); drop(ids);
        let mut p = vec![]; pairs(&v[0], &v[1], (0, 0), &mut p, 0); p.push((v[0].len() as u32, v[1].len() as u32)); self.all.clear(); let (mut x, mut y) = (0, 0); let end = p.len() - 1;
        for (n, &(i, j)) in p.iter().enumerate() {
            while x < i && y < j { self.all.push(Row { a: x, b: y, kind: Kind::Changed }); x += 1; y += 1; } while x < i { self.all.push(Row { a: x, b: NONE, kind: Kind::Left }); x += 1; } while y < j { self.all.push(Row { a: NONE, b: y, kind: Kind::Right }); y += 1; }
            if n < end { self.all.push(Row { a: i, b: j, kind: Kind::Same }); x = i + 1; y = j + 1; }
        }
        self.lay(); self.pos = 0.0; self.to = 0.0; self.at = usize::MAX;
    }
    fn lay(&mut self) {
        let n = self.all.len(); self.rows.clear(); self.starts.clear(); let mut near = vec![!self.short; n]; if self.short { for i in 0..n { if self.all[i].kind != Kind::Same { near[i.saturating_sub(3)..(i + 4).min(n)].fill(true); } } }
        let mut i = 0; while i < n { if near[i] { let d = self.all[i].kind != Kind::Same; if d && (i == 0 || self.all[i - 1].kind == Kind::Same) { self.starts.push(self.rows.len()); } self.rows.push(self.all[i]); i += 1; } else { let a = i; while i < n && !near[i] { i += 1; } self.rows.push(Row { a: (i - a) as u32, b: 0, kind: Kind::Gap }); } }
        if cfg!(feature = "hidden-desktop-tests") { let t: String = self.all.iter().map(|r| format!("{}{} {}\r\n", match r.kind { Kind::Same => '=', Kind::Changed => '*', Kind::Left => '<', _ => '>' }, r.a as i32, r.b as i32)).collect(); fs::write(&join(&env("APPDATA"), &u("Feather\\diff.txt")), format!("{} {} {}\r\n{}", self.rows.len(), self.starts.len(), self.say(), t).as_bytes()); }
    }
    fn say(&self) -> String { if !self.s[0].ok || !self.s[1].ok { return String::from("Only text files up to 16 MB can be compared"); } match self.starts.len() { 0 => String::from(if self.same { "Both files are the same" } else if self.loose { "The same apart from spaces, encoding or line ends" } else { "The same text; only the encoding or the line ends differ" }), 1 => String::from("1 difference"), n => format!("{} differences", n) } }
    fn view(&self) -> i32 { self.h - TOP - 46 }
    fn max(&self) -> f32 { (self.rows.len() as i32 * LINE - self.view()).max(0) as f32 }
    fn scroll(&mut self, to: f32) { self.to = to.clamp(0.0, self.max()); sheet::moving(); }
    /// To the next place that is different, or the one before.
    fn jump(&mut self, on: bool) {
        let n = self.starts.len(); if n == 0 { return; } self.at = if self.at == usize::MAX { let here = (self.to / LINE as f32) as usize; let k = self.starts.partition_point(|&s| s < here); if on { k.min(n - 1) } else { k.saturating_sub(1) } } else if on { (self.at + 1) % n } else { (self.at + n - 1) % n };
        let y = self.starts[self.at] as i32 * LINE - 4 * LINE; self.scroll(y as f32);
    }
}
impl View for Diff {
    fn size(&mut self) -> (i32, i32) { (self.w, self.h) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; let (w, h) = (self.w, self.h); let half = (w - 32) / 2; let (red, green) = if k.dark { (0xff6b6b, 0x57d38c) } else { (0xd93025, 0x188038) };
        g.button(13, 0xE711, &g.r(w - 50, 10, w - 14, 46), 1); g.text((17, 600), &u(&self.say()), &g.r(24, 10, w - 480, 46), k.text);
        g.pill("Ignore spaces", &g.r(w - 404, 14, w - 292, 42), 3, self.loose); g.pill("Only differences", &g.r(w - 284, 14, w - 152, 42), 2, self.short); g.button(13, 0xE74A, &g.r(w - 138, 10, w - 102, 46), 4); g.button(13, 0xE74B, &g.r(w - 98, 10, w - 62, 46), 5);
        for i in 0..2 { let x = 16 + i as i32 * half; let r = g.r(x, 54, x + half - 8, 84); g.row(&r, 8, 6 + i as u32, false); let t = &self.s[i].path; let n = base(t); g.text(BOLD, n, &g.r(x + 10, 54, x + half / 2, 84), k.text); let q = g.wide(BOLD, n).min(p(half / 2 - 10)); g.text(SMALL, &parent(t), &rc(r.left + p(20) + q, r.top, r.right - p(8), r.bottom), k.dim); }
        let v = g.r(16, TOP, w - 12, h - 46); g.clip(Some(v)); let off = p(self.pos as i32); let one = g.wide(MONO, &[48u16; 100]).max(100); let step = p(LINE); let first = (off / step).max(0) as usize; let count = ((v.bottom - v.top) / step) as usize + 2;
        for (n, r) in self.rows.iter().enumerate().skip(first).take(count) {
            let t = v.top + n as i32 * step - off; if let Kind::Gap = r.kind { g.fill(&rc(v.left, t, v.right - p(8), t + step), 0, k.ink, 14); g.mid(SMALL, &u(&format!("{} equal lines", r.a)), &rc(v.left, t, v.right, t + step), k.dim); continue; }
            let text = [plain(self.line(0, r.a)), plain(self.line(1, r.b))];
            // Of a changed line, the part that is not the same on both sides.
            let (a, z) = if r.kind == Kind::Changed { let a = text[0].iter().zip(&text[1]).take_while(|x| x.0 == x.1).count(); let z = text[0][a..].iter().rev().zip(text[1][a..].iter().rev()).take_while(|x| x.0 == x.1).count(); (a, z) } else { (0, 0) };
            for i in 0..2 {
                let x = v.left + i as i32 * p(half); let q = rc(x, t, x + p(half - 8), t + step); let num = [r.a, r.b][i]; if num == NONE { g.fill(&q, 0, k.ink, 8); continue; } let c = [red, green][i]; if r.kind != Kind::Same { g.fill(&q, 0, c, 34); }
                g.right(SMALL, &u(&format!("{}", num + 1)), &rc(x, t, x + p(44), t + step), k.dim); let body = rc(x + p(54), t, q.right - p(4), t + step); let l = &text[i]; if r.kind == Kind::Changed { let (a, z) = (a.max(self.off) - self.off, (l.len() - z).max(self.off) - self.off); if z > a { let s = |n: usize| body.left + (n as i64 * one as i64 / 100).min(1 << 20) as i32; let e = s(z).min(body.right); if s(a) < e { g.fill(&rc(s(a), t, e, t + step), 2, c, 90); } } }
                let most = ((body.right - body.left) as usize * 100 / one as usize) + 1; let l = l.get(self.off..).unwrap_or(&[]); g.text(MONO, &l[..l.len().min(most)], &rc(body.left, t, body.right + p(20), t + step), k.text);
            }
        }
        g.clip(None); g.thumb(&g.r(16, TOP, w - 8, h - 46), self.rows.len() as i32 * step, off); g.text(SMALL, &u("N and P: next and previous difference     Left and Right: along the lines     Click a name to edit that file"), &g.r(24, h - 40, w - 24, h - 12), k.dim); let _ = BODY;
    }
    fn click(&mut self, id: u32, _: bool) { match id { 1 => sheet::close(), 2 => { self.short = !self.short; self.lay(); self.at = usize::MAX; self.pos = 0.0; self.to = 0.0; } 3 => { self.loose = !self.loose; self.compare(); } 4 | 5 => self.jump(id == 5), 6 | 7 => unsafe { crate::edit::open(&self.s[id as usize - 6].path) }, _ => {} } }
    fn key(&mut self, k: u16) -> bool {
        let page = (self.view() - LINE) as f32; match k { VK_DOWN => self.scroll(self.to + LINE as f32 * 3.0), VK_UP => self.scroll(self.to - LINE as f32 * 3.0), VK_NEXT => self.scroll(self.to + page), VK_PRIOR => self.scroll(self.to - page), VK_HOME => self.scroll(0.0), VK_END => self.scroll(1e9), VK_RIGHT => self.off = (self.off + 8).min(20_000), VK_LEFT => self.off = self.off.saturating_sub(8),
            VK_F8 => { let back = unsafe { GetKeyState(VK_SHIFT as i32) < 0 }; self.jump(!back); } 0x4E => self.jump(true), 0x50 => self.jump(false), VK_F5 => { for i in 0..2 { self.s[i] = side(&self.s[i].path); } self.look(); self.compare(); } _ => return false } true
    }
    fn wheel(&mut self, _: u32, d: i32) { self.scroll(self.to - d as f32 * LINE as f32 * 3.0); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
}
impl Diff { fn look(&mut self) { let b = [0, 1].map(|i| fs::read(&self.s[i].path, 16 << 20)); self.same = b[0].is_some() && b[0] == b[1]; } }
/// `--diff a b`
pub unsafe fn run(a: &[u16], b: &[u16]) {
    let old = FindWindowW(uz("FeatherDiff").as_ptr(), core::ptr::null()); if !old.is_null() { PostMessageW(old, WM_CLOSE, 0, 0); for _ in 0..40 { if IsWindow(old) == 0 { break; } windows_sys::Win32::System::Threading::Sleep(25); } }
    sheet::run("FeatherDiff", 0, 0, 0, true, || { let dpi = sheet::rounded(96).max(96); let (w, h) = ((GetSystemMetrics(SM_CXSCREEN) * 96 / dpi - 120).clamp(820, 1400), (GetSystemMetrics(SM_CYSCREEN) * 96 / dpi - 140).clamp(480, 860)); let mut d = Diff { s: [side(a), side(b)], all: vec![], rows: vec![], starts: vec![], short: false, loose: false, pos: 0.0, to: 0.0, off: 0, w, h, same: false, at: usize::MAX }; d.look(); d.compare(); Box::new(d) });
}
