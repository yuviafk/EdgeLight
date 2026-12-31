//! The picture of who wrote. Windows leaves it out when it hands over a
//! notification, but keeps it in its own list of them, a small SQLite file.
//! That is only read, with the SQLite that comes with Windows.
use std::ffi::{c_char, c_int, c_void};
use std::path::PathBuf;

use windows::core::{s, w};
use windows::Win32::System::LibraryLoader::*;

use crate::worker::Note;

/// What the pictures are kept under: each belongs to one message, as two
/// people can have the same name.
pub const KEY: &str = "photo ";
pub fn key(n: &Note) -> String {
    format!("{KEY}{}", n.id)
}

/// The website a note came from, and the file of its logo.
#[derive(Clone)]
pub struct Site {
    pub host: String,
    pub logo: Option<PathBuf>,
}
/// One notification in the list of Windows.
struct Row {
    xml: String,
    /// What Windows knows the sender by; Edge puts the website in it.
    from: String,
    logo: String,
}
impl Row {
    fn site(&self) -> Option<Site> {
        let host = source(&self.xml).or_else(|| host(self.from.split_once('!')?.1))?;
        Some(Site { host, logo: path(&self.logo, &self.from) })
    }
}
type Found = (Result<Vec<u8>, &'static str>, Option<Site>);
/// The picture for each note, or why there is none, and its website.
pub fn find(notes: &[&Note]) -> Vec<Found> {
    let rows = match rows() {
        Ok(r) => r,
        Err(e) => return notes.iter().map(|_| (Err(e), None)).collect(),
    };
    let photo = |x: &Row| path(&src(&x.xml).ok_or("the app sent none")?, &x.from).ok_or("not a file on this computer");
    // A browser throws its pictures away after some seconds, so they are kept
    // here for as long as Windows has the message.
    let kept = crate::data_dir().join("faces");
    let names: Vec<_> = rows.iter().filter_map(|x| photo(x).ok()?.file_name().map(|n| n.to_owned())).collect();
    for f in std::fs::read_dir(&kept).into_iter().flatten().flatten() {
        if !names.contains(&f.file_name()) {
            let _ = std::fs::remove_file(f.path());
        }
    }
    let read = |p: &PathBuf| std::fs::metadata(p).ok().filter(|m| m.len() < 8 << 20).and_then(|_| std::fs::read(p).ok()).filter(|b| !b.is_empty());
    notes.iter().map(|n| {
        let Some(x) = rows.iter().find(|x| same(&x.xml, n)) else { return (Err("not in the list"), None) };
        let site = x.site();
        let get = || {
            let p = photo(x)?;
            let copy = p.file_name().filter(|_| site.is_some()).map(|n| kept.join(n));
            let b = read(&p);
            if let (Some(b), Some(c)) = (&b, &copy) {
                let _ = std::fs::create_dir_all(&kept).and_then(|()| std::fs::write(c, b));
            }
            b.or_else(|| read(copy.as_ref()?)).ok_or("the file is gone")
        };
        (get(), site)
    }).collect()
}

/// The website a browser names under its notifications.
fn source(xml: &str) -> Option<String> {
    xml.split("<text").skip(1).filter_map(|p| p.split_once('>')).find(|(t, _)| attr(t, "placement").is_some_and(|p| p == "attribution")).and_then(|(_, p)| host(&plain(p.split_once("</text>")?.0)))
}
/// "https://web.snapchat.com/" is "web.snapchat.com"; None for other words.
pub fn host(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("https://").trim_end_matches('/').to_lowercase();
    let end = s.rsplit('.').next().unwrap_or("");
    let fine = s.len() < 100 && s.contains('.') && s.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    (fine && end.len() > 1 && end.bytes().all(|b| b.is_ascii_alphabetic()) && end != "local").then_some(s)
}
/// "web.snapchat.com" is Snapchat.
pub fn called(host: &str) -> String {
    let p: Vec<&str> = host.split('.').collect();
    // "bbc.co.uk" has one more part at its end.
    let at = if p.len() > 2 && p[p.len() - 1].len() == 2 && p[p.len() - 2].len() < 4 { 3 } else { 2 };
    let n = p[p.len().saturating_sub(at)];
    n[..1].to_uppercase() + &n[1..]
}

fn same(xml: &str, n: &Note) -> bool {
    let t = texts(xml);
    t.first().is_some_and(|w| *w == n.who) && t.get(1).is_none_or(|b| n.text.starts_with(b.lines().next().unwrap_or("").trim()))
}
fn texts(xml: &str) -> Vec<String> {
    xml.split("<text").skip(1).filter_map(|p| {
        let (_, p) = p.split_once('>')?;
        Some(plain(p.split_once("</text>")?.0))
    }).filter(|s| !s.trim().is_empty()).collect()
}
fn src(xml: &str) -> Option<String> {
    let tag = xml.split("<image").skip(1).filter_map(|p| p.split_once('>')).map(|p| p.0).find(|t| attr(t, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")))?;
    attr(tag, "src")
}
fn attr(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    loop {
        let at = rest.find(&format!("{name}="))?;
        let whole = rest[..at].ends_with(char::is_whitespace);
        rest = &rest[at + name.len() + 1..];
        if whole {
            let q = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            return Some(plain(rest[1..].split_once(q)?.0));
        }
    }
}
fn plain(s: &str) -> String {
    let s = s.trim().strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")).unwrap_or(s);
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let c = rest.find(';').and_then(|e| {
            let c = match &rest[1..e] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n => {
                    let n = n.strip_prefix('#')?;
                    char::from_u32(n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?)?
                }
            };
            Some((c, e + 1))
        });
        let (c, n) = c.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[n..];
    }
    out + rest
}

/// Only files on a drive of this computer: an address on another one would
/// send it this person's sign-in.
fn path(src: &str, aumid: &str) -> Option<PathBuf> {
    let dec = unescape(src);
    if let Some(p) = dec.strip_prefix("ms-appdata:///") {
        let (kind, p) = p.split_once('/')?;
        let dir = match kind { "local" => "LocalState", "temp" => "TempState", "roaming" => "RoamingState", _ => return None };
        let fam = aumid.split('!').next().filter(|f| !f.contains(['\\', '/']) && f.contains('_'))?;
        let p = p.replace('/', "\\");
        if p.split('\\').any(|s| s == "..") {
            return None;
        }
        return Some(PathBuf::from(std::env::var("LOCALAPPDATA").ok()?).join("Packages").join(fam).join(dir).join(p));
    }
    let p = dec.strip_prefix("file:///").unwrap_or(src).replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then(|| p.into())
}
fn unescape(s: &str) -> String {
    let (b, mut v, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        v.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&v).into_owned()
}

type Db = *mut c_void;
fn rows() -> Result<Vec<Row>, &'static str> {
    let file = std::env::var("LOCALAPPDATA").map_err(|_| "no folder")? + "\\Microsoft\\Windows\\Notifications\\wpndatabase.db\0";
    unsafe {
        let lib = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS).map_err(|_| "no SQLite")?;
        macro_rules! f {
            ($n:literal, $t:ty) => { std::mem::transmute::<_, $t>(GetProcAddress(lib, s!($n)).ok_or("no SQLite")?) };
        }
        let open = f!("sqlite3_open_v2", unsafe extern "system" fn(*const c_char, *mut Db, c_int, *const c_char) -> c_int);
        let wait = f!("sqlite3_busy_timeout", unsafe extern "system" fn(Db, c_int) -> c_int);
        let prepare = f!("sqlite3_prepare_v2", unsafe extern "system" fn(Db, *const c_char, c_int, *mut Db, *mut *const c_char) -> c_int);
        let step = f!("sqlite3_step", unsafe extern "system" fn(Db) -> c_int);
        let blob = f!("sqlite3_column_blob", unsafe extern "system" fn(Db, c_int) -> *const u8);
        let size = f!("sqlite3_column_bytes", unsafe extern "system" fn(Db, c_int) -> c_int);
        let done = f!("sqlite3_finalize", unsafe extern "system" fn(Db) -> c_int);
        let close = f!("sqlite3_close", unsafe extern "system" fn(Db) -> c_int);
        let (mut db, mut q) = (std::ptr::null_mut(), std::ptr::null_mut());
        const READ_ONLY: c_int = 1;
        let mut out = Vec::new();
        let ok = open(file.as_ptr().cast(), &mut db, READ_ONLY, std::ptr::null()) == 0 && {
            wait(db, 300);
            prepare(db, c"SELECT n.Payload, h.PrimaryId, (SELECT AssetValue FROM HandlerAssets WHERE HandlerId=h.RecordId AND AssetKey='IconUri') FROM Notification n LEFT JOIN NotificationHandler h ON h.RecordId=n.HandlerId WHERE n.Type='toast' ORDER BY n.ArrivalTime DESC LIMIT 80".as_ptr(), -1, &mut q, std::ptr::null_mut()) == 0
        };
        if ok {
            const ROW: c_int = 100;
            while step(q) == ROW {
                let get = |i| {
                    let (p, n) = (blob(q, i), size(q, i));
                    if p.is_null() || n <= 0 { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(p, n as usize)).into_owned() }
                };
                out.push(Row { xml: get(0), from: get(1), logo: get(2) });
            }
        }
        done(q);
        close(db);
        if ok { Ok(out) } else { Err("the list could not be read") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const X: &str = r#"<toast launch="a"><visual><binding template="ToastGeneric"><text>Riya &amp; Co</text><text>hi &lt;3</text><image src="hero.png"/><image placement="appLogoOverride" hint-crop="circle" src="file:///C:/Users/a%20b/x.png"/></binding></visual></toast>"#;
    fn note(who: &str, text: &str) -> Note {
        Note { id: 1, app: "Discord".into(), aumid: "a_b!App".into(), site: String::new(), who: who.into(), text: text.into(), ms: 0 }
    }
    #[test]
    fn finds_the_picture_of_the_right_person() {
        assert!(same(X, &note("Riya & Co", "hi <3")));
        assert!(!same(X, &note("Riya", "hi <3")) && !same(X, &note("Riya & Co", "bye")));
        assert_eq!(path(&src(X).unwrap(), ""), Some("C:\\Users\\a b\\x.png".into()));
        assert_eq!(src(r#"<image src="a.png"/>"#), None);
    }
    #[test]
    fn stays_on_this_computer() {
        for s in ["file://evil/x.png", "\\\\evil\\x.png", "//evil/x.png", "https://a/x.png", "ms-appdata:///local/../../x", "file:///\\\\evil\\x", ""] {
            assert_eq!(path(s, "a_b!App"), None, "{s}");
        }
        assert!(path("ms-appdata:///local/p/x.png", "a.c_b!App").unwrap().ends_with("Packages\\a.c_b\\LocalState\\p\\x.png"));
    }
    #[test]
    fn knows_the_website_behind_a_browser() {
        let x = X.replace("</binding>", "<text placement=\"attribution\">web.snapchat.com</text></binding>");
        assert_eq!(source(&x).as_deref(), Some("web.snapchat.com"));
        assert_eq!(source(X), None);
        let edge = Row { xml: X.into(), from: "Microsoft.MicrosoftEdge.Stable_8w!https://www.snapchat.com/".into(), logo: "ms-appdata:///local/ToastCollectionIcons/a.png".into() };
        let s = edge.site().unwrap();
        assert_eq!((s.host.as_str(), called(&s.host).as_str()), ("www.snapchat.com", "Snapchat"));
        assert!(s.logo.unwrap().ends_with("Packages\\Microsoft.MicrosoftEdge.Stable_8w\\LocalState\\ToastCollectionIcons\\a.png"));
        assert!(Row { xml: X.into(), from: "Discord_x!App".into(), logo: String::new() }.site().is_none());
        for (h, n) in [("web.snapchat.com", "Snapchat"), ("x.com", "X"), ("www.bbc.co.uk", "Bbc"), ("mail.google.com", "Google")] {
            assert_eq!((host(h).as_deref(), called(h).as_str()), (Some(h), n));
        }
        for s in ["hello there", "ok.", "1.2.3.4", "a..b", "file.", "localhost", "pc.local", "see you at 6.30", "a/b.com", ""] {
            assert_eq!(host(s), None, "{s}");
        }
    }
    #[test]
    fn odd_text_is_no_trouble() {
        for s in ["", "<image", "<image placement='appLogoOverride' src=", "<text>a", "&#xZZ; &;", "%", "%é"] {
            let _ = (src(s), texts(s), plain(s), unescape(s));
        }
        assert_eq!(plain("a &#38; b & c"), "a & b & c");
    }
    /// Needs a list with Riya's message in it; see the build notes.
    #[test]
    #[ignore]
    fn reads_the_list_of_windows() {
        let (a, b, c) = (note("Riya", "Are you coming?"), note("Nobody", "x"), note("Gone", "y"));
        let r = find(&[&a, &b, &c]);
        assert!(r[0].0.as_ref().is_ok_and(|p| p.starts_with(b"\x89PNG")));
        assert_eq!((r[1].0.as_ref().err(), r[2].0.as_ref().err()), (Some(&"not in the list"), Some(&"the file is gone")));
        // Edge deletes its picture; the copy stays as long as the message.
        let p = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("Microsoft\\Windows\\Notifications\\snap.tmp");
        std::fs::copy(p.with_file_name("face a.png"), &p).unwrap();
        let snap = note("Aarav", "sent you a Snap");
        assert!(find(&[&snap])[0].0.is_ok());
        std::fs::remove_file(&p).unwrap();
        let old = crate::data_dir().join("faces").join("old.tmp");
        std::fs::write(&old, b"x").unwrap();
        let (photo, site) = find(&[&snap]).remove(0);
        assert!(photo.is_ok_and(|p| p.starts_with(b"\x89PNG")) && site.is_some_and(|s| s.host == "www.snapchat.com") && !old.exists());
    }
}
