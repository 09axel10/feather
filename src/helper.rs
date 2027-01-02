//! Short-lived helper process. Everything that would drag shell extensions, the copy engine or associations into
//! memory runs here, so the file manager stays tiny and survives a crashing extension.
use crate::{cmd, fs, rt::*, zip::Want};
use windows_sys::Win32::{Foundation::*, Security::{Cryptography::*, SECURITY_ATTRIBUTES}, Storage::FileSystem::*, System::{Com::*, Memory::*, SystemInformation::*, Threading::*}, UI::{Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::*}};
use windows_sys::core::GUID;

/// wparam: a command to run in the main window, or 0 when work finished (lparam: 0 = ok, 1 = failed).
pub const WM_HELPER: u32 = WM_APP + 4;

const fn shell_iid(a: u32) -> GUID { guid(a, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]) }
const IID_FOLDER: GUID = shell_iid(0x000214E6);
const IID_MENU: GUID = shell_iid(0x000214E4);
const IID_MENU2: GUID = shell_iid(0x000214F4);
const IID_MENU3: GUID = guid(0xBCFCE0A0, 0xEC17, 0x11D0, [0x8D, 0x10, 0, 0xA0, 0xC9, 0x0F, 0x27, 0x19]);
pub const IID_DATA: GUID = shell_iid(0x0000010E);
const IID_ITEM: GUID = guid(0x43826D1E, 0xE718, 0x42EE, [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE]);
const CLSID_OP: GUID = guid(0x3AD05575, 0x8857, 0x4850, [0x92, 0x77, 0x11, 0xB8, 0x5B, 0xDB, 0x8E, 0x09]);
const IID_OP: GUID = guid(0x947AAB5F, 0x0A5C, 0x4C13, [0xB4, 0xD6, 0x4B, 0xF7, 0x83, 0x6F, 0xC9, 0xF8]);

/// Starts a helper. `parts` go through shared memory, so any number of files fits.
pub fn run(hwnd: HWND, verb: &str, parts: &[W]) -> bool {
    unsafe {
        let mut text = cat(&[&u(verb), &[10], &u(&format!("{}", hwnd as usize))]);
        for p in parts { text.push(10); text.extend_from_slice(p); }
        let sa = SECURITY_ATTRIBUTES { nLength: 24, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
        let bytes = 4 + text.len() * 2;
        let m = CreateFileMappingW(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, bytes as u32, null());
        if m.is_null() { return false; }
        let v = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0);
        if v.Value.is_null() { CloseHandle(m); return false; }
        *(v.Value as *mut u32) = text.len() as u32;
        memcpy((v.Value as *mut u8).add(4), text.as_ptr() as _, text.len() * 2);
        UnmapViewOfFile(v);
        let mut line = cat(&[&[34], &exe(), &u(&format!("\" --helper {}", m as usize)), &[0]]);
        let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; si.dwFlags = STARTF_FORCEOFFFEEDBACK;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let ok = CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 1, 0, null(), null(), &si, &mut pi) != 0;
        if ok { AllowSetForegroundWindow(pi.dwProcessId); CloseHandle(pi.hThread); CloseHandle(pi.hProcess); }
        CloseHandle(m); ok
    }
}

pub fn entry(handle: usize) {
    unsafe {
        let v = MapViewOfFile(handle as _, FILE_MAP_READ, 0, 0, 0);
        if v.Value.is_null() { return; }
        let n = *(v.Value as *const u32) as usize;
        let text = core::slice::from_raw_parts((v.Value as *const u8).add(4) as *const u16, n).to_vec();
        UnmapViewOfFile(v); CloseHandle(handle as _);
        let mut it = text.split(|&c| c == 10).map(|s| s.to_vec());
        let verb = String::from_utf16_lossy(&it.next().unwrap_or_default());
        let main = num(&it.next().unwrap_or_default()) as usize as HWND;
        let a: Vec<W> = it.collect();
        if a.is_empty() { return; }
        CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let mut ok = true;
        match verb.as_str() {
            "open" => { for f in &a { if !crate::protect::instead(f) && !crate::guest::open(f) { open(f, null()); } } linger(); return; }
            "admin" => { for f in &a { if crate::protect::instead(f) || crate::guest::open(f) { continue; } open(f, uz("runas").as_ptr()); } linger(); return; }
            "exec" => { let home = z(&env("USERPROFILE")); let args = z(a.get(1).map_or(&[][..], |v| v)); let (file, rest) = split(&a[0]); exec_ui(&z(&file), &if args.len() > 1 { args } else { z(&rest) }, &home); linger(); return; }
            // The standard Run box.
            "run" => { let m = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(uz("shell32.dll").as_ptr()); if let Some(f) = windows_sys::Win32::System::LibraryLoader::GetProcAddress(m, 61 as _) { core::mem::transmute::<_, unsafe extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32) -> i32>(f)(null_mut(), null_mut(), null(), null(), null(), 0); } linger(); return; }
            "term" => {
                let dir = z(&a[0]);
                if !exec(&uz("wt.exe"), &uz("-d ."), &dir) { exec(&uz("powershell.exe"), &[0], &dir); }
                return;
            }
            "pasteas" => { ok = paste_as(&a[0]); }
            "lnk" | "link" if a.len() > 1 => { ok = crate::links::make(verb == "link", &a[0], &a[1..]); }
            "inuse" => { crate::tools::in_use(&a); return; }
            "shrink" => { match crate::tools::shrink(num(&a[0]) as i32, &a[1..]) { None => ok = false, Some((m, s)) => { let n = a.len() - 1; if m < n { message(&format!("{} of {} pictures made smaller.{}{}", m, n, if s > 0 { format!(" {} already small enough.", s) } else { String::new() }, if m + s < n { format!(" {} could not be read or saved.", n - m - s) } else { String::new() })); } } } }
            "seal" => ok = crate::jobs::sealed(&a),
            "backup" => ok = crate::jobs::backup(&a),
            "kinds" => { crate::jobs::kinds(&a[0]); return; }
            "dead" => { crate::jobs::dead(&a[0]); return; }
            "exact" if a.len() > 1 => { crate::jobs::exact(&a[0], &a[1]); return; }
            "tree" => { match crate::jobs::tree(&a[0]) { Some((t, n)) => { crate::ui::clip_text(window(), &t); message(&format!("Copied the names of {} file(s) and folder(s) as a tree.", n)); } None => message("There is nothing in this folder.") } return; }
            "toico" => crate::jobs::icon(&a),
            "tofilm" if a.len() > 1 => ok = crate::jobs::film(num(&a[0]).clamp(2, 6000) as u64, &a[1..]),
            "beside" | "below" => ok = crate::jobs::together(verb == "below", &a),
            "words" => { crate::jobs::words(&a); return; }
            "swap" if a.len() > 1 => crate::more::swap(&a[0], &a[1..]),
            "clean" => crate::more::clean(&a),
            "tojpg" | "topng" => crate::more::convert(verb == "tojpg", &a),
            "topdf" => crate::more::pdf(&a),
            "redate" if a.len() > 1 => crate::more::redate(&a[0], &a[1..]),
            "split" if a.len() > 1 => crate::more::split(&a[1], num(&a[0]).clamp(1, 1 << 40) as u64),
            "update" if a.len() > 1 => crate::copy::update(&a[0], &a[1]),
            "unite" => crate::more::unite(&a[0]),
            "sums" => crate::more::list(&a),
            "verify" => { crate::more::verify(&a[0]); return; }
            "purge" => ok = crate::copy::wipe(&a),
            "restore" => { ok = undelete(num64(&a[0]), &a[1..]); }
            "props" => { invoke_verb(&a, b"properties\0"); linger(); return; }
            "menu" | "bgmenu" => { menu(main, verb == "bgmenu", num(&a[0]) as i32, num(&a[1]) as i32, num(&a[2]) != 0, &a[3..]); return; }
            "hollow" => hollow(&a[0]),
            "hash" => { hash(&a[0]); return; }
            "arcopen" | "arccopy" | "arcget" => ok = take(main, &verb, &a),
            "zip" => ok = zip(&a),
            "zipedit" => ok = zip_edit(&a),
            "unzip" => ok = unzip(&a, false),
            "unziphere" => ok = unzip(&a, true),
            v if v.starts_with("pack ") => ok = pack(&a, &v[5..]),
            "copy" if a.len() > 1 => ok = (if cfg!(feature = "hidden-desktop-tests") && !env("FEATHER_SLOW").is_empty() { None } else { crate::copy::fast(&a) }).unwrap_or_else(|| file_op("copy", &a)),
            _ => ok = file_op(&verb, &a) && ok,
        }
        PostMessageW(main, WM_HELPER, 0, !ok as isize);
    }
}

unsafe fn exec(file: &[u16], args: &[u16], dir: &[u16]) -> bool {
    let mut e: SHELLEXECUTEINFOW = zeroed(); e.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    e.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI; e.lpFile = file.as_ptr(); e.lpParameters = args.as_ptr(); e.lpDirectory = dir.as_ptr(); e.nShow = SW_SHOWNORMAL;
    ShellExecuteExW(&mut e) != 0
}
unsafe fn exec_ui(file: &[u16], args: &[u16], dir: &[u16]) { let mut e: SHELLEXECUTEINFOW = zeroed(); e.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32; e.fMask = SEE_MASK_NOASYNC; e.lpFile = file.as_ptr(); e.lpParameters = args.as_ptr(); e.lpDirectory = dir.as_ptr(); e.nShow = SW_SHOWNORMAL; ShellExecuteExW(&mut e); }
/// Splits typed text into program and arguments. A path with spaces that exists is taken whole.
fn split(t: &[u16]) -> (W, W) {
    if t.first() == Some(&34) { if let Some(i) = t[1..].iter().position(|&c| c == 34) { return (t[1..=i].to_vec(), t[i + 2..].to_vec()); } }
    if unsafe { GetFileAttributesW(lp(t).as_ptr()) } != INVALID_FILE_ATTRIBUTES { return (t.to_vec(), vec![]); }
    match t.iter().position(|&c| c == 32) { Some(i) => (t[..i].to_vec(), t[i + 1..].to_vec()), None => (t.to_vec(), vec![]) }
}
unsafe fn open(f: &[u16], verb: *const u16) {
    let (p, d) = (z(f), z(&parent(f)));
    let mut e: SHELLEXECUTEINFOW = zeroed(); e.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    e.fMask = SEE_MASK_NOASYNC; e.lpVerb = verb; e.lpFile = p.as_ptr(); if d.len() > 1 && (f.get(1) == Some(&58) || f.first() == Some(&92)) { e.lpDirectory = d.as_ptr(); } e.nShow = SW_SHOWNORMAL;
    ShellExecuteExW(&mut e);
}

/// Keeps the process alive while dialogs or background shell work it started are still going.
unsafe fn linger() {
    unsafe extern "system" fn any(h: HWND, l: LPARAM) -> i32 {
        let mut pid = 0; GetWindowThreadProcessId(h, &mut pid);
        if pid == GetCurrentProcessId() && IsWindowVisible(h) != 0 { *(l as *mut bool) = true; return 0; } 1
    }
    let start = GetTickCount64();
    loop {
        let mut m: MSG = zeroed();
        MsgWaitForMultipleObjects(0, null(), 0, if GetTickCount64() - start < 5000 { 250 } else { 1000 }, QS_ALLINPUT);
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&m); DispatchMessageW(&m); }
        // Some shell extensions never let go of the thread reference, so that alone holds us for a minute at most.
        let mut busy = REFS > 1 && GetTickCount64() - start < 60_000; EnumWindows(Some(any), &mut busy as *mut _ as isize);
        if !busy && GetTickCount64() - start > 2500 { return; }
    }
}
static mut REFS: i32 = 0;

pub unsafe fn pidl(p: &[u16]) -> *mut ITEMIDLIST { let mut o = null_mut(); SHParseDisplayName(z(p).as_ptr(), null_mut(), &mut o, 0, null_mut()); o }

/// Shell object (context menu or drag data) for some files. They must share a folder unless `mixed`.
pub unsafe fn ui_object(hwnd: HWND, items: &[W], iid: &GUID, mixed: bool) -> P {
    let ids: Vec<*mut ITEMIDLIST> = items.iter().map(|i| pidl(i)).filter(|p| !p.is_null()).collect();
    if ids.is_empty() { return null_mut(); }
    let mut sf: P = null_mut(); let mut out: P = null_mut();
    let kids: Vec<*const ITEMIDLIST> = if mixed { SHGetDesktopFolder(&mut sf as *mut _ as _); ids.iter().map(|&p| p as _).collect() }
        else { SHBindToParent(ids[0], &IID_FOLDER, &mut sf, null_mut()); ids.iter().map(|&p| ILFindLastID(p) as _).collect() };
    if !sf.is_null() {
        vt::<unsafe extern "system" fn(P, HWND, u32, *const *const ITEMIDLIST, *const GUID, *mut u32, *mut P) -> i32>(sf, 10)(sf, hwnd, kids.len() as u32, kids.as_ptr(), iid, null_mut(), &mut out);
        release(sf);
    }
    for p in ids { ILFree(p); }
    out
}
unsafe fn query(p: P, iid: &GUID) -> P { let mut o = null_mut(); vt::<unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(p, 0)(p, iid, &mut o); o }
unsafe fn query_menu(cm: P, hm: HMENU, flags: u32) { vt::<unsafe extern "system" fn(P, HMENU, u32, u32, u32, u32) -> i32>(cm, 3)(cm, hm, GetMenuItemCount(hm) as u32, 1, 0x7000, flags); }

static mut CM2: P = null_mut();
static mut CM3: P = null_mut();
unsafe extern "system" fn menu_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        let mut r = 0isize;
        if !CM3.is_null() { if vt::<unsafe extern "system" fn(P, u32, WPARAM, LPARAM, *mut isize) -> i32>(CM3, 7)(CM3, m, w, l, &mut r) >= 0 { return if m == WM_MENUCHAR { r } else { (m != WM_INITMENUPOPUP) as isize }; } }
        else if !CM2.is_null() && m != WM_MENUCHAR { vt::<unsafe extern "system" fn(P, u32, WPARAM, LPARAM) -> i32>(CM2, 6)(CM2, m, w, l); return (m != WM_INITMENUPOPUP) as isize; }
    }
    DefWindowProcW(h, m, w, l)
}
pub unsafe fn window() -> HWND {
    let cls = uz("FeatherHelper"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(menu_proc); wc.lpszClassName = cls.as_ptr(); RegisterClassW(&wc);
    CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), cls.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null())
}
pub fn add(hm: HMENU, id: u32, text: &str) { unsafe { if text.is_empty() { AppendMenuW(hm, MF_SEPARATOR, 0, null()); } else { AppendMenuW(hm, MF_STRING, id as usize, uz(text).as_ptr()); } } }

unsafe fn invoke(cm: P, h: HWND, verb: *const u8, pt: POINT) {
    let mut ci: CMINVOKECOMMANDINFOEX = zeroed(); ci.cbSize = size_of::<CMINVOKECOMMANDINFOEX>() as u32;
    ci.fMask = 0x4000 | CMIC_MASK_PTINVOKE; ci.hwnd = h; ci.lpVerb = verb; ci.lpVerbW = verb as _; ci.nShow = SW_SHOWNORMAL; ci.ptInvoke = pt;
    if GetKeyState(16) < 0 { ci.fMask |= 0x1000_0000; }
    vt::<unsafe extern "system" fn(P, *const CMINVOKECOMMANDINFOEX) -> i32>(cm, 4)(cm, &ci);
}
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;

unsafe fn thread_ref() { let mut r = null_mut(); if SHCreateThreadRef(&raw mut REFS, &mut r) >= 0 { SHSetThreadRef(r); } }

unsafe fn invoke_verb(items: &[W], verb: &[u8]) {
    thread_ref(); let h = window(); let cm = ui_object(h, items, &IID_MENU, false); if cm.is_null() { return; }
    let hm = CreatePopupMenu(); query_menu(cm, hm, 0);
    let mut ci: CMINVOKECOMMANDINFO = zeroed(); ci.cbSize = size_of::<CMINVOKECOMMANDINFO>() as u32; ci.hwnd = h; ci.lpVerb = verb.as_ptr(); ci.nShow = SW_SHOWNORMAL;
    vt::<unsafe extern "system" fn(P, *const CMINVOKECOMMANDINFO) -> i32>(cm, 4)(cm, &ci);
}

unsafe fn menu(main: HWND, background: bool, x: i32, y: i32, dark: bool, items: &[W]) {
    if items.is_empty() { return; }
    if dark { crate::theme::dark_menus(); }
    thread_ref();
    let h = window(); let hm = CreatePopupMenu(); let mut cm: P;
    let one = items.len() == 1; let isdir = GetFileAttributesW(lp(&items[0]).as_ptr()) & fs::DIR != 0; let root = items[0].len() <= 3; let virt = items[0].starts_with(&[58, 58]);
    let desk = { let mut c = [0u16; 40]; let n = GetClassNameW(main, c.as_mut_ptr(), 40); is(&c[..n as usize], "featherdesktop") };
    if background {
        let id = pidl(&items[0]); let mut sf: P = null_mut(); cm = null_mut();
        if SHBindToObject(null_mut(), id, null_mut(), &IID_FOLDER, &mut sf) >= 0 { vt::<unsafe extern "system" fn(P, HWND, *const GUID, *mut P) -> i32>(sf, 8)(sf, h, &IID_MENU, &mut cm); }
        add(hm, cmd::REFRESH, "Refresh\tF5"); add(hm, cmd::PASTE, "Paste\tCtrl+V"); if windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable(windows_sys::Win32::System::Ole::CF_HDROP as u32) != 0 { add(hm, cmd::PASTELNK, "Paste as shortcut\tCtrl+Shift+V"); add(hm, cmd::PASTELINK, "Paste as link"); } add(hm, cmd::NEWDIR, "New folder\tCtrl+Shift+N"); add(hm, cmd::TERM, "Open in Terminal");
        if desk { add(hm, cmd::LINEUP, "Line up the icons"); } else { add(hm, cmd::SIZES, "Calculate folder sizes\tF6"); } add(hm, cmd::SPACE, "What takes the space here"); add(hm, cmd::SAME, "Find duplicate files here"); add(hm, cmd::HOLLOW, "Remove empty folders here..."); if !desk { add(hm, cmd::TIDY, "Sort files into folders..."); let sub = CreatePopupMenu(); for (i, t) in [(cmd::MANY, "New folders from a pattern..."), (cmd::FRESH, "New file from a template..."), (0, ""), (cmd::KINDS, "What kinds of files are here"), (cmd::DEAD, "Find broken shortcuts"), (cmd::TREE, "Copy the folder tree as text"), (cmd::NOTES, "All notes on files")] { add(sub, i, t); } AppendMenuW(hm, MF_POPUP, sub as usize, uz("More").as_ptr()); } add(hm, 0, "");
    } else if virt { cm = ui_object(h, items, &IID_MENU, false); } else {
        cm = ui_object(h, items, &IID_MENU, false);
        if isdir && one { add(hm, cmd::OPENTAB, "Open in new tab"); add(hm, cmd::PIN, "Pin to / unpin from sidebar"); }
        if !root {
            if items.iter().all(|f| crate::play::plays(f)) { add(hm, cmd::PLAY, "Play in Feather"); } if one && !isdir && crate::table::takes(&items[0]) { add(hm, cmd::TABLE, "Show as a table"); } if one && !isdir && crate::edit::takes(&items[0]) { add(hm, cmd::EDIT, "Edit text\tCtrl+E"); }
            if one && !isdir { if is_archive(&items[0]) { add(hm, cmd::INSIDE, "Open like a folder"); add(hm, cmd::UNZIP, "Extract to folder"); add(hm, cmd::UNZIPHERE, "Extract here"); } add(hm, cmd::HASH, "SHA-256 checksum"); }
            add(hm, cmd::ZIP, "Compress to ZIP");
            let sub = CreatePopupMenu(); for (i, (t, _)) in crate::arc::WRITE.iter().enumerate() { add(sub, cmd::PACK + i as u32, t); } add(sub, 0, ""); add(sub, cmd::SEAL, "ZIP with a password..."); add(sub, cmd::BACKUP, "Backup: ZIP with the date in its name"); AppendMenuW(hm, MF_POPUP, sub as usize, uz("Compress to other format").as_ptr());
        }
        if !root {
            if items.iter().all(|i| crate::view::shows(i)) { let sub = CreatePopupMenu(); add(sub, cmd::SHRINK, "Make smaller copies..."); add(sub, cmd::TOJPG, "Write as JPG"); add(sub, cmd::TOPNG, "Write as PNG"); add(sub, cmd::TOPDF, if one { "Write as PDF" } else { "Put into one PDF" }); add(sub, cmd::CLEAN, "Copy without private details"); add(sub, 0, ""); add(sub, cmd::WORDS, "Copy the text in it"); add(sub, cmd::TOICO, "Make an icon (.ico)"); if !one { add(sub, cmd::TOFILM, "Make a moving GIF..."); add(sub, cmd::BESIDE, "Join side by side"); add(sub, cmd::BELOW, "Join one below the other"); } AppendMenuW(hm, MF_POPUP, sub as usize, uz("Pictures").as_ptr()); }
            let sub = CreatePopupMenu(); add(sub, cmd::REDATE, "Change the date..."); if items.len() == 2 && items.iter().all(|f| GetFileAttributesW(lp(f).as_ptr()) & FILE_ATTRIBUTE_DIRECTORY == 0) { add(sub, cmd::DIFF, "Compare the two texts"); } if one && !isdir { add(sub, cmd::SPLIT, "Split into parts..."); if crate::more::is_part(&items[0]) { add(sub, cmd::UNITE, "Join the parts"); } if crate::more::is_list(&items[0]) { add(sub, cmd::VERIFY, "Check the files in this list"); } } if items.iter().all(|f| GetFileAttributesW(lp(f).as_ptr()) & FILE_ATTRIBUTE_DIRECTORY == 0) { add(sub, cmd::SWAP, "Replace text..."); } else if isdir { add(sub, cmd::FLAT, "Bring the files out of it..."); } add(sub, cmd::SUMS, "Make a checksum list"); add(sub, cmd::INUSE, "What is using this?"); add(sub, 0, ""); if one && !isdir && crate::edit::takes(&items[0]) { add(sub, cmd::COPYTEXT, "Copy what is in it"); } if one { add(sub, cmd::NOTE, "Write a note..."); } if one && !isdir { add(sub, cmd::KEEPNEW, "Keep as a template"); add(sub, cmd::ALIKE, "Select all with this ending"); } add(sub, cmd::ONLYREAD, "Read-only"); add(sub, cmd::HIDE, "Hidden"); { let at = GetFileAttributesW(lp(&items[0]).as_ptr()); if at & FILE_ATTRIBUTE_READONLY != 0 { CheckMenuItem(sub, cmd::ONLYREAD, MF_CHECKED); } if at & FILE_ATTRIBUTE_HIDDEN != 0 { CheckMenuItem(sub, cmd::HIDE, MF_CHECKED); } } if items.iter().take(50).any(|f| marked(f)) { add(sub, cmd::TRUST, "Remove the mark of a downloaded file..."); } AppendMenuW(hm, MF_POPUP, sub as usize, uz("File tools").as_ptr());
        }
        if !root && !desk { let sub = CreatePopupMenu(); for (i, t) in cmd::TAGS.iter().enumerate() { add(sub, cmd::TAG0 + i as u32, t); } AppendMenuW(hm, MF_POPUP, sub as usize, uz("Colour").as_ptr()); }
        add(hm, cmd::COPYPATH, "Copy path\tCtrl+Shift+C"); if !root { add(hm, cmd::NAMES, "Copy name"); add(hm, cmd::GATHER, "Put into a new folder...\tCtrl+G"); add(hm, cmd::COPYTO, "Copy to a folder...\tShift+F7"); add(hm, cmd::MOVETO, "Move to a folder...\tShift+F8"); } add(hm, 0, "");
    }
    if !background { if desk { for i in cmd::NODESK { DeleteMenu(hm, i, MF_BYCOMMAND); } } }
    // CMF_CANRENAME; Shift shows the extended verbs, as in Explorer.
    if !cm.is_null() { query_menu(cm, hm, if background { 0 } else { 0x10 } | if GetKeyState(16) < 0 { 0x100 } else { 0 }); CM3 = query(cm, &IID_MENU3); CM2 = query(cm, &IID_MENU2); }
    SetForegroundWindow(h);
    let id = TrackPopupMenuEx(hm, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, h, null()) as u32;
    if id >= 0x8000 { SetForegroundWindow(main); PostMessageW(main, WM_HELPER, id as usize, 0); }
    else if id > 0 && !cm.is_null() {
        let mut v = [0u16; 64];
        vt::<unsafe extern "system" fn(P, usize, u32, *mut u32, *mut u16, u32) -> i32>(cm, 5)(cm, id as usize - 1, 4, null_mut(), v.as_mut_ptr(), 64);
        // The window handles these itself: undo keeps working, and the clipboard outlives this process.
        let own = [("rename", cmd::RENAME), ("copy", cmd::COPY), ("cut", cmd::CUT), ("paste", cmd::PASTE), ("pastelink", cmd::PASTELNK), ("delete", cmd::DELETE)].iter().find(|o| is(cut(&v), o.0)).map(|o| o.1).filter(|_| !root && !items[0].starts_with(&[58, 58]));
        if let Some(c) = own { SetForegroundWindow(main); PostMessageW(main, WM_HELPER, c as usize, 0); }
        else {
            invoke(cm, h, (id as usize - 1) as *const u8, POINT { x, y });
            if GetForegroundWindow() == h { SetForegroundWindow(main); }
            PostMessageW(main, WM_HELPER, cmd::REFRESH as usize, 0);
            for p in [CM3, CM2, cm] { release(p); } CM3 = null_mut(); CM2 = null_mut(); linger();
        }
    } else { SetForegroundWindow(main); }
}

pub fn is_archive(p: &[u16]) -> bool { crate::arc::READ.iter().any(|e| is(ext(p), e)) || crate::ext::linux(p) }

unsafe fn item(p: &[u16]) -> P { let mut o = null_mut(); SHCreateItemFromParsingName(z(p).as_ptr(), null_mut(), &IID_ITEM, &mut o); o }

/// copy/move: [dest, files..]; delete/purge: [files..]; rename: [file, new name]; mkdir: [folder, name]
pub unsafe fn file_op(verb: &str, a: &[W]) -> bool {
    let mut op: P = null_mut();
    if CoCreateInstance(&CLSID_OP, null_mut(), CLSCTX_ALL, &IID_OP, &mut op) < 0 { return false; }
    const ELEVATE: u32 = 0x4_0000; const RECYCLE: u32 = 0x8_0000;
    let mut fl = ELEVATE | FOF_NOCONFIRMMKDIR as u32;
    if verb == "finish" { fl |= FOF_NOCONFIRMATION as u32; } else if verb != "purge" { fl |= FOF_ALLOWUNDO as u32; }
    // Warn before anything that cannot go to the Recycle Bin is destroyed.
    if verb == "delete" { fl |= RECYCLE | FOF_WANTNUKEWARNING as u32; }
    if verb == "copy" && a.len() > 1 && eqi(&a[0], &parent(&a[1])) { fl |= FOF_RENAMEONCOLLISION as u32; }
    vt::<unsafe extern "system" fn(P, u32) -> i32>(op, 5)(op, fl);
    type F4 = unsafe extern "system" fn(P, P, P, *const u16, P) -> i32;
    let mut queued = 0;
    match verb {
        "copy" | "move" => {
            let d = item(&a[0]); if d.is_null() { return false; }
            for f in &a[1..] { let i = item(f); if !i.is_null() { queued += (vt::<F4>(op, if verb == "copy" { 16 } else { 14 })(op, i, d, null(), null_mut()) >= 0) as usize; } }
            if queued != a.len() - 1 && queued == 0 { return false; }
        }
        "delete" | "purge" | "finish" => for f in a { let i = item(f); if !i.is_null() { queued += (vt::<unsafe extern "system" fn(P, P, P) -> i32>(op, 18)(op, i, null_mut()) >= 0) as usize; } },
        "rename" if a.len() > 1 => { let i = item(&a[0]); if !i.is_null() { vt::<unsafe extern "system" fn(P, P, *const u16, P) -> i32>(op, 12)(op, i, z(&a[1]).as_ptr(), null_mut()); queued = 1; } }
        "mkdir" if a.len() > 1 => { let d = item(&a[0]); if !d.is_null() { vt::<unsafe extern "system" fn(P, P, u32, *const u16, *const u16, P) -> i32>(op, 20)(op, d, fs::DIR, z(&a[1]).as_ptr(), null(), null_mut()); queued = 1; } }
        _ => return false,
    }
    queued > 0 && vt::<unsafe extern "system" fn(P) -> i32>(op, 21)(op) >= 0
}

const PNG: &str = "PNG";
/// What a file made from the clipboard would be called: a picture first, else text.
pub fn pasted() -> Option<(&'static str, &'static str)> {
    unsafe {
        if cfg!(feature = "hidden-desktop-tests") { return match ext(&env("FEATHER_CLIP")) { e if is(e, "bmp") => Some(("Pasted picture", ".png")), e if is(e, "txt") => Some(("Pasted text", ".txt")), _ => None }; }
        use windows_sys::Win32::System::DataExchange::*; let has = |f: u32| IsClipboardFormatAvailable(f) != 0;
        if has(RegisterClipboardFormatW(uz(PNG).as_ptr())) || has(2) { Some(("Pasted picture", ".png")) } else if has(13) { Some(("Pasted text", ".txt")) } else { None }
    }
}
unsafe fn paste_as(to: &[u16]) -> bool {
    use windows_sys::Win32::System::DataExchange::*; let test = env("FEATHER_CLIP"); let plain = |t: &[u16]| fs::write(to, String::from_utf16_lossy(cut(t)).as_bytes());
    if cfg!(feature = "hidden-desktop-tests") && !test.is_empty() { if is(ext(&test), "txt") { let t = String::from_utf8_lossy(&fs::read(&test, 1 << 20).unwrap_or_default()).into_owned(); return plain(&u(&t)); } let b = LoadImageW(null_mut(), z(&test).as_ptr(), IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE); return save_png(b as _, to); }
    let mut open = false; for _ in 0..20 { if OpenClipboard(null_mut()) != 0 { open = true; break; } Sleep(15); } if !open { return false; }
    let data = |f: u32| -> Option<Vec<u8>> { let h = GetClipboardData(f); if h.is_null() { return None; } let p = GlobalLock(h) as *const u8; if p.is_null() { return None; } let v = core::slice::from_raw_parts(p, GlobalSize(h)).to_vec(); GlobalUnlock(h); Some(v) };
    let ok = if is(ext(to), "txt") { data(13).is_some_and(|b| plain(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<W>())) }
        else if let Some(b) = data(RegisterClipboardFormatW(uz(PNG).as_ptr())).filter(|b| b.starts_with(&[0x89, 0x50, 0x4E, 0x47])) { fs::write(to, &b) } else { let b = GetClipboardData(2); !b.is_null() && save_png(b as _, to) };
    CloseClipboard(); ok
}
unsafe fn save_png(b: P, to: &[u16]) -> bool {
    use windows_sys::Win32::System::LibraryLoader::*; if b.is_null() { return false; } let m = LoadLibraryExW(uz("gdiplus.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return false; }
    macro_rules! f { ($n:literal, $t:ty) => { match GetProcAddress(m, concat!($n, "\0").as_ptr()) { Some(p) => core::mem::transmute::<_, $t>(p), None => return false } }; }
    let up = f!("GdiplusStartup", unsafe extern "system" fn(*mut usize, *const [usize; 3], *mut c_void) -> i32); let make = f!("GdipCreateBitmapFromHBITMAP", unsafe extern "system" fn(P, P, *mut P) -> i32); let save = f!("GdipSaveImageToFile", unsafe extern "system" fn(P, *const u16, *const GUID, *const c_void) -> i32);
    const KIND: GUID = guid(0x557CF406, 0x1A04, 0x11D3, [0x9A, 0x73, 0, 0, 0xF8, 0x1E, 0xF3, 0x2E]); let mut t = 0; if up(&mut t, &[1, 0, 0], null_mut()) != 0 { return false; }
    let mut i = null_mut(); make(b, null_mut(), &mut i) == 0 && save(i, z(to).as_ptr(), &KIND, null()) == 0
}
fn num64(t: &[u16]) -> u64 { t.iter().filter(|c| (48..58).contains(*c)).fold(0u64, |a, &c| a.wrapping_mul(10).wrapping_add(c as u64 - 48)) }
/// Brings files back from the Recycle Bin that were deleted at or after `since`. Nothing that exists now is replaced.
/// Each deleted item there is a pair: `$I...` tells the old path and time, `$R...` is the item itself.
unsafe fn undelete(since: u64, files: &[W]) -> bool {
    let mut left: Vec<&W> = files.iter().collect(); let mut drives: Vec<W> = files.iter().filter(|f| f.get(1) == Some(&58)).map(|f| f[..2].iter().map(|&c| if c > 96 && c < 123 { c - 32 } else { c }).collect()).collect(); drives.sort(); drives.dedup();
    for d in drives {
        let top = join(&d, &u("$Recycle.Bin")); let mut users = vec![]; fs::each(&top, |n, a, _, _, _| { if a & fs::DIR != 0 { users.push(join(&top, n)); } true });
        for dir in users {
            let mut found: Vec<(u64, W, W)> = vec![];
            fs::each(&dir, |n, a, _, _, _| { if a & fs::DIR == 0 && n.len() > 2 && n[0] == 36 && n[1] | 32 == 105 { if let Some((when, from)) = fs::read(&join(&dir, n), 70_000).and_then(|b| record(&b)) { if when >= since { found.push((when, from, n.to_vec())); } } } true });
            found.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, from, n) in found {
                let Some(k) = left.iter().position(|f| eqi(f, &from)) else { continue };
                let mut r = n.clone(); r[1] = 82; let up = parent(&from); if GetFileAttributesW(lp(&up).as_ptr()) == INVALID_FILE_ATTRIBUTES { SHCreateDirectoryExW(null_mut(), z(&up).as_ptr(), null()); }
                if MoveFileW(lp(&join(&dir, &r)).as_ptr(), lp(&from).as_ptr()) != 0 { DeleteFileW(lp(&join(&dir, &n)).as_ptr()); SHChangeNotify(SHCNE_UPDATEDIR as i32, SHCNF_PATHW, z(&up).as_ptr() as _, null()); left.remove(k); }
            }
        }
    }
    left.is_empty()
}
/// When and from where, out of an `$I` file (Windows 10's form, or the older one with a fixed-length path).
fn record(b: &[u8]) -> Option<(u64, W)> {
    let at = match b.first()? { 2 => 28, 1 => 24, _ => return None }; if b.len() < at + 2 { return None; }
    let when = u64::from_le_bytes(b[16..24].try_into().ok()?); let p: W = b[at..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect(); Some((when, p))
}

/// First of "name.ext", "name (2).ext", ... that does not exist yet.
pub fn unique(dir: &[u16], stem: &[u16], suffix: &str) -> W {
    for i in 1.. {
        let n = if i == 1 { cat(&[stem, &u(suffix)]) } else { cat(&[stem, &u(&format!(" ({})", i)), &u(suffix)]) };
        let p = join(dir, &n);
        if unsafe { GetFileAttributesW(lp(&p).as_ptr()) } == INVALID_FILE_ATTRIBUTES { return p; }
    }
    vec![]
}
fn stem(p: &[u16]) -> &[u16] { let n = base(p); let e = ext(n).len(); if e == 0 { n } else { &n[..n.len() - e - 1] } }

/// Adds the topmost folders below `p` that hold no file at any depth; true if `p` itself holds none. Hidden folders, links, folders that can't be
/// read, and those of tools (".git", "node_modules"), which may need their empty ones, count as full.
fn bare(p: &[u16], out: &mut Vec<W>) -> bool {
    let (mut free, mut subs) = (true, vec![]); let e = fs::each(p, |n, a, _, _, tag| { if a & fs::DIR != 0 && !fs::is_link(a, tag) && a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0 && n[0] != 46 && !is(n, "node_modules") { subs.push(join(p, n)); } else { free = false; } true }); if e != 0 { return false; }
    for s in subs { let k = out.len(); if bare(&s, out) { out.truncate(k); out.push(s); } else { free = false; } } free
}
/// Removes a folder and the folders in it. Windows refuses this for a folder with a file in it, so no file can be lost.
unsafe fn sweep(p: &[u16]) -> bool { let mut subs = vec![]; fs::each(p, |n, a, _, _, tag| { if a & fs::DIR != 0 && !fs::is_link(a, tag) { subs.push(join(p, n)); } true }); for s in &subs { sweep(s); } RemoveDirectoryW(lp(p).as_ptr()) != 0 }
unsafe fn hollow(d: &[u16]) {
    let d = d.strip_suffix(&[92]).unwrap_or(d); let l = low(d); if d.len() < 4 || ["WINDIR", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().any(|e| { let e = low(&env(e)); !e.is_empty() && l.starts_with(&e) }) { message("Open a folder of your own first. Windows and programs may need their empty folders."); return; }
    let mut v = vec![]; bare(d, &mut v); if v.is_empty() { message("No empty folders here."); return; } let mut t = format!("{} empty folder(s) here, with nothing in them but other empty folders:\n", v.len()); for f in v.iter().take(12) { t.push('\n'); t += &String::from_utf16_lossy(&f[d.len() + 1..]); } if v.len() > 12 { t += &format!("\n... and {} more", v.len() - 12); } t += "\n\nRemove them? They don't go to the Recycle Bin. No files are deleted.";
    if MessageBoxW(null_mut(), uz(&t).as_ptr(), uz("Empty folders").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND) != IDOK { return; } let all = v.len(); v.retain(|f| !sweep(f)); if !v.is_empty() { message(&format!("{} of {} folder(s) stayed: in use, protected, or something is in them now.", v.len(), all)); }
}
pub unsafe fn message(text: &str) { MessageBoxW(null_mut(), uz(text).as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_SETFOREGROUND | MB_ICONINFORMATION); }

unsafe fn zip(a: &[W]) -> bool {
    let dir = parent(&a[0]);
    let out = unique(&dir, if a.len() == 1 { if GetFileAttributesW(lp(&a[0]).as_ptr()) & fs::DIR != 0 { base(&a[0]) } else { stem(&a[0]) } } else { base(&dir) }, ".zip");
    match crate::zip::create(&out, &dir, a) { Ok(()) => true, Err(e) => { DeleteFileW(lp(&out).as_ptr()); message(&format!("Could not create the ZIP file.\n\n{}", e)); false } }
}
unsafe fn pack(a: &[W], format: &str) -> bool {
    let dir = parent(&a[0]); let out = unique(&dir, if a.len() == 1 { if GetFileAttributesW(lp(&a[0]).as_ptr()) & fs::DIR != 0 { base(&a[0]) } else { stem(&a[0]) } } else { base(&dir) }, &format!(".{}", format));
    match crate::arc::create(&out, &dir, a, format) { Ok(()) => true, Err(e) => { DeleteFileW(lp(&out).as_ptr()); message(&format!("Could not create the archive.\n\n{}", e)); false } }
}
/// Moves what was extracted up into the folder next to the archive; names that are taken get a number.
unsafe fn lift(from: &[u16], to: &[u16]) {
    let mut v = vec![]; fs::each(from, |n, a, _, _, _| { v.push((n.to_vec(), a)); true });
    for (n, a) in v {
        let (s, e) = if a & fs::DIR != 0 || ext(&n).is_empty() { (&n[..], String::new()) } else { (stem(&n), format!(".{}", String::from_utf16_lossy(ext(&n)))) };
        MoveFileW(lp(&join(from, &n)).as_ptr(), lp(&unique(to, s, &e)).as_ptr());
    }
    RemoveDirectoryW(lp(from).as_ptr());
}
/// ZIP files that Feather changes. Others that are ZIP files inside, such as programs, may be signed.
pub fn can_change(f: &[u16]) -> bool { ["zip", "cbz"].iter().any(|e| is(ext(f), e)) }
/// Archive, folder in it, what to do, and the names for that.
unsafe fn zip_edit(a: &[W]) -> bool {
    use crate::zip::{edit, Edit}; if a.len() < 4 { return false; } let sure = |t: &str| MessageBoxW(null_mut(), uz(t).as_ptr(), uz("Feather").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND) == IDOK; let (n, name) = (a.len() - 3, String::from_utf16_lossy(base(&a[0])));
    let e = match &*String::from_utf16_lossy(&a[2]) { "add" => Edit::Add(&a[3..]), "delete" => { if !sure(&format!("Delete {} item(s) from {}?\n\nThis can't be undone.", n, name)) { return false; } Edit::Delete(&a[3..]) } "rename" if n > 1 => Edit::Rename(&a[3], &a[4]), "folder" => Edit::Folder(&a[3]), _ => return false };
    match edit(&a[0], &a[1], e, &mut |n| sure(&format!("{} file(s) with the same name are already in {}.\n\nReplace them? This can't be undone.", n, name))) { Ok(done) => done, Err(e) => { message(&format!("{} was not changed.\n\n{}", name, e)); false } }
}
pub fn is_zip(f: &[u16]) -> bool { ["zip", "jar", "apk", "cbz"].iter().any(|e| is(ext(f), e)) }
/// The archive's name without its endings: "a.tar.gz" gives "a".
pub fn plain_stem(f: &[u16]) -> &[u16] { let s = stem(f); if is(ext(s), "tar") { stem(s) } else { s } }
unsafe fn unpack(f: &[u16], out: &[u16], want: &Want) -> Result<(), String> { if crate::ext::linux(f) { return crate::ext::extract(f, out, want); } let s = plain_stem(f); if is_zip(f) { match crate::zip::extract(f, out, want) { Err(e) if e == crate::zip::OTHER => crate::arc::extract(f, out, s, want), r => r } } else { crate::arc::extract(f, out, s, want) } }
pub unsafe fn wipe(d: &[u16]) { let mut v = vec![]; fs::each(d, |n, a, _, _, tag| { v.push((join(d, n), a, tag)); true }); for (p, a, tag) in v { if a & fs::DIR != 0 { if fs::is_link(a, tag) { RemoveDirectoryW(lp(&p).as_ptr()); } else { wipe(&p); } } else { if a & FILE_ATTRIBUTE_READONLY != 0 { SetFileAttributesW(lp(&p).as_ptr(), FILE_ATTRIBUTE_NORMAL); } DeleteFileW(lp(&p).as_ptr()); } } RemoveDirectoryW(lp(d).as_ptr()); }
/// A new folder for files taken out of archives to look at. Those older than a day are removed here.
unsafe fn shelf() -> W {
    let top = join(&env("TEMP"), &u("Feather opened")); CreateDirectoryW(lp(&top).as_ptr(), null()); let mut now: FILETIME = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now); let now = (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64;
    let mut old = vec![]; fs::each(&top, |n, a, _, t, tag| { if a & fs::DIR != 0 && !fs::is_link(a, tag) && t + 864_000_000_000 < now { old.push(join(&top, n)); } true }); for d in old { wipe(&d); }
    let d = unique(&top, &u(&format!("{:x}", now / 10_000)), ""); CreateDirectoryW(lp(&d).as_ptr(), null()); d
}
/// Takes some things out of an archive. arcopen, arccopy: [archive, folder in it, names in the archive..]; arcget: the same after the folder they go to.
unsafe fn take(main: HWND, verb: &str, a: &[W]) -> bool {
    let (to, a) = if verb == "arcget" { (Some(&a[0]), &a[1..]) } else { (None, a) }; if a.len() < 3 { return false; } let f = &a[0]; let want = Want { skip: if a[1].is_empty() { 0 } else { a[1].split(|&c| c == 92).count() }, picks: a[2..].iter().map(|p| low(p)).collect() };
    let out = match to { Some(d) => { let o = unique(d, stem(f), ""); if CreateDirectoryW(lp(&o).as_ptr(), null()) == 0 { message("Feather can't write to that folder."); return false; } o } None => shelf() };
    let r = unpack(f, &out, &want); mark(f, &out); let mut got = vec![]; fs::each(&out, |n, _, _, _, _| { got.push(join(&out, n)); true });
    match verb {
        "arcget" => lift(&out, to.unwrap_or(&out)),
        "arccopy" => { let h = window(); crate::ui::clip_put(h, &got, false); }
        // Changes would not find their way back into the archive, so the copy can't be written to.
        _ => for n in &a[2..] { let p = join(&out, n.get(if a[1].is_empty() { 0 } else { a[1].len() + 1 }..).unwrap_or(&[])); if GetFileAttributesW(lp(&p).as_ptr()) != INVALID_FILE_ATTRIBUTES { SetFileAttributesW(lp(&p).as_ptr(), FILE_ATTRIBUTE_READONLY); if crate::view::shows(&p) { crate::view::open(&p); } else { open(&p, null()); } } },
    }
    PostMessageW(main, WM_HELPER, 0, r.is_err() as isize); if let Err(e) = &r { message(&format!("Not everything could be taken out of {}.\n\n{}", String::from_utf16_lossy(base(f)), e)); } if verb == "arcopen" { linger(); } windows_sys::Win32::System::Threading::ExitProcess(0)
}
unsafe fn unzip(a: &[W], here: bool) -> bool {
    let mut all = true;
    for f in a {
        let out = unique(&parent(f), plain_stem(f), "");
        let r = if CreateDirectoryW(lp(&out).as_ptr(), null()) == 0 { Err(String::from("The folder could not be created.")) }
            else { unpack(f, &out, &Want::default()) };
        mark(f, &out); if here { lift(&out, &parent(f)); }
        // Only succeeds when nothing was extracted.
        if let Err(e) = r { RemoveDirectoryW(lp(&out).as_ptr()); message(&format!("Could not extract all of {}.\n\n{}", String::from_utf16_lossy(base(f)), e)); all = false; }
    }
    all
}
/// Whether Windows holds a file to be from the internet.
pub fn marked(f: &[u16]) -> bool { unsafe { GetFileAttributesW(lp(&cat(&[f, &u(":Zone.Identifier")])).as_ptr()) != INVALID_FILE_ATTRIBUTES } }
/// Copies the "downloaded from the internet" mark onto extracted files, so SmartScreen and Office still check them.
unsafe fn mark(archive: &[u16], out: &[u16]) {
    let z = u(":Zone.Identifier"); let Some(b) = fs::read(&cat(&[archive, &z]), 4096) else { return };
    let mut stack = vec![out.to_vec()];
    while let Some(d) = stack.pop() { fs::each(&d, |n, a, _, _, tag| { let p = join(&d, n); if a & fs::DIR != 0 { if !fs::is_link(a, tag) { stack.push(p); } } else { let h = CreateFileW(lp(&cat(&[&p, &z])).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_ALWAYS, 0, null_mut()); if h != INVALID_HANDLE_VALUE { let mut w = 0; WriteFile(h, b.as_ptr(), b.len() as u32, &mut w, null_mut()); CloseHandle(h); } } true }); }
}
/// The first run of hexadecimal digits in the copied text that is as long as a checksum.
unsafe fn copied_sum() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::*;
    let t = if cfg!(feature = "hidden-desktop-tests") { env("FEATHER_SUM") } else { if OpenClipboard(null_mut()) == 0 { return None; } let h = GetClipboardData(13); let mut v = vec![]; if !h.is_null() { let p = GlobalLock(h) as *const u16; if !p.is_null() { let n = (GlobalSize(h) / 2).min(4096); v = cut(core::slice::from_raw_parts(p, n)).to_vec(); GlobalUnlock(h); } } CloseClipboard(); v };
    String::from_utf16_lossy(&t).split(|c: char| !c.is_ascii_alphanumeric()).find(|w| matches!(w.len(), 32 | 40 | 64 | 128) && w.bytes().all(|b| b.is_ascii_hexdigit())).map(|w| w.to_lowercase())
}
unsafe fn hash(f: &[u16]) {
    let h = CreateFileW(lp(f).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, null_mut());
    if h == INVALID_HANDLE_VALUE { message("Could not open the file."); return; }
    // If a checksum is on the clipboard, for example from a download page, it is checked as well. The kind shows in its length.
    let given = copied_sum(); let kinds: [(usize, usize, &str); 4] = [(0x21, 16, "MD5"), (0x31, 20, "SHA-1"), (0x41, 32, "SHA-256"), (0x61, 64, "SHA-512")]; let other = given.as_ref().and_then(|g| kinds.iter().find(|k| k.1 * 2 == g.len()));
    let (mut hh, mut h2) = (null_mut(), null_mut()); BCryptCreateHash(0x41 as _, &mut hh, null_mut(), 0, null(), 0, 0); if let Some(k) = other { BCryptCreateHash(k.0 as _, &mut h2, null_mut(), 0, null(), 0, 0); }
    let mut b = vec![0u8; 1 << 20]; let mut n = 0; let mut ok = true;
    loop { if ReadFile(h, b.as_mut_ptr(), b.len() as u32, &mut n, null_mut()) == 0 { ok = false; break; } if n == 0 { break; } BCryptHashData(hh, b.as_ptr(), n, 0); if !h2.is_null() { BCryptHashData(h2, b.as_ptr(), n, 0); } }
    let mut d = [0u8; 32]; ok &= BCryptFinishHash(hh, d.as_mut_ptr(), 32, 0) >= 0;
    if !ok { message("Could not read the whole file."); return; }
    let mut t = format!("{}\n\nSHA-256:\n", String::from_utf16_lossy(base(f)));
    for x in d { t += &format!("{:02x}", x); }
    if let (Some(k), Some(g)) = (other, given) {
        let mut d = [0u8; 64]; if BCryptFinishHash(h2, d.as_mut_ptr(), k.1 as u32, 0) < 0 { message("Could not work out the checksum."); return; } let mine: String = d[..k.1].iter().map(|x| format!("{:02x}", x)).collect();
        if mine == g { t += &format!("\n\nIt MATCHES the {} checksum you copied.", k.2); } else { t += &format!("\n\nIt does NOT MATCH the {} checksum you copied:\n{}", k.2, g); MessageBoxW(null_mut(), uz(&t).as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_SETFOREGROUND | MB_ICONWARNING); return; }
    }
    message(&(t + "\n\n(Ctrl+C copies this window)"));
}
