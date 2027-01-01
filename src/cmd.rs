//! Command numbers shared by the menus, the keyboard and the helper process (all >= 0x8000).
macro_rules! ids { ($($n:ident),*) => { ids!(@ 0x8000u32; $($n),*); }; (@ $v:expr; $n:ident $(, $r:ident)*) => { #[allow(dead_code)] pub const $n: u32 = $v; ids!(@ $v + 1; $($r),*); }; (@ $v:expr;) => {}; }
ids!(BACK, FORWARD, UP, REFRESH, NEWDIR, NEWFILE, VIEW, DETAILS, LIST, ICONS, DUAL, PREVIEW, MENU, HIDDEN, OPEN, OPENTAB, NEWTAB, CLOSETAB, REOPEN, NEXTTAB, PREVTAB,
    COPY, CUT, PASTE, DELETE, PURGE, RENAME, SELALL, INVERT, UNDO, REDO, COPYPATH, PROPS, TERM, ZIP, UNZIP, HASH, SIZES, PIN, OTHERCOPY, OTHERMOVE, SWITCH,
    ADDR, FIND, NEWWIN, WM, DEFAULT, THEME, EMPTYBIN, KEYS, BAR, UNZIPHERE, PACK, PACK1, PACK2, PACK3, PACK4, PACK5, COMPARE, SPACE, SHOT, TASKS, TAG0, TAG1, TAG2, TAG3, TAG4, TAG5, TAG6, INSIDE, SEEK, SAME, PHOTOS, GOTO, VIEWALL, INUSE, SHRINK, SETS, GATHER, PICKBY, NAMES, NARROW);
pub const TAGS: [&str; 7] = ["None", "Red", "Orange", "Yellow", "Green", "Blue", "Purple"];
/// The main menu, which "Go to or run" also searches. 0 is a line.
pub const ITEMS: [(u32, &str); 41] = [(NEWTAB, "New tab\tCtrl+T"), (NEWWIN, "New window\tCtrl+N"), (NEWDIR, "New folder\tCtrl+Shift+N"), (NEWFILE, "New text file"), (SETS, "Sets of tabs..."), (0, ""),
        (UNDO, "Undo\tCtrl+Z"), (REDO, "Redo\tCtrl+Y"), (SELALL, "Select all\tCtrl+A"), (INVERT, "Invert selection\tCtrl+I"), (NARROW, "Show only...\tCtrl+J"), (PICKBY, "Select by name...\tCtrl+Shift+A"), (GATHER, "Put selected into a new folder...\tCtrl+G"), (0, ""),
        (DETAILS, "Details\tCtrl+1"), (LIST, "List\tCtrl+2"), (ICONS, "Large icons\tCtrl+3"), (VIEWALL, "Use this view for all folders"), (DUAL, "Dual pane\tCtrl+D"), (PREVIEW, "Preview\tSpace"), (HIDDEN, "Hidden files\tCtrl+H"), (THEME, "Change theme"), (0, ""),
        (SIZES, "Calculate folder sizes\tF6"), (GOTO, "Go to or run...\tCtrl+P"), (SEEK, "Find on all drives\tCtrl+Shift+F"), (SPACE, "What takes the space here"), (SAME, "Find duplicate files here"), (COMPARE, "Compare both panes\tCtrl+Shift+D"), (TERM, "Open in Terminal"), (PIN, "Pin / unpin folder"), (EMPTYBIN, "Empty Recycle Bin..."), (0, ""),
        (SHOT, "Screenshot..."), (TASKS, "Task Manager"), (0, ""), (WM, "Tiling window manager"), (BAR, "Feather taskbar"), (DEFAULT, "Default file manager"), (PHOTOS, "Open pictures in Feather"), (KEYS, "Keyboard shortcuts")];
