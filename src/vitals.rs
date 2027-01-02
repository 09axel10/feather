//! Vitals By Bori3Design inside Feather: a panel above the taskbar with everything gauge.rs reads, and the same as a dashboard for a side screen.
use crate::{gauge::{self, Gauges, WM_HEAT}, glass::{self, font, pal, rc, Canvas}, helper::add, ini, rt::*, sheet::{self, Ui, View}, theme};
use windows_sys::Win32::{Foundation::*, Globalization::*, Graphics::{Dwm::*, Gdi::*}, System::{LibraryLoader::GetModuleHandleW, Power::*, Registry::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

#[derive(Clone, Copy, PartialEq)] struct Tone { page: u32, card: u32, ink: u32, dim: u32, grid: u32, main: u32, gpu: u32, warn: u32, hot: u32, strong: u32 }
const DARK: Tone = Tone { page: 0x0b0b0b, card: 0x191919, ink: 0xefefef, dim: 0x9c9c9c, grid: 0x303030, main: 0x338ced, gpu: 0x00a888, warn: 0xfbb315, hot: 0xdc3c3d, strong: 256 };
const LIGHT: Tone = Tone { page: 0xeeeeee, card: 0xfcfcfc, ink: 0x1b1b1b, dim: 0x5c5c5c, grid: 0xd8d8d8, main: 0x005fb8, gpu: 0x005fb8, warn: 0xc77700, hot: 0xc42b1c, strong: 256 };
/// `a` moved towards `b` by `t` of 100.
fn mix(a: u32, b: u32, t: i32) -> u32 { let f = |s: u32| { let (x, y) = ((a >> s & 255) as i32, (b >> s & 255) as i32); ((x + (y - x) * t / 100) as u32) << s }; f(16) | f(8) | f(0) }
/// Brightness as the eye sees it, of 1000. Squaring comes close enough to the real curve here.
fn bright(c: u32) -> u32 { let f = |s: u32| { let v = c >> s & 255; v * v }; (f(16) * 21 + f(8) * 72 + f(0) * 7) / 6503 }
impl Tone {
    /// 0: Vitals dark, 1: as Windows, 2: all in the colour of Windows.
    unsafe fn now(from: u8) -> Tone {
        if from == 0 { return DARK; } let light = !theme::system_dark(); let mut p = [0u8; 32]; let mut n = 32; let has = RegGetValueW(HKEY_CURRENT_USER, uz("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent").as_ptr(), uz("AccentPalette").as_ptr(), RRF_RT_REG_BINARY, null_mut(), p.as_mut_ptr() as _, &mut n) == 0 && n == 32;
        let shade = |i: usize, other: u32| if has { (p[i * 4] as u32) << 16 | (p[i * 4 + 1] as u32) << 8 | p[i * 4 + 2] as u32 } else { other }; let main = shade(if light { 4 } else { 1 }, if light { LIGHT.main } else { DARK.main }); if from == 1 { return Tone { main, gpu: main, ..if light { LIGHT } else { DARK } }; }
        let accent = shade(3, DARK.main); if light { let mut page = mix(accent, 0xffffff, 60); while bright(page) < 400 { page = mix(page, 0xffffff, 5); } return Tone { page, card: mix(accent, 0xffffff, 82), dim: 0x444444, grid: page, main, gpu: main, ..LIGHT }; }
        let mut card = accent; while bright(card) > 100 { card = mix(card, 0, 6); } let main = mix(accent, 0xffffff, 75); Tone { page: mix(card, 0, 35), card, ink: 0xffffff, dim: mix(card, 0xffffff, 78), grid: mix(card, 0xffffff, 22), main, gpu: main, warn: 0xffc83d, hot: 0xff8f85, strong: 256 }
    }
    /// The colours of Feather's panels.
    fn panel() -> Tone { let k = pal(); Tone { page: 0, card: k.ink, ink: k.text, dim: k.dim, grid: mix(k.tint, k.ink, 16), main: k.accent, gpu: k.accent, warn: 0xf5b93a, hot: 0xf2605c, strong: k.card } }
}
/// A canvas with its scale in thousandths.
struct Pen<'a> { c: &'a mut Canvas, z: i32, t: Tone }
const LEFT: u32 = DT_SINGLELINE | DT_VCENTER; const RIGHT: u32 = LEFT | DT_RIGHT;
fn tenth(v: i32) -> String { format!("{}", (v + 5) / 10) }
fn gb(v: u64) -> String { let t = (v * 10) >> 30; format!("{}.{}", t / 10, t % 10) }
fn bits(v: u64) -> String { let k = v * 8 / 1000; if k < 1000 { format!("{} Kbps", k) } else if k < 1_000_000 { format!("{}.{} Mbps", k / 1000, k / 100 % 10) } else { format!("{}.{} Gbps", k / 1_000_000, k / 100_000 % 10) } }
fn full(used: u64, all: u64, t: &Tone) -> u32 { let p = used * 100 / all.max(1); if p >= 92 { t.hot } else if p >= 80 { t.warn } else { t.main } }
impl Pen<'_> {
    fn p(&self, v: i32) -> i32 { v * self.z / 1000 }
    fn say(&mut self, t: &str, r: &RECT, size: i32, bold: bool, c: u32, how: u32) { let t = u(t); self.say_w(&t, r, size, bold, c, how); }
    fn say_w(&mut self, t: &[u16], r: &RECT, size: i32, bold: bool, c: u32, how: u32) { let s = self.p(size).max(8); unsafe { self.c.text(font(s, if bold { 600 } else { 400 }), t, r, c, 256, how); } }
    fn wide(&self, t: &str, size: i32, bold: bool) -> i32 { unsafe { glass::width(font(self.p(size).max(8), if bold { 600 } else { 400 }), &u(t)) } }
    fn bar(&mut self, r: &RECT, part: u64, all: u64, c: u32) { let h = (r.bottom - r.top) / 2; unsafe { self.c.fill(r, h, c, 50); let w = ((r.right - r.left) as u64 * part.min(all) / all.max(1)) as i32; if w > 0 { self.c.fill(&rc(r.left, r.top, r.left + w.max(h * 2).min(r.right - r.left), r.bottom), h, c, 256); } } }
    /// The card with its title; gives back the room inside.
    fn card(&mut self, r: &RECT, title: &str, more: &[u16]) -> RECT {
        let (c, a, rad) = (self.t.card, self.t.strong, self.p(14)); unsafe { self.c.fill(r, rad, c, a); } let i = rc(r.left + self.p(16), r.top + self.p(10), r.right - self.p(16), r.bottom - self.p(12)); let b = i.top + self.p(20); let w = self.wide(title, 14, true); let t = self.t;
        self.say(title, &rc(i.left, i.top, i.right, b), 14, true, t.ink, LEFT); self.say_w(more, &rc(i.left + w + self.p(10), i.top, i.right, b), 12, false, t.dim, RIGHT); rc(i.left, b, i.right, i.bottom)
    }
    fn chart(&mut self, r: &RECT, v: &[u8], c: u32) { if r.bottom - r.top < self.p(14) { return; } let g = self.t.grid; for y in [r.top, (r.top + r.bottom) / 2, r.bottom - 1] { unsafe { self.c.fill(&rc(r.left, y, r.right, y + 1), 0, g, 256); } } let thick = self.p(2).max(1) as f32; let w = (r.right - r.left) * v.len() as i32 / gauge::PAST as i32; unsafe { self.c.spark(&rc(r.right - w, r.top, r.right, r.bottom), v, c, thick); } }
    /// Names and values next to each other.
    fn pairs(&mut self, r: &RECT, v: &[(&str, String)]) { let t = self.t; let wide: Vec<(i32, i32)> = v.iter().map(|x| { let a = self.wide(x.0, 12, false) + self.p(5); (a, a + self.wide(&x.1, 12, true) + 2) }).collect(); let gap = ((r.right - r.left - wide.iter().map(|w| w.1).sum::<i32>()) / (v.len() as i32 - 1).max(1)).clamp(self.p(4), self.p(40)); let mut x = r.left; for ((name, val), w) in v.iter().zip(wide) { self.say(name, &rc(x, r.top, r.right, r.bottom), 12, false, t.dim, LEFT); self.say(val, &rc(x + w.0, r.top, r.right, r.bottom), 12, true, t.ink, LEFT); x += w.1 + gap; } }
    /// Load and temperature; the chart takes what is left over above `foot`.
    fn big(&mut self, b: &RECT, load: u32, temp: Option<(i32, i32)>, past: &[u8], c: u32, foot: i32) {
        let t = self.t; let (y, m, e) = (b.top + self.p(2), b.top + self.p(40), b.top + self.p(56)); self.say(&format!("{}%", load), &rc(b.left, y, b.right, m), 32, true, t.ink, LEFT); self.say("Load", &rc(b.left, m, b.right, e), 12, false, t.dim, LEFT);
        if let Some((now, top)) = temp { let col = if now >= 900 { t.hot } else if now >= 800 { t.warn } else { t.ink }; self.say(&format!("{}\u{b0}C", tenth(now)), &rc(b.left, y, b.right, m), 32, true, col, RIGHT); self.say(&format!("Temperature, highest {}\u{b0}", tenth(top)), &rc(b.left, m, b.right, e), 12, false, t.dim, RIGHT); } self.chart(&rc(b.left, e + self.p(8), b.right, b.bottom - foot), past, c);
    }
    /// Gives back where the temperature would be if it is not known.
    fn cpu(&mut self, r: &RECT, g: &Gauges) -> Option<RECT> {
        let name = g.chip.clone(); let b = self.card(r, "Processor", &name); let h = gauge::heat(); let t = self.t; let (row, cores) = (self.p(20), self.p(24)); self.big(&b, g.cpu, h.map(|h| (h.0, h.2)), &g.past, t.main, row + cores + self.p(14));
        let (y, n) = (b.bottom - row - self.p(4), g.cores.len().max(1) as i32); let gap = self.p(if n > 20 { 1 } else { 3 }); for (i, &v) in g.cores.iter().enumerate() { let i = i as i32; let w = b.right - b.left + gap; let (x, e) = (b.left + w * i / n, b.left + w * (i + 1) / n - gap); let rad = self.p(3); unsafe { self.c.fill(&rc(x, y - cores, e, y), rad, t.main, 45); let top = y - (cores * v as i32 / 100).max(self.p(1).max(1)); self.c.fill(&rc(x, top, e, y), rad.min((y - top) / 2), t.main, 256); } }
        let mut v = vec![]; if g.mhz > 0 { v.push(("Clock", format!("{}.{:02} GHz", g.mhz / 1000, g.mhz % 1000 / 10))); } if let Some(h) = h { if h.1 > 0 { v.push(("Power", format!("{} W", tenth(h.1 as i32)))); } } v.push(("Threads", format!("{}", g.cores.len()))); self.pairs(&rc(b.left, b.bottom - row, b.right, b.bottom), &v); if h.is_none() { Some(rc(b.left + (b.right - b.left) / 3, b.top + self.p(10), b.right, b.top + self.p(40))) } else { None }
    }
    fn gpu(&mut self, r: &RECT, g: &Gauges) {
        let Some(d) = &g.gpu else { return }; let b = self.card(r, "Graphics", &d.name); let t = self.t; let (row, bar) = (self.p(20), self.p(24)); self.big(&b, d.load, if d.temp > 0 { Some((d.temp, g.peak)) } else { None }, &g.drawn, t.gpu, row + bar + self.p(14)); let y = b.bottom - row - self.p(4);
        self.say(if d.shared { "Shared memory" } else { "Video memory" }, &rc(b.left, y - bar, b.right, y - self.p(8)), 12, false, t.dim, LEFT); self.say(&format!("{} / {} GB", gb(d.used), gb(d.total)), &rc(b.left, y - bar, b.right, y - self.p(8)), 12, true, t.ink, RIGHT); self.bar(&rc(b.left, y - self.p(6), b.right, y), d.used, d.total, t.gpu);
        let mut v = vec![]; if d.mhz > 0 { v.push(("Clock", format!("{}.{:02} GHz", d.mhz / 1000, d.mhz % 1000 / 10))); } if d.watts > 0 { v.push(("Power", format!("{} W", tenth(d.watts as i32)))); } else if d.power > 0 { v.push(("Power", format!("{}%", tenth(d.power as i32)))); } if let Some(f) = d.fan { v.push(("Fan", if f == 0 { String::from("off") } else { format!("{} rpm", f) })); } self.pairs(&rc(b.left, b.bottom - row, b.right, b.bottom), &v);
    }
    fn memory(&mut self, r: &RECT, g: &Gauges) { let (a, n) = g.mem; let t = self.t; let b = self.card(r, "Memory", &u(&format!("{} / {} GB", gb(a), gb(n)))); let y = (b.top + b.bottom) / 2; let w = self.p(64); self.say(&format!("{}%", a * 100 / n.max(1)), &rc(b.left, y - self.p(14), b.right, y + self.p(14)), 20, true, t.ink, LEFT); let (l, h) = (b.left + w, self.p(4)); let c = full(a, n, &t); self.bar(&rc(l, y - h, b.right, y + h), a, n, c); }
    fn two(&mut self, b: &RECT, v: [(String, &str); 2]) -> i32 { let t = self.t; let m = b.top + self.p(24); let e = m + self.p(16); for (i, (val, name)) in v.iter().enumerate() { let x = b.left + (b.right - b.left) / 2 * i as i32; self.say(val, &rc(x, b.top + self.p(2), b.right, m), 16, true, t.ink, LEFT); self.say(name, &rc(x, m, b.right, e), 12, false, t.dim, LEFT); } e }
    fn network(&mut self, r: &RECT, g: &Gauges) { let t = self.t; let b = self.card(r, "Network", &if g.net.is_empty() { u("Not connected") } else { g.net.clone() }); let y = self.two(&b, [(bits(g.down), "Received"), (bits(g.up), "Sent")]); self.chart(&rc(b.left, y + self.p(8), b.right, b.bottom), &g.stream(), t.main); }
    fn drives(&mut self, r: &RECT, g: &Gauges) {
        let t = self.t; let b = self.card(r, "Drives", &[]); let rate = |v: u64| format!("{}/s", size_text(v.max(1024) & !if v < 1024 { 1023 } else { 0 })); let rate = |v: u64| if v < 1024 { String::from("0 KB/s") } else { rate(v) }; let mut y = self.two(&b, [(rate(g.read), "Read"), (rate(g.write), "Written")]) + self.p(4); let h = self.p(20);
        for d in &g.drives { if y + h > b.bottom + self.p(4) { break; } let m = y + h / 2; self.say(&format!("{}:", d.letter as char), &rc(b.left, y, b.right, y + h), 12, true, t.ink, LEFT); let w = format!("{} free", size_text(d.free)); let e = b.right - self.wide("888 GB free", 12, false) - self.p(8); self.say(&w, &rc(e, y, b.right, y + h), 12, false, t.dim, RIGHT); let c = if d.free * 100 / d.total < 5 { t.hot } else if d.free * 100 / d.total < 12 { t.warn } else { t.main }; self.bar(&rc(b.left + self.p(24), m - self.p(3), e, m + self.p(3)), d.total - d.free, d.total, c); y += h; }
    }
    /// The busiest programs; gives back whether there was room for any.
    fn apps(&mut self, r: &RECT, g: &Gauges) { let t = self.t; let b = self.card(r, "Busiest programs", &[]); let h = self.p(21); let mut y = b.top + self.p(4); let (m, e) = (b.right - self.p(66), b.right - self.p(118)); for a in &g.apps { if y + h > b.bottom + self.p(4) { break; } self.say_w(&a.name, &rc(b.left, y, e, y + h), 12, false, t.ink, LEFT); self.say(&format!("{}.{}%", a.cpu / 10, a.cpu % 10), &rc(e, y, m, y + h), 12, false, if a.cpu > 0 { t.ink } else { t.dim }, RIGHT); self.say(&size_text(a.mem), &rc(m, y, b.right, y + h), 12, false, t.dim, RIGHT); y += h; } }
}
/// For the tests: what was read.
fn tell(g: &Gauges) { if !cfg!(feature = "hidden-desktop-tests") { return; } let d = g.gpu.as_ref().map_or(String::from("none"), |d| format!("{}|{}|{}|{}|{}|{}|{:?}", String::from_utf16_lossy(&d.name), d.load, d.temp, d.watts, d.used >> 20, d.total >> 20, d.fan)); let h = gauge::heat(); crate::fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &u("vitals.txt")), format!("cpu={}|{}|{}|{}\ngpu={}\nmem={}|{}\nnet={}|{}|{}\ndisk={}|{}|{}\napps={}\nheat={:?}", String::from_utf16_lossy(&g.chip), g.cpu, g.cores.len(), g.mhz, d, g.mem.0 >> 20, g.mem.1 >> 20, String::from_utf16_lossy(&g.net), g.down, g.up, g.read, g.write, g.drives.iter().map(|d| d.letter as char).collect::<String>(), g.apps.iter().map(|a| format!("{}:{}", String::from_utf16_lossy(&a.name), a.cpu)).collect::<Vec<_>>().join(","), h).as_bytes()); }

// ------------------------------------------------------------------------------------------------ the panel
struct Panel { g: Gauges, asked: bool }
impl View for Panel {
    fn size(&mut self) -> (i32, i32) { (if self.g.gpu.is_some() { 852 } else { 640 }, 486) }
    fn draw(&mut self, g: &mut Ui) {
        let (w, _) = self.size(); let n = if self.g.gpu.is_some() { 3 } else { 2 }; let col = (w - 24 - (n - 1) * 10) / n; let at = |i: i32| 12 + i * (col + 10); let boxes = [g.r(at(0), 12, at(0) + col, 276), g.r(at(1), 12, at(1) + col, 276), g.r(at(n - 1), 12, at(n - 1) + col, 276)]; let third = (w - 44) / 3; let low = |i: i32| 12 + i * (third + 10); let under = [g.r(low(0), 286, low(0) + third, 424), g.r(low(1), 286, low(1) + third, 424), g.r(low(2), 286, low(2) + third, 424)];
        let z = sheet::rounded(1000); let mut p = Pen { c: &mut g.c, z, t: Tone::panel() }; let gap = p.cpu(&boxes[0], &self.g); if n == 3 { p.gpu(&boxes[1], &self.g); } p.apps(&boxes[2], &self.g); p.memory(&under[0], &self.g); p.network(&under[1], &self.g); p.drives(&under[2], &self.g);
        if let Some(r) = gap { if gauge::can_heat() { g.pill(if self.asked { "Waiting..." } else { "Show temperature" }, &r, 4, false); } }
        let t = self.g.on; let y = 434; g.pill("Task Manager", &g.r(12, y, 132, y + 40), 2, false); g.pill("Side screen", &g.r(140, y, 252, y + 40), 3, false); let k = pal(); g.right(sheet::SMALL, &u(&format!("On for {}{} h {} min", if t >= 1440 { format!("{} d ", t / 1440) } else { String::new() }, t / 60 % 24, t % 60)), &g.r(300, y, w - 20, y + 40), k.dim); tell(&self.g);
    }
    fn click(&mut self, id: u32, _: bool) { unsafe { match id { 2 => { crate::shell::me("--tasks"); sheet::close(); } 3 => { crate::shell::me("--board"); sheet::close(); } 4 => { self.asked = true; gauge::start_heat(); } _ => {} } } }
    fn msg(&mut self, m: u32, w: usize, l: isize) { if m == WM_HEAT { gauge::heard(w, l); sheet::again(); } else if m == WM_TIMER && w == 2 { unsafe { self.g.take(true, 4000); } sheet::again(); } }
}
pub unsafe fn run(x: i32, y: i32, w: i32) { sheet::run("FeatherVitals", x, y, w, false, || { sheet::timer(2, 1000); Box::new(Panel { g: Gauges::new(), asked: false }) }); }

// ------------------------------------------------------------------------------------------------ the dashboard
const FILE: &str = "board.ini";
/// Whether the dashboard was open when Feather ended.
pub fn wanted() -> bool { ini::load(FILE).iter().any(|x| x.0 == "open" && is(&x.1, "1")) }
struct Board { h: HWND, g: Gauges, at: RECT, fill: bool, top: bool, dim: bool, from: u8, clear: bool, tone: Tone, lit: bool, parts: Vec<u64>, frame: u32, leaving: bool }
static mut B: *mut Board = null_mut();
fn b() -> &'static mut Board { unsafe { &mut *B } }
unsafe fn keep(open: bool) { let b = b(); if !b.fill && IsIconic(b.h) == 0 { GetWindowRect(b.h, &mut b.at); } let n = |v: bool| u(if v { "1" } else { "0" }); let r = b.at; ini::save(FILE, &[("open", n(open)), ("at", u(&format!("{},{},{},{}", r.left, r.top, r.right, r.bottom))), ("fill", n(b.fill)), ("top", n(b.top)), ("dim", n(b.dim)), ("colours", u(&format!("{}", b.from))), ("clear", n(b.clear))]); }
unsafe fn place() {
    let b = b(); let r = if b.fill { let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromRect(&b.at, MONITOR_DEFAULTTONEAREST), &mut i); i.rcWork } else { b.at };
    let round = if b.fill { DWMWCP_DONOTROUND } else { DWMWCP_ROUND }; DwmSetWindowAttribute(b.h, DWMWA_WINDOW_CORNER_PREFERENCE as _, &round as *const _ as _, 4); let none = 0xffff_fffeu32; DwmSetWindowAttribute(b.h, DWMWA_BORDER_COLOR as _, &none as *const _ as _, 4); SetWindowPos(b.h, if b.top { HWND_TOPMOST } else { HWND_NOTOPMOST }, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_FRAMECHANGED);
}
/// An empty area of blur means plain see-through, whatever Windows' own setting for transparency is.
unsafe fn look() { let b = b(); b.tone = Tone::now(b.from); let g = CreateRectRgn(0, 0, -1, -1); let m = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: b.clear as i32, hRgnBlur: g, fTransitionOnMaximized: 0 }; DwmEnableBlurBehindWindow(b.h, &m); DeleteObject(g as _); InvalidateRect(b.h, null(), 0); }
/// Not while it is minimized, the screen is off, or another window covers all of it.
unsafe fn seen() -> bool {
    let b = b(); if !b.lit || IsIconic(b.h) != 0 { return false; } let mut me = zeroed(); GetWindowRect(b.h, &mut me); let mut w = GetWindow(b.h, GW_HWNDPREV);
    while !w.is_null() { if IsWindowVisible(w) != 0 && GetWindowLongW(w, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP) == 0 { let mut r: RECT = zeroed(); let mut off = 0u32; if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS as _, &mut r as *mut _ as _, 16) == 0 && DwmGetWindowAttribute(w, DWMWA_CLOAKED as _, &mut off as *mut _ as _, 4) == 0 && off == 0 && r.left <= me.left && r.top <= me.top && r.right >= me.right && r.bottom >= me.bottom { return false; } } w = GetWindow(w, GW_HWNDPREV); } true
}
#[derive(Clone, Copy, PartialEq)] enum Part { Head, Cpu, Gpu, Mem, Net, Disk, Apps }
/// Where everything goes in a window of this size, and the scale of it in thousandths.
fn plan(w: i32, h: i32, gpu: bool) -> (i32, Vec<(Part, RECT)>) {
    use Part::*; let wide = w * 10 >= h * 11; let (dw, dh) = if wide { (1000, 590) } else { (500, 660) }; let z = (w * 1000 / dw).min(h * 1000 / dh).max(400); let p = |v: i32| v * z / 1000; let (m, gap, head) = (p(16), p(10), p(48)); let (l, t, r, e) = (m, m, w - m, h - m); let mut v = vec![(Head, rc(l, t, r, t + head - gap))]; let t = t + head; let sum = (e - t).max(1);
    if wide {
        let n = if gpu { 3 } else { 2 }; let c = (r - l - gap * (n - 1)) / n; let x = |i: i32| l + i * (c + gap); v.push((Cpu, rc(x(0), t, x(0) + c, e))); if gpu { v.push((Gpu, rc(x(1), t, x(1) + c, e))); } let (q, f) = (x(n - 1), r); let (a, b, d) = (sum * 15 / 100, sum * 24 / 100, sum * 29 / 100); let mut y = t; for (k, s) in [(Mem, a), (Net, b), (Disk, d)] { v.push((k, rc(q, y, f, y + s))); y += s + gap; } v.push((Apps, rc(q, y, f, e)));
    } else {
        let n = if gpu { 2 } else { 1 }; let (a, d) = (p(86), (sum * 26 / 100).max(p(150))); let s = (sum - a - d - gap * (n + 1)) / n; let mut y = t; v.push((Cpu, rc(l, y, r, y + s))); y += s + gap; if gpu { v.push((Gpu, rc(l, y, r, y + s))); y += s + gap; } v.push((Mem, rc(l, y, r, y + a))); y += a + gap; let c = (r - l - gap) / 2; v.push((Net, rc(l, y, l + c, e))); v.push((Disk, rc(r - c, y, r, e)));
    } (z, v)
}
fn day() -> (W, W) { let (mut t, mut d) = ([0u16; 40], [0u16; 60]); unsafe { GetTimeFormatEx(null(), TIME_NOSECONDS, null(), null(), t.as_mut_ptr(), 40); GetDateFormatEx(null(), 0, null(), uz("ddd, d MMM").as_ptr(), d.as_mut_ptr(), 60, null()); } (cut(&t).to_vec(), cut(&d).to_vec()) }
/// A number that changes when what the part shows changes.
fn sum(k: Part, g: &Gauges) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64; let mut add = |v: u64| { h = (h ^ v).wrapping_mul(0x100_0000_01b3); h ^= h >> 29; }; match k {
        Part::Head => { let (t, d) = day(); for c in t.into_iter().chain(d) { add(c as u64); } add(g.on); }
        Part::Cpu => { add(g.cpu as u64); add(g.mhz as u64 / 10); for &v in g.past.iter().chain(&g.cores) { add(v as u64); } if let Some(h) = gauge::heat() { add((h.0 as u64 + 5) / 10 << 32 | h.2 as u64); add((h.1 as u64 + 5) / 10); } }
        Part::Gpu => if let Some(d) = &g.gpu { add(d.load as u64); add((d.temp as u64 + 5) / 10); add(d.used >> 26); add((d.watts as u64 + 5) / 10); add(d.mhz as u64 / 10); add(d.fan.unwrap_or(9999) as u64); for &v in &g.drawn { add(v as u64); } },
        Part::Mem => { add(g.mem.0 >> 26); } Part::Net => { add(g.down); add(g.up); for v in g.stream() { add(v as u64); } for &c in &g.net { add(c as u64); } } Part::Disk => { add(g.read >> 10); add(g.write >> 10); for d in &g.drives { add(d.free >> 28); } } Part::Apps => for a in &g.apps { add(a.cpu as u64); add(a.mem >> 19); for &c in &a.name { add(c as u64); } } } h
}
/// Each part is drawn for itself and only if it changed, so no picture of the whole window is ever needed.
unsafe fn paint(dc: HDC, all: bool) {
    let b = b(); let mut r = zeroed(); GetClientRect(b.h, &mut r); let (z, v) = plan(r.right, r.bottom, b.g.gpu.is_some()); let (page, card) = if b.clear { (90, 150) } else { (256, 256) }; let mut t = b.tone; t.strong = card; let dim = |c: &mut Canvas| if b.dim { c.darker(96); }; if b.parts.len() != v.len() { b.parts = vec![0; v.len()]; }
    if all { let mut y = 0; while y < r.bottom { let h = (r.bottom - y).min(64); let mut c = Canvas::new(r.right, h, 0, 0, r); let q = rc(0, 0, r.right, h); c.fill(&q, 0, t.page, page); dim(&mut c); SaveDC(dc); for (_, p) in &v { ExcludeClipRect(dc, p.left, p.top, p.right, p.bottom); } c.copy(dc, 0, y); RestoreDC(dc, -1); y += h; } }
    for (i, (k, p)) in v.iter().enumerate() { let n = sum(*k, &b.g); if !all && b.parts[i] == n { continue; } b.parts[i] = n; let (w, h) = (p.right - p.left, p.bottom - p.top); if w < 20 || h < 10 { continue; } let q = rc(0, 0, w, h); let mut c = Canvas::new(w, h, 0, 0, r); c.fill(&q, 0, t.page, page); let mut e = Pen { c: &mut c, z, t };
        match k { Part::Cpu => { e.cpu(&q, &b.g); } Part::Gpu => e.gpu(&q, &b.g), Part::Mem => e.memory(&q, &b.g), Part::Net => e.network(&q, &b.g), Part::Disk => e.drives(&q, &b.g), Part::Apps => if h > z * 60 / 1000 { e.apps(&q, &b.g) },
            Part::Head => { let (now, d) = day(); e.say_w(&now, &q, 28, true, t.ink, LEFT); let m = h / 2; let on = b.g.on; e.say_w(&d, &rc(0, 0, w, m), 13, true, t.ink, RIGHT); e.say(&format!("On for {} h {} min", on / 60, on % 60), &rc(0, m, w, h), 12, false, t.dim, RIGHT); } }
        dim(&mut c); c.copy(dc, p.left, p.top); }
    tell(&b.g);
}
unsafe fn act(n: u32) {
    let b = b(); match n { 1 => { if !b.fill { GetWindowRect(b.h, &mut b.at); } b.fill = !b.fill; place(); } 2 => { b.top = !b.top; place(); } 3 => { b.dim = !b.dim; InvalidateRect(b.h, null(), 0); } 4 => { crate::shell::me("--tasks"); } 5 => { b.clear = !b.clear; look(); } 6 => { DestroyWindow(b.h); return; } 7 => gauge::start_heat(), 10..=12 => { b.from = n as u8 - 10; look(); } _ => return } if n != 4 && n != 7 { keep(true); }
}
unsafe fn menu() {
    let b = b(); let m = CreatePopupMenu(); let tick = |m: HMENU, id: u32, on: bool| { if on { CheckMenuItem(m, id, MF_CHECKED); } }; add(m, 1, "Fill this screen\tF11"); tick(m, 1, b.fill); add(m, 2, "Always on top"); tick(m, 2, b.top); add(m, 3, "Dim\tD"); tick(m, 3, b.dim);
    let c = CreatePopupMenu(); for (i, n) in ["Vitals dark", "As Windows", "All in the colour of Windows"].iter().enumerate() { add(c, 10 + i as u32, n); } CheckMenuRadioItem(c, 10, 12, 10 + b.from as u32, MF_BYCOMMAND); AppendMenuW(m, MF_POPUP, c as usize, uz("Colours").as_ptr()); add(m, 5, "Transparent"); tick(m, 5, b.clear); add(m, 0, ""); if gauge::can_heat() && gauge::heat().is_none() { add(m, 7, "Show the processor's temperature"); } add(m, 4, "Task Manager"); add(m, 6, "Close");
    let mut p = zeroed(); GetCursorPos(&mut p); SetForegroundWindow(b.h); let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, b.h, null()); DestroyMenu(m); act(n as u32);
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if B.is_null() || b().h.is_null() { return DefWindowProcW(h, m, w, l); } let b = b();
    match m {
        WM_NCCALCSIZE if w != 0 => return 0,
        // The edges change the size, everything else moves it.
        WM_NCHITTEST => { if b.fill { return HTCAPTION as isize; } let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); let mut r = zeroed(); GetWindowRect(h, &mut r); let e = 8; let (a, c, t, d) = (x < r.left + e, x >= r.right - e, y < r.top + e, y >= r.bottom - e); return match (a, c, t, d) { (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT, (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ => HTCAPTION } as isize; }
        WM_NCLBUTTONDBLCLK if w as u32 == HTCAPTION => act(1),
        WM_NCLBUTTONDOWN if b.fill => { SetForegroundWindow(h); }
        WM_NCRBUTTONUP => menu(),
        WM_COMMAND => act(w as u32),
        WM_KEYDOWN => match w as u16 { VK_F11 => act(1), 68 => act(3), VK_ESCAPE if b.fill => act(1), _ => {} },
        WM_GETMINMAXINFO => { let i = &mut *(l as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: 260, y: 260 }; }
        WM_TIMER => { let s = seen(); b.g.take(s, if s { 4000 } else { 60_000 }); if s { if b.from != 0 && b.tone != Tone::now(b.from) { look(); } b.frame = (b.frame + 1) % 60; let dc = GetDC(h); paint(dc, b.frame == 0); ReleaseDC(h, dc); } }
        WM_HEAT => { gauge::heard(w, l); }
        WM_SIZE => { glass::drop_fonts(); InvalidateRect(h, null(), 0); }
        WM_EXITSIZEMOVE => keep(true),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => if b.fill { place(); },
        WM_POWERBROADCAST if w as u32 == PBT_POWERSETTINGCHANGE && l != 0 => { b.lit = (*(l as *const POWERBROADCAST_SETTING)).Data[0] != 0; return 1; }
        WM_NCPAINT => {} WM_NCACTIVATE => return DefWindowProcW(h, m, w, -1), WM_ERASEBKGND => return 1,
        WM_PAINT => { let mut p = zeroed(); let dc = BeginPaint(h, &mut p); paint(dc, true); EndPaint(h, &p); }
        WM_PRINTCLIENT => paint(w as _, true),
        // Windows or the taskbar ends: it comes back next time. Closed by the user: it does not.
        WM_ENDSESSION => if w != 0 { b.leaving = true; keep(true); },
        // 1: from the installer, which starts it again.
        WM_CLOSE => { b.leaving = w == 1; DestroyWindow(h); }
        WM_DESTROY => { keep(b.leaving); PostQuitMessage(0); }
        _ => return DefWindowProcW(h, m, w, l),
    } 0
}
unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> i32 { let mut i: MONITORINFO = zeroed(); i.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(m, &mut i); (*(v as *mut Vec<MONITORINFO>)).push(i); 1 }
/// `--board`: one window, by default filling the smallest screen if there are several.
pub unsafe fn board() {
    no_typing();     let class = uz("FeatherBoard"); let old = FindWindowW(class.as_ptr(), null()); if !old.is_null() { ShowWindow(old, SW_RESTORE); SetForegroundWindow(old); return; } if theme::system_dark() { theme::dark_menus(); }
    let v = ini::load(FILE); let get = |k: &str| v.iter().find(|x| x.0 == k).map(|x| x.1.clone()); let on = |k: &str| get(k).is_some_and(|x| is(&x, "1")); let n: Vec<i32> = get("at").map_or(vec![], |t| t.split(|&c| c == 44).map(|x| num(x) as i32).collect()); let mut at = if n.len() == 4 { rc(n[0], n[1], n[2], n[3]) } else { rc(0, 0, 0, 0) }; let mut fill = on("fill");
    if at.right - at.left < 200 || at.bottom - at.top < 200 || MonitorFromRect(&at, MONITOR_DEFAULTTONULL).is_null() { let mut all: Vec<MONITORINFO> = vec![]; EnumDisplayMonitors(null_mut(), null(), Some(each), &mut all as *mut _ as _); let Some(m) = all.iter().min_by_key(|m| (m.rcMonitor.right - m.rcMonitor.left) as i64 * (m.rcMonitor.bottom - m.rcMonitor.top) as i64) else { return }; let r = m.rcWork; let (w, h) = (r.right - r.left, r.bottom - r.top); let (a, c) = ((w * 3 / 5).max(320), (h * 3 / 5).max(320)); at = rc(r.left + (w - a) / 2, r.top + (h - c) / 2, r.left + (w + a) / 2, r.top + (h + c) / 2); if n.is_empty() { fill = all.len() > 1; } }
    let i = GetModuleHandleW(null()); let mut k: WNDCLASSW = zeroed(); k.lpfnWndProc = Some(proc); k.hInstance = i; k.lpszClassName = class.as_ptr(); k.hCursor = LoadCursorW(null_mut(), IDC_ARROW); k.hIcon = LoadIconW(i, 1 as _); RegisterClassW(&k);
    let h = CreateWindowExW(0, class.as_ptr(), uz("Vitals").as_ptr(), WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_SYSMENU, at.left, at.top, at.right - at.left, at.bottom - at.top, null_mut(), null_mut(), i, null()); if h.is_null() { return; }
    B = Box::into_raw(Box::new(Board { h, g: Gauges::new(), at, fill, top: on("top"), dim: on("dim"), from: get("colours").map_or(0, |x| num(&x).clamp(0, 2) as u8), clear: on("clear"), tone: DARK, lit: true, parts: vec![], frame: 0, leaving: false })); place(); look(); keep(true); ShowWindow(h, SW_SHOW);
    const SCREEN: windows_sys::core::GUID = guid(0x6fe69556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]); RegisterPowerSettingNotification(h, &SCREEN, DEVICE_NOTIFY_WINDOW_HANDLE); SetCoalescableTimer(h, 1, 1000, None, 100); let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
