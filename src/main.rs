//! Edge light: a line on the right edge of the screen that pulls open.
//! This file owns the window; `app` decides what is in it.
#![windows_subsystem = "windows"]

mod app;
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
mod scenes;
mod system;
mod worker;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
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
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use app::{After, App, Mode, GH, GW, H, W};
use gfx::{Gfx, Pix, C, R};

const WM_NEWS: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const T_MOVE: usize = 1;
const T_WATCH: usize = 2;
const T_PEEK: usize = 3;
const T_IN: usize = 4;
const T_OUT: usize = 5;
const T_CLOCK: usize = 6;
const T_LEFT: usize = 7;
const T_OUTSIDE: usize = 8;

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
}
thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    /// The small window with the text box, and the box.
    static BOX: Cell<(HWND, HWND)> = const { Cell::new((HWND(std::ptr::null_mut()), HWND(std::ptr::null_mut()))) };
    /// The colour of the box to type in, and whether the panel is light.
    static PAPER: Cell<(C, bool)> = const { Cell::new((C(0.13, 0.19, 0.28, 1.), false)) };
    /// The panel, for files that are dropped on it.
    static HOME: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    /// The program in front when the colours were last taken, and how often to look again.
    static FRONT: Cell<(isize, u8)> = const { Cell::new((0, 0)) };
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
        let _ = std::fs::remove_file(&p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{s}");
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
    log(&format!("{when}: laptop memory {load}% used, {free} MB free; Edge light holds {own} MB"));
}

fn main() {
    if let Err(e) = run() {
        log(&format!("stopped: {e}"));
        unsafe { MessageBoxW(None, &HSTRING::from(format!("EdgeLight could not start.\n\n{e}")), w!("EdgeLight"), MB_ICONERROR) };
    }
}

fn run() -> Result<()> {
    unsafe {
        log("---- start 1.7");
        if package::hand_over() {
            return Ok(());
        }
        let _one = CreateMutexW(None, true, w!("EdgeLight.OnlyOne"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            log("already running");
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
        let shell = Shell { app: App::new(tx, package::ours()), g: Gfx::new()?, scale: 1., last: Instant::now(), moving: false, tracking: false, raw: None, cost: 0., since: None };
        SHELL.with(|s| *s.borrow_mut() = Some(shell));
        place(hwnd);
        blend(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        with(hwnd, |s| s.app.say("EdgeLight is ready", "Drag the edge to open the panel.", 7000));
        tray(hwnd, NIM_ADD);
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        SetTimer(Some(hwnd), T_WATCH, 1500, None);
        let _ = AddClipboardFormatListener(hwnd);
        HOME.set(hwnd);
        let target: IDropTarget = files::Target(|o| with(HOME.get(), |s| s.app.files_over(o))).into();
        if let Err(e) = RegisterDragDrop(hwnd, &target) {
            log(&format!("files cannot be dropped: {e}"));
        }
        log("the line is on the screen");
        log_memory("running");

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_KEYDOWN && m.hwnd == BOX.get().1 && !m.hwnd.is_invalid() {
                match VIRTUAL_KEY(m.wParam.0 as u16) {
                    VK_RETURN => {
                        take_reply(hwnd);
                        continue;
                    }
                    VK_ESCAPE => {
                        with(hwnd, |s| s.app.unpop());
                        continue;
                    }
                    _ => {}
                }
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        tray(hwnd, NIM_DELETE);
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
        paint(hwnd, s);
        if s.app.moving() != s.moving {
            s.moving = !s.moving;
            if s.moving {
                s.last = Instant::now();
                SetTimer(Some(hwnd), T_MOVE, 15, None);
            } else {
                let _ = KillTimer(Some(hwnd), T_MOVE);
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
                SetTimer(Some(hwnd), T_IN, 170, None);
            }
            After::NearIn => {
                let _ = KillTimer(Some(hwnd), T_OUT);
                SetTimer(Some(hwnd), T_IN, 260, None);
            }
            After::Frost => with(hwnd, frost),
            After::HoverOut => {
                let _ = KillTimer(Some(hwnd), T_IN);
                SetTimer(Some(hwnd), T_OUT, 280, None);
            }
            After::HoverStop => {
                let _ = KillTimer(Some(hwnd), T_IN);
                let _ = KillTimer(Some(hwnd), T_OUT);
            }
            After::ShowField => show_box(hwnd),
            After::HideField => hide_box(hwnd),
            After::TakeReply => take_reply(hwnd),
            After::Enable => package::enable(hwnd.0 as isize),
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

fn open_for(ms: u128) -> bool {
    SHELL.with(|s| s.try_borrow().is_ok_and(|s| s.as_ref().and_then(|s| s.since).is_some_and(|t| t.elapsed().as_millis() > ms)))
}

unsafe fn paint(hwnd: HWND, s: &mut Shell) {
    let t0 = Instant::now();
    let (w, h) = ((W * s.scale).round() as i32, (H * s.scale).round() as i32);
    let r = s.g.size(w, h).and_then(|()| s.g.begin(s.scale)).and_then(|()| {
        s.app.draw(&mut s.g);
        s.g.end(hwnd)
    });
    if let Err(e) = r {
        log(&format!("drawing: {e}"));
    }
    let ms = t0.elapsed().as_secs_f32() * 1000.;
    s.cost += (ms - s.cost) * 0.1;
    #[cfg(feature = "demo")]
    demo::drawn(&s.g, ms);
}

unsafe fn monitor() -> MONITORINFO {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    mi
}
/// Against the right edge, half way down.
unsafe fn place(hwnd: HWND) {
    let r = monitor().rcWork;
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.right - 20, r.top, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE);
    let full = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    // On a low screen everything gets a little smaller instead of cut off.
    let scale = full.min((r.bottom - r.top) as f32 / H).min((r.right - r.left) as f32 / W);
    let (w, h) = ((W * scale).round() as i32, (H * scale).round() as i32);
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.right - w, r.top + (r.bottom - r.top - h) / 2, w, h, SWP_NOACTIVATE);
    SHELL.with(|s| {
        // Windows may call this while it answers something else.
        if let Some(s) = s.try_borrow_mut().ok().as_mut().and_then(|s| s.as_mut()) {
            s.scale = scale;
        }
    });
}

/// What the screen shows where the panel opens, without the line itself.
unsafe fn screen(hwnd: HWND, k: f32) -> Option<Pix> {
    let mut r = RECT::default();
    GetWindowRect(hwnd, &mut r).ok()?;
    let p = |v: f32| (v * k) as i32;
    let (x, y, w, h) = (r.right - p(GW), (r.top + r.bottom) / 2 - p(GH / 2.), p(GW - 16.), p(GH));
    let (tw, th) = (96, 120);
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
    let Some(pic) = k.and_then(|k| screen(hwnd, k)) else { return };
    with(hwnd, |s| {
        s.raw = Some(pic);
        frost(s);
    });
}
/// Makes the glass from what was behind.
fn frost(s: &mut Shell) {
    let Some(mut pic) = s.raw.clone() else { return };
    s.app.still = !movement();
    s.app.tone(&pic);
    s.g.light = s.app.light;
    gfx::frost(&mut pic, &s.app.style.glass(s.app.light, !see_through()), s.app.light);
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
unsafe fn show_box(hwnd: HWND) {
    let (q, k) = SHELL.with(|s| s.borrow().as_ref().map_or((R::default(), 1.), |s| (s.app.field, s.scale)));
    let mut r = RECT::default();
    let _ = GetWindowRect(hwnd, &mut r);
    let p = |v: f32| (v * k).round() as i32;
    let inst: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(Into::into);
    let Ok(host) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("EdgeLightBox"), w!(""), WS_POPUP, r.left + p(q.x), r.top + p(q.y), p(q.w), p(q.h), Some(hwnd), None, inst, None) else { return };
    let th = p(20.);
    let Ok(e) = CreateWindowExW(Default::default(), w!("EDIT"), w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32), 0, (p(q.h) - th) / 2, p(q.w), th, Some(host), None, inst, None) else {
        let _ = DestroyWindow(host);
        return;
    };
    let f = CreateFontW(-p(14.), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
    SendMessageW(e, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
    BOX.set((host, e));
    let _ = ShowWindow(host, SW_SHOW);
    let _ = SetForegroundWindow(host);
    let _ = SetFocus(Some(e));
}
unsafe fn hide_box(hwnd: HWND) {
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
    let _ = AppendMenuW(m, MF_STRING, 2, w!("Quit EdgeLight"));
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(hwnd);
    match TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None).0 {
        1 => open(hwnd),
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

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = |s: &Shell| (f32::from(lp.0 as i16) / s.scale, f32::from((lp.0 >> 16) as i16) / s.scale);
        match msg {
            WM_NEWS => {
                let m = *Box::from_raw(lp.0 as *mut worker::Msg);
                // The bars are drawn with the next picture of the music.
                if let worker::Msg::Bands(b) = m {
                    let wake = SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(|s| s.app.sound(b))));
                    if wake == Some(true) {
                        with(hwnd, |_| {});
                    }
                } else {
                    with(hwnd, |s| s.app.hear(m, &mut s.g));
                }
            }
            WM_MOUSEMOVE => {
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
                s.app.mouse_up(x, y);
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
            WM_KEYDOWN if VIRTUAL_KEY(wp.0 as u16) == VK_ESCAPE => with(hwnd, |s| {
                if s.app.pop.is_some() { s.app.unpop() } else { s.app.go(Mode::Shut, 0.) }
            }),
            // Focus wanders for a moment on every click; look again shortly.
            WM_ACTIVATE if wp.0 & 0xffff == 0 => {
                SetTimer(Some(hwnd), T_LEFT, 120, None);
            }
            WM_TIMER => match wp.0 {
                T_MOVE => with(hwnd, |s| {
                    let dt = s.last.elapsed().as_secs_f32();
                    s.last = Instant::now();
                    s.app.step(dt);
                }),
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
                            if s.app.mode == Mode::Open {
                                s.app.go(Mode::Shut, 0.);
                            }
                        });
                    }
                }
                T_OUTSIDE => {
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
                T_IN => {
                    let _ = KillTimer(Some(hwnd), T_IN);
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
                    // Out of the way of games, films and slide shows.
                    let busy = SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE);
                    if busy == IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, if busy { SW_HIDE } else { SW_SHOWNOACTIVATE });
                        with(hwnd, |s| {
                            s.app.hidden = busy;
                            if s.app.mode == Mode::Shut {
                                s.app.go(Mode::Shut, 0.);
                            }
                        });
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
