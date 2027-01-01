//! Desktop for shell mode: wallpaper and icons, in its own small process.
use crate::{arc, icons, bar::{fill, rc, text}, cmd, fs, helper::{self, WM_HELPER}, rt::*, shell, theme, ui};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, Storage::FileSystem::*, System::{LibraryLoader::*, Ole::*, Threading::*}, UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

struct Item { path: W, name: W, bmp: HBITMAP, r: RECT, sel: bool }
struct St { h: HWND, items: Vec<Item>, dpi: i32, font: HFONT, back: HBITMAP, down: Option<POINT>, band: Option<RECT>, drag: bool, prim: RECT }
static mut ST: *mut St = null_mut();
fn st() -> &'static mut St { unsafe { &mut *ST } }
fn px(v: i32) -> i32 { v * st().dpi / 96 }
const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
const T_LOAD: usize = 1;
const T_FREE: usize = 2;
const T_SCREEN: usize = 3;
fn is_bin(p: &[u16]) -> bool { eqi(p, &u(BIN)) }
/// Read directly: asking the shell would load all of it for this one path.
fn mine() -> W {
    let mut b = [0u16; 520]; let mut n = 1040; use windows_sys::Win32::System::Registry::*;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, uz("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders").as_ptr(), uz("Desktop").as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n) == 0 };
    let d = cut(&b); if ok && d.len() > 2 && unsafe { GetFileAttributesW(lp(d).as_ptr()) } != INVALID_FILE_ATTRIBUTES { d.to_vec() } else { asked() }
}
fn asked() -> W { let mut b: *mut u16 = null_mut(); unsafe { if SHGetKnownFolderPath(&FOLDERID_Desktop, 0, null_mut(), &mut b) < 0 { return join(&env("USERPROFILE"), &u("Desktop")); } let w = from_ptr(b); windows_sys::Win32::System::Com::CoTaskMemFree(b as _); w } }
fn shared() -> W { join(&env("PUBLIC"), &u("Desktop")) }

unsafe fn load() {
    let s = st(); let old = core::mem::take(&mut s.items); let mut v: Vec<(bool, W)> = vec![(true, u(BIN))];
    for d in [mine(), shared()] { let mut k = vec![]; fs::each(&d, |n, a, _, _, _| { if a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0 { k.push((a & fs::DIR != 0, join(&d, n))); } true }); v.append(&mut k); }
    v[1..].sort_by(|a, b| b.0.cmp(&a.0).then_with(|| fs::natcmp(base(&a.1), base(&b.1))));
    let mut old = old; let new: Vec<W> = v.iter().map(|i| &i.1).filter(|p| !old.iter().any(|o| o.path == **p)).cloned().collect(); let mut got = icons::fetch(&new, px(48), icons::ICON).into_iter();
    for (_, p) in v {
        if let Some(i) = old.iter().position(|o| o.path == p) { let o = old.swap_remove(i); s.items.push(o); continue; }
        let bmp = got.next().map_or(null_mut(), |g| g.bitmap());
        let e = ext(&p); let name = if is_bin(&p) { u("Recycle Bin") } else { let n = base(&p); if is(e, "lnk") || is(e, "url") { n[..n.len() - 4].to_vec() } else { n.to_vec() } };
        s.items.push(Item { path: p, name, bmp, r: zeroed(), sel: false });
    }
    for o in old { DeleteObject(o.bmp as _); } place();
}
unsafe fn place() {
    let s = st(); let (w, h) = (px(84), px(100)); let a = s.prim; let (mut x, mut y) = (a.left + px(6), a.top + px(6));
    for i in &mut s.items { if y + h > a.bottom { y = a.top + px(6); x += w; } i.r = rc(x, y, x + w, y + h); y += h; } InvalidateRect(s.h, null(), 0);
}
/// Work area of the main monitor in window coordinates, and the window over all monitors.
unsafe fn screens() {
    let s = st(); let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN)); SetWindowPos(s.h, HWND_BOTTOM, x, y, GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN), SWP_NOACTIVATE);
    let mut r: RECT = zeroed(); SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as _, 0); OffsetRect(&mut r, -x, -y); s.prim = r; free(); place();
}
unsafe fn free() { let s = st(); if !s.back.is_null() { DeleteObject(s.back as _); s.back = null_mut(); } }

/// Draws the wallpaper with GDI+, which is loaded only for this moment.
unsafe fn wallpaper(dc: HDC) {
    let mut c: RECT = zeroed(); GetClientRect(st().h, &mut c); fill(dc, c, GetSysColor(COLOR_DESKTOP));
    let mut b = [0u16; 512]; SystemParametersInfoW(SPI_GETDESKWALLPAPER, 512, b.as_mut_ptr() as _, 0); if b[0] == 0 { return; }
    // The original picture may be gone; Windows keeps a copy of what it shows.
    if GetFileAttributesW(b.as_ptr()) == INVALID_FILE_ATTRIBUTES { let c = z(&join(&env("APPDATA"), &u("Microsoft\\Windows\\Themes\\TranscodedWallpaper"))); if c.len() < 512 { b[..c.len()].copy_from_slice(&c); } }
    let m = LoadLibraryExW(uz("gdiplus.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32); if m.is_null() { return; }
    macro_rules! f { ($n:literal, $t:ty) => { match GetProcAddress(m, concat!($n, "\0").as_ptr()) { Some(p) => core::mem::transmute::<_, $t>(p), None => return } }; }
    let up = f!("GdiplusStartup", unsafe extern "system" fn(*mut usize, *const [usize; 3], *mut c_void) -> i32); let down = f!("GdiplusShutdown", unsafe extern "system" fn(usize)); let open = f!("GdipLoadImageFromFile", unsafe extern "system" fn(*const u16, *mut P) -> i32);
    let size = f!("GdipGetImageDimension", unsafe extern "system" fn(P, *mut f32, *mut f32) -> i32); let from = f!("GdipCreateFromHDC", unsafe extern "system" fn(HDC, *mut P) -> i32); let mode = f!("GdipSetInterpolationMode", unsafe extern "system" fn(P, i32) -> i32);
    let clip = f!("GdipSetClipRectI", unsafe extern "system" fn(P, i32, i32, i32, i32, i32) -> i32); let draw = f!("GdipDrawImageRectI", unsafe extern "system" fn(P, P, i32, i32, i32, i32) -> i32); let (drop_i, drop_g) = (f!("GdipDisposeImage", unsafe extern "system" fn(P) -> i32), f!("GdipDeleteGraphics", unsafe extern "system" fn(P) -> i32));
    let mut t = 0; if up(&mut t, &[1, 0, 0], null_mut()) != 0 { return; } let (mut img, mut g) = (null_mut(), null_mut()); let (mut w, mut h) = (0f32, 0f32);
    if open(b.as_ptr(), &mut img) == 0 && size(img, &mut w, &mut h) == 0 && w > 0.0 && h > 0.0 && from(dc, &mut g) == 0 {
        mode(g, 7); let style = crate::shellreg::wallpaper_style(); let (ox, oy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN)); let mut mons: Vec<RECT> = vec![];
        unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> i32 { (*(l as *mut Vec<RECT>)).push(*r); 1 }
        if style == 22 { mons.push(rc(ox, oy, ox + c.right, oy + c.bottom)); } else { EnumDisplayMonitors(null_mut(), null(), Some(each), &mut mons as *mut _ as isize); }
        for r in mons {
            let (mw, mh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32); let k = match style { 0 => 1.0, 6 => (mw / w).min(mh / h), _ => (mw / w).max(mh / h) }; let (dw, dh) = if style == 2 { (mw as i32, mh as i32) } else { ((w * k + 0.5) as i32, (h * k + 0.5) as i32) };
            let (l, t) = (r.left - ox, r.top - oy); clip(g, l, t, mw as i32, mh as i32, 0); draw(g, img, l + (mw as i32 - dw) / 2, t + (mh as i32 - dh) / 2, dw, dh);
        }
        drop_g(g);
    }
    if !img.is_null() { drop_i(img); } down(t); FreeLibrary(m);
}
unsafe fn paint(dc: HDC, mem: HDC, clip: &RECT) {
    let s = st(); let pic = CreateCompatibleDC(dc);
    for i in &s.items {
        let r = i.r; if r.right < clip.left || r.left > clip.right || r.bottom < clip.top || r.top > clip.bottom { continue; }
        let blend = |b: HBITMAP, x: i32, y: i32, w: i32, h: i32, sw: i32, sh: i32, a: u8, f: u8| { let o = SelectObject(pic, b as _); AlphaBlend(mem, x, y, w, h, pic, 0, 0, sw, sh, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: a, AlphaFormat: f }); SelectObject(pic, o); };
        if i.sel { let b = CreateCompatibleBitmap(dc, 1, 1); let o = SelectObject(pic, b as _); SetPixel(pic, 0, 0, GetSysColor(COLOR_HIGHLIGHT)); SelectObject(pic, o); blend(b, r.left + 1, r.top + 1, r.right - r.left - 2, r.bottom - r.top - 2, 1, 1, 110, 0); DeleteObject(b as _); }
        if !i.bmp.is_null() { let mut b: BITMAP = zeroed(); GetObjectW(i.bmp as _, size_of::<BITMAP>() as i32, &mut b as *mut _ as _); let z = px(48); blend(i.bmp, (r.left + r.right - z) / 2, r.top + px(6), z, z, b.bmWidth, b.bmHeight, 255, 1); }
        let t = rc(r.left + px(3), r.top + px(58), r.right - px(3), r.bottom - px(4)); let f = DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL;
        for (dx, dy) in [(1, 1), (0, 1), (1, 0), (-1, 0), (0, -1)] { text(mem, s.font, &i.name, rc(t.left + dx, t.top + dy, t.right + dx, t.bottom + dy), 0, f); } text(mem, s.font, &i.name, t, 0xffffff, f);
    }
    DeleteDC(pic); if let Some(b) = &s.band { DrawFocusRect(mem, b); }
}
fn picked() -> Vec<W> { st().items.iter().filter(|i| i.sel).map(|i| i.path.clone()).collect() }
fn files() -> Vec<W> { picked().into_iter().filter(|p| !is_bin(p)).collect() }
fn at(x: i32, y: i32) -> Option<usize> { st().items.iter().position(|i| x >= i.r.left && x < i.r.right && y >= i.r.top && y < i.r.bottom) }
unsafe fn open() { let v = picked(); if v.is_empty() { return; } helper::run(st().h, "open", &v.into_iter().map(|p| if is_bin(&p) { u("shell:RecycleBinFolder") } else { p }).collect::<Vec<_>>()); }
unsafe fn redraw(r: &RECT) { InvalidateRect(st().h, r, 0); }
unsafe fn only(k: Option<usize>) { for (n, i) in st().items.iter_mut().enumerate() { let s = Some(n) == k; if i.sel != s { i.sel = s; redraw(&i.r); } } }

unsafe fn command(id: u32) {
    let h = st().h; let f = files(); let d = mine();
    let on = |verb: &str| { if !f.is_empty() { helper::run(h, verb, &f); } };
    match id {
        cmd::COPY | cmd::CUT => { ui::clip_put(h, &f, id == cmd::CUT); }
        cmd::PASTE => { let (v, cut) = ui::clip_get(h); if !v.is_empty() { let mut a = vec![d]; a.extend(v); helper::run(h, if cut { "move" } else { "copy" }, &a); } }
        cmd::DELETE => on("delete"), cmd::PURGE => on("purge"), cmd::ZIP => on("zip"), cmd::UNZIP => on("unzip"), cmd::UNZIPHERE => on("unziphere"), cmd::HASH => on("hash"), cmd::PROPS => on("props"),
        cmd::PACK..=cmd::PACK5 => on(&format!("pack {}", arc::WRITE[(id - cmd::PACK) as usize].1)),
        cmd::COPYPATH => { let mut t = vec![]; for p in &f { if !t.is_empty() { t.extend([13, 10]); } t.extend_from_slice(p); } ui::clip_text(h, &t); }
        cmd::NEWDIR => { CreateDirectoryW(lp(&helper::unique(&d, &u("New folder"), "")).as_ptr(), null()); }
        cmd::TERM => { helper::run(h, "term", &[d]); }
        cmd::RENAME => if let [p] = &f[..] { let e = ext(p); let hide = is(e, "lnk") || is(e, "url"); let n = base(p); let n = if hide { &n[..n.len() - 4] } else { n }; if let Some(mut t) = arc::ask("Rename", "New name:", Some(n)) { if hide { t.push(46); t.extend_from_slice(e); } if !t.iter().any(|c| *c < 32 || "\\/:*?\"<>|".encode_utf16().any(|b| b == *c)) && t != base(p) { helper::run(h, "rename", &[p.clone(), t]); } } },
        cmd::OPENTAB => open(), cmd::SELALL => { for i in &mut st().items { i.sel = true; } InvalidateRect(h, null(), 0); }
        cmd::REFRESH => { for i in core::mem::take(&mut st().items) { DeleteObject(i.bmp as _); } load(); }
        _ => {}
    }
}
unsafe fn menu(k: Option<usize>) {
    let s = st(); let mut p = zeroed(); GetCursorPos(&mut p); let dark = u(if theme::system_dark() { "1" } else { "0" }); let mut a = vec![u(&format!("{}", p.x)), u(&format!("{}", p.y)), dark];
    match k {
        None => { only(None); a.push(mine()); helper::run(s.h, "bgmenu", &a); }
        Some(i) => { if !s.items[i].sel { only(Some(i)); } let first = parent(&s.items[i].path); let bin = is_bin(&s.items[i].path); a.extend(picked().into_iter().filter(|p| is_bin(p) == bin && (bin || eqi(&parent(p), &first)))); helper::run(s.h, "menu", &a); }
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if ST.is_null() || st().h.is_null() { return DefWindowProcW(h, m, w, l); } let s = st(); let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32); let ctrl = GetKeyState(17) < 0;
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let r = ps.rcPaint; let (bw, bh) = (r.right - r.left, r.bottom - r.top);
            if bw > 0 && bh > 0 {
                let mem = CreateCompatibleDC(dc);
                // The scaled wallpaper is kept only while things are changing.
                if s.back.is_null() { let mut c: RECT = zeroed(); GetClientRect(h, &mut c); s.back = CreateCompatibleBitmap(dc, c.right, c.bottom); let o = SelectObject(mem, s.back as _); wallpaper(mem); SelectObject(mem, o); }
                let out = CreateCompatibleDC(dc); let b = CreateCompatibleBitmap(dc, bw, bh); let (o1, o2) = (SelectObject(mem, s.back as _), SelectObject(out, b as _)); SetViewportOrgEx(out, -r.left, -r.top, null_mut());
                BitBlt(out, r.left, r.top, bw, bh, mem, r.left, r.top, SRCCOPY); paint(dc, out, &r); BitBlt(dc, r.left, r.top, bw, bh, out, r.left, r.top, SRCCOPY); SelectObject(mem, o1); SelectObject(out, o2); DeleteObject(b as _); DeleteDC(out); DeleteDC(mem);
            }
            EndPaint(h, &ps); SetTimer(h, T_FREE, 8000, None);
        }
        WM_ERASEBKGND => return 1,
        WM_WINDOWPOSCHANGING => { (*(l as *mut WINDOWPOS)).hwndInsertAfter = HWND_BOTTOM; }
        WM_LBUTTONDOWN => { SetFocus(h); let k = at(x, y); match k { Some(i) if ctrl => { s.items[i].sel = !s.items[i].sel; redraw(&s.items[i].r); } Some(i) => { if !s.items[i].sel { only(k); } } None => if !ctrl { only(None); } } s.down = Some(POINT { x, y }); s.drag = k.is_some(); SetCapture(h); }
        WM_MOUSEMOVE => if let Some(d) = s.down {
            if (x - d.x).abs() < 5 && (y - d.y).abs() < 5 && s.band.is_none() { return 0; }
            if s.drag { s.down = None; ReleaseCapture(); let f = files(); if !f.is_empty() { let p = parent(&f[0]); let same = f.iter().all(|x| eqi(&parent(x), &p)); OleInitialize(null()); let o = helper::ui_object(h, &f, &helper::IID_DATA, !same); if !o.is_null() { let mut e = 0; SHDoDragDrop(h, o as _, null_mut(), DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut e); release(o); } } return 0; }
            let b = rc(d.x.min(x), d.y.min(y), d.x.max(x), d.y.max(y)); if let Some(o) = s.band.replace(b) { redraw(&rc(o.left - 1, o.top - 1, o.right + 1, o.bottom + 1)); } redraw(&b);
            for i in &mut s.items { let hit = i.r.left < b.right && i.r.right > b.left && i.r.top < b.bottom && i.r.bottom > b.top; if hit != i.sel { i.sel = hit; redraw(&i.r); } }
        },
        WM_LBUTTONUP => { let was = s.band.take(); if s.down.take().is_some() { ReleaseCapture(); if was.is_none() && !ctrl { only(at(x, y)); } } if let Some(o) = was { redraw(&rc(o.left - 1, o.top - 1, o.right + 1, o.bottom + 1)); } }
        WM_LBUTTONDBLCLK => if at(x, y).is_some() { s.down = None; open(); },
        WM_RBUTTONUP => { SetFocus(h); menu(at(x, y)); }
        WM_KEYDOWN => match w as u16 { VK_RETURN => open(), VK_DELETE => command(if GetKeyState(16) < 0 { cmd::PURGE } else { cmd::DELETE }), VK_F2 => command(cmd::RENAME), VK_F5 => command(cmd::REFRESH), 65 if ctrl => command(cmd::SELALL), 67 if ctrl => command(cmd::COPY), 88 if ctrl => command(cmd::CUT), 86 if ctrl => command(cmd::PASTE), _ => {} },
        WM_HELPER => if w == 0 { SetTimer(h, T_LOAD, 100, None); } else { command(w as u32); },
        WM_DROPFILES => { let f: Vec<W> = ui::dropped(w as _).into_iter().filter(|f| !eqi(&parent(f), &mine())).collect(); DragFinish(w as _); if !f.is_empty() { let mv = GetAsyncKeyState(16) < 0; let mut a = vec![mine()]; a.extend(f); helper::run(h, if mv { "move" } else { "copy" }, &a); } }
        WM_CHANGED => { SetTimer(h, T_LOAD, 250, None); }
        WM_TIMER => { KillTimer(h, w); match w { T_LOAD => load(), T_FREE => free(), T_SCREEN => screens(), _ => {} } }
        WM_DISPLAYCHANGE => { SetTimer(h, T_SCREEN, 600, None); }
        WM_SETTINGCHANGE => match w as u32 { SPI_SETDESKWALLPAPER => { free(); InvalidateRect(h, null(), 0); } SPI_SETWORKAREA => { SetTimer(h, T_SCREEN, 300, None); } _ => {} },
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
const WM_CHANGED: u32 = WM_APP + 1;
fn watch(h: usize, d: W) {
    spawn(move || unsafe {
        let c = FindFirstChangeNotificationW(z(&d).as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES); if c == INVALID_HANDLE_VALUE { return; }
        while WaitForSingleObject(c, INFINITE) == 0 { PostMessageW(h as HWND, WM_CHANGED, 0, 0); Sleep(200); if FindNextChangeNotification(c) == 0 { break; } }
    });
}
pub unsafe fn run() {
    let c = uz("FeatherDesktop"); if !FindWindowW(c.as_ptr(), null()).is_null() { return; }
    let mut wc: WNDCLASSW = zeroed(); wc.style = CS_DBLCLKS; wc.lpfnWndProc = Some(proc); wc.hInstance = GetModuleHandleW(null()); wc.lpszClassName = c.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc);
    let dpi = GetDpiForSystem() as i32; let font = CreateFontW(-12 * dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz("Segoe UI").as_ptr());
    ST = Box::into_raw(Box::new(St { h: null_mut(), items: vec![], dpi, font, back: null_mut(), down: None, band: None, drag: false, prim: zeroed() }));
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_ACCEPTFILES, c.as_ptr(), uz("Desktop").as_ptr(), WS_POPUP, 0, 0, 100, 100, null_mut(), null_mut(), null_mut(), null()); if h.is_null() { return; }
    st().h = h; shell::claim(h); screens(); ShowWindow(h, SW_SHOWNA); UpdateWindow(h); load(); watch(h as usize, mine()); watch(h as usize, shared());
    let mut m: MSG = zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
}
