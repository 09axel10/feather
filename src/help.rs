//! The settings page with every key and mouse move, to learn them and to look them up again. What is listed here has to match what bar.rs,
//! switch.rs, extras.rs, ui.rs, view.rs, edit.rs, shot.rs and wm.rs act on.
use crate::{extras, ini, rt::*, settings::{go, head, row, Kind, Row, Rows}, shell};

/// "#" starts a group. Otherwise keys, what they do, and a note. " / " stands between keys of which either works or that belong together,
/// "M+" for the keys of the tiling manager.
const ALL: &str = "#Every day
Win\tStart\tType to search apps, settings and files, or a sum
Win+V\tClipboard list\t
Win+A\tQuick settings\tSound, Wi-Fi, brightness and more
Win+N\tHome panel\tTimer, to-do list, calendar, music
Win+F\tFind files on all drives\t
Win+I\tAll settings\t
Win+F1\tThis list\t
Win+1 / 9\tOpen or go to an app on the taskbar\tCounted from the left; again for its next window
#Windows
Alt+Tab\tSwitch windows\tThen 1 to 9, letters to search, Delete to close one
Alt+`\tNext window of the same program\tThe key above Tab; with Shift the one before
Win+Mouse left\tMove a window\tHold Win and drag anywhere in it; to the top edge for full size, to a side for half
Win+Mouse right\tChange the size of a window\tHold Win and drag; the nearest corner follows
Win+Ctrl+T\tKeep a window on top, or let it go\t
Right-click an app\tLive mini picture\tStays on top: wheel for the size, Ctrl+wheel to zoom in, double-click to go there
Win+Up\tFull size\t
Win+Down\tSmaller, then minimized\t
Win+Left / Right\tLeft or right half of the screen\t
Win+Shift+Left / Right\tTo the other screen\t
#Instead of Explorer: windows and desktops
Win+Tab\tAll windows and desktops\tDrag a window onto a desktop to move it there
Win+Z\tPlace on the screen\tHalves, thirds, quarters; Shift+Enter fills the rest
Win+Home\tMinimize all other windows\tAgain to bring them back
Win+D / M\tShow the desktop\tAgain to bring the windows back
Win+Ctrl+D\tNew desktop\t
Win+Ctrl+Left / Right\tPrevious or next desktop\tWith Shift the window comes along
Win+Ctrl+F4\tClose this desktop, keep its windows\t
#Instead of Explorer: tools
Win+E\tFile manager\t
Win+R\tRun\t
Win+X\tTaskbar menu\tTask Manager, settings, pin an app
Win+.\tEmoji and signs\t
Win+P\tChoose the screens\t
Win+Shift+S\tScreenshot\tHold Shift when letting go to draw on it
Win+Shift+T\tCopy text from the screen\t
#Mouse on the taskbar
Click\tGo to a window, or minimize it\t
Middle click\tClose a window\t
Shift+Click\tOpen another window of that program\t
Right click\tWhat an app offers, pin and unpin\tOn an empty part: pin an app, Task Manager, settings
Wheel\tVolume of the app under the mouse\tOver the desktop button: next desktop
Drag\tPut pinned apps in another order\tFiles dropped on the taskbar go to the shelf
#File manager: getting around
Enter\tOpen\tWith Ctrl in a new tab
Backspace / Alt+Up\tFolder above\t
Alt+Left / Right\tBack and forward\t
Ctrl+T / W\tNew tab, close tab\t
Ctrl+Shift+T\tOpen the closed tab again\t
Ctrl+Tab\tNext tab\t
Ctrl+N\tNew window\t
Ctrl+L\tType a path\t
Ctrl+P\tGo to a folder, or run any command\t
Ctrl+F\tFilter\tEnter searches the folders below as well
Ctrl+J\tShow only some kinds, sizes or dates\t
Ctrl+Shift+F\tFind on all drives\t
#File manager: view
Ctrl+1 / 2 / 3\tDetails, list, large icons\t
Ctrl+D\tTwo folders side by side\tTab goes to the other one
Ctrl+Shift+D\tCompare both sides\t
Space\tPreview\t
Ctrl+H\tHidden files\t
F6\tSizes of folders\t
F5\tRead the folder again\t
#File manager: files
Ctrl+C / X / V\tCopy, cut, paste\t
Ctrl+Shift+V\tPaste as shortcut\t
F7 / F8\tCopy or move to the other side\tWith Shift to any folder
F2\tRename\tSeveral files: by pattern
Delete\tTo the Recycle Bin\tWith Shift for ever
Ctrl+Z / Y\tUndo, redo\t
Ctrl+Shift+N\tNew folder\t
Ctrl+G\tPut the selected files into a new folder\t
Ctrl+A / I\tSelect all, or the others\t
Ctrl+Shift+A\tSelect by name\t
Ctrl+Shift+C\tCopy the path\t
Ctrl+E\tEdit text\t
Alt+Enter\tProperties\t
#Picture viewer
Left / Right\tPrevious, next picture\t
Plus / Minus\tLarger, smaller\t0 fits it to the window, 1 shows its real size
R / H\tTurn, mirror\t
C\tCut out a part\tDrag, then Enter saves it as a new picture
Ctrl+S\tSave a copy as it is shown\t
I\tDetails\tSize, date, camera
S\tSlide show\t
P\tStop a moving GIF, or go on\t
T\tRow of small pictures\t
G\tGrey\t
B / D\tBrighter, darker\tSaving a copy keeps it
F11\tFull screen\t
Ctrl+Shift+C\tCopy the picture\t
Delete\tTo the Recycle Bin\t
#Music player
Space\tPlay or pause\t
Left / Right\tFive seconds back or on\t
Up / Down\tLouder, quieter\t
N / P\tNext, previous song\t
S / R\tIn any order, over and over\t
#Table
Click a heading\tSort by it\tAgain turns the order around, a third time takes it back
Ctrl+C\tCopy the row\t
Enter\tShow the file of that row\tWhere the table lists files
#Sticky notes
Drag the strip\tMove a note\tThe edges change its size
Ctrl+N\tNew note\t
#Text editor
Ctrl+S\tSave\tWith Shift under another name
Ctrl+F / H\tFind, replace\t
F3\tNext match\tWith Shift the one before
Ctrl+G\tGo to a line\t
F5\tDate and time\t
Alt+Up / Down\tMove the line\t
Ctrl+D\tThe line once more\t
Ctrl+Shift+K\tRemove the line\t
Ctrl+U\tlower case\tWith Shift UPPER CASE
Alt+Z\tBreak long lines\t
Ctrl+Plus / Minus\tLarger, smaller letters\t
#Screen ruler
Click\tCopy the size shown\tIt reaches to where the colour changes
Drag\tMeasure from one point to another\t
Esc\tStop\t
#Vitals
Click processor, memory or graphics\tLoad, temperatures, clock, network, drives\t
Side screen\tThe same as a dashboard\tRight-click it for colours and more
F11 or double-click\tFill the screen\t
D\tDim it for the night\t
#Task Manager
Right-click a program\tPause, priority, connections\t
Delete\tEnd it\tTwice, to be sure
#Comparing two texts
N / P	Next, previous difference	F8 and Shift+F8 do the same
Left / Right	Move along long lines	
F5	Read both files again	
#Recording a GIF
Drag, or click a window	Record that part of the screen	Click the small bar with the red dot to stop; 10 minutes at most
#Screenshot
Enter\tTake all, or what is marked\t
Arrow keys\tMove the mouse by one dot\t
Backspace\tTake back the last drawing\t
Esc\tStop\t
#Tiling, while it runs
M+T\tTiling on or off\t
M+S\tNext layout\t
M+J / K\tNext, previous window\tWith Shift the window moves
M+M\tMake this the main window\t
M+L / H\tLarger, smaller main area\t
M+1 / 9\tGo to a workspace\tWith Shift the window goes there
M+Shift+Space\tFloat or tile this window\t
M+Shift+Q\tClose the window\t
M+Shift+E\tFile manager";

fn line(keys: &str, what: &str, note: &str) -> Row { row(what, note, Kind::Keys(String::from(keys)), |_| {}) }
pub fn page() -> Rows {
    let mut v = vec![]; let own = extras::keys(); let s = |w: &[u16]| String::from_utf16_lossy(w);
    if !own.is_empty() { let apps = crate::start::names(); v.push(head("Your own")); for (k, w) in own { let name = if w.starts_with(&u("do:")) { extras::DO.iter().find(|d| is(&w[3..], d.0)).map_or(String::new(), |d| String::from(d.1)) } else { apps.iter().find(|a| eqi(&a.1, &w)).map_or_else(|| s(base(&w)), |a| s(&a.0)) }; let key = if k >= 112 { format!("Ctrl+Alt+F{}", k - 111) } else { format!("Ctrl+Alt+{}", k as u8 as char) }; v.push(line(&key, &name, "")); } }
    let m = ini::load("wm.ini").into_iter().find(|x| x.0 == "mod").map_or("Alt+", |x| if is(&x.1, "winalt") { "Win+Alt+" } else if is(&x.1, "ctrlalt") { "Ctrl+Alt+" } else { "Alt+" });
    for l in ALL.lines() { if let Some(h) = l.strip_prefix('#') { v.push(head(h)); continue; } let mut p = l.split('\t'); let (k, what, note) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or("")); v.push(line(&k.replace("M+", m), what, note)); }
    v.extend([head("More"), go("Your own keys and the corners of the screen", "", "Set up", || unsafe { shell::me("--settings keys"); })]); v
}
