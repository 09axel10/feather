//! Feather: a superlight file manager and tiling window manager for Windows.
#![no_std]
#![no_main]
#![allow(static_mut_refs, non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod arc; mod bar; mod cmd; mod desk; mod fs; mod helper; mod ini; mod panel; mod rt; mod setup; mod shell; mod shellreg; mod start; mod theme; mod tip; mod ui; mod wm; mod zip;
use rt::*;
use windows_sys::Win32::{System::{Environment::GetCommandLineW, Threading::ExitProcess}, UI::Shell::CommandLineToArgvW};

#[no_mangle] pub unsafe extern "system" fn start() -> ! {
    run(); ExitProcess(0)
}
#[inline(never)] unsafe fn run() {
    let mut n = 0; let v = CommandLineToArgvW(GetCommandLineW(), &mut n);
    let args: Vec<W> = (1..n as usize).map(|i| from_ptr(*v.add(i))).collect();
    if setup::is_setup() { setup::install(&args); return; }
    match args.first() {
        Some(a) if is(a, "--helper") && args.len() > 1 => helper::entry(num(&args[1]) as usize),
        Some(a) if is(a, "--wm") => wm::run(),
        Some(a) if is(a, "--wm-stop") => wm::stop(),
        Some(a) if is(a, "--bar") => bar::run(false),
        Some(a) if is(a, "--shell") => shell::enter(),
        Some(a) if is(a, "--shell-run") => bar::run(true),
        Some(a) if is(a, "--guard") && args.len() > 1 => shell::guard(num(&args[1]) as u32),
        Some(a) if is(a, "--desktop") => desk::run(),
        Some(a) if is(a, "--index") => start::index(),
        Some(a) if is(a, "--start") => start::run(args.get(1).map_or(0, |v| num(v)) as i32, args.get(2).map_or(600, |v| num(v)) as i32),
        Some(a) if is(a, "--panel") && args.len() > 3 => panel::run(is(&args[1], "clock"), num(&args[2]) as i32, num(&args[3]) as i32),
        Some(a) if is(a, "--find") && args.len() > 1 => ui::run(Some(env("USERPROFILE")), Some(args[1].clone())),
        Some(a) if is(a, "--bar-stop") || is(a, "--shell-stop") => shell::stop(),
        Some(a) if is(a, "--install") => setup::install(&args),
        Some(a) if is(a, "--uninstall") => setup::uninstall(&args),
        Some(a) if is(a, "--configure") && args.len() > 2 => ExitProcess(!setup::configure(num(&args[1]), num(&args[2]) != 0) as u32),
        Some(a) if is(a, "--default-on") => ExitProcess(!shellreg::set_default(true) as u32),
        Some(a) if is(a, "--default-off") => ExitProcess(!shellreg::set_default(false) as u32),
        a => ui::run(a.cloned(), None),
    }
}
