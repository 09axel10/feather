//! What starts with Windows, with a switch for each: the Run keys, the two Startup folders and apps from the Store. Nothing is deleted;
//! the switches are the same marks Windows' own Task Manager sets, so both always agree.
use crate::{fs, glass::{pal, rc}, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}, shell};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Environment::*, LibraryLoader::*, Registry::*, SystemInformation::*}, UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN32: &str = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const MARK: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\";
const STORE: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData";
/// Where an entry comes from. Those for every user can only be changed by an administrator.
#[derive(Clone, Copy, PartialEq)] enum Src { Mine, All, All32, Folder, AllFolder, Store }
use Src::*;
impl Src {
    fn mark(self) -> String { format!("{}{}", MARK, match self { Mine | All => "Run", All32 => "Run32", _ => "StartupFolder" }) }
    fn root(self) -> HKEY { if self.shared() { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER } }
    fn shared(self) -> bool { matches!(self, All | All32 | AllFolder) }
}
/// `key`: the name its mark has; for Store apps the whole registry key.
struct Item { from: Src, key: W, name: W, more: W, file: W, on: bool }
unsafe fn open(root: HKEY, path: &[u16]) -> HKEY { let mut k = null_mut(); if RegOpenKeyExW(root, z(path).as_ptr(), 0, KEY_READ, &mut k) == 0 { k } else { null_mut() } }
unsafe fn values(root: HKEY, path: &str) -> Vec<(W, W)> {
    let k = open(root, &u(path)); let mut v = vec![]; if k.is_null() { return v; }
    for i in 0.. { let mut n = vec![0u16; 1024]; let mut d = vec![0u16; 4096]; let (mut a, mut b, mut t) = (1024, 8190, 0); let e = RegEnumValueW(k, i, n.as_mut_ptr(), &mut a, null(), &mut t, d.as_mut_ptr() as _, &mut b); if e == ERROR_MORE_DATA { continue; } if e != 0 { break; }
        if t == REG_EXPAND_SZ { let mut x = vec![0u16; 4096]; if ExpandEnvironmentStringsW(d.as_ptr(), x.as_mut_ptr(), 4096) > 0 { d = x; } } if t == REG_SZ || t == REG_EXPAND_SZ { v.push((n[..a as usize].to_vec(), cut(&d).to_vec())); } } RegCloseKey(k); v
}
unsafe fn keys(root: HKEY, path: &[u16]) -> Vec<W> { let k = open(root, path); let mut v = vec![]; if k.is_null() { return v; } for i in 0.. { let mut n = [0u16; 256]; let mut a = 256; if RegEnumKeyExW(k, i, n.as_mut_ptr(), &mut a, null(), null_mut(), null_mut(), null_mut()) != 0 { break; } v.push(n[..a as usize].to_vec()); } RegCloseKey(k); v }
/// Switched off is an odd first byte; no mark means on.
unsafe fn allowed(f: Src, key: &[u16]) -> bool { let mut b = [0u8; 64]; let mut n = 64; RegGetValueW(f.root(), uz(&f.mark()).as_ptr(), z(key).as_ptr(), RRF_RT_REG_BINARY, null_mut(), b.as_mut_ptr() as _, &mut n) != 0 || n == 0 || b[0] & 1 == 0 }
pub fn mine(name: &str) -> bool { unsafe { allowed(Mine, &u(name)) } }
pub fn allow(name: &str) { unsafe { if !allowed(Mine, &u(name)) { mark(Mine, &u(name), true); } } }
unsafe fn mark(f: Src, key: &[u16], on: bool) -> bool {
    if f == Store { let v: u32 = if on { 2 } else { 1 }; return RegSetKeyValueW(HKEY_CURRENT_USER, z(key).as_ptr(), uz("State").as_ptr(), REG_DWORD, &v as *const _ as _, 4) == 0; }
    // The tests must not change anything for the whole computer.
    if f.shared() && cfg!(feature = "hidden-desktop-tests") { return false; }
    let mut b = [0u8; 12]; if on { b[0] = 2; } else { b[0] = 3; let mut t: FILETIME = zeroed(); GetSystemTimeAsFileTime(&mut t); b[4..8].copy_from_slice(&t.dwLowDateTime.to_le_bytes()); b[8..].copy_from_slice(&t.dwHighDateTime.to_le_bytes()); }
    RegSetKeyValueW(f.root(), uz(&f.mark()).as_ptr(), z(key).as_ptr(), REG_BINARY, b.as_ptr() as _, 12) == 0
}
/// The program in a command line.
pub fn program(c: &[u16]) -> W {
    if c.first() == Some(&34) { return c[1..].iter().copied().take_while(|&x| x != 34).collect(); } let l = low(c); let e = u(".exe");
    match (0..l.len().saturating_sub(3)).find(|&i| l[i..i + 4] == e[..] && l.get(i + 4).is_none_or(|&x| x == 32)) { Some(i) => c[..i + 4].to_vec(), None => c.iter().copied().take_while(|&x| x != 32).collect() }
}
/// What a program calls itself and who made it. The library is loaded only here, so that the small processes stay small.
unsafe fn about(file: &[u16]) -> (W, W) {
    let m = LoadLibraryExW(uz("version.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); macro_rules! f { ($n:literal, $t:ty) => { match GetProcAddress(m, concat!($n, "\0").as_ptr()) { Some(p) => core::mem::transmute::<_, $t>(p), None => return (vec![], vec![]) } }; }
    let size = f!("GetFileVersionInfoSizeW", unsafe extern "system" fn(*const u16, *mut u32) -> u32); let info = f!("GetFileVersionInfoW", unsafe extern "system" fn(*const u16, u32, u32, *mut c_void) -> i32); let ask = f!("VerQueryValueW", unsafe extern "system" fn(*const c_void, *const u16, *mut P, *mut u32) -> i32);
    let p = z(file); let n = size(p.as_ptr(), null_mut()); if n == 0 { return (vec![], vec![]); } let mut b = vec![0u8; n as usize]; if info(p.as_ptr(), 0, n, b.as_mut_ptr() as _) == 0 { return (vec![], vec![]); }
    let get = |w: &str| -> Option<(P, u32)> { let (mut q, mut l): (P, u32) = (null_mut(), 0); if ask(b.as_ptr() as _, uz(w).as_ptr(), &mut q, &mut l) != 0 && l > 0 && !q.is_null() { Some((q, l)) } else { None } };
    let Some((t, n)) = get("\\VarFileInfo\\Translation") else { return (vec![], vec![]) }; if n < 4 { return (vec![], vec![]); } let t = core::slice::from_raw_parts(t as *const u16, 2); let word = |w: &str| get(&format!("\\StringFileInfo\\{:04x}{:04x}\\{}", t[0], t[1], w)).map_or(vec![], |(q, l)| cut(core::slice::from_raw_parts(q as *const u16, l as usize)).to_vec()); (word("FileDescription"), word("CompanyName"))
}
unsafe fn list() -> Vec<Item> {
    let mut v: Vec<Item> = vec![];
    for (f, path) in [(Mine, RUN), (All, RUN), (All32, RUN32)] { for (n, c) in values(f.root(), path) { if n.is_empty() { continue; } let file = program(&c); let (d, who) = about(&file); let name = if d.is_empty() { n.clone() } else { d }; let more = if GetFileAttributesW(z(&file).as_ptr()) == INVALID_FILE_ATTRIBUTES && file.contains(&92) { u("The program is gone") } else if who.is_empty() { c } else { who }; v.push(Item { from: f, on: allowed(f, &n), key: n, name, more, file }); } }
    for (f, root) in [(Folder, "APPDATA"), (AllFolder, "ProgramData")] { let d = join(&env(root), &u("Microsoft\\Windows\\Start Menu\\Programs\\Startup")); fs::each(&d, |n, attr, _, _, _| { if attr & fs::DIR == 0 && !is(n, "desktop.ini") { let name = n[..n.len() - if ext(n).is_empty() { 0 } else { ext(n).len() + 1 }].to_vec(); v.push(Item { from: f, on: allowed(f, n), name, more: u("In the Startup folder"), file: join(&d, n), key: n.to_vec() }); } true }); }
    for app in keys(HKEY_CURRENT_USER, &u(STORE)) { let a = join(&u(STORE), &app); for t in keys(HKEY_CURRENT_USER, &a) { let k = join(&a, &t); let (mut s, mut n) = (0u32, 4); if RegGetValueW(HKEY_CURRENT_USER, z(&k).as_ptr(), uz("State").as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut s as *mut _ as _, &mut n) != 0 || s > 2 { continue; }
        // "Maker.TheApp_x1y2z3" without the maker and the code at the end.
        let n: W = app.iter().copied().take_while(|&c| c != 95).collect(); let n = n.iter().rposition(|&c| c == 46).map_or(n.clone(), |i| n[i + 1..].to_vec()); v.push(Item { from: Store, on: s == 2, name: n, more: u("App from the Store"), file: vec![], key: k }); } }
    v.sort_by(|a, b| b.on.cmp(&a.on).then_with(|| fs::natcmp(&a.name, &b.name))); v
}
struct Boot { all: Vec<Item>, show: Vec<usize>, f: Field, sel: usize, pos: f32, to: f32, note: W, tries: u8 }
const H: i32 = 54;
const VIEW: i32 = H * 7;
impl Boot {
    fn find(&mut self) { let q = low(&self.f.text); self.show = (0..self.all.len()).filter(|&i| q.is_empty() || [&self.all[i].name, &self.all[i].more].iter().any(|t| low(t).windows(q.len()).any(|w| w == q))).collect(); self.sel = self.sel.min(self.show.len().saturating_sub(1)); self.to = self.to.min(self.max()); sheet::moving(); sheet::again(); }
    fn max(&self) -> f32 { (self.show.len() as i32 * H - VIEW).max(0) as f32 }
    unsafe fn turn(&mut self) {
        let Some(&i) = self.show.get(self.sel) else { return }; let a = &mut self.all[i]; let on = !a.on; self.note = vec![];
        if !a.from.shared() { if mark(a.from, &a.key, on) { a.on = on; } else { self.note = u("Windows does not allow that"); } return; }
        if cfg!(feature = "hidden-desktop-tests") || a.key.contains(&34) { self.note = u("This one is set for everyone on this PC"); return; }
        // Set for every user: Windows asks for an administrator, and a second copy of Feather changes this one mark.
        let l = z(&cat(&[&u(&format!("--boot-set {} {} \"", a.from as u8, on as u8)), &a.key, &[34]])); if ShellExecuteW(sheet::window(), uz("runas").as_ptr(), z(&exe()).as_ptr(), l.as_ptr(), null(), SW_HIDE) as isize > 32 { self.tries = 6; sheet::timer(2, 400); } else { self.note = u("Only an administrator can change this one"); }
    }
}
impl View for Boot {
    fn size(&mut self) -> (i32, i32) { (600, 512) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded; g.text((17, 600), &u("Starts with Windows"), &g.r(24, 14, 230, 50), k.text); g.field(&self.f, "Search", 0xE721, &g.r(236, 14, 530, 50)); g.button(13, 0xE711, &g.r(546, 14, 582, 50), 1); let v = g.r(14, 62, 584, 62 + VIEW); let off = p(self.pos as i32); g.clip(Some(v));
        for (n, &i) in self.show.iter().enumerate() { let a = &self.all[i]; let mut r = g.r(14, 62 + n as i32 * H, 578, 62 + n as i32 * H + H - 4); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } g.row(&r, 12, 1000 + n as u32, n == self.sel); if n == self.sel { unsafe { g.c.ring(&r, p(12), p(2) as f32, k.accent, 256); } }
            let end = r.right - p(if a.from.shared() { 92 } else { 66 }); g.text(BOLD, &a.name, &rc(r.left + p(16), r.top + p(5), end, r.top + p(27)), if a.on { k.text } else { k.dim }); g.text(SMALL, &a.more, &rc(r.left + p(16), r.top + p(25), end, r.bottom - p(3)), k.dim); if a.from.shared() { g.sym(14, 0xE7EF, &rc(r.right - p(88), r.top, r.right - p(64), r.bottom), k.dim); }
            let m = (r.top + r.bottom) / 2; let s = rc(r.right - p(56), m - p(11), r.right - p(14), m + p(11)); g.fill(&s, 11, if a.on { k.accent } else { k.ink }, if a.on { 256 } else { k.hot }); let x = if a.on { s.right - p(19) } else { s.left + p(3) }; g.fill(&rc(x, m - p(8), x + p(16), m + p(8)), 8, if a.on { k.on } else { k.dim }, 256); }
        g.clip(None); g.thumb(&g.r(14, 62, 590, 62 + VIEW), p(self.show.len() as i32 * H), off); if self.show.is_empty() { g.mid(BODY, &u("Nothing here"), &g.r(40, 220, 560, 260), k.dim); }
        let t = if self.note.is_empty() { u(&format!("{} of {} start with Windows. Right-click shows the file.", self.all.iter().filter(|a| a.on).count(), self.all.len())) } else { self.note.clone() }; g.text(SMALL, &t, &g.r(26, 458, 574, 492), k.dim);
    }
    fn click(&mut self, id: u32, right: bool) { unsafe { match id { 1 => sheet::close(), 1000.. => { self.sel = id as usize - 1000; if !right { self.turn(); } else if let Some(&i) = self.show.get(self.sel) { let f = &self.all[i].file; if f.contains(&92) { shell::launch(&mut cat(&[&[34], &exe(), &u("\" \""), &parent(f), &[34, 0]])); } } } _ => {} } } }
    fn key(&mut self, k: u16) -> bool { match k { VK_DOWN | VK_UP => { let n = self.show.len() as i32; if n > 0 { self.sel = (self.sel as i32 + if k == VK_DOWN { 1 } else { -1 }).clamp(0, n - 1) as usize; let y = (self.sel as i32 * H) as f32; self.to = self.to.clamp(y - (VIEW - H) as f32, y).max(0.0); sheet::moving(); } } VK_RETURN => unsafe { self.turn() }, k => return self.f.key(k) } true }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { self.find(); } }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to - d as f32 * H as f32 * 2.0).clamp(0.0, self.max()); sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, _: isize) { if m == WM_TIMER && w == 2 { unsafe { self.tries = self.tries.saturating_sub(1); if self.tries == 0 { KillTimer(sheet::window(), 2); } for a in &mut self.all { if a.from != Store { a.on = allowed(a.from, &a.key); } } } sheet::again(); } }
}
pub unsafe fn run() { crate::setup::sandbox(); sheet::run("FeatherBoot", 0, 0, 0, true, || { let mut b = Boot { all: list(), show: vec![], f: Field::default(), sel: 0, pos: 0.0, to: 0.0, note: vec![], tries: 0 }; b.find(); Box::new(b) }); }
/// `--boot-set <from> <on> <name>`, run as administrator: only for an entry that is really there.
pub unsafe fn set(a: &[W]) -> bool { let Some(f) = [All, All32, AllFolder].into_iter().find(|f| *f as i64 == num(&a[0])) else { return false }; list().iter().any(|i| i.from == f && i.key == a[2]) && mark(f, &a[2], num(&a[1]) != 0) }
