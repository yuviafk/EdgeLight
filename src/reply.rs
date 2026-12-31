//! Windows gives other apps no way to answer a notification. So the chat is
//! opened in its own app and the words are put in its box. They are never
//! sent from here: the person looks at them and presses Enter.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Two at once would type into each other.
static ONE: Mutex<()> = Mutex::new(());

/// Before the address of a website that belongs in Edge.
pub const EDGE: &str = "microsoft-edge:";
fn open(aumid: &str) {
    let web = aumid.strip_prefix(EDGE).is_some_and(|a| a.starts_with("https://") && crate::photos::host(a).is_some());
    if aumid.is_empty() || !web && aumid.contains(['"', '\\', '/']) && !aumid.starts_with('{') {
        return;
    }
    let p = HSTRING::from(if web { aumid.to_string() } else { format!("shell:AppsFolder\\{aumid}") });
    unsafe { ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL) };
}

/// Puts the words into the chat's box. Returns whether that worked, and
/// whether they are on the clipboard.
pub fn send(hwnd: isize, app: &str, aumid: &str, who: &str, text: &str) -> (bool, bool) {
    let _one = ONE.lock();
    let key = find_chat(app, aumid, who);
    // Again: something else may have been copied in the meantime.
    let copied = copy(hwnd, text);
    let typed = copied && key.is_some_and(in_front) && box_now().is_some_and(|b| !b.search);
    if typed {
        chord(VK_V);
        nap(150);
    }
    (typed, copied)
}
pub fn open_chat(app: &str, aumid: &str, who: &str) {
    let _one = ONE.lock();
    find_chat(app, aumid, who);
}

/// Opens the app and, where that is possible, this person's chat in it.
fn find_chat(app: &str, aumid: &str, who: &str) -> Option<&'static str> {
    open(aumid);
    // Many servers have a #general, and the search may pick the wrong one.
    if in_channel(who) {
        return None;
    }
    let (key, find) = match app.to_lowercase() {
        a if a.contains("discord") => ("discord", VK_K),
        a if a.contains("whatsapp") => ("whatsapp", VK_F),
        _ => return None,
    };
    let until = Instant::now() + Duration::from_secs(8);
    while !in_front(key) {
        if Instant::now() > until {
            return None;
        }
        nap(120);
    }
    nap(500);
    // Nothing is typed until the search box is seen to be the active one: in
    // a chat's own box, the name and Enter would be sent as a message.
    let searching = || in_front(key) && box_now().is_some_and(|b| b.search);
    if !in_front(key) {
        return None;
    }
    chord(find);
    if !wait_for(3000, searching) {
        crate::log(&format!("chat in {app}: no search box seen, only opened the app"));
        return None;
    }
    type_text(&chat_name(who));
    nap(1000);
    if !searching() {
        return None;
    }
    tap(VK_RETURN);
    let there = wait_for(2500, || in_front(key) && box_now().is_some_and(|b| !b.search));
    crate::log(&format!("chat in {app}: {}", if there { "opened" } else { "searched, but no message box seen" }));
    there.then_some(key)
}

fn wait_for(ms: u64, f: impl Fn() -> bool) -> bool {
    let until = Instant::now() + Duration::from_millis(ms);
    while !f() {
        if Instant::now() > until {
            return false;
        }
        nap(100);
    }
    true
}

struct TextBox {
    search: bool,
}
/// The text box that has the keyboard now, asked the way screen readers do.
fn box_now() -> Option<TextBox> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
        let e = u.GetFocusedElement().ok()?;
        let kind = e.CurrentControlType().ok()?;
        if ![UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&kind) {
            return None;
        }
        let s = [e.CurrentName(), e.CurrentHelpText(), e.CurrentAutomationId()].map(|s| s.map(|s| s.to_string()).unwrap_or_default());
        Some(TextBox { search: is_search(&s.join(" ")) })
    }
}
fn is_search(label: &str) -> bool {
    let l = label.to_lowercase();
    // A message box names the person: "Message @Search Party" is not a search.
    if ["message", "type a", "type to", "संदेश"].iter().any(|w| l.starts_with(w)) {
        return false;
    }
    ["quick switcher", "where would you like", "search", "find or start", "खोज"].iter().any(|w| l.contains(w))
}

pub fn show_desktop() {
    nap(400);
    let d = |k, f| press(k, 0, f);
    put(&[d(VK_LWIN, Default::default()), d(VK_D, Default::default()), d(VK_D, KEYEVENTF_KEYUP), d(VK_LWIN, KEYEVENTF_KEYUP)]);
}

/// Windows' own tool, by its keys: Win+Shift+S takes a picture of a part of
/// the screen, Win+Shift+R records one.
pub fn snip(video: bool) {
    // The panel has to be gone first.
    nap(500);
    let k = if video { VK_R } else { VK_S };
    let down = |k| press(k, 0, Default::default());
    let up = |k| press(k, 0, KEYEVENTF_KEYUP);
    put(&[down(VK_LWIN), down(VK_SHIFT), down(k), up(k), up(VK_SHIFT), up(VK_LWIN)]);
}

/// "Kabir (#general, Chat)" is a message in a server's channel.
fn in_channel(who: &str) -> bool {
    who.rsplit_once('(').is_some_and(|(_, r)| r.starts_with('#'))
}
fn chat_name(who: &str) -> String {
    who.trim().chars().filter(|c| !c.is_control()).take(80).collect()
}

fn nap(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn in_front(key: &str) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut b = [0u16; 520];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let exe = String::from_utf16_lossy(&b[..if ok { n as usize } else { 0 }]).to_lowercase();
        let exe = exe.rsplit('\\').next().unwrap_or_default().to_string();
        let mut t = [0u16; 200];
        let n = GetWindowTextW(h, &mut t).max(0) as usize;
        let title = String::from_utf16_lossy(&t[..n]).to_lowercase();
        exe.contains(key) || exe == "applicationframehost.exe" && title.contains(key)
    }
}

fn press(k: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: scan, dwFlags: flags, ..Default::default() } } }
}
fn put(i: &[INPUT]) {
    unsafe { SendInput(i, size_of::<INPUT>() as i32) };
}
fn tap(k: VIRTUAL_KEY) {
    put(&[press(k, 0, Default::default()), press(k, 0, KEYEVENTF_KEYUP)]);
}
fn chord(k: VIRTUAL_KEY) {
    put(&[press(VK_CONTROL, 0, Default::default()), press(k, 0, Default::default()), press(k, 0, KEYEVENTF_KEYUP), press(VK_CONTROL, 0, KEYEVENTF_KEYUP)]);
}
fn type_text(s: &str) {
    let none = VIRTUAL_KEY(0);
    let v: Vec<_> = s.encode_utf16().flat_map(|c| [press(none, c, KEYEVENTF_UNICODE), press(none, c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect();
    put(&v);
}

/// Whether the words are on the clipboard now. Windows wants to know a window
/// they belong to.
pub fn copy(hwnd: isize, s: &str) -> bool {
    let w: Vec<u8> = s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    place(hwnd, &[(u32::from(CF_UNICODETEXT.0), &w)])
}
/// A picture, both as a file and in the older way that every app can read.
pub fn copy_picture(hwnd: isize, png: &[u8]) -> bool {
    let Ok(p) = crate::gfx::decode(png, u32::MAX) else { return false };
    let mut d = Vec::with_capacity(40 + p.px.len());
    for v in [40, p.w, p.h, 1 | 32 << 16, 0, p.px.len() as u32, 0, 0, 0, 0] {
        d.extend(v.to_le_bytes());
    }
    // From the bottom up, and what is see-through becomes white.
    for row in p.px.chunks_exact(p.w as usize * 4).rev() {
        d.extend(row.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2], 0].map(|v| v.saturating_add(255 - c[3]))));
    }
    place(hwnd, &[(unsafe { RegisterClipboardFormatW(w!("PNG")) }, png), (u32::from(CF_DIB.0), &d)])
}
fn place(hwnd: isize, all: &[(u32, &[u8])]) -> bool {
    unsafe {
        // Another program may hold it for a moment.
        if !(0..8).any(|i| {
            nap(i * 15);
            OpenClipboard(Some(HWND(hwnd as _))).is_ok()
        }) {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = all.iter().filter(|(kind, b)| {
            let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, b.len()) else { return false };
            let p = GlobalLock(g).cast::<u8>();
            if p.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(*kind, Some(HANDLE(g.0))).is_ok()
        }).count();
        let _ = CloseClipboard();
        ok == all.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_chat() {
        assert_eq!(chat_name("Riya"), "Riya");
        assert_eq!(chat_name("Riya (work)"), "Riya (work)");
        assert_eq!(chat_name("a\nb"), "ab");
    }
    #[test]
    fn a_name_is_only_typed_into_a_search() {
        for s in ["Quick switcher", "Where would you like to go?", "Search or start a new chat", "Search input textbox"] {
            assert!(is_search(s), "{s}");
        }
        for s in ["Message @Riya", "Message #search-help", "Type a message", "Type to Search Party", "", "Username"] {
            assert!(!is_search(s), "{s}");
        }
    }
    #[test]
    fn knows_a_channel_from_a_person() {
        assert!(in_channel("Kabir (#general, Text Channels)"));
        assert!(!in_channel("Riya") && !in_channel("Riya (work)") && !in_channel("#1 fan"));
    }
    #[test]
    fn copies_or_says_it_did_not() {
        let own = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap().0 as isize };
        let copy = |s| copy(own, s);
        assert!(copy("one"));
        // Another thread holds the clipboard, as another program would.
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let (held, wait) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || unsafe {
            let h = CreateWindowExW(Default::default(), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap();
            OpenClipboard(Some(h)).unwrap();
            held.send(()).unwrap();
            let _ = rx.recv();
            let _ = CloseClipboard();
        });
        wait.recv().unwrap();
        assert!(!copy("two"));
        drop(tx);
        t.join().unwrap();
        assert!(copy("three"));
        use crate::system::{copied, Copied};
        let now = || copied(HWND(own as _));
        assert_eq!(now(), Some(Copied::Text("three".into())));
        // A picture comes back as it was, also from an app that knows only the older way.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut dib: Vec<u8> = [40u32, 2, 1, 1 | 32 << 16, 0, 8, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        dib.extend([10, 20, 30, 0, 200, 100, 50, 0]);
        assert!(place(own, &[(u32::from(CF_DIB.0), &dib)]));
        let Some(Copied::Picture(b)) = now() else { panic!() };
        let png = crate::gfx::png(&b).unwrap();
        let p = crate::gfx::decode(&png, 99).unwrap();
        assert_eq!((p.w, p.h, p.px), (2, 1, vec![10, 20, 30, 255, 200, 100, 50, 255]));
        assert!(copy_picture(own, &png));
        assert_eq!(now(), Some(Copied::Picture(png)));
    }
}
