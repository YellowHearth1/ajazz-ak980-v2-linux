//! What the screen receives: RGB565 frames in the upload blob, and GIF files for people.

use std::fs::File;
use std::path::Path;

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgb, RgbImage};

use crate::device::{LCD_HEADER, LCD_HEIGHT, LCD_MAX_FRAMES, LCD_PAGE, LCD_WIDTH};
use crate::error::{Error, Result};
use crate::tr;

use super::render::{RenderOptions, render};
use super::{H, W};

const BAYER4: [[f32; 4]; 4] =
    [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];

/// RGB565 values, rows top to bottom. Ordered (Bayer) dithering adds up to half a quantisation step:
/// 8 for red and blue, 4 for green.
pub fn quantize(img: &RgbImage, dither: bool) -> Vec<u16> {
    let mut out = Vec::with_capacity((img.width() * img.height()) as usize);
    for (x, y, p) in img.enumerate_pixels() {
        let t = if dither { BAYER4[(y % 4) as usize][(x % 4) as usize] / 16.0 - 0.5 } else { 0.0 };
        let ch =
            |v: u8, step: f32| -> u16 { ((v as f32 + t * step) + 0.5).clamp(0.0, 255.0) as u16 };
        let (r, g, b) = (ch(p[0], 8.0), ch(p[1], 4.0), ch(p[2], 8.0));
        out.push(((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3));
    }
    out
}

/// RGB565 little-endian, rows top to bottom.
pub fn to_rgb565(img: &RgbImage, dither: bool) -> Vec<u8> {
    quantize(img, dither).into_iter().flat_map(u16::to_le_bytes).collect()
}

/// What a frame looks like on the panel after the RGB565 conversion.
pub fn preview_565(img: &RgbImage, dither: bool) -> RgbImage {
    let v = quantize(img, dither);
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let c = v[(y * img.width() + x) as usize];
        let (r, g, b) = (((c >> 11) & 0x1F) as u8, ((c >> 5) & 0x3F) as u8, (c & 0x1F) as u8);
        Rgb([(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)])
    })
}

pub fn page_count(n_frames: usize) -> usize {
    let n = n_frames.min(LCD_MAX_FRAMES);
    (LCD_HEADER + n * LCD_WIDTH * LCD_HEIGHT * 2).div_ceil(LCD_PAGE)
}

pub fn encode_animation(
    frames: &[(RgbImage, u32)],
    dither: bool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<u8>> {
    if frames.is_empty() {
        return Err(Error::invalid(tr!("No frames to upload")));
    }
    let frames = &frames[..frames.len().min(LCD_MAX_FRAMES)];
    let frame_bytes = LCD_WIDTH * LCD_HEIGHT * 2;
    let pages = page_count(frames.len());
    let mut blob = vec![0xFFu8; pages * LCD_PAGE];
    blob[0] = frames.len() as u8;
    for (i, (_, delay)) in frames.iter().enumerate() {
        blob[1 + i] = (delay / 2).clamp(1, 255) as u8;
    }
    for (i, (img, _)) in frames.iter().enumerate() {
        let owned;
        let img = if img.dimensions() == (W, H) {
            img
        } else {
            let rgba = image::DynamicImage::ImageRgb8(img.clone()).to_rgba8();
            owned = render(&rgba, &RenderOptions::default());
            &owned
        };
        let start = LCD_HEADER + i * frame_bytes;
        blob[start..start + frame_bytes].copy_from_slice(&to_rgb565(img, dither));
        progress((i + 1) as f32 / frames.len() as f32);
    }
    Ok(blob)
}

/// Writes frames as an animated GIF.
pub fn save_gif(frames: &[(RgbImage, u32)], path: &Path) -> Result<()> {
    let file = File::create(path)?;
    let mut enc = GifEncoder::new_with_speed(file, 10);
    enc.set_repeat(Repeat::Infinite).map_err(|e| Error::invalid(e.to_string()))?;
    let gif_frames = frames.iter().map(|(img, d)| {
        let rgba = image::DynamicImage::ImageRgb8(img.clone()).to_rgba8();
        Frame::from_parts(rgba, 0, 0, Delay::from_numer_denom_ms(*d, 1))
    });
    enc.encode_frames(gif_frames).map_err(|e| Error::invalid(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_layout() {
        let red = RgbImage::from_pixel(W, H, Rgb([255, 0, 0]));
        let blob = encode_animation(&[(red.clone(), 100), (red, 40)], false, &mut |_| {}).unwrap();
        assert_eq!(blob.len() % 4096, 0);
        assert_eq!(&blob[..3], &[2, 50, 20]);
        assert_eq!(&blob[256..258], &0xF800u16.to_le_bytes());
        assert_eq!(page_count(2), blob.len() / 4096);
        assert_eq!(blob[blob.len() - 1], 0xFF, "padding");
    }

    #[test]
    fn preview_round_trip() {
        let img = RgbImage::from_pixel(W, H, Rgb([0, 255, 0]));
        assert_eq!(preview_565(&img, false).get_pixel(10, 10).0, [0, 255, 0]);
    }
}
