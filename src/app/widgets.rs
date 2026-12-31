//! Clock, timer, stopwatch and calendar. Dates are days since 1970 and times
//! are milliseconds on the clock on the wall, so a reminder for 6 pm stays
//! at 6 pm.
use super::*;
use crate::net::Weather;
use crate::worker::{local_ms, Local};

const MIN: i64 = 60_000;
const DAY: i64 = 86_400_000;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

#[derive(Clone, Copy)]
pub struct Timer {
    total: i64,
    /// When it rings, or how much is left while it is paused.
    end: i64,
    paused: bool,
}
#[derive(Default)]
pub struct Watch {
    since: Option<Instant>,
    before: f64,
    laps: Vec<f64>,
}
impl Watch {
    fn now(&self) -> f64 {
        self.before + self.since.map_or(0., |s| s.elapsed().as_secs_f64())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Rem {
    ms: i64,
    /// Without a time it is only a note on that day.
    timed: bool,
    rung: bool,
    text: String,
}

pub struct Widgets {
    timer: Option<Timer>,
    watch: Watch,
    rems: Vec<Rem>,
    day: i64,
    /// Year times twelve plus month.
    month: i64,
    local: Local,
    pub sky: Sky,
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
        Self { timer: None, watch: Watch::default(), rems: s.lines().filter_map(read).collect(), day: 0, month: 0, local: Local::get(), sky: if crate::worker::town_file().exists() { Sky::Looking } else { Sky::Ask("") } }
    }
    fn save(&mut self) {
        self.rems.sort_by_key(|r| (r.ms, r.timed));
        let s: String = self.rems.iter().map(|r| format!("{}\t{}\t{}\t{}\n", r.ms, u8::from(r.timed), u8::from(r.rung), r.text)).collect();
        tabs::save(&file(), &s);
    }
    fn show(&mut self, day: i64) {
        self.day = day;
        let (y, m, _) = civil(day);
        self.month = y * 12 + m - 1;
    }
    fn on(&self, day: i64) -> impl Iterator<Item = (usize, &Rem)> {
        self.rems.iter().enumerate().filter(move |(_, r)| r.ms.div_euclid(DAY) == day)
    }
}
fn read(l: &str) -> Option<Rem> {
    let mut p = l.splitn(4, '\t');
    Some(Rem { ms: p.next()?.parse().ok()?, timed: p.next()? == "1", rung: p.next()? == "1", text: p.next()?.into() })
}

/// Days since 1970 of a date, and back.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let e = y.div_euclid(400);
    let (yoe, doy) = (y - e * 400, (153 * ((m + 9) % 12) + 2) / 5 + d - 1);
    e * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
fn civil(z: i64) -> (i64, i64, i64) {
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
fn weekday(d: i64) -> i64 {
    (d + 3).rem_euclid(7)
}
/// The week number calendars print (ISO 8601).
fn week(d: i64) -> i64 {
    let thu = d - weekday(d) + 3;
    (thu - days(civil(thu).0, 1, 1)) / 7 + 1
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
fn span(s: i64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
fn tenths(s: f64) -> String {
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

    /// Rings what is due. False when there is nothing to draw.
    pub fn due(&mut self) -> bool {
        let (now, wall) = (now_ms(), local_ms());
        let (tab, who, text) = if self.wid.timer.is_some_and(|t| !t.paused && t.end <= now) {
            let t = self.wid.timer.take().map_or(0, |t| t.total);
            (Tab::Clock, "Time’s up".to_string(), format!("Your {} timer has ended.", minutes(t)))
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
        self.after.push(After::Ring);
        // Heard at once; seen when nothing half written is in the way.
        if self.draft || self.hidden || self.mode == Mode::Peek {
            self.later.push((who, text));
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

    fn chip(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, s: &str, q: R, a: Act) {
        g.fill(q, 8., C::WHITE.a(if self.hot(&a) { 0.18 } else { 0.09 }));
        g.text(s, q, 12., false, Al::Mid, C::WHITE.a(0.92));
        hits.push((q, a));
    }
    pub(super) fn bar(g: &mut Gfx, x: f32, y: f32, w: f32, k: f32, c: C) {
        g.fill(r(x, y, w, 3.), 1.5, C::WHITE.a(0.16));
        g.fill(r(x, y, (w * k.clamp(0., 1.)).max(3.), 3.), 1.5, c);
    }

    pub(super) fn clock(&mut self, g: &mut Gfx, t: f32, hits: &mut Vec<(R, Act)>) {
        let (wall, now) = (local_ms(), now_ms());
        let (day, sec) = (wall.div_euclid(DAY), wall.rem_euclid(DAY) / 1000);
        // The watch
        let (cx, cy, k) = (L + 31., t + 76., 0.67);
        g.dot(cx, cy, 31., C::WHITE.a(0.07));
        g.ring(r(cx - 30.5, cy - 30.5, 61., 61.), 30.5, C::WHITE.a(0.2), 1.);
        let hand = |a: f32, from: f32, to: f32| {
            let (s, c) = (a * std::f32::consts::TAU).sin_cos();
            [(cx + s * from * k, cy - c * from * k), (cx + s * to * k, cy - c * to * k)]
        };
        for i in 0..12 {
            g.line(&hand(i as f32 / 12., if i % 3 == 0 { 34. } else { 37. }, 40.), C::WHITE.a(if i % 3 == 0 { 0.8 } else { 0.35 }), 1.2);
        }
        g.line(&hand((sec % 43_200) as f32 / 43_200., 0., 21.), C::WHITE, 2.8);
        g.line(&hand((sec % 3600) as f32 / 3600., 0., 32.), C::WHITE, 2.);
        g.line(&hand((sec % 60) as f32 / 60., -7., 36.), self.accent, 1.2);
        g.dot(cx, cy, 2.5, self.accent);
        let (_, m, d) = civil(day);
        let x = L + 76.;
        g.text(&self.wid.local.time(wall), r(x, t + 44., RIGHT - x, 32.), 23., true, Al::Left, C::WHITE);
        g.text(DAYS[weekday(day) as usize], r(x, t + 75., RIGHT - x, 17.), 12., false, Al::Left, C::WHITE.a(0.85));
        g.text(&format!("{d} {}, week {}", MONTHS[m as usize - 1], week(day)), r(x, t + 91., RIGHT - x, 17.), 12., false, Al::Left, C::WHITE.a(0.6));

        let rule = |g: &mut Gfx, y: f32| g.fill(r(L, y, CW, 1.), 0., C::WHITE.a(0.08));
        rule(g, t + 117.);
        g.text("Timer", r(L, t + 122., 100., 20.), 12., true, Al::Left, C::WHITE.a(0.7));
        match self.wid.timer {
            None => {
                let w = (CW - 20.) / 5.;
                for (i, m) in [1, 5, 15, 25, 60].into_iter().enumerate() {
                    self.chip(g, hits, &format!("{m} m"), r(L + i as f32 * (w + 5.), t + 145., w, 28.), Act::TimerSet(m));
                }
            }
            Some(q) => {
                let left = if q.paused { q.end } else { (q.end - now).max(0) };
                g.text(&span((left + 999) / 1000), r(L, t + 140., 100., 30.), 23., true, Al::Left, C::WHITE.a(if q.paused { 0.6 } else { 1. }));
                self.chip(g, hits, "+1 m", r(RIGHT - 108., t + 142., 44., 26.), Act::TimerMore);
                self.button(g, hits, if q.paused { PLAY } else { PAUSE }, RIGHT - 44., t + 155., Act::TimerHold, true, true);
                self.button(g, hits, X, RIGHT - 11., t + 155., Act::TimerOff, false, false);
                Self::bar(g, L, t + 174., CW, left as f32 / q.total as f32, self.accent);
            }
        }
        rule(g, t + 184.);

        let (run, laps) = (self.wid.watch.since.is_some(), &self.wid.watch.laps);
        let at = self.wid.watch.now();
        g.text("Stopwatch", r(L, t + 189., 90., 20.), 12., true, Al::Left, C::WHITE.a(0.7));
        if let Some(l) = laps.last() {
            let one = l - laps.len().checked_sub(2).map_or(0., |i| laps[i]);
            g.text(&format!("Lap {}  {}", laps.len(), tenths(one)), r(RIGHT - 130., t + 189., 130., 20.), 12., false, Al::Right, C::WHITE.a(0.7));
        }
        g.text(&tenths(at), r(L, t + 207., 120., 30.), 23., true, Al::Left, C::WHITE.a(if at > 0. { 1. } else { 0.6 }));
        if at > 0. {
            self.chip(g, hits, if run { "Lap" } else { "Reset" }, r(RIGHT - 78., t + 209., 48., 26.), Act::WatchLap);
        }
        self.button(g, hits, if run { PAUSE } else { PLAY }, RIGHT - 11., t + 222., Act::WatchGo, true, true);
        rule(g, t + 247.);

        match self.wid.sky.clone() {
            Sky::Looking => g.text("Updating weather…", r(L, t + 253., CW, 20.), 12., false, Al::Left, C::WHITE.a(0.6)),
            Sky::Ask(why) => {
                g.para(if why.is_empty() { "Enter a city to see the weather." } else { why }, r(L, t + 256., CW, 40.), 12., C::WHITE.a(0.7));
                self.entry_at(g, hits, t + PH - 46., "City or town");
            }
            Sky::Ready(s) => {
                let a = Act::Town;
                let q = r(L, t + 252., CW, 20.);
                g.text(&s.place, q, 12., true, Al::Left, C::WHITE.a(if self.hot(&a) { 1. } else { 0.7 }));
                hits.push((q, a));
                let (words, d) = sky(s.code, s.day);
                g.icon(d, L + 13., t + 293., 26., self.accent, false);
                g.text(&format!("{:.0}°", s.now), r(L + 34., t + 276., 60., 34.), 25., true, Al::Left, C::WHITE);
                g.text(words, r(L, t + 317., 96., 17.), 12., false, Al::Left, C::WHITE.a(0.85));
                g.text(&format!("Feels {:.0}°", s.feels), r(L, t + 333., 96., 17.), 12., false, Al::Left, C::WHITE.a(0.6));
                let cw = (CW - 96.) / 3.;
                for (i, (c, hi, lo)) in s.days.iter().skip(1).take(3).enumerate() {
                    let q = r(L + 96. + i as f32 * cw, t + 276., cw, 17.);
                    g.text(&DAYS[weekday(day + 1 + i as i64) as usize][..3], q, 11., false, Al::Mid, C::WHITE.a(0.6));
                    g.icon(sky(*c, true).1, q.x + cw / 2., t + 306., 17., C::WHITE.a(0.9), false);
                    g.text(&format!("{hi:.0}°"), r(q.x, t + 317., cw, 17.), 12., true, Al::Mid, C::WHITE.a(0.9));
                    g.text(&format!("{lo:.0}°"), r(q.x, t + 333., cw, 17.), 12., false, Al::Mid, C::WHITE.a(0.55));
                }
            }
        }
    }

    pub(super) fn calendar(&mut self, g: &mut Gfx, t: f32, hits: &mut Vec<(R, Act)>) {
        let today = local_ms().div_euclid(DAY);
        let (y, m) = (self.wid.month.div_euclid(12), self.wid.month.rem_euclid(12));
        g.text(&format!("{} {y}", MONTHS[m as usize]), r(L, t + 40., 120., 24.), 13., true, Al::Left, C::WHITE.a(0.9));
        self.button(g, hits, LEFT, RIGHT - 42., t + 52., Act::Month(-1), false, false);
        self.button(g, hits, RIGHTWARDS, RIGHT - 11., t + 52., Act::Month(1), false, false);
        if civil(today).0 * 12 + civil(today).1 - 1 != self.wid.month || self.wid.day != today {
            self.link(g, hits, "Today", 44., t, Act::Day(today));
        }
        let first = days(y, m + 1, 1);
        let start = first - (weekday(first) - self.wid.local.first_day).rem_euclid(7);
        let w = CW / 7.;
        for i in 0..7 {
            g.text(&DAYS[weekday(start + i) as usize][..2], r(L + i as f32 * w, t + 66., w, 16.), 11., false, Al::Mid, C::WHITE.a(0.55));
        }
        for i in 0..42 {
            let d = start + i;
            let q = r(L + (i % 7) as f32 * w, t + 83. + (i / 7) as f32 * 25., w, 25.);
            let (cx, cy) = (q.x + w / 2., q.y + 12.5);
            let (_, dm, dd) = civil(d);
            let a = Act::Day(d);
            if d == today {
                g.dot(cx, cy, 11., self.accent);
            } else if self.hot(&a) {
                g.dot(cx, cy, 11., C::WHITE.a(0.1));
            }
            if d == self.wid.day {
                g.ring(r(cx - 11.75, cy - 11.75, 23.5, 23.5), 11.75, C::WHITE.a(0.8), 1.2);
            }
            let c = if d == today { INK } else { C::WHITE.a(if dm == m + 1 { 0.92 } else { 0.35 }) };
            g.text(&dd.to_string(), r(q.x, cy - 9., w, 18.), 12., d == today, Al::Mid, c);
            if self.wid.on(d).next().is_some() {
                g.dot(cx, cy + 8.5, 1.3, if d == today { INK } else { self.accent });
            }
            hits.push((q, a));
        }
        g.fill(r(L, t + 238., CW, 1.), 0., C::WHITE.a(0.08));
        let (_, sm, sd) = civil(self.wid.day);
        let when = match self.wid.day - today {
            0 => "Today".into(),
            1 => "Tomorrow".into(),
            -1 => "Yesterday".into(),
            n if n > 0 => format!("In {n} days"),
            n => format!("{} days ago", -n),
        };
        g.text(&format!("{}, {sd} {}", &DAYS[weekday(self.wid.day) as usize][..3], MONTHS[sm as usize - 1]), r(L, t + 242., 140., 20.), 12., true, Al::Left, C::WHITE);
        g.text(&when, r(RIGHT - 90., t + 242., 90., 20.), 12., false, Al::Right, C::WHITE.a(0.6));
        let top = t + 263.;
        let list: Vec<(usize, Rem)> = self.wid.on(self.wid.day).map(|(i, m)| (i, m.clone())).collect();
        if list.is_empty() {
            g.text("No reminders", r(L, top, CW, 22.), 12., false, Al::Left, C::WHITE.a(0.5));
        }
        for (k, (i, m)) in list.into_iter().enumerate() {
            let y = top + k as f32 * REM - self.scroll;
            if y < top - 1. || y + REM > top + 2. * REM + 1. {
                continue;
            }
            let c = C::WHITE.a(if m.rung && m.timed { 0.5 } else { 0.92 });
            g.dot(L + 3., y + 12., 2.5, if m.rung { C::WHITE.a(0.3) } else { self.accent });
            let mut x = L + 12.;
            if m.timed {
                g.text(&self.wid.local.time(m.ms), r(x, y, 58., REM), 12., true, Al::Left, c);
                x += 60.;
            }
            g.text(&m.text, r(x, y, RIGHT - 24. - x, REM), 12., false, Al::Left, c);
            self.button(g, hits, X, RIGHT - 9., y + 12., Act::Forget(i), false, false);
        }
        self.entry_at(g, hits, t + PH - 46., "Try “Meeting 6pm”");
    }
    pub(super) fn calendar_most(&self) -> f32 {
        (self.wid.on(self.wid.day).count() as f32 - 2.).max(0.) * REM
    }
}
const REM: f32 = 24.;

/// Words and a picture for the numbers weather services use (WMO).
fn sky(code: i64, day: bool) -> (&'static str, &'static str) {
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
        assert_eq!((weekday(nye), week(nye), week(nye + 3), week(nye + 4)), (3, 53, 53, 1));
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
