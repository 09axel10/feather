//! What the PC is doing: processor, graphics card, memory, network, drives and the busiest programs. Taken over from Vitals By Bori3Design.
//! The taskbar uses only `Gpu`, which asks the graphics part of Windows itself and loads nothing; the rest is for panels that are open.
use crate::{ini, rt::*, tasks};
use windows_sys::{Wdk::Graphics::Direct3D::*, Win32::{Foundation::*, Storage::FileSystem::*, System::{LibraryLoader::*, Registry::*, SystemInformation::*}}};

pub const PAST: usize = 60;
fn push(v: &mut Vec<u8>, x: u32) { if v.len() >= PAST { v.remove(0); } v.push(x.min(100) as u8); }
unsafe fn ask<T>(a: u32, kind: KMTQUERYADAPTERINFOTYPE, d: &mut T) -> bool { let mut q = D3DKMT_QUERYADAPTERINFO { hAdapter: a, Type: kind, pPrivateDriverData: d as *mut T as _, PrivateDriverDataSize: size_of::<T>() as u32 }; D3DKMTQueryAdapterInfo(&mut q) >= 0 }
unsafe fn stat(luid: LUID, kind: D3DKMT_QUERYSTATISTICS_TYPE, id: u32) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> { let mut q: D3DKMT_QUERYSTATISTICS = zeroed(); q.Type = kind; q.AdapterLuid = luid; q.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: id }; if D3DKMTQueryStatistics(&raw mut q) >= 0 { Some(q.QueryResult) } else { None } }

/// The graphics card with the most memory of its own. Temperatures and watts are in tenths; 0 is unknown.
#[derive(Default)]
pub struct Gpu { a: u32, luid: (u32, i32), nodes: u32, parts: u32, busy: Vec<i64>, when: i64, fresh: bool, pub name: W, pub total: u64, pub shared: bool, pub used: u64, pub load: u32, pub temp: i32, pub watts: u32, pub power: u32, pub mhz: u32, pub fan: Option<u32> }
fn ticks() -> i64 { let mut f = unsafe { zeroed() }; unsafe { GetSystemTimePreciseAsFileTime(&mut f); } (f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64 }
impl Gpu {
    pub unsafe fn open() -> Option<Gpu> {
        let mut l: [D3DKMT_ADAPTERINFO; 16] = zeroed(); let mut e = D3DKMT_ENUMADAPTERS2 { NumAdapters: 16, pAdapters: l.as_mut_ptr() }; if D3DKMTEnumAdapters2(&mut e) < 0 { return None; }
        let mut best: Option<(D3DKMT_ADAPTERINFO, D3DKMT_SEGMENTSIZEINFO)> = None;
        for &a in &l[..(e.NumAdapters as usize).min(16)] {
            // 1: it can draw; 4: it is only software.
            let mut kind = 0u32; let mut size: D3DKMT_SEGMENTSIZEINFO = zeroed(); let real = ask(a.hAdapter, KMTQAITYPE_ADAPTERTYPE, &mut kind) && kind & 5 == 1 && ask(a.hAdapter, KMTQAITYPE_GETSEGMENTSIZE, &mut size); let drop = if real && best.as_ref().is_none_or(|b| size.DedicatedVideoMemorySize > b.1.DedicatedVideoMemorySize) { best.replace((a, size)).map(|b| b.0) } else { Some(a) };
            if let Some(d) = drop { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: d.hAdapter }); }
        }
        let (a, size) = best?; let i = stat(a.AdapterLuid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0)?.AdapterInformation; let mut r: Box<D3DKMT_ADAPTERREGISTRYINFO> = Box::new(zeroed()); ask(a.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut *r);
        // Graphics inside the processor have little of their own and borrow the rest.
        let shared = size.DedicatedVideoMemorySize <= 1 << 30; let name = cut(&r.AdapterString); let brand = u("NVIDIA "); let name = if name.starts_with(&brand) { &name[brand.len()..] } else { name };
        let mut g = Gpu::default(); g.a = a.hAdapter; g.luid = (a.AdapterLuid.LowPart, a.AdapterLuid.HighPart); g.nodes = i.NodeCount.min(64); g.parts = i.NbSegments.min(32); g.name = name.to_vec(); g.total = size.DedicatedVideoMemorySize + if shared { size.SharedSystemMemorySize } else { 0 }; g.shared = shared; let mut c: D3DKMT_ADAPTER_PERFDATACAPS = zeroed(); if ask(g.a, KMTQAITYPE_ADAPTERPERFDATA_CAPS, &mut c) && c.MaxFanRPM > 0 { g.fan = Some(0); } g.look(0); Some(g)
    }
    /// Temperature and power, which the driver knows, and the load since the last look. Asking for the load wakes a resting card, which costs more
    /// than all the rest of the taskbar, so a card that rests is asked only every `rest` milliseconds.
    pub unsafe fn look(&mut self, rest: u64) {
        let mut p: D3DKMT_ADAPTER_PERFDATA = zeroed(); if ask(self.a, KMTQAITYPE_ADAPTERPERFDATA, &mut p) { self.temp = p.Temperature.min(2000) as i32; self.power = p.Power.min(2000); if p.FanRPM > 0 || self.fan.is_some() { self.fan = Some(p.FanRPM); } }
        let now = ticks(); let wait = if self.load >= 5 { 0 } else if self.power >= 100 || self.power == 0 { rest.min(10_000) } else { rest }; if self.when != 0 && now - self.when < wait as i64 * 10_000 { self.fresh = false; return; } self.fresh = true;
        let luid = LUID { LowPart: self.luid.0, HighPart: self.luid.1 }; let busy: Vec<i64> = (0..self.nodes).map(|n| stat(luid, D3DKMT_QUERYSTATISTICS_NODE, n).map_or(0, |r| r.NodeInformation.GlobalInformation.RunningTime)).collect();
        // The busiest of its engines counts: drawing, video, copying.
        if self.when != 0 && now > self.when { let most = busy.iter().zip(&self.busy).map(|(a, b)| a - b).max().unwrap_or(0).max(0); self.load = (most * 100 / (now - self.when)).clamp(0, 100) as u32; } self.busy = busy; self.when = now;
    }
    unsafe fn more(&mut self) {
        let luid = LUID { LowPart: self.luid.0, HighPart: self.luid.1 }; self.used = (0..self.parts).filter_map(|s| stat(luid, D3DKMT_QUERYSTATISTICS_SEGMENT, s)).map(|r| r.SegmentInformation).filter(|s| self.shared || s.Aperture == 0).map(|s| s.BytesResident).sum();
        let mut n: D3DKMT_NODE_PERFDATA = zeroed(); if self.fresh && ask(self.a, KMTQAITYPE_NODEPERFDATA, &mut n) { self.mhz = (n.Frequency / 1_000_000) as u32; }
    }
}
impl Drop for Gpu { fn drop(&mut self) { unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.a }); } } }

/// The watts at which a graphics card is at 100%, in tenths. Its own library says it, and keeps 20 MB for that even after it is let go of, so a
/// process of its own, `--watts`, asks it once.
fn limit(name: &[u16]) -> Option<u32> { let v = ini::load("gpu.ini"); let g = |k: &str| v.iter().find(|x| x.0 == k).map(|x| x.1.clone()); if g("name")?[..] == *name { Some(num(&g("watts")?) as u32) } else { None } }
pub unsafe fn watts() { if let Some(g) = Gpu::open() { let w = nvidia(&g.name); ini::save("gpu.ini", &[("name", g.name.clone()), ("watts", u(&format!("{}", w)))]); } }
/// In tenths of a watt; Windows gives only the share of it.
unsafe fn nvidia(name: &[u16]) -> u32 {
    let lib = LoadLibraryExW(uz("nvml.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if lib.is_null() { return 0; } let g = |n: &core::ffi::CStr| GetProcAddress(lib, n.as_ptr() as _); let mut found = 0;
    if let (Some(init), Some(get), Some(called), Some(most), Some(end)) = (g(c"nvmlInit_v2"), g(c"nvmlDeviceGetHandleByIndex_v2"), g(c"nvmlDeviceGetName"), g(c"nvmlDeviceGetPowerManagementDefaultLimit"), g(c"nvmlShutdown")) {
        let get: unsafe extern "system" fn(u32, *mut P) -> i32 = core::mem::transmute(get); let called: unsafe extern "system" fn(P, *mut u8, u32) -> i32 = core::mem::transmute(called); let most: unsafe extern "system" fn(P, *mut u32) -> i32 = core::mem::transmute(most); let (init, end): (unsafe extern "system" fn() -> i32, unsafe extern "system" fn() -> i32) = (core::mem::transmute(init), core::mem::transmute(end));
        if init() == 0 { for i in 0..8 { let (mut d, mut b, mut v) = (null_mut(), [0u8; 96], 0); if get(i, &mut d) != 0 { break; } if called(d, b.as_mut_ptr(), 96) == 0 && { let n: W = b.iter().take_while(|&&c| c != 0).map(|&c| c as u16).collect(); n.windows(name.len().max(1)).any(|w| w == name) } && most(d, &mut v) == 0 { found = v / 100; break; } } end(); }
    } FreeLibrary(lib); found
}

/// Windows' counters: clock of the processor, and what the drives read and write.
struct Pdh { q: isize, c: [isize; 4], take: unsafe extern "system" fn(isize) -> u32, get: unsafe extern "system" fn(isize, u32, *mut u32, *mut (u32, f64)) -> u32 }
impl Pdh {
    unsafe fn open() -> Option<Pdh> {
        let m = LoadLibraryExW(uz("pdh.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); let g = |n: &core::ffi::CStr| GetProcAddress(m, n.as_ptr() as _); let open: unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32 = core::mem::transmute(g(c"PdhOpenQueryW")?); let add: unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32 = core::mem::transmute(g(c"PdhAddEnglishCounterW")?);
        let mut q = 0; if open(null(), 0, &mut q) != 0 { return None; } let mut c = [0; 4]; for (c, n) in c.iter_mut().zip(["\\Processor Information(_Total)\\% Processor Performance", "\\Processor Information(0,0)\\Processor Frequency", "\\PhysicalDisk(_Total)\\Disk Read Bytes/sec", "\\PhysicalDisk(_Total)\\Disk Write Bytes/sec"]) { add(q, uz(n).as_ptr(), 0, c); }
        let p = Pdh { q, c, take: core::mem::transmute(g(c"PdhCollectQueryData")?), get: core::mem::transmute(g(c"PdhGetFormattedCounterValue")?) }; (p.take)(q); Some(p)
    }
    unsafe fn value(&self, i: usize) -> f64 { let mut v = (0u32, 0f64); if self.c[i] != 0 && (self.get)(self.c[i], 0x8200, null_mut(), &mut v) == 0 && v.0 <= 1 { v.1 } else { 0.0 } }
}

/// What `--heat` told last: temperature and watts of the processor in tenths, the highest temperature, and when.
static mut HEAT: (i32, u32, i32, u64) = (0, 0, 0, 0);
/// `--heat` sends this to the taskbar and the panels.
pub const WM_HEAT: u32 = WM_APP + 70;
const WM_APP: u32 = 0x8000;
pub fn heard(w: usize, l: isize) { unsafe { let t = (w as i32).clamp(0, 2000); HEAT = (t, (l as u32).min(20_000), if fresh() { HEAT.2.max(t) } else { t }, GetTickCount64()); } }
fn fresh() -> bool { unsafe { HEAT.3 != 0 && GetTickCount64() - HEAT.3 < 9000 } }
/// Temperature, watts and highest temperature, if `--heat` is running.
pub fn heat() -> Option<(i32, u32, i32)> { unsafe { if fresh() && HEAT.0 > 0 { Some((HEAT.0, HEAT.1, HEAT.2)) } else { None } } }

pub struct Drive { pub letter: u8, pub free: u64, pub total: u64 }
pub struct App { pub name: W, pub cpu: u32, pub mem: u64 }
pub struct Gauges {
    pub chip: W, pub cpu: u32, pub past: Vec<u8>, pub cores: Vec<u8>, times: Vec<(i64, i64)>, pub mhz: u32, pub gpu: Option<Gpu>, pub drawn: Vec<u8>, pub peak: i32, limit: u32, pdh: Option<Pdh>, turn: u32,
    pub mem: (u64, u64), pub net: W, pub down: u64, pub up: u64, flow: Vec<u32>, seen: (u32, u64, u64, i64), pub read: u64, pub write: u64, pub drives: Vec<Drive>, pub apps: Vec<App>, old: Vec<(u32, u64)>, when: i64, ip: HMODULE, pub on: u64,
}
impl Gauges {
    pub unsafe fn new() -> Gauges {
        let mut b = [0u16; 128]; let mut n = 254; RegGetValueW(HKEY_LOCAL_MACHINE, uz("Hardware\\Description\\System\\CentralProcessor\\0").as_ptr(), uz("ProcessorNameString").as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n); let chip = String::from_utf16_lossy(cut(&b)); let chip = chip.split(" w/").next().unwrap_or("").split(" @").next().unwrap_or("").replace("(R)", "").replace("(TM)", "").replace(" CPU", ""); let gpu = Gpu::open();
        let mut g = Gauges { chip: u(chip.trim()), cpu: 0, past: vec![], cores: vec![], times: vec![], mhz: 0, limit: gpu.as_ref().map_or(0, |g| if g.shared { 0 } else { limit(&g.name).unwrap_or_else(|| { crate::shell::me("--watts"); 0 }) }), gpu, drawn: vec![], peak: 0, pdh: Pdh::open(), turn: 0, mem: (0, 0), net: vec![], down: 0, up: 0, flow: vec![], seen: (0, 0, 0, 0), read: 0, write: 0, drives: vec![], apps: vec![], old: vec![], when: 0, ip: LoadLibraryExW(uz("iphlpapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), on: 0 }; g.take(true, 0); g
    }
    /// Once a second. `all`: also the programs, which take the longest. `rest`: see `Gpu::look`.
    pub unsafe fn take(&mut self, all: bool, rest: u64) {
        self.processor(); let first = self.turn == 0; if !first { let c = self.cpu; push(&mut self.past, c); }
        if let Some(p) = &self.pdh { (p.take)(p.q); self.mhz = (p.value(0) * p.value(1) / 100.0) as u32; self.read = p.value(2) as u64; self.write = p.value(3) as u64; }
        if let Some(g) = &mut self.gpu { if !first { g.look(rest); } g.more(); if self.limit == 0 && self.turn % 4 == 1 && !g.shared { self.limit = limit(&g.name).unwrap_or(0); } g.watts = (g.power * self.limit + 500) / 1000; self.peak = self.peak.max(g.temp); let l = g.load; if !first { push(&mut self.drawn, l); } }
        let mut m: MEMORYSTATUSEX = zeroed(); m.dwLength = size_of::<MEMORYSTATUSEX>() as u32; GlobalMemoryStatusEx(&mut m); self.mem = (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys); self.on = GetTickCount64() / 60_000; self.network();
        if self.turn % 30 == 0 { self.drives = (0..26u8).filter(|i| GetLogicalDrives() >> i & 1 == 1).filter_map(|i| { let r = [65 + i as u16, 58, 92, 0]; let (mut f, mut t) = (0, 0); if GetDriveTypeW(r.as_ptr()) == 3 && GetDiskFreeSpaceExW(r.as_ptr(), null_mut(), &mut t, &mut f) != 0 && t > 0 { Some(Drive { letter: 65 + i, free: f, total: t }) } else { None } }).collect(); }
        if all && self.turn % 2 == 0 { self.programs(); } self.turn += 1;
    }
    unsafe fn processor(&mut self) {
        let Some(f) = GetProcAddress(GetModuleHandleW(uz("ntdll.dll").as_ptr()), c"NtQuerySystemInformation".as_ptr() as _) else { return }; let f: unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32 = core::mem::transmute(f);
        // Idle, kernel (with idle in it) and user time of each thread of the processor.
        let mut b = vec![0i64; 6 * 256]; let mut n = 0; if f(8, b.as_mut_ptr() as _, b.len() as u32 * 8, &mut n) < 0 { return; } let now: Vec<(i64, i64)> = b[..n as usize / 8].chunks_exact(6).map(|c| (c[0], c[1] + c[2])).collect(); let part = |idle: i64, all: i64| (100 - idle * 100 / all.max(1)).clamp(0, 100) as u32;
        if now.len() == self.times.len() { let d: Vec<(i64, i64)> = now.iter().zip(&self.times).map(|(a, b)| (a.0 - b.0, a.1 - b.1)).collect(); self.cores = d.iter().map(|d| part(d.0, d.1) as u8).collect(); self.cpu = part(d.iter().map(|d| d.0).sum(), d.iter().map(|d| d.1).sum()); } else { self.cores = vec![0; now.len()]; } self.times = now;
    }
    /// The adapter that leads to the internet. Only looks it up, nothing is sent.
    unsafe fn network(&mut self) {
        use windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2; let (Some(best), Some(get)) = (GetProcAddress(self.ip, c"GetBestInterface".as_ptr() as _), GetProcAddress(self.ip, c"GetIfEntry2".as_ptr() as _)) else { return }; let best: unsafe extern "system" fn(u32, *mut u32) -> u32 = core::mem::transmute(best); let get: unsafe extern "system" fn(*mut MIB_IF_ROW2) -> u32 = core::mem::transmute(get);
        let mut i = 0; let mut r: MIB_IF_ROW2 = zeroed(); let ok = best(0x0101_0101, &mut i) == 0 && { r.InterfaceIndex = i; get(&mut r) == 0 }; let now = ticks(); (self.down, self.up) = (0, 0); if ok { self.net = cut(&r.Alias).to_vec(); let (j, a, b, t) = self.seen; if i == j && now > t + 500_000 { let per = |x: u64, y: u64| (x.saturating_sub(y) as u128 * 10_000_000 / (now - t) as u128) as u64; self.down = per(r.InOctets, a); self.up = per(r.OutOctets, b); } self.seen = (i, r.InOctets, r.OutOctets, now); } else { self.net.clear(); self.seen.0 = 0; }
        if self.turn > 0 { if self.flow.len() >= PAST { self.flow.remove(0); } self.flow.push(self.down.min(u32::MAX as u64) as u32); }
    }
    /// What was received, as parts of the most in this minute, but of at least 1 Mbit a second.
    pub fn stream(&self) -> Vec<u8> { let m = self.flow.iter().copied().max().unwrap_or(0).max(125_000) as u64; self.flow.iter().map(|&v| (v as u64 * 100 / m) as u8).collect() }
    unsafe fn programs(&mut self) {
        let v = tasks::list(); let now = ticks(); let span = ((now - self.when) * self.cores.len().max(1) as i64).max(1) as u64; let first = self.when == 0; let mut g: Vec<App> = vec![];
        for p in &v { let c = match self.old.binary_search_by_key(&p.pid, |o| o.0) { Ok(i) if !first => p.time.saturating_sub(self.old[i].1), _ => 0 }; let c = (c * 1000 / span) as u32; match g.iter_mut().find(|a| a.name == p.name) { Some(a) => { a.cpu += c; a.mem += p.mem; } None => g.push(App { name: p.name.clone(), cpu: c, mem: p.mem }) } }
        self.old = v.iter().map(|p| (p.pid, p.time)).collect(); self.old.sort_unstable(); self.when = now; g.sort_by(|a, b| b.cpu.cmp(&a.cpu).then(b.mem.cmp(&a.mem))); g.truncate(12); for a in &mut g { if is(ext(&a.name), "exe") { a.name.truncate(a.name.len() - 4); } } self.apps = g;
    }
}
impl Drop for Gauges { fn drop(&mut self) { unsafe { FreeLibrary(self.ip); } } }

// ------------------------------------------------------------------------------------------------ the temperature of the processor
const DRIVER: &str = "C:\\Program Files\\PawnIO\\PawnIOLib.dll";
/// 1: AMD, 2: Intel.
fn maker() -> u8 { let r = core::arch::x86_64::__cpuid(0); match (r.ebx, r.edx, r.ecx) { (0x6874_7541, 0x6974_6e65, 0x444d_4163) => 1, (0x756e_6547, 0x4965_6e69, 0x6c65_746e) => 2, _ => 0 } }
/// Whether the PawnIO driver is there, through which the processor's own sensor can be read.
pub fn can_heat() -> bool { maker() != 0 && unsafe { GetFileAttributesW(uz(DRIVER).as_ptr()) != INVALID_FILE_ATTRIBUTES } }
pub fn intel(limit: u64, state: u64) -> Option<i32> { let l = (limit >> 16 & 255) as i32; if l > 0 && state != 0 { Some((l - (state >> 16 & 127) as i32) * 10) } else { None } }
/// Bit 19, or bits 16 and 17 together, choose the scale that begins at 49 below zero.
pub fn amd(v: u32) -> i32 { ((v >> 21) * 10 / 8) as i32 - if v & 1 << 19 != 0 || v & 0x30000 == 0x30000 { 490 } else { 0 } }
/// Asks Windows to start `--heat` as administrator: the driver answers to nobody else. The question on the screen is the user's to answer.
pub unsafe fn start_heat() { if cfg!(feature = "hidden-desktop-tests") { crate::settings::done("heat"); return; } windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), uz("runas").as_ptr(), z(&exe()).as_ptr(), uz("--heat").as_ptr(), null(), 0); }
/// `--heat`: reads the temperature every two seconds for as long as Feather has a taskbar or a panel that shows it, and does nothing else. It takes no orders.
pub unsafe fn serve() {
    use windows_sys::Win32::{System::Threading::*, UI::WindowsAndMessaging::{FindWindowW, PostMessageW}}; let m = CreateMutexW(null(), 0, uz("FeatherHeat").as_ptr()); if m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS { return; }
    let who = maker(); let (module, unit, energy): (&[u8], u64, u64) = match who { 1 => (include_bytes!("../res/pawnio/AMDFamily17.bin"), 0xC001_0299, 0xC001_029B), 2 => (include_bytes!("../res/pawnio/IntelMSR.bin"), 0x606, 0x611), _ => return };
    let lib = LoadLibraryExW(uz(DRIVER).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32); let g = |n: &core::ffi::CStr| GetProcAddress(lib, n.as_ptr() as _); let (Some(open), Some(load), Some(run)) = (g(c"pawnio_open"), g(c"pawnio_load"), g(c"pawnio_execute")) else { return };
    let open: unsafe extern "system" fn(*mut HANDLE) -> i32 = core::mem::transmute(open); let load: unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32 = core::mem::transmute(load); let run: unsafe extern "system" fn(HANDLE, *const u8, *const u64, usize, *mut u64, usize, *mut usize) -> i32 = core::mem::transmute(run);
    let mut h = null_mut(); if open(&mut h) < 0 || load(h, module.as_ptr(), module.len()) < 0 { return; } let read = |f: &core::ffi::CStr, r: u64| { let (mut o, mut n) = (0u64, 0usize); if run(h, f.as_ptr() as _, &r, 1, &mut o, 1, &mut n) >= 0 && n == 1 { Some(o) } else { None } };
    // Programs that read the same place take turns with this lock, by custom.
    let turn = CreateMutexW(null(), 0, uz("Global\\Access_PCI").as_ptr()); let shift = read(c"ioctl_read_msr", unit).map(|v| v >> 8 & 31); let mut old: Option<(u32, i64)> = None; let mut temp = 0;
    loop {
        let to: Vec<HWND> = ["FeatherBar", "FeatherVitals", "FeatherBoard"].iter().map(|c| FindWindowW(uz(c).as_ptr(), null())).filter(|h| !h.is_null()).collect(); if to.is_empty() { return; }
        let t = if who == 2 { read(c"ioctl_read_msr", 0x1A2).zip(read(c"ioctl_read_msr", 0x1B1)).and_then(|(a, b)| intel(a, b)) } else { let w = if turn.is_null() { WAIT_OBJECT_0 } else { WaitForSingleObject(turn, 20) }; if w == WAIT_OBJECT_0 || w == WAIT_ABANDONED { let v = read(c"ioctl_read_smn", 0x0005_9800); if !turn.is_null() { ReleaseMutex(turn); } v.map(|v| amd(v as u32)) } else { None } }; if let Some(t) = t { temp = t; }
        let now = ticks(); let mut watts = 0; if let (Some(s), Some(e)) = (shift, read(c"ioctl_read_msr", energy)) { let e = e as u32; if let Some((o, t)) = old { watts = ((e.wrapping_sub(o) as u128 * 100_000_000 >> s) / (now - t).max(1) as u128) as u32; } old = Some((e, now)); }
        for h in to { PostMessageW(h, WM_HEAT, temp.max(0) as usize, watts as isize); } Sleep(2000);
    }
}
