//! The page "Virus protection" of the settings. Windows' own security window is a Store app and only opens while Explorer runs, so this asks Microsoft Defender itself:
//! what it says through WMI, scans and new definitions through its command line. Nothing here can switch protection off.
use crate::{rt::*, settings::{done, go, head, text, Row}, sheet};
use windows_sys::Win32::{Foundation::*, System::{Com::*, LibraryLoader::*, Registry::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}};

/// To the settings: a result from a thread of its own.
pub const WM_GUARD: u32 = WM_APP + 25;
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
struct Hit { name: W, file: W, day: String, live: bool }
#[derive(Default)] struct Facts { known: bool, on: bool, real: bool, tamper: bool, age: i64, version: W, quick: i64, full: i64, other: Vec<(W, bool)>, hits: Vec<Hit>, wall: bool }
#[derive(Default)] struct State { asked: bool, f: Option<Facts>, scan: bool, renew: bool, clean: bool, line: String, news: String }
static mut S: *mut State = null_mut();
fn st() -> &'static mut State { unsafe { if S.is_null() { S = Box::into_raw(Box::new(State::default())); } &mut *S } }
enum Got { Facts(Facts), Scan(Option<u32>, bool), Renew(Option<u32>), Clean(Option<u32>) }

/// True when `what` is Windows' security window and Feather's page opened in its place.
pub unsafe fn instead(what: &[u16]) -> bool { let t = String::from_utf16_lossy(what).to_ascii_lowercase(); if !(t.starts_with("windowsdefender:") || t.contains("microsoft.sechealthui_")) || !crate::shell::active() { return false; } done("instead"); crate::shell::me("--settings protect") }

// ------------------------------------------------------------------------------------------------ WMI
struct Com(P);
impl Drop for Com { fn drop(&mut self) { unsafe { vt::<unsafe extern "system" fn(P) -> u32>(self.0, 2)(self.0); } } }
#[repr(C)] struct Var { vt: u16, pad: [u16; 3], v: u64, w: u64 }
struct Ole { new: unsafe extern "system" fn(*const u16) -> P, free: unsafe extern "system" fn(P), clear: unsafe extern "system" fn(*mut Var) -> i32, low: unsafe extern "system" fn(P, u32, *mut i32) -> i32, high: unsafe extern "system" fn(P, u32, *mut i32) -> i32, item: unsafe extern "system" fn(P, *const i32, *mut P) -> i32 }
unsafe fn ole() -> Option<Ole> { let m = LoadLibraryExW(uz("oleaut32.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); macro_rules! f { ($n:literal) => { core::mem::transmute(GetProcAddress(m, $n.as_ptr() as _)?) }; } Some(Ole { new: f!(c"SysAllocString"), free: f!(c"SysFreeString"), clear: f!(c"VariantClear"), low: f!(c"SafeArrayGetLBound"), high: f!(c"SafeArrayGetUBound"), item: f!(c"SafeArrayGetElement") }) }
unsafe fn letters(p: P) -> W { if p.is_null() { return vec![]; } core::slice::from_raw_parts(p as *const u16, *(p as *const u32).sub(1) as usize / 2).to_vec() }
impl Com {
    unsafe fn ask<T>(&self, o: &Ole, name: &str, f: impl FnOnce(&Var) -> T) -> Option<T> { let mut v: Var = zeroed(); if vt::<unsafe extern "system" fn(P, *const u16, i32, *mut Var, P, P) -> i32>(self.0, 4)(self.0, uz(name).as_ptr(), 0, &mut v, null_mut(), null_mut()) < 0 { return None; } let r = if v.vt < 2 { None } else { Some(f(&v)) }; (o.clear)(&mut v); r }
    /// Numbers and switches; -1 if there is none. Defender says "never" with the largest number.
    unsafe fn int(&self, o: &Ole, name: &str) -> i64 { self.ask(o, name, |v| match v.vt { 11 => (v.v as i16 != 0) as i64, 17 => v.v as u8 as i64, 2 | 18 => v.v as u16 as i64, 3 | 19 => v.v as u32 as i32 as i64, _ => -1 }).unwrap_or(-1) }
    unsafe fn word(&self, o: &Ole, name: &str) -> W { self.ask(o, name, |v| if v.vt == 8 { letters(v.v as P) } else { vec![] }).unwrap_or_default() }
    unsafe fn words(&self, o: &Ole, name: &str) -> Vec<W> { self.ask(o, name, |v| { let mut l = vec![]; if v.vt == 0x2008 && v.v != 0 { let a = v.v as P; let (mut x, mut y) = (0, -1); (o.low)(a, 1, &mut x); (o.high)(a, 1, &mut y); for i in x..=y.min(x + 50) { let mut p = null_mut(); if (o.item)(a, &i, &mut p) >= 0 { l.push(letters(p)); (o.free)(p); } } } l }).unwrap_or_default() }
}
/// Every object of a class.
unsafe fn all(o: &Ole, space: &str, class: &str) -> Option<Vec<Com>> {
    let mut p = null_mut(); if CoCreateInstance(&guid(0x4590f811, 0x1d3a, 0x11d0, [0x89, 0x1f, 0, 0xaa, 0, 0x4b, 0x2e, 0x24]), null_mut(), CLSCTX_INPROC_SERVER, &guid(0xdc12a687, 0x737f, 0x11cf, [0x88, 0x4d, 0, 0xaa, 0, 0x4b, 0x2e, 0x24]), &mut p) < 0 { return None; } let l = Com(p);
    let b = (o.new)(uz(space).as_ptr()); let mut p = null_mut(); let r = vt::<unsafe extern "system" fn(P, P, P, P, P, i32, P, P, *mut P) -> i32>(l.0, 3)(l.0, b, null_mut(), null_mut(), null_mut(), 0x80, null_mut(), null_mut(), &mut p); (o.free)(b); if r < 0 || p.is_null() { return None; } let s = Com(p);
    let trust = |c: &Com| CoSetProxyBlanket(c.0, 10, 0, null(), 3, 3, null(), 0); trust(&s);
    let b = (o.new)(uz(class).as_ptr()); let mut p = null_mut(); let r = vt::<unsafe extern "system" fn(P, P, i32, P, *mut P) -> i32>(s.0, 18)(s.0, b, 0x30, null_mut(), &mut p); (o.free)(b); if r < 0 || p.is_null() { return None; } let e = Com(p); trust(&e);
    let mut v = vec![]; while v.len() < 200 { let (mut p, mut n) = (null_mut(), 0u32); let r = vt::<unsafe extern "system" fn(P, i32, u32, *mut P, *mut u32) -> i32>(e.0, 4)(e.0, 15_000, 1, &mut p, &mut n); if r < 0 { return None; } if n == 0 || p.is_null() { break; } v.push(Com(p)); } Some(v)
}
unsafe fn facts() -> Facts {
    const D: &str = "root\\Microsoft\\Windows\\Defender"; let mut f = Facts { age: -1, quick: -1, full: -1, ..Default::default() };
    f.wall = ["StandardProfile", "PublicProfile", "DomainProfile"].iter().all(|p| crate::settings::dword_at(HKEY_LOCAL_MACHINE, &format!("SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\{}", p), "EnableFirewall") != Some(0));
    let Some(o) = ole() else { return f }; let o = &o;
    if let Some(c) = all(o, D, "MSFT_MpComputerStatus").and_then(|mut v| v.pop()) { f.known = true; f.on = c.int(o, "AntivirusEnabled") == 1; f.real = c.int(o, "RealTimeProtectionEnabled") == 1; f.tamper = c.int(o, "IsTamperProtected") == 1; f.age = c.int(o, "AntivirusSignatureAge"); f.version = c.word(o, "AntivirusSignatureVersion"); f.quick = c.int(o, "QuickScanAge"); f.full = c.int(o, "FullScanAge"); }
    for c in all(o, "root\\SecurityCenter2", "AntiVirusProduct").unwrap_or_default() { let n = c.word(o, "displayName"); if !n.is_empty() && !eqi(&n, &u("Windows Defender")) && !eqi(&n, &u("Microsoft Defender Antivirus")) { f.other.push((n, c.int(o, "productState") & 0xf000 == 0x1000)); } }
    let names: Vec<(i64, W, bool)> = all(o, D, "MSFT_MpThreat").unwrap_or_default().iter().map(|c| (id(o, c), c.word(o, "ThreatName"), c.int(o, "IsActive") == 1)).collect(); let mut when: Vec<(W, i64, W)> = all(o, D, "MSFT_MpThreatDetection").unwrap_or_default().iter().map(|c| (c.word(o, "InitialDetectionTime"), id(o, c), c.words(o, "Resources").iter().find_map(|r| { let t = r.strip_prefix(&u("file:_")[..])?; Some(t.to_vec()) }).unwrap_or_default())).collect(); when.sort_by(|a, b| b.0.cmp(&a.0));
    // One line for each threat: the newest find. What is still there comes first.
    for (i, name, live) in names { let d = when.iter().find(|w| w.1 == i); let day = d.filter(|d| d.0.len() >= 8).map_or(String::new(), |d| { let t = String::from_utf16_lossy(&d.0[..8]); format!("{}-{}-{}", &t[..4], &t[4..6], &t[6..]) }); f.hits.push(Hit { name, file: d.map_or(vec![], |d| d.2.clone()), day, live }); } f.hits.sort_by(|a, b| b.live.cmp(&a.live).then(b.day.cmp(&a.day))); f.hits.truncate(12); f
}
/// When each find was made. Defender ends with 2 after a find, but also when a scan could not run, so the list decides.
unsafe fn finds() -> Vec<W> { let Some(o) = ole() else { return vec![] }; all(&o, "root\\Microsoft\\Windows\\Defender", "MSFT_MpThreatDetection").unwrap_or_default().iter().map(|c| c.word(&o, "InitialDetectionTime")).collect() }
/// WMI gives 64-bit numbers as text.
unsafe fn id(o: &Ole, c: &Com) -> i64 { let w = c.word(o, "ThreatID"); if w.is_empty() { c.int(o, "ThreatID") } else { num(&w) as i64 } }

// ------------------------------------------------------------------------------------------------ doing
fn work(f: impl FnOnce() -> Got + Send + 'static) { let h = sheet::window() as usize; spawn(move || unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32); let p = Box::into_raw(Box::new(f())); if PostMessageW(h as HWND, WM_GUARD, 0, p as isize) == 0 { drop(Box::from_raw(p)); } CoUninitialize(); }); }
/// Defender's own command line, without a window. None: it could not be started.
unsafe fn defender(args: &str, wait: bool) -> Option<u32> {
    if done(&format!("defender {}", args)) { Sleep(600); return Some(num(&env("FEATHER_SCAN")) as u32); }
    let mut dir = crate::winset::string_at(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows Defender", "InstallLocation"); if dir.is_empty() { dir = cat(&[&env("ProgramFiles"), &u("\\Windows Defender")]); }
    let p = join(&dir, &u("MpCmdRun.exe")); let mut l = cat(&[&[34], &p, &u(&format!("\" {}", args)), &[0]]); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed();
    if CreateProcessW(z(&p).as_ptr(), l.as_mut_ptr(), null(), null(), 0, CREATE_NO_WINDOW, null(), null(), &si, &mut pi) == 0 { return None; } CloseHandle(pi.hThread); let mut c = 0; if wait { WaitForSingleObject(pi.hProcess, INFINITE); GetExitCodeProcess(pi.hProcess, &mut c); } CloseHandle(pi.hProcess); Some(c)
}
/// Removing what was found needs an administrator: Windows asks.
unsafe fn clean() -> Option<u32> {
    if done("clean") { return Some(0); } let (e, a, v) = (cat(&[&env("SystemRoot"), &uz("\\System32\\WindowsPowerShell\\v1.0\\powershell.exe")]), uz("-NoProfile -Command \"$ErrorActionPreference='Stop'; Remove-MpThreat\""), uz("runas")); let mut i: SHELLEXECUTEINFOW = zeroed(); i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32; i.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC; i.lpVerb = v.as_ptr(); i.lpFile = e.as_ptr(); i.lpParameters = a.as_ptr();
    if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() { return None; } WaitForSingleObject(i.hProcess, INFINITE); let mut c = 1; GetExitCodeProcess(i.hProcess, &mut c); CloseHandle(i.hProcess); Some(c)
}
fn scan(kind: u8) { let s = st(); if s.scan { return; } s.scan = true; s.line = String::from(if kind == 2 { "Scanning everything. This can take hours; you can close this window." } else { "Scanning the usual places. This takes a few minutes; you can close this window." }); work(move || unsafe { let old = finds(); let c = defender(&format!("-Scan -ScanType {}", kind), true); Got::Scan(c, finds() != old || TEST && !env("FEATHER_FIND").is_empty()) }); sheet::again(); }
fn refresh() { work(|| Got::Facts(unsafe { facts() })); }
pub unsafe fn heard(l: isize) {
    let s = st(); match *Box::from_raw(l as *mut Got) {
        Got::Facts(f) => { s.f = Some(f); return; }
        Got::Scan(c, new) => { let stopped = !s.scan; s.scan = false; if !stopped { s.line = match c { _ if new => String::from("Scan finished. Something was found; see below."), Some(0) => String::from("Scan finished. Nothing was found."), None => String::from("Defender could not be started."), Some(c) => format!("The scan did not finish (code {:X}).", c) }; } }
        Got::Renew(c) => { s.renew = false; s.news = match c { Some(0) => String::from("Definitions are up to date."), None => String::from("Defender could not be started."), Some(c) => format!("No new definitions could be loaded (code {:X}).", c) }; }
        Got::Clean(c) => { s.clean = false; s.line = String::from(match c { Some(0) => "Defender removed what it could.", None => "Not removed: the permission was not given.", _ => "Defender could not remove it." }); }
    } refresh();
}

// ------------------------------------------------------------------------------------------------ the page
fn ago(n: i64) -> String { match n { i64::MIN..=-1 => String::from("never"), 0 => String::from("less than a day ago"), 1 => String::from("1 day ago"), n => format!("{} days ago", n) } }
pub fn page() -> Vec<Row> {
    let s = st(); if !s.asked { s.asked = true; refresh(); } let Some(f) = &s.f else { return vec![head("Virus protection"), text("Microsoft Defender", "", &u("Asking..."))] }; let yes = |b: bool| u(if b { "On" } else { "Off" });
    let other = f.other.iter().find(|o| o.1); let mut v = vec![head("Virus protection")];
    v.push(match (f.known, f.on && f.real, other) { (_, true, _) => text("Your PC is protected", "Microsoft Defender checks every file as it is opened", &u("On")), (_, _, Some(o)) => text(&format!("{} protects this PC", String::from_utf16_lossy(&o.0)), "Microsoft Defender rests meanwhile", &u("On")), (false, ..) => text("Microsoft Defender does not answer", "It may be switched off or removed", &u("Unknown")), _ => text("Your PC is not protected", "Switch it on in Windows Security, the last line of this page", &u("Off")) });
    if f.known { v.push(text("Protection against changes", "Keeps other programs from switching Defender off", &yes(f.tamper))); }
    v.push(text("Firewall", "For home, public and work networks", &yes(f.wall)));
    if f.known && f.on {
        v.push(head("Scan")); if s.scan { v.push(go("Scan is running", &s.line, "Stop", || { let s = st(); s.scan = false; s.line = String::from("The scan was stopped."); spawn(|| unsafe { defender("-Scan -Cancel", false); }); sheet::again(); })); } else { v.push(go("Quick scan", &if s.line.is_empty() { format!("Last one: {}", ago(f.quick)) } else { s.line.clone() }, "Scan", || scan(1))); v.push(go("Full scan", &format!("Every file on this PC, can take hours. Last one: {}", ago(f.full)), "Scan", || scan(2))); }
        let sub = if s.news.is_empty() { format!("Version {}, from {}", String::from_utf16_lossy(&f.version), ago(f.age)) } else { s.news.clone() }; v.push(if s.renew { text("Definitions", "Asking Microsoft...", &u("Working")) } else { go("Definitions", &sub, "Update", || { let s = st(); if s.renew { return; } s.renew = true; work(|| Got::Renew(unsafe { defender("-SignatureUpdate", true) })); sheet::again(); }) });
    }
    if f.known { v.push(head("Found on this PC")); if f.hits.is_empty() { v.push(text("Nothing", "Defender has no finds on its list", &[])); }
        if f.hits.iter().any(|h| h.live) { v.push(if s.clean { text("Remove what is still here", "Waiting for Defender...", &u("Working")) } else { go("Remove what is still here", "Windows asks for permission", "Remove", || { let s = st(); if s.clean { return; } s.clean = true; work(|| Got::Clean(unsafe { clean() })); sheet::again(); }) }); }
        for h in &f.hits { let file = String::from_utf16_lossy(&h.file); v.push(text(&String::from_utf16_lossy(&h.name), &if file.is_empty() { h.day.clone() } else { format!("{}  {}", h.day, file) }, &u(if h.live { "Still here" } else { "Dealt with" }))); } }
    v.push(head("More")); v.push(go("Windows Security", if crate::shell::active() { "All other protection settings. Explorer runs while it is open" } else { "All other protection settings" }, "Open", || unsafe { if !done("security") { crate::shell::me("--guest windowsdefender:"); } })); v
}
