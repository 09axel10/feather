//! Smaller jobs of the helper process: who has a file open, smaller copies of pictures; and how full wireless devices are.
use crate::{fs, helper::message, rt::*};
use windows_sys::Win32::{Foundation::*, System::LibraryLoader::*, UI::WindowsAndMessaging::*};
use windows_sys::core::GUID;

unsafe fn library(n: &str) -> Option<HMODULE> { let m = LoadLibraryExW(uz(n).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { None } else { Some(m) } }
macro_rules! f { ($m:expr, $n:literal, $t:ty) => { core::mem::transmute::<_, $t>(GetProcAddress($m, concat!($n, "\0").as_ptr())?) }; }

/// What Windows' Restart Manager says about a program that holds a file.
#[repr(C)] struct User { pid: u32, since: [u32; 2], name: [u16; 256], service: [u16; 64], kind: u32, status: u32, session: u32, again: i32 }
/// The programs that have any of `files` open, as (process, name, whether it may be asked to close: not a service, Explorer or a part of Windows).
unsafe fn users(files: &[W]) -> Option<Vec<(u32, W, bool)>> {
    let m = library("rstrtmgr.dll")?; let start = f!(m, "RmStartSession", unsafe extern "system" fn(*mut u32, u32, *mut u16) -> u32); let add = f!(m, "RmRegisterResources", unsafe extern "system" fn(u32, u32, *const *const u16, u32, *const c_void, u32, *const c_void) -> u32);
    let list = f!(m, "RmGetList", unsafe extern "system" fn(u32, *mut u32, *mut u32, *mut User, *mut u32) -> u32); let end = f!(m, "RmEndSession", unsafe extern "system" fn(u32) -> u32);
    let (mut h, mut key) = (0, [0u16; 40]); if start(&mut h, 0, key.as_mut_ptr()) != 0 { return None; }
    let v: Vec<W> = files.iter().map(|x| z(x)).collect(); let q: Vec<*const u16> = v.iter().map(|x| x.as_ptr()).collect(); let mut out = None;
    if add(h, q.len() as u32, q.as_ptr(), 0, null(), 0, null()) == 0 {
        let (mut need, mut why) = (0, 0); let mut room = 16u32;
        for _ in 0..4 { let mut l: Vec<User> = (0..room).map(|_| zeroed()).collect(); let mut n = room; let r = list(h, &mut need, &mut n, l.as_mut_ptr(), &mut why); if r == ERROR_MORE_DATA { room = need + 8; continue; } if r == 0 { out = Some(l[..n as usize].iter().map(|u| (u.pid, cut(&u.name).to_vec(), !matches!(u.kind, 3 | 4 | 1000))).collect()); } break; }
    }
    end(h); out
}
/// Files in a folder and below, `most` at the most. Links are not followed.
pub fn below(dir: &[u16], v: &mut Vec<W>, most: usize) { let mut dirs = vec![]; fs::each(dir, |n, a, _, _, _| { if a & fs::DIR == 0 { v.push(join(dir, n)); } else if a & 0x400 == 0 { dirs.push(join(dir, n)); } v.len() < most }); for d in dirs { if v.len() >= most { return; } below(&d, v, most); } }
pub unsafe fn in_use(items: &[W]) {
    const MOST: usize = 5000; let mut v = vec![]; let mut dirs = false; for i in items { let a = windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(lp(i).as_ptr()); if a != u32::MAX && a & fs::DIR != 0 { dirs = true; below(i, &mut v, MOST); } else { v.push(i.clone()); } }
    let some = if v.len() >= MOST { format!(" Only the first {} files were looked at.", MOST) } else { String::new() }; let hint = if dirs { " A program can also hold the folder itself, such as a terminal that is in it. Windows does not tell that." } else { "" };
    if v.is_empty() { return message("There are no files in this folder."); }
    let Some(u_) = users(&v) else { return message("Windows could not find out which programs use this.") };
    if u_.is_empty() { return message(&format!("No program has this open.{}{}", hint, some)); }
    let t: String = u_.iter().map(|x| format!("{}  (process {})\n", String::from_utf16_lossy(&x.1), x.0)).collect(); let mut shown: Vec<u32> = vec![];
    unsafe extern "system" fn see(h: HWND, l: LPARAM) -> i32 { let mut p = 0; GetWindowThreadProcessId(h, &mut p); if IsWindowVisible(h) != 0 { (*(l as *mut Vec<u32>)).push(p); } 1 }
    EnumWindows(Some(see), &mut shown as *mut _ as isize); let close: Vec<u32> = u_.iter().filter(|x| x.2 && shown.contains(&x.0)).map(|x| x.0).collect();
    if close.is_empty() { return message(&format!("Open in:\n\n{}{}", t, some)); }
    if MessageBoxW(null_mut(), uz(&format!("Open in:\n\n{}{}\nAsk the programs with a window to close? They can still offer to save your work.", t, some)).as_ptr(), uz("Feather").as_ptr(), MB_YESNO | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_ICONQUESTION) != IDYES { return; }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 { let mut p = 0; GetWindowThreadProcessId(h, &mut p); if IsWindowVisible(h) != 0 && (*(l as *const Vec<u32>)).contains(&p) { PostMessageW(h, WM_CLOSE, 0, 0); } 1 }
    EnumWindows(Some(each), &close as *const _ as isize);
}

/// Writes a copy of each picture whose longest side is `side`, beside it and under a free name. Returns how many, and how many were small enough already.
pub unsafe fn shrink(side: i32, files: &[W]) -> Option<(usize, usize)> {
    let m = library("gdiplus.dll")?; let up = f!(m, "GdiplusStartup", unsafe extern "system" fn(*mut usize, *const [usize; 3], *mut c_void) -> i32); let open = f!(m, "GdipLoadImageFromFile", unsafe extern "system" fn(*const u16, *mut P) -> i32); let size = f!(m, "GdipGetImageDimension", unsafe extern "system" fn(P, *mut f32, *mut f32) -> i32);
    let blank = f!(m, "GdipCreateBitmapFromScan0", unsafe extern "system" fn(i32, i32, i32, i32, *mut u32, *mut P) -> i32); let on = f!(m, "GdipGetImageGraphicsContext", unsafe extern "system" fn(P, *mut P) -> i32); let mode = f!(m, "GdipSetInterpolationMode", unsafe extern "system" fn(P, i32) -> i32); let half = f!(m, "GdipSetPixelOffsetMode", unsafe extern "system" fn(P, i32) -> i32);
    let draw = f!(m, "GdipDrawImageRectRectI", unsafe extern "system" fn(P, P, i32, i32, i32, i32, i32, i32, i32, i32, i32, P, P, P) -> i32); let (attr, wrap) = (f!(m, "GdipCreateImageAttributes", unsafe extern "system" fn(*mut P) -> i32), f!(m, "GdipSetImageAttributesWrapMode", unsafe extern "system" fn(P, i32, u32, i32) -> i32)); let turn = f!(m, "GdipImageRotateFlip", unsafe extern "system" fn(P, i32) -> i32); let note_size = f!(m, "GdipGetPropertyItemSize", unsafe extern "system" fn(P, u32, *mut u32) -> i32); let note = f!(m, "GdipGetPropertyItem", unsafe extern "system" fn(P, u32, u32, *mut u8) -> i32);
    let save = f!(m, "GdipSaveImageToFile", unsafe extern "system" fn(P, *const u16, *const GUID, *const c_void) -> i32); let (drop_i, drop_g) = (f!(m, "GdipDisposeImage", unsafe extern "system" fn(P) -> i32), f!(m, "GdipDeleteGraphics", unsafe extern "system" fn(P) -> i32));
    const QUALITY: GUID = guid(0x1D5BE4B5, 0xFA4A, 0x452D, [0x9C, 0xDD, 0x5D, 0xB3, 0x51, 0x05, 0xE7, 0xEB]); #[repr(C)] struct Best { n: usize, what: GUID, count: u32, kind: u32, value: *const u32 } let q = 90u32; let best = Best { n: 1, what: QUALITY, count: 1, kind: 4, value: &q };
    let mut t = 0; if up(&mut t, &[1, 0, 0], null_mut()) != 0 { return None; } let (mut made, mut small) = (0, 0);
    // Mirrored beyond the edge, or the border would mix with black.
    let mut edge = null_mut(); attr(&mut edge); wrap(edge, 3, 0, 0);
    for p in files {
        let mut i = null_mut(); if open(lp(p).as_ptr(), &mut i) != 0 { continue; }
        // Cameras store pictures lying on their side, with a note how to turn them.
        let mut n = 0; if note_size(i, 0x112, &mut n) == 0 && n >= 26 && n < 200 { let mut b = [0u64; 25]; if note(i, 0x112, n, b.as_mut_ptr() as _) == 0 { let v = *(b[2] as *const u16); if (2..=8).contains(&v) { turn(i, [4, 2, 6, 5, 1, 7, 3][v as usize - 2]); } } }
        let (mut w, mut h) = (0f32, 0f32); size(i, &mut w, &mut h); let k = side as f32 / w.max(h).max(1.0); if k >= 1.0 { small += 1; drop_i(i); continue; } let (sw, sh) = (w as i32, h as i32); let (w, h) = (((w * k + 0.5) as i32).max(1), ((h * k + 0.5) as i32).max(1));
        let jpg = ["jpg", "jpeg", "jfif"].iter().any(|e| is(ext(p), e)); let (mut b, mut g) = (null_mut(), null_mut());
        if blank(w, h, 0, if jpg { 0x21808 } else { 0x26200A }, null_mut(), &mut b) == 0 && on(b, &mut g) == 0 {
            mode(g, 7); half(g, 2); let ok = draw(g, i, 0, 0, w, h, 0, 0, sw, sh, 2, edge, null_mut(), null_mut()) == 0; drop_g(g); let n = base(p); let stem = &n[..n.len() - ext(p).len() - 1]; let dir = parent(p); let e = if jpg { "jpg" } else { "png" };
            let to = (1..).map(|c| join(&dir, &cat(&[stem, &u(&if c == 1 { format!(" ({}).{}", side, e) } else { format!(" ({}) {}.{}", side, c, e) })]))).find(|t| windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(lp(t).as_ptr()) == u32::MAX)?;
            if ok && save(b, lp(&to).as_ptr(), &guid(if jpg { 0x557CF401 } else { 0x557CF406 }, 0x1A04, 0x11D3, [0x9A, 0x73, 0, 0, 0xF8, 0x1E, 0xF3, 0x2E]), if jpg { &best as *const _ as _ } else { null() }) == 0 { made += 1; }
        }
        if !b.is_null() { drop_i(b); } drop_i(i);
    }
    Some((made, small))
}

/// Connected Bluetooth devices that tell how full they are, with that in percent. Windows also remembers this for devices that are away; those are left out.
pub unsafe fn batteries() -> Vec<(W, u32)> { read_batteries().unwrap_or_default() }
unsafe fn read_batteries() -> Option<Vec<(W, u32)>> {
    #[repr(C)] struct Key(GUID, u32); const LEVEL: Key = Key(guid(0x104EA319, 0x6EE2, 0x4701, [0xBD, 0x47, 0x8D, 0xDB, 0xF4, 0x25, 0xBB, 0xE5]), 2); const HERE: Key = Key(guid(0x83DA6326, 0x97A6, 0x4088, [0x94, 0x53, 0xA1, 0x92, 0x3F, 0x57, 0x3B, 0x29]), 15); const NAME: Key = Key(guid(0xB725F130, 0x47EF, 0x101A, [0xA5, 0xF1, 0x02, 0x60, 0x8C, 0x9E, 0xEB, 0xAC]), 10);
    let m = library("cfgmgr32.dll")?; let room = f!(m, "CM_Get_Device_ID_List_SizeW", unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32); let list = f!(m, "CM_Get_Device_ID_ListW", unsafe extern "system" fn(*const u16, *mut u16, u32, u32) -> u32);
    let find = f!(m, "CM_Locate_DevNodeW", unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32); let get = f!(m, "CM_Get_DevNode_PropertyW", unsafe extern "system" fn(u32, *const Key, *mut u32, *mut u8, *mut u32, u32) -> u32);
    let mut all: Vec<(W, Option<bool>, Option<u32>, W)> = vec![];
    for bus in ["BTHENUM", "BTHLE"] {
        let bus = uz(bus); let mut n = 0; if room(&mut n, bus.as_ptr(), 0x101) != 0 || n < 2 { continue; } let mut b = vec![0u16; n as usize]; if list(bus.as_ptr(), b.as_mut_ptr(), n, 0x101) != 0 { continue; }
        for id in b.split(|&c| c == 0).filter(|i| !i.is_empty()) {
            let mut d = 0; if find(&mut d, z(id).as_ptr(), 0) != 0 { continue; } let (mut kind, mut v, mut n) = (0, [0u16; 200], 1); let byte = |v: &[u16; 200]| v[0] & 255;
            let here = if get(d, &HERE, &mut kind, v.as_mut_ptr() as _, &mut n, 0) == 0 { Some(byte(&v) != 0) } else { None }; n = 1; let level = if get(d, &LEVEL, &mut kind, v.as_mut_ptr() as _, &mut n, 0) == 0 && byte(&v) <= 100 { Some(byte(&v) as u32) } else { None };
            let mut name = vec![]; if level.is_some() { v = [0; 200]; n = 398; if get(d, &NAME, &mut kind, v.as_mut_ptr() as _, &mut n, 0) == 0 { name = cut(&v).to_vec(); } } all.push((id.to_vec(), here, level, name));
        }
    }
    // Headsets tell it through one of their services, which carries the address of the device it belongs to.
    let near = |id: &[u16]| all.iter().filter(|o| o.1 == Some(true)).any(|o| { let t = low(&o.0); let d = u("dev_"); t.windows(4).position(|w| w == &d[..]).is_some_and(|i| t.len() >= i + 16 && low(id).windows(12).any(|w| w == &t[i + 4..i + 16])) });
    let mut out: Vec<(W, u32)> = vec![]; for a in &all { if let Some(l) = a.2 { if cfg!(feature = "hidden-desktop-tests") || a.1.unwrap_or_else(|| near(&a.0)) { let hf = u(" Hands-Free AG"); let n = if a.3.ends_with(&hf) { a.3[..a.3.len() - hf.len()].to_vec() } else { a.3.clone() }; if !out.iter().any(|o| o.0 == n) { out.push((n, l)); } } } }
    Some(out)
}
pub const LEVELS: usize = 0xFEA2;
/// `--levels`: tells the taskbar how full the devices are.
pub unsafe fn tell() {
    let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if w.is_null() { return; }
    for (n, l) in batteries() { let t = cat(&[&[l as u16], &n]); let c = windows_sys::Win32::System::DataExchange::COPYDATASTRUCT { dwData: LEVELS, cbData: t.len() as u32 * 2, lpData: t.as_ptr() as _ }; let mut r = 0; SendMessageTimeoutW(w, WM_COPYDATA, 0, &c as *const _ as isize, SMTO_ABORTIFHUNG, 2000, &mut r); }
}
