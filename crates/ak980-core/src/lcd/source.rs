//! Where frames come from: a GIF, an animated PNG or WebP, a still picture or a folder of frames,
//! and which of them an upload takes.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, Delay, Frame, ImageReader, RgbImage, RgbaImage};

use crate::error::{Error, Result};
use crate::tr;

use super::render::{Order, RenderOptions, SCROLL_DELAY, caption_width, render_at};
use super::{DEFAULT_DELAY, IMAGE_EXTS, MAX_DELAY, MIN_DELAY, W};

/// Original frames with their durations in ms.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub frames: Vec<(RgbaImage, u32)>,
}

fn frame_delay(d: Delay) -> u32 {
    let (num, den) = d.numer_denom_ms();
    let ms = num.checked_div(den).unwrap_or(0);
    // Browsers treat 0-10 ms as "as fast as sensible"; do the same
    if ms <= 10 { DEFAULT_DELAY } else { ms }
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_lowercase().as_str()))
}

/// Images in a folder: numbered files in number order, then the rest by name.
pub fn frame_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| is_image(p)).collect())
        .unwrap_or_default();
    files.sort_by_key(|p| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        match stem.parse::<u64>() {
            Ok(n) => (0, n, String::new()),
            Err(_) => (1, 0, stem.to_lowercase()),
        }
    });
    files
}

fn decode_error(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::invalid(format!("{}: {e}", path.display()))
}

fn push_frames(out: &mut Vec<(RgbaImage, u32)>, frames: Vec<Frame>, limit: usize) {
    for f in frames {
        if out.len() >= limit {
            break;
        }
        let delay = frame_delay(f.delay());
        out.push((f.into_buffer(), delay));
    }
}

impl Source {
    /// A GIF, an animated PNG or WebP, a still picture or a folder of frames.
    pub fn load(path: &Path, limit: usize) -> Result<Self> {
        let mut src = Source::default();
        let files = if path.is_dir() { frame_files(path) } else { vec![path.to_path_buf()] };
        for f in files {
            if src.frames.len() >= limit {
                break;
            }
            let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let reader = || File::open(&f).map(BufReader::new).map_err(|e| decode_error(&f, e));
            let left = limit - src.frames.len();
            match ext.as_str() {
                "gif" => {
                    let d = GifDecoder::new(reader()?).map_err(|e| decode_error(&f, e))?;
                    let frames = d
                        .into_frames()
                        .take(left)
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| decode_error(&f, e))?;
                    push_frames(&mut src.frames, frames, limit);
                    continue;
                }
                "png" | "apng" => {
                    let d = PngDecoder::new(reader()?).map_err(|e| decode_error(&f, e))?;
                    if d.is_apng().unwrap_or(false) {
                        let frames = d
                            .apng()
                            .map_err(|e| decode_error(&f, e))?
                            .into_frames()
                            .take(left)
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| decode_error(&f, e))?;
                        push_frames(&mut src.frames, frames, limit);
                        continue;
                    }
                }
                "webp" => {
                    let d = WebPDecoder::new(reader()?).map_err(|e| decode_error(&f, e))?;
                    if d.has_animation() {
                        let frames = d
                            .into_frames()
                            .take(left)
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| decode_error(&f, e))?;
                        push_frames(&mut src.frames, frames, limit);
                        continue;
                    }
                }
                _ => {}
            }
            let img = ImageReader::open(&f)
                .map_err(|e| decode_error(&f, e))?
                .with_guessed_format()
                .map_err(|e| decode_error(&f, e))?
                .decode()
                .map_err(|e| decode_error(&f, e))?;
            src.frames.push((img.to_rgba8(), DEFAULT_DELAY));
        }
        if src.frames.is_empty() {
            return Err(Error::invalid(tr!("No images in {path}", path = path.display())));
        }
        Ok(src)
    }

    /// Source indices that survive trimming, stepping and deletion, with their delays.
    pub fn select(&self, o: &RenderOptions, max_frames: usize) -> Vec<(usize, u32)> {
        let n = self.frames.len();
        if n == 0 {
            return Vec::new();
        }
        let start = o.trim_start.min(n - 1);
        let end = n.saturating_sub(o.trim_end).min(n).max(start + 1);
        let step = o.frame_step.max(1);
        let mut picked = Vec::new();
        for i in (start..end).step_by(step) {
            if o.deleted.contains(&i) {
                continue;
            }
            if picked.len() >= max_frames {
                break;
            }
            let mut delay: f32 = (i..(i + step).min(end)).map(|j| self.frames[j].1 as f32).sum();
            if let Some(fixed) = o.fixed_delay.filter(|d| *d > 0) {
                delay = fixed as f32;
            }
            let mut delay = (delay / o.speed.max(0.05)).round() as u32;
            if let Some(d) = o.delays.get(&i) {
                delay = *d;
            }
            picked.push((i, delay.clamp(MIN_DELAY, MAX_DELAY)));
        }
        match o.order {
            Order::Forward => {}
            Order::Backward => picked.reverse(),
            Order::Bounce => {
                let back: Vec<(usize, u32)> = picked
                    .iter()
                    .rev()
                    .skip(1)
                    .take(picked.len().saturating_sub(2))
                    .copied()
                    .collect();
                picked.extend(back);
                picked.truncate(max_frames);
            }
        }
        if let Some(px) = o.text_scroll.filter(|_| !o.text.trim().is_empty() && !picked.is_empty())
        {
            // Enough frames for the text to cross the whole screen once; a still picture repeats
            let needed = (W as f32 + caption_width(o)) / px.max(1) as f32;
            let total = (needed.ceil() as usize).max(picked.len()).min(max_frames);
            let still = n == 1;
            picked = (0..total)
                .map(|k| {
                    let (i, d) = picked[k % picked.len()];
                    (
                        i,
                        if still {
                            o.fixed_delay.filter(|d| *d > 0).unwrap_or(SCROLL_DELAY)
                        } else {
                            d
                        },
                    )
                })
                .collect();
        }
        picked
    }

    /// How many frames the options select before the screen's frame limit is applied.
    pub fn available(&self, o: &RenderOptions) -> usize {
        self.select(o, usize::MAX).len()
    }

    /// Frame `k` of `picked` (what `select` gave): its source frame, with a scrolling caption where
    /// it is at that moment.
    pub fn render_frame(&self, picked: &[(usize, u32)], k: usize, o: &RenderOptions) -> RgbImage {
        let progress =
            (o.text_scroll.is_some() && picked.len() > 1).then_some(k as f32 / picked.len() as f32);
        render_at(&self.frames[picked[k].0].0, o, progress)
    }

    pub fn render(&self, o: &RenderOptions, max_frames: usize) -> Vec<(RgbImage, u32)> {
        let picked = self.select(o, max_frames);
        (0..picked.len()).map(|k| (self.render_frame(&picked, k, o), picked[k].1)).collect()
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, Rgba};

    use super::super::{H, save_gif};
    use super::*;
    use crate::device::LCD_MAX_FRAMES;

    #[test]
    fn frame_selection() {
        let src = Source {
            frames: (0..10)
                .map(|i| (RgbaImage::from_pixel(10, 10, Rgba([i * 20, 0, 0, 255])), 50))
                .collect(),
        };
        let mut o = RenderOptions { frame_step: 2, trim_start: 1, ..Default::default() };
        let picked = src.select(&o, LCD_MAX_FRAMES);
        assert_eq!(picked.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 3, 5, 7, 9]);
        assert_eq!(picked[0].1, 100, "two 50 ms frames merged");
        o.deleted.insert(3);
        o.delays.insert(5, 300);
        assert_eq!(&src.select(&o, LCD_MAX_FRAMES)[1..3], &[(5, 300), (7, 100)]);
    }

    #[test]
    fn play_order_and_scrolling_text() {
        let frames =
            (0..5).map(|i| (RgbaImage::from_pixel(4, 4, Rgba([i * 40, 0, 0, 255])), 100)).collect();
        let src = Source { frames };
        let order = |o: Order| {
            src.select(&RenderOptions { order: o, ..RenderOptions::default() }, 140)
                .iter()
                .map(|(i, _)| *i)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(Order::Backward), vec![4, 3, 2, 1, 0]);
        assert_eq!(order(Order::Bounce), vec![0, 1, 2, 3, 4, 3, 2, 1], "the turning frames once");

        let still =
            Source { frames: vec![(RgbaImage::from_pixel(240, 135, Rgba([0, 0, 0, 255])), 100)] };
        let o = RenderOptions {
            text: "Hello".into(),
            text_scroll: Some(6),
            text_size: 24,
            dither: false,
            ..RenderOptions::default()
        };
        let picked = still.select(&o, 140);
        let expected = ((240.0 + caption_width(&o)) / 6.0).ceil() as usize;
        assert_eq!(picked.len(), expected, "enough frames to cross the screen");
        assert!(picked.iter().all(|(i, d)| *i == 0 && *d == SCROLL_DELAY));
        // The text moves to the left from frame to frame
        let lit = |k: usize| {
            let img = still.render_frame(&picked, k, &o);
            (0..240).find(|&x| (0..135).any(|y| img.get_pixel(x, y).0[0] > 128))
        };
        let (a, b) = (lit(expected / 3), lit(expected / 2));
        assert!(a.is_some() && b.is_some() && b < a, "{a:?} {b:?}");
        assert_eq!(
            still
                .select(&RenderOptions { text_scroll: Some(6), ..RenderOptions::default() }, 140)
                .len(),
            1,
            "no text, nothing to scroll"
        );
    }

    #[test]
    fn gif_round_trip() {
        let dir = std::env::temp_dir().join(format!("ak980-lcd-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.gif");
        let frames: Vec<(RgbImage, u32)> =
            (0..3).map(|i| (RgbImage::from_pixel(W, H, Rgb([i * 80, 0, 0])), 120)).collect();
        save_gif(&frames, &path).unwrap();
        let src = Source::load(&path, 1000).unwrap();
        assert_eq!(src.frames.len(), 3);
        assert_eq!(src.frames[0].1, 120);
        let _ = fs::remove_dir_all(&dir);
    }
}
