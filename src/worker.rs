//! Everything that waits on Windows: notifications, the playing song, volume.
//! While the panel is closed it only looks for new notifications.
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::core::{w, Result};
use windows::Media::Control::*;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Time::SystemTimeToFileTime;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

use crate::app::{Clip, Sky, Tab};
use crate::gfx::{decode, Pix};
use crate::net::{self, Lyrics, Town};
use crate::system::{self, Ctl, Proc, States};
use crate::{ear, log, package, photos, post, reply};

pub enum Cmd {
    Shown(bool),
    Media(&'static str, f64),
    Dismiss(u32),
    Clear,
    Volume(f32),
    /// How loud one app is, by its name.
    Level(String, f32),
    /// The tab on view.
    Look(Tab),
    Bright(f32),
    Press(Ctl, bool),
    Close(Vec<isize>),
    /// Bring a window to the front.
    Switch(isize),
    /// The pop-up is coming, so what plays has to be up to date.
    Glance,
    /// Show the music of this one.
    Source(String),
    /// The page of a call shows the sound.
    Hear(bool),
    Call(crate::discord::Do),
    /// Small pictures of files are wanted.
    Thumbs(Vec<String>),
    /// Open a file with its own program.
    OpenFile(String),
    Town(String),
    /// Find this on the whole computer.
    Seek(String),
    /// Show a file in its folder.
    InFolder(String),
    /// The running programs, once.
    List,
    /// The song is followed also while the panel is closed, for its words.
    Follow(bool),
    /// `said` is what was in the message, to know it again in the app.
    Open { app: String, aumid: String, who: String, said: String },
    Reply { app: String, aumid: String, who: String, said: String, text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    /// The website, when it came through a browser.
    pub site: String,
    pub who: String,
    pub text: String,
    /// Milliseconds since 1970.
    pub ms: i64,
}

impl Note {
    /// What its logo is kept under.
    pub fn logo(&self) -> &str {
        if self.site.is_empty() { &self.aumid } else { &self.site }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub len: f32,
    pub at: f32,
    pub playing: bool,
}

pub enum Msg {
    /// The list, or nothing when Windows does not let us read it.
    Notes(Option<Vec<Note>>),
    Song(Option<Song>),
    Art(Option<Vec<u8>>),
    Logo(String, Pix),
    /// The words of the song with this title.
    Lyrics(String, Lyrics),
    Sky(Sky),
    /// Every app that can be heard, and how loud it is.
    Mixer(Vec<system::Chan>),
    States(States),
    Programs(Vec<Proc>),
    /// The picture of a person, by `photos::key`.
    Photo(String, Vec<u8>),
    /// A copied picture, and a small one to show.
    Clip(Clip, Pix),
    Call(Option<crate::discord::Call>),
    /// Who came into the call and who went, and the channel.
    Moved { joined: Vec<String>, left: Vec<String>, channel: String },
    /// What is behind the open panel now.
    Behind(crate::gfx::Pix),
    /// Somebody else in the call is now muted, unmuted, deafened or undeafened.
    Hushed(String, &'static str),
    /// What was found for these words, the best first, and whether that is all.
    Found(String, Vec<(i32, crate::seek::Found)>, bool),
    /// The names of those who talk right now.
    Talk(Vec<String>),
    /// Everything that plays, by its id and name, and which one is shown.
    Sources(Vec<(String, String)>, usize),
    Volume(f32),
    Bands(ear::Bands),
    Replied { app: String, who: String, done: reply::Done },
}

/// Makes a copied picture small; a full screen takes a moment.
pub fn picture(hwnd: isize, b: Vec<u8>) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let made = if b.starts_with(b"\x89PNG") { Ok(b) } else { crate::gfx::png(&b) }.and_then(|b| Ok((decode(&b, 320)?, b)));
        match made {
            Ok((p, b)) => post(hwnd, Msg::Clip(Clip::Picture(b.into()), p)),
            Err(e) => log(&format!("copied picture: {e}")),
        }
    });
}

/// 100 ns ticks between 1601 and 1970.
const EPOCH: i64 = 116_444_736_000_000_000;

struct State {
    hwnd: isize,
    hearing: bool,
    follow: bool,
    /// The source that was chosen by hand, which music apps played the last
    /// time, and what was told.
    pinned: Option<String>,
    played: HashSet<String>,
    sources: (Vec<(String, String)>, usize),
    shown: bool,
    mixer: Vec<system::Chan>,
    tab: Tab,
    awake: bool,
    states: Option<States>,
    states_at: Option<Instant>,
    sky_at: Option<Instant>,
    /// When the song was told.
    song_at: Instant,
    /// The song whose words were asked for, and how long to wait for its length.
    sung: String,
    /// The song of the last look.
    last: String,
    sung_wait: u8,
    media: Option<GlobalSystemMediaTransportControlsSessionManager>,
    listener: Option<UserNotificationListener>,
    notes: Option<Option<Vec<Note>>>,
    song: Option<Option<Song>>,
    volume: f32,
    art_for: String,
    art_tries: u8,
    logos: HashSet<String>,
    /// Whether the trouble with music is in the log already.
    told: bool,
    /// The last trouble with notifications, and with people's pictures.
    odd: String,
    faces_odd: HashSet<String>,
    faces: HashSet<u32>,
    /// The website of each note that came through a browser.
    sites: HashMap<u32, photos::Site>,
    /// How often each note was looked up without finding a picture.
    tries: HashMap<u32, u8>,
}

pub fn run(hwnd: isize, rx: &Receiver<Cmd>) {
    let (call, calls) = std::sync::mpsc::channel();
    std::thread::spawn(move || crate::discord::run(hwnd, &calls));
    let (seek, seeks) = std::sync::mpsc::channel();
    std::thread::spawn(move || crate::seek::run(hwnd, &seeks));
    let (tx, rest) = std::sync::mpsc::channel();
    std::thread::spawn(move || work(hwnd, &rest));
    // Muting must not wait for lyrics or the list of programs.
    while let Ok(c) = rx.recv() {
        let _ = match c {
            Cmd::Call(d) => call.send(d).is_ok(),
            Cmd::Seek(q) => seek.send(q).is_ok(),
            c => tx.send(c).is_ok(),
        };
    }
}
fn work(hwnd: isize, rx: &Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut s = State { hwnd, hearing: false, follow: false, pinned: None, played: HashSet::new(), sources: (vec![], 0), shown: false, mixer: vec![], tab: Tab::Notes, awake: false, states: None, states_at: None, sky_at: None, song_at: Instant::now(), sung: String::new(), last: String::new(), sung_wait: 0, media: None, listener: listener(), notes: None, song: None, volume: -1., art_for: String::new(), art_tries: 0, logos: HashSet::new(), told: false, odd: String::new(), faces_odd: HashSet::new(), faces: HashSet::new(), sites: HashMap::new(), tries: HashMap::new() };
    log(if s.listener.is_some() { "notifications: allowed" } else { "notifications: not available" });
    let mut next = Instant::now();
    loop {
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(c) => for c in newest(c, rx, |a, b| matches!((a, b), (Cmd::Volume(_), Cmd::Volume(_)) | (Cmd::Bright(_), Cmd::Bright(_))) || matches!((a, b), (Cmd::Level(x, _), Cmd::Level(y, _)) if x == y)) {
                if matches!(c, Cmd::Shown(true) | Cmd::Look(_) | Cmd::Press(..) | Cmd::Glance | Cmd::Source(_) | Cmd::Hear(_) | Cmd::Follow(true)) {
                    next = Instant::now();
                }
                // The player needs a moment; then it is asked what it really did.
                if matches!(c, Cmd::Media(..)) {
                    // Told again in any case: the panel has already shown what was asked for.
                    s.song = None;
                    next = Instant::now() + Duration::from_millis(350);
                }
                if let Err(e) = s.act(c) {
                    log(&format!("action: {e}"));
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                s.look();
                next = Instant::now() + Duration::from_millis(1000);
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Everything that waits. Of values that follow each other while a knob is
/// pulled only the last counts; setting them all would lag behind the hand.
pub fn newest<T>(first: T, rx: &Receiver<T>, replaces: impl Fn(&T, &T) -> bool) -> Vec<T> {
    let mut v = vec![first];
    for n in rx.try_iter() {
        if v.last().is_some_and(|l| replaces(l, &n)) {
            v.pop();
        }
        v.push(n);
    }
    v
}
fn browser(app: &str) -> bool {
    ["edge", "chrome", "brave", "firefox", "opera", "vivaldi"].iter().any(|b| app.to_lowercase().contains(b))
}

fn listener() -> Option<UserNotificationListener> {
    if !package::ours() {
        return None;
    }
    let ask = || -> Result<Option<UserNotificationListener>> {
        let l = UserNotificationListener::Current()?;
        let ok = l.RequestAccessAsync()?.join()? == UserNotificationListenerAccessStatus::Allowed;
        Ok(ok.then_some(l))
    };
    ask().unwrap_or_else(|e| {
        log(&format!("notifications: {e}"));
        None
    })
}

/// Whether an app is for music, and not for videos and everything else. The
/// long word is YouTube Music, installed from Chrome or Brave.
fn is_music(id: &str) -> bool {
    let id = id.to_lowercase();
    ["spotify", "applemusic", "itunes", "music.youtube", "youtube-music", "youtubemusic", "youtube music", "cinhimbnkkaeohfgghhklpknlkffjgod", "amazonmusic", "amazon music", "tidal", "deezer", "qobuz", "soundcloud", "saavn", "gaana", "wynk", "zunemusic", "musicbee", "foobar2000", "aimp", "winamp"].iter().any(|n| id.contains(n))
}
/// The chosen source while it is there; else a music app, rather one that
/// plays; else what Windows thinks.
fn pick(all: &[(String, bool)], current: &str, pinned: Option<&str>) -> Option<usize> {
    let find = |f: &dyn Fn(&(String, bool)) -> bool| all.iter().position(f);
    find(&|s| Some(s.0.as_str()) == pinned).or_else(|| find(&|s| s.1 && is_music(&s.0))).or_else(|| find(&|s| is_music(&s.0))).or_else(|| find(&|s| s.0 == current)).or((!all.is_empty()).then_some(0))
}
fn source_name(id: &str) -> String {
    let l = id.to_lowercase();
    if let Some(n) = [("spotify", "Spotify"), ("applemusic", "Apple Music"), ("itunes", "iTunes"), ("music.youtube", "YT Music"), ("youtube-music", "YT Music"), ("youtubemusic", "YT Music"), ("cinhimbnk", "YT Music"), ("edge", "Edge"), ("brave", "Brave"), ("chrome", "Chrome"), ("firefox", "Firefox"), ("308046b0af4a39cb", "Firefox"), ("opera", "Opera"), ("vlc", "VLC"), ("zunemusic", "Media Player"), ("amazon", "Amazon Music"), ("whatsapp", "WhatsApp"), ("discord", "Discord")].into_iter().find(|n| l.contains(n.0)) {
        return n.1.into();
    }
    let s = id.rsplit(['!', '\\', '/']).next().unwrap_or(id);
    s.trim_end_matches(".exe").trim_end_matches(".EXE").chars().take(14).collect()
}

impl State {
    fn act(&mut self, c: Cmd) -> Result<()> {
        match c {
            Cmd::Shown(y) => {
                self.shown = y;
                if !y {
                    ear::listen(self.hwnd, false);
                }
            }
            Cmd::Media(what, sec) => {
                // Whatever comes of it is shown as it is, not as it was hoped for.
                self.song = None;
                let x = self.session()?;
                match what {
                    "toggle" => x.TryTogglePlayPauseAsync()?.join()?,
                    "next" => x.TrySkipNextAsync()?.join()?,
                    "prev" => x.TrySkipPreviousAsync()?.join()?,
                    _ => x.TryChangePlaybackPositionAsync((sec * 1e7) as i64)?.join()?,
                };
            }
            Cmd::Dismiss(id) => {
                if let Some(l) = &self.listener {
                    l.RemoveNotification(id)?;
                }
            }
            Cmd::Clear => {
                if let Some(l) = &self.listener {
                    l.ClearNotifications()?;
                }
            }
            Cmd::Volume(v) => {
                self.volume = v;
                unsafe { endpoint()?.SetMasterVolumeLevelScalar(v.clamp(0., 1.), std::ptr::null())? };
            }
            Cmd::Look(t) => {
                self.tab = t;
                self.states_at = None;
            }
            Cmd::Level(n, k) => system::set_level(&n, k)?,
            Cmd::Bright(k) => system::set_brightness(k),
            Cmd::Press(c, on) => {
                system::press(c, on, &mut self.awake);
                (self.states, self.states_at) = (None, None);
            }
            Cmd::Close(w) => system::close(&w),
            Cmd::Switch(w) => system::switch_to(w),
            Cmd::Glance => {}
            Cmd::Source(id) => self.pinned = Some(id),
            Cmd::Hear(on) => self.hearing = on,
            // Goes to its own thread.
            Cmd::Call(_) | Cmd::Seek(_) => {}
            Cmd::InFolder(p) => drop(std::thread::spawn(move || crate::seek::show_in_folder(&p))),
            Cmd::List => {
                // For the search: what runs, with its icons.
                let v = system::programs();
                for p in v.iter().filter(|p| !p.exe.is_empty() && !p.windows.is_empty()) {
                    if self.logos.insert(p.exe.clone()) {
                        if let Ok(x) = system::shown(&p.exe, 64, true) {
                            post(self.hwnd, Msg::Logo(p.exe.clone(), x));
                        }
                    }
                }
                post(self.hwnd, Msg::Programs(v));
            }
            Cmd::Follow(on) => self.follow = on,
            Cmd::OpenFile(p) => unsafe {
                windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &windows::core::HSTRING::from(p), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
            },
            Cmd::Thumbs(v) => {
                let hwnd = self.hwnd;
                std::thread::spawn(move || {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    for p in v {
                        if let Ok(x) = system::shown(&p, 128, false) {
                            post(hwnd, Msg::Logo(format!("{}{p}", crate::files::FILE), x));
                        }
                    }
                });
            }
            Cmd::Town(name) => {
                self.sky_at = Some(Instant::now());
                let hwnd = self.hwnd;
                std::thread::spawn(move || match net::town(&name) {
                    Ok(Some(t)) => {
                        let _ = std::fs::write(town_file(), format!("{}\t{}\t{}", t.name, t.lat, t.lon));
                        look_up(hwnd, &t);
                    }
                    Ok(None) => post(hwnd, Msg::Sky(Sky::Ask("No town is called that. Try another spelling."))),
                    Err(e) => {
                        log(&format!("weather: {e}"));
                        post(hwnd, Msg::Sky(Sky::Ask("Could not reach the weather service. Check the internet.")));
                    }
                });
            }
            Cmd::Open { app, aumid, who, said } => {
                std::thread::spawn(move || reply::open_chat(&app, &aumid, &who, &said));
            }
            Cmd::Reply { app, aumid, who, said, text } => {
                let hwnd = self.hwnd;
                std::thread::spawn(move || {
                    let done = reply::send(hwnd, &app, &aumid, &who, &said, &text);
                    post(hwnd, Msg::Replied { app, who, done });
                });
            }
        }
        Ok(())
    }

    fn look(&mut self) {
        let mut n = self.notes();
        if let Some(v) = &mut n {
            self.photos(v);
        }
        if self.notes.as_ref() != Some(&n) {
            self.notes = Some(n.clone());
            post(self.hwnd, Msg::Notes(n));
        }
        let s = self.song().ok().flatten();
        // The panel forgets the words with every new song, also with one that
        // came and went while it was closed.
        let key = s.as_ref().map(|s| format!("{}\n{}", s.title, s.artist)).unwrap_or_default();
        if self.last != key {
            self.last = key;
            self.sung.clear();
        }
        // While it plays on as expected there is no news.
        if !self.song.as_ref().is_some_and(|old| plays_on(old.as_ref(), s.as_ref(), self.song_at.elapsed().as_secs_f32())) {
            self.song_at = Instant::now();
            self.song = Some(s.clone());
            post(self.hwnd, Msg::Song(s.clone()));
        }
        if !self.shown {
            if let (true, Some(s)) = (self.follow, &s) {
                self.sing(s);
            }
            return;
        }
        let old = |t: Option<Instant>, s: u64| t.is_none_or(|t| t.elapsed().as_secs() >= s);
        if self.tab == Tab::Controls && old(self.states_at, 3) {
            self.states_at = Some(Instant::now());
            let s = Some(system::states(self.awake));
            if s != self.states {
                self.states.clone_from(&s);
                s.map(|s| post(self.hwnd, Msg::States(s)));
            }
        }
        if self.tab == Tab::Mixer {
            let v = system::mixer().unwrap_or_default();
            for c in v.iter().filter(|c| !c.exe.is_empty()) {
                if self.logos.insert(c.exe.clone()) {
                    if let Ok(x) = system::shown(&c.exe, 64, true) {
                        post(self.hwnd, Msg::Logo(c.exe.clone(), x));
                    }
                }
            }
            if v != self.mixer {
                self.mixer.clone_from(&v);
                post(self.hwnd, Msg::Mixer(v));
            }
        }
        if self.tab == Tab::Apps && old(self.states_at, 2) {
            self.states_at = Some(Instant::now());
            let v = system::programs();
            for p in v.iter().filter(|p| !p.exe.is_empty()) {
                if self.logos.insert(p.exe.clone()) {
                    if let Ok(x) = system::shown(&p.exe, 64, true) {
                        post(self.hwnd, Msg::Logo(p.exe.clone(), x));
                    }
                }
            }
            post(self.hwnd, Msg::Programs(v));
        }
        if self.tab == Tab::Clock && old(self.sky_at, 30 * 60) {
            if let Some(t) = town() {
                self.sky_at = Some(Instant::now());
                let hwnd = self.hwnd;
                std::thread::spawn(move || look_up(hwnd, &t));
            }
        }
        if let Some(s) = s {
            self.sing(&s);
        }
        ear::listen(self.hwnd, self.hearing || self.tab == Tab::Music && matches!(&self.song, Some(Some(s)) if s.playing));
        if let Ok(v) = unsafe { endpoint().and_then(|e| e.GetMasterVolumeLevelScalar()) } {
            if (v - self.volume).abs() > 0.004 {
                self.volume = v;
                post(self.hwnd, Msg::Volume(v));
            }
        }
    }

    /// The one of everything that plays whose music is shown.
    fn session(&mut self) -> Result<GlobalSystemMediaTransportControlsSession> {
        let m = self.media()?;
        let all: Vec<_> = m.GetSessions()?.into_iter().collect();
        let list: Vec<(String, bool)> = all.iter().map(|x| {
            let plays = x.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).is_ok_and(|s| {
                // Between two songs it is "changing" for a moment.
                s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing || s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing
            });
            (x.SourceAppUserModelId().map(|s| s.to_string_lossy()).unwrap_or_default(), plays)
        }).collect();
        let current = m.GetCurrentSession().and_then(|x| x.SourceAppUserModelId()).map(|s| s.to_string_lossy()).unwrap_or_default();
        let plays: HashSet<String> = list.iter().filter(|s| s.1 && is_music(&s.0)).map(|s| s.0.clone()).collect();
        // Music that starts again comes back by itself.
        if plays.iter().any(|p| !self.played.contains(p)) {
            self.pinned = None;
        }
        self.played = plays;
        let i = pick(&list, &current, self.pinned.as_deref());
        let told = (list.iter().map(|s| (s.0.clone(), source_name(&s.0))).collect::<Vec<_>>(), i.unwrap_or(0));
        if told != self.sources {
            for (id, _) in &told.0 {
                if self.logos.insert(id.clone()) {
                    if let Ok(x) = system::icon(id) {
                        post(self.hwnd, Msg::Logo(id.clone(), x));
                    }
                }
            }
            self.sources = told.clone();
            post(self.hwnd, Msg::Sources(told.0, told.1));
        }
        i.and_then(|i| all.into_iter().nth(i)).map_or_else(|| m.GetCurrentSession(), Ok)
    }
    /// Stays, also while the panel is closed: its buttons are in the pop-up too.
    fn media(&mut self) -> Result<GlobalSystemMediaTransportControlsSessionManager> {
        if self.media.is_none() {
            let m = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|o| o.join()).inspect_err(|e| {
                if !std::mem::replace(&mut self.told, true) {
                    log(&format!("music: {e}"));
                }
            })?;
            self.media = Some(m);
        }
        self.media.clone().ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
    }

    /// Asks once for the words of each song.
    fn sing(&mut self, s: &Song) {
        let key = format!("{}\n{}", s.title, s.artist);
        if self.sung == key || self.tab != Tab::Music && !self.follow {
            return;
        }
        // A new song has no length for a moment, and the words depend on it.
        if s.len <= 0. && self.sung_wait < 3 {
            self.sung_wait += 1;
            return;
        }
        (self.sung, self.sung_wait) = (key, 0);
        let (hwnd, s) = (self.hwnd, s.clone());
        std::thread::spawn(move || {
            let l = net::lyrics(&s.title, &s.artist, s.len);
            post(hwnd, Msg::Lyrics(s.title, l));
        });
    }

    /// Looks for pictures of people who wrote, three times for each message,
    /// and names the website instead of the browser.
    fn photos(&mut self, v: &mut [Note]) {
        self.tries.retain(|id, _| v.iter().any(|n| n.id == *id));
        self.sites.retain(|id, _| v.iter().any(|n| n.id == *id));
        self.faces.retain(|id| v.iter().any(|n| n.id == *id));
        let new: Vec<&Note> = v.iter().filter(|n| !self.faces.contains(&n.id) && self.tries.get(&n.id).is_none_or(|t| *t < 7)).collect();
        let found = if new.is_empty() { Vec::new() } else { photos::find(&new) };
        for (n, (p, site)) in new.iter().zip(found) {
            if let Some(s) = site {
                self.sites.insert(n.id, s);
            }
            *self.tries.entry(n.id).or_default() += 1;
            let what = match p {
                Ok(b) => {
                    self.faces.insert(n.id);
                    post(self.hwnd, Msg::Photo(photos::key(n), b));
                    "found"
                }
                Err(e) => e,
            };
            // Only what went wrong, never who wrote.
            if self.faces_odd.insert(format!("{} {what}", n.app)) {
                log(&format!("photo from {}: {what}", n.app));
            }
        }
        for n in v {
            let s = self.sites.get(&n.id).cloned();
            if let Some(s) = &s {
                n.site.clone_from(&s.host);
            }
            if n.site.is_empty() {
                continue;
            }
            n.app = photos::called(&n.site);
            if n.aumid.contains("MicrosoftEdge") {
                // Edge has no entry of its own for a website that Windows could open.
                n.aumid = format!("{}https://{}/", reply::EDGE, n.site);
            }
            if self.logos.insert(n.site.clone()) {
                let (hwnd, site, file) = (self.hwnd, n.site.clone(), s.and_then(|s| s.logo));
                std::thread::spawn(move || {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    // Edge keeps the logo on this computer; else the website is asked.
                    let own = file.and_then(|p| std::fs::read(p).ok()).and_then(|b| decode(&b, 64).ok());
                    let from = if own.is_some() { "on this computer" } else { "from the website" };
                    let p = own.or_else(|| net::logo(&site).and_then(|b| decode(&b, 64).ok()));
                    log(&format!("logo of a website, {from}: {}", if p.is_some() { "found" } else { "not found" }));
                    p.map(|p| post(hwnd, Msg::Logo(site, p)));
                });
            }
        }
    }

    fn notes(&mut self) -> Option<Vec<Note>> {
        if self.listener.is_none() && package::ours() {
            // The switch in Windows may have been turned on since.
            let l = UserNotificationListener::Current().ok()?;
            if l.GetAccessStatus().ok()? == UserNotificationListenerAccessStatus::Allowed {
                self.listener = Some(l);
            }
        }
        let l = self.listener.clone()?;
        let list = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|o| o.join());
        let list = match list {
            Ok(l) => l,
            Err(e) => {
                self.odd(&e);
                if l.GetAccessStatus().is_ok_and(|s| s != UserNotificationListenerAccessStatus::Allowed) {
                    self.listener = None;
                    return None;
                }
                // One failed look says nothing about the messages.
                return self.notes.clone().flatten();
            }
        };
        let mut v: Vec<Note> = list.into_iter().filter_map(|n| self.note(&n).inspect_err(|e| self.odd(e)).ok()).collect();
        v.sort_by_key(|n| std::cmp::Reverse(n.ms));
        v.truncate(60);
        Some(v)
    }

    fn note(&mut self, n: &UserNotification) -> Result<Note> {
        // Some apps leave out their name or use an older layout: shown with what there is.
        let info = n.AppInfo();
        let d = info.as_ref().map_err(Clone::clone).and_then(|i| i.DisplayInfo());
        let app = d.as_ref().map_err(Clone::clone).and_then(|d| d.DisplayName()).map(|s| s.to_string_lossy()).unwrap_or_else(|e| {
            self.odd(&e);
            "An app".into()
        });
        let aumid = info.and_then(|i| i.AppUserModelId()).map(|s| s.to_string_lossy()).unwrap_or_default();
        if !aumid.is_empty() && self.logos.insert(aumid.clone()) {
            // The Start menu knows the icons of all apps, notifications only some.
            let p = system::icon(&aumid).or_else(|_| decode(&bytes(&d?.GetLogo(windows::Foundation::Size { Width: 48., Height: 48. })?.into())?, 64));
            match p {
                Ok(p) => post(self.hwnd, Msg::Logo(aumid.clone(), p)),
                Err(e) => log(&format!("icon of {app}: {e}")),
            }
        }
        let texts = n.Notification().and_then(|x| x.Visual()).and_then(|v| {
            let b = v.GetBinding(&KnownNotificationBindings::ToastGeneric()?).or_else(|_| v.Bindings()?.GetAt(0))?;
            b.GetTextElements()
        });
        let texts: Vec<_> = texts.inspect_err(|e| self.odd(e)).map(|t| t.into_iter().collect()).unwrap_or_default();
        let mut lines = texts.into_iter().filter_map(|t| t.Text().ok()).map(|s| s.to_string_lossy()).filter(|s| !s.trim().is_empty());
        let who = lines.next().unwrap_or_else(|| app.clone());
        let mut lines: Vec<String> = lines.collect();
        // A browser tells the website in a line of its own.
        let id = n.Id()?;
        let site = lines.iter().rposition(|l| photos::host(l).is_some()).filter(|_| browser(&app)).map(|i| lines.remove(i)).and_then(|l| photos::host(&l)).unwrap_or_default();
        let text = lines.iter().flat_map(|l| l.lines()).filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\n").chars().take(600).collect();
        Ok(Note { id, app, aumid, site, who, text, ms: (n.CreationTime()?.UniversalTime - EPOCH) / 10_000 })
    }

    fn odd(&mut self, e: &windows::core::Error) {
        let e = format!("notifications: {e}");
        if self.odd != e {
            log(&e);
            self.odd = e;
        }
    }

    fn song(&mut self) -> Result<Option<Song>> {
        let x = self.session()?;
        let p = x.TryGetMediaPropertiesAsync()?.join()?;
        let (title, artist) = (p.Title()?.to_string_lossy(), p.Artist()?.to_string_lossy());
        if title.is_empty() {
            return Ok(None);
        }
        let line = x.GetTimelineProperties()?;
        let playing = x.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let start = line.StartTime()?.Duration;
        let len = (line.EndTime()?.Duration - start) as f64 / 1e7;
        let mut at = (line.Position()?.Duration - start) as f64 / 1e7;
        let seen = line.LastUpdatedTime()?.UniversalTime;
        if playing && seen > EPOCH {
            at += (now() - seen).max(0) as f64 / 1e7;
        }
        let key = format!("{title}\n{artist}");
        if self.art_for != key {
            self.art_for = key;
            self.art_tries = 0;
            post(self.hwnd, Msg::Art(None));
        }
        // Browsers hand over the picture a moment after the title.
        if self.art_tries < 6 {
            self.art_tries += 1;
            if let Ok(b) = p.Thumbnail().and_then(|t| bytes(&t)) {
                self.art_tries = 6;
                post(self.hwnd, Msg::Art(Some(b)));
            }
        }
        Ok(Some(Song { title, artist, len: len.max(0.) as f32, at: at.clamp(0., len.max(0.)) as f32, playing }))
    }
}

/// Whether the song of `secs` seconds ago is now where it has to be.
fn plays_on(old: Option<&Song>, new: Option<&Song>, secs: f32) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(o), Some(n)) => (&o.title, &o.artist, o.playing) == (&n.title, &n.artist, n.playing) && (o.len - n.len).abs() < 0.5 && ((o.at + if o.playing { secs } else { 0. }).min(o.len.max(0.)) - n.at).abs() < 0.3,
        _ => false,
    }
}
pub fn now() -> i64 {
    let f = unsafe { GetSystemTimeAsFileTime() };
    (i64::from(f.dwHighDateTime) << 32) | i64::from(f.dwLowDateTime)
}
pub fn now_ms() -> i64 {
    (now() - EPOCH) / 10_000
}

fn bytes(s: &IRandomAccessStreamReference) -> Result<Vec<u8>> {
    let s = s.OpenReadAsync()?.join()?;
    let n = s.Size()?.min(4 << 20) as u32;
    let r = DataReader::CreateDataReader(&s)?;
    r.LoadAsync(n)?.join()?;
    let mut b = vec![0u8; r.UnconsumedBufferLength()? as usize];
    r.ReadBytes(&mut b)?;
    if b.is_empty() {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    Ok(b)
}

unsafe fn endpoint() -> Result<IAudioEndpointVolume> {
    let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
}

/// Milliseconds since 1970 as the clock on the wall counts them.
pub fn local_ms() -> i64 {
    let mut f = FILETIME::default();
    let _ = unsafe { SystemTimeToFileTime(&GetLocalTime(), &mut f) };
    (((i64::from(f.dwHighDateTime) << 32) | i64::from(f.dwLowDateTime)) - EPOCH) / 10_000
}

/// How this person's Windows writes times and begins the week.
pub struct Local {
    pub h24: bool,
    /// 0 is Monday.
    pub first_day: i64,
}
impl Local {
    pub fn get() -> Self {
        let ask = |what| {
            let mut b = [0u16; 8];
            let n = unsafe { GetLocaleInfoEx(None, what, Some(&mut b)) };
            (n > 0).then(|| i64::from(b[0]) - 48).unwrap_or(0)
        };
        Self { h24: ask(LOCALE_ITIME) == 1, first_day: ask(LOCALE_IFIRSTDAYOFWEEK) }
    }
    pub fn time(&self, ms: i64) -> String {
        let m = ms.div_euclid(60_000).rem_euclid(1440);
        if self.h24 { format!("{:02}:{:02}", m / 60, m % 60) } else { format!("{}:{:02} {}", (m / 60 + 11) % 12 + 1, m % 60, if m < 720 { "AM" } else { "PM" }) }
    }
}

/// Battery, memory and the Windows drive: name, words, how full.
pub fn laptop() -> [(&'static str, String, f32); 3] {
    let mut p = SYSTEM_POWER_STATUS::default();
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let (mut free, mut all) = (0u64, 0u64);
    unsafe {
        let _ = GetSystemPowerStatus(&mut p);
        let _ = GlobalMemoryStatusEx(&mut m);
        let _ = GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut all), None);
    }
    let bat = match p.BatteryLifePercent {
        n @ 0..=100 => (if p.ACLineStatus == 1 { "Charging" } else { "Battery" }, format!("{n}%"), f32::from(n) / 100.),
        _ => ("Battery", "None".into(), 0.),
    };
    let used = 1. - free as f32 / all.max(1) as f32;
    [bat, ("Memory used", format!("{}%", m.dwMemoryLoad), m.dwMemoryLoad as f32 / 100.), ("Drive C", format!("{} GB free", free >> 30), used)]
}

pub fn town_file() -> std::path::PathBuf {
    crate::data_dir().join("town.txt")
}
fn town() -> Option<Town> {
    let s = std::fs::read_to_string(town_file()).ok()?;
    let mut p = s.split('\t');
    Some(Town { name: p.next()?.into(), lat: p.next()?.trim().parse().ok()?, lon: p.next()?.trim().parse().ok()? })
}
fn look_up(hwnd: isize, t: &Town) {
    match net::weather(t) {
        Ok(Some(w)) => post(hwnd, Msg::Sky(Sky::Ready(w))),
        r => {
            if let Err(e) = r {
                log(&format!("weather: {e}"));
            }
            post(hwnd, Msg::Sky(Sky::Ask("Could not reach the weather service. Check the internet.")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_pulled_knob_does_not_lag() {
        let (tx, rx) = std::sync::mpsc::channel();
        for n in [2, 4, 5, 6, 8] {
            tx.send(n).unwrap();
        }
        assert_eq!(newest(0, &rx, |a, b| a % 2 == 0 && b % 2 == 0), [4, 5, 8]);
    }
    #[test]
    fn a_song_is_told_again_only_when_something_changed() {
        let s = |at, playing| Song { title: "t".into(), artist: "a".into(), len: 200., at, playing };
        let (a, later) = (s(10., true), s(15.1, true));
        assert!(plays_on(Some(&a), Some(&later), 5.) && plays_on(None, None, 9.));
        // Another place, paused, another song, over.
        assert!(!plays_on(Some(&a), Some(&s(40., true)), 5.) && !plays_on(Some(&a), Some(&s(15., false)), 5.) && !plays_on(Some(&a), None, 5.));
        assert!(plays_on(Some(&s(10., false)), Some(&s(10., false)), 99.) && plays_on(Some(&a), Some(&s(200., true)), 500.));
        assert!(!plays_on(Some(&a), Some(&Song { title: "u".into(), ..later }), 5.));
    }
    #[test]
    fn a_video_does_not_push_the_music_away() {
        let v = |s: &[(&str, bool)]| s.iter().map(|s| (s.0.to_string(), s.1)).collect::<Vec<_>>();
        let (sp, edge) = ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "MSEdge");
        let both = v(&[(edge, true), (sp, false)]);
        assert_eq!(pick(&both, edge, None), Some(1));
        assert_eq!(pick(&both, edge, Some(edge)), Some(0));
        // What was chosen is closed again.
        assert_eq!(pick(&v(&[(sp, false)]), sp, Some(edge)), Some(0));
        // Two music apps: the one that plays.
        assert_eq!(pick(&v(&[(sp, false), ("music.youtube.com-1!App", true)]), sp, None), Some(1));
        // No music app at all.
        assert_eq!(pick(&v(&[("Brave", false), (edge, true)]), edge, None), Some(1));
        assert_eq!(pick(&[], "", None), None);
        assert_eq!((source_name(sp), source_name(edge), source_name("C:\\x\\mpv.exe")), ("Spotify".into(), "Edge".into(), "mpv".into()));
    }
}
