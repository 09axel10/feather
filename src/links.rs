//! "Paste as shortcut" and "Paste as link". A link to a file is a second name for the same content (hard link); one to a folder is a
//! junction, which needs no administrator. Only across drives Windows wants its developer mode for it.
use crate::{helper, rt::*};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, IO::DeviceIoControl}};
use windows_sys::core::GUID;

pub const LINK: GUID = guid(0x00021401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const IID_LINK: GUID = guid(0x000214F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const IID_FILE: GUID = guid(0x0000010B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// A shortcut file at `at` to `target`, which starts in the folder of the target.
pub unsafe fn shortcut(at: &[u16], target: &[u16], about: &str) -> bool {
    let mut l: P = null_mut(); if CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_LINK, &mut l) < 0 { return false; } let text = |slot: usize, t: &[u16]| vt::<unsafe extern "system" fn(P, *const u16) -> i32>(l, slot)(l, z(t).as_ptr()) >= 0;
    let mut ok = text(20, target); if !about.is_empty() { text(7, &u(about)); } if GetFileAttributesW(lp(target).as_ptr()) & FILE_ATTRIBUTE_DIRECTORY == 0 { text(9, &parent(target)); }
    let mut f: P = null_mut(); ok = ok && vt::<unsafe extern "system" fn(P, *const GUID, *mut P) -> i32>(l, 0)(l, &IID_FILE, &mut f) >= 0; if ok { ok = vt::<unsafe extern "system" fn(P, *const u16, i32) -> i32>(f, 6)(f, z(at).as_ptr(), 1) >= 0; release(f); } release(l); ok
}
unsafe fn junction(at: &[u16], target: &[u16]) -> bool {
    if target.len() < 3 || target[1] != 58 || CreateDirectoryW(lp(at).as_ptr(), null()) == 0 { return false; }
    let (real, show) = (cat(&[&u("\\??\\"), target]), target); let mut b: W = vec![0, 0xA000, ((real.len() + show.len() + 2) * 2 + 8) as u16, 0, 0, (real.len() * 2) as u16, (real.len() * 2 + 2) as u16, (show.len() * 2) as u16]; b[0] = 3; b.extend(&real); b.push(0); b.extend(show); b.push(0);
    let h = CreateFileW(lp(at).as_ptr(), GENERIC_WRITE, 0, null(), OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, null_mut()); let mut n = 0; let ok = h != INVALID_HANDLE_VALUE && DeviceIoControl(h, 0x900A4, b.as_ptr() as _, (b.len() * 2) as u32, null_mut(), 0, &mut n, null_mut()) != 0;
    let e = GetLastError(); if h != INVALID_HANDLE_VALUE { CloseHandle(h); } if !ok { RemoveDirectoryW(lp(at).as_ptr()); SetLastError(e); } ok
}
/// Puts shortcuts or links to `files` into `dest`. False if nothing could be made.
pub unsafe fn make(link: bool, dest: &[u16], files: &[W]) -> bool {
    let (mut n, mut why) = (0, 0);
    for f in files {
        let a = GetFileAttributesW(lp(f).as_ptr()); if a == INVALID_FILE_ATTRIBUTES { why = GetLastError(); continue; } let dir = a & FILE_ATTRIBUTE_DIRECTORY != 0; let name = base(f); let name = if name.is_empty() || name.ends_with(&[58]) { u(&format!("Drive {}", f.first().map_or('C', |&c| c as u8 as char))) } else { name.to_vec() };
        if !link { if shortcut(&helper::unique(dest, &cat(&[&name, &u(" - Shortcut")]), ".lnk"), f, "") { n += 1; } else { why = ERROR_ACCESS_DENIED; } continue; }
        let e = if dir { vec![] } else { let e = ext(&name); if e.is_empty() || e.len() + 1 >= name.len() { vec![] } else { cat(&[&[46], &e]) } }; let stem = &name[..name.len() - e.len()];
        let to = helper::unique(dest, stem, &String::from_utf16_lossy(&e)); let flags = if dir { SYMBOLIC_LINK_FLAG_DIRECTORY } else { 0 } | SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE;
        if (if dir { junction(&to, f) } else { CreateHardLinkW(lp(&to).as_ptr(), lp(f).as_ptr(), null()) != 0 }) || CreateSymbolicLinkW(lp(&to).as_ptr(), lp(f).as_ptr(), flags) { n += 1; } else { why = GetLastError(); }
    }
    if n < files.len() { helper::message(&if why == ERROR_PRIVILEGE_NOT_HELD { String::from("A link to a file on another drive needs Windows' developer mode. A shortcut works without it.") } else { format!("{} of {} could not be made. {}", files.len() - n, files.len(), String::from_utf16_lossy(&crate::ui::error_text(why))) }); } n > 0
}
