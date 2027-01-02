//! Clock, timer, stopwatch and calendar. Dates are days since 1970 and times
//! are milliseconds on the clock on the wall, so a reminder for 6 pm stays
//! at 6 pm.
use super::*;
use crate::net::Weather;
use crate::worker::{local_ms, Local};

pub(super) const MIN: i64 = 60_000;
pub(super) const DAY: i64 = 86_400_000;
pub(super) const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub(super) const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

#[derive(Clone, Copy)]
pub struct Timer {
    pub(super) total: i64,
    /// When it rings, or how much is left while it is paused.
    pub(super) end: i64,
    pub(super) paused: bool,
}
#[derive(Default)]
pub struct Watch {
    pub(super) since: Option<Instant>,
    pub(super) before: f64,
    pub(super) laps: Vec<f64>,
}
impl Watch {
    pub(super) fn now(&self) -> f64 {
        self.before + self.since.map_or(0., |s| s.elapsed().as_secs_f64())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Rem {
    pub(super) ms: i64,
    /// Without a time it is only a note on that day.
    pub(super) timed: bool,
    pub(super) rung: bool,
    pub(super) text: String,
}

pub struct Widgets {
    pub(super) timer: Option<Timer>,
    pub(super) watch: Watch,
    pub(super) rems: Vec<Rem>,
    pub(super) day: i64,
    /// Year times twelve plus month.
    pub(super) month: i64,
    pub(super) local: Local,
    pub sky: Sky,
    /// How long the next timer is, in minutes.
    pub(super) pick: u32,
    pub focus: Focus,
    /// The next days stand in the weather instead of today.
    pub(super) ahead: bool,
}
/// Some time for one thing, and then a break.
pub struct Focus {
    pub(super) min: u32,
    pub(super) rest: bool,
    pub(super) clock: Option<Timer>,
    pub task: Option<String>,
    pub(super) silent: bool,
    /// Messages that came in quietly.
    pub held: u32,
}
fn hours_file() -> std::path::PathBuf {
    crate::data_dir().join("hours.txt")
}
#[derive(Clone, Debug, PartialEq)]
pub enum Sky {
    /// No town yet, and why the last one did not do.
    Ask(&'static str),
    Looking,
    Ready(Weather),
}

fn file() -> std::path::PathBuf {
    crate::data_dir().join("reminders.txt")
}
impl Widgets {
    pub fn new() -> Self {
        let s = std::fs::read_to_string(file()).unwrap_or_default();
        Self { timer: None, watch: Watch::default(), rems: s.lines().filter_map(read).collect(), day: 0, month: 0, local: { let mut l = Local::get(); if let Ok(s) = std::fs::read_to_string(hours_file()) { l.h24 = s.trim() == "24"; } l }, pick: 15, focus: Focus { min: 25, rest: false, clock: None, task: None, silent: true, held: 0 }, ahead: false, sky: if crate::worker::town_file().exists() { Sky::Looking } else { Sky::Ask("") } }
    }
    fn save(&mut self) {
        self.rems.sort_by_key(|r| (r.ms, r.timed));
        let s: String = self.rems.iter().map(|r| format!("{}\t{}\t{}\t{}\n", r.ms, u8::from(r.timed), u8::from(r.rung), r.text)).collect();
        tabs::save(&file(), &s);
    }
    pub(super) fn show(&mut self, day: i64) {
        self.day = day;
        let (y, m, _) = civil(day);
        self.month = y * 12 + m - 1;
    }
    pub(super) fn on(&self, day: i64) -> impl Iterator<Item = (usize, &Rem)> {
        self.rems.iter().enumerate().filter(move |(_, r)| r.ms.div_euclid(DAY) == day)
    }
}
fn read(l: &str) -> Option<Rem> {
    let mut p = l.splitn(4, '\t');
    Some(Rem { ms: p.next()?.parse().ok()?, timed: p.next()? == "1", rung: p.next()? == "1", text: p.next()?.into() })
}

/// Days since 1970 of a date, and back.
pub(super) fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let e = y.div_euclid(400);
    let (yoe, doy) = (y - e * 400, (153 * ((m + 9) % 12) + 2) / 5 + d - 1);
    e * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub(super) fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let e = z.div_euclid(146_097);
    let doe = z - e * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = (mp + 2) % 12 + 1;
    (yoe + e * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}
/// Monday is 0.
pub(super) fn weekday(d: i64) -> i64 {
    (d + 3).rem_euclid(7)
}

/// "Meet 6pm" is "Meet" at 18:00. The flag tells that am or pm was written.
fn time_in(s: &str) -> (String, Option<(i64, bool)>) {
    let w: Vec<&str> = s.split_whitespace().collect();
    for i in 0..w.len() {
        let low = w[i].to_lowercase();
        let next = w.get(i + 1).map(|n| n.to_lowercase()).filter(|n| n == "am" || n == "pm");
        let (num, half) = match (low.strip_suffix("am"), low.strip_suffix("pm"), &next) {
            (Some(n), ..) => (n, Some(0)),
            (_, Some(n), _) => (n, Some(12)),
            (.., Some(n)) => (low.as_str(), Some(if n == "pm" { 12 } else { 0 })),
            _ => (low.as_str(), None),
        };
        let (h, m) = match num.split_once([':', '.']) {
            Some((h, m)) if m.len() == 2 && (half.is_some() || num.contains(':')) => (h, m),
            None if half.is_some() => (num, "0"),
            _ => continue,
        };
        let (Ok(h), Ok(m)) = (h.parse::<u8>(), m.parse::<u8>()) else { continue };
        let h = match half {
            Some(p) if (1..=12).contains(&h) => i64::from(h) % 12 + p,
            None if h < 24 => i64::from(h),
            _ => continue,
        };
        if m > 59 {
            continue;
        }
        let from = if i > 0 && ["at", "@"].contains(&w[i - 1].to_lowercase().as_str()) { i - 1 } else { i };
        let to = i + 1 + usize::from(half.is_some() && num == low);
        let rest = [&w[..from], &w[to..]].concat().join(" ");
        return (rest, Some((h * 60 + i64::from(m), half.is_some())));
    }
    (w.join(" "), None)
}
fn reminder(s: &str, day: i64, now: i64) -> Rem {
    let (rest, t) = time_in(s);
    let mut ms = day * DAY;
    if let Some((m, sure)) = t {
        ms += m * MIN;
        // "6:30" written in the afternoon means this evening.
        if !sure && m < 12 * 60 && ms <= now && ms + DAY / 2 > now && day == now.div_euclid(DAY) {
            ms += DAY / 2;
        }
    }
    Rem { ms, timed: t.is_some(), rung: ms <= now, text: if rest.is_empty() { "Reminder".into() } else { rest } }
}

/// 125 seconds are "2:05".
pub(super) fn span(s: i64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
pub(super) fn tenths(s: f64) -> String {
    format!("{}.{}", span(s as i64), (s * 10.) as i64 % 10)
}

impl App {
    pub(super) fn to_today(&mut self) {
        self.wid.show(local_ms().div_euclid(DAY));
    }
    /// How often the open tab has to be drawn again, in ms.
    pub(super) fn widgets_tick(&self) -> u32 {
        if self.wid.watch.since.is_some() { 100 } else { 1000 }
    }

    /// Messages wait until the time for one thing is over.
    pub(super) fn hushed(&self) -> bool {
        let f = &self.wid.focus;
        f.silent && !f.rest && f.clock.is_some_and(|c| !c.paused)
    }
    pub(super) fn in_focus(&self, s: &str) -> bool {
        self.wid.focus.task.as_deref() == Some(s) && !self.wid.focus.rest && self.wid.focus.clock.is_some()
    }
    /// When a reminder with these words is due.
    pub(super) fn reminded(&self, s: &str) -> Option<String> {
        self.wid.rems.iter().find(|r| r.timed && !r.rung && r.text == s).map(|r| {
            let (day, today) = (r.ms.div_euclid(DAY), local_ms().div_euclid(DAY));
            let at = self.wid.local.time(r.ms);
            match day - today { 0 => at, 1 => format!("Tomorrow, {at}"), _ => format!("{}, {at}", &DAYS[weekday(day) as usize][..3]) }
        })
    }
    /// A task with a time in it is a reminder too. Gives back its words.
    pub(super) fn with_reminder(&mut self, s: &str) -> String {
        if time_in(s).1.is_none() {
            return s.into();
        }
        let now = local_ms();
        let today = now.div_euclid(DAY);
        let mut r = reminder(s, today, now);
        if r.rung {
            // That time is over today.
            r = reminder(s, today + 1, now);
        }
        let text = r.text.clone();
        self.wid.rems.push(r);
        self.wid.save();
        text
    }

    /// Rings what is due. False when there is nothing to draw.
    pub fn due(&mut self) -> bool {
        let (now, wall) = (now_ms(), local_ms());
        let (tab, who, text) = if self.wid.timer.is_some_and(|t| !t.paused && t.end <= now) {
            let t = self.wid.timer.take().map_or(0, |t| t.total);
            (Tab::Clock, "Time’s up".to_string(), format!("Your {} timer has ended.", minutes(t)))
        } else if self.wid.focus.clock.is_some_and(|t| !t.paused && t.end <= now) {
            let f = &mut self.wid.focus;
            let (held, rest) = (std::mem::take(&mut f.held), f.rest);
            f.clock = None;
            f.rest = !rest;
            f.min = if rest { 25 } else { 5 };
            let text = match held { 0 if rest => "Ready for the next round?".into(), 0 => "Time for a break.".to_string(), 1 => "One message came in meanwhile.".into(), n => format!("{n} messages came in meanwhile.") };
            self.focusing = true;
            (Tab::Clock, if rest { "The break is over" } else { "Focus is done" }.to_string(), text)
        } else if let Some(i) = self.wid.rems.iter().position(|r| r.timed && !r.rung && r.ms <= wall) {
            self.wid.rems[i].rung = true;
            let r = self.wid.rems[i].clone();
            self.wid.save();
            let (at, days_ago) = (self.wid.local.time(r.ms), wall.div_euclid(DAY) - r.ms.div_euclid(DAY));
            let text = match days_ago {
                0 if wall - r.ms <= 2 * MIN => at,
                0 => format!("Was at {at}"),
                1 => format!("Was yesterday at {at}"),
                n => format!("Was {n} days ago at {at}"),
            };
            (Tab::Calendar, r.text, text)
        } else {
            return false;
        };
        // In the notch this may not take the place of what was open.
        self.remember();
        if tab == Tab::Clock {
            self.no.face = if who == "Time’s up" { notch::Face::Timer } else { notch::Face::Focus };
        }
        self.after.push(After::Ring);
        // Heard at once; seen when nothing half written is in the way.
        if self.draft || self.hidden || self.mode == Mode::Peek {
            self.later.push((Self::own(&who, &text), 8000));
        } else {
            self.to_today();
            self.tab = tab;
            self.say(&who, &text, 12_000);
        }
        true
    }

    pub(super) fn widgets_act(&mut self, a: Act) {
        let now = now_ms();
        let w = &mut self.wid;
        match a {
            Act::TimerSet(m) => w.timer = Some(Timer { total: i64::from(m) * MIN, end: now + i64::from(m) * MIN, paused: false }),
            Act::TimerMore => {
                if let Some(t) = &mut w.timer {
                    t.end += MIN;
                    t.total += MIN;
                }
            }
            Act::TimerHold => {
                if let Some(t) = &mut w.timer {
                    t.end = if t.paused { now + t.end } else { (t.end - now).max(0) };
                    t.paused = !t.paused;
                }
            }
            Act::TimerOff => w.timer = None,
            Act::TimerPick => {
                const ALL: [u32; 7] = [1, 5, 10, 15, 25, 45, 60];
                w.pick = ALL.into_iter().find(|m| *m > w.pick).unwrap_or(ALL[0]);
            }
            Act::Hours => {
                w.local.h24 ^= true;
                let _ = std::fs::write(hours_file(), if w.local.h24 { "24" } else { "12" });
            }
            Act::Ahead => w.ahead ^= true,
            Act::Rest(on) => (w.focus.rest, w.focus.min, w.focus.clock) = (on, if on { 5 } else { 25 }, None),
            Act::FocusMin(m) => (w.focus.min, w.focus.clock) = (m, None),
            Act::FocusGo => {
                let all = i64::from(w.focus.min) * MIN;
                match &mut w.focus.clock {
                    Some(t) => {
                        t.end = if t.paused { now + t.end } else { (t.end - now).max(0) };
                        t.paused = !t.paused;
                    }
                    None => w.focus.clock = Some(Timer { total: all, end: now + all, paused: false }),
                }
            }
            Act::FocusAgain => {
                if let Some(t) = &mut w.focus.clock {
                    (t.end, t.paused) = (now + t.total, false);
                }
            }
            Act::FocusOff => (w.focus.clock, w.focus.held) = (None, 0),
            Act::Silent => w.focus.silent ^= true,
            Act::FocusTask => {
                // The next open task, and after the last one none.
                let open: Vec<&String> = self.tabs.todo.iter().filter(|t| !t.0).map(|t| &t.1).collect();
                let at = w.focus.task.as_ref().and_then(|t| open.iter().position(|o| *o == t));
                w.focus.task = open.get(at.map_or(0, |i| i + 1)).map(|s| (*s).clone());
            }
            Act::WatchGo => {
                w.watch.before = w.watch.now();
                w.watch.since = if w.watch.since.is_some() { None } else { Some(Instant::now()) };
            }
            // One button: a lap while it runs, back to zero while it stands.
            Act::WatchLap if w.watch.since.is_some() => {
                let t = w.watch.now();
                w.watch.laps.push(t);
            }
            Act::WatchLap => w.watch = Watch::default(),
            Act::Month(by) => w.month += i64::from(by),
            Act::Day(d) => w.show(d),
            Act::Forget(i) if i < w.rems.len() => {
                w.rems.remove(i);
                w.save();
            }
            _ => {}
        }
    }
    pub(super) fn remind(&mut self, text: &str) {
        let r = reminder(text, self.wid.day, local_ms());
        self.wid.rems.push(r);
        self.wid.save();
    }

    // ---- drawing

    pub(super) fn bar(g: &mut Gfx, x: f32, y: f32, w: f32, k: f32, c: C) {
        g.fill(r(x, y, w, 3.), 1.5, C::WHITE.a(0.16));
        g.fill(r(x, y, (w * k.clamp(0., 1.)).max(3.), 3.), 1.5, c);
    }

    pub(super) fn clock(&mut self, g: &mut Gfx, t: f32, hits: &mut Vec<(R, Act)>) {
        if self.focusing {
            return self.focus_page(g, t, hits);
        }
        let (wall, now) = (local_ms(), now_ms());
        let day = wall.div_euclid(DAY);
        let h24 = self.wid.local.h24;
        self.pill(g, hits, if h24 { "24 h" } else { "12 h" }, 44., t, Act::Hours);
        let (time, half) = self.wid.local.time(wall).split_once(' ').map_or_else(|| (self.wid.local.time(wall), String::new()), |(a, b)| (a.into(), b.into()));
        let mid = L + CW / 2.;
        g.glow(mid, t + 92., 120., C(1., 0.86, 0.7, if self.light { 0. } else { 0.1 }));
        dots(g, &time, mid, t + 92., 5.9, self.warmth());
        if !half.is_empty() {
            g.text(&half, r(RIGHT - 30., t + 104., 30., 16.), 11.5, true, Al::Right, C::WHITE.a(0.7));
        }
        let (_, m, d) = civil(day);
        g.text(&format!("{}, {d} {}", DAYS[weekday(day) as usize], MONTHS[m as usize - 1]), r(L, t + 128., CW, 24.), 15.5, false, Al::Mid, C::WHITE);
        self.weather(g, t + 156., day, hits);

        self.rule(g, L, t + 262., CW);
        let small = |g: &mut Gfx, d, s: &str, y: f32| {
            g.icon(d, L + 8., y + 9., 16., C::WHITE, false);
            g.text(s, r(L + 24., y, 110., 18.), 13., false, Al::Left, C::WHITE);
        };
        small(g, HOURGLASS, "Timer", t + 271.);
        let (x1, x2) = (RIGHT - 50., RIGHT - 13.);
        match self.wid.timer {
            None => {
                g.text(&format!("{:02}:00", self.wid.pick), r(L, t + 291., 140., 34.), 25., false, Al::Left, C::WHITE);
                self.round(g, hits, PLAY, x1, t + 300., Act::TimerSet(self.wid.pick), true);
                self.round(g, hits, PLUS, x2, t + 300., Act::TimerPick, false);
            }
            Some(q) => {
                let left = if q.paused { q.end } else { (q.end - now).max(0) };
                g.text(&span((left + 999) / 1000), r(L, t + 291., 110., 34.), 25., false, Al::Left, C::WHITE.a(if q.paused { 0.6 } else { 1. }));
                self.round(g, hits, if q.paused { PLAY } else { PAUSE }, x1 - 37., t + 300., Act::TimerHold, true);
                self.round(g, hits, PLUS, x1, t + 300., Act::TimerMore, false);
                self.round(g, hits, X, x2, t + 300., Act::TimerOff, false);
                Self::bar(g, L, t + 329., CW, left as f32 / q.total as f32, self.accent);
            }
        }
        self.rule(g, L, t + 337., CW);
        let (run, laps) = (self.wid.watch.since.is_some(), &self.wid.watch.laps);
        let at = self.wid.watch.now();
        small(g, STOPWATCH, "Stopwatch", t + 346.);
        if let Some(l) = laps.last() {
            let one = l - laps.len().checked_sub(2).map_or(0., |i| laps[i]);
            g.text(&format!("Lap {}  {}", laps.len(), tenths(one)), r(RIGHT - 130., t + 343., 130., 18.), 12., false, Al::Right, C::WHITE.a(0.7));
        }
        g.text(&format!("{:02}:{:02}.{:02}", at as u32 / 60, at as u32 % 60, (at * 100.) as u64 % 100), r(L, t + 366., 150., 34.), 25., false, Al::Left, C::WHITE.a(if at > 0. { 1. } else { 0.85 }));
        self.round(g, hits, if run { PAUSE } else { PLAY }, x1, t + 378., Act::WatchGo, true);
        self.round(g, hits, if run { PLUS } else { AGAIN }, x2, t + 378., Act::WatchLap, false);

        let (q, a) = (r(L - 3., t + 424., CW + 6., 34.), Act::Focusing(true));
        g.fill(q, 12., C::WHITE.a(0.14 + 0.08 * self.warm(&a)));
        g.ring(q, 12., C::WHITE.a(0.32), 1.);
        g.icon(MOON, q.x + 22., q.y + 17., 17., C::WHITE, false);
        let s = match self.wid.focus.clock {
            Some(c) => format!("{}, {} left", if self.wid.focus.rest { "Break" } else { "Focus" }, span((if c.paused { c.end } else { (c.end - now).max(0) } + 999) / 1000)),
            None => "Start focus session".into(),
        };
        g.text(&s, r(q.x + 42., q.y, 180., 34.), 13.5, false, Al::Left, C::WHITE);
        g.icon(RIGHTWARDS, q.x + q.w - 17., q.y + 17., 17., C::WHITE, false);
        hits.push((q, a));
    }
    fn weather(&mut self, g: &mut Gfx, t: f32, day: i64, hits: &mut Vec<(R, Act)>) {
        match self.wid.sky.clone() {
            Sky::Looking => g.text("Updating weather…", r(L, t + 36., CW, 20.), 13., false, Al::Mid, C::WHITE.a(0.65)),
            Sky::Ask(why) => {
                g.para(if why.is_empty() { "Enter a city to see its weather here." } else { why }, r(L, t + 14., CW, 40.), 13., C::WHITE.a(0.75));
                self.entry_at(g, hits, t + 56., Some(PIN), "City or town");
            }
            Sky::Ready(s) => {
                let key = format!("sky {} {}", s.code, s.day);
                if !g.has(&key) {
                    g.retain(|k| !k.starts_with("sky "));
                    g.keep(&key, &crate::scenes::sky(s.code, s.day, 272, 102));
                }
                g.pic(&key, r(L - 8., t, CW + 16., 102.), 0.);
                // The picture is as bright at noon as at night, so the words bring their own ground.
                let white = C(1., 1., 1., 1.);
                let a = Act::Town;
                g.icon(PIN, L + 7., t + 38., 15., white, false);
                g.text(&s.place, r(L + 20., t + 28., 140., 20.), 13., false, Al::Left, white);
                hits.push((r(L, t + 26., 130., 24.), a));
                g.text(&format!("{:.0}°", s.now), r(L, t + 50., 70., 42.), 32., false, Al::Left, white);
                let wide = g.across(&format!("{:.0}°", s.now), 32.);
                let x = L + wide + 10.;
                if self.wid.ahead {
                    let cw = (RIGHT - x) / 3.;
                    for (i, (c, hi, lo)) in s.days.iter().skip(1).take(3).enumerate() {
                        let q = r(x + i as f32 * cw, t + 42., cw, 16.);
                        g.text(&DAYS[weekday(day + 1 + i as i64) as usize][..3], q, 11., false, Al::Mid, white.a(0.85));
                        g.icon(sky(*c, true).1, q.x + cw / 2., t + 66., 15., white, false);
                        g.text(&format!("{hi:.0}° {lo:.0}°"), r(q.x, t + 75., cw, 16.), 11., true, Al::Mid, white);
                    }
                } else {
                    g.text(sky(s.code, s.day).0, r(x, t + 66., 100., 20.), 13., false, Al::Left, white);
                    if let Some((_, hi, lo)) = s.days.first() {
                        g.text(&format!("H {hi:.0}°  L {lo:.0}°"), r(RIGHT - 96., t + 66., 96., 20.), 12.5, false, Al::Right, white);
                    }
                }
                hits.push((r(L, t + 52., CW, 44.), Act::Ahead));
            }
        }
    }
    /// A small button with a ring around it.
    fn round(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, d: &'static str, x: f32, y: f32, a: Act, solid: bool) {
        let k = self.warm(&a);
        g.dot(x, y, 12.5, C::WHITE.a(0.16 * k));
        g.ring(r(x - 12.5, y - 12.5, 25., 25.), 12.5, C::WHITE.a(0.85), 1.2);
        g.icon(d, x, y, if solid { 11. } else { 15. } - self.pressed(&a), C::WHITE, solid);
        hits.push((r(x - 17., y - 17., 34., 34.), a));
    }

    fn focus_page(&mut self, g: &mut Gfx, t: f32, hits: &mut Vec<(R, Act)>) {
        self.button(g, hits, X, RIGHT - 9., t + 28., Act::Focusing(false), true, false);
        let (rest, min, clock, silent) = { let f = &self.wid.focus; (f.rest, f.min, f.clock, f.silent) };
        self.choose(g, hits, t + 60., [("Focus", Act::Rest(false)), ("Break", Act::Rest(true))], usize::from(rest));
        let all = i64::from(min) * MIN;
        let (left, total) = clock.map_or((all, all), |c| (if c.paused { c.end } else { (c.end - now_ms()).max(0) }, c.total));
        let (cx, cy, rad) = (L + CW / 2., t + 184., 79.);
        let c = if rest { C(0.6, 0.85, 0.75, 1.) } else { C(1., 0.73, 0.56, 1.) };
        g.glow(cx, cy, 78., c.a(if self.light { 0.2 } else { 0.28 }));
        g.ring(r(cx - rad, cy - rad, rad * 2., rad * 2.), rad, C::WHITE.a(0.2), 6.);
        let k = (left as f32 / total.max(1) as f32).clamp(0., 1.);
        let at = |k: f32| { let (s, c) = (k * std::f32::consts::TAU).sin_cos(); (cx + s * rad, cy - c * rad) };
        if k > 0.002 {
            let n = (k * 90.).ceil().max(2.) as i32;
            g.line(&(0..=n).map(|i| at(k * i as f32 / n as f32)).collect::<Vec<_>>(), c, 6.);
        }
        let (x, y) = at(k);
        g.dot(x, y, 5., C(1., 1., 1., 1.));
        dots(g, &span((left + 999) / 1000), cx, cy - 8., 4., self.warmth());
        g.text(&format!("of {} min", total / MIN), r(cx - 60., cy + 20., 120., 20.), 12.5, false, Al::Mid, C::WHITE.a(0.85));
        let w = (CW - 21.) / 4.;
        for (i, m) in (if rest { [3, 5, 10, 15] } else { [15, 25, 45, 60] }).into_iter().enumerate() {
            let (q, a) = (r(L + i as f32 * (w + 7.), t + 278., w, 24.), Act::FocusMin(m));
            if m == min {
                g.fill(q, 12., C::WHITE);
            } else {
                g.fill(q, 12., C::WHITE.a(0.05 + 0.08 * self.warm(&a)));
                g.ring(q, 12., C::WHITE.a(0.25), 1.);
            }
            g.text(&format!("{m} min"), q, 12., m == min, Al::Mid, if m == min { INK } else { C::WHITE });
            hits.push((q, a));
        }
        let run = clock.is_some_and(|c| !c.paused);
        for (d, x, a) in [(AGAIN, cx - 70., Act::FocusAgain), (SQUARE, cx + 70., Act::FocusOff)] {
            let on = clock.is_some();
            g.glow(x, t + 332., 20., C::WHITE.a(0.16 * self.warm(&a)));
            g.icon(d, x, t + 332., 19., C::WHITE.a(if on { 0.95 } else { 0.35 }), false);
            hits.push((r(x - 19., t + 313., 38., 38.), a));
        }
        let a = Act::FocusGo;
        g.dot(cx, t + 332., 20. + 0.8 * self.warm(&a) - 1.4 * self.pressed(&a), self.warmth());
        g.icon(if run { PAUSE } else { PLAY }, cx, t + 332., 19., INK, true);
        hits.push((r(cx - 22., t + 310., 44., 44.), a));
        self.rule(g, L, t + 364., CW);
        g.text("Current task", r(L, t + 370., CW, 17.), 12., false, Al::Left, C::WHITE.a(0.7));
        let (a, task) = (Act::FocusTask, self.wid.focus.task.clone());
        g.ring(r(L + 1., t + 393., 14., 14.), 7., C::WHITE.a(0.9), 1.4);
        g.text(task.as_deref().unwrap_or(if self.tabs.todo.iter().any(|t| !t.0) { "Choose a task" } else { "Your tasks can go here" }), r(L + 27., t + 389., CW - 54., 22.), 13.5, false, Al::Left, C::WHITE.a(if task.is_some() { 1. } else { 0.6 }));
        g.icon(DOWN, RIGHT - 8., t + 400., 16., C::WHITE.a(0.7 + 0.3 * self.warm(&a)), false);
        hits.push((r(L, t + 386., CW, 28.), a));
        self.rule(g, L, t + 419., CW);
        let a = Act::Silent;
        g.icon(OFF, L + 9., t + 441., 18., C::WHITE, false);
        g.text("Silence notifications", r(L + 30., t + 430., 160., 22.), 13.5, false, Al::Left, C::WHITE);
        self.switch_at(g, RIGHT - 34., t + 431., silent, &a);
        hits.push((r(L, t + 424., CW, 34.), a));
    }

    pub(super) fn calendar(&mut self, g: &mut Gfx, t: f32, hits: &mut Vec<(R, Act)>) {
        const KINDS: [C; 3] = [C(0.97, 0.72, 0.56, 1.), C(0.75, 0.69, 0.97, 1.), C(0.56, 0.8, 1., 1.)];
        let today = local_ms().div_euclid(DAY);
        let (y, m) = (self.wid.month.div_euclid(12), self.wid.month.rem_euclid(12));
        self.pill(g, hits, "Today", 50., t, Act::Day(today));
        g.text(&format!("{} {y}", MONTHS[m as usize]), r(L + 30., t + 60., CW - 60., 26.), 15., true, Al::Mid, C::WHITE);
        self.button(g, hits, LEFT, L + 8., t + 73., Act::Month(-1), true, false);
        self.button(g, hits, RIGHTWARDS, RIGHT - 8., t + 73., Act::Month(1), true, false);
        let first = days(y, m + 1, 1);
        let start = first - (weekday(first) - self.wid.local.first_day).rem_euclid(7);
        let next = if m == 11 { days(y + 1, 1, 1) } else { days(y, m + 2, 1) };
        let weeks = (next - start + 6) / 7;
        let (w, high) = (CW / 7., 168. / weeks as f32);
        for i in 0..7 {
            g.text(&DAYS[weekday(start + i) as usize][..2], r(L + i as f32 * w, t + 92., w, 18.), 12., false, Al::Mid, C::WHITE.a(0.85));
        }
        for i in 0..weeks * 7 {
            let d = start + i;
            let q = r(L + (i % 7) as f32 * w, t + 112. + (i / 7) as f32 * high, w, high);
            let (cx, cy) = (q.x + w / 2., q.y + high / 2. - 2.);
            let (_, dm, dd) = civil(d);
            let a = Act::Day(d);
            if d == today {
                g.dot(cx, cy, 12., self.warmth());
            } else if d == self.wid.day {
                g.ring(r(cx - 12., cy - 12., 24., 24.), 12., C::WHITE.a(0.85), 1.2);
            } else {
                g.dot(cx, cy, 12., C::WHITE.a(0.12 * self.warm(&a)));
            }
            let c = if d == today { INK } else { C::WHITE.a(if dm == m + 1 { 1. } else { 0.42 }) };
            g.text(&dd.to_string(), r(q.x, cy - 9., w, 18.), 13., d == today, Al::Mid, c);
            let marks: Vec<usize> = self.wid.on(d).map(|(i, _)| i).take(3).collect();
            for (k, i) in marks.iter().enumerate() {
                g.dot(cx + (k as f32 - (marks.len() - 1) as f32 / 2.) * 5., cy + 15., 1.8, KINDS[i % 3]);
            }
            hits.push((q, a));
        }
        self.rule(g, L, t + 288., CW);
        let (_, sm, sd) = civil(self.wid.day);
        g.text(&format!("{}, {sd} {}", DAYS[weekday(self.wid.day) as usize], MONTHS[sm as usize - 1]), r(L, t + 295., CW - 90., 24.), 14.5, true, Al::Left, C::WHITE);
        let when = match self.wid.day - today {
            0 => "Today".into(),
            1 => "Tomorrow".into(),
            -1 => "Yesterday".into(),
            n if n > 0 => format!("In {n} days"),
            n => format!("{} days ago", -n),
        };
        g.text(&when, r(RIGHT - 90., t + 295., 90., 24.), 12., false, Al::Right, C::WHITE.a(0.65));
        let view = r(L - 4., t + 322., CW + 8., self.low() - 62. - t - 322.);
        let from = hits.len();
        let list: Vec<(usize, Rem)> = self.wid.on(self.wid.day).map(|(i, m)| (i, m.clone())).collect();
        self.reach = (list.len() as f32 * REM - view.h).max(0.);
        if list.is_empty() {
            g.text("Nothing planned", r(L, view.y + 2., CW, 24.), 13., false, Al::Left, C::WHITE.a(0.55));
        }
        g.clip(view);
        for (k, (i, m)) in list.into_iter().enumerate() {
            let y = view.y + k as f32 * REM - self.scroll;
            if y + REM < view.y || y > view.y + view.h {
                continue;
            }
            let (a, c) = (Act::Forget(i), C::WHITE.a(if m.rung && m.timed { 0.55 } else { 1. }));
            if m.timed {
                g.text(&self.wid.local.time(m.ms), r(L, y, 62., REM), 13., false, Al::Left, c);
            }
            let x = L + if m.timed { 64. } else { 2. };
            g.fill(r(x, y + 7., 3., REM - 14.), 1.5, KINDS[i % 3]);
            g.text(&m.text, r(x + 13., y, RIGHT - 24. - x - 13., REM), 13., false, Al::Left, c);
            self.rule(g, L, y + REM, CW);
            self.button(g, hits, X, RIGHT - 8., y + REM / 2., a, false, false);
        }
        g.unclip();
        within(hits, from, view);
        self.entry_at(g, hits, self.low() - 54., Some(ADD), "Add a reminder, like Meeting 6pm");
    }
}
const REM: f32 = 31.;

/// Digits made of dots, like those on a station board.
pub(super) fn dots(g: &mut Gfx, s: &str, cx: f32, cy: f32, step: f32, c: C) {
    const D: [[u8; 9]; 10] = [
        [0b011110, 0b100001, 0b100001, 0b100001, 0b100001, 0b100001, 0b100001, 0b100001, 0b011110],
        [0b001000, 0b011000, 0b101000, 0b001000, 0b001000, 0b001000, 0b001000, 0b001000, 0b111110],
        [0b011110, 0b100001, 0b000001, 0b000001, 0b000010, 0b000100, 0b001000, 0b010000, 0b111111],
        [0b011110, 0b100001, 0b000001, 0b000001, 0b001110, 0b000001, 0b000001, 0b100001, 0b011110],
        [0b000010, 0b000110, 0b001010, 0b010010, 0b100010, 0b111111, 0b000010, 0b000010, 0b000010],
        [0b111111, 0b100000, 0b100000, 0b111110, 0b000001, 0b000001, 0b000001, 0b100001, 0b011110],
        [0b011110, 0b100001, 0b100000, 0b100000, 0b111110, 0b100001, 0b100001, 0b100001, 0b011110],
        [0b111111, 0b000001, 0b000010, 0b000010, 0b000100, 0b000100, 0b001000, 0b001000, 0b001000],
        [0b011110, 0b100001, 0b100001, 0b100001, 0b011110, 0b100001, 0b100001, 0b100001, 0b011110],
        [0b011110, 0b100001, 0b100001, 0b100001, 0b011111, 0b000001, 0b000001, 0b100001, 0b011110],
    ];
    let wide = |c: char| if c == ':' || c == '.' { 3. } else { 7.4 };
    let all: f32 = s.chars().map(wide).sum::<f32>() - 2.4;
    let mut x = cx - all * step / 2. + step / 2.;
    let y = cy - 4. * step;
    for ch in s.chars() {
        if let Some(d) = ch.to_digit(10) {
            for (j, row) in D[d as usize].iter().enumerate() {
                for i in (0..6).filter(|i| row >> (5 - i) & 1 == 1) {
                    g.dot(x + i as f32 * step, y + j as f32 * step, step * 0.43, c);
                }
            }
        } else if ch == '.' {
            g.dot(x + step * 0.1, y + 7.9 * step, step * 0.55, c);
        } else {
            for j in [2.5, 5.5] {
                g.dot(x + step * 0.1, y + j * step, step * 0.55, c);
            }
        }
        x += wide(ch) * step;
    }
}

/// Words and a picture for the numbers weather services use (WMO).
pub(super) fn sky(code: i64, day: bool) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear", if day { SUN } else { MOON }),
        1 | 2 => ("Partly cloudy", if day { SUN } else { MOON }),
        3 => ("Cloudy", CLOUD),
        45 | 48 => ("Fog", MIST),
        71..=77 | 85 | 86 => ("Snow", SNOW),
        95..=99 => ("Thunder", STORM),
        _ => ("Rain", RAIN),
    }
}

fn minutes(ms: i64) -> String {
    let m = ms / MIN;
    if m == 60 { "1-hour".into() } else { format!("{m}-minute") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_go_there_and_back() {
        for d in -200_000..200_000 {
            let (y, m, k) = civil(d);
            assert_eq!(days(y, m, k), d);
        }
        assert_eq!(civil(days(2028, 2, 28) + 1), (2028, 2, 29));
        assert_eq!(civil(days(2100, 2, 28) + 1), (2100, 3, 1));
        let nye = days(2026, 12, 31);
        assert_eq!(weekday(nye), 3);
    }
    #[test]
    fn finds_the_time_in_a_reminder() {
        let t = |s: &str| time_in(s);
        let is = |s: &str, m, sure| (s.to_string(), Some((m, sure)));
        assert_eq!(t("Meet 6pm"), is("Meet", 18 * 60, true));
        assert_eq!(t("Call Maa at 6:30 PM today"), is("Call Maa today", 18 * 60 + 30, true));
        assert_eq!(t("12am sleep"), is("sleep", 0, true));
        assert_eq!(t("12pm lunch"), is("lunch", 720, true));
        assert_eq!(t("gym 18:05"), is("gym", 18 * 60 + 5, false));
        for s in ["buy 6 eggs", "v2.5 release", "13pm", "24:00", "9:75", "I am here", "exam"] {
            assert_eq!(t(s), (s.to_string(), None));
        }
    }
    #[test]
    fn a_reminder_lands_on_its_day() {
        let d = days(2026, 12, 31);
        let now = d * DAY + 15 * 60 * MIN;
        let at = |s, day| reminder(s, day, now);
        assert_eq!((at("x 6:30", d).ms - d * DAY) / MIN, 18 * 60 + 30);
        assert_eq!((at("x 6:30", d + 1).ms - (d + 1) * DAY) / MIN, 6 * 60 + 30);
        assert!(at("x 2pm", d).rung && !at("x 4pm", d).rung && !at("x", d).timed);
        let r = at("a\tb 4pm", d);
        assert_eq!(read(&format!("{}\t1\t0\t{}", r.ms, r.text)), Some(r));
    }
    #[test]
    fn focus_keeps_messages_quiet_until_it_is_over() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
        let n = |id| crate::worker::Note { id, app: "x".into(), aumid: "x".into(), site: String::new(), who: "x".into(), text: "x".into(), ms: 0 };
        a.hear(Msg::Notes(Some(vec![])), &mut g);
        a.act(Act::FocusGo);
        assert!(a.hushed());
        a.hear(Msg::Notes(Some(vec![n(1)])), &mut g);
        assert!(a.mode == Mode::Shut && a.wid.focus.held == 1);
        a.act(Act::FocusGo);
        assert!(!a.hushed());
        a.act(Act::FocusGo);
        a.wid.focus.clock.as_mut().unwrap().end = 1;
        assert!(a.due() && a.mode == Mode::Peek && a.peek.as_ref().unwrap().text.starts_with("One message") && a.wid.focus.rest && !a.hushed());
    }
    #[test]
    fn a_task_with_a_time_also_reminds() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut a = App::new(tx, true);
        a.wid.rems.clear();
        assert_eq!(a.with_reminder("buy 6 eggs"), "buy 6 eggs");
        assert!(a.wid.rems.is_empty());
        let s = a.with_reminder("Call Riya 8pm");
        assert!(s == "Call Riya" && a.reminded(&s).is_some() && !a.wid.rems[0].rung);
        a.wid.rems.clear();
        a.wid.save();
    }
    #[test]
    fn the_timer_pauses_and_rings_once() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut a = App::new(tx, true);
        a.wid.rems.clear();
        a.act(Act::TimerSet(5));
        a.act(Act::TimerHold);
        assert!(!a.due());
        a.act(Act::TimerHold);
        assert!(!a.due());
        a.wid.timer.as_mut().unwrap().end = 1;
        // It rings over a half written reply, and shows itself afterwards.
        a.go(Mode::Open, 0.);
        a.draft = true;
        assert!(a.due() && a.mode == Mode::Open && a.after.contains(&After::Ring));
        a.draft = false;
        a.go(Mode::Shut, 0.);
        assert!(a.mode == Mode::Peek && a.later.is_empty() && !a.due());
        a.go(Mode::Shut, 0.);
        assert!(a.mode == Mode::Shut);
    }
}
