//! The pop-up at the edge, the running programs, and a call in Discord.
use super::*;
use crate::discord::{Call, Do, PAL};

pub const GREEN: C = C(0.24, 0.86, 0.45, 1.);
pub const RED: C = C(0.9, 0.34, 0.37, 1.);
/// How high the two cards of the pop-up are.
const CALL: f32 = 74.;
const SONG: f32 = 66.;

impl App {
    /// Half the height of the pop-up.
    pub(super) fn peek_half(&self) -> f32 {
        if self.peek.is_some() {
            return 28.;
        }
        let h = if self.call.is_some() { CALL } else { 0. } + if self.song.is_some() { SONG } else { 0. };
        if h == 0. { 28. } else { h / 2. }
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
        self.discord_icon(g, r(x, cy - 10., 20., 20.));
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
        for (i, p) in c.people.iter().take(4).enumerate() {
            self.face(g, &p.name, from + 6. + i as f32 * 19., cy, 11.5);
        }
        g.text(&when, r(time, cy - 11., wide, 22.), 12.5, false, Al::Right, C::WHITE.a(0.8));
        self.call_buttons(g, hits, x, y + 41., end - x, 25., c);
        hits.push((r(x - 10., y, end - x - 40., 38.), Act::Calling(true)));
    }
    fn call_time(&self, c: &Call) -> String {
        clock(((now_ms() - c.since) / 1000).max(0) as f32)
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
    pub(super) fn face(&self, g: &mut Gfx, name: &str, cx: f32, cy: f32, rad: f32) {
        g.dot(cx, cy, rad + 1.2, self.paper);
        if g.disc(&format!("{PAL}{name}"), cx, cy, rad, 0., 1.) {
            return;
        }
        let sum = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
        g.dot(cx, cy, rad, hsv((sum % 360) as f32, 0.42, 0.85));
        g.text(&initial(name), r(cx - rad, cy - rad, rad * 2., rad * 2.), rad, true, Al::Mid, C(0.05, 0.07, 0.11, 1.));
    }
    /// Mute, deafen and leave. What cannot be done is not offered.
    fn call_buttons(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32, h: f32, c: &Call) {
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
                if let Some(c) = &mut self.call {
                    c.mute = !c.mute;
                    c.deaf &= c.mute;
                }
                send(self, Do::Mute);
            }
            Act::CallDeaf => {
                if let Some(c) = &mut self.call {
                    c.deaf = !c.deaf;
                    c.mute |= c.deaf;
                }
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
        let q = r(RIGHT - 84., top + 17., 84., 23.);
        g.ring(q, 11.5, C::WHITE.a(0.3), 1.);
        g.dot(q.x + 13., q.y + 11.5, 3.5, if c.mute { RED } else { GREEN });
        g.text(if c.mute { "Muted" } else { "In a call" }, r(q.x + 21., q.y, 62., 23.), 11.5, false, Al::Left, C::WHITE);
        let mut y = top + 62.;
        if !c.server.is_empty() {
            g.text(&c.server, r(L, y, CW, 17.), 12., false, Al::Left, C::WHITE.a(0.65));
            y += 17.;
        }
        g.icon(VOL, L + 9., y + 13., 19., C::WHITE, false);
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
            self.discord_icon(g, r(L + 9., y + 12., 24., 24.));
            g.fill(r(L + 43., y + 12., 1., 24.), 0., C::WHITE.a(0.3));
            let all = c.people.len() + c.others;
            let (name, sub) = (if c.channel.is_empty() { "Discord call" } else { &c.channel }, if all == 0 { self.call_time(&c) } else { format!("{all} in voice") });
            let faces = c.people.len().min(4) as f32;
            g.text(name, r(L + 54., y + 6., CW - 84. - faces * 20., 20.), 14., true, Al::Left, C::WHITE);
            g.dot(L + 57.5, y + 33., 3.2, GREEN);
            g.text(&sub, r(L + 66., y + 24., 100., 18.), 12., false, Al::Left, C::WHITE.a(0.72));
            for (i, p) in c.people.iter().take(4).enumerate() {
                self.face(g, &p.name, RIGHT - 30. - (faces - 1. - i as f32) * 20., y + 24., 12.);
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
