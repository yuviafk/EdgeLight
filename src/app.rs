//! What the panel shows and how it moves. Knows nothing about windows.
mod call;
mod music;
mod notch;
pub use notch::{NH, NW};
mod plan;
pub use plan::{Key, Plan, KEYS};
mod seek;
mod strip;
mod style;
mod tabs;
pub use tabs::Clip;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;
use std::time::Instant;

use crate::discord::Call;
use crate::files::{Item, Over};
use crate::gfx::*;
use crate::icons::*;
use crate::worker::{now_ms, Cmd, Msg, Note, Song};
pub use widgets::Sky;

pub const W: f32 = 620.;
pub const H: f32 = 564.;
pub const PW: f32 = 328.;
pub const PH: f32 = 480.;
const L: f32 = W - PW + 18.;
/// Where the open tab ends and the column of icons begins.
const RIGHT: f32 = W - 54.;
const CW: f32 = RIGHT - L;
const ROW: f32 = 52.;
const LIST: f32 = 56.;
/// The message pointed at stands beside the panel.
const POP_W: f32 = 270.;
const POP_X: f32 = W - PW - 6. - POP_W;
const PEEK: f32 = 312.;
/// Marks the small pop-up about somebody's microphone or sound in a call.
const VOICE: &str = "voice";
/// How long the coloured line is on the closed panel.
const LINE: f32 = 38.;
const CY: f32 = H / 2.;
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
    /// How loud each app is. Only the notch has this page and the next.
    Mixer,
    /// What has no icon of its own in the notch.
    More,
    /// One box that finds everything, and where everything is arranged.
    Search,
    Plan,
}
/// How the open panel looks. All of them hold the same things.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    /// Black, from the middle of the top edge.
    Notch,
    Glass,
    /// One shape that flows out of the edge.
    Flow,
    /// A record beside the open tab, with the icons on it.
    Record,
    /// Loose rounded pieces.
    Float,
}
pub const LOOKS: [(Look, &str); 5] = [(Look::Notch, "Notch"), (Look::Glass, "Glass"), (Look::Flow, "Flow"), (Look::Record, "Record"), (Look::Float, "Float")];
/// How far the record with the icons comes out of the edge, and how much higher
/// than the panel it is.
const OUT: f32 = 64.;
const TALL: f32 = 32.;
/// The part of the screen whose colours are taken: all looks fit in it.
pub const GW: f32 = 420.;
pub const GH: f32 = 552.;
const BEHIND: R = R { x: W - GW, y: CY - GH / 2., w: GW, h: GH };

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Styling(bool),
    Theme(style::Theme),
    Shape(Look),
    Accent(usize),
    Flag(usize),
    Cover,
    Blur,
    /// Whether the song's words fill the panel, and to follow the song again.
    Words(bool),
    Follow,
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
    Reset,
    /// The call's page.
    Calling(bool),
    /// Discord goes to the channel, where the names are.
    CallShow,
    /// The next of everything that plays.
    Source,
    CallMute,
    CallDeaf,
    CallLeave,
    CallOpen,
    CallVol,
    Switch(usize),
    /// What else can be done with this row.
    More(usize),
    Fold,
    TodoFocus(usize),
    Shelf(bool),
    Grid(bool),
    File(usize),
    FileDel(usize),
    TimerPick,
    Hours,
    Ahead,
    Focusing(bool),
    /// A break instead of focus.
    Rest(bool),
    FocusMin(u32),
    FocusGo,
    FocusAgain,
    FocusOff,
    FocusTask,
    Silent,
    /// Another page of the clock in the notch.
    Turn(notch::Face),
    /// The whole month instead of a week.
    MonthView,
    /// No words, two lines, or all of them.
    Words3,
    Files,
    Level(usize),
    /// What was found, and the folder it is in.
    Hit(usize),
    HitFolder(usize),
    /// Where the notch stands, the order of the icons, and the keys.
    Spot,
    Sort(plan::Item),
    Show(plan::Item),
    First(plan::Item),
    Last(plan::Item),
    Key(usize),
    Refresh,
    Restart,
    PlanReset,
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
    /// The mouse waits at the edge.
    NearIn,
    HoverOut,
    HoverStop,
    /// It stands somewhere else now.
    Place,
    /// Make the glass again from what was behind it.
    Frost,
    Refresh,
    Restart,
    Enable,
    Settings,
    /// Start a screenshot, or a recording.
    Snip(bool),
    Ring,
    Copy(Clip),
    EmptyField,
    /// Open a page or another program.
    Visit(&'static str),
    /// The person drags this file out.
    HandOut(std::path::PathBuf),
    /// Other keys were chosen, and one is being chosen.
    Keys,
    Listen,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    No,
    Pull { x0: f32, open: bool, far: f32 },
    Seek,
    Vol,
    Bright,
    Cover,
    Blur,
    CallVol,
    Level(usize),
    Spot,
    Sort(plan::Item),
}

#[derive(Clone, Copy, Default)]
pub struct Sp {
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
    /// The colour of the cover, as a hue and how strong; none for a grey one.
    cover: Option<(f32, f32)>,
    /// The music's colour: from, to, and since when it changes.
    amb: (C, C, Instant),
    art_at: Instant,
    pub style: style::Style,
    /// Where the lines for the glass, the blur and the call were drawn.
    slide_at: [(f32, f32); 3],
    /// The page where the style is chosen is open.
    styling: bool,
    pub call: Option<Call>,
    /// Everything that plays, by its id and name, and which one is shown.
    sources: (Vec<(String, String)>, usize),
    /// The page of the call is open instead of the programs.
    calling: bool,
    /// The worker listens to the sound for the page of the call.
    hearing: bool,
    /// What the running programs are searched for.
    pub find: String,
    more: Option<usize>,
    folded: bool,
    /// The page for one task at a time is open instead of the clock.
    focusing: bool,
    /// Files instead of what was copied, and as pictures instead of rows.
    shelf: bool,
    grid: bool,
    files: Vec<Item>,
    thumbed: bool,
    hover_file: bool,
    down_at: (f32, f32),
    /// How far the open tab can be scrolled.
    reach: f32,
    /// The colour of boxes to type in: the glass, a little lighter.
    pub paper: C,
    /// The song's words fill the panel.
    big: bool,
    /// Windows asks for little movement.
    pub still: bool,
    /// The tab that goes, how far it was scrolled, which way, and since when.
    was: Option<(Tab, f32, f32, Instant)>,
    /// What the mouse is on since when, and what it was on before.
    over_at: Instant,
    left: Option<Act>,
    /// Where each message stands on its way to its place, and since when it is there.
    rows: HashMap<u32, (f32, Instant)>,
    rows_at: Instant,
    /// Messages are still moving.
    sliding: bool,
    /// Goes up each time the glass is made.
    pub glass: u32,
    /// What is behind is light, so the panel is too.
    pub light: bool,
    colours: HashMap<String, C>,
    muted: HashSet<String>,
    /// Who was just muted or deafened, what stood there before, and since when;
    /// and since when your microphone and headphones are as they are.
    signs: HashMap<String, (Option<&'static str>, Instant)>,
    sound_at: [Instant; 2],
    quiet: bool,
    known: Option<HashSet<u32>>,
    /// When the pop-up came out.
    peek_at: Instant,
    peek: Option<Note>,
    /// News that waits until it can be seen.
    later: Vec<(Note, u32)>,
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
    pub down: Option<Act>,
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
    pub no: notch::Notch,
    /// Something is said at the top right of the notch.
    told: bool,
    /// Who talks in the call right now.
    talking: Vec<String>,
    pub plan: plan::Plan,
    /// Which shortcut waits for its keys, and which belong to another program.
    pub catching: Option<usize>,
    taken: [bool; 4],
    /// Where the small screen and the rows were drawn.
    spot_at: R,
    sort_at: Vec<(plan::Item, f32)>,
    sort_view: (f32, f32),
    sorting: plan::Sorting,
    hunt: seek::Hunt,
    hunt_view: f32,
    absent: strip::Absence,
    /// The line over a game, and since when it is there.
    sung: (String, Instant),
    /// Whom or what the words in the box are for, to have them again later.
    pub field_of: i64,
}

impl App {
    pub fn new(tx: Sender<Cmd>, packaged: bool) -> Self {
        let s = |x| Sp { x, v: 0., to: x };
        let mut a = Self {
            tx, amb: (C(0.8, 0.82, 0.86, 1.), C(0.8, 0.82, 0.86, 1.), Instant::now()), art_at: Instant::now(), style: style::Style::load(), slide_at: [(0., 1.); 3], styling: false, call: None, sources: (vec![], 0), calling: false, hearing: false, find: String::new(), more: None, folded: false, focusing: false, shelf: false, grid: false, files: files(), thumbed: false, hover_file: false, down_at: (0., 0.), reach: 0., paper: C(0.13, 0.19, 0.28, 1.), big: false, still: false, was: None, over_at: Instant::now(), left: None, rows: HashMap::new(), rows_at: Instant::now(), sliding: false, glass: 0,
            look: first_look(), mode: Mode::Shut, tab: Tab::Notes, notes: vec![], allowed: false, packaged, song: None, song_seen: Instant::now(), vol: 0.5,
            accent: hsv(205., 0.42, 1.), cover: None, light: false, colours: HashMap::new(), signs: HashMap::new(), sound_at: [Instant::now(); 2], muted: std::fs::read_to_string(muted_file()).unwrap_or_default().lines().map(String::from).collect(), quiet: false, known: None, peek: None, later: vec![], hidden: false, tabs: tabs::Tabs::new(), wid: widgets::Widgets::new(),
            w: s(0.), h: s(30.), o: s(1.), b: s(0.), p: s(0.), by: CY, hits: vec![], over: None, down: None, drag: Drag::No, pop: None, pop_y: CY, want: None,
            field: R::default(), peek_at: Instant::now(), typing: false, draft: false, scroll: 0., after: vec![], no: notch::Notch::new(), told: false, talking: vec![], field_of: 0, plan: plan::Plan::load(), catching: None, taken: [false; 4], spot_at: R::default(), sort_at: vec![], sort_view: (0., 0.), sorting: plan::Sorting::default(), hunt: seek::Hunt::default(), hunt_view: 200., absent: strip::Absence::default(), sung: (String::new(), Instant::now()),
        };
        if a.notched() {
            a.dark();
        }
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
        self.accent = match self.style.hue() {
            Some((_, s)) if s == 0. && !self.light => C(0.9, 0.92, 0.95, 1.),
            Some((h, s)) => self.lit(h, s),
            None if s < 0.12 => self.lit(212., 0.3),
            None => self.lit(h, s.clamp(0.28, 0.44)),
        };
        self.relight();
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
    /// Goes over to the colour of the cover.
    fn relight(&mut self) {
        let to = match (self.cover, self.song.is_some() && self.style.on[0]) {
            (_, false) => self.accent,
            (Some((h, s)), _) => self.lit(h, (s * 0.8).clamp(0.24, 0.46)),
            // A grey or missing cover has a quiet silver.
            (None, _) => if self.light { C(0.3, 0.33, 0.38, 1.) } else { C(0.82, 0.84, 0.88, 1.) },
        };
        if to != self.amb.1 {
            self.amb = (self.mood(), to, Instant::now());
        }
    }
    /// The colour of the music right now.
    fn mood(&self) -> C {
        self.amb.0.mix(self.amb.1, ease(self.amb.2, 0.65))
    }
    /// The same, some degrees further around the circle of colours.
    fn mood_by(&self, deg: f32) -> C {
        spun(self.mood(), deg, 1., None)
    }
    /// And bright enough for the black record.
    fn on_black(&self, deg: f32) -> C {
        let k = if self.light { 0.62 } else { 1. };
        spun(self.mood(), deg, k, self.light.then_some(1.))
    }
    /// A white with a little lamp light in it, for what stands out.
    fn warmth(&self) -> C {
        if self.light { C::WHITE } else { C(1., 0.95, 0.865, 1.) }
    }
    fn calm(&self) -> bool {
        self.still || !self.style.on[3]
    }
    /// How much the mouse is on something, 0 to 1. It comes and goes softly.
    fn warm(&self, a: &Act) -> f32 {
        let k = if self.calm() { 1. } else { ease(self.over_at, 0.12) };
        if self.hot(a) { k } else if self.left.as_ref() == Some(a) { 1. - k } else { 0. }
    }
    fn pressed(&self, a: &Act) -> f32 {
        if self.hot(a) && self.down.as_ref() == Some(a) { 1. } else { 0. }
    }
    fn sliding(&self, a: &Act) -> bool {
        matches!((self.drag, a), (Drag::Vol, Act::Vol) | (Drag::Bright, Act::Bright) | (Drag::Cover, Act::Cover) | (Drag::Blur, Act::Blur) | (Drag::CallVol, Act::CallVol)) || matches!((self.drag, a), (Drag::Level(i), Act::Level(j)) if i == *j)
    }
    /// The colours of the notch, which do not depend on what is behind.
    pub fn dark(&mut self) {
        self.light = false;
        self.paper = C(0.11, 0.117, 0.13, 1.);
        self.accent = match self.style.hue() {
            Some((h, s)) => hsv(h, s, 1.),
            None => C(0.9, 0.92, 0.95, 1.),
        };
        self.relight();
    }
    /// Nothing but the line shows, so what is behind can be seen.
    pub fn slim(&self) -> bool {
        !self.notched() && self.mode == Mode::Shut && self.w.x < 17. || self.under()
    }
    fn base(&self) -> C {
        self.style.base(self.light)
    }
    fn card(&self) -> C {
        self.base().mix(self.paper, 0.7).a(0.985)
    }
    /// The colour of an app is the one it is known by, else that of its icon.
    fn app_colour(&self, n: &Note) -> C {
        let c = tabs::brand(&n.app).map(tabs::seen).or_else(|| self.colours.get(n.logo()).copied()).unwrap_or(C(0.8, 0.8, 0.84, 1.));
        let k = if self.light && c.0.min(c.1).min(c.2) > 0.55 { 0.62 } else { 1. };
        C(c.0 * k, c.1 * k, c.2 * k, 1.)
    }

    // ---- movement

    /// The page of a call is on view.
    fn on_call(&self) -> bool {
        self.mode == Mode::Open && self.tab == Tab::Apps && self.calling && self.call.is_some()
    }
    fn on_music(&self) -> bool {
        self.mode == Mode::Open && self.tab == Tab::Music
    }
    fn top(&self) -> f32 {
        CY - self.h.x
    }
    fn low(&self) -> f32 {
        CY + self.h.x
    }
    /// The mouse waits at the edge, so it shows the essentials without a message.
    fn glancing(&self) -> bool {
        self.mode == Mode::Peek && self.peek.is_none()
    }
    /// Remembers what was open, so it can go while the next comes.
    fn switch(&mut self, t: Tab) {
        let at = |t| tabs::TABS.iter().position(|x| x.0 == t).unwrap_or(0);
        self.was = Some((self.tab, self.scroll, if at(t) < at(self.tab) { -1. } else { 1. }, Instant::now()));
        self.tab = t;
        self.more = None;
        self.find.clear();
        self.catching = None;
    }
    /// Something changes by the clock instead of a spring.
    fn fading(&self) -> bool {
        let young = |t: Instant, s: f32| t.elapsed().as_secs_f32() < s + 0.03;
        !self.calm() && (young(self.over_at, 0.12) || self.mode != Mode::Shut && (self.was.is_some_and(|w| young(w.3, 0.2)) || self.sliding || self.tab == Tab::Music && (young(self.amb.2, 0.65) || young(self.art_at, 0.4))))
    }
    /// Sets where everything is heading for the present state.
    fn aim(&mut self) {
        let near = matches!(self.over, Some(Act::Grab));
        let hear = self.on_call() && !self.notched();
        if hear != self.hearing {
            self.hearing = hear;
            let _ = self.tx.send(Cmd::Hear(hear));
        }
        if self.notched() {
            self.p.rest();
            return self.notch_aim();
        }
        let (w, h) = match self.mode {
            Mode::Shut => (if near { 16. } else { 13. }, 40.),
            Mode::Peek => (self.peek_wide(), self.peek_half()),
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

    fn room(&self) -> f32 {
        (self.notes.len() as f32 * ROW).min(PH - LIST - 12.)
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
                let (n, ms) = self.later.remove(0);
                // More of the call is waiting, so this one is short.
                let more = n.app == "Discord" && n.id == 0 && self.later.first().is_some_and(|l| l.0.app == "Discord" && l.0.id == 0);
                let n_voice = n.site == VOICE;
                return self.show_peek(n, if more { ms.min(if n_voice { 600 } else { 1500 }) } else { ms });
            }
        }
        if m == Mode::Open && self.mode != m {
            self.tabs.lift();
            self.was = None;
            self.to_today();
        }
        if (m == Mode::Open) != (self.mode == Mode::Open) {
            let _ = self.tx.send(Cmd::Shown(m == Mode::Open));
            let _ = self.tx.send(Cmd::Look(self.tab));
        }
        if m != Mode::Open {
            self.catching = None;
        }
        self.mode = m;
        self.no.leaving = false;
        self.no.key = None;
        self.go_back(m);
        self.b.v += if self.calm() { 0. } else { kick };
        self.aim();
    }

    pub fn moving(&self) -> bool {
        if self.under() {
            return self.strip_moving();
        }
        if self.sorting.moving && self.mode == Mode::Open && self.tab == Tab::Plan {
            return true;
        }
        if self.notched() {
            return self.notch_busy() || self.fading() || self.on_music() && (self.style.on[5] && self.tabs.arm.busy(0.12) || self.tabs.at.busy(0.3));
        }
        self.w.busy(0.2) || self.h.busy(0.2) || self.o.busy(0.01) || self.b.busy(0.2) || self.p.busy(0.01) || self.fading() || self.on_music() && (self.tabs.arm.busy(0.12) || self.tabs.at.busy(0.3))
    }
    pub fn step(&mut self, dt: f32) {
        if self.notched() {
            self.notch_step(dt);
            for s in [&mut self.w, &mut self.h, &mut self.o, &mut self.b, &mut self.p] {
                s.rest();
            }
        }
        let pulling = matches!(self.drag, Drag::Pull { .. });
        let d = dt.min(0.05) / 6.;
        for _ in 0..6 {
            self.w.go(if pulling { 900. } else { 270. }, if pulling { 48. } else { 31. }, d);
            self.h.go(300., 33., d);
            self.o.go(300., 33., d);
            self.b.go(300., 25., d);
            self.p.go(420., 41., d);
            self.tabs.arm.go(38., 11.5, d);
            self.tabs.at.go(150., 24., d);
        }
        let calm = self.calm() && !pulling;
        if calm || !self.moving() {
            for s in [&mut self.w, &mut self.h, &mut self.o, &mut self.b, &mut self.p, &mut self.tabs.arm, &mut self.tabs.at] {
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
                if self.tab == Tab::Notes {
                    self.scroll = self.scroll.min(self.most());
                }
            }
            Msg::Notes(Some(mut v)) => {
                self.allowed = true;
                let ids: HashSet<u32> = v.iter().map(|n| n.id).collect();
                let new: Vec<&Note> = self.known.iter().flat_map(|k| v.iter().filter(|n| !k.contains(&n.id) && !self.muted.contains(&n.app))).collect();
                let hushed = self.hushed();
                if hushed {
                    self.wid.focus.held += new.len() as u32;
                }
                let fresh = new.first().filter(|_| !hushed).map(|n| (*n).clone());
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
                if let Some(n) = fresh.filter(|_| !self.quiet && !self.hidden && self.mode != Mode::Open) {
                    self.remember();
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
                    self.tabs.held = None;
                }
                self.song = s;
                self.song_seen = Instant::now();
                self.relight();
            }
            Msg::Sources(v, i) => self.sources = (v, i),
            Msg::Found(q, v, done) => {
                self.found(q, v, done);
                let keep: HashSet<String> = self.hunt.keys();
                g.retain(|k| !k.starts_with(crate::seek::ICON) || keep.contains(k));
            }
            Msg::Moved { joined, left, channel } => {
                for (who, how) in [(joined, "joined"), (left, "left")] {
                    self.moved_unseen(&who, how);
                    let Some(first) = who.first().cloned() else { continue };
                    let name = match who.len() {
                        1 => first.clone(),
                        2 => who.join(" and "),
                        n => format!("{first} and {} more", n - 1),
                    };
                    if self.mode == Mode::Open || self.strip_faces() {
                        // In the title, as the panel is in the way of the pop-up.
                        self.flash(&format!("{name} {how}"));
                    } else if !self.hidden && !self.quiet && !self.hushed() {
                        // The face is kept under the first name.
                        let n = Note { id: 0, app: "Discord".into(), aumid: first, site: String::new(), who: name, text: format!("{how} {channel}"), ms: 0 };
                        self.call_news(n, 4500);
                    }
                }
            }
            Msg::Talk(v) => self.talking = v,
            Msg::Hushed(name, what) => {
                if self.mode == Mode::Open || self.strip_faces() {
                    self.flash(&format!("{name} {what}"));
                } else if !self.hidden && !self.quiet && !self.hushed() {
                    let n = Note { id: 0, app: "Discord".into(), aumid: name.clone(), site: VOICE.into(), who: name, text: what.into(), ms: 0 };
                    self.call_news(n, 2600);
                }
            }
            Msg::Call(mut c) => {
                // The knob stays under the mouse.
                if let (Drag::CallVol, Some(c), Some(old)) = (self.drag, &mut c, &self.call) {
                    c.vol = old.vol;
                }
                if c.is_none() {
                    self.talking.clear();
                    // They are on the disk for the next call.
                    g.retain(|k| !k.starts_with(crate::discord::PAL));
                }
                let begins = self.call.is_none() && c.is_some();
                self.note_signs(c.as_ref());
                self.call = c;
                if begins && self.mode == Mode::Shut && !self.hidden && !self.quiet && !self.hushed() {
                    self.peek = None;
                    self.by = CY;
                    self.go(Mode::Peek, 60.);
                    self.after.push(After::PeekFor(6000));
                } else if self.glancing() && !self.something() {
                    self.go(Mode::Shut, 0.);
                }
            }
            // The window makes the glass from it.
            Msg::Behind(_) => {}
            Msg::Bands(b) => {
                self.sound(b);
            }
            Msg::Art(b) => {
                let p = b.and_then(|b| Some((decode(&b, 320).ok()?, decode(&b, 112).ok()?)));
                if p.is_some() || g.has("art s") {
                    g.forget("art old");
                    g.rename("art s", "art old");
                    self.art_at = Instant::now();
                }
                self.cover = p.as_ref().and_then(|p| hue(&p.1));
                match p {
                    Some((large, small)) => {
                        g.keep("art", &large);
                        g.keep("art s", &small);
                    }
                    None => g.forget("art"),
                }
                self.relight();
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
                    self.tabs.slots.0 = (usize::MAX, 0, false);
                    self.tabs.held = None;
                    if self.tab == Tab::Music {
                        self.scroll = 0.;
                    }
                }
            }
            Msg::Mixer(mut v) => {
                // What the mouse holds stays under it.
                if let Drag::Level(i) = self.drag {
                    if let Some(old) = self.no.mixer.get(i) {
                        if v.get(i).is_none_or(|n| n.name != old.name) {
                            return;
                        }
                        v[i].vol = old.vol;
                    }
                }
                self.no.mixer = v;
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
                if self.tab == Tab::Search {
                    self.gather(true);
                }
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
            Msg::Replied { app, who, done } => {
                use crate::reply::Done;
                let sent = done == Done::Sent;
                let (who, text): (String, String) = match done {
                    Done::Sent => (format!("Sent to {who}"), format!("In {app}")),
                    Done::Typed => ("Check the chat, then Enter".into(), format!("Typed for {who} in {app}")),
                    Done::Copied => ("Reply copied".into(), format!("Paste it to {who} with Ctrl+V")),
                    Done::Not => ("Reply not sent".into(), format!("Please write to {who} again")),
                };
                if self.mode == Mode::Open {
                    if sent { self.flash(&who) } else { self.later.push((Self::own(&who, &text), 8000)) }
                } else {
                    self.say(&who, &text, if sent { 2500 } else { 6000 });
                }
            }
        }
        self.aim();
    }

    /// New heights for the bars. True when nothing was drawing them.
    pub fn sound(&mut self, b: crate::ear::Bands) -> bool {
        let idle = self.ticking() > 33 || self.ticking() == 0;
        self.tabs.heard = b;
        idle && (self.on_music() || self.on_call()) && self.tabs.alive()
    }
    pub fn say(&mut self, who: &str, text: &str, ms: u32) {
        self.show_peek(Self::own(who, text), ms);
    }
    /// News of the call. Who comes and goes is told before who mutes, and each
    /// stays long enough to be read.
    fn call_news(&mut self, n: Note, ms: u32) {
        let voice = |n: &Note| n.site == VOICE;
        let of_call = |n: &Note| n.id == 0 && n.app == "Discord";
        let now = self.peek.as_ref().filter(|_| self.mode == Mode::Peek);
        let Some(cur) = now else { return self.show_peek(n, ms) };
        if of_call(cur) && voice(cur) && (!voice(&n) || cur.who == n.who) {
            return self.show_peek(n, ms);
        }
        // Only the last word of each who mutes.
        self.later.retain(|l| !(voice(&l.0) && voice(&n) && l.0.who == n.who));
        if of_call(cur) {
            let least = if voice(cur) { 600 } else { 1500 };
            self.after.push(After::PeekFor(least - (self.peek_at.elapsed().as_millis() as u32).min(least - 60)));
        }
        let at = if voice(&n) { self.later.len() } else { self.later.iter().position(|l| voice(&l.0)).unwrap_or(self.later.len()) };
        self.later.insert(at, (n, ms));
        // In a busy channel not everything can be told.
        for (who, most) in [(true, 2), (false, 3)] {
            while self.later.iter().filter(|l| of_call(&l.0) && voice(&l.0) == who).count() > most {
                let i = self.later.iter().position(|l| of_call(&l.0) && voice(&l.0) == who).unwrap_or(0);
                self.later.remove(i);
            }
        }
    }
    /// How long the pop-up is out, in seconds, if nobody is on it.
    pub fn peek_age(&self) -> Option<u64> {
        (self.mode == Mode::Peek && self.over.is_none()).then(|| self.peek_at.elapsed().as_secs())
    }
    /// As if it had just been started, but everything that was heard stays.
    pub fn refresh(&mut self) {
        (self.drag, self.down, self.over, self.left, self.was) = (Drag::No, None, None, None, None);
        (self.hidden, self.draft, self.catching, self.peek) = (false, false, None, None);
        self.later.clear();
        self.absent = Default::default();
        self.go(Mode::Shut, 0.);
        (self.no.over, self.no.leaving, self.no.key) = (false, false, None);
        self.no.settle(false);
    }
    /// Something this app says itself.
    fn own(who: &str, text: &str) -> Note {
        Note { id: 0, app: "EdgeLight".into(), aumid: String::new(), site: String::new(), who: who.into(), text: text.into(), ms: 0 }
    }
    fn show_peek(&mut self, n: Note, ms: u32) {
        if self.hidden {
            // Nobody would see it now.
            self.later.push((n, ms));
            return;
        }
        self.peek = Some(n);
        self.peek_at = Instant::now();
        self.by = CY;
        self.go(Mode::Peek, 60.);
        self.after.push(After::PeekFor(ms));
    }

    // ---- mouse

    pub fn at(&self, x: f32, y: f32) -> Option<Act> {
        if self.on_disc(x, y) {
            return Some(Act::Seek);
        }
        self.hits.iter().rev().find(|(q, _)| q.has(x, y)).map(|(_, a)| a.clone())
    }

    /// Returns whether anything looks different now.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        // Its shadow is not a part of it.
        if self.notched() && self.drag == Drag::No && !matches!(self.down, Some(Act::File(_))) && self.notch_left(x, y) {
            let was = self.over.take();
            if was.is_some() {
                self.left.clone_from(&was);
                self.over_at = Instant::now();
                if self.mode == Mode::Shut {
                    self.after.push(After::HoverStop);
                }
            }
            return was.is_some();
        }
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
            Drag::Cover | Drag::Blur => {
                self.set_style(self.drag, x);
                true
            }
            Drag::CallVol => {
                self.set_call(x);
                true
            }
            Drag::Level(i) => {
                self.set_level(i, x);
                true
            }
            d @ (Drag::Spot | Drag::Sort(_)) => {
                self.pull_plan(d, x, y);
                true
            }
            Drag::No => {
                if let Some(Act::File(i)) = self.down {
                    if (x - self.down_at.0).hypot(y - self.down_at.1) > 5. {
                        self.down = None;
                        self.after.extend(self.files.get(i).filter(|f| f.size.is_some()).map(|f| After::HandOut(f.path.clone())));
                        return true;
                    }
                }
                let now = self.at(x, y);
                if now == self.over {
                    // The mouse is on the closed notch and it is still closed:
                    // whatever came between, it opens now.
                    if self.notched() && self.mode != Mode::Open && now.is_some() && !self.on_key() && self.over_at.elapsed().as_millis() > 400 {
                        self.over_at = Instant::now();
                        self.after.push(After::NearIn);
                        return true;
                    }
                    return false;
                }
                self.left = std::mem::replace(&mut self.over, now);
                self.over_at = Instant::now();
                self.aim();
                if self.notched() {
                    self.no.key = None;
                    if self.over.is_some() {
                        match self.mode {
                            Mode::Shut if self.on_key() => self.after.push(After::HoverStop),
                            Mode::Shut => self.after.push(After::NearIn),
                            Mode::Peek => self.after.push(After::HoverIn),
                            Mode::Open => {}
                        }
                    }
                    return true;
                }
                let on_pop = matches!(self.over, Some(Act::Pop | Act::Field | Act::Send | Act::OpenApp(_) | Act::Mute(_))) || matches!(self.over, Some(Act::Dismiss(i)) if self.pop == Some(i));
                match self.over {
                    Some(Act::Row(id)) if self.pop != Some(id) && !self.typing => {
                        self.want = Some(id);
                        self.after.push(After::HoverIn);
                    }
                    Some(Act::Grab) if self.mode == Mode::Shut => self.after.push(After::NearIn),
                    _ if on_pop => self.after.push(After::HoverStop),
                    Some(Act::Row(_)) => self.after.push(After::HoverStop),
                    _ => self.after.push(if self.pop.is_some() { After::HoverOut } else { After::HoverStop }),
                }
                true
            }
        }
    }
    /// Clicks go through the window from now on, or do not any more. Windows does
    /// not always say that the mouse has left.
    pub fn mouse_lost(&mut self) {
        if self.drag == Drag::No {
            (self.over, self.down) = (None, None);
        }
    }
    pub fn mouse_gone(&mut self) -> bool {
        if self.drag != Drag::No {
            return false;
        }
        let was = self.over.take();
        if was.is_some() {
            self.left.clone_from(&was);
            self.over_at = Instant::now();
        }
        self.aim();
        if self.notched() {
            self.no.leaving = self.mode != Mode::Shut && self.no.key.is_none();
            self.after.push(if self.no.leaving { After::HoverOut } else { After::HoverStop });
            return was.is_some();
        }
        self.after.push(if self.pop.is_some() || self.glancing() { After::HoverOut } else { After::HoverStop });
        was.is_some()
    }
    pub fn hover_in(&mut self) {
        if self.notched() {
            if self.over.is_none() || self.down.is_some() || self.on_key() {
                return;
            }
            match self.mode {
                Mode::Shut => self.reveal(false),
                // Some news is out, which must not stand in the way: a message opens
                // as a message, and everything else as the page that was open last.
                Mode::Peek if !self.welcoming() => {
                    let note = self.peek.as_ref().filter(|p| p.id != 0 && self.notes.iter().any(|n| n.id == p.id)).map(|p| p.id);
                    self.peek = None;
                    self.wake_notch();
                    self.go(Mode::Open, 0.);
                    if let Some(id) = note {
                        (self.tab, self.scroll) = (Tab::Notes, 0.);
                        self.open_pop(id);
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some(id) = self.want.take().filter(|id| self.over == Some(Act::Row(*id))) {
            self.open_pop(id);
        } else if self.mode == Mode::Shut && self.hot(&Act::Grab) && self.drag == Drag::No && self.something() {
            self.peek = None;
            self.by = CY;
            // What is shown has to be true, also when nobody looked for a while.
            let _ = self.tx.send(Cmd::Glance);
            self.go(Mode::Peek, 0.);
        }
    }
    /// Whether there is anything to show at the edge.
    fn something(&self) -> bool {
        self.song.is_some() || self.call.is_some() || !self.notes.is_empty()
    }
    pub fn hover_out(&mut self) {
        if self.notched() {
            self.no.leaving = false;
            // What came by itself also goes by itself.
            if !self.busy_hand() && self.over.is_none() && (self.mode == Mode::Open || self.glancing()) {
                self.go(Mode::Shut, 0.);
            }
            return;
        }
        if self.glancing() {
            self.go(Mode::Shut, 0.);
        } else if !self.typing {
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
        self.down_at = (x, y);
        self.hunt_held();
        match self.down {
            Some(Act::Vol) => {
                self.drag = Drag::Vol;
                self.set_vol(x);
            }
            Some(Act::Bright) => {
                self.drag = Drag::Bright;
                self.set_bright(x);
            }
            Some(Act::Cover | Act::Blur) => {
                self.drag = if self.down == Some(Act::Cover) { Drag::Cover } else { Drag::Blur };
                self.set_style(self.drag, x);
            }
            Some(Act::CallVol) => {
                self.drag = Drag::CallVol;
                self.set_call(x);
            }
            Some(Act::Seek) => {
                self.drag = Drag::Seek;
                self.set_seek(x, y);
            }
            Some(Act::Level(i)) => {
                self.drag = Drag::Level(i);
                self.set_level(i, x);
            }
            Some(Act::Spot) => {
                self.drag = Drag::Spot;
                self.pull_plan(Drag::Spot, x, y);
            }
            Some(Act::Sort(i)) => {
                self.drag = Drag::Sort(i);
                self.take_row(i, y);
            }
            Some(Act::Grab | Act::Body | Act::Peek) if !self.draft && !self.notched() => {
                self.unpop();
                self.by = y;
                self.drag = Drag::Pull { x0: x, open: self.mode == Mode::Open, far: 0. };
            }
            _ => {}
        }
        // Wherever the button is let go, this has to know, or it waits for ever.
        if self.down.is_some() {
            self.after.push(After::Capture(true));
        }
    }

    /// Windows took the mouse away in the middle of a pull.
    /// Something is held with the mouse.
    pub fn holds(&self) -> bool {
        self.down.is_some() || self.drag != Drag::No
    }
    pub fn let_go(&mut self) {
        self.down = None;
        match std::mem::replace(&mut self.drag, Drag::No) {
            Drag::Pull { open, .. } => self.go(if open { Mode::Open } else { Mode::Shut }, 0.),
            d @ (Drag::Spot | Drag::Sort(_)) => self.pulled_plan(d),
            _ => {}
        }
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) {
        let drag = std::mem::replace(&mut self.drag, Drag::No);
        let down = self.down.take();
        if drag != Drag::No || down.is_some() {
            self.after.push(After::Capture(false));
        }
        // Let go outside: now it may close.
        if self.notched() && self.mode != Mode::Shut && self.over.is_none() {
            self.after.push(After::HoverOut);
        }
        match drag {
            Drag::Seek => {
                if let Some(s) = &self.song {
                    let _ = self.tx.send(Cmd::Media("seek", f64::from(s.at)));
                }
                return;
            }
            Drag::Vol | Drag::Bright | Drag::CallVol | Drag::Level(_) => return,
            Drag::Cover | Drag::Blur => return self.style.save(),
            Drag::Spot | Drag::Sort(_) => return self.pulled_plan(drag),
            Drag::Pull { far, open, .. } => {
                if far >= 4. {
                    self.go(if open { Mode::Open } else { Mode::Shut }, 0.);
                } else if let (Some(Act::Peek), Some(n)) = (&down, self.peek.clone().filter(|n| n.id != 0)) {
                    self.tapped(&n);
                } else if down == Some(Act::Peek) && self.call.is_some() && self.peek.as_ref().is_some_and(|n| n.app == "Discord") {
                    self.act(Act::Calling(true));
                } else if down != Some(Act::Body) {
                    if self.welcoming() {
                        (self.tab, self.scroll) = if self.absent.card.who.is_empty() { (Tab::Apps, 0.) } else { (Tab::Notes, 0.) };
                        self.calling = self.tab == Tab::Apps;
                    } else if self.glancing() {
                        self.calling = self.call.is_some();
                        self.tab = if self.calling { Tab::Apps } else if self.song.is_some() { Tab::Music } else { Tab::Notes };
                    }
                    self.by = CY;
                    self.go(Mode::Open, 90.);
                }
                return;
            }
            Drag::No => {}
        }
        let hit = self.at(x, y);
        // News may come or go between press and release.
        let shape = |a: &Option<Act>| matches!(a, Some(Act::Grab | Act::Peek));
        if hit.is_some() && (hit == down || self.notched() && shape(&hit) && shape(&down)) {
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
                self.no.fresh = false;
                if t != self.tab {
                    self.switch(t);
                    self.tabs.lift();
                }
                (self.styling, self.focusing, self.calling) = (false, false, false);
                self.scroll = 0.;
                // There the files have an icon of their own.
                self.shelf &= !self.notched();
                if t == Tab::Clips && self.shelf {
                    self.look_again();
                }
                let _ = self.tx.send(Cmd::Look(t));
                if t == Tab::Search {
                    // Ready to type at once, with what is open and what was copied.
                    let _ = self.tx.send(Cmd::List);
                    self.act(Act::Field);
                    self.sought();
                }
            }
            Act::Hit(i) => self.open_hit(i, false),
            Act::HitFolder(i) => self.open_hit(i, true),
            Act::Show(_) | Act::First(_) | Act::Last(_) | Act::Key(_) | Act::PlanReset => self.plan_act(a),
            Act::Refresh => self.after.push(After::Refresh),
            Act::Restart => self.after.push(After::Restart),
            Act::Spot | Act::Sort(_) => {}
            Act::Files if !self.notched() => {
                self.act(Act::Tab(Tab::Clips));
                self.act(Act::Shelf(true));
            }
            Act::Grab | Act::Peek | Act::Turn(_) | Act::MonthView | Act::Words3 | Act::Files if self.notched() => self.notch_act(a),
            Act::Styling(on) => {
                self.switch(Tab::Controls);
                self.styling = on;
                self.scroll = 0.;
            }
            Act::Theme(_) | Act::Shape(_) | Act::Accent(_) | Act::Flag(_) | Act::Reset => self.style_act(a),
            Act::Calling(_) | Act::CallShow | Act::CallMute | Act::CallDeaf | Act::CallLeave | Act::CallOpen => self.call_act(a),
            Act::Switch(i) => {
                if let Some(w) = self.tabs.programs.get(i).and_then(|p| p.windows.first()) {
                    let _ = self.tx.send(Cmd::Switch(*w));
                    self.go(Mode::Shut, 0.);
                }
            }
            Act::More(i) => self.more = (self.more != Some(i)).then_some(i),
            Act::Fold => self.folded ^= true,
            Act::Focusing(on) => {
                self.switch(Tab::Clock);
                self.focusing = on;
            }
            Act::TodoFocus(i) if i < self.tabs.todo.len() => {
                self.wid.focus.task = Some(self.tabs.todo[i].1.clone());
                self.act(Act::Focusing(true));
                if !self.hushed() {
                    self.act(Act::Rest(false));
                    self.act(Act::FocusGo);
                }
            }
            Act::Shelf(on) => {
                self.shelf = on;
                self.scroll = 0.;
                self.look_again();
            }
            Act::Grid(on) => {
                self.grid = on;
                self.scroll = 0.;
            }
            Act::File(i) if i < self.files.len() => {
                if self.files[i].path.exists() {
                    let _ = self.tx.send(Cmd::OpenFile(self.files[i].path.to_string_lossy().into_owned()));
                    self.go(Mode::Shut, 0.);
                } else {
                    self.look_again();
                    self.flash("File is gone");
                }
            }
            Act::FileDel(i) if i < self.files.len() => {
                self.files.remove(i);
                self.save_files();
            }
            Act::ClipClear if self.shelf => {
                self.files.clear();
                self.save_files();
            }
            Act::Words(on) => {
                self.switch(Tab::Music);
                self.big = on;
                self.scroll = 0.;
                self.tabs.held = None;
            }
            Act::Follow => self.tabs.held = None,
            Act::Dismiss(id) => self.drop_note(id),
            Act::Mute(app) => {
                if !self.muted.remove(&app) {
                    self.muted.insert(app);
                }
                let _ = std::fs::write(muted_file(), self.muted.iter().cloned().collect::<Vec<_>>().join("\n"));
            }
            Act::Row(id) | Act::OpenApp(id) => {
                if let Some(n) = self.notes.iter().find(|n| n.id == id).cloned() {
                    if a == Act::OpenApp(id) { self.open_note(&n) } else { self.tapped(&n) }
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
            Act::Field if !self.typing && self.mode == Mode::Open => {
                // The box comes back empty.
                self.find.clear();
                self.field_of = self.pop.map_or(-1 - self.tab as i64, i64::from);
                self.typing = true;
                self.after.push(After::ShowField);
                self.sought();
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
            Act::Source if !self.sources.0.is_empty() => {
                self.sources.1 = (self.sources.1 + 1) % self.sources.0.len();
                let _ = self.tx.send(Cmd::Source(self.sources.0[self.sources.1].0.clone()));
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

    /// A tap on a message: where people write to each other it is answered
    /// right here, everything else opens.
    fn tapped(&mut self, n: &Note) {
        if !tabs::chats(&n.app) || !self.notes.iter().any(|x| x.id == n.id) {
            return self.open_note(n);
        }
        if self.mode != Mode::Open || self.tab != Tab::Notes {
            (self.tab, self.scroll) = (Tab::Notes, 0.);
            self.by = CY;
            self.go(Mode::Open, 60.);
        }
        self.open_pop(n.id);
        self.act(Act::Field);
    }
    /// Shows the message in its own app.
    fn open_note(&mut self, n: &Note) {
        if n.aumid.is_empty() {
            // Windows did not say whose it is, so there is nothing to open.
            self.tab = Tab::Notes;
            return self.go(Mode::Open, 60.);
        }
        let _ = self.tx.send(Cmd::Open { app: n.app.clone(), aumid: n.aumid.clone(), who: n.who.clone(), said: n.text.clone() });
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
                Tab::Todo => {
                    let t = self.with_reminder(text);
                    self.add_todo(&t);
                }
                // The list was searched while it was typed.
                Tab::Apps | Tab::Clips => return self.unpop(),
                Tab::Search => return self.enter_hit(),
                _ => {
                    self.unpop();
                    self.wid.sky = widgets::Sky::Looking;
                    let _ = self.tx.send(Cmd::Town(text.into()));
                    return;
                }
            }
            // Ready for the next one.
            self.draft = false;
            self.aim();
            return self.after.push(After::EmptyField);
        }
        let Some(n) = self.pop.and_then(|id| self.notes.iter().find(|n| n.id == id)).cloned() else { return };
        if text.is_empty() {
            return;
        }
        let _ = self.tx.send(Cmd::Reply { app: n.app.clone(), aumid: n.aumid.clone(), who: n.who.clone(), said: n.text.clone(), text: text.into() });
        self.drop_note(n.id);
        self.go(Mode::Shut, 0.);
    }

    fn most(&self) -> f32 {
        match self.tab {
            Tab::Notes if !self.notched() => (self.notes.len() as f32 * ROW - self.room()).max(0.),
            _ => self.reach,
        }
    }
    pub fn wheel(&mut self, by: f32) -> bool {
        if self.mode != Mode::Open || self.tab == Tab::Notes && self.typing && !self.notched() {
            return false;
        }
        if self.tab == Tab::Notes && !self.notched() {
            self.unpop();
        }
        if self.tab == Tab::Music && (self.reading() || self.notched() && self.no.verse == 2) && matches!(self.tabs.lyrics, crate::net::Lyrics::Timed(_)) {
            self.leaf(by);
            return true;
        }
        let was = self.scroll;
        let row = match self.tab { Tab::Notes => ROW, Tab::Calendar => 24., Tab::Todo => 46., Tab::Clips => 64., Tab::Apps => 46., Tab::Search => seek::HIT * 2., _ => 48. };
        self.scroll = (self.scroll - by * row).clamp(0., self.most());
        was != self.scroll
    }
    /// Whether the mouse is on the ring of sound of the round look.
    fn on_disc(&self, x: f32, y: f32) -> bool {
        let (cx, cy) = music::PLATE;
        let far = (x - cx - self.nudge()).hypot(y - cy);
        self.on_music() && self.look == Look::Record && self.song.is_some() && !self.reading() && (72. ..music::PLATE_R + 2.).contains(&far)
    }
    fn set_vol(&mut self, x: f32) {
        let (x0, w) = self.tabs.vol_at;
        let x = x - self.nudge();
        self.vol = ((x - x0) / w).clamp(0., 1.);
        let _ = self.tx.send(Cmd::Volume(self.vol));
    }
    fn set_call(&mut self, x: f32) {
        let (x0, w) = self.slide_at[2];
        let k = ((x - self.nudge() - x0) / w).clamp(0., 1.);
        if let Some(c) = &mut self.call {
            c.vol = k;
        }
        let _ = self.tx.send(Cmd::Call(crate::discord::Do::Volume(k)));
    }
    /// Files over the panel, or dropped on it.
    pub fn files_over(&mut self, o: Over) {
        self.hover_file = matches!(o, Over::Came);
        if self.draft || matches!(o, Over::Left) {
            return;
        }
        if self.tab != Tab::Clips || !self.shelf || self.mode != Mode::Open {
            self.unpop();
            (self.tab, self.shelf, self.scroll) = (Tab::Clips, true, 0.);
            self.by = CY;
            self.go(Mode::Open, 60.);
        }
        if let Over::Dropped(v) = o {
            for p in v {
                self.files.retain(|f| f.path != p);
                self.files.insert(0, Item::new(p));
            }
            self.files.truncate(40);
            self.thumbed = false;
            self.look_again();
            self.save_files();
        }
    }
    fn save_files(&self) {
        tabs::save(&files_file(), &self.files.iter().map(|f| format!("{}\n", f.path.display())).collect::<String>());
    }
    /// Files may be gone or larger by now.
    fn look_again(&mut self) {
        for f in &mut self.files {
            *f = Item::new(std::mem::take(&mut f.path));
        }
        if !std::mem::replace(&mut self.thumbed, true) {
            let _ = self.tx.send(Cmd::Thumbs(self.files.iter().filter(|f| f.size.is_some()).map(|f| f.path.to_string_lossy().into_owned()).collect()));
        }
    }
    /// What is typed only searches a list, so nothing is lost with it.
    pub fn searching(&self) -> bool {
        self.tab == Tab::Search || self.tab == Tab::Apps && !self.calling || self.notched() && self.tab == Tab::Clips
    }
    fn set_bright(&mut self, x: f32) {
        let (x0, w) = self.tabs.bright_at;
        let x = x - self.nudge();
        let k = ((x - x0) / w).clamp(0.01, 1.);
        self.tabs.states.bright = Some(k);
        let _ = self.tx.send(Cmd::Bright(k));
    }
    fn set_seek(&mut self, x: f32, y: f32) {
        let (x0, w) = (L, CW);
        let (x0, w) = if self.notched() { self.tabs.line_at } else { (x0, w) };
        let k = if self.look == Look::Record && !self.reading() { music::along(x - music::PLATE.0 - self.nudge(), y - music::PLATE.1) } else { (x - x0 - self.nudge()) / w };
        if let Some(s) = &mut self.song {
            s.at = k.clamp(0., 1.) * s.len;
            self.song_seen = Instant::now();
        }
    }

    // ---- drawing

    /// How far the panel reaches from the edge, `dy` from its middle.
    fn ext(&self, dy: f32) -> f32 {
        let (o, h, w) = (self.o.x.clamp(0., 1.), self.h.x, self.w.x.max(0.));
        let (f, r) = if self.look == Look::Flow && self.mode == Mode::Open { ((w / 2.).min(40.), (w / 2.).min(44.).min(h)) } else if self.mode == Mode::Peek && self.look != Look::Glass { ((w / 2.).min(20.), (w / 2.).min(28.).min(h)) } else { ((w / 2.).min(22.), (w / 2.).min(26.).min(h)) };
        // The glass goes straight into the edge.
        let f = if self.look == Look::Glass { 0.1 } else { f };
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
        self.follow_song();
        if self.under() {
            return self.strip(g);
        }
        if self.tab == Tab::Notes && !self.notched() {
            // The room for them may have grown.
            self.scroll = self.scroll.min(self.most());
        }
        if self.notched() {
            return self.notch(g);
        }
        let mut hits = Vec::new();
        if self.mode == Mode::Open {
            self.aim();
        }
        let m = (self.h.x + 44.).max(if self.o.x < 0.98 { 140. } else { 0. }).min(CY);
        // Barely there, but enough for the mouse to find the edge.
        if self.mode == Mode::Shut {
            let q = r(W - 22., CY - self.h.x - 12., 22., self.h.x * 2. + 24.);
            g.fill(q, 0., C(0., 0., 0., 0.0045));
            hits.push((q, Act::Grab));
        }
        if self.mode == Mode::Peek {
            // A mouse at the very edge stays on it, also where it is loose.
            g.fill(r(W - 10., CY - self.h.x, 10., self.h.x * 2.), 0., C(0., 0., 0., 0.0045));
        }
        if self.drag != Drag::No {
            // Keeps the mouse while it is pulled across empty places.
            g.fill(r(0., 0., W, H), 0., C(0., 0., 0., 0.0045));
        }
        let whole = matches!(self.look, Look::Glass | Look::Flow);
        // A message slides out in the colour of its app.
        let own = self.peek.as_ref().filter(|n| self.mode == Mode::Peek && n.id != 0).map(|n| self.app_colour(n));
        if self.beside() && self.w.x < 17. {
            // A call takes the place of the line.
            self.faces_beside(g, &mut hits);
        } else if self.handled() {
            self.handle(g);
        } else if self.mode == Mode::Peek && self.look == Look::Float {
            let (w, h) = (self.w.x - 8., self.h.x);
            self.shape(g, &round_box(r(W - 6. - w, CY - h, w, h * 2.), 28.), own, 0.8);
        } else if self.mode != Mode::Open || whole {
            let key = self.still_life();
            g.once(key, |g| {
            let mut out = self.trace(-m, m, 0., 0.75);
            out.insert(0, (W + 2., CY - m));
            out.push((W + 2., CY + m));
            // Where the curve has run out there is only the edge of the screen.
            let seen: Vec<_> = out.iter().copied().filter(|p| p.0 < W - if self.mode == Mode::Shut { 0.4 } else { 0.01 }).collect();
            if self.mode != Mode::Shut {
                g.shade(r(W - self.w.x, CY - self.h.x, self.w.x + 60., self.h.x * 2.), 26., (self.w.x / 200.).min(1.) * self.o.x.clamp(0., 1.).powi(4));
            }
            g.glass(&out, BEHIND, self.base(), own.map(|c| c.a(0.2)));
            g.lens(&seen, BEHIND, r(W - self.w.x, CY - self.h.x, self.w.x, self.h.x * 2.));
            g.rim(&seen, r(W - self.w.x, CY - self.h.x, self.w.x, self.h.x * 2.), own.map_or(self.edge(), |c| c.a(0.9)));
            });
        }

        let full = self.w.x / PW;
        let near = ((full - 0.6) / 0.35).clamp(0., 1.);
        let body = r(W - self.w.x, CY - self.h.x, self.w.x, self.h.x * 2.);
        if self.mode == Mode::Open {
            let (top, tall, wide) = (self.top(), self.h.x * 2., PW);
            let round = self.look == Look::Record;
            hits.push((if round { r(W - wide - 26., top - TALL, wide + 26., tall + TALL * 2.) } else { r(W - wide, top, wide, tall) }, Act::Body));
            // Loose pieces come in from the side as one.
            let away = if whole { 0. } else { (1. - full).max(-0.1) * 420. };
            if near > 0. || !whole {
                let fade = if whole { near } else { 1. };
                g.fade = fade;
                g.clip(if whole { body } else { r(0., 0., W, H) });
                g.shift(away, 0.);
                if !whole {
                    let key = self.still_life();
                    g.once(key, |g| if round { self.sleeve(g, top) } else { self.float(g, top) });
                }
                // The tab that was open goes before the next one comes in a
                // little from the side it is on. Only the new one can be pressed.
                let k = self.was.filter(|_| !self.calm()).map_or(1., |w| ease(w.3, 0.2));
                if let Some((t, scroll, way, _)) = self.was.filter(|w| k < 0.5 && w.0 != self.tab) {
                    let now = (self.tab, self.scroll);
                    (self.tab, self.scroll) = (t, scroll);
                    g.fade = fade * (1. - k * 2.);
                    g.shift(away + self.nudge(), -way * 10. * k);
                    self.content(g, t, top, &mut Vec::new());
                    (self.tab, self.scroll) = now;
                }
                g.fade = fade;
                g.shift(away, 0.);
                self.tabs(g, top, &mut hits);
                let from = hits.len();
                g.fade = fade * ((k - 0.25) / 0.75).max(0.);
                let way = self.was.map_or(1., |w| w.2);
                g.shift(away + self.nudge(), way * 10. * (1. - k));
                self.content(g, self.tab, top, &mut hits);
                for h in &mut hits[from..] {
                    h.0.x += self.nudge();
                }
                g.shift(0., 0.);
                g.unclip();
                g.fade = 1.;
            }
        }
        if self.mode == Mode::Peek {
            hits.push((body, Act::Peek));
            g.fade = ((self.w.x / self.peek_wide() - 0.6) / 0.35).clamp(0., 1.);
            g.clip(body);
            let x = W - PEEK + 16.;
            if self.welcoming() {
                self.missed_card(g, r(x, CY - self.peek_half(), PEEK - 32., self.peek_half() * 2.));
            } else if let Some(n) = self.peek.clone().filter(|_| self.tiny()) {
                self.hush_card(g, &n);
            } else if let Some(n) = self.peek.clone() {
                self.badge(g, &n, r(x, CY - 16., 32., 32.));
                g.text(&n.who, r(x + 44., CY - 19., PEEK - 116., 20.), 14., true, Al::Left, C::WHITE);
                g.text(&n.text, r(x + 44., CY, PEEK - 76., 18.), 13., false, Al::Left, C::WHITE.a(0.75));
                if n.id != 0 {
                    g.text("Now", r(W - 56., CY - 19., 40., 20.), 12., false, Al::Right, C::WHITE.a(0.7));
                }
            } else if self.song.is_some() || self.call.is_some() {
                self.glance(g, x, &mut hits);
            } else if let Some(n) = self.notes.first().cloned() {
                let more = self.notes.len() - 1;
                self.badge(g, &n, r(x, CY - 16., 32., 32.));
                g.text(&n.who, r(x + 44., CY - 19., PEEK - 110., 20.), 14., true, Al::Left, C::WHITE);
                g.text(&n.text, r(x + 44., CY, PEEK - 110., 18.), 13., false, Al::Left, C::WHITE.a(0.7));
                if more > 0 {
                    g.text(&format!("+{more}"), r(W - 58., CY - 10., 34., 20.), 13., true, Al::Right, C::WHITE.a(0.7));
                }
            }
            g.unclip();
            g.fade = 1.;
        }
        if !self.beside() {
            self.pieces(g);
        }
        if self.pop.is_some() && self.mode == Mode::Open {
            self.popped(g, &mut hits);
        }
        self.hits = hits;
    }

    fn content(&mut self, g: &mut Gfx, tab: Tab, top: f32, hits: &mut Vec<(R, Act)>) {
        self.reach = 0.;
        match tab {
            Tab::Controls if self.styling => self.appearance(g, top, hits),
            Tab::Music if self.look == Look::Record => self.round_music(g, top, hits),
            Tab::Music => self.music(g, top, hits),
            Tab::Notes => self.list(g, top, hits),
            Tab::Clock => self.clock(g, top, hits),
            Tab::Calendar => self.calendar(g, top, hits),
            Tab::Todo => self.todo(g, top, hits),
            Tab::Clips => self.clips(g, top, hits),
            Tab::Controls => self.controls(g, top, hits),
            Tab::Apps => self.apps(g, top, hits),
            Tab::Search => {
                let hint = if self.find.is_empty() { "Search everything".into() } else { self.find.clone() };
                self.entry_at(g, hits, top + 62., Some(SEARCH), &hint);
                let q = r(L, top + 106., CW, self.low() - 12. - top - 106.);
                self.hunt_list(g, hits, q);
            }
            Tab::Plan => {
                self.link_text(g, hits, "Reset", 44., top, Act::PlanReset);
                let q = r(L, top + 60., CW, self.low() - 12. - top - 60.);
                self.plan_page(g, hits, q);
            }
            Tab::Mixer | Tab::More => {}
        }
        if !matches!(tab, Tab::Music | Tab::Notes) {
            self.scroll = self.scroll.min(self.reach);
        }
    }
    /// What the background looks like now, or none while it changes.
    fn still_life(&self) -> Option<Vec<i32>> {
        let moves = self.w.busy(0.2) || self.h.busy(0.2) || self.o.busy(0.01) || self.b.busy(0.2) || matches!(self.drag, Drag::Pull { .. });
        (self.mode == Mode::Open && !moves).then(|| vec![(self.w.to * 8.) as i32, (self.h.to * 8.) as i32, self.look as i32, self.glass as i32])
    }
    /// The light on the edge of the glass.
    fn edge(&self) -> C {
        if self.light { C(1., 1., 1., 0.95) } else { self.style.edge() }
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
    fn shape(&self, g: &mut Gfx, v: &[(f32, f32)], own: Option<C>, shade: f32) {
        let mut line = v.to_vec();
        line.extend_from_within(..1);
        let (x, y) = line.iter().fold((W, H), |m, p| (m.0.min(p.0), m.1.min(p.1)));
        let (x1, y1) = line.iter().fold((0f32, 0f32), |m, p| (m.0.max(p.0), m.1.max(p.1)));
        let q = r(x, y, x1 - x, y1 - y);
        g.shade(q, 24f32.min(q.w / 2.).min(q.h / 2.).floor(), shade);
        g.glass(v, BEHIND, self.base(), own.map(|c| c.a(0.2)));
        g.lens(&line, BEHIND, q);
        g.rim(&line, q, own.map_or(self.edge(), |c| c.a(0.9)));
    }
    /// A loose piece of glass with its shadow.
    fn pane(&self, g: &mut Gfx, q: R, rad: f32) {
        self.shape(g, &round_box(q, rad), None, 0.6);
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
        if !g.label("art s", cx, cy, rad * 0.42, -pull * 160.) {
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
    fn float(&self, g: &mut Gfx, top: f32) {
        self.pane(g, r(W - 43., top, 38., self.h.x * 2.), 19.);
        self.pane(g, r(W - PW, top, PW - 48., self.h.x * 2.), 26.);
    }
    /// A card with the open tab, cut to fit the record beside it.
    fn sleeve(&self, g: &mut Gfx, top: f32) {
        let (x, rad, h) = (W - PW - 26., 26., self.h.x * 2.);
        let side = |y: f32| W - 7. - self.out(y);
        let mut v = Vec::with_capacity(80);
        let mut arc = |cx: f32, cy: f32, q: f32, from: f32| v.extend((0..=10).map(|i| (from + i as f32 * 9.).to_radians().sin_cos()).map(|(s, c)| (cx + c * q, cy + s * q)));
        let (low, small) = (top + h, 16.);
        arc(side(low - small) - small, low - small, small, 0.);
        arc(x + rad, low - rad, rad, 90.);
        arc(x + rad, top + rad, rad, 180.);
        arc(side(top + small) - small, top + small, small, 270.);
        v.extend((1..28).map(|i| top + small + (h - small * 2.) * i as f32 / 28.).map(|y| (side(y), y)));
        self.shape(g, &v, None, 0.7);
        // The record: only its left side comes out of the edge.
        let tall = self.h.x + TALL;
        let half = |k: f32| (0..=60).map(|i| (90. + i as f32 * 3.).to_radians().sin_cos()).map(|(s, c)| (W + c * OUT * k, CY + s * tall * k)).collect::<Vec<_>>();
        g.shape(&half(1.), VINYL);
        for i in 0..14 {
            g.line(&half(0.96 - i as f32 * 0.045), C(1., 1., 1., if i % 4 == 3 { 0.075 } else { 0.035 }), 0.8);
        }
        g.rim(&half(1.), r(W - OUT, CY - tall, OUT, tall * 2.), C(1., 1., 1., 0.4));
    }
    /// How far the record with the icons comes out at this height.
    fn out(&self, y: f32) -> f32 {
        OUT * (1. - ((y - CY) / (self.h.x + TALL)).powi(2)).max(0.).sqrt()
    }
    /// Where the icon of each tab stands; those for arranging, the camera and the
    /// look come last.
    fn icon_at(&self, i: usize, tabs: usize) -> (f32, f32) {
        let y = CY - PH / 2. + if i < tabs { 40. + i as f32 * 31. } else { 348. + (i - tabs) as f32 * 32. };
        (W - match self.look {
            Look::Record => self.out(y) / 2. + 1.,
            Look::Float => 24.,
            _ => 22.,
        }, y)
    }

    /// The line itself: one piece for each waiting notification, which moves
    /// beside its own message when the panel is open.
    fn pieces(&mut self, g: &mut Gfx) {
        let k = if self.mode == Mode::Open { ((self.w.x - 20.) / (PW - 40.)).clamp(0., 1.) } else { 0. };
        let hh = self.h.x;
        let loose = self.mode == Mode::Open && matches!(self.look, Look::Record | Look::Float);
        let quiet = 1. - if loose || self.handled() { 1. } else if self.mode == Mode::Peek { ((self.w.x - 20.) / 100.).clamp(0., 1.) } else { 0. };
        let inset = (self.w.x.min(14.) / 2.) * (1. - k);
        let n = self.notes.len().min(5);
        if n == 0 {
            let p = self.trace(-LINE / 2., LINE / 2., inset, 2.);
            let c = if self.song.as_ref().is_some_and(|s| s.playing) { self.mood() } else { C::WHITE };
            g.line(&p, c.a(0.8 * (1. - k) * quiet), 3.);
            return;
        }
        // The line keeps its length; more messages make shorter pieces.
        let seg = (LINE + 4.) / n as f32 - 4.;
        let top = -hh + LIST - if self.tab == Tab::Notes { self.scroll } else { 0. };
        for i in 0..self.notes.len() {
            // Those after the fifth come out of the last piece as the panel opens.
            let a = -LINE / 2. + i.min(4) as f32 * (seg + 4.);
            let (ya, yb) = if self.tab == Tab::Notes { (top + i as f32 * ROW + 16., top + i as f32 * ROW + ROW - 16.) } else { (a, a + seg) };
            let seen = self.tab == Tab::Notes && (ya > -hh + LIST - 8. && yb < hh - 4.);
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
        let k = self.warm(&a);
        if k > 0. {
            g.fill(q, 10., C::WHITE.a(0.09 * k));
        }
        g.icon(d, cx, cy, 18. - 1.5 * self.pressed(&a), if on { C::WHITE } else { C::WHITE.a(0.84 + 0.16 * k) }, solid);
        hits.push((q, a));
    }

    fn rule(&self, g: &Gfx, x: f32, y: f32, w: f32) {
        g.fill(r(x, y, w, 1.), 0., C::WHITE.a(0.27));
    }
    /// A word in a thin frame at the top right.
    fn pill(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, s: &str, w: f32, top: f32, a: Act) {
        let q = r(RIGHT - w, top + 17., w, 23.);
        g.fill(q, 11.5, C::WHITE.a(0.12 * self.warm(&a)));
        g.ring(q, 11.5, C::WHITE.a(0.34), 1.);
        g.text(s, q, 11.5, false, Al::Mid, C::WHITE);
        hits.push((q, a));
    }

    /// Everything there is stands along the edge; the name of the one the
    /// mouse is on, or that is open, is on top.
    fn tabs(&mut self, g: &mut Gfx, top: f32, hits: &mut Vec<(R, Act)>) {
        if matches!(self.look, Look::Glass | Look::Flow) {
            g.fill(r(W - 44., top, 1., self.h.x * 2.), 0., C::WHITE.a(0.34));
        }
        // The record is black on a light screen too.
        let light = g.light;
        g.light &= self.look != Look::Record;
        let tabs = self.side_tabs();
        let n = tabs.len();
        let all = tabs.into_iter().chain([(Act::Tab(Tab::Plan), SORT, "Customize"), (Act::Shot, SHOT, "Screenshot"), (Act::Record, RECORD, "Record"), (Act::Styling(true), GEAR, "Appearance")]);
        let open = if self.styling && self.tab == Tab::Controls { Act::Styling(true) } else { Act::Tab(self.tab) };
        let mut head = None;
        for (i, (a, d, name)) in all.enumerate() {
            let ((x, y), on) = (self.icon_at(i, n), a == open);
            if on && head.is_none() || self.hot(&a) {
                head = Some((d, name, on));
            }
            if on {
                g.dot(x, y, 15., C::WHITE.a(0.24));
                g.ring(r(x - 15., y - 15., 30., 30.), 15., C::WHITE.a(0.16), 1.);
            }
            self.button(g, hits, d, x, y, a, on, false);
        }
        g.light = light;
        let (mut d, mut name, own) = head.unwrap_or((MUSIC, "", false));
        // Some tabs have a second page.
        if own {
            (d, name) = match self.tab {
                Tab::Controls if self.styling => (PALETTE, name),
                Tab::Clock if self.focusing => (MOON, "Focus"),
                Tab::Apps if self.calling => ("", "Discord"),
                Tab::Music if self.reading() => (d, "Lyrics"),
                _ => (d, name),
            };
        }
        let said = self.tabs.said.clone().filter(|_| self.flashing());
        if let Some(s) = &said {
            name = &s.1;
        }
        let x = L + self.nudge();
        if d.is_empty() {
            self.discord_icon(g, r(x - 1., top + 18., 21., 21.));
        } else {
            g.icon(d, x + 9.5, top + 28.5, 21., C::WHITE, false);
        }
        g.text(name, r(x + 31., top + 16., 150., 25.), 16., true, Al::Left, C::WHITE);
        self.rule(g, x, top + 50., CW);
    }

    fn badge(&self, g: &mut Gfx, n: &Note, q: R) {
        if n.id == 0 && n.app == "Discord" {
            self.face(g, &n.aumid, q.x + q.w / 2., q.y + q.h / 2., q.w / 2.);
            let s = r(q.x + q.w - 12., q.y + q.h - 12., 15., 15.);
            g.dot(s.x + 7.5, s.y + 7.5, 9., self.card().a(2.));
            return self.discord_icon(g, s);
        }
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
            g.para(t, r(L, top + LIST + 8., CW, 80.), 13., C::WHITE.a(0.75));
            let q = r(L, top + 134., CW, 36.);
            g.fill(q, 10., self.accent.a(if self.hot(&a) { 1. } else { 0.85 }));
            g.text(b, q, 13., true, Al::Mid, INK);
            hits.push((q, a));
            return;
        }
        let x = RIGHT - 60.;
        self.button(g, hits, OFF, x, top + 28., Act::Quiet, self.quiet, false);
        if self.quiet {
            g.dot(x + 10., top + 18., 3., self.accent);
        }
        if self.notes.is_empty() {
            g.text("No new notifications", r(L, top + LIST + 8., CW, 24.), 13., false, Al::Left, C::WHITE.a(0.75));
            return;
        }
        self.link_text(g, hits, "Clear", 40., top, Act::Clear);
        let view = r(W - PW, top + LIST, RIGHT + 6. - (W - PW), self.room());
        g.clip(view);
        let now = now_ms();
        // Each message glides to its place; a new one fades in.
        let dt = self.rows_at.elapsed().as_secs_f32().min(0.05);
        self.rows_at = Instant::now();
        self.sliding = false;
        let ids: HashSet<u32> = self.notes.iter().map(|n| n.id).collect();
        self.rows.retain(|id, _| ids.contains(id));
        let (calm, all) = (self.calm(), g.fade);
        for (i, n) in self.notes.clone().iter().enumerate() {
            let to = i as f32 * ROW;
            let at = self.rows.entry(n.id).or_insert((to, Instant::now()));
            at.0 = if calm { to } else { to + (at.0 - to) * (-dt * 16.).exp() };
            let born = if calm { 1. } else { ease(at.1, 0.24) };
            if (at.0 - to).abs() < 0.3 {
                at.0 = to;
            }
            self.sliding |= at.0 != to || born < 1.;
            let y = top + LIST + at.0 - self.scroll;
            g.fade = all * born;
            if y + ROW <= view.y || y >= view.y + view.h {
                continue;
            }
            let tile = r(L - 6., y + 2., CW + 11., ROW - 4.);
            let active = self.hot(&Act::Row(n.id)) || self.pop == Some(n.id);
            let rad = 10.;
            if i > 0 {
                self.rule(g, L, y, CW);
            }
            let near = if active { 1. } else { self.warm(&Act::Row(n.id)) };
            if near > 0. {
                g.fill(tile, rad, C::WHITE.a(0.08 * near));
            }
            let dim = if self.muted.contains(&n.app) { 0.55 } else { 1. };
            self.badge(g, n, r(L, y + 11., 30., 30.));
            g.text(&n.who, r(L + 40., y + 7., CW - 40. - 44., 20.), 13., true, Al::Left, C::WHITE.a(dim));
            g.text(if n.text.is_empty() { &n.app } else { &n.text }, r(L + 40., y + 26., CW - 40., 17.), 12., false, Al::Left, C::WHITE.a(0.78 * dim));
            g.text(&ago(now - n.ms), r(RIGHT - 40., y + 7., 40., 20.), 11., false, Al::Right, C::WHITE.a(0.7));
            let top_y = y.max(view.y);
            hits.push((r(W - PW, top_y, view.w, (y + ROW).min(view.y + view.h) - top_y), Act::Row(n.id)));
        }
        g.fade = all;
        g.unclip();
    }

    fn popped(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>) {
        let Some(n) = self.pop.and_then(|id| self.notes.iter().find(|n| n.id == id)).cloned() else { return };
        // The card of the round look reaches further out.
        let left = if self.look == Look::Record { POP_X - 20. } else { POP_X };
        let (x, wide) = (left + 14., POP_W - 28.);
        let mut words: String = if n.text.is_empty() { &n.app } else { &n.text }.chars().take(700).collect();
        while g.measure(&words, 15., false, wide) > 197. {
            words = words.chars().take(words.chars().count() - 12).collect::<String>() + "…";
        }
        let th = g.measure(&words, 15., false, wide).max(22.);
        let h = 16. + 32. + 12. + th + 14. + 40. + 16.;
        let y = (self.pop_y - 32.).min(H - h - 8.).max(8.);
        let slide = 16. * (1. - self.p.x);
        g.fade = self.p.x.clamp(0., 1.);
        let q = r(left + slide, y, POP_W, h);
        let edge = round_box(q, 18.);
        let mut line = edge.clone();
        line.push(edge[0]);
        g.shade(q, 18., 1.);
        g.fill(q, 18., self.card());
        hits.push((r(left, y, POP_W, h), Act::Pop));
        let x = x + slide;
        let c = self.app_colour(&n);
        g.rim(&line, q, self.edge().mix(c, 0.35));
        self.badge(g, &n, r(x, y + 16., 32., 32.));
        g.text(&n.who, r(x + 44., y + 13., wide - 44. - 104., 20.), 15., true, Al::Left, C::WHITE);
        let when = match ago(now_ms() - n.ms).as_str() { "now" => "now".into(), t => format!("{t} ago") };
        g.text(&when, r(x + 44., y + 33., wide - 44. - 104., 18.), 13., false, Al::Left, C::WHITE.a(0.65));
        let end = x + wide;
        let on = self.muted.contains(&n.app);
        self.button(g, hits, OUT_OF, end - 84., y + 32., Act::OpenApp(n.id), false, false);
        self.button(g, hits, OFF, end - 50., y + 32., Act::Mute(n.app.clone()), on, false);
        if on {
            g.dot(end - 40., y + 22., 3., self.accent);
        }
        self.button(g, hits, X, end - 16., y + 32., Act::Dismiss(n.id), false, false);
        g.clip(r(x, y + 60., wide, th));
        g.para(&words, r(x, y + 60., wide, 400.), 15., C::WHITE.a(0.92));
        g.unclip();
        let f = r(x, y + 60. + th + 14., wide, 40.);
        let one: String = n.who.split_whitespace().next().unwrap_or("them").chars().take(18).collect();
        self.entry(g, hits, f, None, &format!("Reply to {one}"));
        self.field = r(left + 14. + 10., f.y + 6., wide - 10. - 42., 28.);
        g.fade = 1.;
    }

    /// The box to type in; the real one is laid over it.
    fn entry(&self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, f: R, icon: Option<&'static str>, hint: &str) {
        g.fill(f, 11., self.paper);
        g.ring(f, 11., C::WHITE.a(if self.typing { 0.85 } else { 0.32 + 0.2 * self.warm(&Act::Field) }), 1.);
        let x = if let Some(d) = icon {
            g.icon(d, f.x + 20., f.y + f.h / 2., 17., C::WHITE, false);
            36.
        } else {
            11.
        };
        if !self.typing {
            g.text(hint, r(f.x + x, f.y, f.w - x - 10., f.h), 13., false, Al::Left, C::WHITE.a(0.85));
        }
        hits.push((f, Act::Field));
        if !self.typing && icon.is_some() || self.searching() {
            return;
        }
        let s = r(f.x + f.w - f.h + 5., f.y + 5., f.h - 10., f.h - 10.);
        g.fill(s, 7., if self.typing { self.accent } else { C::WHITE.a(0.1) });
        g.icon(UP, s.x + s.w / 2., s.y + s.h / 2., 16., if self.typing { INK } else { C::WHITE.a(0.6) }, false);
        hits.push((s, Act::Send));
    }

    /// How often something on view moves on by itself, in ms, or 0.
    pub fn ticking(&self) -> u32 {
        if self.under() {
            return self.strip_ticking();
        }
        if self.notched() {
            return self.notch_ticking();
        }
        match self.tab {
            // The record turns, or a second has gone by.
            _ if self.glancing() => if self.song.as_ref().is_some_and(|s| s.playing) && self.style.on[2] && !self.calm() { 30 } else if self.song.is_some() || self.call.is_some() { 500 } else { 0 },
            _ if self.mode != Mode::Open => 0,
            _ if self.flashing() => 300,
            // Nobody can follow sixty pictures a second of a record that stands.
            Tab::Music if self.song.as_ref().is_some_and(|s| s.playing) || self.tabs.alive() => if self.calm() { 120 } else { 15 },
            Tab::Apps if self.on_call() => if self.tabs.alive() { 30 } else { 500 },
            Tab::Clock => self.widgets_tick(),
            Tab::Calendar | Tab::Controls => 5000,
            _ => 0,
        }
    }
    pub fn peek_over(&mut self) {
        if self.notched() && self.mode == Mode::Peek && self.over.is_some() {
            return self.after.push(After::PeekFor(900));
        }
        if self.mode == Mode::Peek && self.drag == Drag::No && (!self.glancing() || self.over.is_none()) {
            self.go(Mode::Shut, 0.);
        }
    }
}

const VINYL: C = C(0.065, 0.062, 0.07, 1.);
/// How much of a change is done after `s` seconds, quick first and then slow.
fn ease(since: Instant, s: f32) -> f32 {
    1. - (1. - (since.elapsed().as_secs_f32() / s).min(1.)).powi(3)
}
/// A colour turned around the circle, with less or another strength and light.
fn spun(c: C, deg: f32, strong: f32, bright: Option<f32>) -> C {
    let v = c.0.max(c.1).max(c.2);
    let d = v - c.0.min(c.1).min(c.2);
    if d < 0.001 {
        return C(bright.unwrap_or(v), bright.unwrap_or(v), bright.unwrap_or(v), c.3);
    }
    let h = 60. * if v == c.0 { ((c.1 - c.2) / d).rem_euclid(6.) } else if v == c.1 { (c.2 - c.0) / d + 2. } else { (c.0 - c.1) / d + 4. };
    hsv((h + deg).rem_euclid(360.), d / v * strong, bright.unwrap_or(v)).a(c.3)
}
/// Buttons that are scrolled out of view cannot be pressed.
fn within(hits: &mut Vec<(R, Act)>, from: usize, v: R) {
    for h in hits.split_off(from) {
        let y = h.0.y.max(v.y);
        let to = (h.0.y + h.0.h).min(v.y + v.h);
        if to > y {
            hits.push((R { y, h: to - y, ..h.0 }, h.1));
        }
    }
}
fn round_box(q: R, rad: f32) -> Vec<(f32, f32)> {
    let rad = rad.min(q.w / 2.).min(q.h / 2.);
    let mut v = Vec::with_capacity(52);
    for (cx, cy, from) in [(q.x + q.w - rad, q.y + q.h - rad, 0f32), (q.x + rad, q.y + q.h - rad, 90.), (q.x + rad, q.y + rad, 180.), (q.x + q.w - rad, q.y + rad, 270.)] {
        v.extend((0..=12).map(|i| (from + i as f32 * 7.5).to_radians().sin_cos()).map(|(s, c)| (cx + c * rad, cy + s * rad)));
    }
    v
}
fn files_file() -> std::path::PathBuf {
    crate::data_dir().join("files.txt")
}
fn files() -> Vec<Item> {
    std::fs::read_to_string(files_file()).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(|l| Item::new(l.into())).collect()
}
/// The notch is new, so it is shown once to everybody; what was there before is
/// written down and can be chosen again at any time.
fn first_look() -> Look {
    let old = std::fs::read_to_string(look_file()).ok();
    let found = old.as_deref().and_then(|s| LOOKS.into_iter().find(|l| l.1 == s.trim())).map(|l| l.0);
    if cfg!(test) {
        return found.unwrap_or(Look::Glass);
    }
    let before = crate::data_dir().join("look before the notch.txt");
    if !before.exists() {
        let _ = std::fs::write(before, old.unwrap_or_default());
        let _ = std::fs::write(look_file(), "Notch");
        return Look::Notch;
    }
    found.unwrap_or(Look::Notch)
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
        a.hear(Msg::Replied { app: "Discord".into(), who: "x".into(), done: crate::reply::Done::Typed }, &mut g);
        a.hear(Msg::Notes(Some(vec![note(1), note(3)])), &mut g);
        a.hear(Msg::Notes(None), &mut g);
        assert!(a.mode == Mode::Open && a.typing && a.pop == Some(2) && a.notes == [note(2)]);
        a.reply("ok");
        // Closed, and now it tells what waited.
        assert!(a.mode == Mode::Peek && a.later.is_empty() && !a.typing && !a.draft && a.notes.is_empty());
    }
    #[test]
    fn a_tap_on_a_message_answers_it() {
        let opened = |rx: &std::sync::mpsc::Receiver<Cmd>| rx.try_iter().filter_map(|c| match c { Cmd::Open { who, .. } => Some(who), _ => None }).collect::<Vec<_>>();
        let (mut a, mut g, rx) = open();
        a.unpop();
        a.after.clear();
        a.act(Act::Row(1));
        assert!(a.pop == Some(1) && a.typing && a.after.contains(&After::ShowField) && opened(&rx).is_empty());
        // Another tap goes over to the other person.
        a.act(Act::Row(2));
        assert!(a.pop == Some(2) && a.typing);
        a.act(Act::OpenApp(2));
        assert!(opened(&rx) == ["Person 2"] && a.mode == Mode::Shut && !a.typing);
        // The one that slides out by itself
        a.hear(Msg::Notes(Some(vec![note(7), note(1)])), &mut g);
        assert!(a.mode == Mode::Peek);
        a.hits = vec![(R { x: 0., y: 0., w: W, h: H }, Act::Peek)];
        a.mouse_down(9., 9.);
        a.mouse_up(9., 9.);
        assert!(a.mode == Mode::Open && a.tab == Tab::Notes && a.pop == Some(7) && a.typing);
        a.reply("on my way");
        assert!(rx.try_iter().any(|c| matches!(c, Cmd::Reply { who, text, .. } if who == "Person 7" && text == "on my way")));
        // Nobody can answer a program, so that opens.
        a.hear(Msg::Notes(Some(vec![Note { app: "Backup".into(), ..note(8) }, note(1)])), &mut g);
        a.mouse_down(9., 9.);
        a.mouse_up(9., 9.);
        assert!(opened(&rx) == ["Person 8"] && a.mode == Mode::Shut);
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
        a.set_seek(W, 0.);
        a.hear(song(11.), &mut g);
        assert_eq!(a.song.as_ref().unwrap().at, 200.);
        a.drag = Drag::No;
        a.hear(song(12.), &mut g);
        assert_eq!(a.song.as_ref().unwrap().at, 12.);
    }
    #[test]
    fn opening_and_closing_goes_on_from_where_it_is() {
        let (mut a, _g, _rx) = open();
        a.unpop();
        for _ in 0..5 {
            a.step(0.016);
        }
        let (x, was) = (a.w.x, a.w.v);
        a.go(Mode::Shut, 0.);
        assert!(x > 1. && a.w.x == x && a.w.v == was && a.w.to < 20.);
        a.step(0.016);
        let x = a.w.x;
        a.go(Mode::Open, 0.);
        assert!(a.w.x == x && a.w.to >= PW);
    }
    fn drawn(a: &mut App, g: &mut Gfx) {
        g.size(W as i32, H as i32).unwrap();
        for _ in 0..200 {
            a.step(0.02);
        }
        g.begin(1.).unwrap();
        a.draw(g);
    }
    /// Presses what is drawn for it, like a hand would.
    fn press(a: &mut App, want: &Act) {
        let q = a.hits.iter().rev().find(|h| h.1 == *want).unwrap_or_else(|| panic!("no {want:?}")).0;
        let (x, y) = (q.x + q.w / 2., q.y + q.h / 2.);
        a.mouse_move(x, y);
        a.mouse_down(x, y);
        a.mouse_up(x, y);
    }
    fn call() -> Call {
        Call { server: "House".into(), channel: "Lounge".into(), since: now_ms(), people: vec![crate::discord::Person { name: "Me".into(), you: true, ..Default::default() }], vol: 1., leave: true, ..Call::default() }
    }
    #[test]
    fn the_pop_up_at_the_edge_has_buttons_that_work() {
        let (mut a, mut g, rx) = open();
        a.unpop();
        a.go(Mode::Shut, 0.);
        a.hear(Msg::Song(Some(Song { title: "t".into(), artist: String::new(), len: 9., at: 1., playing: true })), &mut g);
        // A call shows itself when it begins.
        a.hear(Msg::Call(Some(call())), &mut g);
        assert!(a.mode == Mode::Peek && a.glancing());
        drawn(&mut a, &mut g);
        let _ = rx.try_iter().count();
        for x in [Act::Toggle, Act::Next, Act::CallMute, Act::CallDeaf, Act::CallLeave] {
            press(&mut a, &x);
            assert!(a.mode == Mode::Peek, "{x:?}");
        }
        let sent: Vec<_> = rx.try_iter().filter_map(|c| match c { Cmd::Media(s, _) => Some(s.to_string()), Cmd::Call(d) => Some(format!("{d:?}")), _ => None }).collect();
        assert_eq!(sent, ["toggle", "next", "Mute", "Deafen", "Leave"]);
        // Seen at once, before Discord has answered. Deaf people are muted too.
        assert!(a.call.as_ref().is_some_and(|c| c.mute && c.deaf));
        assert!(!a.song.as_ref().unwrap().playing);
        // The rest of the card opens the page of the call.
        press(&mut a, &Act::Calling(true));
        assert!(a.mode == Mode::Open && a.tab == Tab::Apps && a.calling);
    }
    #[test]
    fn who_talks_is_always_seen() {
        let (mut a, mut g, _rx) = open();
        let mut c = call();
        c.people = (0..7).map(|i| crate::discord::Person { name: format!("P{i}"), ..Default::default() }).collect();
        let names = |a: &App| a.first_four(a.call.as_ref().unwrap()).iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" ");
        a.hear(Msg::Call(Some(c)), &mut g);
        assert_eq!(names(&a), "P0 P1 P2 P3");
        for (who, seen) in [("P1", "P0 P1 P2 P3"), ("P6", "P0 P1 P2 P6"), ("P3 P5 P6", "P0 P6 P5 P3"), ("P0 P1 P2 P3 P4", "P0 P1 P2 P3"), ("nobody", "P0 P1 P2 P3")] {
            a.hear(Msg::Talk(who.split(' ').map(String::from).collect()), &mut g);
            assert_eq!(names(&a), seen, "{who}");
            drawn(&mut a, &mut g);
        }
        // You are there whoever talks, and your sign is on your face.
        let mut c = a.call.clone().unwrap();
        (c.deaf, c.people[6].you) = (true, true);
        a.hear(Msg::Call(Some(c)), &mut g);
        a.hear(Msg::Talk((0..6).map(|i| format!("P{i}")).collect()), &mut g);
        assert_eq!(names(&a), "P6 P0 P1 P2");
        assert!(!App::faceless(a.call.as_ref().unwrap()));
        // Nobody looks for it while it cannot be seen.
        a.switch(Tab::Apps);
        assert!(a.shows_people());
        a.switch(Tab::Music);
        assert!(!a.shows_people());
        a.go(Mode::Shut, 0.);
        assert!(a.shows_people() && a.beside());
        a.look = Look::Notch;
        assert!(a.shows_people());
        a.in_front(true);
        for _ in 0..90 {
            a.step(0.05);
        }
        assert!(a.shows_people() && a.strip_shown());
        a.style.on[9] = false;
        assert!(!a.shows_people());
        a.hear(Msg::Call(None), &mut g);
        assert!(a.talking.is_empty() && !a.shows_people());
    }
    /// Random clicks, pulls, wheels and news, drawn every time.
    #[test]
    fn nothing_that_a_hand_or_the_world_does_breaks_it() {
        use crate::discord::Person;
        let seeds: u32 = std::env::var("EL_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
        let first: u32 = std::env::var("EL_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        for seed in first..first + seeds {
            let mut x = seed.wrapping_mul(2_654_435_761) | 1;
            let mut rnd = move |n: u32| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x % n };
            let (tx, rx) = std::sync::mpsc::channel();
            let (mut a, mut g) = (App::new(tx, rnd(2) == 0), Gfx::new().unwrap());
            g.size(W as i32, H as i32).unwrap();
            let mut trail: Vec<String> = vec![];
            let odd = ["", " ", "a", "नमस्ते 🎉👨‍👩‍👧", "\u{202e}abc\u{0}", "x, y, muted", &"Wort".repeat(400), "\n\n\t", "Riya"];
            for _ in 0..260 {
                let num = |r: u32| [0., 1., -5., 214., 1e9, f32::NAN, f32::INFINITY, 0.004][r as usize % 8];
                let word = |r: u32| odd[r as usize % odd.len()].to_string();
                let what = rnd(38);
                let (px, py) = if rnd(3) == 0 || a.hits.is_empty() { (rnd(W as u32 + 40) as f32 - 20., rnd(H as u32 + 40) as f32 - 20.) } else { let q = a.hits[rnd(a.hits.len() as u32) as usize].0; (q.x + q.w / 2., q.y + q.h / 2.) };
                trail.push(format!("{what} {px:.0},{py:.0} {:?} {:?}", a.mode, a.tab));
                match what {
                    0..=9 => { a.mouse_move(px, py); a.mouse_down(px, py); if rnd(4) == 0 { a.mouse_move(px - rnd(200) as f32, py + 3.); } a.mouse_up(px, py); }
                    10 => { a.mouse_move(px, py); }
                    11 => { a.mouse_gone(); }
                    12 => { a.mouse_down(px, py); a.let_go(); }
                    13 | 14 => { a.wheel([1., -1., 30., -30., 0.2][rnd(5) as usize]); }
                    15 => a.hover_in(),
                    16 => a.hover_out(),
                    17 => a.peek_over(),
                    18 => a.reply(&word(rnd(99))),
                    19 => a.hear(Msg::Notes(if rnd(9) == 0 { None } else { Some((0..rnd(20)).map(|i| Note { id: i + rnd(3), app: ["Discord", "WhatsApp", ""][rnd(3) as usize].into(), who: word(rnd(99)), text: word(rnd(99)), ms: i64::from(rnd(9)) - 4, ..note(i) }).collect()) }), &mut g),
                    20 => a.hear(Msg::Song((rnd(5) > 0).then(|| Song { title: word(rnd(99)), artist: word(rnd(99)), len: num(rnd(99)), at: num(rnd(99)), playing: rnd(2) == 0 })), &mut g),
                    21 => { let l = match rnd(4) { 0 => crate::net::Lyrics::Timed((0..rnd(40)).map(|i| (i as f32 * 3., word(rnd(99)))).collect()), 1 => crate::net::Lyrics::Plain((0..rnd(200)).map(|_| word(rnd(99))).collect()), _ => crate::net::Lyrics::Looking }; let t = a.song.as_ref().map_or(String::new(), |s| s.title.clone()); a.hear(Msg::Lyrics(t, l), &mut g) }
                    22 => a.hear(Msg::Programs((0..rnd(40)).map(|i| crate::system::Proc { name: word(rnd(99)), mb: u64::from(rnd(9000)), windows: vec![1; (i % 3) as usize], title: word(rnd(99)), exe: String::new() }).collect()), &mut g),
                    23 => { let v: Vec<Person> = (0..rnd(30)).map(|i| Person { name: word(rnd(99)), mute: rnd(2) == 0, deaf: rnd(2) == 0, you: i == 3 }).collect(); a.hear(Msg::Call((rnd(4) > 0).then(|| Call { server: word(rnd(99)), channel: word(rnd(99)), since: [0, now_ms(), now_ms() + 99_999, i64::MIN / 4][rnd(4) as usize], people: v, others: rnd(5) as usize, vol: num(rnd(99)), leave: rnd(2) == 0, ..Call::default() })), &mut g) }
                    24 => a.hear(Msg::Moved { joined: (0..rnd(4)).map(|_| word(rnd(99))).collect(), left: (0..rnd(4)).map(|_| word(rnd(99))).collect(), channel: word(rnd(99)) }, &mut g),
                    25 => { let n = rnd(4) as usize; a.hear(Msg::Sources((0..n).map(|i| (format!("{i}"), word(rnd(99)))).collect(), rnd(3) as usize), &mut g) }
                    26 => { a.hear(Msg::Volume(num(rnd(99))), &mut g); let v = (0..rnd(6)).map(|_| word(rnd(99))).collect(); a.hear(Msg::Talk(v), &mut g); }
                    27 => a.files_over(match rnd(3) { 0 => Over::Came, 1 => Over::Left, _ => Over::Dropped(vec![word(rnd(99)).replace('\0', "").into(), std::env::current_exe().unwrap()]) }),
                    28 => a.clip(Clip::Text(word(rnd(99)))),
                    30 => { let (back, over) = (rnd(2) == 0, rnd(2) == 0); a.key_step(back); if over { a.key_press() } else { a.key_slide(1.); } }
                    31 => { a.in_front(rnd(2) == 0); if rnd(2) == 0 { a.reveal(rnd(4) == 0); } }
                    32 => { let n = rnd(9); a.hear(Msg::Mixer((0..n).map(|i| crate::system::Chan { name: word(rnd(99)), exe: String::new(), vol: [0., 1., 0.3][i as usize % 3] }).collect()), &mut g); if a.notched() { a.act(Act::Tab([Tab::Mixer, Tab::More][rnd(2) as usize])); a.act(Act::Turn([notch::Face::Focus, notch::Face::Timer, notch::Face::Watch, notch::Face::Clock][rnd(4) as usize])); if rnd(2) == 0 { a.act(Act::MonthView); } } }
                    33 => { a.screen_full(rnd(2) == 0); a.presence([0, 400_000, 9][rnd(3) as usize]); a.push_mute(); }
                    34 => { a.find = word(rnd(99)); a.sought(); let q = a.find.trim().to_string(); let v = (0..rnd(30)).map(|i| (i as i32, crate::seek::Found { kind: crate::seek::Kind::File, name: word(rnd(99)), about: word(rnd(99)), path: format!("{i}") })).collect(); a.hear(Msg::Found(q, v, true), &mut g); a.pick_step(rnd(5) as i32 - 2); if rnd(3) == 0 { a.hunt_open(); } }
                    35 => { a.act(Act::Tab(Tab::Plan)); let i = plan::ITEMS[rnd(11) as usize].0; a.act([Act::First(i), Act::Last(i), Act::Show(i), Act::Key(rnd(3) as usize), Act::PlanReset][rnd(5) as usize].clone()); a.caught((rnd(2) == 0).then(|| Key { with: rnd(16), key: rnd(256) })); }
                    _ => { a.draft = rnd(3) == 0 && a.typing; a.look = LOOKS[[0, 0, 0, 1, 2, 3, 4][rnd(7) as usize]].0; a.scroll = 0.; a.aim(); a.still = rnd(4) == 0; a.hidden = rnd(9) == 0; }
                }
                a.due();
                for _ in 0..rnd(8) {
                    a.step([0.016, 0.2, 0.][rnd(3) as usize]);
                }
                let at = |m: &str, a: &App| format!("seed {seed}: {m}; w {} h {} scroll {} reach {}\n{}", a.w.x, a.h.x, a.scroll, a.reach, trail[trail.len().saturating_sub(12)..].join("\n"));
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { g.begin(1.).unwrap(); a.draw(&mut g); }));
                assert!(done.is_ok(), "{}", at("drawing", &a));
                assert!(a.w.x.is_finite() && a.h.x.is_finite() && a.scroll.is_finite() && a.reach.is_finite(), "{}", at("not a number", &a));
                assert!(a.hits.iter().all(|(q, _)| q.x.is_finite() && q.y.is_finite() && q.w >= 0. && q.h >= 0.), "{}", at("a button nowhere", &a));
                assert!(!a.typing || a.mode == Mode::Open, "{}", at("typing into a closed panel", &a));
                assert!(a.drag == Drag::No, "{}", at("still pulling", &a));
                assert!(matches!(a.tab, Tab::Music | Tab::Notes) || a.mode != Mode::Open || a.w.x < PW * 0.7 && !a.notched() || a.scroll <= a.reach + 0.5, "{}", at("scrolled past the end", &a));
                assert!(a.tab != Tab::Notes || a.scroll <= a.most() + 0.5, "{}", at("messages out of sight", &a));
                let v = a.view();
                assert!(v.w > 0. && v.h > 0. && v.x >= 0. && v.y >= 0. && v.x + v.w <= W && v.y + v.h <= H, "{}", at("a window of no size", &a));
                assert!(!a.ghost() || a.hits.is_empty(), "{}", at("buttons behind another program", &a));
                assert!(a.later.iter().filter(|l| l.0.app == "Discord").count() <= 5, "{}", at("old news piles up", &a));
                assert!(a.mode == Mode::Open || a.pop.is_none(), "{}", at("a card without the panel", &a));
                assert!(a.mode != Mode::Peek || a.peek.is_some() || a.something(), "{}", at("an empty pop-up", &a));
                a.after.clear();
                let _ = rx.try_iter().count();
            }
        }
        for f in ["todo.txt", "files.txt", "muted.txt", "style.txt", "look.txt", "rems.txt", "hours.txt"] {
            let _ = std::fs::remove_file(crate::data_dir().join(f));
        }
    }
    #[test]
    fn broken_files_do_no_harm() {
        let names = ["todo.txt", "files.txt", "muted.txt", "style.txt", "look.txt", "reminders.txt", "hours.txt", "town.txt", "call.txt"];
        let long = "x".repeat(70_000);
        for s in [&b""[..], b"\n\n\t\t\n", b"\xff\xfe\x00\x01\xd8", b"1\t\n9999999999999999999\t1\t1\tx\n-1\t1\t0\ty\n0\t0\t0\t\n9223372036854775807\t1\t0\tz", "१\tनमस्ते\n=\n==\ncover=-1\nblur=inf".as_bytes(), long.as_bytes()] {
            for n in names {
                std::fs::write(crate::data_dir().join(n), s).unwrap();
            }
            let (tx, _rx) = std::sync::mpsc::channel();
            let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
            a.go(Mode::Open, 0.);
            for (tab, ..) in tabs::TABS {
                for second in [false, true] {
                    a.act(Act::Tab(tab));
                    (a.styling, a.focusing, a.shelf) = (second, second, second);
                    drawn(&mut a, &mut g);
                    a.due();
                }
            }
        }
        for n in names {
            let _ = std::fs::remove_file(crate::data_dir().join(n));
        }
    }
    #[test]
    fn old_news_does_not_pile_up() {
        let (mut a, mut g, _rx) = open();
        a.unpop();
        a.go(Mode::Shut, 0.);
        a.say("own news", "", 1);
        a.later.push((App::own("The timer", "is over"), 9));
        for i in 0..20 {
            a.hear(Msg::Moved { joined: vec![format!("P{i}")], left: vec![], channel: "c".into() }, &mut g);
        }
        // The timer is never dropped for it, and the newest is kept.
        assert!(a.later.len() == 4 && a.later[0].0.who == "The timer" && a.later[3].0.who == "P19");
    }
    #[test]
    fn the_call_volume_stays_under_the_mouse() {
        let (mut a, mut g, _rx) = open();
        a.hear(Msg::Call(Some(call())), &mut g);
        a.drag = Drag::CallVol;
        a.call.as_mut().unwrap().vol = 0.3;
        a.hear(Msg::Call(Some(call())), &mut g);
        assert_eq!(a.call.as_ref().unwrap().vol, 0.3);
        a.drag = Drag::No;
        a.hear(Msg::Call(Some(call())), &mut g);
        assert_eq!(a.call.as_ref().unwrap().vol, 1.);
    }
    #[test]
    fn a_mute_is_a_small_pop_up() {
        let (mut a, mut g, _rx) = open();
        a.unpop();
        a.hear(Msg::Call(Some(call())), &mut g);
        a.hear(Msg::Hushed("Nova".into(), "muted"), &mut g);
        assert!(a.mode == Mode::Open && a.tabs.said.as_ref().is_some_and(|s| s.1 == "Nova muted"));
        a.go(Mode::Shut, 0.);
        let says = |a: &App, w: &str, t: &str| a.mode == Mode::Peek && a.tiny() && a.peek.as_ref().is_some_and(|n| n.who == w && n.text == t);
        a.hear(Msg::Hushed("Nova".into(), "deafened"), &mut g);
        assert!(says(&a, "Nova", "deafened") && a.peek_wide() < PEEK);
        drawn(&mut a, &mut g);
        // The same person again changes it; others wait, the newest two.
        a.hear(Msg::Hushed("Nova".into(), "undeafened"), &mut g);
        assert!(says(&a, "Nova", "undeafened") && a.later.is_empty());
        for (n, w) in [("A", "muted"), ("B", "muted"), ("A", "unmuted"), ("C", "muted")] {
            a.hear(Msg::Hushed(n.into(), w), &mut g);
        }
        assert_eq!(a.later.iter().map(|l| l.0.who.as_str()).collect::<Vec<_>>(), ["A", "C"]);
        a.peek_over();
        assert!(says(&a, "A", "unmuted"));
    }
    #[test]
    fn whoever_joins_is_shown() {
        let (mut a, mut g, _rx) = open();
        a.unpop();
        a.hear(Msg::Call(Some(call())), &mut g);
        let moved = |j: &[&str], l: &[&str]| Msg::Moved { joined: j.iter().map(|s| s.to_string()).collect(), left: l.iter().map(|s| s.to_string()).collect(), channel: "Lounge".into() };
        a.hear(moved(&["Riya"], &[]), &mut g);
        assert!(a.mode == Mode::Open && a.peek.is_none() && a.tabs.said.as_ref().is_some_and(|s| s.1 == "Riya joined"));
        a.go(Mode::Shut, 0.);
        // Both at once are told one after the other.
        a.hear(moved(&["Riya", "Nova", "Maa"], &["Kabir"]), &mut g);
        let says = |a: &App, w: &str, t: &str| a.mode == Mode::Peek && a.peek.as_ref().is_some_and(|n| n.who == w && n.text == t);
        assert!(says(&a, "Riya and 2 more", "joined Lounge"));
        a.peek_over();
        assert!(says(&a, "Kabir", "left Lounge"));
        drawn(&mut a, &mut g);
        press(&mut a, &Act::Peek);
        assert!(a.mode == Mode::Open && a.tab == Tab::Apps && a.calling);
    }
    #[test]
    fn everything_on_every_tab_can_be_reached() {
        let (mut a, mut g, _rx) = open();
        a.unpop();
        a.hear(Msg::Song(Some(Song { title: "t".into(), artist: String::new(), len: 9., at: 1., playing: true })), &mut g);
        a.hear(Msg::Lyrics("t".into(), crate::net::Lyrics::Timed(vec![(0., "a".into()); 90])), &mut g);
        a.hear(Msg::Call(Some(call())), &mut g);
        a.tabs.todo = (0..30).map(|i| (i > 20, format!("{i}"))).collect();
        for (look, _) in LOOKS.into_iter().skip(1) {
            a.look = look;
            for (tab, ..) in tabs::TABS {
                for second in [false, true] {
                    a.act(Act::Tab(tab));
                    (a.big, a.styling, a.focusing, a.calling, a.shelf) = (second, second, second, second, second);
                    drawn(&mut a, &mut g);
                    a.wheel(-90.);
                    assert!(a.scroll <= a.most() + if tab == Tab::Music { 40. } else { 0. });
                    drawn(&mut a, &mut g);
                    for (q, x) in &a.hits {
                        assert!(*x == Act::Body || q.y >= CY - PH / 2. - 1. && q.y + q.h <= CY + PH / 2. + 1. && q.x + q.w <= W + 1., "{look:?} {tab:?} {second} {x:?} {q:?}");
                    }
                }
            }
        }
        a.tabs.todo.clear();
    }
    #[test]
    fn dropped_files_stay_on_the_shelf() {
        let (mut a, _g, rx) = open();
        a.unpop();
        a.go(Mode::Shut, 0.);
        a.files_over(Over::Came);
        assert!(a.mode == Mode::Open && a.tab == Tab::Clips && a.shelf && a.hover_file);
        let me = std::env::current_exe().unwrap();
        a.files_over(Over::Dropped(vec![me.clone(), "Z:\\gone.txt".into()]));
        a.files_over(Over::Dropped(vec![me.clone()]));
        assert!(a.files.len() == 2 && a.files[0].path == me && !a.hover_file && files() == a.files);
        assert!(rx.try_iter().any(|c| matches!(c, Cmd::Thumbs(v) if v.len() == 1)));
        // Pulled a little it goes along with the mouse; only tapped it opens.
        a.hits = vec![(r(0., 0., W, H), Act::File(0))];
        a.mouse_down(9., 9.);
        a.mouse_move(20., 9.);
        a.mouse_up(20., 9.);
        assert!(a.after.contains(&After::HandOut(me)) && !rx.try_iter().any(|c| matches!(c, Cmd::OpenFile(_))));
        a.act(Act::ClipClear);
        assert!(files().is_empty());
    }
    #[test]
    fn a_hidden_button_cannot_be_pressed() {
        let (mut a, mut g, _rx) = open();
        a.unpop();
        g.size(W as i32, H as i32).unwrap();
        for _ in 0..200 {
            a.step(0.02);
        }
        a.act(Act::Tab(Tab::Controls));
        g.begin(1.).unwrap();
        a.draw(&mut g);
        assert!(a.hits.iter().any(|h| h.1 == Act::Bright || h.1 == Act::Styling(true)) && !a.hits.iter().any(|h| matches!(h.1, Act::Row(_))));
    }
    #[test]
    fn a_held_mouse_does_not_keep_drawing() {
        let (mut a, _g, _rx) = open();
        a.unpop();
        std::thread::sleep(std::time::Duration::from_millis(300));
        for _ in 0..400 {
            a.step(0.04);
        }
        a.drag = Drag::Pull { x0: 0., open: true, far: 0. };
        assert!(!a.moving());
        a.let_go();
        assert!(a.drag == Drag::No && a.mode == Mode::Open);
    }
}
