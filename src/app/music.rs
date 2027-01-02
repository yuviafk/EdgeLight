//! The music: a record player, the song's line, and its words.
use super::tabs::*;
use super::*;
use crate::ear::BANDS;
use crate::net::Lyrics;

/// The record, and how much larger it is than the one the arm was measured for.
const DISC: f32 = 76.;
const K: f32 = DISC / 56.;
/// Its paper label.
const LABEL: f32 = 0.44;
/// Where the needle arm rests, beside the record.
pub const REST: f32 = 40.;
/// Degrees at which the needle is on the first groove, and on the last.
const FIRST: f32 = 27.2;
const LAST: f32 = 16.;
/// A record turns 33 and a third times a minute.
const SPEED: f32 = 200.;
/// How high the few lines of words under the controls are.
const SHORT: f32 = 72.;
const LONG: f32 = 324.;
/// The middle and the size of the record of the round look.
pub const PLATE: (f32, f32) = (L + CW / 2., CY - PH / 2. + 174.);
pub const PLATE_R: f32 = 100.;

/// Where on the round look a part of the song is, as an angle: once around from the top.
fn turned(k: f32) -> f32 {
    (k * 360. - 90.).to_radians()
}
/// The other way round, from a place beside the middle.
pub fn along(x: f32, y: f32) -> f32 {
    (y.atan2(x).to_degrees() + 90.).rem_euclid(360.) / 360.
}

/// The record without its label: grooves, and a rim that catches the light.
/// The second picture is the light on it, which stands still while it turns,
/// the third what turns with it.
fn press(px: usize) -> [Pix; 3] {
    let mid = px as f32 / 2.;
    let mut seed = 0x1234_5671;
    // Songs have quieter and louder places; between two songs it is smooth.
    let groove: Vec<f32> = (0..px).map(|_| noise(&mut seed)).collect();
    let wear: Vec<f32> = (0..720).map(|_| noise(&mut seed)).collect();
    let mut out = [(); 3].map(|()| Vec::with_capacity(px * px * 4));
    for i in 0..px * px {
        let (x, y) = ((i % px) as f32 + 0.5 - mid, (i / px) as f32 + 0.5 - mid);
        let d = x.hypot(y);
        let k = d / mid;
        let on = k > LABEL + 0.06 && k < 0.95;
        let gap = [0.6f32, 0.73, 0.86].iter().any(|g| (k - g).abs() * mid < 0.9);
        let n = groove[(d * 1.6) as usize % px];
        let rim = (1. - ((k - 0.975) / 0.016).powi(2)).max(0.);
        let v = if gap { 0.03 } else if on { 0.05 + 0.035 * n } else { 0.055 } + rim * 0.1 * (1. - (x + y) / mid * 0.5);
        let b = |v: f32| (v.clamp(0., 1.) * 255.) as u8;
        out[0].extend([b(v * 1.06), b(v), b(v * 0.99), 255]);
        // Light from the top left makes two bright fans, as it does on real grooves.
        let deg = y.atan2(x).to_degrees();
        let fan = |at: f32, wide: f32| { let o = (deg - at + 540.).rem_euclid(360.) - 180.; (-(o / wide).powi(2)).exp() };
        let light = 0.2 * fan(-128., 15.) + 0.13 * fan(-118., 5.) + 0.15 * fan(52., 15.) + 0.1 * fan(62., 5.) + 0.05 * fan(-40., 26.) + 0.04 * fan(140., 26.);
        let light = if on { light * (0.62 + 0.55 * n) } else if k >= 0.95 { light * 0.5 } else { 0. } + rim * 0.2 * fan(-128., 60.);
        out[1].extend([b(light); 4]);
        let w = wear[(deg.rem_euclid(360.) * 2.) as usize % 720] * 0.6 + groove[(d * 0.7) as usize % px] * 0.4;
        out[2].extend([if on && w > 0.66 { b((w - 0.66) * 0.2) } else { 0 }; 4]);
    }
    out.map(|v| Pix { w: px as u32, h: px as u32, px: v })
}

impl Tabs {
    /// Puts the needle back, so it comes down again when the music is shown.
    pub fn lift(&mut self) {
        self.arm = Sp { x: REST, v: 0., to: REST };
    }
    /// How far the record has turned by now. It gets up to speed and runs
    /// down like a heavy plate. The bars jump up and sink with it.
    pub fn spin(&mut self, playing: bool, calm: bool) -> f32 {
        let (deg, speed, was) = self.turn;
        let dt = was.elapsed().as_secs_f32().min(0.1);
        let to = if playing && !calm { SPEED } else { 0. };
        let speed = to + (speed - to) * (-dt * if playing { 3.2 } else { 2. }).exp();
        let speed = if (speed - to).abs() < 0.5 { to } else { speed };
        self.turn = ((deg + speed * dt) % 360., speed, Instant::now());
        for (o, n) in self.bars.iter_mut().zip(&self.heard) {
            *o += (n - *o) * (1. - (-dt * if n > o { 26. } else { 7. }).exp());
        }
        self.turn.0
    }
    /// Whether the record or the bars still move.
    pub fn alive(&self) -> bool {
        self.turn.1 != 0. || self.bars.iter().zip(&self.heard).any(|(a, b)| (a - b).abs() > 0.01)
    }
    fn lines(&self) -> usize {
        match &self.lyrics {
            Lyrics::Timed(l) => l.len(),
            Lyrics::Plain(l) => l.len(),
            _ => 0,
        }
    }
    /// Which line is sung at this time; the first before anyone sings.
    fn sung(&self, at: f32) -> usize {
        match &self.lyrics {
            Lyrics::Timed(l) => l.partition_point(|l| l.0 <= at + 0.1).saturating_sub(1),
            _ => 0,
        }
    }
}

impl App {
    pub(super) fn has_words(&self) -> bool {
        self.song.is_some() && self.tabs.lines() > 0
    }
    /// The words fill the panel.
    pub(super) fn reading(&self) -> bool {
        self.big && self.has_words()
    }
    /// Where the song is. While it is dragged, only the mouse moves it.
    pub(super) fn song_at(&self, s: &Song) -> f32 {
        if self.drag == Drag::Seek { s.at } else { at_now(s, self.song_seen) }
    }

    pub(super) fn disc(&self, g: &mut Gfx, cx: f32, cy: f32, rad: f32, deg: f32) {
        let px = (rad * 2. * g.scale).round() as usize;
        let names = ["plate", "shine", "wear"].map(|n| format!("{n} {px}"));
        if !g.has(&names[0]) {
            // Only the sizes of one look are kept.
            g.retain(|k| !["plate ", "shine ", "wear "].iter().any(|n| k.starts_with(n)));
            for (n, p) in names.iter().zip(press(px)) {
                g.keep(n, &p);
            }
        }
        g.label(&names[0], cx, cy, rad, 0.);
        g.label(&names[2], cx, cy, rad - 1., deg);
        g.label(&names[1], cx, cy, rad, 0.);
        let q = rad * LABEL;
        // The old cover goes while the new one comes.
        let k = ease(self.art_at, 0.4);
        if !g.has("art s") || k < 1. {
            let c = self.amb.0.mix(C(0.5, 0.5, 0.5, 1.), 0.35);
            g.dot(cx, cy, q, C(c.0 * 0.62, c.1 * 0.62, c.2 * 0.62, 1.));
            let (s, c) = deg.to_radians().sin_cos();
            g.line(&[(cx + c * q * 0.45, cy + s * q * 0.45), (cx + c * q * 0.75, cy + s * q * 0.75)], C(1., 1., 1., 0.4), 2.);
            g.disc("art old", cx, cy, q, deg, 1. - k);
        }
        g.disc("art s", cx, cy, q, deg, k);
        let ring = |g: &Gfx, q: f32, c: C, t: f32| g.ring(r(cx - q, cy - q, q * 2., q * 2.), q, c, t);
        ring(g, q, C(0., 0., 0., 0.55), 1.2);
        ring(g, q - 1.2, C(1., 1., 1., 0.12), 0.8);
        // The pin in the hole.
        let metal = self.style.metal();
        g.dot(cx, cy, rad * 0.05, C(0.02, 0.02, 0.025, 1.));
        g.dot(cx, cy, rad * 0.032, metal[1]);
        g.dot(cx - rad * 0.009, cy - rad * 0.009, rad * 0.014, metal[2]);
    }

    /// A record with the cover on its label. The needle comes down when the
    /// music starts and moves inwards with the song.
    pub(super) fn deck(&mut self, g: &mut Gfx, cx: f32, cy: f32, playing: bool, k: Option<f32>) {
        self.tabs.arm.to = k.map_or(REST, |k| FIRST + (LAST - FIRST) * k);
        let deg = self.tabs.spin(playing, self.calm());
        for (o, a) in [(9f32, 0.07), (5., 0.1), (2., 0.16)] {
            g.dot(cx + o * 0.3, cy + o * 0.9, DISC + o * 0.75, C(0., 0., 0., a));
        }
        self.disc(g, cx, cy, DISC, deg);

        // The arm: 161.8 degrees points from its foot to the middle of the record.
        let (px, py) = (cx + 122. * K, cy - 40. * K);
        let a = (161.8 - self.tabs.arm.x).to_radians();
        let at = |d: f32, side: f32| (px + (a.cos() * d - a.sin() * side) * K, py + (a.sin() * d + a.cos() * side) * K);
        // It is lifted for a longer way; its shadow is further away then.
        let up = ((self.tabs.arm.to - self.tabs.arm.x).abs() / 5.).min(1.);
        let low = move |p: (f32, f32)| (p.0 + 1.2 + up * 3.5, p.1 + 2.2 + up * 6.);
        let [dark, body, shine] = self.style.metal();

        // The foot: a turned plate, a ring, and the joint.
        for (o, a) in [(3.5, 0.1), (1.5, 0.18)] {
            g.dot(px + o * 0.4, py + o, 17. + o * 0.5, C(0., 0., 0., a));
        }
        let plate = |g: &Gfx, q: f32, from: C, to: C| g.shape_run(&round_box(r(px - q, py - q, q * 2., q * 2.), q), (px - q * 0.7, py - q * 0.7), (px + q * 0.7, py + q * 0.7), &[(0., from), (1., to)], 1.);
        plate(g, 17., C(0.34, 0.345, 0.36, 1.), C(0.09, 0.092, 0.1, 1.));
        plate(g, 15.8, C(0.17, 0.173, 0.185, 1.), C(0.2, 0.203, 0.215, 1.));
        plate(g, 11., shine.mix(body, 0.5), dark);
        plate(g, 9.6, body.mix(dark, 0.55), body.mix(dark, 0.25));

        // A round bar from one point of the arm to another: dark at its sides,
        // with a thin light where it faces up.
        let bar = |g: &Gfx, d: (f32, f32), half: (f32, f32), side: (f32, f32), c: [C; 3]| {
            let (p, q) = (at(d.0, side.0), at(d.1, side.1));
            let v = [at(d.0, side.0 - half.0), at(d.1, side.1 - half.1), at(d.1, side.1 + half.1), at(d.0, side.0 + half.0)];
            let m = ((p.0 + q.0) / 2., (p.1 + q.1) / 2.);
            let (l, h) = ((q.0 - p.0).hypot(q.1 - p.1).max(0.01), half.0.max(half.1) * K);
            let (nx, ny) = ((q.1 - p.1) / l * h, (p.0 - q.0) / l * h);
            let (nx, ny) = if nx + ny > 0. { (-nx, -ny) } else { (nx, ny) };
            g.shape_run(&v, (m.0 + nx, m.1 + ny), (m.0 - nx, m.1 - ny), &[(0., c[1]), (0.24, c[2]), (0.5, c[1]), (1., c[0])], 1.);
        };
        let tube = [at(-6., 0.), at(74., 0.), at(82., 0.6), at(98., 4.)];
        let under = |v: &[(f32, f32)]| v.iter().map(|p| low(*p)).collect::<Vec<_>>();
        g.line(&under(&tube), C(0., 0., 0., 0.3), 4.);
        g.line(&under(&[at(98., 3.8), at(111., 7.2)]), C(0., 0., 0., 0.3), 9.);
        g.line(&under(&[at(-21., 0.), at(-13., 0.)]), C(0., 0., 0., 0.25), 12.);
        // The weight at the back, in two parts.
        bar(g, (-14., -5.), (1.3, 1.3), (0., 0.), [dark, body, shine]);
        bar(g, (-23., -12.), (5., 5.), (0., 0.), [dark.mix(C(0., 0., 0., 1.), 0.25), body, shine]);
        bar(g, (-19.4, -18.4), (5., 5.), (0., 0.), [C(0.05, 0.05, 0.055, 1.), dark, body]);
        // The tube, bent towards the head.
        g.line(&tube, dark, 4.);
        g.line(&tube, body, 2.9);
        let (ox, oy) = (-0.55, -0.7);
        g.line(&tube.map(|p| (p.0 + ox, p.1 + oy)), shine, 0.9);
        // The collar, the head, and the needle.
        bar(g, (93., 97.5), (2.2, 2.2), (2.9, 3.9), [dark, body, shine]);
        let black = [C(0.03, 0.03, 0.035, 1.), C(0.13, 0.132, 0.14, 1.), C(0.42, 0.425, 0.44, 1.)];
        bar(g, (97., 112.), (3., 3.7), (3.7, 7.5), black);
        g.line(&[at(100., 4.5), at(108.5, 6.7)], body, 1.2);
        g.line(&[at(111.5, 7.4), at(114., 8.)], shine, 1.);
        // The joint over the tube.
        plate(g, 6.4, shine, dark);
        plate(g, 4.6, body, body.mix(dark, 0.5));
        g.dot(px, py, 1.5, C(0.05, 0.05, 0.055, 1.));
    }

    pub(super) fn music(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if self.reading() {
            return self.pages(g, top, hits, L, CW);
        }
        let song = self.song.clone();
        let (at, k) = song.as_ref().map_or((0., 0.), |s| {
            let at = self.song_at(s);
            (at, if s.len > 0. { (at / s.len).clamp(0., 1.) } else { 0. })
        });
        let (playing, tone) = (song.as_ref().is_some_and(|s| s.playing), self.mood());
        // Without words everything stands a little lower, in the middle.
        let d = if matches!(self.tabs.lyrics, Lyrics::Timed(_)) && song.is_some() { 0. } else { 24. };
        let (cx, cy) = (L + DISC + 1., top + 142. + d);
        if song.is_some() {
            g.glow(cx + 8., cy, 132., tone.a(if self.light { 0.34 } else { 0.24 }));
        }
        if self.style.on[2] {
            self.deck(g, cx, cy, playing, song.as_ref().map(|_| k));
        } else {
            self.tabs.spin(playing, true);
            self.cover(g, r(L, cy - DISC, DISC * 2., DISC * 2.), 16.);
        }
        if self.has_words() {
            self.link_text(g, hits, "Lyrics", 46., top, Act::Words(true));
        }
        self.source(g, hits, RIGHT - 92., top + 196. + d);
        let mut y = top + 230. + d;
        let Some(s) = song else {
            g.text("Nothing is playing", r(L, y, CW, 24.), 18., true, Al::Left, C::WHITE);
            g.text("Play something in any app.", r(L, y + 25., CW, 18.), 13., false, Al::Left, C::WHITE.a(0.65));
            return self.volume(g, hits, L, y + 74., CW);
        };
        g.text(&s.title, r(L, y, CW, 24.), 18., true, Al::Left, C::WHITE);
        g.text(&s.artist, r(L, y + 24., CW, 18.), 13., false, Al::Left, C::WHITE.a(0.65));
        let bars = self.style.on[1];
        y += if bars { 76. } else { 60. };
        self.line(g, hits, L, y, CW, k, s.len, bars);
        g.text(&clock(at), r(L, y + 7., 50., 16.), 11.5, false, Al::Left, C::WHITE.a(0.6));
        g.text(&clock(s.len), r(L + CW - 50., y + 7., 50., 16.), 11.5, false, Al::Right, C::WHITE.a(0.6));
        let (mx, my) = (L + CW / 2., y + 38.);
        self.go_button(g, hits, mx, my, 21., s.playing);
        self.step_button(g, hits, PREV, mx - 52., my, Act::Prev);
        self.step_button(g, hits, NEXT, mx + 52., my, Act::Next);
        self.volume(g, hits, L, y + 74., CW);
        if let Lyrics::Timed(_) = self.tabs.lyrics {
            self.words(g, hits, r(L, y + 92., CW, SHORT), at, false);
        }
    }

    /// Where the music comes from, when there is more than one thing playing.
    /// A press goes on to the next.
    pub(super) fn source(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32) {
        let (all, i) = &self.sources;
        let Some((id, name)) = all.get(*i).filter(|_| all.len() > 1) else { return };
        let (q, a) = (r(x, y, 92., 24.), Act::Source);
        g.fill(q, 12., C::WHITE.a(0.1 + 0.1 * self.warm(&a)));
        g.ring(q, 12., C::WHITE.a(0.3), 1.);
        if !g.pic(id, r(x + 6., y + 5., 14., 14.), 3.) {
            g.dot(x + 13., y + 12., 4., tabs::brand(name).unwrap_or(C::WHITE));
        }
        g.text(name, r(x + 24., y, 48., 24.), 11.5, false, Al::Left, C::WHITE);
        g.icon(DOWN, x + 81., y + 12., 12., C::WHITE.a(0.8), false);
        hits.push((q, a));
    }
    /// The cover as it is, for those who like it plain.
    pub(super) fn cover(&self, g: &mut Gfx, q: R, rad: f32) {
        for (o, a) in [(8f32, 0.06), (4., 0.1), (1.5, 0.15)] {
            g.fill(r(q.x - o * 0.6, q.y - o * 0.3, q.w + o * 1.2, q.h + o * 1.5), rad + o, C(0., 0., 0., a));
        }
        if !g.pic("art", q, rad) {
            g.fill(q, rad, C::WHITE.a(0.09));
            g.icon(MUSIC, q.x + q.w / 2., q.y + q.h / 2., q.w * 0.28, C::WHITE.a(0.5), false);
        }
    }
    /// The one button that stands out.
    pub(super) fn go_button(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, rad: f32, playing: bool) {
        let a = Act::Toggle;
        let q = rad * (1. + 0.04 * self.warm(&a) - 0.07 * self.pressed(&a));
        g.dot(x, y, q, C::WHITE);
        g.icon(if playing { PAUSE } else { PLAY }, x + if playing { 0. } else { rad * 0.05 }, y, rad * 0.95, INK, true);
        hits.push((r(x - rad - 2., y - rad - 2., rad * 2. + 4., rad * 2. + 4.), a));
    }
    pub(super) fn step_button(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, d: &'static str, x: f32, y: f32, a: Act) {
        let k = self.warm(&a);
        g.glow(x, y, 20., C::WHITE.a(0.16 * k));
        g.icon(d, x, y, 19. - 1.5 * self.pressed(&a), C::WHITE.a(0.78 + 0.22 * k), true);
        hits.push((r(x - 19., y - 19., 38., 38.), a));
    }
    fn volume(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32) {
        let k = self.warm(&Act::Vol).max(if self.drag == Drag::Vol { 1. } else { 0. });
        g.icon(VOL, x + 8., y, 16., C::WHITE.a(0.5 + 0.4 * k), false);
        if k > 0. {
            g.text(&format!("{:.0}", self.vol * 100.), r(x + w - 24., y - 9., 24., 18.), 11.5, false, Al::Right, C::WHITE.a(0.7 * k));
        }
        self.tabs.vol_at = self.slider(g, hits, x + 28., y, w - 60., self.vol, C::WHITE.a(0.55 + 0.35 * k), Act::Vol);
    }

    /// How far the song is, as a thin line. The bars over it are the sound of
    /// this moment: lows on the left, highs on the right.
    #[allow(clippy::too_many_arguments)]
    fn line(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32, k: f32, len: f32, bars: bool) {
        let held = self.drag == Drag::Seek;
        let near = if held { 1. } else { self.warm(&Act::Seek) };
        let (kx, c) = (x + w * k, self.mood());
        if bars {
            let low = y - 7.;
            let tone = |i: usize| self.mood_by((i * 3 / BANDS) as f32 * 20.);
            if self.look == Look::Flow {
                self.ribbon(g, x, w, low, kx, &tone);
            } else {
                let step = w / BANDS as f32;
                for (i, b) in self.tabs.bars.iter().enumerate() {
                    let h = 3. + b * 25.;
                    let q = r(x + (i as f32 + 0.5) * step - 1.75, low - h, 3.5, h);
                    let on = ((kx - q.x) / q.w).clamp(0., 1.);
                    g.fill(q, 1.75, tone(i).a(0.3 + 0.62 * on));
                }
            }
        }
        let t = 3. + near;
        g.fill(r(x, y - t / 2., w, t), t / 2., C::WHITE.a(0.17));
        g.fill(r(x, y - t / 2., (w * k).max(t), t), t / 2., c);
        g.dot(kx.max(x + 2.), y, 2.5 + 3.5 * near, C::WHITE);
        if held {
            let q = r((kx - 22.).clamp(x, x + w - 44.), y - 34., 44., 20.);
            g.fill(q, 7., self.card());
            g.ring(q, 7., C::WHITE.a(0.2), 1.);
            g.text(&clock(len * k), q, 11.5, true, Al::Mid, C::WHITE);
        }
        hits.push((r(x - 4., y - 16., w + 8., 30.), Act::Seek));
    }
    /// The same sound as one soft shape instead of bars.
    fn ribbon(&self, g: &Gfx, x0: f32, w: f32, low: f32, kx: f32, tone: &dyn Fn(usize) -> C) {
        const N: usize = (BANDS - 1) * 4;
        let high = |i: usize| {
            let (a, k) = (i / 4, (i % 4) as f32 / 4.);
            let (b, k) = (&self.tabs.bars, k * k * (3. - 2. * k));
            2. + (b[a] * (1. - k) + b[(a + 1).min(BANDS - 1)] * k) * 26.
        };
        let mut v: Vec<_> = (0..=N).map(|i| (x0 + w * i as f32 / N as f32, low - high(i))).collect();
        v.extend([(x0 + w, low), (x0, low)]);
        let run = [(0., tone(0)), (0.5, tone(BANDS / 2)), (1., tone(BANDS - 1))];
        for (from, to, a) in [(x0, kx, 0.92), (kx, x0 + w, 0.3)] {
            g.clip(r(from, low - 32., (to - from).max(0.), 32.));
            g.shape_run(&v, (x0, low), (x0 + w, low), &run, a);
            g.unclip();
        }
    }

    /// The round look: a whole record, and the song runs around its edge.
    pub(super) fn round_music(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if self.reading() {
            return self.pages(g, top, hits, L, CW);
        }
        let (cx, cy) = PLATE;
        let song = self.song.clone();
        let (playing, calm) = (song.as_ref().is_some_and(|s| s.playing), self.calm());
        let deg = self.tabs.spin(playing, calm);
        let light = |a: f32| C(1., 1., 1., a);
        if song.is_some() {
            g.glow(cx, cy, 138., self.mood().a(0.2));
        }
        for (o, a) in [(7f32, 0.08), (3., 0.14)] {
            g.dot(cx + o * 0.3, cy + o, PLATE_R + o * 0.5, C(0., 0., 0., a));
        }
        self.disc(g, cx, cy, PLATE_R, deg);
        if self.has_words() {
            self.link_text(g, hits, "Lyrics", 46., top, Act::Words(true));
        }
        self.source(g, hits, L - 6., top + 55.);
        let Some(s) = song else {
            g.text("Nothing is playing", r(L, top + 294., CW, 22.), 16., true, Al::Left, C::WHITE);
            g.text("Play something in any app.", r(L, top + 317., CW, 18.), 13., false, Al::Left, C::WHITE.a(0.65));
            return self.volume(g, hits, L, top + 362., CW);
        };
        let at = self.song_at(&s);
        let k = if s.len > 0. { (at / s.len).clamp(0., 1.) } else { 0. };
        // On the black record the colours are those for a dark panel.
        const N: usize = BANDS * 2;
        for i in 0..N {
            // Lows are on top; both sides go down to the highs.
            let b = if i < BANDS { i } else { N - 1 - i };
            let part = (i as f32 + 0.5) / N as f32;
            let (sn, cs) = turned(part).sin_cos();
            let high = if self.style.on[1] { self.tabs.bars[b] * 19. } else { 0. };
            let (from, to) = (PLATE_R - 7., PLATE_R - 10. - high);
            g.line(&[(cx + cs * from, cy + sn * from), (cx + cs * to, cy + sn * to)], self.on_black((b * 3 / BANDS) as f32 * 20.).a(if part <= k { 1. } else { 0.28 }), 3.);
        }
        let (sn, cs) = turned(k).sin_cos();
        g.dot(cx + cs * PLATE_R, cy + sn * PLATE_R, 5., C(0., 0., 0., 0.5));
        g.dot(cx + cs * PLATE_R, cy + sn * PLATE_R, 4., light(1.));
        let a = Act::Toggle;
        g.dot(cx, cy, 19. + 0.8 * self.warm(&a) - 1.4 * self.pressed(&a), light(0.96));
        g.icon(if s.playing { PAUSE } else { PLAY }, cx, cy, 18., VINYL, true);
        hits.push((r(cx - 22., cy - 22., 44., 44.), a));

        g.text(&s.title, r(L, top + 290., 150., 22.), 16., true, Al::Left, C::WHITE);
        g.text(&s.artist, r(L, top + 311., 150., 17.), 12.5, false, Al::Left, C::WHITE.a(0.65));
        self.step_button(g, hits, PREV, RIGHT - 48., top + 309., Act::Prev);
        self.step_button(g, hits, NEXT, RIGHT - 12., top + 309., Act::Next);
        let vy = top + 346.;
        let t = if s.len >= 3600. { 50. } else { 36. };
        g.text(&clock(at), r(L, vy - 9., t, 18.), 11.5, false, Al::Left, C::WHITE.a(0.6));
        g.text(&clock(s.len), r(RIGHT - t, vy - 9., t, 18.), 11.5, false, Al::Right, C::WHITE.a(0.6));
        g.icon(VOL, L + t + 14., vy, 16., C::WHITE.a(0.6), false);
        self.tabs.vol_at = self.slider(g, hits, L + t + 32., vy, CW - 2. * t - 42., self.vol, C::WHITE.a(0.8), Act::Vol);
        if let Lyrics::Timed(_) = self.tabs.lyrics {
            self.words(g, hits, r(L, top + 366., CW, 96.), at, false);
        }
    }

    /// The words fill the panel, under a small record.
    fn pages(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>, x: f32, w: f32) {
        let Some(s) = self.song.clone() else { return };
        let at = self.song_at(&s);
        let k = if s.len > 0. { (at / s.len).clamp(0., 1.) } else { 0. };
        let (deg, tone, y) = (self.tabs.spin(s.playing, self.calm()), self.mood(), top + 82.);
        self.link_text(g, hits, "Player", 46., top, Act::Words(false));
        g.glow(x + 26., y, 62., tone.a(0.28));
        if self.style.on[2] {
            g.dot(x + 23.5, y + 2., 23.5, C(0., 0., 0., 0.25));
            self.disc(g, x + 23., y, 23., deg);
        } else {
            self.cover(g, r(x, y - 22., 44., 44.), 9.);
        }
        g.text(&s.title, r(x + 56., y - 20., w - 56. - 44., 20.), 15., true, Al::Left, C::WHITE);
        g.text(&s.artist, r(x + 56., y, w - 56. - 44., 18.), 12.5, false, Al::Left, C::WHITE.a(0.65));
        self.go_button(g, hits, x + w - 17., y, 16., s.playing);
        self.line(g, hits, x, top + 122., w, k, s.len, false);
        self.words(g, hits, r(x, top + 142., w, LONG), at, true);
    }

    /// Words that move along with the song. The line being sung stays at the
    /// same height; the others go past it.
    pub(super) fn words(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, view: R, at: f32, big: bool) {
        let (size, side, gap) = if big { (19., 15., 9.) } else { (16., 14., 3.) };
        let timed = matches!(self.tabs.lyrics, Lyrics::Timed(_));
        let n = self.tabs.lines();
        let key = (n, view.w as i32, big);
        if self.tabs.slots.0 != key {
            // Every line has the room it needs when it is the large one.
            let mut y = 0.;
            let mut v = vec![0.; n + 1];
            for i in 0..n {
                y += if timed { g.measure(self.tabs.line(i), size, true, view.w) } else { g.measure(self.tabs.line(i), side, false, view.w) } + gap;
                v[i + 1] = y;
            }
            self.tabs.slots = (key, v);
            self.tabs.at.v = f32::NAN;
        }
        let tops = &self.tabs.slots.1;
        let (all, now) = (tops[n], self.tabs.sung(at));
        let rest = if big && timed { view.h * 0.3 } else { 0. };
        self.reach = (all - view.h + if big { 40. } else { 0. }).max(0.);
        let free = !timed || big && self.tabs.held.is_some_and(|t| t.elapsed().as_secs_f32() < 6.);
        let to = if free { self.scroll } else { tops[now] - rest };
        if !free {
            self.tabs.held = None;
        }
        let jump = self.tabs.at.v.is_nan() || self.calm();
        self.tabs.at.to = to;
        if jump {
            self.tabs.at.rest();
        }
        let from = self.tabs.at.x;
        let soft = (if big { 34f32 } else { 0. }, if big { 46. } else { 9. });
        g.clip(view);
        let mut rows = vec![];
        for i in 0..n {
            let (y, h) = (view.y + self.tabs.slots.1[i] - from, self.tabs.slots.1[i + 1] - self.tabs.slots.1[i]);
            if y + h <= view.y || y >= view.y + view.h || !big && i < now && !free {
                continue;
            }
            let act = Act::Line(i);
            let on = timed && i == now;
            let a = if on || !timed { 1. } else { 0.42 + 0.35 * self.warm(&act) };
            let s = self.tabs.line(i).to_string();
            let al = if self.notched() && big { Al::Mid } else { Al::Left };
            g.verse(&s, r(view.x, y, view.w, h + 8.), (if on { size } else { side }, on, al), C::WHITE.a(if timed { a } else { 0.85 }), view, soft);
            if timed {
                let y0 = y.max(view.y);
                rows.push((r(view.x, y0, view.w, (y + h).min(view.y + view.h) - y0), act));
            }
        }
        g.unclip();
        hits.append(&mut rows);
        // The notch says it at its top.
        if free && timed && !self.notched() {
            let a = Act::Follow;
            let q = r(view.x + view.w / 2. - 62., view.y + view.h - 30., 124., 26.);
            g.fill(q, 13., self.card());
            g.ring(q, 13., C::WHITE.a(0.16 + 0.2 * self.warm(&a)), 1.);
            g.text("Back to the song", q, 12., true, Al::Mid, C::WHITE);
            hits.push((q, a));
        }
    }
    /// The wheel over the words: they stop following for a while.
    pub(super) fn leaf(&mut self, by: f32) {
        if self.tabs.held.is_none() {
            self.scroll = self.tabs.at.to;
        }
        self.tabs.held = Some(Instant::now());
        self.scroll = (self.scroll - by * 48.).clamp(-40., self.reach + 40.);
    }
}
impl Tabs {
    fn line(&self, i: usize) -> &str {
        let s = match &self.lyrics {
            Lyrics::Timed(l) => &l[i].1,
            Lyrics::Plain(l) => &l[i],
            _ => "",
        };
        if s.trim().is_empty() && matches!(self.lyrics, Lyrics::Timed(_)) { "♪" } else { s }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_song_can_be_moved_on_the_round_look() {
        for k in [0.01, 0.25, 0.5, 0.99] {
            let (s, c) = turned(k).sin_cos();
            assert!((along(c * 160., s * 160.) - k).abs() < 0.001);
        }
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
        // The last groove is outside the label.
        assert!(last > 56. * LABEL + 1.);
    }
    #[test]
    fn the_record_keeps_its_place_when_it_stops() {
        let mut t = Tabs::new();
        t.turn = (77., SPEED, Instant::now());
        for _ in 0..400 {
            t.turn.2 -= std::time::Duration::from_millis(16);
            t.spin(false, false);
        }
        let deg = t.spin(false, false);
        assert!(t.turn.1 == 0. && !t.alive() && deg != 0.);
        t.turn.2 -= std::time::Duration::from_millis(90);
        assert_eq!(t.spin(false, false), deg);
        // The same way in the same time, however often it is drawn.
        let run = |ms: u64| {
            let mut t = Tabs::new();
            for _ in 0..960 / ms {
                t.turn.2 -= std::time::Duration::from_millis(ms);
                t.spin(true, false);
            }
            t.turn.0
        };
        assert!((run(16) - run(32)).abs() < 9., "{} {}", run(16), run(32));
    }
}
