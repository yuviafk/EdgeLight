//! What the panel shows and how it moves. Knows nothing about windows.
mod tabs;
pub use tabs::Clip;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;
use std::time::Instant;

use crate::gfx::*;
use crate::icons::*;
use crate::worker::{now_ms, Cmd, Msg, Note, Song};
pub use widgets::Sky;

pub const W: f32 = 590.;
pub const H: f32 = 460.;
pub const PW: f32 = 290.;
pub const PH: f32 = 370.;
const L: f32 = W - PW + 14.;
/// Where the open tab ends and the column of icons begins.
const RIGHT: f32 = W - 54.;
const CW: f32 = RIGHT - L;
const ROW: f32 = 52.;
const LIST: f32 = 42.;
/// The message pointed at stands beside the panel.
const POP_W: f32 = 270.;
const POP_X: f32 = W - PW - 6. - POP_W;
const PEEK: f32 = 280.;
/// How long the coloured line is on the closed panel.
const LINE: f32 = 38.;
const CY: f32 = H / 2.;
/// The reply box: the card with a little over it.
pub fn field(light: bool) -> (u8, u8, u8) {
    if light { (234, 240, 247) } else { (39, 51, 69) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Shut,
    Peek,
    Open,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Music,
    Notes,
    Clock,
    Calendar,
    Todo,
    Clips,
    Controls,
    Apps,
}
/// How the open panel looks. All of them hold the same things.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Glass,
    /// One shape that flows out of the edge.
    Flow,
    /// A record beside the open tab, with the icons on it.
    Record,
    /// Loose rounded pieces.
    Float,
}
pub const LOOKS: [(Look, &str); 4] = [(Look::Glass, "Glass"), (Look::Flow, "Flow"), (Look::Record, "Record"), (Look::Float, "Float")];
/// How far the record with the icons comes out of the edge, and half its height.
const OUT: f32 = 64.;
const TALL: f32 = 222.;
/// The part of the screen whose colours are taken: all looks fit in it.
pub const GW: f32 = 380.;
pub const GH: f32 = 450.;
const BEHIND: R = R { x: W - GW, y: CY - GH / 2., w: GW, h: GH };

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    NextLook,
    Grab,
    Body,
    Peek,
    Tab(Tab),
    Row(u32),
    Pop,
    Dismiss(u32),
    Mute(String),
    OpenApp(u32),
    Field,
    Send,
    Clear,
    Quiet,
    Toggle,
    Prev,
    Next,
    Seek,
    Vol,
    Enable,
    Settings,
    Shot,
    Record,
    TimerSet(u32),
    TimerMore,
    TimerHold,
    TimerOff,
    WatchGo,
    WatchLap,
    Month(i32),
    Day(i64),
    Forget(usize),
    Town,
    TodoDo(usize),
    TodoDel(usize),
    TodoClear,
    Clip(usize),
    ClipDel(usize),
    ClipClear,
    Bright,
    Press(crate::system::Ctl),
    Quit(usize),
    /// A line of the song's words.
    Line(usize),
}
/// What the window has to do once the state is settled.
#[derive(Debug, PartialEq)]
pub enum After {
    Capture(bool),
    ShowField,
    HideField,
    /// Take the words from the box and send them.
    TakeReply,
    PeekFor(u32),
    HoverIn,
    HoverOut,
    HoverStop,
    Enable,
    Settings,
    /// Start a screenshot, or a recording.
    Snip(bool),
    Ring,
    Copy(Clip),
    EmptyField,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    No,
    Pull { x0: f32, open: bool, far: f32 },
    Seek,
    Vol,
    Bright,
}

#[derive(Clone, Copy, Default)]
struct Sp {
    x: f32,
    v: f32,
    to: f32,
}
impl Sp {
    fn go(&mut self, k: f32, d: f32, dt: f32) {
        self.v += ((self.to - self.x) * k - self.v * d) * dt;
        self.x += self.v * dt;
    }
    fn busy(&self, unit: f32) -> bool {
        (self.to - self.x).abs() > unit || self.v.abs() > unit * 12.
    }
    fn rest(&mut self) {
        self.x = self.to;
        self.v = 0.;
    }
}

pub struct App {
    pub tx: Sender<Cmd>,
    pub mode: Mode,
    pub tab: Tab,
    look: Look,
    pub notes: Vec<Note>,
    pub allowed: bool,
    pub packaged: bool,
    song: Option<Song>,
    song_seen: Instant,
    vol: f32,
    accent: C,
    /// The song's colour, from its cover.
    cover: Option<f32>,
    /// What is behind is light, so the panel is too.
    pub light: bool,
    colours: HashMap<String, C>,
    muted: HashSet<String>,
    quiet: bool,
    known: Option<HashSet<u32>>,
    peek: Option<Note>,
    /// News that waits until it can be seen.
    later: Vec<(String, String)>,
    /// Out of the way of a game or film.
    pub hidden: bool,
    tabs: tabs::Tabs,
    wid: widgets::Widgets,
    // width, half height, squareness, wobble, pop-out
    w: Sp,
    h: Sp,
    o: Sp,
    b: Sp,
    p: Sp,
    by: f32,
    hits: Vec<(R, Act)>,
    pub over: Option<Act>,
    down: Option<Act>,
    drag: Drag,
    pub pop: Option<u32>,
    pop_y: f32,
    want: Option<u32>,
    pub field: R,
    pub typing: bool,
    /// Words wait in the reply box. Only Send, Esc and the close button may drop them.
    pub draft: bool,
    scroll: f32,
    pub after: Vec<After>,
}

impl App {
    pub fn new(tx: Sender<Cmd>, packaged: bool) -> Self {
        let s = |x| Sp { x, v: 0., to: x };
        let mut a = Self {
            tx, look: std::fs::read_to_string(look_file()).ok().and_then(|s| LOOKS.into_iter().find(|l| l.1 == s.trim())).map_or(Look::Glass, |l| l.0), mode: Mode::Shut, tab: Tab::Notes, notes: vec![], allowed: false, packaged, song: None, song_seen: Instant::now(), vol: 0.5,
            accent: hsv(205., 0.42, 1.), cover: None, light: false, colours: HashMap::new(), muted: std::fs::read_to_string(muted_file()).unwrap_or_default().lines().map(String::from).collect(), quiet: false, known: None, peek: None, later: vec![], hidden: false, tabs: tabs::Tabs::new(), wid: widgets::Widgets::new(),
            w: s(0.), h: s(30.), o: s(1.), b: s(0.), p: s(0.), by: CY, hits: vec![], over: None, down: None, drag: Drag::No, pop: None, pop_y: CY, want: None,
            field: R::default(), typing: false, draft: false, scroll: 0., after: vec![],
        };
        a.aim();
        a
    }

    /// Takes the colours of what is behind.
    pub fn tone(&mut self, p: &Pix) {
        let sum: f32 = p.px.chunks_exact(4).map(|q| 0.11 * f32::from(q[0]) + 0.59 * f32::from(q[1]) + 0.3 * f32::from(q[2])).sum();
        let mean = sum / 255. / (p.w * p.h).max(1) as f32;
        // Has to change clearly, so it does not flicker around the middle.
        self.light = mean > if self.light { 0.52 } else { 0.62 };
        let (h, s) = hue(p).unwrap_or((230., 0.));
        self.accent = if s < 0.12 { self.lit(205., 0.44) } else { self.lit(h, s.clamp(0.3, 0.46)) };
    }
    /// A colour that can be seen on the panel as it is now.
    fn lit(&self, h: f32, s: f32) -> C {
        if !self.light {
            return hsv(h, s, 1.);
        }
        // Keep white glyphs legible even with yellow or green wallpaper.
        let c = hsv(h, (s * 1.5).min(0.75), 0.68);
        let scale = (0.45 / (0.213 * c.0 + 0.715 * c.1 + 0.072 * c.2)).min(1.);
        C(c.0 * scale, c.1 * scale, c.2 * scale, 1.)
    }
    /// Nothing but the line shows, so what is behind can be seen.
    pub fn slim(&self) -> bool {
        self.mode == Mode::Shut && self.w.x < 17.
    }
    fn base(&self) -> C {
        if self.light { C(0.936, 0.961, 0.99, 1.) } else { INK }
    }
    fn card(&self) -> C {
        if self.light { C(0.968, 0.982, 1., 0.96) } else { C(0.081, 0.12, 0.18, 0.96) }
    }
    /// The colour of an app is the one it is known by, else that of its icon.
    fn app_colour(&self, n: &Note) -> C {
        let c = tabs::brand(&n.app).map(tabs::seen).or_else(|| self.colours.get(n.logo()).copied()).unwrap_or(C(0.8, 0.8, 0.84, 1.));
        let k = if self.light && c.0.min(c.1).min(c.2) > 0.55 { 0.62 } else { 1. };
        C(c.0 * k, c.1 * k, c.2 * k, 1.)
    }

    // ---- movement

    fn on_music(&self) -> bool {
        self.mode == Mode::Open && self.tab == Tab::Music
    }
    /// Sets where everything is heading for the present state.
    fn aim(&mut self) {
        let near = matches!(self.over, Some(Act::Grab));
        let (w, h) = match self.mode {
            Mode::Shut => (if near { 16. } else { 13. }, 40.),
            Mode::Peek => (PEEK, 28.),
            Mode::Open => (PW, PH / 2.),
        };
        self.h.to = h;
        self.p.to = if self.pop.is_some() { 1. } else { 0. };
        // While it is being pulled, only the mouse moves it.
        if matches!(self.drag, Drag::Pull { .. }) {
            return;
        }
        self.w.to = w;
        // Closed, it is a soft swelling of the edge instead of a box.
        self.o.to = if self.mode == Mode::Shut { 0. } else { 1. };
    }

    fn view(&self) -> f32 {
        (self.notes.len() as f32 * ROW).min(tabs::VIEW)
    }

    pub fn go(&mut self, m: Mode, kick: f32) {
        if m != Mode::Open {
            if self.draft {
                return;
            }
            self.unpop();
        }
        if m == Mode::Shut {
            if !self.later.is_empty() && !self.hidden {
                let (who, text) = self.later.remove(0);
                return self.say(&who, &text, 8000);
            }
        }
        if m == Mode::Open && self.mode != m {
            self.tabs.lift();
            self.to_today();
        }
        if (m == Mode::Open) != (self.mode == Mode::Open) {
            let _ = self.tx.send(Cmd::Shown(m == Mode::Open));
            let _ = self.tx.send(Cmd::Look(self.tab));
        }
        self.mode = m;
        self.b.v += kick;
        self.aim();
    }

    pub fn moving(&self) -> bool {
        self.w.busy(0.2) || self.h.busy(0.2) || self.o.busy(0.01) || self.b.busy(0.2) || self.p.busy(0.01) || self.on_music() && self.tabs.arm.busy(0.12)
    }
    pub fn step(&mut self, dt: f32) {
        let pulling = matches!(self.drag, Drag::Pull { .. });
        let d = dt.min(0.04) / 6.;
        for _ in 0..6 {
            self.w.go(if pulling { 900. } else { 260. }, if pulling { 48. } else { 28. }, d);
            self.h.go(300., 32., d);
            self.o.go(300., 33., d);
            self.b.go(300., 17., d);
            self.p.go(420., 41., d);
            self.tabs.arm.go(38., 11.5, d);
        }
        if !self.moving() {
            for s in [&mut self.w, &mut self.h, &mut self.o, &mut self.b, &mut self.p, &mut self.tabs.arm] {
                s.rest();
            }
        }
    }

    // ---- news from the worker

    pub fn hear(&mut self, m: Msg, g: &mut Gfx) {
        match m {
            Msg::Notes(None) => {
                self.allowed = false;
                let keep = self.pop.filter(|_| self.draft);
                self.notes.retain(|n| Some(n.id) == keep);
                if !self.draft {
                    self.unpop();
                }
            }
            Msg::Notes(Some(mut v)) => {
                self.allowed = true;
                let ids: HashSet<u32> = v.iter().map(|n| n.id).collect();
                let fresh = self.known.as_ref().and_then(|k| v.iter().find(|n| !k.contains(&n.id) && !self.muted.contains(&n.app)).cloned());
                self.known = Some(ids);
                if let Some(i) = self.notes.iter().position(|n| self.draft && Some(n.id) == self.pop) {
                    // Gone in Windows, but it is being answered here.
                    if !v.iter().any(|n| n.id == self.notes[i].id) {
                        v.insert(i.min(v.len()), self.notes[i].clone());
                    }
                }
                self.notes = v;
                let keep: HashSet<String> = self.notes.iter().map(crate::photos::key).collect();
                g.retain(|k| !k.starts_with(crate::photos::KEY) || keep.contains(k));
                if self.pop.is_some_and(|p| !self.notes.iter().any(|n| n.id == p)) {
                    self.unpop();
                }
                self.scroll = self.scroll.min(self.most());
                if let Some(n) = fresh.filter(|_| !self.quiet && self.mode != Mode::Open) {
                    self.tab = Tab::Notes;
                    self.show_peek(n, 5000);
                }
            }
            Msg::Song(mut s) => {
                if let (Drag::Seek, Some(new), Some(old)) = (self.drag, &mut s, &self.song) {
                    if new.title == old.title {
                        new.at = old.at;
                    }
                }
                if s.as_ref().map(|s| (&s.title, &s.artist)) != self.song.as_ref().map(|s| (&s.title, &s.artist)) && s.is_some() {
                    self.tabs.lyrics = crate::net::Lyrics::Looking;
                }
                self.song = s;
                self.song_seen = Instant::now();
            }
            Msg::Art(None) => {
                self.cover = None;
                g.forget("art");
            }
            Msg::Bands(b) => self.tabs.hear(&b),
            Msg::Art(Some(b)) => {
                if let Ok(p) = decode(&b, 180) {
                    self.cover = hue(&p).map(|h| h.0);
                    g.keep("art", &p);
                }
            }
            Msg::Logo(id, p) => {
                if let Some((h, s)) = hue(&p) {
                    self.colours.insert(id.clone(), hsv(h, s.clamp(0.35, 0.75), 1.));
                }
                g.keep(&id, &p);
            }
            Msg::Lyrics(title, l) => {
                if self.song.as_ref().is_some_and(|s| s.title == title) {
                    self.tabs.lyrics = l;
                    if self.tab == Tab::Music {
                        self.scroll = 0.;
                    }
                }
            }
            Msg::Sky(s) => self.wid.sky = s,
            Msg::States(s) => {
                let bright = self.tabs.states.bright;
                self.tabs.states = s;
                if self.drag == Drag::Bright {
                    self.tabs.states.bright = bright;
                }
            }
            Msg::Programs(p) => {
                self.tabs.programs = p;
                self.scroll = self.scroll.min(self.most());
            }
            Msg::Volume(v) => {
                if self.drag != Drag::Vol {
                    self.vol = v;
                }
            }
            Msg::Clip(c, p) => {
                g.keep(&c.key(), &p);
                self.clip(c);
                let keep: HashSet<String> = self.tabs.clips.iter().map(Clip::key).collect();
                g.retain(|k| !k.starts_with(tabs::CLIP) || keep.contains(k));
            }
            Msg::Photo(k, b) => {
                if let Ok(p) = decode(&b, 128) {
                    g.keep(&k, &p);
                }
            }
            Msg::Replied { app, who, typed, copied } => {
                let (who, text): (String, String) = if typed { ("Check the chat, then Enter".into(), format!("Typed for {who} in {app}")) } else if copied { ("Reply copied".into(), format!("Paste it to {who} with Ctrl+V")) } else { ("Reply not sent".into(), format!("Please write to {who} again")) };
                if self.mode == Mode::Open {
                    self.later.push((who, text));
                } else {
                    self.say(&who, &text, 6000);
                }
            }
        }
        self.aim();
    }

    pub fn say(&mut self, who: &str, text: &str, ms: u32) {
        self.show_peek(Note { id: 0, app: "EdgeLight".into(), aumid: String::new(), site: String::new(), who: who.into(), text: text.into(), ms: 0 }, ms);
    }
    fn show_peek(&mut self, n: Note, ms: u32) {
        self.peek = Some(n);
        self.by = CY;
        self.go(Mode::Peek, 60.);
        self.after.push(After::PeekFor(ms));
    }

    // ---- mouse

    fn at(&self, x: f32, y: f32) -> Option<Act> {
        if self.on_disc(x, y) {
            return Some(Act::Seek);
        }
        self.hits.iter().rev().find(|(q, _)| q.has(x, y)).map(|(_, a)| a.clone())
    }

    /// Returns whether anything looks different now.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        match self.drag {
            Drag::Pull { x0, open, far } => {
                let dx = x0 - x;
                let far = far.max(dx.abs());
                self.drag = Drag::Pull { x0, open, far };
                if far < 4. {
                    return false;
                }
                self.by = y;
                if !open {
                    if self.mode == Mode::Peek {
                        self.go(Mode::Shut, 0.);
                    }
                    if dx > 80. {
                        self.drag = Drag::No;
                        self.after.push(After::Capture(false));
                        self.go(Mode::Open, 90.);
                        return true;
                    }
                    self.w.to = 10. + if dx > 0. { 92. * (1. - (-dx / 85.).exp()) } else { 0. };
                    self.o.to = 0.;
                } else {
                    self.w.to = PW + if dx > 0. { 22. * (1. - (-dx / 60.).exp()) } else { dx * 0.7 };
                    if dx < -74. {
                        self.drag = Drag::No;
                        self.after.push(After::Capture(false));
                        self.go(Mode::Shut, 0.);
                    }
                }
                true
            }
            Drag::Vol => {
                self.set_vol(x);
                true
            }
            Drag::Seek => {
                self.set_seek(x, y);
                true
            }
            Drag::Bright => {
                self.set_bright(x);
                true
            }
            Drag::No => {
                let now = self.at(x, y);
                if now == self.over {
                    return false;
                }
                self.over = now;
                self.aim();
                let on_pop = matches!(self.over, Some(Act::Pop | Act::Field | Act::Send | Act::OpenApp(_) | Act::Mute(_))) || matches!(self.over, Some(Act::Dismiss(i)) if self.pop == Some(i));
                match self.over {
                    Some(Act::Row(id)) if self.pop != Some(id) && !self.typing => {
                        self.want = Some(id);
                        self.after.push(After::HoverIn);
                    }
                    _ if on_pop => self.after.push(After::HoverStop),
                    Some(Act::Row(_)) => self.after.push(After::HoverStop),
                    _ => self.after.push(if self.pop.is_some() { After::HoverOut } else { After::HoverStop }),
                }
                true
            }
        }
    }
    pub fn mouse_gone(&mut self) -> bool {
        if self.drag != Drag::No {
            return false;
        }
        let was = self.over.take();
        self.aim();
        self.after.push(if self.pop.is_some() { After::HoverOut } else { After::HoverStop });
        was.is_some()
    }
    pub fn hover_in(&mut self) {
        if let Some(id) = self.want.take().filter(|id| self.over == Some(Act::Row(*id))) {
            self.open_pop(id);
        }
    }
    pub fn hover_out(&mut self) {
        if !self.typing {
            self.unpop();
        }
    }
    fn open_pop(&mut self, id: u32) {
        let Some(i) = self.notes.iter().position(|n| n.id == id) else { return };
        if self.pop == Some(id) {
            return;
        }
        self.unpop();
        self.pop_y = CY - PH / 2. + LIST + i as f32 * ROW - self.scroll + ROW / 2.;
        self.pop = Some(id);
        self.p.x = 0.;
        self.by = self.pop_y;
        self.b.v += 110.;
        self.aim();
    }
    pub fn unpop(&mut self) {
        self.draft = false;
        if self.typing {
            self.typing = false;
            self.after.push(After::HideField);
        }
        self.pop = None;
        self.p.rest();
        self.p.x = 0.;
        self.aim();
    }

    pub fn mouse_down(&mut self, x: f32, y: f32) {
        self.down = self.at(x, y);
        match self.down {
            Some(Act::Vol) => {
                self.drag = Drag::Vol;
                self.set_vol(x);
            }
            Some(Act::Bright) => {
                self.drag = Drag::Bright;
                self.set_bright(x);
            }
            Some(Act::Seek) => {
                self.drag = Drag::Seek;
                self.set_seek(x, y);
            }
            Some(Act::Grab | Act::Body | Act::Peek) if !self.draft => {
                self.unpop();
                self.by = y;
                self.drag = Drag::Pull { x0: x, open: self.mode == Mode::Open, far: 0. };
            }
            _ => return,
        }
        self.after.push(After::Capture(true));
    }

    /// Windows took the mouse away in the middle of a pull.
    pub fn let_go(&mut self) {
        if let Drag::Pull { open, .. } = std::mem::replace(&mut self.drag, Drag::No) {
            self.go(if open { Mode::Open } else { Mode::Shut }, 0.);
        }
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) {
        let drag = std::mem::replace(&mut self.drag, Drag::No);
        if drag != Drag::No {
            self.after.push(After::Capture(false));
        }
        match drag {
            Drag::Seek => {
                if let Some(s) = &self.song {
                    let _ = self.tx.send(Cmd::Media("seek", f64::from(s.at)));
                }
                return;
            }
            Drag::Vol | Drag::Bright => return,
            Drag::Pull { far, open, .. } => {
                if far >= 4. {
                    self.go(if open { Mode::Open } else { Mode::Shut }, 0.);
                } else if let (Some(Act::Peek), Some(n)) = (&self.down, self.peek.clone().filter(|n| n.id != 0)) {
                    self.open_note(&n);
                } else if self.down != Some(Act::Body) {
                    self.by = CY;
                    self.go(Mode::Open, 90.);
                }
                return;
            }
            Drag::No => {}
        }
        let hit = self.at(x, y);
        if hit.is_some() && hit == self.down {
            if let Some(a) = hit {
                self.act(a);
            }
        }
    }

    fn act(&mut self, a: Act) {
        let harmless = matches!(a, Act::Field | Act::Send | Act::Dismiss(_) | Act::Mute(_) | Act::Quiet);
        if self.draft && !harmless {
            return;
        }
        if self.typing && self.pop.is_none() && !harmless {
            self.unpop();
        }
        let media = |s: &Self, c| {
            let _ = s.tx.send(Cmd::Media(c, 0.));
        };
        match a {
            Act::Tab(t) => {
                self.unpop();
                self.tab = t;
                self.scroll = 0.;
                self.tabs.lift();
                let _ = self.tx.send(Cmd::Look(t));
            }
            Act::NextLook => {
                let i = LOOKS.iter().position(|l| l.0 == self.look).unwrap_or(0);
                let (look, name) = LOOKS[(i + 1) % LOOKS.len()];
                self.look = look;
                let _ = std::fs::write(look_file(), name);
            }
            Act::Dismiss(id) => self.drop_note(id),
            Act::Mute(app) => {
                if !self.muted.remove(&app) {
                    self.muted.insert(app);
                }
                let _ = std::fs::write(muted_file(), self.muted.iter().cloned().collect::<Vec<_>>().join("\n"));
            }
            Act::Row(id) | Act::OpenApp(id) => {
                if let Some(n) = self.notes.iter().find(|n| n.id == id).cloned() {
                    self.open_note(&n);
                }
            }
            Act::Pop if !self.typing => {
                if let Some(id) = self.pop {
                    self.act(Act::OpenApp(id));
                }
            }
            Act::Shot | Act::Record => {
                self.after.push(After::Snip(a == Act::Record));
                self.go(Mode::Shut, 0.);
            }
            Act::Town => self.wid.sky = widgets::Sky::Ask(""),
            Act::TodoDo(_) | Act::TodoDel(_) | Act::TodoClear | Act::Clip(_) | Act::ClipDel(_) | Act::ClipClear | Act::Press(_) | Act::Quit(_) | Act::Line(_) => self.tabs_act(a),
            Act::Month(_) | Act::Day(_) => {
                self.scroll = 0.;
                self.widgets_act(a);
            }
            Act::Field if !self.typing => {
                self.typing = true;
                self.after.push(After::ShowField);
            }
            Act::Send => self.after.push(After::TakeReply),
            Act::Clear => {
                self.notes.clear();
                self.unpop();
                let _ = self.tx.send(Cmd::Clear);
            }
            Act::Quiet => self.quiet = !self.quiet,
            Act::Toggle => {
                if let Some(s) = &mut self.song {
                    s.at = at_now(s, self.song_seen);
                    s.playing = !s.playing;
                    self.song_seen = Instant::now();
                }
                media(self, "toggle");
            }
            Act::Prev => media(self, "prev"),
            Act::Next => media(self, "next"),
            Act::Enable => self.after.push(After::Enable),
            Act::Settings => self.after.push(After::Settings),
            Act::Field | Act::Pop => {}
            a => self.widgets_act(a),
        }
        self.aim();
    }

    /// Shows the message in its own app.
    fn open_note(&mut self, n: &Note) {
        if n.aumid.is_empty() {
            // Windows did not say whose it is, so there is nothing to open.
            self.tab = Tab::Notes;
            return self.go(Mode::Open, 60.);
        }
        let _ = self.tx.send(Cmd::Open { app: n.app.clone(), aumid: n.aumid.clone(), who: n.who.clone() });
        self.drop_note(n.id);
        self.go(Mode::Shut, 0.);
    }

    fn drop_note(&mut self, id: u32) {
        self.notes.retain(|n| n.id != id);
        if self.pop == Some(id) {
            self.unpop();
        }
        let _ = self.tx.send(Cmd::Dismiss(id));
        self.scroll = self.scroll.min(self.most());
        self.aim();
    }

    pub fn reply(&mut self, text: &str) {
        let text = text.trim();
        if self.tab != Tab::Notes {
            if text.is_empty() {
                return;
            }
            match self.tab {
                Tab::Calendar => self.remind(text),
                Tab::Todo => self.add_todo(text),
                _ => {
                    self.unpop();
                    self.wid.sky = widgets::Sky::Looking;
                    let _ = self.tx.send(Cmd::Town(text.into()));
                    return;
                }
            }
            // Ready for the next one.
            self.draft = false;
            return self.after.push(After::EmptyField);
        }
        let Some(n) = self.pop.and_then(|id| self.notes.iter().find(|n| n.id == id)).cloned() else { return };
        if text.is_empty() {
            return;
        }
        let _ = self.tx.send(Cmd::Reply { app: n.app.clone(), aumid: n.aumid.clone(), who: n.who.clone(), text: text.into() });
        self.drop_note(n.id);
        self.go(Mode::Shut, 0.);
    }

    fn most(&self) -> f32 {
        match self.tab {
            Tab::Notes => (self.notes.len() as f32 * ROW - self.view()).max(0.),
            Tab::Calendar => self.calendar_most(),
            _ => self.tabs_most(),
        }
    }
    pub fn wheel(&mut self, by: f32) -> bool {
        if self.mode != Mode::Open || self.tab == Tab::Notes && self.typing {
            return false;
        }
        if self.tab == Tab::Notes {
            self.unpop();
        }
        let was = self.scroll;
        let row = match self.tab { Tab::Notes => ROW, Tab::Calendar => 24., Tab::Todo => 28., Tab::Clips => 64., Tab::Apps => 40., _ => 48. };
        self.scroll = (self.scroll - by * row).clamp(0., self.most());
        was != self.scroll
    }
    /// Whether the mouse is on the ring of sound of the round look.
    fn on_disc(&self, x: f32, y: f32) -> bool {
        let (cx, cy) = tabs::PLATE;
        let far = (x - cx - self.nudge()).hypot(y - cy);
        self.on_music() && self.look == Look::Record && self.song.is_some() && (72. ..tabs::PLATE_R + 2.).contains(&far)
    }
    fn set_vol(&mut self, x: f32) {
        let (x0, w) = self.tabs.vol_at;
        let x = x - self.nudge();
        self.vol = ((x - x0) / w).clamp(0., 1.);
        let _ = self.tx.send(Cmd::Volume(self.vol));
    }
    fn set_bright(&mut self, x: f32) {
        let (x0, w) = self.tabs.bright_at;
        let x = x - self.nudge();
        let k = ((x - x0) / w).clamp(0.01, 1.);
        self.tabs.states.bright = Some(k);
        let _ = self.tx.send(Cmd::Bright(k));
    }
    fn set_seek(&mut self, x: f32, y: f32) {
        let k = if self.look == Look::Record { tabs::along(x - tabs::PLATE.0 - self.nudge(), y - tabs::PLATE.1) } else { (x - L) / CW };
        if let Some(s) = &mut self.song {
            s.at = k.clamp(0., 1.) * s.len;
            self.song_seen = Instant::now();
        }
    }

    // ---- drawing

    /// How far the panel reaches from the edge, `dy` from its middle.
    fn ext(&self, dy: f32) -> f32 {
        let (o, h, w) = (self.o.x.clamp(0., 1.), self.h.x, self.w.x.max(0.));
        let (f, r) = if self.look == Look::Flow && self.mode == Mode::Open { ((w / 2.).min(40.), (w / 2.).min(44.).min(h)) } else if self.mode == Mode::Peek && self.look != Look::Glass { ((w / 2.).min(20.), (w / 2.).min(28.).min(h)) } else { ((w / 2.).min(20.), (w / 2.).min(24.).min(h)) };
        let d = h - dy.abs();
        let bell = if dy.abs() < 140. { w * (-(dy / if self.look == Look::Flow { 46. + w * 0.26 } else { 33. + w * 0.2 }).powi(2)).exp() } else { 0. };
        let q = if d > -f && d < 0. {
            f - (f * f - (d + f).powi(2)).max(0.).sqrt()
        } else if d >= 0. {
            if d < r { w - r + (r * r - (r - d).powi(2)).max(0.).sqrt() } else { w }
        } else {
            0.
        };
        (bell * (1. - o) + q * o + self.b.x * (-((dy + CY - self.by) / 46.).powi(2)).exp() * if d > 0. { 1. } else { 0. }).max(0.)
    }

    fn trace(&self, a: f32, b: f32, off: f32, step: f32) -> Vec<(f32, f32)> {
        let n = ((b - a) / step).ceil().max(1.) as i32;
        let mut v: Vec<(f32, f32)> = Vec::new();
        let mut ys: Vec<f32> = (0..=n).map(|i| a + (b - a) * i as f32 / n as f32).collect();
        // Both sides of the flat top and bottom, so they stay level.
        ys.extend([-1f32, 1.].iter().flat_map(|s| [s * (self.h.x - 0.01), s * (self.h.x + 0.01)]).filter(|y| *y > a && *y < b));
        ys.sort_by(f32::total_cmp);
        for dy in ys {
            let q = (W - self.ext(dy) + off, CY + dy);
            // Straight stretches need only their ends.
            if let [.., p, l] = v[..] {
                if (p.0 - l.0).abs() < 0.01 && (l.0 - q.0).abs() < 0.01 {
                    v.pop();
                }
            }
            v.push(q);
        }
        v
    }

    pub fn draw(&mut self, g: &mut Gfx) {
        let mut hits = Vec::new();
        let m = (self.h.x + 44.).max(if self.o.x < 0.98 { 140. } else { 0. }).min(CY);
        // Barely there, but enough for the mouse to find the edge.
        if self.mode == Mode::Shut {
            let q = r(W - 22., CY - self.h.x - 12., 22., self.h.x * 2. + 24.);
            g.fill(q, 0., C(0., 0., 0., 0.0045));
            hits.push((q, Act::Grab));
        }
        if self.drag != Drag::No {
            // Keeps the mouse while it is pulled across empty places.
            g.fill(r(0., 0., W, H), 0., C(0., 0., 0., 0.0045));
        }
        let whole = matches!(self.look, Look::Glass | Look::Flow);
        // A message slides out in the colour of its app.
        let own = self.peek.as_ref().filter(|n| self.mode == Mode::Peek && n.id != 0).map(|n| self.app_colour(n));
        if self.handled() {
            self.handle(g);
        } else if self.mode == Mode::Peek && self.look == Look::Float {
            let w = self.w.x - 8.;
            self.shape(g, &round_box(r(W - 6. - w, CY - 28., w, 56.), 28.), self.tint(g, own.map(|c| self.mixed(c))), own.map_or(self.rim(), |c| c.a(0.75)));
        } else if self.mode != Mode::Open || whole {
            let mut out = self.trace(-m, m, 0., 0.75);
            out.insert(0, (W + 2., CY - m));
            out.push((W + 2., CY + m));
            g.glass(&out, BEHIND, self.tint(g, own.map(|c| self.mixed(c))));
            // Where the curve has run out there is only the edge of the screen.
            out.retain(|p| p.0 < W - 0.4);
            g.line(&out, own.map_or(self.rim(), |c| c.a(0.75)), if own.is_some() { 1.5 } else { 1. });
        }

        let near = ((self.w.x / PW - 0.6) / 0.35).clamp(0., 1.);
        let body = r(W - self.w.x, CY - self.h.x, self.w.x, self.h.x * 2.);
        if self.mode == Mode::Open {
            let top = CY - PH / 2.;
            let round = self.look == Look::Record;
            hits.push((if round { r(W - PW - 26., top - 40., PW + 26., PH + 80.) } else { r(W - PW, top, PW, PH) }, Act::Body));
            // Loose pieces come in from the side as one.
            let away = if whole { 0. } else { (1. - self.w.x / PW).max(-0.1) * 420. };
            if near > 0. || !whole {
                g.fade = if whole { near } else { 1. };
                g.clip(if whole { body } else { r(0., 0., W, H) });
                g.shift(away);
                match self.look {
                    Look::Float => self.float(g, top),
                    Look::Record => self.sleeve(g, top),
                    _ => {}
                }
                self.tabs(g, top, &mut hits);
                let from = hits.len();
                g.shift(away + self.nudge());
                match self.tab {
                    Tab::Music if round => self.round_music(g, top, &mut hits),
                    Tab::Music => self.music(g, top, &mut hits),
                    Tab::Notes => self.list(g, top, &mut hits),
                    Tab::Clock => self.clock(g, top, &mut hits),
                    Tab::Calendar => self.calendar(g, top, &mut hits),
                    Tab::Todo => self.todo(g, top, &mut hits),
                    Tab::Clips => self.clips(g, top, &mut hits),
                    Tab::Controls => self.controls(g, top, &mut hits),
                    Tab::Apps => self.apps(g, top, &mut hits),
                }
                for h in &mut hits[from..] {
                    h.0.x += self.nudge();
                }
                g.shift(0.);
                g.unclip();
                g.fade = 1.;
            }
        }
        if self.mode == Mode::Peek {
            hits.push((body, Act::Peek));
            if let Some(n) = self.peek.clone() {
                g.fade = ((self.w.x / PEEK - 0.6) / 0.35).clamp(0., 1.);
                g.clip(body);
                let x = W - PEEK + if self.look == Look::Glass { 14. } else { 16. };
                self.badge(g, &n, r(x, CY - 16., 32., 32.));
                g.text(&n.who, r(x + 44., CY - 19., PEEK - 72., 20.), 14., true, Al::Left, C::WHITE);
                g.text(&n.text, r(x + 44., CY, PEEK - 72., 18.), 13., false, Al::Left, C::WHITE.a(0.7));
                g.unclip();
                g.fade = 1.;
            }
        }
        self.pieces(g);
        if self.pop.is_some() && self.mode == Mode::Open {
            self.popped(g, &mut hits);
        }
        self.hits = hits;
    }

    /// What lies over the blurred background.
    fn tint(&self, g: &Gfx, own: Option<C>) -> C {
        let a = if !g.has("glass") { 0.97 } else if own.is_some() { 0.84 } else if self.light { 0.70 } else { 0.72 };
        own.unwrap_or(self.base()).a(a)
    }
    fn rim(&self) -> C {
        if self.light { C(1., 1., 1., 0.88) } else { C::WHITE.a(0.29) }
    }
    /// How far the open tab stands from its usual place.
    fn nudge(&self) -> f32 {
        match self.look {
            Look::Record => -26.,
            Look::Float => -3.,
            _ => 0.,
        }
    }
    /// Whether the closed panel is a thing of its own, not a swelling of the edge.
    fn handled(&self) -> bool {
        self.mode == Mode::Shut && match self.look {
            Look::Glass => false,
            Look::Flow => self.w.x < 110.,
            _ => true,
        }
    }
    fn mixed(&self, c: C) -> C {
        let b = self.base();
        C(b.0 + (c.0 - b.0) * 0.3, b.1 + (c.1 - b.1) * 0.3, b.2 + (c.2 - b.2) * 0.3, 1.)
    }
    fn shape(&self, g: &Gfx, v: &[(f32, f32)], tint: C, rim: C) {
        g.glass(v, BEHIND, tint);
        let mut v = v.to_vec();
        v.extend_from_within(..1);
        g.line(&v, rim, 1.);
    }
    /// A loose piece of glass with its shadow.
    fn pane(&self, g: &Gfx, q: R, rad: f32) {
        for i in 1..=4 {
            let e = i as f32 * 2.;
            g.fill(r(q.x - e, q.y - e + 3., q.w + e * 2., q.h + e * 2.), rad + e, C(0., 0., 0., 0.045));
        }
        self.shape(g, &round_box(q, rad), self.tint(g, None), self.rim());
    }
    /// The closed panel of the looks that are made of loose things: a small
    /// record, or a pill beside the edge. Both come along when pulled.
    fn handle(&self, g: &mut Gfx) {
        let pull = ((self.w.x - 13.) / 92.).clamp(0., 1.);
        let n = self.notes.len().min(5);
        if self.look == Look::Flow {
            // A string along the edge that bends to the mouse.
            let half = 66f32;
            let at = |y: f32| {
                let near = 1. - (y / half).abs();
                let bend = (-((y - (self.by - CY).clamp(-40., 40.)) / 24.).powi(2)).exp() * near.min(0.5) * 2.;
                (W - 5. - (y * 0.105).sin() * 2.4 * near * (1. - pull * 0.6) - pull * 84. * bend, CY + y)
            };
            let strand = |a: f32, b: f32| (0..=40).map(|i| at(a + (b - a) * i as f32 / 40.)).collect::<Vec<_>>();
            g.line(&strand(-half, half), C(0., 0., 0., 0.28), 7.);
            g.line(&strand(-half, half), C::WHITE.a(if n == 0 { 0.8 } else { 0.35 }), 3.);
            let seg = half * 2. / n.max(1) as f32;
            for i in 0..n {
                let y = i as f32 * seg - half;
                g.line(&strand(y + 3., y + seg - 3.), self.app_colour(&self.notes[i]), 3.6);
            }
            return;
        }
        if self.look == Look::Float {
            let (w, h) = (8. + pull * 26., 60. + pull * 34.);
            let q = r(W - 5. - w - pull * 58., CY - h / 2., w, h);
            self.pane(g, q, w / 2.);
            let (x, all) = (q.x + w / 2., LINE + pull * 10.);
            let seg = (all + 4.) / n.max(1) as f32 - 4.;
            for i in 0..n.max(1) {
                let y = CY - all / 2. + i as f32 * (seg + 4.);
                g.line(&[(x, y + 1.), (x, y + seg - 1.)], self.notes.get(i).map_or(C::WHITE.a(0.75), |n| self.app_colour(n)), 3.);
            }
            return;
        }
        // The record rolls out of the edge.
        let rad = 23. + pull * 34.;
        let (cx, cy) = (W + rad * 0.42 - pull * 74., CY);
        g.dot(cx - 1., cy + 2., rad + 2., C(0., 0., 0., 0.2));
        g.dot(cx, cy, rad, VINYL);
        g.ring(r(cx - rad, cy - rad, rad * 2., rad * 2.), rad, C(1., 1., 1., 0.3), 1.);
        for k in [0.62, 0.78] {
            let q = rad * k;
            g.ring(r(cx - q, cy - q, q * 2., q * 2.), q, C(1., 1., 1., 0.1), 0.8);
        }
        if !g.label("art", cx, cy, rad * 0.42, -pull * 160.) {
            g.dot(cx, cy, rad * 0.42, self.accent);
        }
        // The messages stand along its rim.
        let (all, gap) = (84f32, 8f32);
        let seg = (all + gap) / n.max(1) as f32 - gap;
        for i in 0..n {
            let from = 180. + all / 2. - i as f32 * (seg + gap);
            let v: Vec<_> = (0..=6).map(|k| (from - seg * k as f32 / 6.).to_radians().sin_cos()).map(|(s, c)| (cx + c * (rad - 4.), cy + s * (rad - 4.))).collect();
            g.line(&v, self.app_colour(&self.notes[i]), 3.);
        }
    }
    fn float(&self, g: &Gfx, top: f32) {
        self.pane(g, r(W - 43., top, 38., PH), 19.);
        let (x, w) = (W - PW, PW - 48.);
        match self.tab {
            // Each message is a piece of its own.
            Tab::Notes if self.allowed => self.pane(g, r(x, top, w, 40.), 20.),
            Tab::Music if self.song.is_some() => {
                self.pane(g, r(x, top, w, 258.), 26.);
                self.pane(g, r(x, top + 264., w, PH - 264.), 22.);
            }
            _ => self.pane(g, r(x, top, w, PH), 26.),
        }
    }
    /// A card with the open tab, cut to fit the record beside it.
    fn sleeve(&self, g: &Gfx, top: f32) {
        let (x, rad) = (W - PW - 26., 26.);
        let side = |y: f32| W - 7. - out(y);
        let mut v = Vec::with_capacity(80);
        let mut arc = |cx: f32, cy: f32, q: f32, from: f32| v.extend((0..=10).map(|i| (from + i as f32 * 9.).to_radians().sin_cos()).map(|(s, c)| (cx + c * q, cy + s * q)));
        let (low, small) = (top + PH, 16.);
        arc(side(low - small) - small, low - small, small, 0.);
        arc(x + rad, low - rad, rad, 90.);
        arc(x + rad, top + rad, rad, 180.);
        arc(side(top + small) - small, top + small, small, 270.);
        v.extend((1..28).map(|i| top + small + (PH - small * 2.) * i as f32 / 28.).map(|y| (side(y), y)));
        for i in 1..=4 {
            let e = i as f32 * 2.;
            g.fill(r(x - e, top - e + 3., PW - 50. + e, PH + e * 2.), rad + e, C(0., 0., 0., 0.045));
        }
        self.shape(g, &v, self.tint(g, None), self.rim());
        // The record: only its left side comes out of the edge.
        let half = |k: f32| (0..=60).map(|i| (90. + i as f32 * 3.).to_radians().sin_cos()).map(|(s, c)| (W + c * OUT * k, CY + s * TALL * k)).collect::<Vec<_>>();
        g.shape(&half(1.), VINYL);
        g.line(&half(1.), C(1., 1., 1., 0.26), 1.);
        for k in [0.93, 0.86, 0.3, 0.22] {
            g.line(&half(k), C(1., 1., 1., 0.06), 0.8);
        }
    }
    /// Where the icon of each tab stands, the two for the camera last.
    fn icon_at(&self, i: usize, top: f32) -> (f32, f32) {
        let y = top + if i < 8 { 28. + i as f32 * 34. } else { 308. + (i - 8) as f32 * 34. };
        (W - match self.look {
            Look::Record => out(y) / 2. + 1.,
            Look::Float => 24.,
            _ => 23.,
        }, y)
    }

    /// The line itself: one piece for each waiting notification, which moves
    /// beside its own message when the panel is open.
    fn pieces(&mut self, g: &mut Gfx) {
        let k = if self.mode == Mode::Open { ((self.w.x - 20.) / (PW - 40.)).clamp(0., 1.) } else { 0. };
        let loose = self.mode == Mode::Open && matches!(self.look, Look::Record | Look::Float);
        let quiet = 1. - if loose || self.handled() { 1. } else if self.mode == Mode::Peek { ((self.w.x - 20.) / 100.).clamp(0., 1.) } else { 0. };
        let inset = (self.w.x.min(14.) / 2.) * (1. - k);
        let n = self.notes.len().min(5);
        if n == 0 {
            let p = self.trace(-LINE / 2., LINE / 2., inset, 2.);
            g.line(&p, C::WHITE.a(0.75 * (1. - k) * quiet), 3.);
            return;
        }
        // The line keeps its length; more messages make shorter pieces.
        let seg = (LINE + 4.) / n as f32 - 4.;
        let top = -PH / 2. + LIST - if self.tab == Tab::Notes { self.scroll } else { 0. };
        for i in 0..self.notes.len() {
            // Those after the fifth come out of the last piece as the panel opens.
            let a = -LINE / 2. + i.min(4) as f32 * (seg + 4.);
            let (ya, yb) = if self.tab == Tab::Notes { (top + i as f32 * ROW + 16., top + i as f32 * ROW + ROW - 16.) } else { (a, a + seg) };
            let seen = self.tab != Tab::Notes || (ya > -PH / 2. + LIST - 8. && yb < PH / 2. - 4.);
            let faint = if i < 5 { 1. - k } else { 0. };
            if i >= 5 && (!seen || self.tab != Tab::Notes || k == 0.) {
                continue;
            }
            let p = self.trace(a + (ya - a) * k, a + seg + (yb - a - seg) * k, inset, 2.);
            g.line(&p, self.app_colour(&self.notes[i]).a(quiet * if !seen { faint } else if i < 5 { 1. } else { k }), 3.);
        }
    }

    fn hot(&self, a: &Act) -> bool {
        self.over.as_ref() == Some(a)
    }
    /// An icon that can be pressed.
    #[allow(clippy::too_many_arguments)]
    fn button(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, d: &'static str, cx: f32, cy: f32, a: Act, on: bool, solid: bool) {
        let q = r(cx - 16., cy - 16., 32., 32.);
        let hot = self.hot(&a);
        if hot {
            g.fill(q, 8., C::WHITE.a(0.1));
        }
        g.icon(d, cx, cy, 18., if on { C::WHITE } else { C::WHITE.a(if hot { 1. } else { 0.74 }) }, solid);
        hits.push((q, a));
    }

    /// Everything there is stands along the edge; the name of the one the
    /// mouse is on, or that is open, is on top.
    fn tabs(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if self.look == Look::Glass {
            let rail = r(W - 43., top + 7., 40., PH - 14.);
            g.fill(rail, 13., if self.light { C(1., 1., 1., 0.43) } else { C(0., 0.035, 0.08, 0.23) });
            g.ring(rail, 13., C::WHITE.a(0.085), 1.);
        }
        // The record is black on a light screen too.
        let light = g.light;
        g.light &= self.look != Look::Record;
        if self.look != Look::Record {
            g.fill(r(W - 32., top + 287., 18., 1.), 0., C::WHITE.a(0.15));
        }
        let all = tabs::TABS.into_iter().map(|(t, d, n)| (Act::Tab(t), d, n)).chain([(Act::Shot, SHOT, "Screenshot"), (Act::Record, RECORD, "Record")]);
        let mut name = "";
        for (i, (a, d, n)) in all.enumerate() {
            let ((x, y), on) = (self.icon_at(i, top), a == Act::Tab(self.tab));
            if on && name.is_empty() || self.hot(&a) {
                name = n;
            }
            match self.look {
                Look::Glass if on => {
                    let selected = r(x - 15., y - 15., 30., 30.);
                    g.fill(selected, 9., self.accent.a(0.2));
                    g.ring(selected, 9., self.accent.a(0.29), 1.);
                    g.fill(r(x - 20., y - 7., 3., 14.), 1.5, self.accent);
                }
                Look::Flow if on => g.fill(r(W - 4., y - 13., 3., 26.), 1.5, self.accent),
                _ if on => g.dot(x, y, 15., self.accent),
                _ => {}
            }
            if on && !matches!(self.look, Look::Glass | Look::Flow) {
                g.icon(d, x, y, 18., INK, false);
                hits.push((r(x - 16., y - 16., 32., 32.), a));
            } else {
                self.button(g, hits, d, x, y, a, on, false);
            }
        }
        g.light = light;
        if self.flashing() {
            name = self.tabs.said.map_or("", |s| s.1);
        }
        g.text(name, r(L + self.nudge(), top + 12., 130., 24.), 16., true, Al::Left, C::WHITE);
    }

    fn badge(&self, g: &mut Gfx, n: &Note, q: R) {
        if n.id == 0 {
            g.fill(q, 8., self.accent);
            g.icon(BELL, q.x + q.w / 2., q.y + q.h / 2., 18., INK, false);
            return;
        }
        // The same for every message: who wrote, or their first letter, and
        // small in the corner whose app it came from.
        if !g.pic(&crate::photos::key(n), q, q.h / 2.) {
            g.fill(q, q.h / 2., self.app_colour(n));
            g.text(&initial(&n.who), q, q.h * 0.46, true, Al::Mid, INK);
        }
        let s = r(q.x + q.w - 12., q.y + q.h - 12., 15., 15.);
        g.fill(r(s.x - 1.5, s.y - 1.5, 18., 18.), 5.5, self.card().a(2.));
        if !g.pic(n.logo(), s, 4.) {
            g.fill(s, 4., self.app_colour(n));
            g.text(&initial(&n.app), s, 10., true, Al::Mid, INK);
        }
    }
    fn list(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if !self.allowed {
            let (t, b, a) = if self.packaged { ("Allow EdgeLight to read notifications in Windows settings.", "Open Windows settings", Act::Settings) } else { ("Enable notification access to see Windows alerts here.", "Turn on notifications", Act::Enable) };
            g.para(t, r(L, top + LIST + 4., CW, 80.), 13., C::WHITE.a(0.75));
            let q = r(L, top + 134., CW, 36.);
            g.fill(q, 10., self.accent.a(if self.hot(&a) { 1. } else { 0.85 }));
            g.text(b, q, 13., true, Al::Mid, INK);
            hits.push((q, a));
            return;
        }
        let x = RIGHT - 60.;
        self.button(g, hits, OFF, x, top + 24., Act::Quiet, self.quiet, false);
        if self.quiet {
            g.dot(x + 10., top + 14., 3., self.accent);
        }
        if self.notes.is_empty() {
            g.text("No new notifications", r(L, top + LIST + 2., CW, 24.), 13., false, Al::Left, C::WHITE.a(0.65));
            return;
        }
        let q = r(RIGHT - 40., top + 8., 40., 32.);
        g.text("Clear", q, 13., false, Al::Right, C::WHITE.a(if self.hot(&Act::Clear) { 1. } else { 0.65 }));
        hits.push((q, Act::Clear));
        let view = r(W - PW, top + LIST, RIGHT + 6. - (W - PW), self.view());
        g.clip(view);
        let now = now_ms();
        for (i, n) in self.notes.clone().iter().enumerate() {
            let y = top + LIST + i as f32 * ROW - self.scroll;
            if y + ROW <= view.y || y >= view.y + view.h {
                continue;
            }
            let tile = r(L - 6., y + 2., CW + 11., ROW - 4.);
            let active = self.hot(&Act::Row(n.id)) || self.pop == Some(n.id);
            let rad = if self.look == Look::Float { 23. } else { 10. };
            match self.look {
                Look::Float => self.pane(g, tile, rad),
                Look::Glass => g.fill(tile, rad, if self.light { C(1., 1., 1., 0.39) } else { C::WHITE.a(0.055) }),
                _ => {}
            }
            if active {
                g.fill(tile, rad, self.accent.a(0.16));
                g.ring(tile, rad, self.accent.a(0.36), 1.);
            }
            let dim = if self.muted.contains(&n.app) { 0.55 } else { 1. };
            self.badge(g, n, r(L, y + 11., 30., 30.));
            g.text(&n.who, r(L + 40., y + 7., CW - 40. - 44., 20.), 13., true, Al::Left, C::WHITE.a(dim));
            g.text(if n.text.is_empty() { &n.app } else { &n.text }, r(L + 40., y + 26., CW - 40., 17.), 12., false, Al::Left, C::WHITE.a(0.78 * dim));
            g.text(&ago(now - n.ms), r(RIGHT - 40., y + 7., 40., 20.), 11., false, Al::Right, C::WHITE.a(0.7));
            let top_y = y.max(view.y);
            hits.push((r(W - PW, top_y, view.w, (y + ROW).min(view.y + view.h) - top_y), Act::Row(n.id)));
        }
        g.unclip();
    }

    fn popped(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let Some(n) = self.pop.and_then(|id| self.notes.iter().find(|n| n.id == id)).cloned() else { return };
        // The card of the round look reaches further out.
        let left = if self.look == Look::Record { POP_X - 20. } else { POP_X };
        let (x, wide) = (left + 14., POP_W - 28.);
        let mut words = if n.text.is_empty() { n.app.clone() } else { n.text.clone() };
        while g.measure(&words, 15., wide) > 197. {
            words = words.chars().take(words.chars().count() - 12).collect::<String>() + "…";
        }
        let th = g.measure(&words, 15., wide).max(22.);
        let h = 16. + 32. + 12. + th + 14. + 40. + 16.;
        let y = (self.pop_y - 32.).min(H - h - 8.).max(8.);
        let slide = 16. * (1. - self.p.x);
        g.fade = self.p.x.clamp(0., 1.);
        let q = r(left + slide, y, POP_W, h);
        for i in 1..=6 {
            let e = i as f32 * 2.5;
            g.fill(r(q.x - e, q.y - e + 4., q.w + e, q.h + e * 2.), 16. + e, C(0., 0., 0., 0.05));
        }
        g.fill(q, 16., self.card());
        hits.push((r(left, y, POP_W, h), Act::Pop));
        let x = x + slide;
        let c = self.app_colour(&n);
        g.fill(r(q.x, y + 20., 3., 24.), 1.5, c);
        g.ring(q, 16., c.a(0.45), 1.);
        self.badge(g, &n, r(x, y + 16., 32., 32.));
        g.text(&n.who, r(x + 44., y + 13., wide - 44. - 78., 20.), 15., true, Al::Left, C::WHITE);
        let when = match ago(now_ms() - n.ms).as_str() { "now" => "now".into(), t => format!("{t} ago") };
        g.text(&format!("{}, {when}", n.app), r(x + 44., y + 33., wide - 44. - 78., 18.), 13., false, Al::Left, C::WHITE.a(0.65));
        let end = x + wide;
        let on = self.muted.contains(&n.app);
        self.button(g, hits, OFF, end - 56., y + 32., Act::Mute(n.app.clone()), on, false);
        if on {
            g.dot(end - 46., y + 22., 3., self.accent);
        }
        self.button(g, hits, X, end - 16., y + 32., Act::Dismiss(n.id), false, false);
        g.clip(r(x, y + 60., wide, th));
        g.para(&words, r(x, y + 60., wide, 400.), 15., C::WHITE.a(0.92));
        g.unclip();
        let f = r(x, y + 60. + th + 14., wide, 40.);
        let one: String = n.who.split_whitespace().next().unwrap_or("them").chars().take(18).collect();
        self.entry(g, hits, f, &format!("Reply to {one}"));
        self.field = r(left + 14. + 10., f.y + 6., wide - 10. - 42., 28.);
        g.fade = 1.;
    }

    /// The box to type in; the real one is laid over it.
    fn entry(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, f: R, hint: &str) {
        let c = field(self.light);
        g.fill(f, 10., C(f32::from(c.0) / 255., f32::from(c.1) / 255., f32::from(c.2) / 255., 1.));
        if self.typing {
            g.ring(r(f.x + 0.75, f.y + 0.75, f.w - 1.5, f.h - 1.5), 9.5, self.accent, 1.5);
        } else {
            g.ring(f, 10., C::WHITE.a(0.14), 1.);
            g.text(hint, r(f.x + 11., f.y, f.w - 48., f.h), 13., false, Al::Left, C::WHITE.a(0.72));
        }
        hits.push((f, Act::Field));
        let s = r(f.x + f.w - f.h + 5., f.y + 5., f.h - 10., f.h - 10.);
        g.fill(s, 6., if self.typing { self.accent } else { C::WHITE.a(0.1) });
        g.icon(UP, s.x + s.w / 2., s.y + s.h / 2., 16., if self.typing { INK } else { C::WHITE.a(0.6) }, false);
        hits.push((s, Act::Send));
    }

    /// How often something on view moves on by itself, in ms, or 0.
    pub fn ticking(&self) -> u32 {
        match self.tab {
            _ if self.mode != Mode::Open => 0,
            _ if self.flashing() => 300,
            Tab::Music if self.song.as_ref().is_some_and(|s| s.playing) => 80,
            Tab::Clock => self.widgets_tick(),
            Tab::Calendar | Tab::Controls => 5000,
            _ => 0,
        }
    }
    pub fn peek_over(&mut self) {
        if self.mode == Mode::Peek && self.drag == Drag::No {
            self.go(Mode::Shut, 0.);
        }
    }
}

const VINYL: C = C(0.065, 0.062, 0.07, 1.);
/// How far the record with the icons comes out at this height.
fn out(y: f32) -> f32 {
    OUT * (1. - ((y - CY) / TALL).powi(2)).max(0.).sqrt()
}
fn round_box(q: R, rad: f32) -> Vec<(f32, f32)> {
    let rad = rad.min(q.w / 2.).min(q.h / 2.);
    let mut v = Vec::with_capacity(52);
    for (cx, cy, from) in [(q.x + q.w - rad, q.y + q.h - rad, 0f32), (q.x + rad, q.y + q.h - rad, 90.), (q.x + rad, q.y + rad, 180.), (q.x + q.w - rad, q.y + rad, 270.)] {
        v.extend((0..=12).map(|i| (from + i as f32 * 7.5).to_radians().sin_cos()).map(|(s, c)| (cx + c * rad, cy + s * rad)));
    }
    v
}
fn look_file() -> std::path::PathBuf {
    crate::data_dir().join("look.txt")
}
fn muted_file() -> std::path::PathBuf {
    crate::data_dir().join("muted.txt")
}

fn initial(s: &str) -> String {
    s.chars().find(|c| c.is_alphanumeric()).into_iter().flat_map(char::to_uppercase).collect()
}
fn at_now(s: &Song, seen: Instant) -> f32 {
    (s.at + if s.playing { seen.elapsed().as_secs_f32() } else { 0. }).min(s.len.max(0.))
}
fn clock(s: f32) -> String {
    let s = s as u32;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
pub fn ago(ms: i64) -> String {
    match ms / 60_000 {
        ..=0 => "now".into(),
        m @ 1..=59 => format!("{m}m"),
        m @ 60..=1439 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32) -> Note {
        Note { id, app: "Discord".into(), aumid: "d".into(), site: String::new(), who: format!("Person {id}"), text: "hi".into(), ms: 0 }
    }
    fn open() -> (App, Gfx, std::sync::mpsc::Receiver<Cmd>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
        a.hear(Msg::Notes(Some(vec![note(1), note(2)])), &mut g);
        a.go(Mode::Open, 0.);
        a.open_pop(2);
        a.act(Act::Field);
        (a, g, rx)
    }

    #[test]
    fn a_draft_survives_everything_but_its_own_buttons() {
        let (mut a, mut g, _rx) = open();
        a.draft = true;
        a.go(Mode::Shut, 0.);
        a.hits = vec![(R { x: 0., y: 0., w: W, h: H }, Act::Body)];
        a.mouse_down(9., 9.);
        for x in [Act::Tab(Tab::Music), Act::Row(1), Act::Clear, Act::OpenApp(2), Act::Pop, Act::Shot] {
            a.act(x);
        }
        a.hear(Msg::Replied { app: "Discord".into(), who: "x".into(), typed: true, copied: true }, &mut g);
        a.hear(Msg::Notes(Some(vec![note(1), note(3)])), &mut g);
        a.hear(Msg::Notes(None), &mut g);
        assert!(a.mode == Mode::Open && a.typing && a.pop == Some(2) && a.notes == [note(2)]);
        a.reply("ok");
        // Closed, and now it tells what waited.
        assert!(a.mode == Mode::Peek && a.later.is_empty() && !a.typing && !a.draft && a.notes.is_empty());
    }
    #[test]
    fn a_tap_on_a_message_opens_it() {
        let opened = |rx: &std::sync::mpsc::Receiver<Cmd>| rx.try_iter().filter_map(|c| match c { Cmd::Open { who, .. } => Some(who), _ => None }).collect::<Vec<_>>();
        let (mut a, mut g, rx) = open();
        a.unpop();
        a.act(Act::Row(1));
        assert!(opened(&rx) == ["Person 1"] && a.mode == Mode::Shut);
        // The one that slides out by itself
        a.hear(Msg::Notes(Some(vec![note(7), note(2)])), &mut g);
        assert!(a.mode == Mode::Peek);
        a.hits = vec![(R { x: 0., y: 0., w: W, h: H }, Act::Peek)];
        a.mouse_down(9., 9.);
        a.mouse_up(9., 9.);
        assert!(opened(&rx) == ["Person 7"] && a.mode == Mode::Shut);
        // Edge light's own news only opens the panel.
        a.say("x", "y", 1);
        a.mouse_down(9., 9.);
        a.mouse_up(9., 9.);
        assert!(opened(&rx).is_empty() && a.mode == Mode::Open);
    }
    #[test]
    fn news_does_not_snap_a_pull_back() {
        let (mut a, _g, _rx) = open();
        a.go(Mode::Shut, 0.);
        a.drag = Drag::Pull { x0: W - 5., open: false, far: 0. };
        a.mouse_move(W - 55., CY);
        let to = a.w.to;
        assert!(to > 40.);
        a.aim();
        assert_eq!(a.w.to, to);
    }
    #[test]
    fn without_a_draft_the_panel_closes() {
        let (mut a, mut g, _rx) = open();
        a.hear(Msg::Notes(Some(vec![note(1)])), &mut g);
        assert!(a.pop.is_none() && !a.typing);
        a.go(Mode::Shut, 0.);
        assert!(a.mode == Mode::Shut);
    }
    #[test]
    fn news_does_not_move_the_song_under_the_mouse() {
        let (mut a, mut g, _rx) = open();
        let song = |at| Msg::Song(Some(Song { title: "t".into(), artist: String::new(), len: 200., at, playing: true }));
        a.hear(song(10.), &mut g);
        a.drag = Drag::Seek;
        a.set_seek(RIGHT, 0.);
        a.hear(song(11.), &mut g);
        assert_eq!(a.song.as_ref().unwrap().at, 200.);
        a.drag = Drag::No;
        a.hear(song(12.), &mut g);
        assert_eq!(a.song.as_ref().unwrap().at, 12.);
    }
    #[test]
    fn a_held_mouse_does_not_keep_drawing() {
        let (mut a, _g, _rx) = open();
        a.unpop();
        for _ in 0..400 {
            a.step(0.04);
        }
        a.drag = Drag::Pull { x0: 0., open: true, far: 0. };
        assert!(!a.moving());
        a.let_go();
        assert!(a.drag == Drag::No && a.mode == Mode::Open);
    }
}
