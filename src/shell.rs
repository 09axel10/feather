//! Running without Explorer: asks it to exit, hosts the tray icons itself, and always brings Explorer back afterwards.
//! Nothing here changes what Windows starts at sign-in: Windows' own shell setting is never touched.
use crate::{bar, rt::*};
use windows_sys::Win32::{Foundation::*, System::{DataExchange::COPYDATASTRUCT, LibraryLoader::*, SystemInformation::*, Threading::*}, UI::WindowsAndMessaging::*};

pub unsafe fn launch(l: &mut [u16]) -> bool { let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed(); let ok = CreateProcessW(null(), l.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi) != 0; if ok { AllowSetForegroundWindow(pi.dwProcessId); CloseHandle(pi.hThread); CloseHandle(pi.hProcess); } ok }
pub unsafe fn me(args: &str) -> bool { launch(&mut cat(&[&[34], &exe(), &u(&format!("\" {}", args)), &[0]])) }
unsafe fn find(c: &str) -> HWND { FindWindowW(uz(c).as_ptr(), null()) }
/// True while Feather, not Explorer, is the shell.
pub fn active() -> bool { unsafe { !find("FeatherTray").is_null() } }
unsafe fn gone(c: &str, ms: u64) -> bool { let t = GetTickCount64(); while !find(c).is_null() { if GetTickCount64() - t > ms { return false; } Sleep(50); } true }
unsafe fn owner(h: HWND) -> u32 { let mut p = 0; GetWindowThreadProcessId(h, &mut p); p }

/// True if this process now holds `what`, for as long as it runs. Waits up to `ms` for one that is just ending.
/// Windows alone can't tell: two that start at the same moment both see none. The settings folder keeps users and tests apart.
pub unsafe fn only(what: &str, ms: u32) -> bool { let mut n = u(what); n.extend(env("APPDATA").iter().map(|&c| if c == 92 { 47 } else { c })); let m = CreateMutexW(null(), 0, z(&n).as_ptr()); m.is_null() || WaitForSingleObject(m, ms) != WAIT_TIMEOUT }

/// When the user signed in, or 0 if Windows won't say.
unsafe fn signed_in() -> u64 {
    let m = LoadLibraryExW(uz("wtsapi32.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return 0; }
    let (Some(ask), Some(free)) = (GetProcAddress(m, b"WTSQuerySessionInformationW\0".as_ptr()), GetProcAddress(m, b"WTSFreeMemory\0".as_ptr())) else { return 0 };
    let ask: unsafe extern "system" fn(HANDLE, u32, i32, *mut *mut u8, *mut u32) -> i32 = core::mem::transmute(ask); let free: unsafe extern "system" fn(*mut u8) = core::mem::transmute(free);
    // 24: WTSSessionInfo, a WTSINFOW of 216 bytes with the time at 200.
    let (mut p, mut n) = (null_mut(), 0); if ask(null_mut(), u32::MAX, 24, &mut p, &mut n) == 0 || p.is_null() { return 0; } let t = if n >= 216 { (p.add(200) as *const u64).read_unaligned() } else { 0 }; free(p); t
}
/// How old, in milliseconds, an Explorer that started `after` sign-in must be before it is asked to leave. At sign-in it starts the user's own
/// programs and needs its time; one that was started later, such as when Feather restarts, only has to be up.
pub fn patience(after: Option<u64>) -> u64 { if after.is_some_and(|ms| ms > 180_000) { 8_000 } else { 60_000 } }
/// `--shell`: starts shell mode as a child of Explorer, so it does not end with whatever program or terminal started it.
pub unsafe fn enter() {
    let tray = find("Shell_TrayWnd"); if active() || !only("FeatherEnter", 0) { return; }
    let ours = find("FeatherBar"); if !ours.is_null() { PostMessageW(ours, WM_CLOSE, 0, 0); gone("FeatherBar", 5000); }
    let p = if tray.is_null() { null_mut() } else { OpenProcess(PROCESS_CREATE_PROCESS | PROCESS_QUERY_LIMITED_INFORMATION, 0, owner(tray)) };
    if p.is_null() { me("--shell-run"); return; }
    // Right after sign-in Explorer is still starting the user's own programs; let it finish that first.
    let (mut c, mut e, mut k, mut us, mut now): (FILETIME, FILETIME, FILETIME, FILETIME, FILETIME) = zeroed(); let t = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    if GetProcessTimes(p, &mut c, &mut e, &mut k, &mut us) != 0 { GetSystemTimeAsFileTime(&mut now); let age = t(&now).saturating_sub(t(&c)) / 10_000; let on = signed_in(); let wait = patience(if on == 0 || on > t(&now) { None } else { Some(t(&c).saturating_sub(on) / 10_000) }); if age < wait { me("--bar"); Sleep((wait - age) as u32); let b = find("FeatherBar"); if b.is_null() { return; } PostMessageW(b, WM_CLOSE, 0, 0); gone("FeatherBar", 5000); } }
    let mut n = 0; InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut n); let mut b = vec![0u64; n / 8 + 1]; let l = b.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    let mut si: STARTUPINFOEXW = zeroed(); si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed(); let mut line = cat(&[&[34], &exe(), &u("\" --shell-run"), &[0]]);
    let ok = InitializeProcThreadAttributeList(l, 1, 0, &mut n) != 0 && UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize, &p as *const _ as _, 8, null_mut(), null()) != 0
        && { si.lpAttributeList = l; CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 0, EXTENDED_STARTUPINFO_PRESENT, null(), null(), &si.StartupInfo, &mut pi) != 0 };
    if !ok { me("--bar"); }
}

/// Whether a window still answers. Explorer sometimes gets stuck while it closes; everything that talks to its taskbar then waits with it.
unsafe fn answers(h: HWND) -> bool { let mut r = 0; SendMessageTimeoutW(h, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 4000, &mut r) != 0 }
/// Ends an Explorer whose taskbar has not answered twice in a row. Exit code 1 tells Windows not to start it again.
unsafe fn unstick() -> bool {
    let t = find("Shell_TrayWnd"); if t.is_null() || owner(t) == GetCurrentProcessId() || answers(t) { return false; } Sleep(1500); if IsWindow(t) != 0 && answers(t) { return false; }
    let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, owner(t)); if p.is_null() { return false; } let mut b = [0u16; 512]; let mut n = 512;
    let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) != 0 && is(base(cut(&b)), "explorer.exe") && TerminateProcess(p, 1) != 0 && WaitForSingleObject(p, 5000) == WAIT_OBJECT_0; CloseHandle(p); if ok { log("Explorer was stuck and has been ended."); } ok
}
/// Asks Explorer to exit the way its own "Exit Explorer" command does. False if it is busy or refuses.
/// Sometimes it closes its taskbar and desktop but then hangs on to its memory; only then is the empty process ended.
pub unsafe fn take_over() -> bool {
    let tray = find("Shell_TrayWnd"); if tray.is_null() { return true; } let pid = owner(tray);
    unsafe extern "system" fn copying(h: HWND, l: LPARAM) -> i32 { let mut b = [0u16; 40]; let n = GetClassNameW(h, b.as_mut_ptr(), 40); if is(&b[..n as usize], "operationstatuswindow") && IsWindowVisible(h) != 0 && owner(h) == *(l as *const u32) { *(l as *mut u32) = 0; return 0; } 1 }
    let mut busy = pid; EnumWindows(Some(copying), &mut busy as *mut _ as isize);
    if busy == 0 { crate::helper::message("Windows is still copying files. Try again when that has finished."); return false; }
    let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); if p.is_null() { return false; }
    let mut b = [0u16; 512]; let mut n = 512; QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n); if !is(base(cut(&b)), "explorer.exe") { CloseHandle(p); return false; }
    PostMessageW(tray, WM_USER + 436, 0, 0); let mut ok = WaitForSingleObject(p, 8000) == WAIT_OBJECT_0;
    // Exit code 1 tells Windows not to start it again.
    if !ok && find("Shell_TrayWnd").is_null() { TerminateProcess(p, 1); ok = WaitForSingleObject(p, 3000) == WAIT_OBJECT_0; }
    if !ok { ok = unstick(); }
    CloseHandle(p); ok && gone("Shell_TrayWnd", 1000)
}

/// The folder an explorer.exe command line asks for: "path", "/e,path" or "/select,file" (then the folder it is in).
fn wanted(line: &[u16]) -> Option<W> {
    let l = if line.first() == Some(&34) { let i = line[1..].iter().position(|&c| c == 34)?; &line[i + 2..] } else { let i = line.iter().position(|&c| c == 32)?; &line[i..] };
    let mut l: W = l.iter().copied().filter(|&c| c != 34).skip_while(|&c| c == 32).collect(); while l.last() == Some(&32) { l.pop(); }
    let mut select = false; while l.first() == Some(&47) { let i = l.iter().position(|&c| c == 44)?; select |= is(&l[1..i], "select"); l = l[i + 1..].iter().copied().skip_while(|&c| c == 32).collect(); }
    if l.get(1) != Some(&58) && !l.starts_with(&[92, 92]) { return None; } Some(if select { parent(&l) } else { l })
}
unsafe fn command_line(p: HANDLE) -> W {
    let Some(f) = GetProcAddress(GetModuleHandleW(uz("ntdll.dll").as_ptr()), b"NtQueryInformationProcess\0".as_ptr()) else { return vec![] }; let f: unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32 = core::mem::transmute(f);
    // 60: ProcessCommandLineInformation, a UNICODE_STRING followed by its text.
    let mut b = vec![0u64; 8200]; let mut n = 0; if f(p, 60, b.as_mut_ptr() as _, 65_600, &mut n) < 0 { return vec![]; } let s = &*(b.as_ptr() as *const (u16, u16, *const u16)); if s.2.is_null() { vec![] } else { core::slice::from_raw_parts(s.2, s.0 as usize / 2).to_vec() }
}
/// Posted to the taskbar when an uninvited Explorer has been dealt with (wparam: 1 = it is gone, 0 = gave up).
pub const WM_ALONE: u32 = WM_APP + 24;
/// Any program may start explorer.exe, which then sets itself up as the shell again. Closes it and opens the folder it was meant to show.
pub unsafe fn intruder(main: HWND) {
    static mut BUSY: bool = false; static mut TIMES: [u64; 4] = [0; 4]; if BUSY { return; }
    let mut t = null_mut(); loop { t = FindWindowExW(null_mut(), t, uz("Shell_TrayWnd").as_ptr(), null()); if t.is_null() { return; } if owner(t) != GetCurrentProcessId() { break; } }
    // Something that keeps starting it wins: better two taskbars than a fight.
    let now = GetTickCount64(); if TIMES[0] != 0 && now - TIMES[0] < 300_000 { return; } TIMES = [TIMES[1], TIMES[2], TIMES[3], now]; BUSY = true; let (pid, m) = (owner(t), main as usize);
    spawn(move || {
        let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); let mut b = [0u16; 512]; let mut n = 512; let mut ok = false;
        if !p.is_null() && QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) != 0 && is(base(cut(&b)), "explorer.exe") {
            let want = wanted(&command_line(p)); TerminateProcess(p, 1); ok = WaitForSingleObject(p, 5000) == WAIT_OBJECT_0;
            if ok { let mut l = match want { Some(f) => cat(&[&[34], &exe(), &u("\" \""), &f, &[34, 0]]), None => cat(&[&[34], &exe(), &[34, 0]]) }; launch(&mut l); }
        }
        CloseHandle(p); BUSY = false; PostMessageW(m as HWND, WM_ALONE, ok as usize, 0);
    });
}

/// `--guard <pid>`: waits next to the taskbar. If that ends, crashes or hangs, the normal Windows shell is put back.
pub unsafe fn guard(pid: u32) {
    let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); let (mut stuck, mut alone, mut calls, t0) = (0, false, 0u32, GetTickCount64());
    // Every 15 seconds is enough while all is well. After a first missed answer it asks more often, so help comes as soon as ever.
    while !p.is_null() && WaitForSingleObject(p, if stuck > 0 || calls < 2 { 4000 } else { 15_000 }) == WAIT_TIMEOUT {
        calls += 1; if calls == 2 { calm(); }
        let w = find("FeatherBar"); if w.is_null() || owner(w) != pid { continue; } alone = active();
        let mut r = 0; if SendMessageTimeoutW(w, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 4000, &mut r) == 0 { stuck += 1; } else { stuck = 0; } if stuck >= 4 { TerminateProcess(p, 1); }
    }
    if GetSystemMetrics(SM_SHUTTINGDOWN) != 0 { return; }
    let mut code = 0; if p.is_null() || GetExitCodeProcess(p, &mut code) == 0 { code = 0; }
    if code == 0 { log("Taskbar closed."); restore(); return; }
    let why = if stuck >= 4 { u("it stopped responding") } else if code >> 24 == 0x0F { u(&format!("internal error {:06x}", code & 0xff_ffff)) } else { u(&format!("ended with code {:08x}", code)) };
    // Started again only if it had been working for a while; a second end soon after brings Windows back.
    let long = if cfg!(feature = "hidden-desktop-tests") && !env("FEATHER_SOON").is_empty() { 2000 } else { 60_000 };
    let mut again = GetTickCount64() - t0 > long;
    if again { me(if alone { "--shell-run" } else { "--bar" }); let t = GetTickCount64(); while find("FeatherBar").is_null() { if GetTickCount64() - t > 8000 { again = false; break; } Sleep(50); } }
    log(&format!("Taskbar stopped: {}. {}", String::from_utf16_lossy(&why), if again { "Started again." } else { "Back to Windows." }));
    if !again { restore(); }
}
/// Adds a line to `log.txt`, which keeps the latest 16 KB. Only ever says what happened to Feather itself.
unsafe fn log(what: &str) {
    let p = join(&env("APPDATA"), &u("Feather\\log.txt")); let mut b = crate::fs::read(&p, 1 << 16).unwrap_or_default(); if b.len() > 16_000 { let n = b.len() - 8000; let n = n + b[n..].iter().position(|&c| c == 10).map_or(0, |i| i + 1); b.drain(..n); }
    let mut t: SYSTEMTIME = zeroed(); GetLocalTime(&mut t); b.extend_from_slice(format!("{}-{:02}-{:02} {:02}:{:02}:{:02}  {}\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, what).as_bytes());
    // Someone may be reading it just now.
    for _ in 0..20 { if crate::fs::write(&p, &b) { break; } Sleep(50); }
}
/// Brings the Windows desktop and taskbar back, whatever state things are in.
pub unsafe fn restore() {
    crate::desks::rescue(); unstick();
    let d = find("FeatherDesktop"); if !d.is_null() { PostMessageW(d, WM_CLOSE, 0, 0); gone("FeatherDesktop", 3000); }
    bar::windows_bars(true); bar::give_back(); if cfg!(feature = "hidden-desktop-tests") { crate::ini::save("restored.ini", &[("ok", u("1"))]); return; }
    // `--bar-stop` and the guard both get here, and Windows often restarts Explorer by itself. A start too many opens a stray folder window.
    let m = CreateMutexW(null(), 0, uz("FeatherRestore").as_ptr()); WaitForSingleObject(m, 40_000);
    let t = GetTickCount64(); while find("Shell_TrayWnd").is_null() && GetTickCount64() - t < 3000 { Sleep(100); }
    for _ in 0..5 { if !find("Shell_TrayWnd").is_null() { break; } let mut b = join(&env("WINDIR"), &uz("explorer.exe")); launch(&mut b); let t = GetTickCount64(); while find("Shell_TrayWnd").is_null() && GetTickCount64() - t < 6000 { Sleep(200); } }
    ReleaseMutex(m); CloseHandle(m);
}
/// `--bar-stop`: from any state back to the Windows taskbar.
pub unsafe fn stop() { let w = find("FeatherBar"); if !w.is_null() { PostMessageW(w, WM_CLOSE, 0, 0); gone("FeatherBar", 5000); } restore(); }

/// Registers `h` as the shell's desktop window, so that programs starting explorer.exe get a folder window and not a second shell.
pub unsafe fn claim(h: HWND) { if let Some(f) = GetProcAddress(GetModuleHandleW(uz("user32.dll").as_ptr()), b"SetShellWindow\0".as_ptr()) { core::mem::transmute::<_, unsafe extern "system" fn(HWND) -> i32>(f)(h); } }
/// Session-wide settings a shell is expected to make: minimized windows disappear, and the bar's strip stays free.
pub unsafe fn metrics() { if cfg!(feature = "hidden-desktop-tests") { return; } let mut m: MINIMIZEDMETRICS = zeroed(); m.cbSize = size_of::<MINIMIZEDMETRICS>() as u32; SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, m.cbSize, &mut m as *mut _ as _, 0); m.iArrange |= ARW_HIDE as i32; SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, m.cbSize, &mut m as *mut _ as _, 0); }
pub unsafe fn work_area(r: &RECT) { if cfg!(feature = "hidden-desktop-tests") { return; } SystemParametersInfoW(SPI_SETWORKAREA, 0, r as *const _ as _, 0); SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, SPI_SETWORKAREA as usize, 0); }

// ---------------------------------------------------------------- notification area
pub struct Icon { h: HWND, id: u32, guid: Vec<u8>, msg: u32, pub icon: HICON, pub tip: W, hidden: bool, ver: u32 }
static mut ICONS: Vec<Icon> = vec![];
static mut MAIN: HWND = null_mut();
/// Posted to the taskbar: the icons changed. / A balloon arrived (lparam: Box<Toast>).
pub const WM_ICONS: u32 = WM_APP + 20;
pub const WM_TOAST: u32 = WM_APP + 21;
pub struct Toast { pub title: W, pub text: W, pub from: usize }

/// Icons to show, dropping those of programs that have gone.
pub unsafe fn icons() -> Vec<usize> { ICONS.retain(|i| { let ok = IsWindow(i.h) != 0; if !ok { DestroyIcon(i.icon); } ok }); ICONS.iter().enumerate().filter(|(_, i)| !i.hidden && !i.icon.is_null()).map(|(k, _)| k).collect() }
pub unsafe fn icon(i: usize) -> Option<&'static Icon> { ICONS.get(i) }
/// Passes a mouse message on to the icon's program in the form it asked for.
pub unsafe fn mouse(i: usize, m: u32) {
    let Some(t) = ICONS.get(i) else { return }; AllowSetForegroundWindow(owner(t.h)); let mut p = zeroed(); GetCursorPos(&mut p);
    let send = |e: u32| { if t.ver >= 4 { PostMessageW(t.h, t.msg, (p.x as u16 as usize) | (p.y as u16 as usize) << 16, ((e & 0xffff) | (t.id & 0xffff) << 16) as isize); } else { PostMessageW(t.h, t.msg, t.id as usize, e as isize); } };
    send(m); if t.ver >= 3 { if m == WM_LBUTTONUP { send(WM_USER); } if m == WM_RBUTTONUP { send(WM_CONTEXTMENU); } }
}
pub unsafe fn toast_clicked(h: usize) { if let Some(i) = ICONS.iter().position(|t| t.h as usize == h) { mouse(i, WM_USER + 5); } }

unsafe fn notify(b: &[u8]) -> isize {
    let g = |i: usize| b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])); let s = |i: usize, n: usize| -> W { let v: W = b.get(i..(i + n * 2).min(b.len())).unwrap_or(&[]).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(); cut(&v).to_vec() };
    // Header (signature, message), then NOTIFYICONDATAW with 32-bit handles, whatever the sender's own size.
    let (op, d) = (g(4), 8); if b.len() < d + 24 { return 0; } let (h, id, flags) = (g(d + 4) as i32 as isize as HWND, g(d + 8), g(d + 12)); let guid = if flags & 0x20 != 0 { b.get(d + 936..d + 952).unwrap_or(&[]).to_vec() } else { vec![] };
    let at = ICONS.iter().position(|i| if guid.is_empty() { i.h == h && i.id == id } else { i.guid == guid });
    match (op, at) {
        (2, Some(i)) => { let t = ICONS.remove(i); DestroyIcon(t.icon); }
        (4, Some(i)) => { ICONS[i].ver = g(d + 800); return 1; }
        (3, _) => return 1,
        (0, _) | (1, Some(_)) => {
            if IsWindow(h) == 0 { return 0; }
            let i = at.unwrap_or_else(|| { ICONS.push(Icon { h, id, guid, msg: 0, icon: null_mut(), tip: vec![], hidden: false, ver: 0 }); ICONS.len() - 1 }); let t = &mut ICONS[i]; t.h = h; t.id = id;
            if flags & 1 != 0 { t.msg = g(d + 16); }
            if flags & 2 != 0 { let n = CopyIcon(g(d + 20) as i32 as isize as HICON); if !n.is_null() || g(d + 20) == 0 { DestroyIcon(t.icon); t.icon = n; } }
            if flags & 4 != 0 { t.tip = s(d + 24, 128); }
            if flags & 8 != 0 && g(d + 284) & 1 != 0 { t.hidden = g(d + 280) & 1 != 0; }
            if flags & 16 != 0 { let text = s(d + 288, 256); if !text.is_empty() { let p = Box::into_raw(Box::new(Toast { title: s(d + 804, 64), text, from: h as usize })); if PostMessageW(MAIN, WM_TOAST, 0, p as isize) == 0 { drop(Box::from_raw(p)); } } }
        }
        _ => return 0,
    }
    PostMessageW(MAIN, WM_ICONS, 0, 0); 1
}
unsafe extern "system" fn tray(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_COPYDATA && l != 0 { let c = &*(l as *const COPYDATASTRUCT); if c.dwData == 1 && !c.lpData.is_null() { return notify(core::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize)); } return 0; }
    DefWindowProcW(h, m, w, l)
}
/// Creates the window programs look for when they add a tray icon, and invites those already running to add theirs again.
pub unsafe fn host(main: HWND, r: &RECT) -> HWND {
    MAIN = main; for c in ["Shell_TrayWnd", "TrayNotifyWnd", "FeatherTray"] { let n = uz(c); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(tray); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = n.as_ptr(); RegisterClassW(&wc); }
    let (w, g) = (r.right - r.left, r.bottom - r.top); let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, uz("Shell_TrayWnd").as_ptr(), null(), WS_POPUP, r.left, r.top, w, g, null_mut(), null_mut(), null_mut(), null());
    CreateWindowExW(0, uz("TrayNotifyWnd").as_ptr(), null(), WS_CHILD, w / 2, 0, w / 2, g, h, null_mut(), null_mut(), null()); CreateWindowExW(WS_EX_TOOLWINDOW, uz("FeatherTray").as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null());
    ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, null_mut()); SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(uz("TaskbarCreated").as_ptr()), 0, 0); h
}
