//! Icons and names of files and apps, fetched by a process that exists only for that moment. Asking Windows for them loads several
//! megabytes of shell code that would otherwise stay in the taskbar and the desktop for good; a crashing icon handler can't hurt them either.
use crate::{bar, helper, rt::*, start};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, Security::SECURITY_ATTRIBUTES, System::{Com::CoInitializeEx, Memory::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}};

/// Shared memory: `Head`, the paths (each ended by 0), then for every path a `Slot` followed by its pixels.
#[repr(C)] struct Head { count: u32, px: u32, app: u32, from: u32, slots: usize, step: usize }
#[repr(C)] struct Slot { done: u32, w: i32, h: i32, name: [u16; 260], id: [u16; 260], exe: [u16; 260] }
const EMPTY: Slot = Slot { done: 0, w: 0, h: 0, name: [0; 260], id: [0; 260], exe: [0; 260] };
/// `px`: 32-bit pixels with alpha, from the top row down; empty if there is no icon.
pub struct Got { pub w: i32, pub h: i32, pub px: Vec<u32>, pub name: W, pub id: W, pub exe: W }

fn put(b: &mut [u16; 260], t: &[u16]) { let n = t.len().min(259); b[..n].copy_from_slice(&t[..n]); }
unsafe fn info(w: i32, h: i32) -> BITMAPINFO { let mut i: BITMAPINFO = zeroed(); i.bmiHeader.biSize = 40; i.bmiHeader.biWidth = w; i.bmiHeader.biHeight = -h; i.bmiHeader.biPlanes = 1; i.bmiHeader.biBitCount = 32; i }
unsafe fn pixels(b: HBITMAP, w: i32, h: i32, to: *mut u32) { let dc = GetDC(null_mut()); GetDIBits(dc, b, 0, h as u32, to as _, &mut info(w, h), DIB_RGB_COLORS); ReleaseDC(null_mut(), dc); }

unsafe fn fill(p: &[u16], s: &mut Slot, to: *mut u32, max: i32, app: bool) {
    let size = |b: HBITMAP| { let mut m: BITMAP = zeroed(); GetObjectW(b as _, size_of::<BITMAP>() as i32, &mut m as *mut _ as _); if m.bmWidth <= max && m.bmHeight <= max { (m.bmWidth, m.bmHeight) } else { (0, 0) } };
    if app {
        let (icon, name, id, exe) = bar::describe(p); put(&mut s.name, &name); put(&mut s.id, &id); put(&mut s.exe, &exe); let mut f: ICONINFO = zeroed(); if icon.is_null() || GetIconInfo(icon, &mut f) == 0 { return; }
        if !f.hbmColor.is_null() {
            let (w, h) = size(f.hbmColor); let n = (w * h) as usize; (s.w, s.h) = (w, h); pixels(f.hbmColor, w, h, to); let v = core::slice::from_raw_parts_mut(to, n);
            // Old icons have no alpha, only a mask: black where the icon is.
            if n > 0 && v.iter().all(|c| c >> 24 == 0) { let mut m = vec![0u32; n]; pixels(f.hbmMask, w, h, m.as_mut_ptr()); for (c, m) in v.iter_mut().zip(m) { if m & 0xffffff == 0 { *c |= 0xff00_0000; } } }
            DeleteObject(f.hbmColor as _);
        }
        DeleteObject(f.hbmMask as _); DestroyIcon(icon);
    } else {
        let id = helper::pidl(p); if id.is_null() { return; } let b = start::bitmap(id, max); ILFree(id); if b.is_null() { return; }
        let (w, h) = size(b); (s.w, s.h) = (w, h); pixels(b, w, h, to); DeleteObject(b as _);
    }
}
/// `--icons <handle>`: the short-lived side.
pub unsafe fn serve(handle: usize) {
    let v = MapViewOfFile(handle as _, FILE_MAP_WRITE, 0, 0, 0).Value as *mut u8; if v.is_null() { return; } CoInitializeEx(null(), 2); let h = &*(v as *const Head); let mut t = v.add(size_of::<Head>()) as *const u16;
    for i in 0..h.count { let p = from_ptr(t); t = t.add(p.len() + 1); if i < h.from { continue; } let s = v.add(h.slots + i as usize * h.step); fill(&p, &mut *(s as *mut Slot), s.add(size_of::<Slot>()) as _, h.px as i32, h.app != 0); (*(s as *mut Slot)).done = 1; }
}
/// Icons for `paths` in the same order. `app`: taskbar entries, with names and ids; otherwise only pictures `px` wide.
pub unsafe fn fetch(paths: &[W], px: i32, app: bool) -> Vec<Got> {
    if paths.is_empty() { return vec![]; }
    let texts: usize = paths.iter().map(|p| p.len() + 1).sum(); let slots = (size_of::<Head>() + texts * 2 + 15) & !15; let step = (size_of::<Slot>() + (px * px) as usize * 4 + 15) & !15; let size = slots + step * paths.len();
    let sa = SECURITY_ATTRIBUTES { nLength: 24, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 }; let m = CreateFileMappingW(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, size as u32, null()); if m.is_null() { return vec![]; }
    let view = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0); let v = view.Value as *mut u8; if v.is_null() { CloseHandle(m); return vec![]; }
    let head = v as *mut Head; *head = Head { count: paths.len() as u32, px: px as u32, app: app as u32, from: 0, slots, step };
    let mut t = v.add(size_of::<Head>()) as *mut u16; for p in paths { memcpy(t as _, p.as_ptr() as _, p.len() * 2); t = t.add(p.len()); *t = 0; t = t.add(1); }
    let slot = |i: usize| v.add(slots + i * step) as *mut Slot;
    loop {
        let mut line = cat(&[&[34], &exe(), &u(&format!("\" --icons {}", m as usize)), &[0]]); let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; si.dwFlags = STARTF_FORCEOFFFEEDBACK; let mut pi: PROCESS_INFORMATION = zeroed();
        if CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 1, 0, null(), null(), &si, &mut pi) == 0 { break; }
        let slow = WaitForSingleObject(pi.hProcess, 10_000) == WAIT_TIMEOUT; if slow { TerminateProcess(pi.hProcess, 1); WaitForSingleObject(pi.hProcess, 1000); } CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
        // Stopped halfway: leave out the one that did it, and go on after it.
        match (0..paths.len()).find(|&i| (*slot(i)).done == 0) { Some(i) => { *slot(i) = Slot { done: 2, ..EMPTY }; (*head).from = i as u32 + 1; if slow || i + 1 == paths.len() { break; } } None => break }
    }
    let out = (0..paths.len()).map(|i| { let s = &*slot(i); let n = if s.done == 1 { (s.w * s.h) as usize } else { 0 }; Got { w: s.w, h: s.h, px: core::slice::from_raw_parts((slot(i) as *const u8).add(size_of::<Slot>()) as *const u32, n).to_vec(), name: cut(&s.name).to_vec(), id: cut(&s.id).to_vec(), exe: cut(&s.exe).to_vec() } }).collect();
    UnmapViewOfFile(view); CloseHandle(m); out
}
impl Got {
    pub unsafe fn bitmap(&self) -> HBITMAP {
        if self.px.is_empty() { return null_mut(); } let mut to = null_mut(); let b = CreateDIBSection(null_mut(), &info(self.w, self.h), DIB_RGB_COLORS, &mut to, null_mut(), 0);
        if !b.is_null() { memcpy(to as _, self.px.as_ptr() as _, self.px.len() * 4); } b
    }
    pub unsafe fn icon(&self) -> HICON {
        let b = self.bitmap(); if b.is_null() { return null_mut(); } let none = vec![0u8; ((self.w as usize + 15) / 16 * 2) * self.h as usize]; let m = CreateBitmap(self.w, self.h, 1, 1, none.as_ptr() as _);
        let f = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: m, hbmColor: b }; let i = CreateIconIndirect(&f); DeleteObject(b as _); DeleteObject(m as _); i
    }
}
