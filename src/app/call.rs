//! The pop-up at the edge, the running programs, and a call in Discord.
use super::*;
use crate::discord::{Call, Do, PAL};

pub const GREEN: C = C(0.24, 0.86, 0.45, 1.);
pub const RED: C = C(0.9, 0.34, 0.37, 1.);
const CORAL: C = C(1., 0.45, 0.43, 1.);
/// How long a change of the microphone or the headphones takes, in seconds.
const SOFT: f32 = 0.15;
/// The room of one of the two in the small notch; its circle is 28 wide.
pub(super) const KEY: f32 = 32.;
/// What stands on the face of somebody who is muted or deafened.
fn sign(mute: bool, deaf: bool) -> Option<&'static str> {
    if deaf { Some(PHONES_OFF) } else if mute { Some(MIC) } else { None }
}
/// How high the two cards of the pop-up are.
const CALL: f32 = 74.;
const SONG: f32 = 66.;

impl App {
    /// Half the height of the pop-up.
    pub(super) fn peek_half(&self) -> f32 {
        if self.peek.is_some() {
            return if self.tiny() { 20. } else if self.welcoming() { self.card_high() / 2. } else { 28. };
        }
        let h = if self.call.is_some() { CALL } else { 0. } + if self.song.is_some() { SONG } else { 0. };
        if h == 0. { 28. } else { h / 2. }
    }
    /// Whether the pop-up is only about somebody's microphone or sound.
    pub(super) fn tiny(&self) -> bool {
        self.peek.as_ref().is_some_and(|n| n.site == VOICE)
    }
    pub(super) fn peek_wide(&self) -> f32 {
        if self.tiny() { 226. } else { PEEK }
    }
    pub(super) fn hush_card(&self, g: &mut Gfx, n: &Note) {
        let (x, end) = (W - self.peek_wide() + 14., W - 16.);
        self.face(g, &n.aumid, x + 12., CY, 12.);
        let red = if self.light { C(0.78, 0.16, 0.2, 1.) } else { C(1., 0.55, 0.53, 1.) };
        let (d, ink) = match n.text.as_str() {
            "muted" => (MIC, red),
            "unmuted" => (TALK, GREEN),
            "deafened" => (PHONES_OFF, red),
            _ => (PHONES, GREEN),
        };
        g.icon(d, end - 8., CY, 16., ink, false);
        let wide = g.across(&n.text, 12.5) + 4.;
        let from = end - 24. - wide;
        g.text(&n.text, r(from, CY - 10., wide, 20.), 12.5, false, Al::Right, C::WHITE.a(0.8));
        g.text(&n.who, r(x + 32., CY - 10., from - 6. - x - 32., 20.), 13.5, true, Al::Left, C::WHITE);
    }
    /// The essentials, for a mouse that waits at the edge: the call over the music.
    pub(super) fn glance(&mut self, g: &mut Gfx, x: f32, hits: &mut Vec<(R, Act)>) {
        let mut y = CY - self.peek_half();
        if let Some(c) = self.call.clone() {
            self.call_card(g, hits, x, y, &c);
            y += CALL;
            if self.song.is_some() {
                self.rule(g, x, y, W - 14. - x);
            }
        }
        if let Some(s) = self.song.clone() {
            self.song_card(g, hits, x, y + SONG / 2., &s);
        }
    }
    fn song_card(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, cy: f32, s: &Song) {
        if self.style.on[2] {
            let deg = self.tabs.spin(s.playing, self.calm());
            g.dot(x + 24.5, cy + 2., 24., C(0., 0., 0., 0.25));
            self.disc(g, x + 24., cy, 24., deg);
        } else {
            self.cover(g, r(x, cy - 23., 46., 46.), 9.);
        }
        let (x, end) = (x + 60., W - 16.);
        g.text(&s.title, r(x, cy - 24., end - 96. - x, 20.), 14.5, true, Al::Left, C::WHITE);
        g.text(&s.artist, r(x, cy - 6., end - 96. - x, 17.), 12.5, false, Al::Left, C::WHITE.a(0.68));
        let k = if s.len > 0. { (at_now(s, self.song_seen) / s.len).clamp(0., 1.) } else { 0. };
        g.fill(r(x, cy + 18., end - x, 3.), 1.5, C::WHITE.a(0.22));
        g.fill(r(x, cy + 18., ((end - x) * k).max(3.), 3.), 1.5, C::WHITE);
        let by = cy - 8.;
        self.step_button(g, hits, PREV, end - 78., by, Act::Prev);
        self.step_button(g, hits, NEXT, end - 8., by, Act::Next);
        self.go_button(g, hits, end - 43., by, 14.5, s.playing);
    }
    fn call_card(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, c: &Call) {
        let (end, cy) = (W - 16., y + 21.);
        self.call_icon(g, r(x, cy - 10., 20., 20.), c);
        let name = if c.channel.is_empty() { "Discord call" } else { &c.channel };
        let faces = c.people.len().min(4);
        // A call may be weeks old.
        let when = self.call_time(c);
        let wide = g.across(&when, 12.5).max(30.) + 4.;
        let time = end - wide;
        let from = time - 14. - faces as f32 * 19.;
        g.text(name, r(x + 29., cy - 11., from - 10. - x - 29., 22.), 14.5, true, Al::Left, C::WHITE);
        if faces > 0 {
            g.fill(r(time - 3., cy - 9., 1., 18.), 0., C::WHITE.a(0.28));
        }
        for (i, p) in self.first_four(c).into_iter().enumerate() {
            self.face_of(g, c, p, from + 6. + i as f32 * 19., cy, 11.5);
        }
        g.text(&when, r(time, cy - 11., wide, 22.), 12.5, false, Al::Right, C::WHITE.a(0.8));
        self.call_buttons(g, hits, x, y + 41., end - x, 25., c);
        hits.push((r(x - 10., y, end - x - 40., 38.), Act::Calling(true)));
    }
    /// Those who are shown where there is little room: you first, and whoever
    /// talks. The others keep their places.
    pub(super) fn first_four<'a>(&self, c: &'a Call) -> Vec<&'a crate::discord::Person> {
        self.first(c, 4)
    }
    pub(super) fn first<'a>(&self, c: &'a Call, most: usize) -> Vec<&'a crate::discord::Person> {
        let talks = |p: &crate::discord::Person| self.talking.contains(&p.name);
        let all: Vec<_> = c.people.iter().filter(|p| p.you).chain(c.people.iter().filter(|p| !p.you)).collect();
        let mut v: Vec<_> = all.iter().copied().take(most).collect();
        for p in all.into_iter().skip(most).filter(|p| talks(p)) {
            let Some(i) = v.iter().rposition(|q| !talks(q) && !q.you) else { break };
            v[i] = p;
        }
        v
    }
    /// Whether people of the call can be seen here now.
    pub fn shows_people(&self) -> bool {
        self.strip_faces() || self.call.is_some() && !self.hidden && match self.mode {
            Mode::Shut => self.notched() && !self.ghost() || self.beside(),
            Mode::Peek => self.peek.is_none(),
            Mode::Open => self.tab == Tab::Apps,
        }
    }
    pub(super) fn call_time(&self, c: &Call) -> String {
        clock(((now_ms() - c.since) / 1000).max(0) as f32)
    }
    /// The picture of the server the call is on, or Discord's own icon.
    pub(super) fn call_icon(&self, g: &mut Gfx, q: R, c: &Call) {
        let key = format!("{PAL}{}", crate::discord::of_server(&c.server));
        if c.server.is_empty() || !g.pic(&key, q, q.w * 0.3) {
            self.discord_icon(g, q);
        }
    }
    pub(super) fn discord_icon(&self, g: &mut Gfx, q: R) {
        // Its own icon, as the program on this computer has it.
        let exe = self.tabs.programs.iter().find(|p| p.name == "Discord").map_or("", |p| p.exe.as_str());
        let of = self.notes.iter().find(|n| n.app == "Discord").map_or("", |n| n.logo());
        if !g.pic(crate::discord::ICON, q, q.w * 0.25) && !g.pic(exe, q, q.w * 0.25) && !g.pic(of, q, q.w * 0.25) {
            g.fill(q, q.w * 0.3, tabs::brand("Discord").unwrap_or(C::WHITE));
            g.icon(PHONES, q.x + q.w / 2., q.y + q.h / 2., q.w * 0.66, C(1., 1., 1., 1.), false);
        }
    }
    /// Muted or deafened but not in the list, so there is no face to say it on.
    pub(super) fn faceless(c: &Call) -> bool {
        (c.mute || c.deaf) && !c.people.iter().any(|p| p.you)
    }
    /// A face that also says whether its owner is muted or deafened. Where the
    /// microphone and the headphones stand beside it, yours says nothing.
    pub(super) fn face_of(&self, g: &mut Gfx, c: &Call, p: &crate::discord::Person, cx: f32, cy: f32, rad: f32) {
        self.face(g, &p.name, cx, cy, rad);
        if p.you && self.sound_keys() {
            return;
        }
        // Your own state is known sooner from the buttons.
        let now = if p.you { sign(c.mute, c.deaf) } else { sign(p.mute, p.deaf) };
        let (was, k) = self.signs.get(&p.name).map_or((now, 1.), |s| (s.0, self.turned(s.1)));
        let (x, y, fade) = (cx + rad * 0.74, cy + rad * 0.7, g.fade);
        for (d, k) in [(was, 1. - k), (now, k)] {
            let Some(d) = d.filter(|_| k > 0.) else { continue };
            g.fade = fade * k;
            g.dot(x, y, 7.5, self.paper);
            g.dot(x, y, 6.5, C(0.15, 0.16, 0.18, 1.));
            g.outline(d, x, y, 9., C(0.9, 0.91, 0.93, 1.), 0.95);
        }
        g.fade = fade;
    }
    fn changed_sound(&mut self, was: Option<(bool, bool)>) {
        if let (Some(was), Some(now)) = (was, self.call.as_ref().map(|c| (c.mute, c.deaf))) {
            self.note_sound(was, now);
        }
    }
    /// How much of a change is done that began then.
    fn turned(&self, since: Instant) -> f32 {
        if self.calm() { 1. } else { ease(since, SOFT) }
    }
    /// Remembers what changed in the call, so that it can be shown softly.
    pub(super) fn note_signs(&mut self, new: Option<&Call>) {
        self.signs.retain(|_, s| s.1.elapsed().as_secs_f32() < SOFT);
        let (Some(old), Some(new)) = (&self.call, new) else { return };
        for p in new.people.iter().filter(|p| !p.you) {
            if let Some(o) = old.people.iter().find(|o| o.name == p.name).map(|o| sign(o.mute, o.deaf)).filter(|o| *o != sign(p.mute, p.deaf)) {
                self.signs.insert(p.name.clone(), (o, Instant::now()));
            }
        }
        let (was, now) = ((old.mute, old.deaf), (new.mute, new.deaf));
        self.note_sound(was, now);
    }
    /// The same for yourself.
    fn note_sound(&mut self, was: (bool, bool), now: (bool, bool)) {
        for (i, same) in [was.0 == now.0, was.1 == now.1].into_iter().enumerate() {
            if !same {
                self.sound_at[i] = Instant::now();
            }
        }
        let you = self.call.as_ref().and_then(|c| c.people.iter().find(|p| p.you)).map(|p| p.name.clone());
        if let Some(n) = you.filter(|_| sign(was.0, was.1) != sign(now.0, now.1)) {
            self.signs.insert(n, (sign(was.0, was.1), Instant::now()));
        }
    }
    pub(super) fn signs_moving(&self) -> bool {
        let young = |t: &Instant| t.elapsed().as_secs_f32() < SOFT + 0.03;
        !self.calm() && self.call.is_some() && (self.sound_at.iter().any(young) || self.signs.values().any(|s| young(&s.1)) || self.sound_keys() && young(&self.over_at))
    }
    /// Whether the microphone and the headphones can be pressed in the small notch.
    pub(super) fn sound_keys(&self) -> bool {
        self.notched() && self.mode == Mode::Shut && !self.hidden && self.strip_shown_call()
    }
    /// How long the mouse has to be on it until it opens, in ms. Beside the two
    /// a little longer, as it may only be on its way to them.
    pub fn patience(&self) -> u32 {
        if !self.notched() { 260 } else if self.sound_keys() { 140 } else { 70 }
    }
    /// The mouse is on one of them, where the notch must not open.
    pub(super) fn on_key(&self) -> bool {
        self.mode == Mode::Shut && matches!(self.over, Some(Act::CallMute | Act::CallDeaf))
    }
    /// The microphone and the headphones, from `x` to the right.
    pub(super) fn draw_keys(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, c: &Call, x: f32, high: f32) {
        let cy = high / 2.;
        for (i, (a, on, off, is_off)) in [(Act::CallMute, TALK, MIC, c.mute), (Act::CallDeaf, PHONES, PHONES_OFF, c.deaf)].into_iter().enumerate() {
            let cx = x + KEY * (i as f32 + 0.5);
            let t = self.turned(self.sound_at[i]);
            let (k, warm, fade) = (if is_off { t } else { 1. - t }, self.near(&a), g.fade);
            g.dot(cx, cy, 14. - 0.7 * self.pressed(&a), C(1., 1., 1., 0.11 + 0.08 * warm).mix(C(0.95, 0.25, 0.3, 0.27 + 0.09 * warm), k));
            for (d, ink, k) in [(on, C(1., 1., 1., 0.95), 1. - k), (off, CORAL, k)] {
                g.fade = fade * k;
                if k > 0. {
                    g.icon(d, cx, cy, 16., ink, false);
                }
            }
            g.fade = fade;
            // Down to the edge, so the way to it does not open the notch.
            hits.push((r(cx - KEY / 2., 0., KEY, high), a));
        }
    }
    fn near(&self, a: &Act) -> f32 {
        let k = self.turned(self.over_at);
        if self.over.as_ref() == Some(a) { k } else if self.left.as_ref() == Some(a) { 1. - k } else { 0. }
    }
    /// What a press would do, below the one the mouse is on.
    pub(super) fn key_tip(&self, g: &mut Gfx, hits: &[(R, Act)], y: f32) {
        let Some(c) = self.call.as_ref().filter(|_| self.sound_keys()) else { return };
        for (q, a) in hits {
            let s = match a { Act::CallMute if c.mute => "Unmute", Act::CallMute => "Mute", Act::CallDeaf if c.deaf => "Undeafen", Act::CallDeaf => "Deafen", _ => continue };
            let k = self.near(a);
            if k <= 0. {
                continue;
            }
            let w = g.across(s, 12.) + 18.;
            let t = r((q.x + q.w / 2. - w / 2.).min(NW - w - 2.), y + 5., w, 22.);
            g.fade = k;
            g.fill(t, 7., C(0.1, 0.105, 0.12, 0.97));
            g.ring(t, 7., C(1., 1., 1., 0.12), 1.);
            g.text(s, t, 12., false, Al::Mid, C(1., 1., 1., 0.95));
            g.fade = 1.;
        }
    }
    pub(super) fn face(&self, g: &mut Gfx, name: &str, cx: f32, cy: f32, rad: f32) {
        if self.talking.iter().any(|n| n == name) {
            g.dot(cx, cy, rad + 3., GREEN);
        }
        g.dot(cx, cy, rad + 1.2, self.paper);
        if g.disc(&format!("{PAL}{name}"), cx, cy, rad, 0., 1.) {
            return;
        }
        // Who also wrote has a picture with the message.
        if let Some(n) = self.notes.iter().find(|n| n.app == "Discord" && n.who == name) {
            if g.disc(&crate::photos::key(n), cx, cy, rad, 0., 1.) {
                return;
            }
        }
        let sum = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
        g.dot(cx, cy, rad, hsv((sum % 360) as f32, 0.42, 0.85));
        g.text(&initial(name), r(cx - rad, cy - rad, rad * 2., rad * 2.), rad, true, Al::Mid, C(0.05, 0.07, 0.11, 1.));
    }
    /// Mute, deafen and leave. What cannot be done is not offered.
    pub(super) fn call_buttons(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32, h: f32, c: &Call) {
        let third = if c.leave { (HANG_UP, "Leave", Act::CallLeave) } else { (OUT_OF, "Discord", Act::CallOpen) };
        let all = [(if c.mute { MIC } else { TALK }, if c.mute { "Unmute" } else { "Mute" }, Act::CallMute, c.mute), (if c.deaf { PHONES_OFF } else { PHONES }, if c.deaf { "Undeafen" } else { "Deafen" }, Act::CallDeaf, c.deaf), (third.0, third.1, third.2, false)];
        let bw = (w - 16.) / 3.;
        for (i, (d, name, a, on)) in all.into_iter().enumerate() {
            let q = r(x + i as f32 * (bw + 8.), y, bw, h);
            let (k, red) = (self.warm(&a), a == Act::CallLeave);
            let rad = (h * 0.34).min(12.);
            // White while it is on, so a muted microphone is seen at once.
            let ink = if on { INK } else if red { C(1., 1., 1., 1.) } else { C::WHITE };
            g.fill(q, rad, if red { RED.mix(C(1., 1., 1., 1.), 0.12 * k) } else if on { C::WHITE.a(0.9 + 0.1 * k) } else { C::WHITE.a(0.1 + 0.08 * k) });
            if !red && !on {
                g.ring(q, rad, C::WHITE.a(0.3), 1.);
            }
            let size = 12.;
            let tw = name.len() as f32 * size * 0.54;
            let ix = q.x + ((q.w - tw - 21.) / 2. + 8.).max(13.);
            g.icon(d, ix, y + h / 2., 15. - 1.2 * self.pressed(&a), ink, false);
            g.text(name, r(ix + 12., y, q.x + q.w - ix - 10., h), size, true, Al::Left, ink);
            hits.push((q, a));
        }
    }

    pub fn is_muted(&self) -> bool {
        self.call.as_ref().is_some_and(|c| c.mute || c.deaf)
    }
    /// The keys that mute were pressed, whatever program is in front.
    pub fn push_mute(&mut self) {
        if self.call.is_none() {
            return if self.mode == Mode::Open { self.flash("No call right now") } else if !self.hidden { self.say("No Discord call right now", "These keys mute you during a call", 2500) };
        }
        self.call_act(Act::CallMute);
        let Some(c) = &self.call else { return };
        let (on, me) = (c.mute, c.people.iter().find(|p| p.you).map_or("You".into(), |p| p.name.clone()));
        if self.mode == Mode::Open || self.hidden {
            self.flash(if on { "You are muted" } else { "You can be heard" });
        } else {
            self.show_peek(Note { id: 0, app: "Discord".into(), aumid: me, site: VOICE.into(), who: "You".into(), text: if on { "muted" } else { "unmuted" }.into(), ms: 0 }, 1500);
        }
    }
    pub(super) fn call_act(&mut self, a: Act) {
        let send = |s: &Self, d| {
            let _ = s.tx.send(Cmd::Call(d));
        };
        match a {
            Act::Calling(on) => {
                self.switch(Tab::Apps);
                self.calling = on;
                self.scroll = 0.;
                if on && self.mode != Mode::Open {
                    self.by = CY;
                    self.go(Mode::Open, 60.);
                }
            }
            // Shown at once; Discord's answer comes a moment later.
            Act::CallMute => {
                let was = self.call.as_ref().map(|c| (c.mute, c.deaf));
                if let Some(c) = &mut self.call {
                    c.mute = !c.mute;
                    c.deaf &= c.mute;
                }
                self.changed_sound(was);
                send(self, Do::Mute);
            }
            Act::CallDeaf => {
                let was = self.call.as_ref().map(|c| (c.mute, c.deaf));
                if let Some(c) = &mut self.call {
                    c.deaf = !c.deaf;
                    c.mute |= c.deaf;
                }
                self.changed_sound(was);
                send(self, Do::Deafen);
            }
            Act::CallLeave => send(self, Do::Leave),
            Act::CallOpen => {
                if let Some(w) = self.tabs.programs.iter().find(|p| p.name == "Discord").and_then(|p| p.windows.first()) {
                    let _ = self.tx.send(Cmd::Switch(*w));
                } else {
                    self.after.push(After::Visit("discord://-/"));
                }
                self.go(Mode::Shut, 0.);
            }
            Act::CallShow => send(self, Do::Show),
            _ => {}
        }
    }
    pub(super) fn wide_button(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, s: &str, y: f32, a: Act, strong: bool) {
        let q = r(L, y, CW, 36.);
        let k = self.warm(&a);
        g.fill(q, 12., if strong { C::WHITE.a(0.92 + 0.08 * k) } else { C::WHITE.a(0.1 + 0.07 * k) });
        if !strong {
            g.ring(q, 12., C::WHITE.a(0.28), 1.);
        }
        g.text(s, q, 13., true, Al::Mid, if strong { INK } else { C::WHITE });
        hits.push((q, a));
    }

    fn call_page(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let Some(c) = self.call.clone() else {
            g.text("No call right now", r(L, top + 72., CW, 24.), 17., true, Al::Left, C::WHITE);
            g.para("It shows here by itself when a call in Discord begins.", r(L, top + 102., CW, 50.), 13., C::WHITE.a(0.72));
            return self.wide_button(g, hits, "All running apps", top + 160., Act::Calling(false), false);
        };
        // Whether who is there stays in sight when the panel is closed.
        let (q, a) = (r(RIGHT - 102., top + 17., 102., 23.), Act::Flag(9));
        g.ring(q, 11.5, C::WHITE.a(0.3 + 0.3 * self.warm(&a)), 1.);
        g.text("Always show", r(q.x + 11., q.y, 72., 23.), 11.5, false, Al::Left, C::WHITE);
        g.dot(q.x + 90., q.y + 11.5, 3.5, if self.style.on[9] { GREEN } else { C::WHITE.a(0.3) });
        hits.push((q, a));
        let mut y = top + 62.;
        if !c.server.is_empty() {
            g.text(&c.server, r(L, y, CW, 17.), 12., false, Al::Left, C::WHITE.a(0.65));
            y += 17.;
        }
        self.call_icon(g, r(L, y + 3., 20., 20.), &c);
        g.text(if c.channel.is_empty() { "Discord call" } else { &c.channel }, r(L + 30., y, CW - 106., 26.), 16., true, Al::Left, C::WHITE);
        g.text(&self.call_time(&c), r(RIGHT - 76., y, 76., 26.), 14., false, Al::Right, C::WHITE.a(0.9));
        y += 36.;
        // What is heard right now.
        const N: usize = crate::ear::BANDS;
        self.tabs.spin(false, true);
        let step = CW / N as f32;
        for i in 0..N {
            // The lows are in the middle and the highs on both sides.
            let far = (i as f32 - (N - 1) as f32 / 2.).abs() / ((N - 1) as f32 / 2.);
            let b = self.tabs.bars[((far * (N - 1) as f32) as usize).min(N - 1)];
            let h = 4. + b * 38.;
            let tone = C(0.5, 0.86, 0.95, 1.).mix(C(0.66, 0.6, 0.95, 1.), far);
            g.fill(r(L + (i as f32 + 0.5) * step - 1.9, y + 42. - h, 3.8, h), 1.9, tone);
        }
        y += 54.;
        let foot = self.low() - 112.;
        if c.people.is_empty() {
            self.rule(g, L, y, CW);
            if !c.channel.is_empty() {
                g.para("Discord lists the people only while the server is open in it.", r(L, y + 12., CW, 60.), 13., C::WHITE.a(0.75));
                self.wide_button(g, hits, "Show who is here", y + 58., Act::CallShow, true);
            }
        } else {
            g.text(&format!("{} in voice", c.people.len() + c.others), r(L, y, CW, 20.), 13., true, Al::Left, C::WHITE);
            // There the pictures are, and the names of those who are not seen.
            let (q, a) = (r(RIGHT - 110., y - 3., 110., 26.), Act::CallShow);
            g.text("Show in Discord", q, 12., false, Al::Right, C::WHITE.a(0.7 + 0.3 * self.warm(&a)));
            hits.push((q, a));
            self.rule(g, L, y + 24., CW);
            let view = r(L - 4., y + 25., CW + 8., foot - y - 27.);
            g.clip(view);
            let n = c.people.len();
            for i in 0..n + usize::from(c.others > 0) {
                let t = view.y + i as f32 * 36. - self.scroll;
                if t + 36. < view.y || t > view.y + view.h {
                    continue;
                }
                let Some(mut p) = c.people.get(i).cloned() else {
                    g.text(&format!("and {} more", c.others), r(L + 40., t + 7., CW - 42., 22.), 13.5, false, Al::Left, C::WHITE.a(0.7));
                    continue;
                };
                if p.you {
                    (p.mute, p.deaf) = (c.mute, c.deaf);
                }
                self.face(g, &p.name, L + 15., t + 18., 13.5);
                let name = if p.you && p.name != "You" { format!("{} (you)", p.name) } else { p.name.clone() };
                g.text(&name, r(L + 40., t + 7., CW - 88., 22.), 13.5, true, Al::Left, C::WHITE.a(if p.mute { 0.75 } else { 1. }));
                if p.mute {
                    g.icon(MIC, RIGHT - 10., t + 18., 16., if self.light { C(0.78, 0.16, 0.2, 1.) } else { C(1., 0.55, 0.53, 1.) }, false);
                }
                if p.deaf {
                    g.icon(PHONES_OFF, RIGHT - 32., t + 18., 16., if self.light { C(0.78, 0.16, 0.2, 1.) } else { C(1., 0.55, 0.53, 1.) }, false);
                }
            }
            g.unclip();
            let all = (n + usize::from(c.others > 0)) as f32 * 36.;
            self.reach = (all - view.h).max(0.);
            if self.reach > 0. {
                let h = (view.h * view.h / all).max(24.);
                g.fill(r(RIGHT + 4., view.y + (view.h - h) * (self.scroll / self.reach).min(1.), 3., h), 1.5, C::WHITE.a(0.4));
            }
        }
        self.rule(g, L, foot, CW);
        g.icon(PHONES, L + 9., foot + 20., 18., C::WHITE, false);
        g.text("Call volume", r(L + 30., foot + 10., 120., 20.), 13., true, Al::Left, C::WHITE);
        g.text(&format!("{:.0}%", c.vol * 100.), r(RIGHT - 44., foot + 10., 44., 20.), 12.5, false, Al::Right, C::WHITE.a(0.8));
        self.slide_at[2] = self.slider(g, hits, L + 2., foot + 43., CW - 4., c.vol, C::WHITE, Act::CallVol);
        self.call_buttons(g, hits, L - 2., self.low() - 52., CW + 4., 34., &c);
    }

    pub(super) fn apps(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if self.calling {
            return self.call_page(g, top, hits);
        }
        let open = self.tabs.programs.iter().filter(|p| !p.windows.is_empty()).count();
        if open > 0 {
            let q = r(RIGHT - 58., top + 17., 58., 23.);
            g.ring(q, 11.5, C::WHITE.a(0.3), 1.);
            g.text(&format!("{open} open"), q, 11.5, false, Al::Mid, C::WHITE);
        }
        let hint = if self.find.is_empty() { "Find an app".into() } else { self.find.clone() };
        self.entry_at(g, hits, top + 62., Some(SEARCH), &hint);
        let mut y = top + 108.;
        if let Some(c) = self.call.clone() {
            let a = Act::Calling(true);
            let q = r(L - 3., y, CW + 6., 48.);
            g.fill(q, 13., C(0.42, 0.42, 0.86, 1.).a(0.24 + 0.1 * self.warm(&a)));
            g.ring(q, 13., C(0.7, 0.7, 1., 1.).a(0.36), 1.);
            self.call_icon(g, r(L + 9., y + 12., 24., 24.), &c);
            g.fill(r(L + 43., y + 12., 1., 24.), 0., C::WHITE.a(0.3));
            let all = c.people.len() + c.others;
            let (name, sub) = (if c.channel.is_empty() { "Discord call" } else { &c.channel }, if all == 0 { self.call_time(&c) } else { format!("{all} in voice") });
            let faces = c.people.len().min(4) as f32;
            g.text(name, r(L + 54., y + 6., CW - 84. - faces * 20., 20.), 14., true, Al::Left, C::WHITE);
            g.dot(L + 57.5, y + 33., 3.2, GREEN);
            g.text(&sub, r(L + 66., y + 24., 100., 18.), 12., false, Al::Left, C::WHITE.a(0.72));
            for (i, p) in self.first_four(&c).into_iter().enumerate() {
                self.face_of(g, &c, p, RIGHT - 30. - (faces - 1. - i as f32) * 20., y + 24., 12.);
            }
            g.icon(RIGHTWARDS, RIGHT - 6., y + 24., 17., C::WHITE, false);
            hits.push((q, a));
            y += 60.;
        }
        if self.tabs.programs.is_empty() {
            return Self::hint(g, "Loading apps…", y);
        }
        let want = self.find.trim().to_lowercase();
        let (front, back): (Vec<_>, Vec<_>) = self.tabs.programs.clone().into_iter().enumerate().filter(|(_, p)| want.is_empty() || p.name.to_lowercase().contains(&want) || p.title.to_lowercase().contains(&want)).partition(|(_, p)| !p.windows.is_empty());
        let view = r(L - 4., y, CW + 8., self.low() - 12. - y);
        let from = hits.len();
        g.clip(view);
        let y0 = y;
        let mut y = y - self.scroll;
        for (head, list, high) in [("Windows", front, 46.), ("In the background", back, 30.)] {
            if list.is_empty() {
                continue;
            }
            g.text(head, r(L, y, CW, 18.), 12., false, Al::Left, C::WHITE.a(0.75));
            y += 22.;
            self.rule(g, L, y, CW);
            for (i, p) in list {
                if y + high > view.y && y < view.y + view.h {
                    self.app_row(g, hits, i, &p, y, high);
                }
                y += high;
                self.rule(g, L, y, CW);
            }
            y += 12.;
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (y + self.scroll - y0 - view.h).max(0.);
    }
    fn app_row(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, i: usize, p: &crate::system::Proc, y: f32, high: f32) {
        let mem = if p.mb >= 1000 { format!("{:.1} GB", p.mb as f32 / 1024.) } else { format!("{} MB", p.mb) };
        if p.windows.is_empty() {
            g.text(&p.name, r(L + 2., y, CW - 70., high), 12.5, false, Al::Left, C::WHITE.a(0.8));
            g.text(&mem, r(RIGHT - 66., y, 66., high), 12., false, Al::Right, C::WHITE.a(0.6));
            return;
        }
        let (a, more) = (Act::Switch(i), self.more == Some(i));
        let k = self.warm(&a);
        if k > 0. {
            g.fill(r(L - 4., y + 2., CW + 8., high - 4.), 10., C::WHITE.a(0.07 * k));
        }
        let q = r(L + 3., y + high / 2. - 13., 26., 26.);
        if !g.pic(&p.exe, q, 5.) {
            g.fill(q, 7., tabs::brand(&p.name).map_or(C::WHITE.a(0.2), tabs::seen));
            g.text(&initial(&p.name), q, 13., true, Al::Mid, INK);
        }
        g.fill(r(L + 41., y + 11., 1., high - 22.), 0., C::WHITE.a(0.3));
        let end = if more { RIGHT - 66. } else { RIGHT - 28. };
        g.text(&p.name, r(L + 52., y + 5., end - L - 52., 19.), 13.5, true, Al::Left, C::WHITE);
        // Most windows end with the name of their program; once is enough.
        let title = p.title.rsplit_once(" - ").filter(|(_, n)| n.contains(&p.name) || p.name.contains(n)).map_or(p.title.as_str(), |t| t.0);
        g.text(&if title.is_empty() || title == p.name { mem.clone() } else { format!("{title} · {mem}") }, r(L + 52., y + 23., end - L - 52., 17.), 12., false, Al::Left, C::WHITE.a(0.65));
        hits.push((r(L, y, end - L, high), a));
        if more {
            self.button(g, hits, X, RIGHT - 44., y + high / 2., Act::Quit(i), false, false);
        }
        self.button(g, hits, DOTS, RIGHT - 12., y + high / 2., Act::More(i), false, false);
    }
}
