//! Task manager: programs with their processor and memory use, one row per program. Asks Windows for everything in a single call every
//! second and a half, and only while it is open.
use crate::{glass::{pal, rc}, rt::*, sheet::{self, Field, Ui, View, BODY, BOLD, SMALL}};
use windows_sys::Win32::{Foundation::*, System::{LibraryLoader::*, SystemInformation::*, Threading::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

struct Proc { pid: u32, name: W, time: u64, mem: u64, cpu: u32 }
/// `cpu` is in tenths of a percent of the whole processor.
struct Group { name: W, pids: Vec<u32>, cpu: u32, mem: u64 }
struct Tasks { old: Vec<(u32, u64)>, when: u64, all: Vec<Group>, show: Vec<usize>, f: Field, by: u8, up: bool, sel: W, sure: bool, pos: f32, to: f32, cpu: Vec<u8>, mem: Vec<u8>, used: (u64, u64), count: usize, note: W, cores: u64 }
/// Ending one of these stops Windows itself.
const VITAL: [&str; 12] = ["system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "dwm.exe", "memory compression", "secure system"];
unsafe fn list() -> Vec<Proc> {
    let Some(f) = GetProcAddress(GetModuleHandleW(uz("ntdll.dll").as_ptr()), b"NtQuerySystemInformation\0".as_ptr()) else { return vec![] }; let f: unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32 = core::mem::transmute(f);
    let mut b = vec![0u64; 64 << 10]; let mut n = 0; while f(5, b.as_mut_ptr() as _, b.len() as u32 * 8, &mut n) < 0 { if b.len() > 8 << 20 { return vec![]; } let l = b.len() * 2; b.resize(l, 0); }
    let mut p = b.as_ptr() as *const u8; let mut v = vec![]; loop { let g = |o: usize| *(p.add(o) as *const u64); let pid = g(80) as u32; let (len, t) = ((g(56) & 0xffff) as usize / 2, g(64) as *const u16); let name = if t.is_null() { u("System") } else { core::slice::from_raw_parts(t, len).to_vec() }; if pid != 0 { v.push(Proc { pid, name, time: g(40) + g(48), mem: g(8), cpu: 0 }); } let next = *(p as *const u32); if next == 0 { break; } p = p.add(next as usize); } v
}
/// How many of Feather's processes there are, and how much memory only they use.
pub unsafe fn own() -> (usize, u64) { list().iter().filter(|p| is(&p.name, "feather.exe")).fold((0, 0), |s, p| (s.0 + 1, s.1 + p.mem)) }
impl Tasks {
    unsafe fn load(&mut self) {
        let mut v = list(); let now = GetTickCount64(); let span = (now - self.when).max(1) * 10_000 * self.cores; for p in &mut v { if let Ok(i) = self.old.binary_search_by_key(&p.pid, |o| o.0) { p.cpu = (p.time.saturating_sub(self.old[i].1) * 1000 / span) as u32; } } self.old = v.iter().map(|p| (p.pid, p.time)).collect(); self.old.sort(); self.when = now; self.count = v.len();
        let mut g: Vec<Group> = vec![]; for p in v { match g.iter_mut().find(|g| g.name == p.name) { Some(g) => { g.pids.push(p.pid); g.cpu += p.cpu; g.mem += p.mem; } None => g.push(Group { name: p.name, pids: vec![p.pid], cpu: p.cpu, mem: p.mem }) } }
        let total: u32 = g.iter().map(|g| g.cpu).sum(); let mut m: MEMORYSTATUSEX = zeroed(); m.dwLength = size_of::<MEMORYSTATUSEX>() as u32; GlobalMemoryStatusEx(&mut m); self.used = (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys); for (h, x) in [(&mut self.cpu, (total / 10).min(100)), (&mut self.mem, m.dwMemoryLoad)] { if h.len() > 40 { h.remove(0); } h.push(x as u8); } self.all = g; self.sort();
    }
    fn sort(&mut self) {
        let (b, up) = (self.by, self.up); self.all.sort_by(|x, y| { let o = match b { 0 => crate::fs::natcmp(&x.name, &y.name), 1 => y.cpu.cmp(&x.cpu).then(y.mem.cmp(&x.mem)), _ => y.mem.cmp(&x.mem) }; if up { o.reverse() } else { o } });
        let q = low(&self.f.text); self.show = (0..self.all.len()).filter(|&i| q.is_empty() || low(&self.all[i].name).windows(q.len()).any(|w| w == q)).collect(); self.to = self.to.min((self.show.len() as i32 * 38 - 330).max(0) as f32); sheet::moving();
    }
    unsafe fn end(&mut self) {
        let Some(g) = self.all.iter().find(|g| g.name == self.sel) else { return }; if VITAL.iter().any(|v| is(&g.name, v)) { self.note = u("Windows needs this one, so Feather won't end it"); self.sure = false; return; } if !self.sure { self.sure = true; return; } self.sure = false; let (mut ok, n) = (0, g.pids.len());
        for &p in &g.pids { if p == GetCurrentProcessId() { continue; } let h = OpenProcess(PROCESS_TERMINATE, 0, p); if !h.is_null() { ok += (TerminateProcess(h, 1) != 0) as usize; CloseHandle(h); } } self.note = if ok == n { cat(&[&self.sel, &u(" has been ended")]) } else { u(&format!("{} of {} could be ended; the others belong to Windows or an administrator", ok, n)) }; sheet::timer(3, 200);
    }
}
impl View for Tasks {
    fn size(&mut self) -> (i32, i32) { (640, 580) }
    fn draw(&mut self, g: &mut Ui) { unsafe {
        let k = pal(); let p = sheet::rounded; g.text((17, 600), &u("Task Manager"), &g.r(24, 14, 190, 50), k.text); g.field(&self.f, "Search", 0xE721, &g.r(200, 14, 570, 50)); g.button(13, 0xE711, &g.r(586, 14, 622, 50), 1);
        for (i, (name, v, t)) in [("Processor", &self.cpu, format!("{}%", self.cpu.last().copied().unwrap_or(0))), ("Memory", &self.mem, format!("{} of {}", size_text(self.used.0), size_text(self.used.1)))].into_iter().enumerate() { let x = 18 + i as i32 * 306; g.card(&g.r(x, 62, x + 298, 132), 16, 0); g.text(SMALL, &u(name), &g.r(x + 14, 68, x + 150, 90), k.dim); g.text((17, 600), &u(&t), &g.r(x + 14, 90, x + 170, 122), k.text); g.c.spark(&g.r(x + 176, 76, x + 284, 118), v, k.accent, p(2) as f32); }
        for (id, t, l, r) in [(10u32, "Name", 24, 340), (11, "Processor", 350, 480), (12, "Memory", 490, 612)] { let q = g.r(l, 140, r, 170); g.row(&q, 8, id, false); let on = self.by as u32 + 10 == id; let c = if on { k.text } else { k.dim }; let q = rc(q.left + p(8), q.top, q.right - p(8), q.bottom); if id == 10 { g.text(if on { BOLD } else { BODY }, &u(t), &q, c); } else { g.right(if on { BOLD } else { BODY }, &u(t), &q, c); } }
        let v = g.r(16, 174, 624, 508); let off = p(self.pos as i32); g.clip(Some(v));
        for (n, &i) in self.show.iter().enumerate() { let a = &self.all[i]; let mut r = g.r(16, 174 + n as i32 * 38, 618, 174 + n as i32 * 38 + 36); r.top -= off; r.bottom -= off; if r.bottom < v.top || r.top > v.bottom { continue; } let sel = a.name == self.sel; g.row(&r, 10, 1000 + n as u32, sel); if sel { g.c.ring(&r, p(10), p(2) as f32, k.accent, 256); }
            let t = if is(ext(&a.name), "exe") { &a.name[..a.name.len() - 4] } else { &a.name[..] }; let t = if a.pids.len() > 1 { cat(&[t, &u(&format!("  ({})", a.pids.len()))]) } else { t.to_vec() }; g.text(BODY, &t, &rc(r.left + p(16), r.top, r.left + p(330), r.bottom), k.text); g.right(BODY, &u(&format!("{}.{}%", a.cpu / 10, a.cpu % 10)), &rc(r.left + p(330), r.top, r.left + p(456), r.bottom), if a.cpu > 200 { 0xf5b93a } else if a.cpu > 0 { k.text } else { k.dim }); g.right(BODY, &u(&size_text(a.mem)), &rc(r.left + p(470), r.top, r.right - p(14), r.bottom), k.text); }
        g.clip(None); g.thumb(&g.r(16, 174, 628, 508), p(self.show.len() as i32 * 38), off); let t = if self.note.is_empty() { u(&format!("{} processes", self.count)) } else { self.note.clone() }; let l = if self.note.is_empty() { g.pill("Startup apps", &g.r(18, 522, 150, 560), 3, false); 164 } else { 26 }; g.text(SMALL, &t, &g.r(l, 520, 440, 560), k.dim); if !self.sel.is_empty() { g.pill(if self.sure { "Really end it?" } else { "End task" }, &g.r(478, 522, 620, 560), 2, true); }
    } }
    fn click(&mut self, id: u32, _: bool) { unsafe { if id != 2 { self.sure = false; } self.note = vec![]; match id { 1 => sheet::close(), 2 => self.end(), 3 => { crate::shell::me("--boot"); } 10..=12 => { let b = id as u8 - 10; if self.by == b { self.up = !self.up; } else { self.by = b; self.up = false; } self.sort(); } 1000.. => self.sel = self.show.get(id as usize - 1000).map_or(vec![], |&i| self.all[i].name.clone()), _ => {} } } }
    fn key(&mut self, k: u16) -> bool { unsafe { match k { VK_DOWN | VK_UP => { let n = self.show.len() as i32; if n > 0 { let i = self.show.iter().position(|&i| self.all[i].name == self.sel).map_or(0, |i| (i as i32 + if k == VK_DOWN { 1 } else { -1 }).clamp(0, n - 1)); self.sel = self.all[self.show[i as usize]].name.clone(); let y = (i * 38) as f32; self.to = self.to.clamp(y - 296.0, y).max(0.0); sheet::moving(); } self.sure = false; } VK_DELETE if self.f.at >= self.f.text.len() && !self.sel.is_empty() => self.end(), k => return self.f.key(k) } true } }
    fn ch(&mut self, c: u16) { if self.f.ch(c) { self.sort(); } }
    fn wheel(&mut self, _: u32, d: i32) { self.to = (self.to as i32 - d * 95).clamp(0, (self.show.len() as i32 * 38 - 330).max(0)) as f32; sheet::moving(); }
    fn tick(&mut self) -> bool { sheet::ease(&mut self.pos, self.to) }
    fn msg(&mut self, m: u32, w: usize, _: isize) { if m == WM_TIMER && w > 1 { unsafe { if w == 3 { KillTimer(sheet::window(), 3); } self.load(); } sheet::again(); } }
}
pub unsafe fn run() {
    sheet::run("FeatherTasks", 0, 0, 0, true, || { let mut i: SYSTEM_INFO = zeroed(); GetSystemInfo(&mut i); let mut t = Tasks { old: vec![], when: 0, all: vec![], show: vec![], f: Field::default(), by: 2, up: false, sel: vec![], sure: false, pos: 0.0, to: 0.0, cpu: vec![], mem: vec![], used: (0, 0), count: 0, note: vec![], cores: i.dwNumberOfProcessors as u64 }; t.load(); t.cpu.clear(); sheet::timer(3, 400); sheet::timer(2, 1500); Box::new(t) });
}
