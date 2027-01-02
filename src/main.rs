//! Feather: a superlight file manager and tiling window manager for Windows.
#![no_std]
#![no_main]
#![allow(static_mut_refs, non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod arc; mod bar; mod beam; mod boot; mod clips; mod cmd; mod copy; mod desk; mod desks; mod diff; mod edit; mod ext; mod extras; mod settings; mod winset; mod emoji; mod fs; mod gauge; mod glass; mod goto; mod guest; mod help; mod helper; mod home; mod icons; mod ini; mod jobs; mod jump; mod keep; mod links; mod media; mod more; mod ocr; mod panel; mod pip; mod play; mod protect; mod qr; mod rec; mod rt; mod seek; mod setup; mod shape; mod sheet; mod shell; mod shellreg; mod shot; mod snap; mod space; mod start; mod stick;
mod extra; mod switch; mod table; mod tasks; mod theme; mod tip; mod tools; mod ui; mod update; mod view; mod vitals; mod wm; mod zip;
use rt::*;
use windows_sys::Win32::System::Threading::ExitProcess;

#[no_mangle] pub unsafe extern "system" fn start() -> ! {
    run(); ExitProcess(0)
}
/// Left edge, top and width of the part of the bar a panel belongs to.
fn place(a: &[W], i: usize) -> (i32, i32, i32) { let n = |i: usize, d: i32| a.get(i).map_or(d, |v| num(v) as i32); (n(i, 0), n(i + 1, 600), n(i + 2, 0)) }
#[inline(never)] unsafe fn run() {
    let args = args();
    if setup::is_setup() { setup::install(&args); return; }
    match args.first() {
        Some(a) if is(a, "--helper") && args.len() > 1 => helper::entry(num(&args[1]) as usize),
        Some(a) if is(a, "--wm") => wm::run(),
        Some(a) if is(a, "--wm-stop") => wm::stop(),
        Some(a) if is(a, "--bar") => bar::run(false),
        Some(a) if is(a, "--shell") => shell::enter(),
        Some(a) if is(a, "--shell-run") => bar::run(true),
        Some(a) if is(a, "--guard") && args.len() > 1 => shell::guard(num(&args[1]) as u32),
        Some(a) if is(a, "--guest") && args.len() > 1 => guest::run(&args[1]),
        Some(a) if is(a, "--desktop") => desk::run(),
        Some(a) if is(a, "--icons") && args.len() > 1 => icons::serve(num(&args[1]) as usize),
        Some(a) if is(a, "--index") => start::index(),
        Some(a) if is(a, "--start") => { let (x, y, w) = place(&args, 1); start::run(x, y, w) }
        Some(a) if is(a, "--panel") && args.len() > 3 => { let (x, y, w) = place(&args, 2); if is(&args[1], "quick") { panel::run(x, y, w) } else { home::run(x, y, w) } }
        Some(a) if is(a, "--clips") => { let (x, y, w) = place(&args, 1); clips::run(x, y, w) }
        Some(a) if is(a, "--clip") => clips::save(),
        Some(a) if is(a, "--glass") => glass::make(),
        Some(a) if is(a, "--song") => media::watch(args.get(1).map_or(0, |n| num(n) as usize)),
        Some(a) if is(a, "--levels") => tools::tell(),
        Some(a) if is(a, "--jumps") && args.len() > 2 => jump::serve(num(&args[1]) as usize, &args[2]),
        Some(a) if is(a, "--activate") && args.len() > 1 => jump::activate(&args[1], args.get(2).map_or(&[][..], |v| v)),
        Some(a) if is(a, "--power") && args.len() > 1 => start::power_do(num(&args[1]) as u32),
        Some(a) if is(a, "--loud") && args.len() > 2 => panel::loud(&args[1], num(&args[2]) as i32 - 100),
        Some(a) if is(a, "--shot") => shot::run(0, args.get(1).map_or(0, |n| num(n) as u32)),
        Some(a) if is(a, "--colour") => shot::run(1, 0),
        Some(a) if is(a, "--edit") => edit::run(args.get(1).map_or(&[][..], |v| v)),
        Some(a) if is(a, "--settings") => settings::run(args.get(1).map_or(&[][..], |v| v)),
        Some(a) if is(a, "--words") => shot::run(2, 0),
        #[cfg(feature = "hidden-desktop-tests")] Some(a) if is(a, "--zipedit") => { let a = &args[1..]; use zip::{edit, Edit}; let e = match &*String::from_utf16_lossy(&a[2]) { "add" => Edit::Add(&a[3..]), "delete" => Edit::Delete(&a[3..]), "rename" => Edit::Rename(&a[3], &a[4]), _ => Edit::Folder(&a[3]) }; let r = edit(&a[0], &a[1], e, &mut |_| env("FEATHER_NO").is_empty()); ExitProcess(match r { Ok(true) => 0, Ok(false) => 2, Err(e) => { fs::write(&join(&env("APPDATA"), &u("ziperr.txt")), e.as_bytes()); 3 } }); }
        Some(a) if is(a, "--ruler") => shot::run(3, 0),
        Some(a) if is(a, "--stick") => stick::run(args.get(1).is_some_and(|a| is(a, "all"))),
        Some(a) if is(a, "--layout") && args.len() > 1 => extras::layout(is(&args[1], "keep")),
        Some(a) if is(a, "--end") && args.len() > 1 => tasks::stop(&args[1..]),
        Some(a) if is(a, "--ports") => tasks::ports(&args[1..]),
        Some(a) if is(a, "--notes") => ui::notes(),
        Some(a) if is(a, "--play") && args.len() > 1 => play::run(&args[1..]),
        Some(a) if is(a, "--table") && args.len() > 1 => table::run(&args[1]),
        Some(a) if is(a, "--diff") && args.len() > 2 => diff::run(&args[1], &args[2]),
        Some(a) if is(a, "--pip") && args.len() > 1 => pip::run(num(&args[1]) as usize as _),
        Some(a) if is(a, "--gif") => shot::run(4, 0),
        Some(a) if is(a, "--qr") => qr::run(args.get(1).map_or(&[][..], |v| v)),
        Some(a) if is(a, "--stopwatch") => bar::stopwatch(),
        Some(a) if is(a, "--tasks") => tasks::run(),
        Some(a) if is(a, "--vitals") => { let (x, y, w) = place(&args, 1); vitals::run(x, y, w) }
        Some(a) if is(a, "--board") => vitals::board(),
        Some(a) if is(a, "--update-windows") && args.len() > 1 => windows_sys::Win32::System::Threading::ExitProcess(update::install(&args[1]) as u32),
        Some(a) if is(a, "--watts") => gauge::watts(),
        Some(a) if is(a, "--heat") => gauge::serve(),
        Some(a) if is(a, "--boot") => boot::run(),
        Some(a) if is(a, "--boot-set") && args.len() > 3 => ExitProcess(!boot::set(&args[1..]) as u32),
        Some(a) if is(a, "--emoji") => { let (x, y, w) = place(&args, 1); emoji::run(x, y, w) }
        Some(a) if is(a, "--screens") => { let (x, y, w) = place(&args, 1); beam::run(x, y, w) }
        Some(a) if is(a, "--space") => space::run(args.get(1).cloned()),
        Some(a) if is(a, "--list") && args.len() > 2 => arc::serve(num(&args[1]) as usize, &args[2], args.get(3).map(|d| &d[..])),
        Some(a) if is(a, "--linux") => ext::serve(),
        Some(a) if is(a, "--go") && args.len() > 1 => { let (x, y, w) = place(&args, 2); goto::run(num(&args[1]) as usize, x, y, w, args.get(5).map_or(0, |n| num(n) as usize)) }
        Some(a) if is(a, "--snap") => snap::run(&args[1..]),
        Some(a) if is(a, "--seek") => seek::run(args.get(1).cloned()),
        Some(a) if is(a, "--same") => seek::same(args.get(1).cloned()),
        Some(a) if is(a, "--view") && args.len() > 1 => view::run(&args[1]),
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
