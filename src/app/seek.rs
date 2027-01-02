//! One box for everything: apps, files, windows, tasks, what was copied, and the
//! pages of this program.
use super::*;
use crate::seek::{score, words, Found, Kind};

/// What opens when it is chosen.
#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Path(Found),
    Window(isize),
    Copy(Clip),
    Page(Act),
    Message(u32),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Hit {
    icon: &'static str,
    /// Its own icon, when there is one.
    pic: String,
    name: String,
    about: String,
    what: What,
}
#[derive(Default)]
pub struct Hunt {
    pub hits: Vec<Hit>,
    /// What came from the whole computer, and for which words.
    far: (String, Vec<(i32, Found)>),
    /// The one that Enter opens.
    pub pick: usize,
    busy: bool,
    /// What Enter would have opened before the list changed, and when that was;
    /// and what the mouse was pressed on.
    before: Option<(What, Instant)>,
    held: Option<What>,
}
pub const HIT: f32 = 38.;
impl Hunt {
    pub fn keys(&self) -> HashSet<String> {
        self.hits.iter().map(|h| h.pic.clone()).collect()
    }
}

impl App {
    /// Other words were typed.
    pub fn sought(&mut self) {
        if self.tab != Tab::Search {
            return;
        }
        let q = self.find.trim().to_string();
        self.hunt.busy = !q.is_empty();
        self.hunt.pick = 0;
        self.hunt.before = None;
        self.scroll = 0.;
        let _ = self.tx.send(Cmd::Seek(q));
        self.gather(false);
    }
    pub(super) fn found(&mut self, q: String, v: Vec<(i32, Found)>, done: bool) {
        if q != self.find.trim() {
            return;
        }
        self.hunt.busy = !done;
        self.hunt.far = (q, v);
        self.gather(true);
    }
    /// What the mouse is pressed on is what opens, wherever it goes meanwhile.
    pub(super) fn hunt_held(&mut self) {
        self.hunt.held = if let Some(Act::Hit(i) | Act::HitFolder(i)) = self.down { self.hunt.hits.get(i).map(|h| h.what.clone()) } else { None };
    }
    pub(super) fn enter_hit(&mut self) {
        // Nobody can react to what came in the last moment.
        let was = self.hunt.before.take().filter(|b| b.1.elapsed().as_millis() < 300).and_then(|b| self.hunt.hits.iter().position(|h| h.what == b.0));
        self.hunt.held = None;
        self.open_hit(was.unwrap_or(self.hunt.pick), false);
    }
    /// Opened from the keyboard, ready to type.
    pub fn hunt_open(&mut self) {
        if self.mode != Mode::Open {
            return;
        }
        self.by = CY;
        self.act(Act::Tab(Tab::Search));
    }
    /// Puts together what is known here and what came from the computer.
    pub(super) fn gather(&mut self, same: bool) {
        let was = self.hunt.hits.get(self.hunt.pick).map(|h| h.what.clone()).filter(|_| same);
        let want = words(&self.find);
        let mut v: Vec<(i32, Hit)> = vec![];
        let mut add = |s: Option<i32>, more: i32, icon, pic: &str, name: &str, about: String, what| if let Some(s) = s {
            v.push((s + more, Hit { icon, pic: pic.into(), name: name.into(), about, what }));
        };
        for p in self.tabs.programs.iter().filter(|p| !p.windows.is_empty()) {
            let s = score(&p.name, &want).into_iter().chain(score(&p.title, &want).map(|s| s - 20)).max();
            add(s, 80, WINDOW, &p.exe, &p.name, if p.title.is_empty() { "Open window".into() } else { p.title.clone() }, What::Window(p.windows[0]));
        }
        for (d, t) in &self.tabs.todo {
            add(score(t, &want), 20, CHECKS, "", t, if *d { "Task, done" } else { "Task" }.into(), What::Page(Act::Tab(Tab::Todo)));
        }
        for c in &self.tabs.clips {
            if let Clip::Text(s) = c {
                let line: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
                add(score(&line, &want), 0, CLIPS, "", &line, "Copied text. Press to copy it again".into(), What::Copy(c.clone()));
            }
        }
        for n in &self.notes {
            let s = score(&n.who, &want).into_iter().chain(score(&n.text, &want).map(|s| s - 30)).max();
            add(s, 25, INBOX, &crate::photos::key(n), &n.who, format!("{}: {}", n.app, n.text), What::Message(n.id));
        }
        for m in &self.wid.rems {
            add(score(&m.text, &want), 20, CALENDAR, "", &m.text, "Reminder".into(), What::Page(Act::Tab(Tab::Calendar)));
        }
        let own = plan::ITEMS.iter().filter(|i| i.0 != plan::Item::Search).map(|i| (i.0.act(), i.1, i.2)).chain([(Act::Calling(true), PHONES, "Discord call"), (Act::Tab(Tab::Plan), SORT, "Customize"), (Act::Styling(true), PALETTE, "Appearance"), (Act::Shot, SNIP, "Screenshot"), (Act::Record, REC, "Record the screen")]);
        for (a, d, n) in own {
            add(score(n, &want), 30, d, "", n, "EdgeLight".into(), What::Page(a));
        }
        if self.hunt.far.0 == self.find.trim() {
            for (s, f) in &self.hunt.far.1 {
                let d = match f.kind { Kind::App => GRID, Kind::File => FILE, Kind::Folder => FOLDER };
                // An app that is open already stands there as its window.
                if f.kind == Kind::App && self.tabs.programs.iter().any(|p| !p.windows.is_empty() && p.name.eq_ignore_ascii_case(&f.name)) {
                    continue;
                }
                v.push((*s, Hit { icon: d, pic: format!("{}{}", crate::seek::ICON, f.path), name: f.name.clone(), about: f.about.clone(), what: What::Path(f.clone()) }));
            }
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.truncate(30);
        self.hunt.hits = v.into_iter().map(|x| x.1).collect();
        let at = was.as_ref().and_then(|w| self.hunt.hits.iter().position(|h| h.what == *w));
        if self.hunt.pick > 0 {
            // What the keyboard is on stays the same thing.
            self.hunt.pick = at.unwrap_or(0);
        } else if let Some(w) = was.filter(|_| at != Some(0)) {
            self.hunt.before = Some((w, Instant::now()));
        }
    }
    pub fn pick_step(&mut self, by: i32) {
        let n = self.hunt.hits.len() as i32;
        if n == 0 || self.tab != Tab::Search {
            return;
        }
        self.hunt.pick = (self.hunt.pick as i32 + by).rem_euclid(n) as usize;
        let (at, high) = (self.hunt.pick as f32 * HIT, self.hunt_view);
        self.scroll = self.scroll.clamp((at + HIT - high).max(0.), at);
    }
    pub(super) fn open_hit(&mut self, i: usize, folder: bool) {
        let i = self.hunt.held.take().and_then(|w| self.hunt.hits.iter().position(|h| h.what == w)).unwrap_or(i);
        let Some(h) = self.hunt.hits.get(i).cloned() else { return };
        self.unpop();
        match h.what {
            What::Path(f) => {
                let _ = self.tx.send(if folder { Cmd::InFolder(f.path) } else { Cmd::OpenFile(f.path) });
                self.go(Mode::Shut, 0.);
            }
            What::Window(w) => {
                let _ = self.tx.send(Cmd::Switch(w));
                self.go(Mode::Shut, 0.);
            }
            What::Copy(c) => {
                self.after.push(After::Copy(c));
                self.flash("Copied");
            }
            What::Page(a) => {
                self.act(a);
                if self.over.is_none() && self.mode == Mode::Open {
                    // Opened from the keyboard, so the mouse need not be there.
                    self.key_ready();
                }
            }
            What::Message(id) => {
                self.act(Act::Tab(Tab::Notes));
                self.act(Act::Row(id));
            }
        }
    }
    /// The list under the box.
    pub(super) fn hunt_list(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, q: R) {
        let (x, w, end) = (q.x, q.w, q.x + q.w);
        self.hunt_view = q.h;
        if self.hunt.hits.is_empty() {
            let s = if self.find.trim().is_empty() { "Apps, files, tasks, messages, clipboard" } else if self.hunt.busy { "Searching…" } else { "Nothing found" };
            return g.text(s, r(x, q.y, w, 34.), 13., false, Al::Left, C::WHITE.a(0.68));
        }
        let from = hits.len();
        g.clip(r(x - 8., q.y, w + 16., q.h));
        for i in 0..self.hunt.hits.len() {
            let y = q.y + i as f32 * HIT - self.scroll;
            if y + HIT <= q.y || y >= q.y + q.h {
                continue;
            }
            let h = self.hunt.hits[i].clone();
            let (a, f) = (Act::Hit(i), Act::HitFolder(i));
            let (hot, on) = (self.hot(&a) || self.hot(&f), self.hunt.pick == i);
            if on || hot {
                g.fill(r(x - 6., y + 1., w + 12., HIT - 2.), 9., C::WHITE.a(if on { 0.16 } else { 0.07 }));
            }
            let c = r(x, y + 6., 26., 26.);
            if h.pic.is_empty() || !g.pic(&h.pic, c, if matches!(h.what, What::Message(_)) { 13. } else { 5. }) {
                g.fill(c, 7., C::WHITE.a(0.1));
                g.icon(h.icon, c.x + 13., c.y + 13., 16., C::WHITE.a(0.9), false);
            }
            let side = if on { 30. } else { 0. } + if hot && matches!(&h.what, What::Path(f) if f.kind != Kind::App) { 32. } else { 0. };
            g.text(&h.name, r(x + 38., y + 1., w - 38. - side, 20.), 13., true, Al::Left, C::WHITE);
            g.text(&h.about, r(x + 38., y + 18., w - 38. - side, 17.), 11.5, false, Al::Left, C::WHITE.a(0.62));
            hits.push((r(x - 6., y, w + 12., HIT), a));
            if on {
                g.icon(ENTER, end - 11., y + HIT / 2., 15., C::WHITE.a(0.6), false);
            }
            if side > 30. {
                self.button(g, hits, OPEN_FOLDER, end - if on { 40. } else { 12. }, y + HIT / 2., f, false, false);
            }
        }
        g.unclip();
        within(hits, from, q);
        self.reach = (self.hunt.hits.len() as f32 * HIT - q.h).max(0.);
        if self.reach > 0. {
            let h = (q.h * q.h / (q.h + self.reach)).max(18.);
            g.fill(r(end + 5., q.y + (q.h - h) * (self.scroll / self.reach).clamp(0., 1.), 2.5, h), 1.2, C::WHITE.a(0.35));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_box_finds_everything() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
        for look in LOOKS {
            a.look = look.0;
            a.hunt = Hunt::default();
            a.tabs.todo = vec![(false, "Call Spotify support".into())];
            a.tabs.clips = vec![Clip::Text("spotify:track:42".into())];
            a.hear(Msg::Programs(vec![crate::system::Proc { name: "Spotify".into(), mb: 9, windows: vec![7], title: "Still Water".into(), exe: String::new() }]), &mut g);
            a.go(Mode::Open, 0.);
            a.act(Act::Tab(Tab::Search));
            assert!(a.typing && a.searching() && a.after.contains(&After::ShowField));
            let _ = rx.try_iter().count();
            a.find = "spot ".into();
            a.sought();
            assert!(rx.try_iter().any(|c| matches!(c, Cmd::Seek(q) if q == "spot")));
            assert!(a.hunt.hits.len() == 3 && a.hunt.hits[0].what == What::Window(7));
            let f = |kind, name: &str| Found { kind, name: name.into(), about: "Music".into(), path: format!("C:\\{name}") };
            // Answers to older words are not shown; the app stands there already.
            a.hear(Msg::Found("spo".into(), vec![(999, f(Kind::File, "old.txt"))], true), &mut g);
            assert_eq!(a.hunt.hits.len(), 3);
            a.pick_step(1);
            let was = a.hunt.hits[1].clone();
            a.hear(Msg::Found("spot".into(), vec![(400, f(Kind::App, "Spotify")), (399, f(Kind::File, "Spot.mp3"))], true), &mut g);
            assert!(a.hunt.hits.len() == 4 && a.hunt.hits[a.hunt.pick] == was);
            for _ in 0..60 { a.step(0.02); }
            for _ in 0..2 { let v = a.view(); g.size(v.w as i32, v.h as i32).unwrap(); g.begin(1.).unwrap(); a.draw(&mut g); }
            assert!(a.hits.iter().any(|h| h.1 == Act::Hit(0)));
            // Something better comes in the very moment of Enter.
            a.hunt.pick = 0;
            let first = a.hunt.hits[0].what.clone();
            a.hear(Msg::Found("spot".into(), vec![(900, f(Kind::File, "spot")), (399, f(Kind::File, "Spot.mp3"))], true), &mut g);
            assert!(a.hunt.hits[0].what != first && a.hunt.before.as_ref().is_some_and(|b| b.0 == first));
            a.hunt.before = None;
            let i = a.hunt.hits.iter().position(|h| h.name == "Spot.mp3").unwrap();
            a.hunt.pick = i;
            a.reply("spot");
            assert!(a.mode == Mode::Shut && !a.typing && rx.try_iter().any(|c| matches!(c, Cmd::OpenFile(p) if p == "C:\\Spot.mp3")), "{:?}", look.1);
            a.after.clear();
        }
        a.pick_step(1);
        a.open_hit(99, false);
    }
}
