//! Windows gives other apps no way to answer a notification. So the chat is
//! opened in its own app and the words are put in its box. They are sent only
//! when the box says by name that it is this person's and nothing else was in it.
//! Otherwise the person looks at them and presses Enter.
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use crate::hand::{self, kind, Hand, BOXES};
use crate::{discord, system};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows::Win32::System::Threading::*;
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

/// While this is on, nobody else moves Discord's window.
pub static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Done {
    Sent,
    /// In the box, for the person to look at.
    Typed,
    Copied,
    Not,
}
/// What was on the screen before, so that it can be again.
struct Before {
    window: Option<isize>,
    discord: Option<isize>,
    /// It was closed or small, and whether it was open unseen already.
    away: bool,
    unseen: bool,
}
impl Before {
    fn now(app: &str) -> Self {
        let discord = is_discord(app).then(discord::main_window).flatten();
        let unseen = discord.is_some_and(system::is_unseen);
        Self { window: system::worked_in(), discord, away: unseen || discord.is_some_and(system::is_away), unseen }
    }
    /// Back to what was being done. Discord is closed again if it was.
    fn back(&self) {
        if let Some(w) = self.discord.filter(|_| self.away) {
            if !self.unseen {
                if system::is_unseen(w) { system::make_seen(w, true) } else { system::put_small(w) }
            } else if !system::is_unseen(w) {
                system::put_small(w);
            }
        }
        if let Some(w) = self.window.filter(|w| Some(*w) != self.discord) {
            system::to_front(w);
        }
    }
    /// There is something to look at, so it has to be seen.
    fn show(&self) {
        if let Some(w) = self.discord {
            system::make_seen(w, false);
            system::to_front(w);
        }
    }
}
fn is_discord(app: &str) -> bool {
    app.to_lowercase().contains("discord")
}

pub fn send(hwnd: isize, app: &str, aumid: &str, who: &str, text: &str) -> Done {
    let _one = ONE.lock();
    BUSY.store(true, SeqCst);
    let (t, before) = (Instant::now(), Before::now(app));
    let key = find_chat(app, aumid, who, before.discord.filter(|_| before.away && !in_channel(who)));
    // Again: something else may have been copied in the meantime. With a space at
    // the end no list of names or pictures opens that would take the Enter.
    let copied = copy(hwnd, &format!("{text} "));
    let done = if copied && key.is_some_and(|k| in_front(k) && at_box(false, who)) { put_in(who, text) } else if copied { Done::Copied } else { Done::Not };
    crate::log(&format!("reply in {app}: {done:?} after {} ms; it was away: {}", t.elapsed().as_millis(), before.away));
    if done == Done::Sent { before.back() } else { before.show() }
    BUSY.store(false, SeqCst);
    done
}
/// The box is the right one and has the keyboard.
fn put_in(who: &str, text: &str) -> Done {
    let Ok(h) = Hand::new() else { return Done::Copied };
    let Ok(e) = h.focus() else { return Done::Copied };
    let label = hand::label(&e);
    let read = || hand::value(&e).map(|v| words(&v));
    let was = read();
    // An empty box may say what it is for.
    let empty = was.as_ref().is_none_or(|v| v.is_empty() || *v == words(&label));
    chord(VK_V);
    let start: String = words(text).chars().take(24).collect();
    let landed = if was.is_some() { wait_for(2500, || read().is_some_and(|v| v.contains(&start))) } else { nap(350); true };
    let mine = || h.focus().is_ok_and(|f| names(&hand::label(&f), who));
    let sure = empty && landed && names(&label, who) && mine();
    if !sure {
        crate::log(&format!("reply: not sent by itself; empty before: {empty}, can be read: {}, landed: {landed}, by name: {}", was.is_some(), names(&label, who)));
        return Done::Typed;
    }
    nap(60);
    tap(VK_RETURN);
    if was.is_some() && !wait_for(2500, || read().is_none_or(|v| !v.contains(&start))) {
        crate::log("reply: still in the box after Enter");
        return Done::Typed;
    }
    nap(150);
    Done::Sent
}
/// A name without the signs that nobody sees: apps add them or leave them out.
fn plain(s: &str) -> String {
    s.chars().filter(|c| *c == '\n' || !c.is_control() && !matches!(c, '\u{feff}' | '\u{200b}'..='\u{200f}' | '\u{2066}'..='\u{2069}' | '\u{fe0e}' | '\u{fe0f}')).collect::<String>().trim().to_lowercase()
}
/// Only letters and signs that can be seen, as apps add others.
fn words(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !c.is_control() && !matches!(c, '\u{feff}' | '\u{200b}'..='\u{200d}')).collect::<String>().to_lowercase()
}
pub fn open_chat(app: &str, aumid: &str, who: &str) {
    let _one = ONE.lock();
    find_chat(app, aumid, who, None);
}

/// Opens the app and, where that is possible, this person's chat in it. Discord
/// is opened unseen if its window is given and was closed.
fn find_chat(app: &str, aumid: &str, who: &str, closed: Option<isize>) -> Option<&'static str> {
    let hidden = closed.is_some_and(|w| {
        let ok = system::open_unseen(w);
        ok && wait_for(900, || system::to_front(w))
    });
    if !hidden {
        // Its own window is quicker and surer than starting the app once more.
        let own = is_discord(app).then(|| closed.or_else(discord::main_window)).flatten();
        if let Some(w) = own {
            system::make_seen(w, false);
            if system::is_away(w) || !wait_for(900, || system::to_front(w)) {
                open(aumid);
            }
        } else {
            open(aumid);
        }
    }
    // Many servers have a #general, and the search may pick the wrong one.
    if in_channel(who) {
        return None;
    }
    let (key, find) = match app.to_lowercase() {
        a if a.contains("discord") => ("discord", VK_K),
        a if a.contains("whatsapp") => ("whatsapp", VK_F),
        _ => return None,
    };
    if !wait_for(15_000, || in_front(key)) {
        return None;
    }
    if key == "discord" {
        return in_discord(who).then_some(key);
    }
    let there = || in_front(key) && at_box(false, who);
    nap(200);
    // Nothing is typed until the search box is seen to be the active one: in
    // a chat's own box, the name and Enter would be sent as a message.
    let searching = || in_front(key) && at_box(true, who);
    if !in_front(key) {
        return None;
    }
    // Apps made like websites only name their parts after the first question.
    // Where the box is always there, the keys are not needed.
    let found = wait_for(300, searching) || {
        chord(find);
        nap(150);
        // A laptop with little memory needs its time.
        wait_for(3500, searching) || {
            if in_front(key) {
                chord(find);
            }
            wait_for(4500, searching)
        }
    };
    if !found {
        crate::log(&format!("chat in {app}: no search box seen, only opened the app; {}", boxes()));
        return None;
    }
    type_text(&chat_name(who));
    nap(900);
    if !searching() {
        crate::log(&format!("chat in {app}: the search went away; {}", boxes()));
        return None;
    }
    tap(VK_RETURN);
    let ok = wait_for(5000, there);
    crate::log(&format!("chat in {app}: {}", if ok { "opened by searching".into() } else { format!("searched, but the message box is not theirs or not there; {}", boxes()) }));
    ok.then_some(key)
}

/// Opens this person's chat in Discord, which is in front: from the list of
/// chats if that is there, else by its search, which works on every page.
fn in_discord(who: &str) -> bool {
    let there = || in_front("discord") && at_box(false, who);
    let (t, mut steps) = (Instant::now(), vec![]);
    let mut ok = there();
    for round in 0..2 {
        if ok || !in_front("discord") {
            break;
        }
        if round == 1 {
            // Out of sight nothing can be clicked, so now it may be seen.
            let w = front();
            if system::is_unseen(w) {
                system::make_seen(w, false);
                wait_for(900, || system::to_front(w));
            }
        }
        steps.push(clear());
        ok = in_list(who) == Some(true) && wait_for(2500, there);
        if !ok {
            let s = by_search(who, round == 0);
            steps.push(s);
            ok = s.starts_with("opened") && wait_for(4000, there);
        }
        if !ok {
            clear();
            steps.push(go_home());
            ok = in_list(who) == Some(true) && wait_for(4000, there);
        }
    }
    crate::log(&format!("chat in Discord: {} after {} ms; {steps:?}; {}", if ok { "opened" } else { "not opened" }, t.elapsed().as_millis(), if ok { String::new() } else { boxes() }));
    ok
}
fn front() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}
/// An open menu or search hides all the rest from others, so it is closed first.
fn clear() -> &'static str {
    let covered = || switcher_open() || Hand::new().and_then(|h| h.all(front(), &[hand::LINK, hand::ROW, hand::LEAF])).is_ok_and(|v| v.is_empty());
    for done in ["nothing in the way", "closed a menu", "closed two menus"] {
        if !covered() {
            return done;
        }
        if in_front("discord") {
            tap(VK_ESCAPE);
        }
        nap(350);
    }
    "something in the way"
}
fn by_search(who: &str, people: bool) -> &'static str {
    let searching = || in_front("discord") && at_box(true, who);
    chord(VK_K);
    if !wait_for(2500, searching) {
        // The button for it, should the keys do something else here.
        let b = Hand::new().and_then(|h| h.all(front(), &[hand::BUTTON])).unwrap_or_default();
        let b = b.iter().find(|(n, _)| ["search", "find or start a conversation"].contains(&plain(n).as_str()));
        if !b.is_some_and(|(_, e)| hand::press(e).is_ok()) || !wait_for(2500, searching) {
            return "no search box";
        }
    }
    // With an @ Discord looks for people only, not for rooms of that name.
    type_text(&format!("{}{}", if people { "@" } else { "" }, chat_name(who)));
    nap(600);
    let until = Instant::now() + Duration::from_millis(4000);
    let found = loop {
        match result(who) {
            None if Instant::now() < until => nap(150),
            r => break r,
        }
    };
    let Some((e, first)) = found else { return "nobody of that name found" };
    let shut = |ms| wait_for(ms, || !switcher_open());
    // Enter takes the first one, if the search still has the keyboard.
    if first && searching() {
        tap(VK_RETURN);
        if shut(1200) {
            return "opened by Enter";
        }
    }
    if hand::press(&e).is_ok() && shut(800) {
        return "opened by pressing";
    }
    if click(&e) && shut(1500) {
        return "opened by a click";
    }
    "the result could not be opened"
}
/// This person among the results of the search, and whether it is the first one.
fn result(who: &str) -> Option<(hand::Thing, bool)> {
    let h = Hand::new().ok()?;
    let all = h.parts(&h.window(front()).ok()?, &[BOXES[0], BOXES[1], hand::ROW, hand::LEAF, hand::LINE]).ok()?;
    let of = all.iter().find(|p| BOXES.contains(&p.kind) && is_switcher(&hand::label(&p.thing)))?.at;
    let mut v: Vec<_> = all.iter().filter(|p| !BOXES.contains(&p.kind) && is_under(of, p.at)).collect();
    v.sort_by_key(|p| p.at[1]);
    let i = which(&v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), who)?;
    Some((v[i].thing.clone(), i == 0))
}
/// The results stand right below the box and are about as wide; what is on the
/// page behind them is not.
fn is_under(of: [i32; 4], at: [i32; 4]) -> bool {
    at[1] >= of[1] + of[3] - 4 && at[3] > 8 && at[2] * 10 > of[2] * 8 && at[2] * 10 < of[2] * 12 && (at[0] - of[0]).abs() * 10 < of[2]
}
/// The one with just this name, or the first that has it in it. Whose chat it
/// is gets checked again by its message box.
fn which(names: &[&str], who: &str) -> Option<usize> {
    let who = plain(&chat_name(who));
    let just = |n: &&str| plain(n).split([',', '\n']).any(|s| s.trim() == who);
    if who.is_empty() { None } else { names.iter().position(just).or_else(|| names.iter().position(|n| plain(n).contains(&who))) }
}
/// A real click, with the mouse back where it was after it.
fn click(e: &hand::Thing) -> bool {
    unsafe {
        let (Ok(r), w) = (e.CurrentBoundingRectangle(), GetForegroundWindow()) else { return false };
        let p = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
        if r.bottom - r.top < 4 || system::is_unseen(w.0 as isize) || GetAncestor(WindowFromPoint(p), GA_ROOT) != w {
            return false;
        }
        let mut was = POINT::default();
        let _ = GetCursorPos(&mut was);
        let _ = SetCursorPos(p.x, p.y);
        nap(60);
        let b = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } };
        put(&[b(MOUSEEVENTF_LEFTDOWN), b(MOUSEEVENTF_LEFTUP)]);
        nap(60);
        let _ = SetCursorPos(was.x, was.y);
        true
    }
}
/// To the page with the list of chats.
fn go_home() -> &'static str {
    let all = Hand::new().and_then(|h| h.all(front(), &[hand::LEAF, hand::LINK])).unwrap_or_default();
    if let Some((_, e)) = all.iter().find(|(n, e)| plain(n).ends_with("direct messages") || kind(e) == hand::LEAF && hand::id(e).ends_with("home")) {
        if hand::press(e).is_ok() && wait_for(1500, has_list) {
            return "home by its button";
        }
        if click(e) && wait_for(2000, has_list) {
            return "home by a click";
        }
    }
    unsafe { ShellExecuteW(None, w!("open"), w!("discord://-/channels/@me"), None, None, SW_SHOWNORMAL) };
    if wait_for(6000, || in_front("discord") && has_list()) { "home by its address" } else { "no way home" }
}
fn has_list() -> bool {
    let w = unsafe { GetForegroundWindow() }.0 as isize;
    Hand::new().and_then(|h| h.all(w, &[hand::LINK, hand::ROW, hand::LEAF])).is_ok_and(|v| v.iter().any(|(n, _)| n.to_lowercase().contains("(direct message)")))
}
fn switcher_open() -> bool {
    let w = unsafe { GetForegroundWindow() }.0 as isize;
    Hand::new().and_then(|h| h.all(w, BOXES)).is_ok_and(|v| v.iter().any(|(_, e)| is_switcher(&hand::label(e))))
}
/// Opens the chat from Discord's list of chats. None when there is no list yet.
fn in_list(who: &str) -> Option<bool> {
    let w = unsafe { GetForegroundWindow() }.0 as isize;
    let v = Hand::new().and_then(|h| h.all(w, &[hand::LINK, hand::ROW, hand::LEAF])).ok().filter(|v| !v.is_empty())?;
    let fit: Vec<_> = v.iter().filter(|(n, _)| is_chat_with(n, who)).collect();
    // Two people of the same name are not guessed between. One entry can be a
    // row and a link in it, both with the name.
    let links: Vec<_> = fit.iter().filter(|(_, e)| kind(e) == hand::LINK).collect();
    let one = if let [one] = links[..] { one } else if let [one] = &fit[..] { one } else { return Some(false) };
    Some(hand::press(&one.1).is_ok())
}
/// "3 unread, Riya (direct message)", as the entry is called.
fn is_chat_with(label: &str, who: &str) -> bool {
    let (l, who) = (plain(label), plain(&chat_name(who)));
    let Some((name, _)) = l.split_once(" (direct message)") else { return false };
    let name = name.trim();
    !who.is_empty() && (name == who || name.strip_suffix(&who).is_some_and(|s| s.ends_with(", ")))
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

/// Puts the keyboard into the search box, or into the box for messages to
/// this person. False when there is no such box now.
fn at_box(search: bool, who: &str) -> bool {
    // Discord has other search boxes too, such as the one for friends.
    let fits = |label: &str| if !search { is_message(label, who) } else if in_front("discord") { is_switcher(label) } else { is_search(label) };
    let look = || {
        let h = Hand::new()?;
        let now = h.focus()?;
        let may = |k| !search || BOXES[..2].contains(&k);
        if may(kind(&now)) && unsafe { [now.CurrentName(), now.CurrentHelpText(), now.CurrentAutomationId()] }.into_iter().flatten().any(|s| fits(&s.to_string())) {
            return Ok(true);
        }
        // Often it is there, but the app waits for a click before it uses it.
        let w = unsafe { GetForegroundWindow() }.0 as isize;
        let Some((_, e)) = h.all(w, BOXES)?.into_iter().find(|(_, e)| fits(&hand::label(e)) && may(kind(e))) else { return Ok(false) };
        unsafe { e.SetFocus()? };
        nap(120);
        Ok::<_, windows::core::Error>(hand::label(&h.focus()?) == hand::label(&e))
    };
    look().unwrap_or(false)
}
/// "Message @Riya". In a chat with somebody else the words must not land.
fn is_message(label: &str, who: &str) -> bool {
    let (l, who) = (plain(label), plain(&chat_name(who)));
    if let Some(to) = l.strip_prefix("message ") {
        return !who.is_empty() && to.trim_start_matches(['@', '#']).trim() == who;
    }
    // WhatsApp names nobody, or the person at the end.
    l == "type a message" || l.strip_prefix("type a message to ").or(l.strip_prefix("type to ")).is_some_and(|t| t.trim_end_matches('.') == who)
}
/// Whether the box says itself whose it is.
fn names(label: &str, who: &str) -> bool {
    is_message(label, who) && label.to_lowercase() != "type a message"
}
/// For the log: the kinds of the boxes in front, and the first word of each name.
fn boxes() -> String {
    let w = unsafe { GetForegroundWindow() }.0 as isize;
    let v = Hand::new().and_then(|h| h.all(w, BOXES));
    v.map_or_else(|e| e.to_string(), |v| format!("boxes: {:?}", v.iter().take(8).map(|(n, e)| (kind(e).0, n.is_empty(), hand::label(e).split(' ').next().unwrap_or_default().to_string())).collect::<Vec<_>>()))
}
fn is_switcher(label: &str) -> bool {
    let l = label.to_lowercase();
    l.contains("quick switcher") || l.contains("where would you like")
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
    use windows::Win32::System::Com::*;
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
    fn words_only_go_to_the_right_person() {
        for s in ["Message @Riya", "message @riya", "Type a message", "Type a message to Riya"] {
            assert!(is_message(s, "Riya"), "{s}");
        }
        for s in ["Message @Riyansh", "Message #riyas-room", "Search", "", "Type to Kabir"] {
            assert!(!is_message(s, "Riya"), "{s}");
        }
        assert!(!is_message("Message ", ""));
        // Sent without a look only where the box names them.
        assert!(names("Message @Riya", "Riya") && names("Type a message to Riya", "Riya") && !names("Type a message", "Riya") && !names("Message @Riyansh", "Riya"));
        assert!(is_chat_with("Riya (direct message)", "Riya") && is_chat_with("2 unread, riya (direct message), online", "Riya"));
        assert!(!is_chat_with("Maria (direct message)", "Ria") && !is_chat_with("Kabir, Riya (group message)", "Riya") && !is_chat_with("Riya", "Riya") && !is_chat_with(" (direct message)", ""));
        assert!(words("\u{feff}\n").is_empty() && words("Haa  Dekhte\nh ") == "haadekhteh");
    }
    #[test]
    fn finds_the_person_among_the_results() {
        // As they stood on a real screen: the box, its results, a chat in the
        // list at the left, a message and a tile on the page behind.
        let of = [476, 211, 559, 55];
        assert!(is_under(of, [469, 299, 573, 43]) && is_under(of, [469, 556, 573, 43]));
        for at in [[72, 307, 219, 39], [297, 442, 917, 43], [1251, 462, 238, 130], [469, 120, 573, 43]] {
            assert!(!is_under(of, at), "{at:?}");
        }
        let v = ["NovaMoonlight, nova2", "1 unread message, NovaMoon, nova", "general, The Hub"];
        assert_eq!(which(&v, "NovaMoon"), Some(1));
        assert_eq!(which(&["NovaMoon nova"], "novamoon"), Some(0));
        assert!(which(&v, "Riya").is_none() && which(&v, "").is_none() && which(&[], "a").is_none());
        assert!(is_message("Message @\u{2068}Riya ❤\u{fe0f}\u{2069}", "Riya ❤"));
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
