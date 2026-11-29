//! The keyboard and its link: status, battery, clock, access, the 2.4 GHz record, reconnecting.

use clap::ArgMatches;

use ak980_core::config::Config;
use ak980_core::device::{self, AnyKeyboard, Dongle, Link, WiredKeyboard};
use ak980_core::i18n::tr;
use ak980_core::profiles::{self, ALL_PARTS};
use ak980_core::{Error, Result, battery, paths, permissions, process, runtime, tr};

use crate::say;

/// What `ak980 status` reports, gathered once for every output format.
struct StatusReport {
    link: Option<Link>,
    access: Option<bool>,
    /// The charge: read now over 2.4 GHz, or the agent's last reading.
    battery: Option<u8>,
    battery_live: bool,
    estimate: Option<battery::Estimate>,
    /// Battery measurements are on: the estimate is shown.
    insights: bool,
    profile: String,
    agent: bool,
}

fn status_report(cfg: &Config) -> StatusReport {
    let link = device::connection_state();
    let live = (link == Some(Link::Dongle)).then(Dongle::find).flatten().and_then(|info| {
        Dongle::open_found(&info).and_then(|mut d| d.read_battery()).ok().flatten()
    });
    let history = battery::read(&paths::battery_log());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    StatusReport {
        link,
        access: permissions::accessible(),
        battery: live.or_else(|| history.last().map(|(_, l)| *l)),
        battery_live: live.is_some(),
        estimate: link.and_then(|l| {
            battery::Measurements::load(&paths::battery_measurements()).estimate(
                &history,
                l == Link::Usb,
                now,
            )
        }),
        insights: cfg.settings.battery_insights,
        profile: cfg.active.clone(),
        agent: runtime::agent_running(),
    }
}

fn status_lines(r: &StatusReport) -> Vec<String> {
    let link = match r.link {
        Some(Link::Usb) => tr("USB cable"),
        Some(Link::Dongle) => tr("2.4 GHz dongle"),
        None => tr("not found"),
    };
    let mut lines = vec![tr!("Connection: {state}", state = link)];
    if r.access == Some(false) {
        lines.push(tr("Access: no permission — run `ak980 setup`"));
    }
    let estimate = r.estimate.filter(|_| r.insights);
    match (r.battery, r.link, estimate) {
        // On the cable in wired mode only the measured charging can tell
        (_, Some(Link::Usb), Some(e)) => {
            lines.push(tr!("Battery: {level}", level = battery::describe(&e)))
        }
        (Some(level), _, e) => {
            let mut text = format!("{level}%");
            if !r.battery_live {
                text = tr!("{level} at the last check", level = text);
            }
            if let Some(e) = e {
                text = format!("{text}, {}", battery::describe(&e));
            }
            lines.push(tr!("Battery: {level}", level = text));
        }
        (None, Some(Link::Dongle), _) => lines.push(tr!(
            "Battery: {level}",
            level = tr("no answer (is the keyboard in 2.4 GHz mode and awake?)")
        )),
        _ => {}
    }
    lines.push(tr!("Active profile: {name}", name = r.profile));
    let agent = if r.agent { tr("running") } else { tr("not running") };
    lines.push(tr!("Background agent: {state}", state = agent));
    lines
}

pub(crate) fn cmd_status(m: &ArgMatches, cfg: &Config) -> Result<()> {
    let r = status_report(cfg);
    let link = match r.link {
        Some(Link::Usb) => Some("usb"),
        Some(Link::Dongle) => Some("2.4g"),
        None => None,
    };
    if m.get_flag("json") {
        let round = |h: f32| (h * 10.0).round() / 10.0;
        let estimate = match r.estimate {
            Some(battery::Estimate::Lasts(h)) => {
                serde_json::json!({"state": "lasts", "hours": round(h)})
            }
            Some(battery::Estimate::Charging { hours, level }) => {
                serde_json::json!({"state": "charging", "hours": round(hours), "level": level})
            }
            Some(battery::Estimate::Full) => serde_json::json!({"state": "full"}),
            None => serde_json::Value::Null,
        };
        let json = serde_json::json!({
            "link": link, "access": r.access, "battery": r.battery, "battery_live": r.battery_live,
            "estimate": estimate, "profile": r.profile, "agent": r.agent,
        });
        say(json.to_string());
    } else if m.get_flag("waybar") {
        let text = match (r.link, r.battery) {
            (Some(Link::Dongle), Some(level)) => format!("{level}%"),
            (Some(Link::Usb), _) => "USB".to_string(),
            (Some(Link::Dongle), None) => "2.4G".to_string(),
            (None, _) => String::new(),
        };
        let mut class = vec![link.unwrap_or("absent").replace('.', "")];
        if r.link == Some(Link::Dongle) && r.battery.is_some_and(|l| l <= 20) {
            class.push("low".into());
        }
        let json = serde_json::json!({
            "text": text, "tooltip": status_lines(&r).join("\n"), "class": class,
            "percentage": r.battery.filter(|_| r.link == Some(Link::Dongle)),
        });
        say(json.to_string());
    } else {
        for line in status_lines(&r) {
            say(line);
        }
    }
    Ok(())
}

fn local_date(secs: u64) -> String {
    let (y, m, d) = ak980_core::time::LocalTime::from_unix(secs as i64).date();
    format!("{y}-{m:02}-{d:02}")
}

pub(crate) fn cmd_battery(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let path = paths::battery_measurements();
    if m.get_flag("reset") {
        battery::Measurements::started_over(battery::now()).save(&path)?;
        say(tr(
            "The measured cycles are forgotten; the agent measures again from the readings to come.",
        ));
        return Ok(());
    }
    if let Some(on) = m.get_one::<bool>("show") {
        cfg.settings.battery_insights = *on;
        cfg.save()?;
    }
    let history = battery::read(&paths::battery_log());
    let meas = battery::Measurements::load(&path);
    match history.first() {
        Some((t, _)) => say(tr!(
            "Readings: {count} changes since {date}",
            count = history.len(),
            date = local_date(*t)
        )),
        None => say(tr(
            "No readings yet: the background agent reads the battery every minute in 2.4 GHz mode.",
        )),
    }
    match (meas.full_charge_hours(), meas.discharges.last()) {
        (Some(h), Some(last)) => say(tr!(
            "A full charge lasts about {time} (measurements: {count}, the last on {date})",
            time = battery::duration(h),
            count = meas.discharges.len(),
            date = local_date(last.end)
        )),
        _ => say(tr(
            "How long a charge lasts: not measured yet. Use the keyboard over 2.4 GHz from 90 % or more down to 20 % or less.",
        )),
    }
    match meas.charging_hours() {
        Some(h) => {
            say(tr!("Charging from empty to full takes about {time}", time = battery::duration(h)))
        }
        None => say(tr(
            "Charging time: not measured yet. Charge it from 20 % or less to full while it stays in 2.4 GHz mode, so it can tell its level.",
        )),
    }
    if let Some((share, cycles)) = meas.condition() {
        say(tr!(
            "Condition: a charge lasts about {share} of the first measured one (measured cycles: {cycles})",
            share = format!("{}%", (share * 100.0).round()),
            cycles = cycles
        ));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if let Some(e) =
        device::connection_state().and_then(|l| meas.estimate(&history, l == Link::Usb, now))
    {
        say(tr!("Now: {estimate}", estimate = battery::describe(&e)));
    }
    if !cfg.settings.battery_insights {
        say(tr("The window and `ak980 status` show the estimates with `ak980 battery --show on`."));
    }
    Ok(())
}

pub(crate) fn cmd_list() {
    for d in ak980_core::hid::enumerate(Some(device::VENDOR_ID), None) {
        say(d.to_string());
    }
}

pub(crate) fn cmd_time(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    if let Some(policy) = m.get_one::<String>("auto") {
        cfg.settings.clock_sync.clone_from(policy);
        cfg.settings.clock_auto = policy != "manual";
        cfg.save()?;
        say(tr!("The agent sets the clock: {policy}", policy = policy));
        return Ok(());
    }
    let slot = m.get_one::<u8>("slot").copied().unwrap_or(cfg.settings.clock_slot);
    let mut kb = AnyKeyboard::open()?;
    if !kb.sync_clock(None, slot)? {
        return Err(Error::NotConnected(tr(
            "The keyboard did not answer through the dongle (is it in 2.4 GHz mode?)",
        )));
    }
    say(tr("Clock synced."));
    Ok(())
}

pub(crate) fn cmd_setup(m: &ArgMatches) -> Result<()> {
    if permissions::accessible() == Some(true)
        && !permissions::rule_outdated()
        && !m.get_flag("force")
    {
        say(tr("The keyboard is already accessible."));
        return Ok(());
    }
    permissions::install_rule()?;
    say(tr("Access rule installed. If the keyboard still is not accessible, reconnect it."));
    Ok(())
}

pub(crate) fn cmd_apply(cfg: &Config) -> Result<()> {
    let mut kb = WiredKeyboard::open()?;
    profiles::apply_profile(&mut kb, cfg.profile(), &ALL_PARTS, &mut |s| say(format!("… {s}")))?;
    kb.sync_clock(None, cfg.settings.clock_slot)?;
    say(tr("Done."));
    Ok(())
}

pub(crate) fn cmd_link(m: &ArgMatches) -> Result<()> {
    let n = m.get_one::<usize>("lines").copied().unwrap_or(20);
    let path = paths::link_log();
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(n)..] {
                say(line);
            }
        }
        Err(_) => say(tr!(
            "Nothing recorded yet: {path} appears once the agent has seen the keyboard.",
            path = path.display()
        )),
    }
    Ok(())
}

pub(crate) fn cmd_reconnect() -> Result<()> {
    let dir = device::receiver_usb_dir()
        .ok_or_else(|| Error::NotConnected(tr("AK980 2.4 GHz dongle not found")))?;
    process::run_as_root(&device::reconnect_script(&dir))?;
    say(tr("The receiver was reconnected. Give the keyboard a few seconds to find it again."));
    Ok(())
}
