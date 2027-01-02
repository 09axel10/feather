//! A plain window for tables: CSV files, and what other parts of Feather have to list. All text lies in one piece, so a large file costs
//! little more than its own size.
use crate::{fs, glass::{pal, rc}, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

/// `cells`: where each begins in `text` and its length, row after row, `cols` to a row. `path`: the column with a file that can be shown in its folder.
pub struct Table { title: W, head: Vec<W>, cols: usize, text: W, cells: Vec<(u32, u32)>, path: Option<usize>, file: W, hint: String, show: Vec<u32>, f: Field, by: usize, up: bool, sel: usize, pos: f32, to: f32, first: usize, wide: Vec<i32>, when: u64, note: W, drawn: usize }
const ROW: i32 = 28;
const SEEN: i32 = 440;
const MOST: usize = 128;
/// A number in millionths, also with a unit behind it such as "1.5 MB" or "12%". Nothing if it is no number.
fn number(t: &[u16]) -> Option<i128> {
    let t: String = String::from_utf16_lossy(t); let t = t.trim(); let (neg, t) = match t.strip_prefix('-') { Some(r) => (true, r), None => (false, t) }; let e = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(t.len()); let (n, unit) = t.split_at(e); if !n.starts_with(|c: char| c.is_ascii_digit()) || n.len() > 20 { return None; }
    let k: i128 = match unit.trim() { "" | "%" | "B" => 1, "KB" => 1 << 10, "MB" => 1 << 20, "GB" => 1 << 30, "TB" => 1 << 40, _ => return None };
    // The last point or comma parts the fraction, unless three digits follow a comma: then it parts the thousands.
    let cut = n.rfind(['.', ',']).filter(|&i| n.as_bytes()[i] == b'.' && n.matches('.').count() == 1 || n.as_bytes()[i] == b',' && n.len() - i != 4 && n.matches(',').count() == 1); let (a, b) = match cut { Some(i) => (&n[..i], &n[i + 1..]), None => (n, "") };
    let mut v = 0i128; for c in a.bytes().filter(|c| c.is_ascii_digit()) { v = v * 10 + (c - 48) as i128; } let mut f = 0i128; for i in 0..6 { f = f * 10 + b.as_bytes().get(i).map_or(0, |c| c.saturating_sub(48) as i128); } let v = (v * 1_000_000 + f) * k; Some(if neg { -v } else { v })
}
fn plain(v: i128) -> String { let (s, v) = if v < 0 { ("-", -v) } else { ("", v) }; let f = format!("{:06}", v % 1_000_000); let f = f.trim_end_matches('0'); if f.is_empty() { format!("{}{}", s, v / 1_000_000) } else { format!("{}{}.{}", s, v / 1_000_000, f) } }
impl Table {
    pub fn new(title: &str, head: &[&str], path: Option<usize>, hint: &str) -> Table { Table { title: u(title), head: head.iter().map(|h| u(h)).collect(), cols: head.len(), text: vec![], cells: vec![], path, file: vec![], hint: String::from(hint), show: vec![], f: Field::default(), by: usize::MAX, up: false, sel: usize::MAX, pos: 0.0, to: 0.0, first: 0, wide: vec![], when: 0, note: vec![], drawn: 0 } }
    /// What stands below it.
    pub fn note(&mut self, t: &str) { self.hint = String::from(t); }
    pub fn add(&mut self, row: &[&[u16]]) { for i in 0..self.cols { let t = row.get(i).copied().unwrap_or(&[]); self.cells.push((self.text.len() as u32, t.len() as u32)); self.text.extend_from_slice(t); } }
    pub fn len(&self) -> usize { if self.cols == 0 { 0 } else { self.cells.len() / self.cols } }
    fn cell(&self, r: usize, c: usize) -> &[u16] { let (a, n) = self.cells[r * self.cols + c]; &self.text[a as usize..(a + n) as usize] }
    fn arrange(&mut self) {
        let q = low(&self.f.text); let keep = if self.sel < self.show.len() { Some(self.show[self.sel]) } else { None };
        let mut v: Vec<u32> = (0..self.len() as u32).filter(|&r| q.is_empty() || (0..self.cols).any(|c| { let t = self.cell(r as usize, c); t.len() >= q.len() && t.windows(q.len()).any(|w| eqi(w, &q)) })).collect();
        if self.by < self.cols { let c = self.by; let n: Vec<Option<i128>> = (0..self.len()).map(|r| number(self.cell(r, c))).collect(); let up = self.up;
            v.sort_by(|&a, &b| { let (a, b) = (a as usize, b as usize); let o = match (n[a], n[b]) { (Some(x), Some(y)) => x.cmp(&y), (Some(_), None) => core::cmp::Ordering::Less, (None, Some(_)) => core::cmp::Ordering::Greater, _ => fs::natcmp(self.cell(a, c), self.cell(b, c)) }; if up { o.reverse() } else { o } }); }
        self.sel = keep.and_then(|k| v.iter().position(|&r| r == k)).unwrap_or(usize::MAX); self.show = v; self.to = self.to.min(self.most()); sheet::moving();
    }
    fn most(&self) -> f32 { (self.show.len() as i32 * ROW - SEEN).max(0) as f32 }
    /// Sum and average of the column that is sorted, over the rows in sight.
    fn sums(&self) -> String {
        if self.by >= self.cols { return String::new(); } let (mut n, mut s) = (0i128, 0i128); for &r in &self.show { let t = self.cell(r as usize, self.by); if t.last().is_some_and(|c| !(48..58).contains(c)) { if t.iter().any(|&c| c != 32) { return String::new(); } continue; } match number(t) { Some(v) => { n += 1; s += v; } None if t.is_empty() => {} None => return String::new() } }
        if n < 2 { return String::new(); } format!("   {}: sum {}, average {}", String::from_utf16_lossy(&self.head[self.by]), plain(s), plain(s / n / 10_000 * 10_000))
    }
    unsafe fn open(&mut self) { let (Some(c), Some(&r)) = (self.path, self.show.get(self.sel)) else { return }; let p = self.cell(r as usize, c).to_vec(); if p.get(1) == Some(&58) || p.starts_with(&[92, 92]) { crate::shell::launch(&mut cat(&[&[34], &exe(), &u("\" \""), &p, &[34, 0]])); } }
    /// The chosen row, or all in sight, with tabs between: that pastes into any spreadsheet.
    unsafe fn copy(&mut self, all: bool) {
        let rows: Vec<u32> = if all { self.show.clone() } else { self.show.get(self.sel).copied().into_iter().collect() }; if rows.is_empty() { return; } let mut t: W = vec![]; if all { t = self.head.join(&9); }
        for &r in &rows { if !t.is_empty() { t.extend([13, 10]); } for c in 0..self.cols { if c > 0 { t.push(9); } t.extend(self.cell(r as usize, c).iter().map(|&c| if matches!(c, 9 | 10 | 13) { 32 } else { c })); } } crate::ui::clip_text(sheet::window(), &t); self.note = u(&if rows.len() == 1 { String::from("Row copied") } else { format!("{} rows copied", rows.len()) }); sheet::again();
    }
    fn walk(&mut self, to: i32) { let n = self.show.len() as i32; if n == 0 { return; } self.sel = to.clamp(0, n - 1) as usize; let y = (self.sel as i32 * ROW) as f32; self.to = self.to.clamp((y - (SEEN - ROW) as f32).max(0.0), y); sheet::moving(); }
}
impl View for Table {
    fn size(&mut self) -> (i32, i32) { (900, 600) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.text((17, 600), &self.title, &g.r(24, 14, 480, 50), k.text); g.field(&self.f, "Search", 0xE721, &g.r(490, 14, 830, 50)); g.button(13, 0xE711, &g.r(846, 14, 882, 50), 1);
        if self.wide.is_empty() { for c in 0..self.cols { let mut w = g.wide(BOLD, &self.head[c]) + p(22); for r in 0..self.len().min(60) { let t = self.cell(r, c); w = w.max(g.wide(BODY, &t[..t.len().min(80)])); } self.wide.push((w * 100 / p(100) + 24).clamp(56, 420)); }
            // What is left over goes to the widest column.
            let all: i32 = self.wide.iter().sum(); if all < 862 { if let Some(m) = self.wide.iter_mut().max() { *m += 862 - all; } } }
        let v = g.r(16, 96, 878, 96 + SEEN); let off = p(self.pos as i32); let mut x = 16; let mut cols = vec![]; for c in self.first..self.cols { if x > 860 { break; } cols.push((c, x, (x + self.wide[c]).min(878))); x += self.wide[c]; }
        for &(c, l, r) in &cols { let q = g.r(l, 62, r, 92); g.row(&q, 8, 10 + c as u32, false); let on = self.by == c; let q = rc(q.left + p(8), q.top, q.right - p(6), q.bottom); let t = if on { cat(&[&self.head[c], &u(if self.up { " \u{2193}" } else { " \u{2191}" })]) } else { self.head[c].clone() }; g.text(if on { BOLD } else { BODY }, &t, &q, if on { k.text } else { k.dim }); }
        g.clip(Some(v)); let from = (off / p(ROW).max(1)).max(0) as usize; self.drawn = 0;
        for n in from..self.show.len().min(from + (SEEN / ROW) as usize + 2) { let r = self.show[n] as usize; let y = 96 + n as i32 * ROW; let mut q = g.r(16, 0, 872, ROW - 1); let t = g.r(0, 96, 0, 0).top + p(y - 96) - off; q.top = t; q.bottom = t + p(ROW - 1); g.row(&q, 8, 1000 + n as u32, n == self.sel); self.drawn += 1;
            for &(c, l, e) in &cols { let b = g.r(l + 8, 0, e - 8, 0); let t = self.cell(r, c); let b = rc(b.left, q.top, b.right, q.bottom); if number(t).is_some() && t.len() < 24 { g.right(BODY, t, &b, k.text); } else { let t: W = t.iter().take(400).map(|&c| if c < 32 { 32 } else { c }).collect(); g.text(BODY, &t, &b, k.text); } } }
        g.clip(None); g.thumb(&g.r(16, 96, 884, 96 + SEEN), p(self.show.len() as i32 * ROW), off);
        if self.cols > 1 && (self.first > 0 || x > 878) { g.button(12, 0xE76B, &g.r(16, 550, 46, 582), 3); g.button(12, 0xE76C, &g.r(48, 550, 78, 582), 4); }
        let t = if self.note.is_empty() { u(&format!("{} row{}{}{}", self.show.len(), if self.show.len() == 1 { "" } else { "s" }, self.sums(), if self.hint.is_empty() { String::new() } else { format!("   {}", self.hint) })) } else { self.note.clone() }; g.text(SMALL, &t, &g.r(90, 550, 690, 584), k.dim); if !self.file.is_empty() { g.pill("Edit text", &g.r(700, 550, 788, 584), 5, false); } g.pill("Copy", &g.r(796, 550, 880, 584), 2, false);
        if cfg!(feature = "hidden-desktop-tests") { let mut t: W = self.head.join(&9); for &r in self.show.iter().take(400) { t.push(10); for c in 0..self.cols { if c > 0 { t.push(9); } t.extend_from_slice(self.cell(r as usize, c)); } } t.extend(u(&format!("\n#{}", self.sums()))); fs::write(&join(&env("APPDATA"), &u("Feather\\table.txt")), String::from_utf16_lossy(&t).as_bytes()); }
    }
    fn click(&mut self, id: u32, right: bool) { unsafe { self.note = vec![]; match id {
        1 => sheet::close(), 2 => self.copy(true), 3 => self.first = self.first.saturating_sub(1), 4 => if self.first + 1 < self.cols { self.first += 1; }, 5 => { let f = self.file.clone(); crate::edit::open(&f); }
        10..=999 => { let c = id as usize - 10; if self.by == c { if self.up { self.by = usize::MAX; self.up = false; } else { self.up = true; } } else { self.by = c; self.up = false; } self.arrange(); }
        1000.. => { let n = id as usize - 1000; let now = windows_sys::Win32::System::SystemInformation::GetTickCount64(); if !right && n == self.sel && now - self.when < GetDoubleClickTime() as u64 { self.open(); } self.sel = n; self.when = now; if right { self.copy(false); } }
        _ => {} } } }
    fn key(&mut self, k: u16) -> bool { unsafe { let page = SEEN / ROW - 1; let at = if self.sel == usize::MAX { -1 } else { self.sel as i32 }; match k {
        VK_DOWN => self.walk(at + 1), VK_UP => self.walk(at - 1), VK_NEXT => self.walk(at + page), VK_PRIOR => self.walk(at - page), VK_HOME if GetKeyState(17) < 0 => self.walk(0), VK_END if GetKeyState(17) < 0 => self.walk(i32::MAX), VK_RETURN => self.open(),
        VK_LEFT if self.f.text.is_empty() => self.click(3, false), VK_RIGHT if self.f.text.is_empty() => self.click(4, false), VK_ESCAPE if !self.f.text.is_empty() => { self.f.take(); self.arrange(); } k => return self.f.key(k) } true } }
    fn ch(&mut self, c: u16) { if c == 3 { unsafe { self.copy(false); } return; } if self.f.ch(c) { self.note = vec![]; self.arrange(); } }
    fn wheel(&mut self, _: u32, d: i32) { unsafe { if GetKeyState(16) < 0 { self.click(if d > 0 { 3 } else { 4 }, false); return; } } self.to = (self.to - (d * ROW * 3) as f32).clamp(0.0, self.most()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
}
/// Shows it until it is closed. Several can be open at once.
pub unsafe fn show(mut t: Table) { let c = (1..20).map(|i| if i == 1 { String::from("FeatherTable") } else { format!("FeatherTable{}", i) }).find(|c| FindWindowW(uz(c).as_ptr(), null()).is_null()).unwrap_or(String::from("FeatherTable")); t.show = (0..t.len() as u32).collect(); sheet::run(&c, 0, 0, 0, true, move || Box::new(t)); }

/// Splits a CSV text into cells; what parts them is whichever of , ; tab and | the first line has most of.
pub fn csv(t: &[u16], path: &[u16]) -> Table {
    let first = &t[..t.iter().position(|&c| c == 13 || c == 10).unwrap_or(t.len())]; let mut in_q = false; let mut n = [0usize; 4]; for &c in first { if c == 34 { in_q = !in_q; } else if !in_q { if let Some(i) = [44u16, 59, 9, 124].iter().position(|&s| s == c) { n[i] += 1; } } } let best = (0..4).max_by_key(|&i| (n[i], 4 - i)).unwrap_or(0); let sep = [44u16, 59, 9, 124][best];
    let mut out = Table::new("", &[], None, ""); out.title = base(path).to_vec(); out.file = path.to_vec(); let mut row: Vec<W> = vec![]; let mut cell: W = vec![]; let (mut i, mut quoted) = (0, false);
    let done = |row: &mut Vec<W>, out: &mut Table| { if row.len() == 1 && row[0].is_empty() { row.clear(); return; } if out.cols == 0 { out.head = row.iter().take(MOST).enumerate().map(|(i, h)| if h.is_empty() { u(&format!("Column {}", i + 1)) } else { h.clone() }).collect(); out.cols = out.head.len(); } else { let r: Vec<&[u16]> = row.iter().map(|c| &c[..]).collect(); out.add(&r); } row.clear(); };
    while i < t.len() { let c = t[i]; i += 1; if quoted { if c == 34 { if t.get(i) == Some(&34) { cell.push(34); i += 1; } else { quoted = false; } } else { cell.push(c); } } else if c == 34 && cell.is_empty() { quoted = true; } else if c == sep { row.push(core::mem::take(&mut cell)); } else if c == 13 || c == 10 { if c == 13 && t.get(i) == Some(&10) { i += 1; } row.push(core::mem::take(&mut cell)); done(&mut row, &mut out); } else { cell.push(c); } }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); done(&mut row, &mut out); } out
}
pub fn takes(p: &[u16]) -> bool { is(ext(p), "csv") || is(ext(p), "tsv") }
/// `--table <file>`
pub unsafe fn run(p: &[u16]) {
    let Some(b) = fs::read(p, 128 << 20) else { return crate::helper::message("The file could not be opened.") }; let t = crate::edit::decode(&b).0; drop(b); let t = csv(&t, p); if t.cols == 0 { return crate::helper::message("There is no table in this file."); } show(t);
}
