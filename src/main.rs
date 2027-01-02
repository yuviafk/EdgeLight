//! EdgeLight: a notch at the top of the screen, or a line at its right edge,
//! that opens.
//! This file owns the window; `app` decides what is in it.
#![windows_subsystem = "windows"]

mod app;
mod behind;
#[cfg(feature = "demo")]
mod demo;
mod discord;
mod ear;
mod files;
mod gfx;
mod hand;
mod icons;
mod net;
mod package;
mod photos;
mod reply;
mod seek;
mod scenes;
mod system;
mod worker;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::time::Instant;

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME};
use windows::Win32::System::Ole::{IDropTarget, OleInitialize, RegisterDragDrop};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetCurrentProcessId, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS};
use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use app::{After, App, Mode, GH, GW, H, NH, NW, W};
use gfx::{Gfx, Pix, C};

const WM_NEWS: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// Another program came to the front, or one was made small.
const WM_FRONT: u32 = WM_APP + 3;
const WM_TICK: u32 = WM_APP + 4;
/// EdgeLight was started once more, so perhaps it could not be opened.
const WM_AGAIN: u32 = WM_APP + 5;
const T_WATCH: usize = 2;
const T_PEEK: usize = 3;
const T_IN: usize = 4;
const T_OUT: usize = 5;
const T_CLOCK: usize = 6;
const T_LEFT: usize = 7;
const T_OUTSIDE: usize = 8;
const T_FRONT: usize = 9;
const T_IDLE: usize = 10;
/// So long it stays ready to open at once.
const REST: u32 = 900_000;
const T_KEY: usize = 11;

struct Shell {
    app: App,
    g: Gfx,
    scale: f32,
    last: Instant,
    moving: bool,
    tracking: bool,
    /// What is behind the closed panel, as it is.
    raw: Option<Pix>,
    /// How long drawing takes, in ms.
    cost: f32,
    /// Since when the panel is open.
    since: Option<Instant>,
    /// Every click goes through the window, and whether the top edge is watched.
    ghost: (bool, bool),
    /// How often it was looked at while nothing happened.
    rested: u8,
}
thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    /// Since when something moves, how many pictures that were, and the longest
    /// time between two, in ms.
    static MOVE: Cell<(Instant, u32, u32)> = Cell::new((Instant::now(), 0, 0));
    /// The text box is the one of the search.
    static HUNTS: Cell<bool> = const { Cell::new(false) };
    /// The small window with the text box, and the box.
    static BOX: Cell<(HWND, HWND)> = const { Cell::new((HWND(std::ptr::null_mut()), HWND(std::ptr::null_mut()))) };
    /// The colour of the box to type in, and whether the panel is light.
    static PAPER: Cell<(C, bool)> = const { Cell::new((C(0.13, 0.19, 0.28, 1.), false)) };
    /// The panel, for files that are dropped on it.
    static HOME: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    /// The program in front when the colours were last taken, and how often to look again.
    static FRONT: Cell<(isize, u8)> = const { Cell::new((0, 0)) };
    /// The mouse is at the top edge, over another program.
    static NEAR: Cell<bool> = const { Cell::new(false) };
    /// The keys that work everywhere are taken from Windows.
    static KEYED: Cell<bool> = const { Cell::new(false) };
    /// The key that mutes, since when it is down, and whether that muted.
    static HELD: Cell<Option<(u32, Instant, bool)>> = const { Cell::new(None) };
    /// The screen it is on.
    static MON: Cell<HMONITOR> = const { Cell::new(HMONITOR(std::ptr::null_mut())) };
    /// Words that were not sent yet, by what they are for.
    static DRAFTS: RefCell<Vec<(i64, String)>> = const { RefCell::new(Vec::new()) };
    /// What Windows sends when the taskbar was started again.
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
}

pub fn data_dir() -> PathBuf {
    let d = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.join("data"))).unwrap_or_else(|| "data".into());
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn log(s: &str) {
    use std::io::Write;
    let p = data_dir().join("log.txt");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 100_000) {
        // The last part is still of use.
        let _ = std::fs::rename(&p, data_dir().join("log before.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        // In one piece, as others write too.
        let _ = f.write_all(format!("{:02}:{:02}:{:02}.{:03} {s}\n", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds).as_bytes());
    }
}
/// Hands news to the window from any thread.
pub fn post(hwnd: isize, m: worker::Msg) {
    let p = Box::into_raw(Box::new(m));
    unsafe {
        if PostMessageW(Some(HWND(hwnd as _)), WM_NEWS, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// Percent of memory in use, free megabytes, and what this program holds.
fn memory() -> (u32, u64, usize) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let mut p = PROCESS_MEMORY_COUNTERS::default();
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut p, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
    }
    (m.dwMemoryLoad, m.ullAvailPhys >> 20, p.PagefileUsage >> 20)
}
fn log_memory(when: &str) {
    let (load, free, own) = memory();
    // What is only its own and in memory right now is what Task Manager shows.
    let mut p = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    let (gdi, user) = unsafe { (GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS), GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS)) };
    let known = unsafe {
        GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut p).cast(), p.cb).is_ok()
    };
    let mb = |v: usize| v as f32 / 1_048_576.;
    let more = if known { format!("; private in memory {:.1} MB, all in memory {:.1} MB", mb(p.PrivateWorkingSetSize), mb(p.WorkingSetSize)) } else { String::new() };
    log(&format!("{when}: laptop memory {load}% used, {free} MB free; Edge light holds {own} MB{more}; {gdi} drawing and {user} window handles"));
}

fn main() {
    if std::env::args().any(|a| a == "--put-right") {
        // Asked by the uninstaller.
        return discord::put_right();
    }
    if let Err(e) = run() {
        log(&format!("stopped: {e}"));
        unsafe { MessageBoxW(None, &HSTRING::from(format!("EdgeLight could not start.\n\n{e}")), w!("EdgeLight"), MB_ICONERROR) };
    }
}

/// Windows slows down programs that are never in front. This one has to answer
/// the mouse at once, and needs little.
unsafe fn be_quick() {
    use windows::Win32::System::Threading::*;
    let o = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, StateMask: 0 };
    if let Err(e) = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const o).cast(), size_of_val(&o) as u32) {
        log(&format!("power: {e}"));
    }
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    // Windows answers this only when it has time, so it is asked elsewhere.
    std::thread::spawn(|| loop {
        let said = SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE);
        // Windows says so on the empty desktop too at times. Nothing could be
        // opened then, so there has to be a window that fills the screen.
        let (real, what) = fills_screen(GetForegroundWindow());
        let now = said && real;
        if FULL.swap(now, std::sync::atomic::Ordering::Relaxed) != now || said && !real {
            thread_local!(static SAID: RefCell<(String, u32)> = const { RefCell::new((String::new(), 0)) });
            SAID.with_borrow_mut(|s| {
                let t = format!("full screen: {now}; Windows says {said}, in front is {what}");
                if s.0 != t && s.1 < 40 {
                    log(&t);
                    *s = (t, s.1 + 1);
                }
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(1000));
    });
    // Pictures in step with the screen, for as long as something moves.
    let _ = TICKER.set(std::thread::spawn(|| loop {
        if !MOVING.load(SeqCst) {
            std::thread::park();
            continue;
        }
        let t = Instant::now();
        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
        // Fast screens get every second one, and there is always time for the mouse.
        let gone = t.elapsed().as_millis() as u64;
        if gone < 9 {
            std::thread::sleep(std::time::Duration::from_millis(11 - gone));
        }
        let hwnd = HWND(WINDOW.load(SeqCst) as _);
        if !hwnd.is_invalid() && !TICK.swap(true, SeqCst) {
            let _ = PostMessageW(Some(hwnd), WM_TICK, WPARAM(0), LPARAM(0));
        }
    }).thread().clone());
}
static MOVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A picture is asked for and not drawn yet.
static TICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TICKER: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();
static WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Whether this window is one that can be seen and covers its whole screen, and
/// what kind of window it is.
unsafe fn fills_screen(w: HWND) -> (bool, String) {
    let class = class_of(w);
    let (mut id, mut r, mut m) = (0, RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
    GetWindowThreadProcessId(w, Some(&mut id));
    let real = !w.is_invalid() && id != GetCurrentProcessId() && !shell(&class) && IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() && !system::is_unseen(w.0 as isize) && !system::cloaked(w)
        && GetWindowRect(w, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut m).as_bool()
        && { let m = m.rcMonitor; r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom };
    (real, class)
}
unsafe fn class_of(w: HWND) -> String {
    let mut b = [0u16; 64];
    let n = GetClassNameW(w, &mut b).max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}
/// Windows' own: the desktop, the taskbar, the start menu and the like.
fn shell(class: &str) -> bool {
    matches!(class, "" | "Progman" | "WorkerW" | "#32769" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame" | "TaskSwitcherWnd" | "#32768")
}
/// Whether something fills the screen.
static FULL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Tells in the log when something took so long that it can be felt.
fn told_slow(what: &str, ms: u128) {
    thread_local!(static N: Cell<u32> = const { Cell::new(0) });
    if N.get() < 40 {
        N.set(N.get() + 1);
        log(&format!("slow: {what}, {ms} ms"));
    }
}

fn run() -> Result<()> {
    unsafe {
        log("---- start 2.12.1");
        if std::env::args().any(|a| a == "--again") {
            // The one before is just closing.
            for _ in 0..60 {
                match windows::Win32::System::Threading::OpenMutexW(windows::Win32::System::Threading::SYNCHRONIZATION_SYNCHRONIZE, false, w!("EdgeLight.OnlyOne")) {
                    Ok(h) => { let _ = CloseHandle(h); }
                    Err(_) => break,
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        if package::hand_over() {
            return Ok(());
        }
        let _one = CreateMutexW(None, true, w!("EdgeLight.OnlyOne"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            log("already running");
            if let Ok(w) = FindWindowW(w!("EdgeLight"), None) {
                let _ = PostMessageW(Some(w), WM_AGAIN, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        log_memory("at start");
        let (load, free, _) = memory();
        if free < 150 {
            let t = format!("Your laptop's memory is almost full ({load}% used), so EdgeLight did not start.\n\nClose a few programs or browser tabs, then open it again.");
            MessageBoxW(None, &HSTRING::from(t), w!("EdgeLight"), MB_ICONINFORMATION);
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        be_quick();
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: w!("EdgeLight"), hCursor: arrow, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(boxproc), hInstance: inst, lpszClassName: w!("EdgeLightBox"), hCursor: arrow, ..Default::default() });
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("EdgeLight"), w!("EdgeLight"), WS_POPUP, 0, 0, 10, 10, None, None, Some(inst), None)?;
        let (tx, rx) = channel();
        let h = hwnd.0 as isize;
        #[cfg(not(feature = "demo"))]
        std::thread::spawn(move || worker::run(h, &rx));
        #[cfg(feature = "demo")]
        std::thread::spawn(move || demo::run(h, &rx));
        let shell = Shell { app: App::new(tx, package::ours()), g: Gfx::new()?, scale: 1., last: Instant::now(), moving: false, tracking: false, raw: None, cost: 0., since: None, ghost: (false, false), rested: 0 };
        SHELL.with(|s| *s.borrow_mut() = Some(shell));
        place(hwnd);
        blend(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        HOME.set(hwnd);
        system::make_preview();
        in_front(hwnd, true);
        with(hwnd, |s| {
            frost(s);
            let keys = s.app.plan.keys[0].map_or(String::new(), |k| format!(", or press {}", k.say()));
            let how = if s.app.notched() { format!("Point at the top edge{keys}") } else { format!("Drag the edge{keys}") };
            s.app.say("EdgeLight is ready", &how, 7000);
        });
        for (from, to) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)] {
            SetWinEventHook(from, to, None, Some(fronted), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        tray(hwnd, NIM_ADD);
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        SetTimer(Some(hwnd), T_WATCH, 1500, None);
        let _ = AddClipboardFormatListener(hwnd);
        let target: IDropTarget = files::Target(|o| with(HOME.get(), |s| s.app.files_over(o))).into();
        if let Err(e) = RegisterDragDrop(hwnd, &target) {
            log(&format!("files cannot be dropped: {e}"));
        }
        log("the line is on the screen");
        log_memory("running");

        let mut m = MSG::default();
        loop {
            // The hand first: pictures that wait to be drawn must not hold it up.
            if !PeekMessageW(&mut m, None, WM_MOUSEFIRST, WM_MOUSELAST, PM_REMOVE).as_bool() && !PeekMessageW(&mut m, None, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE).as_bool() {
                let _ = GetMessageW(&mut m, None, 0, 0);
            }
            if m.message == WM_QUIT {
                break;
            }
            if m.message == WM_KEYDOWN && m.hwnd == BOX.get().1 && !m.hwnd.is_invalid() {
                let hunting = SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.tab == app::Tab::Search)));
                match VIRTUAL_KEY(m.wParam.0 as u16) {
                    k @ (VK_UP | VK_DOWN) if hunting => {
                        with(hwnd, |s| s.app.pick_step(if k == VK_DOWN { 1 } else { -1 }));
                        continue;
                    }
                    VK_ESCAPE if hunting => {
                        with(hwnd, |s| s.app.go(Mode::Shut, 0.));
                        continue;
                    }
                    VK_RETURN => {
                        take_reply(hwnd);
                        continue;
                    }
                    VK_ESCAPE => {
                        // The words stay and are there again with the same message.
                        with(hwnd, |s| s.app.unpop());
                        continue;
                    }
                    _ => {}
                }
            }
            let _ = TranslateMessage(&m);
            let (late, t) = (windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(m.time), Instant::now());
            if matches!(m.message, WM_LBUTTONDOWN | WM_LBUTTONUP) && (120..60_000).contains(&late) {
                told_slow("the mouse had to wait", u128::from(late));
            }
            DispatchMessageW(&m);
            let ms = t.elapsed().as_millis();
            // Files being dragged and the menu keep it that long on purpose.
            if ms > 100 && m.hwnd == hwnd && !matches!(m.message, WM_MOUSEMOVE | WM_TRAY) {
                told_slow(&format!("message {:#x} {}", m.message, m.wParam.0), ms);
            }
        }
        tray(hwnd, NIM_DELETE);
        discord::put_right();
    }
    Ok(())
}

/// Changes the state, draws it, then does what it asks of the window. The
/// state is free again by then, as Windows may call straight back.
unsafe fn with(hwnd: HWND, f: impl FnOnce(&mut Shell)) {
    let after = SHELL.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return vec![] };
        let Some(s) = s.as_mut() else { return vec![] };
        s.app.draft = !s.app.searching() && !box_text().trim().is_empty();
        f(s);
        // It is drawn as soon as it stands in its new place.
        if !s.app.after.contains(&After::Place) {
            paint(hwnd, s);
        }
        if s.app.moving() != s.moving {
            s.moving = !s.moving;
            if s.moving {
                s.last = Instant::now();
                WINDOW.store(hwnd.0 as isize, SeqCst);
                MOVE.set((Instant::now(), 0, 0));
            } else {
                // How smooth it is on this computer.
                let (t, n, longest) = MOVE.get();
                thread_local!(static SAID: Cell<u32> = const { Cell::new(0) });
                if n > 6 && SAID.get() < 12 {
                    SAID.set(SAID.get() + 1);
                    log(&format!("moved: {n} pictures in {} ms, longest wait {longest} ms", t.elapsed().as_millis()));
                }
            }
            TICK.store(false, SeqCst);
            MOVING.store(s.moving, SeqCst);
            if let Some(t) = TICKER.get() {
                t.unpark();
            }
        }
        // The notch is black, so it need not know what is behind it.
        behind::want(hwnd, !s.app.notched() && !s.app.slim() && !s.app.typing, s.scale);
        // Over a game the top edge is nobody's business, and the mouse is fast there.
        let ghost = (s.app.ghost(), s.app.ghost() && !s.app.hidden);
        if ghost != s.ghost {
            s.ghost = ghost;
            s.tracking = false;
            s.app.mouse_lost();
            pass(hwnd, ghost.0, ghost.1);
        }
        // While keys are being chosen, they are only keys.
        if s.app.catching.is_none() != KEYED.get() || s.app.after.contains(&After::Keys) {
            take_keys(hwnd, s);
        }
        // Some time after closing, what is not needed goes.
        static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let quiet = s.app.mode == Mode::Shut && !s.moving;
        if QUIET.swap(quiet, std::sync::atomic::Ordering::Relaxed) != quiet {
            if quiet {
                s.rested = 0;
                SetTimer(Some(hwnd), T_IDLE, REST, None);
            } else {
                let _ = KillTimer(Some(hwnd), T_IDLE);
            }
        }
        let open = s.app.mode == Mode::Open;
        if open != s.since.is_some() {
            s.since = open.then(Instant::now);
            if open {
                GetAsyncKeyState(i32::from(VK_LBUTTON.0));
                SetTimer(Some(hwnd), T_OUTSIDE, 80, None);
            } else {
                // Once is enough to see how this computer copes.
                static TOLD: std::sync::Once = std::sync::Once::new();
                TOLD.call_once(|| {
                    log(&format!("one picture of the panel takes {:.1} ms", s.cost));
                    log_memory("after the first use");
                });
                let _ = KillTimer(Some(hwnd), T_OUTSIDE);
            }
        }
        match s.app.ticking() {
            0 => {
                let _ = KillTimer(Some(hwnd), T_CLOCK);
            }
            ms => {
                // A slow computer gets half as many pictures, a very slow one a third.
                let ms = if ms < 30 { if s.cost > 18. { 62 } else if s.cost > 9. { 31 } else { ms } } else { ms };
                SetTimer(Some(hwnd), T_CLOCK, ms, None);
            }
        }
        std::mem::take(&mut s.app.after)
    });
    fit_box();
    for a in after {
        match a {
            After::Capture(true) => {
                SetCapture(hwnd);
            }
            After::Capture(false) => {
                let _ = ReleaseCapture();
            }
            After::PeekFor(ms) => {
                SetTimer(Some(hwnd), T_PEEK, ms, None);
            }
            After::HoverIn => {
                let _ = KillTimer(Some(hwnd), T_OUT);
                SetTimer(Some(hwnd), T_IN, 220, None);
            }
            After::NearIn => {
                let _ = KillTimer(Some(hwnd), T_OUT);
                let wait = SHELL.with(|s| s.borrow().as_ref().map_or(260, |s| s.app.patience()));
                SetTimer(Some(hwnd), T_IN, wait, None);
                get_ready(hwnd);
            }
            After::Place => {
                // The same as when the screen changes.
                let _ = PostMessageW(Some(hwnd), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(Some(hwnd), WM_FRONT, WPARAM(0), LPARAM(0));
            }
            // Done already, as the state was at hand.
            After::Keys => {}
            After::Listen => {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(hwnd));
            }
            After::Frost => with(hwnd, frost),
            After::HoverOut => {
                let _ = KillTimer(Some(hwnd), T_IN);
                let notch = SHELL.with(|s| s.borrow().as_ref().is_some_and(|s| s.app.notched()));
                SetTimer(Some(hwnd), T_OUT, if notch { 180 } else { 280 }, None);
            }
            After::HoverStop => {
                let _ = KillTimer(Some(hwnd), T_IN);
                let _ = KillTimer(Some(hwnd), T_OUT);
            }
            After::ShowField => show_box(hwnd),
            After::HideField => hide_box(hwnd),
            After::TakeReply => take_reply(hwnd),
            After::Enable => package::enable(hwnd.0 as isize),
            After::Refresh => refresh(hwnd, "asked"),
            After::Restart => restart(hwnd),
            After::Snip(video) => {
                std::thread::spawn(move || reply::snip(video));
            }
            After::EmptyField => {
                let _ = SetWindowTextW(BOX.get().1, w!(""));
            }
            After::Copy(c) => {
                let hwnd = hwnd.0 as isize;
                std::thread::spawn(move || match c {
                    app::Clip::Text(s) => reply::copy(hwnd, &s),
                    app::Clip::Picture(b) => {
                        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                        reply::copy_picture(hwnd, &b)
                    }
                });
            }
            After::Ring => {
                let f = std::env::var("SystemRoot").unwrap_or_default() + "\\Media\\Alarm01.wav";
                let _ = PlaySoundW(&HSTRING::from(f), None, SND_FILENAME | SND_ASYNC);
            }
            After::Visit(p) => {
                ShellExecuteW(None, w!("open"), &HSTRING::from(p), None, None, SW_SHOWNORMAL);
            }
            After::HandOut(p) => {
                if let Err(e) = files::hand_out(hwnd, &p) {
                    log(&format!("dragging a file: {e}"));
                }
            }
            After::Settings => {
                ShellExecuteW(None, w!("open"), w!("ms-settings:privacy-notifications"), None, None, SW_SHOWNORMAL);
            }
        }
    }
}

/// Asks Windows for the chosen keys. Another program may have them already.
unsafe fn take_keys(hwnd: HWND, s: &mut Shell) {
    let on = s.app.catching.is_none();
    KEYED.set(on);
    for i in 0..app::KEYS.len() as i32 {
        let _ = UnregisterHotKey(Some(hwnd), i + 1);
    }
    for (i, k) in s.app.plan.keys.into_iter().enumerate().filter(|_| on) {
        let take = |k: app::Key| RegisterHotKey(Some(hwnd), i as i32 + 1, HOT_KEY_MODIFIERS(k.with) | MOD_NOREPEAT, k.key);
        let mut lost = k.is_some_and(|k| take(k).inspect_err(|e| log(&format!("{} belongs to another program: {e}", k.say()))).is_err());
        // Keys that nobody chose may be others, if that is said.
        if let (true, Some(k)) = (lost, k.filter(|k| s.app.plan.keys[i] == Some(*k) && app::Plan::new().keys[i] == Some(*k))) {
            if let Some(n) = [7, 6, 9].into_iter().map(|with| app::Key { with, key: k.key }).find(|n| !s.app.plan.keys.contains(&Some(*n)) && take(*n).is_ok()) {
                lost = false;
                s.app.other_keys(i, n);
            }
        }
        s.app.key_taken(i, lost);
    }
}
fn open_for(ms: u128) -> bool {
    SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().and_then(|s| s.since).is_some_and(|t| t.elapsed().as_millis() > ms)))
}

unsafe fn paint(hwnd: HWND, s: &mut Shell) {
    let t0 = Instant::now();
    let slept = s.g.asleep();
    discord::SHOWN.store(s.app.shows_people(), std::sync::atomic::Ordering::Relaxed);
    let v = s.app.view();
    let px = |v: f32| (v * s.scale).round() as i32;
    let (x, y) = (px(v.x), px(v.y));
    s.g.origin = (x, y);
    let r = s.g.size(px(v.x + v.w) - x, px(v.y + v.h) - y).and_then(|()| s.g.begin(s.scale)).and_then(|()| {
        s.app.draw(&mut s.g);
        s.g.end(hwnd, org())
    });
    if let Err(e) = r {
        log(&format!("drawing: {e}"));
    }
    let ms = t0.elapsed().as_secs_f32() * 1000.;
    if slept {
        // The next rest begins anew.
        s.rested = 0;
        if s.app.mode == Mode::Shut {
            SetTimer(Some(hwnd), T_IDLE, REST, None);
        }
        thread_local!(static WOKE: Cell<u8> = const { Cell::new(0) });
        if WOKE.get() < 3 {
            WOKE.set(WOKE.get() + 1);
            log(&format!("woke up and drew in {ms:.0} ms"));
        }
    } else {
        s.cost += (ms - s.cost) * 0.1;
    }
    #[cfg(feature = "demo")]
    demo::drawn(&s.g, ms);
    #[cfg(feature = "demo")]
    if std::path::Path::new("stills").exists() {
        let _ = std::fs::rename("stills", "stills done");
        for (name, mode, t, q) in [("open", Mode::Open, 240., 1.), ("reveal", Mode::Open, 240., 0.), ("hide", Mode::Shut, 160., 1.)] {
            for i in 0..=(t as i32 / 16) {
                let k = (i as f32 * 16. / t).min(1.);
                let (p, q) = if name == "hide" { (0., 1. - k) } else { (k, q) };
                s.app.pose(mode, p, q);
                let v = s.app.view();
                let px = |v: f32| (v * s.scale).round() as i32;
                s.g.origin = (px(v.x), px(v.y));
                let _ = s.g.size(px(v.x + v.w) - px(v.x), px(v.y + v.h) - px(v.y)).and_then(|()| s.g.begin(s.scale)).map(|()| s.app.draw(&mut s.g)).and_then(|()| s.g.end(hwnd, org()));
                demo::still(&s.g, &format!("{name} {:03}", i * 16));
            }
        }
    }
}

/// Where the whole room begins on the screen. The window is only a part of it.
static ORG: (AtomicI32, AtomicI32) = (AtomicI32::new(0), AtomicI32::new(0));
fn org() -> (i32, i32) {
    (ORG.0.load(SeqCst), ORG.1.load(SeqCst))
}
unsafe fn monitor() -> MONITORINFO {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if MON.get().is_invalid() || !GetMonitorInfoW(MON.get(), &mut mi).as_bool() {
        MON.set(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY));
        let _ = GetMonitorInfoW(MON.get(), &mut mi);
    }
    mi
}
/// In the middle of the top edge, or against the right edge, half way down.
unsafe fn place(hwnd: HWND) {
    // While something else is being done this comes again with the next change.
    let Some((notch, across, down)) = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| (s.app.notched(), s.app.plan.across, s.app.plan.down)))) else { return };
    if !notch {
        MON.set(HMONITOR::default());
    }
    let r = monitor().rcWork;
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), if notch { (r.left + r.right) / 2 } else { r.right - 20 }, r.top, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE);
    let full = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    // On a low screen everything gets a little smaller instead of cut off.
    let (rw, rh) = if notch { (NW, NH) } else { (W, H) };
    let scale = full.min((r.bottom - r.top) as f32 / rh).min((r.right - r.left) as f32 / rw);
    let (w, h) = ((rw * scale).round() as i32, (rh * scale).round() as i32);
    let (x, y) = if notch {
        // The room is wider than the notch, so it may stand out at both ends.
        let out = 40. * scale;
        ((r.left as f32 - out + across * ((r.right - r.left - w) as f32 + out * 2.)).round() as i32, r.top)
    } else {
        (r.right - w, r.top + ((r.bottom - r.top - h) as f32 * down).round() as i32)
    };
    ORG.0.store(x, SeqCst);
    ORG.1.store(y, SeqCst);
    SHELL.with(|s| {
        if let Some(s) = s.try_borrow_mut().ok().as_mut().and_then(|s| s.as_mut()) {
            s.scale = scale;
        }
    });
}

/// Whether the mouse goes through the window. Then only its movements tell that
/// it waits at the top edge; they come as messages, and nothing waits for them.
unsafe fn pass(hwnd: HWND, through: bool, on: bool) {
    let was = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let bit = WS_EX_TRANSPARENT.0 as isize;
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if through { was | bit } else { was & !bit });
    let d = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { hwnd } else { HWND::default() } };
    if let Err(e) = RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) {
        log(&format!("top edge: {e}"));
    }
    NEAR.set(false);
    if on {
        let _ = KillTimer(Some(hwnd), T_IN);
    }
}
/// The mouse is at the very top, in the middle.
unsafe fn at_top() -> bool {
    let k = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.scale))).unwrap_or(1.);
    let (mut p, (x, y)) = (POINT::default(), org());
    GetCursorPos(&mut p).is_ok() && (p.x as f32 - x as f32 - NW * k / 2.).abs() <= 36. * k && p.y >= y && ((p.y - y) as f32) < 4. * k
}
unsafe fn pressed() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|k| GetAsyncKeyState(i32::from(k.0)) < 0)
}
/// Files are being dragged: Windows then shows their picture beside the mouse.
unsafe fn files_dragged() -> bool {
    FindWindowW(w!("SysDragImage"), None).is_ok_and(|w| IsWindowVisible(w).as_bool())
}
unsafe extern "system" fn fronted(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostMessageW(Some(HOME.get()), WM_FRONT, WPARAM(0), LPARAM(0));
}
/// The same by what can be seen under the notch.
unsafe fn below(every: bool) -> Option<bool> {
    let (k, (x, y)) = (SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.scale))).unwrap_or(1.), org());
    let at = GetAncestor(WindowFromPoint(POINT { x: x + (NW * k / 2.) as i32, y: y + (100. * k) as i32 }), GA_ROOT);
    let (mut b, mut id) = ([0u16; 64], 0);
    GetWindowThreadProcessId(at, Some(&mut id));
    let n = GetClassNameW(at, &mut b).max(0) as usize;
    match String::from_utf16_lossy(&b[..n]).as_str() {
        "Progman" | "WorkerW" | "#32769" => Some(false),
        "" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame" | "TaskSwitcherWnd" | "#32768" => None,
        _ if id == GetCurrentProcessId() => None,
        _ => Some(every || IsZoomed(at).as_bool() || fills(at)),
    }
}
/// Whether another program is in front; none when that says nothing, as for
/// the taskbar, the start menu or this program itself.
unsafe fn over_app(every: bool, settled: bool) -> Option<bool> {
    let front = GetForegroundWindow();
    if front.is_invalid() && settled {
        // Nothing took the place of the last program.
        return Some(false);
    }
    let mut id = 0;
    GetWindowThreadProcessId(front, Some(&mut id));
    if front.is_invalid() {
        return None;
    }
    if id == GetCurrentProcessId() || !IsWindowVisible(front).as_bool() || system::is_unseen(front.0 as isize) || system::cloaked(front) {
        return below(every);
    }
    let mut b = [0u16; 64];
    let n = GetClassNameW(front, &mut b).max(0) as usize;
    let class = String::from_utf16_lossy(&b[..n]);
    if matches!(class.as_str(), "Progman" | "WorkerW" | "#32769") || IsIconic(front).as_bool() {
        return Some(false);
    }
    if matches!(class.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame" | "TaskSwitcherWnd" | "#32768") {
        // After a window was made small with its button, the taskbar stays in front.
        return below(every);
    }
    if MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) != MON.get() {
        // In front on another screen; here only what lies at the top counts.
        let (x, y) = org();
        let k = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.scale))).unwrap_or(1.);
        let at = GetAncestor(WindowFromPoint(POINT { x: x + (NW * k / 2.) as i32, y: y + 60 }), GA_ROOT);
        let n = GetClassNameW(at, &mut b).max(0) as usize;
        return Some(!matches!(String::from_utf16_lossy(&b[..n]).as_str(), "Progman" | "WorkerW" | "#32769" | ""));
    }
    Some(every || IsZoomed(front).as_bool() || fills(front))
}
/// A window over the whole screen, the taskbar too.
unsafe fn fills(w: HWND) -> bool {
    let (mut r, m) = (RECT::default(), monitor().rcMonitor);
    GetWindowRect(w, &mut r).is_ok() && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}
unsafe fn in_front(hwnd: HWND, settled: bool) {
    let Some((notch, shut, every)) = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| (s.app.notched(), s.app.mode == Mode::Shut, s.app.style.on[4])))) else { return };
    if !notch {
        return;
    }
    // It goes along to the screen that is worked on.
    let at = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONULL);
    if shut && !at.is_invalid() && at != MON.get() && over_app(true, false) == Some(true) {
        MON.set(at);
        place(hwnd);
        with(hwnd, |_| {});
    }
    if let Some(over) = over_app(every, settled) {
        if SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.no.over != over))) {
            with(hwnd, |s| s.app.in_front(over));
        }
    }
}

/// How large the picture is that the glass is made from.
pub const RAW: (i32, i32) = (192, 240);
/// Where that is on the screen: left, top, width and height.
pub unsafe fn behind_at(hwnd: HWND, k: f32) -> Option<(i32, i32, i32, i32)> {
    let _ = hwnd;
    let (p, (x, y)) = (|v: f32| (v * k) as i32, org());
    Some((x + p(W - GW), y + p((H - GH) / 2.), p(GW), p(GH)))
}
/// What the screen shows where the panel opens, without the line itself.
pub unsafe fn screen(hwnd: HWND, k: f32) -> Option<Pix> {
    let (x, y, w, h) = behind_at(hwnd, k)?;
    let w = w - (16. * k) as i32;
    let (tw, th) = RAW;
    let from = GetDC(None);
    let dc = CreateCompatibleDC(Some(from));
    let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: tw, biHeight: -th, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let mut out = None;
    if let Ok(b) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(dc, b.into());
        SetStretchBltMode(dc, HALFTONE);
        if StretchBlt(dc, 0, 0, tw, th, Some(from), x, y, w, h, SRCCOPY).as_bool() {
            let _ = GdiFlush();
            let mut px = std::slice::from_raw_parts(bits.cast::<u8>(), (tw * th * 4) as usize).to_vec();
            px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            out = Some(Pix { w: tw as u32, h: th as u32, px });
        }
        SelectObject(dc, old);
        let _ = DeleteObject(b.into());
    }
    let _ = DeleteDC(dc);
    ReleaseDC(None, from);
    out
}
/// Takes on the colours behind the closed panel. While it is open or a
/// message is out, it would only see itself.
unsafe fn blend(hwnd: HWND) {
    let k = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().filter(|s| s.app.slim()).map(|s| s.scale)));
    let beside = SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.beside())));
    // The faces beside the line would be seen in the glass.
    let Some(pic) = k.filter(|_| !beside).and_then(|k| screen(hwnd, k)) else { return };
    with(hwnd, |s| {
        s.raw = Some(pic);
        frost(s);
    });
}
/// Makes the glass from what was behind.
fn frost(s: &mut Shell) {
    if s.app.notched() {
        s.app.still = !movement();
        s.app.dark();
        s.g.light = false;
        PAPER.set((s.app.paper, false));
        for n in ["glass", "lens"] {
            s.g.forget(n);
        }
        s.raw = None;
        return;
    }
    let Some(raw) = &s.raw else { return };
    let mut pic = gfx::halve(raw);
    s.app.still = !movement();
    s.app.tone(&pic);
    s.g.light = s.app.light;
    let (style, light, clear) = (&s.app.style, s.app.light, see_through());
    if style.liquid() && clear {
        pic = raw.clone();
        let mut edge = raw.clone();
        gfx::frost(&mut edge, &style.brim(light), light);
        s.g.keep("lens", &edge);
    } else {
        s.g.forget("lens");
    }
    gfx::frost(&mut pic, &style.glass(light, !clear), light);
    // Boxes have one colour, because the real text box can only have one.
    let n = (pic.w * pic.h).max(1) as f32 * 255.;
    let mean = |i: usize| pic.px.iter().skip(i).step_by(4).map(|v| f32::from(*v)).sum::<f32>() / n;
    s.app.paper = C(mean(2), mean(1), mean(0), 1.).mix(C(1., 1., 1., 1.), if s.app.light { 0.5 } else { 0.11 });
    PAPER.set((s.app.paper, s.app.light));
    s.g.keep("glass", &pic);
    s.app.glass += 1;
}
/// Whether Windows is set to show movement.
fn movement() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}
/// Whether Windows is set to show see-through windows.
fn see_through() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&raw mut n));
    }
    v != 0
}

// ---- the reply box: a real Windows text box, so every keyboard and language works

fn paper() -> COLORREF {
    let b = |v: f32, s: u32| ((v.clamp(0., 1.) * 255.).round() as u32) << s;
    let c = PAPER.get().0;
    COLORREF(b(c.0, 0) | b(c.1, 8) | b(c.2, 16))
}
/// Where the text box belongs on the screen.
fn box_place() -> Option<(i32, i32, i32, i32, f32)> {
    let (q, k) = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| (s.app.field, s.scale))))?;
    let (x, y) = org();
    let p = |v: f32| (v * k).round() as i32;
    Some((x + p(q.x), y + p(q.y), p(q.w), p(q.h), k))
}
/// The box can be asked for before its page was ever drawn, as by the keys for
/// the search. So it follows the place that is drawn for it.
unsafe fn fit_box() {
    let (host, e) = BOX.get();
    if host.is_invalid() {
        return;
    }
    let Some((x, y, w, h, k)) = box_place() else { return };
    let mut r = RECT::default();
    if GetWindowRect(host, &mut r).is_err() || (r.left, r.top, r.right - r.left, r.bottom - r.top) == (x, y, w, h) {
        return;
    }
    let th = (20. * k).round() as i32;
    let _ = SetWindowPos(host, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
    let _ = SetWindowPos(e, None, 0, (h - th) / 2, w, th, SWP_NOACTIVATE | SWP_NOZORDER);
}
unsafe fn show_box(hwnd: HWND) {
    let Some((x, y, w, h, k)) = box_place() else { return };
    let p = |v: f32| (v * k).round() as i32;
    let inst: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(Into::into);
    let Ok(host) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("EdgeLightBox"), w!(""), WS_POPUP, x, y, w, h, Some(hwnd), None, inst, None) else { return };
    let th = p(20.);
    let Ok(e) = CreateWindowExW(Default::default(), w!("EDIT"), w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32), 0, (h - th) / 2, w, th, Some(host), None, inst, None) else {
        let _ = DestroyWindow(host);
        return;
    };
    let f = CreateFontW(-p(14.), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
    SendMessageW(e, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
    BOX.set((host, e));
    let search = SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.searching())));
    HUNTS.set(search);
    // What was written before and not sent is there again.
    let of = field_of();
    if search {
        // A search starts empty.
    } else if let Some(t) = DRAFTS.with(|d| d.borrow().iter().find(|d| d.0 == of).map(|d| d.1.clone())) {
        let _ = SetWindowTextW(e, &HSTRING::from(t.as_str()));
        SendMessageW(e, EM_SETSEL, Some(WPARAM(t.encode_utf16().count())), Some(LPARAM(-1)));
    }
    let _ = ShowWindow(host, SW_SHOW);
    let _ = SetForegroundWindow(host);
    let _ = SetFocus(Some(e));
}
fn field_of() -> i64 {
    SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.app.field_of))).unwrap_or(0)
}
unsafe fn hide_box(hwnd: HWND) {
    if BOX.get().0.is_invalid() {
        // Nothing was open, so its empty words must not take the place of a draft.
        return;
    }
    // The page can be another one by now, so what counts is what it was opened for.
    let (of, t, search) = (field_of(), box_text(), HUNTS.get());
    DRAFTS.with(|d| {
        let mut d = d.borrow_mut();
        d.retain(|d| d.0 != of);
        if !t.trim().is_empty() && !search {
            d.push((of, t));
        }
        // Only the last few; they are gone when the program ends.
        let n = d.len().saturating_sub(8);
        d.drain(..n);
    });
    let (host, e) = BOX.replace(Default::default());
    if !host.is_invalid() {
        let f = SendMessageW(e, WM_GETFONT, None, None);
        // First, so the focus never goes to another program in between.
        let _ = SetForegroundWindow(hwnd);
        let _ = DestroyWindow(host);
        let _ = DeleteObject(HGDIOBJ(f.0 as _));
    }
}
unsafe fn box_text() -> String {
    let e = BOX.get().1;
    if e.is_invalid() {
        return String::new();
    }
    let mut b = vec![0u16; GetWindowTextLengthW(e).max(0) as usize + 1];
    let n = GetWindowTextW(e, &mut b).max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}
unsafe fn take_reply(hwnd: HWND) {
    let t = box_text();
    let to_someone = SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.pop.is_some())));
    if to_someone && !t.trim().is_empty() && !reply::copy(hwnd.0 as isize, t.trim()) {
        MessageBoxW(Some(BOX.get().0), w!("The clipboard is busy. Your reply is still here. Try sending it again."), w!("EdgeLight"), MB_ICONINFORMATION);
        return;
    }
    if to_someone {
        // Taken, so it is no draft any more.
        let _ = SetWindowTextW(BOX.get().1, w!(""));
    }
    with(hwnd, |s| s.app.reply(&t));
}
extern "system" fn boxproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => {
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                SetDCBrushColor(HDC(wp.0 as _), paper());
                FillRect(HDC(wp.0 as _), &r, HBRUSH(GetStockObject(DC_BRUSH).0));
                return LRESULT(1);
            }
            WM_CTLCOLOREDIT => {
                let dc = HDC(wp.0 as _);
                SetTextColor(dc, COLORREF(if PAPER.get().1 { 0x0020_1c1e } else { 0x00f2_f0f5 }));
                SetBkColor(dc, paper());
                SetDCBrushColor(dc, paper());
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => {
                let t = box_text();
                with(HOME.get(), |s| {
                    if s.app.searching() {
                        s.app.find = t;
                        s.app.sought();
                    }
                });
            }
            WM_ACTIVATE if wp.0 & 0xffff == 0 => {
                if let Ok(main) = GetWindow(hwnd, GW_OWNER) {
                    SetTimer(Some(main), T_LEFT, 120, None);
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

// ---- the icon near the clock

unsafe fn tray(hwnd: HWND, what: NOTIFY_ICON_MESSAGE) {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP, uCallbackMessage: WM_TRAY, ..Default::default() };
    d.hIcon = GetModuleHandleW(None).and_then(|h| LoadIconW(Some(h.into()), PCWSTR(1 as _))).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default();
    for (i, c) in "EdgeLight".encode_utf16().enumerate() {
        d.szTip[i] = c;
    }
    let _ = Shell_NotifyIconW(what, &d);
}
unsafe fn tray_menu(hwnd: HWND) {
    let Ok(m) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(m, MF_STRING, 1, w!("Open"));
    let _ = AppendMenuW(m, MF_STRING, 3, w!("Refresh"));
    let _ = AppendMenuW(m, MF_STRING, 4, w!("Restart"));
    let _ = AppendMenuW(m, MF_STRING, 2, w!("Quit EdgeLight"));
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(hwnd);
    match TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None).0 {
        1 => open(hwnd),
        3 => refresh(hwnd, "asked"),
        4 => restart(hwnd),
        2 => {
            let _ = DestroyWindow(hwnd);
        }
        _ => {}
    }
    let _ = DestroyMenu(m);
}
unsafe fn open(hwnd: HWND) {
    blend(hwnd);
    let _ = SetForegroundWindow(hwnd);
    with(hwnd, |s| {
        let m = if s.app.mode == Mode::Open { Mode::Shut } else { Mode::Open };
        s.app.go(m, 60.);
    });
}

/// Every now and then: whether it can really be used the way it thinks.
unsafe fn look_after(hwnd: HWND) {
    let Some((ghost, shut, held, peek, k)) = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| (s.ghost, s.app.mode == Mode::Shut, s.app.holds(), s.app.peek_age(), s.scale)))) else { return };
    let through = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize != 0;
    if through != ghost.0 {
        told("clicks went through though they should not, or the other way");
        pass(hwnd, ghost.0, ghost.1);
    }
    // Twice, as the news of a quick click may still be on its way.
    thread_local!(static BEFORE: Cell<bool> = const { Cell::new(false) });
    let held = held && !pressed();
    if BEFORE.replace(held) && held {
        BEFORE.set(false);
        told("something was still held");
        let _ = ReleaseCapture();
        with(hwnd, |s| s.app.let_go());
    }
    if peek.is_some_and(|s| s > 25) {
        told("a pop-up stayed");
        with(hwnd, |s| s.app.go(Mode::Shut, 0.));
    }
    // Another program may have put an invisible window over it.
    if shut && !ghost.0 && IsWindowVisible(hwnd).as_bool() && SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.notched()))) {
        let (x, y) = org();
        let at = WindowFromPoint(POINT { x: x + (NW * k / 2.) as i32, y: y + (8. * k) as i32 });
        if at != hwnd {
            told(&format!("covered by {}", class_of(GetAncestor(at, GA_ROOT))));
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }
}
fn told(s: &str) {
    thread_local!(static N: Cell<u32> = const { Cell::new(0) });
    if N.get() < 60 {
        N.set(N.get() + 1);
        log(&format!("put right: {s}"));
    }
}
/// Everything that can go wrong with opening it is set back.
unsafe fn refresh(hwnd: HWND, why: &str) {
    let now = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| format!("{:?}, over {}, hidden {}, clicks through {}, held {}, moving {}", s.app.mode, s.app.no.over, s.app.hidden, s.ghost.0, s.app.holds(), s.moving)))).unwrap_or_default();
    log(&format!("refresh, {why}: {now}; in front is {}", class_of(GetForegroundWindow())));
    FULL.store(false, std::sync::atomic::Ordering::Relaxed);
    let _ = ReleaseCapture();
    for t in [T_IN, T_OUT, T_PEEK] {
        let _ = KillTimer(Some(hwnd), t);
    }
    place(hwnd);
    with(hwnd, |s| {
        s.app.refresh();
        s.moving = false;
        s.g.sleep();
        s.ghost = (!s.app.ghost(), false);
    });
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    in_front(hwnd, true);
    with(hwnd, |_| {});
}
/// Starts itself anew. The new one waits until this one is gone.
unsafe fn restart(hwnd: HWND) {
    log("restart");
    match std::env::current_exe().and_then(|p| std::process::Command::new(p).arg("--again").spawn()) {
        Ok(_) => {
            let _ = DestroyWindow(hwnd);
        }
        Err(e) => {
            log(&format!("restart: {e}"));
            refresh(hwnd, "no restart");
        }
    }
}

/// Out of the way of games, films and slide shows.
unsafe fn quiet_for_films(hwnd: HWND) {
    let busy = FULL.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(feature = "demo")]
    let busy = busy || std::path::Path::new("full").exists();
    let look = || SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| (s.app.hidden, s.app.strip_shown()))));
    let Some((was, _)) = look() else { return };
    if busy != was {
        with(hwnd, |s| s.app.screen_full(busy));
    }
    // Then only who talks and what is sung may stay.
    let strip = look().is_some_and(|l| l.1);
    let seen = !busy || strip;
    if seen != IsWindowVisible(hwnd).as_bool() {
        if seen {
            with(hwnd, |_| {});
        }
        let _ = ShowWindow(hwnd, if seen { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if strip {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| log("the strip is shown over a full screen"));
        }
    }
    if strip {
        // Games like to be on top too.
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
}
/// Nobody has looked at it for a while: what can be made again is let go, and
/// memory that is free inside the program goes back to Windows.
unsafe fn get_ready(hwnd: HWND) {
    // The mouse waits at the edge: this time is enough to get ready to draw.
    let woke = SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(|s| {
        let t0 = Instant::now();
        let slept = s.g.asleep() && s.g.wake().is_ok();
        if slept {
            s.rested = 1;
        }
        slept.then(|| t0.elapsed().as_millis())
    }))).flatten();
    if let Some(ms) = woke {
        SetTimer(Some(hwnd), T_IDLE, REST, None);
        thread_local!(static SAID: Cell<u8> = const { Cell::new(0) });
        if SAID.get() < 3 {
            SAID.set(SAID.get() + 1);
            log(&format!("got ready in {ms} ms"));
        }
    }
}
unsafe fn idle(hwnd: HWND) {
    // First what can be made again quickly, and some time later the whole engine.
    let stage = SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(|s| {
        s.rested = s.rested.saturating_add(1);
        if s.rested > 1 && s.app.ticking() == 0 {
            s.g.sleep();
            s.raw = None;
        } else {
            s.g.rest();
        }
        (s.rested, s.g.asleep())
    })));
    let Some((n, asleep)) = stage else { return };
    if asleep {
        let _ = KillTimer(Some(hwnd), T_IDLE);
    } else {
        SetTimer(Some(hwnd), T_IDLE, REST, None);
        if n > 1 {
            return;
        }
    }
    // Version 1 of it, without any flags.
    let o = [1u32, 0];
    let _ = HeapSetInformation(None, HeapOptimizeResources, Some((&raw const o).cast()), size_of_val(&o));
    thread_local!(static TOLD: Cell<u8> = const { Cell::new(0) });
    if asleep && TOLD.get() < 3 {
        TOLD.set(TOLD.get() + 1);
        log_memory("closed again");
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = |s: &Shell| ((f32::from(lp.0 as i16) + s.g.origin.0 as f32) / s.scale, (f32::from((lp.0 >> 16) as i16) + s.g.origin.1 as f32) / s.scale);
        match msg {
            WM_NEWS => {
                let m = *Box::from_raw(lp.0 as *mut worker::Msg);
                // The bars are drawn with the next picture of the music.
                if let worker::Msg::Bands(b) = m {
                    let wake = SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(|s| s.app.sound(b))));
                    if wake == Some(true) {
                        with(hwnd, |_| {});
                    }
                } else if let worker::Msg::Behind(p) = m {
                    with(hwnd, |s| {
                        // A box to type in keeps its colour.
                        if !s.app.typing && !s.app.slim() {
                            s.raw = Some(p);
                            frost(s);
                        }
                    });
                    behind::drawn();
                } else {
                    with(hwnd, |s| s.app.hear(m, &mut s.g));
                }
            }
            WM_MOUSEMOVE => {
                // No button is down any more, and nobody said so.
                if wp.0 & 1 == 0 && SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.holds()))) {
                    let _ = ReleaseCapture();
                    with(hwnd, |s| s.app.let_go());
                }
                let changed = SHELL.with(|s| {
                    let Ok(mut s) = s.try_borrow_mut() else { return false };
                    let Some(s) = s.as_mut() else { return false };
                    if !s.tracking {
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                        s.tracking = TrackMouseEvent(&mut t).is_ok();
                    }
                    let (x, y) = xy(s);
                    s.app.mouse_move(x, y)
                });
                if changed {
                    with(hwnd, |_| {});
                }
            }
            WM_MOUSELEAVE => with(hwnd, |s| {
                s.tracking = false;
                s.app.mouse_gone();
            }),
            WM_LBUTTONDOWN => {
                blend(hwnd);
                with(hwnd, |s| {
                    let (x, y) = xy(s);
                    s.app.mouse_down(x, y);
                });
            }
            WM_LBUTTONUP => with(hwnd, |s| {
                let (x, y) = xy(s);
                let before = format!("{:?}, pressed {:?}", s.app.mode, s.app.down);
                let closed = s.app.mode != Mode::Open;
                s.app.mouse_up(x, y);
                // So that it can be seen why, should it ever happen again.
                if closed && s.app.mode != Mode::Open && matches!(s.app.at(x, y), Some(app::Act::Grab | app::Act::Peek)) {
                    log(&format!("a click did not open it: {before}, at {x:.0} {y:.0}, over {:?}, hidden {}", s.app.at(x, y), s.app.hidden));
                }
            }),
            WM_CLIPBOARDUPDATE => {
                match system::copied(hwnd) {
                    Some(system::Copied::Text(t)) => with(hwnd, |s| s.app.clip(app::Clip::Text(t))),
                    Some(system::Copied::Picture(b)) => worker::picture(hwnd.0 as isize, b),
                    None => {}
                }
            }
            WM_CAPTURECHANGED if lp.0 != hwnd.0 as isize => with(hwnd, |s| s.app.let_go()),
            WM_MOUSEWHEEL => with(hwnd, |s| {
                s.app.wheel(f32::from((wp.0 >> 16) as i16) / 120.);
            }),
            WM_FRONT => {
                in_front(hwnd, false);
                // Some windows take a moment until they have their size.
                SetTimer(Some(hwnd), T_FRONT, 160, None);
            }
            WM_INPUT => {
                let near = at_top();
                // A click there is for the program below, so it opens nothing
                // until the mouse has been somewhere else.
                let (mut i, mut n) = (RAWINPUT::default(), size_of::<RAWINPUT>() as u32);
                GetRawInputData(HRAWINPUT(lp.0 as _), RID_INPUT, Some((&raw mut i).cast()), &mut n, size_of::<RAWINPUTHEADER>() as u32);
                if near && i.header.dwType == RIM_TYPEMOUSE.0 && i.data.mouse.Anonymous.Anonymous.usButtonFlags != 0 {
                    NEAR.set(true);
                    let _ = KillTimer(Some(hwnd), T_IN);
                } else if near != NEAR.get() {
                    NEAR.set(near);
                    if near && (!pressed() || files_dragged()) {
                        SetTimer(Some(hwnd), T_IN, 120, None);
                        get_ready(hwnd);
                    } else {
                        let _ = KillTimer(Some(hwnd), T_IN);
                    }
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            // Still down: some keyboards send it again and again.
            WM_HOTKEY if wp.0 == 4 => restart(hwnd),
            WM_HOTKEY if wp.0 == 3 && HELD.get().is_some() => {}
            WM_HOTKEY if wp.0 == 3 => {
                let (key, was) = SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|s| (s.app.plan.keys[2], s.app.is_muted())))).unwrap_or((None, false));
                if !was {
                    with(hwnd, |s| s.app.push_mute());
                }
                // Held down, it ends when it is let go. Who is muted already is
                // heard again after a short press only, never while holding.
                HELD.set(key.map(|k| (k.key, Instant::now(), !was)));
                SetTimer(Some(hwnd), T_KEY, 25, None);
            }
            WM_HOTKEY => {
                let busy = SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.hidden || s.app.draft)));
                if busy {
                    // Nothing opens over a game, and words being written stay.
                    return LRESULT(0);
                }
                blend(hwnd);
                let _ = SetForegroundWindow(hwnd);
                with(hwnd, |s| {
                    let a = &mut s.app;
                    let hunt = wp.0 == 2;
                    if a.mode == Mode::Open && (!hunt || a.tab == app::Tab::Search) {
                        a.go(Mode::Shut, 0.);
                        return;
                    }
                    if a.mode != Mode::Open {
                        if a.notched() && a.mode == Mode::Shut { a.reveal(false) } else { a.go(Mode::Open, 60.) }
                    }
                    if hunt { a.hunt_open() } else { a.key_ready() }
                });
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.catching.is_some()))) => {
                let k = VIRTUAL_KEY(wp.0 as u16);
                let down = |k: VIRTUAL_KEY| GetKeyState(i32::from(k.0)) < 0;
                let held = [(1, down(VK_MENU)), (2, down(VK_CONTROL)), (4, down(VK_SHIFT)), (8, down(VK_LWIN) || down(VK_RWIN))].into_iter().filter(|x| x.1).map(|x| x.0).sum();
                match k {
                    VK_MENU | VK_CONTROL | VK_SHIFT | VK_LWIN | VK_RWIN => {}
                    VK_ESCAPE => with(hwnd, |s| s.app.catching = None),
                    VK_BACK | VK_DELETE => with(hwnd, |s| s.app.caught(None)),
                    _ => with(hwnd, |s| s.app.caught(Some(app::Key { with: held, key: u32::from(k.0) }))),
                }
            }
            WM_KEYDOWN if matches!(VIRTUAL_KEY(wp.0 as u16), VK_TAB | VK_RETURN | VK_SPACE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => with(hwnd, |s| {
                let a = &mut s.app;
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_TAB => a.key_step(GetKeyState(i32::from(VK_SHIFT.0)) < 0),
                    VK_RETURN | VK_SPACE => a.key_press(),
                    k @ (VK_LEFT | VK_RIGHT) => {
                        if !a.key_slide(if k == VK_RIGHT { 1. } else { -1. }) {
                            a.key_step(k == VK_LEFT);
                        }
                    }
                    k => {
                        a.wheel(if k == VK_UP { 1. } else { -1. });
                    }
                }
            }),
            WM_KEYDOWN if VIRTUAL_KEY(wp.0 as u16) == VK_ESCAPE => with(hwnd, |s| {
                if s.app.pop.is_some() { s.app.unpop() } else { s.app.go(Mode::Shut, 0.) }
            }),
            // Focus wanders for a moment on every click; look again shortly.
            WM_ACTIVATE if wp.0 & 0xffff == 0 => {
                SetTimer(Some(hwnd), T_LEFT, 120, None);
            }
            WM_TICK => {
                TICK.store(false, SeqCst);
                if SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.moving))) {
                    with(hwnd, |s| {
                        let dt = s.last.elapsed().as_secs_f32();
                        s.last = Instant::now();
                        let (t, n, longest) = MOVE.get();
                        MOVE.set((t, n + 1, longest.max((dt * 1000.) as u32)));
                        s.app.step(dt);
                    });
                }
            }
            WM_AGAIN => {
                refresh(hwnd, "started once more");
                let _ = SetForegroundWindow(hwnd);
                with(hwnd, |s| if s.app.mode != Mode::Open {
                    s.app.go(Mode::Open, 60.);
                    s.app.key_ready();
                });
            }
            WM_TIMER => match wp.0 {
                // While something moves, that is drawn anyway.
                T_CLOCK => if !SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.moving))) { with(hwnd, |_| {}) },
                T_PEEK => {
                    let _ = KillTimer(Some(hwnd), T_PEEK);
                    with(hwnd, |s| s.app.peek_over());
                }
                T_LEFT => {
                    let _ = KillTimer(Some(hwnd), T_LEFT);
                    let front = GetForegroundWindow();
                    // The simulator's window manager takes the focus by itself.
                    if !cfg!(feature = "demo") && !front.is_invalid() && front != hwnd && front != BOX.get().0 && open_for(700) {
                        with(hwnd, |s| {
                            if s.app.mode == Mode::Open && !(s.app.notched() && s.app.over.is_some()) {
                                s.app.go(Mode::Shut, 0.);
                            }
                        });
                    }
                }
                T_OUTSIDE => {
                    // Windows does not always say that the mouse has left.
                    let mut p = POINT::default();
                    let at = GetCursorPos(&mut p).is_ok();
                    let typing = BOX.get().0;
                    let on_box = !typing.is_invalid() && WindowFromPoint(p) == typing;
                    if at && !on_box && !pressed() && SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.app.notched() && !s.app.busy_hand() && !s.app.no.leaving && s.app.no.key.is_none()))) {
                        with(hwnd, |s| {
                            let (x, y) = org();
                            let (x, y) = ((p.x - x) as f32 / s.scale, (p.y - y) as f32 / s.scale);
                            s.app.mouse_move(x, y);
                        });
                    }
                    // Pressed now, or since the last look.
                    if GetAsyncKeyState(i32::from(VK_LBUTTON.0)) != 0 && open_for(200) {
                        let mut p = POINT::default();
                        let _ = GetCursorPos(&mut p);
                        let at = WindowFromPoint(p);
                        let (host, edit) = BOX.get();
                        if at != hwnd && at != host && at != edit {
                            with(hwnd, |s| {
                                // While typing, menus and word pickers are clicked too; losing the focus closes it then.
                                if !s.app.typing {
                                    s.app.go(Mode::Shut, 0.);
                                }
                            });
                        }
                    }
                }
                T_FRONT => {
                    let _ = KillTimer(Some(hwnd), T_FRONT);
                    in_front(hwnd, true);
                    quiet_for_films(hwnd);
                }
                T_IDLE => {
                    idle(hwnd);
                }
                T_KEY => {
                    let Some((key, t, muted)) = HELD.get() else { return LRESULT(0) };
                    if GetAsyncKeyState(key as i32) >= 0 {
                        let _ = KillTimer(Some(hwnd), T_KEY);
                        HELD.set(None);
                        if (t.elapsed().as_millis() > 450) == muted {
                            with(hwnd, |s| s.app.push_mute());
                        }
                    }
                }
                T_IN => {
                    let _ = KillTimer(Some(hwnd), T_IN);
                    if SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().is_some_and(|s| s.ghost.0))) {
                        let files = files_dragged();
                        if at_top() && (files || !pressed()) {
                            with(hwnd, |s| s.app.reveal(files));
                        }
                        return LRESULT(0);
                    }
                    with(hwnd, |s| s.app.hover_in());
                }
                T_OUT => {
                    let _ = KillTimer(Some(hwnd), T_OUT);
                    with(hwnd, |s| s.app.hover_out());
                }
                _ => {
                    // Another program came to the front: once now, once when it has drawn itself.
                    let (was, more) = FRONT.get();
                    let front = GetForegroundWindow().0 as isize;
                    if front != was || more > 0 {
                        FRONT.set((front, if front != was { 1 } else { more - 1 }));
                        blend(hwnd);
                    }
                    let rings = SHELL.with(|s| {
                        let Ok(mut s) = s.try_borrow_mut() else { return false };
                        let Some(s) = s.as_mut() else { return false };
                        s.app.draft = !s.app.searching() && !box_text().trim().is_empty();
                        s.app.due()
                    });
                    if rings {
                        with(hwnd, |_| {});
                    }
                    in_front(hwnd, true);
                    quiet_for_films(hwnd);
                    look_after(hwnd);
                    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
                    if GetLastInputInfo(&mut i).as_bool() {
                        let idle = GetTickCount().wrapping_sub(i.dwTime);
                        #[cfg(feature = "demo")]
                        let idle = std::fs::read_to_string("idle").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(idle);
                        if SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(|s| s.app.presence(u64::from(idle))))) == Some(true) {
                            with(hwnd, |_| {});
                        }
                    }
                }
            },
            WM_TRAY => match lp.0 as u32 & 0xffff {
                WM_RBUTTONUP => tray_menu(hwnd),
                WM_LBUTTONUP => open(hwnd),
                _ => {}
            },
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                place(hwnd);
                FRONT.set((0, 0));
                with(hwnd, |_| {});
            }
            WM_SETTINGCHANGE if wp.0 as u32 == SPI_SETWORKAREA.0 => {
                place(hwnd);
                with(hwnd, |_| {});
            }
            WM_DESTROY => {
                log_memory("closing");
                PostQuitMessage(0);
            }
            m if m == TASKBAR.get() => tray(hwnd, NIM_ADD),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
