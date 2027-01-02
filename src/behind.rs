//! What is behind the open panel, as it is now. Windows' magnifier is used for
//! that, as it can leave one window out; the panel would only see itself else.
//! It looks while the panel can be seen, and tells only what has changed.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::{gfx::Pix, log, post, worker::Msg};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HRGN;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Magnification::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static WANTED: AtomicBool = AtomicBool::new(false);
/// A picture is on its way and not drawn yet.
static SENT: AtomicBool = AtomicBool::new(false);
static SCALE: AtomicU32 = AtomicU32::new(0);
static EYE: OnceLock<()> = OnceLock::new();
static EYE_ID: AtomicU32 = AtomicU32::new(0);
static SEEN: Mutex<Option<Pix>> = Mutex::new(None);

pub fn want(hwnd: HWND, on: bool, scale: f32) {
    SCALE.store(scale.to_bits(), SeqCst);
    if WANTED.swap(on, SeqCst) == on || !on {
        return;
    }
    let h = hwnd.0 as isize;
    EYE.get_or_init(|| drop(std::thread::spawn(move || unsafe { watch(HWND(h as _)) })));
    let _ = unsafe { PostThreadMessageW(EYE_ID.load(SeqCst), WM_NULL, WPARAM(0), LPARAM(0)) };
}
pub fn drawn() {
    SENT.store(false, SeqCst);
}

enum Eye {
    Glass(HWND),
    /// The panel is left out of every picture of the screen while it is open.
    Hidden,
    Blind,
}
/// Waits until the panel is opened. It has a window, and other programs that send
/// something to all windows wait for its answer, so it may not just sleep.
unsafe fn rest() {
    MsgWaitForMultipleObjects(None, false, 2000, QS_ALLINPUT);
    answer();
}
unsafe fn answer() {
    let mut m = MSG::default();
    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
        DispatchMessageW(&m);
    }
}
unsafe fn watch(hwnd: HWND) {
    EYE_ID.store(GetCurrentThreadId(), SeqCst);
    let mut eye = magnifier(hwnd).map_or_else(|| { log("behind: no magnifier"); Eye::Hidden }, Eye::Glass);
    let (mut last, mut told): (Option<Pix>, bool) = (None, false);
    loop {
        if !WANTED.load(SeqCst) {
            if let Eye::Hidden = eye {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_NONE);
            }
            last = None;
            rest();
            continue;
        }
        answer();
        let from = Instant::now();
        let k = f32::from_bits(SCALE.load(SeqCst));
        #[cfg(feature = "demo")]
        let pic = crate::demo::back();
        #[cfg(not(feature = "demo"))]
        let pic = match eye {
            Eye::Glass(g) => {
                let p = through(g, hwnd, k);
                if p.is_none() {
                    log("behind: the magnifier shows nothing");
                    eye = Eye::Hidden;
                    continue;
                }
                p
            }
            Eye::Hidden => {
                let mut now = 0;
                let _ = GetWindowDisplayAffinity(hwnd, &mut now);
                if now != WDA_EXCLUDEFROMCAPTURE.0 {
                    if let Err(e) = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) {
                        log(&format!("behind: stays as it was when opened: {e}"));
                        eye = Eye::Blind;
                        continue;
                    }
                    // Until Windows has drawn the screen without it.
                    std::thread::sleep(Duration::from_millis(80));
                }
                crate::screen(hwnd, k)
            }
            Eye::Blind => {
                rest();
                continue;
            }
        };
        let took = from.elapsed();
        if let Some(p) = pic.filter(|p| last.as_ref().is_none_or(|l| differs(l, p))) {
            if !told {
                told = true;
                log(&format!("behind: is followed by {}, {:.1} ms each", if let Eye::Glass(_) = eye { "the magnifier" } else { "leaving the panel out" }, took.as_secs_f32() * 1000.));
            }
            SENT.store(true, SeqCst);
            post(hwnd.0 as isize, Msg::Behind(p.clone()));
            last = Some(p);
        }
        // Never busy for more than a part of the time, also on a slow computer.
        while SENT.load(SeqCst) && WANTED.load(SeqCst) && from.elapsed().as_secs() < 1 {
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep((from.elapsed() * 3 / 2).clamp(Duration::from_millis(25), Duration::from_millis(400)));
    }
}
unsafe fn magnifier(hwnd: HWND) -> Option<HWND> {
    if cfg!(feature = "demo") || !MagInitialize().as_bool() {
        return None;
    }
    // Never shown; the magnifier has to live in a window.
    let host = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok()?;
    let g = CreateWindowExW(WINDOW_EX_STYLE(0), WC_MAGNIFIERW, None, WS_CHILD, 0, 0, 0, 0, Some(host), None, None, None).ok()?;
    let mut out = [hwnd];
    (MagSetImageScalingCallback(g, Some(shown)).as_bool() && MagSetWindowFilterList(g, MW_FILTERMODE_EXCLUDE, 1, out.as_mut_ptr()).as_bool()).then_some(g)
}
unsafe fn through(g: HWND, hwnd: HWND, k: f32) -> Option<Pix> {
    let (x, y, w, h) = crate::behind_at(hwnd, k)?;
    SetWindowPos(g, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER).ok()?;
    *SEEN.lock().ok()? = None;
    // The picture comes before this returns.
    if !MagSetWindowSource(g, RECT { left: x, top: y, right: x + w, bottom: y + h }).as_bool() {
        return None;
    }
    SEEN.lock().ok()?.take()
}
unsafe extern "system" fn shown(_: HWND, src: *mut core::ffi::c_void, h: MAGIMAGEHEADER, _: *mut core::ffi::c_void, _: MAGIMAGEHEADER, _: RECT, _: RECT, _: HRGN) -> BOOL {
    let (w, high, line) = (h.width as usize, h.height as usize, h.stride as usize);
    if !src.is_null() && w > 1 && high > 1 && line >= w * 4 && h.cbSize >= line * high {
        let b = std::slice::from_raw_parts(src.cast::<u8>(), line * high);
        // Nothing at all means that it does not work here.
        if b.iter().step_by(97).any(|v| *v != 0) {
            if let Ok(mut s) = SEEN.lock() {
                *s = Some(small(b, w, high, line));
            }
        }
    }
    BOOL(1)
}
/// The picture in the size that the glass is made in.
fn small(b: &[u8], w: usize, h: usize, line: usize) -> Pix {
    const W: usize = crate::RAW.0 as usize;
    const H: usize = crate::RAW.1 as usize;
    let mut px = Vec::with_capacity(W * H * 4);
    for y in 0..H {
        for x in 0..W {
            // Nine places in each part are enough, as it is blurred anyway.
            let mut sum = [0u32; 3];
            for j in 0..3 {
                for i in 0..3 {
                    let at = ((y * 3 + j) * h / (H * 3)) * line + ((x * 3 + i) * w / (W * 3)) * 4;
                    for c in 0..3 {
                        sum[c] += u32::from(b[at + c]);
                    }
                }
            }
            px.extend([(sum[0] / 9) as u8, (sum[1] / 9) as u8, (sum[2] / 9) as u8, 255]);
        }
    }
    Pix { w: W as u32, h: H as u32, px }
}
fn differs(a: &Pix, b: &Pix) -> bool {
    a.px.len() != b.px.len() || a.px.iter().zip(&b.px).filter(|(a, b)| a.abs_diff(**b) > 5).count() > a.px.len() / 2000
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_gets_small_and_changes_are_seen() {
        // Left half blue, right half red, with some bytes after each line.
        let (w, h, line) = (400, 500, 1612);
        let b: Vec<u8> = (0..h).flat_map(|_| (0..line).map(|i| match (i / 4 < 200, i % 4) { (true, 0) | (false, 2) => 200, _ => 0 })).collect();
        let p = small(&b, w, h, line);
        assert_eq!((p.px.len(), &p.px[..4], &p.px[p.px.len() - 4..]), (192 * 240 * 4, &[200, 0, 0, 255][..], &[0, 0, 200, 255][..]));
        let mut q = p.clone();
        assert!(!differs(&p, &q));
        q.px[..400].fill(90);
        assert!(differs(&p, &q));
    }
}
