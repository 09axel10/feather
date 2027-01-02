//! Records a part of the screen as a GIF: ten pictures a second, written to the file while it runs, so a long one takes no more memory than a
//! short one. Only what has changed since the last picture is stored, with up to 255 colours of its own each time.
use crate::{bar::{fill, rc, text}, glass::{font, pal}, rt::*, shot::dib};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, Storage::FileSystem::*, System::{LibraryLoader::GetModuleHandleW, SystemInformation::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

/// The picture that says: as it was before.
const SAME: u8 = 255;
/// Hundredths of a second between two pictures, and how long a recording may get.
const STEP: u64 = 10;
const MOST: u64 = 10 * 60_000;

/// Puts `px` into the way GIF packs its numbers. `bits`: of each number in `px`.
fn pack(px: &[u8], out: &mut Vec<u8>) {
    const BITS: u32 = 8; const SIZE: usize = 1 << 14; let clear = 1u32 << BITS; out.push(BITS as u8); let mut block: Vec<u8> = Vec::with_capacity(256); let (mut acc, mut k) = (0u32, 0u32);
    let mut put = |c: u32, n: u32, end: bool, out: &mut Vec<u8>| { acc |= c << k; k += n; while k >= 8 || end && k > 0 { block.push(acc as u8); acc >>= 8; k = k.saturating_sub(8); if block.len() == 255 { out.push(255); out.append(&mut block); } } if end && !block.is_empty() { out.push(block.len() as u8); out.append(&mut block); } };
    // What was seen before, by the number of its beginning and the next value. 0: free.
    let mut seen = vec![(0u32, 0u16); SIZE]; let (mut next, mut n) = (clear + 2, BITS + 1); put(clear, n, false, out); let Some((&first, rest)) = px.split_first() else { put(clear + 1, n, true, out); return }; let mut cur = first as u32;
    for &c in rest {
        let key = (cur << 8 | c as u32) + 1; let mut i = (key.wrapping_mul(0x9E37_79B1) >> 18) as usize; while seen[i].0 != 0 && seen[i].0 != key { i = (i + 1) & (SIZE - 1); }
        if seen[i].0 == key { cur = seen[i].1 as u32; continue; } put(cur, n, false, out); cur = c as u32;
        if next < 4096 { seen[i] = (key, next as u16); if next == 1 << n { n += 1; } next += 1; } else { put(clear, n, false, out); seen.fill((0, 0)); next = clear + 2; n = BITS + 1; }
    }
    put(cur, n, false, out); if next == 1 << n && n < 12 { n += 1; } put(clear + 1, n, true, out);
}
/// Up to 255 colours that stand for all in `v`, and for each of the 32768 steps of colour which one.
fn colours(v: &[u32], keep: impl Fn(usize) -> bool) -> (Vec<u32>, Vec<u8>) {
    let five = |c: u32| ((c >> 9 & 0x7c00) | (c >> 6 & 0x3e0) | (c >> 3 & 31)) as usize; let mut sum = vec![[0u32; 4]; 32768]; for (i, &c) in v.iter().enumerate() { if keep(i) { let s = &mut sum[five(c)]; if s[3] < 1 << 23 { s[0] += c >> 16 & 255; s[1] += c >> 8 & 255; s[2] += c & 255; s[3] += 1; } } }
    let mut used: Vec<u16> = (0..32768).filter(|&i| sum[i].iter().any(|&x| x != 0)).map(|i| i as u16).collect(); let part = |i: u16, k: usize| (i >> [10, 5, 0][k] & 31) as i32;
    // The box with the most dots and the widest spread is cut in two, until there are enough.
    let wide = |b: &[u16]| { let (mut w, mut at) = (0, 0); for k in 0..3 { let (l, h) = b.iter().fold((31, 0), |(l, h), &i| (part(i, k).min(l), part(i, k).max(h))); if h - l > w { w = h - l; at = k; } } (w, at, b.iter().map(|&i| sum[i as usize][3] as u64).sum::<u64>()) };
    let mut boxes = vec![(0, used.len(), wide(&used))]; while boxes.len() < 255 {
        let Some(i) = (0..boxes.len()).filter(|&i| boxes[i].2.0 > 0).max_by_key(|&i| { let w = boxes[i].2; (w.0 as u64 * w.0 as u64) * (64 - (w.2 + 1).leading_zeros() as u64) }) else { break }; let (a, z, (_, k, all)) = boxes[i]; let b = &mut used[a..z]; b.sort_unstable_by_key(|&i| part(i, k));
        let (mut n, mut m) = (0u64, 1); for (j, &c) in b.iter().enumerate() { n += sum[c as usize][3] as u64; if n * 2 >= all { m = (j + 1).min(b.len() - 1); break; } } let m = a + m; boxes[i] = (a, m, wide(&used[a..m])); boxes.push((m, z, wide(&used[m..z])));
    }
    let mut map = vec![0u8; 32768]; let mut pal = vec![]; for (n, &(a, z, _)) in boxes.iter().enumerate() { let mut t = [0u64; 4]; for &i in &used[a..z] { map[i as usize] = n as u8; for k in 0..4 { t[k] += sum[i as usize][k] as u64; } } let q = t[3].max(1); pal.push(((t[0] + q / 2) / q << 16 | (t[1] + q / 2) / q << 8 | (t[2] + q / 2) / q) as u32); } (pal, map)
}
pub struct Gif { w: usize, h: usize, old: Vec<u32>, /// The last picture, not written yet: how long it is shown is only known when the next one comes.
    wait: Vec<u8>, since: u64 }
impl Gif {
    pub fn new(w: usize, h: usize) -> (Gif, Vec<u8>) {
        let mut o = b"GIF89a".to_vec(); o.extend((w as u16).to_le_bytes()); o.extend((h as u16).to_le_bytes()); o.extend([0x70, 0, 0]); o.extend([0x21, 0xFF, 11]); o.extend(b"NETSCAPE2.0"); o.extend([3, 1, 0, 0, 0]); (Gif { w, h, old: vec![], wait: vec![], since: 0 }, o)
    }
    /// The waiting picture with its time; `now` in hundredths of a second.
    pub fn flush(&mut self, now: u64) -> Vec<u8> { let d = (now - self.since).clamp(2, 65535) as u16; if self.wait.len() > 6 { self.wait[4..6].copy_from_slice(&d.to_le_bytes()); } self.since = now; core::mem::take(&mut self.wait) }
    /// The next picture. Gives back what can be written now.
    pub fn add(&mut self, px: &[u32], now: u64) -> Vec<u8> {
        let (w, h) = (self.w, self.h); let first = self.old.is_empty(); let (mut l, mut r, mut t, mut b) = (w, 0, h, 0);
        if first { (l, r, t, b) = (0, w, 0, h); } else { for y in 0..h { let (n, o) = (&px[y * w..(y + 1) * w], &self.old[y * w..(y + 1) * w]); if n == o { continue; } t = t.min(y); b = y + 1; l = l.min(n.iter().zip(o).position(|(a, b)| a != b).unwrap_or(w)); r = r.max(n.iter().zip(o).rposition(|(a, b)| a != b).map_or(0, |x| x + 1)); } if b == 0 { return vec![]; } }
        let out = self.flush(now); let (cw, ch) = (r - l, b - t); let (mut cut, mut new) = (Vec::with_capacity(cw * ch), Vec::with_capacity(cw * ch)); for y in t..b { for x in l..r { let i = y * w + x; cut.push(px[i]); new.push(first || px[i] != self.old[i]); } }
        let (pal, map) = colours(&cut, |i| new[i]); let five = |c: u32| ((c >> 9 & 0x7c00) | (c >> 6 & 0x3e0) | (c >> 3 & 31)) as usize; let dots: Vec<u8> = cut.iter().zip(&new).map(|(&c, &n)| if n { map[five(c)] } else { SAME }).collect();
        let o = &mut self.wait; o.extend([0x21, 0xF9, 4, 0x05, 0, 0, SAME, 0, 0x2C]); for v in [l, t, cw, ch] { o.extend((v as u16).to_le_bytes()); } o.push(0x87); for i in 0..256 { let c = pal.get(i).copied().unwrap_or(0); o.extend([(c >> 16) as u8, (c >> 8) as u8, c as u8]); } pack(&dots, o); o.push(0);
        if first { self.old = px.to_vec(); } else { for y in t..b { self.old[y * w + l..y * w + r].copy_from_slice(&px[y * w + l..y * w + r]); } } out
    }
}

/// `div`: 1, or 2 for very large areas, which are recorded at half their size.
struct Rec { h: HWND, edge: HWND, f: HANDLE, path: W, gif: Gif, at: RECT, div: i32, dc: HDC, px: *mut u32, t0: u64, bad: bool, hot: bool, size: u64 }
static mut R: *mut Rec = null_mut();
unsafe fn write(r: &mut Rec, b: &[u8]) { let mut n = 0; if !b.is_empty() && (WriteFile(r.f, b.as_ptr(), b.len() as u32, &mut n, null_mut()) == 0 || n as usize != b.len()) { r.bad = true; } r.size += b.len() as u64; }
unsafe fn look(r: &mut Rec) {
    let (w, h) = (r.gif.w as i32, r.gif.h as i32); let sc = GetDC(null_mut());
    if r.div == 1 { BitBlt(r.dc, 0, 0, w, h, sc, r.at.left, r.at.top, SRCCOPY | CAPTUREBLT); } else { SetStretchBltMode(r.dc, HALFTONE); StretchBlt(r.dc, 0, 0, w, h, sc, r.at.left, r.at.top, w * r.div, h * r.div, SRCCOPY | CAPTUREBLT); } ReleaseDC(null_mut(), sc);
    // The pointer is not part of the screen's picture.
    let mut c: CURSORINFO = zeroed(); c.cbSize = size_of::<CURSORINFO>() as u32; if GetCursorInfo(&mut c) != 0 && c.flags & 1 != 0 { let mut i: ICONINFO = zeroed(); if GetIconInfo(c.hCursor, &mut i) != 0 { DeleteObject(i.hbmMask as _); DeleteObject(i.hbmColor as _); } let k = if r.div == 1 { 0 } else { GetSystemMetrics(SM_CXCURSOR) / r.div }; DrawIconEx(r.dc, (c.ptScreenPos.x - r.at.left - i.xHotspot as i32) / r.div, (c.ptScreenPos.y - r.at.top - i.yHotspot as i32) / r.div, c.hCursor, k, k, 0, null_mut(), DI_NORMAL); }
    // Tests have no screen to record: a field that moves, and rests in between.
    if cfg!(feature = "hidden-desktop-tests") { static mut N: i32 = 0; N += 1; let n = (N / 3 * 2).min(40); fill(r.dc, rc(0, 0, w, h), 0xffffff); for x in 0..w { fill(r.dc, rc(x, 0, x + 1, 10), (x * 255 / w) as u32); } fill(r.dc, rc(20 + n, 30, 50 + n, 50), 0x2040e0); if !env("FEATHER_NOISE").is_empty() { let mut x = N as u32 * 7919 + 1; for i in 0..(w * h) as usize { x ^= x << 13; x ^= x >> 17; x ^= x << 5; *r.px.add(i) = x; } } }
    GdiFlush(); let v = core::slice::from_raw_parts_mut(r.px, (w * h) as usize); for c in v.iter_mut() { *c &= 0xffffff; } let now = (GetTickCount64() - r.t0) / 10; let b = r.gif.add(v, now); write(r, &b);
}
unsafe fn stop(r: &mut Rec) {
    KillTimer(r.h, 1); let b = r.gif.flush((GetTickCount64() - r.t0) / 10); write(r, &b); write(r, &[0x3B]); CloseHandle(r.f); if r.bad { DeleteFileW(z(&r.path).as_ptr()); MessageBoxW(null_mut(), uz("The recording could not be written. Is the drive full?").as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND); return; }
    if !cfg!(feature = "hidden-desktop-tests") { crate::ui::clip_put(r.h, &[r.path.clone()], false); } let b = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !b.is_null() { PostMessageW(b, crate::bar::WM_SAY, 8, 0); }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if R.is_null() || h != (*R).h { if m == WM_PAINT { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c = zeroed(); GetClientRect(h, &mut c); fill(dc, c, 0x3c3cf0); EndPaint(h, &ps); return 0; } return DefWindowProcW(h, m, w, l); } let r = &mut *R;
    match m {
        WM_TIMER => { look(r); InvalidateRect(h, null(), 0); if r.bad || r.size > 1 << 30 || GetTickCount64() - r.t0 > MOST { DestroyWindow(h); } }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let mut c: RECT = zeroed(); GetClientRect(h, &mut c); let (b, _) = dib(c.right, c.bottom); let p = |v: i32| v * c.bottom / 34; let s = (GetTickCount64() - r.t0) / 1000; fill(b, c, if r.hot { 0x35302c } else { 0x1b1311 });
            text(b, font(p(11), 0), &[0xE91F], rc(p(12), 0, p(28), c.bottom), 0x3c3cf0, DT_SINGLELINE | DT_VCENTER); text(b, font(p(13), 600), &u(&format!("{}:{:02}   {}", s / 60, s % 60, size_text(r.size))), rc(p(32), 0, p(150), c.bottom), 0xffffff, DT_SINGLELINE | DT_VCENTER); text(b, font(p(13), 600), &u("Stop"), rc(p(150), 0, c.right - p(14), c.bottom), pal().accent.swap_bytes() >> 8, DT_SINGLELINE | DT_VCENTER | DT_RIGHT);
            BitBlt(dc, 0, 0, c.right, c.bottom, b, 0, 0, SRCCOPY); let o = GetCurrentObject(b, OBJ_BITMAP as u32); DeleteDC(b); DeleteObject(o); EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1, WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize, WM_LBUTTONUP | WM_RBUTTONUP | WM_CLOSE => { DestroyWindow(h); }
        WM_MOUSEMOVE => if !r.hot { r.hot = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); }, 0x2A3 => r.hot = false,
        WM_DESTROY => { stop(r); PostQuitMessage(0); } _ => return DefWindowProcW(h, m, w, l),
    } 0
}
/// A recording that runs already is ended instead.
pub unsafe fn running() -> bool { let h = FindWindowW(uz("FeatherRec").as_ptr(), null()); !h.is_null() && PostMessageW(h, WM_CLOSE, 0, 0) != 0 }
/// `r`: the area, in the screen's coordinates.
pub unsafe fn run(r: RECT) {
    let (w, h) = (r.right - r.left, r.bottom - r.top); if w < 8 || h < 8 { return; } let div = if w as i64 * h as i64 > 2_100_000 { 2 } else { 1 }; let (gw, gh) = (w / div, h / div); let dir = crate::shot::folder(); let mut t = zeroed(); GetLocalTime(&mut t);
    let path = join(&dir, &u(&format!("Recording {:04}-{:02}-{:02} {:02}{:02}{:02}.gif", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond))); CreateDirectoryW(z(&dir).as_ptr(), null()); let f = CreateFileW(lp(&path).as_ptr(), GENERIC_WRITE | 0x10000, FILE_SHARE_READ, null(), CREATE_NEW, FILE_ATTRIBUTE_NORMAL, null_mut()); if f == INVALID_HANDLE_VALUE { MessageBoxW(null_mut(), z(&crate::ui::error_text(GetLastError())).as_ptr(), uz("Feather").as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND); return; }
    let c = uz("FeatherRec"); let e = uz("FeatherRecEdge"); let hi = GetModuleHandleW(null()); for (n, cur) in [(&c, IDC_HAND), (&e, IDC_ARROW)] { let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.hInstance = hi; wc.lpszClassName = n.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), cur); RegisterClassW(&wc); }
    let style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE; let b = 2; let edge = CreateWindowExW(style | WS_EX_TRANSPARENT | WS_EX_LAYERED, e.as_ptr(), null(), WS_POPUP, r.left - b, r.top - b, w + 2 * b, h + 2 * b, null_mut(), null_mut(), hi, null()); SetLayeredWindowAttributes(edge, 0, 255, LWA_ALPHA);
    let (o, i) = (CreateRectRgn(0, 0, w + 2 * b, h + 2 * b), CreateRectRgn(b, b, w + b, h + b)); CombineRgn(o, o, i, RGN_DIFF); DeleteObject(i as _); SetWindowRgn(edge, o, 0);
    let mut m: MONITORINFO = zeroed(); m.cbSize = size_of::<MONITORINFO>() as u32; GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut m); let s = m.rcMonitor;
    let win = CreateWindowExW(style, c.as_ptr(), uz("Recording").as_ptr(), WS_POPUP, r.left, r.top, 10, 10, null_mut(), null_mut(), hi, null()); let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(win).max(96) as i32; let (ww, wh) = (210 * dpi / 96, 34 * dpi / 96);
    // Below the area, above it, or at its bottom if it fills the screen.
    let y = if r.bottom + 8 + wh <= s.bottom { r.bottom + 8 } else if r.top - 8 - wh >= s.top { r.top - 8 - wh } else { r.bottom - wh - 16 }; SetWindowPos(win, null_mut(), ((r.left + r.right - ww) / 2).clamp(s.left, (s.right - ww).max(s.left)), y, ww, wh, SWP_NOACTIVATE | SWP_NOZORDER); let v = 2i32; windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(win, 33, &v as *const _ as _, 4);
    // Neither of the two is in the recording, even inside the area.
    if !cfg!(feature = "hidden-desktop-tests") { for h in [win, edge] { SetWindowDisplayAffinity(h, 0x11); } } let (dc, px) = dib(gw, gh); let (gif, head) = Gif::new(gw as usize, gh as usize);
    R = Box::into_raw(Box::new(Rec { h: win, edge, f, path, gif, at: r, div, dc, px, t0: GetTickCount64(), bad: px.is_null(), hot: false, size: 0 })); let q = &mut *R; write(q, &head); if !q.bad { look(q); } ShowWindow(edge, SW_SHOWNA); ShowWindow(win, SW_SHOWNA); SetTimer(win, 1, STEP as u32 * 10, None);
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { DispatchMessageW(&m); } DestroyWindow(q.edge);
}
