//! Reads the text in a picture with the recognition that is part of Windows. Everything happens on this PC.
use crate::{media::{done, factory, get, string, wait}, rt::*};
use windows_sys::{core::GUID, Win32::Graphics::Gdi::*};

const ENGINE: GUID = guid(0x5bffa85a, 0x3384, 0x3540, [0x99, 0x40, 0x69, 0x91, 0x20, 0xd4, 0x28, 0xa8]);
const BITMAP: GUID = guid(0xdf0385db, 0x672f, 0x4a9d, [0x80, 0x6e, 0xc2, 0x44, 0x2f, 0x34, 0x3e, 0x86]);
const BUFFER: GUID = guid(0x320b7e22, 0x3cb0, 0x4cdf, [0x86, 0x63, 0x1d, 0x28, 0x91, 0x00, 0x65, 0xeb]);
const BGRA: i32 = 87;

/// The lines of text in `px`. Nothing: no recognition is installed.
pub unsafe fn read(w: i32, h: i32, px: &[u32]) -> Option<W> {
    let s = factory("Windows.Media.Ocr.OcrEngine", &ENGINE)?; let mut most = 0u32; vt::<unsafe extern "system" fn(P, *mut u32) -> i32>(s, 6)(s, &mut most); let mut e = get(s, 10);
    // None for the languages of this account: then any that is there.
    if e.is_null() { let l = get(s, 7); if !l.is_null() { let mut o: P = null_mut(); vt::<unsafe extern "system" fn(P, u32, *mut P) -> i32>(l, 6)(l, 0, &mut o); if !o.is_null() { vt::<unsafe extern "system" fn(P, P, *mut P) -> i32>(s, 9)(s, o, &mut e); release(o); } release(l); } }
    release(s); if e.is_null() { return None; }
    // Small letters are read far better at twice the size; what is too large has to shrink.
    let most = most.max(1000) as i32; let (mut a, mut b) = (w, h); if w.max(h) * 2 <= most && w as i64 * h as i64 <= 4_000_000 { a = w * 2; b = h * 2; } else if w.max(h) > most { a = (w as i64 * most as i64 / w.max(h) as i64).max(1) as i32; b = (h as i64 * most as i64 / w.max(h) as i64).max(1) as i32; }
    // It wants some room around the letters, and refuses very small pictures.
    let (x, y) = ((a + 40).clamp(60, most), (b + 40).clamp(60, most)); let (a, b) = (a.min(x), b.min(y)); let (dc, out) = crate::shot::dib(x, y); if out.is_null() { release(e); return None; }
    let back = px.first().copied().unwrap_or(0); for i in 0..(x * y) as usize { *out.add(i) = back; }
    let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; SetStretchBltMode(dc, HALFTONE); StretchDIBits(dc, (x - a) / 2, (y - b) / 2, a, b, 0, 0, w, h, px.as_ptr() as _, &i, DIB_RGB_COLORS, SRCCOPY); GdiFlush();
    for i in 0..(x * y) as usize { *out.add(i) |= 0xff00_0000; }
    let mut buf: P = null_mut(); if let Some(s) = factory("Windows.Security.Cryptography.CryptographicBuffer", &BUFFER) { vt::<unsafe extern "system" fn(P, u32, *const u8, *mut P) -> i32>(s, 9)(s, (x * y * 4) as u32, out as _, &mut buf); release(s); }
    let o = GetCurrentObject(dc, OBJ_BITMAP as u32); DeleteDC(dc); DeleteObject(o);
    let mut bmp: P = null_mut(); if !buf.is_null() { if let Some(s) = factory("Windows.Graphics.Imaging.SoftwareBitmap", &BITMAP) { vt::<unsafe extern "system" fn(P, P, i32, i32, i32, *mut P) -> i32>(s, 9)(s, buf, BGRA, x, y, &mut bmp); release(s); } release(buf); }
    let mut op: P = null_mut(); if !bmp.is_null() { vt::<unsafe extern "system" fn(P, P, *mut P) -> i32>(e, 6)(e, bmp, &mut op); }
    for _ in 0..15 { if wait(op) { break; } } let r = done(op); let mut t: W = vec![];
    if !r.is_null() { let l = get(r, 6); if !l.is_null() { let mut n = 0u32; vt::<unsafe extern "system" fn(P, *mut u32) -> i32>(l, 7)(l, &mut n); for i in 0..n { let mut o: P = null_mut(); vt::<unsafe extern "system" fn(P, u32, *mut P) -> i32>(l, 6)(l, i, &mut o); if o.is_null() { continue; } if !t.is_empty() { t.extend([13, 10]); } t.extend(string(o, 7)); release(o); } release(l); } release(r); }
    if !bmp.is_null() { release(bmp); } release(e); Some(t)
}
/// The languages Windows has a recognition for.
const TAGS: [&str; 35] = ["en-US", "en-GB", "es-MX", "es-ES", "pt-BR", "pt-PT", "fr-FR", "fr-CA", "de-DE", "it-IT", "nl-NL", "pl-PL", "ar-SA", "bg-BG", "bs-LATN-BA", "cs-CZ", "da-DK", "el-GR", "fi-FI", "hr-HR", "hu-HU", "ja-JP", "ko-KR", "nb-NO", "ro-RO", "ru-RU", "sk-SK", "sl-SI", "sr-CYRL-RS", "sr-LATN-RS", "sv-SE", "tr-TR", "zh-CN", "zh-HK", "zh-TW"];
/// Offers to have Windows install its recognition. Windows asks for an administrator and does the rest itself.
pub unsafe fn missing() {
    use windows_sys::Win32::{Globalization::GetUserDefaultLocaleName, UI::{Shell::ShellExecuteW, WindowsAndMessaging::*}};
    let mut b = [0u16; 85]; GetUserDefaultLocaleName(b.as_mut_ptr(), 85); let me = low(cut(&b)); let same = |t: &&&str, n: usize| low(&u(t)).get(..n).is_some_and(|t| me.get(..n) == Some(t)); let tag = TAGS.iter().find(|t| same(t, t.len())).or_else(|| TAGS.iter().find(|t| same(t, 3))).unwrap_or(&TAGS[0]);
    let what = format!("/Online /Add-Capability /CapabilityName:Language.OCR~~~{}~0.0.1.0", tag); if cfg!(feature = "hidden-desktop-tests") { crate::fs::write(&join(&env("APPDATA"), &u("Feather\\missing.txt")), what.as_bytes()); return; }
    let ask = format!("Windows' text recognition is not installed on this PC.\n\nInstall it now ({})? Windows downloads a few megabytes from Microsoft and asks for an administrator. Once the black window has closed, try again.", tag);
    if MessageBoxW(null_mut(), uz(&ask).as_ptr(), uz("Feather").as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES { ShellExecuteW(null_mut(), uz("runas").as_ptr(), z(&join(&env("WINDIR"), &u("System32\\dism.exe"))).as_ptr(), uz(&what).as_ptr(), null(), SW_SHOWNORMAL as i32); }
}
