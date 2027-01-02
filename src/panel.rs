//! Quick settings: Wi-Fi, Bluetooth, sound, brightness and switches. Like the Start menu, a process that exists only while open.
use crate::{glass::pal, helper::{self, add}, ini, media, rt::*, sheet::{self, Ui, View, BODY, BOLD, HEAD, SMALL}, shell, start};
use windows_sys::Win32::{Devices::Display::*, Foundation::*, Graphics::Gdi::*, NetworkManagement::WiFi::*, Storage::FileSystem::*, System::{Com::*, LibraryLoader::*, Power::*, Registry::*, Shutdown::LockWorkStation, IO::DeviceIoControl}, UI::WindowsAndMessaging::*};
use windows_sys::core::GUID;

/// Runs `f` on the default speaker's volume control.
unsafe fn speaker<R>(f: impl FnOnce(P) -> R) -> Option<R> { device(0, f) }
/// Whether the microphone is muted. `turn`: switches that first.
pub unsafe fn microphone(turn: bool) -> Option<bool> { device(1, |v| { let mut m = 0i32; let get = vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(v, 15); get(v, &mut m); if turn && !cfg!(feature = "hidden-desktop-tests") { vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 14)(v, (m == 0) as i32, null()); get(v, &mut m); } m != 0 }) }
/// The usual device for playing (0) or recording (1).
pub unsafe fn device<R>(way: i32, f: impl FnOnce(P) -> R) -> Option<R> {
    const CLS: GUID = guid(0xBCDE0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]); const IID: GUID = guid(0xA95664D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]); const VOL: GUID = guid(0x5CDF2C82, 0x841E, 0x4546, [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A]);
    let (mut e, mut d, mut v): (P, P, P) = (null_mut(), null_mut(), null_mut()); if CoCreateInstance(&CLS, null_mut(), CLSCTX_ALL, &IID, &mut e) < 0 { return None; }
    vt::<unsafe extern "system" fn(P, i32, i32, *mut P) -> i32>(e, 4)(e, way, 1, &mut d); if !d.is_null() { vt::<unsafe extern "system" fn(P, *const GUID, u32, *const c_void, *mut P) -> i32>(d, 3)(d, &VOL, CLSCTX_ALL, null(), &mut v); }
    let r = if v.is_null() { None } else { Some(f(v)) }; for p in [v, d, e] { release(p); } r
}
/// As `by`: mutes the program, or takes that back.
pub const HUSH: i32 = 900;
/// `--loud`: changes how loud one program is, in all its processes, and tells the taskbar. -1: it is silent and has no volume yet.
pub unsafe fn loud(app: &[u16], by: i32) {
    CoInitializeEx(null(), 2); let mut now = -1i32;
    const CLS: GUID = guid(0xBCDE0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]); const IID: GUID = guid(0xA95664D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]); const MAN: GUID = guid(0x77AA99A0, 0x1BD6, 0x484F, [0x8B, 0xC7, 0x2C, 0x65, 0x4C, 0x9A, 0x9B, 0x6F]);
    const S2: GUID = guid(0xBFB7FF88, 0x7239, 0x4FC9, [0x8F, 0xA2, 0x07, 0xC9, 0x50, 0xBE, 0x9C, 0x6D]); const VOL: GUID = guid(0x87CE5498, 0x68D6, 0x44E5, [0x92, 0x15, 0x6D, 0xA4, 0x7E, 0xF8, 0x83, 0xD8]);
    type Ask = unsafe extern "system" fn(P, *const GUID, *mut P) -> i32; let (mut e, mut d, mut m, mut l): (P, P, P, P) = (null_mut(), null_mut(), null_mut(), null_mut());
    if CoCreateInstance(&CLS, null_mut(), CLSCTX_ALL, &IID, &mut e) >= 0 { vt::<unsafe extern "system" fn(P, i32, i32, *mut P) -> i32>(e, 4)(e, 0, 1, &mut d); }
    if !d.is_null() { vt::<unsafe extern "system" fn(P, *const GUID, u32, *const c_void, *mut P) -> i32>(d, 3)(d, &MAN, CLSCTX_ALL, null(), &mut m); } if !m.is_null() { vt::<unsafe extern "system" fn(P, *mut P) -> i32>(m, 5)(m, &mut l); }
    if !l.is_null() {
        let mut n = 0i32; vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(l, 3)(l, &mut n);
        for i in 0..n {
            let (mut c, mut s, mut v): (P, P, P) = (null_mut(), null_mut(), null_mut()); vt::<unsafe extern "system" fn(P, i32, *mut P) -> i32>(l, 4)(l, i, &mut c); if c.is_null() { continue; }
            vt::<Ask>(c, 0)(c, &S2, &mut s); vt::<Ask>(c, 0)(c, &VOL, &mut v); let mut pid = 0u32; if !s.is_null() { vt::<unsafe extern "system" fn(P, *mut u32) -> i32>(s, 14)(s, &mut pid); }
            if !v.is_null() && pid != 0 && eqi(&crate::bar::exe_by(pid), app) && by == HUSH { if now < 0 { let mut x = 0i32; vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(v, 6)(v, &mut x); now = (x == 0) as i32; } if !crate::settings::done(&format!("hush {}", now)) { vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 5)(v, now, null()); } }
            else if !v.is_null() && pid != 0 && eqi(&crate::bar::exe_by(pid), app) { let mut x = 0f32; vt::<unsafe extern "system" fn(P, *mut f32) -> i32>(v, 4)(v, &mut x); if now < 0 { now = ((x * 100.0 + 0.5) as i32 + by).clamp(0, 100); } vt::<unsafe extern "system" fn(P, f32, *const GUID) -> i32>(v, 3)(v, now as f32 / 100.0, null()); if by > 0 { vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 5)(v, 0, null()); } }
            for q in [v, s, c] { release(q); }
        }
    }
    for q in [l, m, d, e] { release(q); } let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !w.is_null() { PostMessageW(w, crate::bar::WM_SAY, if by == HUSH { 9 } else { 3 }, now as isize); }
}
static mut MUTED: bool = false;
/// Mute state when it was last asked for.
pub fn last() -> bool { unsafe { MUTED } }
/// Percent and mute state.
pub unsafe fn volume() -> Option<(i32, bool)> { let r = speaker(|v| { let (mut l, mut m) = (0f32, 0i32); vt::<unsafe extern "system" fn(P, *mut f32) -> i32>(v, 9)(v, &mut l); vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(v, 15)(v, &mut m); ((l * 100.0 + 0.5) as i32, m != 0) }); MUTED = r.is_some_and(|r| r.1); r }
pub unsafe fn set_volume(p: i32) { speaker(|v| { vt::<unsafe extern "system" fn(P, f32, *const GUID) -> i32>(v, 7)(v, p.clamp(0, 100) as f32 / 100.0, null()); vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 14)(v, 0, null()); }); }
pub unsafe fn toggle_mute() { if let Some((_, m)) = volume() { speaker(|v| vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 14)(v, !m as i32, null())); } }

/// Wi-Fi networks in range: name, profile name, signal, connected. Loaded on demand like everything else here.
pub unsafe fn wifi(join_to: Option<&[u16]>) -> Vec<(W, W, u32, bool)> {
    let m = LoadLibraryExW(uz("wlanapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let mut out: Vec<(W, W, u32, bool)> = vec![]; if m.is_null() { return out; }
    macro_rules! f { ($n:literal, $t:ty) => { match GetProcAddress(m, concat!($n, "\0").as_ptr()) { Some(p) => core::mem::transmute::<_, $t>(p), None => return out } }; }
    let open = f!("WlanOpenHandle", unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32); let ifs = f!("WlanEnumInterfaces", unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32); let nets = f!("WlanGetAvailableNetworkList", unsafe extern "system" fn(HANDLE, *const GUID, u32, *const c_void, *mut *mut WLAN_AVAILABLE_NETWORK_LIST) -> u32);
    let connect = f!("WlanConnect", unsafe extern "system" fn(HANDLE, *const GUID, *const WLAN_CONNECTION_PARAMETERS, *const c_void) -> u32); let free = f!("WlanFreeMemory", unsafe extern "system" fn(*const c_void)); let close = f!("WlanCloseHandle", unsafe extern "system" fn(HANDLE, *const c_void) -> u32);
    let (mut v, mut h) = (0, null_mut()); if open(2, null(), &mut v, &mut h) != 0 { return out; } let mut l = null_mut();
    if ifs(h, null(), &mut l) == 0 && !l.is_null() {
        let n = (*l).dwNumberOfItems as usize; let first = (*l).InterfaceInfo.as_ptr();
        for i in 0..n {
            let id = (*first.add(i)).InterfaceGuid;
            if let Some(p) = join_to { let q = z(p); let mut c: WLAN_CONNECTION_PARAMETERS = zeroed(); c.wlanConnectionMode = wlan_connection_mode_profile; c.strProfile = q.as_ptr(); c.dot11BssType = dot11_BSS_type_any; if connect(h, &id, &c, null()) == 0 { break; } continue; }
            let mut a = null_mut(); if nets(h, &id, 0, null(), &mut a) != 0 || a.is_null() { continue; }
            let f = (*a).Network.as_ptr(); for k in 0..(*a).dwNumberOfItems as usize { let w = &*f.add(k); let s = &w.dot11Ssid; let name = utf8(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]); let on = w.dwFlags & 1 != 0; let prof = cut(&w.strProfileName).to_vec(); if name.is_empty() { continue; } match out.iter_mut().find(|o| o.0 == name) { Some(o) => { o.3 |= on; if o.1.is_empty() { o.1 = prof; } } None => out.push((name, prof, w.wlanSignalQuality, on)) } }
            free(a as _);
        }
        free(l as _);
    }
    close(h, null()); out.sort_by_key(|x| (!x.3, u32::MAX - x.2)); out
}

/// Whether a network in range wants a password, and the kind of lock it has.
pub unsafe fn wifi_lock(ssid: &[u16]) -> (bool, i32) {
    let m = LoadLibraryExW(uz("wlanapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let mut out = (true, 0); macro_rules! f { ($n:literal, $t:ty) => { match GetProcAddress(m, concat!($n, "\0").as_ptr()) { Some(p) => core::mem::transmute::<_, $t>(p), None => return out } }; }
    let open = f!("WlanOpenHandle", unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32); let ifs = f!("WlanEnumInterfaces", unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32); let nets = f!("WlanGetAvailableNetworkList", unsafe extern "system" fn(HANDLE, *const GUID, u32, *const c_void, *mut *mut WLAN_AVAILABLE_NETWORK_LIST) -> u32); let free = f!("WlanFreeMemory", unsafe extern "system" fn(*const c_void)); let close = f!("WlanCloseHandle", unsafe extern "system" fn(HANDLE, *const c_void) -> u32);
    let (mut v, mut h, mut l) = (0, null_mut(), null_mut()); if open(2, null(), &mut v, &mut h) != 0 { return out; } if ifs(h, null(), &mut l) == 0 && !l.is_null() { for i in 0..(*l).dwNumberOfItems as usize { let id = (*(*l).InterfaceInfo.as_ptr().add(i)).InterfaceGuid; let mut a = null_mut(); if nets(h, &id, 0, null(), &mut a) != 0 || a.is_null() { continue; } for k in 0..(*a).dwNumberOfItems as usize { let w = &*(*a).Network.as_ptr().add(k); let s = &w.dot11Ssid; if utf8(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]) == ssid { out = (w.bSecurityEnabled != 0, w.dot11DefaultAuthAlgorithm); } } free(a as _); } free(l as _); } close(h, null()); out
}

/// Brightness of a built-in screen, 0-100. `set`: changes it first.
pub unsafe fn lcd(set: Option<i32>) -> Option<i32> {
    let h = CreateFileW(uz("\\\\.\\LCD").as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()); if h == INVALID_HANDLE_VALUE { return None; } let mut n = 0;
    if let Some(v) = set { let b = [3u8, v as u8, v as u8]; DeviceIoControl(h, 0x23049C, b.as_ptr() as _, 3, null_mut(), 0, &mut n, null_mut()); }
    let mut b = [0u8; 3]; let ok = DeviceIoControl(h, 0x230498, null(), 0, b.as_mut_ptr() as _, 3, &mut n, null_mut()) != 0 && n == 3; CloseHandle(h); if ok { Some(if b[0] & 1 != 0 { b[1] } else { b[2] } as i32) } else { None }
}
/// The same for separate screens, over the monitor cable. Slow: up to a tenth of a second for each.
pub unsafe fn outside(set: Option<i32>) -> Option<i32> {
    let m = LoadLibraryExW(uz("dxva2.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return None; } macro_rules! f { ($n:literal, $t:ty) => { core::mem::transmute::<_, $t>(GetProcAddress(m, concat!($n, "\0").as_ptr())?) }; }
    let count = f!("GetNumberOfPhysicalMonitorsFromHMONITOR", unsafe extern "system" fn(HMONITOR, *mut u32) -> i32); let list = f!("GetPhysicalMonitorsFromHMONITOR", unsafe extern "system" fn(HMONITOR, u32, *mut PHYSICAL_MONITOR) -> i32); let get = f!("GetMonitorBrightness", unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> i32); let put = f!("SetMonitorBrightness", unsafe extern "system" fn(HANDLE, u32) -> i32); let free = f!("DestroyPhysicalMonitors", unsafe extern "system" fn(u32, *const PHYSICAL_MONITOR) -> i32);
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 { (*(l as *mut Vec<HMONITOR>)).push(h); 1 } let mut v: Vec<HMONITOR> = vec![]; EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as isize); let mut out = None;
    for h in v { let mut n = 0; if count(h, &mut n) == 0 || n == 0 { continue; } let mut p: Vec<PHYSICAL_MONITOR> = vec![zeroed(); n as usize]; if list(h, n, p.as_mut_ptr()) == 0 { continue; } for q in &p { let q = core::ptr::read_unaligned(&raw const q.hPhysicalMonitor); let (mut a, mut c, mut b) = (0, 0, 0); if get(q, &mut a, &mut c, &mut b) != 0 && b > a { if let Some(s) = set { put(q, a + (b - a) * s as u32 / 100); c = a + (b - a) * s as u32 / 100; } if out.is_none() { out = Some(((c - a) * 100 / (b - a)) as i32); } } } free(n, p.as_ptr()); } out
}
/// Warmer colours on all screens, done with the graphics card's own colour table.
pub unsafe fn night(on: bool) {
    if cfg!(feature = "hidden-desktop-tests") { return; } let mut t = [[0u16; 256]; 3]; for (c, k) in [(0, 256u32), (1, 218), (2, 158)] { let k = if on { k } else { 256 }; for i in 0..256u32 { t[c][i as usize] = (i * 257 * k / 256) as u16; } }
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 { let mut m: MONITORINFOEXW = zeroed(); m.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32; GetMonitorInfoW(h, &mut m as *mut _ as _); let dc = CreateDCW(null(), m.szDevice.as_ptr(), null(), null()); if !dc.is_null() { windows_sys::Win32::UI::ColorSystem::SetDeviceGammaRamp(dc, l as _); DeleteDC(dc); } 1 }
    EnumDisplayMonitors(null_mut(), null(), Some(each), t.as_ptr() as isize);
}
pub const THEME: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
pub unsafe fn dark(on: bool) { for n in ["AppsUseLightTheme", "SystemUsesLightTheme"] { let v = !on as u32; RegSetKeyValueW(HKEY_CURRENT_USER, uz(THEME).as_ptr(), uz(n).as_ptr(), REG_DWORD, &v as *const _ as _, 4); } let t = uz("ImmersiveColorSet"); SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, t.as_ptr() as isize, SMTO_ABORTIFHUNG, 200, null_mut()); }
/// A switch kept in the bar's settings; the bar reads them again.
pub unsafe fn flag(k: &str) -> bool { ini::load("bar.ini").iter().any(|o| o.0 == k && is(&o.1, "1")) }
pub unsafe fn set_flag(k: &str, on: bool) { crate::bar::put(&[k], vec![(k, u(if on { "1" } else { "0" }))]); let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !w.is_null() { PostMessageW(w, crate::bar::WM_OPTIONS, 0, 0); } }
pub unsafe fn power_state() -> Option<(u32, bool)> { let mut s: SYSTEM_POWER_STATUS = zeroed(); GetSystemPowerStatus(&mut s); if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 { None } else { Some((s.BatteryLifePercent as u32, s.ACLineStatus == 1)) } }

struct Quick { vol: Option<(i32, bool)>, nets: Option<Vec<(W, W, u32, bool)>>, radios: Vec<(i32, bool)>, light: Option<i32>, built_in: bool, page: u8, quiet: bool, night: bool, dark: bool, awake: bool, hide: bool, mic: Option<bool>, full: Vec<(W, u32)>, pos: f32, to: f32 }
const WM_NETS: u32 = WM_APP + 1;
const WM_RADIOS: u32 = WM_APP + 2;
const WM_LEVELS: u32 = WM_APP + 9;
const WM_LIGHT: u32 = WM_APP + 3;
/// Symbol, label, Settings page, and what to open while Explorer is not running.
const TILES: [(u16, &str, &str, &str); 12] = [(0xE7ED, "Quiet", "", ""), (0xE916, "Focus 25", "", ""), (0xE793, "Dark", "", ""), (0xE722, "Screenshot", "", ""), (0xEF3C, "Pick colour", "", ""), (0xE706, "Night light", "", ""), (0xEBC6, "Cast", "ms-settings-connectabledevices:devicediscovery", "displayswitch.exe"), (0xE776, "Accessibility", "ms-settings:easeofaccess", "utilman.exe"), (0xEC32, "Stay awake", "", ""), (0xE90E, "Auto-hide", "", ""), (0xE721, "Find files", "", ""), (0xEC54, "Mute mic", "", "")];
unsafe fn give<T: 'static>(m: u32, get: impl FnOnce() -> T + Send + 'static) { let h = sheet::window() as usize; spawn(move || { let p = Box::into_raw(Box::new(get())); if PostMessageW(h as HWND, m, 0, p as isize) == 0 { drop(Box::from_raw(p)); } }); }
impl Quick {
    fn on(&self, k: i32) -> Option<bool> { self.radios.iter().find(|r| r.0 == k).map(|r| r.1) }
    unsafe fn ours(&self, page: &str) { shell::me(&format!("--settings {}", page)); sheet::close(); }
    unsafe fn go(&self, page: &str, old: &str) { helper::run(sheet::window(), "open", &[u(if shell::active() { old } else { page })]); sheet::close(); }
    unsafe fn plan(&self) {
        // Changing the power plan takes two calls to a library loaded for it.
        let m = LoadLibraryExW(uz("powrprof.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let (Some(all), Some(name), Some(now), Some(set)) = (GetProcAddress(m, b"PowerEnumerate\0".as_ptr()), GetProcAddress(m, b"PowerReadFriendlyName\0".as_ptr()), GetProcAddress(m, b"PowerGetActiveScheme\0".as_ptr()), GetProcAddress(m, b"PowerSetActiveScheme\0".as_ptr())) else { return };
        let all: unsafe extern "system" fn(P, *const GUID, *const GUID, u32, u32, *mut GUID, *mut u32) -> u32 = core::mem::transmute(all); let name: unsafe extern "system" fn(P, *const GUID, *const GUID, *const GUID, *mut u8, *mut u32) -> u32 = core::mem::transmute(name); let now: unsafe extern "system" fn(P, *mut *mut GUID) -> u32 = core::mem::transmute(now); let set: unsafe extern "system" fn(P, *const GUID) -> u32 = core::mem::transmute(set);
        let mut cur: *mut GUID = null_mut(); now(null_mut(), &mut cur); let menu = CreatePopupMenu(); let mut v = vec![]; loop { let mut g: GUID = zeroed(); let mut n = 16; if all(null_mut(), null(), null(), 16, v.len() as u32, &mut g, &mut n) != 0 || v.len() > 20 { break; } let mut b = [0u16; 200]; let mut n = 400; name(null_mut(), &g, null(), null(), b.as_mut_ptr() as _, &mut n); v.push(g); let i = v.len() as u32; add(menu, i, &String::from_utf16_lossy(cut(&b))); if !cur.is_null() && (*cur).data1 == g.data1 && (*cur).data4 == g.data4 { CheckMenuItem(menu, i, MF_CHECKED); } }
        add(menu, 0, ""); add(menu, 100, "Power settings..."); let mut p = zeroed(); GetCursorPos(&mut p); let r = TrackPopupMenuEx(menu, TPM_RETURNCMD, p.x, p.y, sheet::window(), null()); DestroyMenu(menu); if r == 100 { self.ours("power"); } else if r > 0 { set(null_mut(), &v[r as usize - 1]); }
    }
}
impl View for Quick {
    fn size(&mut self) -> (i32, i32) { (382, if self.page == 1 { 440 } else if self.light.is_some() { 533 } else { 487 }) }
    fn draw(&mut self, g: &mut Ui) {
        let k = pal(); let p = sheet::rounded;
        if self.page == 1 {
            g.button(14, 0xE72B, &g.r(12, 12, 48, 48), 20); g.text(HEAD, &u("Wi-Fi"), &g.r(58, 12, 300, 48), k.text); g.button(14, 0xE713, &g.r(334, 12, 370, 48), 21); let v = g.r(12, 58, 370, 428); let off = p(self.pos as i32); g.clip(Some(v));
            let n = self.nets.as_ref(); if n.is_none_or(|n| n.is_empty()) { g.text(BODY, &u(if n.is_none() { "Looking for networks..." } else { "No networks found" }), &g.r(24, 62, 370, 100), k.dim); }
            for (i, w) in n.into_iter().flatten().enumerate() { let mut r = g.r(12, 58 + i as i32 * 48, 370, 58 + i as i32 * 48 + 46); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } g.row(&r, 14, 100 + i as u32, w.3); g.sym(17, match w.2 { 0..=25 => 0xE872, 26..=50 => 0xE873, 51..=75 => 0xE874, _ => 0xE701 }, &crate::glass::rc(r.left + p(8), r.top, r.left + p(42), r.bottom), if w.3 { k.accent } else { k.text }); g.text(BOLD, &w.0, &crate::glass::rc(r.left + p(50), r.top, r.right - p(110), r.bottom), k.text); g.right(SMALL, &u(if w.3 { "Connected" } else if w.1.is_empty() { "Not saved" } else { "Saved" }), &crate::glass::rc(r.right - p(110), r.top, r.right - p(14), r.bottom), k.dim); }
            g.clip(None); return;
        }
        let net = self.nets.as_ref().and_then(|n| n.iter().find(|n| n.3)).map(|n| n.0.clone()); let wifi = self.on(media::WIFI).unwrap_or(net.is_some()); let blue = self.on(media::BLUETOOTH); let (v, mute) = self.vol.unwrap_or((0, true)); let bat = unsafe { power_state() };
        let tiles: [(u16, &str, W, bool); 4] = [(0xE701, "Wi-Fi", if !wifi { u("Off") } else { net.unwrap_or(u(if self.nets.is_none() { "..." } else { "Not connected" })) }, wifi), (0xE702, "Bluetooth", if let (Some(f), true) = (self.full.iter().min_by_key(|f| f.1), blue != Some(false) && !demo()) { cat(&[&u(&format!("{}% ", f.1)), &f.0]) } else { u(match blue { Some(true) => "On", Some(false) => "Off", None => "Not available" }) }, blue == Some(true)), (if mute { 0xE74F } else { 0xE767 }, "Sound", if mute { u("Muted") } else { u(&format!("{}%", v)) }, !mute), (0xE945, "Power", u(match bat { Some((_, true)) => "Plugged in", Some(_) => "On battery", None => "Power plan" }), true)];
        for (i, (sym, name, sub, on)) in tiles.into_iter().enumerate() {
            let (x, y) = (16 + (i as i32 % 2) * 179, 16 + (i as i32 / 2) * 70); let r = g.r(x, y, x + 171, y + 62); g.card(&r, 16, 1 + i as u32); let c = g.r(x + 11, y + 12, x + 49, y + 50); g.fill(&c, 20, if on { k.accent } else { k.ink }, if on { 256 } else { k.hot }); g.sym(17, sym, &c, if on { k.on } else { k.text });
            g.text(BOLD, &u(name), &g.r(x + 58, y + 10, x + 146, y + 32), k.text); g.text(SMALL, &sub, &g.r(x + 58, y + 30, x + 146, y + 52), k.dim); let a = g.r(x + 144, y + 14, x + 168, y + 48); g.row(&a, 10, 11 + i as u32, false); g.sym(10, 0xE76C, &a, k.dim);
        }
        let mut y = 162; if let Some(l) = self.light { g.slider(0xE706, l, &g.r(16, y, 366, y + 38), 5); y += 46; } g.slider(if mute { 0xE74F } else { 0xE767 }, if mute { 0 } else { v }, &g.r(16, y, 366, y + 38), 6); y += 52;
        for (i, t) in TILES.iter().enumerate() { let (x, y) = (16 + (i as i32 % 4) * 89, y + (i as i32 / 4) * 73); let on = [self.quiet, false, self.dark, false, false, self.night, false, false, self.awake, self.hide, false, self.mic == Some(true)][i]; let r = g.r(x, y, x + 83, y + 66); let id = if i == 11 { 50 } else { 30 + i as u32 }; if on { g.fill(&r, 14, k.accent, 256); g.hit(r, id); } else { g.card(&r, 14, id); } let c = if on { k.on } else { k.text }; g.sym(18, t.0, &g.r(x, y + 8, x + 83, y + 38), c); g.mid((11, 400), &u(t.1), &g.r(x + 2, y + 38, x + 81, y + 60), c); }
        y += 225; let t = match bat { Some((p, ac)) => format!("{}%{}", p, if ac { ", plugged in" } else { "" }), None => String::from("Mains power") }; g.sym(16, if bat.is_some() { 0xE83F } else { 0xE945 }, &g.r(18, y, 44, y + 36), k.dim); g.text(BODY, &u(&t), &g.r(50, y, 220, y + 36), k.dim); for (i, s) in [0xE72E, 0xE713, 0xE7E8].into_iter().enumerate() { let x = 240 + i as i32 * 43; g.button(15, s, &g.r(x, y, x + 40, y + 38), 41 + i as u32); }
    }
    fn click(&mut self, id: u32, right: bool) { unsafe {
        if right { return; }
        match id {
            1 | 2 => { let k = if id == 1 { media::WIFI } else { media::BLUETOOTH }; match self.on(k) { Some(on) => { for r in &mut self.radios { if r.0 == k { r.1 = !on; } } give(WM_RADIOS, move || media::radios(Some((k, !on)))); } None if id == 1 => { self.page = 1; sheet::resize(); } None => self.ours("bluetooth") } }
            3 => { toggle_mute(); self.vol = volume(); } 4 | 14 => self.plan(), 11 => { self.page = 1; self.pos = 0.0; self.to = 0.0; give(WM_NETS, || wifi(None)); sheet::resize(); } 12 => self.ours("bluetooth"), 13 => self.ours("sound"),
            20 => { self.page = 0; sheet::resize(); } 21 => self.ours("network"),
            38 => { self.awake = !self.awake; set_flag("awake", self.awake); } 39 => { self.hide = !self.hide; set_flag("autohide", self.hide); }
            40 => { shell::me("--seek"); sheet::close(); } 50 => self.mic = microphone(true),
            30 => { self.quiet = !self.quiet; set_flag("quiet", self.quiet); } 31 => { set_flag("quiet", true); let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); PostMessageW(w, crate::bar::WM_ALARM, 25 * 60, 1); sheet::close(); } 32 => { self.dark = !self.dark; dark(self.dark); crate::glass::reload(); }
            33 | 34 => { ShowWindow(sheet::window(), SW_HIDE); shell::me(if id == 33 { "--shot" } else { "--colour" }); sheet::close(); } 35 => { self.night = !self.night; night(self.night); set_flag("night", self.night); } 36 | 37 => { let t = TILES[id as usize - 30]; self.go(t.2, t.3); }
            41 => { LockWorkStation(); sheet::close(); } 42 => self.ours(""), 43 => start::power(),
            100.. => { let Some(n) = self.nets.as_ref().and_then(|n| n.get(id as usize - 100)) else { return }; if n.1.is_empty() { if !shell::active() { self.go("ms-availablenetworks:", ""); } else { helper::message("Feather can only join networks this PC already knows. For a new one, right-click the bar, choose \"Back to Windows\" and enter its password there once."); } } else { let q = n.1.clone(); wifi(Some(&q)); sheet::timer(2, 2500); } }
            _ => {}
        }
    } }
    fn wheel(&mut self, id: u32, d: i32) { unsafe { if self.page == 1 { let n = self.nets.as_ref().map_or(0, |n| n.len() as i32) * 48; self.to = (self.to as i32 - d * 90).clamp(0, (n - 370).max(0)) as f32; sheet::moving(); } else if id == 5 && self.built_in { if let Some(l) = self.light { self.light = lcd(Some((l + d * 5).clamp(0, 100))); } } else if let Some((v, _)) = self.vol { set_volume(v + d * 2); self.vol = volume(); } } }
    fn drags(&self, id: u32) -> bool { self.page == 0 && (id == 5 || id == 6) }
    fn drag(&mut self, id: u32, at: i32, end: bool) { unsafe { let v = at / 10; if id == 6 { set_volume(v); self.vol = Some((v, false)); } else if self.light != Some(v) || end { self.light = Some(v); if self.built_in { lcd(Some(v)); } else if end { spawn(move || { outside(Some(v)); }); } } } }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, l: isize) { unsafe { match m { WM_NETS => self.nets = Some(*Box::from_raw(l as *mut Vec<(W, W, u32, bool)>)), WM_LEVELS => self.full = *Box::from_raw(l as *mut Vec<(W, u32)>), WM_RADIOS => self.radios = *Box::from_raw(l as *mut Vec<(i32, bool)>), WM_LIGHT => { self.light = *Box::from_raw(l as *mut Option<i32>); if self.light.is_some() && self.page == 0 { sheet::resize(); } } WM_TIMER if w == 2 => { KillTimer(sheet::window(), 2); give(WM_NETS, || wifi(None)); } _ => return } sheet::again(); } }
}
/// `x`, `y`, `w`: the part of the bar that was clicked.
pub unsafe fn run(x: i32, y: i32, w: i32) {
    sheet::run("FeatherPanel", x, y, w, false, || {
        let light = lcd(None); give(WM_NETS, || wifi(None)); give(WM_RADIOS, || media::radios(None)); give(WM_LEVELS, || crate::tools::batteries()); if light.is_none() { give(WM_LIGHT, || outside(None)); }
        Box::new(Quick { vol: volume(), nets: None, radios: vec![], light, built_in: light.is_some(), page: 0, quiet: flag("quiet"), night: flag("night"), dark: crate::theme::system_dark(), awake: flag("awake"), hide: crate::bar::hides(), mic: microphone(false), full: vec![], pos: 0.0, to: 0.0 })
    });
}
