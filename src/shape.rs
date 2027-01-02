//! What the editor can do to a piece of text: letters, lines, JSON. Lines end with 13 here.
use crate::{fs::natcmp, rt::*};

pub const ACTS: [(u32, &str); 24] = [(70, "UPPER CASE\tCtrl+Shift+U"), (71, "lower case\tCtrl+U"), (72, "First Letters Large"), (0, ""), (73, "Sort lines"), (74, "Sort lines, last first"), (75, "Remove repeated lines"), (76, "Remove empty lines"), (77, "Remove spaces at line ends"), (78, "Join lines"), (90, "Remove spaces around lines"), (91, "Number the lines"), (92, "Turn the order of lines around"), (0, ""), (79, "Tabs to spaces"), (80, "Indent JSON"), (81, "JSON in one line"), (0, ""), (93, "Write as in a web address (%20)"), (94, "Read a web address"), (95, "To Base64"), (96, "From Base64"), (0, ""), (82, "Count words")];
fn upper(c: u16) -> u16 { let mut b = [c]; unsafe { windows_sys::Win32::UI::WindowsAndMessaging::CharUpperBuffW(b.as_mut_ptr(), 1); } b[0] }
fn blank(c: u16) -> bool { matches!(c, 32 | 9 | 13 | 10 | 160 | 12) }
fn letter(c: u16) -> bool { c > 127 && c != 160 && !(0x2000..0x2070).contains(&c) || (c as u8 as char).is_ascii_alphanumeric() && c < 128 }
/// Whether `id` works on whole lines.
pub fn lines(id: u32) -> bool { (73..=78).contains(&id) || (90..=92).contains(&id) }
/// Nothing if it is not what `id` needs.
pub fn shape(id: u32, t: &[u16]) -> Option<W> {
    // A line end at the very end stays where it is.
    let end = lines(id) && t.last() == Some(&13); let t = if end { &t[..t.len() - 1] } else { t }; let join = |v: Vec<&[u16]>| -> W { let mut o = Vec::with_capacity(t.len()); for (i, l) in v.iter().enumerate() { if i > 0 { o.push(13); } o.extend_from_slice(l); } o }; let all = || t.split(|&c| c == 13).collect::<Vec<_>>();
    let mut o = match id {
        70 => t.iter().map(|&c| upper(c)).collect(), 71 => low(t), 72 => { let mut new = true; t.iter().map(|&c| { let r = if new { upper(c) } else { lower(c) }; new = !letter(c) && c != 39 && c != 0x2019; r }).collect() }
        73 | 74 => { let mut v = all(); v.sort_by(|a, b| { let o = natcmp(a, b).then_with(|| a.cmp(b)); if id == 74 { o.reverse() } else { o } }); join(v) }
        75 => { let mut seen = alloc::collections::BTreeSet::new(); let mut v = all(); v.retain(|l| l.iter().all(|&c| blank(c)) || seen.insert(*l)); join(v) }
        76 => { let mut v = all(); v.retain(|l| !l.iter().all(|&c| blank(c))); join(v) }
        77 => join(all().into_iter().map(|l| &l[..l.iter().rposition(|&c| !blank(c)).map_or(0, |i| i + 1)]).collect()),
        78 => { let mut o: W = vec![]; for l in all() { let a = l.iter().position(|&c| !blank(c)); let Some(a) = a else { continue }; let z = l.iter().rposition(|&c| !blank(c)).unwrap_or(a) + 1; if !o.is_empty() { o.push(32); } o.extend_from_slice(&l[a..z]); } o }
        79 => { let mut o = Vec::with_capacity(t.len()); let mut n = 0; for &c in t { if c == 9 { loop { o.push(32); n += 1; if n % 4 == 0 { break; } } } else { o.push(c); n = if c == 13 { 0 } else { n + 1 }; } } o }
        80 | 81 => { let mut j = Json { t, i: 0, o: Vec::with_capacity(t.len() * 2), one: id == 81 }; j.value(0)?; j.gap(); if j.i < t.len() { return None; } j.o }
        90 => join(all().into_iter().map(|l| match l.iter().position(|&c| !blank(c)) { Some(a) => &l[a..=l.iter().rposition(|&c| !blank(c)).unwrap_or(a)], None => &[] }).collect()),
        91 => { let v = all(); let w = format!("{}", v.len()).len(); let mut o: W = vec![]; for (i, l) in v.iter().enumerate() { if i > 0 { o.push(13); } o.extend(u(&format!("{:>w$}  ", i + 1, w = w))); o.extend_from_slice(l); } o }
        92 => { let mut v = all(); v.reverse(); join(v) }
        93 => u(&crate::extra::web(&plain(t))), 94 => lined(&crate::extra::unweb(&plain(t))?), 95 => u(&crate::extra::base64(plain(t).as_bytes())), 96 => lined(&crate::extra::unbase64(&plain(t))?),
        _ => return None };
    if end { o.push(13); } Some(o)
}
fn plain(t: &[u16]) -> String { String::from_utf16_lossy(t).replace('\r', "\n") }
fn lined(t: &str) -> W { u(&t.replace("\r\n", "\r").replace('\n', "\r")) }
/// Words, signs and lines of a text.
pub fn count(t: &[u16]) -> String { let words = t.split(|&c| blank(c)).filter(|w| w.iter().any(|&c| letter(c))).count(); let signs = t.iter().filter(|&&c| c != 13 && !(0xDC00..0xE000).contains(&c)).count(); let n = t.iter().filter(|&&c| c == 13).count() + (t.last().is_some_and(|&c| c != 13)) as usize; format!("{} words, {} characters, {} lines", words, signs, n) }

/// Checks JSON and writes it anew; names, texts and numbers stay as they are, letter by letter.
struct Json<'a> { t: &'a [u16], i: usize, o: W, one: bool }
impl Json<'_> {
    fn now(&self) -> u16 { self.t.get(self.i).copied().unwrap_or(0) }
    fn gap(&mut self) { while matches!(self.now(), 32 | 9 | 13 | 10) { self.i += 1; } }
    fn take(&mut self) { self.o.push(self.now()); self.i += 1; }
    fn line(&mut self, deep: usize) { if !self.one { self.o.push(13); for _ in 0..deep * 2 { self.o.push(32); } } }
    fn digits(&mut self) -> Option<()> { if !(48..58).contains(&self.now()) { return None; } while (48..58).contains(&self.now()) { self.take(); } Some(()) }
    fn text(&mut self) -> Option<()> {
        if self.now() != 34 { return None; } self.take(); loop { match self.now() { 34 => { self.take(); return Some(()); } 92 => { self.take(); match self.now() { 34 | 92 | 47 | 98 | 102 | 110 | 114 | 116 => self.take(), 117 => { self.take(); for _ in 0..4 { if !char::from_u32(self.now() as u32).is_some_and(|c| c.is_ascii_hexdigit()) { return None; } self.take(); } } _ => return None } } c if c < 32 => return None, _ => self.take() } }
    }
    fn value(&mut self, deep: usize) -> Option<()> {
        if deep > 200 { return None; } self.gap(); match self.now() {
            c @ (123 | 91) => {
                self.take(); self.gap(); if self.now() == c + 2 { self.take(); return Some(()); }
                loop { self.line(deep + 1); self.gap(); if c == 123 { self.text()?; self.gap(); if self.now() != 58 { return None; } self.take(); if !self.one { self.o.push(32); } } self.value(deep + 1)?; self.gap(); if self.now() == 44 { self.take(); continue; } if self.now() != c + 2 { return None; } self.line(deep); self.take(); return Some(()); }
            }
            34 => self.text(),
            45 | 48..=57 => { if self.now() == 45 { self.take(); } if self.now() == 48 { self.take(); } else { self.digits()?; } if self.now() == 46 { self.take(); self.digits()?; } if matches!(self.now(), 69 | 101) { self.take(); if matches!(self.now(), 43 | 45) { self.take(); } self.digits()?; } Some(()) }
            _ => { let w = ["true", "false", "null"].into_iter().map(u).find(|w| self.t[self.i.min(self.t.len())..].starts_with(w))?; self.i += w.len(); self.o.extend(w); Some(()) }
        }
    }
}
