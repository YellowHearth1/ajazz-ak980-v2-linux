//! The background agent.
//!
//! User mode (`ak980 agent`), started with the desktop session or as a user service: keeps the
//! screen clock in sync (when the keyboard appears, after sleep, when the system time or time zone
//! changes, at midnight and then every hour), streams PC lighting effects, switches profiles when a
//! configured program (a game) starts or exits, turns launcher keys (F13–F24 sent by remapped keys)
//! into programs and links, and keeps the 2.4 GHz receiver polled while recording its link.
//!
//! System mode (`ak980 agent --system`), started by the init system as root or a service user, only
//! keeps the clock in sync and reads /etc/ak980/agent.conf.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::{debug, info, warn};

use crate::battery;
use crate::config::{self, Config, PROFILE_NEXT, PROFILE_USE, Reminder, Settings};
use crate::device::{Dongle, WiredKeyboard};
use crate::engine::LightingEngine;
use crate::i18n::{set_language, tr};
use crate::keyinput::KeyListener;
use crate::keymap::key_code;
use crate::paths;
use crate::profiles::{ALL_PARTS, apply_profile};
use crate::runtime::InstanceLock;
use crate::time::LocalTime;
use crate::{Result, tr};

mod clock;
mod link;
mod notice;
mod programs;
mod reminders;

pub use clock::{ClockCause, clock_due, first_due, sync_clock_once};
pub use link::{
    DONGLE_VENDOR_INTERFACES, DonglePoller, LINK_CHECK_SECONDS, LinkAnswer, link_event,
    link_notice, record_link,
};
pub use notice::{Notice, notify};
pub use programs::{matching_profile, run_launcher, running_processes};

use clock::{clock_synced_ago, record_clock_sync, user_agent_running};
use link::ask_battery;
use reminders::{
    REMINDER_GRACE_MINUTES, reminder_key, restore_screen, screen_marker, screen_reminder,
};

/// How often the agent looks at the connection, the settings file, the clock and the reminders.
pub const POLL_SECONDS: u64 = 3;
/// How often the agent looks at the running programs, to switch profiles.
pub const SWITCH_SECONDS: u64 = 3;

// ------------------------------------------------------------ logging

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            // "ak980_core::agent" → "ak980.agent", the names the log has always used
            let name = r.target().rsplit("::").next().unwrap_or("ak980");
            eprintln!("{} ak980.{name}: {}", &LocalTime::now().stamp()[11..], r.args());
        }
    }

    fn flush(&self) {}
}

/// "HH:MM:SS ak980.agent: message" lines on stderr, which service managers keep.
pub fn init_logging() {
    if log::set_logger(&StderrLogger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

// ------------------------------------------------------------ helpers

/// Sleeps up to `d`; a stop ends it within 100 ms, which is soon enough for the agent.
fn wait(stop: &AtomicBool, d: Duration) {
    crate::runtime::sleep_unless(stop, d, Duration::from_millis(100));
}

// ------------------------------------------------------------ the agent

static STOP: AtomicBool = AtomicBool::new(false);
/// Set when a profile key is pressed, so the agent acts on it at once instead of after its pause.
static WAKE: AtomicBool = AtomicBool::new(false);

/// The profile a profile key asks for: the next one in the list, or one by name.
pub fn requested_profile(cfg: &Config, request: &str) -> Option<String> {
    if request == PROFILE_NEXT {
        let names: Vec<&str> = cfg.profiles.iter().map(|p| p.name.as_str()).collect();
        let at = names.iter().position(|n| *n == cfg.active).unwrap_or(0);
        return names.get((at + 1) % names.len().max(1)).map(|n| n.to_string());
    }
    let name = request.strip_prefix(PROFILE_USE)?;
    cfg.get(name).map(|p| p.name.clone())
}

/// Waits like `wait`, but a profile key ends the pause.
fn wait_or_wake(d: Duration) {
    let end = Instant::now() + d;
    while !STOP.load(Ordering::Relaxed) && !WAKE.swap(false, Ordering::Relaxed) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

extern "C" fn request_stop(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

extern "C" fn exit_now(_: libc::c_int) {
    // SAFETY: _exit is async-signal-safe
    unsafe { libc::_exit(0) }
}

fn on_termination(handler: extern "C" fn(libc::c_int)) {
    // SAFETY: both handlers only touch an atomic or call _exit
    unsafe {
        libc::signal(libc::SIGTERM, handler as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, handler as *const () as libc::sighandler_t);
    }
}

pub struct Agent {
    pub system: bool,
    pub interval_override: Option<u32>,
    /// Off in tests: profile switches then never reach a keyboard.
    pub drive_device: bool,
    engine: Option<LightingEngine>,
    keys: Option<KeyListener>,
    poller: Option<DonglePoller>,
    launchers: Arc<Mutex<HashMap<u8, String>>>,
    /// Profile keys pressed since the agent last looked.
    profile_requests: Arc<Mutex<Vec<String>>>,
    /// The profile the running programs asked for last time.
    wanted: Option<String>,
    /// The profile switched to because a program runs.
    for_program: Option<String>,
    /// The profile that was active before that.
    before_program: Option<String>,
    /// The last low-battery warning given (20 or 10 %).
    battery_alert: Option<u8>,
    /// The day each reminder (by time and text) last came, so it comes once.
    reminded: HashMap<String, (i32, u8, u8)>,
}

impl Agent {
    /// A reminder's time has come: a notification once, the keys calling for attention, and the
    /// text on the screen if it asks for that.
    fn remind(&self, r: &Reminder, slot: u8) {
        info!("reminder: {}", r.text);
        let text = if r.text.trim().is_empty() { tr("It is time") } else { r.text.clone() };
        notify(&Notice { summary: tr("Reminder"), body: text.clone(), urgent: true });
        if let Some(engine) = &self.engine {
            engine.alert(&r.effect, r.color, Duration::from_secs(60 * u64::from(r.minutes.max(1))));
        }
        if r.screen {
            screen_reminder(text, r.color, r.minutes, slot);
        }
    }

    pub fn new(system: bool, interval_override: Option<u32>) -> Self {
        Self {
            system,
            interval_override,
            drive_device: true,
            engine: None,
            keys: None,
            poller: None,
            launchers: Arc::default(),
            profile_requests: Arc::default(),
            wanted: None,
            for_program: None,
            before_program: None,
            battery_alert: None,
            reminded: HashMap::new(),
        }
    }

    fn switch_to(&mut self, cfg: &mut Config, name: &str) {
        let Some(profile) = cfg.get(name).cloned() else { return };
        if cfg.active == name {
            return;
        }
        info!("switching to profile {name}");
        cfg.active = name.to_string();
        if let Err(e) = cfg.save() {
            warn!("cannot save the profile switch: {e}");
        }
        if !self.drive_device {
            return;
        }
        if let Some((cmd, lcd)) = WiredKeyboard::find() {
            let applied = WiredKeyboard::open_found(&cmd, lcd.as_ref())
                .and_then(|mut kb| apply_profile(&mut kb, &profile, &ALL_PARTS, &mut |_| {}));
            if let Err(e) = applied {
                warn!("cannot apply profile {name}: {e}");
            }
        }
    }

    /// Switches to a program's profile when it starts and back when it exits.
    ///
    /// Only a change in what runs triggers a switch, so a profile picked by hand in between stays.
    /// Going back is skipped when the user has moved away from the program's profile.
    pub fn auto_switch(&mut self, cfg: &mut Config, running: Option<&HashSet<String>>) {
        if !cfg.settings.auto_switch || cfg.settings.rules.is_empty() {
            (self.wanted, self.for_program, self.before_program) = (None, None, None);
            return;
        }
        let wanted = match running {
            Some(names) => matching_profile(&cfg.settings, names),
            None => matching_profile(&cfg.settings, &running_processes()),
        };
        if wanted == self.wanted {
            return;
        }
        self.wanted.clone_from(&wanted);
        if let Some(wanted) = wanted {
            if self.for_program.is_none() {
                self.before_program = Some(cfg.active.clone());
            }
            self.for_program = Some(wanted.clone());
            self.switch_to(cfg, &wanted);
        } else if let Some(for_program) = self.for_program.take() {
            let back = Some(cfg.settings.default_profile.clone())
                .filter(|p| !p.is_empty())
                .or(self.before_program.take());
            if let Some(back) = back
                && cfg.active == for_program
            {
                self.switch_to(cfg, &back);
            }
            self.before_program = None;
        }
    }

    fn update_launchers(&mut self, cfg: &Config) {
        let table: HashMap<u8, String> = cfg
            .settings
            .launchers
            .iter()
            .filter_map(|l| key_code(&l.key).ok().map(|code| (code, l.command.clone())))
            .collect();
        let any = !table.is_empty();
        *self.launchers.lock().unwrap() = table;
        if any && self.keys.is_none() {
            let (launchers, requests) = (self.launchers.clone(), self.profile_requests.clone());
            self.keys = Some(KeyListener::start(move |usage, pressed| {
                let command =
                    if pressed { launchers.lock().unwrap().get(&usage).cloned() } else { None };
                match command {
                    // Profiles are switched by the agent's own loop, which owns the configuration
                    Some(c) if c.starts_with("profile:") => {
                        requests.lock().unwrap().push(c);
                        WAKE.store(true, Ordering::Relaxed);
                    }
                    Some(c) => run_launcher(&c),
                    None => {}
                }
            }));
        } else if !any {
            self.keys = None; // dropping the listener stops it
        }
    }

    /// Runs until SIGTERM or SIGINT; with `once`, syncs the clock once and returns 0 on success.
    pub fn run(&mut self, once: bool) -> i32 {
        let mut lock = self.take_lock(once);
        on_termination(request_stop);
        if !self.system {
            set_language(&config::peek_language());
        }
        let config_path = paths::config_path();
        let mut cfg = (!self.system).then(Config::load);
        if let Some(c) = &cfg {
            crate::device::set_calibration(c.settings.calibration());
        }
        let mut seen = cfg.as_ref().and_then(|_| config::mtime(&config_path));
        if !once {
            self.start_helpers(cfg.as_ref(), &config_path);
        }
        let base = Instant::now();
        let mut watch = Watch::new(&Now::read(base));
        info!("ak980 agent started ({} mode)", if self.system { "system" } else { "user" });
        if let Some(c) = &cfg {
            self.skip_reminders_already_past(c);
        }

        let code = loop {
            if STOP.load(Ordering::SeqCst) {
                break 0;
            }
            if cfg.is_some() {
                self.reload_if_changed(&mut cfg, &mut seen, &config_path);
            }
            let settings = cfg.as_ref().map_or_else(config::load_system, |c| c.settings.clone());
            let now = Now::read(base);
            let causes = watch.clock_causes(&now, self.sync_interval(&settings));
            let connected = causes.contains(&ClockCause::Connected);
            let reason = self.clock_reason(&causes, &settings, once, &now);
            self.note_connection(&mut watch, &now, once);
            if now.present == Some("2.4g") && !once && !self.system {
                self.check_link(&mut watch, &settings);
            }
            if let Some(reason) = reason.as_deref() {
                let reached = self.set_clock(&mut watch, reason, connected && !once, &settings);
                if once {
                    break if reached { 0 } else { 1 };
                }
            } else if once {
                break if now.present.is_none() { 1 } else { 0 };
            }
            if !once && !self.system {
                self.bring_reminders(&settings, connected, now.present);
            }
            self.take_profile_requests(&mut cfg);
            if Instant::now() >= watch.next_switch
                && let Some(mut c) = cfg.take()
            {
                watch.next_switch = Instant::now() + Duration::from_secs(SWITCH_SECONDS);
                self.auto_switch(&mut c, None);
                cfg = Some(c);
            }
            wait_or_wake(Duration::from_secs(POLL_SECONDS));
        };

        self.stop_helpers();
        lock.release();
        code
    }

    /// Takes the instance lock. Another agent may run already (say, from session autostart while a
    /// user service starts too); exiting would make some supervisors restart this one in a loop, so
    /// it waits as a standby and takes over when that agent stops.
    fn take_lock(&self, once: bool) -> InstanceLock {
        let mut lock = InstanceLock::new(if self.system { "system-agent" } else { "agent" });
        if !once {
            match lock.acquire(false) {
                Ok(true) => {}
                Ok(false) => {
                    info!("{}", tr!("The agent is already running"));
                    on_termination(exit_now);
                    let _ = lock.acquire(true);
                    info!("the other agent stopped; taking over");
                }
                Err(e) => warn!("cannot take the instance lock: {e}"),
            }
        }
        lock
    }

    /// The dongle poller, and for the user's agent the lighting engine and the launcher keys.
    fn start_helpers(&mut self, cfg: Option<&Config>, config_path: &Path) {
        self.poller = Some(DonglePoller::start(!self.system));
        if let Some(c) = cfg {
            let mut engine = LightingEngine::new(true, None, config_path.to_path_buf());
            engine.start();
            self.engine = Some(engine);
            self.update_launchers(c);
        }
    }

    fn stop_helpers(&mut self) {
        if let Some(mut engine) = self.engine.take() {
            engine.stop();
        }
        self.keys = None;
        if let Some(mut poller) = self.poller.take() {
            poller.stop();
        }
    }

    /// Reminders whose minute had already passed when the agent started are not brought late: an
    /// agent restarted just after one would bring it twice.
    fn skip_reminders_already_past(&mut self, cfg: &Config) {
        let t = LocalTime::now();
        for r in &cfg.settings.reminders {
            if r.came_due(t.hour, t.minute, t.weekday, REMINDER_GRACE_MINUTES)
                && !r.due(t.hour, t.minute, t.weekday)
            {
                self.reminded.insert(reminder_key(r), t.date());
            }
        }
    }

    /// Reads the settings again when another program (the window, the CLI) changed the file.
    fn reload_if_changed(
        &mut self,
        cfg: &mut Option<Config>,
        seen: &mut Option<SystemTime>,
        path: &Path,
    ) {
        let m = config::mtime(path);
        if m != *seen {
            *seen = m;
            let fresh = Config::load();
            crate::device::set_calibration(fresh.settings.calibration());
            self.update_launchers(&fresh);
            *cfg = Some(fresh);
        }
    }

    /// How often the clock is set when the setting says "hourly": `--interval` or
    /// `sync_interval_min`, an hour when that is 0.
    fn sync_interval(&self, settings: &Settings) -> Duration {
        let minutes =
            self.interval_override.filter(|m| *m > 0).unwrap_or(settings.sync_interval_min);
        Duration::from_secs(60 * u64::from(if minutes == 0 { 60 } else { minutes }))
    }

    /// Why the clock is set now, if the setting `clock_sync` lets one of `causes` do it.
    fn clock_reason(
        &self,
        causes: &[ClockCause],
        settings: &Settings,
        once: bool,
        now: &Now,
    ) -> Option<String> {
        let defer = self.system && !causes.is_empty() && user_agent_running();
        let policy =
            if settings.clock_auto && !defer { settings.clock_sync.as_str() } else { "manual" };
        // The system agent keeps no record (it runs as nobody), so with "daily" or "weekly" it
        // sets the clock whenever the keyboard connects, the computer wakes or a day begins
        let since = if self.system { None } else { clock_synced_ago() };
        // `--once` is asked for by hand or by a timer: it syncs whatever the setting says
        let due = if once { causes.first().copied() } else { first_due(causes, policy, since) };
        if due.is_none() && !once && causes.iter().any(|c| *c != ClockCause::Periodic) {
            debug!("clock not set ({}): the setting is {policy}", causes[0].text(now.present));
        }
        due.map(|c| c.text(now.present))
    }

    /// Writes a change of the connection into the link record (the user's agent only).
    fn note_connection(&mut self, watch: &mut Watch, now: &Now, once: bool) {
        if now.present != watch.present && !once && !self.system {
            link_event(&format!(
                "keyboard: {} -> {}",
                watch.present.unwrap_or("not connected"),
                now.present.unwrap_or("not connected")
            ));
            watch.link_state = None;
            // The radio link takes a moment
            watch.next_link_check = Instant::now() + Duration::from_secs(5);
            learn_battery(None, Some(now.present == Some("usb")));
        }
        watch.present = now.present;
    }

    /// Every `LINK_CHECK_SECONDS` over 2.4 GHz: asks for the battery, records how the link answered
    /// and tells the user when the keyboard stopped answering or its battery got low.
    fn check_link(&mut self, watch: &mut Watch, settings: &Settings) {
        if Instant::now() < watch.next_link_check {
            return;
        }
        watch.next_link_check = Instant::now() + Duration::from_secs(LINK_CHECK_SECONDS);
        let answer = ask_battery();
        if let LinkAnswer::Level(level) = answer {
            learn_battery(Some(level), None);
        }
        let state = record_link(watch.link_state.as_deref(), &answer, &paths::link_log());
        let notice =
            link_notice(watch.link_state.as_deref(), &state, &answer, &mut self.battery_alert);
        if let Some(n) = notice.filter(|_| settings.notifications) {
            notify(&n);
        }
        watch.link_state = Some(state);
    }

    /// Sets the keyboard's clock for `reason`; whether that reached it. `just_connected`: give the
    /// firmware a moment to bring up every interface first.
    fn set_clock(
        &self,
        watch: &mut Watch,
        reason: &str,
        just_connected: bool,
        settings: &Settings,
    ) -> bool {
        if just_connected {
            wait(&STOP, Duration::from_secs(2));
        }
        let via = sync_clock_once(settings.clock_slot).unwrap_or_else(|e| {
            warn!("clock sync failed: {e}");
            None
        });
        if let Some(via) = via {
            info!("clock synced over {via} ({reason})");
            watch.last_sync = Some(Instant::now());
            watch.retry_at = None;
            if !self.system {
                record_clock_sync();
            }
        } else {
            // The dongle is there but the keyboard is not in 2.4 GHz mode, or asleep
            watch.retry_at = Some(Instant::now() + Duration::from_secs(30));
        }
        via.is_some()
    }

    /// Brings every reminder whose time has come, once a day each. A reminder's text that an agent
    /// which stopped left on the screen gives way to the animation again once the cable is back.
    fn bring_reminders(&mut self, settings: &Settings, connected: bool, present: Option<&str>) {
        let t = LocalTime::now();
        let due: Vec<Reminder> = settings
            .reminders
            .iter()
            .filter(|r| r.came_due(t.hour, t.minute, t.weekday, REMINDER_GRACE_MINUTES))
            .filter(|r| self.reminded.get(&reminder_key(r)) != Some(&t.date()))
            .cloned()
            .collect();
        for r in due {
            self.reminded.insert(reminder_key(&r), t.date());
            self.remind(&r, settings.lcd_slot);
        }
        if connected && present == Some("usb") && screen_marker().exists() {
            let slot = settings.lcd_slot;
            let _ = std::thread::Builder::new()
                .name("ak980-screen".into())
                .spawn(move || restore_screen(slot));
        }
    }

    /// Switches to the profiles that profile keys asked for since the last turn.
    fn take_profile_requests(&mut self, cfg: &mut Option<Config>) {
        let requests = std::mem::take(&mut *self.profile_requests.lock().unwrap());
        if !requests.is_empty()
            && let Some(mut c) = cfg.take()
        {
            for request in requests {
                if let Some(name) = requested_profile(&c, &request) {
                    info!("profile key: {name}");
                    self.switch_to(&mut c, &name);
                }
            }
            *cfg = Some(c);
        }
    }
}

/// What one turn of the agent's loop reads, to compare with what the turn before saw.
struct Now {
    /// How the keyboard is reachable: "usb", "2.4g" or not at all.
    present: Option<&'static str>,
    /// The wall clock less the time since the agent started: it moves only when the system time
    /// is set or the computer slept.
    wall: f64,
    zone: (i64, String),
    day: (i32, u8, u8),
    at: Instant,
}

impl Now {
    fn read(base: Instant) -> Self {
        let present = if WiredKeyboard::find().is_some() {
            Some("usb")
        } else if Dongle::find().is_some() {
            Some("2.4g")
        } else {
            None
        };
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            present,
            wall: since_epoch.as_secs_f64() - base.elapsed().as_secs_f64(),
            zone: crate::time::zone(),
            day: LocalTime::now().date(),
            at: Instant::now(),
        }
    }
}

/// What the agent's loop keeps from one turn to the next.
struct Watch {
    present: Option<&'static str>,
    /// How the keyboard answered over 2.4 GHz at the last check (the kinds of `record_link`).
    link_state: Option<String>,
    next_link_check: Instant,
    last_sync: Option<Instant>,
    /// When to try again a clock sync that did not reach the keyboard.
    retry_at: Option<Instant>,
    wall_ref: f64,
    zone: (i64, String),
    day: (i32, u8, u8),
    next_switch: Instant,
}

impl Watch {
    /// Nothing connected yet, so the keyboard's first turn counts as it connecting.
    fn new(now: &Now) -> Self {
        Self {
            present: None,
            link_state: None,
            next_link_check: now.at,
            last_sync: None,
            retry_at: None,
            wall_ref: now.wall,
            zone: now.zone.clone(),
            day: now.day,
            next_switch: now.at,
        }
    }

    /// Every reason there is now to set the clock, not only the first: a zone change while asleep
    /// or unplugged must not be lost to the wake or the reconnect that comes with it, which the
    /// setting may wait on, and a periodic tick must not hide a sync that is due again. While the
    /// keyboard is not there, nothing counts and nothing is taken as seen.
    fn clock_causes(&mut self, now: &Now, interval: Duration) -> Vec<ClockCause> {
        let mut causes = vec![];
        if now.present.is_none() {
            return causes;
        }
        if now.present != self.present {
            causes.push(ClockCause::Connected);
        }
        if (now.wall - self.wall_ref).abs() > 2.0 {
            causes.push(ClockCause::TimeJump);
        }
        if now.zone != self.zone {
            causes.push(ClockCause::ZoneChanged);
        }
        if now.day != self.day {
            causes.push(ClockCause::NewDay);
        }
        if self.retry_at.is_some_and(|t| now.at >= t) {
            causes.push(ClockCause::Retry);
        }
        if self.last_sync.is_some_and(|t| now.at.duration_since(t) > interval) {
            causes.push(ClockCause::Periodic);
        }
        if !causes.is_empty() {
            // Seen, whether or not the setting lets it set the clock
            self.wall_ref = now.wall;
            self.zone = now.zone.clone();
            self.day = now.day;
        }
        causes
    }
}

/// Keeps the battery record: a new `level` read over 2.4 GHz, and whether the keyboard went onto
/// the cable in wired mode, where it charges without telling its level.
fn learn_battery(level: Option<u8>, on_cable: Option<bool>) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let log = paths::battery_log();
    if let Some(level) = level
        && let Err(e) = battery::record(&log, now, level)
    {
        warn!("cannot keep the battery record: {e}");
    }
    let path = paths::battery_measurements();
    let mut m = battery::Measurements::load(&path);
    let history = battery::read(&log);
    let mut changed = m.learn(&history);
    match on_cable {
        Some(true) => {
            m.cable_since = history.last().map(|(_, l)| (now, *l));
            changed = true;
        }
        Some(false) if m.cable_since.is_some() => {
            m.cable_since = None;
            changed = true;
        }
        _ => {}
    }
    if changed && let Err(e) = m.save(&path) {
        warn!("cannot keep the battery measurements: {e}");
    }
}

/// A system agent that its service manager started as root keeps only what it needs: the `input`
/// group, which the access rule opens the keyboard to, as the user `nobody`. dinit and s6 start it
/// as root; systemd, OpenRC and runit already start it without root.
fn drop_root() -> Result<(), String> {
    // SAFETY: plain libc calls; the group and user entries are read before anything else runs
    unsafe {
        if libc::geteuid() != 0 {
            return Ok(());
        }
        let group = libc::getgrnam(c"input".as_ptr());
        if group.is_null() {
            return Err("there is no group called input".into());
        }
        let gid = (*group).gr_gid;
        let user = libc::getpwnam(c"nobody".as_ptr());
        let uid = if user.is_null() { 65534 } else { (*user).pw_uid };
        if libc::setgroups(1, &gid) != 0 || libc::setgid(gid) != 0 || libc::setuid(uid) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if libc::setuid(0) == 0 {
            return Err("root could be taken back".into());
        }
    }
    Ok(())
}

pub fn run(system: bool, interval: Option<u32>, once: bool) -> i32 {
    init_logging();
    if system && let Err(e) = drop_root() {
        warn!("the system agent does not run as root, and cannot leave root: {e}");
        return 1;
    }
    Agent::new(system, interval).run(once)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::config::{Profile, Rule};

    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ak980-agent-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reasons_to_set_the_clock_wait_for_the_keyboard() {
        use ClockCause::*;
        let t0 = Instant::now();
        let hour = Duration::from_secs(3600);
        let now = |present, wall, zone, day, at| Now {
            present,
            wall,
            zone: (zone, "EET".to_string()),
            day: (2026, 11, day),
            at,
        };
        let mut w = Watch::new(&now(None, 0.0, 7200, 4, t0));
        assert_eq!(w.clock_causes(&now(Some("usb"), 0.0, 7200, 4, t0), hour), [Connected]);
        w.present = Some("usb"); // as note_connection leaves it
        // Unplugged overnight while the clocks go back an hour: nothing yet, and nothing forgotten
        assert!(w.clock_causes(&now(None, 600.0, 3600, 5, t0), hour).is_empty());
        w.present = None;
        let back = w.clock_causes(&now(Some("2.4g"), 600.0, 3600, 5, t0), hour);
        assert_eq!(back, [Connected, TimeJump, ZoneChanged, NewDay]);
        w.present = Some("2.4g");
        let later = t0 + Duration::from_secs(3);
        assert!(w.clock_causes(&now(Some("2.4g"), 600.5, 3600, 5, later), hour).is_empty());
        // A sync that did not get through is tried again, and the hourly one comes too
        (w.retry_at, w.last_sync) = (Some(t0 + Duration::from_secs(30)), Some(t0));
        let two_hours = t0 + 2 * hour;
        assert_eq!(
            w.clock_causes(&now(Some("2.4g"), 600.0, 3600, 5, two_hours), hour),
            [Retry, Periodic]
        );
    }

    #[test]
    fn profile_keys_pick_the_next_or_a_named_profile() {
        let dir = temp_dir("profile-keys");
        let mut c = Config::load_from(&dir.join("c.json"));
        let main = c.active.clone();
        c.add(Profile::named("Game"));
        c.add(Profile::named("Work"));
        assert_eq!(requested_profile(&c, PROFILE_NEXT).as_deref(), Some("Game"));
        c.active = "Work".into();
        assert_eq!(
            requested_profile(&c, PROFILE_NEXT),
            Some(main),
            "after the last comes the first"
        );
        assert_eq!(requested_profile(&c, &format!("{PROFILE_USE}Game")).as_deref(), Some("Game"));
        assert_eq!(requested_profile(&c, &format!("{PROFILE_USE}Gone")), None);
        assert_eq!(requested_profile(&c, "steam"), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn auto_switch_follows_the_program() {
        let dir = temp_dir("switch");
        let mut c = Config::load_from(&dir.join("c.json")); // saves go to this temporary file
        let main = c.active.clone();
        c.add(Profile::named("Game"));
        c.add(Profile::named("Work"));
        c.settings.auto_switch = true;
        c.settings.rules = vec![Rule { process: "cs2".into(), profile: "Game".into() }];
        let mut a = Agent::new(false, None);
        a.drive_device = false; // never reaches a keyboard
        let none = HashSet::new();
        let cs2: HashSet<String> = ["cs2".to_string()].into();

        a.auto_switch(&mut c, Some(&none));
        assert_eq!(c.active, main, "nothing runs, nothing changes");
        a.auto_switch(&mut c, Some(&cs2));
        assert_eq!(c.active, "Game");
        a.auto_switch(&mut c, Some(&cs2));
        a.auto_switch(&mut c, Some(&none));
        assert_eq!(c.active, main, "the profile from before comes back");
        c.active = "Work".into(); // picked by hand
        a.auto_switch(&mut c, Some(&none));
        assert_eq!(c.active, "Work");
        a.auto_switch(&mut c, Some(&cs2));
        c.active = main.clone(); // the user leaves the game's profile while it runs
        a.auto_switch(&mut c, Some(&cs2));
        assert_eq!(c.active, main, "it is not forced back");
        a.auto_switch(&mut c, Some(&none));
        assert_eq!(c.active, main, "nor replaced when the game exits");
        c.settings.default_profile = "Work".into();
        a.auto_switch(&mut c, Some(&cs2));
        a.auto_switch(&mut c, Some(&none));
        assert_eq!(c.active, "Work", "an explicit profile for after the program exits");
        let _ = fs::remove_dir_all(dir);
    }
}
