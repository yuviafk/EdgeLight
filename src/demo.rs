//! Made-up data and picture files, only for testing the look.
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::worker::*;
use crate::{log, post};

pub fn drawn(g: &crate::gfx::Gfx, ms: f32) {
    use std::cell::Cell;
    thread_local!(static T: Cell<(u32, f32, Option<std::time::Instant>)> = const { Cell::new((0, 0., None)) });
    let (n, sum, t) = T.get();
    T.set((n + 1, sum + ms, t.or(Some(std::time::Instant::now()))));
    if n == 99 {
        let all = t.map_or(0., |t| t.elapsed().as_secs_f32());
        log(&format!("drawing takes {:.1} ms, {:.0} pictures a second", (sum + ms) / 100., 99. / all));
        T.set((0, 0., None));
    }
    dump(g);
}
pub fn still(g: &crate::gfx::Gfx, name: &str) {
    let mut b = (g.w as u32).to_le_bytes().to_vec();
    b.extend((g.h as u32).to_le_bytes());
    b.extend(g.dump());
    let _ = std::fs::write(format!("still {name}.bin"), b);
}
fn dump(g: &crate::gfx::Gfx) {
    if let Ok(p) = std::env::var("EL_DUMP") {
        let mut b = (g.w as u32).to_le_bytes().to_vec();
        b.extend((g.h as u32).to_le_bytes());
        b.extend(g.dump());
        let _ = std::fs::write(format!("{p}.part"), b).and_then(|()| std::fs::rename(format!("{p}.part"), p));
    }
}

pub fn run(hwnd: isize, rx: &Receiver<Cmd>) {
    let n = |id, app: &str, who: &str, text: &str, min: i64| Note { id, app: app.into(), aumid: app.to_lowercase(), site: if app == "Snapchat" { "web.snapchat.com".into() } else { String::new() }, who: who.into(), text: text.into(), ms: now_ms() - min * 60_000 };
    if let Some(b) = std::env::var("EL_WIDE").ok().and_then(|p| std::fs::read(p).ok()) {
        crate::worker::picture(hwnd, b);
    }
    let kind = std::env::var("EL_DEMO").unwrap_or_default();
    if kind == "many" {
        post(hwnd, Msg::Notes(Some((1..=14).map(|i| n(i, ["Discord", "WhatsApp", "Mail"][i as usize % 3], &format!("Person {i}"), "नमस्ते, कैसे हो? 🎉 a longer line of text to cut", i64::from(i) * 7)).collect())));
        std::thread::sleep(Duration::from_secs(4));
        post(hwnd, Msg::Notes(Some((1..=15).rev().map(|i| n(i, "Discord", &format!("Person {i}"), "नमस्ते 🎉", i64::from(15 - i) * 7)).collect())));
    } else if kind != "none" {
        post(hwnd, Msg::Notes(Some(vec![
            n(1, "Discord", "Riya", "Are you coming tonight? We are all on the rooftop already and Kabir brought the speaker. Bring a jacket because it is windy, and if you pass the shop please pick up two bottles of water, some chips and the small charger I left on your desk yesterday. Ria says hello and wants to know whether your sister is coming as well, because then we need one more chair up here. Call me when you are downstairs so I can open the door, the bell is still broken and nobody hears it. Last thing, do not forget your keys this time, please, really", 2),
            n(2, "WhatsApp", "Maa", "Khana kha liya?", 9),
            n(3, "Discord", "Kabir (#general, Text Channels)", "sent a voice message", 14),
            n(4, "Snapchat", "Aarav", "sent you a Snap", 21),
            n(5, "Mail", "Render finished", "Your export is ready to download", 95),
        ])));
        if let Some(b) = std::env::var("EL_FACE").ok().and_then(|p| std::fs::read(p).ok()) {
            post(hwnd, Msg::Photo("photo 1".into(), b.clone()));
            post(hwnd, Msg::Photo("photo 4".into(), b));
        }
        std::thread::sleep(Duration::from_millis(400));
        post(hwnd, Msg::Song(Some(Song { title: std::env::var("EL_TITLE").unwrap_or("Still Water".into()), artist: "Evening Tape".into(), len: 214., at: 91., playing: true })));
        post(hwnd, Msg::Volume(0.62));
        post(hwnd, Msg::Lyrics("Still Water".into(), crate::net::lyrics("Still Water", "Evening Tape", 214.)));
        let p = |n: &str, mb, w: usize| crate::system::Proc { name: n.into(), mb, windows: vec![1; w], title: match n { "Chrome" => "Design references - Chrome", "Discord" => "Vintage House - Discord", "Spotify" => "Afterglow – Mira Vale", "VS Code" => "EdgeLight - VS Code", _ => "" }.into(), exe: String::new() };
        post(hwnd, Msg::Programs(vec![p("Chrome", 2310, 2), p("Discord", 640, 1), p("Edge", 512, 1), p("VS Code", 498, 1), p("Windows Security", 241, 0), p("Spotify", 230, 1), p("Windows desktop", 180, 0), p("WhatsApp", 176, 1), p("Windows Search", 90, 0), p("Edge light", 9, 0), p("Notepad", 8, 1)]));
        if std::env::var_os("EL_NEWS").is_some() {
            // A busy call.
            std::thread::spawn(move || for i in 0.. {
                std::thread::sleep(std::time::Duration::from_millis(1300));
                let who = ["Kabir", "Riya", "Aarav"][i % 3].to_string();
                post(hwnd, if i % 4 == 0 { Msg::Moved { joined: vec![who], left: vec![], channel: "Lounge".into() } } else { Msg::Hushed(who, ["muted", "unmuted"][i % 2]) });
            });
        }
        if std::env::var_os("EL_AWAKE").is_some() {
            std::thread::spawn(|| loop {
                crate::system::keep_awake(std::path::Path::new("awake").exists());
                std::thread::sleep(std::time::Duration::from_millis(500));
            });
        }
        if let Ok(c) = std::env::var("EL_CALL") {
            use crate::discord::{Call, Person};
            let (people, others) = if c == "plain" { (vec![], 0) } else { ([("Nova", true, true, false), ("Aarav", false, false, false), ("Riya", true, false, false), ("Kabir", false, false, false), ("Isha", true, false, false), ("Arjun", true, true, false), ("M O O N ✨", false, false, false), ("mira", false, false, true)].map(|(n, mute, deaf, you)| Person { name: n.into(), mute, deaf, you }).to_vec(), 0) };
            let (people, server, channel) = if c == "dm" { ([("Riya", false), ("mira", true)].map(|(n, you)| Person { name: n.into(), you, ..Person::default() }).to_vec(), "", "Riya") } else { (people, "Vintage House", "Lounge") };
            post(hwnd, Msg::Call(Some(Call { server: server.into(), channel: channel.into(), since: now_ms() - 1_697_941_000, people, others, mute: c != "linked" && c != "dm" && c != "five", deaf: c == "plain" || c == "deaf", vol: 0.72, leave: true })));
        }
        if std::env::var_os("EL_WORST").is_some() {
            use crate::discord::{Call, Person};
            let odd = ["Aleksandra-Konstantinopolitańczykiewiczówna the Third of Somewhere", "🙂🙃😇🥳🤯", "محمد عبد الرحمن الطويل جدا", "x", "꧁༺ 𝓚𝓲𝓷𝓰 ༻꧂", "श्रीमती अन्नपूर्णा देवी विश्वकर्मा", "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", "\u{200b}", "zalgo ẗ̸̢̛́e̶͎͝x̷̰̕t̵"];
            let people = (0..30).map(|i| Person { name: if i < 9 { odd[i].into() } else { format!("{} {i}", odd[i % 9]) }, mute: i % 2 == 0, deaf: i % 5 == 0, you: i == 7 }).collect();
            post(hwnd, Msg::Call(Some(Call { server: odd[0].repeat(2), channel: "| 🎮 ".repeat(20), since: now_ms() - 99_999_999_000, people, others: 120, mute: true, deaf: true, vol: 1., leave: true })));
            let n = |id, who: &str, text: String| Note { id, app: "Discord".into(), aumid: "d".into(), site: String::new(), who: who.into(), text, ms: now_ms() - i64::from(id) * 60_000 };
            post(hwnd, Msg::Notes(Some((0..40).map(|i| n(100 + i, odd[i as usize % 9], match i % 4 { 0 => "word ".repeat(400), 1 => "NoSpacesAtAll".repeat(60), 2 => String::new(), _ => "a\nb\nc\n\n\nd\te\u{202e}rtl".into() })).collect())));
            post(hwnd, Msg::Song(Some(Song { title: "An Extremely Long Song Title That Goes On (feat. Everyone You Know) [Remastered 2026] ".repeat(3), artist: odd[2].repeat(4), len: 35_999., at: 35_990., playing: true })));
            post(hwnd, Msg::Programs((0..80).map(|i| p(odd[i % 9], 99_999, i % 7)).collect()));
        }
        if let Some(p) = std::env::var("EL_CREST").ok().and_then(|p| std::fs::read(p).ok()) {
            post(hwnd, Msg::Photo(format!("pal {}", crate::discord::of_server("Vintage House")), p));
        }
        if let Ok(w) = std::env::var("EL_TALK") {
            post(hwnd, Msg::Talk(w.split(',').map(String::from).collect()));
        }
        post(hwnd, Msg::Sources(vec![("Spotify".into(), "Spotify".into()), ("MSEdge".into(), "Edge".into())], 0));
        if let Some(p) = std::env::var("EL_FACE").ok().and_then(|p| std::fs::read(p).ok()) {
            post(hwnd, Msg::Photo("pal Nova".into(), p));
        }
        if let Ok(w) = std::env::var("EL_HUSH") {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(9));
                post(hwnd, Msg::Hushed("Nova".into(), ["muted", "unmuted", "deafened", "undeafened"].into_iter().find(|x| *x == w).unwrap_or("muted")));
            });
        }
        if std::env::var("EL_JOIN").is_ok() {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(9));
                post(hwnd, Msg::Moved { joined: vec!["Nova".into()], left: vec!["Aarav".into()], channel: "Lounge".into() });
            });
        }
        let c = |n: &str, vol| crate::system::Chan { name: n.into(), exe: if n == "Windows" { String::new() } else { n.into() }, vol };
        post(hwnd, Msg::Mixer(vec![c("Chrome", 0.24), c("Discord", 0.55), c("Spotify", 0.8), c("Windows", 0.4)]));
        post(hwnd, Msg::States(crate::system::States { on: [Some(true), Some(false), Some(false), Some(true), Some(false), Some(true)], bright: Some(0.7) }));
        if let Some(b) = std::env::var("EL_ART").ok().and_then(|p| std::fs::read(p).ok()) {
            crate::worker::picture(hwnd, b.clone());
            post(hwnd, Msg::Art(Some(b)));
        }
    }
    // A made-up tune: a drum, a chord and some hiss.
    if std::env::var("EL_BEAT").is_ok() {
        std::thread::spawn(move || {
            let (mut loud, t0, mut seed) = (-30., std::time::Instant::now(), 1u32);
            loop {
                let t = t0.elapsed().as_secs_f32();
                let s: Vec<f32> = (0..4096).map(|i| {
                    let t = t + i as f32 / 48_000.;
                    let w = |hz: f32| (std::f32::consts::TAU * hz * t).sin();
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let hiss = (seed >> 16) as f32 / 32_768. - 1.;
                    let beat = (-(t * 2. % 1.) * 6.).exp();
                    0.5 * beat * w(62.) + 0.1 * w(220.) + 0.07 * w(440.) + 0.05 * w(660.) + 0.03 * w(1320.) + 0.012 * w(2640.) + 0.05 * hiss * (-((t * 4. + 0.5) % 1.) * 8.).exp()
                }).collect();
                post(hwnd, Msg::Bands(crate::ear::bands(&s, 48_000., &mut loud)));
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    let (seek, seeks) = std::sync::mpsc::channel();
    std::thread::spawn(move || crate::seek::run(hwnd, &seeks));
    while let Ok(c) = rx.recv() {
        log(&match c {
            Cmd::Seek(q) => {
                let _ = seek.send(q.clone());
                format!("seek {q}")
            }
            Cmd::InFolder(p) => format!("folder {p}"),
            Cmd::List => continue,
            Cmd::Follow(b) => format!("follow {b}"),
            Cmd::Shown(b) => format!("shown {b}"),
            Cmd::Media(s, t) => format!("media {s} {t:.0}"),
            Cmd::Dismiss(i) => format!("dismiss {i}"),
            Cmd::Clear => "clear".into(),
            Cmd::Look(_) | Cmd::Glance | Cmd::Hear(_) => continue,
            Cmd::Source(s) => format!("source {s}"),
            Cmd::Switch(w) => format!("switch {w}"),
            Cmd::Call(d) => format!("call {d:?}"),
            Cmd::Thumbs(v) => format!("thumbs {}", v.len()),
            Cmd::OpenFile(p) => format!("file {p}"),
            Cmd::Bright(v) => format!("bright {v:.2}"),
            Cmd::Press(c, on) => format!("press {c:?} was {on}"),
            Cmd::Close(w) => format!("close {}", w.len()),
            Cmd::Town(t) => {
                match crate::net::town(&t) {
                    Ok(Some(t)) => if let Ok(Some(w)) = crate::net::weather(&t) { post(hwnd, Msg::Sky(crate::app::Sky::Ready(w))) },
                    r => post(hwnd, Msg::Sky(crate::app::Sky::Ask(if r.is_ok() { "No town is called that. Try another spelling." } else { "offline" }))),
                }
                format!("town {t}")
            }
            Cmd::Level(n, v) => format!("level {n} {v:.2}"),
            Cmd::Volume(v) => format!("volume {v:.2}"),
            Cmd::Open { app, who, .. } => format!("open {app} / {who}"),
            Cmd::Reply { app, who, text, .. } => {
                post(hwnd, Msg::Replied { app: app.clone(), who: who.clone(), done: crate::reply::Done::Sent });
                format!("reply {app} / {who} / {text}")
            }
        });
    }
}

/// A page that is scrolled behind the panel: lines of 192 dots from a file.
pub fn back() -> Option<crate::gfx::Pix> {
    static PAGE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    static FROM: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let page = PAGE.get_or_init(|| std::env::var("EL_BACK").ok().and_then(|p| std::fs::read(p).ok()).unwrap_or_default());
    let (line, t) = (192 * 4, FROM.get_or_init(std::time::Instant::now).elapsed().as_secs_f32());
    let rows = (page.len() / line).checked_sub(240)?;
    // Two seconds still, then it moves and stops.
    let y = (((t - 2.).max(0.) * 90.) as usize).min(rows);
    let _ = std::fs::write("back.txt", y.to_string());
    Some(crate::gfx::Pix { w: 192, h: 240, px: page[y * line..(y + 240) * line].to_vec() })
}
