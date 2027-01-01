//! Installer and uninstaller. The setup program is feather.exe itself under a name with "setup" in it: it copies itself to the
//! user's own programs folder, so no administrator rights are needed and nothing outside this account changes.
use crate::{rt::*, shell, shellreg, wm};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, LibraryLoader::*, Registry::*, Threading::*}, UI::{Controls::*, Shell::*, WindowsAndMessaging::*}};
use windows_sys::core::GUID;

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Feather";
/// What people see; files, folders and settings keep the short name, so that older versions can be updated.
const NAME: &str = "Feather By Bori3Design";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const LINK: GUID = guid(0x00021401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_LINK: GUID = guid(0x000214F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_FILE: GUID = guid(0x0000010B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

fn dir() -> W { join(&env("LOCALAPPDATA"), &u("Programs\\Feather")) }
/// Where the shortcut goes, and where versions before 0.3.0 put it.
unsafe fn shortcut() -> [W; 2] {
    let mut b = [0u16; 260]; let programs = if cfg!(feature = "hidden-desktop-tests") || SHGetFolderPathW(null_mut(), CSIDL_PROGRAMS as i32, null_mut(), 0, b.as_mut_ptr()) < 0 { join(&env("APPDATA"), &u("Microsoft\\Windows\\Start Menu\\Programs")) } else { cut(&b).to_vec() };
    [join(&programs, &u(&format!("{}.lnk", NAME))), join(&programs, &u("Feather.lnk"))]
}
/// Tests must not touch the user's registry: they get an empty one of their own.
pub unsafe fn sandbox() { if cfg!(feature = "hidden-desktop-tests") { let mut k: HKEY = null_mut(); if RegCreateKeyW(HKEY_CURRENT_USER, uz("Software\\FeatherSetupTest").as_ptr(), &mut k) != 0 || RegOverridePredefKey(HKEY_CURRENT_USER, k) != 0 { ExitProcess(9); } } }
/// True if this program was started as the setup program.
pub fn is_setup() -> bool { let n = low(base(&exe())); let s = u("setup"); n.windows(s.len()).any(|w| w == &s[..]) }

struct Ask<'a> { title: &'a str, text: &'a str, radios: &'a [&'a str], pick: i32, tick: &'a str, ticked: bool, ok: &'a str, cancel: bool }
/// Shows the dialog; gives the chosen radio button and whether the box is ticked, or nothing if cancelled.
unsafe fn ask(a: Ask) -> Option<(i32, bool)> {
    // Looked up at run time: only the version of this library that the manifest asks for has it.
    let f = GetProcAddress(LoadLibraryW(uz("comctl32.dll").as_ptr()), b"TaskDialogIndirect\0".as_ptr())?; let f: unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> i32 = core::mem::transmute(f);
    let texts: Vec<W> = a.radios.iter().map(|t| uz(t)).collect(); let radios: Vec<TASKDIALOG_BUTTON> = texts.iter().enumerate().map(|(i, t)| TASKDIALOG_BUTTON { nButtonID: 100 + i as i32, pszButtonText: t.as_ptr() }).collect();
    let (name, title, text, tick, ok) = (uz("Feather"), uz(a.title), uz(a.text), uz(a.tick), uz(a.ok)); let button = [TASKDIALOG_BUTTON { nButtonID: 50, pszButtonText: ok.as_ptr() }];
    let mut c: TASKDIALOGCONFIG = zeroed(); c.cbSize = size_of::<TASKDIALOGCONFIG>() as u32; c.hInstance = GetModuleHandleW(null()); c.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | if a.ticked { TDF_VERIFICATION_FLAG_CHECKED } else { 0 };
    c.pszWindowTitle = name.as_ptr(); c.pszMainInstruction = title.as_ptr(); c.pszContent = text.as_ptr(); c.Anonymous1.pszMainIcon = 1 as _; c.cxWidth = 260;
    c.cButtons = 1; c.pButtons = button.as_ptr(); c.nDefaultButton = 50; if a.cancel { c.dwCommonButtons = TDCBF_CANCEL_BUTTON; }
    if !radios.is_empty() { c.cRadioButtons = radios.len() as u32; c.pRadioButtons = radios.as_ptr(); c.nDefaultRadioButton = 100 + a.pick; }
    if !a.tick.is_empty() { c.pszVerificationText = tick.as_ptr(); }
    let (mut b, mut r, mut v) = (0, 0, 0); if f(&c, &mut b, &mut r, &mut v) < 0 || b != 50 { return None; } Some((r - 100, v != 0))
}
unsafe fn fail(t: &str) -> ! { MessageBoxW(null_mut(), uz(t).as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND); ExitProcess(1) }

unsafe fn make_shortcut(target: &[u16]) {
    let mut l: P = null_mut(); if CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_LINK, &mut l) < 0 { return; }
    let text = vt::<unsafe extern "system" fn(P, *const u16) -> i32>; (text(l, 20))(l, z(target).as_ptr()); (text(l, 7))(l, uz("Superlight file manager").as_ptr());
    let mut f: P = null_mut(); if vt::<unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(l, 0)(l, &IID_FILE, &mut f) >= 0 { let [new, old] = shortcut(); if vt::<unsafe extern "system" fn(P, *const u16, i32) -> i32>(f, 6)(f, z(&new).as_ptr(), 1) >= 0 { DeleteFileW(z(&old).as_ptr()); } release(f); }
    release(l);
}
unsafe fn number(name: &str, v: u32) { RegSetKeyValueW(HKEY_CURRENT_USER, uz(KEY).as_ptr(), uz(name).as_ptr(), REG_DWORD, &v as *const _ as _, 4); }
/// Copies the program into place. One that is running cannot be overwritten, but it can be renamed; the leftovers go next time.
unsafe fn copy(to: &[u16]) -> bool {
    let d = parent(to); SHCreateDirectoryExW(null_mut(), z(&d).as_ptr(), null()); let old = |i: u32| z(&join(&d, &u(&format!("feather.old{}.exe", i))));
    for i in 0..20 { DeleteFileW(old(i).as_ptr()); } let me = exe(); if eqi(&me, to) { return true; }
    if GetFileAttributesW(z(to).as_ptr()) != INVALID_FILE_ATTRIBUTES && DeleteFileW(z(to).as_ptr()) == 0 && !(0..20).any(|i| MoveFileW(z(to).as_ptr(), old(i).as_ptr()) != 0) { return false; }
    // Windows marks downloads; the mark has done its job once the user has started the setup program.
    let ok = CopyFileW(z(&me).as_ptr(), z(to).as_ptr(), 0) != 0; if ok { DeleteFileW(z(&cat(&[to, &u(":Zone.Identifier")])).as_ptr()); } ok
}
/// `mode`: 0 = file manager only, 1 = with taskbar and Start menu, 2 = instead of Explorer.
unsafe fn put(mode: i32, default: bool) -> bool {
    let to = join(&dir(), &u("feather.exe")); if !copy(&to) { return false; } let quoted = |rest: &str| cat(&[&[34], &to, &u(&format!("\"{}", rest))]);
    make_shortcut(&to);
    for (n, v) in [("DisplayName", u(NAME)), ("DisplayVersion", u(VERSION)), ("Publisher", u("Bori3Design")), ("DisplayIcon", to.clone()), ("InstallLocation", dir()), ("UninstallString", quoted(" --uninstall")), ("QuietUninstallString", quoted(" --uninstall --quiet"))] { if !shellreg::set(KEY, Some(n), &v) { return false; } }
    number("NoModify", 1); number("NoRepair", 1); number("EstimatedSize", 1140);
    // These entries hold the path of the program that writes them, so the installed copy does it.
    let mut line = cat(&[&quoted(&format!(" --configure {} {}", mode, default as i32)), &[0]]); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed();
    if CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi) == 0 { return false; } WaitForSingleObject(pi.hProcess, 15_000); let mut code = 1; GetExitCodeProcess(pi.hProcess, &mut code); CloseHandle(pi.hThread); CloseHandle(pi.hProcess); code == 0
}
/// `--configure <mode> <default>`, run by the installed copy.
pub unsafe fn configure(mode: i64, default: bool) -> bool {
    sandbox(); shellreg::set_bar_autostart(mode > 0, mode == 2); if default { shellreg::set_default(true) } else { if shellreg::is_mine() { shellreg::set_default(false); } true }
}
/// The setup program. `--quiet` installs without asking; `--bar`, `--shell` and `--default` turn on the matching options.
pub unsafe fn install(args: &[W]) {
    sandbox(); CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); let has = |t: &str| args.iter().any(|a| is(a, t)); let mut mode = if has("--shell") { 2 } else if has("--bar") { 1 } else { 0 }; let mut default = has("--default");
    let update = shellreg::get(KEY, Some("DisplayVersion")).is_some(); let quiet = has("--quiet");
    if !quiet {
        if update { mode = shellreg::bar_mode(); default = shellreg::is_mine(); }
        let Some((m, d)) = ask(Ask { title: if update { "Update Feather By Bori3Design" } else { "Install Feather By Bori3Design" }, text: "Feather is installed for your account only and needs no administrator rights. You can change all of this later.",
            radios: &["File manager only", "File manager, taskbar and Start menu\nStarts with Windows. Explorer keeps running underneath.", "Replace Windows Explorer (experimental)\nStarts with Windows, then stops Explorer. The Settings app, notifications and some Store apps may not work until you go back."], pick: mode,
            tick: "Open folders with Feather by default", ticked: default, ok: if update { "Update" } else { "Install" }, cancel: true }) else { return };
        (mode, default) = (m, d);
    }
    if !put(mode, default) { if quiet { ExitProcess(1); } fail("Feather could not be installed. Close Feather if it is open and try again."); }
    if quiet { return; } let running = !FindWindowW(uz("FeatherBar").as_ptr(), null()).is_null(); let to = join(&dir(), &u("feather.exe"));
    let text = if running { "Feather's taskbar is running and will use the new version the next time you sign in." } else if mode > 0 { "The taskbar starts the next time you sign in, or now if you choose Open.\n\nTo go back to Windows, right-click an empty part of the taskbar." } else { "You can find Feather in the Start menu." };
    if ask(Ask { title: "Feather By Bori3Design is installed", text, radios: &[], pick: 0, tick: "", ticked: false, ok: "Open Feather", cancel: true }).is_some() {
        let go = |a: &str| { shell::launch(&mut cat(&[&[34], &to, &u(&format!("\" {}", a)), &[0]])); }; if mode > 0 && !running { go(if mode == 2 { "--shell" } else { "--bar" }); } else { go(""); }
    }
}
/// Whether a process belongs to this copy of Feather.
unsafe fn ours(pid: u32) -> bool { let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid); if p.is_null() { return false; } let mut b = [0u16; 512]; let mut n = 512; QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n); CloseHandle(p); eqi(&parent(cut(&b)), &parent(&exe())) }
unsafe fn owned(h: HWND) -> bool { let mut pid = 0; GetWindowThreadProcessId(h, &mut pid); pid != 0 && ours(pid) }
unsafe extern "system" fn close(h: HWND, _: LPARAM) -> i32 { let mut b = [0u16; 40]; let n = GetClassNameW(h, b.as_mut_ptr(), 40) as usize; if (is(&b[..n], "feathermain") || is(&b[..n], "featherstart")) && owned(h) { PostMessageW(h, WM_CLOSE, 0, 0); } 1 }
/// `--uninstall`: undoes everything setup and Feather's own options changed, then removes the program.
pub unsafe fn uninstall(args: &[W]) {
    sandbox(); let me = exe(); if !eqi(&parent(&me), &dir()) { fail("This copy of Feather was not installed by its setup program. Delete the file to remove it."); }
    let quiet = args.iter().any(|a| is(a, "--quiet")); let mut wipe = false;
    if !quiet { let Some((_, w)) = ask(Ask { title: "Uninstall Feather By Bori3Design?", text: "Windows gets its own taskbar, Start menu and folder windows back.", radios: &[], pick: 0, tick: "Also delete my Feather settings", ticked: false, ok: "Uninstall", cancel: true }) else { return }; wipe = w; }
    let has = |c: &str| { let h = FindWindowW(uz(c).as_ptr(), null()); !h.is_null() && owned(h) };
    if has("FeatherWM") { wm::stop(); } if has("FeatherBar") { shell::stop(); } EnumWindows(Some(close), 0);
    if shellreg::bar_autostart_mine() { shellreg::set_bar_autostart(false, false); } if shellreg::autostart_mine() { shellreg::set_autostart(false); } if shellreg::is_mine() { shellreg::set_default(false); }
    for l in shortcut() { DeleteFileW(z(&l).as_ptr()); } RegDeleteTreeW(HKEY_CURRENT_USER, uz(KEY).as_ptr()); crate::helper::wipe(&join(&env("TEMP"), &u("Feather opened")));
    if wipe { let d = join(&env("APPDATA"), &u("Feather")); for n in ["feather.ini", "bar.ini", "start.ini", "tags.ini", "wm.ini", "apps.bin", "folders.ini", "views.ini", "view.ini", "desk.ini", "emoji.ini", "sets.ini", "log.txt"] { DeleteFileW(z(&join(&d, &u(n))).as_ptr()); } for n in crate::home::files() { DeleteFileW(z(&join(&d, &u(n))).as_ptr()); } DeleteFileW(z(&join(&d, &u("glass.bin"))).as_ptr()); crate::clips::wipe(); RemoveDirectoryW(z(&d).as_ptr()); }
    // A running program cannot delete itself, so a hidden command prompt does, once everything has closed. Only an empty folder is removed.
    let d = parent(&me); let mut line = cat(&[&u("cmd.exe /d /c \"cd /d \""), &d, &u("\" && (for /l %i in (1,1,30) do @if exist feather.exe (del /f /q feather.exe feather.old*.exe >nul 2>nul & ping -n 2 127.0.0.1 >nul)) & cd .. & rmdir \""), &d, &u("\"\""), &[0]]);
    let tmp = z(&env("WINDIR")); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed(); if CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 0, CREATE_NO_WINDOW, null(), tmp.as_ptr(), &si, &mut pi) != 0 { CloseHandle(pi.hThread); CloseHandle(pi.hProcess); }
    if !quiet { MessageBoxW(null_mut(), uz("Feather has been removed.").as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_SETFOREGROUND); }
}
