//! Tiny key=value settings files in %APPDATA%\Feather (UTF-16 text).
use crate::rt::*;
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*};

fn path(file: &str) -> W { let d = join(&env("APPDATA"), &u("Feather")); unsafe { CreateDirectoryW(z(&d).as_ptr(), null()); } join(&d, &u(file)) }
pub fn load(file: &str) -> Vec<(String, W)> {
    let b = crate::fs::read(&path(file), 1 << 20).unwrap_or_default();
    let t: W = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).filter(|&c| c != 0xFEFF && c != 13).collect();
    t.split(|&c| c == 10).filter_map(|l| l.iter().position(|&c| c == 61).map(|i| (String::from_utf16_lossy(&l[..i]), l[i + 1..].to_vec()))).collect()
}
/// Writes to a temporary file first so a crash cannot leave half a settings file.
pub fn save(file: &str, kv: &[(&str, W)]) {
    let mut t = vec![0xFEFFu16];
    for (k, v) in kv { t.extend(k.encode_utf16()); t.push(61); t.extend_from_slice(v); t.extend_from_slice(&[13, 10]); }
    unsafe {
        let (dst, tmp) = (z(&path(file)), z(&path(&format!("{}.tmp", file))));
        let h = CreateFileW(tmp.as_ptr(), GENERIC_WRITE, 0, null(), CREATE_ALWAYS, 0, null_mut()); if h == INVALID_HANDLE_VALUE { return; }
        let mut n = 0; let ok = WriteFile(h, t.as_ptr() as _, t.len() as u32 * 2, &mut n, null_mut()); CloseHandle(h);
        if ok != 0 { MoveFileExW(tmp.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING); }
    }
}
