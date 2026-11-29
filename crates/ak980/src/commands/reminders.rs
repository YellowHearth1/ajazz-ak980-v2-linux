//! Reminders.

use clap::ArgMatches;

use ak980_core::config::{self, Config};
use ak980_core::device::WiredKeyboard;
use ak980_core::i18n::tr;
use ak980_core::{Error, Result, tr};

use crate::cli::html;
use crate::say;

pub(crate) fn cmd_remind(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let (action, sub) = m.subcommand().expect("required");
    match action {
        "add" => {
            let mut r = config::Reminder {
                time: sub.get_one::<String>("time").expect("required").clone(),
                text: sub
                    .get_many::<String>("text")
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" "),
                screen: sub.get_flag("screen"),
                ..config::Reminder::default()
            };
            let Some((h, mi)) = r.hour_minute() else {
                return Err(Error::invalid(tr!(
                    "Not a time of day: {time} (write it as HH:MM)",
                    time = r.time
                )));
            };
            r.time = format!("{h:02}:{mi:02}");
            if let Some(n) = sub.get_one::<u32>("minutes") {
                r.minutes = *n;
            }
            if let Some(e) = sub.get_one::<String>("effect") {
                r.effect.clone_from(e);
            }
            if let Some(c) = sub.get_one::<[u8; 3]>("color") {
                r.color = *c;
            }
            if let Some(days) = sub.get_one::<Vec<u8>>("days") {
                r.days.clone_from(days);
            }
            cfg.settings.reminders.push(r);
            cfg.settings.reminders.sort_by(|a, b| a.time.cmp(&b.time));
            cfg.save()?;
            say(tr("Reminder added. The background agent brings it while it runs."));
        }
        "rm" => {
            let i = *sub.get_one::<usize>("index").expect("required");
            if i >= cfg.settings.reminders.len() {
                return Err(Error::invalid(tr!(
                    "There is no reminder {n} (see `ak980 remind list`)",
                    n = i
                )));
            }
            cfg.settings.reminders.remove(i);
            cfg.save()?;
        }
        "try" => {
            let effect = sub.get_one::<String>("effect").expect("default");
            let color = sub
                .get_one::<[u8; 3]>("color")
                .copied()
                .unwrap_or(config::Reminder::default().color);
            let mut kb = WiredKeyboard::open()?;
            let played = ak980_core::engine::play_attention(
                &mut kb,
                effect,
                color,
                std::time::Duration::from_secs(6),
            );
            ak980_core::profiles::apply_lighting(&mut kb, cfg.profile())?;
            played?;
        }
        _ => {
            for (i, r) in cfg.settings.reminders.iter().enumerate() {
                let days = if r.days.is_empty() {
                    tr("every day")
                } else {
                    r.days.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",")
                };
                let screen =
                    if r.screen { format!(", {}", tr("on the screen too")) } else { String::new() };
                say(format!(
                    "{i:2}  {}  {days}  {} min, {}, {}{screen}{}  {}",
                    r.time,
                    r.minutes,
                    r.effect,
                    html(r.color),
                    if r.enabled { "" } else { " (off)" },
                    r.text
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{command_args, temp_config};

    #[test]
    fn removing_a_reminder_that_is_not_there_says_where_to_look() {
        let mut cfg = temp_config("remind-rm");
        let err = cmd_remind(&command_args(&["ak980", "remind", "rm", "3"]), &mut cfg).unwrap_err();
        assert!(err.to_string().contains("ak980 remind list"), "{err}");
    }
}
