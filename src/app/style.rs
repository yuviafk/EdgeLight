//! What the panel is made of, and the page where that is chosen.
use super::*;

/// The materials. Each changes every surface at once.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Theme {
    Obsidian,
    Crystal,
    Champagne,
    Aurora,
    Liquid,
}
pub const THEMES: [(Theme, &str); 5] = [(Theme::Obsidian, "Obsidian"), (Theme::Crystal, "Crystal"), (Theme::Champagne, "Champagne"), (Theme::Aurora, "Aurora"), (Theme::Liquid, "Liquid glass")];
/// The dark side, the body and the light of polished metal.
pub type Metal = [C; 3];
/// Accents to choose from, as a hue and how strong; the first follows what is behind.
const ACCENTS: [Option<(f32, f32)>; 6] = [None, Some((231., 0.38)), Some((207., 0.52)), Some((25., 0.36)), Some((158., 0.28)), Some((303., 0.25))];
/// What is written in the file for each switch, and what the page says.
pub(super) const FLAGS: [(&str, &str); 11] = [("Album colours", "Match album colors"), ("Sound bars", "Sound bars"), ("Turntable", "Turntable"), ("Motion", "Reduce motion"), ("Hide over all apps", "Hide while an app is in front"), ("Notch turntable", "Turntable"), ("Call over games", "Show over games"), ("Lyrics over games", "Show over games"), ("Missed", "Show what you missed"), ("Call always", "Always show"), ("Lyrics always", "Always show")];

#[derive(Clone, PartialEq, Debug)]
pub struct Style {
    pub theme: Theme,
    /// 0 lets most through, 1 nothing.
    pub cover: f32,
    pub blur: f32,
    pub accent: usize,
    /// Colours from the cover, sound bars, the turntable and motion. For the
    /// notch: hide over every app, not only large ones, and its turntable. Over
    /// games: the call and the words. Then the card with what was missed, and the
    /// call and the words over every program.
    pub on: [bool; 11],
}
impl Style {
    fn file() -> std::path::PathBuf {
        crate::data_dir().join("style.txt")
    }
    pub fn load() -> Self {
        Self::read(&std::fs::read_to_string(Self::file()).unwrap_or_default())
    }
    /// What is missing or makes no sense stays as it was made.
    fn read(s: &str) -> Self {
        let mut o = Self { theme: Theme::Obsidian, cover: 0.5, blur: 0.5, accent: 0, on: [true, true, true, true, true, false, true, true, true, true, true] };
        for (k, v) in s.lines().filter_map(|l| l.split_once('=')) {
            let part = v.parse::<f32>().ok().filter(|v| (0. ..=1.).contains(v));
            match k {
                "theme" => o.theme = THEMES.into_iter().find(|t| t.1 == v).map_or(o.theme, |t| t.0),
                "cover" => o.cover = part.unwrap_or(o.cover),
                "blur" => o.blur = part.unwrap_or(o.blur),
                "accent" => o.accent = v.parse().ok().filter(|i| *i < ACCENTS.len()).unwrap_or(0),
                _ => {
                    if let Some(i) = FLAGS.iter().position(|f| f.0 == k) {
                        o.on[i] = v != "0";
                    }
                }
            }
        }
        o
    }
    fn write(&self) -> String {
        let name = THEMES.iter().find(|t| t.0 == self.theme).map_or("", |t| t.1);
        let flags: String = FLAGS.iter().zip(self.on).map(|(n, on)| format!("{}={}\n", n.0, u8::from(on))).collect();
        format!("theme={name}\ncover={:.2}\nblur={:.2}\naccent={}\n{flags}", self.cover, self.blur, self.accent)
    }
    pub fn save(&self) {
        tabs::save(&Self::file(), &self.write());
    }
    pub fn metal(&self) -> Metal {
        if self.theme == Theme::Champagne {
            [C(0.36, 0.27, 0.17, 1.), C(0.76, 0.62, 0.43, 1.), C(1., 0.94, 0.82, 1.)]
        } else {
            [C(0.27, 0.28, 0.3, 1.), C(0.66, 0.67, 0.69, 1.), C(0.97, 0.98, 1., 1.)]
        }
    }
    /// How bright the light on the edge is.
    pub fn edge(&self) -> C {
        match self.theme {
            Theme::Obsidian => C(0.82, 0.9, 1., 0.6),
            Theme::Crystal => C(1., 1., 1., 0.78),
            Theme::Champagne => C(1., 0.9, 0.74, 0.66),
            Theme::Aurora => C(0.74, 0.86, 1., 0.62),
            Theme::Liquid => C(1., 1., 1., 0.95),
        }
    }
    pub fn base(&self, light: bool) -> C {
        match (self.theme, light) {
            (Theme::Champagne, true) => C(0.975, 0.95, 0.912, 1.),
            (_, true) => C(0.945, 0.955, 0.97, 1.),
            (Theme::Obsidian, _) => C(0.035, 0.062, 0.105, 1.),
            (Theme::Crystal, _) => C(0.11, 0.155, 0.21, 1.),
            (Theme::Champagne, _) => C(0.125, 0.085, 0.058, 1.),
            (Theme::Aurora, _) => C(0.04, 0.05, 0.13, 1.),
            (Theme::Liquid, _) => C(0.07, 0.085, 0.11, 1.),
        }
    }
    /// How much of the material lies over what is behind.
    fn covers(&self, light: bool) -> f32 {
        let mid = match self.theme {
            Theme::Obsidian => 0.62,
            Theme::Crystal => 0.46,
            Theme::Champagne => 0.62,
            Theme::Aurora => 0.64,
            Theme::Liquid => 0.38,
        };
        // The slider goes a good way to both sides of what suits the material.
        (mid + (self.cover - 0.5) * 0.5 + if light { 0.1 } else { 0. }).clamp(0.34, 0.94)
    }
    /// Drawn finer than the others, and clearer at its edges.
    pub fn liquid(&self) -> bool {
        self.theme == Theme::Liquid
    }
    /// The edge of liquid glass bends what is behind it. No words stand there,
    /// so it lets much more through.
    pub fn brim(&self, light: bool) -> Glass {
        Glass { cover: 0.1, sheen: 0.12, blur: 1, ..self.glass(light, false) }
    }
    fn spread(&self) -> i32 {
        if self.liquid() { 2 + (self.blur * 12.).round() as i32 } else { 3 + (self.blur * 7.).round() as i32 }
    }
    pub fn glass(&self, light: bool, solid: bool) -> Glass {
        let (vivid, sheen) = match self.theme {
            Theme::Obsidian => (1.45, 0.05),
            Theme::Crystal => (1.5, 0.1),
            Theme::Champagne => (1.15, 0.07),
            Theme::Aurora => (1.3, 0.05),
            Theme::Liquid => (1.55, 0.08),
        };
        let lights = (self.theme == Theme::Aurora).then_some((C(0.1, 0.6, 0.62, 0.26), C(0.5, 0.22, 0.9, 0.34)));
        Glass { base: self.base(light), cover: if solid { 1. } else { self.covers(light) }, vivid, sheen, lights, blur: self.spread() }
    }
    /// The chosen accent, or none to take it from what is behind.
    pub fn hue(&self) -> Option<(f32, f32)> {
        ACCENTS[self.accent]
    }
}

impl App {
    pub(super) fn style_act(&mut self, a: Act) {
        match a {
            Act::Shape(l) => {
                self.look = l;
                let name = LOOKS.iter().find(|x| x.0 == l).map_or("", |x| x.1);
                let _ = std::fs::write(look_file(), name);
                // It stands still in its new place.
                self.no.settle(self.mode != Mode::Shut);
                if l != Look::Notch && matches!(self.tab, Tab::Mixer | Tab::More) {
                    self.tab = Tab::Controls;
                }
                self.aim();
                for s in [&mut self.w, &mut self.h, &mut self.o, &mut self.b] {
                    s.rest();
                }
                self.after.extend([After::Place, After::Frost]);
                return;
            }
            Act::Theme(t) => self.style.theme = t,
            Act::Accent(i) => self.style.accent = i,
            Act::Flag(i) => self.style.on[i] ^= true,
            Act::Reset => {
                // The last ones belong to another page.
                let keep = self.style.on;
                self.style = Style::read("");
                self.style.on[6..].copy_from_slice(&keep[6..]);
            }
            _ => {}
        }
        self.style.save();
        self.after.push(After::Frost);
    }
    pub(super) fn set_style(&mut self, drag: Drag, x: f32) {
        let (x0, w) = self.slide_at[usize::from(drag == Drag::Blur)];
        let k = ((x - self.nudge() - x0) / w).clamp(0., 1.);
        if drag == Drag::Cover { self.style.cover = k } else { self.style.blur = k }
        self.after.push(After::Frost);
    }

    pub(super) fn appearance(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        self.link_text(g, hits, "Reset", 44., top, Act::Reset);
        let view = r(L - 5., top + 52., CW + 10., self.low() - 10. - top - 52.);
        let from = hits.len();
        g.clip(view);
        let y0 = view.y + 8. - self.scroll;
        let mut y = y0;
        let head = |g: &mut Gfx, s: &str, y: f32| g.text(s, r(L, y, CW, 18.), 13., false, Al::Left, C::WHITE.a(0.85));
        head(g, "Theme", y);
        y += 24.;
        let (w, h) = ((CW - 10.) / 2., 68.);
        for (i, (t, name)) in THEMES.into_iter().enumerate() {
            // The last one has a row of its own.
            let w = if i == 4 { CW } else { w };
            let (q, a) = (r(L + (i % 2) as f32 * (w + 10.), y + (i / 2) as f32 * 94., w, h), Act::Theme(t));
            if q.y + 94. > view.y && q.y < view.y + view.h {
                let key = format!("scene {i}");
                if !g.has(&key) {
                    g.keep(&key, &crate::scenes::material(i, if i == 4 { 512 } else { 246 }, 136));
                }
                g.pic(&key, q, 11.);
                // A pane of the material in front of its landscape.
                let p = r(q.x + w * 0.47, q.y + 8., w * 0.53 - 1., h - 16.);
                let s = Style { theme: t, ..Style::read("") };
                let c = if t == Theme::Crystal { C(0.86, 0.92, 1., 1.) } else { s.base(false).mix(s.metal()[1], if t == Theme::Champagne { 0.5 } else { 0.1 }) };
                g.fill(p, 9., c.a(match t { Theme::Crystal => 0.62, Theme::Liquid => 0.24, _ => 0.72 }));
                g.ring(p, 9., C(1., 1., 1., if t == Theme::Liquid { 0.95 } else { 0.5 }), 1.);
                let on = self.style.theme == t;
                if on {
                    g.icon(CHECK, q.x + w - 15., q.y + 18., 15., C(1., 1., 1., 1.), false);
                }
                self.mark(g, q, 11., on, &a);
                g.text(name, r(q.x, q.y + h + 4., w, 17.), 12.5, on, Al::Mid, C::WHITE.a(if on { 1. } else { 0.8 }));
            }
            hits.push((r(q.x, q.y, w, 88.), a));
        }
        y += 288.;
        self.rule(g, L, y, CW);
        y += 10.;
        let cover = self.style.covers(self.light);
        for (i, (name, k, say, a)) in [("Glass opacity", self.style.cover, format!("{:.0}%", cover * 100.), Act::Cover), ("Blur", self.style.blur, format!("{} px", self.style.spread() * if self.style.liquid() { 2 } else { 4 }), Act::Blur)].into_iter().enumerate() {
            head(g, name, y);
            g.text(&say, r(RIGHT - 60., y, 60., 18.), 12.5, false, Al::Right, C::WHITE.a(0.85));
            self.slide_at[i] = self.slider(g, hits, L + 1., y + 29., CW - 2., k, C::WHITE, a);
            y += 44.;
        }
        head(g, "Accent", y);
        y += 24.;
        self.accents(g, hits, L, y);
        y += 33.;
        for i in [0, 3, 1, 2] {
            self.rule(g, L, y, CW);
            let (q, a) = (r(L, y, CW, 36.), Act::Flag(i));
            g.text(FLAGS[i].1, q, 13., false, Al::Left, C::WHITE);
            // "Reduce motion" is on when motion is off.
            self.switch_at(g, RIGHT - 34., y + 9., self.style.on[i] != (i == 3), &a);
            hits.push((q, a));
            y += 36.;
        }
        self.rule(g, L, y, CW);
        y += 10.;
        head(g, "Shape", y);
        y += 25.;
        let w = (CW - 20.) / 5.;
        for (i, (l, name)) in LOOKS.into_iter().enumerate() {
            let (q, a) = (r(L + i as f32 * (w + 5.), y, w, 29.), Act::Shape(l));
            g.fill(q, 9., C::WHITE.a(if self.look == l { 0.24 } else { 0.06 + 0.06 * self.warm(&a) }));
            g.text(name, q, 12., self.look == l, Al::Mid, C::WHITE.a(if self.look == l { 1. } else { 0.75 }));
            hits.push((q, a));
        }
        y += 42.;
        g.unclip();
        within(hits, from, view);
        self.reach = (y - y0 + 8. - view.h).max(0.);
    }
    pub(super) fn accents(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x0: f32, y: f32) {
        for (i, h) in ACCENTS.into_iter().enumerate() {
            let (x, a) = (x0 + 11. + i as f32 * 32., Act::Accent(i));
            let q = r(x - 10.5, y, 21., 21.);
            match h {
                Some((h, s)) => g.dot(x, y + 10.5, 10.5, hsv(h, s, 0.98)),
                // Takes its colour from what is behind.
                None => g.shape_run(&round_box(q, 10.5), (q.x, q.y), (q.x + 21., q.y + 21.), &[(0., hsv(205., 0.5, 1.)), (0.5, hsv(290., 0.4, 1.)), (1., hsv(25., 0.5, 1.))], 1.),
            }
            if self.style.accent == i {
                g.icon(CHECK, x, y + 10.5, 13., C(0.06, 0.1, 0.18, 1.), false);
            }
            self.mark(g, q, 10.5, false, &a);
            hits.push((r(x - 15., y - 5., 30., 31.), a));
        }
    }
    pub(super) fn switch_at(&self, g: &mut Gfx, x: f32, y: f32, on: bool, a: &Act) {
        let q = r(x, y, 34., 19.);
        g.fill(q, 9.5, if on && self.notched() { C(0.8, 0.72, 0.58, 1.) } else if on { C(0.3, 0.6, 0.95, 1.).mix(self.accent, 0.35) } else { C::WHITE.a(0.26 + 0.06 * self.warm(a)) });
        g.dot(if on { x + 24.5 } else { x + 9.5 }, y + 9.5, 7.3, C(1., 1., 1., 1.));
    }
    /// A ring around the one that is chosen.
    fn mark(&self, g: &Gfx, q: R, rad: f32, on: bool, a: &Act) {
        let k = if on { 1. } else { 0.28 + 0.4 * self.warm(a) };
        g.ring(r(q.x - 0.5, q.y - 0.5, q.w + 1., q.h + 1.), rad, C::WHITE.a(k), if on { 2. } else { 1. });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_style_is_kept_and_odd_files_are_no_trouble() {
        let s = Style { theme: Theme::Champagne, cover: 0.25, blur: 1., accent: 3, on: [false, true, false, true, false, true, false, true, false, false, true] };
        assert_eq!(Style::read(&s.write()), s);
        assert_eq!(Style::read("theme=Gold\ncover=9\nblur=NaN\naccent=77\nx\n=="), Style::read(""));
    }
    #[test]
    fn words_can_be_read_on_every_material() {
        for (theme, _) in THEMES {
            for cover in [0., 0.5, 1.] {
                for (light, behind) in [(false, 0u8), (false, 158), (true, 255), (true, 133)] {
                    let s = Style { theme, cover, ..Style::read("") };
                    let mut p = Pix { w: 9, h: 9, px: [behind, behind, behind, 255].repeat(81) };
                    frost(&mut p, &s.glass(light, false), light);
                    let lum = |v: f32| if v <= 0.04 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
                    let of = |c: [f32; 3]| 0.2126 * lum(c[0]) + 0.7152 * lum(c[1]) + 0.0722 * lum(c[2]);
                    let ink = if light { of([0.055, 0.096, 0.16]) } else { of([0.965, 0.977, 1.]) };
                    for q in p.px.chunks_exact(4) {
                        let b = of([q[2], q[1], q[0]].map(|v| f32::from(v) / 255.));
                        let ratio = (ink.max(b) + 0.05) / (ink.min(b) + 0.05);
                        assert!(ratio > 4.5, "{theme:?} {cover} {light} {behind}: {ratio}");
                    }
                }
            }
        }
    }
}
