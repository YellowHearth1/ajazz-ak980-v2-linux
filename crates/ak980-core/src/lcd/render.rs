//! Turning a picture into a frame of the screen: fit, turn, zoom, colour treatments and captions.

use std::collections::{BTreeMap, BTreeSet};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage, Rgba, RgbaImage};

use super::{H, W};

/// Ubuntu Bold, for captions (Ubuntu Font Licence, `data/fonts/UFL.txt`).
pub static CAPTION_FONT: &[u8] = include_bytes!("../../../../data/fonts/Ubuntu-B.ttf");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// The whole picture, with bars.
    #[default]
    Fit,
    /// The screen filled, the picture cropped.
    Fill,
    /// The picture stretched to the screen.
    Stretch,
}

impl Fit {
    pub const ALL: [Fit; 3] = [Fit::Fit, Fit::Fill, Fit::Stretch];

    pub fn id(self) -> &'static str {
        match self {
            Fit::Fit => "fit",
            Fit::Fill => "fill",
            Fit::Stretch => "stretch",
        }
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }
}

/// The order frames play in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Forward,
    Backward,
    /// Forward, then back again, without showing the turning frames twice.
    Bounce,
}

impl Order {
    pub const ALL: [Order; 3] = [Order::Forward, Order::Backward, Order::Bounce];

    pub fn id(self) -> &'static str {
        match self {
            Order::Forward => "forward",
            Order::Backward => "backward",
            Order::Bounce => "bounce",
        }
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.id() == id)
    }
}

/// A colour treatment of the whole picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Natural,
    Grey,
    Sepia,
    Negative,
}

impl Tone {
    pub const ALL: [Tone; 4] = [Tone::Natural, Tone::Grey, Tone::Sepia, Tone::Negative];

    pub fn id(self) -> &'static str {
        match self {
            Tone::Natural => "natural",
            Tone::Grey => "grey",
            Tone::Sepia => "sepia",
            Tone::Negative => "negative",
        }
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }
}

/// How long each frame of scrolling text over a still picture shows.
pub const SCROLL_DELAY: u32 = 50;

/// Where a caption goes.
pub const TEXT_POSITIONS: [&str; 7] =
    ["top-left", "top", "top-right", "center", "bottom-left", "bottom", "bottom-right"];

#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    pub fit: Fit,
    pub background: [u8; 3],
    /// Quarter turns clockwise, 0..=3.
    pub rotate: u8,
    /// 1 shows the whole picture; 2 its middle half, and so on.
    pub zoom: f32,
    /// Which part a zoomed picture shows: -1 the left or top edge, 1 the right or bottom edge.
    pub pan: (f32, f32),
    /// Scale without smoothing, for pixel art.
    pub sharp: bool,
    pub flip_h: bool,
    pub flip_v: bool,
    pub tone: Tone,
    /// Turns every colour's hue by this many degrees.
    pub hue: i32,
    pub order: Order,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub speed: f32,
    pub fixed_delay: Option<u32>,
    pub trim_start: usize,
    pub trim_end: usize,
    pub frame_step: usize,
    pub text: String,
    pub text_color: [u8; 3],
    pub text_size: u32,
    pub text_pos: String,
    /// The caption runs across the screen from right to left, this many pixels a frame.
    pub text_scroll: Option<u32>,
    /// A dark outline instead of a shadow, for text over busy pictures.
    pub text_outline: bool,
    pub dither: bool,
    /// Per-frame edits, keyed by the source frame index.
    pub deleted: BTreeSet<usize>,
    pub delays: BTreeMap<usize, u32>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            fit: Fit::Fit,
            background: [0, 0, 0],
            rotate: 0,
            zoom: 1.0,
            pan: (0.0, 0.0),
            sharp: false,
            flip_h: false,
            flip_v: false,
            tone: Tone::Natural,
            hue: 0,
            order: Order::Forward,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            speed: 1.0,
            fixed_delay: None,
            trim_start: 0,
            trim_end: 0,
            frame_step: 1,
            text: String::new(),
            text_color: [255, 255, 255],
            text_size: 18,
            text_pos: "bottom-right".into(),
            text_scroll: None,
            text_outline: false,
            dither: true,
            deleted: BTreeSet::new(),
            delays: BTreeMap::new(),
        }
    }
}

/// Grey value as Pillow computes it (ITU-R 601-2 luma).
fn luma(p: [u8; 3]) -> u32 {
    (p[0] as u32 * 19595 + p[1] as u32 * 38470 + p[2] as u32 * 7471 + 0x8000) >> 16
}

fn blend(a: f32, b: f32, f: f32) -> u8 {
    (a + (b - a) * f).round().clamp(0.0, 255.0) as u8
}

/// Scales a frame to 240×135 and applies the adjustments.
pub fn render(img: &RgbaImage, o: &RenderOptions) -> RgbImage {
    render_at(img, o, None)
}

/// The part of `img` a zoom shows: `1 / zoom` of each side, moved by `pan` within what is left over.
fn zoomed(img: &RgbaImage, zoom: f32, pan: (f32, f32)) -> RgbaImage {
    let (iw, ih) = img.dimensions();
    let zoom = zoom.clamp(1.0, 8.0);
    let (cw, ch) =
        (((iw as f32 / zoom).round() as u32).max(1), ((ih as f32 / zoom).round() as u32).max(1));
    let x = ((iw - cw) as f32 * (pan.0.clamp(-1.0, 1.0) + 1.0) / 2.0).round() as u32;
    let y = ((ih - ch) as f32 * (pan.1.clamp(-1.0, 1.0) + 1.0) / 2.0).round() as u32;
    imageops::crop_imm(img, x, y, cw, ch).to_image()
}

/// Turns the hue of `p` by `degrees`, keeping its brightness (a rotation about the grey axis).
fn turn_hue(p: [u8; 3], degrees: f32) -> [u8; 3] {
    let (c, s) = (degrees.to_radians().cos(), degrees.to_radians().sin());
    let k = (1.0 - c) / 3.0;
    let r3 = (1.0f32 / 3.0).sqrt() * s;
    let m = [[c + k, k - r3, k + r3], [k + r3, c + k, k - r3], [k - r3, k + r3, c + k]];
    let v = p.map(|x| x as f32);
    let ch = |row: [f32; 3]| {
        (row[0] * v[0] + row[1] * v[1] + row[2] * v[2]).round().clamp(0.0, 255.0) as u8
    };
    [ch(m[0]), ch(m[1]), ch(m[2])]
}

/// Like `render`; `scroll` (0..1) is how far a scrolling caption has gone across.
pub fn render_at(img: &RgbaImage, o: &RenderOptions, scroll: Option<f32>) -> RgbImage {
    let turned;
    let img = match o.rotate % 4 {
        1 => {
            turned = imageops::rotate90(img);
            &turned
        }
        2 => {
            turned = imageops::rotate180(img);
            &turned
        }
        3 => {
            turned = imageops::rotate270(img);
            &turned
        }
        _ => img,
    };
    let cropped;
    let img = if o.zoom > 1.0 {
        cropped = zoomed(img, o.zoom, o.pan);
        &cropped
    } else {
        img
    };
    let filter = if o.sharp { FilterType::Nearest } else { FilterType::Lanczos3 };
    let (iw, ih) = img.dimensions();
    let scaled = match o.fit {
        Fit::Stretch => imageops::resize(img, W, H, filter),
        fit => {
            let (sx, sy) = (W as f32 / iw as f32, H as f32 / ih as f32);
            let s = if fit == Fit::Fit { sx.min(sy) } else { sx.max(sy) };
            let nw = ((iw as f32 * s).round() as u32).max(1);
            let nh = ((ih as f32 * s).round() as u32).max(1);
            imageops::resize(img, nw, nh, filter)
        }
    };
    let [br, bg, bb] = o.background;
    let mut canvas = RgbaImage::from_pixel(W, H, Rgba([br, bg, bb, 255]));
    let ox = (W as i64 - scaled.width() as i64).div_euclid(2);
    let oy = (H as i64 - scaled.height() as i64).div_euclid(2);
    imageops::overlay(&mut canvas, &scaled, ox, oy);
    let mut out = RgbImage::from_fn(W, H, |x, y| {
        let p = canvas.get_pixel(x, y).0;
        Rgb([p[0], p[1], p[2]])
    });
    if o.flip_h {
        imageops::flip_horizontal_in_place(&mut out);
    }
    if o.flip_v {
        imageops::flip_vertical_in_place(&mut out);
    }
    if o.brightness != 1.0 {
        for p in out.pixels_mut() {
            for c in &mut p.0 {
                *c = blend(0.0, *c as f32, o.brightness);
            }
        }
    }
    if o.contrast != 1.0 {
        let mean = (out.pixels().map(|p| luma(p.0) as f64).sum::<f64>() / (W * H) as f64 + 0.5)
            .floor() as f32;
        for p in out.pixels_mut() {
            for c in &mut p.0 {
                *c = blend(mean, *c as f32, o.contrast);
            }
        }
    }
    if o.saturation != 1.0 {
        for p in out.pixels_mut() {
            let grey = luma(p.0) as f32;
            for c in &mut p.0 {
                *c = blend(grey, *c as f32, o.saturation);
            }
        }
    }
    match o.tone {
        Tone::Natural => {}
        Tone::Grey => {
            for p in out.pixels_mut() {
                let g = luma(p.0) as u8;
                p.0 = [g, g, g];
            }
        }
        Tone::Sepia => {
            for p in out.pixels_mut() {
                let [r, g, b] = p.0.map(|c| c as f32);
                let ch = |a: f32, bb: f32, c: f32| {
                    (r * a + g * bb + b * c).round().clamp(0.0, 255.0) as u8
                };
                p.0 = [ch(0.393, 0.769, 0.189), ch(0.349, 0.686, 0.168), ch(0.272, 0.534, 0.131)];
            }
        }
        Tone::Negative => {
            for p in out.pixels_mut() {
                p.0 = p.0.map(|c| 255 - c);
            }
        }
    }
    if o.hue % 360 != 0 {
        for p in out.pixels_mut() {
            p.0 = turn_hue(p.0, o.hue as f32);
        }
    }
    if !o.text.is_empty() {
        draw_caption(&mut out, o, scroll);
    }
    out
}

/// How wide the caption is, in pixels.
pub(super) fn caption_width(o: &RenderOptions) -> f32 {
    let Ok(font) = FontRef::try_from_slice(CAPTION_FONT) else { return 0.0 };
    let (_, [left, _, right, _]) = layout_text(&font, &o.text, o.text_size.max(6) as f32);
    right - left
}

/// Laid-out glyphs of `text` and their ink box (min x, min y, max x, max y) at the origin.
fn layout_text(font: &FontRef<'_>, text: &str, size: f32) -> (Vec<ab_glyph::Glyph>, [f32; 4]) {
    let px = size * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0);
    let scaled = font.as_scaled(PxScale::from(px));
    let mut glyphs = Vec::new();
    let mut caret = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            caret += scaled.kern(p, id);
        }
        glyphs.push(id.with_scale_and_position(px, point(caret, scaled.ascent())));
        caret += scaled.h_advance(id);
        prev = Some(id);
    }
    let mut bbox = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for g in &glyphs {
        if let Some(o) = font.outline_glyph(g.clone()) {
            let b = o.px_bounds();
            bbox = [
                bbox[0].min(b.min.x),
                bbox[1].min(b.min.y),
                bbox[2].max(b.max.x),
                bbox[3].max(b.max.y),
            ];
        }
    }
    if bbox[0] > bbox[2] {
        bbox = [0.0; 4];
    }
    (glyphs, bbox)
}

fn draw_glyphs(
    img: &mut RgbImage,
    font: &FontRef<'_>,
    glyphs: &[ab_glyph::Glyph],
    dx: f32,
    dy: f32,
    color: [u8; 3],
) {
    for g in glyphs {
        let mut g = g.clone();
        g.position = point(g.position.x + dx, g.position.y + dy);
        let Some(o) = font.outline_glyph(g) else { continue };
        let b = o.px_bounds();
        o.draw(|x, y, cov| {
            let (px, py) = (b.min.x as i32 + x as i32, b.min.y as i32 + y as i32);
            if px < 0 || py < 0 || px >= W as i32 || py >= H as i32 {
                return;
            }
            let p = img.get_pixel_mut(px as u32, py as u32);
            let a = cov.clamp(0.0, 1.0);
            for (c, t) in p.0.iter_mut().zip(color) {
                *c = (*c as f32 * (1.0 - a) + t as f32 * a).round() as u8;
            }
        });
    }
}

fn draw_caption(img: &mut RgbImage, o: &RenderOptions, scroll: Option<f32>) {
    let Ok(font) = FontRef::try_from_slice(CAPTION_FONT) else { return };
    let (glyphs, [left, top, right, bottom]) =
        layout_text(&font, &o.text, o.text_size.max(6) as f32);
    let (tw, th) = (right - left, bottom - top);
    let m = 6.0;
    let pos = o.text_pos.as_str();
    let vert = if pos.starts_with("top") {
        0
    } else if pos.starts_with("bottom") {
        2
    } else {
        1
    };
    let horz = if pos.ends_with("left") {
        0
    } else if pos.ends_with("right") {
        2
    } else {
        1
    };
    let x = match scroll {
        // From just off the right edge to just off the left one
        Some(t) => (W as f32 - t * (W as f32 + tw)).round(),
        None => [m, ((W as f32 - tw) / 2.0).floor(), W as f32 - tw - m][horz],
    } - left;
    let y = [m, ((H as f32 - th) / 2.0).floor(), H as f32 - th - m][vert] - top;
    if o.text_outline {
        for (dx, dy) in [
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (-1.0, 0.0),
            (1.0, 0.0),
            (-1.0, 1.0),
            (0.0, 1.0),
            (1.0, 1.0),
        ] {
            draw_glyphs(img, &font, &glyphs, x + dx, y + dy, [0, 0, 0]);
        }
    } else {
        draw_glyphs(img, &font, &glyphs, x + 1.0, y + 1.0, [0, 0, 0]);
    }
    draw_glyphs(img, &font, &glyphs, x, y, o.text_color);
}

/// A short animation that calls for attention: `text` as large as it fits, blinking (on for half a
/// second, off for a quarter). Two frames are 32 pages of the screen's memory, about 5 s to send.
pub fn reminder_animation(text: &str, color: [u8; 3]) -> Vec<(RgbImage, u32)> {
    let mut o = RenderOptions {
        text: text.trim().to_string(),
        text_color: color,
        text_pos: "center".into(),
        text_outline: false,
        dither: false,
        ..RenderOptions::default()
    };
    let room = W as f32 - 12.0;
    o.text_size = 44;
    while o.text_size > 12 && caption_width(&o) > room {
        o.text_size -= 2;
    }
    // Still too long at the smallest size: cut it, the notification carries the whole text
    while caption_width(&o) > room && o.text.chars().count() > 1 {
        let keep = o.text.chars().count() - 2;
        o.text = o.text.chars().take(keep).collect::<String>() + "…";
    }
    let dark = RgbaImage::from_pixel(W, H, image::Rgba([0, 0, 0, 255]));
    vec![(render(&dark, &o), 500), (RgbImage::new(W, H), 250)]
}

#[cfg(test)]
mod tests {
    use super::super::page_count;
    use super::*;

    #[test]
    fn a_reminder_blinks_its_text_as_large_as_it_fits() {
        let short = reminder_animation("Tea", [255, 255, 255]);
        assert_eq!(short.len(), 2, "on and off");
        assert!(short[0].0.pixels().any(|p| p.0 != [0, 0, 0]), "the text is drawn");
        assert!(short[1].0.pixels().all(|p| p.0 == [0, 0, 0]), "then darkness");
        assert!(page_count(2) <= 32);
        let long = reminder_animation(&"a very long reminder ".repeat(10), [255, 0, 0]);
        let lit_columns = |img: &RgbImage| {
            (0..W).filter(|x| (0..H).any(|y| img.get_pixel(*x, y).0 != [0, 0, 0])).count()
        };
        assert!(lit_columns(&long[0].0) < W as usize, "cut to fit the screen");
    }

    #[test]
    fn render_fits_and_captions() {
        let tall = RgbaImage::from_pixel(10, 100, Rgba([255, 255, 255, 255]));
        let out = render(&tall, &RenderOptions::default());
        assert_eq!(out.dimensions(), (W, H));
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0], "bars at the sides");
        assert_eq!(out.get_pixel(120, 67).0, [255, 255, 255]);
        let mut o = RenderOptions {
            text: "12:34".into(),
            text_pos: "top-left".into(),
            ..Default::default()
        };
        o.background = [0, 0, 255];
        let black = RgbaImage::from_pixel(1, 1, Rgba([0, 0, 255, 0]));
        let cap = render(&black, &o);
        let white = cap.pixels().filter(|p| p.0 == [255, 255, 255]).count();
        assert!(white > 30, "the caption is drawn ({white} px)");
        assert!(cap.get_pixel(200, 120).0 == [0, 0, 255], "only in its corner");
    }

    #[test]
    fn turning_zooming_and_tones() {
        // A picture wider than tall, red on the left half and blue on the right
        let img = RgbaImage::from_fn(200, 100, |x, _| {
            if x < 100 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
        });
        let stretch =
            RenderOptions { fit: Fit::Stretch, dither: false, ..RenderOptions::default() };
        let turned = render(&img, &RenderOptions { rotate: 1, ..stretch.clone() });
        assert_eq!(
            turned.get_pixel(120, 5).0,
            [255, 0, 0],
            "a quarter turn clockwise: the left half goes to the top"
        );
        assert_eq!(turned.get_pixel(120, 130).0, [0, 0, 255]);
        let right = render(&img, &RenderOptions { zoom: 2.0, pan: (1.0, 0.0), ..stretch.clone() });
        assert!(
            right.pixels().all(|p| p.0 == [0, 0, 255]),
            "zoomed into the right edge: only blue"
        );
        let left = render(&img, &RenderOptions { zoom: 2.0, pan: (-1.0, 0.0), ..stretch.clone() });
        assert!(left.pixels().all(|p| p.0 == [255, 0, 0]));
        assert_eq!(
            render(&img, &RenderOptions { tone: Tone::Negative, ..stretch.clone() })
                .get_pixel(5, 5)
                .0,
            [0, 255, 255]
        );
        let grey =
            render(&img, &RenderOptions { tone: Tone::Grey, ..stretch.clone() }).get_pixel(5, 5).0;
        assert!(grey[0] == grey[1] && grey[1] == grey[2]);
        let turned_hue =
            render(&img, &RenderOptions { hue: 120, ..stretch.clone() }).get_pixel(5, 5).0;
        assert!(
            turned_hue[1] > 200 && turned_hue[0] < 60,
            "red turned by 120° is green: {turned_hue:?}"
        );
        let tiny = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 { Rgba([0, 0, 0, 255]) } else { Rgba([255, 255, 255, 255]) }
        });
        let sharp = render(&tiny, &RenderOptions { sharp: true, ..stretch.clone() });
        assert!(
            sharp.pixels().all(|p| p.0 == [0, 0, 0] || p.0 == [255, 255, 255]),
            "no smoothing between pixels"
        );
    }
}
