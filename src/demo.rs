//! Made-up data and picture files, only for testing the look.
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::worker::*;
use crate::{log, post};

pub fn dump(g: &crate::gfx::Gfx) {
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
        post(hwnd, Msg::Song(Some(Song { title: "Still Water".into(), artist: "Evening Tape".into(), len: 214., at: 91., playing: true })));
        post(hwnd, Msg::Volume(0.62));
        post(hwnd, Msg::Lyrics("Still Water".into(), crate::net::lyrics("Still Water", "Evening Tape", 214.)));
        let p = |n: &str, mb, w: usize| crate::system::Proc { name: n.into(), mb, windows: vec![1; w] };
        post(hwnd, Msg::Programs(vec![p("Chrome", 2310, 2), p("Discord", 640, 1), p("Edge", 512, 1), p("VS Code", 498, 1), p("Windows Security", 241, 0), p("Spotify", 230, 1), p("Windows desktop", 180, 0), p("WhatsApp", 176, 1), p("Windows Search", 90, 0), p("Edge light", 9, 0), p("Notepad", 8, 1)]));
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
    while let Ok(c) = rx.recv() {
        log(&match c {
            Cmd::Shown(b) => format!("shown {b}"),
            Cmd::Media(s, t) => format!("media {s} {t:.0}"),
            Cmd::Dismiss(i) => format!("dismiss {i}"),
            Cmd::Clear => "clear".into(),
            Cmd::Look(_) => continue,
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
            Cmd::Volume(v) => format!("volume {v:.2}"),
            Cmd::Open { app, who, .. } => format!("open {app} / {who}"),
            Cmd::Reply { app, who, text, .. } => {
                post(hwnd, Msg::Replied { app: app.clone(), who: who.clone(), typed: true, copied: true });
                format!("reply {app} / {who} / {text}")
            }
        });
    }
}
