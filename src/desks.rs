//! Several desktops while Explorer is not running. Each window of another desktop is hidden and carries the number of its desktop, so there
//! is nothing to keep in memory, and whoever comes next can bring them all back.
use crate::{bar, rt::*};
use windows_sys::Win32::{Foundation::*, System::SystemInformation::GetTickCount64, UI::WindowsAndMessaging::*};

pub const MOST: usize = 9;
/// Windows hide and show in their own time; until then what is visible says nothing about where it belongs.
pub const SETTLE: u64 = 1500;
static mut NOW: usize = 1;
static mut AT: u64 = 0;
/// False until there was a second desktop: then nothing has to be looked at.
static mut USED: bool = false;
static mut LAST: [HWND; MOST + 1] = [null_mut(); MOST + 1];

fn name() -> W { uz("FeatherDesk") }
pub unsafe fn now() -> usize { NOW }
unsafe fn home(h: HWND) -> usize { GetPropW(h, name().as_ptr()) as usize }
/// Whether `h` is on another desktop.
pub unsafe fn away(h: HWND) -> bool { home(h) != 0 && IsWindowVisible(h) == 0 }
/// Every window that belongs to a desktop: the number it carries, and whether it can be seen.
unsafe fn all() -> Vec<(HWND, usize, bool)> {
    unsafe extern "system" fn f(h: HWND, l: LPARAM) -> i32 { let (n, seen) = (home(h), IsWindowVisible(h) != 0); if n != 0 || seen && bar::listed(GetAncestor(h, GA_ROOTOWNER)) { (*(l as *mut Vec<(HWND, usize, bool)>)).push((h, n, seen)); } 1 }
    let mut v = vec![]; EnumWindows(Some(f), &mut v as *mut _ as isize); v
}
/// How many there are: up to the last one with a window.
pub unsafe fn count() -> usize { all().iter().map(|w| w.1).max().unwrap_or(0).max(NOW).min(MOST) }
/// Windows on desktop `n`, without their dialogs.
pub unsafe fn open(n: usize) -> usize { all().iter().filter(|w| GetAncestor(w.0, GA_ROOTOWNER) == w.0 && if w.1 != 0 { w.1 == n } else { n == NOW }).count() }
/// Marks and hides. Programs running as administrator don't allow it, and one that hangs would vanish at some later time: they stay.
unsafe fn hide(h: HWND, n: usize) { if IsHungAppWindow(h) == 0 && SetPropW(h, name().as_ptr(), n as _) != 0 { ShowWindowAsync(h, SW_HIDE); } }
/// Goes to desktop `to`, and takes `with` along.
pub unsafe fn go(to: usize, with: HWND) {
    if to == NOW || to < 1 || to > MOST { return; } let (from, fresh) = (NOW, GetTickCount64() - AT < SETTLE); let v = all(); LAST[from] = GetForegroundWindow(); let with = if with.is_null() { with } else { GetAncestor(with, GA_ROOTOWNER) };
    for &(h, n, seen) in &v {
        let n = if n != 0 && (fresh || !seen) { n } else { from }; let n = if !with.is_null() && GetAncestor(h, GA_ROOTOWNER) == with { to } else { n };
        if n != to { hide(h, n); } else if home(h) != 0 { SetPropW(h, name().as_ptr(), n as _); ShowWindowAsync(h, SW_SHOWNA); }
    }
    NOW = to; AT = GetTickCount64(); USED = true; let here = |h: HWND| !h.is_null() && v.iter().any(|w| w.0 == h && (w.1 == to || h == with)); let f = if !with.is_null() { with } else if here(LAST[to]) { LAST[to] } else { v.iter().find(|w| w.1 == to && IsIconic(w.0) == 0).map_or(null_mut(), |w| w.0) };
    let f = if f.is_null() { FindWindowW(uz("FeatherDesktop").as_ptr(), null()) } else { f }; if !f.is_null() { SetForegroundWindow(f); }
}
/// Puts a window, with its dialogs, on desktop `n` and stays here.
pub unsafe fn send(h: HWND, n: usize) { if n == NOW || n < 1 || n > MOST { return; } USED = true; let r = GetAncestor(h, GA_ROOTOWNER); for w in all() { if GetAncestor(w.0, GA_ROOTOWNER) == r { hide(w.0, n); } } }
/// Gives this desktop up: its windows join those of the one before, or of the next if this is the first.
pub unsafe fn close() -> bool {
    if count() < 2 { return false; } let (here, join) = (NOW, if NOW > 1 { NOW - 1 } else { 2 }); let fresh = GetTickCount64() - AT < SETTLE;
    for (h, n, seen) in all() { if n == 0 || seen && !fresh { RemovePropW(h, name().as_ptr()); } else if n == join || n == here { SetPropW(h, name().as_ptr(), here.min(join) as _); ShowWindowAsync(h, SW_SHOWNA); } else if n > here.max(join) { SetPropW(h, name().as_ptr(), (n - 1) as _); } }
    NOW = here.min(join); AT = GetTickCount64(); true
}
/// Once all have moved: windows here carry no number. One that a program brought up itself has thereby come to this desktop.
pub unsafe fn settle() { if !USED || GetTickCount64() - AT < SETTLE { return; } for (h, n, seen) in all() { if n != 0 && (seen || n == NOW) { RemovePropW(h, name().as_ptr()); if !seen { ShowWindowAsync(h, SW_SHOWNA); } } } }
/// Shows everything again, also what an earlier Feather left hidden.
pub unsafe fn rescue() { for (h, n, _) in all() { if n != 0 { RemovePropW(h, name().as_ptr()); ShowWindowAsync(h, SW_SHOWNA); } } NOW = 1; }
