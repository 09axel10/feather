//! Apps from the Store while Feather is the shell. Most are ordinary programs in a package and only need another way to start. A few (Settings, the Store,
//! Windows Security) are drawn by Explorer itself: for those Explorer runs under Feather's taskbar until they are closed, and leaves again.
use crate::{bar, rt::*, settings::done, shell};
use windows_sys::Win32::{Foundation::*, Graphics::Dwm::*, Storage::Packaging::Appx::*, System::{Com::*, SystemInformation::GetTickCount64, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}};

const TEST: bool = cfg!(feature = "hidden-desktop-tests");
/// Whether the program `id` of a package manifest is drawn by Explorer: it has neither of the marks of an ordinary program.
pub fn hosted(manifest: &str, id: &str) -> bool {
    let mut t = manifest; while let Some(i) = t.find("<Application ") { t = &t[i..]; let tag = &t[..t.find('>').unwrap_or(t.len())]; t = &t[tag.len()..]; let has = |name: &str, what: &str| tag.find(&format!(" {}=\"", name)).map(|i| &tag[i + name.len() + 3..]).and_then(|v| v.split('"').next()).is_some_and(|v| v.eq_ignore_ascii_case(what));
        if has("Id", id) { return !(has("EntryPoint", "Windows.FullTrustApplication") || has("uap10:TrustLevel", "mediumIL") || has("uap10:RuntimeBehavior", "packagedClassicApp") || has("uap10:RuntimeBehavior", "win32App")); } } false
}
/// Folder of the package an app id ("family!app") belongs to.
unsafe fn folder(id: &[u16]) -> Option<W> {
    let f = z(&id[..id.iter().position(|&c| c == 33)?]); let (mut n, mut len) = (0u32, 0u32); GetPackagesByPackageFamily(f.as_ptr(), &mut n, null_mut(), &mut len, null_mut()); if n == 0 || len == 0 { return None; } let mut names = vec![null_mut::<u16>(); n as usize]; let mut b = vec![0u16; len as usize];
    if GetPackagesByPackageFamily(f.as_ptr(), &mut n, names.as_mut_ptr(), &mut len, b.as_mut_ptr()) != 0 || n == 0 { return None; } let mut p = vec![0u16; 1024]; let mut l = 1024; if GetPackagePathByFullName(names[0], &mut l, p.as_mut_ptr()) != 0 { return None; } Some(cut(&p).to_vec())
}
unsafe fn needs(id: &[u16]) -> bool { let Some(d) = folder(id) else { return false }; let Some(b) = crate::fs::read(&join(&d, &u("AppxManifest.xml")), 1 << 20) else { return false }; let at = id.iter().position(|&c| c == 33).unwrap_or(0); hosted(&String::from_utf8_lossy(&b), &String::from_utf16_lossy(&id[at + 1..])) }
/// The packaged app behind "shell:AppsFolder\\family!app", an address such as ms-settings:, or a file.
unsafe fn app(what: &[u16]) -> Option<(W, bool)> {
    let pre = u(crate::start::APPS); if what.len() > pre.len() && eqi(&what[..pre.len()], &pre) { let id = what[pre.len()..].to_vec(); return if id.contains(&33) { Some((id, true)) } else { None }; }
    let key = match what.iter().position(|&c| c == 58) { Some(i) if i > 1 => what[..i].to_vec(), _ => { let b = base(what); let i = b.iter().rposition(|&c| c == 46)?; b[i..].to_vec() } };
    let mut b = [0u16; 300]; let mut n = 300; if AssocQueryStringW(0, 21, z(&key).as_ptr(), null(), b.as_mut_ptr(), &mut n) != 0 { return None; } let id = cut(&b).to_vec(); if id.contains(&33) { Some((id, false)) } else { None }
}
/// Starts a packaged app the direct way; the usual one waits for Explorer.
unsafe fn start(id: &[u16]) -> Option<u32> {
    let mut p: P = null_mut(); if CoCreateInstance(&guid(0x45ba127d, 0x10a8, 0x46ea, [0x8a, 0xb7, 0x56, 0xea, 0x90, 0x78, 0x94, 0x3c]), null_mut(), CLSCTX_INPROC_SERVER, &guid(0x2e941141, 0x7f97, 0x4756, [0xba, 0x1d, 0x9d, 0xec, 0xde, 0x89, 0x4a, 0x3d]), &mut p) < 0 || p.is_null() { return None; }
    let mut pid = 0; let r = vt::<unsafe extern "system" fn(P, *const u16, *const u16, i32, *mut u32) -> i32>(p, 3)(p, z(id).as_ptr(), null(), 0, &mut pid); vt::<unsafe extern "system" fn(P) -> u32>(p, 2)(p); if r < 0 { None } else { Some(pid) }
}
/// For the helper, before it opens `what`: true when it was dealt with here. Changes nothing while Explorer runs.
pub unsafe fn open(what: &[u16]) -> bool {
    if !shell::active() || what.contains(&34) { return false; } let Some((id, direct)) = app(what) else { return false };
    if needs(&id) { if !done(&format!("guest {}", String::from_utf16_lossy(what))) { shell::me(&format!("--guest \"{}\"", String::from_utf16_lossy(what))); } return true; }
    direct && (done(&format!("direct {}", String::from_utf16_lossy(&id))) || { AllowSetForegroundWindow(ASFW_ANY); start(&id).is_some() })
}

// ------------------------------------------------------------------------------------------------ Explorer as a guest
unsafe fn find(c: &str) -> HWND { FindWindowW(uz(c).as_ptr(), null()) }
unsafe fn until(ms: u64, f: impl Fn() -> bool) -> bool { let t = GetTickCount64(); while !f() { if GetTickCount64() - t > ms { return false; } Sleep(60); } true }
/// Windows that end with Explorer: those of hosted apps, also on other desktops, and Explorer's own folders.
unsafe fn open_windows(folders: bool) -> usize {
    struct C { n: usize, desks: P, folders: bool }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 {
        let c = &mut *(l as *mut C); if IsWindowVisible(h) == 0 { return 1; } let mut b = [0u16; 64]; let n = GetClassNameW(h, b.as_mut_ptr(), 64) as usize; let k = &b[..n]; if !is(k, "applicationframewindow") && !(c.folders && is(k, "cabinetwclass")) { return 1; }
        // A closed app leaves its frame behind, hidden by Windows and on no desktop.
        let mut v = 0u32; DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut v as *mut _ as _, 4); if v != 0 { let mut g: windows_sys::core::GUID = zeroed(); if c.desks.is_null() || vt::<unsafe extern "system" fn(P, HWND, *mut windows_sys::core::GUID) -> i32>(c.desks, 4)(c.desks, h, &mut g) < 0 || g.data1 == 0 { return 1; } } c.n += 1; 1
    }
    let mut c = C { n: 0, desks: null_mut(), folders }; CoCreateInstance(&guid(0xaa509086, 0x5ca9, 0x4c25, [0x8f, 0x95, 0x58, 0x9d, 0x3c, 0x07, 0xb4, 0x8a]), null_mut(), CLSCTX_INPROC_SERVER, &guid(0xa5cd92ff, 0x29be, 0x454c, [0x8d, 0x04, 0xd8, 0x28, 0x79, 0xfb, 0x3f, 0x1b]), &mut c.desks); EnumWindows(Some(each), &mut c as *mut _ as isize); if !c.desks.is_null() { vt::<unsafe extern "system" fn(P) -> u32>(c.desks, 2)(c.desks); } c.n
}
unsafe fn show(what: &[u16]) -> bool { if let Some((id, true)) = app(what) { return start(&id).is_some(); } let w = z(what); let mut e: SHELLEXECUTEINFOW = zeroed(); e.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32; e.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI; e.lpFile = w.as_ptr(); e.nShow = SW_SHOWNORMAL; ShellExecuteExW(&mut e) != 0 }
/// `--guest <what>`: Explorer back, Feather's taskbar over it, the app, and once that is closed Feather alone again.
pub unsafe fn run(what: &[u16]) {
    if TEST { return; } CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    // A second app while the first one is on its way or open: the first one keeps watch.
    if !shell::only("FeatherGuest", 0) { until(30_000, || !shell::active() && !find("Shell_TrayWnd").is_null() && !find("FeatherBar").is_null()); show(what); return; }
    // With Explorer there anyway, nothing has to be put back afterwards.
    if !shell::active() { show(what); return; }
    {
        // Holding this keeps the guard from starting a second Explorer.
        let m = CreateMutexW(null(), 0, uz("FeatherRestore").as_ptr()); WaitForSingleObject(m, 10_000);
        PostMessageW(find("FeatherBar"), WM_CLOSE, 0, 0); until(6000, || find("FeatherBar").is_null()); let d = find("FeatherDesktop"); if !d.is_null() { PostMessageW(d, WM_CLOSE, 0, 0); until(3000, || find("FeatherDesktop").is_null()); }
        // Windows often starts it by itself; a second start would only open a folder window.
        if !until(3000, || !find("Shell_TrayWnd").is_null()) { shell::launch(&mut join(&env("WINDIR"), &uz("explorer.exe"))); } let up = until(15_000, || !find("Shell_TrayWnd").is_null()); ReleaseMutex(m); CloseHandle(m); if !up { return; }
        shell::me("--bar"); until(8000, || !find("FeatherBar").is_null()); PostMessageW(find("FeatherBar"), bar::WM_SAY, 11, 0);
    }
    // Explorer needs a moment before it can show apps. One that was started too early runs without a window until it is asked again.
    let mut came = false; for _ in 0..8 { came = show(what) && until(3000, || open_windows(false) > 0); if came { break; } Sleep(300); } let mut none = 0;
    while none < 4 { Sleep(1000); if open_windows(true) > 0 { none = 0; } else { none += 1; } }
    // The user may have gone back to Windows, or to Feather, in the meantime.
    if !find("FeatherBar").is_null() && !shell::active() { shell::me("--shell"); } if !came { crate::helper::message("This app did not open. Windows did not say why."); }
}
