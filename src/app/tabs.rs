//! Music with its words, the to-do list, the clipboard, the switches and the
//! running programs.
use super::*;
use crate::ear::{Bands, BANDS};
use crate::net::Lyrics;
use crate::system::{Ctl, Proc, States, SWITCHES};
use crate::worker::laptop;

pub const TABS: [(Tab, &str, &str); 8] = [
    (Tab::Music, MUSIC, "Music"), (Tab::Notes, BELL, "Notifications"), (Tab::Clock, CLOCK, "Clock"), (Tab::Calendar, CALENDAR, "Calendar"),
    (Tab::Todo, TODO, "Tasks"), (Tab::Clips, CLIPS, "Clipboard"), (Tab::Controls, SLIDERS, "Controls"), (Tab::Apps, PULSE, "Running apps"),
];
const TILES: [(Ctl, &str, &str); 12] = [
    (Ctl::Wifi, WIFI, "Wi-Fi"), (Ctl::Bluetooth, BLUETOOTH, "Bluetooth"), (Ctl::Mute, MUTE, "Mute"), (Ctl::Mic, MIC, "Mute mic"),
    (Ctl::Awake, CUP, "Awake"), (Ctl::Start, ROCKET, "Autostart"), (Ctl::Night, MOON, "Night"), (Ctl::Desktop, SCREEN, "Desktop"),
    (Ctl::Files, FOLDER, "Files"), (Ctl::Settings, GEAR, "Settings"), (Ctl::Lock, LOCK, "Lock"), (Ctl::Sleep, ZZZ, "Sleep"),
];

pub struct Tabs {
    pub todo: Vec<(bool, String)>,
    pub clips: Vec<Clip>,
    pub states: States,
    pub programs: Vec<Proc>,
    pub lyrics: Lyrics,
    /// The needle arm, in degrees away from the middle of the record.
    pub arm: Sp,
    /// How far the record has turned, how fast it turns, and when that was.
    turn: (f32, f32, Instant),
    /// The sound now, as bars.
    pub bars: Bands,
    /// Where the volume and brightness lines are, for the mouse.
    pub vol_at: (f32, f32),
    pub bright_at: (f32, f32),
    pub said: Option<(Instant, &'static str)>,
}
fn file() -> std::path::PathBuf {
    crate::data_dir().join("todo.txt")
}
impl Tabs {
    pub fn new() -> Self {
        let s = std::fs::read_to_string(file()).unwrap_or_default();
        let todo = s.lines().filter_map(|l| l.split_once('\t')).map(|(d, t)| (d == "1", t.to_string())).collect();
        Self { todo, clips: vec![], states: States::default(), programs: vec![], lyrics: Lyrics::Looking, arm: Sp { x: REST, v: 0., to: REST }, turn: (0., 0., Instant::now()), bars: [0.; BANDS], vol_at: (0., 1.), bright_at: (0., 1.), said: None }
    }
    /// Puts the needle back, so it comes down again when the music is shown.
    pub fn lift(&mut self) {
        self.arm = Sp { x: REST, v: 0., to: REST };
    }
    /// How far the record has turned by now. It gets up to speed and runs
    /// down like a heavy plate.
    fn spin(&mut self, playing: bool) -> f32 {
        let (deg, speed, was) = self.turn;
        let dt = was.elapsed().as_secs_f32().min(0.1);
        let speed = speed + (if playing { 80. } else { 0. } - speed) * (dt * 3.5).min(1.);
        self.turn = ((deg + speed * dt) % 360., speed, Instant::now());
        self.turn.0
    }
    /// Bars jump up at once and sink slowly.
    pub fn hear(&mut self, b: &Bands) {
        let quiet = b.iter().all(|x| *x == 0.);
        for (o, n) in self.bars.iter_mut().zip(b) {
            *o = if quiet { 0. } else { n.max(*o * 0.78) };
        }
    }
    fn save(&mut self) {
        // What is done goes to the end.
        self.todo.sort_by_key(|t| t.0);
        save(&file(), &self.todo.iter().map(|(d, t)| format!("{}\t{t}\n", u8::from(*d))).collect::<String>());
    }
}
/// Whole or not at all: a file half written would lose the list.
pub fn save(p: &std::path::Path, s: &str) {
    let new = p.with_extension("new");
    if let Err(e) = std::fs::write(&new, s).and_then(|()| std::fs::rename(&new, p)) {
        crate::log(&format!("saving {}: {e}", p.file_name().unwrap_or_default().to_string_lossy()));
    }
}

/// What the small pictures of copied ones are kept under.
pub const CLIP: &str = "clip ";
/// How many bytes copied pictures may take together.
const PICTURES: usize = 24 << 20;
#[derive(Clone, PartialEq, Debug)]
pub enum Clip {
    Text(String),
    /// A PNG file.
    Picture(std::sync::Arc<[u8]>),
}
impl Clip {
    pub fn key(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Self::Picture(b) = self else { return String::new() };
        let mut h = DefaultHasher::new();
        b.hash(&mut h);
        format!("{CLIP}{:x}", h.finish())
    }
    fn size(&self) -> usize {
        if let Self::Picture(b) = self { b.len() } else { 0 }
    }
    fn row(&self) -> f32 {
        if let Self::Picture(_) = self { 96. } else { 52. }
    }
}
/// The width and height a PNG file starts with.
fn size(b: &[u8]) -> (f32, f32) {
    let n = |i: usize| b.get(i..i + 4).map_or(1., |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]).max(1) as f32);
    (n(16), n(20))
}

impl App {
    pub fn clip(&mut self, c: Clip) {
        let v = &mut self.tabs.clips;
        v.retain(|x| *x != c);
        v.insert(0, c);
        v.truncate(20);
        // Pictures are only in memory, so the oldest make room; the newest always stays.
        let (mut sum, mut first) = (0, true);
        v.retain(|c| {
            sum += c.size();
            c.size() == 0 || std::mem::take(&mut first) || sum <= PICTURES
        });
    }
    fn flash(&mut self, s: &'static str) {
        self.tabs.said = Some((Instant::now(), s));
    }
    pub(super) fn flashing(&self) -> bool {
        self.tabs.said.is_some_and(|s| s.0.elapsed().as_millis() < 1600)
    }
    pub(super) fn add_todo(&mut self, s: &str) {
        let i = self.tabs.todo.iter().take_while(|t| !t.0).count();
        self.tabs.todo.insert(i, (false, s.split_whitespace().collect::<Vec<_>>().join(" ")));
        self.tabs.save();
    }
    /// Rows that do not fit, in pixels.
    pub(super) fn tabs_most(&self) -> f32 {
        let over = |n: usize, row: f32| (n as f32 * row - VIEW).max(0.);
        match self.tab {
            Tab::Todo => (self.tabs.todo.len() as f32 * 28. - TODOS).max(0.),
            Tab::Clips => (self.tabs.clips.iter().map(Clip::row).sum::<f32>() - VIEW).max(0.),
            Tab::Apps => over(self.tabs.programs.len(), 40.),
            Tab::Music => match &self.tabs.lyrics {
                Lyrics::Plain(l) => (l.len() as f32 * 20. - WORDS).max(0.),
                _ => 0.,
            },
            _ => 0.,
        }
    }

    pub(super) fn tabs_act(&mut self, a: Act) {
        match a {
            Act::TodoDo(i) if i < self.tabs.todo.len() => {
                self.tabs.todo[i].0 ^= true;
                self.tabs.save();
            }
            Act::TodoDel(i) if i < self.tabs.todo.len() => {
                self.tabs.todo.remove(i);
                self.tabs.save();
            }
            Act::TodoClear => {
                self.tabs.todo.retain(|t| !t.0);
                self.tabs.save();
            }
            Act::Clip(i) if i < self.tabs.clips.len() => {
                self.after.push(After::Copy(self.tabs.clips[i].clone()));
                self.flash("Copied");
            }
            Act::ClipDel(i) if i < self.tabs.clips.len() => {
                self.tabs.clips.remove(i);
            }
            Act::ClipClear => self.tabs.clips.clear(),
            Act::Press(c) => {
                let i = c as usize;
                let on = i < SWITCHES && self.tabs.states.on[i].unwrap_or(false);
                if i < SWITCHES && self.tabs.states.on[i].is_some() {
                    self.tabs.states.on[i] = Some(!on);
                }
                let _ = self.tx.send(Cmd::Press(c, on));
                if i >= SWITCHES {
                    self.go(Mode::Shut, 0.);
                }
            }
            Act::Quit(i) => {
                if let Some(p) = self.tabs.programs.get(i) {
                    let _ = self.tx.send(Cmd::Close(p.windows.clone()));
                    self.flash("Close requested");
                }
            }
            Act::Line(i) => {
                let at = match &self.tabs.lyrics {
                    Lyrics::Timed(l) => l.get(i).map(|l| l.0),
                    _ => None,
                };
                if let (Some(at), Some(s)) = (at, &mut self.song) {
                    s.at = at + 0.05;
                    self.song_seen = Instant::now();
                    let _ = self.tx.send(Cmd::Media("seek", f64::from(s.at)));
                }
            }
            _ => {}
        }
        self.scroll = self.scroll.min(self.most());
    }

    // ---- drawing

    /// A line with a knob; tells where it is.
    fn slider(g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32, k: f32, c: C, a: Act) -> (f32, f32) {
        g.fill(r(x, y - 1.5, w, 3.), 1.5, C::WHITE.a(0.18));
        g.fill(r(x, y - 1.5, w * k, 3.), 1.5, c);
        g.dot(x + w * k, y, 8., c.a(0.18));
        g.dot(x + w * k, y, 5.5, C::WHITE);
        hits.push((r(x - 7., y - 12., w + 14., 24.), a));
        (x, w)
    }
    pub(super) fn link(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, s: &str, w: f32, top: f32, a: Act) {
        let q = r(RIGHT - w, top + 8., w, 32.);
        g.text(s, q, 13., false, Al::Right, C::WHITE.a(if self.hot(&a) { 1. } else { 0.65 }));
        hits.push((q, a));
    }
    fn hint(g: &mut Gfx, s: &str, y: f32) {
        g.para(s, r(L, y, CW, 120.), 13., C::WHITE.a(0.76));
    }

    /// A record with the cover on its label. The needle comes down when the
    /// music starts and moves inwards with the song.
    fn deck(&mut self, g: &mut Gfx, top: f32, playing: bool, k: f32) {
        self.tabs.arm.to = if playing { FIRST + (LAST - FIRST) * k } else { REST };
        let deg = self.tabs.spin(playing);

        let (cx, cy, rad) = (L + 62., top + 98., 56.);
        let light = |a: f32| C(1., 1., 1., a);
        g.dot(cx + 1., cy + 3., rad + 1., C(0., 0., 0., 0.22));
        g.dot(cx, cy, rad, C(0.065, 0.062, 0.07, 1.));
        for i in 0..7 {
            let q = 29. + i as f32 * 3.7;
            g.ring(r(cx - q, cy - q, q * 2., q * 2.), q, light(if i % 3 == 0 { 0.1 } else { 0.05 }), 0.8);
        }
        shine(g, cx, cy, 27., rad);
        if !g.label("art", cx, cy, 25., deg) {
            g.dot(cx, cy, 25., self.accent);
            // Something on it that shows it turns.
            let (s, c) = deg.to_radians().sin_cos();
            g.line(&[(cx + c * 10., cy + s * 10.), (cx + c * 18., cy + s * 18.)], C(0.065, 0.062, 0.07, 0.6), 2.);
        }
        g.ring(r(cx - 25., cy - 25., 50., 50.), 25., C(0., 0., 0., 0.45), 1.);
        g.dot(cx, cy, 2.5, C(0.85, 0.85, 0.87, 1.));

        // The arm: 161.8 degrees points from its foot to the middle of the record.
        let (px, py) = (L + 184., top + 58.);
        let a = (161.8 - self.tabs.arm.x).to_radians();
        let at = |d: f32, side: f32| (px + a.cos() * d - a.sin() * side, py + a.sin() * d + a.cos() * side);
        // In the air its shadow is further away.
        let up = 2. + (self.tabs.arm.v.abs() * 0.12).min(5.);
        let tube = [at(-6., 0.), at(74., 0.), at(82., 0.6), at(98., 4.)];
        let head = [at(97., 3.5), at(112., 7.5)];
        let under = |v: &[(f32, f32)]| v.iter().map(|p| (p.0 + up * 0.5, p.1 + up)).collect::<Vec<_>>();
        g.line(&under(&tube), C(0., 0., 0., 0.28), 3.);
        g.line(&under(&head), C(0., 0., 0., 0.28), 6.);
        g.dot(px, py, 15., C(0.2, 0.195, 0.21, 1.));
        g.ring(r(px - 14.5, py - 14.5, 29., 29.), 14.5, light(0.16), 1.);
        let metal = C(0.8, 0.795, 0.79, 1.);
        g.line(&[at(-20., 0.), at(-13., 0.)], C(0.42, 0.415, 0.43, 1.), 10.);
        g.line(&tube, metal, 2.6);
        g.line(&head, C(0.3, 0.295, 0.31, 1.), 6.);
        g.line(&[at(103., 5.), at(110., 7.)], metal, 1.4);
        g.dot(px, py, 6., metal);
        g.dot(px, py, 2.5, C(0.3, 0.295, 0.31, 1.));
    }

    pub(super) fn music(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let Some(s) = self.song.clone() else {
            self.deck(g, top, false, 0.);
            Self::hint(g, "Play music in an app to see playback controls here.", top + 164.);
            g.icon(VOL, L + 8., top + 230., 16., C::WHITE.a(0.6), false);
            self.tabs.vol_at = Self::slider(g, hits, L + 26., top + 230., CW - 32., self.vol, C::WHITE.a(0.85), Act::Vol);
            return;
        };
        let at = at_now(&s, self.song_seen);
        let k = if s.len > 0. { (at / s.len).clamp(0., 1.) } else { 0. };
        self.deck(g, top, s.playing, k);
        let tone = |i: usize| self.cover.map_or(self.accent, |h| self.lit((h + (i * 3 / BANDS) as f32 * 38.) % 360., 0.5));
        let (mx, my) = (L + 174., top + 176.);
        g.text(&s.title, r(L, top + 158., 124., 20.), 14., true, Al::Left, C::WHITE);
        g.text(&s.artist, r(L, top + 177., 124., 17.), 12., false, Al::Left, C::WHITE.a(0.65));
        self.button(g, hits, PREV, mx - 32., my, Act::Prev, true, true);
        self.button(g, hits, NEXT, mx + 32., my, Act::Next, true, true);
        g.dot(mx, my, 16., tone(0).a(if self.hot(&Act::Toggle) { 0.8 } else { 1. }));
        g.icon(if s.playing { PAUSE } else { PLAY }, mx, my, 16., INK, true);
        hits.push((r(mx - 16., my - 16., 32., 32.), Act::Toggle));
        // The song's line is made of the sound itself: lows, mids and highs
        // from left to right, bright up to where the song is.
        let (y, kx) = (top + 216., L + CW * k);
        let step = CW / BANDS as f32;
        if self.look == Look::Flow {
            self.ribbon(g, y, kx, &tone);
        }
        for (i, b) in self.tabs.bars.iter().enumerate().filter(|_| self.look != Look::Flow) {
            let (x, h) = (L + i as f32 * step + 1., 3. + b * 25.);
            let q = r(x, y - h / 2., step - 2., h);
            g.fill(q, 2., tone(i).a(0.28));
            let w = (kx - x).clamp(0., q.w);
            if w > 0. {
                g.clip(r(x, q.y, w, h));
                g.fill(q, 2., tone(i));
                g.unclip();
            }
        }
        g.fill(r(kx - 1., y - 15., 2., 30.), 1., C::WHITE);
        g.dot(kx, y - 15., 3., C::WHITE);
        hits.push((r(L - 4., y - 17., CW + 8., 34.), Act::Seek));
        // The volume between how long it played and how long it is.
        let vy = top + 246.;
        g.text(&clock(at), r(L, vy - 9., 34., 18.), 11., false, Al::Left, C::WHITE.a(0.6));
        g.text(&clock(s.len), r(RIGHT - 34., vy - 9., 34., 18.), 11., false, Al::Right, C::WHITE.a(0.6));
        g.icon(VOL, L + 50., vy, 16., C::WHITE.a(0.6), false);
        self.tabs.vol_at = Self::slider(g, hits, L + 68., vy, CW - 112., self.vol, C::WHITE.a(0.85), Act::Vol);
        self.words(g, top, at, hits);
    }

    /// The same sound as one soft shape instead of bars.
    fn ribbon(&self, g: &Gfx, y: f32, kx: f32, tone: &dyn Fn(usize) -> C) {
        const N: usize = (BANDS - 1) * 4;
        let high = |i: usize| {
            let (a, k) = (i / 4, (i % 4) as f32 / 4.);
            let b = &self.tabs.bars;
            let k = k * k * (3. - 2. * k);
            2. + (b[a] * (1. - k) + b[(a + 1).min(BANDS - 1)] * k) * 13.
        };
        let x = |i: usize| L + CW * i as f32 / N as f32;
        let mut v: Vec<_> = (0..=N).map(|i| (x(i), y - high(i))).collect();
        v.extend((0..=N).rev().map(|i| (x(i), y + high(i))));
        // In slices, so the colour runs from lows to highs.
        const S: usize = 9;
        let w = CW / S as f32;
        for i in 0..S {
            let (a, b) = (tone(i / 3 * BANDS / 3), tone(((i / 3 + 1) * BANDS / 3).min(BANDS - 1)));
            let k = (i % 3) as f32 / 3.;
            let c = C(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k, 1.);
            let x0 = L + i as f32 * w;
            for (to, a) in [(w, 0.28), ((kx - x0).clamp(0., w), 1.)] {
                if to > 0. {
                    g.clip(r(x0, y - 16., to, 32.));
                    g.shape(&v, c.a(a));
                    g.unclip();
                }
            }
        }
    }

    /// The round look: a whole record, and the song runs around its edge.
    pub(super) fn round_music(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let (cx, cy) = PLATE;
        let song = self.song.clone();
        let deg = self.tabs.spin(song.as_ref().is_some_and(|s| s.playing));
        let light = |a: f32| C(1., 1., 1., a);
        g.dot(cx + 1., cy + 3., PLATE_R + 1., C(0., 0., 0., 0.22));
        g.dot(cx, cy, PLATE_R, VINYL);
        for i in 0..5 {
            let q = 48. + i as f32 * 5.5;
            g.ring(r(cx - q, cy - q, q * 2., q * 2.), q, light(if i % 2 == 0 { 0.09 } else { 0.05 }), 0.8);
        }
        shine(g, cx, cy, 42., PLATE_R);
        if !g.label("art", cx, cy, 40., deg) {
            g.dot(cx, cy, 40., self.accent);
        }
        g.ring(r(cx - 40., cy - 40., 80., 80.), 40., C(0., 0., 0., 0.45), 1.);
        let Some(s) = song else {
            return Self::hint(g, "Play music in an app to see playback controls here.", top + 268.);
        };
        let at = at_now(&s, self.song_seen);
        let k = if s.len > 0. { (at / s.len).clamp(0., 1.) } else { 0. };
        let tone = |i: usize| hsv((self.cover.unwrap_or(14.) + (i * 3 / BANDS) as f32 * 38.) % 360., 0.5, 1.);
        const N: usize = BANDS * 2;
        for i in 0..N {
            // Lows are on top; both sides go down to the highs.
            let b = if i < BANDS { i } else { N - 1 - i };
            let part = (i as f32 + 0.5) / N as f32;
            let (sn, cs) = turned(part).sin_cos();
            let (from, to) = (PLATE_R - 6., PLATE_R - 9. - self.tabs.bars[b] * 19.);
            g.line(&[(cx + cs * from, cy + sn * from), (cx + cs * to, cy + sn * to)], tone(b).a(if part <= k { 1. } else { 0.26 }), 3.2);
        }
        let (sn, cs) = turned(k).sin_cos();
        g.dot(cx + cs * PLATE_R, cy + sn * PLATE_R, 5., C(0., 0., 0., 0.5));
        g.dot(cx + cs * PLATE_R, cy + sn * PLATE_R, 4., light(1.));
        g.dot(cx, cy, 19., light(if self.hot(&Act::Toggle) { 0.85 } else { 0.96 }));
        g.icon(if s.playing { PAUSE } else { PLAY }, cx, cy, 18., VINYL, true);
        hits.push((r(cx - 22., cy - 22., 44., 44.), Act::Toggle));

        g.text(&s.title, r(L, top + 254., 156., 20.), 14., true, Al::Left, C::WHITE);
        g.text(&s.artist, r(L, top + 273., 156., 17.), 12., false, Al::Left, C::WHITE.a(0.65));
        self.button(g, hits, PREV, RIGHT - 46., top + 272., Act::Prev, true, true);
        self.button(g, hits, NEXT, RIGHT - 12., top + 272., Act::Next, true, true);
        let vy = top + 304.;
        g.text(&clock(at), r(L, vy - 9., 34., 18.), 11., false, Al::Left, C::WHITE.a(0.6));
        g.text(&clock(s.len), r(RIGHT - 34., vy - 9., 34., 18.), 11., false, Al::Right, C::WHITE.a(0.6));
        g.icon(VOL, L + 50., vy, 16., C::WHITE.a(0.6), false);
        self.tabs.vol_at = Self::slider(g, hits, L + 68., vy, CW - 112., self.vol, C::WHITE.a(0.85), Act::Vol);
        if let Lyrics::Timed(l) = &self.tabs.lyrics {
            let n = l.partition_point(|l| l.0 <= at + 0.1);
            for (i, y, size, a) in [(n.wrapping_sub(1), 318., 14., 1.), (n, 339., 12., 0.5)] {
                if let Some((_, s)) = l.get(i) {
                    g.text(if s.is_empty() { "♪" } else { s }, r(L, top + y, CW, 20.), size, size > 13., Al::Left, C::WHITE.a(a));
                }
            }
        }
    }

    fn words(&self, g: &mut Gfx, top: f32, at: f32, hits: &mut Vec<(R, Act)>) {
        let view = r(L, top + SONG, CW, WORDS);
        let say = |g: &mut Gfx, s: &str| Self::hint(g, s, view.y + 6.);
        match &self.tabs.lyrics {
            Lyrics::Looking => say(g, "Searching for lyrics…"),
            Lyrics::None => say(g, "No lyrics found for this track."),
            Lyrics::Offline => say(g, "Lyrics unavailable. Check your connection."),
            Lyrics::Plain(l) => {
                g.clip(view);
                for (i, s) in l.iter().enumerate() {
                    let y = view.y + i as f32 * 20. - self.scroll;
                    if y > view.y - 20. && y < view.y + view.h {
                        g.text(s, r(L, y, view.w, 20.), 13., false, Al::Left, C::WHITE.a(0.85));
                    }
                }
                g.unclip();
            }
            Lyrics::Timed(l) => {
                g.clip(view);
                let n = l.partition_point(|l| l.0 <= at + 0.1);
                // The line being sung stands still; the others move past it.
                let y0 = view.y + 28.;
                let mut row = |g: &mut Gfx, i: usize, y: f32, up: bool| {
                    let now = i + 1 == n;
                    let s = if l[i].1.is_empty() { "♪" } else { &l[i].1 };
                    let size = if now { 15. } else { 13. };
                    let h = g.measure(s, size, view.w - if now { 12. } else { 0. }) + if now { 8. } else { 6. };
                    let y = if up { y - h } else { y };
                    let far = (i as f32 + 1. - n as f32).abs();
                    let act = Act::Line(i);
                    let c = if now || self.hot(&act) { C::WHITE } else { C::WHITE.a((0.62 - far * 0.1).max(0.25)) };
                    g.wrap(s, r(L, y, view.w, h), size, now, c);
                    let hit = r(L, y.max(view.y), view.w, (y + h).min(view.y + view.h) - y.max(view.y));
                    if hit.h > 0. {
                        hits.push((hit, act));
                    }
                    if up { y } else { y + h }
                };
                let (mut y, from) = (y0, n.saturating_sub(1));
                for i in from..l.len() {
                    if y > view.y + view.h {
                        break;
                    }
                    y = row(g, i, y, false);
                }
                let mut y = y0;
                for i in (0..from).rev() {
                    if y < view.y {
                        break;
                    }
                    y = row(g, i, y, true);
                }
                g.unclip();
            }
        }
    }

    pub(super) fn todo(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let (n, done) = (self.tabs.todo.len(), self.tabs.todo.iter().filter(|t| t.0).count());
        if done > 0 {
            self.link(g, hits, "Clear done", 70., top, Act::TodoClear);
        }
        if n == 0 {
            Self::hint(g, "Type a task below and press Enter to add it.", top + LIST + 4.);
        }
        let view = r(L - 7., top + LIST - 4., CW + 13., TODOS);
        g.clip(view);
        for (i, (d, t)) in self.tabs.todo.iter().enumerate() {
            let y = view.y + i as f32 * 28. - self.scroll;
            if y < view.y - 1. || y + 28. > view.y + view.h + 1. {
                continue;
            }
            let (a, x) = (Act::TodoDo(i), Act::TodoDel(i));
            let hot = self.hot(&a) || self.hot(&x);
            if hot {
                g.fill(r(view.x, y + 1., view.w, 26.), 7., C::WHITE.a(0.07));
            }
            let b = r(L, y + 6., 16., 16.);
            if *d {
                g.fill(b, 5., self.accent);
                g.icon(CHECK, b.x + 8., b.y + 8., 12., INK, false);
            } else {
                g.ring(r(b.x + 0.75, b.y + 0.75, 14.5, 14.5), 4.5, C::WHITE.a(0.5), 1.5);
            }
            g.text(t, r(L + 25., y, CW - 25. - if hot { 24. } else { 0. }, 28.), 13., false, Al::Left, C::WHITE.a(if *d { 0.45 } else { 0.92 }));
            hits.push((r(view.x, y, view.w, 28.), a));
            if hot {
                self.button(g, hits, X, RIGHT - 9., y + 14., x, false, false);
            }
        }
        g.unclip();
        self.entry_at(g, hits, top + PH - 46., "Add a task");
    }
    /// The box at the foot of a tab.
    pub(super) fn entry_at(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, y: f32, hint: &str) {
        let f = r(L, y, CW, 34.);
        self.entry(g, hits, f, hint);
        self.field = r(f.x + 9. + self.nudge(), f.y + 4., f.w - 44., 26.);
    }

    pub(super) fn clips(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if self.tabs.clips.is_empty() {
            return Self::hint(g, "Copied text and pictures appear here until you close EdgeLight. Text from password managers is excluded.", top + LIST + 4.);
        }
        self.link(g, hits, "Clear", 40., top, Act::ClipClear);
        let view = r(L, top + LIST, CW, VIEW);
        g.clip(view);
        let mut next = view.y - self.scroll;
        for (i, c) in self.tabs.clips.iter().enumerate() {
            let q = r(L, next, CW, c.row() - 6.);
            next += c.row();
            if q.y + q.h <= view.y || q.y >= view.y + view.h {
                continue;
            }
            let (a, x) = (Act::Clip(i), Act::ClipDel(i));
            let hot = self.hot(&a) || self.hot(&x);
            g.fill(q, 9., if hot { self.accent.a(0.17) } else { C::WHITE.a(0.07) });
            match c {
                Clip::Text(s) => {
                    let short: String = s.trim().chars().take(100).collect();
                    let inner = r(q.x + 10., q.y + 5., CW - 20. - if hot { 22. } else { 0. }, 36.);
                    g.clip(inner);
                    g.para(&short, inner, 12., C::WHITE.a(0.9));
                    g.unclip();
                }
                Clip::Picture(b) => {
                    // Whole, as large as fits; only very long ones are cut.
                    let (w, h) = size(b);
                    let k = (138. / w).min(78. / h);
                    let p = r(q.x + 6., q.y + 6., (w * k).max(24.), (h * k).max(24.));
                    g.pic(&c.key(), r(p.x, q.y + (q.h - p.h) / 2., p.w, p.h), 5.);
                    let x = p.x + p.w + 10.;
                    let to = RIGHT - if hot { 30. } else { 6. } - x;
                    g.text("Picture", r(x, q.y + 27., to, 18.), 12., true, Al::Left, C::WHITE.a(0.9));
                    g.text(&format!("{w} × {h}"), r(x, q.y + 44., to, 16.), 11., false, Al::Left, C::WHITE.a(0.6));
                }
            }
            let y = q.y.max(view.y);
            hits.push((r(q.x, y, CW, (q.y + q.h).min(view.y + view.h) - y), a));
            if hot {
                self.button(g, hits, X, RIGHT - 16., q.y + q.h / 2., x, false, false);
            }
        }
        g.unclip();
    }

    pub(super) fn controls(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let look = LOOKS.iter().find(|l| l.0 == self.look).map_or("", |l| l.1);
        self.link(g, hits, &format!("Look: {look}"), 90., top, Act::NextLook);
        for (y, d, k, a) in [(top + 56., VOL, Some(self.vol), Act::Vol), (top + 86., SUN, self.tabs.states.bright, Act::Bright)] {
            g.icon(d, L + 8., y, 16., C::WHITE.a(0.8), false);
            let Some(k) = k else {
                g.text("Brightness unavailable", r(L + 26., y - 10., CW - 26., 20.), 12., false, Al::Left, C::WHITE.a(0.55));
                break;
            };
            g.text(&format!("{:.0}%", k * 100.), r(RIGHT - 36., y - 10., 36., 20.), 12., false, Al::Right, C::WHITE.a(0.65));
            let at = Self::slider(g, hits, L + 28., y, CW - 74., k, self.accent, a.clone());
            if a == Act::Vol { self.tabs.vol_at = at } else { self.tabs.bright_at = at }
        }
        let (tw, th) = ((CW - 12.) / 3., 49.);
        for (i, (c, d, name)) in TILES.into_iter().enumerate() {
            let q = r(L + (i % 3) as f32 * (tw + 6.), top + 108. + (i / 3) as f32 * (th + 5.), tw, th);
            let state = (i < SWITCHES).then(|| self.tabs.states.on[i]);
            let (on, there) = (state == Some(Some(true)), state != Some(None));
            let a = Act::Press(c);
            let hot = there && self.hot(&a);
            g.fill(q, 10., if on { self.accent } else { C::WHITE.a(if hot { 0.15 } else { 0.065 }) });
            g.ring(q, 10., if hot { self.accent.a(0.58) } else { C::WHITE.a(0.09) }, 1.);
            let ink = if on { INK } else { C::WHITE.a(if there { 0.92 } else { 0.35 }) };
            g.icon(d, q.x + tw / 2., q.y + 18., 18., ink, false);
            g.text(name, r(q.x + 1., q.y + 29., tw - 2., 16.), 11., false, Al::Mid, ink);
            if there {
                hits.push((q, a));
            }
        }
        for (i, (name, value, k)) in laptop().into_iter().enumerate() {
            let q = r(L + i as f32 * (tw + 6.), top + 324., tw, 32.);
            g.text(name.trim_end_matches(" used"), r(q.x, q.y, tw, 14.), 10., false, Al::Left, C::WHITE.a(0.6));
            g.text(value.trim_end_matches(" free"), r(q.x, q.y + 12., tw, 16.), 11., true, Al::Left, C::WHITE.a(0.9));
            Self::bar(g, q.x, q.y + 30., tw, k, C::WHITE.a(0.7));
        }
    }

    pub(super) fn apps(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let [_, (_, used, k), _] = laptop();
        g.text(&format!("{used} memory"), r(RIGHT - 100., top + 14., 100., 20.), 12., false, Al::Right, C::WHITE.a(if k > 0.85 { 0.95 } else { 0.6 }));
        if self.tabs.programs.is_empty() {
            return Self::hint(g, "Loading apps…", top + LIST + 4.);
        }
        let view = r(L - 4., top + LIST, CW + 8., VIEW);
        g.clip(view);
        let all = self.tabs.programs[0].mb.max(1) as f32;
        for (i, p) in self.tabs.programs.iter().enumerate() {
            let y = view.y + i as f32 * 40. - self.scroll;
            if y + 40. <= view.y || y >= view.y + view.h {
                continue;
            }
            let w = CW - 28.;
            g.text(&p.name, r(L, y + 4., w - 60., 20.), 13., false, Al::Left, C::WHITE.a(0.92));
            let size = if p.mb >= 1000 { format!("{:.1} GB", p.mb as f32 / 1024.) } else { format!("{} MB", p.mb) };
            g.text(&size, r(L + w - 60., y + 4., 60., 20.), 12., true, Al::Right, C::WHITE.a(0.8));
            Self::bar(g, L, y + 27., w, p.mb as f32 / all, if i == 0 { self.accent } else { C::WHITE.a(0.6) });
            if !p.windows.is_empty() && y >= view.y - 8. {
                self.button(g, hits, X, RIGHT - 9., y + 17., Act::Quit(i), false, false);
            }
        }
        g.unclip();
    }
}
/// The middle and the size of the record of the round look.
pub const PLATE: (f32, f32) = (L + CW / 2., CY - PH / 2. + 144.);
pub const PLATE_R: f32 = 102.;
/// Where on it a part of the song is, as an angle: once around from the top.
fn turned(k: f32) -> f32 {
    (k * 360. - 90.).to_radians()
}
/// The other way round, from a place beside the middle.
pub fn along(x: f32, y: f32) -> f32 {
    (y.atan2(x).to_degrees() + 90.).rem_euclid(360.) / 360.
}
/// The light on a record stands still while it turns.
fn shine(g: &Gfx, cx: f32, cy: f32, from: f32, to: f32) {
    for (at, wide, a) in [(-68f32, 26f32, 0.1), (-60., 10., 0.09), (112., 26., 0.07), (120., 10., 0.06)] {
        let arc = |q: f32| (0..9).map(move |i| (at + wide * i as f32 / 8.).to_radians().sin_cos()).map(move |(s, c)| (cx + c * q, cy + s * q));
        let mut v: Vec<_> = arc(from).collect();
        v.extend(arc(to - 1.).collect::<Vec<_>>().into_iter().rev());
        g.shape(&v, C(1., 1., 1., a));
    }
}

/// How high the part under the title is.
pub const VIEW: f32 = PH - LIST - 12.;
const TODOS: f32 = 10. * 28.;
/// Where the song's words begin, and how much of them shows.
const SONG: f32 = 264.;
/// Where the needle arm rests, beside the record.
const REST: f32 = 40.;
/// Degrees at which the needle is on the first groove, and on the last.
const FIRST: f32 = 27.2;
const LAST: f32 = 16.;
const WORDS: f32 = PH - SONG - 12.;

/// The colour people know an app by. Icons alone can mislead: many are white.
pub fn brand(app: &str) -> Option<C> {
    let a = app.to_lowercase();
    let c = [
        ("discord", 0x58_65F2u32), ("whatsapp", 0x25D366), ("telegram", 0x2AABEE), ("instagram", 0xE1306C), ("messenger", 0x0A7CFF), ("facebook", 0x1877F2),
        ("spotify", 0x1DB954), ("youtube", 0xFF3B30), ("gmail", 0xEA4335), ("outlook", 0x2B88D8), ("teams", 0x7B83EB), ("slack", 0xE01E5A), ("snapchat", 0xFFFC00),
        ("chrome", 0x4C8BF5), ("microsoft edge", 0x35C1F1), ("firefox", 0xFF7139), ("brave", 0xFB542B), ("steam", 0x66C0F4), ("epic games", 0xE6E6E6), ("roblox", 0xE6E6E6),
        ("claude", 0xD97757), ("github", 0xE6E6E6), ("visual studio code", 0x2F9CF0), ("reddit", 0xFF4500), ("twitch", 0x9146FF), ("linkedin", 0x3A8FE0), ("zoom", 0x4A8CFF),
    ].into_iter().find(|(n, _)| a.contains(n))?.1;
    let p = |s: u32| (c >> s & 255) as f32 / 255.;
    Some(C(p(16), p(8), p(0), 1.))
}
/// Dark ones get lighter, to be seen on the dark panel.
pub fn seen(c: C) -> C {
    let light = 0.3 * c.0 + 0.59 * c.1 + 0.11 * c.2;
    let k = ((0.42 - light) / (1. - light)).max(0.);
    C(c.0 + (1. - c.0) * k, c.1 + (1. - c.1) * k, c.2 + (1. - c.2) * k, 1.)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> (App, std::sync::mpsc::Receiver<Cmd>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut a = App::new(tx, true);
        a.tabs.todo.clear();
        (a, rx)
    }
    #[test]
    fn the_list_keeps_what_is_open_first() {
        let (mut a, _rx) = app();
        for s in ["one", "two\tx", "three"] {
            a.add_todo(s);
        }
        a.act(Act::TodoDo(0));
        a.add_todo("four");
        assert_eq!(a.tabs.todo.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["two x", "three", "four", "one"]);
        assert_eq!(Tabs::new().todo, a.tabs.todo);
        a.act(Act::TodoClear);
        a.act(Act::TodoDel(9));
        assert_eq!(a.tabs.todo.len(), 3);
    }
    #[test]
    fn the_song_can_be_moved_on_the_round_look() {
        for k in [0.01, 0.25, 0.5, 0.99] {
            let (s, c) = turned(k).sin_cos();
            assert!((along(c * 160., s * 160.) - k).abs() < 0.001);
        }
    }
    #[test]
    fn every_look_can_be_chosen_and_is_kept() {
        let (mut a, _rx) = app();
        let first = a.look;
        let mut seen = vec![];
        for _ in LOOKS {
            a.act(Act::NextLook);
            assert_eq!(app().0.look, a.look);
            assert!(!seen.contains(&a.look));
            seen.push(a.look);
        }
        assert_eq!(a.look, first);
    }
    #[test]
    fn the_needle_reaches_the_grooves() {
        // Foot and middle of the record as drawn, an arm of 112 bent by 7.5.
        let from_middle = |deg: f32| {
            let a = (161.8 - deg).to_radians();
            let (x, y) = (122. + a.cos() * 112. - a.sin() * 7.5, -40. + a.sin() * 112. + a.cos() * 7.5);
            (x * x + y * y).sqrt()
        };
        let (rest, first, last) = (from_middle(REST), from_middle(FIRST), from_middle(LAST));
        assert!(rest > 57. && (44. ..55.).contains(&first) && (26. ..34.).contains(&last), "{rest} {first} {last}");
    }
    #[test]
    fn the_closed_bar_does_not_grow() {
        let (mut a, _rx) = app();
        a.aim();
        let (w, h) = (a.w.to, a.h.to);
        a.notes = (0..9).map(|id| Note { id, app: "x".into(), aumid: "x".into(), site: String::new(), who: "x".into(), text: "x".into(), ms: 0 }).collect();
        a.aim();
        assert_eq!((w, h), (a.w.to, a.h.to));
    }
    #[test]
    fn copies_are_kept_once_and_not_for_ever() {
        let (mut a, _rx) = app();
        for i in 0..30 {
            a.clip(Clip::Text(format!("{}", i % 25)));
        }
        let text = |s: &str| Clip::Text(s.into());
        assert_eq!((a.tabs.clips.len(), &a.tabs.clips[0]), (20, &text("4")));
        assert_eq!(a.tabs.clips.iter().filter(|c| **c == text("4")).count(), 1);
        a.act(Act::Clip(1));
        assert!(a.after.contains(&After::Copy(text("3"))));
        // Pictures never take more than their share, but the newest stays.
        for (i, n) in [10, 10, 10, 30].into_iter().enumerate() {
            a.clip(Clip::Picture(vec![i as u8; n << 20].into()));
            let sizes: Vec<_> = a.tabs.clips.iter().map(|c| c.size() >> 20).filter(|n| *n > 0).collect();
            assert_eq!(sizes, [vec![10], vec![10, 10], vec![10, 10], vec![30]][i]);
        }
        assert!(a.tabs.clips.contains(&text("4")));
    }
    #[test]
    fn apps_have_their_own_colour() {
        let c = seen(brand("Discord").unwrap());
        assert!(c.2 > c.0 && c.2 > c.1, "Discord is blue");
        assert!(brand("WhatsApp Desktop").is_some() && brand("Notes").is_none());
        let black = seen(C(0., 0., 0., 1.));
        assert!(black.0 > 0.4);
    }
}
