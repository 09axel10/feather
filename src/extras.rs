//! What the taskbar process does for windows besides the taskbar: corners of the screen that do something, keys of the user's own,
//! moving windows by holding Win, and putting windows back where they were. Each costs nothing while it is off, and nothing here keeps
//! looking at the mouse: corners are tiny windows, and the mouse is only followed while the Windows key is held.
use crate::{bar, helper, ini, rt::*, settings::done, shell};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

pub const WM_SAME: u32 = WM_APP + 49;
/// Tests: a mouse message (wparam) at a place (lparam), as if Win were held.
pub const WM_HAND: u32 = WM_APP + 50;
const TEST: bool = cfg!(feature = "hidden-desktop-tests");
/// What a corner or a key can do.
pub const DO: [(&str, &str); 23] = [("", "Nothing"), ("start", "Start menu"), ("windows", "All windows"), ("desktop", "Show the desktop"), ("quick", "Quick settings"), ("home", "Home panel"), ("files", "File manager"), ("seek", "Find files"), ("clips", "Clipboard list"), ("tasks", "Task Manager"), ("shot", "Take a screenshot"), ("film", "Record a GIF"), ("edit", "Text editor"), ("qr", "QR code"), ("live", "Live mini picture of this window"), ("ruler", "Screen ruler"), ("watch", "Stopwatch"), ("stick", "New sticky note"), ("keepall", "Remember where all windows are"), ("putall", "Put all windows back there"), ("colour", "Pick a colour"), ("lock", "Lock the PC"), ("dark", "Turn the screen off")];
pub const CORNERS: [(&str, &str); 4] = [("corner1", "Top left"), ("corner2", "Top right"), ("corner3", "Bottom left"), ("corner4", "Bottom right")];

struct Hold { h: HWND, size: bool, left: bool, top: bool, from: POINT, r: RECT, max: bool, moved: bool, last: u64 }
struct Ex { at: [usize; 4], drag: bool, same: bool, places: bool, corners: Vec<HWND>, fired: bool, keys: Vec<(u32, W)>, hook: HHOOK, hold: Option<Hold>, known: Option<Vec<(HWND, W, Option<Place>)>>, others: Vec<HWND> }
static mut EX: Ex = Ex { at: [0; 4], drag: true, same: true, places: false, corners: vec![], fired: false, keys: vec![], hook: null_mut(), hold: None, known: None, others: vec![] };
fn ex() -> &'static mut Ex { unsafe { &mut *(&raw mut EX) } }
pub fn same() -> bool { ex().same }
pub fn places_on() -> bool { ex().places }

/// Reads the settings and sets up keys and corners again.
pub unsafe fn options(main: HWND) {
    let v = ini::load("bar.ini"); let on = |k: &str, d: bool| v.iter().rev().find(|x| x.0 == k).map_or(d, |x| is(&x.1, "1")); let e = ex(); e.drag = on("windrag", true); e.same = on("sameapp", true); let p = on("places", false); if p != e.places { e.places = p; e.known = None; }
    for (i, c) in CORNERS.iter().enumerate() { e.at[i] = v.iter().rev().find(|x| x.0 == c.0).and_then(|x| DO.iter().position(|d| is(&x.1, d.0))).unwrap_or(0); }
    for k in e.keys.drain(..) { UnregisterHotKey(main, 200 + k.0 as i32); } for (vk, what) in keys() { if RegisterHotKey(main, 200 + vk as i32, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, vk) != 0 || TEST { e.keys.push((vk, what)); } }
    corners();
}
/// The user's own keys: key code, and "do:" with a name from `DO`, or an app's id or path.
pub fn keys() -> Vec<(u32, W)> { ini::load("bar.ini").into_iter().filter(|x| x.0 == "key").filter_map(|x| { let i = x.1.iter().position(|&c| c == 124)?; let n = num(&x.1[..i]); if (8..255).contains(&n) { Some((n as u32, x.1[i + 1..].to_vec())) } else { None } }).collect() }
pub unsafe fn key(main: HWND, vk: u32) {
    let Some(what) = ex().keys.iter().find(|k| k.0 == vk).map(|k| k.1.clone()) else { return }; if what.starts_with(&u("do:")) { bar::perform(&what[3..]); return; } if done(&format!("start {}", String::from_utf16_lossy(&what))) { return; }
    helper::run(main, "open", &[if what.get(1) == Some(&58) { what } else { cat(&[&u(crate::start::APPS), &what]) }]);
}

// ------------------------------------------------------------------------------------------------ corners
unsafe extern "system" fn corner(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        // Resting there counts, passing by does not. After that the mouse has to leave first.
        WM_MOUSEMOVE => if !ex().fired && w & 0x13 == 0 { SetTimer(h, 1, 250, None); },
        WM_TIMER => { KillTimer(h, 1); let mut p: POINT = zeroed(); GetCursorPos(&mut p); let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); let near = |d: i32| p.x >= r.left - d && p.x < r.right + d && p.y >= r.top - d && p.y < r.bottom + d;
            if ex().fired { if near(20) && !TEST { SetTimer(h, 1, 300, None); } else { ex().fired = false; } }
            else if (near(0) || TEST) && !full(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) { ex().fired = true; SetTimer(h, 1, 300, None); let i = GetWindowLongPtrW(h, GWLP_USERDATA) as usize; bar::perform(&u(DO[ex().at[i & 3]].0)); } }
        _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// Whether a game or video fills that screen.
unsafe fn full(m: HMONITOR) -> bool { let f = GetForegroundWindow(); if f.is_null() || f == GetDesktopWindow() || f == FindWindowW(uz("FeatherDesktop").as_ptr(), null()) || !bar::listed(f) || IsZoomed(f) != 0 { return false; } let (mut r, q): (RECT, RECT) = (zeroed(), area(m).rcMonitor); GetWindowRect(f, &mut r); r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom }
unsafe fn area(m: HMONITOR) -> MONITORINFO { let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); i }
/// Made again whenever the screens or the bars change, so that they are above the bars.
pub unsafe fn corners() {
    let e = ex(); for h in e.corners.drain(..) { DestroyWindow(h); } e.fired = false; if e.at == [0; 4] { return; }
    let c = uz("FeatherCorner"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(corner); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); RegisterClassW(&wc);
    for m in bar::monitors() { let q = area(m).rcMonitor; for (i, (x, y)) in [(q.left, q.top), (q.right - 2, q.top), (q.left, q.bottom - 2), (q.right - 2, q.bottom - 2)].into_iter().enumerate() { if e.at[i] == 0 { continue; }
        let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, c.as_ptr(), null(), WS_POPUP, x, y, 2, 2, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { continue; } SetWindowLongPtrW(h, GWLP_USERDATA, i as isize); SetLayeredWindowAttributes(h, 0, 1, LWA_ALPHA); ShowWindow(h, SW_SHOWNA); e.corners.push(h); } }
}

// ------------------------------------------------------------------------------------------------ Win and the mouse
/// The Windows key went down or up: only in between is the mouse followed.
pub unsafe fn win(down: bool) {
    let e = ex(); if down { if e.drag && e.hook.is_null() { e.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(null()), 0); } } else if e.hold.is_none() && !e.hook.is_null() { UnhookWindowsHookEx(e.hook); e.hook = null_mut(); }
}
unsafe extern "system" fn mouse(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n == 0 { let held = GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0; let k = &*(l as *const MSLLHOOKSTRUCT); let eat = hand(w as u32, k.pt, held); if !held { win(false); } if eat { return 1; } }
    CallNextHookEx(null_mut(), n, w, l)
}
/// Left button: move. Right button: the nearest corner follows. True if nobody else is to see this.
pub unsafe fn hand(m: u32, p: POINT, held: bool) -> bool {
    let e = ex(); match m {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if held && e.hold.is_none() => {
            let h = GetAncestor(WindowFromPoint(p), GA_ROOT); if h.is_null() || !bar::listed(h) || IsHungAppWindow(h) != 0 { return false; } let size = m == WM_RBUTTONDOWN; let max = IsZoomed(h) != 0; if size && (max || GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME == 0) || full(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) && !max { return false; }
            let mut r: RECT = zeroed(); GetWindowRect(h, &mut r); bar::win_used(); e.hold = Some(Hold { h, size, left: p.x < (r.left + r.right) / 2, top: p.y < (r.top + r.bottom) / 2, from: p, r, max, moved: false, last: 0 }); true
        }
        WM_MOUSEMOVE => { let Some(d) = &mut e.hold else { return false }; let (x, y) = (p.x - d.from.x, p.y - d.from.y); if !d.moved && x.abs() < 5 && y.abs() < 5 { return false; } d.moved = true; let t = GetTickCount64(); if t - d.last < 8 { return false; } d.last = t; follow(d, p); false }
        WM_LBUTTONUP | WM_RBUTTONUP => { if e.hold.as_ref().is_none_or(|d| d.size != (m == WM_RBUTTONUP)) { return false; } let Some(mut d) = e.hold.take() else { return false }; if d.moved { follow(&mut d, p); if !d.size { land(&d, p); } if e.places { bar::look_again(); } } true }
        _ => false,
    }
}
unsafe fn follow(d: &mut Hold, p: POINT) {
    if d.max {
        // Out of full size: the window keeps the place under the mouse, as far as its smaller size allows.
        let mut w: WINDOWPLACEMENT = zeroed(); w.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(d.h, &mut w); let q = w.rcNormalPosition; let (cx, cy) = (q.right - q.left, q.bottom - q.top); let (x, y) = (d.from.x - ((d.from.x - d.r.left) as i64 * cx as i64 / (d.r.right - d.r.left).max(1) as i64) as i32, d.from.y - (d.from.y - d.r.top).min(cy / 2));
        ShowWindowAsync(d.h, SW_RESTORE); d.r = RECT { left: x, top: y, right: x + cx, bottom: y + cy }; d.max = false;
    }
    let (x, y) = (p.x - d.from.x, p.y - d.from.y); let mut r = d.r; if !d.size { r.left += x; r.right += x; r.top += y; r.bottom += y; } else { if d.left { r.left = (r.left + x).min(r.right - 160); } else { r.right = (r.right + x).max(r.left + 160); } if d.top { r.top = (r.top + y).min(r.bottom - 90); } else { r.bottom = (r.bottom + y).max(r.top + 90); } }
    SetWindowPos(d.h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | if d.size { 0 } else { SWP_NOSIZE });
}
/// Let go at the edge of the screen: full size at the top, half at the sides.
unsafe fn land(d: &Hold, p: POINT) {
    let i = area(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)); let (q, w) = (i.rcMonitor, i.rcWork); if GetWindowLongW(d.h, GWL_STYLE) as u32 & WS_THICKFRAME == 0 { return; } let half = (w.right - w.left) / 2;
    if p.y <= q.top { ShowWindowAsync(d.h, SW_MAXIMIZE); } else if p.x <= q.left || p.x >= q.right - 1 { SetWindowPos(d.h, null_mut(), if p.x <= q.left { w.left } else { w.right - half }, w.top, half, w.bottom - w.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); }
}

/// Win+Home: everything but the window in front goes away, and comes back the next time.
pub unsafe fn others(v: &[HWND], front: HWND) {
    let open: Vec<HWND> = v.iter().copied().filter(|&h| h != front && IsIconic(h) == 0).collect(); let e = ex(); if open.is_empty() { for h in core::mem::take(&mut e.others) { if IsIconic(h) != 0 && v.contains(&h) { ShowWindowAsync(h, SW_SHOWNOACTIVATE); } } return; }
    for &h in &open { ShowWindowAsync(h, SW_SHOWMINNOACTIVE); } e.others = open.into_iter().rev().collect();
}

// ------------------------------------------------------------------------------------------------ places
type Place = (RECT, bool);
fn told(p: &Place) -> String { format!("{},{},{},{},{}", p.0.left, p.0.top, p.0.right, p.0.bottom, p.1 as u8) }
unsafe fn place(h: HWND) -> Option<Place> { if IsIconic(h) != 0 || GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME == 0 { return None; } let mut w: WINDOWPLACEMENT = zeroed(); w.length = size_of::<WINDOWPLACEMENT>() as u32; if GetWindowPlacement(h, &mut w) == 0 { return None; } Some((w.rcNormalPosition, w.showCmd == SW_SHOWMAXIMIZED as u32)) }
/// Called with all open windows whenever one comes or goes. The first window of a program goes to where its last one was.
pub unsafe fn places(now: &[(HWND, W)]) {
    let e = ex(); if !e.places { return; } let Some(known) = &mut e.known else { e.known = Some(now.iter().map(|n| (n.0, n.1.clone(), place(n.0))).collect()); return };
    let (gone, mut stay): (Vec<_>, Vec<_>) = core::mem::take(known).into_iter().partition(|k| !now.iter().any(|n| n.0 == k.0)); for k in &mut stay { if let Some(p) = place(k.0) { k.2 = Some(p); } }
    let gone: Vec<(W, Place)> = gone.into_iter().filter_map(|g| Some((g.1, g.2?))).collect(); let new: Vec<&(HWND, W)> = now.iter().filter(|n| !stay.iter().any(|k| k.0 == n.0)).collect();
    if !gone.is_empty() || !new.is_empty() {
        let mut f = ini::load("places.ini"); let of = |x: &(String, W), a: &[u16]| x.1.iter().position(|&c| c == 124).is_some_and(|i| eqi(&x.1[i + 1..], a)); let mut wrote = false;
        for (a, p) in gone { let t = cat(&[&u(&told(&p)), &[124], &a]); if f.iter().any(|x| x.1 == t) { continue; } f.retain(|x| !of(x, &a)); f.push((String::from("at"), t)); wrote = true; } if f.len() > 200 { f.drain(..f.len() - 200); }
        if wrote { let kv: Vec<(&str, W)> = f.iter().map(|x| ("at", x.1.clone())).collect(); ini::save("places.ini", &kv); }
        for n in new { let alone = !stay.iter().any(|k| eqi(&k.1, &n.1)); let mut p = place(n.0); if let (true, Some(was), Some(x)) = (alone, p, f.iter().find(|x| of(x, &n.1))) { let v: Vec<i32> = x.1.split(|&c| c == 44 || c == 124).take(5).map(|t| num(t) as i32).collect(); if v.len() == 5 { let to = (RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] }, v[4] == 1);
                // Not onto a screen that is no longer there.
                if told(&to) != told(&was) && to.0.right > to.0.left && to.0.bottom > to.0.top && !MonitorFromRect(&to.0, MONITOR_DEFAULTTONULL).is_null() { let mut w: WINDOWPLACEMENT = zeroed(); w.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(n.0, &mut w); w.flags = WPF_ASYNCWINDOWPLACEMENT; w.rcNormalPosition = to.0; w.showCmd = if to.1 { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE } as u32; SetWindowPlacement(n.0, &w); p = Some(to); } } }
            stay.push((n.0, n.1.clone(), p)); }
    }
    *known = stay;
}
/// Puts a window somewhere, if that is on a screen that is there.
unsafe fn put(h: HWND, to: &Place) -> bool { if to.0.right <= to.0.left || to.0.bottom <= to.0.top || MonitorFromRect(&to.0, MONITOR_DEFAULTTONULL).is_null() { return false; } let mut w: WINDOWPLACEMENT = zeroed(); w.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(h, &mut w); w.flags = WPF_ASYNCWINDOWPLACEMENT; w.rcNormalPosition = to.0; w.showCmd = if to.1 { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE } as u32; SetWindowPlacement(h, &w) != 0 }
/// `--layout`: tells the taskbar, which knows the windows.
pub unsafe fn layout(keep: bool) { PostMessageW(FindWindowW(uz("FeatherBar").as_ptr(), null()), bar::WM_LAYOUT, keep as usize, 0); }
/// Writes down where all windows are: app, title and place. Returns how many.
pub unsafe fn keep_all(now: &[(HWND, W, W)]) -> usize { let v: Vec<(&str, W)> = now.iter().filter_map(|n| place(n.0).map(|p| ("w", cat(&[&u(&told(&p)), &[124], &n.1, &[124], &n.2])))).collect(); if !v.is_empty() { ini::save("layout.ini", &v); } v.len() }
/// Puts them back: the window with the same title first, else another one of that program.
pub unsafe fn put_all(now: &[(HWND, W, W)]) -> Option<usize> {
    let f = ini::load("layout.ini"); if f.is_empty() { return None; } let mut left: Vec<&(HWND, W, W)> = now.iter().collect(); let mut n = 0; let all: Vec<Vec<&[u16]>> = f.iter().map(|x| x.1.splitn(3, |&c| c == 124).collect()).collect();
    for exact in [true, false] { for (i, x) in all.iter().enumerate() { let [p, app, title] = x[..] else { continue }; if !exact && now.iter().any(|w| eqi(&w.1, app) && w.2 == title && !left.iter().any(|l| l.0 == w.0)) && all[..i].iter().all(|y| y[1..] != x[1..]) { continue; } let Some(k) = left.iter().position(|w| eqi(&w.1, app) && (!exact || w.2 == title)) else { continue };
        let v: Vec<i32> = p.split(|&c| c == 44).map(|t| num(t) as i32).collect(); if v.len() != 5 { continue; } let w = left.remove(k); n += put(w.0, &(RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] }, v[4] == 1)) as usize; } } Some(n)
}

// ------------------------------------------------------------------------------------------------ microphone and camera
/// Windows writes down which program uses them. It tells when that changes, so nothing is read before then.
struct Sense { key: windows_sys::Win32::System::Registry::HKEY, event: HANDLE, used: Vec<(bool, W)> }
static mut SENSE: Option<Sense> = None;
const STORE: &str = if TEST { "Software\\FeatherTest\\ConsentStore" } else { "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore" };
unsafe fn in_use() -> Vec<(bool, W)> {
    use windows_sys::Win32::System::Registry::*; let mut v = vec![];
    for (cam, kind) in [(false, "microphone"), (true, "webcam")] { for deep in ["", "\\NonPackaged"] {
        let root = format!("{}\\{}{}", STORE, kind, deep); let mut k = null_mut(); if RegOpenKeyExW(HKEY_CURRENT_USER, uz(&root).as_ptr(), 0, KEY_READ, &mut k) != 0 { continue; } let mut i = 0;
        loop { let mut b = [0u16; 260]; let mut n = 260; if RegEnumKeyExW(k, i, b.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut()) != 0 { break; } i += 1; let time = |t: &str| { let (mut x, mut n) = (0u64, 8u32); if RegGetValueW(k, b.as_ptr(), uz(t).as_ptr(), RRF_RT_REG_QWORD, null_mut(), &mut x as *mut _ as _, &mut n) == 0 { Some(x) } else { None } };
            if time("LastUsedTimeStart").is_some_and(|t| t > 0) && time("LastUsedTimeStop") == Some(0) { let name: W = b[..n as usize].iter().map(|&c| if c == 35 { 92 } else { c }).collect(); let name = if deep.is_empty() { let n = name.split(|&c| c == 95).next().unwrap_or(&name); n.rsplit(|&c| c == 46).next().unwrap_or(n).to_vec() } else { let b = base(&name); if is(ext(b), "exe") { b[..b.len() - 4].to_vec() } else { b.to_vec() } }; if !name.is_empty() { v.push((cam, name)); } } }
        RegCloseKey(k);
    } } v
}
/// What began to use the microphone (false) or camera (true) since it was last asked.
pub unsafe fn sensed(on: bool) -> Option<(bool, W)> {
    use windows_sys::Win32::System::{Registry::*, Threading::*}; let s = &mut *(&raw mut SENSE); if !on { if let Some(s) = s.take() { RegCloseKey(s.key); CloseHandle(s.event); } return None; }
    let told = |s: &Sense| RegNotifyChangeKeyValue(s.key, 1, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, s.event, 1);
    let Some(s) = s else { let mut k = null_mut(); if RegOpenKeyExW(HKEY_CURRENT_USER, uz(STORE).as_ptr(), 0, KEY_READ | KEY_NOTIFY, &mut k) != 0 { return None; } let n = Sense { key: k, event: CreateEventW(null(), 0, 0, null()), used: in_use() }; told(&n); *s = Some(n); return None };
    if WaitForSingleObject(s.event, 0) != WAIT_OBJECT_0 { return None; } told(s); let now = in_use(); let new = now.iter().find(|n| !s.used.contains(n)).cloned(); s.used = now; new
}
/// Who uses them right now, for the hint at the clock.
pub unsafe fn listening() -> String { (*(&raw const SENSE)).as_ref().map_or(String::new(), |s| s.used.iter().map(|x| format!("\n{}: {}", if x.0 { "Camera" } else { "Microphone" }, String::from_utf16_lossy(&x.1))).collect()) }
pub fn forget() { ini::save("places.ini", &[]); }
/// Runs one of Feather's own windows.
pub unsafe fn open(what: &str) { if !done(&format!("me {}", what)) { shell::me(what); } }
