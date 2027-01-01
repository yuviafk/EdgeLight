//! Calls in Discord. Windows tells when Discord listens to the microphone; the
//! rest is read from Discord's own window, and its own buttons are pressed.
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::core::{Interface, Result};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

use crate::hand::{self, Hand, Thing};
use crate::gfx::Pix;
use crate::worker::{newest, now_ms, Msg};
use crate::{log, post, system};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Call {
    /// Both empty while they are not known.
    pub server: String,
    pub channel: String,
    /// Milliseconds since 1970.
    pub since: i64,
    pub people: Vec<Person>,
    /// How many more there are, whose names are not seen.
    pub others: usize,
    pub mute: bool,
    pub deaf: bool,
    pub vol: f32,
    /// Whether its own buttons are seen, so the call can be left from here.
    pub leave: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Person {
    pub name: String,
    pub mute: bool,
    pub deaf: bool,
    pub you: bool,
}
/// What a picture of somebody is kept under, before the name.
pub const PAL: &str = "pal ";
#[derive(Clone, Debug)]
pub enum Do {
    Mute,
    Deafen,
    Leave,
    /// Let Discord show the channel, as the names stand only there.
    Show,
    Volume(f32),
}
/// What its own icon is kept under.
pub const ICON: &str = "discord icon";

/// What is needed of Discord's window.
struct Buttons {
    window: isize,
    mute: Thing,
    deaf: Thing,
    leave: Option<Thing>,
    /// The words with the channel and the server.
    place: Option<Thing>,
    /// Everything of the call at the lower left, and how high its buttons are.
    panel: Option<(Thing, i32)>,
}
const MUTE: &[&str] = &["mute", "unmute", "turn off microphone", "turn on microphone"];
const DEAF: &[&str] = &["deafen", "undeafen"];
const LEAVE: &[&str] = &["disconnect", "leave call"];
fn named(s: &str, one_of: &[&str]) -> bool {
    one_of.contains(&s.trim().to_lowercase().as_str())
}
/// "Unmute" is there for somebody muted; "Mute" can be a switch that is on.
fn is_on(name: &str, switch: Option<bool>) -> bool {
    let n = name.to_lowercase();
    n.starts_with("un") || n.starts_with("turn on") || switch == Some(true)
}
/// "Quiet corner / The Book Club"
fn place(s: &str) -> Option<(String, String)> {
    s.rsplit_once(" / ").filter(|_| s.len() < 300).map(|(a, b)| (a.trim().into(), b.trim().into())).filter(|(a, b): &(String, String)| !a.is_empty() && !b.is_empty())
}
/// What the channel's row in the list says.
#[derive(Debug, PartialEq, Default)]
struct Row {
    /// At most three names, and how many people there are.
    who: Vec<String>,
    all: usize,
    /// How long somebody has been there, in seconds.
    secs: Option<i64>,
}
/// "Lounge (voice channel), Riya, Aarav, Kabir, and 2 others, 5 of 10 users, call duration 2 hours, 1 second"
fn row(label: &str, channel: &str) -> Option<Row> {
    let rest = label.strip_prefix(channel)?.strip_prefix(" (voice channel)")?;
    let (names, time) = rest.split_once("call duration ").map_or((rest, None), |(a, b)| (a, Some(b)));
    let number = |s: &str, end: &[&str]| end.iter().find_map(|e| s.strip_suffix(e)).and_then(|n| n.trim().parse::<usize>().ok());
    let (mut who, mut others, mut all) = (vec![], 0, 0);
    for s in names.split(", ").map(|s| s.trim().trim_end_matches(',')).filter(|s| !s.is_empty()) {
        if let Some(n) = s.strip_prefix("and ").and_then(|s| number(s, &["others", "other"])) {
            others = n;
        } else if let Some(n) = s.strip_suffix(" users").and_then(|s| s.split_once(" of ")).and_then(|n| n.0.parse().ok()) {
            all = n;
        } else if s != "unread" && number(s, &["mentions", "mention"]).is_none() {
            who.push(clean(s));
        }
    }
    let secs = time.map(|t| {
        t.split(", ").map_while(|s| s.split_once(' ')).map_while(|(n, unit)| {
            let n: i64 = n.parse().ok()?;
            let k = [("day", 86_400), ("hour", 3600), ("minute", 60), ("second", 1)].into_iter().find(|k| unit.starts_with(k.0))?.1;
            Some(n * k)
        }).sum()
    }).filter(|s| *s > 0);
    Some(Row { all: all.max(who.len() + others), who, secs })
}
/// Names come with signs that nobody sees, and not with the same ones everywhere.
fn clean(s: &str) -> String {
    let s: String = s.chars().filter(|c| !matches!(*c as u32, 0..=0x1f | 0x7f..=0x9f | 0xad | 0x34f | 0x61c | 0x115f | 0x1160 | 0x17b4 | 0x17b5 | 0x180b..=0x180f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0x3164 | 0xfe00..=0xfe0f | 0xfeff | 0xffa0)).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// The same person, whatever signs are around the letters. With `loose` one
/// name may go on longer than the other.
fn same(a: &str, b: &str, loose: bool) -> bool {
    let only = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (x, y) = (only(a), only(b));
    a == b || !x.is_empty() && (x == y || loose && x.chars().count().min(y.chars().count()) > 2 && (x.starts_with(&y) || y.starts_with(&x)))
}
/// "Riya, deafened and muted", also with more after it while she streams.
fn person(s: &str) -> Person {
    const WORDS: [&str; 11] = ["muted", "deafened", "and", "server", "streaming", "live", "sharing", "screen", "video", "camera", "on"];
    let (mut name, mut how) = (clean(s), String::new());
    while let Some((a, b)) = name.rsplit_once(", ").filter(|(_, b)| b.split(' ').all(|w| WORDS.contains(&w.to_lowercase().as_str()))) {
        how += b;
        name = a.to_string();
    }
    let how = how.to_lowercase();
    let deaf = how.contains("deafened");
    Person { name, mute: deaf || how.contains("muted"), deaf, you: false }
}
/// Who came and who went since the last look. Discord's list is empty for a
/// moment when it is drawn anew, so nobody is gone before they are missed twice.
fn moves(was: &mut Vec<String>, missed: &mut HashMap<String, u32>, now: &[String]) -> (Vec<String>, Vec<String>) {
    let joined: Vec<String> = now.iter().filter(|n| !was.contains(n)).cloned().collect();
    was.extend(joined.iter().cloned());
    missed.retain(|n, _| !now.contains(n));
    for n in was.iter().filter(|n| !now.contains(n)) {
        *missed.entry(n.clone()).or_default() += 1;
    }
    let left: Vec<String> = was.iter().filter(|n| missed.get(*n).is_some_and(|m| *m > 1)).cloned().collect();
    was.retain(|n| !left.contains(n));
    missed.retain(|n, _| !left.contains(n));
    (joined, left)
}
/// The small round pictures of the others under "Voice Connected": buttons
/// without a name, smaller than the others. Each is followed by a hidden text
/// with the name; all of those texts stand at the same place.
fn in_panel(v: &[(&str, bool, [i32; 4])], high: i32) -> Vec<Person> {
    v.iter().enumerate().filter(|(_, (name, button, [_, _, w, h]))| *button && name.is_empty() && (w - h).abs() <= 2 && *h > 6 && h * 100 < high * 88).filter_map(|(i, _)| {
        v[i + 1..].iter().take_while(|p| !p.1).find(|p| !clean(p.0).is_empty()).map(|t| person(t.0))
    }).collect()
}
/// Everybody that is known to be there, you last. The panel never lists you;
/// `tiles` are the names in the open call, which do.
fn together(panel: Option<&[Person]>, row: Option<&Row>, tiles: &[String], me: &mut Option<String>, hush: (bool, bool)) -> (Vec<Person>, usize) {
    let mut v = panel.unwrap_or_default().to_vec();
    if let Some(r) = row {
        // The list and the pictures have the plain name, so that is used. Where
        // everybody is listed, names that only begin alike are one person too.
        let sure = r.all == v.len() + 1 && r.who.len() == r.all;
        for p in &mut v {
            if let Some(n) = r.who.iter().find(|n| same(n, &p.name, false)).or_else(|| r.who.iter().find(|n| sure && same(n, &p.name, true))) {
                p.name.clone_from(n);
            }
        }
        let more: Vec<&String> = r.who.iter().filter(|n| !v.iter().any(|p| p.name == **n)).collect();
        if let (Some(_), None, [one], true) = (panel, &me, &more[..], r.all == v.len() + 1) {
            *me = Some((*one).clone());
        }
        v.extend(more.into_iter().filter(|n| me.as_ref() != Some(*n)).map(|n| Person { name: n.clone(), ..Person::default() }));
    }
    let all = row.map_or(0, |r| r.all);
    let new: Vec<&String> = tiles.iter().filter(|n| !v.iter().any(|p| same(&p.name, n, false)) && me.as_ref().is_none_or(|m| !same(m, n, false))).collect();
    if let (Some(_), None, [one]) = (panel, &me, &new[..]) {
        // Everybody else is in the panel.
        if all == 0 || all == v.len() + 1 {
            *me = Some((*one).clone());
        }
    } else {
        let room = all.saturating_sub(v.len() + 1);
        v.extend(new.into_iter().take(room).map(|n| Person { name: n.clone(), ..Person::default() }));
    }
    if me.is_some() || panel.is_some() && row.is_none_or(|r| r.all > v.len()) {
        v.push(Person { name: me.clone().unwrap_or("You".into()), mute: hush.0, deaf: hush.1, you: true });
    }
    (v.clone(), all.saturating_sub(v.len()))
}
/// The large pictures of people in the open call.
fn tiles(h: &Hand, window: isize) -> Vec<hand::Part> {
    let mut v = h.window(window).and_then(|w| h.parts(&w, &[hand::IMAGE])).unwrap_or_default();
    v.retain(|p| !clean(&p.name).is_empty() && p.at[2] >= 48 && (p.at[2] - p.at[3]).abs() <= 3);
    v
}
fn face_file(name: &str) -> std::path::PathBuf {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    crate::data_dir().join("pals").join(format!("{:x}.pix", h.finish()))
}
fn save_face(name: &str, p: &Pix) {
    let f = face_file(name);
    let dir = f.parent().expect("has a folder");
    let _ = std::fs::create_dir_all(dir);
    // Not for ever: people of large servers come and go.
    if std::fs::read_dir(dir).is_ok_and(|d| d.count() > 200) {
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(f, [&p.w.to_le_bytes()[..], &p.px].concat());
}
fn load_face(name: &str) -> Option<Pix> {
    let b = std::fs::read(face_file(name)).ok()?;
    let w = u32::from_le_bytes(b.get(..4)?.try_into().ok()?);
    (w > 0 && w < 400 && b.len() == 4 + (w * w * 4) as usize).then(|| Pix { w, h: w, px: b[4..].to_vec() })
}
/// A square out of a picture, or none when it is not all there or empty.
fn cut(p: &Pix, x: i32, y: i32, w: i32) -> Option<Pix> {
    if x < 0 || y < 0 || w < 1 || x + w > p.w as i32 || y + w > p.h as i32 {
        return None;
    }
    let px: Vec<u8> = (y..y + w).flat_map(|r| { let i = (r as usize * p.w as usize + x as usize) * 4; p.px[i..i + w as usize * 4].iter().copied() }).collect();
    let plain = px.chunks_exact(4).all(|q| q[..3] == px[..3]);
    (!plain).then_some(Pix { w: w as u32, h: w as u32, px })
}
fn call_file() -> std::path::PathBuf {
    crate::data_dir().join("call.txt")
}
impl Buttons {
    fn find(h: &Hand) -> Option<Self> {
        let mut seen = vec![];
        for window in system::windows_of(|id| exe_is_discord(id).is_some()) {
            let Ok(v) = h.window(window).and_then(|w| h.parts(&w, hand::BUTTONS)) else { continue };
            // The bar of an open call has buttons of the same name that go away with it.
            let get = |n| {
                let all: Vec<_> = v.iter().filter(|b| named(&b.name, n)).collect();
                all.iter().find(|b| hand::is_switch(&b.thing)).or(all.first()).map(|b| b.thing.clone())
            };
            if let (Some(mute), Some(deaf)) = (get(MUTE), get(DEAF)) {
                let leaves: Vec<_> = v.iter().filter(|b| named(&b.name, LEAVE)).collect();
                let near = leaves.iter().filter_map(|b| h.up_to(&b.thing, |s| named(s, DEAF)).map(|(n, e)| (n, e, b))).min_by_key(|x| x.0);
                let panel = near.as_ref().map(|(_, e, b)| (e.clone(), b.at[3]));
                let leave = near.as_ref().map(|x| x.2).or(leaves.first()).map(|b| b.thing.clone());
                let place = panel.as_ref().and_then(|p| h.parts(&p.0, &[]).ok()).and_then(|v| v.into_iter().find(|p| place(&p.name).is_some())).map(|p| p.thing);
                return Some(Self { window, mute, deaf, leave, place, panel });
            }
            seen.push(v.len());
        }
        log(&format!("discord: no mute button seen yet; buttons in its windows: {seen:?}"));
        None
    }
    /// Muted, deafened, and where.
    fn read(&self) -> Result<(bool, bool, (String, String))> {
        let on = |e| hand::state(e).map(|(n, s)| is_on(&n, s));
        let at = self.place.as_ref().map(hand::name).transpose()?.and_then(|s| place(&s)).unwrap_or_default();
        Ok((on(&self.mute)?, on(&self.deaf)?, at))
    }
}

struct State {
    hwnd: isize,
    hand: Option<Hand>,
    buttons: Option<Buttons>,
    /// How often they were looked for in this call, and when last.
    sought: (u32, Instant),
    at: (String, String),
    /// The channel in Discord's list, when it was last looked for, and who is there.
    row: Option<Thing>,
    row_at: Option<Instant>,
    people: (Vec<Person>, usize),
    /// The others of the last look, whether the panel told them, and who is
    /// missing since then.
    others: Option<(bool, Vec<String>)>,
    /// The names in the open call, and when they were read.
    tiles: Vec<String>,
    tiles_at: Option<Instant>,
    missed: HashMap<String, u32>,
    /// What you are called on this server.
    me: Option<String>,
    /// Since when somebody is in the channel.
    began: Option<i64>,
    /// Whose pictures are there, and whether they are of this call; when they
    /// were last looked for, and how often in vain.
    faces: HashMap<String, bool>,
    face_at: (Option<Instant>, u32),
    told_row: bool,
    /// The microphone was muted from here, so it is given back from here.
    mine: bool,
    /// Since when Windows knows of a call, and its sound.
    heard: Option<i64>,
    vol: f32,
    hush: (bool, bool),
    looked: Option<Instant>,
    /// Whether a process is Discord, by its number.
    who: HashMap<u32, bool>,
    told: Option<Call>,
}

pub fn run(hwnd: isize, rx: &Receiver<Do>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Of the version that had to be linked.
    let _ = std::fs::remove_file(crate::data_dir().join("discord.key"));
    let mut s = State { hwnd, hand: None, buttons: None, sought: (0, Instant::now()), at: Default::default(), row: None, row_at: None, people: (vec![], 0), others: None, tiles: vec![], tiles_at: None, missed: HashMap::new(), me: None, began: None, faces: HashMap::new(), face_at: (None, 0), told_row: false, mine: false, heard: None, vol: 1., hush: (false, false), looked: None, who: HashMap::new(), told: None };
    loop {
        match rx.recv_timeout(Duration::from_millis(if s.heard.is_some() { 1000 } else { 3000 })) {
            Ok(d) => newest(d, rx, |a, b| matches!((a, b), (Do::Volume(_), Do::Volume(_)))).into_iter().for_each(|d| s.act(d)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // The volume is pulled many times a second.
        if s.looked.is_none_or(|t| t.elapsed().as_millis() > 800) {
            s.looked = Some(Instant::now());
            s.listen();
        }
        s.tell();
    }
}

impl State {
    /// Discord's own streams, of microphones or of speakers.
    fn streams(&mut self, mic: bool) -> Result<Vec<(bool, ISimpleAudioVolume)>> {
        let (mut v, hwnd) = (vec![], self.hwnd);
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let all = e.EnumAudioEndpoints(if mic { eCapture } else { eRender }, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let Ok(m) = all.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
                let list = m.GetSessionEnumerator()?;
                for j in 0..list.GetCount()? {
                    let Ok(s) = list.GetSession(j).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                    let Ok(id) = s.GetProcessId() else { continue };
                    if *self.who.entry(id).or_insert_with(|| is_discord(hwnd, id)) {
                        v.push((s.GetState()? == AudioSessionStateActive, s.cast()?));
                    }
                }
            }
        }
        Ok(v)
    }
    fn listen(&mut self) {
        if !self.streams(true).unwrap_or_default().iter().any(|m| m.0) {
            if self.heard.take().is_some() && std::mem::take(&mut self.mine) {
                system::mute_mic(false);
            }
            (self.buttons, self.sought.0, self.at) = (None, 0, Default::default());
            self.elsewhere();
            self.faces.clear();
            // Numbers are used again for other programs.
            return self.who.clear();
        }
        self.heard.get_or_insert_with(now_ms);
        let out = self.streams(false).unwrap_or_default();
        self.hush = (system::mic_muted(), false);
        if let Some((_, v)) = out.iter().find(|o| o.0).or(out.first()) {
            unsafe {
                self.vol = v.GetMasterVolume().unwrap_or(1.);
                self.hush.1 = v.GetMute().is_ok_and(|m| m.as_bool());
            }
        }
        self.watch();
    }
    /// Nothing is known of the channel, except when it was seen before.
    fn elsewhere(&mut self) {
        (self.row, self.row_at, self.people, self.others, self.me) = (None, None, (vec![], 0), None, None);
        self.missed.clear();
        (self.tiles, self.tiles_at) = (vec![], None);
        self.faces.values_mut().for_each(|f| *f = false);
        self.face_at = (None, 0);
        let here = format!("{} / {}\t", self.at.0, self.at.1);
        self.began = std::fs::read_to_string(call_file()).ok().filter(|_| !self.at.0.is_empty()).and_then(|s| s.strip_prefix(&here)?.trim().parse().ok());
    }
    /// What Discord's window says. Its parts are looked for again when it has
    /// drawn itself anew, less and less often when there are none.
    fn watch(&mut self) {
        let mut now = self.buttons.as_ref().and_then(|b| b.read().ok());
        let (n, at) = self.sought;
        if now.is_none() && (n == 0 || at.elapsed().as_secs() >= u64::from(n.min(20))) {
            self.sought = (n + 1, Instant::now());
            if self.hand.is_none() {
                self.hand = Hand::new().inspect_err(|e| log(&format!("discord: {e}"))).ok();
            }
            self.buttons = self.hand.as_ref().and_then(Buttons::find);
            now = self.buttons.as_ref().and_then(|b| b.read().ok());
            if let Some(h) = &now {
                log(&format!("discord: its buttons are found, try {}; leave {}, channel {}", n + 1, self.buttons.as_ref().is_some_and(|b| b.leave.is_some()), !h.2 .0.is_empty()));
                self.sought.0 = 0;
                // From now on Discord does the muting itself.
                if std::mem::take(&mut self.mine) {
                    if !h.0 {
                        self.press(|b| Some(&b.mute));
                        now = self.buttons.as_ref().and_then(|b| b.read().ok());
                    }
                    system::mute_mic(false);
                }
            }
        }
        let Some((mute, deaf, at)) = now else {
            self.buttons = None;
            return;
        };
        self.hush = (mute, deaf);
        if at != self.at {
            self.at = at;
            self.elsewhere();
        }
        self.meet();
    }
    /// Who is there, and since when.
    fn meet(&mut self) {
        let (Some(h), Some(b), false) = (&self.hand, &self.buttons, self.at.0.is_empty()) else { return };
        let read = |e: &Thing, at: &str| hand::name(e).ok().and_then(|s| row(&s, at)).filter(|r| r.secs.is_some());
        let mut line = self.row.as_ref().and_then(|e| read(e, &self.at.0));
        // A row that was drawn anew may leave its old self behind.
        if self.row_at.is_none_or(|t| t.elapsed().as_secs() >= if line.is_none() { 4 } else { 10 }) {
            self.row_at = Some(Instant::now());
            line = None;
            self.row = None;
            // Other servers may have a channel of the same name.
            if system::title(b.window).contains(&self.at.1) {
                self.row = h.all(b.window, hand::ROWS).unwrap_or_default().into_iter().find(|(s, _)| row(s, &self.at.0).is_some_and(|r| r.secs.is_some())).map(|r| r.1);
                line = self.row.as_ref().and_then(|e| read(e, &self.at.0));
            }
        }
        let parts = b.panel.as_ref().map(|(e, high)| (h.parts(e, &[]).unwrap_or_default(), *high));
        // Whenever Discord draws this part anew, the old one goes silent.
        if parts.as_ref().is_some_and(|(v, _)| !v.iter().any(|p| named(&p.name, LEAVE))) {
            (self.buttons, self.sought.0, self.looked) = (None, 0, None);
            return;
        }
        let panel = parts.map(|(v, high)| {
            let v: Vec<_> = v.iter().filter(|p| p.kind == hand::BUTTON || p.kind == hand::TEXT).map(|p| (p.name.as_str(), p.kind == hand::BUTTON, p.at)).collect();
            in_panel(&v, high)
        });
        if let (Some(p), Some(l)) = (&panel, &line) {
            if !self.told_row && p.iter().any(|p| !l.who.contains(&p.name)) && l.who.len() == l.all {
                let signs = |s: &str| s.chars().map(|c| if c.is_alphanumeric() { "a".into() } else { format!("<{:x}>", c as u32) }).collect::<String>();
                log(&format!("discord: names differ: {:?} and {:?}", p.iter().map(|p| signs(&p.name)).collect::<Vec<_>>(), l.who.iter().map(|s| signs(s)).collect::<Vec<_>>()));
            }
        }
        if !self.told_row && (line.is_some() || panel.is_some()) {
            self.told_row = true;
            log(&format!("discord: {} others in the panel; the channel's row: {}", panel.as_ref().map_or(-1, |p| p.len() as i32), line.as_ref().map_or("not seen".into(), |r| format!("{} people, {} s", r.all, r.secs.unwrap_or(0)))));
        }
        // The words may be older than they are read, never younger. Much later
        // means that the channel was empty in between.
        if let Some(s) = line.as_ref().and_then(|r| r.secs) {
            let t = now_ms() - s * 1000;
            if self.began.is_none_or(|b| t < b - 1500 || t > b + 900_000) {
                self.began = Some(t);
                let _ = std::fs::write(call_file(), format!("{} / {}\t{t}", self.at.0, self.at.1));
            }
        }
        if panel.is_none() && line.is_none() {
            return;
        }
        // Who you are, and people for whom the panel has no room, stand in the open call.
        let short = self.me.is_none() || self.people.1 > 0;
        if short && self.tiles_at.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            self.tiles_at = Some(Instant::now());
            self.tiles = tiles(h, b.window).into_iter().map(|p| clean(&p.name)).collect();
            self.tiles.sort();
            self.tiles.dedup();
        }
        let now = together(panel.as_deref(), line.as_ref(), if short { &self.tiles } else { &[] }, &mut self.me, self.hush);
        // Each of the two lists is only compared with itself.
        let by_panel = panel.is_some();
        let here: Vec<String> = match &panel {
            // By the plain name, where the list has it.
            Some(p) => p.iter().map(|p| now.0.iter().find(|q| same(&p.name, &q.name, false)).map_or(&p.name, |q| &q.name).clone()).collect(),
            None if now.1 == 0 => now.0.iter().filter(|p| !p.you).map(|p| p.name.clone()).collect(),
            None => self.others.as_ref().map(|o| o.1.clone()).unwrap_or_default(),
        };
        match &mut self.others {
            Some((was, v)) if *was == by_panel => {
                let (joined, left) = moves(v, &mut self.missed, &here);
                if !joined.is_empty() || !left.is_empty() {
                    log(&format!("discord: {} joined, {} left", joined.len(), left.len()));
                    self.look_at_faces(&now.0);
                    post(self.hwnd, Msg::Moved { joined, left, channel: self.at.0.clone() });
                }
            }
            o => {
                *o = Some((by_panel, here));
                self.missed.clear();
            }
        }
        if now.0.len() != self.people.0.len() {
            self.face_at = (None, 0);
        }
        self.people = now;
        let v = self.people.0.clone();
        self.look_at_faces(&v);
    }
    /// Pictures of people are shown large in an open call; they are kept for
    /// later. Those seen in an earlier call come from the disk.
    fn look_at_faces(&mut self, v: &[Person]) {
        for p in v.iter().filter(|p| p.name != "You") {
            if !self.faces.contains_key(&p.name) {
                self.faces.insert(p.name.clone(), false);
                if let Some(x) = load_face(&p.name) {
                    post(self.hwnd, Msg::Logo(format!("{PAL}{}", p.name), x));
                }
            }
        }
        let wanted: Vec<&str> = v.iter().filter(|p| self.faces.get(&p.name) == Some(&false)).map(|p| p.name.as_str()).collect();
        let (at, n) = self.face_at;
        if wanted.is_empty() || at.is_some_and(|t| t.elapsed().as_secs() < (3u64 << n.min(4)).min(40)) {
            return;
        }
        self.face_at = (Some(Instant::now()), n + 1);
        let (Some(h), Some(b)) = (&self.hand, &self.buttons) else { return };
        let all = tiles(h, b.window);
        let best: Vec<_> = wanted.iter().filter_map(|n| all.iter().filter(|p| same(&p.name, n, false)).max_by_key(|p| p.at[2]).map(|p| (n.to_string(), p))).collect();
        if best.is_empty() {
            return;
        }
        let Some((x, y, pic)) = system::picture(b.window) else { return };
        for (n, p) in best {
            if let Some(f) = cut(&pic, p.at[0] - x, p.at[1] - y, p.at[2].min(p.at[3])) {
                save_face(&n, &f);
                self.faces.insert(n.clone(), true);
                post(self.hwnd, Msg::Logo(format!("{PAL}{n}"), f));
            }
        }
    }
    /// Presses one of them. False when it is not there.
    fn press(&mut self, which: impl Fn(&Buttons) -> Option<&Thing>) -> bool {
        // Discord may have drawn its buttons anew since the last look.
        let mut done = self.buttons.as_ref().and_then(&which).map(hand::press);
        if !matches!(done, Some(Ok(()))) && self.heard.is_some() {
            if self.hand.is_none() {
                self.hand = Hand::new().ok();
            }
            self.buttons = self.hand.as_ref().and_then(Buttons::find);
            done = self.buttons.as_ref().and_then(&which).map(hand::press);
        }
        match done {
            Some(Ok(())) => {}
            Some(Err(e)) => {
                log(&format!("discord: a button did not work: {e}"));
                return false;
            }
            None => return false,
        }
        // Discord needs a moment. Nothing else is asked until it is done.
        let was = self.hush;
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(40));
            match self.buttons.as_ref().and_then(|b| b.read().ok()) {
                Some((m, d, _)) if (m, d) != was => {
                    self.hush = (m, d);
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
        // The panel has already shown it; this makes sure that it is true.
        self.told = None;
        self.looked = Some(Instant::now());
        true
    }
    fn act(&mut self, d: Do) {
        match d {
            Do::Volume(v) => {
                self.vol = v;
                for (_, s) in self.streams(false).unwrap_or_default() {
                    let _ = unsafe { s.SetMasterVolume(v.clamp(0., 1.), std::ptr::null()) };
                }
            }
            Do::Mute if self.press(|b| Some(&b.mute)) => {}
            Do::Deafen if self.press(|b| Some(&b.deaf)) => {}
            // Where its buttons cannot be seen Windows does it: the microphone
            // for all programs, and the sound of Discord alone.
            Do::Mute => {
                self.mine = !self.hush.0;
                system::mute_mic(self.mine);
                (self.looked, self.told) = (None, None);
            }
            Do::Deafen => {
                let to = !self.hush.1;
                for (_, s) in self.streams(false).unwrap_or_default() {
                    let _ = unsafe { s.SetMute(to, std::ptr::null()) };
                }
                (self.looked, self.told) = (None, None);
            }
            Do::Leave => {
                self.press(|b| b.leave.as_ref());
            }
            Do::Show => {
                self.press(|b| b.place.as_ref());
                (self.row_at, self.looked, self.face_at) = (None, None, (None, 0));
            }
        }
    }
    fn tell(&mut self) {
        let now = self.heard.map(|heard| Call {
            since: self.began.unwrap_or(heard),
            channel: self.at.0.clone(),
            server: self.at.1.clone(),
            people: self.people.0.clone(),
            others: self.people.1,
            mute: self.hush.0,
            deaf: self.hush.1,
            vol: self.vol,
            leave: self.buttons.as_ref().is_some_and(|b| b.leave.is_some()),
        });
        if now != self.told {
            self.told.clone_from(&now);
            post(self.hwnd, Msg::Call(now));
        }
    }
}
fn exe_is_discord(id: u32) -> Option<std::path::PathBuf> {
    system::exe(id).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("discord")))
}
fn is_discord(hwnd: isize, id: u32) -> bool {
    let Some(p) = exe_is_discord(id) else { return false };
    if let Ok(x) = system::shown(&p.to_string_lossy(), 64, true) {
        post(hwnd, Msg::Logo(ICON.into(), x));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::*;
    #[test]
    fn its_buttons_tell_who_is_muted() {
        assert!(is_on("Unmute", None) && is_on("Mute", Some(true)) && is_on("Turn On Microphone", Some(false)) && is_on("Undeafen", Some(false)));
        assert!(!is_on("Mute", Some(false)) && !is_on("Mute", None) && !is_on("Turn Off Microphone", None) && !is_on("Deafen", None));
        assert!(named("Mute", MUTE) && named(" Disconnect ", LEAVE) && !named("Mute Riya", MUTE) && !named("Server Mute", MUTE));
    }
    #[test]
    fn its_labels_tell_where_and_who() {
        assert_eq!(place("Quiet corner / The Book Club"), Some(("Quiet corner".into(), "The Book Club".into())));
        assert!(place("Voice Connected").is_none() && place(" / ").is_none());
        let r = |s| row(s, "Lounge");
        let some = |who: &[&str], all, secs| Some(Row { who: who.iter().map(|s| s.to_string()).collect(), all, secs });
        assert_eq!(r("Lounge (voice channel), Riya, Aarav, Kabir, and 2 others, 5 of 10 users, call duration 471 hours, 39 minutes, 1 second"), some(&["Riya", "Aarav", "Kabir"], 5, Some(1_697_941)));
        assert_eq!(r("Lounge (voice channel), Riya, Aarav, call duration 2 days, 1 hour, Active activities in this channel: Chess"), some(&["Riya", "Aarav"], 2, Some(176_400)));
        assert_eq!(r("Lounge (voice channel), 1 mention, unread, Riya, and 1 other"), some(&["Riya"], 2, None));
        // The tab on top of the window; it has no time in it.
        assert_eq!(r("Lounge (voice channel), Connected, Live").unwrap().secs, None);
        assert!(r("Lounge 2 (voice channel), Riya").is_none() && r("Lounge (text channel)").is_none() && r("").is_none());
    }
    fn named_person(name: &str, mute: bool, deaf: bool, you: bool) -> Person {
        Person { name: name.into(), mute, deaf, you }
    }
    /// The places are those of a real Discord window.
    #[test]
    fn the_others_are_found_in_the_panel() {
        let v = [
            ("", true, [17, 636, 29, 29]), ("29 ms", false, [17, 631, 32, 17]), ("Disconnect", true, [250, 636, 29, 29]),
            ("", true, [18, 675, 22, 22]), ("NovaMoon, deafened", false, [18, 685, 111, 17]), ("", true, [43, 675, 21, 22]), ("Arjun, deafened", false, [18, 685, 94, 17]),
            ("", true, [68, 675, 22, 22]), ("M O O N ✨", false, [18, 685, 51, 17]), ("", true, [93, 675, 21, 22]), ("Isha, muted", false, [18, 685, 70, 17]),
            ("", true, [17, 705, 83, 29]), ("Turn On Camera", false, [17, 705, 87, 17]), ("Mute", true, [150, 756, 29, 29]), ("Unmute", false, [150, 753, 43, 17]),
        ];
        assert_eq!(in_panel(&v, 29), [named_person("NovaMoon", true, true, false), named_person("Arjun", true, true, false), named_person("M O O N ✨", false, false, false), named_person("Isha", true, false, false)]);
        assert_eq!(person("A, B, muted"), named_person("A, B", true, false, false));
        // While streaming, and with signs that cannot be seen.
        assert_eq!(person("\u{2068}NovaMoon\u{2069}, deafened, Live"), named_person("NovaMoon", true, true, false));
        assert_eq!(person("Riya, streaming"), named_person("Riya", false, false, false));
        assert_eq!((clean(" a\u{a0}b\u{200d} "), clean("नमस्ते 🎉")), ("a b".into(), "नमस्ते 🎉".into()));
    }
    #[test]
    fn everybody_is_counted_once() {
        let z = [named_person("Nova", true, false, false)];
        let r = |who: &[&str], all| Row { who: who.iter().map(|s| s.to_string()).collect(), all, secs: Some(1) };
        let mut me = None;
        // Before the server was open nobody said what you are called there.
        assert_eq!(together(Some(&z), None, &[], &mut me, (true, true)), (vec![z[0].clone(), named_person("You", true, true, true)], 0));
        assert_eq!(together(Some(&z), Some(&r(&["Nova", "mira"], 2)), &[], &mut me, (false, false)), (vec![z[0].clone(), named_person("mira", false, false, true)], 0));
        assert_eq!(me.as_deref(), Some("mira"));
        assert_eq!(together(Some(&z), None, &[], &mut me, (false, false)).0.len(), 2);
        let (v, n) = together(Some(&z), Some(&r(&["A", "B", "Nova"], 7)), &[], &mut me, (false, false));
        assert!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>() == ["Nova", "A", "B", "mira"] && n == 3);
        // One person, written in two ways.
        let (v, _) = together(Some(&[named_person("Nova | live", true, true, false)]), Some(&r(&["Nova", "mira"], 2)), &[], &mut None, (false, false));
        assert_eq!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Nova", "mira"]);
        assert!(same("Nova", "~nova~", false) && !same("Ria", "Riaan", false) && !same("🎉", "🔥", true));
        // Only the list, without the panel.
        let (v, n) = together(None, Some(&r(&["A", "B"], 2)), &[], &mut None, (false, false));
        assert!(v.len() == 2 && n == 0);
        // Four others in the panel, and your name only in the open call.
        let four: Vec<Person> = ["A", "B", "C", "D"].map(|n| named_person(n, true, false, false)).into();
        let tiles = ["A", "B", "C", "D", "mira"].map(String::from);
        let mut me = None;
        let (v, n) = together(Some(&four), Some(&r(&["A", "B", "C"], 5)), &tiles, &mut me, (false, false));
        assert!(v.len() == 5 && n == 0 && me.as_deref() == Some("mira") && v[3].mute);
        // More than the panel has room for.
        let more = ["A", "E", "F", "mira"].map(String::from);
        let (v, n) = together(Some(&four), Some(&r(&["A", "B", "C"], 8)), &more, &mut me, (false, false));
        assert!(v.len() == 7 && n == 1 && v[6].you);
    }
    #[test]
    fn coming_and_going_is_told_once() {
        let v = |s: &str| s.split(' ').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
        let (mut was, mut missed) = (v("a"), HashMap::new());
        let mut look = |s| { let (j, l) = moves(&mut was, &mut missed, &v(s)); (j.join(" "), l.join(" ")) };
        let told = |j: &str, l: &str| (j.to_string(), l.to_string());
        assert_eq!(look("a b"), told("b", ""));
        // Drawn anew: empty once, then as before.
        assert_eq!(look(""), told("", ""));
        assert_eq!(look("a b"), told("", ""));
        assert_eq!(look("b c"), told("c", ""));
        assert_eq!(look("b c"), told("", "a"));
        assert_eq!(look("a b c"), told("a", ""));
        assert_eq!(look("a"), told("", ""));
        assert_eq!(look("a"), told("", "b c"));
    }
    #[test]
    fn faces_are_cut_out_and_kept() {
        let p = Pix { w: 4, h: 3, px: (0..48).collect() };
        assert_eq!(cut(&p, 1, 1, 2).unwrap().px, [20, 21, 22, 23, 24, 25, 26, 27, 36, 37, 38, 39, 40, 41, 42, 43]);
        assert!(cut(&p, 3, 0, 2).is_none() && cut(&p, -1, 0, 2).is_none() && cut(&Pix { w: 2, h: 2, px: vec![0; 16] }, 0, 0, 2).is_none());
        save_face("Riya / x", &cut(&p, 0, 0, 3).unwrap());
        assert!(load_face("Riya / x").is_some_and(|f| f.w == 3) && load_face("nobody").is_none());
        let _ = std::fs::remove_dir_all(crate::data_dir().join("pals"));
    }
    /// Presses a real button in a real window.
    #[test]
    fn a_button_in_another_window_is_found_and_pressed() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let top = CreateWindowExW(Default::default(), w!("STATIC"), w!("d"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, None, None, None, None).unwrap();
            let b = CreateWindowExW(Default::default(), w!("BUTTON"), w!("Mute"), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_AUTOCHECKBOX as u32), 0, 0, 80, 20, Some(top), None, None, None).unwrap();
            tx.send((top.0 as isize, b.0 as isize)).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
        let (top, b) = rx.recv().unwrap();
        let h = Hand::new().unwrap();
        // The simulator cannot do this; Windows can.
        let Ok(v) = h.all(top, hand::BUTTONS) else { return println!("skipped: no UI Automation here") };
        let e = &v.iter().find(|x| named(&x.0, MUTE)).unwrap().1;
        hand::press(e).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(unsafe { SendMessageW(HWND(b as _), BM_GETCHECK, None, None) }.0, 1);
    }
}
