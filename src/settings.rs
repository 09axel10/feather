//! One window for all settings: Feather's own, and those of Windows (in winset.rs). Every page is a list of rows that is made again after
//! each change, so that it always shows what is really set. Nothing of this stays in memory once the window is closed.
use crate::{bar, glass::{self, pal, rc}, helper::{self, add}, ini, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}, shell, shellreg, winset};
use windows_sys::Win32::{System::Registry::*, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

pub type Do = Box<dyn Fn(i64)>;
/// `Keys`: a shortcut, drawn as keys.
/// What a row offers. `Move`: a switch, and arrows that give 2 (up) and 3 (down). `Hue`: -1 wallpaper, -2 Windows, else 0-359.
pub enum Kind { Head, Text(W), Switch(bool), Pick(Vec<String>, usize), Slide(i32, i32, i32, &'static str), Go(String), Move(bool), Hue(i64), Keys(String) }
pub struct Row { pub name: String, pub sub: String, pub kind: Kind, pub act: Option<Do> }
pub type Rows = Vec<Row>;
pub fn row(name: &str, sub: &str, kind: Kind, f: impl Fn(i64) + 'static) -> Row { Row { name: String::from(name), sub: String::from(sub), kind, act: Some(Box::new(f)) } }
pub fn head(name: &str) -> Row { Row { name: String::from(name), sub: String::new(), kind: Kind::Head, act: None } }
pub fn text(name: &str, sub: &str, t: &[u16]) -> Row { Row { name: String::from(name), sub: String::from(sub), kind: Kind::Text(t.to_vec()), act: None } }
pub fn sw(name: &str, sub: &str, on: bool, f: impl Fn(bool) + 'static) -> Row { row(name, sub, Kind::Switch(on), move |v| f(v != 0)) }
pub fn pick(name: &str, sub: &str, v: &[&str], now: usize, f: impl Fn(i64) + 'static) -> Row { row(name, sub, Kind::Pick(v.iter().map(|s| String::from(*s)).collect(), now), f) }
pub fn go(name: &str, sub: &str, label: &str, f: impl Fn() + 'static) -> Row { row(name, sub, Kind::Go(String::from(label)), move |_| f()) }
/// Opens something Windows has of its own. `old` is for the time Explorer is not running: the Settings app needs it.
pub fn windows(name: &str, sub: &str, page: &'static str, old: &'static str) -> Row { go(name, sub, "Open", move || unsafe { let t = if shell::active() && !old.is_empty() { old } else { page }; let h = sheet::window(); if done(&format!("open {}", t)) || crate::protect::instead(&u(t)) { return; } match t.split_once('|') { Some((e, a)) => { helper::run(h, "exec", &[u(e), u(a)]); } None => { helper::run(h, "open", &[u(t)]); } } }) }
/// The tests must not touch the computer they run on: there, everything that would is only written down.
pub unsafe fn done(what: &str) -> bool { if !cfg!(feature = "hidden-desktop-tests") { return false; } let p = join(&join(&env("APPDATA"), &u("Feather")), &u("did.txt")); let mut b = crate::fs::read(&p, 1 << 20).unwrap_or_default(); b.extend_from_slice(what.as_bytes()); b.push(10); crate::fs::write(&p, &b); true }

pub unsafe fn dword_at(root: HKEY, path: &str, name: &str) -> Option<u32> { let (mut v, mut n) = (0u32, 4); if RegGetValueW(root, uz(path).as_ptr(), uz(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut _ as _, &mut n) == 0 { Some(v) } else { None } }
pub unsafe fn dword(path: &str, name: &str) -> Option<u32> { dword_at(HKEY_CURRENT_USER, path, name) }
pub unsafe fn set_dword(path: &str, name: &str, v: u32) -> bool { RegSetKeyValueW(HKEY_CURRENT_USER, uz(path).as_ptr(), uz(name).as_ptr(), REG_DWORD, &v as *const _ as _, 4) == 0 }
/// Tells all programs that `what` has changed.
pub unsafe fn told(what: &str) { let t = uz(what); SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, t.as_ptr() as isize, SMTO_ABORTIFHUNG, 200, null_mut()); }
/// A switch that is a number in the registry; `off` is what it holds when off.
pub fn reg(name: &str, sub: &str, path: &'static str, key: &'static str, usual: bool, flip: bool) -> Row { let on = unsafe { dword(path, key) }.map_or(usual, |v| (v != 0) != flip); sw(name, sub, on, move |v| unsafe { set_dword(path, key, (v != flip) as u32); told("Policy"); }) }

// ------------------------------------------------------------------------------------------------ the taskbar's own settings
struct Bar(Vec<(String, W)>);
impl Bar {
    fn now() -> Bar { Bar(ini::load("bar.ini")) }
    fn word(&self, k: &str) -> Option<&W> { self.0.iter().rev().find(|x| x.0 == k).map(|x| &x.1) }
    fn num(&self, k: &str, d: i64) -> i64 { self.word(k).filter(|w| !w.is_empty()).map_or(d, |w| num(w)) }
    fn off(&self, k: &str) -> bool { self.0.iter().any(|x| x.0 == "off" && is(&x.1, k)) }
}
pub fn tell() { unsafe { let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !w.is_null() { PostMessageW(w, bar::WM_OPTIONS, 0, 0); } } }
fn put(k: &str, v: i64) { bar::put(&[k], vec![(k, u(&format!("{}", v)))]); tell(); }
fn flag(b: &Bar, name: &str, sub: &str, k: &'static str, usual: bool) -> Row { sw(name, sub, b.num(k, usual as i64) != 0, move |v| put(k, v as i64)) }
fn slide(b: &Bar, name: &str, sub: &str, k: &'static str, (d, lo, hi, unit): (i32, i32, i32, &'static str)) -> Row { row(name, sub, Kind::Slide((b.num(k, d as i64) as i32).clamp(lo, hi), lo, hi, unit), move |v| put(k, v)) }
fn choice(b: &Bar, name: &str, sub: &str, k: &'static str, v: &[&str]) -> Row { pick(name, sub, v, (b.num(k, 0).max(0) as usize).min(v.len() - 1), move |v| put(k, v)) }
fn island(b: &Bar, name: &str, sub: &str, k: &'static str) -> Row { sw(name, sub, !b.off(k), move |v| show(k, v)) }
fn show(k: &str, on: bool) { if k == "net" { put("net", on as i64); return; } let mut v: Vec<W> = Bar::now().0.into_iter().filter(|x| x.0 == "off" && !is(&x.1, k)).map(|x| x.1).collect(); if !on { v.push(u(k)); } bar::put(&["off"], v.into_iter().map(|o| ("off", o)).collect()); tell(); }
const LOOKS: [&str; 14] = ["align", "full", "scale", "icon", "pad", "gap", "round", "solid", "tint", "mark", "grow", "roomy", "titles", "accent"];
/// Ready-made looks: everything not named goes back to the usual.
const STYLES: [(&str, &str, &[(&str, i64)]); 6] = [
    ("Islands", "Floating glass in the middle", &[]), ("Classic", "One strip from edge to edge, apps at the left", &[("full", 1), ("align", 1), ("round", 30), ("grow", 0), ("mark", 2)]),
    ("Dock", "Large icons, round, with space around", &[("scale", 120), ("pad", 8), ("roomy", 1), ("gap", 8), ("mark", 1)]), ("Compact", "As small as it gets", &[("scale", 80), ("gap", 2), ("round", 60)]),
    ("Clear", "Windows behind it shine through", &[("solid", 55), ("tint", 45)]), ("Blocks", "Square corners, no gaps", &[("round", 0), ("gap", 0), ("mark", 2)])];
fn look() -> Rows {
    let b = Bar::now(); let mut v = vec![head("Style")];
    for (i, s) in STYLES.iter().enumerate() { v.push(go(s.0, s.1, "Use", move || { let b = Bar::now(); let mut kv: Vec<(&str, W)> = STYLES[i].2.iter().map(|x| (x.0, u(&format!("{}", x.1)))).collect(); let classic = ["apps", "pill", "cpu", "gpu", "mem", "disk", "net", "tray", "quick"];
        // The classic strip has the apps first and the clock last. Any other style undoes that, but no order the user made.
        let mut keys = LOOKS.to_vec(); let o = bar::order(&b.0); if s.0 == "Classic" { keys.push("row"); kv.extend(classic.iter().map(|c| ("row", u(c)))); } else if o.iter().zip(classic).all(|(a, c)| is(a, c)) { keys.push("row"); } bar::put(&keys, kv); tell(); })); }
    v.extend([head("Place"), choice(&b, "Edge of the screen", "", "top", &["Bottom", "Top"]), choice(&b, "Apps stand", "", "align", &["In the middle", "On the left", "On the right"]), flag(&b, "One strip across the whole screen", "Instead of separate islands", "full", false), flag(&b, "Space around the taskbar", "Lifts it off the edge and makes the home pill larger", "roomy", false),
        head("Size"), slide(&b, "Taskbar size", "", "scale", (100, 70, 160, "%")), slide(&b, "Icon size", "", "icon", (100, 60, 125, "%")), slide(&b, "Room between icons", "", "pad", (0, 0, 24, "")), slide(&b, "Room between islands", "", "gap", (4, 0, 30, "")), slide(&b, "Round corners", "", "round", (100, 0, 100, "%")),
        head("Colour"), choice(&b, "Light or dark", "For the taskbar, Start and all panels", "dark", &["As Windows", "Dark", "Light"]),
        row("Accent colour", "From the wallpaper, from Windows, or one you choose", Kind::Hue(match b.word("accent") { Some(w) if is(w, "win") => -2, Some(w) if !w.is_empty() && !is(w, "wall") => num(w), _ => -1 }), |v| { bar::put(&["accent"], vec![("accent", u(&match v { -1 => String::from("wall"), -2 => String::from("win"), n => format!("{}", n) }))]); tell(); }),
        slide(&b, "Plain colour over the wallpaper", "Less shows more of the wallpaper's colours", "tint", (78, 0, 100, "%")), slide(&b, "Solid", "Less lets windows behind the taskbar shine through", "solid", (100, 20, 100, "%")),
        head("Apps"), choice(&b, "Mark for open apps", "", "mark", &["Bar and dots", "Dots", "Bar", "None"]), flag(&b, "Icons grow under the mouse", "", "grow", true), flag(&b, "Window titles", "Next to the icons of open apps", "titles", false)]); v
}
fn parts() -> Rows {
    let b = Bar::now(); let o = bar::order(&b.0); let mut v = vec![head("Order, from left to right")];
    for k in o.iter() { let Some(r) = bar::ROW.iter().find(|r| is(k, r.0)) else { continue }; let key = r.0; let on = match key { "apps" => true, "quick" => !(b.off("status") && b.off("clock")), "net" => b.num("net", 0) == 1, _ => !b.off(key) };
        v.push(row(r.1, match key { "apps" => "Start, pinned and open apps; always there", "pill" => "Greeting, music, timers and short notes", "tray" => "Only while Explorer is not running", "gpu" => "Load and temperature", "quick" => "Sound, network, battery, date and time", _ => "" }, Kind::Move(on), move |what| match what {
            2 | 3 => { let mut o = bar::order(&Bar::now().0); if let Some(i) = o.iter().position(|x| is(x, key)) { let j = if what == 2 { i.saturating_sub(1) } else { (i + 1).min(o.len() - 1) }; o.swap(i, j); } bar::put(&["row"], o.into_iter().map(|x| ("row", x)).collect()); tell(); }
            _ if key == "apps" => {} on if key == "quick" => { show("status", on != 0); show("clock", on != 0); } on => show(key, on != 0) })); }
    v.extend([head("Apps"), island(&b, "Start button", "The Windows key opens Start as well", "start"), flag(&b, "Pinned apps", "", "pins", true), flag(&b, "One icon per program", "Its windows share it", "group", true), flag(&b, "Every taskbar lists all windows", "Instead of those on its own screen", "every", false), island(&b, "Show desktop button", "In the corner; also switches desktops", "desktop"),
        head("Clock and status"), island(&b, "Clock", "", "clock"), island(&b, "Sound, network, battery", "", "status"), choice(&b, "Time", "", "hours", &["As Windows writes it", "24 hours", "12 hours"]), flag(&b, "Seconds", "", "seconds", false), choice(&b, "Date", "", "date", &["Fri 1", "Fri 1 Jan", "As Windows writes it", "Friday, 1 January", "No date"]),
        head("Home pill"), choice(&b, "When nothing is going on, it shows", "", "says", &["A greeting", "The date", "My own text", "Nothing, and hides"]), go("My own text", &String::from_utf16_lossy(b.word("word").map_or(&[], |w| w)), "Change", || unsafe { let now = Bar::now(); if let Some(t) = crate::arc::ask("Home pill", "Text to show:", Some(now.word("word").map_or(&[][..], |w| w))) { bar::put(&["word", "says"], vec![("word", t[..t.len().min(60)].to_vec()), ("says", u("2"))]); tell(); } }),
        flag(&b, "What is playing, with buttons", "", "music", true),
        head("Vitals"), go("Everything at a glance", "Also a click on processor, memory or graphics", "Open", || unsafe { shell::me(&format!("--vitals{}", bar::bottom(null_mut()))); }), go("Dashboard for a side screen", "Comes back with Feather until you close it", "Open", || unsafe { shell::me("--board"); })]); v
}
fn pins() -> Rows {
    let (now, all) = (bar::pins(), crate::start::names()); let n = crate::start::APPS.len(); let id = |p: &W| -> W { if p.len() > n && eqi(&p[..n], &u(crate::start::APPS)) { p[n..].to_vec() } else { p.clone() } };
    let name = |p: &W| -> W { let i = id(p); all.iter().find(|a| eqi(&a.1, &i)).map_or_else(|| { let b = base(p); let e = ext(b).len(); if e > 0 { b[..b.len() - e - 1].to_vec() } else { b.to_vec() } }, |a| a.0.clone()) }; let s = |w: &[u16]| String::from_utf16_lossy(w);
    let mut v = vec![go("A program that is not in the list", "An .exe file or a shortcut", "Choose", || unsafe { if let Some(p) = crate::edit::pick_file(sheet::window(), false, &[], "Programs\0*.exe;*.lnk\0\0") { bar::pin(&p, true); } }), head("On the taskbar, from left to right")]; if now.is_empty() { v.push(text("Nothing yet", "", &[])); }
    for (i, p) in now.iter().enumerate() { let p2 = p.clone(); v.push(row(&s(&name(p)), "", Kind::Move(true), move |what| match what { 2 | 3 => { let mut o = bar::pins(); let j = if what == 2 { i.saturating_sub(1) } else { (i + 1).min(o.len().saturating_sub(1)) }; if i < o.len() { o.swap(i, j); bar::set_order(o); } } _ => unsafe { bar::unpin(&p2) } })); }
    v.push(head("All apps")); if all.is_empty() { v.push(go("The list is still being made", "", "Show", || { unsafe { shell::me("--index"); } })); } let taken: Vec<(W, W)> = now.iter().map(|p| (id(p), name(p))).collect();
    for (a, i) in all.iter().filter(|a| !taken.iter().any(|t| eqi(&t.0, &a.1) || eqi(&t.1, &a.0))) { let i = i.clone(); v.push(go(&s(a), "", "Pin", move || unsafe { bar::pin(&i, true) })); } v
}
/// The keys that can be had with Ctrl+Alt: code and name.
fn keys_all() -> Vec<(u32, String)> { (65..=90u32).chain(48..=57).map(|k| (k, format!("Ctrl+Alt+{}", k as u8 as char))).chain((1..=12).map(|k| (111 + k, format!("Ctrl+Alt+F{}", k)))).collect() }
/// Asks for a key for `what` (or takes `v`, which the tests give) and keeps it. A key does one thing only.
unsafe fn give_key(what: &[u16], v: i64) {
    let all = keys_all(); let have = crate::extras::keys(); let now = have.iter().find(|k| eqi(&k.1, what)).map(|k| k.0);
    let vk = if v > 1 || v == 0 && cfg!(feature = "hidden-desktop-tests") { v as u32 } else {
        let m = CreatePopupMenu(); add(m, 1, "No key"); for (i, k) in all.iter().enumerate() { let used = have.iter().any(|h| h.0 == k.0 && Some(h.0) != now); add(m, i as u32 + 2, &format!("{}{}", k.1, if used { "  (in use)" } else { "" })); if i == 16 || i == 33 { ModifyMenuW(m, i as u32 + 2, MF_BYCOMMAND | MF_MENUBARBREAK, i + 2, uz(&k.1).as_ptr()); } if now == Some(k.0) { CheckMenuItem(m, i as u32 + 2, MF_CHECKED); } }
        let mut p = core::mem::zeroed(); GetCursorPos(&mut p); let r = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_RIGHTALIGN, p.x, p.y, sheet::window(), null()); DestroyMenu(m); match r { 0 => return, 1 => 0, r => all[r as usize - 2].0 } };
    if vk != 0 && !have.iter().any(|k| k.0 == vk) && !cfg!(feature = "hidden-desktop-tests") { if RegisterHotKey(sheet::window(), 999, MOD_CONTROL | MOD_ALT, vk) == 0 { MessageBoxW(sheet::window(), uz("Another program already uses this key.").as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_ICONINFORMATION); return; } UnregisterHotKey(sheet::window(), 999); }
    let mut k: Vec<(&str, W)> = have.into_iter().filter(|k| k.0 != vk && !eqi(&k.1, what)).map(|k| ("key", cat(&[&u(&format!("{}|", k.0)), &k.1]))).collect(); if vk != 0 { k.push(("key", cat(&[&u(&format!("{}|", vk)), what]))); } bar::put(&["key"], k); tell();
}
fn keys() -> Rows {
    use crate::extras::{CORNERS, DO}; let b = Bar::now(); let names: Vec<&str> = DO.iter().map(|d| d.1).collect(); let mut v = vec![head("Rest the mouse in a corner of the screen")];
    for c in CORNERS { let at = b.word(c.0).and_then(|w| DO.iter().position(|d| is(w, d.0))).unwrap_or(0); v.push(pick(c.1, "", &names, at, move |i| { bar::put(&[c.0], vec![(c.0, u(DO[i as usize].0))]); tell(); })); }
    v.extend([head("Windows"), flag(&b, "Hold Win and drag to move a window", "From anywhere in it; the right button changes its size", "windrag", true), flag(&b, "Alt and the key above Tab", "Goes to the next window of the same program", "sameapp", true), flag(&b, "Open programs where they were", "Place and size of their last window, kept on this PC only", "places", false)]);
    if b.num("places", 0) == 1 { v.push(go("Places kept so far", "", "Forget", || crate::extras::forget())); }
    let all = crate::start::names(); let have = crate::extras::keys(); let list = keys_all(); let label = |w: &[u16]| have.iter().find(|k| eqi(&k.1, w)).and_then(|k| list.iter().find(|l| l.0 == k.0)).map_or(String::from("Choose key"), |l| l.1.clone());
    let one = |name: &str, what: W| { let t = label(&what); row(name, "", Kind::Go(t), move |v| unsafe { give_key(&what, v) }) };
    v.push(head("Your own keys: Feather")); for d in &DO[1..] { v.push(one(d.1, u(&format!("do:{}", d.0)))); }
    v.extend([head("Your own keys: programs"), go("A program that is not in the list", "", "Choose", || unsafe { if let Some(p) = crate::edit::pick_file(sheet::window(), false, &[], "Programs and files\0*.*\0\0") { give_key(&p, 1); } })]);
    for k in have.iter().filter(|k| k.1.get(1) == Some(&58)) { v.push(one(&String::from_utf16_lossy(base(&k.1)), k.1.clone())); }
    let (mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|a| have.iter().any(|k| eqi(&k.1, &a.1))); for a in mine.into_iter().chain(rest) { v.push(one(&String::from_utf16_lossy(&a.0), a.1)); } v
}
fn behave() -> Rows { unsafe {
    let b = Bar::now(); let mons: Vec<W> = b.0.iter().filter(|x| x.0 == "monitor").map(|x| x.1.clone()).collect(); let all = winset::screens(); let wait = [100i64, 300, 450, 800, 1500]; let near = |v: &[i64], n: i64| v.iter().enumerate().min_by_key(|x| (x.1 - n).abs()).map_or(0, |x| x.0); let linger = [200i64, 400, 1000, 2000, 4000];
    let mut v = vec![head("Hiding"), sw("Hide until the mouse is at the edge", "", bar::hides(), |v| put("autohide", v as i64)), pick("Goes away after", "", &["0.2 seconds", "0.4 seconds", "1 second", "2 seconds", "4 seconds"], near(&linger, b.num("linger", 400)), move |i| put("linger", linger[i as usize])), head("Screens"), sw("On all screens", "", mons.is_empty(), |v| { let m: Vec<(&str, W)> = if v { vec![] } else { winset::screens().into_iter().take(1).map(|s| ("monitor", s.0)).collect() }; bar::put(&["monitor"], m); tell(); })];
    if !mons.is_empty() { for s in all { let on = mons.contains(&s.0); let id = s.0.clone(); v.push(sw(&s.1, &s.2, on, move |v| { let mut m: Vec<W> = Bar::now().0.into_iter().filter(|x| x.0 == "monitor" && x.1 != id).map(|x| x.1).collect(); if v { m.push(id.clone()); } if !m.is_empty() { bar::put(&["monitor"], m.into_iter().map(|x| ("monitor", x)).collect()); tell(); } })); } }
    v.extend([head("Pointing at an app"), flag(&b, "Show a live picture of its windows", "", "tips", true), pick("After", "", &["0.1 seconds", "0.3 seconds", "0.45 seconds", "0.8 seconds", "1.5 seconds"], near(&wait, b.num("tipwait", 450)), move |i| put("tipwait", wait[i as usize])),
        head("Keys"), flag(&b, "Alt+Tab with live windows", "Instead of the one Windows has", "tabs", true), flag(&b, "Clipboard list with Win+V", "", "clipboard", true), flag(&b, "These settings with Win+I", "Instead of the Settings app", "winkeys", true),
        head("Notices"), flag(&b, "Caps Lock and Num Lock", "Say so when they are turned on or off", "locks", true), flag(&b, "Microphone and camera", "Say which program begins to use them", "sense", true), flag(&b, "Quiet", "No notices until you turn this off", "quiet", false), flag(&b, "Keep the PC awake", "Until Feather is closed", "awake", false),
        head("Saving power"), pick("Less movement, slower meters", "Animations stop, and the meters change every 10 seconds instead of 2", &["With battery saver", "Always", "Never"], b.num("thrift", 0).clamp(0, 2) as usize, |i| { put("thrift", i); glass::ask_thrift(); }),
        sw("Full input methods", "For dictation or other typing tools that miss Feather's fields. Takes more memory, from the next window on", b.num("ime", 0) == 1, |v| { put("ime", v as i64); }),
        head("Starting"), pick("With Windows", "", &["Do not start", "Taskbar, next to Explorer", "Instead of Explorer"], if shellreg::bar_autostart() { shellreg::bar_mode() as usize } else { 0 }, |i| shellreg::set_bar_autostart(i != 0, i == 2)),
        if shell::active() { go("Go back to Windows", "Closes Feather's taskbar and desktop and starts Explorer", "Go back", || { if !done("leave") { PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_CLOSE, 0, 0); } }) }
        else { go("Replace Windows completely", "Stops Explorer; Feather's taskbar, Start, desktop and tray take its place", "Replace", || { if MessageBoxW(sheet::window(), uz("This stops Windows Explorer and runs Feather's taskbar, Start menu, desktop and tray instead.\n\nOpen Explorer windows close; your other programs stay open. Windows' own Settings app, notifications and some Store apps may not work until you go back.\n\nTo go back: Settings > Taskbar behaviour > Go back to Windows. It also comes back by itself if Feather stops, and after a restart.").as_ptr(), uz("Feather").as_ptr(), MB_OKCANCEL | MB_ICONINFORMATION) == IDOK && !done("replace") { shell::me("--shell"); } }) },
        head("Keep and move"), go("Save all settings to a file", "Taskbar, pins, keys, file manager, colour marks and tiling; no history, notes or passwords", "Save", || { let h = sheet::window(); if let Some(p) = crate::edit::pick_file(h, true, &u("Feather settings.txt"), "Text\0*.txt\0\0") { if !crate::fs::write(&p, &crate::keep::all()) { MessageBoxW(h, uz("The file could not be written there.").as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_ICONWARNING); } } }),
        go("Bring settings back from a file", "What you have now is kept in settings before.txt, in Feather's folder", "Choose", || { let h = sheet::window(); let say = |t: &str, k: u32| { if done(&format!("say {}", t)) { IDYES } else { MessageBoxW(h, uz(t).as_ptr(), uz("Feather").as_ptr(), k) } };
            if !FindWindowW(uz("FeatherMain").as_ptr(), null()).is_null() { say("Close the file manager first: it writes its own settings when it closes.", MB_OK | MB_ICONINFORMATION); return; } let Some(p) = crate::edit::pick_file(h, false, &[], "Text\0*.txt\0\0") else { return };
            if say("Replace your settings with those from this file? It also sets which programs your pins and keys open, so use only a file you trust.", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES { return; } let ok = crate::fs::read(&p, 4 << 20).is_some_and(|b| crate::keep::back(&b)); if !ok { say("This is not a file with Feather settings. Nothing was changed.", MB_OK | MB_ICONWARNING); } glass::ask_thrift(); let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if ok && !w.is_null() { PostMessageW(w, bar::WM_PINS, 0, 0); } tell(); }),
        head("Start over"), go("Back to the usual settings", "Pinned apps, your own keys and the chosen screens stay", "Reset", || { let keep: Vec<(String, W)> = Bar::now().0.into_iter().filter(|x| ["pin", "hide", "order", "monitor", "key", "v"].contains(&x.0.as_str())).collect(); let mut kv: Vec<(&str, W)> = keep.iter().map(|x| (x.0.as_str(), x.1.clone())).collect(); if kv.is_empty() { kv.push(("v", u("1"))); } ini::save("bar.ini", &kv); tell(); })]); if !shell::active() { let on = !FindWindowW(uz("FeatherBar").as_ptr(), null()).is_null(); v.extend([head("Next to Explorer"), sw("Feather's taskbar", "In place of the one Windows has", on, |on| { if on { shell::me("--bar"); } else { PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), WM_CLOSE, 0, 0); } }), windows("Settings of the Windows taskbar", "", "ms-settings:taskbar", "")]); } v
} }
fn files() -> Rows { unsafe {
    let open = !FindWindowW(uz("FeatherMain").as_ptr(), null()).is_null(); let o: Vec<i64> = ini::load("feather.ini").iter().find(|x| x.0 == "options").map(|x| x.1.split(|&c| c == 44).map(num).collect()).unwrap_or_default(); let at = |i: usize| o.get(i).copied().unwrap_or(0);
    fn set(i: usize, v: i64) { let old = ini::load("feather.ini"); let mut o: Vec<i64> = old.iter().find(|x| x.0 == "options").map(|x| x.1.split(|&c| c == 44).map(num).collect()).unwrap_or_default(); while o.len() < 8 { o.push(0); } o[i] = v; let mut kv: Vec<(&str, W)> = old.iter().filter(|x| x.0 != "options").map(|x| (x.0.as_str(), x.1.clone())).collect(); kv.push(("options", u(&o.iter().map(|x| format!("{}", x)).collect::<Vec<_>>().join(",")))); ini::save("feather.ini", &kv); }
    let mut v = vec![head("File manager"), sw("Folders open in Feather", "From the desktop, Start and other programs", shellreg::is_default(), |v| { shellreg::set_default(v); })];
    if open { v.push(text("Hidden files, view and colours", "While the file manager is open, these are in its own menu", &u("Open now"))); } else { v.extend([sw("Show hidden files", "", at(2) != 0, |v| set(2, v as i64)), sw("Two folders side by side", "", at(0) != 0, |v| set(0, v as i64)), sw("Preview next to the files", "", at(1) != 0, |v| set(1, v as i64)), sw("Small pictures of photos", "", at(5) == 0, |v| set(5, !v as i64))]); }
    v.extend([reg("File endings in other programs", "Shows .txt, .jpg and so on", ADV, "HideFileExt", false, true), head("Windows side by side"), sw("Tiling", "Feather arranges all windows; All shortcuts lists the keys", !FindWindowW(uz("FeatherWM").as_ptr(), null()).is_null(), |v| { shell::me(if v { "--wm" } else { "--wm-stop" }); sheet::timer(5, 700); }), sw("Start tiling with Windows", "", shellreg::autostart(), shellreg::set_autostart)]);
    let w = ini::load("wm.ini"); let g = w.iter().find(|x| x.0 == "gap").map_or(8, |x| num(&x.1)) as i32; let m = w.iter().find(|x| x.0 == "mod").map_or(0, |x| if is(&x.1, "winalt") { 1 } else if is(&x.1, "ctrlalt") { 2 } else { 0 });
    unsafe fn wm(k: &str, v: W) { let old = ini::load("wm.ini"); let run = !FindWindowW(uz("FeatherWM").as_ptr(), null()).is_null(); if run { crate::wm::stop(); for _ in 0..40 { if FindWindowW(uz("FeatherWM").as_ptr(), null()).is_null() { break; } windows_sys::Win32::System::Threading::Sleep(50); } } let mut kv: Vec<(&str, W)> = old.iter().filter(|x| x.0 != k).map(|x| (x.0.as_str(), x.1.clone())).collect(); kv.push((k, v)); ini::save("wm.ini", &kv); if run { shell::me("--wm"); } }
    v.extend([row("Room between windows", "", Kind::Slide(g.clamp(0, 60), 0, 60, ""), |v| { wm("gap", u(&format!("{}", v))) }), pick("Keys for it", "", &["Alt", "Win+Alt", "Ctrl+Alt"], m, |v| { wm("mod", u(["alt", "winalt", "ctrlalt"][v as usize])) }),
        head("Tools"), go("Task Manager", "", "Open", || { shell::me("--tasks"); }), go("Apps that start with Windows", "", "Open", || { shell::me("--boot"); }), go("What takes up space", "", "Open", || { shell::me("--space"); })]); v
} }
pub const ADV: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";

// ------------------------------------------------------------------------------------------------ the window
/// Short name for `--settings`, title, symbol, rows, and words the search finds the page by.
pub type Page = (&'static str, &'static str, u16, fn() -> Rows);
const PAGES: [Page; 23] = [("look", "Taskbar look", 0xE790, look), ("parts", "Taskbar parts", 0xE8FD, parts), ("pins", "Taskbar apps", 0xE718, pins), ("behave", "Taskbar behaviour", 0xE713, behave), ("keys", "Shortcuts and corners", 0xE765, keys), ("help", "All shortcuts", 0xE897, crate::help::page), ("files", "Files and tiling", 0xE8B7, files),
    ("display", "Display", 0xE7F4, winset::display), ("sound", "Sound", 0xE767, winset::sound), ("network", "Network", 0xE701, winset::network), ("bluetooth", "Bluetooth and devices", 0xE702, winset::devices), ("personal", "Background and effects", 0xE771, winset::personal), ("input", "Mouse and keyboard", 0xE962, winset::input), ("power", "Power", 0xE83F, winset::power),
    ("apps", "Apps", 0xE71D, winset::apps), ("storage", "Storage", 0xEDA2, winset::storage), ("time", "Time and language", 0xE775, winset::time), ("privacy", "Privacy and security", 0xE72E, winset::privacy), ("protect", "Virus protection", 0xEA18, crate::protect::page), ("access", "Accessibility", 0xE776, winset::access), ("variables", "Environment variables", 0xE943, winset::vars), ("update", "Updates", 0xE777, crate::update::page), ("about", "About and accounts", 0xE946, winset::about)];
const OURS: usize = 7;
const SIDE: i32 = 226;
const WIDE: i32 = 920;
const TALL: i32 = 726;
const TOP: i32 = 62;
/// `all`: rows of every page while searching. `pull`: the slider being moved and where to. `at`: the row the keyboard is on.
struct Set { page: usize, rows: Rows, all: Vec<(usize, Row)>, f: Field, pos: f32, to: f32, pull: Option<(usize, i32)>, at: usize, keys: bool }
/// The parts of a shortcut: keys, and what stands between them.
fn caps(t: &str) -> Vec<(bool, String)> { let mut v = vec![]; for (i, a) in t.split(" / ").enumerate() { if i > 0 { v.push((false, String::from("/"))); } for (j, k) in a.split('+').enumerate() { if j > 0 { v.push((false, String::from("+"))); } v.push((true, String::from(k))); } } v }
fn cap_wide(g: &Ui, c: &(bool, String)) -> i32 { let p = sheet::rounded; let w = g.wide(if c.0 { BOLD } else { BODY }, &u(&c.1)); if c.0 { (w + p(16)).max(p(28)) } else { w + p(10) } }
fn keys_wide(g: &Ui, t: &str) -> i32 { caps(t).iter().map(|c| cap_wide(g, c)).sum() }
fn draw_keys(g: &mut Ui, t: &str, mut x: i32, m: i32) { let k = pal(); let y = g.r(0, m - 13, 0, m + 13); for c in caps(t) { let w = cap_wide(g, &c); let q = rc(x, y.top, x + w, y.bottom); if c.0 { g.fill(&q, 7, k.ink, k.card + 16); g.mid(BOLD, &u(&c.1), &q, k.text); } else { g.mid(BODY, &u(&c.1), &q, k.dim); } x += w; } }
fn high(r: &Row) -> i32 { match r.kind { Kind::Head => 42, _ if r.sub.is_empty() => 46, _ => 58 } }
impl Set {
    fn list(&self) -> Vec<&Row> { if self.f.text.is_empty() { self.rows.iter().collect() } else { self.all.iter().map(|x| &x.1).collect() } }
    fn long(&self) -> i32 { self.list().iter().map(|r| high(r)).sum::<i32>() + 14 }
    fn most(&self) -> i32 { (self.long() - (TALL - TOP - 12)).max(0) }
    fn load(&mut self) {
        unsafe { glass::reload(); } self.rows = PAGES[self.page].3(); let q = low(&self.f.text); self.all.clear();
        if !q.is_empty() { let words: Vec<&[u16]> = q.split(|&c| c == 32).filter(|w| !w.is_empty()).collect(); for (i, p) in PAGES.iter().enumerate() { let mut under = String::new(); for r in p.3() { if matches!(r.kind, Kind::Head) { under = r.name; continue; } let hay = low(&u(&format!("{} {} {} {}", p.1, under, r.name, r.sub) )); let hay = if let Kind::Keys(k) = &r.kind { cat(&[&hay, &[32], &low(&u(k))]) } else { hay }; if words.iter().all(|w| hay.windows(w.len()).any(|x| x == *w)) { let sub = if r.sub.is_empty() { String::from(p.1) } else { format!("{}: {}", p.1, r.sub) }; self.all.push((i, Row { sub, ..r })); } } } }
        self.to = self.to.min(self.most() as f32); self.at = self.at.min(self.list().len().saturating_sub(1)); self.trace(); sheet::moving();
    }
    /// For the tests: what each row shows.
    fn trace(&self) { if cfg!(feature = "hidden-desktop-tests") { let t: String = self.list().iter().enumerate().map(|(i, r)| format!("{}|{}|{}\n", i, r.name, match &r.kind { Kind::Head => String::from("#"), Kind::Text(t) => String::from_utf16_lossy(t), Kind::Switch(b) | Kind::Move(b) => format!("{}", *b as u8), Kind::Pick(v, n) => v.get(*n).cloned().unwrap_or_default(), Kind::Slide(v, ..) => format!("{}", v), Kind::Go(t) => t.clone(), Kind::Hue(h) => format!("{}", h), Kind::Keys(k) => k.clone() })).collect(); let (p, t) = (join(&join(&env("APPDATA"), &u("Feather")), &u("rows.txt")), format!("{}\n{}", PAGES[self.page].0, t)); let subs: String = self.list().iter().map(|r| format!("{}\n", r.sub)).collect(); crate::fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &u("subs.txt")), subs.as_bytes()); for _ in 0..40 { if crate::fs::write(&p, t.as_bytes()) { break; } unsafe { windows_sys::Win32::System::Threading::Sleep(10); } } } }
    fn turn(&mut self, i: usize, v: i64) { if let Some(f) = self.list().get(i).and_then(|r| r.act.as_ref()) { f(v); } self.load(); sheet::again(); }
    fn go(&mut self, p: usize) { self.page = p.min(PAGES.len() - 1); self.f.take(); self.pos = 0.0; self.to = 0.0; self.at = 0; winset::enter(PAGES[self.page].0); self.load(); sheet::again(); }
    /// Opens the list of a row with choices.
    unsafe fn choose(&mut self, i: usize) {
        let (v, now) = match self.list().get(i).map(|r| &r.kind) { Some(Kind::Pick(v, n)) => (v.clone(), *n), _ => return }; let m = CreatePopupMenu(); for (k, t) in v.iter().enumerate() { add(m, k as u32 + 1, &t.replace('&', "&&")); if k > 0 && k % 34 == 0 && v.len() > 40 { ModifyMenuW(m, k as u32, MF_BYPOSITION | MF_MENUBARBREAK, k + 1, uz(t).as_ptr()); } } CheckMenuItem(m, now as u32 + 1, MF_CHECKED);
        let mut p = zeroed(); GetCursorPos(&mut p); let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, sheet::window(), null()); DestroyMenu(m); if id > 0 && id as usize != now + 1 { self.turn(i, id as i64 - 1); }
    }
    unsafe fn press(&mut self, i: usize) { let on = match self.list().get(i).map(|r| &r.kind) { Some(Kind::Switch(b)) | Some(Kind::Move(b)) => *b, Some(Kind::Pick(..)) => return self.choose(i), Some(Kind::Go(_)) => false, _ => return }; self.turn(i, !on as i64); }
    fn step(&mut self, by: i32) { let Some(r) = self.list().get(self.at).map(|r| match &r.kind { Kind::Slide(v, lo, hi, _) => Some((v + by * ((hi - lo) / 20).max(1)).clamp(*lo, *hi) as i64), Kind::Pick(v, n) => Some((*n as i64 + by as i64).clamp(0, v.len() as i64 - 1)), Kind::Hue(h) => Some((h.max(&0) + by as i64 * 10).rem_euclid(360)), _ => None }) else { return }; if let Some(v) = r { self.turn(self.at, v); } }
    fn walk(&mut self, by: i32) {
        self.keys = true; let n = self.list().len() as i32; let mut i = self.at as i32; loop { i += by; if i < 0 || i >= n { return; } if self.list()[i as usize].act.is_some() { break; } } self.at = i as usize;
        let y: i32 = self.list()[..self.at].iter().map(|r| high(r)).sum(); let h = high(self.list()[self.at]); let see = TALL - TOP - 12; if y < self.to as i32 { self.to = (y - 42).max(0) as f32; } else if y + h > self.to as i32 + see { self.to = (y + h - see) as f32; } sheet::moving();
    }
}
const SPOTS: [i64; 10] = [0, 25, 45, 90, 150, 180, 210, 245, 275, 325];
impl View for Set {
    fn size(&mut self) -> (i32, i32) { (WIDE, TALL) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.field(&self.f, "Search all settings", 0xE721, &g.r(14, 14, SIDE, 48)); let found = !self.f.text.is_empty();
        for (i, q) in PAGES.iter().enumerate() { let y = 57 + i as i32 * 28 + if i >= OURS { 21 } else { 0 }; if i == OURS { g.text(SMALL, &u("Windows"), &g.r(26, y - 21, SIDE, y), k.dim); } let r = g.r(14, y, SIDE, y + 27); let on = !found && i == self.page; g.row(&r, 10, 10 + i as u32, on); g.sym(14, q.2, &rc(r.left + p(6), r.top, r.left + p(34), r.bottom), if on { k.accent } else { k.dim }); g.text(if on { BOLD } else { BODY }, &u(q.1), &rc(r.left + p(40), r.top, r.right, r.bottom), k.text); }
        g.text((18, 600), &u(if found { "Found" } else { PAGES[self.page].1 }), &g.r(SIDE + 30, 14, 800, 50), k.text); g.button(13, 0xE711, &g.r(WIDE - 50, 14, WIDE - 14, 50), 1);
        let v = g.r(SIDE + 14, TOP, WIDE - 8, TALL - 12); g.clip(Some(v)); let mut y = TOP - self.pos as i32; let list = self.list(); if list.is_empty() { g.text(BODY, &u("Nothing found"), &g.r(SIDE + 30, TOP, 700, TOP + 40), k.dim); }
        for (i, r) in list.iter().enumerate() {
            let h = high(r); let t = y; y += h; if t + h < TOP || t > TALL { continue; } let id = 1000 + i as u32 * 8; let (l, e) = (SIDE + 18, WIDE - 22);
            if let Kind::Head = r.kind { g.text(BOLD, &u(&r.name), &g.r(l + 12, t + 12, e, t + h), k.accent); continue; }
            let c = g.r(l, t + 2, e, t + h - 2); let whole = matches!(r.kind, Kind::Switch(_) | Kind::Pick(..) | Kind::Go(_)); g.card(&c, 12, if whole { id } else { 0 }); if self.keys && i == self.at { unsafe { g.c.ring(&c, p(12), p(2) as f32, k.accent, 256); } }
            let room = match &r.kind { Kind::Text(w) => 400 - (g.wide(BODY, w) * 100 / p(100)).clamp(0, 330), Kind::Go(_) => 480, Kind::Hue(_) => 250, Kind::Keys(k) => 560 - (keys_wide(g, k) * 100 / p(100)).min(300), Kind::Slide(..) => 340, _ => 400 }; let m = t + h / 2; let x = l + 16;
            if r.sub.is_empty() { g.text(BODY, &u(&r.name), &g.r(x, t, x + room, t + h), k.text); } else { g.text(BODY, &u(&r.name), &g.r(x, t + 8, x + room, t + 31), k.text); g.text(SMALL, &u(&r.sub), &g.r(x, t + 28, x + room, t + 50), k.dim); }
            let knob = |g: &mut Ui, on: bool, x: i32| { let q = g.r(x, m - 11, x + 42, m + 11); g.fill(&q, 11, if on { k.accent } else { k.ink }, if on { 256 } else { 50 }); let s = if on { x + 23 } else { x + 3 }; let q = g.r(s, m - 8, s + 16, m + 8); g.fill(&q, 8, if on { k.on } else { k.text }, 256); };
            match &r.kind {
                Kind::Switch(on) => knob(g, *on, e - 58),
                Kind::Move(on) => { if id % 8 == 0 && r.name != "Apps" { let q = g.r(e - 62, m - 15, e - 12, m + 15); g.hit(q, id); knob(g, *on, e - 58); } for (n, s, x) in [(1, 0xE70E, e - 136), (2, 0xE70D, e - 104)] { let q = g.r(x, m - 15, x + 30, m + 15); g.button(11, s, &q, id + n); } }
                Kind::Pick(v, n) => { let t = u(v.get(*n).map_or("Choose", |s| s)); let q = g.r(e - 290, t_top(m), e - 40, t_top(m) + 30); g.right(BODY, &t, &q, k.text); let q = g.r(e - 36, m - 15, e - 10, m + 15); g.sym(10, 0xE70D, &q, k.dim); }
                Kind::Go(t) => { let t = u(t); let w = (g.wide(BOLD, &t) * 100 / p(100)).max(40); let q = g.r(e - w - 40, m - 15, e - 12, m + 15); g.fill(&q, 40, k.ink, k.card + 12); g.mid(BOLD, &t, &q, k.text); }
                Kind::Keys(t) => { let w = keys_wide(g, t); let right = g.r(0, 0, e - 14, 0).right; draw_keys(g, t, right - w, m); }
                Kind::Text(t) => { let q = g.r(l + 200, t_top(m), e - 16, t_top(m) + 30); g.right(BODY, t, &q, k.dim); }
                Kind::Slide(v, lo, hi, unit) => { let v = match self.pull { Some((n, v)) if n == i => v, _ => *v }; let q = g.r(e - 300, m - 12, e - 70, m + 12); g.fill(&g.r(e - 288, m - 3, e - 82, m + 3), 3, k.ink, 50); let x = e - 288 + 206 * (v - lo) / (hi - lo).max(1); g.fill(&g.r(e - 288, m - 3, x, m + 3), 3, k.accent, 256); g.fill(&g.r(x - 8, m - 8, x + 8, m + 8), 8, k.accent, 256); g.hit(q, id); g.right(BODY, &u(&format!("{}{}", v, unit)), &g.r(e - 70, m - 14, e - 14, m + 14), k.text); }
                Kind::Hue(now) => { for (n, (t, w, x)) in [("Wallpaper", 84, e - 410), ("Windows", 76, e - 322)].into_iter().enumerate() { let q = g.r(x, m - 14, x + w, m + 14); let on = *now == -1 - n as i64; if on { g.fill(&q, 40, k.accent, 256); } else { g.fill(&q, 40, k.ink, k.card); } g.mid(SMALL, &u(t), &q, if on { k.on } else { k.text }); g.hit(q, id + 1 + n as u32); }
                    let q = g.r(e - 240, m - 12, e - 16, m + 12); g.hit(q, id); for (n, s) in SPOTS.iter().enumerate() { let x = e - 240 + n as i32 * 22; let q = g.r(x, m - 9, x + 18, m + 9); g.fill(&q, 9, glass::shade(*s as u32, k.dark), 256); if now == s { let q = g.r(x - 2, m - 11, x + 20, m + 11); unsafe { g.c.ring(&q, p(11), p(2) as f32, k.text, 256); } } } }
                Kind::Head => {}
            }
        }
        g.clip(None); g.thumb(&g.r(SIDE, TOP + 4, WIDE - 8, TALL - 20), p(self.long()), p(self.pos as i32));
    }
    fn click(&mut self, id: u32, right: bool) { unsafe {
        if right { return; } self.keys = false; if id == 1 { return sheet::close(); } if (10..10 + PAGES.len() as u32).contains(&id) { return self.go(id as usize - 10); } if id < 1000 { return; } let (i, part) = ((id as usize - 1000) / 8, (id - 1000) % 8); self.at = i;
        match (self.list().get(i).map(|r| &r.kind), part) { (Some(Kind::Move(_)), 1 | 2) => self.turn(i, part as i64 + 1), (Some(Kind::Hue(_)), 1 | 2) => self.turn(i, -(part as i64)), _ => self.press(i) }
    } }
    fn drags(&self, id: u32) -> bool { id >= 1000 && id % 8 == 0 && matches!(self.list().get((id as usize - 1000) / 8).map(|r| &r.kind), Some(Kind::Slide(..) | Kind::Hue(_))) }
    fn drag(&mut self, id: u32, at: i32, end: bool) {
        let i = (id as usize - 1000) / 8; let (lo, hi) = match self.list().get(i).map(|r| &r.kind) { Some(Kind::Slide(_, lo, hi, _)) => (*lo, *hi), Some(Kind::Hue(_)) => { if end { self.turn(i, SPOTS[(at as usize * SPOTS.len() / 1001).min(9)]); } return; } _ => return };
        let v = lo + ((hi - lo) * at + 500) / 1000; self.pull = Some((i, v)); if end { self.pull = None; self.at = i; self.turn(i, v as i64); }
    }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to as i32 - d * 110).clamp(0, self.most()) as f32; sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn ch(&mut self, c: u16) { if self.keys && c == 32 { return; } if c == 27 || c == 13 || c == 9 { return; } if self.f.ch(c) { self.keys = false; self.to = 0.0; self.at = 0; self.load(); } }
    fn key(&mut self, k: u16) -> bool { unsafe {
        match k {
            VK_DOWN => self.walk(1), VK_UP => self.walk(-1), VK_TAB => self.walk(if GetKeyState(VK_SHIFT as i32) < 0 { -1 } else { 1 }), VK_RETURN => self.press(self.at), VK_SPACE if self.keys => self.press(self.at), VK_LEFT if self.keys => self.step(-1), VK_RIGHT if self.keys => self.step(1),
            VK_NEXT | VK_PRIOR if GetKeyState(VK_CONTROL as i32) < 0 => { let n = PAGES.len(); self.go((self.page + if k == VK_NEXT { 1 } else { n - 1 }) % n); } VK_NEXT => self.wheel(0, -4), VK_PRIOR => self.wheel(0, 4), VK_ESCAPE if !self.f.text.is_empty() => { self.f.take(); self.load(); } _ => return !self.f.text.is_empty() && self.f.key(k) } sheet::again(); true
    } }
    fn msg(&mut self, m: u32, w: usize, l: isize) { unsafe {
        match m {
            WM_TIMER if w == 5 => { KillTimer(sheet::window(), 5); self.load(); sheet::again(); } WM_TIMER if w == 6 => { if winset::count_down() { self.load(); } sheet::again(); }
            crate::protect::WM_GUARD => { crate::protect::heard(l); self.load(); sheet::again(); }
            crate::update::WM_UP => { crate::update::heard(w, l); self.load(); sheet::again(); }
            WM_PAGE => self.go(w), winset::WM_GOT => { winset::got(l); if self.pull.is_none() { self.load(); } sheet::again(); }
            // The tests choose from a list without opening it.
            WM_TEST if cfg!(feature = "hidden-desktop-tests") => self.turn(w, l as i64), _ => {}
        }
    } }
}
fn t_top(m: i32) -> i32 { m - 15 }
const WM_PAGE: u32 = WM_APP + 21;
const WM_TEST: u32 = WM_APP + 22;
/// `--settings [page]`
pub unsafe fn run(page: &[u16]) {
    crate::setup::sandbox(); let n = PAGES.iter().position(|p| is(page, p.0)); let old = FindWindowW(uz("FeatherSettings").as_ptr(), null()); if let (false, Some(n)) = (old.is_null(), n) { PostMessageW(old, WM_PAGE, n, 0); }
    sheet::run("FeatherSettings", 0, 0, 0, true, move || { let mut s = Set { page: n.unwrap_or(0), rows: vec![], all: vec![], f: Field::default(), pos: 0.0, to: 0.0, pull: None, at: 0, keys: false }; s.go(s.page); Box::new(s) });
    winset::leave();
}
