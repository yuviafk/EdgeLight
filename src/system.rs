//! The switches of the laptop, its running programs, the clipboard and the
//! icons of other apps.
use std::collections::{HashMap, HashSet};

use windows::core::{w, Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Devices::Radios::*;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::Pix;
use crate::{log, package, reply};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ctl {
    Wifi,
    Bluetooth,
    Mute,
    Mic,
    Awake,
    Start,
    Night,
    Desktop,
    Files,
    Settings,
    Lock,
    Sleep,
}
/// How many of them, from the first, are on or off.
pub const SWITCHES: usize = 6;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct States {
    /// None where this laptop has no such thing.
    pub on: [Option<bool>; SWITCHES],
    pub bright: Option<f32>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub name: String,
    pub mb: u64,
    /// Its windows, to ask them to close.
    pub windows: Vec<isize>,
    /// What the first of them says at its top.
    pub title: String,
    /// Its file, for the icon.
    pub exe: String,
}

unsafe fn volume(mic: bool) -> Result<IAudioEndpointVolume> {
    let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    e.GetDefaultAudioEndpoint(if mic { eCapture } else { eRender }, eMultimedia)?.Activate(CLSCTX_ALL, None)
}
fn radio(k: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().and_then(|o| o.join()).ok()?.into_iter().find(|r| r.Kind().is_ok_and(|x| x == k))
}
fn radio_on(k: RadioKind) -> Option<bool> {
    radio(k)?.State().ok().map(|s| s == RadioState::On)
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
fn task() -> Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from("EdgeLightStart"))?.join()
}
fn starts() -> Option<bool> {
    if package::ours() {
        return Some(task().ok()?.State().ok()? == StartupTaskState::Enabled);
    }
    Some(unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("EdgeLight"), RRF_RT_REG_SZ, None, None, None) } == ERROR_SUCCESS)
}
fn set_start(on: bool) -> Result<()> {
    if package::ours() {
        let t = task()?;
        if !on {
            return t.Disable();
        }
        if t.RequestEnableAsync()?.join()? != StartupTaskState::Enabled {
            // Turned off in Task Manager once: only the person can undo that.
            settings("startupapps");
        }
        return Ok(());
    }
    unsafe {
        if !on {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("EdgeLight")).ok();
        }
        let exe = std::env::current_exe().map(|p| format!("\"{}\"\0", p.display())).unwrap_or_default();
        let v: Vec<u16> = exe.encode_utf16().collect();
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("EdgeLight"), REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32).ok()
    }
}

pub fn mic_muted() -> bool {
    unsafe { volume(true).and_then(|v| v.GetMute()) }.is_ok_and(|m| m.as_bool())
}
pub fn mute_mic(on: bool) {
    if let Err(e) = unsafe { volume(true).and_then(|v| v.SetMute(on, std::ptr::null())) } {
        log(&format!("microphone: {e}"));
    }
}

pub fn states(awake: bool) -> States {
    let mute = |mic| unsafe { volume(mic).and_then(|v| v.GetMute()).ok().map(|b| b.as_bool()) };
    States { on: [radio_on(RadioKind::WiFi), radio_on(RadioKind::Bluetooth), mute(false), mute(true), Some(awake), starts()], bright: brightness() }
}

fn settings(page: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(format!("ms-settings:{page}")), None, None, SW_SHOWNORMAL) };
}
/// Presses a switch. `on` is what it was before.
pub fn press(c: Ctl, on: bool, awake: &mut bool) {
    let r = match c {
        Ctl::Wifi => flip(RadioKind::WiFi, !on, "network-wifi"),
        Ctl::Bluetooth => flip(RadioKind::Bluetooth, !on, "bluetooth"),
        Ctl::Mute | Ctl::Mic => unsafe { volume(c == Ctl::Mic).and_then(|v| v.SetMute(!on, std::ptr::null())) },
        Ctl::Awake => {
            *awake = !on;
            unsafe { SetThreadExecutionState(if *awake { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }) };
            Ok(())
        }
        Ctl::Start => set_start(!on),
        Ctl::Night => return settings("nightlight"),
        Ctl::Settings => return settings(""),
        Ctl::Desktop => return reply::show_desktop(),
        Ctl::Files => {
            unsafe { ShellExecuteW(None, w!("open"), w!("explorer.exe"), None, None, SW_SHOWNORMAL) };
            Ok(())
        }
        Ctl::Lock => unsafe { LockWorkStation() },
        Ctl::Sleep => {
            unsafe { SetSuspendState(false, false, false) };
            Ok(())
        }
    };
    if let Err(e) = r {
        log(&format!("{c:?}: {e}"));
    }
}
fn flip(k: RadioKind, on: bool, page: &str) -> Result<()> {
    let set = || -> Result<bool> {
        let ok = Radio::RequestAccessAsync()?.join()? == RadioAccessStatus::Allowed;
        Ok(match radio(k) {
            Some(r) if ok => r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()? == RadioAccessStatus::Allowed,
            _ => false,
        })
    };
    let done = set().unwrap_or_else(|e| {
        log(&format!("radio: {e}"));
        radio_on(k) == Some(on)
    });
    if !done {
        // Windows wants it done by hand.
        settings(page);
    }
    Ok(())
}

/// The built-in screen; others do not answer here.
fn lcd(code: u32, input: Option<[u8; 3]>, out: &mut [u8]) -> Option<u32> {
    unsafe {
        let h = CreateFileW(w!("\\\\.\\LCD"), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let mut n = 0;
        let r = DeviceIoControl(h, code, input.as_ref().map(|i| i.as_ptr().cast()), input.map_or(0, |_| 3), (!out.is_empty()).then(|| out.as_mut_ptr().cast()), out.len() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        r.ok().map(|()| n)
    }
}
fn brightness() -> Option<f32> {
    let mut b = [0u8; 3];
    lcd(0x0023_0498, None, &mut b).filter(|n| *n >= 3)?;
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p).ok()? };
    Some(f32::from(if p.ACLineStatus == 0 { b[2] } else { b[1] }).min(100.) / 100.)
}
pub fn set_brightness(k: f32) {
    let v = (k * 100.).round().clamp(1., 100.) as u8;
    // For mains and battery alike.
    lcd(0x0023_049C, Some([3, v, v]), &mut []);
}

// ---- programs

/// The programs that use the most memory, all parts of one counted together.
/// The numbers are those of Task Manager: memory in use by it alone, not what
/// it has set aside.
/// An app that plays sound, or could.
#[derive(Clone, Debug, PartialEq)]
pub struct Chan {
    pub name: String,
    /// Its file, for the icon; none for the sounds of Windows.
    pub exe: String,
    pub vol: f32,
}
/// The streams of all apps on the speaker in use, with their names.
fn streams() -> Result<Vec<(String, String, bool, ISimpleAudioVolume)>> {
    let mut v = vec![];
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let m: IAudioSessionManager2 = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let all = m.GetSessionEnumerator()?;
        for i in 0..all.GetCount()? {
            let Ok(s) = all.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            let state = s.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired {
                continue;
            }
            let (name, file) = if s.IsSystemSoundsSession() == S_OK {
                ("Windows".to_string(), String::new())
            } else {
                let Some(p) = s.GetProcessId().ok().and_then(exe) else { continue };
                (called(&p.file_name().unwrap_or_default().to_string_lossy()), p.to_string_lossy().into_owned())
            };
            v.push((name, file, state == AudioSessionStateActive, s.cast()?));
        }
    }
    Ok(v)
}
/// One line for each app, those that can be heard now first.
pub fn mixer() -> Result<Vec<Chan>> {
    let mut v: Vec<(bool, Chan)> = vec![];
    for (name, exe, on, s) in streams()? {
        let vol = unsafe { s.GetMasterVolume() }.unwrap_or(1.);
        match v.iter_mut().find(|c| c.1.name == name) {
            Some(c) => if on && !c.0 { (c.0, c.1.vol) = (true, vol) },
            None => v.push((on, Chan { name, exe, vol })),
        }
    }
    v.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    Ok(v.into_iter().map(|c| c.1).collect())
}
pub fn set_level(name: &str, k: f32) -> Result<()> {
    for (n, _, _, s) in streams()? {
        if n == name {
            unsafe { s.SetMasterVolume(k.clamp(0., 1.), std::ptr::null())? };
        }
    }
    Ok(())
}
pub fn programs() -> Vec<Proc> {
    let all = running();
    let find = |id: u32| all.iter().find(|p| p.0 == id);
    let mut by: HashMap<String, (u64, HashSet<u32>)> = HashMap::new();
    for p in &all {
        // A web part belongs to the app that opened it.
        let mut owner = p;
        for _ in 0..4 {
            if !owner.2.eq_ignore_ascii_case("msedgewebview2.exe") {
                break;
            }
            let Some(up) = find(owner.1) else { break };
            owner = up;
        }
        let x = by.entry(called(&owner.2)).or_default();
        x.0 += p.3;
        x.1.insert(p.0);
    }
    let win = windows_open();
    let mut v: Vec<Proc> = by.into_iter().filter(|(n, _)| !n.is_empty()).map(|(name, (bytes, ids))| {
        let windows = if name == DESKTOP { vec![] } else { win.iter().filter(|w| ids.contains(&w.1)).map(|w| w.0).collect() };
        let first = win.iter().find(|w| windows.first() == Some(&w.0));
        let exe = first.and_then(|w| exe(w.1)).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        Proc { name, mb: bytes >> 20, title: first.map(|w| w.2.clone()).unwrap_or_default(), windows, exe }
    }).collect();
    v.sort_by(|a, b| b.mb.cmp(&a.mb).then_with(|| a.name.cmp(&b.name)));
    v.truncate(20);
    v
}
/// Id, parent, file name and private memory in use of every process.
fn running() -> Vec<(u32, u32, String, u64)> {
    let mut b = vec![0u64; 64 << 10];
    let mut n = 0;
    while unsafe { NtQuerySystemInformation(SystemProcessInformation, b.as_mut_ptr().cast(), (b.len() * 8) as u32, &mut n) } == STATUS_INFO_LENGTH_MISMATCH && b.len() < 8 << 20 {
        b.resize(b.len() * 2, 0);
    }
    let (mut v, mut at) = (Vec::new(), 0usize);
    let start = b.as_ptr().cast::<u8>();
    // SYSTEM_PROCESS_INFORMATION: the place of each number in it, on 64 bit.
    while at + 0x100 <= b.len() * 8 {
        unsafe {
            let p = start.add(at);
            let num = |o: usize| p.add(o).cast::<u64>().read_unaligned();
            let (len, name) = (p.add(0x38).cast::<u16>().read_unaligned() as usize / 2, num(0x40) as *const u16);
            let name = if name.is_null() { String::new() } else { String::from_utf16_lossy(&(0..len).map(|i| name.add(i).read_unaligned()).collect::<Vec<_>>()) };
            v.push((num(0x50) as u32, num(0x58) as u32, name, num(0x08)));
            match p.cast::<u32>().read_unaligned() {
                0 => break,
                next => at += next as usize,
            }
        }
    }
    v
}
const DESKTOP: &str = "Windows desktop";
fn called(exe: &str) -> String {
    let low = exe.to_lowercase();
    let s = low.strip_suffix(".exe").unwrap_or(&low);
    match s {
        "msedge" => "Edge",
        "msedgewebview2" => "Web parts of apps",
        "code" => "VS Code",
        "explorer" => DESKTOP,
        "winword" => "Word",
        "powerpnt" => "PowerPoint",
        "msmpeng" => "Windows Security",
        "dwm" => "Screen drawing",
        "svchost" => "Windows services",
        "memory compression" => "Memory compression",
        "taskmgr" => "Task Manager",
        "searchhost" | "searchindexer" => "Windows Search",
        "edgelight" => "Edge light",
        _ => {
            let mut c = exe[..s.len().min(exe.len())].chars();
            return c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        }
    }.into()
}
/// The file of a running program.
pub fn exe(id: u32) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let (mut b, mut n) = ([0u16; 600], 600);
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok().map(|()| std::ffi::OsString::from_wide(&b[..n as usize]).into())
    }
}
/// Goes up when a window may come to the front after all.
static HOLDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn let_go() -> u32 {
    HOLDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}
/// Where a window is among the others. Pressing a button in Discord makes it come
/// to the front by itself; this puts it back.
#[derive(Clone)]
pub struct Place {
    window: isize,
    front: isize,
    /// What lay over it, the nearest first.
    above: Vec<isize>,
    after: isize,
    small: bool,
}
impl Place {
    pub fn of(window: isize) -> Self {
        let w = HWND(window as _);
        unsafe { Self { window, front: GetForegroundWindow().0 as isize, above: Self::over(w), after: GetWindow(w, GW_HWNDPREV).map_or(0, |h| h.0 as isize), small: IsIconic(w).as_bool() } }
    }
    /// The windows that can be seen and lie over it.
    unsafe fn over(mut w: HWND) -> Vec<isize> {
        let mut v = vec![];
        // Windows may change places meanwhile, so this has an end.
        for _ in 0..2000 {
            let Ok(h) = GetWindow(w, GW_HWNDPREV) else { break };
            if IsWindowVisible(h).as_bool() {
                v.push(h.0 as isize);
            }
            w = h;
        }
        v
    }
    /// True when it had moved.
    pub fn back(&self) -> bool {
        let (w, front) = (HWND(self.window as _), HWND(self.front as _));
        unsafe {
            let (small, came) = (self.small && !IsIconic(w).as_bool(), self.front != self.window && GetForegroundWindow() == w);
            let now = if self.small { vec![] } else { Self::over(w) };
            let rose = !self.small && self.above.iter().any(|h| !now.contains(h) && IsWindowVisible(HWND(*h as _)).as_bool());
            if !small && !came && !rose {
                return false;
            }
            if came && self.front != 0 {
                let _ = LockSetForegroundWindow(LSFW_UNLOCK);
                let _ = SetForegroundWindow(front);
            }
            if small {
                let _ = ShowWindowAsync(w, SW_SHOWMINNOACTIVE);
            } else if self.after != 0 {
                let _ = SetWindowPos(w, Some(HWND(self.after as _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
            true
        }
    }
    /// Keeps it there for a moment, as Discord is slow to answer.
    // shortcut: a click on Discord in this moment is undone too; watch the mouse if that is ever noticed.
    pub fn hold(self, ms: u128) {
        // Where Windows allows it, nothing comes to the front at all. That also
        // keeps games that fill the screen from being put away.
        let mine = let_go();
        let locked = unsafe { LockSetForegroundWindow(LSFW_LOCK) }.is_ok();
        std::thread::spawn(move || {
            let from = std::time::Instant::now();
            let mut n = 0;
            while from.elapsed().as_millis() < ms && HOLDS.load(std::sync::atomic::Ordering::SeqCst) == mine {
                if self.back() {
                    n += 1;
                    if n == 1 {
                        log(&format!("discord: came to the front after {} ms, put back", from.elapsed().as_millis()));
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = unsafe { LockSetForegroundWindow(LSFW_UNLOCK) };
            if n > 0 {
                log(&format!("discord: put back {n} times, held {locked}; in front now: {}", unsafe { GetForegroundWindow().0 as isize == self.window }));
                // Windows lets the button in the taskbar blink instead.
                let stop = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: HWND(self.window as _), dwFlags: FLASHW_STOP, ..Default::default() };
                let _ = unsafe { FlashWindowEx(&stop) };
            }
        });
    }
}
/// Brings a window to the front.
pub fn switch_to(w: isize) {
    let_go();
    let _ = unsafe { LockSetForegroundWindow(LSFW_UNLOCK) };
    let w = HWND(w as _);
    unsafe {
        if IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        let _ = SetForegroundWindow(w);
    }
}
fn windows_open() -> Vec<(isize, u32, String)> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<(isize, u32, String)>);
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0 {
            let mut p = 0;
            GetWindowThreadProcessId(h, Some(&mut p));
            let mut b = [0u16; 200];
            let n = GetWindowTextW(h, &mut b).max(0) as usize;
            v.push((h.0 as isize, p, String::from_utf16_lossy(&b[..n])));
        }
        BOOL(1)
    }
    let mut v = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut v as isize)) };
    v
}
/// How a window looks now, also behind others; where its corner is on the screen.
pub fn picture(w: isize) -> Option<(i32, i32, Pix)> {
    part_of(w, None)
}
/// The same, or only a part of it: left, top, width and height on the screen.
pub fn part_of(w: isize, part: Option<[i32; 4]>) -> Option<(i32, i32, Pix)> {
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    unsafe {
        let h = HWND(w as _);
        let mut r = RECT::default();
        if IsIconic(h).as_bool() || GetWindowRect(h, &mut r).is_err() {
            return None;
        }
        let (w, hi) = (r.right - r.left, r.bottom - r.top);
        if w < 1 || hi < 1 || w > 8000 || hi > 8000 {
            return None;
        }
        let from = GetDC(None);
        let dc = CreateCompatibleDC(Some(from));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -hi, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let mut out = None;
        if let Ok(b) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, b.into());
            if PrintWindow(h, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool() {
                let _ = GdiFlush();
                let all = std::slice::from_raw_parts(bits.cast::<u8>(), (w * hi * 4) as usize);
                let [x, y, pw, ph] = part.map_or([0, 0, w, hi], |p| [p[0] - r.left, p[1] - r.top, p[2], p[3]]);
                if x >= 0 && y >= 0 && pw > 0 && ph > 0 && x + pw <= w && y + ph <= hi {
                    let mut px: Vec<u8> = (y..y + ph).flat_map(|l| { let i = ((l * w + x) * 4) as usize; all[i..i + pw as usize * 4].iter().copied() }).collect();
                    px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                    out = Some((r.left + x, r.top + y, Pix { w: pw as u32, h: ph as u32, px }));
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, from);
        out
    }
}
pub fn title(w: isize) -> String {
    let mut b = [0u16; 400];
    let n = unsafe { GetWindowTextW(HWND(w as _), &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}
/// The main windows made like a website's of some programs, also hidden ones.
pub fn windows_of(own: impl Fn(u32) -> bool) -> Vec<isize> {
    let (mut v, mut h) = (vec![], None);
    unsafe {
        while let Ok(n) = FindWindowExW(None, h, w!("Chrome_WidgetWin_1"), None) {
            let mut p = 0;
            GetWindowThreadProcessId(n, Some(&mut p));
            if own(p) && GetWindowTextLengthW(n) > 0 {
                v.push(n.0 as isize);
            }
            h = Some(n);
        }
    }
    v
}
/// Under this name a window carries what was changed about it, so that it can be
/// put right even by a later run of this program.
const UNSEEN: windows::core::PCWSTR = windows::core::w!("EdgeLightUnseen");
const SMALL: isize = 1 << 40;
const LARGE: isize = 1 << 41;
const SET: isize = 1 << 42;
/// Chromium, which Discord is made with, stops drawing a window that others cover
/// completely, and then says nothing new of what is in it. Only while Windows
/// shows its small previews of windows does it go on with all of them. So it is
/// told that they are shown, by a window of that name that nobody sees.
static PREVIEW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
const PREVIEWS: windows::core::PCWSTR = windows::core::w!("TaskListThumbnailWnd");
/// On the thread that takes its messages.
pub fn make_preview() {
    unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: PREVIEWS, ..Default::default() };
        RegisterClassW(&c);
        match CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, PREVIEWS, PREVIEWS, WS_POPUP, 0, 0, 1, 1, None, None, None, None) {
            Ok(h) => PREVIEW.store(h.0 as isize, std::sync::atomic::Ordering::SeqCst),
            Err(e) => log(&format!("discord: cannot keep it awake: {e}")),
        }
    }
}
/// Said again and again, as the real previews come and go too.
pub fn keep_awake(on: bool) {
    let h = PREVIEW.load(std::sync::atomic::Ordering::SeqCst);
    if h != 0 {
        unsafe { windows::Win32::UI::Accessibility::NotifyWinEvent(if on { EVENT_OBJECT_SHOW } else { EVENT_OBJECT_HIDE }, HWND(h as _), OBJID_WINDOW.0, 0) };
    }
}
/// The window of another program that is worked in now, under what is ours.
pub fn worked_in() -> Option<isize> {
    unsafe {
        let mut h = GetTopWindow(None).ok();
        for _ in 0..2000 {
            let w = h?;
            let style = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
            let mut r = RECT::default();
            let large = GetWindowRect(w, &mut r).is_ok() && r.right - r.left > 100 && r.bottom - r.top > 60;
            if large && style & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT).0 == 0 && !is_away(w.0 as isize) && GetWindowTextLengthW(w) > 0 && owner(w.0 as isize) != GetCurrentProcessId() && !cloaked(w) {
                return Some(w.0 as isize);
            }
            h = GetWindow(w, GW_HWNDNEXT).ok();
        }
        None
    }
}
/// Windows keeps some windows open that are not shown, as on other desktops.
pub fn cloaked(h: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut v).cast(), 4) }.is_ok() && v != 0
}
/// Windows lets only the program come to the front that had the last input. A
/// move of the mouse by nothing is enough.
pub fn to_front(w: isize) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
    unsafe {
        let _ = LockSetForegroundWindow(LSFW_UNLOCK);
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(HWND(w as _));
    }
    in_front(w)
}
pub fn put_small(w: isize) {
    let _ = unsafe { ShowWindowAsync(HWND(w as _), SW_MINIMIZE) };
}
pub fn is_unseen(w: isize) -> bool {
    unsafe { !GetPropW(HWND(w as _), UNSEEN).is_invalid() }
}
/// Put away: closed to the icon near the clock, or made small.
pub fn is_away(w: isize) -> bool {
    unsafe { !IsWindowVisible(HWND(w as _)).as_bool() || IsIconic(HWND(w as _)).as_bool() }
}
/// A window that was put away tells nothing any more. This opens it again where
/// nobody sees it: clear as air, behind all others, and clicks go through.
pub fn open_unseen(w: isize) -> bool {
    unsafe {
        let h = HWND(w as _);
        let was = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let small = IsIconic(h).as_bool() && IsWindowVisible(h).as_bool();
        if is_unseen(w) || was & WS_EX_LAYERED.0 as isize != 0 {
            return is_unseen(w);
        }
        let mut at = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = GetWindowPlacement(h, &mut at);
        let mut add = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        if !small {
            // It had no button in the taskbar, and gets none.
            add |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        }
        let add = add.0 as isize & !was;
        let note = add | SET | if small { SMALL } else { 0 } | if small && at.flags.contains(WPF_RESTORETOMAXIMIZED) { LARGE } else { 0 };
        if SetPropW(h, UNSEEN, Some(HANDLE(note as _))).is_err() {
            return false;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, was | add);
        if SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_err() {
            // Nothing is opened that could be seen.
            SetWindowLongPtrW(h, GWL_EXSTYLE, was);
            let _ = RemovePropW(h, UNSEEN);
            return false;
        }
        let _ = ShowWindowAsync(h, if IsIconic(h).as_bool() { SW_SHOWNOACTIVATE } else { SW_SHOWNA });
        let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
        true
    }
}
/// Makes it a window like any other again: put away as it was, or open.
pub fn make_seen(w: isize, away: bool) {
    unsafe {
        let h = HWND(w as _);
        let Ok(note) = RemovePropW(h, UNSEEN) else { return };
        let note = note.0 as isize;
        if away {
            // Waits for it, so that it is gone before it can be seen.
            let _ = ShowWindow(h, if note & SMALL != 0 { SW_SHOWMINNOACTIVE } else { SW_HIDE });
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(note & 0xffff_ffff));
        if !away {
            if note & LARGE != 0 {
                let _ = ShowWindowAsync(h, SW_MAXIMIZE);
            }
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS);
            let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
    }
}
pub fn owner(w: isize) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(HWND(w as _), Some(&mut p)) };
    p
}
pub fn area(w: isize) -> i32 {
    let mut at = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let _ = unsafe { GetWindowPlacement(HWND(w as _), &mut at) };
    let r = at.rcNormalPosition;
    (r.right - r.left) * (r.bottom - r.top)
}
/// Left and top on the screen.
pub fn corner(w: isize) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(HWND(w as _), &mut r) };
    (r.left, r.top)
}
pub fn in_front(w: isize) -> bool {
    unsafe { GetForegroundWindow().0 as isize == w }
}
/// Asks a program to close, as its own X would, so it can still offer to save.
pub fn close(windows: &[isize]) {
    for w in windows {
        let _ = unsafe { PostMessageW(Some(HWND(*w as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

// ---- the clipboard

/// What was copied: words, or a picture as a PNG or BMP file.
#[derive(Debug, PartialEq)]
pub enum Copied {
    Text(String),
    Picture(Vec<u8>),
}
/// The words or the picture on the clipboard, unless their app asks to keep
/// them out of such lists, as password managers do.
pub fn copied(hwnd: HWND) -> Option<Copied> {
    unsafe {
        let has = |n: PCWSTR| IsClipboardFormatAvailable(RegisterClipboardFormatW(n)).is_ok();
        if has(w!("ExcludeClipboardContentFromMonitorProcessing")) || has(w!("Clipboard Viewer Ignore")) {
            return None;
        }
        if !(0..5).any(|i| {
            std::thread::sleep(std::time::Duration::from_millis(i * 8));
            OpenClipboard(Some(hwnd)).is_ok()
        }) {
            return None;
        }
        let read = |f: u32, most: usize| {
            let h = HGLOBAL(GetClipboardData(f).ok()?.0);
            let (p, n) = (GlobalLock(h), GlobalSize(h));
            let v = (!p.is_null()).then(|| std::slice::from_raw_parts(p.cast::<u8>(), n.min(most)).to_vec());
            let _ = GlobalUnlock(h);
            v
        };
        let words = || read(u32::from(CF_UNICODETEXT.0), 20_000).map(|v| {
            let u: Vec<u16> = v.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&u)
        }).filter(|s| !s.trim().is_empty()).map(Copied::Text);
        // Cut off, a larger one cannot be read and is left out.
        const MOST: usize = 160 << 20;
        let picture = || read(RegisterClipboardFormatW(w!("PNG")), MOST).and_then(png_only).or_else(|| bmp(&read(u32::from(CF_DIB.0), MOST)?)).map(Copied::Picture);
        let out = if read(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")), 8).is_some_and(|v| v.iter().all(|b| *b == 0)) { None } else { words().or_else(picture) };
        let _ = CloseClipboard();
        out
    }
}
/// The file without what Windows adds behind it, so the same picture is the same.
fn png_only(mut b: Vec<u8>) -> Option<Vec<u8>> {
    let end = b.windows(4).rposition(|w| w == b"IEND")? + 8;
    b.truncate(end);
    b.starts_with(b"\x89PNG").then_some(b)
}
/// The clipboard has a BMP file without its first 14 bytes.
fn bmp(d: &[u8]) -> Option<Vec<u8>> {
    let n = |i: usize| d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (size, bits, kind, used) = (n(0)?, usize::from(*d.get(14)?), n(16)?, n(32)?);
    let masks = match (size, kind) { (40, 3) => 12, (40, 6) => 16, _ => 0 };
    let colours = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    let start = size.checked_add(masks + colours.min(256) * 4 + 14).filter(|s| size >= 40 && *s < d.len() + 14)?;
    let mut f = b"BM".to_vec();
    f.extend(((d.len() + 14) as u32).to_le_bytes());
    f.extend([0; 4]);
    f.extend((start as u32).to_le_bytes());
    f.extend_from_slice(d);
    Some(f)
}

// ---- icons

/// The icon an app has in the Start menu.
pub fn icon(aumid: &str) -> Result<Pix> {
    shown(&format!("shell:AppsFolder\\{aumid}"), 64, true)
}
/// How Explorer shows something: its icon, or a small picture of what is in it.
pub fn shown(name: &str, size: i32, icon: bool) -> Result<Pix> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(name), None)?;
        let b = f.GetImage(SIZE { cx: size, cy: size }, if icon { SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK } else { SIIGBF_BIGGERSIZEOK })?;
        let mut m = BITMAP::default();
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some((&raw mut m).cast()));
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4).max(0) as usize];
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(b.into());
        if px.iter().skip(3).step_by(4).all(|a| *a == 0) {
            if n == 0 || icon {
                return Err(E_FAIL.into());
            }
            // Pictures of films have no fourth byte.
            px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        Ok(Pix { w: w as u32, h: h as u32, px })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_that_comes_forward_is_put_back() {
        unsafe {
            let make = || CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("x"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 90, 90, None, None, None, None).unwrap();
            let (low, high) = (make(), make());
            let top = |h: HWND| SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap();
            top(high);
            let p = Place::of(low.0 as isize);
            let is_over = || Place::over(low).contains(&(high.0 as isize));
            assert!(is_over() && !p.back());
            top(low);
            assert!(!is_over() && p.back() && is_over() && !p.back());
            // One that was small gets small again.
            let _ = ShowWindow(low, SW_MINIMIZE);
            let p = Place::of(low.0 as isize);
            let _ = ShowWindow(low, SW_RESTORE);
            assert!(!IsIconic(low).as_bool() && p.back() && IsIconic(low).as_bool());
            let _ = (DestroyWindow(low), DestroyWindow(high));
        }
    }
    #[test]
    fn odd_pictures_are_no_trouble() {
        let mut d = vec![0u8; 40];
        (d[0], d[14]) = (40, 32);
        assert_eq!(bmp(&d), None);
        d.extend([1, 2, 3, 0]);
        assert_eq!(bmp(&d).map(|f| (f.len(), f[10])), Some((58, 54)));
        d[0..4].fill(255);
        d[32..36].fill(255);
        assert_eq!((bmp(&d), bmp(&d[..20]), bmp(&[])), (None, None, None));
        assert_eq!((png_only(vec![]), png_only(b"IEND".to_vec())), (None, None));
    }
    #[test]
    fn programs_have_plain_names() {
        for (a, b) in [("chrome.exe", "Chrome"), ("msedge.exe", "Edge"), ("EdgeLight.exe", "Edge light"), ("Discord.exe", "Discord"), ("System", "System"), ("", ""), ("é.EXE", "É")] {
            assert_eq!(called(a), b);
        }
    }
    #[test]
    fn this_program_is_among_them() {
        let v = programs();
        let me = running().into_iter().find(|p| p.0 == std::process::id());
        assert!(me.is_some_and(|p| p.2.to_lowercase().starts_with("edgelight")));
        assert!(!v.is_empty() && v.windows(2).all(|w| w[0].mb >= w[1].mb));
    }
}
