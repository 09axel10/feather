//! Small answers in Start: passwords, IDs, days between dates, colours and number bases, the time elsewhere.
use crate::rt::*;
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, System::{Registry::*, SystemInformation::*, Time::*}};

const DAY: u64 = 864_000_000_000;
pub fn random<const N: usize>() -> Option<[u8; N]> { let mut b = [0u8; N]; if unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } < 0 { None } else { Some(b) } }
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
/// "remind me in 20 min to call", "remind tomorrow 9:30 dentist", "remind me to call at 3pm": days from now, and the time with the text.
pub fn remind(q: &str) -> Option<(i32, String)> {
    let mut w: Vec<&str> = q.split_whitespace().collect(); if w.len() < 2 || !w[0].eq_ignore_ascii_case("remind") { return None; } w.remove(0); let mut now: SYSTEMTIME = unsafe { zeroed() }; unsafe { GetLocalTime(&mut now); } let n = now.wHour as i32 * 60 + now.wMinute as i32;
    let same = |a: &str, b: &[&str]| b.iter().any(|b| a.eq_ignore_ascii_case(b)); let split = |x: &str| { let e = x.find(|c: char| !c.is_ascii_digit()).unwrap_or(x.len()); (x[..e].parse::<i32>().ok().filter(|n| *n < 10_000), x[e..].to_lowercase()) }; let unit = |x: &str| match x { "m" | "min" | "mins" | "minute" | "minutes" => Some(1), "h" | "hr" | "hour" | "hours" => Some(60), "day" | "days" => Some(1440), _ => None };
    let mut at = None; let mut day = 0;
    for i in 0..w.len().saturating_sub(1) { if same(w[i], &["in"]) { let (Some(k), r) = split(w[i + 1]) else { continue }; let (m, used) = if r.is_empty() { (w.get(i + 2).and_then(|x| unit(&x.to_lowercase())), 3) } else { (unit(&r), 2) }; if let Some(m) = m { at = Some(n + k * m + if m < 1440 && now.wSecond > 0 { 1 } else { 0 }); w.drain(i..i + used); break; } } }
    if at.is_none() {
        if let Some(i) = w.iter().position(|x| same(x, &["tomorrow", "today"])) { day = if same(w[i], &["tomorrow"]) { 1 } else { -1 }; w.remove(i); }
        let time = |x: &str, next: Option<&&str>| { let (Some(h), r) = split(x) else { return None }; let (m, r) = match r.strip_prefix(':') { Some(r) => { let (m, rest) = split(r); (m.filter(|m| *m < 60 && r.len() - rest.len() == 2)?, rest) } None => (-1, r) }; let (r, used) = if r.is_empty() && next.is_some_and(|x| same(x, &["am", "pm"])) { (next?.to_lowercase(), 2) } else { (r, 1) }; let h = match &*r { "am" if (1..=12).contains(&h) => h % 12, "pm" if (1..=12).contains(&h) => h % 12 + 12, "" if m >= 0 && h < 24 => h, _ => return None }; Some((h * 60 + m.max(0), used)) };
        let (i, (t, used)) = (0..w.len()).find_map(|i| time(w[i], w.get(i + 1)).map(|t| (i, t)))?; w.drain(i..i + used); if i > 0 && same(w[i - 1], &["at"]) { w.remove(i - 1); } at = Some(t + if day == 1 || day == 0 && t <= n { 1440 } else { 0 }); if day == -1 && t <= n { return None; }
    }
    if w.first().is_some_and(|x| same(x, &["me"])) { w.remove(0); } if w.first().is_some_and(|x| same(x, &["to", "about"])) { w.remove(0); } let at = at?; Some((at / 1440, format!("{:02}:{:02} {}", at / 60 % 24, at % 60, if w.is_empty() { String::from("Reminder") } else { w.join(" ") })))
}
fn two(c: u32) -> u32 { c & 255 }
/// "remind me every day at 9:30 to stretch", "remind every monday 10:00 bins", "remind every 30 min drink": the key it gets in the list of events, and the text.
pub fn often(q: &str) -> Option<(String, String)> {
    let mut w: Vec<&str> = q.split_whitespace().collect(); if w.len() < 3 || !w[0].eq_ignore_ascii_case("remind") { return None; } let i = w.iter().position(|x| x.eq_ignore_ascii_case("every"))?; let a = w.get(i + 1)?.to_lowercase(); let mut used = 2;
    let key = match &*a { "day" | "morning" | "evening" => String::from("*d"), "weekday" | "workday" => String::from("*w"), "hour" => String::from("~60"),
        _ => if let Some(k) = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().position(|d| a.len() > 2 && (d.starts_with(&*a) || a.strip_suffix('s') == Some(*d))) { format!("*{}", k + 1) } else {
            let e = a.find(|c: char| !c.is_ascii_digit()).unwrap_or(a.len()); let n: u32 = a[..e].parse().ok()?; let unit = if e < a.len() { String::from(&a[e..]) } else { used = 3; w.get(i + 2)?.to_lowercase() }; let n = match &*unit { "m" | "min" | "mins" | "minute" | "minutes" => n, "h" | "hr" | "hour" | "hours" => n.checked_mul(60)?, _ => return None }; if !(5..=720).contains(&n) { return None; } format!("~{}", n) } };
    w.drain(i..i + used); if key.starts_with('*') { return remind(&w.join(" ")).map(|r| (key, r.1)); } w.remove(0); for s in ["me", "to", "about"] { if w.first().is_some_and(|x| x.eq_ignore_ascii_case(s)) { w.remove(0); } } Some((key, if w.is_empty() { String::from("Reminder") } else { w.join(" ") }))
}
/// How such a key reads.
pub fn often_text(k: &str) -> String { let n = k.get(1..).and_then(|n| n.parse::<usize>().ok()); match (k.as_bytes().first(), n) { (Some(b'*'), Some(n)) if (1..=7).contains(&n) => format!("every {}", ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][n - 1]), (Some(b'*'), _) => String::from(if k == "*w" { "every weekday" } else { "every day" }), (Some(b'~'), Some(60)) => String::from("every hour"), (Some(b'~'), Some(n)) => format!("every {} minutes", n), _ => String::new() } }
const LOREM: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.";
/// Anything else that can be worked out from `q`, in small letters.
pub fn answer(q: &str) -> Option<W> {
    let mut now: SYSTEMTIME = unsafe { zeroed() }; unsafe { GetLocalTime(&mut now); } let t = ticks(&now)?; let today = t - t % DAY; let days = |n: u64| format!("{} day{}", n, if n == 1 { "" } else { "s" }); if let Some(r) = chance(q) { return Some(r); }
    match q { "uptime" => { let m = unsafe { GetTickCount64() } / 60_000; let mut t = String::new(); if m >= 1440 { t += &format!("{}, ", days(m / 1440)); } return Some(u(&format!("{}{} h {} min since the PC was started", t, m / 60 % 24, m % 60))); } "ip" | "my ip" => { let t: Vec<String> = unsafe { crate::winset::adapters() }.into_iter().filter(|a| !a.1.is_empty()).map(|a| a.1).collect(); return if t.is_empty() { None } else { Some(u(&t.join(", "))) }; } "lorem" | "lorem ipsum" => return Some(u(LOREM)), _ => {} }
    if let Some(d) = if q == "week" || q == "week number" { Some(today) } else { q.strip_prefix("week of ").and_then(|d| date(d, today, false)) } { let s = stamp(d)?; let wd = (s.wDayOfWeek as u64 + 6) % 7; let th = d + 3 * DAY - wd * DAY; let y = stamp(th)?.wYear; let mut f: SYSTEMTIME = unsafe { zeroed() }; (f.wYear, f.wMonth, f.wDay) = (y, 1, 1); return Some(u(&format!("Week {} of {}", (th - ticks(&f)?) / DAY / 7 + 1, y))); }
    if let Some(d) = q.strip_prefix("age ") { let b = date(d.trim_start_matches("of "), today, true).filter(|b| *b <= today)?; let (a, n) = (stamp(b)?, stamp(today)?); let y = n.wYear - a.wYear - ((n.wMonth, n.wDay) < (a.wMonth, a.wDay)) as u16; return Some(u(&format!("{} year{}, {}", y, if y == 1 { "" } else { "s" }, days((today - b) / DAY)))); }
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
const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn base64(t: &[u8]) -> String { let mut o = String::new(); for c in t.chunks(3) { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..4 { o.push(if i <= c.len() { SIGNS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); } } o }
pub fn unbase64(t: &str) -> Option<String> { let (mut n, mut k, mut o) = (0u32, 0, vec![]); for b in t.trim().trim_end_matches('=').bytes().filter(|b| !b.is_ascii_whitespace()) { let b = match b { b'-' => b'+', b'_' => b'/', b => b }; n = n << 6 | SIGNS.iter().position(|&x| x == b)? as u32; k += 6; if k >= 8 { k -= 8; o.push((n >> k) as u8); } } let s = String::from(core::str::from_utf8(&o).ok()?); if s.is_empty() || s.chars().any(|c| c.is_control() && !c.is_whitespace()) { None } else { Some(s) } }
/// As a part of a web address.
pub fn web(t: &str) -> String { let mut o = String::new(); for b in t.bytes() { if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { o.push(b as char); } else { o += &format!("%{:02X}", b); } } o }
pub fn unweb(t: &str) -> Option<String> { let b = t.as_bytes(); let (mut o, mut i) = (vec![], 0); while i < b.len() { if b[i] == b'%' { o.push(u8::from_str_radix(t.get(i + 1..i + 3)?, 16).ok()?); i += 3; } else { o.push(if b[i] == b'+' { b' ' } else { b[i] }); i += 1; } } String::from_utf8(o).ok() }
/// What is done with the text as it was typed, capitals included: base64, and how long it is.
pub fn text(q: &str) -> Option<W> {
    let (w, t) = q.trim_start().split_once(' ')?; if t.is_empty() { return None; }
    match &*w.to_lowercase() {
        "base64" => Some(u(&base64(t.as_bytes()))), "unbase64" => unbase64(t).map(|t| u(&t)), "urlencode" => Some(u(&web(t))), "urldecode" => unweb(t).map(|t| u(&t)), "upper" | "uppercase" => Some(crate::shape::shape(70, &u(t))?), "lower" | "lowercase" => Some(low(&u(t))), "title" => crate::shape::shape(72, &u(t)), "reverse" => Some(u(&t.chars().rev().collect::<String>())),
        "md5" => hex(0x21, 16, t), "sha1" => hex(0x31, 20, t), "sha256" | "hash" => hex(0x41, 32, t), "sha512" => hex(0x61, 64, t), "morse" => morse(t),
        "length" | "count" => Some(u(&format!("{} letters, {} words", t.chars().count(), t.split_whitespace().count()))), _ => None,
    }
}
fn hex(kind: usize, n: usize, t: &str) -> Option<W> { let mut d = [0u8; 64]; if unsafe { BCryptHash(kind as _, null(), 0, t.as_ptr(), t.len() as u32, d.as_mut_ptr(), n as u32) } < 0 { return None; } Some(u(&d[..n].iter().map(|x| format!("{:02x}", x)).collect::<String>())) }
const MORSE: [&str; 36] = ["-----", ".----", "..---", "...--", "....-", ".....", "-....", "--...", "---..", "----.", ".-", "-...", "-.-.", "-..", ".", "..-.", "--.", "....", "..", ".---", "-.-", ".-..", "--", "-.", "---", ".--.", "--.-", ".-.", "...", "-", "..-", "...-", ".--", "-..-", "-.--", "--.."];
/// Letters to Morse signs, or back if there are only signs.
fn morse(t: &str) -> Option<W> {
    if t.chars().all(|c| matches!(c, '.' | '-' | ' ' | '/')) { let mut o = String::new(); for w in t.split('/') { if !o.is_empty() { o.push(' '); } for c in w.split_whitespace() { let i = MORSE.iter().position(|m| *m == c)?; o.push(if i < 10 { b'0' + i as u8 } else { b'A' + i as u8 - 10 } as char); } } return Some(u(&o)); }
    let v: Vec<String> = t.split_whitespace().map(|w| w.bytes().filter_map(|b| match b { b'0'..=b'9' => Some(MORSE[b as usize - 48]), b'a'..=b'z' => Some(MORSE[b as usize - 87]), b'A'..=b'Z' => Some(MORSE[b as usize - 55]), _ => None }).collect::<Vec<_>>().join(" ")).filter(|w| !w.is_empty()).collect(); if v.is_empty() { None } else { Some(u(&v.join(" / "))) }
}
/// A number from `a` to `b`, each as likely as the others.
fn pick(a: u64, b: u64) -> Option<u64> { let n = (b - a).checked_add(1)?; let top = u64::MAX - u64::MAX % n; for _ in 0..100 { let r = u64::from_le_bytes(random::<8>()?); if r < top { return Some(a + r % n); } } None }
/// Hundredths as a number without needless zeros.
fn cents(n: u128) -> String { let t = format!("{}.{:02}", n / 100, n % 100); String::from(t.trim_end_matches('0').trim_end_matches('.')) }
fn chance(q: &str) -> Option<W> {
    match q { "coin" | "flip a coin" => return Some(u(if pick(0, 1)? == 0 { "Heads" } else { "Tails" })), "dice" | "roll a dice" | "roll dice" => return Some(u(&format!("{}", pick(1, 6)?))), "random" => return Some(u(&format!("{}", pick(1, 100)?))), _ => {} }
    if let Some(r) = q.strip_prefix("random ") { let (a, b) = r.split_once(['-', ' ']).unwrap_or(("1", r)); let (a, b): (u64, u64) = (a.trim().parse().ok()?, b.trim_start_matches(['-', ' ']).trim().parse().ok()?); return if a < b { Some(u(&format!("{}", pick(a, b)?))) } else { None }; }
    if let Some((p, n)) = q.split_once("% of ") { let n100 = |x: &str| -> Option<u128> { let (a, b) = x.trim().split_once(['.', ',']).unwrap_or((x.trim(), "")); if a.is_empty() || a.len() > 15 || b.len() > 2 || !b.bytes().all(|c| c.is_ascii_digit()) { return None; } Some(a.parse::<u64>().ok()? as u128 * 100 + if b.is_empty() { 0 } else { b.parse::<u128>().ok()? * if b.len() == 1 { 10 } else { 1 } }) }; return Some(u(&cents((n100(p)? * n100(n)? + 5000) / 10_000))); }
    // Seconds since 1970, in world time.
    const ERA: u64 = 116_444_736_000_000_000; if q == "unix" || q == "unix time" { let mut f: FILETIME = unsafe { zeroed() }; unsafe { GetSystemTimeAsFileTime(&mut f); } return Some(u(&format!("{}", (((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) - ERA) / 10_000_000))); }
    if let Some(n) = q.strip_prefix("unix ") { let n: u64 = n.trim().parse().ok().filter(|n| *n < 200_000_000_000)?; let g = stamp(ERA + n * 10_000_000)?; let mut l: SYSTEMTIME = unsafe { zeroed() }; if unsafe { SystemTimeToTzSpecificLocalTime(null(), &g, &mut l) } == 0 { return None; } return Some(u(&format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond))); }
    if let Some(n) = q.strip_prefix("roman ") { let mut n: u32 = n.trim().parse().ok().filter(|n| (1..4000).contains(n))?; let mut o = String::new(); for (v, r) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] { while n >= v { o += r; n -= v; } } return Some(u(&o)); } None
}
/// Large cities that Windows does not name in its list of time zones, and a word of the zone they are in.
const CITIES: [(&str, &str); 6] = [("new york boston miami washington atlanta toronto montreal detroit philadelphia florida", "eastern time"), ("los angeles san francisco seattle vancouver san diego las vegas california", "pacific time"), ("chicago dallas houston austin texas new orleans winnipeg", "central time (us"), ("denver calgary salt lake city edmonton", "mountain time (us"), ("sao paulo rio de janeiro", "brasilia"), ("barcelona milan munich frankfurt zurich geneva oslo", "berlin")];
/// The time in a city, from the time zones Windows knows.
pub fn elsewhere(city: &str) -> Option<W> {
    if city.chars().count() < 3 { return None; } let find = CITIES.iter().find(|c| format!(" {}", c.0).contains(&format!(" {}", city))).map_or(city, |c| c.1); let find = u(find); let root = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones"; let mut i = 0;
    unsafe { loop {
        let mut z: DYNAMIC_TIME_ZONE_INFORMATION = zeroed(); if EnumDynamicTimeZoneInformation(i, &mut z) != 0 { return None; } i += 1; let mut b = [0u16; 200]; let mut n = 400; if RegGetValueW(HKEY_LOCAL_MACHINE, uz(&format!("{}\\{}", root, String::from_utf16_lossy(cut(&z.TimeZoneKeyName)))).as_ptr(), uz("Display").as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n) != 0 { continue; }
        // Only where a word begins: "rome", but not "jerome".
        let t = low(cut(&b)); if !t.windows(find.len()).enumerate().any(|(k, w)| w == &find[..] && (k == 0 || [32, 41, 40].contains(&t[k - 1]))) { continue; }
        let (mut g, mut l): (SYSTEMTIME, SYSTEMTIME) = zeroed(); GetSystemTime(&mut g); if SystemTimeToTzSpecificLocalTimeEx(&z, &g, &mut l) == 0 { return None; } let c = { use windows_sys::Win32::Globalization::*; let mut b = [0u16; 40]; GetTimeFormatEx(null(), TIME_NOSECONDS, &l, null(), b.as_mut_ptr(), 40); cut(&b).to_vec() };
        let mut h: SYSTEMTIME = zeroed(); GetLocalTime(&mut h); let d = if (l.wYear, l.wMonth, l.wDay) == (h.wYear, h.wMonth, h.wDay) { "today" } else if (l.wYear, l.wMonth, l.wDay) > (h.wYear, h.wMonth, h.wDay) { "tomorrow" } else { "yesterday" }; return Some(cat(&[&c, &u(&format!(", {}", d))]));
    } }
}
