//! The 2.4 GHz link: its record in `link.log`, what to tell the user after a check, and keeping
//! the dongle's vendor interfaces polled.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use log::{debug, info, warn};

use crate::device::{DONGLE_BATTERY, DONGLE_CLOCK, DONGLE_PID, Dongle, VENDOR_ID};
use crate::hid::enumerate;
use crate::i18n::tr;
use crate::paths;
use crate::time::LocalTime;
use crate::tr;

use super::notice::Notice;
use super::{POLL_SECONDS, wait};

/// The dongle's vendor interfaces: 3 (usage page FF60, battery and clock) and 4 (FF59).
pub const DONGLE_VENDOR_INTERFACES: [i32; 2] = [3, 4];
/// How often the agent asks the keyboard for its battery over 2.4 GHz; the stock software polls too.
pub const LINK_CHECK_SECONDS: u64 = 60;
/// The link log keeps about this much; the older half moves to `link.log.1`.
const LINK_LOG_MAX: u64 = 256 * 1024;

// ------------------------------------------------------------ the 2.4 GHz link record

/// Appends a line to the link log (user agent only), a record that outlives the service's log buffer.
pub fn link_event(message: &str) {
    info!("{message}");
    append_link_line(&paths::link_log(), message);
}

fn append_link_line(path: &Path, message: &str) {
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        if path.metadata().is_ok_and(|m| m.len() > LINK_LOG_MAX) {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            fs::rename(path, old)?;
        }
        let mut f = fs::OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(f, "{} {message}", LocalTime::now().stamp())
    };
    let _ = write();
}

/// What a battery request over the dongle showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkAnswer {
    /// The keyboard answered with its battery level.
    Level(u8),
    /// The dongle took the request, the keyboard stayed silent: the radio link.
    Silent,
    /// The dongle did not take the request: the dongle itself (or USB).
    Unsent(String),
}

pub(super) fn ask_battery() -> LinkAnswer {
    let Some(info) = Dongle::find() else { return LinkAnswer::Silent };
    match Dongle::open_found(&info).and_then(|mut d| d.read_battery()) {
        Ok(Some(level)) => LinkAnswer::Level(level),
        Ok(None) => LinkAnswer::Silent,
        Err(e) => LinkAnswer::Unsent(e.to_string()),
    }
}

/// Writes the answer to `log` when its kind differs from the last one; returns the new kind.
///
/// Three ways a dropout can look: the write itself fails (the dongle stopped answering USB), the
/// dongle takes the request but the keyboard stays silent (the radio link), or the keyboard keeps
/// answering while keys do not arrive (the PC side).
pub fn record_link(last: Option<&str>, answer: &LinkAnswer, log: &Path) -> String {
    let (state, message) = match answer {
        LinkAnswer::Level(level) => {
            ("answers", format!("2.4 GHz: the keyboard answers, battery {level}%"))
        }
        LinkAnswer::Silent => {
            ("silent", "2.4 GHz: the dongle took the request, the keyboard did not answer".into())
        }
        LinkAnswer::Unsent(e) => {
            ("unsent", format!("2.4 GHz: the dongle did not take the request ({e})"))
        }
    };
    if last != Some(state) {
        info!("{message}");
        append_link_line(log, &message);
    }
    state.to_string()
}

/// What to tell the user after a link check, if anything: the keyboard stopped answering over
/// 2.4 GHz, or its battery got low. `alerted` remembers the last battery warning (20 or 10 %), so
/// each one comes once per discharge; charging past 30 % clears it.
pub fn link_notice(
    last: Option<&str>,
    now: &str,
    answer: &LinkAnswer,
    alerted: &mut Option<u8>,
) -> Option<Notice> {
    if last == Some("answers") && now != "answers" {
        return Some(Notice {
            summary: tr("The keyboard stopped answering over 2.4 GHz"),
            body: tr(
                "If keys stop arriving, press Reconnect on the Device page or run `ak980 reconnect`.",
            ),
            urgent: false,
        });
    }
    let LinkAnswer::Level(level) = answer else { return None };
    let level = *level;
    if level >= 30 {
        *alerted = None;
        return None;
    }
    let step = if level <= 10 {
        10
    } else if level <= 20 {
        20
    } else {
        return None;
    };
    if alerted.is_some_and(|a| a <= step) {
        return None;
    }
    *alerted = Some(step);
    Some(Notice {
        summary: tr!("Keyboard battery at {level}%", level = level),
        body: tr("Connect the cable to charge it; it keeps working while it charges."),
        urgent: step == 10,
    })
}

// ------------------------------------------------------------ keeping the dongle polled

/// Keeps the dongle's vendor interfaces open, so that Linux keeps polling them.
///
/// Linux reads a HID interface's interrupt endpoint only while a program has it open; Windows and
/// macOS always do. Wireless receivers with a vendor interface next to the keyboard can stop
/// answering on every interface once a report waits unread there (the kernel fixes that per device
/// with HID_QUIRK_ALWAYS_POLL; the Cooler Master dongle got it in 2025). The same dongle as the
/// AK980's (0c45:fefe) loses its keyboard under Linux but not under macOS. Nothing is sent; any
/// report the dongle sends without being asked is logged, because it shows what wakes it up.
pub struct DonglePoller {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DonglePoller {
    /// `record`: write unsolicited reports to the link log.
    pub fn start(record: bool) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("ak980-dongle-poller".into())
            .spawn(move || poll_dongle(record, &flag))
            .ok();
        Self { stop, thread }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for DonglePoller {
    fn drop(&mut self) {
        self.stop();
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

fn poll_dongle(record: bool, stop: &AtomicBool) {
    let mut fds: HashMap<String, OwnedFd> = HashMap::new();
    let mut rescan_at = Instant::now();
    let mut buf = [0u8; 128];
    while !stop.load(Ordering::Relaxed) {
        if Instant::now() >= rescan_at {
            rescan_at = Instant::now() + Duration::from_secs(POLL_SECONDS);
            for info in enumerate(Some(VENDOR_ID), Some(DONGLE_PID)) {
                if !DONGLE_VENDOR_INTERFACES.contains(&info.interface)
                    || fds.contains_key(&info.path)
                {
                    continue;
                }
                let file = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                    .open(&info.path);
                match file {
                    Ok(f) => {
                        info!("keeping {} (dongle interface {}) polled", info.path, info.interface);
                        fds.insert(info.path, OwnedFd::from(f));
                    }
                    Err(e) => warn!(
                        "cannot keep {} (dongle interface {}) open: {e}",
                        info.path, info.interface
                    ),
                }
            }
        }
        if fds.is_empty() {
            wait(stop, Duration::from_secs(POLL_SECONDS));
            continue;
        }
        let paths: Vec<String> = fds.keys().cloned().collect();
        let mut polls: Vec<libc::pollfd> = paths
            .iter()
            .map(|p| libc::pollfd { fd: fds[p].as_raw_fd(), events: libc::POLLIN, revents: 0 })
            .collect();
        // SAFETY: polls is a valid array of pollfd for the duration of the call
        if unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, 1000) } <= 0 {
            continue;
        }
        for (path, p) in paths.iter().zip(&polls) {
            if p.revents == 0 {
                continue;
            }
            // SAFETY: reads into our own buffer of the given length
            let n = unsafe { libc::read(p.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n > 0 {
                let data = &buf[..n as usize];
                // Replies to the battery (20) and clock (0C) requests reach every open node
                if data[0] == DONGLE_BATTERY[0] || data[0] == DONGLE_CLOCK[0] {
                    debug!("dongle {path} sent {}", hex(data));
                } else if record {
                    link_event(&format!("dongle {path} sent {}", hex(data)));
                } else {
                    info!("dongle {path} sent {}", hex(data));
                }
            } else if n == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EAGAIN)
            {
                info!("dongle interface {path} closed"); // unplugged
                fds.remove(path);
            }
        }
    }
    for path in fds.keys() {
        info!("dongle interface {path} closed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ak980-agent-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn notices_come_once_per_event() {
        let mut alerted = None;
        let n = |last: Option<&str>, now: &str, a: LinkAnswer, al: &mut Option<u8>| {
            link_notice(last, now, &a, al)
        };
        // losing the keyboard after it answered
        assert!(n(Some("answers"), "silent", LinkAnswer::Silent, &mut alerted).is_some());
        assert!(
            n(Some("silent"), "silent", LinkAnswer::Silent, &mut alerted).is_none(),
            "said once"
        );
        assert!(
            n(None, "silent", LinkAnswer::Silent, &mut alerted).is_none(),
            "not right after a switch"
        );
        // the battery: 20 %, then 10 % (urgent), each once, and again after a charge
        assert!(n(Some("answers"), "answers", LinkAnswer::Level(50), &mut alerted).is_none());
        let low = n(Some("answers"), "answers", LinkAnswer::Level(19), &mut alerted).unwrap();
        assert!(!low.urgent && low.summary.contains("19"));
        assert!(n(Some("answers"), "answers", LinkAnswer::Level(18), &mut alerted).is_none());
        assert!(n(Some("answers"), "answers", LinkAnswer::Level(9), &mut alerted).unwrap().urgent);
        assert!(n(Some("answers"), "answers", LinkAnswer::Level(8), &mut alerted).is_none());
        assert!(n(Some("answers"), "answers", LinkAnswer::Level(80), &mut alerted).is_none());
        assert!(
            n(Some("answers"), "answers", LinkAnswer::Level(20), &mut alerted).is_some(),
            "after charging"
        );
    }

    #[test]
    fn link_log_records_changes_only() {
        let dir = temp_dir("link");
        let log = dir.join("link.log");
        let answers = [
            LinkAnswer::Level(80),
            LinkAnswer::Level(79),
            LinkAnswer::Silent,
            LinkAnswer::Silent,
            LinkAnswer::Unsent("Connection timed out (os error 110)".into()),
            LinkAnswer::Level(81),
        ];
        let mut state: Option<String> = None;
        for a in &answers {
            state = Some(record_link(state.as_deref(), a, &log));
        }
        let text = fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = text.lines().map(|l| l.splitn(3, ' ').nth(2).unwrap()).collect();
        assert_eq!(
            lines,
            [
                "2.4 GHz: the keyboard answers, battery 80%",
                "2.4 GHz: the dongle took the request, the keyboard did not answer",
                "2.4 GHz: the dongle did not take the request (Connection timed out (os error 110))",
                "2.4 GHz: the keyboard answers, battery 81%",
            ]
        );
        let _ = fs::remove_dir_all(dir);
    }
}
