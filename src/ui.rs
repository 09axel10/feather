//! The file manager window. Only the lists and text boxes are real controls; the rest is painted.
use crate::{arc, cmd, fs::{self, *}, helper::{self, add, WM_HELPER}, ini, rt::*, shellreg, theme::{self, Colors}};
use alloc::collections::{BTreeMap, BTreeSet};
use core::sync::atomic::Ordering::Relaxed;
use windows_sys::Win32::{Foundation::*, Globalization::*, Graphics::Gdi::*, Storage::FileSystem::*, System::{Com::*, DataExchange::*, Diagnostics::Debug::*, Environment::*, LibraryLoader::*, Memory::*, Ole::*, Threading::*, Time::*},
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

const WM_PREV: u32 = WM_APP + 5;
const T_RELOAD: usize = 1; // + pane
const T_SEL: usize = 3;
const T_FILTER: usize = 4;
const T_PREV: usize = 5;
const T_PICS: usize = 6;
const WM_PICS: u32 = WM_APP + 6;

#[derive(Clone, Default)]
struct Tab { path: W, back: Vec<W>, fwd: Vec<W>, col: u8, desc: bool }
#[derive(Default)]
struct Keep { sel: BTreeSet<W>, focus: W, top: i32, edit: bool }
struct Pane { tabs: Vec<Tab>, cur: usize, list: HWND, l: Listing, filter: W, search: bool, busy: bool, dirty: bool, watch: usize, keep: Option<Keep>, err: W, sizes: Option<W> }
impl Pane { fn tab(&mut self) -> &mut Tab { let c = self.cur; &mut self.tabs[c] } fn path(&self) -> &W { &self.tabs[self.cur].path } }
struct Side { label: W, path: W, glyph: u16, used: i32, pin: bool }
#[derive(Clone, Copy, PartialEq)]
enum Act { None, Cmd(u32), Tab(usize, usize), Close(usize, usize), Side(usize), Bin, Crumb(usize), Fork(usize) }
struct Hit { r: RECT, act: Act }
enum Undo { Rename(Vec<(W, W)>), Move(Vec<(W, W)>), Delete(Vec<W>, u64) }
/// Now, as Windows notes it for deleted files.
unsafe fn clock() -> u64 { let mut t: FILETIME = zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut t); (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64 }
struct App {
    h: HWND, addr: HWND, find: HWND, text: HWND, panes: [Pane; 2], act: usize, dual: bool, preview: bool, hidden: bool, view: u8, dark: bool, theme: u8,
    font: HFONT, bold: HFONT, glyph: HFONT, dpi: i32, side: Vec<Side>, pins: Vec<W>, scroll: i32, hits: Vec<Hit>, hover: Act, status: W, note: W,
    undo: Vec<Undo>, redo: Vec<Undo>, closed: Vec<W>, exts: BTreeMap<W, (i32, u16)>, types: Vec<W>, drag: Vec<W>, dropto: Option<W>, hilite: (usize, i32),
    bmp: HBITMAP, pinfo: Vec<W>, pgen: u32, pfile: W, fieldbr: HBRUSH, bgbr: HBRUSH, track: bool, ole: bool, single: bool, photos: bool, tags: BTreeMap<W, u8>, notes: BTreeMap<W, W>,
    fixed: HFONT, git: Option<(W, Option<(W, String)>, u64)>, big: HIMAGELIST, blank: HIMAGELIST, pics: BTreeMap<W, Pic>, want: Vec<(W, W, u64)>, turn: u32, fetching: bool, visited: Vec<W>, going: (bool, Vec<W>),
    k: Colors, small: HIMAGELIST, tall: HIMAGELIST, base: Look, folders: BTreeMap<W, Look>, made: W,
    /// The parts of the path in the address bar (name, folder), whether it is being typed in instead, and the pane whose tab is being dragged.
    crumbs: Vec<(W, W)>, typing: bool, pull: Option<usize>,
}
/// View (0 to 2), the column it is sorted by, and whether from the top down.
type Look = (u8, u8, bool);
/// A small picture of a file's contents. `seen`: in which round of painting it was last used.
struct Pic { b: HBITMAP, w: i32, h: i32, time: u64, seen: u32 }
impl Drop for Pic { fn drop(&mut self) { if !self.b.is_null() { unsafe { DeleteObject(self.b as _); } } } }
static mut APP: *mut App = null_mut();
fn app() -> &'static mut App { unsafe { &mut *APP } }
fn px(n: i32) -> i32 { n * app().dpi / 96 }
fn colors() -> &'static Colors { &app().k }
unsafe fn send(h: HWND, m: u32, w: usize, l: isize) -> isize { SendMessageW(h, m, w, l) }
fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
fn title(p: &[u16]) -> W { if let Some(t) = crate::ext::part_of(p).filter(|_| crate::ext::linux(p)).and_then(|_| crate::ext::label(p)) { return t; } if p.is_empty() { u("This PC") } else { base(p).to_vec() } }
unsafe fn get_text(h: HWND) -> W { let n = GetWindowTextLengthW(h) as usize; let mut b = vec![0u16; n + 1]; let n = GetWindowTextW(h, b.as_mut_ptr(), n as i32 + 1); b.truncate(n as usize); b }
unsafe fn set_text(h: HWND, t: &[u16]) { SetWindowTextW(h, z(t).as_ptr()); }
fn attrs(p: &[u16]) -> u32 { unsafe { GetFileAttributesW(lp(p).as_ptr()) } }
fn exists(p: &[u16]) -> bool { attrs(p) != INVALID_FILE_ATTRIBUTES }
fn is_dir(p: &[u16]) -> bool { let a = attrs(p); a != INVALID_FILE_ATTRIBUTES && a & DIR != 0 }
pub fn error_text(e: u32) -> W { unsafe { let mut b = [0u16; 300]; let n = FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, null(), e, 0, b.as_mut_ptr(), 300, null()); b[..n as usize].iter().map(|&c| if c < 32 { 32 } else { c }).collect() } }

// ---------------------------------------------------------------- navigation
unsafe fn reload(p: usize, keep: bool) {
    let a = app(); let pane = &mut a.panes[p]; pane.dirty = false;
    let search = pane.search && !pane.filter.is_empty();
    if keep && pane.keep.is_none() && !pane.busy {
        let mut k = Keep { top: send(pane.list, LVM_GETTOPINDEX, 0, 0) as i32, ..Default::default() };
        for r in rows(p) { if let Some(e) = pane.l.at(r) { k.sel.insert(pane.l.name(e).to_vec()); } }
        if let Some(e) = pane.l.at(send(pane.list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize) as usize) { k.focus = pane.l.name(e).to_vec(); }
        pane.keep = Some(k);
    }
    GEN[p].fetch_add(1, Relaxed); SIZEGEN[p].fetch_add(1, Relaxed); pane.sizes = None;
    pane.busy = true; pane.err.clear();
    let (path, filter, col, desc) = (pane.path().clone(), pane.filter.clone(), pane.tab().col, pane.tab().desc);
    if search && !path.is_empty() {
        pane.l = Listing::default(); pane.keep = None; send(pane.list, LVM_SETITEMCOUNT, 0, 0);
        fs::search(a.h as usize, p, path, filter, a.hidden);
    } else { pane.search = false; fs::load(a.h as usize, p, path, filter, Order { hidden: a.hidden, col, desc }); }
    status();
}
unsafe fn unwatch(p: usize) { let w = &mut app().panes[p].watch; if *w != 0 { FindCloseChangeNotification(*w as _); *w = 0; } }
unsafe fn show(p: usize) {
    let a = app(); let pane = &mut a.panes[p];
    unwatch(p); pane.filter.clear(); pane.search = false; pane.l = Listing::default(); send(pane.list, LVM_SETITEMCOUNT, 0, 0);
    look(p);
    // A new location owes nothing to the old one's undisplayed selection.
    pane.busy = true; reload(p, false); arrows(p); if p == a.act { fields(); } layout();
}
/// Each folder comes back the way it was last shown.
unsafe fn look(p: usize) {
    let a = app(); let k = low(a.panes[p].path()); let v = a.folders.get(&k).copied().unwrap_or(a.base); let t = a.panes[p].tab(); t.col = v.1; t.desc = v.2; if p == a.act && v.0 != a.view { set_view(v.0); }
}
unsafe fn keep_look(p: usize) {
    let a = app(); if a.panes[p].search { return; } let t = a.panes[p].tab().clone(); let (k, v) = (low(&t.path), (a.view, t.col, t.desc));
    if v == a.base { a.folders.remove(&k); } else { if a.folders.len() >= 500 { a.folders.pop_first(); } a.folders.insert(k, v); } save_looks();
}
unsafe fn save_looks() { let v: Vec<(String, W)> = app().folders.iter().map(|(k, v)| (format!("{}{}{}", v.0, v.1, v.2 as u8), k.clone())).collect(); let v: Vec<(&str, W)> = v.iter().map(|x| (x.0.as_str(), x.1.clone())).collect(); ini::save("views.ini", &v); }
fn read_look(t: &str) -> Look { let b = t.as_bytes(); let d = |i: usize, max: u8| b.get(i).map_or(0, |c| c.wrapping_sub(48)).min(max); (d(0, 2), d(1, 3), d(2, 1) == 1) }
unsafe fn navigate(p: usize, to: W) {
    if !to.is_empty() && arc::inside(&to).is_none() { let v = &mut app().visited; if v.last() != Some(&to) { v.push(to.clone()); if v.len() > 100 { v.remove(0); } } }
    let t = app().panes[p].tab(); if t.path != to { let old = core::mem::replace(&mut t.path, to); t.back.push(old); if t.back.len() > 50 { t.back.remove(0); } t.fwd.clear(); }
    app().panes[p].keep = None; show(p);
}
unsafe fn history(p: usize, back: bool) {
    let t = app().panes[p].tab(); let from = if back { t.back.pop() } else { t.fwd.pop() };
    if let Some(n) = from { let old = core::mem::replace(&mut t.path, n); let k = base(&old).to_vec(); if back { t.fwd.push(old); } else { t.back.push(old); } select_after(p, &[k], false); show(p); }
}
fn select_after(p: usize, names: &[W], edit: bool) { app().panes[p].keep = Some(Keep { sel: names.iter().cloned().collect(), focus: names.first().cloned().unwrap_or_default(), top: -1, edit }); }
unsafe fn up(p: usize) {
    let cur = app().panes[p].path().clone(); if cur.is_empty() { return; }
    let to = parent(&cur); let name = if to.is_empty() { cur.clone() } else { base(&cur).to_vec() };
    let t = app().panes[p].tab(); t.back.push(cur); t.fwd.clear(); t.path = to; select_after(p, &[name], false); show(p);
}
unsafe fn new_tab(p: usize, path: W, front: bool) {
    let pane = &mut app().panes[p]; let at = pane.cur + 1; pane.tabs.insert(at, Tab { path, ..Default::default() });
    if front { pane.cur = at; pane.keep = None; show(p); } else { layout(); }
}
unsafe fn close_tab(p: usize, i: usize) {
    let a = app(); let pane = &mut a.panes[p];
    if pane.tabs.len() == 1 { if p == 1 || a.dual { if p == 0 { a.panes.swap(0, 1); fix_swap(); } a.dual = false; unwatch(1); GEN[1].fetch_add(1, Relaxed); a.panes[1].l = Listing::default(); activate(0); layout(); } else { PostMessageW(a.h, WM_CLOSE, 0, 0); } return; }
    let t = pane.tabs.remove(i); a.closed.push(t.path); let was = pane.cur == i;
    if pane.cur > i || pane.cur >= pane.tabs.len() { pane.cur -= 1; }
    if was { pane.keep = None; show(p); } else { layout(); }
}
/// After swapping panes the list windows go back to their places and pane 0 reloads.
unsafe fn fix_swap() { let a = app(); let l = a.panes[0].list; a.panes[0].list = a.panes[1].list; a.panes[1].list = l; let w = a.panes[0].watch; a.panes[0].watch = a.panes[1].watch; a.panes[1].watch = w; a.panes[0].keep = None; show(0); }
unsafe fn go(text: &[u16]) {
    let a = app(); let p = a.act; let t: W = String::from_utf16_lossy(text).trim().trim_matches('"').encode_utf16().collect();
    SetFocus(a.panes[p].list);
    if t.is_empty() || is(&t, "this pc") { return navigate(p, vec![]); }
    let mut b = vec![0u16; 4096]; ExpandEnvironmentStringsW(z(&t).as_ptr(), b.as_mut_ptr(), 4096); let mut t = cut(&b).to_vec();
    if t.len() == 2 && t[1] == 58 { t.push(92); }
    if t.get(1) != Some(&58) && t.first() != Some(&92) { t = join(a.panes[p].path(), &t); }
    let n = GetFullPathNameW(z(&t).as_ptr(), 4096, b.as_mut_ptr(), null_mut()) as usize; if n > 0 && n < 4096 { t = b[..n].to_vec(); }
    while t.len() > 3 && t.last() == Some(&92) { t.pop(); }
    if t.starts_with(&[92, 92]) { return navigate(p, t); }
    if is_dir(&t) || arc::inside(&t).is_some() { navigate(p, t) } else if exists(&t) { let n = base(&t).to_vec(); navigate(p, parent(&t)); select_after(p, &[n], false); }
    else { let m = cat(&[&u("Not found: "), &t]); fields(); note(&m); MessageBeep(MB_ICONASTERISK); }
}
unsafe fn activate(p: usize) { let a = app(); if a.act != p { a.act = p; fields(); layout(); status(); } SetFocus(a.panes[p].list); }
/// Puts the active pane's location and filter in the text boxes.
unsafe fn typing(on: bool) { let a = app(); if a.typing == on { return; } a.typing = on; ShowWindow(a.addr, if on { SW_SHOWNA } else { SW_HIDE }); crumbs(); }
/// Puts the parts of the path into the address bar, as many from the end as fit.
unsafe fn crumbs() {
    let a = app(); a.hits.retain(|h| !matches!(h.act, Act::Crumb(_) | Act::Fork(_)) && h.act != Act::Cmd(cmd::ADDR)); a.crumbs.clear(); let mut c: RECT = zeroed(); GetClientRect(a.h, &mut c); c.bottom = px(46); InvalidateRect(a.h, &c, 0); if a.typing || c.right == 0 { return; }
    let f = top_fields(c.right).1; a.hits.push(Hit { r: f, act: Act::Cmd(cmd::ADDR) }); let p = a.panes[a.act].path().clone(); let mut v: Vec<(W, W)> = vec![(u("This PC"), vec![])];
    if !p.is_empty() {
        let root = if p.starts_with(&[92, 92]) { p.iter().enumerate().filter(|x| *x.1 == 92).nth(3).map_or(p.len(), |x| x.0) } else { p.len().min(3) }; v.push((crate::ext::label(&p[..root]).unwrap_or_else(|| p[..if p.get(1) == Some(&58) { 2 } else { root }].to_vec()), p[..root].to_vec())); let mut i = root;
        while i < p.len() { if p[i] == 92 { i += 1; continue; } let e = p[i..].iter().position(|&c| c == 92).map_or(p.len(), |k| i + k); v.push((p[i..e].to_vec(), p[..e].to_vec())); i = e; }
    }
    let dc = GetDC(a.h); let o = SelectObject(dc, a.font as _); let w: Vec<i32> = v.iter().map(|x| { let mut s = zeroed(); GetTextExtentPoint32W(dc, x.0.as_ptr(), x.0.len() as i32, &mut s); s.cx + px(13) }).collect(); SelectObject(dc, o); ReleaseDC(a.h, dc);
    let (fork, room) = (px(17), f.right - f.left - px(40)); let mut from = v.len() - 1; let mut used = w[from] + fork; while from > 0 && used + w[from - 1] + fork <= room { from -= 1; used += w[from] + fork; }
    let mut x = f.left + px(4); for i in from..v.len() { let e = (x + w[i]).min(f.right - fork - px(4)); a.hits.push(Hit { r: rc(x, f.top + px(3), e, f.bottom - px(3)), act: Act::Crumb(i) }); a.hits.push(Hit { r: rc(e, f.top + px(3), e + fork, f.bottom - px(3)), act: Act::Fork(i) }); x = e + fork; } a.crumbs = v;
    if cfg!(feature = "hidden-desktop-tests") { let t: String = a.hits.iter().filter_map(|h| { let n = match h.act { Act::Crumb(i) => format!("part {}", String::from_utf16_lossy(&a.crumbs[i].0)), Act::Fork(i) => format!("fork {}", String::from_utf16_lossy(&a.crumbs[i].0)), Act::Tab(p, i) => format!("tab {} {}", p, String::from_utf16_lossy(&title(&a.panes[p].tabs.get(i)?.path))), _ => return None }; Some(format!("{}|{}|{}\n", n, (h.r.left + h.r.right) / 2, (h.r.top + h.r.bottom) / 2)) }).collect(); fs::write(&join(&join(&env("APPDATA"), &u("Feather")), &u("parts.txt")), t.as_bytes()); }
}
/// The folders in one part of the path, as a menu below it.
unsafe fn fork(i: usize) {
    let a = app(); let Some((_, at)) = a.crumbs.get(i).cloned() else { return }; let next = a.crumbs.get(i + 1).map(|c| c.1.clone()); let Some(r) = a.hits.iter().find(|h| h.act == Act::Fork(i)).map(|h| h.r) else { return };
    let mut v: Vec<W> = vec![]; if at.is_empty() { let d = fs::drives(); v = d.ents.iter().map(|e| d.name(e).to_vec()).collect(); } else { let all = a.hidden; fs::each(&at, |n, t, _, _, _| { if t & DIR != 0 && (all || t & FILE_ATTRIBUTE_HIDDEN == 0) { v.push(n.to_vec()); } v.len() < 2000 }); v.sort_by(|a, b| natcmp(a, b)); v.truncate(500); }
    let q = CreatePopupMenu(); for (k, n) in v.iter().enumerate() { add(q, k as u32 + 1, &String::from_utf16_lossy(n).replace('&', "&&")); if next.as_ref().is_some_and(|x| eqi(x, &if at.is_empty() { n.clone() } else { join(&at, n) })) { CheckMenuItem(q, k as u32 + 1, MF_CHECKED); } } if v.is_empty() { AppendMenuW(q, MF_STRING | MF_GRAYED, 0, uz("No folders in here").as_ptr()); }
    let mut pt = POINT { x: r.left, y: r.bottom }; ClientToScreen(a.h, &mut pt); let k = TrackPopupMenuEx(q, TPM_RETURNCMD, pt.x, pt.y, a.h, null()) as usize; DestroyMenu(q); if k > 0 { let n = &v[k - 1]; let p = a.act; navigate(p, if at.is_empty() { n.clone() } else { join(&at, n) }); SetFocus(a.panes[p].list); }
}
/// The menu of a tab.
unsafe fn tab_menu(p: usize, i: usize) {
    let a = app(); let n = a.panes[p].tabs.len(); let q = CreatePopupMenu(); add(q, 1, "Open a copy"); if a.dual { add(q, 2, "Open in the other side"); } add(q, 0, ""); add(q, 3, "Close"); if n > 1 { add(q, 4, "Close the others"); } if i + 1 < n { add(q, 5, "Close those to the right"); } if !a.closed.is_empty() { add(q, 0, ""); add(q, 6, "Open the last closed tab"); }
    let mut pt = zeroed(); GetCursorPos(&mut pt); let k = TrackPopupMenuEx(q, TPM_RETURNCMD, pt.x, pt.y, a.h, null()); DestroyMenu(q); if k == 0 || i >= a.panes[p].tabs.len() { return; } let t = a.panes[p].tabs[i].path.clone();
    match k { 1 => { activate(p); new_tab(p, t, true); } 2 => { activate(1 - p); new_tab(1 - p, t, true); } 3 => close_tab(p, i), 6 => command(cmd::REOPEN), _ => { if a.panes[p].cur != i { a.panes[p].cur = i; a.panes[p].keep = None; show(p); } for j in (0..n).rev() { if j > i || k == 4 && j < i { close_tab(p, j); } } } }
}
unsafe fn fields() { let a = app(); let p = &a.panes[a.act]; set_text(a.addr, &if p.path().is_empty() { u("This PC") } else { p.path().clone() }); let f = p.filter.clone(); if get_text(a.find) != f { set_text(a.find, &f); } KillTimer(a.h, T_FILTER); set_text(a.h, &cat(&[&title(p.path()), &u(" - Feather")])); crumbs(); }
unsafe fn arrange(p: usize) {
    let hidden = app().hidden; let pane = &mut app().panes[p]; let (c, d) = (pane.tab().col, pane.tab().desc);
    let f = if pane.search { vec![] } else { pane.filter.clone() };
    let keep: BTreeSet<u32> = rows(p).iter().filter_map(|&r| pane.l.view.get(r).copied()).collect();
    pane.l.arrange(&f, hidden, c, d); refill(p);
    if !keep.is_empty() { for (r, i) in pane.l.view.iter().enumerate() { if keep.contains(i) { state(pane.list, r as i32, 2, 2); } } }
    status();
}
unsafe fn refill(p: usize) { let pane = &app().panes[p]; state(pane.list, -1, 0, 3); send(pane.list, LVM_SETITEMCOUNT, pane.l.view.len(), 0); InvalidateRect(pane.list, null(), 0); }
unsafe fn state(l: HWND, row: i32, st: u32, mask: u32) { let mut i: LVITEMW = zeroed(); i.state = st; i.stateMask = mask; send(l, LVM_SETITEMSTATE, row as isize as usize, &i as *const _ as isize); }
unsafe fn loaded(b: Box<Loaded>) {
    let Loaded { pane: p, gen, list, err, why, watch } = *b;
    if GEN[p].load(Relaxed) != gen { if watch != 0 { FindCloseChangeNotification(watch as _); } return; }
    unwatch(p); let pane = &mut app().panes[p]; pane.watch = watch; pane.busy = false; if watch != 0 { FindNextChangeNotification(watch as _); }
    // Folder sizes that were already worked out survive a refresh.
    let old: BTreeMap<W, u64> = pane.l.ents.iter().filter(|e| e.attr & DIR != 0 && e.size != NOSIZE).map(|e| (pane.l.name(e).to_vec(), e.size)).collect();
    pane.l = list;
    if !old.is_empty() && !pane.path().is_empty() { for i in 0..pane.l.ents.len() { let e = pane.l.ents[i]; if e.attr & DIR != 0 { if let Some(s) = old.get(pane.l.name(&e)) { pane.l.ents[i].size = *s; } } } }
    pane.err = if err == 0 { why } else { error_text(err) };
    // The names in an archive are only kept while one is on show.
    if !app().panes.iter().any(|q| !q.tabs.is_empty() && arc::inside(q.path()).is_some()) { arc::forget(); }
    refill(p);
    let (mut first, mut edit) = (-1, false);
    if let Some(k) = pane.keep.take() {
        edit = k.edit;
        for r in 0..pane.l.view.len() {
            let n = pane.l.name(pane.l.at(r).unwrap()).to_vec();
            if k.sel.contains(&n) { state(pane.list, r as i32, 2, 2); if first < 0 && k.focus.is_empty() { first = r as i32; } }
            if n == k.focus { state(pane.list, r as i32, 1, 1); first = r as i32; }
        }
        if k.top > 0 { send(pane.list, LVM_ENSUREVISIBLE, pane.l.view.len().saturating_sub(1), 0); send(pane.list, LVM_ENSUREVISIBLE, k.top as usize, 0); }
        else if first >= 0 { send(pane.list, LVM_ENSUREVISIBLE, first as usize, 0); }
    }
    if first < 0 && !pane.l.view.is_empty() { state(pane.list, 0, 1, 1); }
    if edit && first >= 0 { SetFocus(pane.list); send(pane.list, LVM_EDITLABELW, first as usize, 0); }
    status(); prev_soon();
}
unsafe fn found(b: Box<Found>) {
    let p = b.pane; if GEN[p].load(Relaxed) != b.gen { return; }
    let pane = &mut app().panes[p];
    if b.done { pane.busy = false; arrange(p); return; }
    pane.l.absorb(b.list); send(pane.list, LVM_SETITEMCOUNT, pane.l.view.len(), (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize); status();
}

// ---------------------------------------------------------------- selection and file actions
unsafe fn rows(p: usize) -> Vec<usize> { let l = app().panes[p].list; let mut v = vec![]; let mut i = -1isize; loop { i = send(l, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize); if i < 0 { return v; } v.push(i as usize); } }
fn full(p: usize, row: usize) -> Option<W> { let pane = &app().panes[p]; pane.l.at(row).map(|e| join(pane.path(), pane.l.name(e))) }
unsafe fn picked(p: usize) -> Vec<W> { rows(p).into_iter().filter_map(|r| full(p, r)).collect() }
/// The box for folders and commands, or for the folder that `files` go to (see `goto::run`).
unsafe fn go_box(files: usize) { let a = app(); crate::goto::remember(core::mem::take(&mut a.visited)); let mut r: RECT = zeroed(); GetWindowRect(a.h, &mut r); crate::shell::me(&format!("--go {} {} {} {} {}", a.h as usize, r.left, r.top + px(62), r.right - r.left, files)); }
unsafe fn note(t: &[u16]) { app().note = t.to_vec(); let r = bar(); InvalidateRect(app().h, &r, 0); }
unsafe fn open_sel(tab: bool) {
    let p = app().act; let s: Vec<(W, bool)> = rows(p).into_iter().filter_map(|r| full(p, r).map(|f| (f, app().panes[p].l.at(r).is_some_and(|e| e.attr & DIR != 0)))).collect(); let mut files = vec![]; let one = s.len() == 1; let within = arc::inside(app().panes[p].path());
    for (f, dir) in s { if dir || within.is_none() && opens_inside(&f) { if one && !tab { return navigate(p, f); } new_tab(p, f, false); } else { files.push(f); } }
    if files.len() > 15 && !ask(&format!("Open {} files?", files.len())) { return; }
    if let Some((f, d)) = within { if !files.is_empty() { take("arcopen", vec![f, d], &files); } return; }
    if files.len() == 1 && app().photos && crate::view::shows(&files[0]) { crate::view::open(&files[0]); return; }
    if !files.is_empty() { helper::run(app().h, "open", &files); }
}
/// Archives open like folders. Disc images are left to Windows, which mounts them, and comics and Java programs to what is set for them.
unsafe fn opens_inside(f: &[u16]) -> bool { helper::is_archive(f) && !is(ext(f), "iso") && (!["jar", "cbz", "cbr", "cb7"].iter().any(|e| is(ext(f), e)) || explorers(ext(f))) && exists(f) }
/// Has the helper take `files` out of the archive in `a` ([archive, folder in it], after the target folder if there is one).
unsafe fn take(verb: &str, mut a: Vec<W>, files: &[W]) { let n = a[if verb == "arcget" { 1 } else { 0 }].len() + 1; a.extend(files.iter().filter(|f| f.len() > n).map(|f| f[n..].to_vec())); note(&u(if verb == "arccopy" { "Taking out a copy for the clipboard..." } else { "Extracting..." })); helper::run(app().h, verb, &a); }
unsafe fn explorers(e: &[u16]) -> bool { let mut b = [0u16; 512]; let mut n = 512; if AssocQueryStringW(0, ASSOCSTR_EXECUTABLE, z(&cat(&[&[46], e])).as_ptr(), null(), b.as_mut_ptr(), &mut n) < 0 { return true; } let x = base(cut(&b)); is(x, "explorer.exe") || is(x, "openwith.exe") }
unsafe fn ask(t: &str) -> bool { MessageBoxW(app().h, uz(t).as_ptr(), uz("Feather").as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }

unsafe fn transfer(copy: bool, dest: W, files: Vec<W>) {
    if dest.is_empty() || files.is_empty() { return; }
    if let Some((f, d)) = arc::inside(&dest) {
        if !helper::can_change(&f) { note(&u(locked(&f))); return; } if arc::inside(&files[0]).is_some_and(|x| !x.1.is_empty()) { note(&u("Extract the files first, then put them into the other archive")); return; }
        note(&u(&format!("Putting {} item(s) into the archive{}...", files.len(), if copy { "" } else { "; the originals stay" }))); let mut a = vec![f, d, u("add")]; a.extend(files); helper::run(app().h, "zipedit", &a); return;
    }
    if let Some((f, d)) = arc::inside(&files[0]).filter(|x| !x.1.is_empty()) { let here = arc::inside(app().panes[app().act].path()).filter(|x| eqi(&x.0, &f)).map_or_else(|| parent(&d), |x| x.1); take("arcget", vec![dest, f, here], &files); return; }
    let files: Vec<W> = files.into_iter().filter(|f| !eqi(f, &dest) && (copy || !eqi(&parent(f), &dest))).collect(); if files.is_empty() { return; }
    if !copy {
        // Files that would hit an existing name are left out: after a merge or replace the move can't be reversed safely.
        let m: Vec<(W, W)> = files.iter().map(|f| (f.clone(), join(&dest, base(f)))).filter(|x| !exists(&x.1)).collect();
        if !m.is_empty() { app().undo.push(Undo::Move(m)); app().redo.clear(); }
    }
    note(&u(&format!("{} {} item(s)...", if copy { "Copying" } else { "Moving" }, files.len())));
    let mut a = vec![dest]; a.extend(files); helper::run(app().h, if copy { "copy" } else { "move" }, &a);
}
unsafe fn revert(undo: bool) {
    let a = app(); let Some(x) = (if undo { a.undo.pop() } else { a.redo.pop() }) else { note(&u("Nothing to undo")); return };
    let flip = |v: &Vec<(W, W)>| v.iter().rev().map(|(f, t)| (t.clone(), f.clone())).collect::<Vec<_>>();
    let inv = match &x {
        Undo::Rename(v) => { for (f, t) in v.iter().rev() { if exists(t) && (!exists(f) || eqi(f, t)) { MoveFileW(lp(t).as_ptr(), lp(f).as_ptr()); } } Undo::Rename(flip(v)) }
        Undo::Move(v) => {
            let mut by: BTreeMap<W, Vec<W>> = BTreeMap::new();
            for (f, t) in v { if exists(t) && !exists(f) { if base(f) != base(t) { MoveFileExW(lp(t).as_ptr(), lp(f).as_ptr(), 0); continue; } by.entry(parent(f)).or_default().push(t.clone()); } }
            for (d, fs) in by { let mut l = vec![d]; l.extend(fs); helper::run(a.h, "move", &l); }
            Undo::Move(flip(v))
        }
        Undo::Delete(v, t) => {
            if undo { let mut l = vec![u(&format!("{}", t))]; l.extend(v.iter().cloned()); helper::run(a.h, "restore", &l); a.redo.push(Undo::Delete(v.clone(), *t)); note(&u(&format!("Bringing back {} item(s) from the Recycle Bin...", v.len()))); }
            else { a.undo.push(Undo::Delete(v.clone(), clock())); helper::run(a.h, "delete", v); }
            return;
        }
    };
    if undo { a.redo.push(inv) } else { a.undo.push(inv) }
    note(&u(if undo { "Undone" } else { "Redone" })); refresh_all();
}
unsafe fn refresh_all() { for p in 0..=app().dual as usize { if !app().panes[p].search { reload(p, true); } } }

unsafe fn clip_files(cut: bool) { let a = app(); let s = picked(a.act); if clip_put(a.h, &s, cut) { note(&u(&format!("{} {} item(s)", if cut { "Cut" } else { "Copied" }, s.len()))); } }
/// Puts files on the clipboard, for this program and every other.
pub unsafe fn clip_put(h: HWND, s: &[W], cut: bool) -> bool {
    if s.is_empty() { return false; }
    if cfg!(feature = "hidden-desktop-tests") { let mut t = String::from(if cut { "cut" } else { "copy" }); for f in s { t += "\n"; t += &String::from_utf16_lossy(f); } return fs::write(&join(&env("APPDATA"), &u("Feather\\copied-files.txt")), t.as_bytes()); }
    let mut t: W = vec![]; for f in s { t.extend_from_slice(f); t.push(0); } t.push(0);
    let g = GlobalAlloc(GMEM_MOVEABLE, 20 + t.len() * 2); let q = GlobalLock(g) as *mut u8; if q.is_null() { return false; }
    memset(q, 0, 20); *(q as *mut u32) = 20; *(q.add(16) as *mut i32) = 1; memcpy(q.add(20), t.as_ptr() as _, t.len() * 2); GlobalUnlock(g);
    let e = GlobalAlloc(GMEM_MOVEABLE, 4); *(GlobalLock(e) as *mut u32) = if cut { 2 } else { 5 }; GlobalUnlock(e);
    if OpenClipboard(h) == 0 { return false; } EmptyClipboard(); SetClipboardData(CF_HDROP as u32, g); SetClipboardData(effect_fmt(), e); CloseClipboard(); true
}
unsafe fn effect_fmt() -> u32 { RegisterClipboardFormatW(uz("Preferred DropEffect").as_ptr()) }
pub unsafe fn clip_text(h: HWND, t: &[u16]) { clip_words(h, t, false); }
/// `secret`: marked so that clipboard lists, Windows' and this one, do not keep it.
pub unsafe fn clip_words(h: HWND, t: &[u16], secret: bool) {
    if cfg!(feature = "hidden-desktop-tests") { fs::write(&join(&env("APPDATA"), &u("Feather\\copied.txt")), format!("{}{}", if secret { "secret " } else { "" }, String::from_utf16_lossy(t)).as_bytes()); return; }
    let t = z(t); let g = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2); memcpy(GlobalLock(g) as _, t.as_ptr() as _, t.len() * 2); GlobalUnlock(g);
    if OpenClipboard(h) != 0 { EmptyClipboard(); SetClipboardData(CF_UNICODETEXT as u32, g);
        if secret { for n in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "ExcludeClipboardContentFromMonitorProcessing"] { let m = GlobalAlloc(GMEM_MOVEABLE, 4); *(GlobalLock(m) as *mut u32) = 0; GlobalUnlock(m); SetClipboardData(RegisterClipboardFormatW(uz(n).as_ptr()), m); } }
        CloseClipboard(); }
}
pub unsafe fn dropped(h: HDROP) -> Vec<W> { (0..DragQueryFileW(h, u32::MAX, null_mut(), 0)).map(|i| { let n = DragQueryFileW(h, i, null_mut(), 0) as usize; let mut b = vec![0u16; n + 1]; DragQueryFileW(h, i, b.as_mut_ptr(), n as u32 + 1); b.truncate(n); b }).collect() }
unsafe fn paste() {
    let a = app(); let dest = a.panes[a.act].path().clone(); if dest.is_empty() { return; } let (files, cut) = clip_get(a.h);
    if !files.is_empty() { transfer(!cut, dest, files); return; }
    // A copied picture or text becomes a file.
    let Some((name, ext)) = helper::pasted() else { note(&u("There is nothing on the clipboard that could be a file")); return }; let to = helper::unique(&dest, &u(name), ext); a.made = base(&to).to_vec(); helper::run(a.h, "pasteas", &[to]);
}
/// Files on the clipboard, and whether they were cut (then the clipboard is emptied: they can be moved only once).
pub unsafe fn clip_get(h: HWND) -> (Vec<W>, bool) { clip_read(h, true) }
/// Without forgetting files that were cut.
pub unsafe fn clip_look(h: HWND) -> (Vec<W>, bool) { clip_read(h, false) }
unsafe fn clip_read(h: HWND, take: bool) -> (Vec<W>, bool) {
    // The clipboard belongs to the user, so tests bring their files with them.
    let t = env("FEATHER_FILES"); if cfg!(feature = "hidden-desktop-tests") { return (t.split(|&c| c == 59).filter(|f| !f.is_empty()).map(|f| f.to_vec()).collect(), false); }
    if OpenClipboard(h) == 0 { return (vec![], false); }
    let h = GetClipboardData(CF_HDROP as u32); let files = if h.is_null() { vec![] } else { dropped(h as _) };
    let e = GetClipboardData(effect_fmt()); let cut = !e.is_null() && { let q = GlobalLock(e) as *const u32; let c = !q.is_null() && *q & 2 != 0; GlobalUnlock(e); c };
    if cut && take { EmptyClipboard(); } CloseClipboard(); (files, cut)
}
unsafe fn create(dir: bool) {
    let a = app(); let p = a.act; let d = a.panes[p].path().clone(); if d.is_empty() { return; }
    let t = if dir { helper::unique(&d, &u("New folder"), "") } else { helper::unique(&d, &u("New file"), ".txt") };
    let ok = if dir { CreateDirectoryW(lp(&t).as_ptr(), null()) != 0 } else { let h = CreateFileW(lp(&t).as_ptr(), GENERIC_WRITE, 0, null(), CREATE_NEW, FILE_ATTRIBUTE_NORMAL, null_mut()); if h != INVALID_HANDLE_VALUE { CloseHandle(h); true } else { false } };
    if ok { if a.panes[p].search { show(p); } select_after(p, &[base(&t).to_vec()], true); reload(p, false); }
    else { let e = GetLastError(); if dir && e == ERROR_ACCESS_DENIED { helper::run(a.h, "mkdir", &[d, base(&t).to_vec()]); } else { note(&error_text(e)); } }
}
unsafe fn rename(from: &[u16], name: &[u16]) {
    let bad = name.iter().any(|&c| c < 32 || "\\/:*?\"<>|".encode_utf16().any(|b| b == c)); if bad { note(&u("A name can't contain \\ / : * ? \" < > |")); return; }
    let to = join(&parent(from), name); if to == from || name.is_empty() { return; }
    let a = app(); let p = a.act;
    if MoveFileW(lp(from).as_ptr(), lp(&to).as_ptr()) != 0 { if let Some(t) = a.tags.remove(&low(from)) { a.tags.insert(low(&to), t); save_tags(); } if let Some(t) = a.notes.remove(&low(from)) { a.notes.insert(low(&to), t); save_notes(); } a.undo.push(Undo::Rename(vec![(from.to_vec(), to)])); a.redo.clear(); if a.panes[p].search { note(&u("Renamed. Search again to refresh the results.")); } else { select_after(p, &[name.to_vec()], false); reload(p, false); } }
    else { let e = GetLastError(); if e == ERROR_ACCESS_DENIED { helper::run(a.h, "rename", &[from.to_vec(), name.to_vec()]); } else { note(&error_text(e)); } }
}
/// What a song says about itself. Kept while the names are being typed: reading it takes a moment.
pub unsafe fn music(f: &[u16], k: &str) -> Option<W> {
    use windows_sys::Win32::{Foundation::PROPERTYKEY, System::{Com::StructuredStorage::{PropVariantClear, PROPVARIANT}, LibraryLoader::*}, UI::Shell::PropertiesSystem::SHGetPropertyStoreFromParsingName};
    static mut KEPT: BTreeMap<(W, String), W> = BTreeMap::new(); let id = (f.to_vec(), String::from(k)); if let Some(t) = KEPT.get(&id) { return Some(t.clone()).filter(|t| !t.is_empty()); }
    let m = guid(0x56A3372E, 0xCE9C, 0x11D2, [0x9F, 0x0E, 0x00, 0x60, 0x97, 0xC6, 0x86, 0xF6]); let key = match k { "artist" => PROPERTYKEY { fmtid: m, pid: 2 }, "album" => PROPERTYKEY { fmtid: m, pid: 4 }, "year" => PROPERTYKEY { fmtid: m, pid: 5 }, "track" => PROPERTYKEY { fmtid: m, pid: 7 }, _ => PROPERTYKEY { fmtid: guid(0xF29F85E0, 0x4FF9, 0x1068, [0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9]), pid: 2 } };
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); let mut s: P = null_mut(); let mut t: W = vec![]; let lib = LoadLibraryExW(uz("propsys.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    if let (true, Some(show)) = (SHGetPropertyStoreFromParsingName(z(f).as_ptr(), null_mut(), 0, &crate::bar::STORE, &mut s) >= 0 && !s.is_null(), GetProcAddress(lib, b"PSFormatForDisplayAlloc\0".as_ptr())) {
        let show: unsafe extern "system" fn(*const PROPERTYKEY, *const PROPVARIANT, i32, *mut *mut u16) -> i32 = core::mem::transmute(show); let mut v: PROPVARIANT = zeroed();
        if vt::<unsafe extern "system" fn(P, *const PROPERTYKEY, *mut PROPVARIANT) -> i32>(s, 5)(s, &key, &mut v) >= 0 && v.Anonymous.Anonymous.vt != 0 { let mut q = null_mut(); if show(&key, &v, 0, &mut q) >= 0 && !q.is_null() { t = from_ptr(q).iter().copied().filter(|&c| c >= 32 && !(0x200e..=0x202e).contains(&c)).map(|c| if "\\/:*?\"<>|".encode_utf16().any(|b| b == c) { 95 } else { c }).collect(); CoTaskMemFree(q as _); } PropVariantClear(&mut v); }
    } release(s); if k == "track" && t.len() == 1 { t.insert(0, 48); } KEPT.insert(id, t.clone()); Some(t).filter(|t| !t.is_empty())
}
/// What a word between < and > stands for in a new name.
fn place(k: &str, stem: &[u16], file: &[u16]) -> Option<W> {
    use windows_sys::Win32::System::Time::*; let upper = |t: &[u16]| { let mut v = t.to_vec(); unsafe { CharUpperBuffW(v.as_mut_ptr(), v.len() as u32); } v };
    let stamp = |day: bool| unsafe { let mut a: WIN32_FILE_ATTRIBUTE_DATA = zeroed(); if GetFileAttributesExW(lp(file).as_ptr(), GetFileExInfoStandard, &mut a as *mut _ as _) == 0 { return None; } let (mut g, mut l): (SYSTEMTIME, SYSTEMTIME) = zeroed(); FileTimeToSystemTime(&a.ftLastWriteTime, &mut g); SystemTimeToTzSpecificLocalTime(null(), &g, &mut l); Some(u(&if day { format!("{:04}-{:02}-{:02}", l.wYear, l.wMonth, l.wDay) } else { format!("{:02}.{:02}.{:02}", l.wHour, l.wMinute, l.wSecond) })) };
    match k {
        "date" => stamp(true), "time" => stamp(false), "upper" => Some(upper(stem)), "lower" => Some(low(stem)), "folder" => { let p = parent(file); Some(base(&p).iter().copied().filter(|&c| c != 58 && c != 92).collect()) }
        "title" => { let mut v = low(stem); let mut new = true; for i in 0..v.len() { if new { v[i] = upper(&v[i..i + 1])[0]; } new = [32, 45, 95, 46, 40].contains(&v[i]); } Some(v) }
        "artist" | "song" | "album" | "track" | "year" => unsafe { music(file, k) },
        "taken" => crate::more::taken(&fs::read(file, 256 << 10).unwrap_or_default()).map(|t| u(&t)),
        // Some letters of the old name: <3>, <1-4> or <5->.
        _ => { let (a, b) = k.split_once('-').unwrap_or((k, k)); let a = if a.is_empty() { 1 } else { a.parse::<usize>().ok()? }; let b = if b.is_empty() { usize::MAX } else { b.parse::<usize>().ok()? }; if a == 0 || b < a || k == "-" { return None; } Some(stem.iter().copied().skip(a - 1).take(b - a + 1).collect()) }
    }
}
/// New name for one file of a bulk rename. "old => new" replaces text; otherwise * is the old name and ### a counter.
fn pattern(pat: &[u16], file: &[u16], n: usize) -> W {
    let name = base(file); let e = ext(name); let dot = if e.is_empty() { name.len() } else { name.len() - e.len() - 1 }; let (stem, tail) = name.split_at(dot);
    let s = String::from_utf16_lossy(pat);
    if let Some((a, b)) = s.split_once(" => ") { return if a.is_empty() { name.to_vec() } else { cat(&[&u(&String::from_utf16_lossy(stem).replace(a, b)), tail]) }; }
    let mut o = vec![]; let mut i = 0;
    while i < pat.len() { if pat[i] == 60 { if let Some((t, l)) = pat[i..].iter().position(|&c| c == 62).and_then(|e| Some((place(&String::from_utf16_lossy(&pat[i + 1..i + e]).to_ascii_lowercase(), stem, file)?, e))) { o.extend(t); i += l + 1; continue; } } match pat[i] { 42 => o.extend_from_slice(stem), 35 => { let mut w = 1; while pat.get(i + 1) == Some(&35) { w += 1; i += 1; } o.extend(format!("{:0w$}", n, w = w).encode_utf16()); } c => o.push(c) } i += 1; }
    o.extend_from_slice(tail); o
}
/// The new path of every file, and what is wrong with them, if anything.
unsafe fn plan(pat: &[u16], files: &[W]) -> (Vec<W>, W) {
    let to: Vec<W> = files.iter().enumerate().map(|(i, f)| join(&parent(f), &pattern(pat, f, i + 1))).collect();
    let bad = if to.iter().any(|t| { let n = base(t); n.windows(7).any(|w| is(w, "<taken>")) }) { u("Some of these have no note of when they were taken") }
        else if to.iter().any(|t| ["<artist>", "<song>", "<album>", "<track>", "<year>"].iter().any(|k| base(t).windows(k.len()).any(|w| is(w, k)))) { u("Some of these don't say that about their music") }
        else if to.iter().any(|t| { let n = base(t); n.is_empty() || n.iter().any(|&c| c < 32 || [34, 42, 47, 58, 60, 62, 63, 124].contains(&c)) }) || pat.contains(&92) { u("A name can't be empty or contain \\ / : * ? \" < > |") }
        else if to.iter().map(|t| low(t)).collect::<BTreeSet<W>>().len() != to.len() { u("Two files would get the same name. Add a # counter") }
        else if let Some((_, t)) = files.iter().zip(&to).find(|(f, t)| !eqi(f, t) && exists(t)) { cat(&[&u("Already exists: "), base(t)]) } else { vec![] };
    (to, bad)
}
unsafe fn bulk(files: Vec<W>) {
    let Some(pat) = prompt("Rename several files", "* old name   ### counter   <date> <time> <taken> <lower> <upper> <title> <folder> <1-4>  songs: <track> <artist> <song> <album>  or:  old => new", &u("* (#)"), &files) else { return };
    let (to, bad) = plan(&pat, &files); if !bad.is_empty() { note(&cat(&[&u("Nothing renamed: "), &bad])); return; }
    let mut done = vec![]; let mut err = 0;
    for (f, t) in files.iter().zip(&to) { if f == t { continue; } if MoveFileW(lp(f).as_ptr(), lp(t).as_ptr()) == 0 { err = GetLastError(); break; } done.push((f.clone(), t.clone())); }
    note(&cat(&[&u(&format!("Renamed {} of {}. ", done.len(), files.len())), &if err != 0 { error_text(err) } else { vec![] }]));
    let p = app().act; let names: Vec<W> = to.iter().map(|t| base(t).to_vec()).collect();
    if !done.is_empty() { app().undo.push(Undo::Rename(done)); app().redo.clear(); }
    if !app().panes[p].search { select_after(p, &names, false); reload(p, false); }
}

// ---------------------------------------------------------------- small input window
struct Prompt { edit: HWND, hint: W, done: i32, files: Vec<W>, to: Vec<W>, bad: W }
const SHOWN: usize = 8;
static mut PROMPT: *mut Prompt = null_mut();
unsafe extern "system" fn prompt_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CLOSE => { (*PROMPT).done = 2; 0 }
        WM_COMMAND if (w >> 16) as u32 == EN_CHANGE && !(*PROMPT).files.is_empty() => { let q = &mut *PROMPT; (q.to, q.bad) = plan(&get_text(l as _), &q.files); let mut r = zeroed(); GetClientRect(h, &mut r); r.top = px(76); InvalidateRect(h, &r, 1); 0 }
        WM_CTLCOLOREDIT => edit_color(w as _),
        WM_ERASEBKGND => { let mut r = zeroed(); GetClientRect(h, &mut r); fill(w as _, &r, colors().panel); let mut t = rc(px(16), px(12), r.right - px(16), px(36)); text(w as _, app().font, &(*PROMPT).hint, &mut t, colors().dim, 0); let b = rc(px(14), px(40), r.right - px(14), px(72)); round(w as _, &b, colors().field, colors().line);
            // Before and after of the first few files.
            let q = &*PROMPT; let (dc, mid) = (w as HDC, (r.left + r.right) / 2); let mut y = px(82);
            for (f, t) in q.files.iter().zip(&q.to).take(SHOWN) { text(dc, app().font, base(f), &mut rc(px(16), y, mid - px(14), y + px(22)), colors().dim, 0); text(dc, app().font, &[0x2192], &mut rc(mid - px(12), y, mid + px(8), y + px(22)), colors().dim, 0); text(dc, app().font, base(t), &mut rc(mid + px(10), y, r.right - px(16), y + px(22)), if f == t { colors().dim } else { colors().text }, 0); y += px(22); }
            if !q.files.is_empty() { let more = q.files.len().saturating_sub(SHOWN); let (t, c) = if !q.bad.is_empty() { (q.bad.clone(), 0x5A6CFF) } else if more > 0 { (u(&format!("and {} more", more)), colors().dim) } else { (vec![], 0) }; text(dc, app().font, &t, &mut rc(px(16), y + px(2), r.right - px(16), y + px(26)), c, 0); }
            1 }
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe fn prompt(title: &str, hint: &str, init: &[u16], files: &[W]) -> Option<W> {
    let a = app(); let cls = uz("FeatherPrompt"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(prompt_proc); wc.lpszClassName = cls.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); RegisterClassW(&wc);
    let mut st = Prompt { edit: null_mut(), hint: u(hint), done: 0, files: files.to_vec(), to: vec![], bad: vec![] }; if !files.is_empty() { (st.to, st.bad) = plan(init, files); } PROMPT = &mut st;
    let mut r = zeroed(); GetWindowRect(a.h, &mut r); let (w, h) = if files.is_empty() { (px(460), px(130)) } else { (px(620), px(160) + px(22) * files.len().min(SHOWN) as i32) };
    let d = CreateWindowExW(WS_EX_DLGMODALFRAME, cls.as_ptr(), uz(title).as_ptr(), WS_POPUP | WS_CAPTION | WS_SYSMENU, (r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2, w, h, a.h, null_mut(), null_mut(), null());
    theme::apply(d, a.dark);
    let mut c = zeroed(); GetClientRect(d, &mut c);
    st.edit = CreateWindowExW(0, uz("EDIT").as_ptr(), z(init).as_ptr(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, px(22), px(47), c.right - px(44), px(20), d, null_mut(), null_mut(), null());
    send(st.edit, WM_SETFONT, a.font as usize, 0); send(st.edit, EM_SETSEL, 0, -1);
    EnableWindow(a.h, 0); ShowWindow(d, SW_SHOW); SetFocus(st.edit);
    let mut m: MSG = zeroed();
    while (*PROMPT).done == 0 && GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if m.message == WM_KEYDOWN && m.wParam == VK_RETURN as usize { if (*PROMPT).bad.is_empty() { (*PROMPT).done = 1; } else { MessageBeep(0); } } else if m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE as usize { (*PROMPT).done = 2; } else { TranslateMessage(&m); DispatchMessageW(&m); }
    }
    let t = get_text(st.edit); let ok = (*PROMPT).done == 1; EnableWindow(a.h, 1); DestroyWindow(d); SetFocus(a.panes[a.act].list); if ok && !t.is_empty() { Some(t) } else { None }
}

// ---------------------------------------------------------------- commands
fn locked(f: &[u16]) -> &'static str { if crate::ext::linux(f) { "Linux drives are only read: Feather never writes to them" } else { LOCKED } }
const LOCKED: &str = "Only ZIP archives can be changed, and only by adding, deleting, renaming and new folders. Extract it first.";
unsafe fn command(id: u32) {
    let a = app(); let p = a.act; let h = a.h;
    if let Some((f, d)) = arc::inside(a.panes[p].path()) { match id {
        cmd::COPY => { let s = picked(p); if !s.is_empty() { take("arccopy", vec![f, d], &s); } return; }
        cmd::OTHERMOVE => return command(cmd::OTHERCOPY), cmd::MOVETO => return command(cmd::COPYTO),
        cmd::UNZIPHERE => { let s = picked(p); let to = parent(&f); take("arcget", vec![to, f, d], &s); return; }
        cmd::SIZES => { note(&u("The sizes of folders in an archive are shown already")); return; }
        cmd::PASTE if helper::can_change(&f) => { let (files, cut) = clip_get(h); if files.is_empty() { note(&u("There are no files on the clipboard")); } else { let to = a.panes[p].path().clone(); transfer(!cut, to, files); } return; }
        cmd::DELETE | cmd::PURGE | cmd::RENAME | cmd::NEWDIR if helper::can_change(&f) => {
            if a.panes[p].search { note(&u("Open the folder first")); return; } let n = f.len() + 1; let s: Vec<W> = picked(p).iter().filter(|x| x.len() > n).map(|x| x[n..].to_vec()).collect(); let mut v = vec![f, d.clone()];
            if id == cmd::DELETE || id == cmd::PURGE { if s.is_empty() { return; } v.push(u("delete")); v.extend(s); }
            else { let old = if id == cmd::RENAME { let [o] = &s[..] else { note(&u("Inside an archive, rename one at a time")); return }; Some(o.clone()) } else { None };
                let Some(t) = prompt(if old.is_some() { "Rename" } else { "New folder" }, "Name in the archive", &old.as_ref().map_or(u("New folder"), |o| base(o).to_vec()), &[]) else { return }; let t = u(String::from_utf16_lossy(&t).trim().trim_end_matches('.')); if t.is_empty() { return; } if t.iter().any(|&c| c < 32 || [34, 42, 47, 58, 60, 62, 63, 92, 124].contains(&c)) { note(&u("A name can't have any of these: \\ / : * ? \" < > |")); return; }
                a.made = t.clone(); if let Some(o) = old { v.push(u("rename")); let to = if d.is_empty() { t } else { join(&d, &t) }; if o == to { return; } v.push(o); v.push(to); } else { v.push(u("folder")); v.push(t); } }
            note(&u("Changing the archive...")); helper::run(h, "zipedit", &v); return;
        }
        cmd::NEWDIR | cmd::NEWFILE | cmd::CUT | cmd::PASTE | cmd::PASTELNK | cmd::PASTELINK | cmd::DELETE | cmd::PURGE | cmd::RENAME | cmd::GATHER | cmd::TIDY | cmd::HOLLOW | cmd::SWAP | cmd::FLAT | cmd::MANY | cmd::FRESH | cmd::ONLYREAD | cmd::HIDE => { note(&u(locked(&f))); return; }
        cmd::PROPS | cmd::TERM | cmd::ZIP | cmd::UNZIP | cmd::HASH | cmd::EDIT | cmd::PACK..=cmd::PACK5 | cmd::SPACE | cmd::SAME | cmd::PIN | cmd::INSIDE | cmd::SHRINK | cmd::INUSE | cmd::UPDATE | cmd::DIFF | cmd::TOJPG..=cmd::VERIFY | cmd::CLEAN | cmd::SEAL | cmd::BACKUP | cmd::TRUST..=cmd::NOTE | cmd::DEAD..=cmd::PLAY => { note(&u("That does not work inside an archive")); return; }
        _ => {}
    } }
    match id {
        cmd::BACK => history(p, true), cmd::FORWARD => history(p, false), cmd::UP => up(p),
        cmd::REFRESH => { sidebar(); reload(p, true); }
        cmd::NEWDIR => create(true), cmd::NEWFILE => create(false),
        cmd::VIEW | cmd::DETAILS | cmd::LIST | cmd::ICONS => { set_view(match id { cmd::VIEW => (a.view + 1) % 3, cmd::DETAILS => 0, cmd::LIST => 1, _ => 2 }); keep_look(p); }
        cmd::VIEWALL => { let t = a.panes[p].tab(); a.base = (a.view, t.col, t.desc); a.folders.clear(); save_looks(); note(&u("All folders now look like this one, until you change them")); }
        cmd::DUAL => {
            a.dual = !a.dual;
            if a.dual { if a.panes[1].tabs.is_empty() { let t = a.panes[0].path().clone(); a.panes[1].tabs.push(Tab { path: t, ..Default::default() }); } layout(); show(1); }
            else { unwatch(1); GEN[1].fetch_add(1, Relaxed); a.panes[1].l = Listing::default(); send(a.panes[1].list, LVM_SETITEMCOUNT, 0, 0); activate(0); layout(); }
        }
        cmd::PREVIEW => { a.preview = !a.preview; if !a.preview { a.pgen += 1; PREV.store(a.pgen, Relaxed); clear_prev(); a.pfile.clear(); } layout(); prev_soon(); }
        cmd::MENU => main_menu(),
        cmd::HIDDEN => { a.hidden = !a.hidden; for i in 0..=a.dual as usize { if a.panes[i].search { reload(i, false) } else { arrange(i) } } note(&u(if a.hidden { "Showing hidden files" } else { "Hiding hidden files" })); }
        cmd::OPEN => open_sel(false),
        cmd::OPENTAB => open_sel(true),
        cmd::NEWTAB => { let t = a.panes[p].path().clone(); new_tab(p, t, true) }
        cmd::CLOSETAB => close_tab(p, a.panes[p].cur),
        cmd::REOPEN => if let Some(t) = a.closed.pop() { new_tab(p, t, true) },
        cmd::NEXTTAB | cmd::PREVTAB => { let q = &mut a.panes[p]; let n = q.tabs.len(); if n > 1 { q.cur = (q.cur + if id == cmd::NEXTTAB { 1 } else { n - 1 }) % n; q.keep = None; show(p); } }
        cmd::COPY => clip_files(false), cmd::CUT => clip_files(true), cmd::PASTE => paste(), cmd::PASTELNK | cmd::PASTELINK => { let d = a.panes[p].path().clone(); if d.is_empty() || a.panes[p].search { note(&u("Open the folder first")); return; } let (v, _) = clip_look(h); if v.is_empty() { note(&u("There are no files on the clipboard")); } else { let mut q = vec![d]; q.extend(v); helper::run(h, if id == cmd::PASTELINK { "link" } else { "lnk" }, &q); } }
        cmd::DELETE | cmd::PURGE => { let s = picked(p); if !s.is_empty() && !a.panes[p].path().is_empty() { if id == cmd::DELETE { a.undo.push(Undo::Delete(s.clone(), clock())); a.redo.clear(); } helper::run(h, if id == cmd::DELETE { "delete" } else { "purge" }, &s); } }
        cmd::RENAME => { let s = picked(p); if a.panes[p].path().is_empty() { } else if s.len() > 1 { bulk(s); } else if let Some(&r) = rows(p).first() { SetFocus(a.panes[p].list); send(a.panes[p].list, LVM_EDITLABELW, r, 0); } }
        cmd::SELALL => state(a.panes[p].list, -1, 2, 2),
        cmd::INVERT => { let s: BTreeSet<usize> = rows(p).into_iter().collect(); for r in 0..a.panes[p].l.view.len() { state(a.panes[p].list, r as i32, if s.contains(&r) { 0 } else { 2 }, 2); } }
        cmd::UNDO => revert(true), cmd::REDO => revert(false),
        cmd::COPYPATH => { let mut s = picked(p); if s.is_empty() { s.push(a.panes[p].path().clone()); } clip_text(a.h, &s.join(&[13u16, 10][..])); note(&u("Path copied")); }
        cmd::PROPS => { let mut s = picked(p); if s.is_empty() { s.push(a.panes[p].path().clone()); } if !s[0].is_empty() { helper::run(h, "props", &s); } }
        cmd::TERM => { let t = a.panes[p].path().clone(); if !t.is_empty() { helper::run(h, "term", &[t]); } }
        cmd::ZIP | cmd::UNZIP => { let mut s = picked(p); if id == cmd::UNZIP { s.retain(|f| helper::is_archive(f)); } if !s.is_empty() { note(&u(if id == cmd::ZIP { "Compressing..." } else { "Extracting..." })); helper::run(h, if id == cmd::ZIP { "zip" } else { "unzip" }, &s); } }
        cmd::UNZIPHERE => { let mut s = picked(p); s.retain(|f| helper::is_archive(f)); if !s.is_empty() { note(&u("Extracting...")); helper::run(h, "unziphere", &s); } }
        cmd::PACK..=cmd::PACK5 => { let s = picked(p); if !s.is_empty() { note(&u("Compressing...")); helper::run(h, &format!("pack {}", crate::arc::WRITE[(id - cmd::PACK) as usize].1), &s); } }
        cmd::NAMES => { let s = picked(p); if !s.is_empty() { clip_text(a.h, &s.iter().map(|f| base(f).to_vec()).collect::<Vec<W>>().join(&[13u16, 10][..])); note(&u(if s.len() == 1 { "Name copied" } else { "Names copied" })); } }
        cmd::PICKBY => if let Some(t) = prompt("Select by name", "Part of the name, or a pattern such as *.jpg; *.png", &[], &[]) {
            let pats: Vec<W> = low(&t).split(|&c| c == 59).map(|q| { let q = String::from_utf16_lossy(q); u(q.trim()) }).filter(|q| !q.is_empty()).collect(); if pats.is_empty() { return; } let l = a.panes[p].list; state(l, -1, 0, 2); let mut n = 0;
            for r in 0..a.panes[p].l.view.len() { let g = &a.panes[p].l; let Some(e) = g.at(r) else { continue }; let name = base(g.name(e)).to_vec(); if pats.iter().any(|q| matches(q, &name)) { state(l, r as i32, if n == 0 { 3 } else { 2 }, if n == 0 { 3 } else { 2 }); if n == 0 { send(l, LVM_ENSUREVISIBLE, r, 0); } n += 1; } } SetFocus(l); status(); note(&u(&format!("Selected {}", n)));
        },
        cmd::NARROW => {
            const SIZE: [(&str, &str); 5] = [("Under 100 KB", "<100kb"), ("100 KB to 10 MB", "100kb-10mb"), ("Over 10 MB", ">10mb"), ("Over 100 MB", ">100mb"), ("Over 1 GB", ">1gb")]; const DATE: [(&str, &str); 5] = [("Today", "today"), ("Yesterday", "yesterday"), ("Last 7 days", "week"), ("Last 30 days", "month"), ("Last year", "year")];
            let kinds = ["Pictures", "Videos", "Music", "Documents", "Archives", "Programs", "Code", "Folders"]; let m = CreatePopupMenu(); for (i, n) in kinds.iter().enumerate() { add(m, 1 + i as u32, n); } let (x, y) = (CreatePopupMenu(), CreatePopupMenu()); for i in 0..5 { add(x, 20 + i as u32, SIZE[i].0); add(y, 30 + i as u32, DATE[i].0); } add(m, 0, "");
            AppendMenuW(m, MF_POPUP, x as usize, uz("Size").as_ptr()); AppendMenuW(m, MF_POPUP, y as usize, uz("Changed").as_ptr()); let f = a.panes[p].filter.clone(); if !f.is_empty() { add(m, 0, ""); add(m, 40, "Show everything"); }
            let mut r = zeroed(); GetWindowRect(a.find, &mut r); let k = TrackPopupMenuEx(m, TPM_RETURNCMD, r.left, r.bottom, a.h, null()) as usize; DestroyMenu(m); let t = match k { 0 => return, 1..=8 => format!("kind:{}", fs::KINDS[k - 1].0), 20..=24 => format!("size:{}", SIZE[k - 20].1), 30..=34 => format!("date:{}", DATE[k - 30].1), _ => String::new() };
            // A second choice of the same sort takes the place of the first; the others stay.
            let old = String::from_utf16_lossy(&f); let (old, text) = match old.find("text:") { Some(i) => old.split_at(i), None => (&old[..], "") }; let key = t.split(':').next().unwrap_or(""); let mut v: Vec<&str> = old.split(' ').filter(|w| !w.is_empty() && !w.to_lowercase().starts_with(&format!("{}:", key))).collect(); if !t.is_empty() { v.push(&t); if !text.is_empty() { v.push(text); } } else { v.clear(); }
            let new = u(&v.join(" ")); set_text(a.find, &new); KillTimer(a.h, T_FILTER); let again = a.panes[p].search; a.panes[p].filter = new; if again { a.panes[p].search = !a.panes[p].filter.is_empty(); reload(p, false); } else { arrange(p); } SetFocus(a.panes[p].list);
        }
        cmd::GATHER => {
            let s = picked(p); let d = a.panes[p].path().clone(); if s.is_empty() || d.is_empty() { return; } if a.panes[p].search { note(&u("Open the folder first: search results can be from several folders")); return; }
            let first = base(&s[0]); let dot = first.iter().rposition(|&c| c == 46).filter(|&i| i > 0 && attrs(&s[0]) & DIR == 0).unwrap_or(first.len()); let init = if s.len() == 1 { first[..dot].to_vec() } else { u("New folder") };
            let Some(t) = prompt("Put into a new folder", &format!("Name of the folder for {} item(s)", s.len()), &init, &[]) else { return }; let t = u(String::from_utf16_lossy(&t).trim()); if t.is_empty() { return; } if t.iter().any(|&c| c < 32 || [34, 42, 47, 58, 60, 62, 63, 92, 124].contains(&c)) || t.iter().all(|&c| c == 46) { note(&u("A name can't have any of these: \\ / : * ? \" < > |")); return; }
            let to = join(&d, &t); if s.iter().any(|f| eqi(f, &to)) { note(&u("One of the selected items has that name")); return; } if !is_dir(&to) && CreateDirectoryW(lp(&to).as_ptr(), null()) == 0 { note(&error_text(GetLastError())); return; } a.made = t; transfer(false, to, s);
        }
        cmd::TIDY => {
            if a.panes[p].path().is_empty() { return; } if a.panes[p].search { note(&u("Open the folder first: search results can be from several folders")); return; } let d = a.panes[p].path().clone();
            let m = CreatePopupMenu(); add(m, 1, "By kind: Pictures, Videos, Documents..."); add(m, 2, "By month of the last change: 2026-05"); add(m, 3, "By year of the last change: 2026"); add(m, 4, "By file ending: jpg, pdf..."); let mut r = zeroed(); GetWindowRect(a.panes[p].list, &mut r); let k = TrackPopupMenuEx(m, TPM_RETURNCMD, r.left + 40, r.top + 40, h, null()); DestroyMenu(m); if k == 0 || a.panes[p].search || *a.panes[p].path() != d { return; }
            // The selected files, or else all that are shown. Folders, hidden files and shortcuts stay where they are.
            let some = rows(p); let g = &a.panes[p].l; let rows: Vec<usize> = if some.is_empty() { (0..g.view.len()).collect() } else { some }; let mut v: Vec<(W, W)> = vec![];
            for r in rows { let Some(e) = g.at(r) else { continue }; if e.attr & (DIR | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 { continue; } let n = g.name(e); let x = low(ext(n)); if is(&x, "lnk") || is(&x, "url") { continue; }
                if x.is_empty() && k != 2 && k != 3 { continue; } let to = match k { 1 => match fs::KINDS.iter().position(|q| q.1.split(' ').any(|y| is(&x, y))) { Some(i) => u(["Pictures", "Videos", "Music", "Documents", "Archives", "Programs", "Code"][i]), None => continue }, 4 => x,
                    _ => { let f = FILETIME { dwLowDateTime: e.time as u32, dwHighDateTime: (e.time >> 32) as u32 }; let (mut s, mut t): (SYSTEMTIME, SYSTEMTIME) = zeroed(); if e.time == 0 || FileTimeToSystemTime(&f, &mut s) == 0 || SystemTimeToTzSpecificLocalTime(null(), &s, &mut t) == 0 { continue; } u(&if k == 2 { format!("{:04}-{:02}", t.wYear, t.wMonth) } else { format!("{:04}", t.wYear) }) } };
                v.push((join(&d, n), join(&join(&d, &to), n))); }
            if v.is_empty() { note(&u("Nothing here to put into folders")); return; } let mut dirs: Vec<W> = v.iter().map(|x| parent(&x.1)).collect(); dirs.sort(); dirs.dedup();
            if MessageBoxW(h, uz(&format!("Move {} file(s) into {} folder(s) here?\n\nCtrl+Z brings the files back.", v.len(), dirs.len())).as_ptr(), uz("Put into folders").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION) != IDOK { return; }
            dirs.retain(|q| CreateDirectoryW(lp(q).as_ptr(), null()) != 0); let all = v.len(); v.retain(|x| MoveFileExW(lp(&x.0).as_ptr(), lp(&x.1).as_ptr(), 0) != 0); let n = v.len(); for q in &dirs { RemoveDirectoryW(lp(q).as_ptr()); } // only goes if nothing went in
            if n > 0 { a.undo.push(Undo::Move(v)); a.redo.clear(); } note(&u(&if n == all { format!("Moved {} file(s)", n) } else { format!("Moved {} file(s); {} stayed: the name is taken, or the file is in use", n, all - n) })); reload(p, true);
        }
        cmd::SWAP => {
            let mut s = picked(p); s.retain(|f| !is_dir(f)); if s.is_empty() || a.panes[p].path().is_empty() { note(&u("Select the text files first")); return; }
            let Some(t) = prompt("Replace text in files", "old text => new text   Capitals count. It says what it found before it changes anything", &[], &[]) else { return };
            if !String::from_utf16_lossy(&t).split_once(" =>").is_some_and(|x| !x.0.is_empty()) { note(&u("Type it like this: old text => new text")); return; } note(&u("Looking for the text...")); let mut v = vec![t]; v.extend(s); helper::run(h, "swap", &v);
        }
        cmd::FLAT => {
            let d = a.panes[p].path().clone(); if d.is_empty() { return; } if a.panes[p].search { note(&u("Open the folder first: search results can be from several folders")); return; }
            // The selected folders, or else all. Links, hidden folders and projects with their own order stay as they are.
            let some = rows(p); let g = &a.panes[p].l; let rows: Vec<usize> = if some.is_empty() { (0..g.view.len()).collect() } else { some }; let mut dirs: Vec<W> = rows.into_iter().filter_map(|r| g.at(r)).filter(|e| e.attr & (DIR | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT) == DIR).map(|e| join(&d, g.name(e))).collect();
            let mut from: Vec<W> = vec![]; while let Some(q) = dirs.pop() {
                let (mut f, mut s, mut own) = (vec![], vec![], false); fs::each(&q, |n, at, _, _, _| { if is(n, ".git") || is(n, "node_modules") { own = true; } if at & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0 { if at & DIR == 0 { f.push(join(&q, n)); } else if at & FILE_ATTRIBUTE_REPARSE_POINT == 0 { s.push(join(&q, n)); } } true });
                if !own { from.extend(f); dirs.extend(s); } if from.len() > 20000 { note(&u("More than 20000 files: select fewer folders")); return; }
            }
            if from.is_empty() { note(&u("No files in the folders here")); return; } from.sort_by(|a, b| fs::natcmp(a, b));
            if MessageBoxW(h, uz(&format!("Move {} file(s) out of their subfolders into this folder?\n\nIf a name is taken, the file gets a number. The empty folders stay. Ctrl+Z brings the files back.", from.len())).as_ptr(), uz("Bring files out").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION) != IDOK { return; }
            let all = from.len(); let mut v: Vec<(W, W)> = vec![]; for f in from { let n = base(&f); let e = ext(n); let s = if e.is_empty() { n } else { &n[..n.len() - e.len() - 1] }; let to = helper::unique(&d, s, &if e.is_empty() { String::new() } else { format!(".{}", String::from_utf16_lossy(e)) }); if MoveFileExW(lp(&f).as_ptr(), lp(&to).as_ptr(), 0) != 0 { v.push((f, to)); } }
            let n = v.len(); if n > 0 { a.undo.push(Undo::Move(v)); a.redo.clear(); } note(&u(&if n == all { format!("Moved {} file(s)", n) } else { format!("Moved {} file(s); {} stayed: in use or protected", n, all - n) })); reload(p, true);
        }
        cmd::EDIT => { let s = picked(p); let s: Vec<W> = s.into_iter().filter(|f| !is_dir(f)).take(9).collect(); if s.is_empty() { note(&u("Select a file first")); } for f in s { crate::edit::open(&f); } }
        cmd::HASH => { let s = picked(p); if s.len() == 1 { helper::run(h, "hash", &s); } }
        cmd::SIZES => { let q = &mut a.panes[p]; if q.path().is_empty() { return; } SIZEGEN[p].fetch_add(1, Relaxed); let jobs = q.l.view.iter().filter(|&&i| q.l.ents[i as usize].attr & (DIR | FILE_ATTRIBUTE_REPARSE_POINT) == DIR).map(|&i| (i, join(q.path(), q.l.name(&q.l.ents[i as usize])))).collect(); note(&u("Calculating folder sizes...")); fs::sizes(h as usize, p, jobs); }
        cmd::PIN => { let s = picked(p); let t = s.into_iter().next().filter(|f| is_dir(f)).unwrap_or_else(|| a.panes[p].path().clone()); if t.is_empty() { return; } if let Some(i) = a.pins.iter().position(|x| eqi(x, &t)) { a.pins.remove(i); } else { a.pins.push(t); } sidebar(); save(); }
        cmd::OTHERCOPY | cmd::OTHERMOVE => if a.dual { let d = a.panes[1 - p].path().clone(); let s = picked(p); transfer(id == cmd::OTHERCOPY, d, s); } else { command(if id == cmd::OTHERCOPY { cmd::COPYTO } else { cmd::MOVETO }); },
        cmd::COPYTO | cmd::MOVETO => { let s = picked(p); if s.is_empty() { note(&u("Select something first")); return; } let n = s.len() * 2 + (id == cmd::MOVETO) as usize; a.going = (id == cmd::COPYTO, s); go_box(n); }
        cmd::SWITCH => if a.dual { activate(1 - p) },
        cmd::ADDR => { fields(); typing(true); SHAutoComplete(a.addr, SHACF_FILESYS_DIRS); SetFocus(a.addr); send(a.addr, EM_SETSEL, 0, -1); }
        cmd::FIND => { SetFocus(a.find); send(a.find, EM_SETSEL, 0, -1); }
        cmd::NEWWIN => { let mut l = cat(&[&[34], &exe(), &u("\" \""), a.panes[p].path(), &u(if a.panes[p].path().last() == Some(&92) { "\\\"" } else { "\"" }), &[0]]); launch(&mut l); }
        cmd::WM => { let w = FindWindowW(uz("FeatherWM").as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_CLOSE, 0, 0); note(&u("Window manager stopped")); } else { let mut l = cat(&[&[34], &exe(), &u("\" --wm\0")]); launch(&mut l); note(&u("Window manager running: Alt+T tiles windows, tray icon has the rest")); } }
        cmd::BAR => { let w = FindWindowW(uz("FeatherBar").as_ptr(), null()); if !w.is_null() { PostMessageW(w, WM_CLOSE, 0, 0); } else { let mut l = cat(&[&[34], &exe(), &u("\" --bar\0")]); launch(&mut l); } }
        cmd::DEFAULT => {
            let on = shellreg::is_default();
            if on || ask("Open folders, drives and Win+E in Feather instead of File Explorer?\n\nThis changes settings for your account only and can be turned off from this same menu. Turn it off before deleting or moving Feather.") { let ok = shellreg::set_default(!on); note(&u(if !ok { "Could not change the setting" } else if on { "File Explorer is the default again" } else { "Feather is now the default file manager" })); }
        }
        cmd::THEME => { a.theme = (a.theme + 1) % 4; if a.theme == 3 && crate::glass::accent(true).is_none() { crate::shell::me("--glass"); } retheme(); note(&u(["Theme: follow Windows", "Theme: dark", "Theme: light", "Theme: wallpaper colours"][a.theme as usize])); }
        cmd::EMPTYBIN => { SHEmptyRecycleBinW(h, null(), 0); }
        cmd::COMPARE => compare(),
        cmd::SPACE => { let s = picked(p); let t = s.into_iter().next().filter(|f| is_dir(f)).unwrap_or_else(|| a.panes[p].path().clone()); let mut l = cat(&[&[34], &exe(), &u("\" --space \""), &t, &u(if t.last() == Some(&92) { "\\\"" } else { "\"" }), &[0]]); launch(&mut l); }
        cmd::SAME => { let s = picked(p); let t = s.into_iter().next().filter(|f| is_dir(f)).unwrap_or_else(|| a.panes[p].path().clone()); let mut l = cat(&[&[34], &exe(), &u("\" --same \""), &t, &u(if t.last() == Some(&92) { "\\\"" } else { "\"" }), &[0]]); launch(&mut l); }
        cmd::HOLLOW => { let d = a.panes[p].path().clone(); if !d.is_empty() && !a.panes[p].search { helper::run(h, "hollow", &[d]); } }
        cmd::GOTO => go_box(0),
        cmd::BOOT => { crate::shell::me("--boot"); }
        cmd::INUSE => { let s = picked(p); if !s.is_empty() { helper::run(h, "inuse", &s); } }
        cmd::SHRINK => { let mut s = picked(p); s.retain(|f| crate::view::shows(f)); if s.is_empty() { return; } if let Some(t) = prompt("Make smaller copies", "Longest side in pixels. The originals stay as they are", &u("1600"), &[]) { let n = num(&t); if !(16..=20000).contains(&n) { note(&u("Type a number from 16 to 20000")); return; } note(&u(&format!("Making {} smaller picture(s)...", s.len()))); let mut v = vec![u(&format!("{}", n))]; v.extend(s); helper::run(h, "shrink", &v); } }
        cmd::TOJPG | cmd::TOPNG | cmd::TOPDF | cmd::CLEAN => { let mut s = picked(p); s.retain(|f| crate::view::shows(f)); if s.is_empty() { note(&u("Select pictures first")); return; } note(&u(&format!("Writing {} picture(s)...", s.len()))); helper::run(h, match id { cmd::TOJPG => "tojpg", cmd::TOPNG => "topng", cmd::CLEAN => "clean", _ => "topdf" }, &s); }
        cmd::REDATE => { let s = picked(p); if s.is_empty() || a.panes[p].path().is_empty() { note(&u("Select something first")); return; } let mut n = zeroed(); windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut n); let init = format!("{:04}-{:02}-{:02} {:02}:{:02}", n.wYear, n.wMonth, n.wDay, n.wHour, n.wMinute); let Some(t) = prompt("Change the date", "Date and time of the last change; \"taken\" uses a photo's own", &u(&init), &[]) else { return }; let t = u(String::from_utf16_lossy(&t).trim()); let mut v = vec![t]; v.extend(s); helper::run(h, "redate", &v); }
        cmd::SPLIT => { let s = picked(p); let [f] = &s[..] else { note(&u("Select one file first")); return }; if is_dir(f) { note(&u("Select one file first")); return; } let Some(t) = prompt("Split into parts", "Size of a part in MB. The file itself stays", &u("100"), &[]) else { return }; let n = num(&t); if !(1..=1 << 20).contains(&n) { note(&u("Type a number of megabytes, 1 or more")); return; } note(&u("Splitting...")); helper::run(h, "split", &[u(&format!("{}", n << 20)), f.clone()]); }
        cmd::UNITE => match picked(p).into_iter().find(|f| crate::more::is_part(f)) { Some(f) => { note(&u("Joining...")); helper::run(h, "unite", &[f]); } None => note(&u("Select the first part, which ends in .001")) },
        cmd::SUMS => { let s = picked(p); if s.is_empty() || a.panes[p].path().is_empty() || a.panes[p].search { note(&u("Open the folder and select something first")); return; } note(&u("Working out checksums...")); helper::run(h, "sums", &s); }
        cmd::VERIFY => match picked(p).into_iter().find(|f| !is_dir(f)) { Some(f) => { note(&u("Checking...")); helper::run(h, "verify", &[f]); } None => note(&u("Select the list with the checksums first")) },
        cmd::COPYLIST => {
            // With tabs between, so that it can be pasted into a table. The selected rows, or else all.
            let some = rows(p); let g = &a.panes[p].l; if a.panes[p].path().is_empty() { return; } let rows: Vec<usize> = if some.is_empty() { (0..g.view.len()).collect() } else { some }; let mut t = u("Name\tSize\tChanged"); let n = rows.len();
            for r in rows { let Some(e) = g.at(r) else { continue }; t.extend_from_slice(&[13, 10]); t.extend_from_slice(g.name(e)); t.push(9); if e.size != NOSIZE { t.extend(u(&format!("{}", e.size))); } t.push(9); t.extend(date(e.time)); } clip_text(h, &t); note(&u(&format!("Copied a list of {}", n)));
        }
        cmd::UPDATE => { if !a.dual { note(&u("Turn on dual pane first (Ctrl+D)")); return; } let (s, t) = (a.panes[p].path().clone(), a.panes[1 - p].path().clone()); if s.is_empty() || t.is_empty() || a.panes[0].search || a.panes[1].search || arc::inside(&t).is_some() { note(&u("Open a folder on each side first")); return; } note(&u("Comparing the folders...")); helper::run(h, "update", &[s, t]); }
        // Two files that are selected, one on each side, or one and the file with its name on the other side.
        cmd::DIFF => { let file = |v: Vec<W>| -> Vec<W> { v.into_iter().filter(|f| !is_dir(f)).collect() }; let mut s = file(picked(p)); if s.len() == 1 && a.dual && arc::inside(a.panes[1 - p].path()).is_none() { let t = file(picked(1 - p)); let same = join(a.panes[1 - p].path(), base(&s[0])); if let [t] = &t[..] { if !eqi(t, &s[0]) { s.push(t.clone()); } } if s.len() == 1 && !eqi(&same, &s[0]) && exists(&same) && !is_dir(&same) { s.push(same); } if s.len() == 2 && p == 1 { s.swap(0, 1); } }
            if s.len() != 2 { note(&u("Select two files, or one on each side")); return; } crate::shell::launch(&mut cat(&[&[34], &exe(), &u("\" --diff \""), &s[0], &u("\" \""), &s[1], &[34, 0]])); }
        cmd::FILM => { crate::shell::me("--gif"); }
        cmd::QR => { crate::shell::me("--qr"); } cmd::RULER => { crate::shell::me("--ruler"); }
        cmd::SEAL | cmd::BACKUP => { let mut s = picked(p); if s.is_empty() && id == cmd::BACKUP { s.push(a.panes[p].path().clone()); } if s.is_empty() || s[0].len() < 4 { note(&u("Select something first")); return; } note(&u(if id == cmd::BACKUP { "Making the backup..." } else { "Compressing..." })); helper::run(h, if id == cmd::SEAL { "seal" } else { "backup" }, &s); }
        cmd::MANY => {
            let d = a.panes[p].path().clone(); if d.is_empty() || a.panes[p].search { note(&u("Open the folder first")); return; } let Some(t) = prompt("New folders", "Week {01..10}     2027\\{Jan,Feb,Mar}     one; two; three", &[], &[]) else { return };
            let Some(v) = crate::jobs::names(&String::from_utf16_lossy(&t)) else { note(&u("That gives no names, or more than 1000. Write it like this: Week {01..10}")); return }; if v.iter().any(|n| n.split('\\').any(|q| q.trim_matches([' ', '.']).is_empty()) || n.chars().any(|c| c < ' ' || ":*?\"<>|".contains(c))) { note(&u("A name can't have any of these: : * ? \" < > |")); return; }
            let (mut made, mut err, mut top) = (0, 0, vec![]); for n in &v { let mut q = d.clone(); for (i, k) in n.split('\\').enumerate() { q = join(&q, &u(k.trim())); if i == 0 { top.push(u(k.trim())); } if CreateDirectoryW(lp(&q).as_ptr(), null()) != 0 { made += 1; } else { let e = GetLastError(); if e != ERROR_ALREADY_EXISTS { err = e; } } } } top.dedup();
            select_after(p, &top, false); reload(p, false); note(&if err != 0 { cat(&[&u(&format!("{} folder(s) made. ", made)), &error_text(err)]) } else { u(&format!("{} folder(s) made", made)) });
        }
        cmd::FRESH => {
            let d = a.panes[p].path().clone(); if d.is_empty() || a.panes[p].search { note(&u("Open the folder first")); return; } let dir = join(&env("APPDATA"), &u("Feather\\templates")); let mut v = vec![]; fs::each(&dir, |n, at, _, _, _| { if at & DIR == 0 && v.len() < 400 { v.push(n.to_vec()); } true }); v.sort_by(|a, b| fs::natcmp(a, b));
            const OWN: [(&str, &str, &str); 6] = [("Text", "New file.txt", ""), ("Markdown", "New file.md", "# Title\r\n\r\n"), ("Web page", "New page.html", "<!DOCTYPE html>\r\n<html lang=\"en\">\r\n<head>\r\n  <meta charset=\"utf-8\">\r\n  <title>Title</title>\r\n</head>\r\n<body>\r\n\r\n</body>\r\n</html>\r\n"), ("Table (CSV)", "New table.csv", "Name,Value\r\n"), ("Batch file", "New script.bat", "@echo off\r\n\r\n"), ("PowerShell script", "New script.ps1", "")];
            let m = CreatePopupMenu(); for (i, n) in v.iter().enumerate() { add(m, 10 + i as u32, &String::from_utf16_lossy(n).replace('&', "&&")); } if !v.is_empty() { add(m, 0, ""); } for (i, o) in OWN.iter().enumerate() { add(m, 1 + i as u32, o.0); } add(m, 0, ""); add(m, 8, "Keep the selected file as a template"); add(m, 9, "Open the folder with the templates");
            let mut r = zeroed(); GetWindowRect(a.panes[p].list, &mut r); let k = TrackPopupMenuEx(m, TPM_RETURNCMD, r.left + 40, r.top + 40, h, null()) as usize; DestroyMenu(m);
            let (name, body) = match k { 0 => return, 8 => return command(cmd::KEEPNEW), 9 => { CreateDirectoryW(z(&dir).as_ptr(), null()); return new_tab(p, dir, true); } 1..=6 => (u(OWN[k - 1].1), Some(OWN[k - 1].2)), _ => (v[k - 10].clone(), None) };
            let e = ext(&name); let s = if e.is_empty() { &name[..] } else { &name[..name.len() - e.len() - 1] }; let to = helper::unique(&d, s, &if e.is_empty() { String::new() } else { format!(".{}", String::from_utf16_lossy(e)) }); let ok = match body { Some(b) => fs::write(&to, b.as_bytes()), None => CopyFileW(lp(&join(&dir, &name)).as_ptr(), lp(&to).as_ptr(), 1) != 0 };
            if ok { select_after(p, &[base(&to).to_vec()], true); reload(p, false); } else { note(&error_text(GetLastError())); }
        }
        cmd::KEEPNEW => { let s = picked(p); let [f] = &s[..] else { note(&u("Select one file first")); return }; if is_dir(f) { note(&u("Select one file first")); return; } let dir = join(&env("APPDATA"), &u("Feather\\templates")); CreateDirectoryW(z(&join(&env("APPDATA"), &u("Feather"))).as_ptr(), null()); CreateDirectoryW(z(&dir).as_ptr(), null()); let to = join(&dir, base(f)); if exists(&to) && !ask("There is a template with this name. Replace it?") { return; } note(&if CopyFileW(lp(f).as_ptr(), lp(&to).as_ptr(), 0) != 0 { u("Kept: \"New file from a template\" offers it now") } else { error_text(GetLastError()) }); }
        cmd::ONLYREAD | cmd::HIDE => {
            let s = picked(p); if s.is_empty() || a.panes[p].path().is_empty() { note(&u("Select something first")); return; } let bit = if id == cmd::HIDE { FILE_ATTRIBUTE_HIDDEN } else { FILE_ATTRIBUTE_READONLY }; let on = attrs(&s[0]) & bit == 0; let mut n = 0;
            for f in &s { let t = attrs(f); if t == INVALID_FILE_ATTRIBUTES { continue; } let t = (if on { t | bit } else { t & !bit }) & 0x31A7; if SetFileAttributesW(lp(f).as_ptr(), if t == 0 { FILE_ATTRIBUTE_NORMAL } else { t }) != 0 { n += 1; } }
            note(&u(&format!("{} {} now {}{}", n, if n == 1 { "item is" } else { "items are" }, if on { "" } else { "not " }, if id == cmd::HIDE { "hidden" } else { "read-only" }))); reload(p, true);
        }
        cmd::TRUST => {
            let mut s = picked(p); s.retain(|f| helper::marked(f)); if s.is_empty() { note(&u("None of these is marked as downloaded")); return; } if !ask(&format!("Remove the mark of a downloaded file from {} file(s)?\n\nWindows and Office then open them without their warnings and checks. Do this only if you know where they come from.", s.len())) { return; }
            let n = s.iter().filter(|f| DeleteFileW(lp(&cat(&[f, &u(":Zone.Identifier")])).as_ptr()) != 0).count(); note(&u(&format!("Removed the mark from {} of {}", n, s.len())));
        }
        cmd::COPYTEXT => {
            let mut s = picked(p); s.retain(|f| !is_dir(f)); if s.is_empty() { note(&u("Select a text file first")); return; } let mut t: W = vec![]; for f in &s { let Some(b) = fs::read(f, 16 << 20) else { continue }; if b.len() == 16 << 20 { note(&u("That is too long for the clipboard")); return; } let w = crate::edit::decode(&b).0; if w.contains(&0) { note(&cat(&[base(f), &u(" is not a text")])); return; } if !t.is_empty() { t.extend([13, 10]); } for (i, &c) in w.iter().enumerate() { if c == 10 && (i == 0 || w[i - 1] != 13) { t.push(13); } t.push(c); if c == 13 && w.get(i + 1) != Some(&10) { t.push(10); } } }
            clip_text(h, &t); note(&u(&format!("Copied {} letters", t.len())));
        }
        cmd::TOICO | cmd::WORDS | cmd::BESIDE | cmd::BELOW | cmd::TOFILM => {
            let mut s = picked(p); s.retain(|f| crate::view::shows(f)); let many = !matches!(id, cmd::TOICO | cmd::WORDS); if s.is_empty() || many && s.len() < 2 { note(&u(if many { "Select two or more pictures first" } else { "Select pictures first" })); return; }
            if id == cmd::TOFILM { let Some(t) = prompt("Make a moving GIF", "Seconds for each picture", &u("0.5"), &[]) else { return }; let t = String::from_utf16_lossy(&t).replace(',', "."); let (x, y) = t.trim().split_once('.').unwrap_or((t.trim(), "")); let y = format!("{:0<2}", y); let (Ok(x), Some(Ok(y))) = (x.parse::<u32>(), y.get(..2).map(|y| y.parse::<u32>())) else { note(&u("Type a number such as 0.5")); return }; if x > 60 || x * 100 + y < 2 { note(&u("From 0.02 to 60 seconds")); return; } s.insert(0, u(&format!("{}", x * 100 + y))); }
            note(&u("Working on the pictures...")); helper::run(h, match id { cmd::TOICO => "toico", cmd::WORDS => "words", cmd::BESIDE => "beside", cmd::BELOW => "below", _ => "tofilm" }, &s);
        }
        cmd::EXACT => { if !a.dual { note(&u("Turn on dual pane first (Ctrl+D)")); return; } let (s, t) = (a.panes[0].path().clone(), a.panes[1].path().clone()); if s.is_empty() || t.is_empty() || eqi(&s, &t) || arc::inside(&s).is_some() || arc::inside(&t).is_some() { note(&u("Open a different folder on each side first")); return; } note(&u("Reading both folders...")); helper::run(h, "exact", &[s, t]); }
        cmd::KINDS | cmd::TREE | cmd::DEAD => { let t = picked(p).into_iter().next().filter(|f| is_dir(f)).unwrap_or_else(|| a.panes[p].path().clone()); if t.is_empty() { note(&u("Open a folder first")); return; } note(&u("Looking through the folders...")); helper::run(h, match id { cmd::KINDS => "kinds", cmd::TREE => "tree", _ => "dead" }, &[t]); }
        cmd::NOTE => {
            let s = picked(p); let [f] = &s[..] else { note(&u("Select one file or folder first")); return }; if a.panes[p].path().is_empty() { return; } let k = low(f); let old = a.notes.get(&k).cloned().unwrap_or_default();
            // An empty text is no answer for the small window, so a single - takes the note away.
            let Some(t) = prompt("Note", if old.is_empty() { "What do you want to remember about it?" } else { "What do you want to remember about it?   A single - removes the note" }, &old, &[]) else { return }; let t: W = t.into_iter().map(|c| if c < 32 { 32 } else { c }).collect(); if is(&t, "-") { a.notes.remove(&k); note(&u("Note removed")); } else { a.notes.insert(k, t); } save_notes(); status();
        }
        cmd::NOTES => { if a.notes.is_empty() { note(&u("There are no notes yet. Right-click a file, File tools, Write a note")); } else { crate::shell::me("--notes"); } }
        cmd::ALIKE => { let Some(&r) = rows(p).first() else { note(&u("Select a file first")); return }; let l = a.panes[p].list; let g = &a.panes[p].l; let Some(e) = g.at(r) else { return }; let (x, dir) = (low(ext(g.name(e))), e.attr & DIR); let v: Vec<usize> = (0..g.view.len()).filter(|&i| g.at(i).is_some_and(|e| e.attr & DIR == dir && (dir != 0 || eqi(ext(g.name(e)), &x)))).collect(); for i in &v { state(l, *i as i32, 2, 2); } status(); note(&u(&format!("Selected {}", v.len()))); }
        cmd::PLAY => { let mut s = picked(p); s.retain(|f| is_dir(f) || crate::play::plays(f)); if s.len() > 1 { s.retain(|f| !is_dir(f)); } if s.is_empty() { s.push(a.panes[p].path().clone()); } if s[0].is_empty() { note(&u("Open a folder with music first")); return; } let mut l = cat(&[&[34], &exe(), &u("\" --play")]); for f in &s { if l.len() + f.len() > 30_000 { break; } l.extend([32, 34]); l.extend_from_slice(f); if f.last() == Some(&92) { l.push(92); } l.push(34); } l.push(0); crate::shell::launch(&mut l); }
        cmd::TABLE => match picked(p).into_iter().find(|f| !is_dir(f)) { Some(f) => { crate::shell::launch(&mut cat(&[&[34], &exe(), &u("\" --table \""), &f, &[34, 0]])); } None => note(&u("Select a CSV file first")) },
        cmd::SETS => sets(),
        cmd::SEEK => { let mut l = cat(&[&[34], &exe(), &u("\" --seek\0")]); launch(&mut l); }
        cmd::INSIDE => if let Some(f) = picked(p).into_iter().next().filter(|f| helper::is_archive(f)) { navigate(p, f); },
        cmd::PHOTOS => { a.photos = !a.photos; note(&u(if a.photos { "Pictures open in Feather" } else { "Pictures open in the program Windows has set for them" })); }
        cmd::SHOT | cmd::TASKS => { let mut l = cat(&[&[34], &exe(), &u(if id == cmd::SHOT { "\" --shot\0" } else { "\" --tasks\0" })]); launch(&mut l); }
        cmd::TAG0..=cmd::TAG6 => { for f in picked(p) { let k = low(&f); if id == cmd::TAG0 { a.tags.remove(&k); } else { a.tags.insert(k, (id - cmd::TAG0) as u8); } } save_tags(); for q in &a.panes { InvalidateRect(q.list, null(), 0); } }
        cmd::KEYS => { MessageBoxW(h, uz(KEYS).as_ptr(), uz("Feather shortcuts").as_ptr(), MB_OK); }
        _ => {}
    }
}
/// Saved sets of tabs, in sets.ini: one line `name=folder` for each tab.
unsafe fn sets() {
    let a = app(); let p = a.act; let mut v = ini::load("sets.ini"); let mut names: Vec<String> = vec![]; for x in &v { if !names.contains(&x.0) { names.push(x.0.clone()); } } names.truncate(200);
    let m = CreatePopupMenu(); let sub = CreatePopupMenu(); add(m, 1, "Save these tabs..."); if !names.is_empty() { add(m, 0, ""); } for (i, n) in names.iter().enumerate() { let t = n.replace('&', "&&"); add(m, 10 + i as u32, &t); add(sub, 500 + i as u32, &t); } if !names.is_empty() { add(m, 0, ""); AppendMenuW(m, MF_POPUP, sub as usize, uz("Forget").as_ptr()); }
    let mut r = zeroed(); GetClientRect(a.h, &mut r); let mut pt = POINT { x: r.right - px(8), y: px(44) }; ClientToScreen(a.h, &mut pt); let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_RIGHTALIGN, pt.x, pt.y, a.h, null()) as usize; DestroyMenu(m); if names.is_empty() { DestroyMenu(sub); }
    if id == 1 {
        let Some(t) = prompt("Save these tabs", "A name for this set of tabs", &title(a.panes[p].path()), &[]) else { return }; let n: String = String::from_utf16_lossy(&t).replace(['=', '\n', '\r'], " ").trim().into(); if n.is_empty() { return; }
        v.retain(|x| x.0 != n); for t in &a.panes[p].tabs { v.push((n.clone(), t.path.clone())); } note(&u(&format!("Saved {} tab(s) as \"{}\"", a.panes[p].tabs.len(), n)));
    } else if id >= 500 { let n = &names[id - 500]; v.retain(|x| x.0 != *n); note(&u(&format!("Forgot \"{}\"", n))); }
    else if id >= 10 { let n = &names[id - 10]; let t: Vec<Tab> = v.iter().filter(|x| x.0 == *n).map(|x| Tab { path: x.1.clone(), ..Default::default() }).collect(); let q = &mut a.panes[p]; a.closed.extend(q.tabs.iter().map(|t| t.path.clone())); q.tabs = t; q.cur = 0; q.keep = None; show(p); return; } else { return; }
    ini::save("sets.ini", &v.iter().map(|x| (x.0.as_str(), x.1.clone())).collect::<Vec<_>>());
}
/// Colour marks of files and folders, by lower-case path.
fn load_tags() -> BTreeMap<W, u8> { ini::load("tags.ini").into_iter().filter_map(|(k, v)| k.parse().ok().filter(|n| (1..=6).contains(n)).map(|n| (v, n))).collect() }
/// Notes on files, by lower-case path.
fn save_notes() { let v: Vec<(&str, W)> = app().notes.iter().map(|(p, n)| ("f", cat(&[p, &[124], n]))).collect(); ini::save("remarks.ini", &v); }
fn load_notes() -> BTreeMap<W, W> { ini::load("remarks.ini").into_iter().filter_map(|(_, v)| v.iter().position(|&c| c == 124).map(|i| (v[..i].to_vec(), v[i + 1..].to_vec()))).collect() }
/// `--notes`: all of them in a table.
pub unsafe fn notes() { let mut t = crate::table::Table::new("Notes on files", &["Note", "File", "Where"], Some(2), "Enter shows the file in its folder"); for (k, v) in load_notes() { t.add(&[&v, base(&k), &k]); } crate::table::show(t); }
fn save_tags() { let names = ["0", "1", "2", "3", "4", "5", "6"]; let v: Vec<(&str, W)> = app().tags.iter().map(|(p, n)| (names[*n as usize], p.clone())).collect(); ini::save("tags.ini", &v); }
/// Selects, on both sides, what the other side lacks or has in an older or different version.
unsafe fn compare() {
    let a = app(); if !a.dual { note(&u("Turn on dual pane first (Ctrl+D)")); return; } let sides: Vec<BTreeMap<W, (u64, u64, bool)>> = a.panes.iter().map(|q| q.l.view.iter().map(|&i| { let e = &q.l.ents[i as usize]; (low(q.l.name(e)), (e.size, e.time, e.attr & DIR != 0)) }).collect()).collect(); let mut n = [0usize; 2];
    for p in 0..2 { let q = &a.panes[p]; state(q.list, -1, 0, 2); for (r, &i) in q.l.view.iter().enumerate() { let e = &q.l.ents[i as usize]; let pick = match sides[1 - p].get(&low(q.l.name(e))) { None => true, Some(o) => if o.2 || e.attr & DIR != 0 { o.2 != (e.attr & DIR != 0) } else { e.time > o.1 + 20_000_000 || e.size != o.0 && e.time + 20_000_000 >= o.1 } }; if pick { state(q.list, r as i32, 2, 2); n[p] += 1; } } }
    note(&u(&if n == [0, 0] { String::from("Both folders hold the same files") } else { format!("Only here or newer: {} left, {} right. F7 copies the selected ones to the other side.", n[0], n[1]) }));
}
const KEYS: &str = "Enter\topen\t\tCtrl+Enter\topen in new tab\nBackspace / Alt+Up\tup\tAlt+Left, Right\tback, forward\nCtrl+T, W\tnew, close tab\tCtrl+Shift+T\treopen tab\nCtrl+Tab\tnext tab\t\tCtrl+N\tnew window\nCtrl+L\taddress bar\tCtrl+F\tfilter / search\nCtrl+D\tdual pane\tTab\tother pane\nF7, F8\tcopy, move to other pane\nShift+F7, F8\tcopy, move to any folder\nSpace\tpreview\t\tCtrl+H\thidden files\nF2\trename (several files: pattern)\nF6\tfolder sizes\tCtrl+Shift+D\tcompare panes\nCtrl+Shift+F\tfind on all drives\nCtrl+P\tgo to a folder or run a command\nCtrl+1, 2, 3\tviews\nDel, Shift+Del\tdelete, forever\tCtrl+Z, Y\tundo, redo\nCtrl+Shift+V\tpaste as shortcut\tCtrl+E\tedit text\nCtrl+G\tput into a new folder\tCtrl+Shift+A\tselect by name\nCtrl+Shift+N\tnew folder\tCtrl+Shift+C\tcopy path\nAlt+Enter\tproperties\n\nFilter box: type to filter this folder, press Enter to search subfolders.\n* and ? work. Ctrl+J offers kinds, sizes and dates; typed: kind:picture  size:>10mb\nsize:1mb-5mb  date:week  date:2026-05  date:<2025  ext:jpg;png  not:copy  text:word (inside files).";
unsafe fn launch(l: &mut [u16]) { let mut si: STARTUPINFOW = zeroed(); si.cb = size_of::<STARTUPINFOW>() as u32; let mut pi: PROCESS_INFORMATION = zeroed(); if CreateProcessW(null(), l.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi) != 0 { CloseHandle(pi.hThread); CloseHandle(pi.hProcess); } }
unsafe fn main_menu() {
    let a = app(); let m = CreatePopupMenu(); let chk = |id: u32, on: bool| { if on { CheckMenuItem(m, id, MF_CHECKED); } };
    for (id, t) in cmd::ITEMS { add(m, id, t); }
    chk([cmd::DETAILS, cmd::LIST, cmd::ICONS][a.view as usize], true); chk(cmd::DUAL, a.dual); chk(cmd::PREVIEW, a.preview); chk(cmd::HIDDEN, a.hidden); chk(cmd::PHOTOS, a.photos); chk(cmd::DEFAULT, shellreg::is_default()); chk(cmd::BAR, !FindWindowW(uz("FeatherBar").as_ptr(), null()).is_null()); chk(cmd::WM, !FindWindowW(uz("FeatherWM").as_ptr(), null()).is_null());
    let mut r = zeroed(); GetClientRect(a.h, &mut r); let mut pt = POINT { x: r.right - px(8), y: px(44) }; ClientToScreen(a.h, &mut pt);
    let id = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_RIGHTALIGN, pt.x, pt.y, a.h, null()); DestroyMenu(m); if id != 0 { command(id as u32); }
}
unsafe fn context(p: usize, l: LPARAM) {
    let a = app(); activate(p); let list = a.panes[p].list; let s = picked(p); let (mut x, mut y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    if l == -1 { let mut r = rc(0, 0, 0, 0); if let Some(&i) = rows(p).first() { send(list, LVM_GETITEMRECT, i, &mut r as *mut _ as isize); } let mut pt = POINT { x: r.left + px(24), y: r.bottom }; ClientToScreen(list, &mut pt); x = pt.x; y = pt.y; }
    let mut v = vec![u(&format!("{}", x)), u(&format!("{}", y)), u(if a.dark { "1" } else { "0" })];
    if arc::inside(a.panes[p].path()).is_some() {
        let can = arc::inside(a.panes[p].path()).is_some_and(|x| helper::can_change(&x.0)); if s.is_empty() && !can { return; } let m = CreatePopupMenu(); if can { if s.is_empty() { add(m, cmd::PASTE, "Paste\tCtrl+V"); add(m, cmd::NEWDIR, "New folder\tCtrl+Shift+N"); } else { add(m, cmd::DELETE, "Delete\tDel"); add(m, cmd::RENAME, "Rename\tF2"); add(m, 0, ""); } }
        if !s.is_empty() { for (i, t) in [(cmd::OPEN, "Open"), (cmd::COPY, "Copy\tCtrl+C"), (cmd::UNZIPHERE, "Extract next to the archive"), (cmd::OTHERCOPY, "Extract to the other pane\tF7"), (cmd::COPYTO, "Extract to a folder...\tShift+F7"), (0, ""), (cmd::COPYPATH, "Copy path\tCtrl+Shift+C")] { if i != cmd::OTHERCOPY || a.dual { add(m, i, t); } } }
        let id = TrackPopupMenuEx(m, TPM_RETURNCMD, x, y, a.h, null()); DestroyMenu(m); if id != 0 { command(id as u32); } return;
    }
    if s.is_empty() { let d = a.panes[p].path().clone(); if d.is_empty() { return; } v.push(d); helper::run(a.h, "bgmenu", &v); return; }
    let d = parent(&s[0]);
    if s.iter().all(|f| eqi(&parent(f), &d)) { v.extend(s); helper::run(a.h, "menu", &v); return; }
    // Search results from several folders: Windows has no combined menu for these, so offer the basics.
    let m = CreatePopupMenu(); for (i, t) in [(cmd::OPEN, "Open"), (cmd::CUT, "Cut"), (cmd::COPY, "Copy"), (cmd::COPYPATH, "Copy path"), (0, ""), (cmd::DELETE, "Delete")] { add(m, i, t); }
    let id = TrackPopupMenuEx(m, TPM_RETURNCMD, x, y, a.h, null()); DestroyMenu(m); if id != 0 { command(id as u32); }
}
/// Handles a key press; returns true when it was used.
unsafe fn key(m: &MSG) -> bool {
    let a = app(); let (c, s, alt) = (GetKeyState(17) < 0, GetKeyState(16) < 0, GetKeyState(18) < 0); let k = m.wParam as u16; let f = GetFocus();
    let list = f == a.panes[0].list || f == a.panes[1].list; let label = !list && f != a.addr && f != a.find && f != a.text && f != a.h; if label { return false; }
    if f == a.addr || f == a.find {
        if k == VK_RETURN { if f == a.addr { let t = get_text(f); go(&t); } else { let p = a.act; KillTimer(a.h, T_FILTER); let t = get_text(f); let q = &mut a.panes[p]; q.search = !t.is_empty(); q.filter = t; reload(p, false); SetFocus(q.list); } return true; }
        if k == VK_ESCAPE { let p = a.act; if f == a.find { let s = a.panes[p].search; set_text(f, &[]); a.panes[p].filter.clear(); a.panes[p].search = false; if s { reload(p, false) } else { arrange(p) } } else { fields(); } SetFocus(a.panes[p].list); return true; }
        if k == VK_DOWN && f == a.find { SetFocus(a.panes[a.act].list); return true; }
    }
    let id = match (k, c, s, alt) {
        (VK_LEFT, false, false, true) => cmd::BACK, (VK_RIGHT, false, false, true) => cmd::FORWARD, (VK_UP, false, false, true) => cmd::UP,
        (VK_F5, ..) => cmd::REFRESH, (0x54, true, false, false) => cmd::NEWTAB, (0x54, true, true, false) => cmd::REOPEN, (0x57, true, false, false) => cmd::CLOSETAB, (0x4E, true, false, false) => cmd::NEWWIN,
        (VK_TAB, true, sh, false) => if sh { cmd::PREVTAB } else { cmd::NEXTTAB }, (0x4C, true, false, false) | (0x44, false, false, true) | (VK_F4, false, false, false) => cmd::ADDR,
        (0x46, true, false, false) | (VK_F3, false, false, false) => cmd::FIND, (0x4E, true, true, false) => cmd::NEWDIR, (0x44, true, false, false) => cmd::DUAL, (0x48, true, false, false) => cmd::HIDDEN,
        (0x31, true, false, false) => cmd::DETAILS, (0x32, true, false, false) => cmd::LIST, (0x33, true, false, false) => cmd::ICONS, (0x44, true, true, false) => cmd::COMPARE, (0x46, true, true, false) => cmd::SEEK, (0x50, true, _, false) => cmd::GOTO, (VK_F6, ..) => cmd::SIZES,
        _ if !list => return false,
        (VK_RETURN, false, false, false) => cmd::OPEN, (VK_RETURN, true, false, false) => cmd::OPENTAB, (VK_RETURN, false, false, true) => cmd::PROPS, (VK_BACK, false, false, false) => cmd::UP,
        (0x43, true, false, false) => cmd::COPY, (0x58, true, false, false) => cmd::CUT, (0x56, true, false, false) => cmd::PASTE, (0x56, true, true, false) => cmd::PASTELNK, (0x45, true, false, false) => cmd::EDIT, (0x41, true, false, false) => cmd::SELALL, (0x49, true, false, false) => cmd::INVERT, (0x4A, true, false, false) => cmd::NARROW, (0x41, true, true, false) => cmd::PICKBY, (0x47, true, false, false) => cmd::GATHER,
        (0x5A, true, false, false) => cmd::UNDO, (0x59, true, false, false) => cmd::REDO, (0x43, true, true, false) => cmd::COPYPATH, (VK_DELETE, false, false, false) => cmd::DELETE, (VK_DELETE, false, true, false) => cmd::PURGE,
        (VK_F2, ..) => cmd::RENAME, (VK_SPACE, false, false, false) => cmd::PREVIEW, (VK_TAB, false, _, false) => cmd::SWITCH, (VK_F7, _, true, _) => cmd::COPYTO, (VK_F8, _, true, _) => cmd::MOVETO, (VK_F7, ..) => cmd::OTHERCOPY, (VK_F8, ..) => cmd::OTHERMOVE,
        _ => return false,
    };
    command(id); true
}

// ---------------------------------------------------------------- layout and painting
unsafe fn bar() -> RECT { let mut r = zeroed(); GetClientRect(app().h, &mut r); r.top = r.bottom - px(26); r }
const SIDE: i32 = 196;
unsafe fn layout() {
    let a = app(); let mut c: RECT = zeroed(); GetClientRect(a.h, &mut c); if c.right == 0 { return; }
    let hits = &mut a.hits; hits.clear();
    let mut x = px(8); let b = px(34); let top = px(6);
    for id in [cmd::BACK, cmd::FORWARD, cmd::UP, cmd::REFRESH] { hits.push(Hit { r: rc(x, top, x + b, top + px(32)), act: Act::Cmd(id) }); x += b; }
    let mut r = c.right - px(8);
    for id in [cmd::MENU, cmd::PREVIEW, cmd::DUAL, cmd::VIEW, cmd::NEWDIR] { hits.push(Hit { r: rc(r - b, top, r, top + px(32)), act: Act::Cmd(id) }); r -= b; }
    let (f, ad) = top_fields(c.right);
    let eh = px(18); let mv = |h: HWND, q: &RECT| { MoveWindow(h, q.left + px(10), q.top + (q.bottom - q.top - eh) / 2, (q.right - q.left - px(20)).max(1), eh, 1); };
    mv(a.addr, &ad); mv(a.find, &f);
    let (y0, y1) = (px(46), c.bottom - px(26)); let mut y = y0 - a.scroll; let sw = if c.right < px(620) { 0 } else { px(SIDE) };
    for (i, s) in a.side.iter().enumerate() { let hh = px(if s.used >= 0 { 38 } else { 30 }); if i > 0 && s.used >= 0 && a.side[i - 1].used < 0 { y += px(10); } hits.push(Hit { r: rc(px(6), y.max(y0), sw - px(6), (y + hh).min(y1)), act: Act::Side(i) }); y += hh; }
    y += px(10); hits.push(Hit { r: rc(px(6), y.max(y0), sw - px(6), (y + px(30)).min(y1)), act: Act::Bin });
    a.hits.retain(|h| h.r.bottom > h.r.top);
    let pr = if a.preview { (c.right / 4).max(px(200)) } else { 0 };
    let n = 1 + a.dual as i32; let w = (c.right - sw - pr) / n; let mut dw = BeginDeferWindowPos(2); let mut cols = vec![];
    for p in 0..2usize {
        let l = a.panes[p].list; if p as i32 >= n { ShowWindow(l, SW_HIDE); continue; }
        let x = sw + w * p as i32 + if p == 1 { px(4) } else { 0 }; let end = sw + w * (p as i32 + 1);
        let k = a.panes[p].tabs.len() as i32; let tw = ((end - x - px(34)) / k.max(1)).clamp(px(40), px(190)); let mut t = x;
        for i in 0..k { if t + px(40) > end { break; } hits_push(a, rc(t, y0, t + tw - px(2), y0 + px(30)), Act::Tab(p, i as usize)); hits_push(a, rc(t + tw - px(26), y0 + px(5), t + tw - px(6), y0 + px(25)), Act::Close(p, i as usize)); t += tw; }
        if t + px(28) <= end { hits_push(a, rc(t, y0, t + px(28), y0 + px(30)), Act::Cmd(if p == a.act { cmd::NEWTAB } else { 0 })); }
        dw = DeferWindowPos(dw, l, null_mut(), x, y0 + px(30), end - x, y1 - y0 - px(30), SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS);
        cols.push((l, end - x));
    }
    EndDeferWindowPos(dw);
    for (l, full) in cols {
        if a.view == 0 { let vw = full - px(20); for (i, w) in [(0, vw - px(if vw > px(560) { 370 } else { 230 })), (1, px(90)), (2, if vw > px(560) { px(140) } else { 0 }), (3, px(140))] { send(l, LVM_SETCOLUMNWIDTH, i, w.max(0) as isize); } }
    }
    let q = prev_rect(); MoveWindow(a.text, q.left + px(8), q.top + px(30), (q.right - q.left - px(12)).max(0), (q.bottom - q.top - px(30)).max(0), 1);
    if !a.preview { ShowWindow(a.text, SW_HIDE); }
    crumbs();
    RedrawWindow(a.h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}
fn hits_push(a: &mut App, r: RECT, act: Act) { a.hits.push(Hit { r, act }); }
fn field_rects(x: i32, r: i32, fw: i32) -> (RECT, RECT) { (rc(r - px(6) - fw, px(7), r - px(6), px(37)), rc(x + px(4), px(7), r - px(12) - fw, px(37))) }
/// The filter box and the address bar in a window this wide.
unsafe fn top_fields(w: i32) -> (RECT, RECT) { let (x, r) = (px(8) + px(34) * 4, w - px(8) - px(34) * 5); field_rects(x, r, ((r - x) / 3).min(px(280)).max(px(80))) }
unsafe fn prev_rect() -> RECT { let a = app(); let mut c: RECT = zeroed(); GetClientRect(a.h, &mut c); let w = if a.preview { (c.right / 4).max(px(200)) } else { 0 }; rc(c.right - w, px(46), c.right, c.bottom - px(26)) }

unsafe fn fill(dc: HDC, r: &RECT, c: u32) { SetDCBrushColor(dc, c); FillRect(dc, r, GetStockObject(DC_BRUSH) as _); }
unsafe fn round(dc: HDC, r: &RECT, c: u32, line: u32) { SetDCBrushColor(dc, c); SetDCPenColor(dc, line); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, r.left, r.top, r.right, r.bottom, px(8), px(8)); }
/// A thin bar with round ends.
unsafe fn bar4(dc: HDC, r: &RECT, c: u32) { SetDCBrushColor(dc, c); SetDCPenColor(dc, c); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, r.left, r.top, r.right, r.bottom, px(3), px(3)); }
unsafe fn text(dc: HDC, f: HFONT, t: &[u16], r: &mut RECT, c: u32, fl: u32) { if t.is_empty() { return; } SelectObject(dc, f); SetTextColor(dc, c); SetBkMode(dc, TRANSPARENT as i32); DrawTextW(dc, t.as_ptr(), t.len() as i32, r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | fl); }
unsafe fn paint(dc: HDC) {
    let a = app(); let k = colors(); let mut c: RECT = zeroed(); GetClientRect(a.h, &mut c); fill(dc, &c, k.panel);
    let (f, ad) = top_fields(c.right); round(dc, &f, k.field, k.line); round(dc, &ad, k.field, k.line);
    let pane = &a.panes[a.act];
    for h in &a.hits {
        let hot = h.act == a.hover && h.act != Act::None; let mut r = h.r;
        match h.act {
            Act::Cmd(cmd::ADDR) => {}
            Act::Crumb(i) => if let Some((n, t)) = a.crumbs.get(i) { let drop = a.dropto.as_ref().is_some_and(|d| !t.is_empty() && eqi(d, t)); if hot || drop { round(dc, &r, if drop { k.sel } else { k.hot }, if drop { k.accent } else { k.hot }); } text(dc, a.font, n, &mut r, if i + 1 == a.crumbs.len() { k.text } else { k.dim }, DT_CENTER); },
            Act::Fork(_) => { if hot { round(dc, &r, k.hot, k.hot); } r.bottom -= px(2); text(dc, a.font, &[0x203A], &mut r, k.dim, DT_CENTER); }
            Act::Cmd(id) => {
                let on = match id { cmd::BACK => !pane.tabs[pane.cur].back.is_empty(), cmd::FORWARD => !pane.tabs[pane.cur].fwd.is_empty(), cmd::UP => !pane.path().is_empty(), _ => true };
                if hot && on { round(dc, &r, k.hot, k.hot); }
                let g = match id { cmd::BACK => 0xE72B, cmd::FORWARD => 0xE72A, cmd::UP => 0xE74A, cmd::REFRESH => 0xE72C, cmd::MENU => 0xE712, cmd::PREVIEW => 0xE8A1, cmd::DUAL => 0xE89A, cmd::VIEW => 0xE8A9, cmd::NEWDIR => 0xE8F4, cmd::NEWTAB => 0xE710, _ => 32 };
                let lit = id == cmd::PREVIEW && a.preview || id == cmd::DUAL && a.dual;
                text(dc, a.glyph, &[g], &mut r, if lit { k.accent } else if on { k.text } else { k.line }, DT_CENTER);
            }
            Act::Tab(p, i) => {
                let cur = a.panes[p].cur == i; if cur || hot { let s = SaveDC(dc); IntersectClipRect(dc, r.left, r.top, r.right, r.bottom); let c = if cur { k.bg } else { k.hot }; round(dc, &rc(r.left, r.top + px(2), r.right, r.bottom + px(8)), c, c); RestoreDC(dc, s); }
                if cur && p == a.act { bar4(dc, &rc(r.left + px(10), r.bottom - px(4), r.left + px(34), r.bottom - px(1)), k.accent); }
                r.left += px(10); r.right -= px(28); text(dc, a.font, &title(&a.panes[p].tabs[i].path), &mut r, if cur { k.text } else { k.dim }, 0);
            }
            Act::Close(..) => { if hot { round(dc, &r, k.sel, k.sel); } SetTextColor(dc, k.dim); text(dc, a.font, &[0xD7], &mut r, k.dim, DT_CENTER); }
            Act::Side(i) => {
                let s = &a.side[i]; let cur = eqi(&s.path, pane.path()); let drop = a.dropto.as_ref().is_some_and(|d| !s.path.is_empty() && eqi(d, &s.path));
                if cur || hot || drop { round(dc, &r, if cur || drop { k.sel } else { k.hot }, if drop { k.accent } else { k.panel }); }
                let mut g = rc(r.left + px(8), r.top, r.left + px(28), if s.used >= 0 { r.top + px(28) } else { r.bottom }); text(dc, a.glyph, &[s.glyph], &mut g, if cur { k.accent } else { k.dim }, 0);
                let mut t = rc(r.left + px(34), r.top, r.right - px(6), g.bottom); text(dc, a.font, &s.label, &mut t, k.text, 0);
                if s.used >= 0 && r.bottom - r.top >= px(34) { let b = rc(t.left, r.bottom - px(9), t.right, r.bottom - px(5)); bar4(dc, &b, k.line); if s.used > 0 { bar4(dc, &rc(b.left, b.top, b.left + ((b.right - b.left) * s.used / 100).max(px(4)), b.bottom), if s.used > 90 { 0x3a3ae0 } else { k.accent }); } }
            }
            Act::Bin => { if hot { round(dc, &r, k.hot, k.panel); } let mut g = r; g.left += px(8); text(dc, a.glyph, &[0xE74D], &mut g, k.dim, 0); r.left += px(34); text(dc, a.font, &u("Recycle Bin"), &mut r, k.text, 0); }
            Act::None => {}
        }
    }
    let mut b = bar(); b.left += px(14); b.right -= px(14); let mut l = b; text(dc, a.font, if a.note.is_empty() { &a.status } else { &a.note }, &mut l, k.dim, 0);
    if a.preview {
        let q = prev_rect(); let mut t = rc(q.left + px(12), q.top, q.right - px(8), q.top + px(30)); text(dc, a.bold, &if a.pfile.is_empty() { u("Preview") } else { base(&a.pfile).to_vec() }, &mut t, k.text, 0);
        if !a.bmp.is_null() {
            let mut bm: BITMAP = zeroed(); GetObjectW(a.bmp as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
            let (aw, ah) = (q.right - q.left - px(20), q.bottom - q.top - px(40) - px(18) * a.pinfo.len() as i32); let (bw, bh) = (bm.bmWidth, bm.bmHeight);
            if bw > 0 && bh > 0 && aw > 0 && ah > 0 {
                let (w, h) = if bw <= aw && bh <= ah { (bw, bh) } else if bw as i64 * ah as i64 > bh as i64 * aw as i64 { (aw, (bh as i64 * aw as i64 / bw as i64).max(1) as i32) } else { ((bw as i64 * ah as i64 / bh as i64).max(1) as i32, ah) };
                let m = CreateCompatibleDC(dc); let o = SelectObject(m, a.bmp as _); SetStretchBltMode(dc, HALFTONE);
                GdiAlphaBlend(dc, q.left + px(10) + (aw - w) / 2, q.top + px(30), w, h, m, 0, 0, bw, bh, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 }); SelectObject(m, o); DeleteDC(m);
                for (i, t) in a.pinfo.iter().enumerate() { let y = q.top + px(36) + h + px(18) * i as i32; text(dc, a.font, t, &mut rc(q.left + px(12), y, q.right - px(8), y + px(18)), k.dim, 0); }
            }
        }
    }
}
unsafe fn status() {
    let a = app(); let p = &a.panes[a.act]; let s = rows(a.act); a.note.clear();
    let mut t = if p.busy { if p.search { format!("Searching... {} found so far", p.l.view.len()) } else { String::from("Loading...") } } else { format!("{} item{}", p.l.view.len(), if p.l.view.len() == 1 { "" } else { "s" }) };
    if p.search && p.l.ents.len() >= MAX_FOUND { t += " (stopped at the limit)"; }
    if !s.is_empty() { let mut sum = 0u64; for &r in &s { if let Some(e) = p.l.at(r) { if e.size != NOSIZE { sum += e.size; } } } t += &format!("   |   {} selected", s.len()); if sum > 0 && !p.path().is_empty() { t += &format!(", {}", size_text(sum)); } }
    if !p.busy && p.path().len() > 2 && p.path()[1] == 58 { let mut f = 0u64; if GetDiskFreeSpaceExW([p.path()[0], 58, 92, 0].as_ptr(), &mut f, null_mut(), null_mut()) != 0 { t += &format!("   |   {} free", size_text(f)); } }
    if let (1, false) = (s.len(), a.notes.is_empty()) { if let Some(n) = full(a.act, s[0]).and_then(|f| a.notes.get(&low(&f)).cloned()) { t += &format!("   |   Note: {}", String::from_utf16_lossy(&n)); } }
    // The folder's Git branch. Looked for once in a folder, and read again after a while, as switching branches happens elsewhere.
    if !p.busy && !p.search && p.path().get(1) == Some(&58) && arc::inside(p.path()).is_none() {
        let now = windows_sys::Win32::System::SystemInformation::GetTickCount64(); match &mut a.git { Some(g) if g.0 == *p.path() && now < g.2 => {} Some(g) if g.0 == *p.path() && g.1.is_some() => { g.2 = now + 2000; if let Some(b) = &mut g.1 { match crate::more::head(&b.0) { Some(n) => b.1 = n, None => g.1 = None } } } _ => a.git = Some((p.path().clone(), crate::more::branch(p.path()), now + 2000)) }
        if let Some((_, Some(b), _)) = &a.git { t += &format!("   |   Git: {}", b.1); }
    }
    a.status = u(&t); if !p.err.is_empty() { a.status = p.err.clone(); }
    let r = bar(); InvalidateRect(a.h, &r, 0);
}
unsafe fn sidebar() {
    let a = app(); let mut v = vec![Side { label: u("This PC"), path: vec![], glyph: 0xE977, used: -1, pin: false }];
    let ids = [(FOLDERID_Desktop, 0xE7F4), (FOLDERID_Downloads, 0xE896), (FOLDERID_Documents, 0xE8A5), (FOLDERID_Pictures, 0xE8B9), (FOLDERID_Music, 0xE8D6), (FOLDERID_Videos, 0xE714), (FOLDERID_Profile, 0xE77B)];
    for (id, g) in ids { let mut q = null_mut(); if SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut q) >= 0 { let path = from_ptr(q); v.push(Side { label: if demo() && g == 0xE77B { u("Demo") } else { base(&path).to_vec() }, path, glyph: g, used: -1, pin: false }); } CoTaskMemFree(q as _); }
    for q in &a.pins { v.push(Side { label: title(q), path: q.clone(), glyph: 0xE718, used: -1, pin: true }); }
    let d = fs::drives(); for e in &d.ents { let n = d.name(e); v.push(Side { label: drive_label(n), path: n.to_vec(), glyph: 0xEDA2, used: if e.size == 0 { 0 } else { ((e.size - e.time.min(e.size)) as u128 * 100 / e.size as u128) as i32 }, pin: false }); }
    a.side = v; layout();
}
unsafe fn drive_label(root: &[u16]) -> W {
    if let Some(t) = crate::ext::label(root) { return t; }
    let mut b = [0u16; 64]; let r = z(root); let ty = GetDriveTypeW(r.as_ptr());
    if ty != 4 && !demo() { GetVolumeInformationW(r.as_ptr(), b.as_mut_ptr(), 64, null_mut(), null_mut(), null_mut(), null_mut(), 0); }
    let n = cut(&b); cat(&[&if n.is_empty() { u(match ty { 2 => "Removable", 4 => "Network", 5 => "Disc", _ => "Local Disk" }) } else { n.to_vec() }, &u(" ("), &root[..2], &[41]])
}

// ---------------------------------------------------------------- preview
struct Prev { info: Vec<W>, gen: u32, text: W, bmp: usize, hex: bool }
unsafe fn clear_prev() { let a = app(); a.pinfo.clear(); if !a.bmp.is_null() { DeleteObject(a.bmp as _); a.bmp = null_mut(); } ShowWindow(a.text, SW_HIDE); SetWindowTextW(a.text, [0].as_ptr()); }
/// What the preview shows now; who works for an older one stops.
static PREV: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
unsafe fn prev_soon() { if app().preview { SetTimer(app().h, T_PREV, 120, None); } }
unsafe fn preview() {
    let a = app(); if !a.preview { return; } let p = a.act; let s = rows(p);
    let f = if s.len() == 1 { a.panes[p].l.at(s[0]).and_then(|e| full(p, s[0]).filter(|f| e.attr & DIR == 0 || f.len() > 3 && arc::inside(f).is_none())) } else { None };
    // A folder is looked through once, not each time something in this one changes.
    if f.as_ref().is_some_and(|f| *f == a.pfile) && a.panes[p].l.at(s[0]).is_some_and(|e| e.attr & DIR != 0) { return; }
    a.pgen += 1; PREV.store(a.pgen, Relaxed); let q = prev_rect(); InvalidateRect(a.h, &q, 0);
    let Some(f) = f else { clear_prev(); a.pfile.clear(); return }; let at = a.panes[p].l.at(s[0]).map_or((0, 0), |e| (e.attr, e.size)); let (at, long) = at;
    clear_prev(); a.pfile = f.clone(); let (h, gen, size) = (a.h as usize, a.pgen, px(512));
    spawn(move || {
        let mut o = Prev { info: vec![], gen, text: vec![], bmp: 0, hex: false };
        // Online-only cloud files are not opened: that would download them.
        if at & 0x40_1000 != 0 { o.text = u("This file is stored online only."); }
        else if arc::inside(&f).is_some_and(|x| !x.1.is_empty()) { o.text = u("Press Enter to open a copy of this file."); }
        else if at & DIR != 0 {
            let t0 = windows_sys::Win32::System::SystemInformation::GetTickCount64(); let late = core::cell::Cell::new(false); let (n, d, s, top) = fs::tally(&f, &|| { late.set(windows_sys::Win32::System::SystemInformation::GetTickCount64() - t0 > 4000); !late.get() && PREV.load(Relaxed) == gen }); let many = |n: u64, t: &str| format!("{} {}{}", n, t, if n == 1 { "" } else { "s" });
            let mut t = format!("{}{}, {}\r\n{}\r\n", if late.get() { "More than " } else { "" }, many(n, "file"), many(d, "folder"), size_text(s)); if !top.is_empty() { t.push_str("\r\nLargest files\r\n"); } o.text = u(&t); for (s, n) in top { o.text.extend(u(&format!("{}   ", size_text(s)))); o.text.extend(n.strip_prefix(&[92]).unwrap_or(&n)); o.text.extend([13, 10]); }
        }
        // ZIP files have their list at the end; others are read from the front, which takes long if they are large.
        else if let Some(l) = if helper::is_archive(&f) && (is(ext(&f), "zip") || long < 64 << 20 || crate::ext::linux(&f)) { arc::folder(&f, &[], &|| PREV.load(Relaxed) == gen).ok().filter(|l| !l.ents.is_empty()) } else { None } {
            arc::forget(); let mut v: Vec<&fs::Ent> = l.ents.iter().collect(); v.sort_by(|a, b| (b.attr & DIR).cmp(&(a.attr & DIR)).then_with(|| fs::natcmp(l.name(a), l.name(b)))); let sum: u64 = v.iter().filter(|e| e.size != fs::NOSIZE).map(|e| e.size).fold(0, |a, b| a.saturating_add(b));
            o.text = if crate::ext::linux(&f) { u("Linux drive\r\n\r\n") } else { u(&format!("{} unpacked\r\n\r\n", size_text(sum))) }; for e in v.iter().take(300) { o.text.extend(l.name(e)); if e.attr & DIR != 0 { o.text.push(92); } if e.size != fs::NOSIZE { o.text.extend(u(&format!("   {}", size_text(e.size)))); } o.text.extend([13, 10]); } if v.len() > 300 { o.text.extend(u(&format!("and {} more", v.len() - 300))); }
        }
        else {
            let b = fs::read(&f, 64 << 10).unwrap_or_default(); let wide = b.starts_with(&[0xFF, 0xFE]);
            if !b.is_empty() && (wide || !b.iter().take(8192).any(|&c| c == 0)) && !is(ext(&f), "pdf") && !is(ext(&f), "svg") {
                let t: W = if wide { b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() } else { let mut e = b.len(); if e == 64 << 10 { while e > 0 && b[e - 1] & 0xC0 == 0x80 { e -= 1; } e = e.saturating_sub(1); } utf8(&b[if b.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 }..e.max(if b.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 })]) };
                for c in t { if c == 10 && o.text.last() != Some(&13) { o.text.push(13); } if c != 0 { o.text.push(c); } }
            } else {
                // Files nobody can picture show their first bytes; programs, archives and documents keep their symbol.
                let odd = !b.is_empty() && !b.starts_with(b"PK") && !b.starts_with(b"MZ") && !b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) && !helper::is_archive(&f) && !["pdf", "svg", "lnk", "ico", "cur", "url"].iter().any(|e| is(ext(&f), e)); o.bmp = thumb(&f, size, if odd { 8 } else { 0 });
                if o.bmp == 0 && odd { if fs::KINDS[..3].iter().any(|k| k.1.split(' ').any(|e| is(ext(&f), e))) { o.bmp = thumb(&f, size, 0); } else { o.text = crate::more::hex(&b[..b.len().min(4096)]); o.hex = true; } }
                if o.bmp != 0 { o.info = about(&f); }
            }
        }
        let q = Box::into_raw(Box::new(o)); if PostMessageW(h as _, WM_PREV, 0, q as isize) == 0 { drop(Box::from_raw(q)); }
    });
}
/// What Windows knows about a picture, video, song or document, in its own words.
unsafe fn about(f: &[u16]) -> Vec<W> {
    use windows_sys::Win32::{Foundation::PROPERTYKEY, System::{Com::StructuredStorage::{PropVariantClear, PROPVARIANT}, LibraryLoader::*}, UI::Shell::PropertiesSystem::SHGetPropertyStoreFromParsingName};
    let image = guid(0x6444048F, 0x4C8B, 0x11D1, [0x8B, 0x70, 0x08, 0x00, 0x36, 0xB1, 0x1A, 0x03]); let photo = guid(0x14B81DA1, 0x0135, 0x4D31, [0x96, 0xD9, 0x6C, 0xBF, 0xC9, 0x67, 0x1A, 0x99]); let sound = guid(0x64440490, 0x4C8B, 0x11D1, [0x8B, 0x70, 0x08, 0x00, 0x36, 0xB1, 0x1A, 0x03]); let video = guid(0x64440491, 0x4C8B, 0x11D1, [0x8B, 0x70, 0x08, 0x00, 0x36, 0xB1, 0x1A, 0x03]); let music = guid(0x56A3372E, 0xCE9C, 0x11D2, [0x9F, 0x0E, 0x00, 0x60, 0x97, 0xC6, 0x86, 0xF6]); let doc = guid(0xF29F85E0, 0x4FF9, 0x1068, [0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9]);
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); let mut s: P = null_mut(); let mut out: Vec<W> = vec![]; let m = LoadLibraryExW(uz("propsys.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    if let (true, Some(show)) = (SHGetPropertyStoreFromParsingName(z(f).as_ptr(), null_mut(), 0, &crate::bar::STORE, &mut s) >= 0 && !s.is_null(), GetProcAddress(m, b"PSFormatForDisplayAlloc\0".as_ptr())) {
        let show: unsafe extern "system" fn(*const PROPERTYKEY, *const PROPVARIANT, i32, *mut *mut u16) -> i32 = core::mem::transmute(show);
        let get = |fmtid, pid| { let key = PROPERTYKEY { fmtid, pid }; let mut v: PROPVARIANT = zeroed(); let mut t = vec![]; if vt::<unsafe extern "system" fn(P, *const PROPERTYKEY, *mut PROPVARIANT) -> i32>(s, 5)(s, &key, &mut v) >= 0 && v.Anonymous.Anonymous.vt != 0 { let mut q = null_mut(); if show(&key, &v, 0, &mut q) >= 0 && !q.is_null() { t = from_ptr(q).iter().copied().filter(|&c| c >= 32 && !(0x200e..=0x202e).contains(&c)).collect(); CoTaskMemFree(q as _); } PropVariantClear(&mut v); } t };
        // Parts that belong together share a line; what is not known is left out.
        let mut line = |v: Vec<W>| { let v: Vec<W> = v.into_iter().filter(|t| !t.is_empty()).collect(); if !v.is_empty() { let mut o = vec![]; for (i, t) in v.iter().enumerate() { if i > 0 { o.extend(u("   ")); } o.extend(t); } out.push(o); } };
        let size = |a: W, b: W| { let n = |t: W| -> W { t.into_iter().filter(|c| (48..58).contains(c)).collect() }; let (a, b) = (n(a), n(b)); if a.is_empty() || b.is_empty() { vec![] } else { cat(&[&a, &u(" x "), &b]) } };
        line(vec![get(doc, 2)]); line(vec![get(music, 2), get(music, 4)]); line(vec![size(get(image, 3), get(image, 4)), size(get(video, 3), get(video, 4)), get(video, 6), get(sound, 3), get(sound, 4)]); let pages = get(doc, 14); line(vec![get(photo, 272), if pages.is_empty() { vec![] } else { cat(&[&pages, &u(if is(&pages, "1") { " page" } else { " pages" })]) }]); line(vec![get(photo, 33437), get(photo, 33434), get(photo, 34855), get(photo, 37386)]); line(vec![get(photo, 36867)]);
    }
    release(s); CoUninitialize(); out
}
/// `how`: 0 falls back to the symbol of the file, 8 does not.
unsafe fn thumb(f: &[u16], size: i32, how: i32) -> usize {
    const IID: windows_sys::core::GUID = guid(0xBCC18B79, 0xBA16, 0x442F, [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B]);
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32); let mut i: P = null_mut(); let mut b: HBITMAP = null_mut();
    if SHCreateItemFromParsingName(z(f).as_ptr(), null_mut(), &IID, &mut i) >= 0 { vt::<unsafe extern "system" fn(P, SIZE, i32, *mut HBITMAP) -> i32>(i, 3)(i, SIZE { cx: size, cy: size }, how, &mut b); release(i); }
    CoUninitialize(); b as usize
}
unsafe fn show_prev(b: Box<Prev>) {
    let a = app(); if b.gen != a.pgen || !a.preview { if b.bmp != 0 { DeleteObject(b.bmp as _); } return; }
    clear_prev(); if b.bmp != 0 { a.bmp = b.bmp as _; a.pinfo = b.info; if cfg!(feature = "hidden-desktop-tests") { fs::write(&join(&env("APPDATA"), &u("Feather\\about.txt")), String::from_utf16_lossy(&a.pinfo.iter().flat_map(|l| { let mut l = l.clone(); l.push(10); l }).collect::<W>()).as_bytes()); } } else if !b.text.is_empty() { if b.hex && a.fixed.is_null() { a.fixed = CreateFontW(-px(11), 0, 0, 0, 0, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz("Consolas").as_ptr()); } send(a.text, WM_SETFONT, if b.hex { a.fixed } else { a.font } as usize, 0); set_text(a.text, &b.text); ShowWindow(a.text, SW_SHOWNA); }
    let q = prev_rect(); InvalidateRect(a.h, &q, 0);
}

// ---------------------------------------------------------------- list control
unsafe fn icon(p: usize, row: usize) -> (i32, u16) {
    let a = app(); let Some(&i) = a.panes[p].l.view.get(row) else { return (0, 0) }; let e = a.panes[p].l.ents[i as usize]; if e.icon >= 0 { return (e.icon, e.ty); }
    let drive = a.panes[p].path().is_empty(); let l = &a.panes[p].l; let x = if e.attr & DIR != 0 { u("\\") } else { low(ext(l.name(&e))) };
    let own = drive && !l.name(&e).starts_with(&[92]) || ["exe", "lnk", "ico", "url", "cur"].iter().any(|s| is(&x, s)) && e.attr & 0x40_1000 == 0 && !a.panes[p].path().starts_with(&[92, 92]) && arc::inside(a.panes[p].path()).is_none();
    let r = match a.exts.get(&x) { Some(&r) if !own => r, _ => {
        let mut s: SHFILEINFOW = zeroed(); let name = if own { full(p, row).unwrap_or_default() } else if x == [92] { u("x") } else { cat(&[&u("x."), &x]) };
        SHGetFileInfoW(z(&name).as_ptr(), if e.attr & DIR != 0 { DIR } else { FILE_ATTRIBUTE_NORMAL }, &mut s, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_TYPENAME | if own { 0 } else { SHGFI_USEFILEATTRIBUTES });
        let t = cut(&s.szTypeName).to_vec(); let ty = a.types.iter().position(|q| *q == t).unwrap_or_else(|| { a.types.push(t); a.types.len() - 1 }) as u16;
        if !own { a.exts.insert(x, (s.iIcon, ty)); } (s.iIcon, ty)
    } };
    let m = &mut a.panes[p].l.ents[i as usize]; m.icon = r.0; m.ty = r.1; r
}
pub fn date(t: u64) -> W {
    if t == 0 { return vec![]; }
    unsafe {
        let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }; let (mut a, mut b): (SYSTEMTIME, SYSTEMTIME) = zeroed();
        FileTimeToSystemTime(&f, &mut a); SystemTimeToTzSpecificLocalTime(null(), &a, &mut b); let mut s = [0u16; 40]; let mut q = [0u16; 40];
        GetDateFormatEx(null(), DATE_SHORTDATE, &b, null(), s.as_mut_ptr(), 40, null()); GetTimeFormatEx(null(), TIME_NOSECONDS, &b, null(), q.as_mut_ptr(), 40); cat(&[cut(&s), &[32, 32], cut(&q)])
    }
}
const TILE: i32 = 96;
/// Kinds of files Windows can usually show a picture of.
fn pictured(n: &[u16]) -> bool { crate::view::shows(n) || ["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "pdf", "svg", "mp3", "flac", "m4a"].iter().any(|e| is(ext(n), e)) }
/// Draws the picture or the icon of a row in the large icons view. Missing pictures are fetched a little later, by a process that ends again.
unsafe fn tile(p: usize, row: usize, dc: HDC) {
    let a = app(); let pane = &a.panes[p]; let Some(e) = pane.l.at(row).copied() else { return }; let mut r = rc(1, 0, 0, 0); if send(pane.list, LVM_GETITEMRECT, row, &mut r as *mut _ as isize) == 0 { return; } let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2); let faint = e.attr & FILE_ATTRIBUTE_HIDDEN != 0;
    if e.attr & (DIR | 0x40_1000) == 0 && e.size > 0 && pictured(pane.l.name(&e)) && !pane.path().starts_with(&[92, 92]) && arc::inside(pane.path()).is_none() { if let Some(f) = full(p, row) {
        let k = low(&f); let turn = a.turn; match a.pics.get_mut(&k).filter(|q| q.time == e.time) {
            Some(q) => { q.seen = turn; if !q.b.is_null() { let m = CreateCompatibleDC(dc); let o = SelectObject(m, q.b as _); AlphaBlend(dc, cx - q.w / 2, cy - q.h / 2, q.w, q.h, m, 0, 0, q.w, q.h, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: if faint { 120 } else { 255 }, AlphaFormat: 1 }); SelectObject(m, o); DeleteDC(m); return; } }
            None => { if !a.want.iter().any(|w| w.0 == k) { a.want.push((k, f, e.time)); } if !a.fetching { SetTimer(a.h, T_PICS, 60, None); } }
        }
    } }
    let (mut w, mut h) = (0, 0); ImageList_GetIconSize(a.big, &mut w, &mut h); ImageList_Draw(a.big, icon(p, row).0, dc, cx - w / 2, cy - h / 2, ILD_TRANSPARENT | if faint { ILD_BLEND50 } else { 0 });
}
/// One file in the list: the mark behind it, its icon or picture, and its texts.
unsafe fn row(p: usize, i: usize, dc: HDC, hot: bool) {
    const TAG: [u32; 7] = [0, 0x5b5bf2, 0x3c96f5, 0x32c3f0, 0x6cc65a, 0xf6a24a, 0xe87fb4];
    let a = app(); let k = colors(); let l = a.panes[p].list; let Some(e) = a.panes[p].l.at(i).copied() else { return }; let part = |what: u32| { let mut r = rc(what as i32, 0, 0, 0); send(l, LVM_GETITEMRECT, i, &mut r as *mut _ as isize); r };
    let on = send(l, LVM_GETITEMSTATE, i, (LVIS_SELECTED | LVIS_FOCUSED | LVIS_DROPHILITED) as isize) as u32; let here = GetFocus() == l; let (sel, drop) = (on & LVIS_SELECTED != 0, on & LVIS_DROPHILITED != 0);
    let all = part(if a.view == 0 { LVIR_BOUNDS } else { LVIR_SELECTBOUNDS }); let m = if a.view == 0 { rc(all.left + px(4), all.top + 1, all.right - px(4), all.bottom - 1) } else { rc(all.left + 1, all.top + 1, all.right - 1, all.bottom - 1) };
    let back = if drop { theme::mix(k.bg, k.accent, 110) } else if sel && here { theme::mix(k.bg, k.accent, if hot { 76 } else { 60 }) } else if sel { k.sel } else if hot { k.hot } else { k.bg }; let ring = on & LVIS_FOCUSED != 0 && here && !sel;
    if back != k.bg || ring { round(dc, &m, back, if drop { k.accent } else if ring { k.line } else { back }); }
    if sel && here && a.view == 0 { let y = (m.top + m.bottom) / 2; let b = rc(m.left, y - px(7), m.left + px(3), y + px(7)); SetDCBrushColor(dc, k.accent); SetDCPenColor(dc, k.accent); SelectObject(dc, GetStockObject(DC_BRUSH)); SelectObject(dc, GetStockObject(DC_PEN)); RoundRect(dc, b.left, b.top, b.right, b.bottom, px(3), px(3)); }
    let faint = e.attr & FILE_ATTRIBUTE_HIDDEN != 0; let tag = if a.tags.is_empty() { None } else { full(p, i).and_then(|f| a.tags.get(&low(&f)).copied()) }; let ink = tag.map_or(if faint { k.dim } else { k.text }, |t| TAG[t as usize]);
    let words = |c: i32| { let mut b = [0u16; 520]; let mut t: LVITEMW = zeroed(); t.mask = LVIF_TEXT; t.iItem = i as i32; t.iSubItem = c; t.pszText = b.as_mut_ptr(); t.cchTextMax = 520; cell(p, &mut t); cut(&b).to_vec() };
    if a.view == 2 {
        tile(p, i, dc); let mut r = part(LVIR_LABEL); r.left += px(2); r.right -= px(2); let t = words(0); SelectObject(dc, a.font); SetTextColor(dc, ink); SetBkMode(dc, TRANSPARENT as i32); DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX); return;
    }
    let (mut w, mut h) = (0, 0); ImageList_GetIconSize(a.small, &mut w, &mut h); let q = part(LVIR_ICON); let x = q.left + if a.view == 0 { px(8) } else { px(4) }; ImageList_Draw(a.small, icon(p, i).0, dc, x, (q.top + q.bottom - h) / 2, ILD_TRANSPARENT | if faint { ILD_BLEND50 } else { 0 });
    let mut r = part(LVIR_LABEL); r.left = x + w + px(7); r.right -= px(4); text(dc, a.font, &words(0), &mut r, ink, 0);
    if a.view == 0 { for c in 1..4 { let mut r = rc(LVIR_BOUNDS as i32, c, 0, 0); if send(l, LVM_GETSUBITEMRECT, i, &mut r as *mut _ as isize) == 0 || r.right - r.left < px(20) { continue; } r.left += px(7); r.right -= px(7); text(dc, a.font, &words(c), &mut r, if sel { k.text } else { k.dim }, if c == 1 { DT_RIGHT } else { 0 }); } }
}
type Pics = Vec<(W, u64, crate::icons::Got)>;
/// Fetches what the last painting missed, in small portions so that the first ones show early.
unsafe fn fetch_pics() {
    let a = app(); let mut v = core::mem::take(&mut a.want); if a.view != 2 || v.is_empty() { return; } v.truncate(16); a.fetching = true; let (h, s) = (a.h as usize, px(TILE));
    if !spawn(move || { let f: Vec<W> = v.iter().map(|x| x.1.clone()).collect(); let g = crate::icons::fetch(&f, s, crate::icons::PICTURE); let o: Pics = v.into_iter().zip(g).map(|(x, g)| (x.0, x.2, g)).collect(); let b = Box::into_raw(Box::new(o)); if PostMessageW(h as _, WM_PICS, 0, b as isize) == 0 { drop(Box::from_raw(b)); } }) { a.fetching = false; }
}
unsafe fn got_pics(v: Pics) {
    let a = app(); a.fetching = false; if a.view != 2 { return; }
    // Keeps what is on screen and a few more; each takes about 36 KB.
    if a.pics.len() > 150 { let t = a.turn; a.pics.retain(|_, q| q.seen >= t); }
    // What was scrolled past meanwhile is no longer wanted; painting asks again for what is on screen.
    a.want.clear();
    a.turn += 1; for (k, time, g) in v { a.pics.insert(k, Pic { b: g.bitmap(), w: g.w, h: g.h, time, seen: a.turn }); } for q in &a.panes { InvalidateRect(q.list, null(), 0); }
}
unsafe fn cell(p: usize, it: &mut LVITEMW) {
    let row = it.iItem as usize; let pane = &app().panes[p]; let Some(e) = pane.l.at(row).copied() else { return }; let drives = pane.path().is_empty();
    if it.mask & LVIF_IMAGE != 0 { it.iImage = icon(p, row).0; }
    if it.mask & LVIF_STATE != 0 && e.attr & FILE_ATTRIBUTE_HIDDEN != 0 { it.state |= LVIS_CUT; }
    if it.mask & LVIF_TEXT != 0 && it.cchTextMax > 0 {
        let t = match it.iSubItem {
            0 if drives => drive_label(pane.l.name(&e)), 0 => pane.l.name(&e).to_vec(),
            1 if e.size == NOSIZE => vec![], 1 => u(&size_text(e.size)),
            2 if drives && pane.l.name(&e).starts_with(&[92]) => u("Read only"), 2 if drives => u(&format!("{} free", size_text(e.time))), 2 => { let t = icon(p, row).1; app().types[t as usize].clone() }
            _ if drives => vec![], _ => date(e.time),
        };
        let n = t.len().min(it.cchTextMax as usize - 1); memcpy(it.pszText as _, t.as_ptr() as _, n * 2); *it.pszText.add(n) = 0;
    }
}
unsafe fn arrows(p: usize) {
    let pane = &mut app().panes[p]; let h = send(pane.list, LVM_GETHEADER, 0, 0) as HWND; let (c, d) = (pane.tab().col as usize, pane.tab().desc);
    for i in 0..4 { let mut x: HDITEMW = zeroed(); x.mask = HDI_FORMAT; send(h, HDM_GETITEMW, i, &mut x as *mut _ as isize); x.fmt &= !(HDF_SORTUP | HDF_SORTDOWN); if i == c { x.fmt |= if d { HDF_SORTDOWN } else { HDF_SORTUP }; } send(h, HDM_SETITEMW, i, &x as *const _ as isize); }
}
unsafe fn set_view(v: u8) { let a = app(); a.view = v; if v != 2 { a.pics.clear(); a.want.clear(); } for q in &a.panes { send(q.list, LVM_SETVIEW, [LV_VIEW_DETAILS, LV_VIEW_LIST, LV_VIEW_ICON][v as usize] as usize, 0); if v == 1 { send(q.list, LVM_SETCOLUMNWIDTH, 0, px(260) as isize); } } layout(); }
unsafe extern "system" fn list_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, p: usize) -> LRESULT {
    // The header reports its painting here; its text colour can only be changed this way.
    if m == WM_NOTIFY && (*(l as *const NMHDR)).code == NM_CUSTOMDRAW { let c = &*(l as *const NMCUSTOMDRAW); let k = colors(); if c.dwDrawStage == CDDS_PREPAINT { let mut r = zeroed(); GetClientRect(c.hdr.hwndFrom, &mut r); fill(c.hdc, &r, k.bg); return (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize; }
        if c.dwDrawStage == CDDS_POSTPAINT { let mut r: RECT = zeroed(); GetClientRect(c.hdr.hwndFrom, &mut r); let mut x = 0; for i in 0..4 { let mut q: RECT = zeroed(); send(c.hdr.hwndFrom, HDM_GETITEMRECT, i, &mut q as *mut _ as isize); x = x.max(q.right); } r.left = x; fill(c.hdc, &r, k.bg); return 0; }
        if c.dwDrawStage == CDDS_ITEMPREPAINT {
            let i = c.dwItemSpec; let mut r = c.rc; fill(c.hdc, &r, k.bg); let t = app().panes[p].tab(); let by = t.col as usize == i; if c.uItemState & CDIS_SELECTED != 0 { round(c.hdc, &rc(r.left + px(2), r.top + 1, r.right - px(2), r.bottom - 1), k.hot, k.hot); }
            r.left += if i == 0 { px(12) } else { px(7) }; r.right -= px(7); let n = u(["Name", "Size", "Type", "Modified"][i.min(3)]); let w = cat(&[&n, if by { if t.desc { &[32, 0x25BE] } else { &[32, 0x25B4] } } else { &[] }]); text(c.hdc, app().font, &w, &mut r, if by { k.text } else { k.dim }, if i == 1 { DT_RIGHT } else { 0 }); return CDRF_SKIPDEFAULT as isize;
        } }
    if m == WM_XBUTTONUP { command(if w >> 16 == 1 { cmd::BACK } else { cmd::FORWARD }); return 1; }
    if m == WM_MBUTTONUP { let mut i: LVHITTESTINFO = zeroed(); i.pt = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 }; let r = send(h, LVM_HITTEST, 0, &mut i as *mut _ as isize); if r >= 0 { if let Some(f) = full(p, r as usize).filter(|f| is_dir(f) || opens_inside(f) || app().panes[p].l.at(r as usize).is_some_and(|e| e.attr & DIR != 0)) { new_tab(p, f, false); } } return 0; }
    if m == WM_MOUSEWHEEL && w & 8 != 0 { let v = app().view; set_view(if (w >> 16) as i16 > 0 { 2 } else if v == 2 { 0 } else { v }); keep_look(app().act); return 0; }
    DefSubclassProc(h, m, w, l)
}
unsafe fn notify(l: LPARAM) -> LRESULT {
    let n = &*(l as *const NMHDR); let a = app(); let p = if n.hwndFrom == a.panes[0].list { 0 } else if n.hwndFrom == a.panes[1].list { 1 } else { return 0 };
    match n.code {
        NM_CUSTOMDRAW => {
            let c = &*(l as *const NMLVCUSTOMDRAW); if c.nmcd.dwDrawStage == CDDS_PREPAINT {
                fill(c.nmcd.hdc, &c.nmcd.rc, colors().bg); let q = &a.panes[p];
                if q.l.view.is_empty() && !q.busy { let mut r = zeroed(); GetClientRect(q.list, &mut r); r.top = (r.bottom / 3).max(px(40)); let (mut g, mut t) = (r, r); g.bottom = g.top + px(40); t.top = g.bottom; t.bottom = t.top + px(24); SelectObject(c.nmcd.hdc, a.glyph as _); text(c.nmcd.hdc, a.glyph, &[if q.filter.is_empty() { 0xE838 } else { 0xE721 }], &mut g, colors().dim, DT_CENTER); text(c.nmcd.hdc, a.font, &if !q.err.is_empty() { q.err.clone() } else { u(if q.filter.is_empty() { "This folder is empty" } else { "Nothing matches" }) }, &mut t, colors().dim, DT_CENTER); }
                return CDRF_NOTIFYITEMDRAW as isize; }
            if c.nmcd.dwDrawStage == CDDS_ITEMPREPAINT { row(p, c.nmcd.dwItemSpec, c.nmcd.hdc, c.nmcd.uItemState & CDIS_HOT != 0); return CDRF_SKIPDEFAULT as isize; }
        }
        LVN_GETDISPINFOW => cell(p, &mut (*(l as *mut NMLVDISPINFOW)).item),
        NM_SETFOCUS => if a.act != p { a.act = p; fields(); layout(); status(); },
        LVN_ITEMCHANGED | LVN_ODSTATECHANGED => { SetTimer(a.h, T_SEL, 40, None); }
        LVN_ITEMACTIVATE => { a.act = p; open_sel(false) }
        LVN_COLUMNCLICK => { let c = (*(l as *const NMLISTVIEW)).iSubItem as u8; let t = a.panes[p].tab(); if t.col == c { t.desc = !t.desc } else { t.col = c; t.desc = c == 1 || c == 3; } arrows(p); arrange(p); keep_look(p); }
        LVN_BEGINLABELEDITW => {
            if a.panes[p].path().is_empty() || arc::inside(a.panes[p].path()).is_some() { return 1; } a.act = p;
            let e = send(n.hwndFrom, LVM_GETEDITCONTROL, 0, 0) as HWND; if let Some(f) = full(p, (*(l as *const NMLVDISPINFOW)).item.iItem as usize) { let b = base(&f); set_text(e, b); let x = ext(b).len(); let end = if x > 0 && !is_dir(&f) { b.len() - x - 1 } else { b.len() }; PostMessageW(e, EM_SETSEL, 0, end as isize); }
        }
        LVN_ENDLABELEDITW => { let i = &(*(l as *const NMLVDISPINFOW)).item; if !i.pszText.is_null() { if let Some(f) = full(p, i.iItem as usize) { rename(&f, &from_ptr(i.pszText)); } } }
        LVN_BEGINDRAG => { a.act = p; if !a.panes[p].path().is_empty() { a.drag = picked(p); if !a.drag.is_empty() { SetCapture(a.h); } } }
        LVN_ODFINDITEMW => { let f = &*(l as *const NMLVFINDITEMW); if f.lvfi.flags & (LVFI_STRING | LVFI_PARTIAL) != 0 { let t = low(&from_ptr(f.lvfi.psz)); let v = &a.panes[p].l; let c = v.view.len(); let s = (f.iStart as usize).min(c); return (s..c).chain(0..s).find(|&r| { let q = base(v.name(v.at(r).unwrap())); q.len() >= t.len() && eqi(&q[..t.len()], &t) }).map_or(-1, |r| r as isize); } return -1; }
        _ => {}
    }
    0
}

// ---------------------------------------------------------------- drag and drop
/// Folder under a screen point: a folder row, the pane itself, a sidebar entry or a tab.
unsafe fn target(pt: POINT) -> Option<W> {
    let a = app(); let mut hl = (0, -1); let mut out = None;
    for p in 0..=a.dual as usize {
        let mut r = zeroed(); GetWindowRect(a.panes[p].list, &mut r); if !inside(&r, pt.x, pt.y) { continue; }
        let mut i: LVHITTESTINFO = zeroed(); i.pt = pt; ScreenToClient(a.panes[p].list, &mut i.pt); let row = send(a.panes[p].list, LVM_HITTEST, 0, &mut i as *mut _ as isize);
        out = Some(a.panes[p].path().clone()); if row >= 0 { if let Some(f) = full(p, row as usize) { if a.panes[p].l.at(row as usize).unwrap().attr & DIR != 0 { out = Some(f); hl = (p, row as i32); } } }
    }
    let mut c = pt; ScreenToClient(a.h, &mut c);
    if out.is_none() { out = match hit(c.x, c.y) { Act::Side(i) => Some(a.side[i].path.clone()), Act::Tab(p, i) => Some(a.panes[p].tabs[i].path.clone()), Act::Crumb(i) => a.crumbs.get(i).map(|c| c.1.clone()), _ => None }; }
    if hl != a.hilite { if a.hilite.1 >= 0 { state(a.panes[a.hilite.0].list, a.hilite.1, 0, LVIS_DROPHILITED); } if hl.1 >= 0 { state(a.panes[hl.0].list, hl.1, LVIS_DROPHILITED, LVIS_DROPHILITED); } a.hilite = hl; }
    out.filter(|t| !t.is_empty())
}
unsafe fn drag_copies(to: &[u16], from: &[u16]) -> bool { if GetAsyncKeyState(17) < 0 { true } else if GetAsyncKeyState(16) < 0 { false } else { to.len() < 2 || from.len() < 2 || lower(to[0]) != lower(from[0]) || to[0] == 92 } }
unsafe fn drag_end() { let a = app(); if a.hilite.1 >= 0 { state(a.panes[a.hilite.0].list, a.hilite.1, 0, LVIS_DROPHILITED); a.hilite.1 = -1; } a.dropto = None; InvalidateRect(a.h, null(), 0); }
unsafe fn drag_move() {
    let a = app(); let mut pt = zeroed(); GetCursorPos(&mut pt); let w = WindowFromPoint(pt);
    if GetAncestor(w, GA_ROOT) != a.h {
        // Leaving the window: hand over to a normal Windows drag.
        let f = core::mem::take(&mut a.drag); ReleaseCapture(); drag_end(); if arc::inside(&f[0]).is_some_and(|x| !x.1.is_empty()) { note(&u("To take files out to another program, copy them with Ctrl+C and paste them there")); return; } if !a.ole { a.ole = OleInitialize(null()) >= 0; }
        let d = parent(&f[0]); let same = f.iter().all(|x| eqi(&parent(x), &d)); let o = helper::ui_object(a.h, &f, &helper::IID_DATA, !same);
        if !o.is_null() { let mut e = 0; SHDoDragDrop(a.h, o as _, null_mut(), DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut e); release(o); refresh_all(); } return;
    }
    let t = target(pt).filter(|t| !a.drag.iter().any(|f| eqi(f, t))); SetCursor(LoadCursorW(null_mut(), if t.is_some() { IDC_HAND } else { IDC_NO }));
    if let Some(t) = &t { let c = drag_copies(t, &a.drag[0]); note(&cat(&[&u(&format!("{} {} item(s) to ", if c { "Copy" } else { "Move" }, a.drag.len())), t])); }
    if t != a.dropto { a.dropto = t; InvalidateRect(a.h, null(), 0); }
}
fn hit(x: i32, y: i32) -> Act { app().hits.iter().rev().find(|h| inside(&h.r, x, y)).map_or(Act::None, |h| h.act) }

// ---------------------------------------------------------------- window
unsafe fn edit_color(dc: HDC) -> LRESULT { let k = colors(); SetTextColor(dc, k.text); SetBkColor(dc, k.field); app().fieldbr as isize }
unsafe fn retheme() {
    let a = app(); a.dark = match a.theme { 1 => true, 2 => false, _ => theme::system_dark() }; a.k = theme::colors(a.dark, a.theme == 3); let k = colors(); theme::apply(a.h, a.dark); theme::caption(a.h, k.panel);
    DeleteObject(a.fieldbr as _); DeleteObject(a.bgbr as _); a.fieldbr = CreateSolidBrush(k.field); a.bgbr = CreateSolidBrush(k.panel);
    for q in &a.panes { theme::control(q.list, a.dark, "DarkMode_Explorer"); theme::control(send(q.list, LVM_GETHEADER, 0, 0) as _, a.dark, "DarkMode_ItemsView"); send(q.list, LVM_SETBKCOLOR, 0, k.bg as isize); send(q.list, LVM_SETTEXTBKCOLOR, 0, k.bg as isize); send(q.list, LVM_SETTEXTCOLOR, 0, k.text as isize); }
    theme::control(a.text, a.dark, "DarkMode_Explorer"); RedrawWindow(a.h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_ERASE | RDW_FRAME);
}
unsafe fn fonts() {
    let a = app(); for f in [a.font, a.bold, a.glyph] { DeleteObject(f as _); }
    let mk = |h: i32, w: i32, n: &str| CreateFontW(-px(h), 0, 0, 0, w, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, uz(n).as_ptr());
    a.font = mk(12, 400, "Segoe UI"); a.bold = mk(12, 600, "Segoe UI"); if exists(&join(&env("WINDIR"), &u("Fonts\\SegUIVar.ttf"))) { for f in [a.font, a.bold] { DeleteObject(f as _); } a.font = mk(12, 400, "Segoe UI Variable Text"); a.bold = mk(12, 600, "Segoe UI Variable Text"); }
    // Windows 11 icon font, or the Windows 10 one with the same symbols.
    let win11 = exists(&join(&env("WINDIR"), &u("Fonts\\SegoeIcons.ttf"))); a.glyph = mk(14, 400, if win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" });
    for h in [a.addr, a.find, a.text, a.panes[0].list, a.panes[1].list] { send(h, WM_SETFONT, a.font as usize, 1); }
    let mut s: SHFILEINFOW = zeroed(); let il = SHGetFileInfoW(uz("x").as_ptr(), DIR, &mut s, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES);
    const IID: windows_sys::core::GUID = guid(0x46EB5926, 0x582E, 0x4017, [0x9F, 0xDF, 0xE8, 0x99, 0x8D, 0xAA, 0x09, 0x50]); let mut big: P = null_mut(); SHGetImageList(SHIL_EXTRALARGE as i32, &IID, &mut big);
    // Large icons are drawn here, so that files can show what is in them; the list only needs to know how much room they take.
    let was = a.tall; a.small = il as _; a.tall = ImageList_Create(1, px(26), ILC_COLOR32, 0, 1);
    a.big = big as _; let old = a.blank; a.blank = ImageList_Create(px(TILE), px(TILE), ILC_COLOR32, 0, 1); a.pics.clear();
    for q in &a.panes { send(q.list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, il as isize); send(q.list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, a.blank as isize); send(q.list, LVM_SETIMAGELIST, LVSIL_STATE as usize, a.tall as isize); } if was != 0 { ImageList_Destroy(was); } if old != 0 { ImageList_Destroy(old); }
}
unsafe fn save() {
    crate::goto::remember(core::mem::take(&mut app().visited));
    let a = app(); let mut w: WINDOWPLACEMENT = zeroed(); w.length = size_of::<WINDOWPLACEMENT>() as u32; GetWindowPlacement(a.h, &mut w); let r = w.rcNormalPosition; let n = |v: &[i32]| u(&v.iter().map(|x| format!("{}", x)).collect::<Vec<_>>().join(","));
    let mut v = vec![("window", n(&[r.left, r.top, r.right, r.bottom, (w.showCmd == SW_SHOWMAXIMIZED as u32) as i32])), ("options", n(&[a.dual as i32, a.preview as i32, a.hidden as i32, a.base.0 as i32, a.theme as i32, !a.photos as i32, a.base.1 as i32, a.base.2 as i32])), ("current", n(&[a.panes[0].cur as i32, a.panes[1].cur as i32]))];
    if a.single {
        // A window opened on one folder keeps the main window's saved tabs.
        v.retain(|x| x.0 != "current"); for (k, t) in ini::load("feather.ini") { match k.as_str() { "tab" => v.push(("tab", t)), "tab2" => v.push(("tab2", t)), "current" => v.push(("current", t)), _ => {} } }
        for q in &a.pins { v.push(("pin", q.clone())); } ini::save("feather.ini", &v); return;
    }
    for t in &a.panes[0].tabs { v.push(("tab", t.path.clone())); } for t in &a.panes[1].tabs { v.push(("tab2", t.path.clone())); } for q in &a.pins { v.push(("pin", q.clone())); }
    ini::save("feather.ini", &v);
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if APP.is_null() || app().h.is_null() { return DefWindowProcW(h, m, w, l); } let a = app(); let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    match m {
        WM_NOTIFY => return notify(l),
        WM_LOADED => loaded(Box::from_raw(l as *mut Loaded)), WM_FOUND => found(Box::from_raw(l as *mut Found)), WM_PREV => show_prev(Box::from_raw(l as *mut Prev)),
        WM_DIRSIZE => { let d = Box::from_raw(l as *mut DirSize); if SIZEGEN[d.pane].load(Relaxed) == d.gen { let q = &mut a.panes[d.pane]; if d.idx == u32::MAX { arrange(d.pane); } else if let Some(e) = q.l.ents.get_mut(d.idx as usize) { e.size = d.size; InvalidateRect(q.list, null(), 0); } } }
        WM_HELPER => { if w == 0 { let made = core::mem::take(&mut a.made); if l == 0 { a.note.clear(); if !made.is_empty() && !a.panes[a.act].search { select_after(a.act, &[made], false); reload(a.act, false); return 0; } } else { note(&u("The operation was cancelled or did not finish")); } refresh_all(); } else { command(w as u32); } }
        WM_PAINT => { let mut ps: PAINTSTRUCT = zeroed(); let dc = BeginPaint(h, &mut ps); let r = ps.rcPaint; let (bw, bh) = (r.right - r.left, r.bottom - r.top); if bw > 0 && bh > 0 { let mem = CreateCompatibleDC(dc); let b = CreateCompatibleBitmap(dc, bw, bh); let o = SelectObject(mem, b as _); SetViewportOrgEx(mem, -r.left, -r.top, null_mut()); paint(mem); BitBlt(dc, r.left, r.top, bw, bh, mem, r.left, r.top, SRCCOPY); SelectObject(mem, o); DeleteObject(b as _); DeleteDC(mem); } EndPaint(h, &ps); }
        WM_ERASEBKGND => return 1,
        WM_SIZE => layout(),
        WM_GETMINMAXINFO => { let i = &mut *(l as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: px(430), y: px(260) }; }
        WM_CTLCOLOREDIT => return edit_color(w as _),
        WM_CTLCOLORSTATIC => { SetTextColor(w as _, colors().text); SetBkColor(w as _, colors().panel); return a.bgbr as isize; }
        WM_COMMAND if l == a.addr as isize && w >> 16 == EN_KILLFOCUS as usize => typing(false),
        WM_COMMAND if l == a.find as isize && w >> 16 == EN_CHANGE as usize && GetFocus() == a.find => { SetTimer(h, T_FILTER, 80, None); }
        WM_TIMER => { KillTimer(h, w); match w { T_RELOAD | 2 => { let p = w - T_RELOAD; if a.panes[p].dirty { if GetCapture().is_null() && send(a.panes[p].list, LVM_GETEDITCONTROL, 0, 0) == 0 { reload(p, true) } else { SetTimer(h, w, 500, None); } } } T_SEL => { status(); prev_soon(); } T_FILTER => { let p = a.act; let was = a.panes[p].search; a.panes[p].filter = get_text(a.find); a.panes[p].search = false; if was { reload(p, false) } else { arrange(p) } } T_PREV => preview(), T_PICS => if !a.fetching { fetch_pics(); }, _ => {} } }
        WM_PICS => got_pics(*Box::from_raw(l as *mut Pics)),
        WM_COPYDATA => { let c = &*(l as *const COPYDATASTRUCT); if (crate::goto::GO..=crate::goto::GO + 2).contains(&c.dwData) && c.cbData > 0 && c.cbData < 65536 { let t = core::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2).to_vec(); let p = a.act; if c.dwData == crate::goto::GO + 2 { let (copy, s) = core::mem::take(&mut a.going); a.visited.push(t.clone()); if exists(&t) { transfer(copy, t, s); } } else if c.dwData == crate::goto::GO { navigate(p, t); } else { new_tab(p, t, true); } SetFocus(a.panes[p].list); return 1; } }
        WM_CONTEXTMENU => { let p = if w == a.panes[0].list as usize { 0 } else if w == a.panes[1].list as usize { 1 } else { return DefWindowProcW(h, m, w, l) }; context(p, l); }
        // A tab that is held changes places with the one the mouse is over.
        WM_MOUSEMOVE if a.pull.is_some() => { let p = a.pull.unwrap(); if w & 1 == 0 { a.pull = None; ReleaseCapture(); } else if let Act::Tab(q, j) | Act::Close(q, j) = hit(x, y) { let g = &mut a.panes[p]; if q == p && j != g.cur { let t = g.tabs.remove(g.cur); g.tabs.insert(j, t); g.cur = j; a.hover = Act::Tab(p, j); layout(); } } }
        WM_LBUTTONUP if a.pull.is_some() => {
            let p = a.pull.take().unwrap(); ReleaseCapture();
            // Let go over the tabs of the other side: it goes there, unless it is the last one here.
            if let Act::Tab(q, j) | Act::Close(q, j) = hit(x, y) { if q != p && a.panes[p].tabs.len() > 1 { let g = &mut a.panes[p]; let t = g.tabs.remove(g.cur); g.cur = g.cur.min(g.tabs.len() - 1); g.keep = None; show(p); let g = &mut a.panes[q]; g.tabs.insert(j, t); g.cur = j; g.keep = None; activate(q); show(q); } }
        }
        WM_MOUSEMOVE => { if !a.drag.is_empty() { drag_move(); } else { let n = hit(x, y); if n != a.hover { a.hover = n; InvalidateRect(h, null(), 0); } if !a.track { a.track = true; let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; TrackMouseEvent(&mut t); } } }
        WM_MOUSELEAVE => { a.track = false; a.hover = Act::None; InvalidateRect(h, null(), 0); }
        WM_CAPTURECHANGED => { a.pull = None; if !a.drag.is_empty() { a.drag.clear(); drag_end(); status(); } }
        WM_LBUTTONUP if !a.drag.is_empty() => { let f = core::mem::take(&mut a.drag); let mut pt = zeroed(); GetCursorPos(&mut pt); let t = target(pt); ReleaseCapture(); drag_end(); status(); if let Some(t) = t { if !f.iter().any(|q| eqi(q, &t)) { let c = drag_copies(&t, &f[0]); transfer(c, t, f); } } }
        WM_LBUTTONDOWN => match hit(x, y) {
            Act::Cmd(id) => command(id), Act::Tab(p, i) => { a.panes[p].cur = i; a.panes[p].keep = None; activate(p); show(p); if a.panes[p].tabs.len() > 1 { SetCapture(h); a.pull = Some(p); } } Act::Close(p, i) => close_tab(p, i), Act::Side(i) => { let t = a.side[i].path.clone(); navigate(a.act, t); SetFocus(a.panes[a.act].list); }
            Act::Crumb(i) => if i + 1 == a.crumbs.len() { command(cmd::ADDR); } else { let t = a.crumbs[i].1.clone(); navigate(a.act, t); SetFocus(a.panes[a.act].list); }, Act::Fork(i) => fork(i),
            Act::Bin => { helper::run(h, "open", &[u("shell:RecycleBinFolder")]); } Act::None => {}
        },
        WM_MBUTTONUP => match hit(x, y) { Act::Tab(p, i) | Act::Close(p, i) => close_tab(p, i), Act::Side(i) => { let t = a.side[i].path.clone(); new_tab(a.act, t, false) } Act::Crumb(i) => { let t = a.crumbs[i].1.clone(); new_tab(a.act, t, false) } _ => {} },
        WM_RBUTTONUP => match hit(x, y) {
            Act::Side(i) => { let (t, pin) = (a.side[i].path.clone(), a.side[i].pin); let mut pt = zeroed(); GetCursorPos(&mut pt); if pin { let q = CreatePopupMenu(); add(q, 1, "Unpin"); if TrackPopupMenuEx(q, TPM_RETURNCMD, pt.x, pt.y, h, null()) == 1 { a.pins.retain(|z| *z != t); sidebar(); save(); } DestroyMenu(q); } else if t.len() == 3 { helper::run(h, "menu", &[u(&format!("{}", pt.x)), u(&format!("{}", pt.y)), u(if a.dark { "1" } else { "0" }), t]); } }
            Act::Tab(p, i) | Act::Close(p, i) => tab_menu(p, i), Act::Bin => command(cmd::EMPTYBIN), _ => {}
        },
        WM_MOUSEWHEEL => { let mut pt = POINT { x, y }; ScreenToClient(h, &mut pt); if let Act::Tab(p, _) | Act::Close(p, _) = hit(pt.x, pt.y) { activate(p); command(if (w >> 16) as i16 > 0 { cmd::PREVTAB } else { cmd::NEXTTAB }); } else if pt.x < px(SIDE) { let rows: i32 = a.side.iter().map(|s| if s.used >= 0 { 38 } else { 30 }).sum::<i32>() + 60; let max = (px(rows) - (bar().top - px(46))).max(0); a.scroll = (a.scroll - (w >> 16) as i16 as i32 / 2).clamp(0, max); layout(); } }
        WM_DROPFILES => { let f = dropped(w as _); let mut pt = zeroed(); DragQueryPoint(w as _, &mut pt); DragFinish(w as _); ClientToScreen(h, &mut pt); let t = target(pt); drag_end(); if let Some(t) = t { let mv = GetAsyncKeyState(16) < 0; transfer(!mv, t, f); } }
        WM_DEVICECHANGE => sidebar(),
        WM_SETTINGCHANGE => { if a.theme == 0 && theme::system_dark() != a.dark { retheme(); } }
        WM_SETFOCUS => { SetFocus(a.panes[a.act].list); }
        WM_DPICHANGED => { a.dpi = (w & 0xffff) as i32; let r = &*(l as *const RECT); fonts(); SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); layout(); }
        WM_COMMAND if l == 0 && w >= 0x8000 => command(w as u32),
        WM_CLOSE => { save(); DestroyWindow(h); }
        WM_DESTROY => { for g in GEN.iter().chain(&SIZEGEN) { g.fetch_add(1, Relaxed); } PostQuitMessage(0); }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

pub unsafe fn run(open: Option<W>, find: Option<W>) {
    plain_typing(); CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    let hi = GetModuleHandleW(null()); let cls = uz("FeatherMain"); let mut wc: WNDCLASSW = zeroed(); wc.lpfnWndProc = Some(proc); wc.hInstance = hi; wc.lpszClassName = cls.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW); wc.hIcon = LoadIconW(hi, 1 as _); RegisterClassW(&wc);
    let ini = ini::load("feather.ini"); let ints = |k: &str| -> Vec<i32> { ini.iter().find(|x| x.0 == k).map(|x| x.1.split(|&c| c == 44).map(|s| num(s) as i32).collect()).unwrap_or_default() };
    let pane = || Pane { tabs: vec![], cur: 0, list: null_mut(), l: Listing::default(), filter: vec![], search: false, busy: false, dirty: false, watch: 0, keep: None, err: vec![], sizes: None };
    let opt = ints("options"); let o = |i: usize| if i == 0 && open.is_some() { 0 } else { opt.get(i).copied().unwrap_or(0) };
    APP = Box::into_raw(Box::new(App { fixed: null_mut(), git: None, h: null_mut(), addr: null_mut(), find: null_mut(), text: null_mut(), panes: [pane(), pane()], act: 0, dual: o(0) != 0, preview: o(1) != 0, hidden: o(2) != 0, view: o(3).clamp(0, 2) as u8, dark: false, theme: o(4).clamp(0, 3) as u8,
        font: null_mut(), bold: null_mut(), glyph: null_mut(), dpi: 96, side: vec![], pins: vec![], scroll: 0, hits: vec![], hover: Act::None, status: vec![], note: vec![], undo: vec![], redo: vec![], closed: vec![], exts: BTreeMap::new(), types: vec![], drag: vec![], dropto: None, hilite: (0, -1),
        bmp: null_mut(), pinfo: vec![], pgen: 0, pfile: vec![], fieldbr: null_mut(), bgbr: null_mut(), track: false, tags: load_tags(), notes: load_notes(), ole: false, single: open.is_some(), photos: o(5) == 0, big: 0, blank: 0, pics: BTreeMap::new(), want: vec![], turn: 0, fetching: false, visited: vec![], going: (false, vec![]),
        k: theme::DARK, small: 0, tall: 0, base: (o(3).clamp(0, 2) as u8, o(6).clamp(0, 3) as u8, o(7) != 0), folders: ini::load("views.ini").into_iter().map(|(k, v)| (v, read_look(&k))).collect(), made: vec![], crumbs: vec![], typing: false, pull: None }));
    let a = app(); let w = ints("window"); let ok = w.len() == 5 && w[2] - w[0] > 300 && !MonitorFromRect(&rc(w[0], w[1], w[2], w[3]), MONITOR_DEFAULTTONULL).is_null();
    let (x, y, cx, cy) = if ok { (w[0], w[1], w[2] - w[0], w[3] - w[1]) } else { (CW_USEDEFAULT, 0, 1100, 680) };
    let h = CreateWindowExW(WS_EX_ACCEPTFILES, cls.as_ptr(), uz("Feather").as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, cx, cy, null_mut(), null_mut(), hi, null()); if h.is_null() { return; }
    a.dpi = GetDpiForWindow(h) as i32;
    let mk = |c: &str, s: u32| CreateWindowExW(0, uz(c).as_ptr(), null(), WS_CHILD | s, 0, 0, 10, 10, h, null_mut(), hi, null());
    a.addr = mk("EDIT", ES_AUTOHSCROLL as u32); a.find = mk("EDIT", WS_VISIBLE | ES_AUTOHSCROLL as u32); a.text = mk("EDIT", WS_VSCROLL | (ES_MULTILINE | ES_READONLY) as u32); send(a.text, EM_SETLIMITTEXT, 1 << 20, 0);
    send(a.find, EM_SETCUEBANNER, 1, uz("Filter, Enter searches subfolders").as_ptr() as isize);
    for p in 0..2 {
        let l = mk("SysListView32", LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS | LVS_EDITLABELS | LVS_AUTOARRANGE); a.panes[p].list = l;
        let ex = LVS_EX_DOUBLEBUFFER | LVS_EX_FULLROWSELECT | LVS_EX_HEADERDRAGDROP | LVS_EX_LABELTIP; send(l, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize); send(l, LVM_SETCALLBACKMASK, LVIS_CUT as usize, 0);
        for (i, t) in ["Name", "Size", "Type", "Modified"].iter().enumerate() { let t = uz(t); let mut c: LVCOLUMNW = zeroed(); c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT; c.fmt = if i == 1 { LVCFMT_RIGHT } else { LVCFMT_LEFT }; c.cx = 100; c.pszText = t.as_ptr() as _; send(l, LVM_INSERTCOLUMNW, i, &c as *const _ as isize); }
        SetWindowSubclass(l, Some(list_proc), 1, p);
    }
    for (k, v) in &ini { match k.as_str() { "tab" | "tab2" if a.single => {} "tab" => a.panes[0].tabs.push(Tab { path: v.clone(), ..Default::default() }), "tab2" => a.panes[1].tabs.push(Tab { path: v.clone(), ..Default::default() }), "pin" => a.pins.push(v.clone()), _ => {} } }
    let cur = ints("current"); for p in 0..2 { if a.panes[p].tabs.is_empty() { let t = if p == 0 { env("USERPROFILE") } else { vec![] }; a.panes[p].tabs.push(Tab { path: t, ..Default::default() }); } a.panes[p].cur = (cur.get(p).copied().unwrap_or(0).max(0) as usize).min(a.panes[p].tabs.len() - 1); }
    a.h = h; fonts(); retheme(); sidebar(); set_view(a.view);
    if let Some(f) = open { go(&f); a.panes[0].tab().back.clear(); } else { show(0); }
    if a.dual { show(1); }
    if let Some(f) = find { SetWindowTextW(a.find, z(&f).as_ptr()); let q = &mut a.panes[0]; q.search = true; q.filter = f; reload(0, false); }
    ShowWindow(h, if ok && w[4] != 0 { SW_SHOWMAXIMIZED } else { SW_SHOWDEFAULT }); SetFocus(a.panes[0].list);
    let mut m: MSG = zeroed();
    loop {
        // The message to quit can get lost: a list being taken down, or a box that was open, may take it out of the queue.
        if IsWindow(h) == 0 { return; }
        let mut hs: [HANDLE; 2] = [null_mut(); 2]; let mut who = [0; 2]; let mut n = 0; for p in 0..2 { if a.panes[p].watch != 0 && !a.panes[p].dirty { hs[n] = a.panes[p].watch as _; who[n] = p; n += 1; } }
        let r = MsgWaitForMultipleObjectsEx(n as u32, hs.as_ptr(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        // While a refresh is pending the handle is not waited on, so a busy folder costs a few reloads a second at most.
        if (r as usize) < n { let p = who[r as usize]; FindNextChangeNotification(hs[r as usize]); if !a.panes[p].search { a.panes[p].dirty = true; SetTimer(h, T_RELOAD + p, 300, None); } }
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if m.message == WM_QUIT { return; }
            if (m.message == WM_KEYDOWN || m.message == WM_SYSKEYDOWN) && a.drag.is_empty() && IsWindowEnabled(h) != 0 && key(&m) { let mut c: MSG = zeroed(); PeekMessageW(&mut c, null_mut(), WM_CHAR, WM_CHAR, PM_REMOVE); continue; }
            if m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE as usize && !a.drag.is_empty() { ReleaseCapture(); continue; }
            TranslateMessage(&m); DispatchMessageW(&m);
        }
    }
}
