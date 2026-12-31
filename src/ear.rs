//! What the speakers play right now, split into lows, mids and highs. Only
//! heights of bars are kept from it, never the sound, and only while the
//! music tab is open.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::core::Result;
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

use crate::worker::Msg;
use crate::{log, post};

/// A third of them each for lows, mids and highs.
pub const BANDS: usize = 33;
pub type Bands = [f32; BANDS];

static ON: AtomicBool = AtomicBool::new(false);
static RUNS: AtomicBool = AtomicBool::new(false);

pub fn listen(hwnd: isize, on: bool) {
    ON.store(on, Ordering::SeqCst);
    if !on || RUNS.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        while ON.load(Ordering::SeqCst) {
            if let Err(e) = unsafe { hear(hwnd) } {
                log(&format!("sound bars: {e}"));
                std::thread::sleep(Duration::from_secs(5));
            }
        }
        post(hwnd, Msg::Bands([0.; BANDS]));
        RUNS.store(false, Ordering::SeqCst);
    });
}

/// Until it is not wanted any more, or it was quiet for a while: then the
/// sound may have moved to other speakers.
unsafe fn hear(hwnd: isize) -> Result<()> {
    let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let c: IAudioClient = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
    let f = c.GetMixFormat()?;
    let (rate, ch, bits) = ((*f).nSamplesPerSec as f32, usize::from((*f).nChannels), (*f).wBitsPerSample);
    let ready = c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, f, None);
    CoTaskMemFree(Some(f.cast()));
    ready?;
    // Windows mixes in floats; anything else is not worth the code.
    if bits != 32 || ch == 0 {
        return Err(E_NOTIMPL.into());
    }
    let q: IAudioCaptureClient = c.GetService()?;
    c.Start()?;
    let (mut all, mut loud, mut quiet) = (vec![0f32; 4096], -30f32, 0);
    while ON.load(Ordering::SeqCst) && quiet < 50 {
        std::thread::sleep(Duration::from_millis(62));
        let before = all.len();
        while q.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            q.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                all.resize(all.len() + n as usize, 0.);
            } else {
                let s = std::slice::from_raw_parts(p.cast::<f32>(), n as usize * ch);
                all.extend(s.chunks_exact(ch).map(|c| c.iter().sum::<f32>() / ch as f32));
            }
            q.ReleaseBuffer(n)?;
        }
        if all.len() == before {
            all.resize(before + (rate * 0.062) as usize, 0.);
        }
        all.drain(..all.len() - 4096);
        if all.iter().all(|s| s.abs() < 1e-5) {
            quiet += 1;
            if quiet > 1 {
                continue;
            }
        } else {
            quiet = 0;
        }
        post(hwnd, Msg::Bands(bands(&all, rate, &mut loud)));
    }
    c.Stop()
}

/// How strong each band is, 0 to 1, against the loudest of late.
pub fn bands(s: &[f32], rate: f32, loud: &mut f32) -> Bands {
    let mut v = [0f32; BANDS];
    let mut most = f32::MIN;
    for (i, v) in v.iter_mut().enumerate() {
        // 45 Hz to 13 kHz, each band a fifth wider than the one before.
        let hz = 45. * 289f32.powf(i as f32 / (BANDS - 1) as f32);
        let n = ((rate / (hz * 0.18)) as usize).clamp(128, s.len());
        let part = &s[s.len() - n..];
        // Goertzel: the strength of one pitch, without a whole transform.
        let k = 2. * (std::f32::consts::TAU * hz / rate).cos();
        let (mut a, mut b) = (0f32, 0f32);
        for (j, x) in part.iter().enumerate() {
            let soft = 0.5 - 0.5 * (std::f32::consts::TAU * j as f32 / n as f32).cos();
            (a, b) = (x * soft + k * a - b, a);
        }
        let size = (a * a + b * b - k * a * b).max(0.).sqrt() * 4. / n as f32;
        // Music gets weaker towards the top; ears do not hear it that way.
        *v = 20. * (size + 1e-6).log10() + 4. * (hz / 300.).log2();
        most = most.max(*v);
    }
    *loud = most.max(*loud - 0.15).max(-50.);
    v.map(|x| ((x - *loud + 34.) / 34.).clamp(0., 1.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tells_lows_mids_and_highs_apart() {
        for (hz, part) in [(80., 0), (900., 1), (7000., 2)] {
            let s: Vec<f32> = (0..4096).map(|i| 0.3 * (std::f32::consts::TAU * hz * i as f32 / 48_000.).sin()).collect();
            let v = bands(&s, 48_000., &mut -50.);
            let top = (0..BANDS).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
            assert_eq!(top / (BANDS / 3), part, "{hz} Hz: {v:?}");
            assert!(v[top] > 0.95);
        }
        assert_eq!(bands(&[0.; 4096], 48_000., &mut -50.), [0.; BANDS]);
    }
}
