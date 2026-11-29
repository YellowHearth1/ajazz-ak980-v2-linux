//! A reminder's text on the keyboard's screen, and the animation put back afterwards.

use std::fs;
use std::sync::atomic::Ordering;
use std::time::Duration;

use log::{info, warn};

use crate::Result;
use crate::config::Reminder;
use crate::device::{LCD_MAX_FRAMES, WiredKeyboard};
use crate::lcd::{self, RenderOptions, Source};
use crate::paths;

use super::{STOP, wait};

// ------------------------------------------------------------ reminders

/// How late a reminder still comes when the agent missed its minute (the computer slept, say).
pub(super) const REMINDER_GRACE_MINUTES: u16 = 15;

/// Which reminder this is, for bringing it once a day.
pub(super) fn reminder_key(r: &Reminder) -> String {
    format!("{}|{}", r.time, r.text)
}

/// Held while the agent sends a reminder's text or the animation back, so that two of them never
/// write the screen at once.
static SCREEN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// While a reminder's text is on the screen: the animation to put back afterwards. A file, so that
/// an agent stopped in between puts it back when it starts again.
pub(super) fn screen_marker() -> std::path::PathBuf {
    paths::state_dir().join("screen-reminder")
}

/// Sends frames to the screen. The keyboard keeps one animation, so this replaces it.
fn upload_frames(frames: &[(image::RgbImage, u32)], slot: u8) -> Result<()> {
    let blob = lcd::encode_animation(frames, false, &mut |_| {})?;
    WiredKeyboard::open()?.upload_lcd(&blob, slot, &mut |_| {}, &|| false)?;
    Ok(())
}

/// Puts the animation named in the marker back on the screen, if a reminder's text is still there.
pub(super) fn restore_screen(slot: u8) {
    let _screen = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    // Gone if another restore has put the animation back meanwhile
    let Ok(path) = fs::read_to_string(screen_marker()) else { return };
    let path = std::path::PathBuf::from(path.trim());
    let o = RenderOptions { dither: false, ..RenderOptions::default() };
    match Source::load(&path, LCD_MAX_FRAMES)
        .and_then(|src| upload_frames(&src.render(&o, LCD_MAX_FRAMES), slot))
    {
        Ok(()) => {
            let _ = fs::remove_file(screen_marker());
            info!("the animation is back on the screen ({})", path.display());
        }
        Err(e) => warn!("cannot put the animation back on the screen yet: {e}"),
    }
}

/// Shows a reminder's text on the screen for `minutes`, then the last animation again. On a thread
/// of its own: the text takes seconds to send, the animation about a minute.
pub(super) fn screen_reminder(text: String, color: [u8; 3], minutes: u32, slot: u8) {
    let run = move || {
        let Some(back) = lcd::last_upload() else {
            warn!(
                "no animation sent from this app to put back, so the reminder's text stays off the screen"
            );
            return;
        };
        {
            let _screen = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = upload_frames(&lcd::reminder_animation(&text, color), slot) {
                warn!("cannot show the reminder on the screen: {e}");
                return;
            }
            let marker = screen_marker();
            let _ = marker.parent().map(fs::create_dir_all);
            let _ = fs::write(&marker, back.to_string_lossy().as_bytes());
        }
        wait(&STOP, Duration::from_secs(60 * u64::from(minutes.max(1))));
        if !STOP.load(Ordering::SeqCst) {
            restore_screen(slot);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("ak980-reminder".into()).spawn(run) {
        warn!("cannot start the screen reminder: {e}");
    }
}
