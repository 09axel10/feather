//! Start menu: all apps, search and power. It runs as its own process only while it is open, so it uses no memory
//! when closed. Names and icons come from a small cache file that a short-lived `--index` process keeps up to date.
use crate::{fs, glass::{pal, rc}, helper::{self, add}, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, HEAD, SMALL}, shell};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, Security::*, Storage::FileSystem::*, System::{Com::*, Power::SetSuspendState, Shutdown::*, Threading::*, WindowsProgramming::GetUserNameW}, UI::{Input::KeyboardAndMouse::*, Shell::{Common::{ITEMIDLIST, STRRET}, *}, WindowsAndMessaging::*}};
use windows_sys::core::GUID;

const IID_FOLDER: GUID = guid(0x000214E6, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_IMAGE: GUID = guid(0xBCC18B79, 0xBA16, 0x442F, [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B]);
/// Icons are kept larger than they are drawn (24 and 32), so they stay sharp on scaled displays too.
const PX: i32 = 48;
const ICON: usize = (PX * PX * 4) as usize;
pub const APPS: &str = "shell:AppsFolder\\";

fn cache() -> W { join(&join(&env("APPDATA"), &u("Feather")), &u("apps.bin")) }

/// Icon of a shell item as a premultiplied 32-bit bitmap.
/// `how`: 4 for the icon only, 8 for a picture of the contents only.
pub unsafe fn bitmap(id: *const ITEMIDLIST, px: i32, how: i32) -> HBITMAP {
    let mut f: P = null_mut(); if SHCreateItemFromIDList(id, &IID_IMAGE, &mut f) < 0 { return null_mut(); }
    let mut b: HBITMAP = null_mut();
    vt::<unsafe extern "system" fn(P, SIZE, i32, *mut HBITMAP) -> i32>(f, 3)(f, SIZE { cx: px, cy: px }, how, &mut b); release(f); b
}
unsafe fn info(px: i32) -> BITMAPINFO { let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = px; i.bmiHeader.biHeight = -px; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; i }

/// Name as Windows shows it, which can differ from the file name.
unsafe fn shown(p: &[u16]) -> W { let mut s: SHFILEINFOW = zeroed(); SHGetFileInfoW(z(p).as_ptr(), 0, &mut s, size_of::<SHFILEINFOW>() as u32, SHGFI_DISPLAYNAME); cut(&s.szDisplayName).to_vec() }
/// Gives each app the Start menu folder its shortcut is in (nothing for those at the top level). Folders inside folders count as the outer one.
unsafe fn sort_into_folders(all: &mut [(W, W, Vec<u8>, W)]) {
    // Shortcuts: name, program, number of the folder in `names` (0 = top level).
    let mut names: Vec<W> = vec![vec![]]; let mut links: Vec<(W, W, usize)> = vec![];
    for id in [CSIDL_PROGRAMS, CSIDL_COMMON_PROGRAMS] {
        let mut b = [0u16; 260]; if SHGetFolderPathW(null_mut(), id as i32, null_mut(), 0, b.as_mut_ptr()) < 0 { continue; } let mut todo = vec![(cut(&b).to_vec(), 0)];
        while let Some((d, f)) = todo.pop() {
            let mut sub = vec![]; let mut files = vec![]; fs::each(&d, |n, a, _, _, tag| { if a & fs::DIR != 0 { if !fs::is_link(a, tag) { sub.push(join(&d, n)); } } else if is(ext(n), "lnk") || is(ext(n), "url") { files.push(join(&d, n)); } true });
            for p in files { links.push((shown(&p), crate::bar::target(&p), f)); }
            for p in sub { let k = if f > 0 { f } else { let n = shown(&p); names.iter().skip(1).position(|x| eqi(x, &n)).map_or_else(|| { names.push(n.clone()); names.len() - 1 }, |i| i + 1) }; todo.push((p, k)); }
        }
    }
    let size = |f: usize| links.iter().filter(|l| l.2 == f).count();
    // A shortcut at the top level wins, then the one in the fullest folder.
    let best = |same: &dyn Fn(&(W, W, usize)) -> bool| { let v: Vec<usize> = links.iter().filter(|l| same(l)).map(|l| l.2).collect(); if v.contains(&0) { Some(0) } else { v.into_iter().max_by_key(|&f| size(f)) } };
    let mut of: Vec<usize> = all.iter().map(|a| {
        if let Some(f) = names.iter().skip(1).position(|n| eqi(n, &a.0)) { return f + 1; }
        best(&|l| eqi(&l.0, &a.0)).or_else(|| { let t = crate::bar::target(&cat(&[&u(APPS), &a.1])); if t.is_empty() || links.iter().filter(|l| eqi(&l.1, &t)).count() != 1 { None } else { best(&|l| eqi(&l.1, &t)) } }).unwrap_or(0)
    }).collect();
    // A folder for a single app is just one more click.
    for f in 1..names.len() { if of.iter().filter(|&&x| x == f).count() < 2 { for x in &mut of { if *x == f { *x = 0; } } } }
    for (a, f) in all.iter_mut().zip(of) { a.3 = names[f].clone(); }
}

fn sum_file() -> W { join(&parent(&cache()), &u("apps.sum")) }
/// Everything the list is made from: what is in the two Start menu folders, and when Store apps were last added or removed.
unsafe fn now() -> u64 {
    fn tree(d: &[u16], h: &mut u64, deep: u32) { let mut more = vec![]; fs::each(d, |n, a, size, time, _| { *h = fnv64(fnv64(fnv(*h, n), size), time); if a & fs::DIR != 0 && deep > 0 { more.push(join(d, n)); } true }); for m in more { tree(&m, h, deep - 1); } }
    let mut h = fnv0(); for d in ["APPDATA", "ProgramData"] { tree(&join(&env(d), &u("Microsoft\\Windows\\Start Menu")), &mut h, 8); }
    use windows_sys::Win32::System::Registry::*; let mut k = null_mut(); if RegOpenKeyExW(HKEY_CURRENT_USER, uz("Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages").as_ptr(), 0, KEY_READ, &mut k) == 0 { let (mut n, mut t) = (0u32, zeroed::<FILETIME>()); RegQueryInfoKeyW(k, null_mut(), null_mut(), null(), &mut n, null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), &mut t); h = fnv64(fnv64(h, n as u64), (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64); RegCloseKey(k); } h
}
/// Whether apps have come or gone since the list was made. Making it takes most of a second of processor time; asking takes a few thousandths.
pub unsafe fn stale() -> bool {
    let mut f: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(z(&cache()).as_ptr(), GetFileExInfoStandard, &mut f as *mut _ as _) == 0 { return true; }
    // Once a week in any case: a program may have got a new icon.
    let mut n: FILETIME = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut n); let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64; if t(n).abs_diff(t(f.ftLastWriteTime)) > 7 * 864_000_000_000 { return true; }
    fs::read(&sum_file(), 64).is_none_or(|b| b != now().to_le_bytes())
}
/// Writes the cache: every app Windows' own Start menu knows, Store apps included.
pub unsafe fn index() {
    let was = now(); CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    let mut root: *mut ITEMIDLIST = null_mut(); if SHParseDisplayName(uz("shell:AppsFolder").as_ptr(), null_mut(), &mut root, 0, null_mut()) < 0 { return; }
    let mut sf: P = null_mut(); if SHBindToObject(null_mut(), root, null_mut(), &IID_FOLDER, &mut sf) < 0 { return; }
    let mut en: P = null_mut(); vt::<unsafe extern "system" fn(P, HWND, u32, *mut P) -> i32>(sf, 4)(sf, null_mut(), 0x60, &mut en); if en.is_null() { return; }
    let mut all: Vec<(W, W, Vec<u8>, W)> = vec![]; let dc = GetDC(null_mut());
    loop {
        let mut k: *mut ITEMIDLIST = null_mut(); if vt::<unsafe extern "system" fn(P, u32, *mut *mut ITEMIDLIST, *mut u32) -> i32>(en, 3)(en, 1, &mut k, null_mut()) != 0 { break; }
        let get = |flags: u32| { let mut r: STRRET = zeroed(); let mut b = [0u16; 512]; if vt::<unsafe extern "system" fn(P, *const ITEMIDLIST, u32, *mut STRRET) -> i32>(sf, 11)(sf, k, flags, &mut r) >= 0 { StrRetToBufW(&mut r, k, b.as_mut_ptr(), 512); } cut(&b).to_vec() };
        let (name, id) = (get(0), get(0x8001));
        if !name.is_empty() && !id.is_empty() && (!demo() || ["Calculator", "Notepad", "Paint", "Settings", "Clock", "Camera", "Photos", "Character Map", "Control Panel", "File Explorer", "Microsoft Edge", "Snipping Tool", "Task Manager", "Windows PowerShell", "Media Player", "Calendar", "Weather", "Magnifier", "On-Screen Keyboard", "Narrator", "Registry Editor", "Microsoft Store", "Voice Recorder", "Sound Recorder", "Command Prompt", "Event Viewer", "Services", "System Information", "Remote Desktop Connection", "Get Help", "Sticky Notes", "Steps Recorder", "Terminal", "Feedback Hub", "Resource Monitor", "Disk Cleanup"].iter().any(|n| is(&low(&name), &n.to_lowercase()))) {
            let mut px = vec![0u8; ICON]; let abs = ILCombine(root, k); let b = bitmap(abs, PX, 4); ILFree(abs);
            if !b.is_null() { let mut i = info(PX); GetDIBits(dc, b, 0, PX as u32, px.as_mut_ptr() as _, &mut i, DIB_RGB_COLORS); DeleteObject(b as _); }
            all.push((name, id, px, vec![]));
        }
        ILFree(k);
    }
    if all.is_empty() { return; } all.sort_by(|a, b| fs::natcmp(&a.0, &b.0)); sort_into_folders(&mut all);
    let mut o = b"FAP3".to_vec(); let s = |w: &W, o: &mut Vec<u8>| { o.extend((w.len() as u16).to_le_bytes()); for c in w { o.extend(c.to_le_bytes()); } };
    for (n, i, p, f) in &all { s(n, &mut o); s(i, &mut o); s(f, &mut o); o.extend_from_slice(p); }
    CreateDirectoryW(z(&parent(&cache())).as_ptr(), null()); let (dst, tmp) = (z(&cache()), z(&cat(&[&cache(), &u(&format!(".{}", GetCurrentProcessId()))])));
    let h = CreateFileW(tmp.as_ptr(), GENERIC_WRITE, 0, null(), CREATE_ALWAYS, 0, null_mut()); if h == INVALID_HANDLE_VALUE { return; }
    let mut n = 0; let ok = WriteFile(h, o.as_ptr(), o.len() as u32, &mut n, null_mut()); CloseHandle(h);
    if ok == 0 || MoveFileExW(tmp.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 { DeleteFileW(tmp.as_ptr()); } else { fs::write(&sum_file(), &was.to_le_bytes()); }
    let w = FindWindowW(uz("FeatherStart").as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_INDEXED, 0, 0); }
}

/// `group`: the Start menu folder it is in, as an index into `St::groups`.
struct App { name: W, id: W, icon: usize, group: Option<usize> }
#[derive(Clone, PartialEq)]
enum Act { Code(W), App(usize), File(W), Setting(usize), Run, Find, Sum, Group(usize), Timer(u32), Do(usize), Site(W), Secret, Remind(i32, W), Often(String, W), End(W) }
/// `at`: which page of the menu is open (a folder), `list`: names below each other instead of tiles.
struct St { raw: Vec<u8>, apps: Vec<App>, groups: Vec<W>, files: Vec<W>, items: Vec<(Act, W, W)>, f: Field, sel: usize, at: Option<usize>, list: bool, busy: bool, pos: f32, to: f32, me: W }
const WM_INDEXED: u32 = WM_APP + 1;
const WM_FILES: u32 = WM_APP + 2;

/// Name, Settings page, classic control panel used while Explorer is not running (Settings needs it).
/// Things that can be typed: name, symbol, and what `--power` or `--...` does. Those that end what is open ask first.
const DO: [(&str, u16, &str); 27] = [("Lock the PC", 0xE72E, "--power 1"), ("Sleep", 0xE708, "--power 2"), ("Hibernate", 0xE708, "--power 7"), ("Sign out", 0xF3B1, "--power 103"), ("Restart the PC", 0xE777, "--power 105"), ("Shut down the PC", 0xE7E8, "--power 106"), ("Cancel the planned shutdown", 0xE7E8, "--power 9"),
    ("Empty Recycle Bin", 0xE74D, "--power 200"), ("Take a screenshot", 0xE722, "--shot"), ("Take a screenshot in 5 seconds", 0xE916, "--shot 5"), ("Copy text from the screen", 0xE8D2, "--words"), ("Pick a colour", 0xEF3C, "--colour"), ("Text editor", 0xE70F, "--edit"), ("Startup apps", 0xE7B5, "--boot"), ("Emoji and signs", 0xE76E, "--emoji"), ("Choose screens", 0xE7F4, "--screens"), ("Stopwatch, start or stop", 0xE916, "--stopwatch"), ("Screen ruler", 0xED5E, "--ruler"), ("QR code", 0xED14, "--qr"), ("Record the screen as a GIF, start or stop", 0xE714, "--gif"), ("New sticky note", 0xE70B, "--stick"), ("Remember where all windows are", 0xE8A9, "--layout keep"), ("Put all windows back in place", 0xE8A9, "--layout back"), ("Which program uses the network", 0xE968, "--ports"), ("All notes on files", 0xE70B, "--notes"), ("Vitals: processor, graphics, temperatures", 0xE9D9, "--vitals"), ("Vitals on a side screen", 0xE7F4, "--board")];
const SETTINGS: [(&str, &str, &str); 34] = [
    ("Defender, virus protection, security", "settings:protect", "settings:protect"),
    ("Settings", "settings:", "settings:"), ("Display and resolution", "settings:display", "settings:display"), ("Sound", "settings:sound", "settings:sound"), ("Network and internet", "settings:network", "settings:network"),
    ("Wi-Fi", "settings:network", "settings:network"), ("Bluetooth and devices", "settings:bluetooth", "settings:bluetooth"), ("Printers", "ms-settings:printers", "ms-settings:printers"), ("Mouse", "settings:input", "settings:input"),
    ("Keyboard", "settings:input", "settings:input"), ("Personalization, wallpaper", "settings:personal", "settings:personal"), ("Installed apps, uninstall", "settings:apps", "settings:apps"), ("Default apps", "ms-settings:defaultapps", "ms-settings:defaultapps"),
    ("Power and sleep", "settings:power", "settings:power"), ("Storage", "settings:storage", "settings:storage"), ("Windows Update", "settings:update", "settings:update"), ("Update Feather", "settings:update", "settings:update"),
    ("Date and time", "settings:time", "settings:time"), ("Language and region", "settings:time", "settings:time"), ("Accounts, sign-in", "settings:about", "settings:about"), ("Accessibility", "settings:access", "settings:access"),
    ("About this PC, system", "settings:about", "settings:about"), ("Device Manager", "devmgmt.msc", "devmgmt.msc"), ("Task Manager", "taskmgr.exe", "taskmgr.exe"), ("Control Panel", "control.exe", "control.exe"), ("Firewall", "firewall.cpl", "firewall.cpl"), ("Disk Management", "diskmgmt.msc", "diskmgmt.msc"),
    ("Environment variables, PATH", "settings:variables", "settings:variables"), ("Taskbar apps, pin and unpin", "settings:pins", "settings:pins"), ("All shortcuts, keyboard help", "settings:help", "settings:help"), ("Shortcut keys and screen corners", "settings:keys", "settings:keys"), ("Taskbar look, size and colours", "settings:look", "settings:look"), ("Taskbar parts, clock", "settings:parts", "settings:parts"), ("Privacy and security", "settings:privacy", "settings:privacy"),
];
const PLACES: [(&str, u16); 4] = [("Documents", 0xE8A5), ("Downloads", 0xE896), ("Pictures", 0xE8B9), ("", 0xE713)];

/// Name and id of every app, from the cache.
pub fn names() -> Vec<(W, W)> {
    let b = fs::read(&cache(), 64 << 20).unwrap_or_default(); let mut v = vec![]; if !b.starts_with(b"FAP3") { return v; } let mut i = 4;
    let word = |i: &mut usize| -> Option<W> { let n = u16::from_le_bytes([*b.get(*i)?, *b.get(*i + 1)?]) as usize; let t = b.get(*i + 2..*i + 2 + n * 2)?; *i += 2 + n * 2; Some(t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()) };
    while let (Some(name), Some(id), Some(_)) = (word(&mut i), word(&mut i), word(&mut i)) { i += ICON; if i > b.len() { break; } v.push((name, id)); } v
}
impl St {
/// False if nothing changed.
unsafe fn load(&mut self) -> bool {
    let s = self; let b = fs::read(&cache(), 64 << 20).unwrap_or_default(); let mut v = vec![]; if !b.starts_with(b"FAP3") || b == s.raw { return false; } let mut groups: Vec<W> = vec![];
    let mut i = 4; let word = |i: &mut usize| -> Option<W> { let n = u16::from_le_bytes([*b.get(*i)?, *b.get(*i + 1)?]) as usize; let t = b.get(*i + 2..*i + 2 + n * 2)?; *i += 2 + n * 2; Some(t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()) };
    while let (Some(name), Some(id), Some(f)) = (word(&mut i), word(&mut i), word(&mut i)) { if i + ICON > b.len() { break; }
        let group = if f.is_empty() { None } else { Some(groups.iter().position(|g| *g == f).unwrap_or_else(|| { groups.push(f); groups.len() - 1 })) };
        v.push(App { name, id, icon: i, group }); i += ICON; }
    s.apps = v; s.raw = b; s.groups = groups; s.at = None; true
}
}
/// How well `name` fits the query: 0 = not at all.
fn score(q: &[u16], name: &[u16]) -> i64 {
    let n = low(name); if n.starts_with(q) { return 300; } let mut best = 0; let mut initials = vec![];
    for i in 0..n.len() { let first = i == 0 || !is_word(n[i - 1]) && is_word(n[i]); if first { initials.push(n[i]); } if n[i..].starts_with(q) { best = best.max(if first { 200 } else { 100 }); } }
    if best == 0 && q.len() > 1 && initials.starts_with(q) { best = 90; }
    // Every word of the query somewhere in the name, in any order.
    if best == 0 && q.contains(&32) && q.split(|&c| c == 32).filter(|w| !w.is_empty()).all(|w| n.windows(w.len()).any(|x| x == w)) { best = 80; }
    best
}
fn is_word(c: u16) -> bool { c > 127 || (c as u8).is_ascii_alphanumeric() }

const W0: i32 = 638;
const TOP: i32 = 76;
const VIEW: i32 = 452;
const TILE: (i32, i32) = (100, 90);
const ROW: i32 = 44;
/// Parts that can be clicked: items from 1000 on, the rest by number.
const ITEMS: u32 = 1000;
impl St {
    /// Fills the list with what fits the typed text, or with the page that is open.
    unsafe fn build(&mut self) {
        let s = self; let mut v: Vec<(Act, W, W)> = vec![]; let q = low(&s.f.text); let q: W = { let a = q.iter().position(|&c| c != 32).unwrap_or(q.len()); let b = q.iter().rposition(|&c| c != 32).map_or(a, |i| i + 1); q[a..b.max(a)].to_vec() };
        if q.is_empty() {
            if let Some(g) = s.at { v = s.apps.iter().enumerate().filter(|a| a.1.group == Some(g)).map(|(i, a)| (Act::App(i), a.name.clone(), vec![])).collect(); }
            else { v = s.apps.iter().enumerate().filter(|a| a.1.group.is_none()).map(|(i, a)| (Act::App(i), a.name.clone(), vec![])).chain(s.groups.iter().enumerate().map(|(i, g)| (Act::Group(i), g.clone(), vec![]))).collect(); v.sort_by(|a, b| fs::natcmp(&a.1, &b.1)); }
        } else {
            let mut hits: Vec<(i64, (Act, W, W))> = vec![]; if let Some(r) = crate::extra::answer(&String::from_utf16_lossy(&q)).or_else(|| sum(&q)).or_else(|| convert(&q)) { v.push((Act::Sum, r, u("Enter copies the result"))); }
            if let Some(r) = crate::extra::text(&String::from_utf16_lossy(&s.f.text)) { v.push((Act::Sum, r, u("Enter copies the result"))); }
            if let Some(t) = String::from_utf16_lossy(&s.f.text).trim().split_once(' ').filter(|t| t.0.eq_ignore_ascii_case("qr")).map(|t| u(t.1.trim())).filter(|t| !t.is_empty()) { v.push((Act::Code(t), u("Show as QR code"), u("Made on this PC"))); }
            if let Some((d, t)) = crate::extra::remind(&String::from_utf16_lossy(&s.f.text)).filter(|_| crate::extra::often(&String::from_utf16_lossy(&s.f.text)).is_none()) { let t = u(&t); v.push((Act::Remind(d, t.clone()), t, u(match d { 0 => "Remind me today", 1 => "Remind me tomorrow", _ => "Remind me in some days" }))); }
            if let Some((k, t)) = crate::extra::often(&String::from_utf16_lossy(&s.f.text)) { let t = u(&t); v.push((Act::Often(k.clone(), t.clone()), t, u(&format!("Remind me {}", crate::extra::often_text(&k))))); }
            if let Some(n) = [&u("kill ")[..], &u("end ")[..]].iter().find_map(|p| q.strip_prefix(*p)).filter(|n| n.len() > 1) { for (name, pids) in crate::tasks::named(n).into_iter().take(5) { let n = pids.split(|&c| c == 32).count(); v.push((Act::End(pids), cat(&[&u("End "), &name]), u(&if n > 1 { format!("{} processes", n) } else { String::from("Asks first") }))); } }
            if let Some((site, name, words)) = keyword(&String::from_utf16_lossy(&s.f.text)) { v.push((Act::Site(site), u(&format!("{}: {}", name, words)), u("In your browser"))); }
            if let Some(r) = crate::extra::secret(&String::from_utf16_lossy(&q)) { v.push((Act::Secret, r, u("Enter copies it"))); }
            if let Some(n) = timer(&q) { v.push((Act::Timer(n), if n == 0 { u("Stop the timer") } else { u(&format!("Start a timer for {}", spell(n))) }, u(if n == 0 { "" } else { "It runs in the pill" }))); }
            for (i, a) in s.apps.iter().enumerate() { let mut n = score(&q, &a.name); if n > 0 { if a.name.len() > 9 && is(&a.name[..9], "uninstall") { n -= 90; } hits.push((n, (Act::App(i), a.name.clone(), a.group.map_or(vec![], |g| s.groups[g].clone())))); } }
            for (i, a) in SETTINGS.iter().enumerate() { let n = score(&q, &u(a.0)); if n >= 200 { hits.push((n - 60, (Act::Setting(i), u(a.0), u("Settings")))); } }
            for (i, a) in DO.iter().enumerate() { let tight = |t: &[u16]| t.iter().copied().filter(|&c| c != 32).collect::<W>(); let n = score(&q, &u(a.0)).max(score(&tight(&q), &tight(&u(a.0))).min(300)); if q.len() > 2 && n >= 200 && (i != 2 || windows_sys::Win32::System::Power::IsPwrHibernateAllowed()) { hits.push((n - 50, (Act::Do(i), u(a.0), u("Command")))); } }
            hits.sort_by_key(|x| -x.0); v.extend(hits.into_iter().take(12).map(|h| h.1)); let mut files: Vec<(i64, &W)> = s.files.iter().filter_map(|f| { let n = score(&q, base(f)); if n > 0 { Some((n * 1000 - f.len() as i64, f)) } else { None } }).collect(); files.sort_by_key(|x| -x.0);
            v.extend(files.into_iter().take(8).map(|(_, f)| (Act::File(f.clone()), base(f).to_vec(), parent(f)))); let t = String::from_utf16_lossy(&s.f.text); if let Some(w) = site(&t) { v.push((Act::Site(w.clone()), u(&format!("Open {}", String::from_utf16_lossy(&w))), u("In your browser"))); } v.push((Act::Find, u(&format!("Search all your files for \"{}\"", t)), vec![])); if site(&t).is_none() { v.push((Act::Site(search(&t)), u(&format!("Search the web for \"{}\"", t)), u("In your browser"))); } v.push((Act::Run, u(&format!("Run \"{}\"", t)), vec![]));
        }
        s.items = v; s.sel = 0; s.pos = 0.0; s.to = 0.0; sheet::again();
    }
    fn tiles(&self) -> bool { self.f.text.is_empty() && !self.list }
    fn head(&self) -> i32 { if self.at.is_some() && self.f.text.is_empty() { 44 } else { 0 } }
    /// Where an item is, in the scrolled content.
    fn place(&self, i: usize) -> (i32, i32, i32, i32) { let i = i as i32; if self.tiles() { let (c, r) = (i % 6, i / 6); (19 + c * TILE.0, r * TILE.1, 19 + (c + 1) * TILE.0, (r + 1) * TILE.1) } else { (18, i * ROW, W0 - 18, (i + 1) * ROW) } }
    fn all(&self) -> i32 { self.items.len().checked_sub(1).map_or(0, |i| self.place(i).3) + 8 }
    fn scroll(&mut self, to: i32) { self.to = to.clamp(0, (self.all() - VIEW + self.head()).max(0)) as f32; sheet::moving(); }
    fn step(&mut self, by: i32) { let n = self.items.len() as i32; if n == 0 { return; } self.sel = (self.sel as i32 + by).clamp(0, n - 1) as usize; let p = self.place(self.sel); let v = VIEW - self.head(); if p.1 < self.to as i32 { self.scroll(p.1); } else if p.3 > self.to as i32 + v { self.scroll(p.3 - v); } sheet::again(); }
    fn icon(&self, i: usize) -> Vec<u32> { let mut v: Vec<u32> = self.raw[self.apps[i].icon..][..ICON].chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(); crate::glass::pre(&mut v); v }
    unsafe fn open(&mut self, g: Option<usize>) { let old = self.at; self.at = g; self.build(); if g.is_none() { if let Some(i) = self.items.iter().position(|x| old.is_some_and(|o| x.0 == Act::Group(o))) { self.sel = i; let p = self.place(i); if p.3 > VIEW { self.scroll(p.3 - VIEW); self.pos = self.to; } } } }
    unsafe fn act(&mut self, a: Act, admin: bool) {
        let s = self; let h = sheet::window(); let open = |p: W| { helper::run(h, "open", &[p]); };
        match a {
            Act::App(i) => { let id = s.apps[i].id.clone(); if is(&id, "microsoft.windows.explorer") { shell::me(""); } else { helper::run(h, if admin { "admin" } else { "open" }, &[cat(&[&u(APPS), &id])]); } }
            Act::File(f) => open(f), Act::Setting(i) => setting(i),
            Act::Run => { helper::run(h, "exec", &[s.f.text.clone(), vec![]]); }
            Act::Find => { let mut l = cat(&[&[34], &exe(), &u("\" --seek \""), &s.f.text.iter().copied().filter(|&c| c != 34).collect::<W>(), &[34, 0]]); shell::launch(&mut l); }
            Act::Sum => crate::ui::clip_text(h, &s.items[0].1.clone()), Act::Secret => crate::ui::clip_words(h, &s.items[0].1.clone(), true),
            Act::Remind(d, t) => crate::home::remind(d, t), Act::Often(k, t) => crate::home::often(k, t), Act::End(p) => { shell::me(&format!("--end {}", String::from_utf16_lossy(&p))); } Act::Code(t) => { shell::launch(&mut cat(&[&[34], &exe(), &u("\" --qr "), &quoted(&t), &[0]])); }
            Act::Do(i) => { let p = match DO[i].2 { "--emoji" | "--screens" | "--vitals" => crate::bar::bottom(null_mut()), _ => String::new() }; shell::me(&format!("{}{}", DO[i].2, p)); } Act::Site(w) => open(w),
            Act::Timer(n) => { PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), crate::bar::WM_ALARM, n as usize, 0); }
            Act::Group(g) => { s.open(Some(g)); return; }
        }
        sheet::close();
    }
}
/// As one argument of a command line, whatever it holds.
fn quoted(t: &[u16]) -> W { let mut o = vec![34]; let mut n = 0; for &c in t { if c == 34 { o.extend(core::iter::repeat_n(92, n + 1)); } n = if c == 92 { n + 1 } else { 0 }; o.push(c); } o.extend(core::iter::repeat_n(92, n)); o.push(34); o }
/// Works out a typed sum such as 12*(3+4)/5. Nothing if it is not one.
fn sum(q: &[u16]) -> Option<W> {
    struct R<'a>(&'a [u16], usize, bool);
    impl R<'_> {
        fn peek(&mut self) -> u16 { while self.0.get(self.1) == Some(&32) { self.1 += 1; } self.0.get(self.1).copied().unwrap_or(0) }
        fn add(&mut self) -> Option<f64> { let mut a = self.mul()?; loop { match self.peek() { 43 => { self.1 += 1; self.2 = true; a += self.mul()?; } 45 => { self.1 += 1; self.2 = true; a -= self.mul()?; } _ => return Some(a) } } }
        fn mul(&mut self) -> Option<f64> { let mut a = self.pow()?; loop { match self.peek() { 42 | 120 | 0xd7 => { self.1 += 1; self.2 = true; a *= self.pow()?; } 47 | 0xf7 => { self.1 += 1; self.2 = true; let b = self.pow()?; if b == 0.0 { return None; } a /= b; } _ => return Some(a) } } }
        fn pow(&mut self) -> Option<f64> { let a = self.one()?; if self.peek() == 94 { self.1 += 1; self.2 = true; let n = self.pow()?; let k = n as i32; if k as f64 != n || !(-300..=300).contains(&k) { return None; } let mut r = 1.0; for _ in 0..k.abs() { r *= a; } return Some(if k < 0 { 1.0 / r } else { r }); } Some(a) }
        fn one(&mut self) -> Option<f64> {
            match self.peek() { 45 => { self.1 += 1; return Some(-self.one()?); } 40 => { self.1 += 1; let v = self.add()?; if self.peek() != 41 { return None; } self.1 += 1; return self.end(v); } _ => {} }
            let (mut v, mut f, mut n) = (0f64, 0f64, 0); while let Some(&c) = self.0.get(self.1) { match c { 48..=57 => { n += 1; if f == 0.0 { v = v * 10.0 + (c - 48) as f64; } else { v += (c - 48) as f64 * f; f /= 10.0; } } 46 | 44 if f == 0.0 => f = 0.1, _ => break } self.1 += 1; } if n == 0 { return None; } self.end(v)
        }
        fn end(&mut self, v: f64) -> Option<f64> { if self.peek() == 37 { self.1 += 1; self.2 = true; return Some(v / 100.0); } Some(v) }
    }
    let mut r = R(q, 0, false); let v = r.add()?; if r.peek() != 0 || !r.2 || !(-1e15..1e15).contains(&v) { return None; } Some(plain(v))
}
/// A number with up to eight decimals.
fn plain(v: f64) -> W {
    let neg = v < 0.0; let a = if neg { -v } else { v }; let mut i = a as u64; let mut f = ((a - i as f64) * 1e8 + 0.5) as u64; if f >= 100_000_000 { i += 1; f = 0; } let mut t = format!("{}{}", if neg && (i > 0 || f > 0) { "-" } else { "" }, i); if f > 0 { let d = format!("{:08}", f); t.push('.'); t.push_str(d.trim_end_matches('0')); } u(&t)
}
/// The address meant by "github.com/rust" or "https://...", if it looks like one and not like a file.
fn site(t: &str) -> Option<W> {
    let t = t.trim(); if t.contains(|c: char| c.is_whitespace() || c == '\\' || c == '"' || c == '@' || c.is_control()) { return None; } if (t.starts_with("https://") || t.starts_with("http://")) && t.len() > 10 { return Some(u(t)); }
    let host = t.split(['/', '?', '#', ':']).next()?; let (name, end) = host.rsplit_once('.')?; let low = end.to_lowercase(); if name.is_empty() || name.starts_with('.') || end.len() < 2 || !end.bytes().all(|b| b.is_ascii_alphabetic()) || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.') { return None; }
    if ["exe", "msc", "cpl", "bat", "cmd", "lnk", "txt", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "jpg", "jpeg", "png", "gif", "mp", "zip", "rar", "msi", "dll", "ini", "log", "json", "xml", "html", "htm", "js", "css", "csv", "ps", "wav", "mkv", "avi", "iso", "psd", "svg", "webp", "blend"].contains(&low.as_str()) { return None; } Some(u(&format!("https://{}", t)))
}
/// Places that are searched with a short word in front, such as "w rust". More of them, or others for these, come from start.ini: `key=x https://...%s`.
const KEYS: [(&str, &str, &str); 10] = [("yt", "YouTube", "https://www.youtube.com/results?search_query=%s"), ("w", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=%s"), ("gh", "GitHub", "https://github.com/search?q=%s"), ("maps", "Google Maps", "https://www.google.com/maps/search/%s"), ("img", "Pictures", "https://www.google.com/search?udm=2&q=%s"), ("ddg", "DuckDuckGo", "https://duckduckgo.com/?q=%s"), ("so", "Stack Overflow", "https://stackoverflow.com/search?q=%s"), ("rd", "Reddit", "https://www.reddit.com/search/?q=%s"), ("imdb", "IMDb", "https://www.imdb.com/find/?q=%s"), ("tr", "Translate", "https://translate.google.com/?text=%s")];
fn keyword(t: &str) -> Option<(W, String, String)> {
    let (k, words) = t.trim().split_once(' ')?; let words = words.trim(); if words.is_empty() || k.len() > 12 { return None; }
    for x in crate::ini::load("start.ini").into_iter().filter(|x| x.0 == "key") { let x = String::from_utf16_lossy(&x.1); if let Some((a, b)) = x.split_once(' ') { if a.eq_ignore_ascii_case(k) && b.starts_with("https://") && b.contains("%s") { return Some((u(&b.replace("%s", &crate::extra::web(words))), String::from(b[8..].split('/').next()?), String::from(words))); } } }
    KEYS.iter().find(|x| x.0.eq_ignore_ascii_case(k)).map(|x| (u(&x.2.replace("%s", &crate::extra::web(words))), String::from(x.1), String::from(words)))
}
/// Where a web search goes: `search=` in start.ini, with %s for the words, or Google. Nothing is sent before it is picked.
fn search(t: &str) -> W {
    let mut q = String::new(); for b in t.trim().bytes() { if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { q.push(b as char); } else { q += &format!("%{:02X}", b); } }
    let own = crate::ini::load("start.ini").into_iter().find(|x| x.0 == "search").map(|x| String::from_utf16_lossy(&x.1)).filter(|x| x.starts_with("https://") && x.contains("%s")); u(&own.unwrap_or_else(|| "https://www.google.com/search?q=%s".into()).replace("%s", &q))
}
/// Seconds meant by "timer 10", "timer 1h 30m" or "timer 45 s"; 0 for "timer stop". A bare number is minutes.
fn timer(q: &[u16]) -> Option<u32> {
    let t = String::from_utf16_lossy(q); let mut t = t.strip_prefix("timer")?; if !t.starts_with([' ', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9']) { return None; } t = t.trim(); if let Some(r) = t.strip_prefix("for ") { t = r.trim(); } if t == "stop" || t == "off" { return Some(0); } let mut all = 0u64;
    while !t.is_empty() {
        let e = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()); let n: u64 = t[..e].parse().ok()?; t = t[e..].trim_start(); let e = t.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(t.len());
        all += n.min(100_000) * match &t[..e] { "" | "m" | "min" | "mins" | "minute" | "minutes" => 60, "h" | "hr" | "hrs" | "hour" | "hours" => 3600, "s" | "sec" | "secs" | "second" | "seconds" => 1, _ => return None }; t = t[e..].trim_start();
    }
    if all == 0 || all > 86400 { None } else { Some(all as u32) }
}
fn spell(n: u32) -> String { let mut v: Vec<String> = vec![]; for (k, one) in [(n / 3600, "hour"), (n / 60 % 60, "minute"), (n % 60, "second")] { if k > 0 { v.push(format!("{} {}{}", k, one, if k == 1 { "" } else { "s" })); } } v.join(" ") }
/// Turns "10 km in miles" or "72 f to c" into the result.
fn convert(q: &[u16]) -> Option<W> {
    // What is measured, the names of the unit, and how much of the first unit of its kind it is.
    const UNITS: [(u8, &str, f64); 46] = [(0, "m meter meters metre metres", 1.0), (0, "km kilometer kilometers kilometre kilometres", 1000.0), (0, "cm centimeter centimeters centimetre centimetres", 0.01), (0, "mm millimeter millimeters millimetre millimetres", 0.001), (0, "mi mile miles", 1609.344), (0, "yd yard yards", 0.9144), (0, "ft foot feet '", 0.3048), (0, "in inch inches \"", 0.0254), (0, "nmi", 1852.0),
        (1, "g gram grams", 1.0), (1, "kg kilo kilos kilogram kilograms", 1000.0), (1, "mg milligram milligrams", 0.001), (1, "t ton tons tonne tonnes", 1e6), (1, "lb lbs pound pounds", 453.59237), (1, "oz ounce ounces", 28.349523125), (1, "st stone", 6350.29318),
        (2, "l liter liters litre litres", 1.0), (2, "ml milliliter milliliters millilitre millilitres", 0.001), (2, "cl", 0.01), (2, "gal gallon gallons", 3.785411784), (2, "qt quart quarts", 0.946352946), (2, "pt pint pints", 0.473176473), (2, "cup cups", 0.2365882365), (2, "floz", 0.0295735295625), (2, "tbsp", 0.01478676478125), (2, "tsp", 0.00492892159375),
        (3, "s sec second seconds", 1.0), (3, "min minute minutes", 60.0), (3, "h hr hour hours", 3600.0), (3, "d day days", 86400.0), (3, "week weeks", 604800.0), (3, "year years", 31557600.0), (3, "ms", 0.001),
        (4, "b byte bytes", 1.0), (4, "kb", 1024.0), (4, "mb", 1048576.0), (4, "gb", 1073741824.0), (4, "tb", 1099511627776.0), (5, "km/h kmh kph", 1.0), (5, "mph", 1.609344), (5, "m/s", 3.6), (5, "kn knot knots", 1.852), (6, "c celsius", 1.0), (6, "f fahrenheit", 1.0), (6, "k kelvin", 1.0), (0, "ly", 9.4607304725808e15)];
    let t = String::from_utf16_lossy(q); let t = t.trim(); let cut = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',' || c == '-'))?; let (n, rest) = t.split_at(cut); let (mut v, mut f) = (0f64, 0f64); let neg = n.starts_with('-'); if !n.contains(|c: char| c.is_ascii_digit()) { return None; }
    for c in n.bytes().skip(neg as usize) { match c { b'0'..=b'9' => if f == 0.0 { v = v * 10.0 + (c - 48) as f64; } else { v += (c - 48) as f64 * f; f /= 10.0; }, b'-' => return None, _ if f == 0.0 => f = 0.1, _ => return None } } if neg { v = -v; }
    let w: Vec<&str> = rest.split_whitespace().collect(); let (a, b) = match w[..] { [a, "in" | "to" | "as" | "=", b] => (a, b), _ => return None }; let unit = |n: &str| UNITS.iter().find(|x| x.1.split(' ').any(|y| y == n.trim_start_matches('\u{b0}'))); let (x, y) = (unit(a)?, unit(b)?); if x.0 != y.0 { return None; }
    let r = if x.0 == 6 { let c = match x.1.as_bytes()[0] { b'c' => v, b'f' => (v - 32.0) / 1.8, _ => v - 273.15 }; match y.1.as_bytes()[0] { b'c' => c, b'f' => c * 1.8 + 32.0, _ => c + 273.15 } } else { v * x.2 / y.2 };
    // Six digits that mean something are plenty.
    let mut k = 1.0; let m = if r < 0.0 { -r } else { r }; if m > 0.0 { while m * k < 100000.0 && k < 1e8 { k *= 10.0; } } if m > 1e13 { return None; } let z = r * k; Some(cat(&[&plain((z + if z < 0.0 { -0.5 } else { 0.5 }) as i64 as f64 / k), &[32], &{ let n = y.1.split(' ').next()?; u(&match x.0 { 4 => n.to_uppercase(), 6 if n != "k" => format!("\u{b0}{}", n.to_uppercase()), 6 => String::from("K"), _ => n.into() }) }]))
}
impl View for St {
    fn size(&mut self) -> (i32, i32) { (W0, 602) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.field(&self.f, "Search, or type 12*3, 5 km in miles or timer 10", 0xE721, &g.r(18, 18, W0 - 64, 58)); g.button(16, if self.list { 0xE80A } else { 0xE8FD }, &g.r(W0 - 58, 18, W0 - 18, 58), 1);
        let mut top = TOP; if let (Some(i), true) = (self.at, self.f.text.is_empty()) { g.button(14, 0xE72B, &g.r(18, TOP - 4, 54, TOP + 32), 2); g.text(HEAD, &self.groups[i].clone(), &g.r(62, TOP - 4, W0 - 30, TOP + 32), k.text); top += 44; }
        let v = g.r(0, top, W0, TOP + VIEW); g.clip(Some(v)); let off = p(self.pos as i32); if self.apps.is_empty() && self.f.text.is_empty() { g.text(BODY, &u("Finding your apps..."), &g.r(30, top, W0, top + 40), k.dim); }
        for i in 0..self.items.len() {
            let q = self.place(i); let mut r = g.r(q.0, q.1 + top, q.2, q.3 + top); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } let id = ITEMS + i as u32; let sel = i == self.sel; let (a, t, sub) = self.items[i].clone();
            if self.tiles() {
                let c = rc(r.left + p(3), r.top + p(2), r.right - p(3), r.bottom - p(2)); g.row(&c, 14, id, sel); let x = (r.left + r.right) / 2; let grow = if g.hot == id { p(2) } else { 0 }; let y = r.top + p(12);
                match a { Act::App(n) => unsafe { let z = self.icon(n); g.c.pic(&z, PX, PX, &rc(x - p(20) - grow, y - grow, x + p(20) + grow, y + p(40) + grow), 0, 256); },
                    Act::Group(n) => { g.fill(&rc(x - p(21), y - p(1), x + p(21), y + p(41)), 11, k.ink, k.hot); let inn: Vec<usize> = (0..self.apps.len()).filter(|&j| self.apps[j].group == Some(n)).take(4).collect(); for (j, &n) in inn.iter().enumerate() { let (cx, cy) = (x - p(15) + (j as i32 % 2) * p(16), y + p(5) + (j as i32 / 2) * p(16)); unsafe { let z = self.icon(n); g.c.pic(&z, PX, PX, &rc(cx, cy, cx + p(14), cy + p(14)), 0, 256); } } }
                    _ => {} }
                g.mid(SMALL, &t, &rc(r.left + p(7), r.bottom - p(32), r.right - p(7), r.bottom - p(8)), k.text);
            } else {
                let c = rc(r.left, r.top + p(1), r.right, r.bottom - p(1)); g.row(&c, 12, id, sel); let z = rc(r.left + p(10), r.top + p(8), r.left + p(38), r.bottom - p(8));
                match a { Act::App(n) => unsafe { let s = self.icon(n); g.c.pic(&s, PX, PX, &z, 0, 256); }, ref o => g.sym(18, match o { Act::Group(_) => 0xE8B7, Act::File(_) => 0xE8A5, Act::Setting(_) => 0xE713, Act::Find => 0xE721, Act::Sum => 0xE8EF, Act::Secret => 0xE72E, Act::Code(_) => 0xED14, Act::Remind(..) | Act::Often(..) => 0xE787, Act::End(_) => 0xE711, Act::Timer(_) => 0xE916, Act::Do(i) => DO[*i].1, Act::Site(_) => 0xE774, _ => 0xE768 }, &z, k.accent) }
                let e = if sub.is_empty() { r.right - p(14) } else { r.left + (r.right - r.left) * 6 / 10 }; g.text(if a == Act::Sum { HEAD } else { BODY }, &t, &rc(r.left + p(50), r.top, e, r.bottom), k.text); g.right(SMALL, &sub, &rc(e + p(8), r.top, r.right - p(14), r.bottom), k.dim);
            }
        }
        g.clip(None); let all = p(self.all()); g.thumb(&rc(v.left, v.top, v.right - p(6), v.bottom), all, off);
        let me = g.r(18, 546, 260, 586); g.row(&me, 40, 3, false); let c = g.r(24, 550, 56, 582); g.fill(&c, 20, k.accent, 256); let first = self.me.first().map_or(vec![], |&c| u(&String::from_utf16_lossy(&[c]).to_uppercase())); g.mid(BOLD, &first, &c, k.on); g.text(BOLD, &self.me.clone(), &g.r(66, 546, 256, 586), k.text);
        for (i, f) in PLACES.iter().enumerate() { let l = W0 - 18 - 44 * (5 - i as i32); g.button(16, f.1, &g.r(l, 546, l + 40, 586), 10 + i as u32); } g.button(16, 0xE7E8, &g.r(W0 - 62, 546, W0 - 22, 586), 4);
    }
    fn click(&mut self, id: u32, right: bool) { unsafe {
        if id >= ITEMS { let i = (id - ITEMS) as usize; if i >= self.items.len() { return; } self.sel = i; let a = self.items[i].0.clone(); if right { self.menu(a); } else { self.act(a, false); } return; }
        match id { 1 => { self.list = !self.list; crate::ini::save("start.ini", &[("list", u(if self.list { "1" } else { "0" }))]); self.build(); } 2 => self.open(None), 3 => { helper::run(sheet::window(), "open", &[env("USERPROFILE")]); sheet::close(); } 4 => power(), 13 => { setting(0); sheet::close(); } 10..=12 => { helper::run(sheet::window(), "open", &[join(&env("USERPROFILE"), &u(PLACES[id as usize - 10].0))]); sheet::close(); } _ => {} }
    } }
    fn key(&mut self, k: u16) -> bool { unsafe {
        let n = if self.tiles() { 6 } else { 1 };
        match k { VK_DOWN => self.step(n), VK_UP => self.step(-n), VK_RIGHT if self.tiles() => self.step(1), VK_LEFT if self.tiles() => self.step(-1), VK_NEXT => self.step(n * 5), VK_PRIOR => self.step(-n * 5),
            VK_RETURN => { if let Some(a) = self.items.get(self.sel).map(|i| i.0.clone()) { self.act(a, GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_SHIFT as i32) < 0); } }
            VK_ESCAPE if !self.f.text.is_empty() => { self.f.take(); self.build(); } VK_ESCAPE | VK_BACK if self.at.is_some() && self.f.text.is_empty() => self.open(None), k => return self.f.key(k) } true
    } }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { unsafe { if !self.busy && !self.f.text.is_empty() && self.files.is_empty() { self.busy = true; scan(sheet::window() as usize); } self.build(); } } }
    fn wheel(&mut self, _: u32, d: i32) { self.scroll(self.to as i32 - d * 90); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, _: usize, l: isize) { unsafe { match m { WM_INDEXED => if self.load() { self.build(); }, WM_FILES => { self.files = *Box::from_raw(l as *mut Vec<W>); self.busy = false; if !self.f.text.is_empty() { let i = self.sel; self.build(); self.sel = i.min(self.items.len().saturating_sub(1)); } } _ => {} } } }
}
unsafe fn setting(i: usize) { let (_, page, old) = SETTINGS[i]; let t = if shell::active() { old } else { page }; let h = sheet::window(); if let Some(p) = t.strip_prefix("settings:") { shell::me(&format!("--settings {}", p)); return; } match t.split_once('|') { Some((e, a)) => { helper::run(h, "exec", &[u(e), u(a)]); } None => { helper::run(h, "open", &[u(t)]); } } }
/// Sign out, restart or shut down, asking open programs to close first as Windows does.
unsafe fn allow() {
    let mut t = null_mut(); OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t); let mut p: TOKEN_PRIVILEGES = zeroed(); p.PrivilegeCount = 1; p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    LookupPrivilegeValueW(null(), uz("SeShutdownPrivilege").as_ptr(), &mut p.Privileges[0].Luid); AdjustTokenPrivileges(t, 0, &p, 0, null_mut(), null_mut()); CloseHandle(t);
}
unsafe fn leave(flags: u32) { if TEST { return; } allow(); ExitWindowsEx(flags, 0x8000_0000); }
/// Has Windows shut down in so many minutes, or not any more (0). Windows itself counts, so nothing of Feather has to run until then.
unsafe fn later(min: u32) {
    if !TEST { allow(); } let say = |t: &str, i: u32| { MessageBoxW(null_mut(), uz(t).as_ptr(), uz("Feather").as_ptr(), i | MB_SETFOREGROUND); };
    if min == 0 { if !TEST && AbortSystemShutdownW(null()) != 0 { say("The PC stays on. The planned shutdown is cancelled.", MB_ICONINFORMATION); } else { say("No shutdown was planned.", MB_ICONINFORMATION); } return; }
    if TEST || InitiateSystemShutdownExW(null(), null(), min * 60, 0, 0, 0x8000_0000) != 0 { say(&format!("The PC shuts down in {}.\n\nTo cancel: Start > power button > Shut down later > Cancel.", spell(min * 60)), MB_ICONINFORMATION); } else { say("Windows did not accept this. A shutdown may be planned already.", MB_ICONWARNING); }
}
pub unsafe fn power() {
    let m = CreatePopupMenu(); let deep = windows_sys::Win32::System::Power::IsPwrHibernateAllowed(); for (i, t) in [(1, "Lock"), (2, "Sleep"), (7, "Hibernate"), (3, "Sign out"), (4, ""), (5, "Restart"), (6, "Shut down")] { if i != 7 || deep { add(m, i, t); } }
    let sub = CreatePopupMenu(); for (i, t) in [(30, "In 30 minutes"), (60, "In 1 hour"), (120, "In 2 hours"), (180, "In 3 hours"), (8, ""), (9, "Cancel")] { add(sub, i, t); } AppendMenuW(m, MF_POPUP, sub as usize, uz("Shut down later").as_ptr());
    let mut p = zeroed(); GetCursorPos(&mut p); let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, p.x, p.y, sheet::window(), null()); DestroyMenu(m);
    if id > 0 { shell::me(&format!("--power {}", id)); sheet::close(); }
}
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
/// `--power <number>`: a process of its own, as the menu it was picked from ends at once. From 100 on it asks first.
pub unsafe fn power_do(id: u32) {
    let sure = |t: &str| MessageBoxW(null_mut(), uz(t).as_ptr(), uz("Feather").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND) == IDOK;
    match id {
        1 => if !TEST { LockWorkStation(); }, 2 | 7 => if !TEST { SetSuspendState(id == 7, false, false); }, 9 => later(0), 30..=180 if id < 100 || id >= 120 => later(id),
        3 => leave(EWX_LOGOFF), 5 => leave(EWX_REBOOT | EWX_RESTARTAPPS), 6 => leave(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN),
        103 => if sure("Sign out now? Your open programs are closed.") { leave(EWX_LOGOFF) }, 105 => if sure("Restart the PC now? Your open programs are closed.") { leave(EWX_REBOOT | EWX_RESTARTAPPS) }, 106 => if sure("Shut down the PC now? Your open programs are closed.") { leave(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN) },
        // Windows itself asks before it empties the bin.
        200 => if TEST { sure("bin"); } else { SHEmptyRecycleBinW(null_mut(), null(), 0); }, _ => {}
    }
}
use windows_sys::Win32::System::Shutdown::LockWorkStation;
impl St { unsafe fn menu(&mut self, a: Act) {
    let Act::App(i) = a else { return }; let id = self.apps[i].id.clone(); let onbar = crate::bar::pinned(&id);
    let m = CreatePopupMenu(); add(m, 1, "Open"); add(m, 2, "Run as administrator"); add(m, 0, ""); add(m, 4, if onbar { "Unpin from taskbar" } else { "Pin to taskbar" }); add(m, 0, ""); add(m, 5, "Uninstall or change...");
    let mut p = zeroed(); GetCursorPos(&mut p); let r = TrackPopupMenuEx(m, TPM_RETURNCMD, p.x, p.y, sheet::window(), null()); DestroyMenu(m);
    match r { 1 => self.act(a, false), 2 => self.act(a, true), 4 => crate::bar::pin(&id, !onbar), 5 => { setting(10); sheet::close(); } _ => {} }
} }
/// Collects the names in the user's own folders in the background.
fn scan(h: usize) {
    spawn(move || unsafe {
        let home = env("USERPROFILE"); let mut v: Vec<W> = vec![]; let mut todo: alloc::collections::VecDeque<W> = ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"].iter().map(|n| join(&home, &u(n))).collect();
        while let Some(d) = todo.pop_front() { if v.len() > 30_000 { break; } fs::each(&d, |n, a, _, _, tag| { if a & 6 == 0 { let p = join(&d, n); if a & fs::DIR != 0 && !fs::is_link(a, tag) && !is(n, "node_modules") && n[0] != 46 { todo.push_back(p.clone()); } v.push(p); } true }); }
        if v.is_empty() { v.push(vec![]); } let p = Box::into_raw(Box::new(v)); if PostMessageW(h as HWND, WM_FILES, 0, p as isize) == 0 { drop(Box::from_raw(p)); }
    });
}
/// `x`, `y`, `w`: the Start button on the screen.
pub unsafe fn run(x: i32, y: i32, w: i32) {
    sheet::run("FeatherStart", x, y, w, false, || {
        let mut b = [0u16; 260]; let mut n = 260; GetUserNameW(b.as_mut_ptr(), &mut n); if demo() { b = [0; 260]; b[..4].copy_from_slice(&u("Demo")); } let list = crate::ini::load("start.ini").iter().any(|k| k.0 == "list" && is(&k.1, "1"));
        let mut s = St { raw: vec![], apps: vec![], groups: vec![], files: vec![], items: vec![], f: Field::default(), sel: 0, at: None, list, busy: false, pos: 0.0, to: 0.0, me: cut(&b).to_vec() }; s.load(); s.build();
        // Pick up newly installed apps for next time (at once when there is no list yet).
        spawn(|| unsafe { if stale() { shell::me("--index"); } }); Box::new(s)
    });
}
