//! All of Feather's settings in one text file, for another PC or a fresh start. History, notes, copied things and passwords are not in it.
use crate::{ini, rt::*};

const FILES: [&str; 8] = ["bar.ini", "start.ini", "feather.ini", "view.ini", "views.ini", "tags.ini", "sets.ini", "wm.ini"];
const FIRST: &str = "Feather settings 1";
/// Where the settings of before go when a file is brought back.
pub const BEFORE: &str = "settings before.txt";

pub fn all() -> Vec<u8> {
    let mut t = vec![0xFEFFu16]; let mut line = |p: &[&[u16]]| { for x in p { t.extend_from_slice(x); } t.extend_from_slice(&[13, 10]); }; line(&[&u(FIRST)]);
    for f in FILES { let v = ini::load(f); if v.is_empty() { continue; } line(&[&u("["), &u(f), &u("]")]); for (k, v) in v { line(&[&u(&k), &u("="), &v]); } }
    t.iter().flat_map(|c| c.to_le_bytes()).collect()
}
/// The parts of such a file, or nothing if it isn't one. Only files named above are ever written, so it can't touch anything else.
fn parts(b: &[u8]) -> Option<Vec<(&'static str, Vec<(String, W)>)>> {
    let t: W = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).filter(|&c| c != 0xFEFF && c != 13).collect(); let mut l = t.split(|&c| c == 10); if l.next()? != &u(FIRST)[..] { return None; }
    let mut v: Vec<(&'static str, Vec<(String, W)>)> = vec![]; let mut known = false;
    for l in l { // A value may have such brackets too, but the name of a part has no "=".
        if l.first() == Some(&91) && l.last() == Some(&93) && !l.contains(&61) { let n = FILES.iter().find(|f| is(&l[1..l.len() - 1], f)); known = n.is_some(); if let Some(n) = n { v.push((n, vec![])); } continue; }
        if !known { continue; } if let (Some(i), Some(p)) = (l.iter().position(|&c| c == 61), v.last_mut()) { p.1.push((String::from_utf16_lossy(&l[..i]), l[i + 1..].to_vec())); } }
    v.retain(|p| !p.1.is_empty()); if v.is_empty() { None } else { Some(v) }
}
/// Whether the file held settings and they are in place now.
pub fn back(b: &[u8]) -> bool {
    let Some(v) = parts(b) else { return false }; crate::fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &u(BEFORE)), &all());
    for (f, kv) in v { ini::save(f, &kv.iter().map(|x| (x.0.as_str(), x.1.clone())).collect::<Vec<_>>()); } true
}
