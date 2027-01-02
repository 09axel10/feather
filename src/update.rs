//! The page "Updates" of the settings: Windows Update without Explorer, and a newer Feather from GitHub. Nothing goes online before a button is pressed.
use crate::{rt::*, settings::{done, go, head, text, windows, Row}, sheet};
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, Storage::FileSystem::*, System::{Com::*, LibraryLoader::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}};

const TEST: bool = cfg!(feature = "hidden-desktop-tests");
/// To the settings: 1 loading and 2 installing (low half: which one, high half: of how many), 3 done (see `Tally`), 10 and above: a result from a thread of its own.
pub const WM_UP: u32 = WM_APP + 24;
struct Up { name: W, id: W, size: u64, extra: bool, terms: bool }
struct Found { ups: Vec<Up>, restart: bool }
#[derive(Default)] struct State { looked: bool, busy: bool, ups: Vec<Up>, restart: bool, line: String, mine: String, new: String, working: bool }
static mut S: *mut State = null_mut();
fn st() -> &'static mut State { unsafe { if S.is_null() { S = Box::into_raw(Box::new(State::default())); } &mut *S } }

// ------------------------------------------------------------------------------------------------ Windows
type Get = unsafe extern "system" fn(P, *mut P) -> i32; type Bool = unsafe extern "system" fn(P, *mut i16) -> i32; type Int = unsafe extern "system" fn(P, *mut i32) -> i32;
struct Com(P);
impl Drop for Com { fn drop(&mut self) { unsafe { vt::<unsafe extern "system" fn(P) -> u32>(self.0, 2)(self.0); } } }
impl Com {
    unsafe fn new(c: windows_sys::core::GUID, i: windows_sys::core::GUID) -> Result<Com, i32> { let mut p = null_mut(); let r = CoCreateInstance(&c, null_mut(), CLSCTX_INPROC_SERVER, &i, &mut p); if r < 0 || p.is_null() { Err(r) } else { Ok(Com(p)) } }
    unsafe fn get(&self, slot: usize) -> Result<Com, i32> { let mut p = null_mut(); let r = vt::<Get>(self.0, slot)(self.0, &mut p); if r < 0 || p.is_null() { Err(r) } else { Ok(Com(p)) } }
    unsafe fn item(&self, i: i32) -> Result<Com, i32> { let mut p = null_mut(); let r = vt::<unsafe extern "system" fn(P, i32, *mut P) -> i32>(self.0, 7)(self.0, i, &mut p); if r < 0 || p.is_null() { Err(r) } else { Ok(Com(p)) } }
    unsafe fn on(&self, slot: usize) -> bool { let mut v = 0i16; vt::<Bool>(self.0, slot)(self.0, &mut v) >= 0 && v != 0 }
    unsafe fn int(&self, slot: usize) -> i32 { let mut v = 0; vt::<Int>(self.0, slot)(self.0, &mut v); v }
    unsafe fn word(&self, slot: usize) -> W { let mut p = null_mut(); if vt::<Get>(self.0, slot)(self.0, &mut p) < 0 || p.is_null() { return vec![]; } let n = *(p as *const u32).sub(1) as usize / 2; let t = core::slice::from_raw_parts(p as *const u16, n).to_vec(); if let Some(f) = ole(c"SysFreeString") { core::mem::transmute::<_, unsafe extern "system" fn(P)>(f)(p); } t }
}
unsafe fn ole(n: &core::ffi::CStr) -> FARPROC { GetProcAddress(LoadLibraryExW(uz("oleaut32.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), n.as_ptr() as _) }
unsafe fn with_text(o: &Com, slot: usize, t: &str) -> i32 { let Some(a) = ole(c"SysAllocString") else { return -1 }; let b = core::mem::transmute::<_, unsafe extern "system" fn(*const u16) -> P>(a)(uz(t).as_ptr()); let r = vt::<unsafe extern "system" fn(P, P) -> i32>(o.0, slot)(o.0, b); if let Some(f) = ole(c"SysFreeString") { core::mem::transmute::<_, unsafe extern "system" fn(P)>(f)(b); } r }
unsafe fn session() -> Result<Com, i32> { let s = Com::new(guid(0x4cb43d7f, 0x7eee, 0x4906, [0x86, 0x98, 0x60, 0xda, 0x1c, 0x38, 0xf2, 0xfe]), guid(0x816858a4, 0x260d, 0x4260, [0x93, 0x3a, 0x25, 0x85, 0xf1, 0xab, 0xc7, 0x6b]))?; with_text(&s, 8, "Feather"); Ok(s) }
/// What is not installed. `online`: asks Microsoft, as Windows itself does; otherwise what Windows found last time.
unsafe fn search(s: &Com, online: bool) -> Result<Com, i32> {
    let f = s.get(12)?; vt::<unsafe extern "system" fn(P, i16) -> i32>(f.0, 21)(f.0, -(online as i16)); let Some(a) = ole(c"SysAllocString") else { return Err(-1) }; let b = core::mem::transmute::<_, unsafe extern "system" fn(*const u16) -> P>(a)(uz("IsInstalled=0 and IsHidden=0").as_ptr()); let mut p = null_mut(); let r = vt::<unsafe extern "system" fn(P, P, *mut P) -> i32>(f.0, 19)(f.0, b, &mut p); if let Some(f) = ole(c"SysFreeString") { core::mem::transmute::<_, unsafe extern "system" fn(P)>(f)(b); }
    if r < 0 || p.is_null() { return Err(r); } let p = Com(p); let c = p.int(7); if c != 2 && c != 3 { return Err(-1); } p.get(9)
}
unsafe fn id_of(x: &Com) -> W { x.get(19).map_or(vec![], |i| i.word(8)) }
/// Optional ones, such as drivers and previews, are only installed when chosen one by one.
unsafe fn optional(x: &Com) -> bool { const THREE: windows_sys::core::GUID = guid(0x112eda6b, 0x95b3, 0x476f, [0x9d, 0x90, 0xae, 0xe8, 0x2c, 0x6b, 0x81, 0x81]); let mut p = null_mut(); if vt::<unsafe extern "system" fn(P, *const windows_sys::core::GUID, *mut P) -> i32>(x.0, 0)(x.0, &THREE, &mut p) < 0 || p.is_null() { return false; } Com(p).on(56) }
unsafe fn waiting() -> bool { Com::new(guid(0xc01b9ba0, 0xbea7, 0x41ba, [0xb6, 0x04, 0xd0, 0xa3, 0x6f, 0x46, 0x91, 0x33]), guid(0xade87bf7, 0x7b56, 0x4275, [0x8f, 0xab, 0xb9, 0xb0, 0xe5, 0x91, 0x84, 0x4b])).is_ok_and(|i| i.on(8)) }
unsafe fn look() -> Result<Found, i32> {
    if TEST { let t = env("FEATHER_UPS"); if !t.is_empty() { let ups = t.split(|&c| c == 124).map(|l| { let f: Vec<&[u16]> = l.split(|&c| c == 59).collect(); Up { name: f[0].to_vec(), id: f[1].to_vec(), size: num(f[2]) as u64, extra: f[3] == [49], terms: f[4] == [49] } }).collect(); return Ok(Found { ups, restart: !env("FEATHER_BOOT").is_empty() }); } }
    let s = session()?; let l = search(&s, !TEST)?; let mut ups = vec![]; for i in 0..l.int(10) { let x = l.item(i)?; let mut d = [0u64; 2]; vt::<unsafe extern "system" fn(P, *mut [u64; 2]) -> i32>(x.0, 31)(x.0, &mut d); ups.push(Up { name: x.word(7), id: id_of(&x), size: d[1], extra: optional(&x), terms: !x.on(16) }); } ups.sort_by_key(|u| u.extra); Ok(Found { ups, restart: waiting() })
}
fn why(e: i32) -> String { match e as u32 { 0x8024402c | 0x8024401c | 0x80240438 | 0x80072ee2 | 0x80072ee7 | 0x80072efd => String::from("No connection to Windows Update."), 0x80070422 => String::from("The Windows Update service is switched off."), 0x8024001e | 0x8024000b => String::from("Windows Update was interrupted. Try again."), 0xffff_ffff => String::from("Windows Update did not finish. Try again."), e => format!("Windows Update answered with error {:08X}.", e) } }

/// `--update-windows <all or an id>`, as administrator: loads and installs, one after another, and tells the settings how far it is. Ends with 0 if it came to an end.
pub unsafe fn install(which: &[u16]) -> i32 {
    CoInitializeEx(null(), COINIT_MULTITHREADED as u32); let m = CreateMutexW(null(), 0, uz("FeatherUpdate").as_ptr()); if m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS { return 2; } let tell = |w: usize, l: isize| { let h = FindWindowW(uz("FeatherSettings").as_ptr(), null()); if !h.is_null() { PostMessageW(h, WM_UP, w, l); } };
    let all = is(which, "all"); let work = || -> Result<isize, i32> {
        let s = session()?; let l = match search(&s, false) { Ok(l) if l.int(10) > 0 => l, _ => search(&s, true)? }; let mut v = vec![]; for i in 0..l.int(10) { let x = l.item(i)?; if if all { !optional(&x) } else { eqi(&id_of(&x), which) } { v.push(x); } } let (mut good, mut bad, mut boot) = (0, 0, false);
        for (i, x) in v.iter().enumerate() {
            let at = (i + 1 | v.len() << 16) as isize;
            // Terms are for the user to read and accept, in Windows' own window.
            if !x.on(16) { bad += 1; continue; } let c = Com::new(guid(0x13639463, 0x00db, 0x4646, [0x80, 0x3d, 0x52, 0x80, 0x26, 0x14, 0x0d, 0x88]), guid(0x07f7438c, 0x7709, 0x4ca5, [0xb5, 0x18, 0x91, 0x27, 0x92, 0x88, 0x13, 0x4e]))?; let mut n = 0; vt::<unsafe extern "system" fn(P, P, *mut i32) -> i32>(c.0, 12)(c.0, x.0, &mut n); let give = |o: &Com, slot: usize| vt::<unsafe extern "system" fn(P, P) -> i32>(o.0, slot)(o.0, c.0);
            if !x.on(23) { tell(1, at); let d = s.get(13)?; give(&d, 14); if !d.get(16).is_ok_and(|r| r.int(8) == 2) { bad += 1; continue; } }
            tell(2, at); let t = s.get(14)?; give(&t, 16); match t.get(21) { Ok(r) => { boot |= r.on(8); if r.int(9) == 2 { good += 1; } else { bad += 1; } } Err(_) => bad += 1 }
        } Ok(good | bad << 12 | (boot as isize) << 24)
    };
    match work() { Ok(n) => { tell(3, n); 0 } Err(e) => e }
}

// ------------------------------------------------------------------------------------------------ Feather
const HOME: &str = "/09axel10/Feather-By-Bori3Design/releases/";
/// One file over HTTPS, at most `most` bytes. The certificate is checked by Windows, and nobody is led from https to http.
unsafe fn fetch(host: &str, path: &str, most: usize) -> Result<Vec<u8>, String> {
    let m = LoadLibraryExW(uz("winhttp.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let f = |n: &core::ffi::CStr| GetProcAddress(m, n.as_ptr() as _).ok_or_else(|| String::from("Windows' web library is missing.")); let off = || String::from("No connection to GitHub.");
    let open: unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> P = core::mem::transmute(f(c"WinHttpOpen")?); let connect: unsafe extern "system" fn(P, *const u16, u16, u32) -> P = core::mem::transmute(f(c"WinHttpConnect")?); let request: unsafe extern "system" fn(P, *const u16, *const u16, *const u16, *const u16, *const *const u16, u32) -> P = core::mem::transmute(f(c"WinHttpOpenRequest")?);
    let send: unsafe extern "system" fn(P, *const u16, u32, P, u32, u32, usize) -> i32 = core::mem::transmute(f(c"WinHttpSendRequest")?); let receive: unsafe extern "system" fn(P, P) -> i32 = core::mem::transmute(f(c"WinHttpReceiveResponse")?); let header: unsafe extern "system" fn(P, u32, *const u16, *mut u32, *mut u32, *mut u32) -> i32 = core::mem::transmute(f(c"WinHttpQueryHeaders")?); let take: unsafe extern "system" fn(P, *mut u8, u32, *mut u32) -> i32 = core::mem::transmute(f(c"WinHttpReadData")?); let close: unsafe extern "system" fn(P) -> i32 = core::mem::transmute(f(c"WinHttpCloseHandle")?);
    struct H(P, unsafe extern "system" fn(P) -> i32); impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { (self.1)(self.0); } } } }
    // The tests bring a server of their own on this PC.
    let port = if TEST { num(&env("FEATHER_SITE")) as u16 } else { 0 }; if TEST && port == 0 { return Err(off()); } let (host, port, safe) = if TEST { ("127.0.0.1", port, 0) } else { (host, 443, 0x80_0000) };
    let s = H(open(uz("Feather").as_ptr(), 4, null(), null(), 0), close); let c = H(connect(s.0, uz(host).as_ptr(), port, 0), close); let r = H(request(c.0, uz("GET").as_ptr(), uz(path).as_ptr(), null(), null(), null(), safe), close); if r.0.is_null() || send(r.0, null(), 0, null_mut(), 0, 0, 0) == 0 || receive(r.0, null_mut()) == 0 { return Err(off()); }
    let (mut code, mut n) = (0u32, 4u32); header(r.0, 19 | 0x2000_0000, null(), &mut code, &mut n, null_mut()); if code != 200 { return Err(format!("GitHub answered with {}. Try again later.", code)); } let mut v = vec![]; let mut b = vec![0u8; 65536];
    loop { let mut n = 0; if take(r.0, b.as_mut_ptr(), b.len() as u32, &mut n) == 0 { return Err(off()); } if n == 0 { return Ok(v); } v.extend_from_slice(&b[..n as usize]); if v.len() > most { return Err(String::from("The file is larger than it should be.")); } }
}
/// `1.10.2` as numbers; nothing else passes, since it becomes part of an address and a file name.
pub fn number(t: &str) -> Option<[u32; 3]> { let mut v = [0; 3]; let mut n = 0; for p in t.split('.') { if n == 3 || p.is_empty() || p.len() > 5 || !p.bytes().all(|c| c.is_ascii_digit()) { return None; } v[n] = p.parse().ok()?; n += 1; } if n == 3 { Some(v) } else { None } }
/// The version after `"tag_name":"v`.
pub fn tag(json: &str) -> Option<&str> { let t = &json[json.find("\"tag_name\"")? + 10..]; let t = t.trim_start().strip_prefix(':')?.trim_start().strip_prefix("\"v")?; let t = &t[..t.find('"')?]; number(t).map(|_| t) }
/// The checksum of `file` in a list as sha256sum writes it.
pub fn listed<'a>(sums: &'a str, file: &str) -> Option<&'a str> { sums.lines().filter_map(|l| l.split_once(' ')).find(|l| l.1.trim_start_matches([' ', '*']).trim_end() == file && l.0.len() == 64).map(|l| l.0) }
unsafe fn newest() -> Result<String, String> { let b = fetch("api.github.com", &format!("/repos{}latest", HOME), 1 << 20)?; tag(&String::from_utf8_lossy(&b)).map(String::from).ok_or_else(|| String::from("GitHub's answer could not be read.")) }
/// Loads the setup program, compares it with the published checksum and starts it. It asks before it changes anything.
unsafe fn renew(v: &str) -> Result<(), String> {
    let at = |f: &str| format!("{}download/v{}/{}", HOME, v, f); let sums = fetch("github.com", &at("SHA256SUMS.txt"), 1 << 16)?; let b = fetch("github.com", &at("FeatherSetup.exe"), 1 << 25)?; let mut d = [0u8; 32]; if BCryptHash(0x41 as _, null(), 0, b.as_ptr(), b.len() as u32, d.as_mut_ptr(), 32) < 0 { return Err(String::from("The checksum could not be worked out.")); } let mine: String = d.iter().map(|x| format!("{:02x}", x)).collect();
    if !listed(&String::from_utf8_lossy(&sums), "FeatherSetup.exe").is_some_and(|s| s.eq_ignore_ascii_case(&mine)) { return Err(String::from("The download does not match its checksum and was thrown away.")); }
    let mut t = [0u16; 300]; let n = GetTempPathW(300, t.as_mut_ptr()) as usize; let p = join(&t[..n.min(300)], &u(&format!("FeatherSetup-{}.exe", v))); if !crate::fs::write(&p, &b) { return Err(String::from("The setup program could not be saved.")); } if done(&format!("setup {} {}", v, b.len())) { return Ok(()); } if crate::shell::launch(&mut cat(&[&[34], &p, &[34, 0]])) { Ok(()) } else { Err(String::from("The setup program could not be started.")) }
}

// ------------------------------------------------------------------------------------------------ the page
enum Got { Windows(Result<Found, i32>), Ended(Option<u32>), New(Result<String, String>), Renewed(Result<(), String>) }
fn work(f: impl FnOnce() -> Got + Send + 'static) { let h = sheet::window() as usize; spawn(move || unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32); let p = Box::into_raw(Box::new(f())); if PostMessageW(h as HWND, WM_UP, 10, p as isize) == 0 { drop(Box::from_raw(p)); } CoUninitialize(); }); sheet::again(); }
fn check() { let s = st(); if s.busy { return; } s.busy = true; s.line = String::from("Looking... This can take a minute."); work(|| Got::Windows(unsafe { look() })); }
fn start(which: W) {
    let s = st(); if s.busy { return; } s.busy = true; s.line = String::from("Waiting for your permission..."); let h = sheet::window() as usize;
    work(move || unsafe { let a = cat(&[&u("--update-windows "), &which]); if done(&String::from_utf16_lossy(&a)) { PostMessageW(h as HWND, WM_UP, 1, 1 | 2 << 16); Sleep(600); PostMessageW(h as HWND, WM_UP, 3, 2 | 1 << 24); return Got::Ended(Some(0)); }
        let (e, a, v) = (z(&exe()), z(&a), uz("runas")); let mut i: SHELLEXECUTEINFOW = zeroed(); i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32; i.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC; i.hwnd = h as HWND; i.lpVerb = v.as_ptr(); i.lpFile = e.as_ptr(); i.lpParameters = a.as_ptr(); if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() { return Got::Ended(None); } WaitForSingleObject(i.hProcess, INFINITE); let mut c = 1; GetExitCodeProcess(i.hProcess, &mut c); CloseHandle(i.hProcess); Got::Ended(Some(c)) });
}
/// A message for the page; what the administrator's process sends is only ever taken as numbers.
pub unsafe fn heard(w: usize, l: isize) {
    let s = st(); let many = |n: isize, t: &str| format!("{} {}{}", n, t, if n == 1 { "" } else { "s" });
    match w {
        1 | 2 => s.line = format!("{} {} of {}...", if w == 1 { "Loading" } else { "Installing" }, l & 0xffff, l >> 16 & 0xffff),
        3 => { let (good, bad) = (l & 0xfff, l >> 12 & 0xfff); s.restart |= l >> 24 & 1 == 1; s.line = if bad == 0 { format!("{} installed.", many(good, "update")) } else { format!("{} installed, {} not. Look again, or open Windows' own page.", good, bad) }; s.ups.clear(); s.looked = false; }
        10 => match *Box::from_raw(l as *mut Got) {
            Got::Windows(r) => { s.busy = false; match r { Ok(f) => { s.looked = true; s.restart = f.restart; let n = f.ups.iter().filter(|u| !u.extra).count() as isize; s.line = if f.ups.is_empty() { String::from("Windows is up to date.") } else if n == 0 { String::from("Windows is up to date. There is something optional.") } else { format!("{} to install.", many(n, "update")) }; s.ups = f.ups; } Err(e) => s.line = why(e) } }
            Got::Ended(c) => { s.busy = false; match c { None => s.line = String::from("Not installed: the permission was not given."), Some(0) => {} Some(2) => s.line = String::from("Feather is installing updates already."), Some(e) => s.line = why(e as i32) } }
            Got::New(r) => { s.working = false; match r { Ok(v) => { let newer = number(&v) > number(env!("CARGO_PKG_VERSION")); s.mine = if newer { format!("Version {} is out.", v) } else { String::from("You have the newest version.") }; s.new = if newer { v } else { String::new() }; } Err(e) => s.mine = e } }
            Got::Renewed(r) => { s.working = false; s.mine = match r { Ok(()) => String::from("The setup program is open. It does the rest."), Err(e) => e }; }
        }, _ => {}
    }
}
pub fn page() -> Vec<Row> {
    let s = st(); let say = |t: &str, other: &str| String::from(if t.is_empty() { other } else { t }); let mut v = vec![head("Windows"), if s.busy { text("Windows Update", &s.line, &u("Working")) } else { go("Windows Update", &say(&s.line, "Asks Microsoft what is new for this PC"), "Look for updates", check) }];
    if s.restart && !s.busy { v.push(go("Restart to finish", "Updates are waiting for a restart of the PC", "Restart", || unsafe { if !done("restart") { crate::shell::me("--power 105"); } })); }
    if !s.busy { if s.ups.iter().filter(|u| !u.extra && !u.terms).count() > 1 { v.push(go("Install all", "All but the optional ones. Windows asks for permission.", "Install all", || start(u("all")))); }
        for x in &s.ups { let n = String::from_utf16_lossy(&x.name); let size = if x.size > 0 { size_text(x.size) } else { String::new() }; if x.terms { v.push(windows(&n, "Has terms to accept first, on Windows' own page", "ms-settings:windowsupdate", "ms-settings:windowsupdate")); } else { let id = x.id.clone(); v.push(go(&n, &format!("{}{}", size, if x.extra { if size.is_empty() { "Optional" } else { ", optional" } } else { "" }), "Install", move || start(id.clone()))); } } }
    v.push(windows("Pause, history, advanced options", if crate::shell::active() { "Windows' own page. Explorer runs while it is open" } else { "Windows' own page" }, "ms-settings:windowsupdate", "ms-settings:windowsupdate"));
    v.extend([head("Feather"), if s.working { text("Feather By Bori3Design", &s.mine, &u("Working")) } else { go("Feather By Bori3Design", &say(&s.mine, &format!("You have version {}. Asks github.com for the newest one", env!("CARGO_PKG_VERSION"))), "Look for updates", || { let s = st(); s.working = true; s.mine = String::from("Asking GitHub..."); work(|| Got::New(unsafe { newest() })); }) }]);
    if !s.new.is_empty() && !s.working { v.push(go(&format!("Update Feather to {}", s.new), "Loads the setup program, checks it and opens it. Your settings stay", "Update", || { let s = st(); s.working = true; s.mine = String::from("Loading the setup program..."); let n = s.new.clone(); work(move || Got::Renewed(unsafe { renew(&n) })); })); } v
}
