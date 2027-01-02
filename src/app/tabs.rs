//! Music with its words, the to-do list, the clipboard, the switches and the
//! running programs.
use super::*;
use super::music::REST;
use crate::ear::{Bands, BANDS};
use crate::net::Lyrics;
use crate::system::{Ctl, Proc, States, SWITCHES};
use crate::worker::laptop;

pub const TABS: [(Tab, &str, &str); 8] = [
    (Tab::Music, MUSIC, "Music"), (Tab::Notes, BELL, "Notifications"), (Tab::Clock, CLOCK, "Clock"), (Tab::Calendar, CALENDAR, "Calendar"),
    (Tab::Todo, TODO, "Tasks"), (Tab::Clips, CLIPS, "Clipboard"), (Tab::Controls, SLIDERS, "Controls"), (Tab::Apps, GRID, "Running apps"),
];
pub(super) const TILES: [(Ctl, &str, &str); 12] = [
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
    pub turn: (f32, f32, Instant),
    /// The sound now, as bars, and where they are on their way to it.
    pub heard: Bands,
    pub bars: Bands,
    /// Where each line of the song's words begins, for these words and width.
    pub slots: ((usize, i32, bool), Vec<f32>),
    /// How far the words have moved, and since when the mouse holds them.
    pub at: Sp,
    pub held: Option<Instant>,
    /// Where the volume and brightness lines are, for the mouse.
    pub vol_at: (f32, f32),
    pub bright_at: (f32, f32),
    /// Where the line of the song is in the notch.
    pub line_at: (f32, f32),
    pub said: Option<(Instant, String)>,
}
fn file() -> std::path::PathBuf {
    crate::data_dir().join("todo.txt")
}
impl Tabs {
    pub fn new() -> Self {
        let s = std::fs::read_to_string(file()).unwrap_or_default();
        let todo = s.lines().filter_map(|l| l.split_once('\t')).map(|(d, t)| (d == "1", t.to_string())).collect();
        Self { todo, clips: vec![], states: States::default(), programs: vec![], lyrics: Lyrics::Looking, arm: Sp { x: REST, v: 0., to: REST }, turn: (0., 0., Instant::now()), heard: [0.; BANDS], bars: [0.; BANDS], slots: ((0, 0, false), vec![0.]), at: Sp::default(), held: None, vol_at: (0., 1.), bright_at: (0., 1.), line_at: (0., 1.), said: None }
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
    pub fn row(&self) -> f32 {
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
        self.aim();
    }
    pub(super) fn flash(&mut self, s: &str) {
        self.tabs.said = Some((Instant::now(), s.into()));
    }
    pub(super) fn flashing(&self) -> bool {
        self.tabs.said.as_ref().is_some_and(|s| s.0.elapsed().as_millis() < if s.1.len() > 15 { 3200 } else { 1600 })
    }
    pub(super) fn add_todo(&mut self, s: &str) {
        let i = self.tabs.todo.iter().take_while(|t| !t.0).count();
        self.tabs.todo.insert(i, (false, s.split_whitespace().collect::<Vec<_>>().join(" ")));
        self.tabs.save();
    }
    pub(super) fn tabs_act(&mut self, a: Act) {
        match a {
            Act::TodoDo(i) if i < self.tabs.todo.len() => {
                self.tabs.todo[i].0 ^= true;
                self.more = None;
                self.tabs.save();
            }
            Act::TodoDel(i) if i < self.tabs.todo.len() => {
                self.tabs.todo.remove(i);
                self.more = None;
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
                    self.more = None;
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
                    self.tabs.held = None;
                    let _ = self.tx.send(Cmd::Media("seek", f64::from(s.at)));
                }
            }
            _ => {}
        }
        self.scroll = self.scroll.min(self.most());
    }

    // ---- drawing

    /// A line with a knob that grows under the mouse; tells where it is.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn slider(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, x: f32, y: f32, w: f32, k: f32, c: C, a: Act) -> (f32, f32) {
        let near = if self.sliding(&a) { 1. } else { self.warm(&a) };
        let t = 3. + near;
        g.fill(r(x, y - t / 2., w, t), t / 2., C::WHITE.a(0.17));
        g.fill(r(x, y - t / 2., (w * k).max(t), t), t / 2., c);
        g.dot(x + w * k, y, 4. + 2. * near, C::WHITE);
        hits.push((r(x - 7., y - 12., w + 14., 24.), a));
        (x, w)
    }
    /// Words at the top right that can be pressed.
    pub(super) fn link_text(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, s: &str, w: f32, top: f32, a: Act) {
        let q = r(RIGHT - w, top + 12., w, 32.);
        g.text(s, q, 13., false, Al::Right, C::WHITE.a(0.85 + 0.15 * self.warm(&a)));
        hits.push((q, a));
    }
    pub(super) fn hint(g: &mut Gfx, s: &str, y: f32) {
        g.para(s, r(L, y, CW, 120.), 13., C::WHITE.a(0.76));
    }

    /// The reminder that belongs to a task is the one with the same words.
    pub(super) fn todo(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let (n, done) = (self.tabs.todo.len(), self.tabs.todo.iter().filter(|t| t.0).count());
        if done > 0 {
            self.link_text(g, hits, "Clear done", 70., top, Act::TodoClear);
        }
        g.text("Today", r(L, top + 62., 140., 32.), 24., false, Al::Left, C::WHITE);
        g.text(&if n == 0 { "Nothing yet".into() } else { format!("{done} of {n} done") }, r(RIGHT - 110., top + 68., 110., 22.), 12.5, false, Al::Right, C::WHITE.a(0.85));
        let bar = r(L, top + 99., CW, 7.);
        g.fill(bar, 3.5, C::WHITE.a(0.1));
        g.ring(bar, 3.5, C::WHITE.a(0.36), 1.);
        if done > 0 {
            g.fill(r(bar.x, bar.y, (CW * done as f32 / n as f32).max(7.), 7.), 3.5, self.accent);
        }
        if n == 0 {
            Self::hint(g, "Type a task below and press Enter. With a time, as in “Call Riya 8pm”, it also reminds you.", top + 122.);
        }
        let view = r(L - 4., top + 112., CW + 8., self.low() - 66. - top - 112.);
        let from = hits.len();
        g.clip(view);
        let mut y = view.y - self.scroll;
        let y0 = y;
        for i in 0..n {
            let (d, t) = self.tabs.todo[i].clone();
            if d && i == n - done {
                let a = Act::Fold;
                g.icon(if self.folded { RIGHTWARDS } else { DOWN }, L + 7., y + 18., 16., C::WHITE.a(0.8), false);
                g.text("Completed", r(L + 26., y + 7., 120., 22.), 13., false, Al::Left, C::WHITE.a(0.72 + 0.28 * self.warm(&a)));
                hits.push((r(L, y + 4., CW, 28.), a));
                y += 36.;
            }
            if d && self.folded {
                break;
            }
            let when = self.reminded(&t).filter(|_| !d);
            let sub = if d { None } else if self.in_focus(&t) { Some((NIGHT, "In focus".to_string(), C(0.98, 0.72, 0.6, 1.))) } else { when.map(|w| (BELL, w, C(0.6, 0.82, 1., 1.))) };
            let high = if sub.is_some() { 52. } else { 41. };
            if y + high > view.y && y < view.y + view.h {
                let (a, more) = (Act::TodoDo(i), self.more == Some(i));
                let (k, cy) = (self.warm(&a), y + high / 2.);
                if k > 0. {
                    g.fill(r(L - 4., y + 2., CW + 8., high - 4.), 10., C::WHITE.a(0.06 * k));
                }
                if d {
                    g.dot(L + 9., cy, 9., C::WHITE.a(0.42));
                    g.icon(CHECK, L + 9., cy, 12., C(0.06, 0.1, 0.18, 1.), false);
                } else {
                    g.ring(r(L + 0.75, cy - 8.25, 16.5, 16.5), 8.25, C::WHITE.a(0.85 + 0.15 * k), 1.5);
                }
                let end = RIGHT - if more { 74. } else if d { 4. } else { 26. };
                let q = r(L + 31., if sub.is_some() { y + 7. } else { y }, end - L - 31., if sub.is_some() { 21. } else { high });
                g.text(&t, q, 14., false, Al::Left, C::WHITE.a(if d { 0.55 } else { 1. }));
                if d {
                    let w = g.across(&t, 14.).min(q.w);
                    g.fill(r(q.x, cy + 0.5, w, 1.), 0., C::WHITE.a(0.55));
                }
                if let Some((icon, s, c)) = sub {
                    g.icon(icon, L + 38., y + 36., 13., c, icon == NIGHT);
                    g.text(&s, r(L + 50., y + 27., 150., 18.), 12., false, Al::Left, c);
                }
                hits.push((r(L - 4., y, end - L + 4., high), a));
                if more {
                    self.button(g, hits, MOON, RIGHT - 60., cy, Act::TodoFocus(i), false, false);
                    self.button(g, hits, X, RIGHT - 32., cy, Act::TodoDel(i), false, false);
                }
                if !d {
                    self.button(g, hits, MORE, RIGHT - 5., cy, Act::More(i), false, false);
                }
            }
            y += high;
            self.rule(g, L, y, CW);
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (y - y0 + 4. - view.h).max(0.);
        self.entry_at(g, hits, self.low() - 54., Some(PLUS), "Add a task");
    }
    /// A box to type in, as wide as the tab.
    pub(super) fn entry_at(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, y: f32, icon: Option<&'static str>, hint: &str) {
        let f = r(L - 3., y, CW + 6., 34.);
        self.entry(g, hits, f, icon, hint);
        let x = if icon.is_some() { 36. } else { 11. };
        self.field = r(f.x + x + self.nudge(), f.y + 4., f.w - x - 38., 26.);
    }

    pub(super) fn clips(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        let some = if self.shelf { !self.files.is_empty() } else { !self.tabs.clips.is_empty() };
        if some {
            self.link_text(g, hits, "Clear", 40., top, Act::ClipClear);
        }
        self.choose(g, hits, top + 62., [("History", Act::Shelf(false)), ("Files", Act::Shelf(true))], usize::from(self.shelf));
        if self.shelf {
            return self.shelf_page(g, top + 102., hits);
        }
        if self.tabs.clips.is_empty() {
            return Self::hint(g, "Copied text and pictures appear here until you close EdgeLight. Text from password managers is excluded.", top + 108.);
        }
        let view = r(L - 4., top + 102., CW + 8., self.low() - 12. - top - 102.);
        let from = hits.len();
        g.clip(view);
        let mut y = view.y - self.scroll;
        let y0 = y;
        for (i, c) in self.tabs.clips.iter().enumerate() {
            let high = c.row();
            let at = y;
            y += high;
            if y <= view.y || at >= view.y + view.h {
                continue;
            }
            let (a, x) = (Act::Clip(i), Act::ClipDel(i));
            let hot = self.hot(&a) || self.hot(&x);
            let k = self.warm(&a).max(self.warm(&x));
            g.fill(r(L - 4., at + 2., CW + 8., high - 4.), 10., C::WHITE.a(0.07 * k));
            match c {
                Clip::Text(s) => {
                    let short: String = s.trim().chars().take(110).collect();
                    let inner = r(L + 2., at + 8., CW - 6. - if hot { 24. } else { 0. }, 36.);
                    g.clip(inner);
                    g.para(&short, inner, 12.5, C::WHITE.a(0.94));
                    g.unclip();
                }
                Clip::Picture(b) => {
                    // Whole, as large as fits; only very long ones are cut.
                    let (w, h) = size(b);
                    let k = (138. / w).min(78. / h);
                    let p = r(L, 0., (w * k).max(24.), (h * k).max(24.));
                    g.pic(&c.key(), r(p.x, at + (high - p.h) / 2., p.w, p.h), 6.);
                    let x = p.x + p.w + 12.;
                    let to = RIGHT - if hot { 26. } else { 2. } - x;
                    g.text("Picture", r(x, at + 29., to, 18.), 13., true, Al::Left, C::WHITE);
                    g.text(&format!("{w} × {h}"), r(x, at + 47., to, 16.), 11.5, false, Al::Left, C::WHITE.a(0.65));
                }
            }
            self.rule(g, L, y, CW);
            hits.push((r(L - 4., at, CW + 8., high), a));
            if hot {
                self.button(g, hits, X, RIGHT - 9., at + high / 2., x, false, false);
            }
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (y - y0 - view.h).max(0.);
    }

    /// Two or more things of which one is chosen.
    pub(super) fn choose<const N: usize>(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, y: f32, all: [(&str, Act); N], on: usize) {
        let w = CW / N as f32;
        for (i, (s, a)) in all.into_iter().enumerate() {
            let q = r(L + i as f32 * w + 8., y, w - 16., 26.);
            if i == on {
                g.fill(q, 8., C::WHITE.a(0.26));
                g.ring(q, 8., C::WHITE.a(0.3), 1.);
            }
            g.text(s, q, 13.5, i == on, Al::Mid, C::WHITE.a(if i == on { 1. } else { 0.75 + 0.25 * self.warm(&a) }));
            hits.push((q, a));
        }
    }

    /// Files dropped here. Only where they are is kept.
    fn shelf_page(&mut self, g: &mut Gfx, y: f32, hits: &mut Vec<(R, Act)>) {
        let few = self.files.is_empty();
        let q = r(L, y, CW, if few || self.hover_file { 132. } else { 112. });
        if self.hover_file {
            g.fill(q, 12., self.accent.a(0.2));
        }
        g.dashes(&round_box(q, 12.), C::WHITE.a(if self.hover_file { 1. } else { 0.62 }));
        let s = if q.h > 120. { 1. } else { 0.66 };
        self.folder(g, q.x + CW / 2., q.y + 42. * s + 8., s);
        g.text(if self.hover_file { "Let go to keep it here" } else { "Drop files here" }, r(q.x, q.y + q.h - 44., CW, 20.), 14., true, Al::Mid, C::WHITE);
        g.text("Shortcuts only", r(q.x, q.y + q.h - 25., CW, 17.), 12., false, Al::Mid, C::WHITE.a(0.65));
        let y = q.y + q.h + 14.;
        if few {
            return Self::hint(g, "Drag a file to the edge of the screen and the panel opens. Later, drag it from here into any app.", y);
        }
        g.text("Recent files", r(L, y, 130., 20.), 13.5, true, Al::Left, C::WHITE);
        for (x, d, on) in [(RIGHT - 33., GRID, true), (RIGHT - 9., ROWS, false)] {
            let a = Act::Grid(on);
            g.icon(d, x, y + 10., 16., C::WHITE.a(if self.grid == on { 1. } else { 0.45 + 0.4 * self.warm(&a) }), false);
            hits.push((r(x - 12., y - 3., 24., 26.), a));
        }
        self.rule(g, L, y + 26., CW);
        let view = r(L - 4., y + 27., CW + 8., self.low() - 10. - y - 27.);
        let from = hits.len();
        g.clip(view);
        let (cols, high) = if self.grid { (3, 82.) } else { (1, 48.) };
        for (i, f) in self.files.iter().enumerate() {
            let at = view.y + (i / cols) as f32 * high - self.scroll;
            if at + high <= view.y || at >= view.y + view.h {
                continue;
            }
            let (a, x) = (Act::File(i), Act::FileDel(i));
            let hot = self.hot(&a) || self.hot(&x);
            let k = self.warm(&a).max(self.warm(&x));
            let dim = if f.size.is_some() { 1. } else { 0.45 };
            if self.grid {
                let w = CW / 3.;
                let q = r(L + (i % 3) as f32 * w, at, w, high);
                g.fill(r(q.x + 1., q.y + 3., w - 2., high - 5.), 9., C::WHITE.a(0.08 * k));
                self.thumb(g, i, r(q.x + 8., q.y + 9., w - 16., 42.));
                g.text(&f.name(), r(q.x + 5., q.y + 56., w - 10., 18.), 11.5, false, Al::Mid, C::WHITE.a(dim));
                hits.push((q, a));
                if hot {
                    self.button(g, hits, X, q.x + w - 13., q.y + 14., x, true, false);
                }
                continue;
            }
            g.fill(r(L - 4., at + 2., CW + 8., high - 4.), 10., C::WHITE.a(0.07 * k));
            self.thumb(g, i, r(L + 1., at + 8., 54., 32.));
            let end = RIGHT - if hot { 52. } else { 28. };
            g.text(&f.name(), r(L + 68., at + 6., end - L - 68., 19.), 13.5, true, Al::Left, C::WHITE.a(dim));
            g.text(&f.about(), r(L + 68., at + 24., end - L - 68., 17.), 12., false, Al::Left, C::WHITE.a(0.65 * dim));
            self.rule(g, L, at + high, CW);
            hits.push((r(L - 4., at, CW + 8., high), a));
            if hot {
                self.button(g, hits, X, RIGHT - 36., at + high / 2., x, false, false);
            }
            g.icon(OUT_OF, RIGHT - 11., at + high / 2., 17., C::WHITE.a(0.7 + 0.3 * k), false);
        }
        g.unclip();
        within(hits, from, view);
        self.reach = (self.files.len().div_ceil(cols) as f32 * high - view.h).max(0.);
    }
    /// A small picture of a file, or what stands for its kind.
    pub(super) fn thumb(&self, g: &mut Gfx, i: usize, q: R) {
        let f = &self.files[i];
        let (key, kind) = (f.key(), crate::files::kind(&f.path));
        if kind == "Audio" {
            g.fill(q, 7., C(0.68, 0.61, 0.9, 1.));
            g.icon(WAVE, q.x + q.w / 2., q.y + q.h / 2., 20., C(1., 1., 1., 1.), false);
        } else if matches!(kind, "Image" | "Video") && g.pic(&key, q, 7.) {
            g.ring(q, 7., C(1., 1., 1., 0.3), 1.);
            if kind == "Video" {
                g.dot(q.x + q.w / 2., q.y + q.h / 2., 8.5, C(0., 0., 0., 0.45));
                g.icon(PLAY, q.x + q.w / 2. + 0.5, q.y + q.h / 2., 9., C(1., 1., 1., 1.), true);
            }
        } else if !g.pic(&key, r(q.x + (q.w - q.h) / 2., q.y, q.h, q.h), 3.) {
            g.fill(q, 7., C::WHITE.a(0.12));
            g.icon(if kind == "Folder" { FOLDER } else { FILE }, q.x + q.w / 2., q.y + q.h / 2., 18., C::WHITE, false);
        }
    }
    /// An open folder of blue glass with papers and a picture in it.
    fn folder(&self, g: &mut Gfx, cx: f32, cy: f32, s: f32) {
        let p = |v: &[(f32, f32)]| v.iter().map(|q| (cx + q.0 * s, cy + q.1 * s)).collect::<Vec<_>>();
        let run = |g: &Gfx, v: &[(f32, f32)], a: C, b: C, k: f32| g.shape_run(&p(v), (cx - 20. * s, cy - 34. * s), (cx + 24. * s, cy + 36. * s), &[(0., a), (1., b)], k);
        run(g, &[(-44., -12.), (-40., -16.), (-22., -16.), (-16., -10.), (42., -10.), (46., -6.), (38., 32.), (-36., 32.)], C(0.34, 0.62, 0.95, 1.), C(0.12, 0.32, 0.66, 1.), 1.);
        run(g, &[(16., -32.), (36., -24.), (28., 20.), (6., 18.)], C(0.95, 0.97, 1., 1.), C(0.68, 0.76, 0.92, 1.), 1.);
        run(g, &[(-4., -36.), (22., -32.), (18., 18.), (-10., 18.)], C(1., 1., 1., 1.), C(0.76, 0.83, 0.96, 1.), 1.);
        for i in 0..3 {
            g.line(&p(&[(4., -22. + i as f32 * 7.), (16., -20.6 + i as f32 * 7.)]), C(0.5, 0.62, 0.82, 0.8), 1.6 * s);
        }
        if !g.has("scene 0") {
            g.keep("scene 0", &crate::scenes::material(0, 246, 136));
        }
        let q = r(cx - 37. * s, cy - 28. * s, 44. * s, 34. * s);
        g.fill(r(q.x - 1.5, q.y - 1.5, q.w + 3., q.h + 3.), 5., C(0.93, 0.96, 1., 1.));
        g.pic("scene 0", q, 4.);
        let front = [(-46., -4.), (-43., -7.), (-26., -7.), (-18., 1.), (40., 1.), (43., 4.), (36., 33.), (32., 36.), (-32., 36.), (-36., 33.)];
        run(g, &front, C(0.5, 0.76, 1., 1.), C(0.16, 0.4, 0.8, 1.), 0.94);
        let mut edge = p(&front);
        edge.push(edge[0]);
        g.line(&edge, C(0.8, 0.92, 1., 0.75), 1.1);
    }

    pub(super) fn controls(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        for (y, d, k, a) in [(top + 76., VOL, Some(self.vol), Act::Vol), (top + 106., SUN, self.tabs.states.bright, Act::Bright)] {
            g.icon(d, L + 8., y, 16., C::WHITE.a(0.8), false);
            let Some(k) = k else {
                g.text("Brightness unavailable", r(L + 26., y - 10., CW - 26., 20.), 12., false, Al::Left, C::WHITE.a(0.55));
                break;
            };
            g.text(&format!("{:.0}%", k * 100.), r(RIGHT - 36., y - 10., 36., 20.), 12., false, Al::Right, C::WHITE.a(0.65));
            let at = self.slider(g, hits, L + 28., y, CW - 74., k, self.accent, a.clone());
            if a == Act::Vol { self.tabs.vol_at = at } else { self.tabs.bright_at = at }
        }
        let (tw, th) = ((CW - 14.) / 3., 60.);
        for (i, (c, d, name)) in TILES.into_iter().enumerate() {
            let q = r(L + (i % 3) as f32 * (tw + 7.), top + 130. + (i / 3) as f32 * (th + 7.), tw, th);
            let state = (i < SWITCHES).then(|| self.tabs.states.on[i]);
            let (on, there) = (state == Some(Some(true)), state != Some(None));
            let a = Act::Press(c);
            let near = if there { self.warm(&a) } else { 0. };
            g.fill(q, 13., if on { self.accent.mix(C::WHITE, 0.14 * near) } else { C::WHITE.a(0.085 + 0.075 * near) });
            if !on {
                g.ring(q, 13., C::WHITE.a(0.16), 1.);
            }
            let push = self.pressed(&a);
            let ink = if on { INK } else { C::WHITE.a(if there { 0.92 } else { 0.35 }) };
            g.icon(d, q.x + tw / 2., q.y + 23., 20. - 1.5 * push, ink, false);
            g.text(name, r(q.x + 1., q.y + 37., tw - 2., 16.), 11.5, false, Al::Mid, ink);
            if there {
                hits.push((q, a));
            }
        }
        for (i, (name, value, k)) in laptop().into_iter().enumerate() {
            let q = r(L + i as f32 * (tw + 7.), top + 410., tw, 32.);
            g.text(name.trim_end_matches(" used"), r(q.x, q.y, tw, 14.), 10., false, Al::Left, C::WHITE.a(0.6));
            g.text(value.trim_end_matches(" free"), r(q.x, q.y + 12., tw, 16.), 11., true, Al::Left, C::WHITE.a(0.9));
            Self::bar(g, q.x, q.y + 30., tw, k, C::WHITE.a(0.7));
        }
    }

}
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
/// Whether people write to each other there.
pub fn chats(app: &str) -> bool {
    let a = app.to_lowercase();
    ["discord", "whatsapp", "snapchat", "instagram", "telegram", "messenger", "facebook", "teams", "slack", "signal", "phone link"].iter().any(|n| a.contains(n))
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
    fn every_look_can_be_chosen_and_is_kept() {
        let (mut a, _rx) = app();
        let first = a.look;
        let mut seen = vec![];
        for (l, _) in LOOKS {
            a.act(Act::Shape(l));
            assert_eq!(app().0.look, a.look);
            assert!(!seen.contains(&a.look));
            seen.push(a.look);
        }
        a.act(Act::Shape(first));
        assert_eq!(app().0.look, first);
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
