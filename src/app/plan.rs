//! What stands where: the order of the icons, which of them are there, the place
//! on the screen and the keys. And the page where all of that is chosen.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Music,
    Mixer,
    Clock,
    Tasks,
    Clips,
    Files,
    Search,
    Inbox,
    Calendar,
    Apps,
    Controls,
}
/// In the order they have until somebody sorts them.
pub const ITEMS: [(Item, &str, &str); 11] = [
    (Item::Music, MUSIC, "Music"), (Item::Mixer, VOL, "Volume"), (Item::Clock, STOPWATCH, "Clock"), (Item::Tasks, CHECKS, "Tasks"), (Item::Clips, CLIPS, "Clipboard"), (Item::Files, FOLDER, "Files"),
    (Item::Search, SEARCH, "Search"), (Item::Inbox, INBOX, "Inbox"), (Item::Calendar, CALENDAR, "Calendar"), (Item::Apps, GRID, "Apps"), (Item::Controls, SLIDERS, "Controls"),
];
impl Item {
    pub fn show(self) -> (&'static str, &'static str) {
        let x = ITEMS[self as usize];
        (x.1, x.2)
    }
    pub fn act(self) -> Act {
        Act::Tab(match self {
            Self::Music => Tab::Music,
            Self::Mixer => Tab::Mixer,
            Self::Clock => Tab::Clock,
            Self::Tasks => Tab::Todo,
            Self::Clips => Tab::Clips,
            Self::Files => return Act::Files,
            Self::Search => Tab::Search,
            Self::Inbox => Tab::Notes,
            Self::Calendar => Tab::Calendar,
            Self::Apps => Tab::Apps,
            Self::Controls => Tab::Controls,
        })
    }
}
/// How many icons are always in sight in the notch, beside More and the call.
pub const TOP: usize = 8;

/// Keys that work in every program.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key {
    /// As Windows counts them: Alt 1, Ctrl 2, Shift 4, Windows 8.
    pub with: u32,
    pub key: u32,
}
impl Key {
    /// Whether it may be one: a letter alone would be gone for every program.
    pub fn fits(self) -> bool {
        let f = (0x70..=0x87).contains(&self.key);
        // Ctrl+C and the like belong to the programs.
        let letter = (0x30..=0x5a).contains(&self.key) || self.key == 0x20;
        let held = if letter { self.with & 8 != 0 || self.with.count_ones() > 1 } else { f || self.with & 0b1011 != 0 };
        self.word().is_some() && held && !(self.key == 0x7b && self.with == 0)
    }
    fn word(self) -> Option<String> {
        Some(match self.key {
            k @ (0x30..=0x39 | 0x41..=0x5a) => char::from(k as u8).to_string(),
            k @ 0x70..=0x87 => format!("F{}", k - 0x6f),
            k @ 0x60..=0x69 => format!("Num {}", k - 0x60),
            0x20 => "Space".into(),
            0x13 => "Pause".into(),
            0x21 => "Page Up".into(),
            0x22 => "Page Down".into(),
            0x23 => "End".into(),
            0x24 => "Home".into(),
            0x2d => "Insert".into(),
            _ => return None,
        })
    }
    pub fn say(self) -> String {
        let mut s = String::new();
        for (bit, n) in [(2, "Ctrl+"), (1, "Alt+"), (4, "Shift+"), (8, "Win+")] {
            if self.with & bit != 0 {
                s += n;
            }
        }
        s + &self.word().unwrap_or_default()
    }
}
/// What the keys do.
pub const KEYS: [&str; 4] = ["Open EdgeLight", "Search", "Mute in Discord", "Restart EdgeLight"];

#[derive(Clone, PartialEq, Debug)]
pub struct Plan {
    /// All of them, the hidden ones too.
    pub order: Vec<Item>,
    pub hidden: Vec<Item>,
    /// Somebody has sorted them.
    pub sorted: bool,
    /// How far along the top edge the notch is, and how far down the side.
    pub across: f32,
    pub down: f32,
    pub keys: [Option<Key>; 4],
}
impl Plan {
    pub fn new() -> Self {
        let k = |key: u8| Some(Key { with: 3, key: u32::from(key) });
        Self { order: ITEMS.map(|i| i.0).to_vec(), hidden: vec![], sorted: false, across: 0.5, down: 0.5, keys: [k(b'E'), k(b'F'), k(b'M'), k(b'R')] }
    }
    fn file() -> std::path::PathBuf {
        crate::data_dir().join("places.txt")
    }
    pub fn load() -> Self {
        if cfg!(test) { Self::new() } else { Self::read(&std::fs::read_to_string(Self::file()).unwrap_or_default()) }
    }
    /// What is missing or makes no sense stays as it was made.
    fn read(s: &str) -> Self {
        let mut o = Self::new();
        let items = |v: &str| {
            let mut all: Vec<Item> = vec![];
            for i in v.split(',').filter_map(|n| ITEMS.iter().find(|i| i.2 == n)).map(|i| i.0) {
                if !all.contains(&i) {
                    all.push(i);
                }
            }
            all
        };
        for (k, v) in s.lines().filter_map(|l| l.split_once('=')) {
            let part = v.parse::<f32>().ok().filter(|v| (0. ..=1.).contains(v));
            match k {
                "order" => {
                    let mut v = items(v);
                    o.sorted = v.len() > 1;
                    // New ones come at the end.
                    v.extend(ITEMS.iter().map(|i| i.0).filter(|i| !v.contains(i)).collect::<Vec<_>>());
                    o.order = v;
                }
                "hidden" => o.hidden = items(v),
                "across" => o.across = part.unwrap_or(0.5),
                "down" => o.down = part.unwrap_or(0.5),
                _ => if let Some(i) = k.strip_prefix("key ").and_then(|i| i.parse::<usize>().ok()).filter(|i| *i < KEYS.len()) {
                    let key = v.split_once('+').and_then(|(a, b)| Some(Key { with: a.parse().ok().filter(|w| *w < 16)?, key: b.parse().ok()? }));
                    o.keys[i] = if v == "none" { None } else { key.filter(|k| k.fits()).or(o.keys[i]) };
                },
            }
        }
        if o.hidden.len() >= ITEMS.len() {
            o.hidden.clear();
        }
        o
    }
    fn write(&self) -> String {
        let names = |v: &[Item]| v.iter().map(|i| i.show().1).collect::<Vec<_>>().join(",");
        let keys: String = self.keys.iter().enumerate().map(|(i, k)| format!("key {i}={}\n", k.map_or("none".into(), |k| format!("{}+{}", k.with, k.key)))).collect();
        let order = if self.sorted { format!("order={}\n", names(&self.order)) } else { String::new() };
        format!("{order}hidden={}\nacross={:.3}\ndown={:.3}\n{keys}", names(&self.hidden), self.across, self.down)
    }
    pub fn save(&self) {
        tabs::save(&Self::file(), &self.write());
    }
    pub fn seen(&self) -> Vec<Item> {
        self.order.iter().copied().filter(|i| !self.hidden.contains(i)).collect()
    }
    /// Takes one out and puts it before the one that is at this place now.
    fn put(&mut self, i: Item, to: usize) {
        self.order.retain(|x| *x != i);
        self.order.insert(to.min(self.order.len()), i);
        self.sorted = true;
    }
}

const ROW_H: f32 = 32.;
/// The rows while they are sorted: where each one is drawn now, from the top of
/// the page, and where the hand holds the one that is pulled.
#[derive(Default)]
pub struct Sorting {
    at: Vec<(Item, f32)>,
    drawn: Option<Instant>,
    grab: f32,
    y: f32,
    pub moving: bool,
}
impl App {
    /// The tabs beside the panel, in their order.
    pub(super) fn side_tabs(&self) -> Vec<(Act, &'static str, &'static str)> {
        let all: Vec<_> = tabs::TABS.into_iter().chain([(Tab::Search, SEARCH, "Search")]).collect();
        if !self.plan.sorted && self.plan.hidden.is_empty() {
            return all.into_iter().map(|(t, d, n)| (Act::Tab(t), d, n)).collect();
        }
        let order: Vec<Act> = if self.plan.sorted { self.plan.seen().into_iter().map(Item::act).collect() } else { let seen: Vec<Act> = self.plan.seen().into_iter().map(Item::act).collect(); all.iter().map(|t| Act::Tab(t.0)).filter(|a| seen.contains(a)).collect() };
        order.into_iter().filter_map(|a| all.iter().find(|t| Act::Tab(t.0) == a).map(|t| (a, t.1, t.2))).collect()
    }
    pub(super) fn plan_act(&mut self, a: Act) {
        match a {
            Act::Show(i) => {
                if self.plan.hidden.contains(&i) {
                    self.plan.hidden.retain(|x| *x != i);
                } else if self.plan.seen().len() > 1 {
                    self.plan.hidden.push(i);
                }
            }
            Act::First(i) => self.plan.put(i, 0),
            Act::Last(i) => self.plan.put(i, ITEMS.len()),
            Act::Key(i) => {
                self.catching = (self.catching != Some(i)).then_some(i);
                return self.after.push(After::Listen);
            }
            Act::PlanReset => {
                self.plan = Plan::new();
                self.after.extend([After::Keys, After::Place]);
            }
            _ => {}
        }
        self.plan.save();
    }
    /// A key was pressed while one is being chosen. None means no key at all.
    pub fn caught(&mut self, k: Option<Key>) {
        let Some(i) = self.catching else { return };
        if let Some(k) = k {
            if !k.fits() {
                return self.flash("Hold Ctrl and Alt with it");
            }
            if self.plan.keys.iter().enumerate().any(|(j, x)| j != i && *x == Some(k)) {
                return self.flash("Already used above");
            }
        }
        self.catching = None;
        self.plan.keys[i] = k;
        self.plan.save();
        self.after.push(After::Keys);
    }
    /// Windows did not give it to us: another program has it.
    pub fn key_taken(&mut self, i: usize, lost: bool) {
        self.taken[i] = lost;
    }
    /// Another program has the keys, so these are taken instead.
    pub fn other_keys(&mut self, i: usize, k: Key) {
        let old = self.plan.keys[i].map_or(String::new(), Key::say);
        self.plan.keys[i] = Some(k);
        self.plan.save();
        self.say(&k.say(), &format!("{}. Another app has {old}", KEYS[i]), 7000);
    }
    /// Let go, or the mouse was taken away.
    pub(super) fn pulled_plan(&mut self, d: Drag) {
        self.plan.save();
        if d == Drag::Spot {
            self.after.push(After::Place);
        }
    }
    pub(super) fn pull_plan(&mut self, d: Drag, x: f32, y: f32) {
        match d {
            Drag::Spot => {
                let (q, notch) = (self.spot_at, self.notched());
                let k = if notch { (x - self.nudge() - q.x) / q.w } else { (y - q.y) / q.h }.clamp(0., 1.);
                // The middle is easy to hit.
                let k = if (k - 0.5).abs() < 0.05 { 0.5 } else { k };
                if notch { self.plan.across = k } else { self.plan.down = k }
            }
            Drag::Sort(i) => {
                self.sorting.y = y;
                // The middle of the row counts, not the finger on it.
                let mid = y - self.sorting.grab + ROW_H / 2.;
                if let Some(to) = self.sort_at.iter().min_by(|a, b| (a.1 - mid).abs().total_cmp(&(b.1 - mid).abs())).map(|a| a.0).filter(|t| *t != i) {
                    let to = self.plan.order.iter().position(|x| *x == to).unwrap_or(0);
                    self.plan.put(i, to);
                }
                let (top, low) = self.sort_view;
                let by = if y < top + 16. { -7. } else if y > low - 16. { 7. } else { 0. };
                self.scroll = (self.scroll + by).clamp(0., self.reach);
            }
            _ => {}
        }
    }
    /// A row is taken: the hand keeps the place on it where it took it.
    pub(super) fn take_row(&mut self, i: Item, y: f32) {
        let at = self.sort_at.iter().find(|a| a.0 == i).map_or(y, |a| a.1 - ROW_H / 2.);
        (self.sorting.grab, self.sorting.y) = (y - at, y);
    }
    /// Where a row that belongs at `to` is drawn now.
    fn glide(&mut self, i: Item, to: f32, k: f32) -> f32 {
        let Some(a) = self.sorting.at.iter_mut().find(|a| a.0 == i) else {
            self.sorting.at.push((i, to));
            return to;
        };
        a.1 += (to - a.1) * k;
        if (to - a.1).abs() < 0.3 { a.1 = to } else { self.sorting.moving = true }
        a.1
    }
    fn plan_row(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, i: Item, x: f32, y: f32, w: f32) {
        let (d, name) = i.show();
        let (there, end, held) = (!self.plan.hidden.contains(&i), x + w, self.drag == Drag::Sort(i));
        let (q, a) = (r(x, y, w, ROW_H), Act::Sort(i));
        let (first, last, show) = (Act::First(i), Act::Last(i), Act::Show(i));
        let hot = self.drag == Drag::No && [&a, &first, &last, &show].iter().any(|a| self.hot(a));
        if held {
            // Lifted off the others.
            g.shade(r(x - 6., y + 1., w + 12., ROW_H - 2.), 9., 0.6);
            g.fill(r(x - 7., y, w + 14., ROW_H), 10., self.paper.mix(C::WHITE, 0.2).a(1.));
            g.ring(r(x - 7., y, w + 14., ROW_H), 10., C::WHITE.a(0.3), 1.);
        } else if hot {
            g.fill(r(x - 6., y + 1., w + 12., ROW_H - 2.), 9., C::WHITE.a(0.07));
        }
        let dim = if there { 1. } else { 0.45 };
        for k in 0..6 {
            g.dot(x + 4. + (k % 2) as f32 * 5., y + 11. + (k / 2) as f32 * 5., 1.25, C::WHITE.a(if held || hot { 0.95 } else { 0.45 }));
        }
        g.icon(d, x + 33., y + 16., 17., C::WHITE.a(dim), false);
        g.text(name, r(x + 54., y, 90., ROW_H), 13.5, held, Al::Left, C::WHITE.a(dim));
        hits.push((q, a));
        if hot && there {
            for (k, (s, a)) in [("First", first), ("Last", last)].into_iter().enumerate() {
                let p = r(end - 136. + k as f32 * 46., y + 6., 42., 20.);
                g.fill(p, 10., C::WHITE.a(0.12 + 0.14 * self.warm(&a)));
                g.text(s, p, 11.5, false, Al::Mid, C::WHITE);
                hits.push((p, a));
            }
        }
        self.switch_at(g, end - 34., y + 6.5, there, &show);
        hits.push((r(end - 40., y, 42., ROW_H), show));
    }
    /// Everything between `q.x` and its right side; what is too much scrolls.
    pub(super) fn plan_page(&mut self, g: &mut Gfx, hits: &mut Vec<(R, Act)>, q: R) {
        let (x, w, end) = (q.x, q.w, q.x + q.w);
        let notch = self.notched();
        let view = r(x - 8., q.y, w + 16., q.h);
        let from = hits.len();
        g.clip(view);
        let y0 = q.y - self.scroll;
        let mut y = y0;
        let head = |g: &mut Gfx, s: &str, y: f32| g.text(s, r(x, y, w, 22.), 14., true, Al::Left, C::WHITE);

        head(g, "Place", y);
        y += 26.;
        // A small screen with the mark on its edge.
        let s = r(x, y, 124., 70.);
        g.fill(s, 8., C::WHITE.a(0.07));
        g.ring(s, 8., C::WHITE.a(0.3), 1.);
        g.fill(r(s.x + 8., s.y + 62., 108., 3.), 1.5, C::WHITE.a(0.16));
        let k = self.warm(&Act::Spot).max(f32::from(u8::from(self.drag == Drag::Spot)));
        let c = self.accent.mix(C::WHITE, 0.25 + 0.5 * k);
        let (m, say) = if notch {
            self.spot_at = r(s.x + 18., s.y, s.w - 36., s.h);
            (r(self.spot_at.x + self.spot_at.w * self.plan.across - 14., s.y, 28., 7. + k), side(self.plan.across, "Left", "Right"))
        } else {
            self.spot_at = r(s.x, s.y + 18., s.w, s.h - 36.);
            (r(s.x + s.w - 7. - k, self.spot_at.y + self.spot_at.h * self.plan.down - 12., 7. + k, 24.), side(self.plan.down, "Top", "Bottom"))
        };
        g.fill(m, 3.5, c);
        hits.push((s, Act::Spot));
        g.text(&say, r(x + 140., y + 6., w - 140., 20.), 14., true, Al::Left, C::WHITE);
        g.para(if notch { "Drag the mark to move the notch along the top edge." } else { "Drag the mark to move the panel up or down the side." }, r(x + 140., y + 28., w - 140., 44.), 12.5, C::WHITE.a(0.7));
        y += 84.;

        head(g, "Icons", y);
        y += 22.;
        g.text(if notch { "Drag to sort. The first eight are always in sight." } else { "Drag to sort." }, r(x, y, w, 18.), 12.5, false, Al::Left, C::WHITE.a(0.7));
        y += 24.;
        self.sort_at.clear();
        self.sort_view = (view.y, view.y + view.h);
        let (now, calm) = (Instant::now(), self.calm());
        let dt = self.sorting.drawn.replace(now).map_or(9., |t| (now - t).as_secs_f32());
        if dt > 0.4 && !matches!(self.drag, Drag::Sort(_)) {
            // The page was away: nothing glides into place.
            self.sorting.at.clear();
        }
        let k = if calm { 1. } else { 1. - (-dt.min(0.05) * 19.).exp() };
        self.sorting.moving = false;
        let (mut n, mut above) = (0, None);
        for i in self.plan.order.clone() {
            let there = !self.plan.hidden.contains(&i);
            // At the side these two belong to other pages.
            if !notch && matches!(i, Item::Mixer | Item::Files) {
                continue;
            }
            if notch && there && n == TOP {
                g.text("Under More", r(x, y, 90., 22.), 12., false, Al::Left, C::WHITE.a(0.6));
                g.fill(r(x + 76., y + 11., w - 76., 1.), 0., C::WHITE.a(0.18));
                y += 22.;
            }
            n += usize::from(there);
            self.sort_at.push((i, y + ROW_H / 2.));
            if self.drag == Drag::Sort(i) {
                // In the hand, and drawn last, above the others.
                let at = (self.sorting.y - self.sorting.grab).min(view.y + view.h - ROW_H + 8.).max(view.y - 8.);
                self.sorting.at.retain(|a| a.0 != i);
                self.sorting.at.push((i, at - y0));
                above = Some((i, at));
            } else {
                let at = y0 + self.glide(i, y - y0, k);
                self.plan_row(g, hits, i, x, at, w);
            }
            y += ROW_H;
        }
        if let Some((i, at)) = above {
            self.plan_row(g, hits, i, x, at, w);
        }
        y += 12.;

        head(g, "Shortcuts", y);
        y += 26.;
        for (i, name) in KEYS.into_iter().enumerate() {
            let a = Act::Key(i);
            let on = self.catching == Some(i);
            let lost = self.taken[i] && self.plan.keys[i].is_some() && !on;
            g.text(name, r(x, y, 130., 30.), 13., false, Al::Left, C::WHITE);
            let s = if on { "Press keys, or Esc".into() } else { self.plan.keys[i].map_or("None".into(), Key::say) };
            let wide = (g.across(&s, 12.5) + 22.).max(64.);
            let p = r(end - wide, y + 3., wide, 24.);
            g.fill(p, 8., if on { self.accent.a(0.9) } else { C::WHITE.a(0.1 + 0.08 * self.warm(&a)) });
            g.text(&s, p, 12.5, on, Al::Mid, if on { INK } else { C::WHITE });
            if lost {
                g.text("used by another app", r(end - wide - 126., y, 120., 30.), 11.5, false, Al::Right, C(1., 0.55, 0.53, 1.));
            }
            hits.push((p, a));
            y += 30.;
        }
        g.text("Hold the mute keys to mute only while held.", r(x, y, w, 18.), 12., false, Al::Left, C::WHITE.a(0.6));
        y += 30.;

        for (i, name) in [(9, "Discord call"), (6, ""), (10, "Lyrics"), (7, ""), (8, "When you come back")] {
            // The side panel has no place for them.
            let name = if i == 10 && !notch { continue } else if i == 7 && !notch { "Lyrics" } else { name };
            if !name.is_empty() {
                y += if i == 9 { 0. } else { 10. };
                head(g, name, y);
                y += 26.;
            }
            let (q, a) = (r(x, y, w, 32.), Act::Flag(i));
            g.text(style::FLAGS[i].1, q, 13., false, Al::Left, C::WHITE);
            self.switch_at(g, end - 34., y + 6.5, self.style.on[i], &a);
            hits.push((q, a));
            y += 32.;
        }
        y += 10.;
        head(g, "If something is stuck", y);
        y += 28.;
        let wide = (w - 10.) / 2.;
        for (i, (s, a)) in [("Refresh", Act::Refresh), ("Restart", Act::Restart)].into_iter().enumerate() {
            let q = r(x + i as f32 * (wide + 10.), y, wide, 30.);
            g.fill(q, 10., C::WHITE.a(0.1 + 0.08 * self.warm(&a)));
            g.text(s, q, 13., false, Al::Mid, C::WHITE);
            hits.push((q, a));
        }
        y += 36.;
        g.unclip();
        within(hits, from, view);
        self.reach = (y - y0 + 6. - view.h).max(0.);
    }
}
fn side(k: f32, a: &str, b: &str) -> String {
    match k {
        k if k < 0.02 => a.into(),
        k if k > 0.98 => b.into(),
        k if (k - 0.5).abs() < 0.005 => "Middle".into(),
        k if k < 0.5 => format!("{a} of the middle").replace("Top of", "Above").replace("Bottom of", "Below"),
        _ => format!("{b} of the middle").replace("Top of", "Above").replace("Bottom of", "Below"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_chosen_is_kept() {
        let mut p = Plan::new();
        assert!(Plan::read(&p.write()) == p && !p.sorted);
        p.put(Item::Controls, 0);
        p.put(Item::Music, 99);
        p.hidden = vec![Item::Files, Item::Apps];
        (p.across, p.down, p.keys) = (0.25, 1., [None, Some(Key { with: 6, key: 0x20 }), Some(Key { with: 0, key: 0x77 }), None]);
        assert_eq!(Plan::read(&p.write()), p);
        assert!(p.order[0] == Item::Controls && p.order[10] == Item::Music && p.seen().len() == 9);
        // Odd files are no trouble, and everything is still there once.
        let o = Plan::read("order=Tasks,Tasks,Nonsense,Music\nhidden=Music,Volume,Clock,Tasks,Clipboard,Files,Search,Inbox,Calendar,Apps,Controls\nacross=7\nkey 0=0+65\nkey 9=3+65\nkey 1=x\nkey 2=none");
        assert!(o.order.len() == 11 && o.order[..2] == [Item::Tasks, Item::Music] && o.hidden.is_empty() && o.across == 0.5);
        assert!(o.keys[0] == Plan::new().keys[0] && o.keys[1] == Plan::new().keys[1] && o.keys[2].is_none());
    }
    #[test]
    fn keys_have_names_and_take_nothing_away() {
        let k = |with, key| Key { with, key };
        assert_eq!(k(3, 0x4d).say(), "Ctrl+Alt+M");
        assert_eq!(k(15, 0x7a).say(), "Ctrl+Alt+Shift+Win+F11");
        assert!(k(3, 0x4d).fits() && k(0, 0x77).fits() && k(8, 0x20).fits());
        // A letter, Shift with a letter, Ctrl alone, F12.
        assert!(!k(0, 0x4d).fits() && !k(4, 0x4d).fits() && !k(2, 0x43).fits() && !k(1, 0x20).fits() && !k(2, 0x11).fits() && !k(0, 0x7b).fits());
    }
    #[test]
    fn a_row_follows_the_hand_and_the_others_glide() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
        g.size(NW as i32, NH as i32).unwrap();
        a.look = Look::Notch;
        a.act(Act::Tab(Tab::Plan));
        a.go(Mode::Open, 0.);
        a.no.settle(true);
        let draw = |a: &mut App, g: &mut Gfx| { g.begin(1.).unwrap(); a.draw(g); };
        draw(&mut a, &mut g);
        a.scroll = 110.;
        draw(&mut a, &mut g);
        std::thread::sleep(std::time::Duration::from_millis(450));
        draw(&mut a, &mut g);
        let at = |a: &App, i| a.hits.iter().find(|h| h.1 == Act::Sort(i)).map(|h| h.0).unwrap();
        let (q, was) = (at(&a, Item::Clock), at(&a, Item::Mixer).y);
        assert!(was < q.y && !a.sorting.moving, "{was} {}", q.y);
        a.mouse_down(q.x + 20., q.y + 25.);
        a.mouse_move(q.x + 20., q.y - 12.);
        draw(&mut a, &mut g);
        // Held where it was taken, and the one it passed is on its way, not there yet.
        let now = at(&a, Item::Mixer).y;
        assert!((at(&a, Item::Clock).y - (q.y - 37.)).abs() < 0.1 && a.plan.order[1] == Item::Clock && now < was + 31. && a.sorting.moving && a.moving());
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(8));
            draw(&mut a, &mut g);
        }
        assert!((at(&a, Item::Mixer).y - (was + 32.)).abs() < 0.5 && !a.sorting.moving);
        // Let go, it glides into its place too.
        a.mouse_up(q.x + 20., q.y - 12.);
        draw(&mut a, &mut g);
        assert!(a.moving() && (at(&a, Item::Clock).y - was).abs() > 1.);
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(8));
            draw(&mut a, &mut g);
        }
        assert!((at(&a, Item::Clock).y - was).abs() < 0.5 && !a.sorting.moving);
        // Ten in the row with More and the call, none on top of another.
        let n = a.hits.iter().filter(|h| h.0.y == 2. && h.0.h == 30. && h.0.w == 28.).count();
        assert!(TOP == 8 && n == 9, "{n}");
    }
    #[test]
    fn sorting_hiding_and_moving() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let (mut a, mut g) = (App::new(tx, true), Gfx::new().unwrap());
        for look in LOOKS {
            a.look = look.0;
            a.style.on[3] = false;
            a.act(Act::PlanReset);
            a.after.clear();
            a.go(Mode::Open, 0.);
            a.act(Act::Tab(Tab::Plan));
            let mut show = |a: &mut App| { for _ in 0..60 { a.step(0.02); } for _ in 0..2 { let v = a.view(); g.size(v.w as i32, v.h as i32).unwrap(); g.begin(1.).unwrap(); a.draw(&mut g); } };
            show(&mut a);
            let at = |a: &App, x: &Act| { let q = a.hits.iter().rev().find(|h| h.1 == *x).unwrap_or_else(|| panic!("{:?}: no {x:?}", look.1)).0; (q.x + 50f32.min(q.w / 2.), q.y + q.h / 2.) };
            // The place, pulled past the end and back to the middle.
            let (x, y) = at(&a, &Act::Spot);
            a.mouse_down(x, y);
            a.mouse_move(x - 300., y - 300.);
            assert!(if a.notched() { a.plan.across } else { a.plan.down } == 0. && !a.after.contains(&After::Place));
            a.mouse_up(x - 300., y - 300.);
            assert!(a.after.contains(&After::Place));
            // One is pulled to the top, step by step.
            a.wheel(-3.);
            show(&mut a);
            let (x, y) = at(&a, &Act::Sort(Item::Clock));
            a.mouse_down(x, y);
            for i in 0..40 {
                a.mouse_move(x, y - i as f32 * 8.);
                show(&mut a);
            }
            a.mouse_up(x, 0.);
            assert_eq!(a.plan.order[0], Item::Clock, "{:?}", look.1);
            assert!(a.plan.order.len() == 11 && a.drag == Drag::No);
            a.act(Act::Last(Item::Clock));
            a.act(Act::Show(Item::Music));
            show(&mut a);
            assert!(a.plan.order[10] == Item::Clock && !a.plan.seen().contains(&Item::Music));
            assert!(a.notched() || a.side_tabs().last().unwrap().0 == Act::Tab(Tab::Clock));
            // The last one cannot be hidden.
            for i in ITEMS {
                if !a.plan.hidden.contains(&i.0) {
                    a.act(Act::Show(i.0));
                }
            }
            assert_eq!(a.plan.seen().len(), 1);
            show(&mut a);
            a.act(Act::Key(2));
            a.caught(Some(Key { with: 4, key: 65 }));
            a.caught(a.plan.keys[0]);
            assert!(a.catching == Some(2));
            a.caught(Some(Key { with: 2, key: 0x77 }));
            assert!(a.catching.is_none() && a.plan.keys[2].unwrap().say() == "Ctrl+F8" && a.after.contains(&After::Keys));
        }
        let _ = std::fs::remove_file(Plan::file());
    }
}
