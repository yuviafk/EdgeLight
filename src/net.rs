//! Lyrics from LRCLIB, weather from Open-Meteo, and the logos of websites from
//! themselves. Only the song's name, or the town that
//! was typed, leaves the computer. How songs are searched
//! follows PixelPerch (MIT).
use serde_json::Value;
use windows::core::{w, Error, Result, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Lyrics {
    Looking,
    None,
    /// Nothing came back: probably no internet.
    Offline,
    /// Each line with the second it starts at.
    Timed(Vec<(f32, String)>),
    Plain(Vec<String>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub place: String,
    pub now: f32,
    pub feels: f32,
    pub code: i64,
    pub day: bool,
    /// Weather code, high and low of today and the next days.
    pub days: Vec<(i64, f32, f32)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Town {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

struct H(*mut core::ffi::c_void);
impl H {
    fn new(h: *mut core::ffi::c_void) -> Result<H> {
        if h.is_null() { Err(Error::from_thread()) } else { Ok(H(h)) }
    }
}
impl Drop for H {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn get(host: &str, path: &str) -> Result<Option<Value>> {
    Ok(fetch(host, path)?.and_then(|b| serde_json::from_slice(&b).ok()))
}
/// The logo a website has for home screens, else the one for its tab.
pub fn logo(host: &str) -> Option<Vec<u8>> {
    ["/apple-touch-icon.png", "/favicon.ico"].iter().find_map(|p| fetch(host, p).ok().flatten().filter(|b| b.starts_with(b"\x89PNG") || b.starts_with(&[0, 0, 1, 0])))
}
/// The answer, or None when the service says there is none.
fn fetch(host: &str, path: &str) -> Result<Option<Vec<u8>>> {
    let (mut host, mut port, mut flags) = (host.to_string(), 443, WINHTTP_FLAG_SECURE);
    if let Some(p) = cfg!(any(test, feature = "demo")).then(|| std::env::var("EL_NET").ok()).flatten().and_then(|p| p.parse().ok()) {
        (host, port, flags) = ("127.0.0.1".into(), p, WINHTTP_OPEN_REQUEST_FLAGS(0));
    }
    unsafe {
        let s = H::new(WinHttpOpen(w!("EdgeLight/0.4 (personal desktop panel)"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(s.0, 6000, 6000, 8000, 8000)?;
        let c = H::new(WinHttpConnect(s.0, &HSTRING::from(host), port, 0))?;
        let q = H::new(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        WinHttpSendRequest(q.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(q.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(q.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&raw mut code).cast()), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Ok(None);
        }
        let mut all = Vec::new();
        loop {
            let mut b = vec![0u8; 32 << 10];
            let mut n = 0;
            WinHttpReadData(q.0, b.as_mut_ptr().cast(), b.len() as u32, &mut n)?;
            if n == 0 {
                return Ok(Some(all));
            }
            all.extend_from_slice(&b[..n as usize]);
            // Every answer asked for is far smaller.
            if all.len() > 2 << 20 {
                return Ok(None);
            }
        }
    }
}
fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

// ---- lyrics

/// "[01:02.50]words", also several times for one line.
fn timed(s: &str) -> Vec<(f32, String)> {
    let mut v = Vec::new();
    for mut l in s.lines() {
        let mut at = Vec::new();
        while let Some((t, rest)) = l.trim_start().strip_prefix('[').and_then(|l| l.split_once(']')) {
            let Some(x) = t.split_once(':').and_then(|(m, s)| Some(f32::from(m.trim().parse::<u16>().ok()?) * 60. + s.parse::<f32>().ok().filter(|s| (0. ..60.).contains(s))?)) else { break };
            at.push(x);
            l = rest;
        }
        v.extend(at.into_iter().map(|t| (t, l.trim().to_string())));
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}
fn words(v: &Value) -> Option<Lyrics> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    let t = text("syncedLyrics").map(timed).filter(|t| !t.is_empty());
    t.map(Lyrics::Timed).or_else(|| Some(Lyrics::Plain(text("plainLyrics")?.lines().map(|l| l.trim().to_string()).collect())))
}
/// "Artist - Song (Official Video)" by "ArtistVEVO" is "Song" by "Artist".
fn tidy(title: &str, artist: &str) -> (String, String) {
    let mut t = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[']) {
        let Some(j) = rest[i..].find(if rest[i..].starts_with('(') { ')' } else { ']' }) else { break };
        let inside = rest[i + 1..i + j].to_lowercase();
        t.push_str(&rest[..i]);
        if !["official", "video", "audio", "lyric", "visuali", "remaster", "4k", "hd"].iter().any(|w| inside.contains(w)) {
            t.push_str(&rest[i..=i + j]);
        }
        rest = &rest[i + j + 1..];
    }
    t.push_str(rest);
    let mut t = t.split(" | ").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut a = artist.trim().trim_end_matches(" - Topic").to_string();
    if a.is_ascii() && a.len() > 4 && a.to_ascii_lowercase().ends_with("vevo") {
        a.truncate(a.len() - 4);
    }
    if let Some((l, r)) = [" - ", " – ", " — "].iter().find_map(|s| t.split_once(s)) {
        (a, t) = (l.trim().into(), r.trim().into());
    }
    (t, a.trim().into())
}
pub fn lyrics(title: &str, artist: &str, secs: f32) -> Lyrics {
    find(title, artist, secs).unwrap_or_else(|e| {
        crate::log(&format!("lyrics: {e}"));
        Lyrics::Offline
    })
}
fn find(title: &str, artist: &str, secs: f32) -> Result<Lyrics> {
    const HOST: &str = "lrclib.net";
    let mut plain = None;
    if secs > 0. {
        match get(HOST, &format!("/api/get?artist_name={}&track_name={}&duration={}", enc(artist), enc(title), secs.round()))?.as_ref().and_then(words) {
            Some(t @ Lyrics::Timed(_)) => return Ok(t),
            p => plain = p,
        }
    }
    let first = (title.to_string(), artist.to_string());
    let second = tidy(title, artist);
    let mut tries = vec![first.clone()];
    if second != first && !second.0.is_empty() {
        tries.push(second);
    }
    for (t, a) in tries {
        let Some(Value::Array(hits)) = get(HOST, &format!("/api/search?artist_name={}&track_name={}", enc(&a), enc(&t)))? else { continue };
        // Another recording has its lines at other times.
        let close = |h: &&Value| secs <= 0. || h.get("duration").and_then(Value::as_f64).is_some_and(|d| (d - f64::from(secs)).abs() <= 3.);
        if let Some(t) = hits.iter().filter(close).filter_map(words).find(|w| matches!(w, Lyrics::Timed(_))) {
            return Ok(t);
        }
        plain = plain.or_else(|| hits.iter().filter_map(words).map(|w| match w {
            Lyrics::Timed(t) => Lyrics::Plain(t.into_iter().map(|t| t.1).collect()),
            w => w,
        }).next());
    }
    Ok(plain.unwrap_or(Lyrics::None))
}

// ---- weather

/// The town called that; None when there is no such place.
pub fn town(name: &str) -> Result<Option<Town>> {
    let v = get("geocoding-api.open-meteo.com", &format!("/v1/search?name={}&count=1&language=en&format=json", enc(name)))?;
    let Some(h) = v.as_ref().and_then(|v| v.get("results")?.get(0)) else { return Ok(None) };
    let n = |k: &str| h.get(k).and_then(Value::as_f64);
    let Some((lat, lon)) = n("latitude").zip(n("longitude")) else { return Ok(None) };
    Ok(Some(Town { name: h.get("name").and_then(Value::as_str).unwrap_or(name).replace(['\t', '\n'], " "), lat, lon }))
}
pub fn weather(t: &Town) -> Result<Option<Weather>> {
    let path = format!("/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,apparent_temperature,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=4", t.lat, t.lon);
    Ok(get("api.open-meteo.com", &path)?.and_then(|v| read(&v, &t.name)))
}
fn read(v: &Value, place: &str) -> Option<Weather> {
    let (now, day) = (v.get("current")?, v.get("daily")?);
    let n = |k: &str| now.get(k)?.as_f64().map(|x| x as f32);
    let list = |k: &str| Some(day.get(k)?.as_array()?.iter().map(|x| x.as_f64().unwrap_or(0.) as f32).collect::<Vec<_>>());
    let (c, hi, lo) = (list("weather_code")?, list("temperature_2m_max")?, list("temperature_2m_min")?);
    let days = c.iter().zip(&hi).zip(&lo).map(|((c, h), l)| (*c as i64, *h, *l)).collect();
    Some(Weather { place: place.into(), now: n("temperature_2m")?, feels: n("apparent_temperature")?, code: n("weather_code")? as i64, day: n("is_day") != Some(0.), days })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_timed_words() {
        let l = |t: f32, s: &str| (t, s.to_string());
        assert_eq!(timed("[ar:Someone]\n[00:12.50][01:02]Chorus\n[00:05.1] Verse one \nno time"), [l(5.1, "Verse one"), l(12.5, "Chorus"), l(62., "Chorus")]);
        assert!(timed("[00:99]x\n[a:b]\n[").is_empty());
        let v: Value = serde_json::from_str(r#"{"syncedLyrics":null,"plainLyrics":"a\nb"}"#).unwrap();
        assert_eq!(words(&v), Some(Lyrics::Plain(vec!["a".into(), "b".into()])));
        assert_eq!(words(&serde_json::from_str(r#"{"syncedLyrics":"","plainLyrics":null}"#).unwrap()), None);
    }
    #[test]
    fn video_titles_become_songs() {
        let t = |a: &str, b: &str| tidy(a, b);
        assert_eq!(t("Some Band - Night Bus (Official Video)", "SomeBandVEVO"), ("Night Bus".into(), "Some Band".into()));
        assert_eq!(t("Night Bus [Lyrics]", "Some Band - Topic"), ("Night Bus".into(), "Some Band".into()));
        assert_eq!(t("Night Bus (Live)", "Some Band"), ("Night Bus (Live)".into(), "Some Band".into()));
        for s in ["", "(", "[)", "ह (ऑफिशियल", " - "] {
            let _ = tidy(s, "वीवो");
        }
        assert_eq!(enc("a&b=ह"), "a%26b%3D%E0%A4%B9");
    }
    #[test]
    fn reads_the_weather() {
        let v = serde_json::from_str(r#"{"current":{"temperature_2m":9.0,"apparent_temperature":7.1,"weather_code":3,"is_day":0},"daily":{"weather_code":[3,61],"temperature_2m_max":[9.4,8.9],"temperature_2m_min":[8.7,-7.4]}}"#).unwrap();
        assert_eq!(read(&v, "Pune"), Some(Weather { place: "Pune".into(), now: 9., feels: 7.1, code: 3, day: false, days: vec![(3, 9.4, 8.7), (61, 8.9, -7.4)] }));
        assert_eq!(read(&serde_json::json!({"error": true}), ""), None);
    }
    /// Needs a stand-in for the services on the port in EL_NET.
    #[test]
    #[ignore]
    fn asks_the_services() {
        let Lyrics::Timed(l) = lyrics("Still Water", "Evening Tape", 214.) else { panic!() };
        assert_eq!(l[0], (80., "Lamps come on along the water".into()));
        assert!(logo("x.com").is_some());
        assert_eq!(lyrics("Nothing", "Nobody", 100.), Lyrics::None);
        assert_eq!(town("Nowhere").unwrap(), None);
        let w = weather(&town("Pune").unwrap().unwrap()).unwrap().unwrap();
        assert_eq!((w.place.as_str(), w.days.len()), ("Pune", 4));
    }
}
