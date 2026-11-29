//! Streams the active profile's PC lighting effect to the keyboard.
//!
//! Runs inside the background agent, or inside the app window when no agent is running. It follows
//! the config file: when the profile switches to a firmware effect or per-key colours, the stream
//! stops and the keyboard gets the profile's own lighting back.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use log::warn;

use crate::audio::AudioMeter;
use crate::config::{self, Config, LightSource, Profile, Settings};
use crate::device::{Calibration, WiredKeyboard};
use crate::effects::{Effect, Inputs, Rgbf, attention, create, mix, to_bytes};
use crate::keyinput::KeyListener;
use crate::layout::{by_code, positions};
use crate::profiles::apply_lighting;
use crate::sysinfo::{NotificationWatch, SystemReadings, lock_keys};

/// Pause between the reports of one real-time frame; closer reports make the keyboard stall.
const REALTIME_GAP: Duration = Duration::from_millis(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Streaming,
    NoCable,
    Error,
}

/// While the window shows a test colour on every key (the LED colours page), PC effects send no
/// frames, or they would cover it at once. The window keeps this file fresh; one older than
/// `HOLD_FRESH`, left by a window that went away, no longer holds them.
pub fn hold_file() -> PathBuf {
    crate::runtime::runtime_dir().join("ak980-lighting-hold")
}

const HOLD_FRESH: Duration = Duration::from_secs(6);

/// Holds PC effects (`true`, again every few seconds while needed) or lets them go on.
pub fn hold_lighting(on: bool) {
    let path = hold_file();
    if !on {
        let _ = std::fs::remove_file(&path);
    } else if let Err(e) = std::fs::write(&path, b"") {
        warn!("cannot hold the PC effects: {e}");
    }
}

fn held() -> bool {
    std::fs::metadata(hold_file())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < HOLD_FRESH)
}

/// Receives every frame, already scaled by the profile's brightness, for the on-screen keyboard.
pub type FrameSink = Arc<dyn Fn(Vec<Rgbf>) + Send + Sync>;

/// A call for attention over whatever the keyboard shows, from a reminder.
#[derive(Clone, Debug)]
pub struct Alert {
    /// One of `effects::ATTENTION`.
    pub effect: String,
    pub color: [u8; 3],
    pub started: Instant,
    pub until: Instant,
}

struct Shared {
    stop: AtomicBool,
    status: Mutex<Status>,
    presses: Mutex<Vec<usize>>,
    preview: Mutex<Option<Profile>>,
    audio_error: Mutex<Option<String>>,
    alert: Mutex<Option<Alert>>,
}

pub struct LightingEngine {
    pub drive_device: bool,
    on_frame: Option<FrameSink>,
    config_path: PathBuf,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl LightingEngine {
    pub fn new(drive_device: bool, on_frame: Option<FrameSink>, config_path: PathBuf) -> Self {
        let shared = Shared {
            stop: AtomicBool::new(false),
            status: Mutex::new(Status::Idle),
            presses: Mutex::default(),
            preview: Mutex::default(),
            audio_error: Mutex::default(),
            alert: Mutex::default(),
        };
        Self { drive_device, on_frame, config_path, shared: Arc::new(shared), thread: None }
    }

    pub fn start(&mut self) {
        if self.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        self.shared.stop.store(false, Ordering::Relaxed);
        let (shared, sink, path, drive) = (
            self.shared.clone(),
            self.on_frame.clone(),
            self.config_path.clone(),
            self.drive_device,
        );
        self.thread = std::thread::Builder::new()
            .name("ak980-engine".into())
            .spawn(move || run(shared, sink, path, drive))
            .ok();
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    pub fn status(&self) -> Status {
        *self.shared.status.lock().unwrap()
    }

    pub fn audio_error(&self) -> Option<String> {
        self.shared.audio_error.lock().unwrap().clone()
    }

    /// Lets the app feed clicks on the on-screen keyboard to reactive effects.
    pub fn inject_press(&self, led_index: u8) {
        if let Some(row) = positions().0.iter().position(|&i| i == led_index) {
            self.shared.presses.lock().unwrap().push(row);
        }
    }

    /// Calls for attention with `effect` in `color` for `duration`, over any lighting; the
    /// keyboard's own lighting comes back after it.
    pub fn alert(&self, effect: &str, color: [u8; 3], duration: Duration) {
        let now = Instant::now();
        *self.shared.alert.lock().unwrap() =
            Some(Alert { effect: effect.to_string(), color, started: now, until: now + duration });
    }

    /// The app shows an unsaved profile's effect without touching the config file.
    pub fn set_preview_profile(&self, profile: Option<Profile>) {
        *self.shared.preview.lock().unwrap() = profile;
    }
}

impl Drop for LightingEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Plays a call for attention on `kb` for `duration` (for trying one out); the caller gives the
/// keyboard its lighting back afterwards.
pub fn play_attention(
    kb: &mut WiredKeyboard,
    effect: &str,
    color: [u8; 3],
    duration: Duration,
) -> crate::Result<()> {
    let (leds, pos) = positions();
    let start = Instant::now();
    while start.elapsed() < duration {
        let colors = attention(effect, color, start.elapsed().as_secs_f32(), pos);
        kb.send_realtime(&to_bytes(&colors, leds, 1.0), REALTIME_GAP)?;
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

/// Sleeps up to `d`; a stop of the engine ends it within 10 ms, well inside a frame.
fn wait(stop: &AtomicBool, d: Duration) {
    crate::runtime::sleep_unless(stop, d, Duration::from_millis(10));
}

struct Device {
    drive: bool,
    kb: Option<WiredKeyboard>,
    next_open: Instant,
    /// The colour calibration from this engine's config, for the keyboard it opens.
    calibration: Calibration,
}

impl Device {
    fn get(&mut self) -> Option<&mut WiredKeyboard> {
        if !self.drive {
            return None;
        }
        if self.kb.is_none() && Instant::now() >= self.next_open {
            self.next_open = Instant::now() + Duration::from_secs(2);
            if let Some((cmd, lcd)) = WiredKeyboard::find() {
                match WiredKeyboard::open_found(&cmd, lcd.as_ref()) {
                    Ok(mut kb) => {
                        kb.calibration = self.calibration;
                        self.kb = Some(kb);
                    }
                    Err(e) => warn!("cannot open the keyboard: {e}"),
                }
            }
        }
        self.kb.as_mut()
    }

    fn drop_device(&mut self) {
        self.kb = None;
        self.next_open = Instant::now() + Duration::from_secs(2);
    }

    fn restore(&mut self, profile: &Profile) {
        if let Some(kb) = self.get()
            && let Err(e) = apply_lighting(kb, profile)
        {
            warn!("cannot restore lighting: {e}");
            self.drop_device();
        }
    }
}

/// What is drawn over any PC effect, as the settings ask: Caps Lock, Num Lock and Scroll Lock in
/// their own colour while they are on, and a short double flash when a desktop notification comes.
/// Both come from the PC, so they work with every effect and in the app's preview alike.
pub struct Overlays {
    /// Rows (into the key arrays) of Caps Lock, Num Lock and Scroll Lock, where the layout has them.
    lock_rows: [Option<usize>; 3],
    locks: [bool; 3],
    locks_at: Option<Instant>,
    watch: Option<NotificationWatch>,
    seen: u32,
    flash_from: Option<Instant>,
}

/// How long a notification flash lasts.
const FLASH: Duration = Duration::from_millis(900);

impl Default for Overlays {
    fn default() -> Self {
        let row =
            |code: u8| by_code(code).and_then(|k| positions().0.iter().position(|&i| i == k.index));
        Self {
            lock_rows: [row(0x39), row(0x53), row(0x47)],
            locks: [false; 3],
            locks_at: None,
            watch: None,
            seen: 0,
            flash_from: None,
        }
    }
}

impl Overlays {
    pub fn apply(&mut self, colors: &mut [Rgbf], settings: &Settings) {
        if settings.overlay_locks {
            if self.locks_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(150)) {
                self.locks_at = Some(Instant::now());
                self.locks = lock_keys();
            }
            let c = settings.overlay_lock_color.map(|v| v as f32 / 255.0);
            for (row, on) in self.lock_rows.iter().zip(self.locks) {
                if let Some(color) = row.filter(|_| on).and_then(|r| colors.get_mut(r)) {
                    *color = c;
                }
            }
        }
        if settings.overlay_notifications {
            if self.watch.is_none() {
                self.watch = NotificationWatch::start();
                self.seen = self.watch.as_ref().map_or(0, |w| w.count());
            }
            if let Some(count) = self.watch.as_ref().map(|w| w.count()).filter(|c| *c != self.seen)
            {
                self.seen = count;
                self.flash_from = Some(Instant::now());
            }
            if let Some(a) = self.flash_from.map(|t| flash(t.elapsed())) {
                let c = settings.overlay_notify_color.map(|v| v as f32 / 255.0);
                for color in colors.iter_mut() {
                    *color = mix(*color, c, a);
                }
            }
        } else {
            self.watch = None; // stops dbus-monitor
        }
    }
}

/// How strongly the notification colour covers the keys `elapsed` into a flash: two pulses, the
/// second weaker, then nothing.
fn flash(elapsed: Duration) -> f32 {
    let t = elapsed.as_secs_f32() / FLASH.as_secs_f32();
    if t >= 1.0 {
        return 0.0;
    }
    (1.0 - t) * (0.5 - 0.5 * (t * std::f32::consts::TAU * 2.0).cos())
}

struct Sources {
    keys: Option<KeyListener>,
    audio: AudioMeter,
    system: SystemReadings,
    overlays: Overlays,
}

impl Sources {
    fn set(&mut self, effect: Option<&dyn Effect>, shared: &Arc<Shared>) {
        let (keys, audio) =
            effect.map_or((false, false), |e| (e.info().needs_keys, e.info().needs_audio));
        if keys && self.keys.is_none() {
            let rows: HashMap<u8, usize> =
                positions().0.iter().enumerate().map(|(row, &idx)| (idx, row)).collect();
            let shared = shared.clone();
            self.keys = Some(KeyListener::start(move |usage, pressed| {
                if pressed && let Some(row) = by_code(usage).and_then(|k| rows.get(&k.index)) {
                    shared.presses.lock().unwrap().push(*row);
                }
            }));
        } else if !keys {
            self.keys = None; // dropping the listener stops it
        }
        if audio {
            self.audio.start();
        } else if self.audio.running() {
            self.audio.stop();
        }
        *shared.audio_error.lock().unwrap() = self.audio.error();
    }
}

fn run(shared: Arc<Shared>, sink: Option<FrameSink>, path: PathBuf, drive: bool) {
    let mut stream = Stream::new(shared, sink, path, drive);
    while !stream.shared.stop.load(Ordering::Relaxed) {
        stream.turn();
    }
    stream.finish();
}

/// The engine's thread: what it keeps from one frame to the next.
struct Stream {
    shared: Arc<Shared>,
    sink: Option<FrameSink>,
    path: PathBuf,
    drive: bool,
    cfg: Config,
    /// The calibration this engine's keyboard uses. Compared with this and not with the
    /// process-wide one, which the window or the agent may have set already before this sees the
    /// file.
    applied: Calibration,
    seen: Option<SystemTime>,
    device: Device,
    inputs: Sources,
    effect: Option<Box<dyn Effect>>,
    /// The effect and its settings that `effect` was made from.
    effect_key: String,
    /// The keyboard shows frames from here, so it gets its own lighting back when they stop.
    streaming: bool,
    /// When the effect started, and the frame before this one.
    t0: Instant,
    last: Instant,
    next_check: Instant,
    /// The window shows a test colour on every key.
    hold: bool,
}

impl Stream {
    fn new(shared: Arc<Shared>, sink: Option<FrameSink>, path: PathBuf, drive: bool) -> Self {
        let cfg = Config::load_from(&path);
        let applied = cfg.settings.calibration();
        crate::device::set_calibration(applied);
        let seen = config::mtime(&path);
        let now = Instant::now();
        Self {
            shared,
            sink,
            path,
            drive,
            cfg,
            applied,
            seen,
            device: Device { drive, kb: None, next_open: now, calibration: applied },
            inputs: Sources {
                keys: None,
                audio: AudioMeter::new(),
                system: SystemReadings::default(),
                overlays: Overlays::default(),
            },
            effect: None,
            effect_key: String::new(),
            streaming: false,
            t0: now,
            last: now,
            next_check: now,
            hold: false,
        }
    }

    /// One turn of the thread, with the pause after it.
    fn turn(&mut self) {
        let now = Instant::now();
        self.check_settings(now);
        if self.hold {
            // The window shows a test colour; the effect goes on where it is once that is over
            self.pause(Duration::from_millis(100));
            return;
        }
        let profile = self.profile();
        if self.call_for_attention(now) {
            return;
        }
        if profile.light_source == LightSource::Host {
            self.effect_frame(&profile, now);
        } else {
            self.idle(&profile);
        }
    }

    /// Every 250 ms: whether the window holds the effects, and the settings file again when another
    /// process changed it. A new calibration applies from the next frame.
    fn check_settings(&mut self, now: Instant) {
        if now < self.next_check {
            return;
        }
        self.next_check = now + Duration::from_millis(250);
        self.hold = held();
        let m = config::mtime(&self.path);
        if m == self.seen {
            return;
        }
        self.seen = m;
        self.cfg = Config::load_from(&self.path);
        if self.cfg.settings.calibration() != self.applied {
            self.applied = self.cfg.settings.calibration();
            crate::device::set_calibration(self.applied);
            self.device.calibration = self.applied;
            if let Some(kb) = self.device.kb.as_mut() {
                kb.calibration = self.applied;
            }
        }
    }

    /// The profile shown: the window's unsaved one, or the active one of the settings.
    fn profile(&self) -> Profile {
        self.shared.preview.lock().unwrap().clone().unwrap_or_else(|| self.cfg.profile().clone())
    }

    /// A reminder's call for attention, while it lasts; whether it took this turn.
    fn call_for_attention(&mut self, now: Instant) -> bool {
        let alert = self.shared.alert.lock().unwrap().clone();
        let Some(a) = alert else { return false };
        if now >= a.until {
            // Over: the profile's lighting or effect comes back
            *self.shared.alert.lock().unwrap() = None;
            return false;
        }
        let (leds, pos) = positions();
        let colors =
            attention(&a.effect, a.color, now.duration_since(a.started).as_secs_f32(), pos);
        if let Some(sink) = &self.sink {
            sink(colors.clone());
        }
        if let Some(kb) = self.device.get() {
            match kb.send_realtime(&to_bytes(&colors, leds, 1.0), REALTIME_GAP) {
                Ok(()) => self.streaming = true,
                Err(e) => {
                    warn!("cannot call for attention: {e}");
                    self.device.drop_device();
                }
            }
        }
        self.set_status(Status::Streaming);
        self.pause(Duration::from_millis(40));
        true
    }

    /// The profile has no PC effect: the keyboard gets its own lighting back once, and the effect
    /// starts from its beginning when one comes.
    fn idle(&mut self, profile: &Profile) {
        if self.streaming {
            self.device.restore(profile);
            self.streaming = false;
        }
        self.inputs.set(None, &self.shared);
        self.set_status(Status::Idle);
        self.effect = None;
        self.effect_key.clear();
        self.pause(Duration::from_millis(250));
        (self.t0, self.last) = (Instant::now(), Instant::now());
    }

    /// One frame of the profile's PC effect, for the window's drawing and the keyboard.
    fn effect_frame(&mut self, profile: &Profile, now: Instant) {
        let (leds, pos) = positions();
        let values = profile.host_values.get(&profile.host_effect).cloned().unwrap_or_default();
        let key = format!("{}{}", profile.host_effect, serde_json::Value::Object(values.clone()));
        if key != self.effect_key || self.effect.is_none() {
            let e = create(&profile.host_effect, pos, &values);
            self.inputs.set(Some(e.as_ref()), &self.shared);
            self.effect = Some(e);
            self.effect_key = key;
        }
        let Some(e) = self.effect.as_mut() else { return };

        let dt = now.duration_since(self.last).as_secs_f32().max(1e-3);
        self.last = now;
        let mut inp = Inputs {
            presses: std::mem::take(&mut *self.shared.presses.lock().unwrap()),
            ..Inputs::default()
        };
        if e.info().needs_audio && self.inputs.audio.running() {
            (inp.bands, inp.level, inp.beat) = self.inputs.audio.snapshot();
        }
        if e.info().needs_system {
            inp.system = self.inputs.system.get();
        }
        let mut colors = e.render(now.duration_since(self.t0).as_secs_f32(), dt, &inp);
        self.inputs.overlays.apply(&mut colors, &self.cfg.settings);
        let brightness = profile.host_brightness.min(100) as f32 / 100.0;

        if let Some(sink) = &self.sink {
            sink(colors.iter().map(|c| c.map(|v| (v * brightness).clamp(0.0, 1.0))).collect());
        }
        if let Some(kb) = self.device.get() {
            match kb.send_realtime(&to_bytes(&colors, leds, brightness), REALTIME_GAP) {
                Ok(()) => {
                    self.streaming = true;
                    self.set_status(Status::Streaming);
                }
                Err(err) => {
                    warn!("stream interrupted: {err}");
                    self.device.drop_device();
                    self.set_status(Status::Error);
                }
            }
        } else if self.drive {
            self.set_status(Status::NoCable);
        }
        let fps = self.cfg.settings.host_fps.clamp(5, 60);
        self.pause(Duration::from_secs_f32(1.0 / fps as f32).saturating_sub(now.elapsed()));
    }

    /// The engine stops: a keyboard that showed its frames gets the profile's lighting back.
    fn finish(&mut self) {
        if self.streaming {
            let profile = self.profile();
            self.device.restore(&profile);
        }
        self.inputs.set(None, &self.shared);
        self.set_status(Status::Idle);
    }

    fn set_status(&self, status: Status) {
        *self.shared.status.lock().unwrap() = status;
    }

    fn pause(&self, d: Duration) {
        wait(&self.shared.stop, d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_config(path: &std::path::Path, source: &str) {
        let json = serde_json::json!({
            "version": 2, "active": "P", "settings": {"host_fps": 60},
            "profiles": [{"name": "P", "light_source": source, "host_effect": "wave", "host_brightness": 50}],
        });
        std::fs::write(path, json.to_string()).unwrap();
    }

    #[test]
    fn notification_flash_pulses_and_ends() {
        assert_eq!(flash(Duration::ZERO), 0.0);
        let first = flash(FLASH / 4);
        let second = flash(FLASH * 3 / 4);
        assert!(first > 0.6 && second > 0.1 && second < first, "{first} {second}");
        assert_eq!(flash(FLASH), 0.0);
    }

    #[test]
    fn lock_overlay_only_when_asked() {
        let n = positions().1.len();
        let mut colors = vec![[0.0; 3]; n];
        let mut o = Overlays::default();
        assert!(
            o.lock_rows[0].is_some() && o.lock_rows[1].is_some(),
            "Caps Lock and Num Lock are on the AK980 V2"
        );
        o.apply(&mut colors, &Settings::default());
        assert!(colors.iter().all(|c| *c == [0.0; 3]), "off by default");
        o.locks = [true, false, false];
        o.locks_at = Some(Instant::now()); // as if just read from the lights
        let settings = Settings {
            overlay_locks: true,
            overlay_lock_color: [255, 0, 0],
            ..Settings::default()
        };
        o.apply(&mut colors, &settings);
        assert_eq!(colors[o.lock_rows[0].unwrap()], [1.0, 0.0, 0.0]);
        assert_eq!(colors[o.lock_rows[1].unwrap()], [0.0; 3]);
    }

    #[test]
    fn a_call_for_attention_lights_the_keys_while_it_lasts() {
        let dir = std::env::temp_dir().join(format!("ak980-engine-alert-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        write_config(&path, "firmware"); // no PC effect: nothing is drawn but the call
        let frames = Arc::new(Mutex::new(Vec::<Vec<Rgbf>>::new()));
        let sink_frames = frames.clone();
        let sink: FrameSink = Arc::new(move |f| sink_frames.lock().unwrap().push(f));
        let mut engine = LightingEngine::new(false, Some(sink), path);
        engine.start();
        engine.alert("flash", [255, 0, 0], Duration::from_millis(700));
        std::thread::sleep(Duration::from_millis(600));
        let during = frames.lock().unwrap().clone();
        assert!(during.len() >= 3, "{} frames", during.len());
        let red_or_dark = |c: &Rgbf| *c == [1.0, 0.0, 0.0] || *c == [0.0; 3];
        assert!(during.iter().flatten().all(red_or_dark), "the flash in its colour");
        std::thread::sleep(Duration::from_millis(700)); // over: the keyboard's own lighting again
        let after = frames.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(frames.lock().unwrap().len(), after, "frames after the call ended");
        engine.stop();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn previews_while_the_profile_has_a_pc_effect() {
        let dir = std::env::temp_dir().join(format!("ak980-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        write_config(&path, "host");
        let frames = Arc::new(Mutex::new(Vec::<Vec<Rgbf>>::new()));
        let sink_frames = frames.clone();
        let sink: FrameSink = Arc::new(move |f| sink_frames.lock().unwrap().push(f));
        let mut engine = LightingEngine::new(false, Some(sink), path.clone());
        engine.start();
        std::thread::sleep(Duration::from_millis(300));
        let n = frames.lock().unwrap().len();
        assert!(n >= 5, "{n} frames");
        let brightest =
            frames.lock().unwrap().iter().flatten().flatten().fold(0.0f32, |a, &b| a.max(b));
        assert!(brightest <= 0.5 + 1e-6, "brightness 50 % caps the preview, got {brightest}");
        assert_eq!(engine.status(), Status::Idle, "no keyboard is driven");

        std::thread::sleep(Duration::from_millis(20));
        write_config(&path, "firmware"); // the profile leaves the PC effect: frames stop
        std::thread::sleep(Duration::from_millis(500));
        let before = frames.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(frames.lock().unwrap().len(), before, "frames keep coming after the switch");
        engine.stop();
        let _ = std::fs::remove_dir_all(dir);
    }
}
