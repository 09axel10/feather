//! Small answers in Start: passwords, IDs, days between dates, colours and number bases, the time elsewhere.
use crate::rt::*;
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, System::{Registry::*, SystemInformation::*, Time::*}};

const DAY: u64 = 864_000_000_000;
fn random<const N: usize>() -> Option<[u8; N]> { let mut b = [0u8; N]; if unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } < 0 { None } else { Some(b) } }
/// "password" or "password 24". Letters that look alike are left out; there is always a small and a large letter, a digit and a sign.
pub fn secret(q: &str) -> Option<W> {
    let mut w = q.split_whitespace(); if w.next()? != "password" { return None; } let n = match w.next() { None => 16, Some(n) => n.parse::<usize>().ok().filter(|n| (8..=64).contains(n))? }; if w.next().is_some() { return None; }
    const SETS: [&[u8]; 4] = [b"abcdefghijkmnpqrstuvwxyz", b"ABCDEFGHJKLMNPQRSTUVWXYZ", b"23456789", b"!#$%*+-=?@_"]; let all: Vec<u8> = SETS.concat(); let top = 256 / all.len() * all.len();
    for _ in 0..1000 { let mut o: W = vec![]; while o.len() < n { for c in random::<64>()? { if (c as usize) < top && o.len() < n { o.push(all[c as usize % all.len()] as u16); } } } if SETS.iter().all(|s| o.iter().any(|&c| s.contains(&(c as u8)))) { return Some(o); } } None
}
fn ticks(s: &SYSTEMTIME) -> Option<u64> { unsafe { let mut f: FILETIME = zeroed(); if SystemTimeToFileTime(s, &mut f) == 0 { None } else { Some((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) } } }
fn stamp(t: u64) -> Option<SYSTEMTIME> { unsafe { let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; let mut s = zeroed(); if FileTimeToSystemTime(&f, &mut s) == 0 { None } else { Some(s) } } }
fn long(s: &SYSTEMTIME) -> W { use windows_sys::Win32::Globalization::*; let mut b = [0u16; 90]; unsafe { GetDateFormatEx(null(), DATE_LONGDATE, s, null(), b.as_mut_ptr(), 90, null()); } cut(&b).to_vec() }
/// "2027-12-25", "25 dec", "dec 25 2027". Without a year: `back` takes the last one that was, otherwise the next one.
fn date(t: &str, today: u64, back: bool) -> Option<u64> {
    let at = |y: u32, m: u32, d: u32| { let mut s: SYSTEMTIME = unsafe { zeroed() }; (s.wYear, s.wMonth, s.wDay) = (y as u16, m as u16, d as u16); if y > 9000 { None } else { ticks(&s) } }; let p: Vec<&str> = t.split([' ', '-', ',']).filter(|x| !x.is_empty()).collect();
    if t.contains('-') { let [y, m, d] = p[..] else { return None }; return at(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?); } if p.len() < 2 || p.len() > 3 { return None; }
    let month = |x: &str| if x.len() < 3 { None } else { ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"].iter().position(|m| m.starts_with(x)).map(|i| i as u32 + 1) };
    let day = |x: &str| x.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().ok(); let (d, m) = if let Some(m) = month(p[1]) { (day(p[0])?, m) } else { (day(p[1])?, month(p[0])?) }; if let Some(y) = p.get(2) { return at(y.parse().ok().filter(|y| *y > 1600)?, m, d); }
    // Up to eight years on, for 29 February.
    let y = stamp(today)?.wYear as u32; (0..9).filter_map(|i| at(if back { y - i } else { y + i }, m, d)).find(|&t| if back { t <= today } else { t >= today })
}
fn two(c: u32) -> u32 { c & 255 }
/// Anything else that can be worked out from `q`, in small letters.
pub fn answer(q: &str) -> Option<W> {
    let mut now: SYSTEMTIME = unsafe { zeroed() }; unsafe { GetLocalTime(&mut now); } let t = ticks(&now)?; let today = t - t % DAY; let days = |n: u64| format!("{} day{}", n, if n == 1 { "" } else { "s" });
    if q == "uuid" || q == "guid" { let mut b = random::<16>()?; b[6] = b[6] & 15 | 64; b[8] = b[8] & 63 | 128; let mut s = String::new(); for (i, x) in b.iter().enumerate() { if [4, 6, 8, 10].contains(&i) { s.push('-'); } s += &format!("{:02x}", x); } return Some(u(&s)); }
    if let Some(d) = q.strip_prefix("days until ").or_else(|| q.strip_prefix("days to ")) { let d = date(d, today, false)?; return Some(u(&if d >= today { days((d - today) / DAY) } else { format!("{} ago", days((today - d) / DAY)) })); }
    if let Some(d) = q.strip_prefix("days since ") { let d = date(d, today, true)?; return Some(u(&if d <= today { days((today - d) / DAY) } else { format!("still {} to go", days((d - today) / DAY)) })); }
    if let Some(n) = q.strip_prefix("in ") { let (n, w) = n.split_once(' ')?; let n: u64 = n.parse().ok().filter(|n| *n < 100_000)?; let n = match w { "day" | "days" => n, "week" | "weeks" => n * 7, _ => return None }; return Some(long(&stamp(today + n * DAY)?)); }
    if let Some(c) = q.strip_prefix('#').filter(|c| c.len() == 6 || c.len() == 3) { let c = u32::from_str_radix(c, 16).ok().map(|v| if c.len() == 3 { (v >> 8 & 15) * 0x110000 + (v >> 4 & 15) * 0x1100 + (v & 15) * 0x11 } else { v })?; return Some(u(&format!("rgb({}, {}, {})", two(c >> 16), two(c >> 8), two(c)))); }
    if let Some(c) = q.strip_prefix("rgb(").and_then(|c| c.strip_suffix(')')) { let v: Vec<u8> = c.split(',').map_while(|x| x.trim().parse().ok()).collect(); let [r, g, b] = v[..] else { return None }; if c.split(',').count() != 3 { return None; } return Some(u(&format!("#{:02x}{:02x}{:02x}", r, g, b))); }
    let number = |s: &str| if let Some(h) = s.strip_prefix("0x") { u64::from_str_radix(h, 16).ok() } else if let Some(b) = s.strip_prefix("0b") { u64::from_str_radix(b, 2).ok() } else { s.parse().ok() };
    if let Some((a, b)) = q.split_once(" in ") { if let Some(n) = number(a) { match b { "hex" => return Some(u(&format!("0x{:X}", n))), "binary" | "bin" => return Some(u(&format!("0b{:b}", n))), "decimal" | "dec" => return Some(u(&format!("{}", n))), _ => {} } } }
    if q.starts_with("0x") || q.starts_with("0b") { return number(q).map(|n| u(&format!("{}", n))); }
    q.strip_prefix("time in ").and_then(|c| elsewhere(c.trim()))
}
/// Large cities that Windows does not name in its list of time zones, and a word of the zone they are in.
const CITIES: [(&str, &str); 6] = [("new york boston miami washington atlanta toronto montreal detroit philadelphia florida", "eastern time"), ("los angeles san francisco seattle vancouver san diego las vegas california", "pacific time"), ("chicago dallas houston austin texas new orleans winnipeg", "central time (us"), ("denver calgary salt lake city edmonton", "mountain time (us"), ("sao paulo rio de janeiro", "brasilia"), ("barcelona milan munich frankfurt zurich geneva oslo", "berlin")];
/// The time in a city, from the time zones Windows knows.
fn elsewhere(city: &str) -> Option<W> {
    if city.chars().count() < 3 { return None; } let find = CITIES.iter().find(|c| format!(" {}", c.0).contains(&format!(" {}", city))).map_or(city, |c| c.1); let find = u(find); let root = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones"; let mut i = 0;
    unsafe { loop {
        let mut z: DYNAMIC_TIME_ZONE_INFORMATION = zeroed(); if EnumDynamicTimeZoneInformation(i, &mut z) != 0 { return None; } i += 1; let mut b = [0u16; 200]; let mut n = 400; if RegGetValueW(HKEY_LOCAL_MACHINE, uz(&format!("{}\\{}", root, String::from_utf16_lossy(cut(&z.TimeZoneKeyName)))).as_ptr(), uz("Display").as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n) != 0 { continue; }
        // Only where a word begins: "rome", but not "jerome".
        let t = low(cut(&b)); if !t.windows(find.len()).enumerate().any(|(k, w)| w == &find[..] && (k == 0 || [32, 41, 40].contains(&t[k - 1]))) { continue; }
        let (mut g, mut l): (SYSTEMTIME, SYSTEMTIME) = zeroed(); GetSystemTime(&mut g); if SystemTimeToTzSpecificLocalTimeEx(&z, &g, &mut l) == 0 { return None; } let c = { use windows_sys::Win32::Globalization::*; let mut b = [0u16; 40]; GetTimeFormatEx(null(), TIME_NOSECONDS, &l, null(), b.as_mut_ptr(), 40); cut(&b).to_vec() };
        let mut h: SYSTEMTIME = zeroed(); GetLocalTime(&mut h); let d = if (l.wYear, l.wMonth, l.wDay) == (h.wYear, h.wMonth, h.wDay) { "today" } else if (l.wYear, l.wMonth, l.wDay) > (h.wYear, h.wMonth, h.wDay) { "tomorrow" } else { "yesterday" }; return Some(cat(&[&c, &u(&format!(", {}", d))]));
    } }
}
