//! Images and GIFs for the 240×135 screen.
//!
//! Upload blob (from the vendor's DeviceDriver.exe):
//!
//! ```text
//! [0]           frame count
//! [1..n]        delay of each frame in 2 ms units (1..255)
//! [256..]       frames as RGB565 little-endian, 240×135, rows top to bottom
//! 0xFF padding up to a multiple of 4096 bytes
//! ```

use crate::device::{LCD_HEIGHT, LCD_WIDTH};

mod encode;
mod history;
mod render;
mod source;

pub use encode::{encode_animation, page_count, preview_565, quantize, save_gif, to_rgb565};
pub use history::{Upload, history_entries, last_upload, save_history, send_animation};
pub use render::{
    CAPTION_FONT, Fit, Order, RenderOptions, SCROLL_DELAY, TEXT_POSITIONS, Tone,
    reminder_animation, render, render_at,
};
pub use source::{Source, frame_files};

/// A frame's delay when the picture gives none (a still picture), or says "as fast as you can".
pub const DEFAULT_DELAY: u32 = 100;
/// The shortest and the longest delay of a frame in ms: the blob holds 1..255 units of 2 ms.
pub const MIN_DELAY: u32 = 2;
pub const MAX_DELAY: u32 = 510;
/// About how long the keyboard takes for one 4 KiB page of an upload.
pub const SECONDS_PER_PAGE: f32 = 0.145;
/// The pictures a folder of frames may hold.
pub const IMAGE_EXTS: [&str; 7] = ["png", "jpg", "jpeg", "bmp", "gif", "webp", "apng"];
/// The screen's size as the image code counts.
const W: u32 = LCD_WIDTH as u32;
const H: u32 = LCD_HEIGHT as u32;
