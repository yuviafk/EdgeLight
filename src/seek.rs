//! Finds apps and files by a word. What there is on this computer is listed when
//! the first letter is typed, and forgotten again some time after the last one.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use windows::core::{w, Result, HSTRING};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

use crate::worker::{newest, Msg};
use crate::{log, post, system};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    App,
    File,
    Folder,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub kind: Kind,
    pub name: String,
    /// Where it is, in short.
    pub about: String,
    /// What Windows opens.
    pub path: String,
}
/// What its icon is kept under.
pub const ICON: &str = "hit ";
/// How many files and folders are listed, and how many are shown.
const MOST: usize = 80_000;
const SHOWN: usize = 24;

/// How well a name fits what was typed, or not at all. Every word has to be in
/// it; at the very start it counts most, then at the start of a word.
pub fn score(name: &str, want: &[String]) -> Option<i32> {
    if want.is_empty() {
        return None;
    }
    let low = name.to_lowercase();
    let mut sum = 0;
    for w in want {
        let at = low.match_indices(w.as_str()).map(|(i, _)| match i {
            0 => 3,
            i if low[..i].chars().next_back().is_some_and(|c| !c.is_alphanumeric()) => 2,
            _ => 1,
        }).max()?;
        sum += at * 100;
    }
    let sum = sum / want.len() as i32;
    // A whole name beats a longer one that begins with it.
    let exact = want.len() == 1 && (low == want[0] || low.rsplit_once('.').is_some_and(|(s, _)| s == want[0]));
    Some(sum + if exact { 90 } else { 0 } - (low.chars().count().min(60) as i32) / 2)
}
pub fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split_whitespace().map(String::from).collect()
}

/// A path, where its name begins, and whether it is a folder.
type Entry = (Box<str>, u32, bool);
struct Index {
    files: Vec<Entry>,
    /// The name and what opens it.
    apps: Vec<(String, String)>,
    at: Instant,
}
/// Folders that only programs look into.
fn boring(name: &str) -> bool {
    name.starts_with(['.', '$', '~']) || ["node_modules", "appdata", "__pycache__", "target", "windows", "program files", "program files (x86)", "programdata", "windowsapps", "system volume information", "recovery", "msocache", "perflogs", "site-packages", "steamapps", "xboxgames"].contains(&name.to_lowercase().as_str())
}
/// The person's own folders first, then what is on the other drives.
fn roots() -> Vec<(PathBuf, usize)> {
    let mut v: Vec<(PathBuf, usize)> = vec![];
    unsafe {
        for id in [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music, &FOLDERID_Profile] {
            let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) else { continue };
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0.cast()));
            if !s.is_empty() {
                v.push((s.into(), 9));
            }
        }
        let home = std::env::var("SystemDrive").unwrap_or("C:".into()).to_uppercase();
        let all = GetLogicalDrives();
        for i in 0..26 {
            let d = format!("{}:\\", char::from(b'A' + i));
            // 3 is a drive that is built in.
            if all >> i & 1 == 1 && !d.starts_with(&home) && GetDriveTypeW(&HSTRING::from(d.as_str())) == 3 {
                v.push((d.into(), 6));
            }
        }
    }
    v
}
/// Goes through the folders level by level, so what lies near the top is there
/// even when it has to stop.
fn walk(roots: Vec<(PathBuf, usize)>, most: usize, until: Instant, mut meanwhile: impl FnMut()) -> Vec<Entry> {
    let mut v: Vec<Entry> = vec![];
    let mut been = std::collections::HashSet::new();
    let mut next: Vec<(PathBuf, usize)> = roots;
    while !next.is_empty() {
        let mut deeper = vec![];
        for (dir, deep) in next {
            if v.len() >= most || Instant::now() > until {
                return v;
            }
            meanwhile();
            if !been.insert(dir.to_string_lossy().to_lowercase()) {
                continue;
            }
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let Ok(t) = e.file_type() else { continue };
                let name = e.file_name().to_string_lossy().into_owned();
                // Links could lead round in a circle.
                if t.is_symlink() || boring(&name) || name.eq_ignore_ascii_case("desktop.ini") || name.to_lowercase().starts_with("ntuser.") {
                    continue;
                }
                let p = e.path();
                if t.is_dir() && deep > 0 {
                    deeper.push((p.clone(), deep - 1));
                }
                let s = p.to_string_lossy().into_owned();
                let n = s.len() - name.len().min(s.len());
                v.push((s.into_boxed_str(), n as u32, t.is_dir()));
                if v.len() >= most {
                    return v;
                }
            }
        }
        next = deeper;
    }
    v
}
/// Every app of the start menu, also those from the Store.
fn apps() -> Result<Vec<(String, String)>> {
    let mut v = vec![];
    unsafe {
        let all: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let list: IEnumShellItems = all.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            let mut n = 0;
            if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(i) = one[0].take() else { break };
            let text = |how| i.GetDisplayName(how).map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0.cast())); s });
            let (Ok(name), Ok(id)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) else { continue };
            // Help pages and uninstallers stand there too.
            let low = name.to_lowercase();
            if !name.is_empty() && !id.starts_with("http") && !low.starts_with("uninstall") && !low.contains("readme") {
                v.push((name, format!("shell:AppsFolder\\{id}")));
            }
        }
    }
    Ok(v)
}
fn lower_folder(p: &str) -> String {
    let p = Path::new(p);
    let name = |p: Option<&Path>| p.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    match (name(p.parent()), name(p.parent().and_then(Path::parent))) {
        // Your own folder needs no name.
        (Some(a), Some(b)) if std::env::var("USERNAME").is_ok_and(|u| u.eq_ignore_ascii_case(&b)) => a,
        (Some(a), Some(b)) => format!("{b} › {a}"),
        (Some(a), None) => a,
        _ => p.parent().map(|p| p.display().to_string()).unwrap_or_default(),
    }
}
fn best(i: &Index, want: &[String]) -> Vec<(i32, Found)> {
    let mut v: Vec<(i32, Found)> = i.apps.iter().filter_map(|(n, p)| Some((score(n, want)? + 60, Found { kind: Kind::App, name: n.clone(), about: "App".into(), path: p.clone() }))).collect();
    let mut f: Vec<(i32, &Entry)> = i.files.iter().filter_map(|e| Some((score(&e.0[e.1 as usize..], want)?, e))).collect();
    f.sort_by_key(|x| std::cmp::Reverse(x.0));
    f.truncate(SHOWN * 2);
    for (s, (p, n, dir)) in f {
        // It may be gone since it was listed; what was used lately comes first.
        let Ok(m) = std::fs::metadata(&**p) else { continue };
        let days = m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).map_or(999, |d| d.as_secs() / 86_400);
        let new = match days { 0..=1 => 30, 2..=7 => 20, 8..=31 => 10, _ => 0 };
        v.push((s + new, Found { kind: if *dir { Kind::Folder } else { Kind::File }, name: p[*n as usize..].into(), about: lower_folder(p), path: p.to_string() }));
    }
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    v.truncate(SHOWN);
    v
}

pub fn run(hwnd: isize, rx: &Receiver<String>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut index: Option<Index> = None;
    loop {
        let q = match rx.recv_timeout(Duration::from_secs(if index.as_ref().is_some_and(|i| !i.files.is_empty()) { 120 } else { 86_400 })) {
            Ok(q) => q,
            Err(RecvTimeoutError::Timeout) => {
                // The apps are few and stay.
                if let Some(i) = &mut index {
                    i.files = vec![];
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Only the last of what was typed meanwhile counts.
        let mut q = newest(q, rx, |_, _| true).pop().unwrap_or_default();
        if index.as_ref().is_none_or(|i| i.files.is_empty() || i.at.elapsed().as_secs() > 300) {
            let t = Instant::now();
            let apps = apps().unwrap_or_else(|e| {
                log(&format!("search: no list of apps: {e}"));
                vec![]
            });
            let mut i = Index { files: vec![], apps, at: t };
            tell(hwnd, &i, &q, false);
            // Apps are there at once, also for what is typed while the files
            // are being listed.
            let files = walk(roots(), MOST, t + Duration::from_secs(12), || if let Some(n) = rx.try_iter().last() {
                q = n;
                tell(hwnd, &i, &q, false);
            });
            i.files = files;
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| log(&format!("search: {} apps and {} files listed in {} ms", i.apps.len(), i.files.len(), t.elapsed().as_millis())));
            index = Some(i);
        }
        if let Some(i) = &index {
            tell(hwnd, i, &q, true);
        }
    }
}
fn tell(hwnd: isize, i: &Index, q: &str, done: bool) {
    let want = words(q);
    if want.is_empty() {
        return;
    }
    let v = best(i, &want);
    post(hwnd, Msg::Found(q.into(), v.clone(), done));
    for (_, f) in v.iter().take(if done { 12 } else { 6 }) {
        if let Ok(x) = system::shown(&f.path, 48, true) {
            post(hwnd, Msg::Logo(format!("{ICON}{}", f.path), x));
        }
    }
}
/// Opens the folder with the file marked in it.
pub fn show_in_folder(p: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let id = ILCreateFromPathW(&HSTRING::from(p));
        if !id.is_null() {
            let _ = SHOpenFolderAndSelectItems(id, None, 0);
            ILFree(Some(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_best_name_comes_first() {
        let s = |n: &str, q: &str| score(n, &words(q));
        assert!(s("Spotify", "spot") > s("My Spotify list.txt", "spot") && s("My Spotify list.txt", "spot") > s("Hotspot.txt", "spot"));
        assert!(s("report.pdf", "report") > s("report final.pdf", "report"));
        assert!(s("Invoice March 2026.pdf", "march inv").is_some() && s("Invoice.pdf", "march inv").is_none());
        assert!(s("फोटो राय.jpg", "फोटो").is_some() && s("İstanbul.txt", "i").is_some() && s("x", "").is_none() && s("", "a").is_none());
    }
    #[test]
    fn files_are_found_and_what_is_boring_is_not() {
        let d = crate::data_dir().join("seek test");
        let _ = std::fs::remove_dir_all(&d);
        for p in ["Trip/Goa", "node_modules/Goa", ".git"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        for p in ["Goa plan.txt", "Trip/Goa/beach.jpg", "node_modules/Goa/x.js", ".git/Goa", "Trip/notes.md", "desktop.ini"] {
            std::fs::write(d.join(p), "x").unwrap();
        }
        let soon = || Instant::now() + Duration::from_secs(5);
        // A root inside another one, as Documents is, is found as a folder too.
        let mut looked = 0;
        let all = walk(vec![(d.join("Trip"), 5), (d.clone(), 5), (d.clone(), 5)], 999, soon(), || looked += 1);
        assert!(looked > 3 && all.iter().filter(|e| e.0.ends_with("Trip")).count() == 1);
        let names: Vec<_> = all.iter().map(|e| &e.0[e.1 as usize..]).collect();
        assert_eq!(names.iter().filter(|n| **n == "beach.jpg").count(), 1, "{names:?}");
        assert!(!names.iter().any(|n| ["x.js", "desktop.ini", ".git", "node_modules"].contains(n)));
        let i = Index { files: all, apps: vec![("Goa Maps".into(), "shell:x".into())], at: Instant::now() };
        let v = best(&i, &words("goa"));
        assert_eq!(v.iter().map(|f| f.1.name.as_str()).collect::<std::collections::HashSet<_>>(), ["Goa Maps", "Goa plan.txt", "Goa"].into());
        assert!(v.iter().any(|f| f.1.kind == Kind::Folder && f.1.about.ends_with("Trip")));
        // Deleted since, and no more than asked for.
        std::fs::remove_file(d.join("Goa plan.txt")).unwrap();
        assert!(!best(&i, &words("plan")).iter().any(|f| f.1.name == "Goa plan.txt"));
        assert_eq!(walk(vec![(d.clone(), 5)], 2, soon(), || {}).len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn all_of_this_computer_does_not_take_for_ever() {
        let t = Instant::now();
        let v = walk(roots(), 3000, t + Duration::from_secs(3), || {});
        assert!(t.elapsed().as_secs() < 6 && v.len() <= 3000);
    }
}
