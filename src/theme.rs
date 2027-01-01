//! Light and dark colours, and the undocumented-but-stable switches for dark native menus.
use crate::rt::*;
use windows_sys::Win32::{Foundation::*, Graphics::Dwm::*, System::{LibraryLoader::*, Registry::*}, UI::Controls::SetWindowTheme};

#[derive(Clone, Copy)] pub struct Colors { pub bg: u32, pub panel: u32, pub field: u32, pub text: u32, pub dim: u32, pub hot: u32, pub sel: u32, pub line: u32, pub accent: u32 }
const fn c(h: u32) -> u32 { (h & 0xff) << 16 | h & 0xff00 | h >> 16 }
pub const DARK: Colors = Colors { bg: c(0x191919), panel: c(0x202020), field: c(0x2d2d2d), text: c(0xf0f0f0), dim: c(0x9d9d9d), hot: c(0x333333), sel: c(0x3d3d3d), line: c(0x353535), accent: c(0x4cc2ff) };
pub const LIGHT: Colors = Colors { bg: c(0xffffff), panel: c(0xf3f3f3), field: c(0xffffff), text: c(0x1a1a1a), dim: c(0x666666), hot: c(0xe6e6e6), sel: c(0xdcdcdc), line: c(0xdddddd), accent: c(0x0067c0) };

/// A step of `n` (of 256) from one colour to another.
pub const fn mix(a: u32, b: u32, n: u32) -> u32 { part(a, b, n, 0) | part(a, b, n, 8) | part(a, b, n, 16) }
const fn part(a: u32, b: u32, n: u32, s: u32) -> u32 { (((a >> s & 255) * (256 - n) + (b >> s & 255) * n) >> 8) << s }
/// The wallpaper's colour as the accent and, with `tint`, a touch of it in everything else.
pub fn colors(dark: bool, tint: bool) -> Colors {
    let mut k = if dark { DARK } else { LIGHT }; let Some(a) = crate::glass::accent(dark) else { return k }; k.accent = c(a);
    if tint { let n = if dark { 22 } else { 14 }; for v in [&mut k.bg, &mut k.panel, &mut k.field, &mut k.hot, &mut k.sel, &mut k.line] { *v = mix(*v, k.accent, n); } k.bg = mix(k.bg, if dark { 0 } else { 0xffffff }, 50); } k
}
pub unsafe fn caption(h: HWND, c: u32) { DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR as u32, &c as *const _ as _, 4); }

pub fn system_dark() -> bool {
    if demo() { return env("FEATHER_LIGHT").is_empty(); }
    unsafe {
        let mut v = 1u32; let mut n = 4;
        RegGetValueW(HKEY_CURRENT_USER, uz("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(), uz("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut _ as _, &mut n);
        v == 0
    }
}
unsafe fn mode(n: i32) {
    let m = LoadLibraryW(uz("uxtheme.dll").as_ptr()); if m.is_null() { return; }
    if let Some(f) = GetProcAddress(m, 135 as _) { core::mem::transmute::<_, unsafe extern "system" fn(i32) -> i32>(f)(n); }
    if let Some(f) = GetProcAddress(m, 136 as _) { core::mem::transmute::<_, unsafe extern "system" fn()>(f)(); }
}
pub unsafe fn dark_menus() { mode(2); }
pub unsafe fn apply(h: HWND, dark: bool) {
    mode(if dark { 2 } else { 3 }); let v = dark as i32;
    DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &v as *const _ as _, 4);
    let cap = if dark { DARK.panel } else { LIGHT.panel };
    DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR as u32, &cap as *const _ as _, 4);
}
pub unsafe fn control(h: HWND, dark: bool, class: &str) { SetWindowTheme(h, uz(if dark { class } else { "Explorer" }).as_ptr(), null()); }
