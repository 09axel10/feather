//! Quick settings (volume, Wi-Fi, battery, shortcuts) and the calendar. Like the Start menu, a process that exists only while open.
use crate::{bar::{fill, glyphs, rc, text}, helper::{self, add}, rt::*, shell, start::round, theme::{self, Colors}};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, NetworkManagement::WiFi::*, System::{Com::*, LibraryLoader::*, Power::*}, UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};
use windows_sys::core::GUID;

/// Runs `f` on the default speaker's volume control.
unsafe fn speaker<R>(f: impl FnOnce(P) -> R) -> Option<R> {
    const CLS: GUID = guid(0xBCDE0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]); const IID: GUID = guid(0xA95664D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]); const VOL: GUID = guid(0x5CDF2C82, 0x841E, 0x4546, [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A]);
    let (mut e, mut d, mut v): (P, P, P) = (null_mut(), null_mut(), null_mut()); if CoCreateInstance(&CLS, null_mut(), CLSCTX_ALL, &IID, &mut e) < 0 { return None; }
    vt::<unsafe extern "system" fn(P, i32, i32, *mut P) -> i32>(e, 4)(e, 0, 1, &mut d); if !d.is_null() { vt::<unsafe extern "system" fn(P, *const GUID, u32, *const c_void, *mut P) -> i32>(d, 3)(d, &VOL, CLSCTX_ALL, null(), &mut v); }
    let r = if v.is_null() { None } else { Some(f(v)) }; for p in [v, d, e] { release(p); } r
}
/// Percent and mute state.
pub unsafe fn volume() -> Option<(i32, bool)> { speaker(|v| { let (mut l, mut m) = (0f32, 0i32); vt::<unsafe extern "system" fn(P, *mut f32) -> i32>(v, 9)(v, &mut l); vt::<unsafe extern "system" fn(P, *mut i32) -> i32>(v, 15)(v, &mut m); ((l * 100.0 + 0.5) as i32, m != 0) }) }
pub unsafe fn set_volume(p: i32) { speaker(|v| { vt::<unsafe extern "system" fn(P, f32, *const GUID) -> i32>(v, 7)(v, p.clamp(0, 100) as f32 / 100.0, null()); vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 14)(v, 0, null()); }); }
pub unsafe fn toggle_mute() { if let Some((_, m)) = volume() { speaker(|v| vt::<unsafe extern "system" fn(P, i32, *const GUID) -> i32>(v, 14)(v, !m as i32, null())); } }

/// Wi-Fi networks in range: name, profile name, signal, connected. Loaded on demand like everything else here.
unsafe fn wifi(join_to: Option<&[u16]>) -> Vec<(W, W, u32, bool)> {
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

struct St { h: HWND, dpi: i32, font: HFONT, glyph: HFONT, dark: bool, vol: Option<(i32, bool)>, nets: Vec<(W, W, u32, bool)>, hover: i32, drag: bool, cal: HWND }
static mut ST: *mut St = null_mut();
fn st() -> &'static mut St { unsafe { &mut *ST } }
fn px(v: i32) -> i32 { v * st().dpi / 96 }
fn colors() -> &'static Colors { if st().dark { &theme::DARK } else { &theme::LIGHT } }
/// Label, symbol, Settings page, classic replacement.
const LINKS: [(&str, u16, &str, &str); 5] = [("Sound devices", 0xE7F5, "ms-settings:sound", "mmsys.cpl"), ("Network connections", 0xE774, "ms-settings:network", "ncpa.cpl"), ("Bluetooth", 0xE702, "ms-settings:bluetooth", "devicepairingwizard.exe"), ("Display", 0xE7F4, "ms-settings:display", "desk.cpl"), ("Power", 0xE945, "ms-settings:powersleep", "powercfg.cpl")];
fn row(i: i32) -> RECT { rc(px(8), px(64) + i * px(40), px(312), px(64) + (i + 1) * px(40)) }
unsafe fn power() -> Option<(u32, bool)> { let mut s: SYSTEM_POWER_STATUS = zeroed(); GetSystemPowerStatus(&mut s); if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 { None } else { Some((s.BatteryLifePercent as u32, s.ACLineStatus == 1)) } }
unsafe fn paint(dc: HDC) {
    let s = st(); let k = colors(); let mut c: RECT = zeroed(); GetClientRect(s.h, &mut c); fill(dc, c, k.panel); if !s.cal.is_null() { return; } let mid = DT_SINGLELINE | DT_VCENTER;
    let (v, mute) = s.vol.unwrap_or((0, true)); text(dc, s.glyph, &[if mute { 0xE74F } else { 0xE767 }], rc(px(12), px(12), px(48), px(52)), k.text, mid | DT_CENTER);
    let (l, r, y) = (px(58), px(262), px(32)); round(dc, &rc(l, y - px(2), r, y + px(2)), k.line, px(4)); let x = l + (r - l) * v / 100; round(dc, &rc(l, y - px(2), x.max(l + 2), y + px(2)), if mute { k.dim } else { k.accent }, px(4)); round(dc, &rc(x - px(7), y - px(7), x + px(7), y + px(7)), if mute { k.dim } else { k.accent }, px(14)); text(dc, s.font, &u(&format!("{}", v)), rc(px(270), px(12), px(312), px(52)), k.text, mid | DT_CENTER);
    let on = s.nets.iter().find(|n| n.3); let net = if s.nets.is_empty() { u("Wi-Fi: no networks found") } else { cat(&[&u("Wi-Fi: "), &on.map_or(u("not connected"), |n| n.0.clone())]) };
    let bat = power().map_or(u("No battery"), |(p, ac)| u(&format!("Battery {}%{}", p, if ac { ", plugged in" } else { "" })));
    for i in 0..LINKS.len() as i32 + 2 { let r = row(i); if i == s.hover && i != 1 { round(dc, &r, k.hot, px(8)); } let (g, t): (u16, W) = match i { 0 => (0xE701, net.clone()), 1 => (0xE83F, bat.clone()), _ => (LINKS[i as usize - 2].1, u(LINKS[i as usize - 2].0)) }; text(dc, s.glyph, &[g], rc(r.left + px(4), r.top, r.left + px(40), r.bottom), k.dim, mid | DT_CENTER); text(dc, s.font, &t, rc(r.left + px(50), r.top, r.right - px(8), r.bottom), k.text, mid); }
}
unsafe fn slide(x: i32) { let s = st(); let p = ((x - px(58)) * 100 / px(204)).clamp(0, 100); set_volume(p); s.vol = volume(); InvalidateRect(s.h, null(), 0); }
unsafe fn click(i: i32) {
    let s = st();
    if i == 0 {
        // Networks without a saved password are shown but need Windows' own dialog.
        let m = CreatePopupMenu(); for (k, n) in s.nets.iter().enumerate().take(20) { add(m, k as u32 + 1, &format!("{}\t{}%{}", String::from_utf16_lossy(&n.0).replace('&', "&&"), n.2, if n.1.is_empty() { ", not saved" } else { "" })); if n.1.is_empty() { EnableMenuItem(m, k as u32 + 1, MF_GRAYED); } if n.3 { CheckMenuItem(m, k as u32 + 1, MF_CHECKED); } }
        let mut p = zeroed(); GetCursorPos(&mut p); let r = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, p.x, p.y, s.h, null()); DestroyMenu(m); if r > 0 { let q = s.nets[r as usize - 1].1.clone(); wifi(Some(&q)); DestroyWindow(s.h); } return;
    }
    if let Some(l) = LINKS.get((i - 2) as usize) { helper::run(s.h, "open", &[u(if shell::active() { l.3 } else { l.2 })]); DestroyWindow(s.h); }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if ST.is_null() || st().h.is_null() { return DefWindowProcW(h, m, w, l); } let s = st(); let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); let at = if y >= px(64) && s.cal.is_null() { (y - px(64)) / px(40) } else { -1 };
    match m {
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let mem = CreateCompatibleDC(dc); let bm = CreateCompatibleBitmap(dc, c.right, c.bottom); let o = SelectObject(mem, bm as _); paint(mem); BitBlt(dc, 0, 0, c.right, c.bottom, mem, 0, 0, SRCCOPY); SelectObject(mem, o); DeleteObject(bm as _); DeleteDC(mem); EndPaint(h, &ps); }
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN if s.cal.is_null() && y < px(60) => if x < px(50) { toggle_mute(); s.vol = volume(); InvalidateRect(h, null(), 0); } else { s.drag = true; SetCapture(h); slide(x); },
        WM_MOUSEMOVE => if s.drag { slide(x); } else if at != s.hover { s.hover = at; InvalidateRect(h, null(), 0); },
        WM_LBUTTONUP => if s.drag { s.drag = false; ReleaseCapture(); } else if at >= 0 { click(at); },
        WM_MOUSEWHEEL => { if let Some((v, _)) = s.vol { set_volume(v + if (w >> 16) as i16 > 0 { 2 } else { -2 }); s.vol = volume(); InvalidateRect(h, null(), 0); } }
        WM_KEYDOWN if w == VK_ESCAPE as usize => { DestroyWindow(h); }
        WM_ACTIVATE if w & 0xffff == 0 => { PostMessageW(h, WM_CLOSE, 0, 0); }
        WM_NETS => { s.nets = *Box::from_raw(l as *mut Vec<(W, W, u32, bool)>); InvalidateRect(h, null(), 0); }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
const WM_NETS: u32 = WM_APP + 1;
/// `x`, `y`: bottom right corner on the screen.
pub unsafe fn run(calendar: bool, x: i32, y: i32) {
    let c = uz("FeatherPanel"); let old = FindWindowW(c.as_ptr(), null()); if !old.is_null() { PostMessageW(old, WM_CLOSE, 0, 0); return; } CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    let (mut dx, mut dy) = (96, 96); GetDpiForMonitor(MonitorFromPoint(POINT { x: x - 1, y: y - 1 }, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy); let dpi = dx as i32; let dark = theme::system_dark(); if dark { theme::dark_menus(); }
    let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc); let mk = |n: i32, f: &str| CreateFontW(-n * dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(f).as_ptr());
    ST = Box::into_raw(Box::new(St { h: null_mut(), dpi, font: mk(13, "Segoe UI"), glyph: mk(16, glyphs()), dark, vol: if calendar { None } else { volume() }, nets: vec![], hover: -1, drag: false, cal: null_mut() }));
    let (mut w, mut g) = (px(320), px(64 + 40 * (LINKS.len() as i32 + 2) + 8));
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, c.as_ptr(), null(), WS_POPUP | WS_CLIPCHILDREN, x - w, y - g, w, g, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return; } let s = st(); s.h = h; let v = 2i32; DwmSetWindowAttribute(h, 33, &v as *const _ as _, 4);
    if calendar {
        let i = INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_DATE_CLASSES }; InitCommonControlsEx(&i); let m = CreateWindowExW(0, uz("SysMonthCal32").as_ptr(), null(), WS_CHILD | WS_VISIBLE, 0, 0, 10, 10, h, null_mut(), null_mut(), null()); s.cal = m; SendMessageW(m, WM_SETFONT, s.font as usize, 0);
        // The classic look is the one that follows custom colours.
        SetWindowTheme(m, [0].as_ptr(), [0].as_ptr()); let k = colors(); for (p, v) in [(0, k.panel), (1, k.text), (2, k.panel), (3, k.text), (4, k.panel), (5, k.dim)] { SendMessageW(m, MCM_SETCOLOR, p, v as isize); }
        let mut r: RECT = zeroed(); SendMessageW(m, MCM_GETMINREQRECT, 0, &mut r as *mut _ as isize); let p = px(12); w = r.right + 2 * p; g = r.bottom + 2 * p; SetWindowPos(m, null_mut(), p, p, r.right, r.bottom, SWP_NOZORDER);
    } else { let a = h as usize; spawn(move || { let p = Box::into_raw(Box::new(wifi(None))); if PostMessageW(a as HWND, WM_NETS, 0, p as isize) == 0 { drop(Box::from_raw(p)); } }); }
    SetWindowPos(h, HWND_TOPMOST, x - w - px(8), y - g - px(8), w, g, SWP_SHOWWINDOW); SetForegroundWindow(h);
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { if m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE as usize { DestroyWindow(h); continue; } TranslateMessage(&m); DispatchMessageW(&m); }
}
