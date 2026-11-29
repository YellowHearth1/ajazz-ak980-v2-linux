//! The screen: uploading an animation or a picture, and its preview.

use std::io::Write;
use std::path::PathBuf;

use clap::ArgMatches;

use ak980_core::config::Config;
use ak980_core::device::{LCD_MAX_FRAMES, WiredKeyboard};
use ak980_core::i18n::tr;
use ak980_core::lcd::{self, Fit, Order, RenderOptions, Source, Tone};
use ak980_core::{Error, Result, paths, tr};

use crate::say;

fn render_options(m: &ArgMatches) -> RenderOptions {
    let num = |id: &str| m.get_one::<f32>(id).copied().unwrap_or(1.0);
    let count = |id: &str| m.get_one::<usize>(id).copied().unwrap_or(0);
    RenderOptions {
        fit: m.get_one::<String>("fit").and_then(|f| Fit::by_id(f)).unwrap_or_default(),
        background: m.get_one::<[u8; 3]>("background").copied().unwrap_or([0, 0, 0]),
        rotate: m
            .get_one::<String>("rotate")
            .and_then(|r| r.parse::<u16>().ok())
            .map_or(0, |d| (d / 90 % 4) as u8),
        zoom: m.get_one::<f32>("zoom").copied().unwrap_or(1.0).clamp(1.0, 8.0),
        pan: m.get_one::<(f32, f32)>("pan").copied().unwrap_or((0.0, 0.0)),
        sharp: m.get_flag("sharp"),
        flip_h: m.get_flag("flip-h"),
        flip_v: m.get_flag("flip-v"),
        tone: m.get_one::<String>("tone").and_then(|t| Tone::by_id(t)).unwrap_or_default(),
        hue: m.get_one::<i32>("hue").copied().unwrap_or(0),
        order: m.get_one::<String>("order").and_then(|o| Order::by_id(o)).unwrap_or_default(),
        brightness: num("brightness"),
        contrast: num("contrast"),
        saturation: num("saturation"),
        speed: num("speed"),
        fixed_delay: m.get_one::<u32>("delay").copied(),
        trim_start: count("trim-start"),
        trim_end: count("trim-end"),
        frame_step: count("step").max(1),
        text: m.get_one::<String>("text").cloned().unwrap_or_default(),
        text_color: m.get_one::<[u8; 3]>("text-color").copied().unwrap_or([255, 255, 255]),
        text_size: m.get_one::<u32>("text-size").copied().unwrap_or(18),
        text_pos: m.get_one::<String>("text-pos").cloned().unwrap_or_else(|| "bottom-right".into()),
        text_scroll: m.get_one::<u32>("scroll").copied(),
        text_outline: m.get_flag("outline"),
        dither: !m.get_flag("no-dither"),
        ..RenderOptions::default()
    }
}

pub(crate) fn cmd_lcd(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    if m.get_flag("history") {
        for path in lcd::history_entries() {
            say(path.display().to_string());
        }
        return Ok(());
    }
    let Some(file) = m.get_one::<PathBuf>("file") else {
        return Err(Error::invalid(tr("Give a GIF, an image or a folder of frames")));
    };
    let o = render_options(m);
    let src = Source::load(file, 1000)?;
    let frames = src.render(&o, LCD_MAX_FRAMES);
    let total = src.available(&o);
    if total > frames.len() {
        say(tr!(
            "Using {used} of {total} frames (the screen holds {max}).",
            used = frames.len(),
            total = total,
            max = LCD_MAX_FRAMES
        ));
    }
    if let Some(out) = m.get_one::<PathBuf>("preview") {
        let shown: Vec<_> =
            frames.iter().map(|(f, d)| (lcd::preview_565(f, o.dither), *d)).collect();
        lcd::save_gif(&shown, out)?;
        say(tr!("Preview saved: {path}", path = out.display()));
        return Ok(());
    }
    let pages = lcd::page_count(frames.len());
    say(tr!(
        "{frames} frames, {pages} pages of 4 KiB, about {seconds} s",
        frames = frames.len(),
        pages = pages,
        seconds = (pages as f32 * lcd::SECONDS_PER_PAGE).round()
    ));
    let mut kb = WiredKeyboard::open()?;
    let up = lcd::Upload {
        source: Some(file.as_path()),
        history: &paths::history_dir(),
        slot: m.get_one::<u8>("slot").copied().unwrap_or(cfg.settings.lcd_slot),
        dither: o.dither,
    };
    let mut progress = |p: f32| {
        let n = (p * 40.0) as usize;
        print!("\r[{}{}] {:3.0}%", "#".repeat(n), ".".repeat(40 - n), p * 100.0);
        let _ = std::io::stdout().flush();
    };
    let (kept, _) = lcd::send_animation(&mut kb, &frames, &up, &mut progress, &|| false)?;
    println!();
    say(tr!("Copy kept in {path}", path = kept.display()));
    say(tr("Uploaded to the keyboard."));
    cfg.settings.last_image =
        std::fs::canonicalize(file).unwrap_or_else(|_| file.clone()).display().to_string();
    cfg.save()
}
