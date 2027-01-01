//! Files on the shelf: dropping them on the panel, taking them out again, and
//! the small pictures of them. Only where they are is kept, never a copy.
use std::path::{Path, PathBuf};

use windows::core::{implement, Ref, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

/// One thing on the shelf.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    /// None when it is not there any more.
    pub size: Option<u64>,
}
impl Item {
    pub fn new(path: PathBuf) -> Self {
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        Self { path, size }
    }
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or(self.path.as_os_str()).to_string_lossy().into_owned()
    }
    pub fn key(&self) -> String {
        format!("{FILE}{}", self.path.display())
    }
    /// "Image · 2.4 MB"
    pub fn about(&self) -> String {
        let Some(n) = self.size else { return "Not there any more".into() };
        if self.path.is_dir() {
            return "Folder".into();
        }
        format!("{} · {}", kind(&self.path), bytes(n))
    }
}
/// What the small pictures of files are kept under.
pub const FILE: &str = "file ";
pub fn kind(p: &Path) -> &'static str {
    match p.extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "svg" | "psd" | "ico" | "tif" | "tiff" | "avif" => "Image",
        "wav" | "mp3" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "aif" | "aiff" => "Audio",
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" => "Video",
        "zip" | "rar" | "7z" | "gz" | "tar" => "Archive",
        "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" => "Document",
        "xls" | "xlsx" | "csv" => "Sheet",
        "ppt" | "pptx" | "key" => "Slides",
        "exe" | "msi" | "lnk" | "bat" => "App",
        _ => "File",
    }
}
pub fn bytes(n: u64) -> String {
    let k = n as f64 / 1024.;
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{k:.0} KB"),
        1_048_576..=1_073_741_823 if k < 10_240. => format!("{:.1} MB", k / 1024.),
        1_048_576..=1_073_741_823 => format!("{:.0} MB", k / 1024.),
        _ => format!("{:.1} GB", k / 1_048_576.),
    }
}

/// What the window does with files over it.
pub enum Over {
    Came,
    Left,
    Dropped(Vec<PathBuf>),
}
#[implement(IDropTarget)]
pub struct Target(pub fn(Over));
fn paths(d: Ref<IDataObject>) -> Result<Vec<PathBuf>> {
    let want = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    unsafe {
        let mut m = d.ok()?.GetData(&want)?;
        let h = HDROP(m.u.hGlobal.0);
        let n = DragQueryFileW(h, u32::MAX, None);
        let v = (0..n.min(40)).map(|i| {
            let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
            let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
            PathBuf::from(String::from_utf16_lossy(&b[..n]))
        }).collect();
        ReleaseStgMedium(&mut m);
        Ok(v)
    }
}
#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let ok = paths(d).is_ok_and(|p| !p.is_empty());
        unsafe { *e = if ok { *e & DROPEFFECT_LINK } else { DROPEFFECT_NONE } };
        if ok {
            (self.0)(Over::Came);
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e &= DROPEFFECT_LINK };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        (self.0)(Over::Left);
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        // Only a link: the file itself is neither moved nor copied.
        unsafe { *e &= DROPEFFECT_LINK };
        (self.0)(Over::Dropped(paths(d)?));
        Ok(())
    }
}
/// Hands a file to whatever it is dropped on. Returns when that is done.
pub fn hand_out(hwnd: HWND, p: &Path) -> Result<()> {
    unsafe {
        let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p), None)?;
        let d: IDataObject = i.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(Some(hwnd), &d, None, DROPEFFECT_COPY | DROPEFFECT_LINK)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_told_in_plain_words() {
        assert_eq!((kind(Path::new("a/Lake.PNG")), kind(Path::new("x")), bytes(276_480).as_str()), ("Image", "File", "270 KB"));
        assert_eq!((bytes(2_516_582), bytes(37_748_736), bytes(9), bytes(3 << 30)), ("2.4 MB".into(), "36 MB".into(), "9 B".into(), "3.0 GB".into()));
        assert_eq!(Item::new("Z:\\no such thing.wav".into()).about(), "Not there any more");
    }
}
