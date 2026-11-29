//! When the agent sets the keyboard's clock, and setting it over whichever link is there.

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::debug;

use crate::Result;
use crate::device::{Dongle, WiredKeyboard};
use crate::paths;

// ------------------------------------------------------------ when to set the clock

/// What made the agent think of setting the keyboard's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockCause {
    Connected,
    /// The system time jumped, or the computer woke from sleep.
    TimeJump,
    ZoneChanged,
    NewDay,
    Periodic,
    /// A sync that was due did not reach the keyboard.
    Retry,
}

impl ClockCause {
    pub(super) fn text(self, link: Option<&str>) -> String {
        match self {
            Self::Connected => format!("connected ({})", link.unwrap_or_default()),
            Self::TimeJump => "system time changed or resumed from sleep".into(),
            Self::ZoneChanged => "time zone changed".into(),
            Self::NewDay => "new day".into(),
            Self::Periodic => "periodic".into(),
            Self::Retry => "retry".into(),
        }
    }
}

/// Whether to set the clock now, by the `clock_sync` setting. On the AK980 V2 every setting of the
/// clock also switches the screen to its clock page, so only "hourly" sets it on every occasion;
/// "daily" and "weekly" wait that long since the last time (restarts in between do not count) and
/// follow a change of time zone at once; "manual" leaves it to the user.
pub fn clock_due(policy: &str, cause: ClockCause, since_last: Option<Duration>) -> bool {
    let wait = match policy {
        "manual" => return false,
        // A little less than a day and a week, so that the computer started a bit earlier than
        // yesterday still sets it
        "daily" => Duration::from_secs(20 * 3600),
        "weekly" => Duration::from_secs(6 * 24 * 3600 + 20 * 3600),
        _ => return true,
    };
    match cause {
        ClockCause::ZoneChanged | ClockCause::Retry => true,
        ClockCause::Periodic => false,
        _ => since_last.is_none_or(|d| d >= wait),
    }
}

/// The first of `causes` that makes setting the clock due, if any does.
pub fn first_due(
    causes: &[ClockCause],
    policy: &str,
    since_last: Option<Duration>,
) -> Option<ClockCause> {
    causes.iter().copied().find(|c| clock_due(policy, *c, since_last))
}

/// Whether some user's agent runs (`ak980 agent` without `--system`). The system service leaves the
/// clock to it then: the user's agent knows how often the user wants it set, the system one runs
/// as nobody and keeps no record, so it would set it on every connection.
pub(super) fn user_agent_running() -> bool {
    let me = std::process::id().to_string();
    let Ok(procs) = fs::read_dir("/proc") else { return false };
    procs.filter_map(|e| e.ok()).filter(|e| e.file_name() != me.as_str()).any(|e| {
        let Ok(cmdline) = fs::read(e.path().join("cmdline")) else { return false };
        let args: Vec<&[u8]> = cmdline.split(|b| *b == 0).filter(|a| !a.is_empty()).collect();
        args.first().is_some_and(|a| a.ends_with(b"/ak980") || *a == b"ak980")
            && args.get(1).is_some_and(|a| *a == b"agent" || *a == b"daemon")
            && !args.iter().any(|a| *a == b"--system")
    })
}

/// How long ago the agent last set the clock, from its record.
pub(super) fn clock_synced_ago() -> Option<Duration> {
    let secs: u64 = fs::read_to_string(paths::clock_record()).ok()?.trim().parse().ok()?;
    SystemTime::now().duration_since(UNIX_EPOCH + Duration::from_secs(secs)).ok()
}

pub(super) fn record_clock_sync() {
    let path = paths::clock_record();
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let _ = path.parent().map(fs::create_dir_all);
    if let Err(e) = fs::write(&path, format!("{secs}\n")) {
        debug!("cannot record the clock sync in {}: {e}", path.display());
    }
}

/// Sets the clock over whatever link is there. Returns "USB", "2.4G" or None.
pub fn sync_clock_once(slot: u8) -> Result<Option<&'static str>> {
    if let Some((cmd, lcd)) = WiredKeyboard::find() {
        let mut kb = WiredKeyboard::open_found(&cmd, lcd.as_ref())?;
        kb.sync_clock(None, slot)?;
        return Ok(Some("USB"));
    }
    if let Some(info) = Dongle::find() {
        let mut d = Dongle::open_found(&info)?;
        if d.sync_clock(None, slot)? {
            return Ok(Some("2.4G"));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_is_set_as_often_as_the_setting_says() {
        let (hour, day) = (Duration::from_secs(3600), Duration::from_secs(24 * 3600));
        use ClockCause::*;
        assert!(clock_due("hourly", Connected, Some(hour)));
        assert!(clock_due("hourly", Periodic, Some(hour)));
        assert!(!clock_due("manual", ZoneChanged, None), "manual never does it on its own");
        // daily: once a day, whatever restarts in between; a new zone at once
        assert!(clock_due("daily", Connected, None), "never set before");
        assert!(
            !clock_due("daily", Connected, Some(3 * hour)),
            "set this morning, the computer restarted"
        );
        assert!(clock_due("daily", Connected, Some(day)));
        assert!(!clock_due("daily", Periodic, Some(2 * day)), "not in the middle of the day");
        assert!(clock_due("daily", ZoneChanged, Some(hour)));
        assert!(clock_due("daily", Retry, Some(hour)));
        // weekly
        assert!(!clock_due("weekly", NewDay, Some(3 * day)));
        assert!(clock_due("weekly", Connected, Some(7 * day)));
        assert!(clock_due("weekly", TimeJump, None));
    }

    #[test]
    fn a_due_cause_is_not_lost_to_another_one_at_the_same_time() {
        let day = Duration::from_secs(24 * 3600);
        use ClockCause::*;
        // Woken after the clocks went back an hour: the wake waits for the week, the zone does not
        assert_eq!(
            first_due(&[TimeJump, ZoneChanged, NewDay], "weekly", Some(day)),
            Some(ZoneChanged)
        );
        // Plugged in after the zone changed
        assert_eq!(first_due(&[Connected, ZoneChanged], "daily", Some(day / 4)), Some(ZoneChanged));
        // A failed sync is tried again while the hourly tick keeps coming
        assert_eq!(first_due(&[Retry, Periodic], "weekly", Some(day)), Some(Retry));
        assert_eq!(first_due(&[Periodic], "weekly", Some(day)), None);
        assert_eq!(first_due(&[Connected, TimeJump], "weekly", Some(day)), None);
    }
}
