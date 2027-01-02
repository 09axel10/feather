//! Drawing for the floating interface: rounded glass over a blurred wallpaper, soft shadows, text and pictures, all in plain memory
//! that is given back after each frame. The wallpaper is kept as a picture of 64 x 36 points, so glass costs next to nothing.
use crate::{fs, rt::*, theme};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::DwmFlush, Gdi::*}, Storage::FileSystem::*, System::LibraryLoader::*, UI::WindowsAndMessaging::*};

pub fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
pub fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
pub fn inset(r: &RECT, d: i32) -> RECT { rc(r.left + d, r.top + d, r.right - d, r.bottom - d) }
pub fn sqrt(v: f32) -> f32 { use core::arch::x86_64::*; unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(v))) } }

// ---------------------------------------------------------------- colours
/// Colours are 0xRRGGBB. `card`, `hot` and `line` are strengths (of 256) of `ink`, the colour that lifts things off the glass.
#[derive(Clone, Copy)] pub struct Pal { pub dark: bool, pub tint: u32, pub ink: u32, pub text: u32, pub dim: u32, pub accent: u32, pub on: u32, pub card: u32, pub hot: u32, pub rim: u32 }
const TW: usize = 64;
const TH: usize = 36;
static mut BACK: Vec<u32> = vec![];
static mut PAL: Option<Pal> = None;
/// How much of the plain colour lies over the wallpaper, of 256.
static mut TINT: u32 = 200;
/// The hue (0-359) the user chose instead of the wallpaper's: a number, or "win" for the one Windows uses.
fn chosen() -> Option<u32> { let v = crate::ini::load("bar.ini"); let a = &v.iter().rev().find(|x| x.0 == "accent")?.1; if is(a, "win") { let c = unsafe { crate::settings::dword("Software\\Microsoft\\Windows\\DWM", "AccentColor") }?; return Some(hue((c & 255) << 16 | c & 0xff00 | c >> 16 & 255).0); } if a.is_empty() || is(a, "wall") { None } else { Some(num(a).clamp(0, 359) as u32) } }
fn file() -> W { join(&join(&env("APPDATA"), &u("Feather")), &u("glass.bin")) }
/// Reads the picture and colours again, after the wallpaper or theme has changed.
pub unsafe fn reload() {
    let b = fs::read(&file(), 1 << 16).unwrap_or_default(); let mut v: Vec<u32> = b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(); let hue = if v.len() == TW * TH + 1 { v.pop().unwrap_or(220) } else { v.clear(); 220 }; let hue = chosen().unwrap_or(hue);
    if v.is_empty() { let c = GetSysColor(COLOR_DESKTOP); v = vec![(c & 255) << 16 | c & 0xff00 | c >> 16 & 255; TW * TH]; }
    BACK = v; let o = crate::ini::load("bar.ini"); let get = |k: &str| o.iter().rev().find(|x| x.0 == k).map(|x| num(&x.1)); let dark = match get("dark") { Some(1) => true, Some(2) => false, _ => theme::system_dark() }; TINT = get("tint").map_or(if dark { 200 } else { 188 }, |t| (t.clamp(0, 100) * 256 / 100) as u32);
    PAL = Some(if dark { Pal { dark, tint: 0x11131b, ink: 0xffffff, text: 0xf4f5fa, dim: 0xa9abb8, accent: hsv(hue, 0.50, 0.97), on: 0x10131f, card: 20, hot: 38, rim: 34 } } else { Pal { dark, tint: 0xf6f7fb, ink: 0x10131f, text: 0x171a24, dim: 0x5d6170, accent: hsv(hue, 0.72, 0.86), on: 0xffffff, card: 15, hot: 28, rim: 26 } });
}
pub fn pal() -> Pal { unsafe { if PAL.is_none() { reload(); } PAL.unwrap_or_else(|| ExitProcess(104)) } }
use windows_sys::Win32::System::Threading::ExitProcess;
fn hsv(h: u32, s: f32, v: f32) -> u32 { let h = (h % 360) as f32 / 60.0; let i = h as i32; let f = h - i as f32; let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f))); let (r, g, b) = match i { 0 => (v, t, p), 1 => (q, v, p), 2 => (p, v, t), 3 => (p, q, v), 4 => (t, p, v), _ => (v, p, q) }; let c = |x: f32| (x * 255.0 + 0.5) as u32; c(r) << 16 | c(g) << 8 | c(b) }
/// The accent a hue gives.
pub fn shade(h: u32, dark: bool) -> u32 { if dark { hsv(h, 0.50, 0.97) } else { hsv(h, 0.72, 0.86) } }
/// The accent taken from the wallpaper, if the taskbar has made one.
pub fn accent(dark: bool) -> Option<u32> { let h = match chosen() { Some(h) => h, None => { let b = fs::read(&file(), 1 << 16)?; if b.len() != (TW * TH + 1) * 4 { return None; } let n = b.len() - 4; u32::from_le_bytes([b[n], b[n + 1], b[n + 2], b[n + 3]]) } }; Some(if dark { hsv(h, 0.50, 0.97) } else { hsv(h, 0.72, 0.70) }) }
/// Hue (0-359), and how much a colour counts when the accent is chosen.
fn hue(c: u32) -> (u32, u32) { let (r, g, b) = ((c >> 16 & 255) as i32, (c >> 8 & 255) as i32, (c & 255) as i32); let (hi, lo) = (r.max(g).max(b), r.min(g).min(b)); let d = hi - lo; if d < 12 { return (0, 0); } let h = if hi == r { 60 * (g - b) / d } else if hi == g { 120 + 60 * (b - r) / d } else { 240 + 60 * (r - g) / d }; (((h + 360) % 360) as u32, (d * d / hi.max(1)) as u32) }

/// A picture file, no larger than `w` x `h` (or, with `cover`, cut to exactly that shape). GDI+ is loaded only for this moment.
pub unsafe fn picture(path: &[u16], w: i32, h: i32, cover: bool) -> Option<(i32, i32, Vec<u32>)> { picture_in(path, null_mut(), w, h, cover) }
/// The same, read from a stream if there is one.
pub unsafe fn picture_in(path: &[u16], stream: P, w: i32, h: i32, cover: bool) -> Option<(i32, i32, Vec<u32>)> {
    let m = LoadLibraryExW(uz("gdiplus.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return None; }
    macro_rules! f { ($n:literal, $t:ty) => { core::mem::transmute::<_, $t>(GetProcAddress(m, concat!($n, "\0").as_ptr())?) }; }
    let up = f!("GdiplusStartup", unsafe extern "system" fn(*mut usize, *const [usize; 3], *mut c_void) -> i32); let open = f!("GdipLoadImageFromFile", unsafe extern "system" fn(*const u16, *mut P) -> i32); let size = f!("GdipGetImageDimension", unsafe extern "system" fn(P, *mut f32, *mut f32) -> i32);
    let bits = f!("GdipCreateBitmapFromScan0", unsafe extern "system" fn(i32, i32, i32, i32, *mut u32, *mut P) -> i32); let from = f!("GdipGetImageGraphicsContext", unsafe extern "system" fn(P, *mut P) -> i32); let mode = f!("GdipSetInterpolationMode", unsafe extern "system" fn(P, i32) -> i32); let draw = f!("GdipDrawImageRectI", unsafe extern "system" fn(P, P, i32, i32, i32, i32) -> i32);
    let (drop_i, drop_g, down) = (f!("GdipDisposeImage", unsafe extern "system" fn(P) -> i32), f!("GdipDeleteGraphics", unsafe extern "system" fn(P) -> i32), f!("GdiplusShutdown", unsafe extern "system" fn(usize)));
    let from_stream = f!("GdipLoadImageFromStream", unsafe extern "system" fn(P, *mut P) -> i32); let mut t = 0; if up(&mut t, &[1, 0, 0], null_mut()) != 0 { return None; } let mut img = null_mut(); let (mut iw, mut ih) = (0f32, 0f32); let mut out = None;
    if (if stream.is_null() { open(lp(path).as_ptr(), &mut img) } else { from_stream(stream, &mut img) }) == 0 && size(img, &mut iw, &mut ih) == 0 && iw >= 1.0 && ih >= 1.0 {
        let (a, b) = (w as f32 / iw, h as f32 / ih); let k = if cover { a.max(b) } else { a.min(b).min(1.0) }; let (dw, dh) = (((iw * k + 0.5) as i32).max(1), ((ih * k + 0.5) as i32).max(1)); let (cw, ch) = if cover { (w, h) } else { (dw, dh) };
        let mut px = vec![0u32; (cw * ch) as usize]; let (mut bmp, mut g) = (null_mut(), null_mut());
        // 0xE200B: 32 bits, premultiplied. 7: the sharpest way to shrink.
        if bits(cw, ch, cw * 4, 0xE200B, px.as_mut_ptr(), &mut bmp) == 0 { if from(bmp, &mut g) == 0 { mode(g, 7); if draw(g, img, (cw - dw) / 2, (ch - dh) / 2, dw, dh) == 0 { out = Some((cw, ch, px)); } drop_g(g); } drop_i(bmp); }
    }
    if !img.is_null() { drop_i(img); } down(t); FreeLibrary(m); out
}
/// The wallpaper Windows shows, or the copy it keeps when the original is gone.
pub unsafe fn wallpaper() -> W {
    if demo() { return env("FEATHER_DEMO"); }
    let mut b = [0u16; 512]; SystemParametersInfoW(SPI_GETDESKWALLPAPER, 512, b.as_mut_ptr() as _, 0); if b[0] == 0 { return vec![]; }
    if GetFileAttributesW(b.as_ptr()) == INVALID_FILE_ATTRIBUTES { join(&env("APPDATA"), &u("Microsoft\\Windows\\Themes\\TranscodedWallpaper")) } else { cut(&b).to_vec() }
}
fn sum_file() -> W { join(&parent(&file()), &u("glass.sum")) }
/// Changes with the wallpaper.
pub unsafe fn now() -> u64 { use windows_sys::Win32::Storage::FileSystem::*; let p = wallpaper(); let mut f: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if !p.is_empty() { GetFileAttributesExW(lp(&p).as_ptr(), GetFileExInfoStandard, &mut f as *mut _ as _); } let t = f.ftLastWriteTime; fnv64(fnv64(fnv64(fnv(fnv0(), &p), (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64), f.nFileSizeLow as u64), GetSysColor(COLOR_DESKTOP) as u64) }
/// Whether the wallpaper is another one than the small picture was made from.
pub unsafe fn stale() -> bool { fs::read(&file(), 1 << 16).is_none_or(|b| b.len() != (TW * TH + 1) * 4) || fs::read(&sum_file(), 64).is_none_or(|b| b != now().to_le_bytes()) }
/// `--glass`: makes the small blurred picture and picks the accent, then tells the taskbar.
pub unsafe fn make() {
    let was = now(); let p = wallpaper(); let mut v = match if p.is_empty() { None } else { picture(&p, TW as i32, TH as i32, true) } { Some(p) => p.2, None => { let c = GetSysColor(COLOR_DESKTOP); vec![(c & 255) << 16 | c & 0xff00 | c >> 16 & 255; TW * TH] } };
    let mut bins = [(0u32, 0u32); 24]; for &c in &v { let (h, w) = hue(c); let b = &mut bins[h as usize / 15]; b.0 += w; b.1 += w * (h % 15); } let (i, b) = bins.iter().enumerate().max_by_key(|b| b.1 .0).map_or((14, (1, 10)), |b| (b.0, *b.1)); let accent = if b.0 < 2000 { 220 } else { i as u32 * 15 + b.1 / b.0 };
    // Three passes of a small box blur look like a wide smooth one.
    for _ in 0..3 { for flat in [true, false] { let s = v.clone(); for y in 0..TH as i32 { for x in 0..TW as i32 { let (mut r, mut g, mut b) = (0, 0, 0); for d in -3..4 { let (i, j) = if flat { ((x + d).clamp(0, TW as i32 - 1), y) } else { (x, (y + d).clamp(0, TH as i32 - 1)) }; let c = s[j as usize * TW + i as usize]; r += c >> 16 & 255; g += c >> 8 & 255; b += c & 255; } v[y as usize * TW + x as usize] = (r / 7) << 16 | (g / 7) << 8 | b / 7; } } } }
    v.push(accent); let b: Vec<u8> = v.iter().flat_map(|c| c.to_le_bytes()).collect(); if fs::write(&file(), &b) { fs::write(&sum_file(), &was.to_le_bytes()); }
    let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_GLASS, 0, 0); }
}
pub const WM_GLASS: u32 = WM_APP + 30;

// ---------------------------------------------------------------- fonts
/// Weight 0 is the symbol font, 1 the one with letters of one width.
static mut FONTS: Vec<(i32, i32, HFONT)> = vec![];
pub unsafe fn font(size: i32, weight: i32) -> HFONT {
    if let Some(f) = FONTS.iter().find(|f| f.0 == size && f.1 == weight) { return f.2; }
    let new = GetFileAttributesW(z(&join(&env("WINDIR"), &u("Fonts\\SegUIVar.ttf"))).as_ptr()) != INVALID_FILE_ATTRIBUTES;
    let name = match (weight, new) { (0, _) => crate::bar::glyphs(), (1, _) => "Consolas", (600, true) => "Segoe UI Variable Text Semibold", (600, _) => "Segoe UI Semibold", (_, true) => "Segoe UI Variable Text", _ => "Segoe UI" };
    let f = CreateFontW(-size, 0, 0, 0, if weight < 2 { 400 } else { weight }, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, ANTIALIASED_QUALITY as _, 0, uz(name).as_ptr()); FONTS.push((size, weight, f)); f
}
/// After the scale of the screen has changed.
pub unsafe fn drop_fonts() { for f in FONTS.drain(..) { DeleteObject(f.2 as _); } }
pub unsafe fn width(f: HFONT, t: &[u16]) -> i32 { if t.is_empty() { return 0; } let dc = GetDC(null_mut()); let o = SelectObject(dc, f as _); let mut z: SIZE = zeroed(); GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32, &mut z); SelectObject(dc, o); ReleaseDC(null_mut(), dc); z.cx }

// ---------------------------------------------------------------- canvas
/// A picture with transparency. `at` is where its corner is on the screen, `mon` the screen itself: both decide what shines through the glass.
pub struct Canvas { dc: HDC, bmp: HBITMAP, old: HGDIOBJ, px: *mut u32, pub w: i32, pub h: i32, at: (i32, i32), mon: RECT, pub clip: RECT }
impl Drop for Canvas { fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); DeleteObject(self.bmp as _); DeleteDC(self.dc); } } }
/// Puts colour `c` with strength `a` (0-256) over a premultiplied pixel.
#[inline(always)] fn over(d: &mut u32, c: u32, a: u32) { if a == 0 { return; } let i = 256 - a; let c = c | 0xff00_0000; let (x, y) = (*d & 0xff00ff, *d >> 8 & 0xff00ff); *d = ((c & 0xff00ff) * a + x * i >> 8 & 0xff00ff) | ((c >> 8 & 0xff00ff) * a + y * i & 0xff00ff00); }
/// The same for a premultiplied source.
#[inline(always)] fn over_pre(d: &mut u32, s: u32, a: u32) { let (sx, sy) = ((s & 0xff00ff) * a >> 8 & 0xff00ff, (s >> 8 & 0xff00ff) * a >> 8 & 0xff00ff); let i = 256 - ((sy >> 16) + (sy >> 23)); let (x, y) = (*d & 0xff00ff, *d >> 8 & 0xff00ff); *d = (sx + (x * i >> 8 & 0xff00ff)) | (sy + (y * i >> 8 & 0xff00ff)) << 8; }
#[inline(always)] fn mix(a: u32, b: u32, t: u32) -> u32 { let i = 256 - t; ((a & 0xff00ff) * i + (b & 0xff00ff) * t >> 8 & 0xff00ff) | ((a >> 8 & 0xff) * i + (b >> 8 & 0xff) * t & 0xff00) }
impl Canvas {
    pub unsafe fn new(w: i32, h: i32, x: i32, y: i32, mon: RECT) -> Canvas {
        let (w, h) = (w.max(1), h.max(1)); let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; let mut p = null_mut();
        let dc = CreateCompatibleDC(null_mut()); let bmp = CreateDIBSection(null_mut(), &i, DIB_RGB_COLORS, &mut p, null_mut(), 0); if p.is_null() { ExitProcess(105); } let old = SelectObject(dc, bmp as _); Canvas { dc, bmp, old, px: p as _, w, h, at: (x, y), mon, clip: rc(0, 0, w, h) }
    }
    fn cut(&self, r: &RECT) -> RECT { rc(r.left.max(self.clip.left), r.top.max(self.clip.top), r.right.min(self.clip.right), r.bottom.min(self.clip.bottom)) }
    pub fn no_clip(&mut self) { self.clip = rc(0, 0, self.w, self.h); }
    #[inline(always)] unsafe fn at(&self, x: i32, y: i32) -> &mut u32 { &mut *self.px.add((y * self.w + x) as usize) }
    /// Calls `f` with each pixel of a rounded rectangle and how much of it is covered (0-256).
    #[inline(always)] unsafe fn shape(&self, r: &RECT, rad: f32, mut f: impl FnMut(&mut u32, i32, i32, u32)) {
        let c = self.cut(r); let rad = rad.min((r.right - r.left) as f32 / 2.0).min((r.bottom - r.top) as f32 / 2.0).max(0.0); let (l, t, e, b) = (r.left as f32 + rad, r.top as f32 + rad, r.right as f32 - rad, r.bottom as f32 - rad);
        for y in c.top..c.bottom { let fy = y as f32 + 0.5; let dy = if fy < t { t - fy } else { fy - b };
            for x in c.left..c.right { let mut a = 256; if dy > 0.0 { let fx = x as f32 + 0.5; let dx = if fx < l { l - fx } else { fx - e }; if dx > 0.0 { a = ((rad - sqrt(dx * dx + dy * dy) + 0.5).clamp(0.0, 1.0) * 256.0) as u32; } } if a > 0 { f(self.at(x, y), x, y, a); } } }
    }
    pub unsafe fn fill(&mut self, r: &RECT, rad: i32, c: u32, a: u32) { self.shape(r, rad as f32, |d, _, _, k| over(d, c, k * a >> 8)); }
    /// Distance from a rounded rectangle: negative inside.
    fn far(r: &RECT, rad: f32, x: f32, y: f32) -> f32 { let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0); let (dx, dy) = ((x - cx).max(cx - x) - (r.right - r.left) as f32 / 2.0 + rad, (y - cy).max(cy - y) - (r.bottom - r.top) as f32 / 2.0 + rad); let (ox, oy) = (dx.max(0.0), dy.max(0.0)); (if oy == 0.0 { ox } else if ox == 0.0 { oy } else { sqrt(ox * ox + oy * oy) }) + dx.max(dy).min(0.0) - rad }
    /// An outline of `w` pixels just inside the edge.
    pub unsafe fn ring(&mut self, r: &RECT, rad: i32, w: f32, c: u32, a: u32) {
        let k = self.cut(r); let edge = rad.max(w as i32 + 1); for y in k.top..k.bottom { let row = y < r.top + edge || y >= r.bottom - edge; let deep = y > r.top + w as i32 + 1 && y < r.bottom - w as i32 - 2; let mut x = k.left; while x < k.right { if (!row || deep) && x >= r.left + edge && x < r.right - edge { x = r.right - edge; continue; } let d = Self::far(r, rad as f32, x as f32 + 0.5, y as f32 + 0.5); let v = (0.5 - d).clamp(0.0, 1.0) - (0.5 - d - w).clamp(0.0, 1.0); over(self.at(x, y), c, (v * a as f32) as u32); x += 1; } }
    }
    /// A soft shadow around a shape, `blur` wide; nothing is drawn under the shape itself.
    pub unsafe fn shadow(&mut self, r: &RECT, rad: i32, blur: i32, a: u32) {
        let s = rc(r.left, r.top + blur / 6, r.right, r.bottom + blur / 6); let k = self.cut(&rc(s.left - blur, s.top - blur, s.right + blur, s.bottom + blur)); let keep = inset(r, rad / 2 + 1);
        for y in k.top..k.bottom { let mut x = k.left; while x < k.right { if y >= keep.top && y < keep.bottom && x >= keep.left && x < keep.right { x = keep.right; continue; } let d = Self::far(&s, rad as f32, x as f32 + 0.5, y as f32 + 0.5); let t = 1.0 - (d / blur as f32).clamp(0.0, 1.0); if t <= 0.0 { x += 1; continue; } let v = (t * t * t * a as f32) as u32;
            // Between the corners it is the same all along above and below.
            if x >= s.left + rad && x < s.right - rad && (y < s.top || y >= s.bottom) { let e = (s.right - rad).min(k.right); while x < e { over(self.at(x, y), 0, v); x += 1; } continue; } over(self.at(x, y), 0, v); x += 1; } }
    }
    /// The wallpaper behind a point of the screen, blurred.
    /// Glass with its shadow and rim.
    pub unsafe fn glass(&mut self, r: &RECT, rad: i32, blur: i32) { self.glass_at(r, rad, blur, 256); }

    /// `strong`: of 256; less lets the windows behind show through.
    pub unsafe fn glass_at(&mut self, r: &RECT, rad: i32, blur: i32, strong: u32) {
        let k = pal(); if blur > 0 { self.shadow(r, rad, blur, if k.dark { 110 } else { 60 }); } let (mw, mh) = ((self.mon.right - self.mon.left).max(1), (self.mon.bottom - self.mon.top).max(1)); let (ox, oy) = (self.at.0 - self.mon.left, self.at.1 - self.mon.top); let back: &[u32] = &*(&raw const BACK);
        let (sx, sy) = (((TW as i32 - 1) << 16) / mw, ((TH as i32 - 1) << 16) / mh);
        // The picture behind is tiny and spread over the whole screen: its colours are worked out once for each row, and only blended sideways for each pixel.
        let mut row = [0u32; TW]; let mut at = i32::MIN;
        self.shape(r, rad as f32, |d, x, y, a| {
            if y != at { at = y; let fy = (y + oy) * sy >> 8; let j = (fy >> 8).clamp(0, TH as i32 - 2); let t = (fy - j * 256).clamp(0, 256) as u32; let j = j as usize * TW; for i in 0..TW { row[i] = mix(mix(*back.get_unchecked(j + i), *back.get_unchecked(j + TW + i), t), k.tint, TINT); } }
            let fx = (x + ox) * sx >> 8; let i = (fx >> 8).clamp(0, TW as i32 - 2); let c = mix(*row.get_unchecked(i as usize), *row.get_unchecked(i as usize + 1), (fx - i * 256).clamp(0, 256) as u32); let a = a * strong >> 8; if a == 256 { *d = c | 0xff00_0000; } else { over(d, c, a); }
        }); self.ring(r, rad, 1.0, k.ink, k.rim);
    }
    /// Part of a circle, clockwise from the top: `part` of 256.
    pub unsafe fn arc(&mut self, cx: i32, cy: i32, rad: i32, w: i32, part: i32, c: u32, a: u32) {
        let k = self.cut(&rc(cx - rad - 1, cy - rad - 1, cx + rad + 1, cy + rad + 1)); let (ro, ri) = (rad as f32, (rad - w) as f32);
        for y in k.top..k.bottom { for x in k.left..k.right { let (dx, dy) = (x as f32 + 0.5 - cx as f32, y as f32 + 0.5 - cy as f32); let d = sqrt(dx * dx + dy * dy); let v = (ro - d + 0.5).clamp(0.0, 1.0).min((d - ri + 0.5).clamp(0.0, 1.0)); if v <= 0.0 { continue; }
            // Position on the circle without trigonometry: a quarter is a quarter, and in between it is close enough.
            let (ax, ay) = (dx.max(-dx), dy.max(-dy)); let q = ax / (ax + ay).max(0.001); let q = q + (q - 0.5) * q * (1.0 - q) * 0.9; let t = match (dx >= 0.0, dy < 0.0) { (true, true) => q, (true, false) => 2.0 - q, (false, false) => 2.0 + q, _ => 4.0 - q }; if t * 64.0 <= part as f32 { over(self.at(x, y), c, (v * a as f32) as u32); } } }
    }
    /// A line through values of 0-100, as wide as `r`.
    pub unsafe fn spark(&mut self, r: &RECT, v: &[u8], c: u32, thick: f32) {
        if v.len() < 2 { return; } let k = self.cut(r); let (w, h) = ((r.right - r.left - 1).max(1) as f32, (r.bottom - r.top) as f32 - thick); let y_at = |x: f32| { let p = (x / w).clamp(0.0, 1.0) * (v.len() - 1) as f32; let i = (p as usize).min(v.len() - 2); let t = p - i as f32; let t = t * t * (3.0 - 2.0 * t); let q = v[i] as f32 * (1.0 - t) + v[i + 1] as f32 * t; r.top as f32 + thick / 2.0 + h * (1.0 - q / 100.0) };
        for x in k.left..k.right { let p = (x - r.left) as f32; let (a, b) = (y_at(p - 0.5), y_at(p + 0.5)); let (lo, hi) = (a.min(b) - thick / 2.0, a.max(b) + thick / 2.0); for y in (lo as i32 - 1).max(k.top)..(hi as i32 + 2).min(k.bottom) { let v = ((y + 1) as f32 - lo).clamp(0.0, 1.0).min((hi - y as f32).clamp(0.0, 1.0)); over(self.at(x, y), c, (v * 256.0) as u32); } }
    }
    /// Text in one colour. Windows draws it white on black, and the brightness becomes the strength.
    pub unsafe fn text(&mut self, f: HFONT, t: &[u16], r: &RECT, c: u32, a: u32, how: u32) {
        let k = self.cut(r); if t.is_empty() || k.right <= k.left || k.bottom <= k.top { return; } let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; let mut p = null_mut(); let dc = CreateCompatibleDC(null_mut()); let b = CreateDIBSection(null_mut(), &i, DIB_RGB_COLORS, &mut p, null_mut(), 0); if p.is_null() { DeleteDC(dc); return; }
        let ob = SelectObject(dc, b as _); let of = SelectObject(dc, f as _); SetTextColor(dc, 0xffffff); SetBkMode(dc, TRANSPARENT as i32); let mut q = rc(0, 0, w, h); DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut q, DT_NOPREFIX | DT_END_ELLIPSIS | how); GdiFlush(); let p = p as *const u32;
        for y in k.top..k.bottom { for x in k.left..k.right { let v = *p.add(((y - r.top) * w + x - r.left) as usize) >> 8 & 255; if v > 0 { over(self.at(x, y), c, (v + (v >> 7)) * a >> 8); } } }
        SelectObject(dc, of); SelectObject(dc, ob); DeleteObject(b as _); DeleteDC(dc);
    }
    /// One line, centred up and down.
    pub unsafe fn line(&mut self, f: HFONT, t: &[u16], r: &RECT, c: u32) { self.text(f, t, r, c, 256, DT_SINGLELINE | DT_VCENTER); }
    pub unsafe fn mid(&mut self, f: HFONT, t: &[u16], r: &RECT, c: u32) { self.text(f, t, r, c, 256, DT_SINGLELINE | DT_VCENTER | DT_CENTER); }
    /// A premultiplied picture, shrunk by averaging, in the place of `r` with rounded corners.
    pub unsafe fn pic(&mut self, s: &[u32], w: i32, h: i32, r: &RECT, rad: i32, a: u32) {
        if w <= 0 || h <= 0 || s.len() < (w * h) as usize { return; } let (dw, dh) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        self.shape(r, rad as f32, |d, x, y, k| {
            let (x0, x1) = ((x - r.left) * w * 16 / dw, ((x - r.left + 1) * w * 16 / dw).max((x - r.left) * w * 16 / dw + 1)); let (y0, y1) = ((y - r.top) * h * 16 / dh, ((y - r.top + 1) * h * 16 / dh).max((y - r.top) * h * 16 / dh + 1)); let (mut p, mut q, mut m, mut n, mut t) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for j in y0 >> 4..=((y1 - 1) >> 4).min(h - 1) { let wy = (y1.min((j + 1) * 16) - y0.max(j * 16)) as u32; for i in x0 >> 4..=((x1 - 1) >> 4).min(w - 1) { let z = wy * (x1.min((i + 1) * 16) - x0.max(i * 16)) as u32; let c = *s.get_unchecked((j * w + i) as usize); p += (c >> 24) * z; q += (c >> 16 & 255) * z; m += (c >> 8 & 255) * z; n += (c & 255) * z; t += z; } }
            let t = t.max(1); over_pre(d, p / t << 24 | q / t << 16 | m / t << 8 | n / t, k * a >> 8);
        });
    }
    /// Lays another canvas of the same size on this one, inside a rounded rectangle.
    pub unsafe fn lay(&mut self, o: &Canvas, r: &RECT, rad: i32, a: u32) { let w = o.w; let p = o.px; self.shape(r, rad as f32, |d, x, y, k| over_pre(d, *p.add((y * w + x) as usize), k * a >> 8)); }
    pub unsafe fn copy(&self, to: HDC, x: i32, y: i32) { GdiFlush(); BitBlt(to, x, y, self.w, self.h, self.dc, 0, 0, SRCCOPY); }
    /// Less light: `k` of 256 stays.
    pub unsafe fn darker(&mut self, k: u32) { for c in core::slice::from_raw_parts_mut(self.px, (self.w * self.h) as usize) { *c = *c & 0xff00_0000 | (*c & 0xff00ff) * k >> 8 & 0xff00ff | ((*c >> 8 & 255) * k) & 0xff00; } }
    /// Hands over only the part `r`; the rest of the window stays as it is.
    pub unsafe fn show_part(&self, h: HWND, r: &RECT) { let (p, s, o) = (POINT { x: self.at.0, y: self.at.1 }, SIZE { cx: self.w, cy: self.h }, POINT { x: 0, y: 0 }); let b = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 }; GdiFlush(); let i = UPDATELAYEREDWINDOWINFO { cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, hdcDst: null_mut(), pptDst: &p, psize: &s, hdcSrc: self.dc, pptSrc: &o, crKey: 0, pblend: &b, dwFlags: ULW_ALPHA, prcDirty: r }; UpdateLayeredWindowIndirect(h, &i); }
    /// Hands the picture to the window. Windows keeps its own copy, so this one can go.
    pub unsafe fn show(&self, h: HWND, a: u32) {
        let (p, s, o) = (POINT { x: self.at.0, y: self.at.1 }, SIZE { cx: self.w, cy: self.h }, POINT { x: 0, y: 0 }); let b = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: a.min(255) as u8, AlphaFormat: 1 }; GdiFlush(); UpdateLayeredWindow(h, null_mut(), &p, &s, self.dc, &o, 0, &b, ULW_ALPHA);
        if cfg!(feature = "hidden-desktop-tests") && a >= 255 { let mut c = [0u16; 40]; let n = GetClassNameW(h, c.as_mut_ptr(), 40); let mut v = vec![0u8; 54]; v[0] = b'B'; v[1] = b'M'; v[10] = 54; v[14] = 40; v[18..22].copy_from_slice(&self.w.to_le_bytes()); v[22..26].copy_from_slice(&(-self.h).to_le_bytes()); v[26] = 1; v[28] = 32; v.extend_from_slice(core::slice::from_raw_parts(self.px as *const u8, (self.w * self.h * 4) as usize)); fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &cat(&[&c[..n as usize], &u(&format!("{}.bmp", self.at.0))])), &v); }
    }
}
static mut THRIFT: i32 = -1;
/// Whether to save power: no movement and slower meters. By itself while Windows' battery saver is on; `thrift` in bar.ini: 1 always, 2 never.
pub unsafe fn thrifty() -> bool {
    if THRIFT < 0 { THRIFT = crate::ini::load("bar.ini").iter().rev().find(|x| x.0 == "thrift").map_or(0, |x| num(&x.1) as i32).clamp(0, 2); } if THRIFT > 0 { return THRIFT == 1; }
    let mut b: windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS = zeroed(); windows_sys::Win32::System::Power::GetSystemPowerStatus(&mut b) != 0 && b.SystemStatusFlag == 1
}
/// The setting may have changed: look again next time.
pub unsafe fn ask_thrift() { THRIFT = -1; }
/// Whether Windows is set to show movement.
pub unsafe fn moves() -> bool { if thrifty() { return false; } let mut v = 1i32; SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut v as *mut _ as _, 0); v != 0 && !cfg!(feature = "hidden-desktop-tests") }
/// Lets the glass at `to` grow out of `from` (both within the canvas) in a fifth of a second, then shows it in full.
pub unsafe fn grow(h: HWND, c: &Canvas, from: &RECT, to: &RECT, rad: i32, blur: i32) {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64; let all = 210.0;
    if moves() { let t0 = GetTickCount64(); let mut first = true; loop {
        let t = ((GetTickCount64() - t0) as f32 / all).min(1.0); if t >= 1.0 { break; } let i = 1.0 - t; let k = 1.0 - i * i * i * i; let l = |a: i32, b: i32| a + ((b - a) as f32 * k) as i32; let r = rc(l(from.left, to.left), l(from.top, to.top), l(from.right, to.right), l(from.bottom, to.bottom));
        let mut f = Canvas::new(c.w, c.h, c.at.0, c.at.1, c.mon); let q = l((from.bottom - from.top) / 2, rad); f.glass(&r, q, blur); f.lay(c, &r, q, ((t * 2.0 - 0.5).clamp(0.0, 1.0) * 256.0) as u32); f.show(h, 255); if first { first = false; ShowWindow(h, SW_SHOWNA); } DwmFlush();
    } }
    c.show(h, 255); ShowWindow(h, SW_SHOWNA);
}
/// Fades a window out, for the moment before it closes.
pub unsafe fn fade(h: HWND) { if !moves() { return; } for a in [200u8, 140, 80, 30] { let b = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: a, AlphaFormat: 1 }; UpdateLayeredWindow(h, null_mut(), null(), null(), null_mut(), null(), 0, &b, ULW_ALPHA); DwmFlush(); } }
/// A top-level window whose picture comes from a canvas. Clicks go through wherever it is transparent.
pub unsafe fn window(class: &str, proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, active: bool) -> HWND {
    let c = uz(class); let mut wc: WNDCLASSW = zeroed(); wc.style = CS_DBLCLKS; wc.lpfnWndProc = Some(proc); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc);
    CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if active { 0 } else { WS_EX_NOACTIVATE }, c.as_ptr(), c.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), null_mut(), null())
}
/// Some icons come with plain colours beside their transparency. A colour brighter than its transparency allows gives them away.
pub fn pre(v: &mut [u32]) { if v.iter().any(|&c| { let a = c >> 24; c >> 16 & 255 > a || c >> 8 & 255 > a || c & 255 > a }) { for c in v { let a = *c >> 24; let k = a + (a >> 7); *c = a << 24 | ((*c & 0xff00ff) * k >> 8 & 0xff00ff) | ((*c >> 8 & 255) * k & 0xff00); } } }
/// Pixels of an icon, premultiplied.
pub unsafe fn of_icon(i: HICON, n: i32) -> Vec<u32> {
    let mut a = vec![0u32; (n * n) as usize]; let mut b = a.clone(); let mut h: BITMAPINFO = zeroed(); h.bmiHeader.biSize = 40; h.bmiHeader.biWidth = n; h.bmiHeader.biHeight = -n; h.bmiHeader.biPlanes = 1; h.bmiHeader.biBitCount = 32;
    // Drawn on black and on white: the difference is what is transparent, for every kind of icon.
    let dc = CreateCompatibleDC(null_mut()); let mut p = null_mut(); let bm = CreateDIBSection(null_mut(), &h, DIB_RGB_COLORS, &mut p, null_mut(), 0); if p.is_null() { DeleteDC(dc); return a; } let o = SelectObject(dc, bm as _); let s = core::slice::from_raw_parts_mut(p as *mut u32, a.len());
    for (v, c) in [(&mut a, 0u32), (&mut b, 0xffffff)] { s.fill(c); DrawIconEx(dc, 0, 0, i, n, n, 0, null_mut(), DI_NORMAL); GdiFlush(); v.copy_from_slice(s); } SelectObject(dc, o); DeleteObject(bm as _); DeleteDC(dc);
    for (x, y) in a.iter_mut().zip(b) { let al = 255 - ((y >> 8 & 255) as i32 - (*x >> 8 & 255) as i32).clamp(0, 255) as u32; *x = al << 24 | *x & 0xffffff; } a
}
