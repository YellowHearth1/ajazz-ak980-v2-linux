//! The copies kept of every upload, and sending an animation to the screen.

use std::fs;
use std::path::{Path, PathBuf};

use image::RgbImage;

use crate::device::WiredKeyboard;
use crate::error::{Error, Result};
use crate::{paths, time::LocalTime, tr};

use super::encode::{encode_animation, save_gif};

/// Keeps a copy of an upload in a new folder of `history`: the keyboard cannot give an animation
/// back.
pub fn save_history(
    history: &Path,
    frames: &[(RgbImage, u32)],
    source: Option<&Path>,
) -> Result<PathBuf> {
    let base = source
        .and_then(|p| p.file_stem().or_else(|| p.file_name()))
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "animation".into());
    let folder = history.join(format!("{}_{base}", LocalTime::now().file_stamp()));
    fs::create_dir_all(&folder)?;
    save_gif(frames, &folder.join("screen.gif"))?;
    if let Some(src) = source.filter(|p| p.is_file()) {
        let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        fs::copy(src, folder.join(format!("original{ext}")))?;
    }
    Ok(folder)
}

/// What an upload to the screen needs besides its frames.
pub struct Upload<'a> {
    /// The file the frames came from, kept with the copy.
    pub source: Option<&'a Path>,
    /// Where copies are kept: `paths::history_dir()`.
    pub history: &'a Path,
    /// The screen page the vendor driver sends with an upload.
    pub slot: u8,
    pub dither: bool,
}

/// Sends `frames` to the screen of `kb`, keeping a copy first. Returns the copy's folder and
/// whether the upload ran to the end (`cancel` can stop it; the screen keeps what came so far).
///
/// The newest copy is what a reminder puts back on the screen afterwards, so none is kept for an
/// upload that cannot start: the keyboard comes already open, and its screen is checked first.
pub fn send_animation(
    kb: &mut WiredKeyboard,
    frames: &[(RgbImage, u32)],
    up: &Upload<'_>,
    progress: &mut dyn FnMut(f32),
    cancel: &dyn Fn() -> bool,
) -> Result<(PathBuf, bool)> {
    if kb.lcd_port().is_none() {
        return Err(Error::NotConnected(tr!("The screen interface (0xFF68) was not found")));
    }
    let blob = encode_animation(frames, up.dither, &mut |_| {})?;
    let kept = save_history(up.history, frames, up.source)?;
    let done = kb.upload_lcd(&blob, up.slot, progress, cancel)?;
    Ok((kept, done))
}

/// The animation sent last from this app, to put back after a reminder: the newest copy kept.
pub fn last_upload() -> Option<PathBuf> {
    history_entries().into_iter().next()
}

/// Saved uploads, newest first (paths to their screen.gif).
pub fn history_entries() -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = fs::read_dir(paths::history_dir())
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    names.sort();
    names.reverse();
    names.into_iter().map(|d| d.join("screen.gif")).filter(|g| g.is_file()).collect()
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::super::{H, W, page_count};
    use super::*;

    #[test]
    fn a_copy_is_kept_only_for_an_upload_that_can_start() {
        use crate::device::tests::FakeHid;
        let history = std::env::temp_dir().join(format!("ak980-history-{}", std::process::id()));
        let _ = fs::remove_dir_all(&history);
        let frames = vec![(RgbImage::from_pixel(W, H, Rgb([255, 0, 0])), 100)];
        let up = Upload { source: None, history: &history, slot: 1, dither: false };
        // The newest copy is what a reminder puts back on the screen, so an upload that cannot
        // start (no screen interface) must leave none
        let mut no_screen = WiredKeyboard::with_transport(Box::new(FakeHid::new(65)), None);
        no_screen.delay = std::time::Duration::ZERO;
        assert!(send_animation(&mut no_screen, &frames, &up, &mut |_| {}, &|| false).is_err());
        assert_eq!(fs::read_dir(&history).map_or(0, |d| d.count()), 0, "a copy was kept");
        let screen = FakeHid::new(4097);
        let mut kb = WiredKeyboard::with_transport(
            Box::new(FakeHid::new(65)),
            Some(Box::new(screen.clone())),
        );
        kb.delay = std::time::Duration::ZERO;
        let (kept, done) = send_animation(&mut kb, &frames, &up, &mut |_| {}, &|| false).unwrap();
        assert!(done && kept.join("screen.gif").is_file());
        assert_eq!(screen.writes.lock().unwrap().len(), page_count(1), "every page sent");
        let _ = fs::remove_dir_all(&history);
    }
}
