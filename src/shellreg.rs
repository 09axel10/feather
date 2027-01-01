//! Opt-in registry entries (current user only): opening folders and Win+E with Feather, and starting with Windows.
use crate::rt::*;
use windows_sys::Win32::System::Registry::*;
const DIRS: [&str; 2] = ["Software\\Classes\\Directory\\shell", "Software\\Classes\\Drive\\shell"];
const WINE: &str = "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub unsafe fn set(key: &str, name: Option<&str>, val: &[u16]) -> bool {
    let v = z(val); let n = name.map(uz);
    RegSetKeyValueW(HKEY_CURRENT_USER, uz(key).as_ptr(), n.as_ref().map_or(null(), |n| n.as_ptr()), REG_SZ, v.as_ptr() as _, v.len() as u32 * 2) == 0
}
pub unsafe fn get(key: &str, name: Option<&str>) -> Option<W> {
    let mut b = [0u16; 1024]; let mut n = 2048; let nm = name.map(uz);
    if RegGetValueW(HKEY_CURRENT_USER, uz(key).as_ptr(), nm.as_ref().map_or(null(), |n| n.as_ptr()), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n) == 0 { Some(cut(&b).to_vec()) } else { None }
}
unsafe fn del(key: &str) { RegDeleteTreeW(HKEY_CURRENT_USER, uz(key).as_ptr()); }

pub fn is_default() -> bool { unsafe { get(DIRS[0], None).is_some_and(|v| is(&v, "feather")) } }
pub fn set_default(on: bool) -> bool {
    unsafe {
        let mut ok = true;
        for k in DIRS {
            if on {
                // Remember whatever was there so turning this off puts it back.
                if let Some(old) = get(k, None).filter(|v| !is(v, "feather")) { ok &= set(k, Some("FeatherPrevious"), &old); }
                ok &= set(&format!("{}\\feather", k), None, &u("Open in Feather"));
                ok &= set(&format!("{}\\feather\\command", k), None, &cat(&[&[34], &exe(), &u("\" \"%1\"")]));
                ok &= set(k, None, &u("feather"));
            } else {
                match get(k, Some("FeatherPrevious")) { Some(old) => { set(k, None, &old); } None => { RegDeleteKeyValueW(HKEY_CURRENT_USER, uz(k).as_ptr(), null()); } }
                RegDeleteKeyValueW(HKEY_CURRENT_USER, uz(k).as_ptr(), uz("FeatherPrevious").as_ptr());
                del(&format!("{}\\feather", k));
            }
        }
        let cmd = format!("{}\\shell\\opennewwindow\\command", WINE); let mine = cat(&[&[34], &exe(), &[34]]);
        if on && get(&cmd, None).is_none() { ok &= set(&cmd, None, &mine) && set(&cmd, Some("DelegateExecute"), &[]); }
        // Another program's Win+E entry is left alone.
        else if !on && get(&cmd, None).is_some_and(|v| eqi(&v, &mine)) { del(WINE); }
        ok
    }
}
/// Whether an entry starts this very copy of Feather, not another one.
fn mine(v: Option<W>) -> bool { let m = cat(&[&[34], &exe(), &[34]]); v.is_some_and(|v| v.len() >= m.len() && eqi(&v[..m.len()], &m)) }
pub fn is_mine() -> bool { is_default() && unsafe { mine(get(&format!("{}\\feather\\command", DIRS[0]), None)) || crate::setup::is_setup() } }
pub fn bar_autostart_mine() -> bool { unsafe { mine(get(RUN, Some("FeatherBar"))) } }
pub fn autostart_mine() -> bool { unsafe { mine(get(RUN, Some("FeatherWM"))) } }
/// What starts with Windows: 0 = nothing, 1 = the taskbar, 2 = everything, without Explorer.
pub fn bar_mode() -> i32 { unsafe { get(RUN, Some("FeatherBar")).map_or(0, |v| if v.ends_with(&u("--shell")) { 2 } else { 1 }) } }
pub fn bar_autostart() -> bool { unsafe { get(RUN, Some("FeatherBar")).is_some() && crate::boot::mine("FeatherBar") } }
pub fn wallpaper_style() -> i64 { unsafe { get("Control Panel\\Desktop", Some("WallpaperStyle")).map_or(10, |v| num(&v)) } }
pub fn set_bar_autostart(on: bool, shell: bool) { unsafe { if on { crate::boot::allow("FeatherBar"); set(RUN, Some("FeatherBar"), &cat(&[&[34], &exe(), &u(if shell { "\" --shell" } else { "\" --bar" })])); } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, uz(RUN).as_ptr(), uz("FeatherBar").as_ptr()); } } }
pub fn autostart() -> bool { unsafe { get(RUN, Some("FeatherWM")).is_some() && crate::boot::mine("FeatherWM") } }
pub fn set_autostart(on: bool) { unsafe { if on { crate::boot::allow("FeatherWM"); set(RUN, Some("FeatherWM"), &cat(&[&[34], &exe(), &u("\" --wm")])); } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, uz(RUN).as_ptr(), uz("FeatherWM").as_ptr()); } } }
