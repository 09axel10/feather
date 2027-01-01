//! Command numbers shared by the menus, the keyboard and the helper process (all >= 0x8000).
macro_rules! ids { ($($n:ident),*) => { ids!(@ 0x8000u32; $($n),*); }; (@ $v:expr; $n:ident $(, $r:ident)*) => { #[allow(dead_code)] pub const $n: u32 = $v; ids!(@ $v + 1; $($r),*); }; (@ $v:expr;) => {}; }
ids!(BACK, FORWARD, UP, REFRESH, NEWDIR, NEWFILE, VIEW, DETAILS, LIST, ICONS, DUAL, PREVIEW, MENU, HIDDEN, OPEN, OPENTAB, NEWTAB, CLOSETAB, REOPEN, NEXTTAB, PREVTAB,
    COPY, CUT, PASTE, DELETE, PURGE, RENAME, SELALL, INVERT, UNDO, REDO, COPYPATH, PROPS, TERM, ZIP, UNZIP, HASH, SIZES, PIN, OTHERCOPY, OTHERMOVE, SWITCH,
    ADDR, FIND, NEWWIN, WM, DEFAULT, THEME, EMPTYBIN, KEYS, BAR, UNZIPHERE, PACK, PACK1, PACK2, PACK3, PACK4, PACK5, COMPARE, SPACE, SHOT, TASKS, TAG0, TAG1, TAG2, TAG3, TAG4, TAG5, TAG6, INSIDE, SEEK, SAME, PHOTOS);
pub const TAGS: [&str; 7] = ["None", "Red", "Orange", "Yellow", "Green", "Blue", "Purple"];
