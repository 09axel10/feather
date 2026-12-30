//! Start menu: all apps, search and power. It runs as its own process only while it is open, so it uses no memory
//! when closed. Names and icons come from a small cache file that a short-lived `--index` process keeps up to date.
use crate::{bar::{fill, rc, smooth, text}, fs, helper::{self, add}, rt::*, shell, theme::{self, Colors}};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, Security::*, Storage::FileSystem::*, System::{Com::*, Power::SetSuspendState, Shutdown::*, Threading::*, WindowsProgramming::GetUserNameW}, UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::{Common::{ITEMIDLIST, STRRET}, *}, WindowsAndMessaging::*}};
use windows_sys::core::GUID;

const IID_FOLDER: GUID = guid(0x000214E6, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_IMAGE: GUID = guid(0xBCC18B79, 0xBA16, 0x442F, [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B]);
/// Icons are kept larger than they are drawn (24 and 32), so they stay sharp on scaled displays too.
const PX: i32 = 48;
const ICON: usize = (PX * PX * 4) as usize;
pub const APPS: &str = "shell:AppsFolder\\";

fn cache() -> W { join(&join(&env("APPDATA"), &u("Feather")), &u("apps.bin")) }

/// Icon of a shell item as a premultiplied 32-bit bitmap.
pub unsafe fn bitmap(id: *const ITEMIDLIST, px: i32) -> HBITMAP {
    let mut f: P = null_mut(); if SHCreateItemFromIDList(id, &IID_IMAGE, &mut f) < 0 { return null_mut(); }
    let mut b: HBITMAP = null_mut();
    vt::<unsafe extern "system" fn(P, SIZE, i32, *mut HBITMAP) -> i32>(f, 3)(f, SIZE { cx: px, cy: px }, 4, &mut b); release(f); b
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

/// Writes the cache: every app Windows' own Start menu knows, Store apps included.
pub unsafe fn index() {
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    let mut root: *mut ITEMIDLIST = null_mut(); if SHParseDisplayName(uz("shell:AppsFolder").as_ptr(), null_mut(), &mut root, 0, null_mut()) < 0 { return; }
    let mut sf: P = null_mut(); if SHBindToObject(null_mut(), root, null_mut(), &IID_FOLDER, &mut sf) < 0 { return; }
    let mut en: P = null_mut(); vt::<unsafe extern "system" fn(P, HWND, u32, *mut P) -> i32>(sf, 4)(sf, null_mut(), 0x60, &mut en); if en.is_null() { return; }
    let mut all: Vec<(W, W, Vec<u8>, W)> = vec![]; let dc = GetDC(null_mut());
    loop {
        let mut k: *mut ITEMIDLIST = null_mut(); if vt::<unsafe extern "system" fn(P, u32, *mut *mut ITEMIDLIST, *mut u32) -> i32>(en, 3)(en, 1, &mut k, null_mut()) != 0 { break; }
        let get = |flags: u32| { let mut r: STRRET = zeroed(); let mut b = [0u16; 512]; if vt::<unsafe extern "system" fn(P, *const ITEMIDLIST, u32, *mut STRRET) -> i32>(sf, 11)(sf, k, flags, &mut r) >= 0 { StrRetToBufW(&mut r, k, b.as_mut_ptr(), 512); } cut(&b).to_vec() };
        let (name, id) = (get(0), get(0x8001));
        if !name.is_empty() && !id.is_empty() {
            let mut px = vec![0u8; ICON]; let abs = ILCombine(root, k); let b = bitmap(abs, PX); ILFree(abs);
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
    if ok == 0 || MoveFileExW(tmp.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 { DeleteFileW(tmp.as_ptr()); }
    let w = FindWindowW(uz("FeatherStart").as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_INDEXED, 0, 0); }
}

/// `group`: the Start menu folder it is in, as an index into `St::groups`.
struct App { name: W, id: W, icon: usize, group: Option<usize> }
#[derive(Clone, PartialEq)]
enum Act { None, App(usize), File(W), Setting(usize), Run, Find, Power, Folder(usize), Me, Group(usize) }
struct Row { r: RECT, a: Act, head: W }
/// `groups`: folders by name, and whether they are open.
struct St { h: HWND, edit: HWND, dpi: i32, font: HFONT, bold: HFONT, glyph: HFONT, small: HFONT, dark: bool, raw: Vec<u8>, apps: Vec<App>, groups: Vec<(W, bool)>, files: Vec<W>, rows: Vec<Row>, foot: Vec<(RECT, Act)>, q: W, sel: usize, hover: Act, scroll: i32, height: i32, busy: bool, track: bool }
static mut ST: *mut St = null_mut();
fn st() -> &'static mut St { unsafe { &mut *ST } }
fn colors() -> &'static Colors { if st().dark { &theme::DARK } else { &theme::LIGHT } }
fn px(v: i32) -> i32 { v * st().dpi / 96 }
const WM_INDEXED: u32 = WM_APP + 1;
const WM_FILES: u32 = WM_APP + 2;

/// Name, Settings page, classic control panel used while Explorer is not running (Settings needs it).
const SETTINGS: [(&str, &str, &str); 26] = [
    ("Settings", "ms-settings:", "control.exe"), ("Display and resolution", "ms-settings:display", "desk.cpl"), ("Sound", "ms-settings:sound", "mmsys.cpl"), ("Network and internet", "ms-settings:network-status", "ncpa.cpl"),
    ("Wi-Fi", "ms-settings:network-wifi", "ncpa.cpl"), ("Bluetooth and devices", "ms-settings:bluetooth", "devicepairingwizard.exe"), ("Printers", "ms-settings:printers", "control.exe|printers"), ("Mouse", "ms-settings:mousetouchpad", "main.cpl"),
    ("Keyboard", "ms-settings:keyboard", "control.exe|keyboard"), ("Personalization, wallpaper", "ms-settings:personalization-background", "desk.cpl"), ("Installed apps, uninstall", "ms-settings:appsfeatures", "appwiz.cpl"), ("Default apps", "ms-settings:defaultapps", "control.exe|/name Microsoft.DefaultPrograms"),
    ("Startup apps", "ms-settings:startupapps", "taskmgr.exe|/0 /startup"), ("Power and sleep", "ms-settings:powersleep", "powercfg.cpl"), ("Storage", "ms-settings:storagesense", "cleanmgr.exe"), ("Windows Update", "ms-settings:windowsupdate", "ms-settings:windowsupdate"),
    ("Date and time", "ms-settings:dateandtime", "timedate.cpl"), ("Language and region", "ms-settings:regionlanguage", "intl.cpl"), ("Accounts, sign-in", "ms-settings:yourinfo", "netplwiz.exe"), ("Accessibility", "ms-settings:easeofaccess", "control.exe|/name Microsoft.EaseOfAccessCenter"),
    ("About this PC, system", "ms-settings:about", "sysdm.cpl"), ("Device Manager", "devmgmt.msc", "devmgmt.msc"), ("Task Manager", "taskmgr.exe", "taskmgr.exe"), ("Control Panel", "control.exe", "control.exe"), ("Firewall", "firewall.cpl", "firewall.cpl"), ("Disk Management", "diskmgmt.msc", "diskmgmt.msc"),
];
const FOLDERS: [(&str, u16); 4] = [("Documents", 0xE8A5), ("Downloads", 0xE896), ("Pictures", 0xE8B9), ("", 0xE713)];

/// False if nothing changed.
unsafe fn load() -> bool {
    let s = st(); let b = fs::read(&cache(), 64 << 20).unwrap_or_default(); let mut v = vec![]; if !b.starts_with(b"FAP3") || b == s.raw { return false; } let mut groups: Vec<(W, bool)> = vec![];
    let mut i = 4; let word = |i: &mut usize| -> Option<W> { let n = u16::from_le_bytes([*b.get(*i)?, *b.get(*i + 1)?]) as usize; let t = b.get(*i + 2..*i + 2 + n * 2)?; *i += 2 + n * 2; Some(t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()) };
    while let (Some(name), Some(id), Some(f)) = (word(&mut i), word(&mut i), word(&mut i)) { if i + ICON > b.len() { break; }
        let group = if f.is_empty() { None } else { Some(groups.iter().position(|g| g.0 == f).unwrap_or_else(|| { let open = s.groups.iter().any(|g| g.0 == f && g.1); groups.push((f, open)); groups.len() - 1 })) };
        v.push(App { name, id, icon: i, group }); i += ICON; }
    s.apps = v; s.raw = b; s.groups = groups; true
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

unsafe fn build() {
    let s = st(); let w = { let mut c: RECT = zeroed(); GetClientRect(s.h, &mut c); c.right }; let mut v: Vec<Row> = vec![]; let mut y = 0; let q = low(&s.q); let q: W = { let a = q.iter().position(|&c| c != 32).unwrap_or(q.len()); let b = q.iter().rposition(|&c| c != 32).map_or(a, |i| i + 1); q[a..b.max(a)].to_vec() };
    let head = |v: &mut Vec<Row>, y: &mut i32, t: &str| { v.push(Row { r: rc(px(20), *y, w - px(20), *y + px(32)), a: Act::None, head: u(t) }); *y += px(32); };
    let row = |v: &mut Vec<Row>, y: &mut i32, a: Act| { v.push(Row { r: rc(px(12), *y, w - px(12), *y + px(40)), a, head: vec![] }); *y += px(40); };
    if q.is_empty() {
        if s.apps.is_empty() { head(&mut v, &mut y, "Finding your apps..."); } let mut last = 0;
        let mut top: Vec<(&W, Act)> = s.apps.iter().enumerate().filter(|a| a.1.group.is_none()).map(|(i, a)| (&a.name, Act::App(i))).chain(s.groups.iter().enumerate().map(|(i, g)| (&g.0, Act::Group(i)))).collect(); top.sort_by(|a, b| fs::natcmp(a.0, b.0));
        for (name, a) in top {
            let c = name.first().map_or(35, |&c| if (48..58).contains(&c) || !is_word(c) { 35 } else { lower(c) }); if c != last { last = c; let t = String::from_utf16_lossy(&[c]).to_uppercase(); head(&mut v, &mut y, &t); }
            let g = if let Act::Group(g) = a { Some(g) } else { None }; row(&mut v, &mut y, a);
            if let Some(g) = g { if s.groups[g].1 { for i in 0..s.apps.len() { if s.apps[i].group == Some(g) { row(&mut v, &mut y, Act::App(i)); if let Some(r) = v.last_mut() { r.r.left += px(28); } } } } }
        }
    } else {
        let mut hits: Vec<(i64, Act)> = vec![];
        for (i, a) in s.apps.iter().enumerate() { let mut n = score(&q, &a.name); if n > 0 { if a.name.len() > 9 && is(&a.name[..9], "uninstall") { n -= 90; } hits.push((n, Act::App(i))); } }
        for (i, a) in SETTINGS.iter().enumerate() { let n = score(&q, &u(a.0)); if n >= 200 { hits.push((n - 60, Act::Setting(i))); } }
        hits.sort_by_key(|x| -x.0); hits.truncate(12); let mut files: Vec<(i64, &W)> = s.files.iter().filter_map(|f| { let n = score(&q, base(f)); if n > 0 { Some((n * 1000 - f.len() as i64, f)) } else { None } }).collect(); files.sort_by_key(|x| -x.0);
        if !hits.is_empty() { head(&mut v, &mut y, "Best match"); for (_, a) in hits { row(&mut v, &mut y, a); } }
        if !files.is_empty() { head(&mut v, &mut y, "Files"); for (_, f) in files.into_iter().take(8) { row(&mut v, &mut y, Act::File(f.clone())); } }
        head(&mut v, &mut y, "More"); row(&mut v, &mut y, Act::Find); row(&mut v, &mut y, Act::Run);
    }
    s.height = y + px(8); s.rows = v; s.sel = s.rows.iter().position(|r| r.a != Act::None).unwrap_or(0); s.scroll = 0; InvalidateRect(s.h, null(), 0);
}
/// Opens or closes a folder and keeps it, and as much of its content as fits, in sight.
unsafe fn toggle(g: usize) {
    let s = st(); let old = s.scroll; s.groups[g].1 = !s.groups[g].1; build(); s.scroll = old; scroll(0);
    if let Some(i) = s.rows.iter().position(|r| r.a == Act::Group(g)) { s.sel = i; let n = if s.groups[g].1 { s.apps.iter().filter(|a| a.group == Some(g)).count() } else { 0 }; let v = view(); let (t, b) = (s.rows[i].r.top, s.rows[i + n].r.bottom + px(4)); let more = b - s.scroll - (v.bottom - v.top); if more > 0 { scroll(more.min(t - px(4) - s.scroll)); } }
    InvalidateRect(s.h, null(), 0);
}
unsafe fn view() -> RECT { let mut c: RECT = zeroed(); GetClientRect(st().h, &mut c); rc(0, px(64), c.right, c.bottom - px(52)) }
unsafe fn scroll(by: i32) { let s = st(); let v = view(); let n = (s.scroll + by).clamp(0, (s.height - (v.bottom - v.top)).max(0)); if n != s.scroll { s.scroll = n; InvalidateRect(s.h, null(), 0); } }
unsafe fn label(a: &Act) -> (W, W) {
    let s = st(); let q = String::from_utf16_lossy(&s.q);
    match a { Act::App(i) => (s.apps[*i].name.clone(), s.apps[*i].group.filter(|_| !s.q.is_empty()).map_or(vec![], |g| s.groups[g].0.clone())), Act::Group(g) => (s.groups[*g].0.clone(), vec![]), Act::File(f) => (base(f).to_vec(), parent(f)), Act::Setting(i) => (u(SETTINGS[*i].0), u("Settings")), Act::Find => (u(&format!("Search all your files for \"{}\"", q)), vec![]), Act::Run => (u(&format!("Run \"{}\"", q)), vec![]), _ => (vec![], vec![]) }
}
unsafe fn pic(dc: HDC, mem: HDC, at: usize, x: i32, y: i32, z: i32, bg: u32) {
    let s = st(); let i = info(PX); let mut bits = null_mut(); let b = CreateDIBSection(null_mut(), &i, DIB_RGB_COLORS, &mut bits, null_mut(), 0); if b.is_null() { return; }
    memcpy(bits as _, s.raw[at..].as_ptr(), ICON); let o = SelectObject(mem, b as _); smooth(dc, x, y, z, PX, bg, |m| { AlphaBlend(m, 0, 0, PX, PX, mem, 0, 0, PX, PX, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 }); }); SelectObject(mem, o); DeleteObject(b as _);
}
pub unsafe fn round(dc: HDC, r: &RECT, c: u32, d: i32) { SetDCBrushColor(dc, c); SetDCPenColor(dc, c); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d); }
unsafe fn paint(dc: HDC) {
    let s = st(); let k = colors(); let mut c: RECT = zeroed(); GetClientRect(s.h, &mut c); fill(dc, c, k.panel); let v = view(); let mid = DT_SINGLELINE | DT_VCENTER;
    round(dc, &rc(px(16), px(16), c.right - px(16), px(52)), k.field, px(8)); text(dc, s.glyph, &[0xE721], rc(px(16), px(16), px(52), px(52)), k.dim, mid | DT_CENTER);
    IntersectClipRect(dc, 0, v.top, c.right, v.bottom); let mem = CreateCompatibleDC(dc);
    for (n, w) in s.rows.iter().enumerate() {
        let r = rc(w.r.left, w.r.top + v.top - s.scroll, w.r.right, w.r.bottom + v.top - s.scroll); if r.bottom < v.top || r.top > v.bottom { continue; }
        if w.a == Act::None { text(dc, s.bold, &w.head, r, k.dim, mid); continue; }
        let bg = if n == s.sel { k.sel } else if w.a == s.hover { k.hot } else { k.panel };
        if n == s.sel || w.a == s.hover { round(dc, &r, if n == s.sel { k.sel } else { k.hot }, px(8)); }
        let (t, sub) = label(&w.a);
        match w.a { Act::App(i) => pic(dc, mem, s.apps[i].icon, r.left + px(10), r.top + px(8), px(24), bg),
            Act::Group(g) => { text(dc, s.glyph, &[0xE8D5], rc(r.left + px(10), r.top, r.left + px(34), r.bottom), 0x4dc4ff, mid | DT_CENTER); text(dc, s.small, &[if s.groups[g].1 { 0xE70D } else { 0xE76C }], rc(r.right - px(36), r.top, r.right - px(8), r.bottom), k.dim, mid | DT_CENTER); }
            _ => text(dc, s.glyph, &[match w.a { Act::File(_) => 0xE8A5, Act::Setting(_) => 0xE713, Act::Find => 0xE721, _ => 0xE768 }], rc(r.left + px(10), r.top, r.left + px(34), r.bottom), k.dim, mid | DT_CENTER) }
        let split = if sub.is_empty() { r.right - px(10) } else { r.left + (r.right - r.left) * 6 / 10 }; text(dc, s.font, &t, rc(r.left + px(46), r.top, split, r.bottom), k.text, mid); text(dc, s.font, &sub, rc(split + px(8), r.top, r.right - px(10), r.bottom), k.dim, mid | DT_RIGHT);
    }
    let all = (v.bottom - v.top).max(1); if s.height > all { let g = (all * all / s.height).max(px(24)); let y = v.top + (all - g) * s.scroll / (s.height - all).max(1); round(dc, &rc(c.right - px(7), y, c.right - px(3), y + g), k.dim, px(4)); }
    DeleteDC(mem); SelectClipRgn(dc, null_mut()); fill(dc, rc(0, v.bottom, c.right, v.bottom + 1), k.line);
    for (r, a) in &s.foot { if *a == s.hover { round(dc, r, k.hot, px(8)); } match a { Act::Me => { let mut b = [0u16; 260]; let mut n = 260; GetUserNameW(b.as_mut_ptr(), &mut n); text(dc, s.glyph, &[0xE77B], rc(r.left, r.top, r.left + px(36), r.bottom), k.text, mid | DT_CENTER); text(dc, s.font, cut(&b), rc(r.left + px(38), r.top, r.right, r.bottom), k.text, mid); } Act::Power => text(dc, s.glyph, &[0xE7E8], *r, k.text, mid | DT_CENTER), Act::Folder(i) => text(dc, s.glyph, &[FOLDERS[*i].1], *r, k.text, mid | DT_CENTER), _ => {} } }
}
unsafe fn open(p: W) { helper::run(st().h, "open", &[p]); }
unsafe fn setting(i: usize) { let (_, page, old) = SETTINGS[i]; let t = if shell::active() { old } else { page }; match t.split_once('|') { Some((e, a)) => { helper::run(st().h, "exec", &[u(e), u(a)]); } None => open(u(t)) } }
unsafe fn act(a: Act, admin: bool) {
    let s = st(); let h = s.h;
    match a {
        Act::App(i) => { let id = s.apps[i].id.clone(); if is(&id, "microsoft.windows.explorer") { shell::me(""); } else { helper::run(h, if admin { "admin" } else { "open" }, &[cat(&[&u(APPS), &id])]); } }
        Act::File(f) => open(f), Act::Setting(i) => setting(i),
        Act::Run => { helper::run(h, "exec", &[s.q.clone(), vec![]]); }
        Act::Find => { let mut l = cat(&[&[34], &exe(), &u("\" --find \""), &s.q.iter().copied().filter(|&c| c != 34).collect::<W>(), &[34, 0]]); shell::launch(&mut l); }
        Act::Folder(3) => setting(0), Act::Folder(i) => open(join(&env("USERPROFILE"), &u(FOLDERS[i].0))),
        Act::Me => open(env("USERPROFILE")),
        Act::Power => { power(); return; }
        Act::Group(g) => { toggle(g); return; }
        Act::None => return,
    }
    DestroyWindow(h);
}
/// Sign out, restart or shut down, asking open programs to close first as Windows does.
unsafe fn leave(flags: u32) {
    let mut t = null_mut(); OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t); let mut p: TOKEN_PRIVILEGES = zeroed(); p.PrivilegeCount = 1; p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    LookupPrivilegeValueW(null(), uz("SeShutdownPrivilege").as_ptr(), &mut p.Privileges[0].Luid); AdjustTokenPrivileges(t, 0, &p, 0, null_mut(), null_mut()); CloseHandle(t); ExitWindowsEx(flags, 0x8000_0000);
}
unsafe fn power() {
    let m = CreatePopupMenu(); for (i, t) in ["Lock", "Sleep", "Sign out", "", "Restart", "Shut down"].iter().enumerate() { add(m, i as u32 + 1, t); }
    let mut p = zeroed(); GetCursorPos(&mut p); let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, p.x, p.y, st().h, null()); DestroyMenu(m);
    if id > 0 { ShowWindow(st().h, SW_HIDE); } match id { 1 => { LockWorkStation(); } 2 => { SetSuspendState(false, false, false); } 3 => leave(EWX_LOGOFF), 5 => leave(EWX_REBOOT | EWX_RESTARTAPPS), 6 => leave(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN), _ => return } DestroyWindow(st().h);
}
use windows_sys::Win32::System::Shutdown::LockWorkStation;
unsafe fn menu(a: Act) {
    let s = st(); let Act::App(i) = a else { return }; let id = s.apps[i].id.clone(); let onbar = crate::bar::pinned(&id);
    let m = CreatePopupMenu(); add(m, 1, "Open"); add(m, 2, "Run as administrator"); add(m, 0, ""); add(m, 4, if onbar { "Unpin from taskbar" } else { "Pin to taskbar" }); add(m, 0, ""); add(m, 5, "Uninstall or change...");
    let mut p = zeroed(); GetCursorPos(&mut p); let r = TrackPopupMenuEx(m, TPM_RETURNCMD, p.x, p.y, s.h, null()); DestroyMenu(m);
    match r { 1 => act(a, false), 2 => act(a, true), 4 => crate::bar::pin(&id, !onbar), 5 => { setting(10); DestroyWindow(s.h); } _ => {} }
}
unsafe fn step(by: i32) {
    let s = st(); let mut j = s.sel as i32; let mut i = j; loop { j += by; if j < 0 || j >= s.rows.len() as i32 { break; } if s.rows[j as usize].a != Act::None { i = j; break; } }
    s.sel = i as usize; let v = view(); if let Some(r) = s.rows.get(s.sel) { let (t, b) = (r.r.top - s.scroll, r.r.bottom - s.scroll); if t < 0 { scroll(t - px(36)); } else if b > v.bottom - v.top { scroll(b - (v.bottom - v.top) + px(4)); } } InvalidateRect(s.h, null(), 0);
}
fn hit(x: i32, y: i32) -> (Act, usize) { let s = st(); let v = unsafe { view() }; let inr = |r: &RECT, x: i32, y: i32| x >= r.left && x < r.right && y >= r.top && y < r.bottom; for (r, a) in &s.foot { if inr(r, x, y) { return (a.clone(), usize::MAX); } } if y < v.top || y >= v.bottom { return (Act::None, usize::MAX); } s.rows.iter().enumerate().find(|(_, r)| inr(&r.r, x, y - v.top + s.scroll)).map_or((Act::None, usize::MAX), |(i, r)| (r.a.clone(), i)) }

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if ST.is_null() || st().h.is_null() { return DefWindowProcW(h, m, w, l); } let s = st(); let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    match m {
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let mem = CreateCompatibleDC(dc); let bm = CreateCompatibleBitmap(dc, c.right, c.bottom); let o = SelectObject(mem, bm as _); paint(mem); BitBlt(dc, 0, 0, c.right, c.bottom, mem, 0, 0, SRCCOPY); SelectObject(mem, o); DeleteObject(bm as _); DeleteDC(mem); EndPaint(h, &ps); }
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => { let k = colors(); SetTextColor(w as _, k.text); SetBkColor(w as _, k.field); SetDCBrushColor(w as _, k.field); return GetStockObject(DC_BRUSH) as _; }
        WM_COMMAND if w >> 16 == EN_CHANGE as usize => { let mut b = [0u16; 260]; let n = GetWindowTextW(s.edit, b.as_mut_ptr(), 260); s.q = b[..n as usize].to_vec(); if !s.busy && !s.q.is_empty() && s.files.is_empty() { s.busy = true; scan(h as usize); } build(); }
        WM_MOUSEMOVE => { let (a, _) = hit(x, y); if a != s.hover { s.hover = a; InvalidateRect(h, null(), 0); } if !s.track { s.track = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } }
        windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => { s.track = false; s.hover = Act::None; InvalidateRect(h, null(), 0); }
        WM_MOUSEWHEEL => scroll(-((w >> 16) as i16 as i32) * px(120) / 120),
        WM_LBUTTONUP => { let (a, _) = hit(x, y); act(a, false); }
        WM_RBUTTONUP => { let (a, i) = hit(x, y); if i != usize::MAX { s.sel = i; InvalidateRect(h, null(), 0); } menu(a); }
        WM_ACTIVATE => if w & 0xffff == 0 { PostMessageW(h, WM_CLOSE, 0, 0); } else { SetFocus(s.edit); },
        WM_INDEXED => if load() { s.hover = Act::None; build(); },
        WM_FILES => { s.files = *Box::from_raw(l as *mut Vec<W>); s.busy = false; if !s.q.is_empty() { build(); } }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
/// Collects the names in the user's own folders in the background.
fn scan(h: usize) {
    spawn(move || unsafe {
        let home = env("USERPROFILE"); let mut v: Vec<W> = vec![]; let mut todo: alloc::collections::VecDeque<W> = ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"].iter().map(|n| join(&home, &u(n))).collect();
        while let Some(d) = todo.pop_front() { if v.len() > 30_000 { break; } fs::each(&d, |n, a, _, _, tag| { if a & 6 == 0 { let p = join(&d, n); if a & fs::DIR != 0 && !fs::is_link(a, tag) && !is(n, "node_modules") && n[0] != 46 { todo.push_back(p.clone()); } v.push(p); } true }); }
        if v.is_empty() { v.push(vec![]); } let p = Box::into_raw(Box::new(v)); if PostMessageW(h as HWND, WM_FILES, 0, p as isize) == 0 { drop(Box::from_raw(p)); }
    });
}
/// `x`, `y`: bottom left corner of the menu on the screen.
pub unsafe fn run(x: i32, y: i32) {
    let c = uz("FeatherStart"); let old = FindWindowW(c.as_ptr(), null()); if !old.is_null() { PostMessageW(old, WM_CLOSE, 0, 0); return; }
    let mon = MonitorFromPoint(POINT { x: x + 1, y: y - 1 }, MONITOR_DEFAULTTONEAREST); let (mut dx, mut dy) = (96, 96); GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); let dpi = dx as i32; let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(mon, &mut mi);
    let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc); let dark = theme::system_dark(); if dark { theme::dark_menus(); }
    let mk = |n: i32, w: i32, f: &str| CreateFontW(-n * dpi / 96, 0, 0, 0, w, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(f).as_ptr());
    ST = Box::into_raw(Box::new(St { h: null_mut(), edit: null_mut(), dpi, font: mk(13, 400, "Segoe UI"), bold: mk(12, 600, "Segoe UI"), glyph: mk(16, 400, crate::bar::glyphs()), small: mk(10, 400, crate::bar::glyphs()), dark, raw: vec![], apps: vec![], groups: vec![], files: vec![], rows: vec![], foot: vec![], q: vec![], sel: 0, hover: Act::None, scroll: 0, height: 0, busy: false, track: false }));
    let (w, g) = (px(440).min(mi.rcWork.right - mi.rcWork.left), px(660).min(y - mi.rcMonitor.top - px(12)));
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, c.as_ptr(), c.as_ptr(), WS_POPUP | WS_CLIPCHILDREN, x + px(8), y - g - px(8), w, g, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return; }
    let s = st(); s.h = h; let v = 2i32; DwmSetWindowAttribute(h, 33, &v as *const _ as _, 4);
    s.edit = CreateWindowExW(0, uz("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, px(54), px(24), w - px(84), px(20), h, null_mut(), null_mut(), null()); SendMessageW(s.edit, WM_SETFONT, s.font as usize, 0); SendMessageW(s.edit, 0x1501, 1, uz("Search apps, settings and files").as_ptr() as isize);
    let (t, b) = (g - px(46), g - px(6)); s.foot = vec![(rc(px(12), t, px(200), b), Act::Me), (rc(w - px(56), t, w - px(12), b), Act::Power)]; for i in 0..4 { let l = w - px(56) - (4 - i) * px(46); s.foot.push((rc(l, t, l + px(42), b), Act::Folder(i as usize))); }
    load(); build(); ShowWindow(h, SW_SHOW); SetForegroundWindow(h); SetFocus(s.edit);
    // Pick up newly installed apps for next time (at once when there is no list yet).
    let mut l = cat(&[&[34], &exe(), &u("\" --index"), &[0]]); shell::launch(&mut l);
    let mut m: MSG = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if m.message == WM_KEYDOWN { let k = m.wParam as u16; match k { VK_ESCAPE => { DestroyWindow(h); continue; } VK_RETURN => { let a = s.rows.get(s.sel).map_or(Act::None, |r| r.a.clone()); act(a, GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_SHIFT as i32) < 0); continue; } VK_DOWN => { step(1); continue; } VK_UP => { step(-1); continue; } // Right opens a folder; left closes it, also from inside.
            VK_RIGHT | VK_LEFT if s.q.is_empty() => { let g = match s.rows.get(s.sel).map(|r| r.a.clone()) { Some(Act::Group(g)) => Some(g), Some(Act::App(i)) if k == VK_LEFT => s.apps[i].group, _ => None }; if let Some(g) = g { if s.groups[g].1 == (k == VK_LEFT) { toggle(g); } } continue; }
            VK_NEXT => { scroll(px(400)); continue; } VK_PRIOR => { scroll(-px(400)); continue; } _ => {} } }
        TranslateMessage(&m); DispatchMessageW(&m);
    }
}
