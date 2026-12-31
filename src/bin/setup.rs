//! One file that puts Edge light in place for this user and starts it.
#![windows_subsystem = "windows"]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::core::{w, Interface, HSTRING};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const FILES: [(&str, &[u8]); 8] = [
    ("edgelight.exe", include_bytes!("../../pkg/edgelight.exe")),
    ("AppxManifest.xml", include_bytes!("../../pkg/AppxManifest.xml")),
    ("LICENSES.txt", include_bytes!("../../pkg/LICENSES.txt")),
    ("Uninstall.cmd", include_bytes!("../../pkg/Uninstall.cmd")),
    ("uninstall.ps1", include_bytes!("../../pkg/uninstall.ps1")),
    ("assets\\logo44.png", include_bytes!("../../pkg/assets/logo44.png")),
    ("assets\\logo50.png", include_bytes!("../../pkg/assets/logo50.png")),
    ("assets\\logo150.png", include_bytes!("../../pkg/assets/logo150.png")),
];

fn main() {
    match install() {
        Ok(()) => {}
        Err(e) => {
            let t = HSTRING::from(format!("Edge light could not be installed.\n\n{e}\n\nPlease send a picture of this message."));
            unsafe { MessageBoxW(None, &t, w!("Edge light"), MB_ICONERROR) };
        }
    }
}

fn install() -> Result<(), String> {
    let base = std::env::var("LOCALAPPDATA").map_err(|e| e.to_string())?;
    let to = PathBuf::from(base).join("Programs").join("EdgeLight");
    let _ = Command::new("taskkill.exe").args(["/f", "/im", "edgelight.exe"]).creation_flags(0x0800_0000).output();
    std::thread::sleep(std::time::Duration::from_millis(700));
    // Version 0.1 kept a whole browser profile here.
    for _ in 0..6 {
        if !to.join("data").join("webview").exists() || std::fs::remove_dir_all(to.join("data").join("webview")).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    for f in ["WebView2Loader.dll", "data\\index.html"] {
        let _ = std::fs::remove_file(to.join(f));
    }
    std::fs::create_dir_all(to.join("assets")).map_err(|e| format!("{}: {e}", to.display()))?;
    for (n, b) in FILES {
        std::fs::write(to.join(n), b).map_err(|e| format!("{n}: {e}"))?;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    // Once Windows knows it as a package, it has its own Start menu entry.
    if !to.join("data").join("package.txt").exists() {
        let _ = shortcut(&to);
    }
    let _ = listed(&to);
    Command::new(to.join("edgelight.exe")).current_dir(&to).spawn().map_err(|e| format!("Windows would not start it: {e}"))?;
    Ok(())
}

fn shortcut(to: &Path) -> windows::core::Result<()> {
    let dir = std::env::var("APPDATA").unwrap_or_default();
    let at = HSTRING::from(format!("{dir}\\Microsoft\\Windows\\Start Menu\\Programs\\Edge light.lnk"));
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(to.join("edgelight.exe").as_os_str()))?;
        l.SetWorkingDirectory(&HSTRING::from(to.as_os_str()))?;
        l.cast::<IPersistFile>()?.Save(&at, true)
    }
}

/// The entry under Installed apps, to remove it again.
fn listed(to: &Path) -> windows::core::Result<()> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\EdgeLight");
    let cmd = format!("\"{}\"", to.join("Uninstall.cmd").display());
    let icon = to.join("edgelight.exe").display().to_string();
    for (n, v) in [(w!("DisplayName"), "Edge light".to_string()), (w!("DisplayVersion"), "0.10.0".into()), (w!("UninstallString"), cmd), (w!("DisplayIcon"), icon)] {
        let v: Vec<u16> = v.encode_utf16().chain([0]).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, n, REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32).ok()? };
    }
    Ok(())
}
