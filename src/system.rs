//! The switches of the laptop, its running programs, the clipboard and the
//! icons of other apps.
use std::collections::{HashMap, HashSet};

use windows::core::{w, Result, BOOL, HSTRING, PCWSTR, PWSTR};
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
/// Brings a window to the front.
pub fn switch_to(w: isize) {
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
                let mut px = std::slice::from_raw_parts(bits.cast::<u8>(), (w * hi * 4) as usize).to_vec();
                px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                out = Some((r.left, r.top, Pix { w: w as u32, h: hi as u32, px }));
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
