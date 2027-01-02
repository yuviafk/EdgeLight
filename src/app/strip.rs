//! What stays over a game: who talks in the call and the line that is sung. The
//! mouse goes through it. And the card with what came while nobody looked.
use super::*;
use crate::net::Lyrics;

/// How long nobody has to touch anything to be away, in seconds, and how long a
/// game has to take to count as well.
pub const AWAY: u64 = 300;
const PLAYED: u64 = 180;
/// Marks the pop-up with what was missed.
pub const MISSED: &str = "missed";
const HIGH: f32 = 30.;
const WORDS: f32 = 270.;
/// In the small notch: how many faces there are at most, and how wide and high
/// the line of words is.
const MANY: usize = 6;
const LINE_W: f32 = 330.;
const LINE_H: f32 = 22.;

#[derive(Clone, Debug, Default)]
pub struct Missed {
    pub title: String,
    /// The newest message of each person, and how many there are of them.
    pub who: Vec<(Note, usize)>,
    /// Who came into the call and who went.
    pub call: String,
}
#[derive(Default)]
pub struct Absence {
    /// Since when nobody is there, in milliseconds since 1970, and since when
    /// something fills the screen.
    gone: Option<i64>,
    playing: Option<i64>,
    /// Whether the worker was told to follow the song.
    follows: bool,
    /// How wide the line of words is, in steps, so that it does not fidget.
    wide: f32,
    /// Who came and went in the call meanwhile.
    moves: Vec<(String, &'static str)>,
    pub card: Missed,
}

impl App {
    fn sung(&self) -> Option<&str> {
        let s = self.song.as_ref().filter(|s| s.playing)?;
        let Lyrics::Timed(v) = &self.tabs.lyrics else { return None };
        let at = at_now(s, self.song_seen) + 0.15;
        v.iter().take_while(|l| l.0 <= at).last().map(|l| l.1.trim())
    }
    /// Whether the worker has to follow the song while the panel is closed.
    fn wants_song(&self) -> bool {
        if self.hidden { self.style.on[7] } else { self.notched() && self.style.on[10] }
    }
    pub(super) fn follow_song(&mut self) {
        if self.wants_song() != self.absent.follows {
            self.absent.follows ^= true;
            let _ = self.tx.send(Cmd::Follow(self.absent.follows));
        }
    }
    /// Whether there is anything to show over what fills the screen.
    pub fn strip_wanted(&self) -> bool {
        self.strip_call().is_some() || self.strip_words()
    }
    pub fn strip_shown(&self) -> bool {
        self.mode == Mode::Shut && (self.hidden || self.notched() && self.no.over) && self.strip_wanted()
    }
    /// The side panel is out of sight, as something fills the screen. Between
    /// two songs the strip is gone for a moment, and nothing else may take its place.
    pub(super) fn under(&self) -> bool {
        self.mode == Mode::Shut && self.hidden && !self.notched()
    }
    /// Those who are shown, and how many there are besides them.
    fn crowd<'a>(&self, c: &'a Call, most: usize) -> (Vec<&'a crate::discord::Person>, usize) {
        let v = self.first(c, most);
        let more = c.people.len() + c.others - v.len();
        (v, more.min(99))
    }
    /// How large the faces in the small notch are, how far apart, and how high
    /// it is. Over a game nothing in it can be pressed, so it stays smaller.
    fn row(&self) -> (f32, f32, f32) {
        if self.hidden { (9., 26., 26.) } else { (12., 31., 38.) }
    }
    fn time_wide(s: &str) -> f32 {
        s.chars().map(|c| if c == ':' { 3.4 } else { 7.2 }).sum()
    }
    pub(super) fn strip_shown_call(&self) -> bool {
        self.strip_call().is_some()
    }
    /// How wide the call is in the small notch.
    fn call_wide(&self, c: &Call) -> f32 {
        let (v, more) = self.crowd(c, MANY);
        let n = self.notes.len().min(5) as f32;
        v.len().max(1) as f32 * self.row().1 + if more > 0 { 26. } else { 0. } + if self.hidden { if Self::faceless(c) { 18. } else { 0. } } else { 17. + call::KEY * 2. } + 8. + Self::time_wide(&self.call_time(c)) + if n > 0. { 8. + n * 8. } else { 0. }
    }
    /// Whether the small notch has its usual things to tell.
    fn usual(&self) -> bool {
        !self.no.over && !self.hidden && (self.call.is_some() || self.wid.focus.clock.is_some() || self.wid.timer.is_some() || !self.notes.is_empty())
    }
    /// How large the small notch is with what it shows.
    pub(super) fn rest(&self) -> (f32, f32) {
        let top = self.strip_call().map(|c| (self.call_wide(c) + 30., self.row().2)).or(self.usual().then_some(notch::REST));
        match (top, self.second_line()) {
            (None, false) => notch::REST,
            (Some(t), false) => t,
            (None, true) => (self.absent.wide.max(90.) + 30., LINE_H + 2.),
            (Some(t), true) => (t.0.max(self.absent.wide + 30.), t.1 + LINE_H - 2.),
        }
    }
    /// Whether there is a second line: the words, or over a game who just came.
    fn second_line(&self) -> bool {
        self.strip_words() || self.hidden && self.flashing() && self.strip_call().is_some()
    }
    /// What the small notch shows: who is in the call, and the line that is sung.
    pub(super) fn small(&mut self, g: &mut Gfx, k: f32, hits: &mut Vec<(R, Act)>) {
        g.fade = k;
        let mid = NW / 2.;
        let mut y = 0.;
        if let Some(c) = self.strip_call().cloned() {
            let (v, more) = self.crowd(&c, MANY);
            let (rad, step, high) = self.row();
            let (mut x, cy) = (mid - self.call_wide(&c) / 2., high / 2.);
            let paper = self.paper;
            self.paper = C(0., 0., 0., 1.);
            for p in &v {
                self.face_of(g, &c, p, x + step / 2. - 1., cy, rad);
                x += step;
            }
            self.paper = paper;
            if v.is_empty() {
                g.icon(PHONES, x + step / 2., cy, 15., call::GREEN, false);
                x += step;
            }
            if more > 0 {
                g.text(&format!("+{more}"), r(x, cy - 10., 26., 20.), 11.5, true, Al::Mid, C::WHITE);
                x += 26.;
            }
            if self.hidden && Self::faceless(&c) {
                g.icon(if c.deaf { PHONES_OFF } else { MIC }, x + 9., cy, 13.5, C(1., 0.55, 0.53, 1.), false);
                x += 18.;
            }
            let s = self.call_time(&c);
            let wide = Self::time_wide(&s);
            g.text(&s, r(x + 8., cy - 10., wide + 6., 20.), if self.hidden { 11.5 } else { 13. }, false, Al::Left, C::WHITE.a(0.94));
            x += 8. + wide + 8.;
            for n in self.notes.iter().take(5) {
                g.dot(x + 4., cy, 2.2, self.app_colour(n));
                x += 8.;
            }
            if !self.hidden {
                // The gap before the dots is only there with them.
                x = mid + self.call_wide(&c) / 2. - call::KEY * 2.;
                g.fill(r(x - 9., cy - 11., 1., 22.), 0.5, C(1., 1., 1., 0.24));
                self.draw_keys(g, hits, &c, x, high);
            }
            y = high - 2.;
        } else if self.usual() {
            self.status(g);
            y = notch::REST.1 - 2.;
        }
        if self.second_line() {
            let said = self.tabs.said.clone().filter(|_| self.hidden && self.flashing()).map(|s| s.1);
            let t = self.sing_line(said);
            self.absent.wide = ((g.across(&self.sung.0, 12.5) * 1.06 / 30.).ceil() * 30.).min(LINE_W);
            g.fade = k * t;
            let q = r(mid - LINE_W / 2., y + 4. * (1. - t), LINE_W, LINE_H);
            if self.sung.0.is_empty() {
                // Nobody sings for a moment.
                g.icon(plan::Item::Music.show().0, mid, y + LINE_H / 2., 13., C::WHITE.a(0.6), false);
            } else {
                g.text(&self.sung.0.clone(), q, 12.5, true, Al::Mid, C::WHITE);
            }
        }
    }
    /// Takes the line of this moment, and how much of it is there already.
    fn sing_line(&mut self, said: Option<String>) -> f32 {
        let line = said.or_else(|| self.sung().filter(|_| self.strip_words()).map(String::from)).unwrap_or_default();
        if line != self.sung.0 {
            self.sung = (line, Instant::now());
        }
        if self.calm() { 1. } else { ease(self.sung.1, 0.25) }
    }
    /// The side panel has no such strip: the faces stand beside its line.
    pub fn beside(&self) -> bool {
        !self.notched() && self.mode == Mode::Shut && !self.hidden && self.drag == Drag::No && self.strip_call().is_some()
    }
    /// A part of the edge itself, like the notch at the top: black, with hollow
    /// shoulders, `high` along the edge and `wide` into the screen.
    fn bay(g: &mut Gfx, high: f32, wide: f32) -> R {
        let v: Vec<_> = notch::contour(high, wide).into_iter().map(|(x, y)| (W - y, CY + x - NW / 2.)).collect();
        g.shade(r(W - wide, CY - high / 2., wide + 20., high), 12f32.min(high / 4.), 0.35);
        g.shape_run(&v, (W, 0.), (W - wide, 0.), &[(0., C(0., 0., 0., 1.)), (0.6, C(0., 0., 0., 1.)), (1., C(0.05, 0.057, 0.068, 1.))], 1.);
        r(W - wide, CY - high / 2., wide, high)
    }
    pub(super) fn faces_beside(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let Some(c) = self.strip_call().cloned() else { return };
        let (v, more) = self.crowd(&c, 4);
        let off = Self::faceless(&c);
        let news: Vec<C> = self.notes.iter().take(3).map(|n| self.app_colour(n)).collect();
        let h = (v.len().max(1) + usize::from(off)) as f32 * 30. + if more > 0 { 20. } else { 0. } + if news.is_empty() { 0. } else { 12. } + 16.;
        let q = Self::bay(g, h, 38.);
        let (light, paper) = (g.light, self.paper);
        g.light = false;
        self.paper = C(0., 0., 0., 1.);
        let (x, mut y) = (q.x + 19., q.y + 23.);
        for p in v {
            self.face_of(g, &c, p, x, y, 11.5);
            y += 30.;
        }
        if c.people.is_empty() {
            g.icon(PHONES, x, y, 16., call::GREEN, false);
            y += 30.;
        }
        if off {
            g.icon(if c.deaf { PHONES_OFF } else { MIC }, x, y, 15., C(1., 0.55, 0.53, 1.), false);
            y += 30.;
        }
        if more > 0 {
            g.text(&format!("+{more}"), r(q.x, y - 15., 38., 20.), 12., true, Al::Mid, C::WHITE);
            y += 20.;
        }
        for (i, c) in news.iter().enumerate() {
            g.dot(x + (i as f32 - (news.len() - 1) as f32 / 2.) * 8., y - 8., 2.2, *c);
        }
        (g.light, self.paper) = (light, paper);
        hits.push((q, Act::Grab));
    }
    fn strip_call(&self) -> Option<&Call> {
        self.call.as_ref().filter(|_| self.style.on[if self.hidden { 6 } else { 9 }])
    }
    pub(super) fn strip_words(&self) -> bool {
        self.wants_song() && self.song.as_ref().is_some_and(|s| s.playing) && matches!(self.tabs.lyrics, Lyrics::Timed(_))
    }
    /// Whether the faces in it can be seen, for finding out who talks.
    pub(super) fn strip_faces(&self) -> bool {
        self.strip_shown() && self.strip_call().is_some()
    }
    pub(super) fn strip_at(&self) -> R {
        let call = self.strip_call().map_or(0., |c| c.people.len().clamp(1, 4) as f32 * 22. + if self.crowd(c, 4).1 > 0 { 24. } else { 0. } + if Self::faceless(c) { 22. } else { 0. } + 6.);
        let words = if self.strip_words() { WORDS } else if self.flashing() { 150. } else { 0. };
        let w = 12. + call + words + 8.;
        r(W - w, CY - HIGH / 2., w, HIGH)
    }
    pub(super) fn strip_view(&self) -> R {
        // As wide as it can get, so that the window keeps its size.
        let w = 12. + 4. * 22. + 24. + 28. + WORDS + 8.;
        r(W - w - 12., CY - HIGH / 2. - 14., w + 12., HIGH + 28.)
    }
    /// How often it has to look for the next line, in ms, or 0.
    pub(super) fn strip_ticking(&self) -> u32 {
        if self.flashing() {
            return 300;
        }
        // The time of a call runs on, and the next line comes when it is sung.
        let clock = if self.notched() && self.strip_call().is_some() || self.usual() { 1000 } else { 0 };
        let (Some(s), Lyrics::Timed(v), true) = (&self.song, &self.tabs.lyrics, self.strip_words()) else { return clock };
        let at = at_now(s, self.song_seen) + 0.15;
        v.iter().find(|l| l.0 > at).map_or(1000, |l| ((l.0 - at) * 1000.).clamp(30., 1000.) as u32 + 5)
    }
    pub(super) fn strip_moving(&self) -> bool {
        self.mode == Mode::Shut && self.strip_words() && !self.calm() && self.sung.1.elapsed().as_secs_f32() < 0.28
    }
    pub(super) fn strip(&mut self, g: &mut Gfx) {
        self.hits.clear();
        if !self.strip_wanted() {
            return;
        }
        let q = self.strip_at();
        Self::bay(g, q.h, q.w);
        let (light, paper) = (g.light, self.paper);
        g.light = false;
        self.paper = C(0., 0., 0., 1.);
        let (mut x, cy) = (q.x + 10., q.y + HIGH / 2.);
        if let Some(c) = self.strip_call().cloned() {
            let (v, more) = self.crowd(&c, 4);
            for p in v {
                // Those who are quiet step back a little.
                let on = self.talking.contains(&p.name);
                g.fade = if on { 1. } else { 0.72 };
                self.face_of(g, &c, p, x + 10., cy, 9.);
                g.fade = 1.;
                x += 22.;
            }
            if more > 0 {
                g.text(&format!("+{more}"), r(x - 2., cy - 10., 26., 20.), 12., true, Al::Mid, C(1., 1., 1., 1.));
                x += 24.;
            }
            if c.people.is_empty() {
                g.icon(PHONES, x + 9., cy, 15., call::GREEN, false);
                x += 22.;
            }
            if Self::faceless(&c) {
                g.icon(if c.deaf { PHONES_OFF } else { MIC }, x + 9., cy, 15., C(1., 0.55, 0.53, 1.), false);
                x += 22.;
            }
            x += 6.;
        }
        let said = self.tabs.said.clone().filter(|_| self.flashing()).map(|s| s.1);
        let k = self.sing_line(said.clone());
        let wide = q.x + q.w - 10. - x;
        if wide > 20. && !self.sung.0.is_empty() {
            g.text(&self.sung.0.clone(), r(x, q.y + 3. * (1. - k), wide, HIGH), 13.5, true, if said.is_some() { Al::Left } else { Al::Mid }, C(1., 1., 1., k));
        }
        (g.light, self.paper) = (light, paper);
    }

    // ---- what was missed

    /// Told every now and then how long nobody has touched anything.
    pub fn presence(&mut self, idle_ms: u64) -> bool {
        let now = now_ms();
        if self.absent.gone.is_none() && idle_ms >= AWAY * 1000 {
            self.absent.gone = Some(now - idle_ms as i64);
            if self.absent.playing.is_none() {
                self.absent.moves.clear();
            }
        } else if idle_ms < 3000 && !self.hidden {
            if let Some(t) = self.absent.gone.take() {
                self.welcome("While you were away", t, now);
                return true;
            }
        }
        false
    }
    /// Something fills the screen from now on, or does not any more.
    pub fn screen_full(&mut self, on: bool) {
        self.hidden = on;
        let now = now_ms();
        if on {
            self.absent.playing = Some(now);
            if self.absent.gone.is_none() {
                self.absent.moves.clear();
            }
        }
        if let Some(t) = self.absent.playing.filter(|_| !on) {
            self.absent.playing = None;
            if now - t > PLAYED as i64 * 1000 {
                // Who was away too is told once.
                let t = self.absent.gone.take().map_or(t, |g| g.min(t));
                self.welcome("While the screen was full", t, now);
            }
        }
        // What waited comes now, or after the card.
        if (self.mode != Mode::Open || on) && !self.welcoming() {
            // A reply that is being written stays.
            self.go(Mode::Shut, 0.);
        }
        self.follow_song();
    }
    pub(super) fn moved_unseen(&mut self, who: &[String], how: &'static str) {
        if self.absent.gone.is_some() || self.absent.playing.is_some() {
            for n in who {
                // Coming and going again leaves only the last.
                self.absent.moves.retain(|m| m.0 != *n);
                self.absent.moves.push((n.clone(), how));
            }
            let n = self.absent.moves.len().saturating_sub(30);
            self.absent.moves.drain(..n);
        }
    }
    fn welcome(&mut self, title: &str, since: i64, now: i64) {
        let moves = std::mem::take(&mut self.absent.moves);
        if !self.style.on[8] || self.quiet || self.hushed() {
            return;
        }
        let mut who: Vec<(Note, usize)> = vec![];
        for n in self.notes.iter().filter(|n| n.ms >= since && !self.muted.contains(&n.app)) {
            match who.iter_mut().find(|w| w.0.who == n.who && w.0.app == n.app) {
                Some(w) => w.1 += 1,
                None => who.push((n.clone(), 1)),
            }
        }
        // Who left again is no news in a call that is over.
        let call = if self.call.is_none() { String::new() } else {
            let names = |how: &str| moves.iter().filter(|m| m.1 == how).map(|m| m.0.as_str()).collect::<Vec<_>>();
            [("joined", names("joined")), ("left", names("left"))].into_iter().filter(|x| !x.1.is_empty()).map(|(how, v)| match v.len() {
                1 | 2 => format!("{} {how}", v.join(" and ")),
                n => format!("{} and {} more {how}", v[0], n - 1),
            }).collect::<Vec<_>>().join(" · ")
        };
        if who.is_empty() && call.is_empty() {
            return;
        }
        let m = (now - since) / 60_000;
        let long = if m < 60 { format!("{m} min") } else { format!("{} h {} min", m / 60, m % 60) };
        self.absent.card = Missed { title: format!("{title} · {long}"), who, call };
        // The messages it tells of need no pop-up of their own.
        self.later.retain(|l| l.0.id == 0);
        let card = Note { site: MISSED.into(), ..Self::own("", "") };
        if self.mode == Mode::Open {
            self.later.push((card, 12_000));
        } else {
            self.remember();
            self.show_peek(card, 12_000);
        }
    }
    pub(super) fn welcoming(&self) -> bool {
        self.peek.as_ref().is_some_and(|n| n.site == MISSED)
    }
    /// Half the height of the card at the side; the notch takes all of it.
    pub(super) fn card_high(&self) -> f32 {
        let c = &self.absent.card;
        34. + if c.who.is_empty() { 0. } else { 46. } + if c.call.is_empty() { 0. } else { 24. } + 8.
    }
    pub(super) fn missed_card(&self, g: &mut Gfx, q: R) {
        let c = &self.absent.card;
        g.icon(PAST, q.x + 8., q.y + 18., 16., C::WHITE.a(0.85), false);
        g.text(&c.title, r(q.x + 24., q.y + 7., q.w - 24., 22.), 13.5, true, Al::Left, C::WHITE);
        let mut y = q.y + 34.;
        if !c.who.is_empty() {
            let n = c.who.len().min(5);
            for (i, (n, k)) in c.who.iter().take(5).enumerate() {
                let x = q.x + i as f32 * 38.;
                self.badge(g, n, r(x, y + 2., 30., 30.));
                if *k > 1 {
                    let s = (*k).min(99).to_string();
                    let w = 9. + s.len() as f32 * 6.;
                    g.fill(r(x + 31. - w, y - 1., w, 14.), 7., C(0.93, 0.3, 0.33, 1.));
                    g.text(&s, r(x + 31. - w, y - 1., w, 14.), 10., true, Al::Mid, C(1., 1., 1., 1.));
                }
            }
            let x = q.x + n as f32 * 38. + 6.;
            let all: usize = c.who.iter().map(|w| w.1).sum();
            g.text(&if all == 1 { "1 message".into() } else { format!("{all} messages") }, r(x, y, q.x + q.w - x, 18.), 13., true, Al::Left, C::WHITE);
            let names: Vec<&str> = c.who.iter().map(|w| w.0.who.as_str()).collect();
            g.text(&names.join(", "), r(x, y + 17., q.x + q.w - x, 17.), 12., false, Al::Left, C::WHITE.a(0.7));
            y += 46.;
        }
        if !c.call.is_empty() {
            g.icon(PHONES, q.x + 8., y + 9., 15., call::GREEN, false);
            g.text(&c.call, r(q.x + 24., y, q.w - 24., 18.), 12.5, false, Al::Left, C::WHITE.a(0.85));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> (App, Gfx, std::sync::mpsc::Receiver<Cmd>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (App::new(tx, true), Gfx::new().unwrap(), rx)
    }
    fn note(id: u32, who: &str, ms: i64) -> Note {
        Note { id, app: "WhatsApp".into(), aumid: "w".into(), site: String::new(), who: who.into(), text: "hi".into(), ms }
    }
    fn lounge(n: usize) -> Call {
        Call { server: "House".into(), channel: "Lounge".into(), since: now_ms(), people: (0..n).map(|i| crate::discord::Person { name: format!("P{i}"), ..Default::default() }).collect(), vol: 1., leave: true, ..Call::default() }
    }
    fn draw(a: &mut App, g: &mut Gfx) {
        let v = a.view();
        g.size(v.w.ceil() as i32, v.h.ceil() as i32).unwrap();
        g.begin(1.).unwrap();
        a.draw(g);
    }
    #[test]
    fn over_a_game_there_is_only_the_strip() {
        for look in LOOKS {
            let (mut a, mut g, rx) = app();
            a.look = look.0;
            assert!(!a.strip_shown());
            a.screen_full(true);
            assert!(!a.strip_shown() && rx.try_iter().any(|c| matches!(c, Cmd::Follow(true))));
            a.hear(Msg::Call(Some(lounge(7))), &mut g);
            assert!(a.strip_shown() && a.mode == Mode::Shut && a.ghost() && a.shows_people());
            a.hear(Msg::Talk(vec!["P6".into()]), &mut g);
            a.hear(Msg::Song(Some(Song { title: "t".into(), artist: String::new(), len: 90., at: 10., playing: true })), &mut g);
            a.hear(Msg::Lyrics("t".into(), Lyrics::Timed(vec![(0., "one".into()), (9., "two".into()), (60., "three".into())])), &mut g);
            draw(&mut a, &mut g);
            assert!(a.sung.0 == "two" && a.hits.is_empty() && a.strip_ticking() > 0 && a.crowd(&lounge(7), 6).1 == 1);
            let (v, q) = (a.view(), if a.notched() { let (w, h) = a.rest(); r((NW - w) / 2. - 10., 0., w + 20., h) } else { a.strip_at() });
            assert!(q.x >= v.x && q.x + q.w <= v.x + v.w && q.y >= v.y && q.y + q.h <= v.y + v.h, "{q:?} in {v:?}");
            // News is told in it, and nothing opens over the game.
            a.hear(Msg::Moved { joined: vec!["Nova".into()], left: vec![], channel: "Lounge".into() }, &mut g);
            draw(&mut a, &mut g);
            assert!(a.sung.0 == "Nova joined" && a.mode == Mode::Shut);
            a.hear(Msg::Notes(Some(vec![])), &mut g);
            a.hear(Msg::Notes(Some(vec![note(1, "Maa", now_ms())])), &mut g);
            a.reveal(false);
            a.say("timer", "over", 9);
            assert!(a.mode == Mode::Shut && a.later.len() == 1);
            a.style.on[6] = false;
            a.style.on[7] = false;
            assert!(!a.strip_shown());
            // Between two songs there is nothing, and no panel either.
            draw(&mut a, &mut g);
            assert!(a.ghost() && a.hits.is_empty() && a.view().h < 60.);
            // What had to wait comes afterwards.
            a.screen_full(false);
            assert!(a.mode == Mode::Peek && a.peek.as_ref().is_some_and(|p| p.who == "timer"));
        }
    }
    #[test]
    fn mute_and_deafen_in_the_small_notch() {
        let (mut a, mut g, rx) = app();
        (a.look, a.mode) = (Look::Notch, Mode::Shut);
        (a.style.on[6], a.style.on[9], a.style.on[10]) = (true, true, false);
        let who = |name: &str, mute, deaf, you| crate::discord::Person { name: name.into(), mute, deaf, you };
        let mut c = Call { people: vec![who("A", true, false, false), who("B", false, false, false), who("You", false, false, true)], server: "S".into(), channel: "C".into(), since: now_ms() - 1_697_941_000, others: 0, mute: false, deaf: false, vol: 1., leave: true };
        a.hear(Msg::Call(Some(c.clone())), &mut g);
        a.go(Mode::Shut, 0.);
        a.no.settle(false);
        draw(&mut a, &mut g);
        assert!(a.sound_keys() && a.rest().1 == 38. && a.rest().0 < NW - 20.);
        let at = |a: &App, x: &Act| a.hits.iter().find(|h| h.1 == *x).map(|h| h.0);
        let sound = |a: &App| a.call.as_ref().map(|c| (c.mute, c.deaf)).unwrap();
        for (x, want, what) in [(Act::CallMute, (true, false), "Mute"), (Act::CallDeaf, (true, true), "Deafen"), (Act::CallMute, (false, false), "Mute")] {
            let q = at(&a, &x).unwrap();
            assert!(q.w >= 32. && q.h >= 32.);
            let (x, y) = (q.x + q.w / 2., q.y + q.h / 2.);
            a.after.clear();
            a.mouse_move(x, y);
            // The notch stays as it is under the mouse, also when it waits there.
            a.hover_in();
            assert!(a.mode == Mode::Shut && !a.after.contains(&After::NearIn));
            a.mouse_down(x, y);
            a.mouse_up(x, y);
            assert!(a.mode == Mode::Shut && sound(&a) == want && a.signs_moving());
            assert!(rx.try_iter().any(|c| matches!(c, Cmd::Call(d) if format!("{d:?}") == what)));
            draw(&mut a, &mut g);
        }
        // What Discord says holds, and is not shown as a change when it is none.
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!a.signs_moving());
        a.hear(Msg::Call(Some(c.clone())), &mut g);
        assert!(!a.signs_moving() && a.signs.is_empty());
        c.people[1].deaf = true;
        a.hear(Msg::Call(Some(c.clone())), &mut g);
        assert!(a.signs_moving() && a.signs.len() == 1 && a.signs.contains_key("B"));
        c.deaf = true;
        a.hear(Msg::Call(Some(c)), &mut g);
        assert!(sound(&a).1);
        // Beside them the notch opens as ever, and over a game they are not there.
        a.mouse_move(NW / 2. - 60., 12.);
        a.hover_in();
        assert!(a.mode == Mode::Open && !a.sound_keys());
        a.go(Mode::Shut, 0.);
        a.no.settle(false);
        a.screen_full(true);
        draw(&mut a, &mut g);
        assert!(!a.sound_keys() && at(&a, &Act::CallMute).is_none() && a.rest().1 < 30.);
    }
    #[test]
    fn what_was_missed_is_told_once() {
        let (mut a, mut g, _rx) = app();
        let now = now_ms();
        a.hear(Msg::Call(Some(lounge(2))), &mut g);
        a.go(Mode::Shut, 0.);
        a.hear(Msg::Notes(Some(vec![note(1, "Old", now - 999_999)])), &mut g);
        a.presence(200_000);
        a.presence(301_000);
        a.hear(Msg::Moved { joined: vec!["Nova".into(), "Kabir".into()], left: vec![], channel: "L".into() }, &mut g);
        a.hear(Msg::Moved { joined: vec![], left: vec!["Nova".into()], channel: "L".into() }, &mut g);
        a.hear(Msg::Notes(Some(vec![note(4, "Maa", now), note(3, "Riya", now - 5), note(2, "Maa", now - 9), note(1, "Old", now - 999_999)])), &mut g);
        a.later.clear();
        a.presence(500);
        assert!(a.welcoming() && a.mode == Mode::Peek);
        let c = a.absent.card.clone();
        assert!(c.who.len() == 2 && c.who[0].0.who == "Maa" && c.who[0].1 == 2 && c.call == "Kabir joined · Nova left", "{c:?}");
        assert!(c.title.starts_with("While you were away · 5 min"));
        for look in LOOKS {
            a.look = look.0;
            a.aim();
            for _ in 0..60 { a.step(0.02); }
            draw(&mut a, &mut g);
        }
        a.go(Mode::Shut, 0.);
        a.notes.retain(|n| n.id == 1);
        a.presence(301_000);
        a.presence(10);
        assert!(a.mode == Mode::Shut, "nothing new");
        // After a game a reminder waits for the card and is not lost.
        a.screen_full(true);
        a.absent.playing = Some(now - 999_999);
        a.say("Water the plants", "now", 9);
        a.hear(Msg::Notes(Some(vec![note(9, "Riya", now), note(1, "Old", now - 9_999_999)])), &mut g);
        a.screen_full(false);
        assert!(a.welcoming() && a.later.len() == 1);
        a.go(Mode::Shut, 0.);
        assert!(a.mode == Mode::Peek && a.peek.as_ref().is_some_and(|p| p.who == "Water the plants"));
        a.go(Mode::Shut, 0.);
        // Nobody wants to be told.
        a.quiet = true;
        a.absent.gone = Some(now - 999_999);
        a.presence(10);
        assert!(a.mode == Mode::Shut);
        a.quiet = false;
        // In a call it stays over every other program too, only the faces.
        a.style.on[9] = true;
        a.hear(Msg::Call(Some(lounge(3))), &mut g);
        a.go(Mode::Shut, 0.);
        a.later.clear();
        for _ in 0..90 {
            a.step(0.05);
        }
        a.in_front(true);
        for _ in 0..90 {
            a.step(0.05);
        }
        assert!(!a.hidden && a.shows_people() && a.strip_shown() == a.notched() && a.beside() != a.notched());
        draw(&mut a, &mut g);
        // What is seen there opens like everywhere else.
        assert!(!a.ghost() && a.hits.iter().any(|h| h.1 == Act::Grab) && !a.strip_words());
        // The words too, without a call as well, and each has its own switch.
        a.hear(Msg::Song(Some(Song { title: "t".into(), artist: String::new(), len: 90., at: 10., playing: true })), &mut g);
        a.hear(Msg::Lyrics("t".into(), Lyrics::Timed(vec![(0., "one".into()), (60., "two".into())])), &mut g);
        for look in [Look::Notch, Look::Glass] {
            a.look = look;
            let both = a.rest();
            assert!(a.strip_words() == a.notched());
            draw(&mut a, &mut g);
            a.style.on[9] = false;
            assert!(!a.notched() || a.strip_shown() && a.rest().1 < both.1);
            draw(&mut a, &mut g);
            a.style.on[10] = false;
            assert!(!a.strip_words() && !a.strip_shown() && a.rest() == notch::REST);
            (a.style.on[9], a.style.on[10]) = (true, true);
        }
        a.look = Look::Glass;
        a.hear(Msg::Song(None), &mut g);
        // It does not stand in the way of the panel or of news.
        a.hear(Msg::Moved { joined: vec!["Nova".into()], left: vec![], channel: "Lounge".into() }, &mut g);
        assert!(a.mode == Mode::Peek && !a.strip_shown() && !a.beside());
        a.go(Mode::Shut, 0.);
        a.style.on[9] = false;
        for _ in 0..90 {
            a.step(0.05);
        }
        assert!(!a.strip_shown() && !a.beside());
        a.in_front(false);
        // Switched off.
        a.style.on[8] = false;
        a.absent.gone = Some(now - 999_999);
        a.presence(10);
        assert!(a.mode == Mode::Shut);
    }
}
