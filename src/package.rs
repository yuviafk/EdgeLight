//! Windows lets only installed packages read notifications. Edge light runs
//! without that too; this turns it into one when the person asks for it.
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Packaging::Appx::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{data_dir, log};

const NO_WINDOW: u32 = 0x0800_0000;

/// Whether this process runs as the installed package.
pub fn ours() -> bool {
    let mut n = 0;
    unsafe { GetCurrentPackageFullName(&mut n, None) == ERROR_INSUFFICIENT_BUFFER }
}

/// Started as a plain program although the package exists: starts that.
pub fn hand_over() -> bool {
    if ours() {
        return false;
    }
    let Ok(f) = std::fs::read_to_string(data_dir().join("package.txt")) else { return false };
    let (mut n, mut len) = (0, 0);
    let r = unsafe { GetPackagesByPackageFamily(&HSTRING::from(f.trim()), &mut n, None, &mut len, None) };
    if r != ERROR_INSUFFICIENT_BUFFER || n == 0 {
        return false;
    }
    log("starting the installed package");
    let p = HSTRING::from(format!("shell:AppsFolder\\{}!App", f.trim()));
    // Runs as it is, without notifications, if Windows refuses.
    unsafe { ShellExecuteW(None, w!("open"), &p, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) }.0 as usize > 32
}

fn dev_mode() -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock"), w!("AllowDevelopmentWithoutDevLicense"), RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, None, Some((&raw mut v).cast()), Some(&mut n))
    };
    r == ERROR_SUCCESS && v == 1
}

fn say(t: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(t), w!("Edge light"), MB_OK | MB_TOPMOST | MB_SETFOREGROUND) };
}

pub fn enable(hwnd: isize) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        turn_on(hwnd);
        BUSY.store(false, Ordering::SeqCst);
    });
}

fn turn_on(hwnd: isize) {
    if !dev_mode() {
        say("Windows lets only installed apps read notifications, and this early build is not signed. So Windows asks for Developer Mode.\n\nSettings opens now. If you are fine with it, turn on \"Developer Mode\" there. Edge light notices by itself.\n\nIt also lets other unsigned apps install, so turn it off if you stop using Edge light.");
        unsafe { ShellExecuteW(None, w!("open"), w!("ms-settings:developers"), None, None, SW_SHOWNORMAL) };
        let mut waited = 0;
        while !dev_mode() {
            std::thread::sleep(Duration::from_secs(1));
            waited += 1;
            if waited > 300 {
                return;
            }
        }
    }
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) else { return };
    let m = dir.join("AppxManifest.xml").to_string_lossy().replace('\'', "''");
    let s = format!("$ErrorActionPreference='Stop'; Add-AppxPackage -Register '{m}'; (Get-AppxPackage -Name EdgeLight).PackageFamilyName");
    let out = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &s]).creation_flags(NO_WINDOW).output();
    let (ok, text) = match &out {
        Ok(o) => (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
        Err(e) => (false, e.to_string()),
    };
    let fam = text.split_whitespace().rev().find(|l| l.starts_with("EdgeLight_") && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(String::from);
    let (true, Some(fam)) = (ok, fam) else {
        log(&format!("package: {text}"));
        say(&format!("Windows did not accept the package. The rest of Edge light keeps working.\n\n{}", text.chars().take(700).collect::<String>()));
        return;
    };
    let _ = std::fs::write(data_dir().join("package.txt"), &fam);
    // The package has its own Start menu entry.
    if let Ok(a) = std::env::var("APPDATA") {
        let _ = std::fs::remove_file(format!("{a}\\Microsoft\\Windows\\Start Menu\\Programs\\Edge light.lnk"));
    }
    let go = format!("Start-Sleep 2; Start-Process 'shell:AppsFolder\\{fam}!App'");
    let _ = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &go]).creation_flags(NO_WINDOW).spawn();
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}
