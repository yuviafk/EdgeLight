//! Calls in Discord. Windows tells when Discord listens to the microphone; the
//! rest is read from Discord's own window, and its own buttons are pressed.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::core::{Interface, Result};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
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
/// Whether the people of the call can be seen here now. Only then it is worth
/// finding out who talks.
pub static SHOWN: AtomicBool = AtomicBool::new(false);
/// What a picture of somebody is kept under, before the name.
pub const PAL: &str = "pal ";
/// Where the photos are. Those in "pals" were sometimes of somebody else.
const PEOPLE: &str = "people";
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
/// Muted and deafened. What Discord said last holds for the whole call, also while
/// a stream or another page hides its buttons. Windows knows only of its own
/// switches, so it is asked where Discord never said anything.
fn who_knows(discord: (bool, bool), windows: (bool, bool), said: bool) -> (bool, bool) {
    if said { discord } else { windows }
}
/// A stream that fills the screen has only a few buttons: one that mutes, but
/// none that deafens. Whoever can be heard is not deafened either.
fn half(v: &[(String, Option<bool>)], was: (bool, bool)) -> Option<(bool, bool)> {
    let on = v.iter().find(|b| named(&b.0, MUTE)).map(|b| is_on(&b.0, b.1))?;
    Some((on, was.1 && on))
}
/// How often a name must be missed before somebody is gone: for half a second,
/// however quick the looks are.
fn misses(pace: u64) -> u32 {
    (500 / pace.max(1)).max(1) as u32
}
/// The time between two looks, so that they take an eighth of it at most.
fn pace(cost: f32) -> u64 {
    // The longest is shorter than the 800 ms after which everything is looked
    // at, so that there is a quick look in between that measures again.
    ((cost * 8.) as u64).clamp(50, 700)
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
/// In a call with one person, or a few without a server, only a name stands under
/// "Voice Connected". It is found by its place: the next words below, which begin
/// where those do.
fn below_title(v: &[hand::Seen]) -> Option<usize> {
    let title = |s: &str| clean(s).eq_ignore_ascii_case("voice connected");
    let t = v.iter().find(|p| p.1 != hand::IMAGE && title(&p.0) && p.2[3] > 0)?.2;
    v.iter().enumerate().filter(|(_, (n, kind, at))| {
        !clean(n).is_empty() && !title(n) && ![MUTE, DEAF, LEAVE].iter().any(|w| named(n, w)) && *kind != hand::IMAGE && at[2] > 0
            && (at[0] - t[0]).abs() <= t[3] && at[1] * 2 > t[1] * 2 + t[3] && at[1] < t[1] + t[3] * 3
    }).min_by_key(|(_, p)| p.2[1]).map(|x| x.0)
}
/// Where that says the call is: the channel and the server, or only a name.
fn whereabouts(s: &str) -> (String, String) {
    place(s).unwrap_or_else(|| (clean(s).trim_start_matches('@').into(), String::new()))
}
/// Who the others are where no small pictures are listed: everybody in the open
/// call, or the one whose name the call has.
fn in_private(name: &str, tiles: &[String], me: Option<&str>) -> Vec<Person> {
    let others: Vec<&String> = tiles.iter().filter(|t| me.is_none_or(|m| !same(m, t, false))).collect();
    // Pictures of other people can be on view too. Only the open call has yours.
    let open = me.is_some_and(|m| tiles.iter().any(|t| same(m, t, false)));
    let group = open && others.iter().any(|t| !same(t, name, false));
    if group { others.into_iter().map(|t| person(t)).collect() } else { vec![person(name)] }
}
/// Your own name and picture, beside the button that mutes: everything in the same
/// line to the left of it.
fn myself(v: &[hand::Seen]) -> (Option<String>, Option<[i32; 4]>) {
    let Some(m) = v.iter().filter(|p| p.1 != hand::TEXT && named(&p.0, MUTE) && p.2[3] > 0).map(|p| p.2).max_by_key(|a| a[1]) else { return (None, None) };
    let mid = |a: &[i32; 4]| a[1] + a[3] / 2;
    let left: Vec<&hand::Seen> = v.iter().filter(|(_, _, at)| at[0] + at[2] <= m[0] + 2 && at[2] > 0 && (mid(at) - mid(&m)).abs() <= m[3] / 2).collect();
    let pic = left.iter().map(|p| p.2).filter(|at| (at[2] - at[3]).abs() <= 2 && at[2] * 10 > m[3] * 6 && at[2] < m[3] * 2).min_by_key(|at| (at[0], -at[2]));
    let name = left.iter().filter(|p| p.1 == hand::TEXT && pic.is_none_or(|q| p.2[0] >= q[0] + q[2] / 2)).map(|p| (p.2[1], clean(&p.0))).filter(|p| !p.1.is_empty()).min().map(|p| p.1);
    (name, pic)
}
/// What the picture of a server is kept under, like one of a person.
pub fn of_server(name: &str) -> String {
    format!("\u{1}{name}")
}
/// Whether the entry in the column of servers is this one.
fn is_server(entry: &str, name: &str) -> bool {
    let (e, n) = (clean(entry), clean(name));
    !n.is_empty() && (e == n || e.strip_suffix(&n).is_some_and(|s| s.ends_with(", ")))
}
/// Whether a red label of Discord lies over the picture.
fn labelled(p: &Pix) -> bool {
    p.px.chunks_exact(4).filter(|q| q[2] > 190 && q[1] < 80 && q[0] < 90).count() * 8 > p.px.len() / 4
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
fn moves(was: &mut Vec<String>, missed: &mut HashMap<String, u32>, now: &[String], need: u32) -> (Vec<String>, Vec<String>) {
    let joined: Vec<String> = now.iter().filter(|n| !was.contains(n)).cloned().collect();
    was.extend(joined.iter().cloned());
    missed.retain(|n, _| !now.contains(n));
    for n in was.iter().filter(|n| !now.contains(n)) {
        *missed.entry(n.clone()).or_default() += 1;
    }
    let left: Vec<String> = was.iter().filter(|n| missed.get(*n).is_some_and(|m| *m > need)).cloned().collect();
    was.retain(|n| !left.contains(n));
    missed.retain(|n, _| !left.contains(n));
    (joined, left)
}
/// Tells a voice from the noise of a room, by how loud the microphone is.
#[derive(Default)]
struct Voice {
    /// How loud it is when nobody speaks; it learns that slowly.
    floor: f32,
    /// When a voice was last heard.
    last: Option<Instant>,
    /// For the log: the loudest so far, how often it was asked, what was told.
    most: f32,
    asked: u32,
    told: u8,
}
impl Voice {
    fn hear(&mut self, peak: f32, now: Instant) -> bool {
        let peak = if peak.is_finite() { peak } else { 0. };
        (self.most, self.asked) = (self.most.max(peak), self.asked.saturating_add(1));
        let over = peak > (self.floor * 3.5).max(0.012);
        // Down at once and up slowly, so a long sentence is not taken for noise.
        self.floor = (self.floor + (peak - self.floor) * if peak < self.floor { 0.3 } else { 0.004 }).min(0.06);
        if over {
            self.last = Some(now);
        }
        // Between two words it is quiet for a moment.
        self.last.is_some_and(|t| now.saturating_duration_since(t).as_millis() < 420)
    }
    fn say(&mut self, mics: usize) -> Option<String> {
        let now = if self.last.is_some() { 1 } else if self.asked == 1200 { 2 } else { return None };
        if self.told & now != 0 {
            return None;
        }
        self.told |= now;
        Some(format!("discord: your voice: {}; loudest {:.3}, quiet {:.3}, {mics} meters", if now == 1 { "heard" } else { "not heard yet" }, self.most, self.floor))
    }
}
/// Who muted or deafened themselves since the last look, or the other way round.
fn changes(was: &[Person], now: &[Person]) -> Vec<(String, &'static str)> {
    now.iter().filter(|p| !p.you).filter_map(|p| {
        let o = was.iter().find(|o| o.name == p.name)?;
        // Who is deafened is muted too, and that is not told apart.
        let what = if o.deaf != p.deaf { if p.deaf { "deafened" } else { "undeafened" } } else if o.mute != p.mute { if p.mute { "muted" } else { "unmuted" } } else { return None };
        Some((p.name.clone(), what))
    }).collect()
}
/// The small round pictures of the others under "Voice Connected": buttons
/// without a name, smaller than the others. Each is followed by a hidden text
/// with the name; all of those texts stand at the same place.
fn in_panel(v: &[(&str, bool, [i32; 4])], high: i32) -> Vec<(Person, [i32; 4])> {
    v.iter().enumerate().filter(|(_, (name, button, [_, _, w, h]))| *button && name.is_empty() && (w - h).abs() <= 2 && *h > 6 && h * 100 < high * 88).filter_map(|(i, b)| {
        v[i + 1..].iter().take_while(|p| !p.1).find(|p| !clean(p.0).is_empty()).map(|t| (person(t.0), b.2))
    }).collect()
}
/// Whether there is a green ring around the small picture of somebody: Discord
/// draws one around whoever talks. A photo may be green too, but hardly all the
/// way round and not inside.
fn has_ring(p: &Pix, at: [i32; 4]) -> bool {
    // What screen readers are told about its place can be a little off.
    let near = at[2].min(at[3]) as f32 * 0.055;
    // The middle is where the circle is widest.
    (0..9).filter_map(|i| circle(p, at, near * (i % 3 - 1) as f32, near * (i / 3 - 1) as f32)).max_by_key(|c| (c.0, std::cmp::Reverse(c.1))).is_some_and(|c| c.1 < 16)
}
/// The outermost green circle in hundredths of the width, and how much of 24 is
/// green a little inside of it.
fn circle(p: &Pix, at: [i32; 4], dx: f32, dy: f32) -> Option<(i32, usize)> {
    let (cx, cy, w) = (at[0] as f32 + at[2] as f32 / 2. + dx, at[1] as f32 + at[3] as f32 / 2. + dy, at[2].min(at[3]) as f32);
    const N: usize = 24;
    let green = |rad: f32| {
        let all: Vec<[f32; 3]> = (0..N).filter_map(|i| {
            let (s, c) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
            let (x, y) = ((cx + rad * c - 0.5).round(), (cy + rad * s - 0.5).round());
            if x < 0. || y < 0. || x >= p.w as f32 || y >= p.h as f32 {
                return None;
            }
            let i = (y as usize * p.w as usize + x as usize) * 4;
            let [b, g, r] = [0, 1, 2].map(|k| f32::from(p.px[i + k]));
            (g > 80. && g > r + 32. && g > b + 14.).then_some([b, g, r])
        }).collect();
        let n = all.len().max(1) as f32;
        let mid = [0, 1, 2].map(|k| all.iter().map(|c| c[k]).sum::<f32>() / n);
        // One colour all around, which a photo is not.
        all.iter().filter(|c| (0..3).all(|k| (c[k] - mid[k]).abs() < 42.)).count()
    };
    let k = (30..=54).rev().step_by(3).find(|k| green(w * *k as f32 / 100.) >= N - 4)?;
    Some((k, green(w * k as f32 / 100. * 0.74)))
}
/// Everybody that is known to be there, you last. The panel never lists you;
/// `tiles` are the names in the open call, which do.
fn together(panel: Option<&[Person]>, row: Option<&Row>, tiles: &[String], me: &mut Option<String>, hush: (bool, bool)) -> (Vec<Person>, usize) {
    let mut v = panel.unwrap_or_default().to_vec();
    // Somebody who came a moment ago stands in one list before the other and was
    // taken for you then: the panel never has you, and a full list always does.
    if me.as_ref().is_some_and(|m| v.iter().any(|p| same(&p.name, m, false)) || row.is_some_and(|r| r.who.len() == r.all && !r.who.iter().any(|n| same(n, m, false)))) {
        *me = None;
    }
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
/// The names as they are shown, for the pictures in the panel: its people come
/// first in the call, in the same order.
fn who_could_talk(people: &[Person], at: Vec<[i32; 4]>) -> Vec<(String, [i32; 4])> {
    people.iter().zip(at).filter(|(p, _)| !p.mute).map(|(p, at)| (p.name.clone(), at)).collect()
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
    crate::data_dir().join(PEOPLE).join(format!("{:x}.pix", h.finish()))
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
/// Whether two pictures show the same; a ring or a letter may differ.
fn alike(a: &Pix, b: &Pix) -> bool {
    a.w == b.w && a.h == b.h && a.px.iter().zip(&b.px).map(|(x, y)| u64::from(x.abs_diff(*y))).sum::<u64>() < a.px.len() as u64 * 7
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
            if let (Some(mut mute), Some(deaf)) = (get(MUTE), get(DEAF)) {
                // The one beside the button that deafens: the other belongs to
                // the bar of the open call, which comes and goes.
                if let Some(at) = v.iter().find(|b| named(&b.name, DEAF) && b.at[3] > 0).map(|b| b.at) {
                    if let Some(b) = v.iter().filter(|b| named(&b.name, MUTE) && b.at[3] > 0).min_by_key(|b| (b.at[1] - at[1]).abs() * 4 + (b.at[0] - at[0]).abs()) {
                        mute = b.thing.clone();
                    }
                }
                let leaves: Vec<_> = v.iter().filter(|b| named(&b.name, LEAVE)).collect();
                let near = leaves.iter().filter_map(|b| h.up_to(&b.thing, |s| named(s, DEAF)).map(|(n, e)| (n, e, b))).min_by_key(|x| x.0);
                let panel = near.as_ref().map(|(_, e, b)| (e.clone(), b.at[3]));
                let leave = near.as_ref().map(|x| x.2).or(leaves.first()).map(|b| b.thing.clone());
                let place = panel.as_ref().and_then(|p| h.parts(&p.0, &[]).ok()).and_then(|mut v| {
                    let i = v.iter().position(|p| place(&p.name).is_some()).or_else(|| below_title(&hand::seen(&v)));
                    if i.is_none() {
                        // Only what kinds of things there are, no names.
                        log(&format!("discord: no place in the panel: {:?}", v.iter().take(24).map(|p| (p.kind.0 - 50_000, p.name.len(), p.at[2], p.at[3])).collect::<Vec<_>>()));
                    }
                    i.map(|i| v.swap_remove(i).thing)
                });
                return Some(Self { window, mute, deaf, leave, place, panel });
            }
            seen.push(v.len());
        }
        Self::missing(&seen);
        None
    }
    /// Told the first time, and then once in a while, as this can go on for long.
    fn missing(seen: &[usize]) {
        static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        let Ok(mut last) = LAST.lock() else { return };
        if last.is_none_or(|t| t.elapsed().as_secs() > 120) {
            *last = Some(Instant::now());
            log(&format!("discord: no mute button seen now; buttons in its windows: {seen:?}"));
        }
    }
    /// Muted, deafened, and where.
    fn read(&self) -> Result<(bool, bool, (String, String))> {
        let on = |e| hand::state(e).map(|(n, s)| is_on(&n, s));
        let at = self.place.as_ref().map(hand::name).transpose()?.map(|s| whereabouts(&s)).unwrap_or_default();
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
    /// Where its window was at the last press.
    stood: Option<(Instant, system::Place)>,
    /// Who was muted or deafened at the last look, as the panel tells it.
    how: Vec<Person>,
    /// What you are called on this server, and what it may be and for how many looks.
    me: Option<String>,
    guess: Option<(String, u32)>,
    /// Your name and where your picture is, as they stand at the lower left.
    own: (Option<String>, Option<[i32; 4]>),
    /// Whose small picture is shown until there is a better one, and the server
    /// whose picture is known.
    small: std::collections::HashSet<String>,
    crest: String,
    /// Since when somebody is in the channel.
    began: Option<i64>,
    /// Whose pictures are there, and whether they are of this call; when they
    /// were last looked for, and how often in vain.
    faces: HashMap<String, bool>,
    face_at: (Option<Instant>, u32),
    /// When the large ones were last looked at again: one may have had a sign on it.
    face_again: Option<Instant>,
    /// Pictures seen once, and where. When somebody comes or goes all of them move,
    /// so one counts only when it is the same at the same place a moment later.
    once: HashMap<String, ([i32; 4], Pix)>,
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
    /// Its window, as long as the call goes on, and what one look takes, in ms.
    window: Option<isize>,
    cost: f32,
    looks: u32,
    told_cost: bool,
    voice: Voice,
    /// Since when its window is open unseen, and when Discord was asked to open it.
    unseen: Option<Instant>,
    asked: Option<Instant>,
    /// Where all of their pictures are on the screen.
    spots_all: Vec<[i32; 4]>,
    /// The others under "Voice Connected" who could talk, and where on the screen.
    spots: Vec<(String, [i32; 4])>,
    /// How loud Discord's own sound is.
    meters: Vec<IAudioMeterInformation>,
    /// The same of the microphones it listens to.
    mics: Vec<IAudioMeterInformation>,
    loud: Option<Instant>,
    /// Pictures in a row without any ring, though there was sound.
    vain: u32,
    talking: Vec<String>,
    /// When their pictures were looked at, what that takes in ms, whether it
    /// does not work here, and whether that was logged.
    eye: (Option<Instant>, f32, u32, bool),
    /// Only asking helps.
    must_ask: bool,
    /// How often in a row nothing was heard of a call, and whether its window
    /// cannot be kept open.
    silent: u32,
    cannot: bool,
    /// When Discord last said itself whether you are muted.
    read_at: Option<Instant>,
    /// Since when the channel's name, or the panel, is missing.
    odd: Option<Instant>,
    no_panel: Option<Instant>,
    /// The part of the panel with the others alone, and what reading everything takes.
    few: Option<Thing>,
    full: f32,
    /// What the panel was like when everything was last read, and when.
    sign: (Option<u64>, Option<Instant>),
    /// The longest time in which nothing could be noticed, in ms, and when the
    /// last look ended.
    gap: (u128, Option<Instant>),
}

/// Every window of Discord that is open unseen is as it was before.
pub fn put_right() {
    system::keep_awake(false);
    let all = system::windows_of(|id| exe_is_discord(id).is_some());
    all.into_iter().filter(|w| system::is_unseen(*w)).for_each(|w| system::make_seen(w, !system::in_front(w)));
}
pub fn run(hwnd: isize, rx: &Receiver<Do>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Of the version that had to be linked.
    let _ = std::fs::remove_file(crate::data_dir().join("discord.key"));
    let _ = std::fs::remove_dir_all(crate::data_dir().join("pals"));
    let mut s = State { hwnd, hand: None, buttons: None, sought: (0, Instant::now()), at: Default::default(), row: None, row_at: None, people: (vec![], 0), others: None, tiles: vec![], tiles_at: None, missed: HashMap::new(), stood: None, how: vec![], me: None, guess: None, own: (None, None), small: Default::default(), crest: String::new(), began: None, faces: HashMap::new(), face_at: (None, 0), face_again: None, once: HashMap::new(), told_row: false, mine: false, heard: None, vol: 1., hush: (false, false), looked: None, who: HashMap::new(), told: None, window: None, cost: 5., looks: 0, told_cost: false, voice: Voice::default(), unseen: None, asked: None, must_ask: false, spots_all: vec![], spots: vec![], meters: vec![], mics: vec![], loud: None, vain: 0, talking: vec![], eye: (None, 15., 0, false), silent: 0, cannot: false, read_at: None, odd: None, no_panel: None, few: None, full: 40., sign: (None, None), gap: (0, None) };
    // In case this program was stopped in the middle of a call.
    put_right();
    loop {
        match rx.recv_timeout(Duration::from_millis(if s.heard.is_none() { 700 } else { pace(s.cost) })) {
            Ok(d) => newest(d, rx, |a, b| matches!((a, b), (Do::Volume(_), Do::Volume(_)))).into_iter().for_each(|d| s.act(d)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // The volume is pulled many times a second.
        if s.looked.is_none_or(|t| t.elapsed().as_millis() > 800) {
            s.looked = Some(Instant::now());
            s.listen();
            // What that took does not count, or there is no quick look before the next.
            s.looked = s.looked.map(|_| Instant::now());
        } else if s.heard.is_some() {
            // Who is there and who is muted, many times a second.
            let t = Instant::now();
            s.watch();
            // A look for pictures in between takes longer and does not count.
            s.cost += ((t.elapsed().as_secs_f32() * 1000.).min(60.) - s.cost) * 0.15;
            if !s.told_cost && s.buttons.is_some() {
                s.looks += 1;
                if s.looks == 50 || s.looks == 1500 {
                    s.told_cost = s.looks > 50;
                    log(&format!("discord: one look takes {:.1} ms, every {} ms; longest without one {} ms; everything takes {:.0} ms; only the others: {}", s.cost, pace(s.cost), s.gap.0, s.full, s.few.is_some()));
                }
            }
        }
        s.keep_open();
        s.hear_who();
        s.tell();
        if s.buttons.is_some() {
            s.gap = (s.gap.1.map_or(0, |t| t.elapsed().as_millis()).max(s.gap.0), Some(Instant::now()));
        } else {
            s.gap.1 = None;
        }
    }
}

impl State {
    /// Discord's own streams, of microphones or of speakers.
    /// How loud the microphones are that Discord uses now: what it gets from
    /// each, and each one itself, as not every driver tells both.
    fn open_mics(&mut self) -> Result<Vec<IAudioMeterInformation>> {
        let mut v = vec![];
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let all = e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let Ok(d) = all.Item(i) else { continue };
                let Ok(list) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|m| m.GetSessionEnumerator()) else { continue };
                let n = v.len();
                for j in 0..list.GetCount().unwrap_or(0) {
                    let Ok(s) = list.GetSession(j).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                    if s.GetState().is_ok_and(|s| s == AudioSessionStateActive) && s.GetProcessId().is_ok_and(|id| self.who.get(&id) == Some(&true)) {
                        v.extend(s.cast::<IAudioMeterInformation>());
                    }
                }
                if v.len() > n {
                    v.extend(d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None));
                }
            }
        }
        Ok(v)
    }
    fn streams(&mut self, mic: bool) -> Result<Vec<(bool, ISimpleAudioVolume)>> {
        let (mut v, hwnd) = (vec![], self.hwnd);
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let all = e.EnumAudioEndpoints(if mic { eCapture } else { eRender }, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let Ok(m) = all.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
                let Ok(list) = m.GetSessionEnumerator() else { continue };
                for j in 0..list.GetCount().unwrap_or(0) {
                    let Ok(s) = list.GetSession(j).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                    let Ok(id) = s.GetProcessId() else { continue };
                    if *self.who.entry(id).or_insert_with(|| is_discord(hwnd, id)) {
                        let (Ok(state), Ok(vol)) = (s.GetState(), s.cast()) else { continue };
                        v.push((state == AudioSessionStateActive, vol));
                    }
                }
            }
        }
        Ok(v)
    }
    /// Who talks right now. Discord tells it only with a ring around the picture,
    /// so it takes a look at those, and only while somebody can be heard.
    fn hear_who(&mut self) {
        let wanted = SHOWN.load(Relaxed) && !self.spots.is_empty() && self.buttons.is_some();
        if wanted && self.meters.iter().any(|m| unsafe { m.GetPeakValue() }.is_ok_and(|v| v > 0.002)) {
            self.loud = Some(Instant::now());
        }
        // Between two words it is quiet for a moment.
        let mut now = if !wanted || self.loud.is_none_or(|t| t.elapsed().as_millis() as u64 > (pace(self.cost) * 2).max(450)) {
            vec![]
        } else if self.eye.0.is_some_and(|t| t.elapsed().as_secs_f32() * 1000. < (self.eye.1 * 15.).max(160.)) {
            // Until the next look at least nobody who has muted or left.
            self.talking.iter().filter(|n| self.spots.iter().any(|s| s.0 == **n)).cloned().collect()
        } else {
            self.look_who()
        };
        // Your own voice comes from the microphone that Discord listens to.
        // shortcut: with push to talk it also shows when the key is not held.
        if let (Some(you), true, false) = (self.people.0.iter().find(|p| p.you).map(|p| p.name.clone()), SHOWN.load(Relaxed), self.hush.0 || self.hush.1) {
            let peak = self.mics.iter().filter_map(|m| unsafe { m.GetPeakValue() }.ok()).fold(0., f32::max);
            if self.voice.hear(peak, Instant::now()) {
                now.push(you);
            }
            if let Some(s) = self.voice.say(self.mics.len()) {
                log(&s);
            }
        } else {
            self.voice.last = None;
        }
        if now != self.talking {
            self.talking.clone_from(&now);
            post(self.hwnd, Msg::Talk(now));
        }
    }
    fn look_who(&mut self) -> Vec<String> {
        // Alone with one other person the sound says it all.
        let alone = self.people.1 == 0 && self.people.0.iter().filter(|p| !p.you && !p.mute).count() == 1;
        let only = || if let ([one], true) = (&self.spots[..], alone) { vec![one.0.clone()] } else { vec![] };
        let Some(w) = self.buttons.as_ref().map(|b| b.window).filter(|_| self.eye.2 < 5 && self.spots.iter().all(|s| s.1[2] > 0)) else { return only() };
        let edge = |f: fn(&[i32; 4]) -> i32, max: bool| { let v = self.spots.iter().map(|s| f(&s.1)); if max { v.max() } else { v.min() }.unwrap_or(0) };
        // Two pixels more, as the ring may stand out.
        let (x, y) = (edge(|a| a[0], false) - 2, edge(|a| a[1], false) - 2);
        let part = [x, y, edge(|a| a[0] + a[2], true) + 2 - x, edge(|a| a[1] + a[3], true) + 2 - y];
        let t = Instant::now();
        let p = system::part_of(w, Some(part)).map(|p| p.2).filter(|p| p.px.chunks_exact(4).any(|q| q != &p.px[..4]));
        let ms = t.elapsed().as_secs_f32() * 1000.;
        self.eye.0 = Some(Instant::now());
        self.eye.1 += (ms - self.eye.1) * 0.3;
        let Some(p) = p else {
            // Nothing in it. After a few times in this call it is left alone.
            self.eye.2 += 1;
            if self.eye.2 == 5 {
                log(&format!("discord: no picture of who talks; open unseen: {}", system::is_unseen(w)));
            }
            return only();
        };
        self.eye.2 = 0;
        let v: Vec<String> = self.spots.iter().filter(|s| has_ring(&p, [s.1[0] - x, s.1[1] - y, s.1[2], s.1[3]])).map(|s| s.0.clone()).collect();
        // Told once with a ring, and once when there is none for long.
        self.vain = if v.is_empty() { self.vain.saturating_add(1) } else { 0 };
        if !v.is_empty() && !self.eye.3 || self.vain == 50 {
            self.eye.3 |= !v.is_empty();
            log(&format!("discord: {} of {} have a ring, {} pictures without one; one takes {ms:.1} ms; open unseen: {}", v.len(), self.spots.len(), self.vain, system::is_unseen(w)));
        }
        v
    }
    /// Closed or made small, Discord stops telling who is there. During a call
    /// its window is then open where nobody sees it, until it is wanted again.
    fn keep_open(&mut self) {
        // A reply is being written in it, and that puts everything right itself.
        if crate::reply::BUSY.load(Relaxed) {
            return;
        }
        if let Some(b) = &self.buttons {
            self.window = Some(b.window);
        }
        if self.heard.is_none() {
            if let Some(w) = self.window.take() {
                system::make_seen(w, !system::in_front(w));
            }
            return;
        }
        if self.window.is_none() {
            // Closed before the call was noticed: its largest window.
            self.window = main_window();
        }
        let Some(w) = self.window else { return };
        if system::is_unseen(w) {
            // It comes to the front for a moment when something in it is pressed.
            let lately = |t: Option<Instant>, ms| t.is_some_and(|t| t.elapsed().as_millis() < ms);
            let ours = lately(self.stood.as_ref().map(|s| s.0), 1200) || lately(self.asked, 5000);
            if system::in_front(w) && !ours {
                system::make_seen(w, false);
                log("discord: opened by you, so it is seen again");
                self.eye.2 = 0;
            } else if let Some(t) = self.unseen {
                let ms = t.elapsed().as_millis();
                if self.buttons.is_some() {
                    log(&format!("discord: it tells again after {ms} ms, asked: {}", self.asked.is_some()));
                    self.unseen = None;
                } else if self.asked.is_none() && (self.must_ask || ms > 2500) {
                    // To itself it is still closed. Started once more, Discord
                    // opens the window that it has; that is not seen either.
                    self.must_ask = true;
                    self.asked = Some(Instant::now());
                    system::Place::of(w).hold(5000);
                    let done = exe_is_discord(system::owner(w)).map(|p| std::process::Command::new(p).spawn().is_ok());
                    log(&format!("discord: asked to open, {done:?}"));
                    self.sought = (0, Instant::now());
                }
            }
        } else if !system::is_away(w) {
            self.cannot = false;
        } else if !self.cannot {
            let done = system::open_unseen(w);
            log(&format!("discord: was put away; open unseen: {done}"));
            (self.unseen, self.asked, self.eye.2) = (done.then(Instant::now), None, 0);
            self.cannot = !done;
            (self.buttons, self.sought) = (None, (0, Instant::now()));
        }
    }
    fn listen(&mut self) {
        let on = match self.streams(true) {
            Ok(v) => v.iter().any(|m| m.0),
            // Windows did not answer: as it was.
            Err(_) => self.heard.is_some(),
        };
        // A call ends when that is heard twice, as another microphone may just be chosen.
        self.silent = if on { 0 } else { self.silent + 1 };
        if !on && self.heard.is_some() && self.silent < 2 {
            return self.watch();
        }
        if !on {
            if self.heard.take().is_some() {
                system::keep_awake(false);
                if std::mem::take(&mut self.mine) {
                    system::mute_mic(false);
                }
            }
            (self.buttons, self.sought.0, self.at, self.read_at) = (None, 0, Default::default(), None);
            self.elsewhere();
            self.faces.clear();
            self.once.clear();
            self.small.clear();
            self.crest.clear();
            self.meters.clear();
            self.mics.clear();
            self.eye.2 = 0;
            self.cannot = false;
            // Numbers are used again for other programs.
            return self.who.clear();
        }
        self.heard.get_or_insert_with(now_ms);
        // Before anything is asked of it.
        system::keep_awake(true);
        let out = self.streams(false).unwrap_or_default();
        self.meters = out.iter().filter(|o| o.0).filter_map(|o| o.1.cast().ok()).collect();
        self.mics = self.open_mics().unwrap_or_default();
        let mut windows = (system::mic_muted(), false);
        if let Some((_, v)) = out.iter().find(|o| o.0).or(out.first()) {
            unsafe {
                self.vol = v.GetMasterVolume().unwrap_or(1.);
                windows.1 = v.GetMute().is_ok_and(|m| m.as_bool());
            }
        }
        self.hush = who_knows(self.hush, windows, self.read_at.is_some());
        self.watch();
    }
    /// Nothing is known of the channel, except when it was seen before.
    fn elsewhere(&mut self) {
        (self.row, self.row_at, self.people, self.others, self.me) = (None, None, (vec![], 0), None, None);
        self.missed.clear();
        self.how.clear();
        self.spots.clear();
        self.spots_all.clear();
        self.few = None;
        (self.tiles, self.tiles_at) = (vec![], None);
        self.faces.values_mut().for_each(|f| *f = false);
        self.face_at = (None, 0);
        let here = format!("{} / {}\t", self.at.0, self.at.1);
        self.began = std::fs::read_to_string(call_file()).ok().filter(|_| !self.at.0.is_empty()).and_then(|s| s.strip_prefix(&here)?.trim().parse().ok());
    }
    /// What Discord's window says. Its parts are looked for again when it has
    /// drawn itself anew, less and less often when there are none.
    fn watch(&mut self) {
        if let (Some(h), Some((panel, _))) = (&self.hand, self.buttons.as_ref().and_then(|b| b.panel.as_ref())) {
            let sign = h.sign(self.few.as_ref().unwrap_or(panel)).ok();
            let same = sign.is_some() && sign == self.sign.0 && self.missed.is_empty();
            if same && self.sign.1.is_some_and(|t| t.elapsed().as_millis() < 600) {
                // You may have muted in Discord itself, which the others' part does not tell.
                if let Some((m, d, _)) = self.buttons.as_ref().and_then(|b| b.read().ok()) {
                    self.now_hushed((m, d), "its buttons");
                    return;
                }
            }
            if !same {
                self.few = None;
            }
            self.sign = (sign, Some(Instant::now()));
        }
        let t = Instant::now();
        self.look_at_all();
        self.full += (t.elapsed().as_secs_f32() * 1000. - self.full).min(60.) * 0.2;
        self.find_few();
    }
    /// Where the pictures of the others stand, as that is read much more quickly
    /// than the whole panel.
    fn find_few(&mut self) {
        let (Some(h), Some(b), None) = (&self.hand, &self.buttons, &self.few) else { return };
        let (Some((panel, _)), false) = (&b.panel, self.spots_all.is_empty()) else { return };
        let n = self.spots_all.len();
        let inside = |v: &[hand::Part]| v.iter().filter(|p| p.kind == hand::BUTTON && self.spots_all.contains(&p.at)).count() == n && v.iter().filter(|p| p.kind == hand::TEXT && !p.name.trim().is_empty()).count() >= n;
        let Some(mut e) = h.parts(panel, &[hand::BUTTON]).ok().and_then(|v| v.into_iter().find(|p| p.at == self.spots_all[0])).map(|p| p.thing) else { return };
        for _ in 0..5 {
            let Some(up) = h.around(&e) else { return };
            e = up;
            let Ok(v) = h.parts(&e, &[hand::BUTTON, hand::TEXT]) else { return };
            if inside(&v) {
                // No gain when it is the whole panel after all.
                if v.iter().any(|p| named(&p.name, DEAF)) {
                    return;
                }
                self.sign = (h.sign(&e).ok(), self.sign.1);
                self.few = Some(e);
                return;
            }
        }
    }
    fn now_hushed(&mut self, now: (bool, bool), by: &str) {
        if now != self.hush || self.read_at.is_none() {
            log(&format!("discord: muted {}, deafened {}, by {by}", now.0, now.1));
        }
        (self.hush, self.read_at) = (now, Some(Instant::now()));
    }
    /// Mutes with the one button that a stream has. False when it is not there.
    fn press_half(&mut self) -> bool {
        let Some(h) = &self.hand else { return false };
        let all = system::windows_of(|id| exe_is_discord(id).is_some()).into_iter().flat_map(|w| h.all(w, hand::BUTTONS).unwrap_or_default());
        let done = self.heard.is_some() && all.into_iter().find(|b| named(&b.0, MUTE)).is_some_and(|b| hand::press(&b.1).is_ok());
        if done {
            std::thread::sleep(Duration::from_millis(120));
            self.look_at_half();
            self.told = None;
        }
        done
    }
    fn look_at_half(&mut self) {
        // Windows has muted for Discord, which does not know of it.
        let Some(h) = self.hand.as_ref().filter(|_| !self.mine) else { return };
        for w in system::windows_of(|id| exe_is_discord(id).is_some()) {
            let v: Vec<_> = h.all(w, hand::BUTTONS).unwrap_or_default().into_iter().filter(|b| named(&b.0, MUTE)).filter_map(|b| hand::state(&b.1).ok()).collect();
            if let Some(now) = half(&v, self.hush) {
                self.now_hushed(now, "the stream's button");
                // It is there only for a moment, so it is looked for often.
                self.sought.0 = 1;
                return;
            }
        }
    }
    fn look_at_all(&mut self) {
        let mut now = self.buttons.as_ref().and_then(|b| b.read().ok());
        let (n, at) = self.sought;
        if now.is_none() && (n == 0 || at.elapsed().as_millis() >= u128::from(if n < 20 { 250u32 } else { 1000 })) {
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
                        self.press(|b| Some(&b.mute), true);
                        now = self.buttons.as_ref().and_then(|b| b.read().ok());
                    }
                    system::mute_mic(false);
                }
            }
        }
        let Some((mute, deaf, at)) = now else {
            self.buttons = None;
            if self.sought.1.elapsed().as_millis() < 20 {
                self.look_at_half();
            }
            return;
        };
        self.now_hushed((mute, deaf), "its buttons");
        // While Discord shows another page its words may be gone for a moment.
        if at.0.is_empty() && !self.at.0.is_empty() && self.odd.get_or_insert_with(Instant::now).elapsed().as_secs() < 6 {
            (self.buttons, self.sought) = (None, (1, Instant::now()));
            return;
        }
        self.odd = None;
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
        if self.row_at.is_none_or(|t| t.elapsed().as_secs() >= if line.is_none() { 6 } else { 30 }) {
            self.row_at = Some(Instant::now());
            line = None;
            self.row = None;
            // Other servers may have a channel of the same name.
            if !self.at.1.is_empty() && system::title(b.window).contains(&self.at.1) {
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
        let own = parts.as_ref().map_or((None, None), |(v, _)| myself(&hand::seen(v)));
        let panel = parts.map(|(v, high)| {
            let v: Vec<_> = v.iter().filter(|p| p.kind == hand::BUTTON || p.kind == hand::TEXT).map(|p| (p.name.as_str(), p.kind == hand::BUTTON, p.at)).collect();
            in_panel(&v, high)
        });
        let (panel, at): (Option<Vec<Person>>, Vec<[i32; 4]>) = match panel { Some(v) => { let (p, at) = v.into_iter().unzip(); (Some(p), at) } None => (None, vec![]) };
        self.spots_all.clone_from(&at);
        // A call without a server.
        let private = self.at.1.is_empty();
        if private && self.me.is_none() {
            self.me.clone_from(&own.0);
        }
        self.own = own;
        let mut at = at;
        let panel = panel.or(private.then(Vec::new)).map(|p| if private && p.is_empty() {
            // Without small pictures there is no ring either, only the sound.
            let p = in_private(&self.at.0, &self.tiles, self.me.as_deref());
            at = vec![[0; 4]; p.len()];
            p
        } else { p });
        if let (Some(p), Some(l)) = (&panel, &line) {
            if !self.told_row && p.iter().any(|p| !l.who.contains(&p.name)) && l.who.len() == l.all {
                let signs = |s: &str| s.chars().map(|c| if c.is_alphanumeric() { "a".into() } else { format!("<{:x}>", c as u32) }).collect::<String>();
                log(&format!("discord: names differ: {:?} and {:?}", p.iter().map(|p| signs(&p.name)).collect::<Vec<_>>(), l.who.iter().map(|s| signs(s)).collect::<Vec<_>>()));
            }
        }
        if !self.told_row && (line.is_some() || panel.is_some()) {
            self.told_row = true;
            log(&format!("discord: {}{} others in the panel; the channel's row: {}", if private { "without a server, " } else { "" }, panel.as_ref().map_or(-1, |p| p.len() as i32), line.as_ref().map_or("not seen".into(), |r| format!("{} people, {} s", r.all, r.secs.unwrap_or(0)))));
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
        let short = self.me.is_none() || self.people.1 > 0 || private;
        if short && self.tiles_at.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            self.tiles_at = Some(Instant::now());
            self.tiles = tiles(h, b.window).into_iter().map(|p| clean(&p.name)).collect();
            self.tiles.sort();
            self.tiles.dedup();
        }
        let mut me = self.me.clone();
        let now = together(panel.as_deref(), line.as_ref(), if short { &self.tiles } else { &[] }, &mut me, self.hush);
        // Kept only when it is the same for some looks in a row.
        self.guess = match (&me, self.guess.take()) {
            (Some(m), Some((g, n))) if g == *m => Some((g, n + 1)),
            (Some(m), _) => Some((m.clone(), 0)),
            _ => None,
        };
        if me.is_none() || self.guess.as_ref().is_some_and(|g| g.1 >= 4) {
            self.me = me;
        }
        // Each of the two lists is only compared with itself.
        let by_panel = panel.is_some();
        if by_panel {
            self.no_panel = None;
        }
        let here: Vec<String> = match &panel {
            // By the plain name, where the list has it.
            Some(p) => p.iter().map(|p| now.0.iter().find(|q| same(&p.name, &q.name, false)).map_or(&p.name, |q| &q.name).clone()).collect(),
            None if now.1 == 0 => now.0.iter().filter(|p| !p.you).map(|p| p.name.clone()).collect(),
            None => self.others.as_ref().map(|o| o.1.clone()).unwrap_or_default(),
        };
        let here_too = here.clone();
        self.spots = who_could_talk(&now.0, at);
        let mut faces = false;
        match &mut self.others {
            Some((was, v)) if *was == by_panel => {
                let (joined, left) = moves(v, &mut self.missed, &here, misses(pace(self.cost) + self.full as u64));
                if !joined.is_empty() || !left.is_empty() {
                    log(&format!("discord: {} joined, {} left", joined.len(), left.len()));
                    // The news first; a new face comes a moment later.
                    faces = true;
                    post(self.hwnd, Msg::Moved { joined, left, channel: if private { "the call".into() } else { self.at.0.clone() } });
                }
            }
            // The panel is away for a moment, and the other list may be older.
            Some((true, _)) if self.no_panel.get_or_insert_with(Instant::now).elapsed().as_secs() < 8 => {}
            o => {
                *o = Some((by_panel, here));
                self.missed.clear();
            }
        }
        if by_panel {
            let how: Vec<Person> = now.0.iter().filter(|p| here_too.contains(&p.name)).cloned().collect();
            for (name, what) in changes(&self.how, &how) {
                post(self.hwnd, Msg::Hushed(name, what));
            }
            // Who is missing for a moment is still compared when they are back.
            let gone = std::mem::replace(&mut self.how, how);
            let back: Vec<Person> = gone.into_iter().filter(|p| self.missed.contains_key(&p.name) && !here_too.contains(&p.name)).collect();
            self.how.extend(back);
        }
        if faces {
            self.look_at_faces(&now.0);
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
        for p in v {
            if !self.faces.contains_key(&p.name) {
                self.faces.insert(p.name.clone(), false);
                if let Some(x) = load_face(&p.name) {
                    post(self.hwnd, Msg::Logo(format!("{PAL}{}", p.name), x));
                }
            }
        }
        if self.face_again.is_none_or(|t| t.elapsed().as_secs() >= 60) {
            self.face_again = Some(Instant::now());
            self.faces.values_mut().for_each(|f| *f = false);
        }
        let wanted: Vec<String> = v.iter().filter(|p| self.faces.get(&p.name) == Some(&false)).map(|p| p.name.clone()).collect();
        let server = Some(self.at.1.clone()).filter(|s| !s.is_empty() && *s != self.crest);
        if let Some(x) = server.as_ref().filter(|s| !self.small.contains(&of_server(s))).and_then(|s| load_face(&of_server(s)).map(|x| (s, x))) {
            self.small.insert(of_server(x.0));
            post(self.hwnd, Msg::Logo(format!("{PAL}{}", of_server(x.0)), x.1));
        }
        let (at, n) = self.face_at;
        // A search or a chat that a reply opens may cover them.
        let wait = if !self.once.is_empty() && n < 8 { 700 } else { (3000u128 << n.min(4)).min(40_000) };
        if wanted.is_empty() && server.is_none() || at.is_some_and(|t| t.elapsed().as_millis() < wait) || crate::reply::BUSY.load(Relaxed) {
            return;
        }
        self.face_at = (Some(Instant::now()), n + 1);
        let (Some(h), Some(b)) = (&self.hand, &self.buttons) else { return };
        let w = b.window;
        let all = h.window(w).and_then(|e| h.parts(&e, &[hand::IMAGE, hand::LINK, hand::ROW, hand::LEAF])).unwrap_or_default();
        let square = |p: &&hand::Part, from: i32| p.at[2] >= from && (p.at[2] - p.at[3]).abs() <= 3;
        // Large in the open call, or beside the name in the list of chats.
        let large = |n: &str| all.iter().filter(|p| p.kind == hand::IMAGE && square(p, 48) && same(&clean(&p.name), n, false)).max_by_key(|p| p.at[2]).map(|p| p.at);
        let listed = |n: &str| {
            let row = all.iter().find(|p| p.kind != hand::IMAGE && p.name.contains("(direct message)") && same(&clean(p.name.split(" (direct message)").next().unwrap_or("").rsplit(", ").next().unwrap_or("")), n, false))?;
            all.iter().filter(|p| square(p, 24) && p.at[1] >= row.at[1] - 2 && p.at[1] + p.at[3] <= row.at[1] + row.at[3] + 2 && p.at[0] >= row.at[0] - 2 && p.at[0] < row.at[0] + row.at[2] / 3).max_by_key(|p| p.at[2]).map(|p| p.at)
        };
        let mut best: Vec<(String, [i32; 4], bool)> = wanted.iter().filter_map(|n| large(n).map(|at| (n.clone(), at, true)).or_else(|| listed(n).filter(|_| !self.small.contains(n)).map(|at| (n.clone(), at, false)))).collect();
        // The servers stand in a column at the very left.
        let (left, _) = system::corner(w);
        if let Some(s) = &server {
            if let Some(p) = all.iter().filter(|p| square(p, 30) && p.at[0] - left < p.at[2] * 2 && is_server(&p.name, s)).max_by_key(|p| p.at[2]) {
                best.push((of_server(s), p.at, true));
            }
        }
        // You, and the small pictures of the panel, until there is something better.
        let you = self.me.clone().unwrap_or("You".into());
        if let Some(at) = self.own.1.filter(|_| self.faces.get(&you) != Some(&true) && !self.small.contains(&you) && !best.iter().any(|x| x.0 == you)) {
            best.push((you, at, false));
        }
        for (n, at) in self.spots.iter().filter(|s| wanted.contains(&s.0) && !self.small.contains(&s.0) && !self.talking.contains(&s.0)) {
            if !best.iter().any(|x| x.0 == *n) {
                best.push((n.clone(), *at, false));
            }
        }
        if best.is_empty() {
            return;
        }
        let Some((x, y, pic)) = system::picture(w) else { return };
        let mut before = std::mem::take(&mut self.once);
        for (n, at, good) in best {
            let Some(f) = cut(&pic, at[0] - x, at[1] - y, at[2].min(at[3])) else { continue };
            let crest = server.as_ref().is_some_and(|s| n == of_server(s));
            if crest && labelled(&f) {
                // Covered by "NEW" for now.
                continue;
            }
            if !before.remove(&n).is_some_and(|(was, p)| was == at && alike(&p, &f)) {
                self.once.insert(n, (at, f));
                continue;
            }
            if good {
                save_face(&n, &f);
                if crest { self.crest.clone_from(&self.at.1) } else { self.faces.insert(n.clone(), true); }
            } else if load_face(&n).is_some() {
                continue;
            } else {
                self.small.insert(n.clone());
            }
            post(self.hwnd, Msg::Logo(format!("{PAL}{n}"), f));
        }
    }
    /// Discord comes to the front when something in it is pressed.
    fn stay_put(&mut self, stay: bool) {
        if !stay {
            system::let_go();
        }
        let Some(b) = self.buttons.as_ref().filter(|_| stay) else { return };
        // After a quick second press it may still be on its way back.
        let was = self.stood.take().filter(|(at, _)| at.elapsed().as_millis() < 900).map(|s| s.1);
        let was = was.unwrap_or_else(|| system::Place::of(b.window));
        self.stood = Some((Instant::now(), was.clone()));
        was.hold(900);
    }
    /// Presses one of them. False when it is not there.
    fn press(&mut self, which: impl Fn(&Buttons) -> Option<&Thing>, stay: bool) -> bool {
        self.stay_put(stay);
        // Discord may have drawn its buttons anew since the last look.
        let mut done = self.buttons.as_ref().and_then(&which).map(hand::press);
        if !matches!(done, Some(Ok(()))) && self.heard.is_some() {
            if self.hand.is_none() {
                self.hand = Hand::new().ok();
            }
            self.buttons = self.hand.as_ref().and_then(Buttons::find);
            self.stay_put(stay);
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
        for _ in 0..70 {
            std::thread::sleep(Duration::from_millis(15));
            match self.buttons.as_ref().and_then(|b| b.read().ok()) {
                Some((m, d, _)) if (m, d) != was => {
                    self.hush = (m, d);
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
        // The panel has already shown it; this makes sure that it is true, and
        // the next look reads everything.
        self.sign = (None, None);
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
            Do::Mute if self.press(|b| Some(&b.mute), true) || !self.mine && self.press_half() => {}
            Do::Deafen if self.press(|b| Some(&b.deaf), true) => {}
            // Where its buttons cannot be seen Windows does it: the microphone
            // for all programs, and the sound of Discord alone.
            Do::Mute => {
                self.mine = !self.hush.0;
                system::mute_mic(self.mine);
                self.read_at = None;
                (self.looked, self.told) = (None, None);
            }
            Do::Deafen => {
                let to = !self.hush.1;
                for (_, s) in self.streams(false).unwrap_or_default() {
                    let _ = unsafe { s.SetMute(to, std::ptr::null()) };
                }
                self.read_at = None;
                (self.looked, self.told) = (None, None);
            }
            Do::Leave => {
                self.press(|b| b.leave.as_ref(), true);
            }
            Do::Show => {
                if let Some(w) = self.window {
                    system::make_seen(w, false);
                }
                self.press(|b| b.place.as_ref(), false);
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
/// Its main window, also when that is closed or small.
pub fn main_window() -> Option<isize> {
    system::windows_of(|id| exe_is_discord(id).is_some()).into_iter().max_by_key(|w| system::area(*w))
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
        let found = in_panel(&v, 29);
        assert!(found.iter().all(|f| v.iter().any(|b| b.1 && b.2 == f.1)));
        assert_eq!(found.into_iter().map(|f| f.0).collect::<Vec<_>>(), [named_person("NovaMoon", true, true, false), named_person("Arjun", true, true, false), named_person("M O O N ✨", false, false, false), named_person("Isha", true, false, false)]);
        assert_eq!(person("A, B, muted"), named_person("A, B", true, false, false));
        // While streaming, and with signs that cannot be seen.
        assert_eq!(person("\u{2068}NovaMoon\u{2069}, deafened, Live"), named_person("NovaMoon", true, true, false));
        assert_eq!(person("Riya, streaming"), named_person("Riya", false, false, false));
        assert_eq!((clean(" a\u{a0}b\u{200d} "), clean("नमस्ते 🎉")), ("a b".into(), "नमस्ते 🎉".into()));
    }
    #[test]
    fn mutes_of_others_are_noticed() {
        let p = named_person;
        let was = [p("A", false, false, false), p("B", true, true, false), p("C", true, true, false), p("D", true, false, false), p("me", false, false, true)];
        let now = [p("A", true, true, false), p("B", false, false, false), p("C", true, false, false), p("D", false, false, false), p("New", true, false, false), p("me", true, false, true)];
        let told: Vec<_> = changes(&was, &now).into_iter().map(|(n, w)| format!("{n} {w}")).collect();
        assert_eq!(told, ["A deafened", "B undeafened", "C undeafened", "D unmuted"]);
        assert!(changes(&now, &now).is_empty() && changes(&[], &now).is_empty());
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
        // The ring goes to the name that is shown.
        let (v, _) = together(Some(&[named_person("A", true, false, false), named_person("Nova | live", false, false, false)]), Some(&r(&["Nova", "A", "mira"], 3)), &[], &mut None, (false, false));
        assert_eq!(who_could_talk(&v, vec![[1; 4], [2; 4]]), [("Nova".to_string(), [2; 4])]);
        // Theo came and was taken for you; once the lists agree you are there once.
        let mut me = Some("Theo".to_string());
        let (v, _) = together(Some(&z), Some(&r(&["Nova", "mira"], 2)), &[], &mut me, (true, true));
        assert!(v.len() == 2 && v[1] == named_person("mira", true, true, true) && me.as_deref() == Some("mira"));
        let mut me = Some("Nova".to_string());
        together(Some(&z), None, &[], &mut me, (false, false));
        assert!(me.is_none());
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
    fn a_call_without_a_server_has_people_too() {
        let p = |n: &str, kind, at| (n.to_string(), kind, at);
        // As the lower left of Discord is made, at 125 percent.
        let mut v = vec![
            p("Voice Connected", hand::BUTTON, [66, 795, 130, 20]), p("Voice Connected", hand::TEXT, [66, 795, 130, 20]),
            p("Riya", hand::LINK, [66, 816, 40, 16]), p("Riya", hand::TEXT, [66, 816, 40, 16]),
            p("Noise Suppression", hand::BUTTON, [280, 800, 36, 36]), p("Disconnect", hand::BUTTON, [318, 800, 36, 36]),
            p("Turn On Camera", hand::BUTTON, [20, 880, 100, 36]),
            p("", hand::BUTTON, [20, 944, 40, 40]), p("", hand::IMAGE, [20, 944, 40, 40]), p("mira", hand::TEXT, [70, 944, 40, 18]), p("Invisible", hand::TEXT, [70, 964, 60, 16]),
            p("Mute", hand::BUTTON, [190, 944, 40, 40]), p("Deafen", hand::BUTTON, [250, 944, 40, 40]),
        ];
        assert_eq!(below_title(&v), Some(2));
        assert_eq!(whereabouts(&v[2].0), ("Riya".into(), String::new()));
        assert_eq!(whereabouts("@Riya"), ("Riya".into(), String::new()));
        assert_eq!(whereabouts("Lounge / House"), ("Lounge".into(), "House".into()));
        assert_eq!(myself(&v), (Some("mira".into()), Some([20, 944, 40, 40])));
        // While it connects there is no such name.
        v.retain(|p| p.0 != "Riya");
        assert_eq!(below_title(&v), None);
        v.retain(|p| p.0 != "Mute");
        assert_eq!(myself(&v), (None, None));
        let names = |v: Vec<Person>| v.into_iter().map(|p| p.name).collect::<Vec<_>>().join(" ");
        let t = |s: &str| s.split(' ').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
        assert_eq!(names(in_private("Riya", &[], Some("mira"))), "Riya");
        assert_eq!(names(in_private("Riya", &t("Riya mira"), Some("mira"))), "Riya");
        assert_eq!(names(in_private("Riya", &t("Riya mira"), None)), "Riya");
        assert_eq!(names(in_private("Trip", &t("Aarav Riya mira"), Some("mira"))), "Aarav Riya");
        // Somebody's profile is open.
        assert_eq!(names(in_private("Riya", &t("Aarav"), Some("mira"))), "Riya");
        assert!(is_server("House", "House") && is_server("3 mentions, House", "House") && is_server("  House ", "House") && !is_server("Vintage House", "House"));
        // Both of you are then in the call.
        let mut me = Some("mira".to_string());
        let (v, n) = together(Some(&in_private("Riya", &[], me.as_deref())), None, &[], &mut me, (true, false));
        assert!(names(v.clone()) == "Riya mira" && n == 0 && v[1].you && v[1].mute);
        let red = |n: usize| Pix { w: 10, h: 10, px: (0..100).flat_map(|i| if i < n { [60, 55, 218, 255] } else { [90, 90, 90, 255] }).collect() };
        assert!(labelled(&red(30)) && !labelled(&red(9)));
    }
    #[test]
    fn the_ring_of_who_talks_is_told_from_green_photos() {
        let (ring, ground, face, leaf) = ([92, 150, 58, 255u8], [36, 33, 32, 255], [200, 190, 210, 255], [30, 190, 40, 255]);
        // Drawn as Discord does it, at every size of 75 to 250 percent.
        for w in [18, 22, 24, 28, 30, 36, 48, 60i32] {
            let draw = |out: [u8; 4], top: [u8; 4], low: [u8; 4]| {
                let (n, c) = (w + 10, (w + 10) as f32 / 2.);
                let px = (0..n * n).flat_map(|i| {
                    let (x, y) = ((i % n) as f32 + 0.5 - c, (i / n) as f32 + 0.5 - c);
                    let (d, rad) = (x.hypot(y), w as f32 / 2.);
                    if d > rad { ground } else if d > rad * 0.82 { out } else if y < 0. { top } else { low }
                }).collect();
                Pix { w: n as u32, h: n as u32, px }
            };
            let at = [5, 5, w, w];
            assert!(has_ring(&draw(ring, face, face), at) && has_ring(&draw(ring, face, leaf), at), "{w}");
            for p in [draw(face, face, face), draw(leaf, leaf, leaf), draw(ground, leaf, leaf)] {
                assert!(!has_ring(&p, at), "{w}");
            }
            // All green with a sign in the middle, as Discord's own pictures are.
            let mut p = draw(leaf, leaf, leaf);
            let (n, c) = (w + 10, (w + 10) / 2);
            for i in 0..n * n {
                if (i % n - c).abs() * 10 < w * 3 && (i / n - c).abs() * 10 < w * 2 {
                    p.px[i as usize * 4..][..4].copy_from_slice(&face);
                }
            }
            assert!(!has_ring(&p, at), "{w}");
            // Green below and something else above.
            let mut p = draw(leaf, leaf, leaf);
            let half = p.px.len() / 2;
            p.px[..half].chunks_exact_mut(4).for_each(|q| q.copy_from_slice(&face));
            assert!(!has_ring(&p, at), "{w}");
            // Partly outside of the picture.
            assert!(!has_ring(&draw(ring, face, face), [-w / 2, 5, w, w]) && !has_ring(&p, [900, 900, w, w]));
        }
    }
    #[test]
    fn your_voice_is_told_from_noise() {
        let (t, mut v) = (Instant::now(), Voice::default());
        let at = |i: u64| t + std::time::Duration::from_millis(i * 50);
        // A fan, for a minute.
        let fan = |i: u64| 0.02 + (i % 7) as f32 * 0.0015;
        let noisy = (0..1200).filter(|i| v.hear(fan(*i), at(*i))).count();
        assert!(noisy < 400 && !v.hear(fan(3), at(1201)), "{noisy}");
        // A sentence of ten seconds, with gaps between the words, over that fan.
        assert!((1202..1402).all(|i| v.hear(if i % 8 < 5 { 0.16 } else { fan(i) }, at(i))));
        assert!(!v.hear(fan(1), at(1420)));
        // A quiet room and a soft voice.
        let mut v = Voice::default();
        assert!(!v.hear(0.001, t) && v.hear(0.03, at(1)) && !v.hear(f32::NAN, at(20)));
    }
    #[test]
    fn a_photo_counts_only_when_it_stays() {
        let pic = |f: &dyn Fn(u32) -> u8| Pix { w: 40, h: 40, px: (0..40 * 40 * 4).map(f).collect() };
        let (a, moved) = (pic(&|i| (i % 251) as u8), pic(&|i| ((i + 800) % 251) as u8));
        assert!(alike(&a, &a) && !alike(&a, &moved));
        // A green ring around it while it talks is still the same photo.
        let ring = pic(&|i| if i % 160 < 6 { 90 } else { (i % 251) as u8 });
        assert!(alike(&a, &ring) && !alike(&a, &Pix { w: 20, h: 80, px: a.px.clone() }));
    }
    #[test]
    fn muted_stays_muted() {
        let (muted, open) = ((true, true), (false, false));
        // While you are deafened in Discord, Windows says that nothing is muted.
        assert!(who_knows(muted, open, true) == muted && who_knows(open, muted, true) == open);
        assert!(who_knows(muted, open, false) == open && who_knows(open, muted, false) == muted);
        // Over a stream there is only the one button, and it comes and goes.
        let b = |n: &str, on| (n.to_string(), on);
        assert_eq!(half(&[b("Turn On Camera", None), b("Unmute", None)], open), Some((true, false)));
        assert_eq!(half(&[b("Mute", Some(true))], muted), Some(muted));
        assert_eq!(half(&[b("Mute", Some(false))], muted), Some(open));
        assert_eq!(half(&[b("Share Your Screen", None)], muted), None);
    }
    #[test]
    fn looks_are_quick_but_cost_little() {
        assert!(pace(3.) == 50 && pace(13.7) == 109 && pace(500.) == 700);
        assert!(misses(100) == 5 && misses(1000) == 1);
    }
    #[test]
    fn a_window_is_opened_unseen_and_put_right() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let h = CreateWindowExW(Default::default(), w!("STATIC"), w!("d"), WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, None, None, None, None).unwrap();
            let (w, style) = (h.0 as isize, GetWindowLongPtrW(h, GWL_EXSTYLE));
            assert!(system::is_away(w) && !system::is_unseen(w));
            assert!(system::open_unseen(w) && system::is_unseen(w) && !system::is_away(w));
            let mut a = 9;
            GetLayeredWindowAttributes(h, None, Some(&mut a), None).unwrap();
            assert!(a == 0 && system::open_unseen(w));
            system::make_seen(w, true);
            assert!(system::is_away(w) && !system::is_unseen(w) && GetWindowLongPtrW(h, GWL_EXSTYLE) == style);
            // The same for one that was made small, which is then opened by hand.
            let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
            assert!(system::is_away(w) && system::open_unseen(w) && !system::is_away(w));
            system::make_seen(w, false);
            assert!(!system::is_away(w) && GetWindowLongPtrW(h, GWL_EXSTYLE) == style);
            system::make_seen(w, true);
            assert!(!system::is_away(w), "only what was changed here is put right");
            let _ = DestroyWindow(h);
        }
    }
    #[test]
    fn coming_and_going_is_told_once() {
        let v = |s: &str| s.split(' ').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
        let (mut was, mut missed) = (v("a"), HashMap::new());
        let mut look = |s| { let (j, l) = moves(&mut was, &mut missed, &v(s), 1); (j.join(" "), l.join(" ")) };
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
        let _ = std::fs::remove_dir_all(crate::data_dir().join(PEOPLE));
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
