//! The notch: a black shape that hangs from the middle of the top edge. It is
//! small on the desktop, a thin line over other programs, and grows to both
//! sides and down. It shows the same things as the panel at the side.
use super::call::{GREEN, RED};
use super::tabs::{brand, seen};
use super::widgets::{dots, sky, span, tenths, weekday, DAY, DAYS, MIN, MONTHS};
use super::*;
use crate::ear::BANDS;
use crate::net::Lyrics;
use crate::system::{Chan, Ctl, SWITCHES};
use crate::worker::{laptop, local_ms};

/// The room it is drawn in; the middle of its top is the middle of the screen's.
pub const NW: f32 = 480.;
pub const NH: f32 = 372.;
const MID: f32 = NW / 2.;
const WIDE: f32 = 384.;
/// The left side of the open panel, and its contents from `A` to `B`.
const X0: f32 = MID - WIDE / 2.;
const A: f32 = X0 + 16.;
const B: f32 = X0 + WIDE - 16.;
const N: f32 = B - A;
/// Where the row of icons ends.
const T: f32 = 36.;
pub(super) const REST: (f32, f32) = (128., 22.);
const LINE: (f32, f32) = (52., 2.5);
/// How quickly it opens and closes: the larger, the quicker. It is a spring that
/// never swings back, so it starts and ends softly and can turn round anywhere.
const OPENS: f32 = 21.;
const SHUTS: f32 = 25.;
/// How long a change of its size takes, in seconds.
const GROWS: f32 = 0.3;
/// Where the spring is after `dt` seconds, and how fast.
fn spring((x, v): (f32, f32), to: f32, w: f32, dt: f32) -> (f32, f32) {
    let (d, e) = (x - to, (-w * dt).exp());
    let t = (v + w * d) * dt;
    let (x, v) = (to + (d + t) * e, (v - w * t) * e);
    if (x - to).abs() < 0.0008 && v.abs() < 0.03 { (to, 0.) } else { (x.clamp(0., 1.), v) }
}
/// How far its shadow reaches.
const SHADOW: f32 = 30.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face {
    Focus,
    Timer,
    Watch,
    Clock,
}
const FACES: [(Face, &str, &str); 4] = [(Face::Focus, MOON, "Focus"), (Face::Timer, HOURGLASS, "Timer"), (Face::Watch, STOPWATCH, "Stopwatch"), (Face::Clock, CLOCK, "Clock")];

pub struct Notch {
    /// How far it is open, and how far from the line to the small notch. Time
    /// runs evenly in both; the curves come after, so it can turn round anywhere.
    p: f32,
    q: f32,
    /// How fast both change, per second.
    v: (f32, f32),
    /// Another program is in front.
    pub over: bool,
    /// The open size: from, to, and since when it changes.
    size: ((f32, f32), (f32, f32), Instant),
    /// The same for the small notch, which grows with what it shows.
    rest: ((f32, f32), (f32, f32), Instant),
    tint: (C, C, Instant),
    pub face: Face,
    month: bool,
    /// No words, two lines of them, or a whole page.
    pub verse: u8,
    /// The mouse has left and it will close.
    pub leaving: bool,
    /// What the keyboard is on.
    pub key: Option<Act>,
    /// What was open before some news was shown.
    back: Option<(Tab, bool, bool, bool)>,
    pub mixer: Vec<Chan>,
    /// Nobody has chosen a page yet.
    pub fresh: bool,
    pub level_at: (f32, f32),
}
impl Notch {
    pub fn new() -> Self {
        let dark = C(0.085, 0.095, 0.11, 1.);
        Self { p: 0., q: 1., v: (0., 0.), over: false, size: (REST, REST, Instant::now()), rest: (REST, REST, Instant::now()), tint: (dark, dark, Instant::now()), face: Face::Focus, month: false, verse: 0, leaving: false, key: None, back: None, mixer: vec![], fresh: true, level_at: (0., 1.) }
    }
    /// Goes at once to where it belongs, without moving.
    pub fn settle(&mut self, open: bool) {
        (self.p, self.q, self.v) = (f32::from(u8::from(open)), f32::from(u8::from(!self.over)), (0., 0.));
    }
}
fn soft(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
/// Width, height, how much the words are there, and how much the thin line,
/// when it is open by `p` and away from the line by `q`.
pub fn shape_at(p: f32, q: f32, rest: (f32, f32), open: (f32, f32)) -> (f32, f32, f32, f32) {
    let s = soft(q);
    let shut = (LINE.0 + (rest.0 - LINE.0) * s, LINE.1 + (rest.1 - LINE.1) * s);
    // The height comes a little after the width.
    let (kw, kh) = (p, p.powf(1.12));
    let thin = soft(1. - p / 0.24) * soft((80. - shut.0) / 28.);
    (shut.0 + (open.0 - shut.0) * kw, shut.1 + (open.1 - shut.1) * kh, soft((p - 0.35) / 0.6), thin)
}
/// The contour: small hollow shoulders, short sides, round lower corners.
pub(super) fn contour(w: f32, h: f32) -> Vec<(f32, f32)> {
    let (s, c) = (10f32.min(h * 0.45), 20f32.min(4. + h * 0.19).min(h * 0.5).min(w / 4.));
    let (l, rr) = (MID - w / 2., MID + w / 2.);
    let mut v = Vec::with_capacity(60);
    let mut arc = |cx: f32, cy: f32, q: f32, from: f32, by: f32| v.extend((0..=12).map(|i| (from + by * i as f32 / 12.).to_radians().sin_cos()).map(|(s, c)| (cx + c * q, cy + s * q)));
    arc(l - s, s, s, -90., 90.);
    arc(l + c, h - c, c, 180., -90.);
    arc(rr - c, h - c, c, 90., -90.);
    arc(rr + s, s, s, 180., 90.);
    v
}

impl App {
    pub fn notched(&self) -> bool {
        self.look == Look::Notch
    }
    fn open_size(&self) -> (f32, f32) {
        let ((w0, h0), (w, h), at) = self.no.size;
        let k = if self.calm() { 1. } else { ease(at, GROWS) };
        (w0 + (w - w0) * k, h0 + (h - h0) * k)
    }
    fn now(&self) -> (f32, f32, f32, f32) {
        shape_at(self.no.p, self.no.q, self.rest_size(), self.open_size())
    }
    fn rest_size(&self) -> (f32, f32) {
        let ((w0, h0), (w, h), at) = self.no.rest;
        let k = if self.calm() { 1. } else { ease(at, GROWS) };
        (w0 + (w - w0) * k, h0 + (h - h0) * k)
    }
    fn heads(&self) -> (f32, f32) {
        (f32::from(u8::from(self.mode != Mode::Shut)), f32::from(u8::from(!self.no.over && !self.hidden || self.strip_wanted())))
    }
    /// Sets where the notch is going.
    pub(super) fn notch_aim(&mut self) {
        let to = if self.mode == Mode::Shut { self.no.size.1 } else { self.notch_size() };
        if to != self.no.size.1 {
            let from = if self.no.p <= 0. { to } else { self.open_size() };
            self.no.size = (from, to, Instant::now());
        }
        let to = self.rest();
        if to != self.no.rest.1 {
            self.no.rest = (self.rest_size(), to, Instant::now());
        }
        let c = self.notch_tint();
        if c != self.no.tint.1 {
            let k = ease(self.no.tint.2, 0.2);
            self.no.tint = (self.no.tint.0.mix(self.no.tint.1, k), c, Instant::now());
        }
    }
    pub(super) fn notch_busy(&self) -> bool {
        (self.no.p, self.no.q) != self.heads() || self.strip_moving() || self.signs_moving() || !self.calm() && self.no.rest.2.elapsed().as_secs_f32() < GROWS + 0.03 && self.no.rest.0 != self.no.rest.1 || !self.calm() && self.mode != Mode::Shut && (self.no.size.2.elapsed().as_secs_f32() < GROWS + 0.03 && self.no.size.0 != self.no.size.1 || self.no.tint.2.elapsed().as_secs_f32() < 0.23)
    }
    pub(super) fn notch_step(&mut self, dt: f32) {
        let (p, q) = self.heads();
        if self.calm() {
            (self.no.p, self.no.q, self.no.v) = (p, q, (0., 0.));
            return;
        }
        let dt = dt.min(0.05);
        (self.no.p, self.no.v.0) = spring((self.no.p, self.no.v.0), p, if p > self.no.p { OPENS } else { SHUTS }, dt);
        (self.no.q, self.no.v.1) = spring((self.no.q, self.no.v.1), q, SHUTS, dt);
    }
    /// Only the thin line is there or coming, and every click goes through it.
    pub fn ghost(&self) -> bool {
        self.under() || self.notched() && self.mode == Mode::Shut && (self.hidden || self.no.over && !self.strip_wanted())
    }
    /// Another program came to the front, or none is there any more.
    pub fn in_front(&mut self, over: bool) {
        self.no.over = over;
        if over && self.notched() && self.mode == Mode::Open && !self.busy_hand() && !self.within_reach() {
            self.go(Mode::Shut, 0.);
        }
    }
    fn within_reach(&self) -> bool {
        self.over.is_some()
    }
    /// Something is going on that must not be cut short.
    pub fn busy_hand(&self) -> bool {
        self.typing || self.draft || self.drag != Drag::No || self.hover_file || self.down.is_some()
    }
    /// The mouse waited at the top edge.
    pub fn reveal(&mut self, files: bool) {
        if self.mode != Mode::Shut || self.hidden {
            return;
        }
        if files {
            return self.files_over(Over::Came);
        }
        self.wake_notch();
        self.go(Mode::Open, 0.);
    }
    /// The first time there is nothing to go back to, so what is going on is shown.
    pub(super) fn wake_notch(&mut self) {
        if std::mem::take(&mut self.no.fresh) && (self.song.is_some() || self.notes.is_empty()) {
            self.tab = Tab::Music;
        }
    }
    /// News may open another page; afterwards the old one is there again.
    pub(super) fn remember(&mut self) {
        if self.notched() && self.no.back.is_none() {
            self.no.back = Some((self.tab, self.shelf, self.styling, self.calling));
        }
    }
    pub(super) fn go_back(&mut self, m: Mode) {
        match m {
            Mode::Shut => if let Some(b) = self.no.back.take() {
                (self.tab, self.shelf, self.styling, self.calling) = b;
                self.scroll = 0.;
            },
            Mode::Open => self.no.back = None,
            Mode::Peek => {}
        }
    }
    /// The part of its room that the window has to cover now.
    pub fn view(&self) -> R {
        if self.under() {
            return self.strip_view();
        }
        if !self.notched() {
            // Closed, the side panel needs only the place around its line.
            let still = self.slim() && !self.w.busy(0.2) && !self.h.busy(0.2) && !self.o.busy(0.01) && !self.b.busy(0.2) && self.drag == Drag::No;
            return if still { r(W - 84., CY - 108., 84., 216.) } else { r(0., 0., W, H) };
        }
        if self.mode == Mode::Shut && self.no.p <= 0. {
            // Two sizes only, so that the window seldom changes.
            return if self.rest() == REST && self.rest_size() == REST { r(MID - 96., 0., 192., 56.) } else { r(MID - 236., 0., 472., 96.) };
        }
        let h = self.no.size.0.1.max(self.no.size.1.1).max(REST.1).max(self.rest_size().1);
        r(0., 0., NW, (h + SHADOW).min(NH))
    }
    /// Whether the mouse is on the shape itself, not on its shadow.
    fn on_shape(&self, x: f32, y: f32) -> bool {
        let (w, h, ..) = self.now();
        (x - MID).abs() <= w / 2. + 2. && y <= h + 2.
    }
    /// The mouse is somewhere else, also when Windows did not say so.
    pub fn notch_left(&mut self, x: f32, y: f32) -> bool {
        if self.on_shape(x, y) {
            if self.no.leaving {
                self.no.leaving = false;
                self.after.push(After::HoverStop);
            }
            return false;
        }
        if !self.no.leaving && self.mode != Mode::Shut && self.no.key.is_none() {
            self.no.leaving = true;
            self.after.push(After::HoverOut);
        }
        true
    }
    /// A click on what slid out.
    pub(super) fn peek_pressed(&mut self) {
        if self.welcoming() {
            self.no.back = None;
            self.act(if self.absent.card.who.is_empty() { Act::Calling(true) } else { Act::Tab(Tab::Notes) });
            self.by = CY;
            self.go(Mode::Open, 0.);
        } else if let Some(n) = self.peek.clone().filter(|n| n.id != 0) {
            self.tapped(&n);
        } else if self.call.is_some() && self.peek.as_ref().is_none_or(|n| n.app == "Discord") {
            self.act(Act::Calling(true));
        } else {
            self.by = CY;
            self.go(Mode::Open, 0.);
        }
    }

    // ---- the keyboard

    /// Goes to the next thing that can be pressed, or the one before.
    pub fn key_step(&mut self, back: bool) {
        let all: Vec<Act> = self.hits.iter().map(|h| h.1.clone()).filter(|a| !matches!(a, Act::Body | Act::Peek | Act::Grab | Act::Pop)).collect();
        if all.is_empty() || self.mode != Mode::Open {
            return;
        }
        let n = all.len();
        let at = self.no.key.as_ref().and_then(|k| all.iter().position(|a| a == k));
        self.no.key = Some(all[match at { Some(i) => (i + if back { n - 1 } else { 1 }) % n, None if back => n - 1, None => 0 }].clone());
    }
    /// Opened from the keyboard, so it does not wait for the mouse to leave.
    pub fn key_ready(&mut self) {
        self.no.key = Some(if self.notched() && self.tab == Tab::Clips && self.shelf { Act::Files } else { Act::Tab(self.tab) });
    }
    pub fn key_press(&mut self) {
        if let Some(a) = self.no.key.clone().filter(|k| self.hits.iter().any(|h| h.1 == *k)) {
            self.act(a);
        }
    }
    /// Arrows move what can be dragged.
    pub fn key_slide(&mut self, by: f32) -> bool {
        let Some(k) = self.no.key.clone() else { return false };
        let x = |at: (f32, f32), k: f32| at.0 + at.1 * (k + by * 0.05).clamp(0., 1.) + self.nudge();
        match k {
            Act::Vol => self.set_vol(x(self.tabs.vol_at, self.vol)),
            Act::Bright => self.set_bright(x(self.tabs.bright_at, self.tabs.states.bright.unwrap_or(0.5))),
            Act::Cover => self.set_style(Drag::Cover, x(self.slide_at[0], self.style.cover)),
            Act::Blur => self.set_style(Drag::Blur, x(self.slide_at[1], self.style.blur)),
            Act::CallVol => self.set_call(x(self.slide_at[2], self.call.as_ref().map_or(0.5, |c| c.vol))),
            Act::Level(i) => self.set_level(i, x(self.no.level_at, self.no.mixer.get(i).map_or(0., |c| c.vol))),
            Act::Seek => {
                if let Some(s) = &mut self.song {
                    s.at = (at_now(s, self.song_seen) + by * 5.).clamp(0., s.len.max(0.));
                    self.song_seen = Instant::now();
                    let _ = self.tx.send(Cmd::Media("seek", f64::from(s.at)));
                }
            }
            _ => return false,
        }
        if matches!(k, Act::Cover | Act::Blur) {
            self.style.save();
        }
        true
    }

    // ---- what it does on its own

    pub(super) fn notch_act(&mut self, a: Act) {
        match a {
            Act::Grab => {
                self.wake_notch();
                self.go(Mode::Open, 0.);
            }
            Act::Peek => self.peek_pressed(),
            Act::Turn(f) => {
                self.switch(Tab::Clock);
                self.no.face = f;
            }
            Act::MonthView => self.no.month ^= true,
            Act::Words3 => {
                self.no.verse = (self.no.verse + 1) % 3;
                self.scroll = 0.;
                self.tabs.held = None;
                self.tabs.slots.0 = (usize::MAX, 0, false);
            }
            Act::Files => {
                self.act(Act::Tab(Tab::Clips));
                self.act(Act::Shelf(true));
            }
            _ => {}
        }
    }
    pub(super) fn set_level(&mut self, i: usize, x: f32) {
        let (x0, w) = self.no.level_at;
        if let Some(c) = self.no.mixer.get_mut(i) {
            c.vol = ((x - x0) / w).clamp(0., 1.);
            let _ = self.tx.send(Cmd::Level(c.name.clone(), c.vol));
        }
    }
    /// How often it has to be drawn again, in ms, or 0.
    pub(super) fn notch_ticking(&self) -> u32 {
        let playing = self.song.as_ref().is_some_and(|s| s.playing);
        match self.mode {
            Mode::Shut if self.strip_shown() || self.strip_words() => self.strip_ticking(),
            Mode::Shut => if !self.no.over && (self.call.is_some() || self.wid.timer.is_some_and(|t| !t.paused) || self.wid.focus.clock.is_some_and(|t| !t.paused)) { 1000 } else { 0 },
            Mode::Peek => if self.peek.is_none() { 1000 } else { 0 },
            Mode::Open if self.flashing() => 300,
            Mode::Open => match self.tab {
                Tab::Music if playing || self.tabs.alive() => if self.calm() || !self.style.on[1] && !self.style.on[5] && self.no.verse < 2 { 250 } else { 33 },
                Tab::Clock => if self.no.face == Face::Watch && self.wid.watch.since.is_some() { 50 } else { 1000 },
                Tab::Apps if self.calling => 1000,
                Tab::Calendar | Tab::Controls => 5000,
                _ => 0,
            },
        }
    }
    fn notch_tint(&self) -> C {
        let quiet = C(0.085, 0.095, 0.11, 1.);
        let c = match (self.mode, self.tab) {
            (Mode::Peek, _) if self.peek.is_none() => C(0.15, 0.14, 0.36, 1.),
            (Mode::Peek, _) => self.peek.as_ref().filter(|n| n.id != 0 || n.app == "Discord").map_or(quiet, |n| quiet.mix(if n.id == 0 { C(0.35, 0.4, 0.95, 1.) } else { self.app_colour(n) }, 0.22)),
            (_, Tab::Music) => if self.song.is_some() { quiet.mix(self.amb.1, 0.14) } else { quiet },
            (_, Tab::Clock) => C(0.17, 0.11, 0.075, 1.),
            (_, Tab::Todo) => C(0.085, 0.13, 0.095, 1.),
            (_, Tab::Clips) => if self.shelf { C(0.07, 0.11, 0.175, 1.) } else { C(0.16, 0.12, 0.07, 1.) },
            (_, Tab::More) => C(0.13, 0.095, 0.18, 1.),
            (_, Tab::Apps) if self.calling => C(0.15, 0.11, 0.24, 1.),
            _ => quiet,
        };
        // The material colours it a little too.
        let b = self.style.base(false);
        c.mix(C((b.0 * 1.6).min(1.), (b.1 * 1.6).min(1.), (b.2 * 1.6).min(1.), 1.), if self.style.theme == style::Theme::Obsidian { 0. } else { 0.5 })
    }

    // ---- sizes

    fn rows_shown(&self) -> usize {
        self.find_apps().len().min(4)
    }
    fn find_apps(&self) -> Vec<usize> {
        let want = self.find.trim().to_lowercase();
        let on = |p: &crate::system::Proc| want.is_empty() || p.name.to_lowercase().contains(&want) || p.title.to_lowercase().contains(&want);
        let all: Vec<usize> = (0..self.tabs.programs.len()).filter(|i| on(&self.tabs.programs[*i])).collect();
        let (mut front, back): (Vec<_>, Vec<_>) = all.into_iter().partition(|i| !self.tabs.programs[*i].windows.is_empty());
        front.extend(back);
        front
    }
    fn find_clips(&self) -> Vec<usize> {
        let want = self.find.trim().to_lowercase();
        (0..self.tabs.clips.len()).filter(|i| want.is_empty() || match &self.tabs.clips[*i] { Clip::Text(s) => s.to_lowercase().contains(&want), Clip::Picture(_) => "picture".contains(&want) }).collect()
    }
    fn clip_high(&self, i: usize) -> f32 {
        if let Clip::Picture(_) = self.tabs.clips[i] { 52. } else { 34. }
    }
    fn day_rems(&self) -> usize {
        self.wid.on(self.wid.day).count()
    }
    fn weeks(&self) -> i64 {
        let (start, next) = self.grid_of();
        (next - start + 6) / 7
    }
    /// The first day on the page of the month, and the first of the next month.
    fn grid_of(&self) -> (i64, i64) {
        let (y, m) = (self.wid.month.div_euclid(12), self.wid.month.rem_euclid(12));
        let first = widgets::days(y, m + 1, 1);
        let next = if m == 11 { widgets::days(y + 1, 1, 1) } else { widgets::days(y, m + 2, 1) };
        (first - (weekday(first) - self.wid.local.first_day).rem_euclid(7), next)
    }
    /// How high a message under its name is.
    fn said_high(&self) -> f32 {
        let Some(n) = self.pop.and_then(|id| self.notes.iter().find(|n| n.id == id)) else { return 0. };
        // About 52 letters on a line; more can be scrolled.
        20. * (n.text.chars().count() as f32 / 50.).ceil().clamp(1., 4.)
    }
    fn faces_rows(&self) -> usize {
        self.call.as_ref().map_or(0, |c| (c.people.len() + usize::from(c.others > 0)).div_ceil(6))
    }
    fn notch_size(&self) -> (f32, f32) {
        if self.mode == Mode::Peek {
            return if self.tiny() { (236., 40.) } else if self.welcoming() { (352., self.card_high()) } else { (352., 60.) };
        }
        let h = match self.tab {
            Tab::Music if self.song.is_none() => 92.,
            Tab::Music if self.no.verse == 2 && self.has_words() => 196.,
            Tab::Music => (if self.style.on[5] { 142. } else { 124. }) + if self.no.verse == 1 && self.has_words() { 48. } else { 0. },
            Tab::Mixer => T + 8. + 30. * (1 + self.no.mixer.len().clamp(1, 4)) as f32,
            Tab::Clock => match self.no.face {
                Face::Focus => 172.,
                Face::Timer => 124.,
                Face::Watch => 104.,
                Face::Clock => if matches!(self.wid.sky, Sky::Ready(_)) { 146. } else { 144. },
            },
            Tab::Todo => T + 40. + 32. * self.tabs.todo.len().clamp(1, 4) as f32 + 48.,
            Tab::Clips if self.shelf => if self.files.is_empty() || self.hover_file { T + 112. } else if self.grid { T + 10. + 82. * self.files.len().div_ceil(4).min(2) as f32 } else { T + 10. + 40. * self.files.len().min(4) as f32 },
            Tab::Clips => if self.tabs.clips.is_empty() { T + 54. } else { T + 44. + self.find_clips().iter().map(|i| self.clip_high(*i)).sum::<f32>().clamp(34., 150.) + 10. },
            Tab::More => T + 6. + 60. * self.more_items().len().div_ceil(4) as f32,
            Tab::Search => T + 50. + seek::HIT * self.hunt.hits.len().clamp(1, 6) as f32,
            Tab::Plan => T + 268.,
            Tab::Notes if !self.allowed => T + 92.,
            Tab::Notes if self.pop.is_some() => T + 44. + self.said_high() + 54.,
            Tab::Notes => T + 10. + 46. * self.notes.len().clamp(1, 4) as f32,
            Tab::Calendar => T + 36. + if self.no.month { 20. + self.weeks() as f32 * 24. } else { 54. } + 28. * self.day_rems().clamp(1, 3) as f32 + 52.,
            Tab::Apps if self.calling => if self.call.is_some() { T + 46. + 58. * self.faces_rows().min(2) as f32 + 78. } else { T + 64. },
            Tab::Apps => T + 46. + 40. * self.rows_shown().max(1) as f32 + 6.,
            Tab::Controls if self.styling => T + 232.,
            Tab::Controls => T + 64. + 2. * 56. + 44.,
        };
        (WIDE, h)
    }

    // ---- drawing

    pub(super) fn notch(&mut self, g: &mut Gfx) {
        let mut hits = Vec::new();
        if self.hidden && self.mode == Mode::Shut && !self.strip_wanted() {
            // Something fills the screen and there is nothing to show over it.
            self.hits.clear();
            self.no.rest = (REST, REST, Instant::now());
            return;
        }
        self.notch_aim();
        let (w, h, words, thin) = self.now();
        if self.drag != Drag::No {
            // Keeps the mouse while something is dragged over empty places.
            let v = self.view();
            g.fill(v, 0., C(0., 0., 0., 0.0045));
        }
        if thin < 1. {
            let at = r(MID - w / 2., 0., w, h);
            g.fade = 1. - thin;
            g.shade(r(at.x, -20., w, h + 20.), 20f32.min(w / 4.), 0.3 + 0.45 * self.no.p);
            let c = self.no.tint.0.mix(self.no.tint.1, ease(self.no.tint.2, 0.2));
            // Black where it meets the edge of the screen; lower down a little
            // of what is behind comes through, as much as is wanted.
            let k = self.no.p;
            let through = (1. - self.style.cover) * 0.2 * k;
            let black = C(0., 0., 0., 1.);
            let low = C(0.055, 0.063, 0.075, 1.).mix(c, k).a(1. - through);
            g.shape_run(&contour(w, h), (0., 0.), (0., h), &[(0., black), ((26. / h).min(0.5), black), (1., low)], 1.);
            if k > 0.05 {
                let c = C((c.0 * 2.4).min(1.), (c.1 * 2.4).min(1.), (c.2 * 2.4).min(1.), 0.55 * k);
                let edge: Vec<_> = contour(w, h).into_iter().filter(|p| p.1 > h * 0.55).collect();
                g.line(&edge, c, 1.);
            }
            g.fade = 1.;
        }
        if thin > 0. {
            g.fill(r(MID - LINE.0 / 2., 0., LINE.0, LINE.1), 1.2, C(0.55, 0.57, 0.6, 0.62 * thin));
        }
        let body = r(MID - w / 2., 0., w, h);
        if self.mode == Mode::Shut {
            if !self.ghost() {
                hits.push((body, Act::Grab));
            }
            let k = soft(1. - self.no.p * 4.) * soft((self.no.q - 0.7) / 0.3);
            if k > 0. && (!self.ghost() || self.strip_wanted()) {
                g.clip(body);
                self.small(g, k, &mut hits);
                g.unclip();
                g.fade = 1.;
                self.key_tip(g, &hits, h);
            }
        } else {
            hits.push((body, if self.mode == Mode::Peek { Act::Peek } else { Act::Body }));
        }
        if words > 0. && self.mode != Mode::Shut || words > 0. && self.no.p > 0. {
            g.clip(body);
            let drop = -5. * (1. - words);
            g.fade = words;
            g.shift(0., drop);
            // What closes is drawn as it was, but cannot be pressed any more.
            let live = self.mode != Mode::Shut;
            let mut none = Vec::new();
            let hits = if live { &mut hits } else { &mut none };
            if self.mode == Mode::Peek || !live && self.no.size.1.0 < WIDE {
                self.notch_peek(g, hits);
            } else {
                self.icons_row(g, hits);
                let k = self.was.filter(|_| !self.calm()).map_or(1., |w| ease(w.3, 0.2));
                g.fade = words * ((k - 0.2) / 0.8).max(0.);
                let way = self.was.map_or(1., |w| w.2);
                g.shift(way * 8. * (1. - k), drop);
                let from = hits.len();
                self.notch_page(g, hits);
                // Nothing below the edge can be pressed.
                within(hits, from, body);
                self.scroll = self.scroll.clamp(0., self.reach.max(0.));
            }
            g.shift(0., 0.);
            g.unclip();
            g.fade = 1.;
        }
        if let Some(q) = self.no.key.as_ref().filter(|_| self.mode == Mode::Open).and_then(|k| hits.iter().find(|h| h.1 == *k)).map(|h| h.0) {
            g.ring(r(q.x - 1., q.y - 1., q.w + 2., q.h + 2.), 9f32.min(q.h / 2.), C(0.55, 0.78, 1., 1.), 1.6);
        }
        self.hits = hits;
    }
    /// Stands at one moment of its way, for pictures of it.
    #[cfg(feature = "demo")]
    pub fn pose(&mut self, mode: Mode, p: f32, q: f32) {
        (self.mode, self.tab, self.no.p, self.no.q, self.was) = (mode, Tab::Music, p, q, None);
        self.notch_aim();
        self.no.size.0 = self.no.size.1;
    }
    fn white() -> C {
        C::WHITE
    }
    /// What runs on is told in the small notch; messages wait as dots.
    pub(super) fn status(&mut self, g: &mut Gfx) {
        let now = now_ms();
        let left = |t: &widgets::Timer| span((if t.paused { t.end } else { (t.end - now).max(0) } + 999) / 1000);
        let (c, s) = if let Some(c) = &self.call {
            (GREEN, clock(((now - c.since) / 1000).max(0) as f32))
        } else if let Some(t) = &self.wid.focus.clock {
            (if self.wid.focus.rest { C(0.6, 0.85, 0.75, 1.) } else { COPPER }, left(t))
        } else if let Some(t) = &self.wid.timer {
            (AMBER, left(t))
        } else {
            (C(0., 0., 0., 0.), String::new())
        };
        let n = self.notes.len().min(5);
        if !s.is_empty() {
            let wide = g.across(&s, 11.5);
            let x = if n > 0 { MID - 52. } else { MID - wide / 2. - 6. };
            match self.talking.first().cloned().filter(|_| self.call.is_some()) {
                Some(who) => self.face(g, &who, x - 2., 10.5, 6.),
                None => g.dot(x + 3., 10.5, 3., c),
            }
            g.text(&s, r(x + 11., 1., wide + 4., 19.), 11.5, false, Al::Left, C::WHITE.a(0.92));
        }
        for i in 0..n {
            let x = if s.is_empty() { MID + (i as f32 - (n - 1) as f32 / 2.) * 9. } else { MID + 54. - (n - 1 - i) as f32 * 8. };
            g.dot(x, 10.5, 2.2, self.app_colour(&self.notes[i]));
        }
    }
    fn notch_peek(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let (w, h) = self.no.size.1;
        let (x, end, cy) = (MID - w / 2. + 16., MID + w / 2. - 16., h / 2.);
        if self.welcoming() {
            return self.missed_card(g, r(x, 0., end - x, h));
        }
        let Some(n) = self.peek.clone() else {
            let Some(c) = self.call.clone() else { return };
            return self.call_strip(g, hits, x, end, cy, &c);
        };
        if self.tiny() {
            self.face(g, &n.aumid, x + 12., cy, 12.);
            let (d, ink) = match n.text.as_str() { "muted" => (MIC, SALMON), "unmuted" => (TALK, GREEN), "deafened" => (PHONES_OFF, SALMON), _ => (PHONES, GREEN) };
            g.icon(d, end - 8., cy, 16., ink, false);
            let wide = g.across(&n.text, 12.5) + 4.;
            g.text(&n.text, r(end - 24. - wide, cy - 10., wide, 20.), 12.5, false, Al::Right, C::WHITE.a(0.75));
            return g.text(&n.who, r(x + 32., cy - 10., end - 30. - wide - x - 32., 20.), 13.5, true, Al::Left, Self::white());
        }
        self.badge(g, &n, r(x, cy - 17., 34., 34.));
        g.fill(r(x + 46., cy - 15., 1., 30.), 0., C::WHITE.a(0.2));
        g.text(&n.who, r(x + 58., cy - 19., end - x - 58. - 34., 20.), 14., true, Al::Left, Self::white());
        g.text(&n.text, r(x + 58., cy, end - x - 58. - 4., 18.), 12.5, false, Al::Left, C::WHITE.a(0.72));
        if n.id != 0 {
            g.text("Now", r(end - 34., cy - 19., 34., 20.), 11.5, false, Al::Right, C::WHITE.a(0.6));
        }
    }
    fn call_strip(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, end: f32, cy: f32, c: &Call) {
        self.call_icon(g, r(x, cy - 14., 28., 28.), c);
        g.fill(r(x + 40., cy - 14., 1., 28.), 0., C::WHITE.a(0.2));
        let when = self.call_time(c);
        let time = end - g.across(&when, 12.5) - 4.;
        let faces = c.people.len().min(4);
        let from = time - 12. - faces as f32 * 20.;
        g.text(if c.channel.is_empty() { "Discord call" } else { &c.channel }, r(x + 52., cy - 11., from - x - 56., 22.), 14.5, true, Al::Left, Self::white());
        for (i, p) in self.first_four(c).into_iter().enumerate() {
            self.face_of(g, c, p, from + 10. + i as f32 * 20., cy, 11.5);
        }
        g.text(&when, r(time, cy - 11., end - time, 22.), 12.5, false, Al::Right, C::WHITE.a(0.8));
        hits.push((r(x, cy - 20., end - x, 40.), Act::Calling(true)));
    }

    /// The same icons in the same places on every page.
    fn icons_row(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let open = if self.tab == Tab::Clips && self.shelf { Act::Files } else if self.tab == Tab::Apps && self.calling { Act::Calling(true) } else { Act::Tab(self.tab) };
        let mut all: Vec<_> = self.plan.seen().into_iter().take(plan::TOP).map(|i| (i.show().0, i.act(), i.show().1, i.act() == open)).collect();
        let among = all.iter().any(|x| x.3) || open == Act::Calling(true);
        let more = all.len();
        all.extend([(FOUR, Act::Tab(Tab::More), "More", !among), (PHONES, Act::Calling(true), "Call", open == Act::Calling(true))]);
        // With more of them they stand a little closer.
        let step = if all.len() > 8 { 28. } else { 31.5 };
        let said = self.tabs.said.clone().filter(|_| self.flashing()).map(|s| s.1);
        // Some news is longer than the room beside them.
        let free = B - said.as_ref().map_or(0., |s| g.across(s, 12.) + 12.).min(N);
        let mut name = None;
        for (i, (d, a, n, on)) in all.into_iter().enumerate() {
            // It comes at the end, so the others stay where they are.
            if i == more + 1 && self.call.is_none() {
                continue;
            }
            let (x, y, k) = (A + 9. + i as f32 * step, 17., self.warm(&a));
            if x + 10. > free {
                continue;
            }
            if on || k > 0. {
                g.dot(x, y, 13., C::WHITE.a(if on { 0.16 } else { 0.08 * k }));
            }
            if k > 0.5 && !on && self.hot(&a) {
                name = Some(n);
            }
            let ink = if i == more + 1 { GREEN } else { Self::white().a(if on { 1. } else { 0.72 + 0.28 * k }) };
            g.icon(d, x, y, 16.5 - 1.2 * self.pressed(&a), ink, false);
            if i == more && !self.notes.is_empty() {
                g.dot(x + 8.5, y - 7.5, 2.6, self.app_colour(&self.notes[0]));
            }
            hits.push((r(x - step / 2., 2., step, 30.), a));
        }
        // The name of what the mouse is on, or something that was just done.
        self.told = said.is_some() || name.is_some();
        if let Some(s) = said.or(name.map(String::from)) {
            let x = A + 9. + 9. * step + 18.;
            let from = if free < B { A } else { x.min(A + 290.) };
            g.text(&s, r(from, 7., B - from, 20.), 12., false, Al::Right, C::WHITE.a(0.8));
        }
    }
    /// A word at the top right that can be pressed.
    fn top_pill(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, s: &str, a: Act, on: bool) {
        if self.told {
            return;
        }
        let w = g.across(s, 12.) + 20.;
        let (q, k) = (r(B - w + 4., 6., w, 22.), self.warm(&a));
        g.fill(q, 11., C::WHITE.a(if on { 0.86 } else { 0.18 + 0.1 * k }));
        g.text(s, q, 12., on, Al::Mid, if on { INK } else { Self::white() });
        hits.push((r(q.x - 2., 2., w + 6., 30.), a));
    }
    fn key(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, d: &'static str, x: f32, y: f32, rad: f32, a: Act, strong: bool) {
        let k = self.warm(&a);
        g.dot(x, y, rad, if strong { self.warmth().a(0.93 + 0.07 * k) } else { C::WHITE.a(0.14 + 0.08 * k) });
        let solid = matches!(d, PLAY | PAUSE | SQUARE | NEXT | PREV);
        g.icon(d, x, y, rad * if solid { 0.92 } else { 1.1 } - self.pressed(&a), if strong { INK } else { Self::white() }, solid);
        hits.push((r(x - rad - 2., y - rad - 2., rad * 2. + 4., rad * 2. + 4.), a));
    }
    fn chip(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, q: R, s: &str, a: Act, on: bool) {
        g.fill(q, q.h / 2., C::WHITE.a(if on { 0.86 } else { 0.08 + 0.08 * self.warm(&a) }));
        g.text(s, q, 12., on, Al::Mid, if on { INK } else { Self::white().a(0.9) });
        hits.push((q, a));
    }
    /// A light behind the row the mouse is on.
    fn lit_row(&self, g: &Gfx, q: R, a: &Act) -> f32 {
        let k = self.warm(a);
        if k > 0. {
            g.fill(r(q.x - 6., q.y + 1., q.w + 12., q.h - 2.), 9., C::WHITE.a(0.07 * k));
        }
        k
    }
    fn notch_page(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        self.reach = 0.;
        match self.tab {
            Tab::Music => self.n_music(g, hits),
            Tab::Mixer => self.n_mixer(g, hits),
            Tab::Clock => self.n_clock(g, hits),
            Tab::Todo => self.n_tasks(g, hits),
            Tab::Clips if self.shelf => self.n_files(g, hits),
            Tab::Clips => self.n_clips(g, hits),
            Tab::More => self.n_more(g, hits),
            Tab::Search => {
                let hint = if self.find.is_empty() { "Search everything".into() } else { self.find.clone() };
                self.n_field(g, hits, T + 2., Some(SEARCH), &hint);
                self.hunt_list(g, hits, r(A, T + 42., N, self.no.size.1.1 - T - 48.));
            }
            Tab::Plan => {
                self.top_pill(g, hits, "Reset", Act::PlanReset, false);
                self.plan_page(g, hits, r(A, T + 4., N, self.no.size.1.1 - T - 10.));
            }
            Tab::Notes => self.n_inbox(g, hits),
            Tab::Calendar => self.n_calendar(g, hits),
            Tab::Apps if self.calling => self.n_call(g, hits),
            Tab::Apps => self.n_apps(g, hits),
            Tab::Controls if self.styling => self.n_looks(g, hits),
            Tab::Controls => self.n_controls(g, hits),
        }
    }

    fn n_music(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let Some(s) = self.song.clone() else {
            g.icon(MUSIC, A + 16., 63., 22., C::WHITE.a(0.5), false);
            g.text("Nothing is playing", r(A + 44., 44., 220., 20.), 14., true, Al::Left, Self::white());
            g.text("Play something in any app.", r(A + 44., 63., 240., 18.), 12.5, false, Al::Left, C::WHITE.a(0.65));
            return;
        };
        let at = self.song_at(&s);
        let k = if s.len > 0. { (at / s.len).clamp(0., 1.) } else { 0. };
        let (some, page) = (self.has_words(), self.no.verse == 2);
        if some {
            if self.tabs.held.is_some() && page {
                self.top_pill(g, hits, "Follow", Act::Follow, true);
            } else {
                self.top_pill(g, hits, "Lyrics", Act::Words3, self.no.verse > 0);
            }
        } else if matches!(self.tabs.lyrics, Lyrics::Looking) && self.no.verse > 0 && !self.told {
            g.text("Looking for lyrics", r(B - 130., 7., 130., 20.), 12., false, Al::Right, C::WHITE.a(0.6));
        }
        if page && some {
            self.tabs.spin(s.playing, self.calm());
            return self.words(g, hits, r(A, T + 4., N, 148.), at, true);
        }
        let deck = self.style.on[5];
        let (x, low) = if deck { (A + 166., 110.) } else { (A + 62., 104.) };
        if deck {
            self.small_deck(g, A + 44., 87., s.playing, k);
        } else {
            self.tabs.spin(s.playing, true);
            self.cover(g, r(A, 39., 50., 50.), 9.);
        }
        // A press on it changes between the cover and the record.
        hits.push((r(A, 39., if deck { 126. } else { 50. }, if deck { 96. } else { 50. }), Act::Flag(5)));
        let ty = if deck { 46. } else { 45. };
        let bars = self.style.on[1] && s.playing && !deck;
        let to = B - 112. - if bars { 58. } else { 0. };
        g.text(&s.title, r(x, ty, to - x, 20.), 15., true, Al::Left, Self::white());
        g.text(&s.artist, r(x, ty + 20., to - x, 18.), 12.5, false, Al::Left, C::WHITE.a(0.62));
        if bars {
            // The sound of this moment, both ways from a middle line.
            for i in 0..12 {
                let b = self.tabs.bars[i * (BANDS - 1) / 11];
                let h = 3. + b * 22.;
                g.fill(r(to + 8. + i as f32 * 4., 64. - h / 2., 2., h), 1., self.mood_by((i / 4) as f32 * 20.).a(0.85));
            }
        }
        let by = ty + 19.;
        self.step_button(g, hits, PREV, B - 92., by, Act::Prev);
        let a = Act::Toggle;
        g.glow(B - 48., by, 21., C::WHITE.a(0.16 * self.warm(&a)));
        g.icon(if s.playing { PAUSE } else { PLAY }, B - 48., by, 23. - 1.5 * self.pressed(&a), Self::white(), true);
        hits.push((r(B - 68., by - 20., 40., 40.), a));
        self.step_button(g, hits, NEXT, B - 5., by, Act::Next);
        if self.sources.0.len() > 1 && !some && self.plan.seen().len() < 7 {
            // The name of an icon stands in the same place.
            if !self.told {
                self.source(g, hits, B - 92., 5.);
            }
        } else if self.sources.0.len() > 1 {
            // Small, on the corner of the cover.
            let (id, _) = self.sources.0[self.sources.1.min(self.sources.0.len() - 1)].clone();
            let (q, a) = (if deck { r(A + 74., 112., 18., 18.) } else { r(A + 35., 74., 18., 18.) }, Act::Source);
            g.fill(r(q.x - 2., q.y - 2., 22., 22.), 7., C(0., 0., 0., 0.9));
            if !g.pic(&id, q, 5.) {
                g.fill(q, 5., brand(&self.sources.0[self.sources.1.min(self.sources.0.len() - 1)].1).map_or(C::WHITE.a(0.4), seen));
            }
            hits.push((r(q.x - 3., q.y - 3., 24., 24.), a));
        }
        // Mixes and films are longer than an hour.
        let t = if s.len >= 3600. { 50. } else { 36. };
        g.text(&clock(at), r(x - if deck { 0. } else { 62. }, low - 9., t, 18.), 11.5, false, Al::Left, C::WHITE.a(0.62));
        g.text(&clock(s.len), r(B - t, low - 9., t, 18.), 11.5, false, Al::Right, C::WHITE.a(0.62));
        let lx = if deck { x + t + 2. } else { A + t + 4. };
        self.plain_line(g, hits, lx, low, B - t - 6. - lx, k, s.len);
        if self.no.verse == 1 && some {
            self.words(g, hits, r(A, low + 13., N, 49.), at, false);
        }
    }
    fn plain_line(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32, k: f32, len: f32) {
        let held = self.drag == Drag::Seek;
        let near = if held { 1. } else { self.warm(&Act::Seek) };
        let t = 3. + near;
        g.fill(r(x, y - t / 2., w, t), t / 2., C::WHITE.a(0.2));
        g.fill(r(x, y - t / 2., (w * k).max(t), t), t / 2., Self::white());
        g.dot(x + w * k, y, 3.6 + 2. * near, Self::white());
        if held {
            let q = r((x + w * k - 22.).clamp(x, x + w - 44.), y - 27., 44., 19.);
            g.fill(q, 7., C(0.16, 0.17, 0.19, 1.));
            g.text(&clock(len * k), q, 11.5, true, Al::Mid, Self::white());
        }
        self.tabs.line_at = (x, w);
        hits.push((r(x - 6., y - 11., w + 12., 22.), Act::Seek));
    }
    /// The record player, made smaller as a whole.
    fn small_deck(&mut self, g: &mut Gfx, cx: f32, cy: f32, playing: bool, k: f32) {
        const Z: f32 = 0.56;
        g.zoom(Z, |g, to| {
            let (x, y) = to(cx, cy);
            self.deck(g, x, y, playing, Some(k));
        });
    }

    fn n_mixer(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let (x, w) = (A + 104., N - 148.);
        let mut row = |s: &mut Self, g: &mut Gfx, y: f32, name: &str, pic: Option<&str>, k: f32, a: Act| {
            let cy = y + 15.;
            match pic {
                None => g.icon(VOL, A + 11., cy, 18., Self::white(), false),
                Some(p) => if !g.pic(p, r(A, cy - 11., 22., 22.), 6.) {
                    g.fill(r(A, cy - 11., 22., 22.), 7., brand(name).map_or(C::WHITE.a(0.2), seen));
                    g.text(&initial(name), r(A, cy - 11., 22., 22.), 11.5, true, Al::Mid, if brand(name).is_some() { INK } else { Self::white() });
                },
            }
            g.text(name, r(A + 32., y, 66., 30.), 13., false, Al::Left, Self::white());
            g.text(&format!("{:.0}%", k * 100.), r(B - 40., y, 40., 30.), 12.5, false, Al::Right, C::WHITE.a(0.8));
            s.slider(g, hits, x, cy, w, k, Self::white(), a)
        };
        self.tabs.vol_at = row(self, g, T + 2., "Master", None, self.vol, Act::Vol);
        self.no.level_at = (x, w);
        if self.no.mixer.is_empty() {
            return g.text("Apps appear here while they play sound.", r(A, T + 32., N, 30.), 12.5, false, Al::Left, C::WHITE.a(0.65));
        }
        let view = r(X0, T + 32., WIDE, self.no.size.1.1 - T - 38.);
        let from = hits.len();
        let mut row_hits = vec![];
        g.clip(view);
        for (i, c) in self.no.mixer.clone().iter().enumerate() {
            let y = view.y + i as f32 * 30. - self.scroll;
            if y + 30. > view.y && y < view.y + view.h {
                let mut h = vec![];
                let cy = y + 15.;
                if !g.pic(&c.exe, r(A, cy - 11., 22., 22.), 6.) {
                    let b = brand(&c.name);
                    if c.exe.is_empty() && b.is_none() {
                        g.icon(BELL, A + 11., cy, 17., Self::white(), false);
                    } else {
                        g.fill(r(A, cy - 11., 22., 22.), 7., b.map_or(C::WHITE.a(0.2), seen));
                        g.text(&initial(&c.name), r(A, cy - 11., 22., 22.), 11.5, true, Al::Mid, if b.is_some() { INK } else { Self::white() });
                    }
                }
                g.text(&c.name, r(A + 32., y, 66., 30.), 13., false, Al::Left, Self::white());
                g.text(&format!("{:.0}%", c.vol * 100.), r(B - 40., y, 40., 30.), 12.5, false, Al::Right, C::WHITE.a(0.8));
                self.slider(g, &mut h, x, cy, w, c.vol, Self::white(), Act::Level(i));
                row_hits.append(&mut h);
            }
        }
        g.unclip();
        hits.append(&mut row_hits);
        within(hits, from, view);
        self.reach = (self.no.mixer.len() as f32 * 30. - view.h).max(0.);
        self.rail(g, view);
    }
    /// Shows that there is more below.
    fn rail(&self, g: &Gfx, view: R) {
        if self.reach > 0. {
            let h = (view.h * view.h / (view.h + self.reach)).max(18.);
            g.fill(r(B + 6., view.y + (view.h - h) * (self.scroll / self.reach).clamp(0., 1.), 2.5, h), 1.2, C::WHITE.a(0.35));
        }
    }

    fn n_clock(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        if !self.told {
            for (i, (f, d, _)) in FACES.into_iter().enumerate() {
                let (x, a) = (B - 72. + i as f32 * 24., Act::Turn(f));
                let on = self.no.face == f;
                if on {
                    g.dot(x, 17., 10.5, C::WHITE.a(0.16));
                }
                g.icon(d, x, 17., 14., Self::white().a(if on { 1. } else { 0.6 + 0.4 * self.warm(&a) }), false);
                hits.push((r(x - 12., 3., 24., 28.), a));
            }
        }
        match self.no.face {
            Face::Focus => self.n_focus(g, hits),
            Face::Timer => self.n_timer(g, hits),
            Face::Watch => self.n_watch(g, hits),
            Face::Clock => self.n_time(g, hits),
        }
    }
    fn n_focus(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let (rest, min, clock, silent) = { let f = &self.wid.focus; (f.rest, f.min, f.clock, f.silent) };
        let all = i64::from(min) * MIN;
        let (left, total) = clock.map_or((all, all), |c| (if c.paused { c.end } else { (c.end - now_ms()).max(0) }, c.total));
        let c = if rest { C(0.6, 0.85, 0.75, 1.) } else { COPPER };
        let s = span((left + 999) / 1000);
        let wide = if s.len() > 5 { 126. } else { 110. };
        g.glow(A + wide / 2., 64., 62., c.a(0.14));
        dots(g, &s, A + wide / 2., 64., if s.len() > 5 { 3.0 } else { 3.6 }, self.warmth());
        g.fill(r(A + wide + 14., 46., 1., 36.), 0., C::WHITE.a(0.2));
        g.text(if rest { "Break" } else { "Focus" }, r(A + wide + 28., 44., 80., 20.), 14., true, Al::Left, Self::white());
        g.text(&format!("of {} min", total / MIN), r(A + wide + 28., 63., 90., 18.), 12., false, Al::Left, C::WHITE.a(0.65));
        let run = clock.is_some_and(|c| !c.paused);
        self.key(g, hits, if run { PAUSE } else { PLAY }, B - 52., 64., 17., Act::FocusGo, true);
        if clock.is_some() {
            self.key(g, hits, AGAIN, B - 90., 64., 14., Act::FocusAgain, false);
            self.key(g, hits, SQUARE, B - 14., 64., 14., Act::FocusOff, false);
        }
        let k = (left as f32 / total.max(1) as f32).clamp(0., 1.);
        g.fill(r(A, 90., N, 3.), 1.5, C::WHITE.a(0.16));
        g.fill(r(A, 90., (N * k).max(3.), 3.), 1.5, c);
        for (i, (s, on)) in [("Focus", false), ("Break", true)].into_iter().enumerate() {
            self.chip(g, hits, r(A + i as f32 * 58., 102., 54., 24.), s, Act::Rest(on), rest == on);
        }
        for (i, m) in (if rest { [3, 5, 10, 15] } else { [15, 25, 45, 60] }).into_iter().enumerate() {
            self.chip(g, hits, r(A + 132. + i as f32 * 54.5, 102., 51., 24.), &format!("{m} min"), Act::FocusMin(m), m == min);
        }
        g.fill(r(A, 134., N, 1.), 0., C::WHITE.a(0.13));
        let (a, task) = (Act::FocusTask, self.wid.focus.task.clone());
        g.icon(CHECKS, A + 8., 152., 15., C::WHITE.a(0.8), false);
        g.text(task.as_deref().unwrap_or(if self.tabs.todo.iter().any(|t| !t.0) { "Choose a task" } else { "No task" }), r(A + 24., 141., 130., 22.), 12.5, false, Al::Left, C::WHITE.a(0.72 + 0.28 * self.warm(&a)));
        hits.push((r(A, 138., 156., 28.), a));
        let a = Act::Silent;
        g.text("Silence notifications", r(B - 186., 141., 142., 22.), 12.5, false, Al::Right, Self::white().a(0.9));
        self.switch_at(g, B - 34., 142., silent, &a);
        hits.push((r(B - 180., 138., 180., 28.), a));
    }
    fn n_timer(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let now = now_ms();
        let Some(q) = self.wid.timer else {
            dots(g, &format!("{:02}:00", self.wid.pick), A + 55., 64., 3.6, self.warmth());
            g.text("Timer", r(A + 136., 44., 90., 20.), 14., true, Al::Left, Self::white());
            g.text("Pick a time to start", r(A + 136., 63., 130., 18.), 12., false, Al::Left, C::WHITE.a(0.65));
            self.key(g, hits, PLAY, B - 17., 64., 17., Act::TimerSet(self.wid.pick), true);
            for (i, m) in [1, 5, 10, 15, 25, 45, 60].into_iter().enumerate() {
                self.chip(g, hits, r(A + i as f32 * 50.2, 92., 46.5, 22.), &format!("{m} min"), Act::TimerSet(m), false);
            }
            return;
        };
        let left = if q.paused { q.end } else { (q.end - now).max(0) };
        let s = span((left + 999) / 1000);
        let wide = if s.len() > 5 { 126. } else { 110. };
        dots(g, &s, A + wide / 2., 64., if s.len() > 5 { 3.0 } else { 3.6 }, self.warmth().a(if q.paused { 0.6 } else { 1. }));
        g.text(if q.paused { "Paused" } else { "Timer" }, r(A + wide + 26., 44., 80., 20.), 14., true, Al::Left, Self::white());
        g.text(&format!("of {} min", q.total / MIN), r(A + wide + 26., 63., 80., 18.), 12., false, Al::Left, C::WHITE.a(0.65));
        self.key(g, hits, if q.paused { PLAY } else { PAUSE }, B - 90., 64., 17., Act::TimerHold, true);
        self.key(g, hits, PLUS, B - 51., 64., 14., Act::TimerMore, false);
        self.key(g, hits, X, B - 15., 64., 14., Act::TimerOff, false);
        g.fill(r(A, 102., N, 3.), 1.5, C::WHITE.a(0.16));
        g.fill(r(A, 102., (N * left as f32 / q.total.max(1) as f32).max(3.), 3.), 1.5, AMBER);
    }
    fn n_watch(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let (run, at) = (self.wid.watch.since.is_some(), self.wid.watch.now());
        dots(g, &format!("{:02}:{:02}.{:02}", at as u32 / 60, at as u32 % 60, (at * 100.) as u64 % 100), A + 70., 68., 2.9, self.warmth());
        let laps = &self.wid.watch.laps;
        g.fill(r(A + 150., 48., 1., 40.), 0., C::WHITE.a(0.2));
        if laps.is_empty() {
            g.text("No laps yet", r(A + 164., 58., 90., 20.), 12.5, false, Al::Left, C::WHITE.a(0.55));
        }
        for (row, i) in (0..laps.len()).rev().take(2).enumerate() {
            let one = laps[i] - i.checked_sub(1).map_or(0., |j| laps[j]);
            let y = 47. + row as f32 * 21.;
            g.text(&format!("Lap {}", i + 1), r(A + 164., y, 50., 20.), 12.5, false, Al::Left, C::WHITE.a(0.8));
            g.text(&tenths(one), r(A + 196., y, 62., 20.), 12.5, false, Al::Right, Self::white());
        }
        self.key(g, hits, if run { PAUSE } else { PLAY }, B - 57., 68., 18., Act::WatchGo, true);
        self.key(g, hits, if run { FLAG } else { AGAIN }, B - 16., 68., 15., Act::WatchLap, false);
    }
    fn n_time(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let wall = local_ms();
        let day = wall.div_euclid(DAY);
        let s = self.wid.local.time(wall);
        let (time, half) = s.split_once(' ').map_or((s.as_str(), ""), |x| x);
        dots(g, time, A + 55., 64., 3.6, self.warmth());
        let (_, m, d) = widgets::civil(day);
        g.fill(r(A + 122., 46., 1., 36.), 0., C::WHITE.a(0.2));
        g.text(&format!("{}, {d} {}", DAYS[weekday(day) as usize], &MONTHS[m as usize - 1][..3]), r(A + 136., 44., 126., 20.), 13.5, false, Al::Left, Self::white());
        let a = Act::Hours;
        let set = if self.wid.local.h24 { "24 hour" } else { "12 hour" };
        g.text(&if half.is_empty() { set.to_string() } else { format!("{half} · {set}") }, r(A + 136., 63., 110., 18.), 12., false, Al::Left, C::WHITE.a(0.6 + 0.4 * self.warm(&a)));
        hits.push((r(A + 132., 60., 110., 24.), a));
        match self.wid.sky.clone() {
            Sky::Looking => g.text("Updating weather…", r(A, 102., N, 22.), 12.5, false, Al::Left, C::WHITE.a(0.65)),
            Sky::Ask(why) => {
                if !why.is_empty() {
                    g.text(why, r(A, 82., N, 18.), 11.5, false, Al::Left, SALMON);
                }
                self.n_field(g, hits, 102., Some(PIN), "City or town, for the weather");
            }
            Sky::Ready(s) => {
                let a = Act::Town;
                g.icon(sky(s.code, s.day).1, B - 76., 62., 24., if s.day { AMBER } else { Self::white() }, false);
                g.text(&format!("{:.0}°", s.now), r(B - 60., 44., 60., 24.), 19., false, Al::Right, Self::white());
                g.text(&s.place, r(B - 90., 67., 90., 16.), 11.5, false, Al::Right, C::WHITE.a(0.65 + 0.35 * self.warm(&a)));
                hits.push((r(B - 92., 42., 92., 42.), a));
                g.fill(r(A, 92., N, 1.), 0., C::WHITE.a(0.13));
                let w = N / 3.;
                for (i, (c, hi, lo)) in s.days.iter().skip(1).take(3).enumerate() {
                    let x = A + i as f32 * w;
                    g.icon(sky(*c, true).1, x + 14., 118., 21., Self::white(), false);
                    g.text(&DAYS[weekday(day + 1 + i as i64) as usize][..3], r(x + 34., 101., 70., 17.), 12., false, Al::Left, C::WHITE.a(0.75));
                    g.text(&format!("{hi:.0}° / {lo:.0}°"), r(x + 34., 117., 76., 18.), 12.5, false, Al::Left, Self::white());
                }
            }
        }
    }
    fn n_field(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, y: f32, icon: Option<&'static str>, hint: &str) {
        let f = r(A, y, N, 32.);
        self.entry(g, hits, f, icon, hint);
        let x = if icon.is_some() { 36. } else { 11. };
        self.field = r(f.x + x, f.y + 3., f.w - x - 38., 26.);
    }

    fn n_tasks(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let (n, done) = (self.tabs.todo.len(), self.tabs.todo.iter().filter(|t| t.0).count());
        if done > 0 {
            self.top_pill(g, hits, "Clear", Act::TodoClear, false);
        }
        g.text("Today", r(A, T + 2., 120., 22.), 15., true, Al::Left, Self::white());
        g.text(&if n == 0 { "Nothing yet".into() } else { format!("{done} of {n} done") }, r(B - 130., T + 3., 130., 20.), 12.5, false, Al::Right, C::WHITE.a(0.75));
        g.fill(r(A, T + 27., N, 4.), 2., C::WHITE.a(0.16));
        if done > 0 {
            g.fill(r(A, T + 27., (N * done as f32 / n as f32).max(4.), 4.), 2., LEAF);
        }
        let low = self.no.size.1.1;
        let view = r(X0, T + 36., WIDE, low - T - 36. - 48.);
        if n == 0 {
            g.text("With a time, as in “Call Riya 8pm”, it also reminds you.", r(A, view.y, N, 30.), 12., false, Al::Left, C::WHITE.a(0.6));
        }
        let from = hits.len();
        g.clip(view);
        for i in 0..n {
            let y = view.y + i as f32 * 32. - self.scroll;
            if y + 32. <= view.y || y >= view.y + view.h {
                continue;
            }
            let (d, t) = self.tabs.todo[i].clone();
            let (a, x, m) = (Act::TodoDo(i), Act::TodoDel(i), Act::TodoFocus(i));
            self.lit_row(g, r(A, y, N, 32.), &a);
            let cy = y + 16.;
            if d {
                g.fill(r(A, cy - 8., 16., 16.), 4.5, LEAF);
                g.icon(CHECK, A + 8., cy, 12., INK, false);
            } else {
                g.ring(r(A + 0.7, cy - 7.5, 15., 15.), 7.5, C::WHITE.a(0.85), 1.4);
            }
            let hot = [&a, &x, &m].into_iter().any(|a| self.hot(a) || self.no.key.as_ref() == Some(a));
            let when = if d || hot { None } else if self.in_focus(&t) { Some((MOON, "In focus".to_string(), COPPER)) } else { self.reminded(&t).map(|w| (BELL, w, AMBER)) };
            let mut end = if hot { B - 62. } else { B };
            if let Some((icon, s, c)) = when {
                let w = g.across(&s, 12.);
                g.text(&s, r(B - w - 4., y, w + 4., 32.), 12., false, Al::Right, c);
                g.icon(icon, B - w - 14., cy, 13., c, false);
                end = B - w - 28.;
            }
            let q = r(A + 27., y, end - A - 27., 32.);
            g.text(&t, q, 13.5, false, Al::Left, Self::white().a(if d { 0.5 } else { 1. }));
            if d {
                let w = g.across(&t, 13.5).min(q.w);
                g.fill(r(q.x, cy + 0.5, w, 1.), 0., C::WHITE.a(0.5));
            }
            hits.push((r(A - 4., y, N + 8., 32.), a));
            if hot {
                if !d {
                    self.button(g, hits, MOON, B - 42., cy, m, false, false);
                }
                self.button(g, hits, X, B - 10., cy, x, false, false);
            }
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (n as f32 * 32. - view.h).max(0.);
        self.rail(g, view);
        self.n_field(g, hits, low - 42., Some(PLUS), "Add a task");
    }

    fn n_clips(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        if self.tabs.clips.is_empty() {
            return g.para("Copied text and pictures appear here until you close EdgeLight. Text from password managers is excluded.", r(A, T + 4., N, 44.), 12.5, C::WHITE.a(0.7));
        }
        self.top_pill(g, hits, "Clear", Act::ClipClear, false);
        let hint = if self.find.is_empty() { "Search clipboard".into() } else { self.find.clone() };
        self.n_field(g, hits, T + 2., Some(SEARCH), &hint);
        let view = r(X0, T + 42., WIDE, self.no.size.1.1 - T - 48.);
        let list = self.find_clips();
        if list.is_empty() {
            g.text("Nothing like that", r(A, view.y, N, 30.), 12.5, false, Al::Left, C::WHITE.a(0.65));
        }
        let from = hits.len();
        g.clip(view);
        let mut y = view.y - self.scroll;
        for i in list {
            let (high, at) = (self.clip_high(i), y);
            y += high;
            if y <= view.y || at >= view.y + view.h {
                continue;
            }
            let (a, x) = (Act::Clip(i), Act::ClipDel(i));
            let hot = self.hot(&a) || self.hot(&x) || self.no.key.as_ref() == Some(&x);
            g.fill(r(A, at + 2., N, high - 4.), 8., C::WHITE.a(0.055 + 0.06 * self.warm(&a)));
            let cy = at + high / 2.;
            match self.tabs.clips[i].clone() {
                Clip::Text(s) => {
                    let s = s.trim();
                    match colour(s) {
                        Some(c) => g.fill(r(A + 9., cy - 8., 16., 16.), 4., c),
                        None => g.icon(ROWS, A + 17., cy, 15., C::WHITE.a(0.7), false),
                    }
                    let short: String = s.chars().take(90).collect();
                    g.text(&short, r(A + 36., at, N - 66., high), 12.5, false, Al::Left, Self::white().a(0.95));
                }
                c @ Clip::Picture(_) => {
                    g.pic(&c.key(), r(A + 6., at + 6., 62., high - 12.), 5.);
                    g.text("Picture", r(A + 78., at, 120., high), 12.5, false, Al::Left, Self::white().a(0.95));
                }
            }
            hits.push((r(A, at, N, high), a));
            if hot {
                self.button(g, hits, X, B - 15., cy, x, false, false);
            }
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (y + self.scroll - view.y - view.h).max(0.);
        self.rail(g, view);
    }

    fn n_files(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        if self.files.is_empty() || self.hover_file {
            let q = r(A, T + 2., N, 98.);
            if self.hover_file {
                g.fill(q, 12., BLUE.a(0.16));
            }
            g.dashes(&round_box(q, 12.), C::WHITE.a(if self.hover_file { 0.95 } else { 0.5 }));
            g.icon(FOLDER, MID, q.y + 30., 28., Self::white().a(0.9), false);
            g.text(if self.hover_file { "Let go to keep it here" } else { "Drop files here" }, r(A, q.y + 48., N, 22.), 14., true, Al::Mid, Self::white());
            return g.text("Shortcuts only. Your files stay where they are.", r(A, q.y + 69., N, 18.), 12., false, Al::Mid, C::WHITE.a(0.62));
        }
        self.top_pill(g, hits, "Clear", Act::ClipClear, false);
        if !self.told {
            let a = Act::Grid(!self.grid);
            g.icon(if self.grid { ROWS } else { GRID }, B - 64., 17., 15., Self::white().a(0.65 + 0.35 * self.warm(&a)), false);
            hits.push((r(B - 77., 3., 26., 28.), a));
        }
        let view = r(X0, T + 2., WIDE, self.no.size.1.1 - T - 8.);
        let from = hits.len();
        let (cols, high) = if self.grid { (4, 82.) } else { (1, 40.) };
        g.clip(view);
        for i in 0..self.files.len() {
            let y = view.y + (i / cols) as f32 * high - self.scroll;
            if y + high <= view.y || y >= view.y + view.h {
                continue;
            }
            let (a, x) = (Act::File(i), Act::FileDel(i));
            let hot = self.hot(&a) || self.hot(&x) || self.no.key.as_ref() == Some(&x);
            let k = self.warm(&a).max(self.warm(&x));
            let f = &self.files[i];
            let (there, name, about) = (f.size.is_some(), f.name(), f.about());
            let dim = if there { 1. } else { 0.45 };
            if self.grid {
                let w = N / 4.;
                let q = r(A + (i % 4) as f32 * w, y, w, high);
                g.fill(r(q.x + 2., q.y + 1., w - 4., high - 3.), 9., C::WHITE.a(0.07 * k));
                self.thumb(g, i, r(q.x + 14., q.y + 7., w - 28., 48.));
                g.text(&name, r(q.x + 4., q.y + 58., w - 8., 18.), 12., false, Al::Mid, Self::white().a(dim));
                hits.push((q, a));
                if hot {
                    self.button(g, hits, X, q.x + w - 14., q.y + 14., x, true, false);
                }
                continue;
            }
            self.lit_row(g, r(A, y, N, high), &a);
            self.thumb(g, i, r(A, y + 5., 46., 30.));
            g.text(&name, r(A + 58., y + 2., N - 100., 19.), 13., true, Al::Left, Self::white().a(dim));
            g.text(&about, r(A + 58., y + 19., N - 100., 17.), 11.5, false, Al::Left, C::WHITE.a(0.62 * dim));
            hits.push((r(A - 4., y, N + 8., high), a));
            if hot {
                self.button(g, hits, X, B - 12., y + high / 2., x, false, false);
            }
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (self.files.len().div_ceil(cols) as f32 * high - view.h).max(0.);
        self.rail(g, view);
    }

    /// What does not fit in the row, and what is always here.
    fn more_items(&self) -> Vec<(&'static str, &'static str, Act)> {
        let rest = self.plan.seen().into_iter().skip(plan::TOP).map(|i| (i.show().0, i.show().1, i.act()));
        rest.chain([(PHONES, "Discord", Act::Calling(true)), (SORT, "Customize", Act::Tab(Tab::Plan)), (PALETTE, "Appearance", Act::Styling(true)), (SNIP, "Snip", Act::Shot), (REC, "Record", Act::Record)]).collect()
    }
    /// Everything that has no icon of its own in the row.
    fn n_more(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let all = self.more_items();
        let w = (N - 24.) / 4.;
        for (i, (d, name, a)) in all.into_iter().enumerate() {
            let q = r(A + (i % 4) as f32 * (w + 8.), T + 2. + (i / 4) as f32 * 60., w, 54.);
            let k = self.warm(&a);
            g.fill(q, 11., C::WHITE.a(0.07 + 0.07 * k));
            g.ring(q, 11., C::WHITE.a(0.07), 1.);
            g.icon(d, q.x + w / 2., q.y + 19., 20. - 1.2 * self.pressed(&a), Self::white(), false);
            if d == REC {
                g.dot(q.x + w / 2., q.y + 19., 3., RED);
            }
            if d == INBOX && !self.notes.is_empty() {
                let s = self.notes.len().min(99).to_string();
                g.fill(r(q.x + w / 2. + 7., q.y + 5., 16., 14.), 7., self.app_colour(&self.notes[0]));
                g.text(&s, r(q.x + w / 2. + 7., q.y + 5., 16., 14.), 10., true, Al::Mid, INK);
            }
            g.text(name, r(q.x, q.y + 33., w, 17.), 12., false, Al::Mid, Self::white().a(0.9));
            hits.push((q, a));
        }
    }

    fn n_inbox(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        if !self.allowed {
            let (t, b, a) = if self.packaged { ("Allow EdgeLight to read notifications in Windows settings.", "Open Windows settings", Act::Settings) } else { ("Enable notification access to see Windows alerts here.", "Turn on notifications", Act::Enable) };
            g.text(t, r(A, T + 4., N, 24.), 12.5, false, Al::Left, C::WHITE.a(0.8));
            let q = r(A, T + 38., N, 34.);
            g.fill(q, 10., C::WHITE.a(0.86 + 0.14 * self.warm(&a)));
            g.text(b, q, 13., true, Al::Mid, INK);
            hits.push((q, a));
            return;
        }
        if let Some(n) = self.pop.and_then(|id| self.notes.iter().find(|n| n.id == id)).cloned() {
            return self.n_message(g, hits, &n);
        }
        if !self.told {
            let a = Act::Quiet;
            g.icon(OFF, B - if self.notes.is_empty() { 8. } else { 76. }, 17., 15., if self.quiet { AMBER } else { Self::white().a(0.65 + 0.35 * self.warm(&a)) }, false);
            hits.push((r(B - if self.notes.is_empty() { 20. } else { 88. }, 3., 24., 28.), a));
        }
        if self.notes.is_empty() {
            return g.text(if self.quiet { "No new notifications. Quiet mode is on." } else { "No new notifications" }, r(A, T + 6., N, 34.), 12.5, false, Al::Left, C::WHITE.a(0.7));
        }
        self.top_pill(g, hits, "Clear", Act::Clear, false);
        let view = r(X0, T + 2., WIDE, self.no.size.1.1 - T - 8.);
        let from = hits.len();
        let now = now_ms();
        g.clip(view);
        for (i, n) in self.notes.clone().iter().enumerate() {
            let y = view.y + i as f32 * 46. - self.scroll;
            if y + 46. <= view.y || y >= view.y + view.h {
                continue;
            }
            let (a, x) = (Act::Row(n.id), Act::Dismiss(n.id));
            self.lit_row(g, r(A, y, N, 46.), &a);
            let hot = self.hot(&a) || self.hot(&x) || self.no.key.as_ref() == Some(&x);
            let dim = if self.muted.contains(&n.app) { 0.55 } else { 1. };
            if i > 0 {
                g.fill(r(A + 44., y, N - 44., 1.), 0., C::WHITE.a(0.1));
            }
            self.badge(g, n, r(A, y + 8., 30., 30.));
            g.text(&n.who, r(A + 44., y + 4., N - 100., 20.), 13.5, true, Al::Left, Self::white().a(dim));
            g.text(if n.text.is_empty() { &n.app } else { &n.text }, r(A + 44., y + 22., N - 44. - if hot { 34. } else { 0. }, 18.), 12.5, false, Al::Left, C::WHITE.a(0.68 * dim));
            if !hot {
                g.text(&ago(now - n.ms), r(B - 44., y + 4., 44., 20.), 11.5, false, Al::Right, C::WHITE.a(0.6));
            }
            hits.push((r(A - 4., y, N + 8., 46.), a));
            if hot {
                self.button(g, hits, X, B - 12., y + 23., x, false, false);
            }
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (self.notes.len() as f32 * 46. - view.h).max(0.);
        self.rail(g, view);
    }
    /// One message, and the place to answer it.
    fn n_message(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, n: &Note) {
        let (y, on) = (T + 4., self.muted.contains(&n.app));
        self.badge(g, n, r(A, y, 34., 34.));
        g.text(&n.who, r(A + 46., y - 2., N - 46. - 100., 20.), 14., true, Al::Left, Self::white());
        let when = match ago(now_ms() - n.ms).as_str() { "now" => "now".into(), t => format!("{t} ago") };
        g.text(&format!("{} · {when}", n.app), r(A + 46., y + 17., N - 46. - 100., 18.), 12., false, Al::Left, C::WHITE.a(0.6));
        self.button(g, hits, OUT_OF, B - 78., y + 17., Act::OpenApp(n.id), false, false);
        self.button(g, hits, OFF, B - 44., y + 17., Act::Mute(n.app.clone()), on, false);
        if on {
            g.dot(B - 34., y + 7., 3., AMBER);
        }
        self.button(g, hits, X, B - 10., y + 17., Act::Dismiss(n.id), false, false);
        let high = self.said_high();
        let view = r(A, y + 40., N, high + 2.);
        let s: String = if n.text.is_empty() { &n.app } else { &n.text }.chars().take(700).collect();
        let all = g.measure(&s, 13.5, false, N);
        g.clip(view);
        g.para(&s, r(A, view.y - self.scroll, N, all + 40.), 13.5, Self::white().a(0.93));
        g.unclip();
        self.reach = (all - view.h).max(0.);
        self.rail(g, view);
        let one: String = n.who.split_whitespace().next().unwrap_or("them").chars().take(18).collect();
        self.n_field(g, hits, self.no.size.1.1 - 44., None, &format!("Reply to {one}"));
    }

    fn n_calendar(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let today = local_ms().div_euclid(DAY);
        let (y, m) = (self.wid.month.div_euclid(12), self.wid.month.rem_euclid(12));
        self.top_pill(g, hits, "Today", Act::Day(today), false);
        let (s, a) = (format!("{} {y}", MONTHS[m as usize]), Act::MonthView);
        let wide = g.across(&s, 15.) * 1.16;
        g.text(&s, r(A, T + 3., wide + 6., 24.), 15., true, Al::Left, Self::white());
        g.icon(DOWN, A + wide + 17., T + 16., 14., Self::white().a(0.7 + 0.3 * self.warm(&a)), false);
        hits.push((r(A, T + 2., wide + 30., 27.), a));
        let week = self.wid.day - (weekday(self.wid.day) - self.wid.local.first_day).rem_euclid(7);
        let (back, on) = if self.no.month { (Act::Month(-1), Act::Month(1)) } else { (Act::Day(self.wid.day - 7), Act::Day(self.wid.day + 7)) };
        self.button(g, hits, LEFT, B - 42., T + 15., back, true, false);
        self.button(g, hits, RIGHTWARDS, B - 9., T + 15., on, true, false);
        let w = N / 7.;
        let mut y = T + 36.;
        if self.no.month {
            let (start, _) = self.grid_of();
            for i in 0..7 {
                g.text(&DAYS[weekday(start + i) as usize][..2], r(A + i as f32 * w, y, w, 16.), 11.5, false, Al::Mid, C::WHITE.a(0.6));
            }
            for i in 0..self.weeks() * 7 {
                let d = start + i;
                let (cx, cy) = (A + ((i % 7) as f32 + 0.5) * w, y + 20. + ((i / 7) as f32 + 0.5) * 24.);
                let (_, dm, dd) = widgets::civil(d);
                let a = Act::Day(d);
                if d == today { g.dot(cx, cy, 11., self.warmth()) } else if d == self.wid.day { g.ring(r(cx - 11., cy - 11., 22., 22.), 11., C::WHITE.a(0.8), 1.2) } else { g.dot(cx, cy, 11., C::WHITE.a(0.12 * self.warm(&a))) }
                g.text(&dd.to_string(), r(cx - 20., cy - 9., 40., 18.), 12.5, d == today, Al::Mid, if d == today { INK } else { Self::white().a(if dm == m + 1 { 1. } else { 0.4 }) });
                if self.wid.on(d).next().is_some() {
                    g.dot(cx + 12., cy - 8., 2., AMBER);
                }
                hits.push((r(cx - w / 2., cy - 12., w, 24.), a));
            }
            y += 20. + self.weeks() as f32 * 24.;
        } else {
            for i in 0..7 {
                let d = week + i;
                let (q, a) = (r(A + i as f32 * w, y, w, 46.), Act::Day(d));
                let (on, k) = (d == self.wid.day, self.warm(&a));
                if on || k > 0. {
                    g.fill(r(q.x + 2., q.y, w - 4., 46.), 9., if on { AMBER.a(0.22) } else { C::WHITE.a(0.07 * k) });
                }
                if i > 0 {
                    g.fill(r(q.x, q.y + 9., 1., 28.), 0., C::WHITE.a(0.1));
                }
                let c = if d == today { AMBER } else { Self::white() };
                g.text(&DAYS[weekday(d) as usize][..3], r(q.x, q.y + 4., w, 17.), 11.5, false, Al::Mid, c.a(if d == today { 1. } else { 0.6 }));
                g.text(&widgets::civil(d).2.to_string(), r(q.x, q.y + 21., w, 20.), 14., d == today, Al::Mid, c);
                if self.wid.on(d).next().is_some() {
                    g.dot(q.x + w / 2., q.y + 42.5, 1.8, AMBER);
                }
                hits.push((q, a));
            }
            y += 54.;
        }
        g.fill(r(A, y - 3., N, 1.), 0., C::WHITE.a(0.13));
        let low = self.no.size.1.1;
        let view = r(X0, y, WIDE, low - y - 48.);
        let list: Vec<(usize, widgets::Rem)> = self.wid.on(self.wid.day).map(|(i, m)| (i, m.clone())).collect();
        if list.is_empty() {
            let (_, sm, sd) = widgets::civil(self.wid.day);
            g.text(&format!("Nothing planned for {sd} {}", MONTHS[sm as usize - 1]), r(A, y, N, 28.), 12.5, false, Al::Left, C::WHITE.a(0.55));
        }
        self.reach = (list.len() as f32 * 28. - view.h).max(0.);
        let from = hits.len();
        g.clip(view);
        for (k, (i, m)) in list.into_iter().enumerate() {
            let y = view.y + k as f32 * 28. - self.scroll;
            if y + 28. <= view.y || y >= view.y + view.h {
                continue;
            }
            g.fill(r(A, y + 6., 3., 16.), 1.5, AMBER);
            g.text(&m.text, r(A + 13., y, N - 110., 28.), 13., false, Al::Left, Self::white().a(if m.rung && m.timed { 0.55 } else { 1. }));
            if m.timed {
                g.text(&self.wid.local.time(m.ms), r(B - 92., y, 68., 28.), 12.5, false, Al::Right, C::WHITE.a(0.7));
            }
            self.button(g, hits, X, B - 8., y + 14., Act::Forget(i), false, false);
        }
        g.unclip();
        within(hits, from, view);
        self.rail(g, view);
        self.n_field(g, hits, low - 42., Some(ADD), "Add a reminder, like Meeting 6pm");
    }

    fn n_apps(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let open = self.tabs.programs.iter().filter(|p| !p.windows.is_empty()).count();
        if open > 0 && !self.told {
            g.text(&format!("{open} open"), r(B - 80., 7., 80., 20.), 12., false, Al::Right, C::WHITE.a(0.65));
        }
        let hint = if self.find.is_empty() { "Find an app".into() } else { self.find.clone() };
        self.n_field(g, hits, T + 2., Some(SEARCH), &hint);
        let view = r(X0, T + 42., WIDE, self.no.size.1.1 - T - 48.);
        let list = self.find_apps();
        if list.is_empty() {
            g.text(if self.tabs.programs.is_empty() { "Loading apps…" } else { "No app like that is running" }, r(A, view.y, N, 36.), 12.5, false, Al::Left, C::WHITE.a(0.65));
        }
        let from = hits.len();
        g.clip(view);
        for (k, i) in list.iter().copied().enumerate() {
            let y = view.y + k as f32 * 40. - self.scroll;
            if y + 40. <= view.y || y >= view.y + view.h {
                continue;
            }
            let p = self.tabs.programs[i].clone();
            let (a, x) = (Act::Switch(i), Act::Quit(i));
            let front = !p.windows.is_empty();
            let hot = front && (self.hot(&a) || self.hot(&x) || self.no.key.as_ref() == Some(&x));
            if front {
                self.lit_row(g, r(A, y, N, 40.), &a);
            }
            let q = r(A, y + 7., 26., 26.);
            if !g.pic(&p.exe, q, 6.) {
                g.fill(q, 7., brand(&p.name).filter(|_| front).map_or(C::WHITE.a(0.14), seen));
                g.text(&initial(&p.name), q, 12.5, true, Al::Mid, if brand(&p.name).is_some() && front { INK } else { Self::white() });
            }
            let mem = if p.mb >= 1000 { format!("{:.1} GB", p.mb as f32 / 1024.) } else { format!("{} MB", p.mb) };
            let title = p.title.rsplit_once(" - ").filter(|(_, n)| n.contains(&p.name) || p.name.contains(n)).map_or(p.title.as_str(), |t| t.0);
            let sub = if front { title } else { "In the background" };
            g.text(&p.name, r(A + 38., y + 2., N - 130., 20.), 13., true, Al::Left, Self::white().a(if front { 1. } else { 0.75 }));
            g.text(if sub.is_empty() { "Open" } else { sub }, r(A + 38., y + 19., N - 110., 17.), 11.5, false, Al::Left, C::WHITE.a(0.6));
            if !hot {
                g.text(&mem, r(B - 66., y, 66., 40.), 12., false, Al::Right, C::WHITE.a(0.65));
            }
            if front {
                hits.push((r(A - 4., y, N + 8., 40.), a));
            }
            if hot {
                self.button(g, hits, X, B - 12., y + 20., x, false, false);
            }
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (list.len() as f32 * 40. - view.h).max(0.);
        self.rail(g, view);
    }

    fn n_call(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let Some(c) = self.call.clone() else {
            self.discord_icon(g, r(A, T + 10., 30., 30.));
            g.text("No call right now", r(A + 44., T + 5., N - 44., 20.), 14., true, Al::Left, Self::white());
            return g.text("It shows here when a Discord call begins.", r(A + 44., T + 24., N - 44., 18.), 12.5, false, Al::Left, C::WHITE.a(0.65));
        };
        self.call_icon(g, r(A, T + 5., 32., 32.), &c);
        g.fill(r(A + 43., T + 6., 1., 30.), 0., C::WHITE.a(0.2));
        let when = self.call_time(&c);
        g.text(if c.channel.is_empty() { "Discord call" } else { &c.channel }, r(A + 55., T + 2., N - 55. - 86., 20.), 14.5, true, Al::Left, Self::white());
        let state = match (c.mute, c.deaf) { (_, true) => "Muted · Deafened".into(), (true, _) => "Muted".into(), _ if c.people.is_empty() => c.server.clone(), _ => format!("{}{} in voice", if c.server.is_empty() { String::new() } else { format!("{} · ", c.server) }, c.people.len() + c.others) };
        g.text(&state, r(A + 55., T + 20., N - 55. - 86., 18.), 12., false, Al::Left, if c.mute { SALMON } else { C::WHITE.a(0.65) });
        g.text(&when, r(B - 84., T + 2., 84., 20.), 13., false, Al::Right, Self::white().a(0.9));
        let a = Act::CallShow;
        g.text("In Discord", r(B - 60., T + 20., 60., 18.), 12., false, Al::Right, C::WHITE.a(0.6 + 0.4 * self.warm(&a)));
        hits.push((r(B - 60., T + 18., 60., 22.), a));
        let low = self.no.size.1.1;
        let view = r(X0, T + 46., WIDE, low - T - 46. - 76.);
        let n = c.people.len();
        g.clip(view);
        let w = N / 6.;
        for i in 0..n + usize::from(c.others > 0) {
            let (cx, y) = (A + ((i % 6) as f32 + 0.5) * w, view.y + (i / 6) as f32 * 58. - self.scroll);
            if y + 58. <= view.y || y >= view.y + view.h {
                continue;
            }
            let Some(mut p) = c.people.get(i).cloned() else {
                g.dot(cx, y + 18., 16., C::WHITE.a(0.12));
                g.text(&format!("+{}", c.others), r(cx - 20., y + 8., 40., 20.), 12.5, true, Al::Mid, Self::white());
                continue;
            };
            if p.you {
                (p.mute, p.deaf) = (c.mute, c.deaf);
            }
            self.face_of(g, &c, &p, cx, y + 18., 16.);
            g.text(if p.you { "You" } else { &p.name }, r(cx - w / 2. + 2., y + 37., w - 4., 17.), 11.5, false, Al::Mid, Self::white().a(if p.mute { 0.65 } else { 0.95 }));
        }
        g.unclip();
        self.reach = (self.faces_rows() as f32 * 58. - view.h).max(0.);
        self.rail(g, view);
        g.icon(PHONES, A + 8., low - 62., 15., C::WHITE.a(0.75), false);
        self.slide_at[2] = self.slider(g, hits, A + 30., low - 62., N - 76., c.vol, Self::white(), Act::CallVol);
        g.text(&format!("{:.0}%", c.vol * 100.), r(B - 40., low - 71., 40., 18.), 12., false, Al::Right, C::WHITE.a(0.75));
        self.call_buttons(g, hits, A, low - 42., N, 30., &c);
        // Whether who is there stays in sight over other programs.
        self.top_pill(g, hits, "Always", Act::Flag(9), self.style.on[9]);
    }

    fn n_controls(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        for (y, d, k, a) in [(T + 14., VOL, Some(self.vol), Act::Vol), (T + 42., SUN, self.tabs.states.bright, Act::Bright)] {
            g.icon(d, A + 9., y, 17., Self::white().a(0.9), false);
            let Some(k) = k else {
                g.text("Brightness unavailable", r(A + 30., y - 10., 200., 20.), 12., false, Al::Left, C::WHITE.a(0.55));
                break;
            };
            g.text(&format!("{:.0}%", k * 100.), r(B - 40., y - 10., 40., 20.), 12.5, false, Al::Right, C::WHITE.a(0.8));
            let at = self.slider(g, hits, A + 32., y, N - 80., k, self.warmth(), a.clone());
            if a == Act::Vol { self.tabs.vol_at = at } else { self.tabs.bright_at = at }
        }
        let w = (N - 30.) / 6.;
        for (i, (c, d, name)) in tabs::TILES.into_iter().enumerate() {
            let q = r(A + (i % 6) as f32 * (w + 6.), T + 62. + (i / 6) as f32 * 56., w, 50.);
            let state = (i < SWITCHES).then(|| self.tabs.states.on[i]);
            let (on, there, a) = (state == Some(Some(true)), state != Some(None), Act::Press(c));
            let k = if there { self.warm(&a) } else { 0. };
            g.fill(q, 10., if on { self.warmth().a(0.86 + 0.1 * k) } else { C::WHITE.a(0.07 + 0.07 * k) });
            let ink = if on { INK } else { Self::white().a(if there { 0.92 } else { 0.35 }) };
            g.icon(d, q.x + w / 2., q.y + 18., 18. - 1.3 * self.pressed(&a), ink, false);
            g.text(if c == Ctl::Mic { "Mic off" } else { name }, r(q.x, q.y + 31., w, 15.), 10.5, false, Al::Mid, ink);
            if there {
                hits.push((q, a));
            }
        }
        for (i, (name, value, k)) in laptop().into_iter().enumerate() {
            let w = (N - 24.) / 3.;
            let (x, y) = (A + i as f32 * (w + 12.), T + 64. + 112.);
            g.text(name.trim_end_matches(" used"), r(x, y, w, 17.), 11.5, false, Al::Left, C::WHITE.a(0.6));
            g.text(value.trim_end_matches(" free"), r(x, y, w, 17.), 11.5, true, Al::Right, Self::white().a(0.9));
            Self::bar(g, x, y + 21., w, k, C::WHITE.a(0.7));
        }
    }

    fn n_looks(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        self.top_pill(g, hits, "Reset", Act::Reset, false);
        let view = r(X0, T + 2., WIDE, self.no.size.1.1 - T - 8.);
        let from = hits.len();
        g.clip(view);
        let y0 = view.y - self.scroll;
        let mut y = y0;
        let head = |g: &mut Gfx, s: &str, y: f32| g.text(s, r(A, y, N, 22.), 14., true, Al::Left, C::WHITE);
        head(g, "Shape", y);
        y += 26.;
        let w = (N - 32.) / 5.;
        for (i, (l, name)) in LOOKS.into_iter().enumerate() {
            let (q, a, on) = (r(A + i as f32 * (w + 8.), y, w, 38.), Act::Shape(l), self.look == l);
            g.fill(q, 8., C::WHITE.a(0.06 + 0.06 * self.warm(&a)));
            g.ring(q, 8., if on { self.warmth() } else { C::WHITE.a(0.14) }, if on { 1.8 } else { 1. });
            let c = C::WHITE.a(0.85);
            match l {
                Look::Notch => g.fill(r(q.x + w / 2. - 13., q.y + 1., 26., 7.), 3.5, c),
                Look::Glass => g.fill(r(q.x + w - 17., q.y + 7., 16., 24.), 4., C::WHITE.a(0.4)),
                Look::Flow => g.line(&(0..=12).map(|i| (q.x + w - 2. - 12. * (-((i as f32 - 6.) / 2.6).powi(2)).exp(), q.y + 4. + i as f32 * 2.5)).collect::<Vec<_>>(), c, 1.6),
                Look::Record => {
                    g.ring(r(q.x + w / 2. - 9., q.y + 10., 18., 18.), 9., c, 1.4);
                    g.dot(q.x + w / 2., q.y + 19., 2.5, c);
                }
                Look::Float => g.ring(r(q.x + w - 22., q.y + 7., 16., 24.), 6., c, 1.4),
            }
            g.text(name, r(q.x, q.y + 40., w, 17.), 12., on, Al::Mid, Self::white().a(if on { 1. } else { 0.75 }));
            hits.push((r(q.x, q.y, w, 58.), a));
        }
        y += 68.;
        head(g, "Material", y);
        y += 26.;
        for (i, (t, name)) in style::THEMES.into_iter().enumerate() {
            let (q, a, on) = (r(A + i as f32 * (w + 8.), y, w, 34.), Act::Theme(t), self.style.theme == t);
            let c = match t { style::Theme::Obsidian => (C(0.1, 0.11, 0.13, 1.), C(0.05, 0.055, 0.07, 1.)), style::Theme::Crystal => (C(0.45, 0.52, 0.58, 1.), C(0.24, 0.3, 0.36, 1.)), style::Theme::Champagne => (C(0.5, 0.42, 0.33, 1.), C(0.26, 0.2, 0.15, 1.)), style::Theme::Aurora => (C(0.34, 0.26, 0.56, 1.), C(0.16, 0.4, 0.5, 1.)), style::Theme::Liquid => (C(0.75, 0.82, 0.92, 1.), C(0.42, 0.5, 0.66, 1.)) };
            g.shape_run(&round_box(q, 8.), (q.x, q.y), (q.x + w, q.y + 34.), &[(0., c.0), (1., c.1)], 1.);
            g.ring(q, 8., if on { self.warmth() } else { C::WHITE.a(0.2 + 0.3 * self.warm(&a)) }, if on { 1.8 } else { 1. });
            g.text(if t == style::Theme::Liquid { "Liquid" } else { name }, r(q.x - 3., q.y + 36., w + 6., 17.), 11.5, on, Al::Mid, Self::white().a(if on { 1. } else { 0.75 }));
            hits.push((r(q.x, q.y, w, 54.), a));
        }
        y += 64.;
        for (i, (name, k, say, a)) in [("Opacity", self.style.cover, format!("{:.0}%", 80. + self.style.cover * 20.), Act::Cover), ("Blur", self.style.blur, "Side".into(), Act::Blur)].into_iter().enumerate() {
            g.text(name, r(A, y, 70., 26.), 13., false, Al::Left, Self::white());
            g.text(&say, r(B - 40., y, 40., 26.), 12., false, Al::Right, C::WHITE.a(0.75));
            self.slide_at[i] = self.slider(g, hits, A + 76., y + 13., N - 124., k, Self::white(), a);
            y += 28.;
        }
        g.text("The notch has no blur; that is for the shapes at the side.", r(A, y - 4., N, 18.), 11.5, false, Al::Left, C::WHITE.a(0.5));
        y += 20.;
        g.text("Accent", r(A, y, 70., 26.), 13., false, Al::Left, Self::white());
        self.accents(g, hits, A + 90., y + 2.5);
        y += 34.;
        for i in [4, 0, 1, 5, 3] {
            g.fill(r(A, y, N, 1.), 0., C::WHITE.a(0.11));
            let (q, a) = (r(A, y, N, 32.), Act::Flag(i));
            g.text(if i == 4 && !self.style.on[4] { "Hide only when an app fills the screen" } else { style::FLAGS[i].1 }, q, 13., false, Al::Left, Self::white());
            self.switch_at(g, B - 34., y + 7., self.style.on[i] != (i == 3), &a);
            hits.push((q, a));
            y += 32.;
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (y - y0 + 6. - view.h).max(0.);
        self.rail(g, view);
    }
}
const COPPER: C = C(1., 0.73, 0.5, 1.);
const AMBER: C = C(0.98, 0.78, 0.45, 1.);
const LEAF: C = C(0.62, 0.8, 0.56, 1.);
const BLUE: C = C(0.45, 0.68, 1., 1.);
const SALMON: C = C(1., 0.55, 0.53, 1.);

/// "#FFB98A" is shown as the colour it names.
fn colour(s: &str) -> Option<C> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(h, 16).ok()?;
    let p = |s: u32| (n >> s & 255) as f32 / 255.;
    Some(C(p(16), p(8), p(0), 1.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_moves_softly_and_turns_round_anywhere() {
        let size = |p| shape_at(p, 1., REST, (384., 260.));
        // At 60 and at 144 pictures a second it is at the same place at the same time.
        let run = |hz: f32, secs: f32| { let mut s = (0., 0.); for _ in 0..(hz * secs).round() as u32 { s = spring(s, 1., OPENS, 1. / hz); } s.0 };
        for t in [0.05, 0.1, 0.2] {
            assert!((run(60., t) - run(144., t)).abs() < 0.03, "{t}");
        }
        assert!(run(60., 0.15) > 0.8 && run(60., 0.5) == 1.);
        // No step is a jump, also when it turns round half way, and it never goes too far.
        let (mut s, mut was, mut pace) = ((0f32, 0f32), size(0.).0, 0f32);
        for i in 0..90 {
            let to = if (9..30).contains(&i) { 0. } else { 1. };
            s = spring(s, to, if to > s.0 { OPENS } else { SHUTS }, 1. / 60.);
            let w = size(s.0).0;
            let step = w - was;
            assert!(step.abs() < 46. && (step - pace).abs() < 46. && (0. ..=1.).contains(&s.0), "{i}: {step} after {pace}");
            (was, pace) = (w, step);
        }
        assert!(s == (1., 0.) && size(1.) == (384., 260., 1., 0.) && size(0.).3 == 0.);
        assert!(shape_at(0., 0., REST, (384., 260.)) == (LINE.0, LINE.1, 0., 1.));
    }
    /// A joined pop-up is there long enough, however many mute.
    #[test]
    fn who_comes_is_told_before_who_mutes() {
        let (mut a, mut g, _rx) = start();
        a.go(Mode::Shut, 0.);
        a.later.clear();
        a.go(Mode::Shut, 0.);
        let who = |a: &App| a.peek.as_ref().map(|p| p.who.clone()).unwrap_or_default();
        let hush = |a: &mut App, g: &mut Gfx, n: &str| a.hear(Msg::Hushed(n.into(), "muted"), g);
        let moved = |a: &mut App, g: &mut Gfx, n: &str| a.hear(Msg::Moved { joined: vec![n.into()], left: vec![], channel: "L".into() }, g);
        hush(&mut a, &mut g, "A");
        moved(&mut a, &mut g, "Nova");
        assert!(who(&a) == "Nova", "at once");
        a.after.clear();
        for n in ["A", "B", "C", "D"] { hush(&mut a, &mut g, n); }
        moved(&mut a, &mut g, "Riya");
        assert!(who(&a) == "Nova" && a.after.iter().all(|x| !matches!(x, After::PeekFor(ms) if *ms < 1200)));
        a.peek_over();
        assert!(who(&a) == "Riya");
        a.peek_over();
        assert!(who(&a) == "C" && a.later.len() == 1);
        a.peek_over();
        a.peek_over();
        assert!(a.mode == Mode::Shut);
        // Nobody knows why it is stuck: this always helps.
        a.hidden = true;
        a.no.over = true;
        a.down = Some(Act::Grab);
        a.refresh();
        drawn(&mut a, &mut g);
        a.mouse_move(MID, 9.);
        a.hover_in();
        assert!(a.mode == Mode::Open && !a.hidden);
    }
    fn song() -> Msg {
        Msg::Song(Some(Song { title: "t".into(), artist: "a".into(), len: 90., at: 1., playing: true }))
    }
    fn start() -> (App, Gfx, std::sync::mpsc::Receiver<Cmd>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
        a.look = Look::Notch;
        a.dark();
        let note = |id| Note { id, app: "Discord".into(), aumid: "x".into(), site: String::new(), who: format!("Riya {id}"), text: "hello ".repeat(60), ms: 0 };
        a.hear(Msg::Notes(Some((1..=9).map(note).collect())), &mut g);
        a.hear(song(), &mut g);
        let people = (0..20).map(|i| crate::discord::Person { name: format!("P{i}"), you: i == 0, ..Default::default() }).collect();
        a.hear(Msg::Mixer((0..7).map(|i| Chan { name: format!("App {i}"), exe: String::new(), vol: 0.5 }).collect()), &mut g);
        a.hear(Msg::Programs((0..9).map(|i| crate::system::Proc { name: format!("App {i}"), mb: 9, windows: vec![i], title: "x".into(), exe: String::new() }).collect()), &mut g);
        a.hear(Msg::Call(Some(Call { channel: "Lounge".into(), since: now_ms(), people, vol: 1., leave: true, ..Call::default() })), &mut g);
        a.hear(Msg::Lyrics("t".into(), Lyrics::Timed((0..40).map(|i| (i as f32 * 2., format!("line {i}"))).collect())), &mut g);
        a.hear(Msg::States(crate::system::States { on: [Some(true); SWITCHES], bright: Some(0.5) }), &mut g);
        a.tabs.todo = (0..12).map(|i| (i > 8, format!("task {i}"))).collect();
        a.files = (0..9).map(|_| Item::new(std::env::current_exe().unwrap())).collect();
        for i in 0..9 {
            a.clip(Clip::Text(format!("copied {i}")));
        }
        a.peek_over();
        (a, g, rx)
    }
    fn drawn(a: &mut App, g: &mut Gfx) {
        for _ in 0..60 {
            a.step(0.02);
        }
        a.no.size.0 = a.no.size.1;
        let v = a.view();
        g.origin = (v.x as i32, v.y as i32);
        g.size(v.w as i32, v.h as i32).unwrap();
        g.begin(1.).unwrap();
        a.draw(g);
        a.was = None;
        a.no.size.0 = a.no.size.1;
        g.begin(1.).unwrap();
        a.draw(g);
    }
    fn press(a: &mut App, want: &Act) {
        let q = a.hits.iter().rev().find(|h| h.1 == *want).unwrap_or_else(|| panic!("{want:?} is not there")).0;
        let (x, y) = (q.x + q.w / 2., q.y + q.h / 2.);
        a.mouse_move(x, y);
        a.mouse_down(x, y);
        a.mouse_up(x, y);
    }
    #[test]
    fn every_page_is_reached_and_stays_inside() {
        let (mut a, mut g, _rx) = start();
        a.reveal(false);
        assert!(a.mode == Mode::Open);
        let row = |t| vec![Act::Tab(t)];
        let more = |x: Act| vec![Act::Tab(Tab::More), x];
        let mut pages = vec![row(Tab::Music), vec![Act::Tab(Tab::Music), Act::Words3], vec![Act::Tab(Tab::Music), Act::Words3], row(Tab::Mixer), row(Tab::Todo), row(Tab::Clips), vec![Act::Files], row(Tab::More)];
        pages.extend(FACES.map(|f| vec![Act::Tab(Tab::Clock), Act::Turn(f.0)]));
        pages.extend([Act::Tab(Tab::Notes), Act::Tab(Tab::Calendar), Act::Tab(Tab::Apps), Act::Calling(true), Act::Tab(Tab::Controls), Act::Styling(true)].map(more));
        pages.push(vec![Act::Tab(Tab::More), Act::Tab(Tab::Calendar), Act::MonthView]);
        for p in pages {
            for x in &p {
                drawn(&mut a, &mut g);
                press(&mut a, x);
                assert!(a.mode == Mode::Open, "{p:?}");
            }
            for way in [0., -99.] {
                a.wheel(way);
                drawn(&mut a, &mut g);
                let h = a.no.size.1.1;
                assert!(h + SHADOW <= NH && h > 80., "{p:?}: {h}");
                for (q, x) in &a.hits {
                    assert!(q.x >= X0 - 1. && q.x + q.w <= X0 + WIDE + 1. && q.y >= 0. && q.y + q.h <= h + 0.5, "{p:?} {x:?} {q:?} in {h}");
                }
                // The same icons are always in the same places.
                assert!(a.hits.iter().any(|q| q.1 == Act::Tab(Tab::More) && (q.0.x - (A + 9. + 8. * 28. - 14.)).abs() < 0.1));
            }
            a.scroll = 0.;
        }
        a.tabs.todo.clear();
    }
    #[test]
    fn it_gives_way_to_programs_and_comes_back() {
        let (mut a, mut g, rx) = start();
        a.go(Mode::Shut, 0.);
        drawn(&mut a, &mut g);
        assert!(!a.ghost() && a.hits.iter().any(|h| h.1 == Act::Grab));
        // Who is in the call and the words would stay.
        (a.style.on[9], a.style.on[10]) = (false, false);
        drawn(&mut a, &mut g);
        std::thread::sleep(std::time::Duration::from_millis(340));
        a.in_front(true);
        // Half way it turns round without a jump.
        for _ in 0..5 { a.step(0.016); }
        let half = a.now();
        a.in_front(false);
        a.step(0.);
        assert!((a.now().0 - half.0).abs() < 0.1 && half.0 < a.rest().0 && half.0 > 52.);
        a.in_front(true);
        drawn(&mut a, &mut g);
        // A light under the mouse may still be going out.
        std::thread::sleep(std::time::Duration::from_millis(360));
        assert!(a.ghost() && a.hits.is_empty() && !a.moving() && a.ticking() == 0);
        // What was open last is there again, and a program in front does not
        // close what the mouse is on.
        a.reveal(false);
        drawn(&mut a, &mut g);
        press(&mut a, &Act::Tab(Tab::Todo));
        a.in_front(true);
        assert!(a.mode == Mode::Open && a.tab == Tab::Todo);
        assert!(!a.mouse_move(X0 - 20., 20.) || a.over.is_none());
        a.hover_out();
        assert!(a.mode == Mode::Shut);
        // News comes and goes, and the page is still the same.
        let n = |id| Note { id, app: "Mail".into(), aumid: "m".into(), site: String::new(), who: "x".into(), text: "x".into(), ms: 0 };
        let mut v = a.notes.clone();
        v.push(n(77));
        a.hear(Msg::Notes(Some(v)), &mut g);
        assert!(a.mode == Mode::Peek && a.tab == Tab::Notes);
        drawn(&mut a, &mut g);
        a.peek_over();
        assert!(a.mode == Mode::Shut && a.tab == Tab::Todo);
        // Words that are being written keep it open.
        a.reveal(false);
        drawn(&mut a, &mut g);
        press(&mut a, &Act::Field);
        a.hover_out();
        a.in_front(true);
        assert!(a.mode == Mode::Open && a.typing && a.after.contains(&After::ShowField));
        a.unpop();
        // Every move of the mouse across it is told to nobody else.
        let _ = rx.try_iter().count();
        a.tabs.todo.clear();
    }
    #[test]
    fn news_does_not_stand_in_the_way() {
        let (mut a, mut g, _rx) = start();
        for (note, press) in [(false, false), (false, true), (true, false)] {
            a.go(Mode::Shut, 0.);
            a.later.clear();
            a.go(Mode::Shut, 0.);
            a.mouse_lost();
            drawn(&mut a, &mut g);
            // The mouse comes, and in this very moment somebody mutes.
            a.mouse_move(MID, 9.);
            if press { a.mouse_down(MID, 9.); }
            if note { a.peek = a.notes.first().cloned(); a.go(Mode::Peek, 0.); } else { a.hear(Msg::Hushed("Kabir".into(), "muted"), &mut g); }
            drawn(&mut a, &mut g);
            assert!(a.mode == Mode::Peek);
            if press { a.mouse_up(MID, 9.); } else { a.hover_in(); }
            assert!(a.mode == Mode::Open && !a.typing && a.pop.is_some() == note, "{note} {press}");
            drawn(&mut a, &mut g);
            a.unpop();
        }
    }
    #[test]
    fn a_press_that_slips_off_does_not_block_it() {
        let (mut a, mut g, _rx) = start();
        a.go(Mode::Shut, 0.);
        drawn(&mut a, &mut g);
        a.mouse_move(MID, 9.);
        a.mouse_down(MID, 9.);
        assert!(a.after.contains(&After::Capture(true)));
        a.hover_in();
        assert!(a.mode == Mode::Shut, "pressed just now");
        a.mouse_move(MID, 400.);
        a.mouse_up(MID, 400.);
        a.mouse_move(MID, 9.);
        a.hover_in();
        assert!(a.mode == Mode::Open);
        // The same when Windows takes the mouse away, or another program comes.
        for lost in [App::let_go, App::mouse_lost] {
            a.go(Mode::Shut, 0.);
            for _ in 0..40 { a.step(0.05); }
            drawn(&mut a, &mut g);
            a.mouse_lost();
            a.mouse_move(MID, 9.);
            a.mouse_down(MID, 9.);
            lost(&mut a);
            a.mouse_lost();
            a.mouse_move(MID, 9.);
            a.hover_in();
            assert!(a.mode == Mode::Open);
        }
    }
    #[test]
    fn the_keyboard_reaches_everything() {
        let (mut a, mut g, rx) = start();
        a.reveal(false);
        a.key_ready();
        drawn(&mut a, &mut g);
        press(&mut a, &Act::Tab(Tab::Mixer));
        drawn(&mut a, &mut g);
        let all = a.hits.iter().filter(|h| !matches!(h.1, Act::Body)).count();
        let mut seen = vec![];
        for _ in 0..all {
            a.key_step(false);
            seen.push(a.no.key.clone().unwrap());
        }
        assert!(seen.len() == all && seen.contains(&Act::Vol) && seen.contains(&Act::Level(0)));
        a.no.key = Some(Act::Level(0));
        let _ = rx.try_iter().count();
        assert!(a.key_slide(1.) && (a.no.mixer[0].vol - 0.55).abs() < 0.01);
        assert!(rx.try_iter().any(|c| matches!(c, Cmd::Level(n, _) if n == "App 0")));
        a.no.key = Some(Act::Tab(Tab::Music));
        a.key_press();
        assert!(a.tab == Tab::Music);
        a.tabs.todo.clear();
    }
    #[test]
    fn a_message_is_answered_in_the_notch() {
        let (mut a, mut g, rx) = start();
        a.reveal(false);
        a.act(Act::Tab(Tab::Notes));
        drawn(&mut a, &mut g);
        press(&mut a, &Act::Row(1));
        assert!(a.pop == Some(1) && a.typing && a.field_of == 1);
        drawn(&mut a, &mut g);
        for x in [Act::Send, Act::Dismiss(1), Act::OpenApp(1), Act::Mute("Discord".into())] {
            assert!(a.hits.iter().any(|h| h.1 == x), "{x:?}");
        }
        // A long message can be read to its end while it is answered.
        assert!(a.wheel(-9.) && a.scroll > 0.);
        a.reply("yes");
        assert!(rx.try_iter().any(|c| matches!(c, Cmd::Reply { text, .. } if text == "yes")) && a.mode == Mode::Shut);
        a.tabs.todo.clear();
    }
    #[test]
    fn colours_are_known_by_their_numbers() {
        assert_eq!(colour("#FF0000"), Some(C(1., 0., 0., 1.)));
        assert!(colour("#FF00").is_none() && colour("FF0000").is_none() && colour("#GGGGGG").is_none() && colour("#नमस").is_none());
    }
}
