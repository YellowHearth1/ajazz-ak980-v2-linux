//! Command line: `ak980 <command> ...`. Without a command the app window opens.

mod cli;
mod commands;

use std::process::ExitCode;

use clap::ArgMatches;

use ak980_core::config::{self, Config};
use ak980_core::device;
use ak980_core::i18n::{self, tr};
use ak980_core::{Error, Result, agent, process, tr};

use cli::build;
use commands::device::{
    cmd_apply, cmd_battery, cmd_link, cmd_list, cmd_reconnect, cmd_setup, cmd_status, cmd_time,
};
use commands::keys::{cmd_keys, cmd_launch, cmd_macro, cmd_options, cmd_remap};
use commands::lighting::{cmd_custom, cmd_effects, cmd_fx, cmd_light, cmd_side};
use commands::profiles::{cmd_auto, cmd_profile};
use commands::reminders::cmd_remind;
use commands::screen::cmd_lcd;
use commands::services::cmd_service;

/// Prints a line for the person at the terminal.
pub(crate) fn say(text: impl AsRef<str>) {
    println!("{}", text.as_ref());
}

/// Starts the window: `ak980-gui` next to this program, or the one on PATH.
fn open_gui(tray: bool) -> Result<()> {
    let next_to_us =
        std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("ak980-gui")));
    let exe = next_to_us
        .filter(|p| p.is_file())
        .or_else(|| process::which("ak980-gui"))
        .ok_or_else(|| Error::NotConnected(tr("The app window is not installed (ak980-gui).")))?;
    let mut cmd = std::process::Command::new(exe);
    if tray {
        cmd.arg("--tray");
    }
    use std::os::unix::process::CommandExt;
    Err(cmd.exec().into()) // exec only returns on failure
}

fn language_from_args(args: &[String]) -> Option<String> {
    args.iter().enumerate().find_map(|(i, a)| {
        a.strip_prefix("--lang=")
            .map(str::to_string)
            .or_else(|| (a == "--lang").then(|| args.get(i + 1).cloned()).flatten())
    })
}

fn run(m: &ArgMatches) -> Result<ExitCode> {
    let Some((name, sub)) = m.subcommand() else {
        open_gui(false)?;
        return Ok(ExitCode::SUCCESS);
    };
    if name == "agent" || name == "daemon" {
        // The agent keeps SIGPIPE ignored: a closed log pipe must not end it
        let code = agent::run(
            sub.get_flag("system"),
            sub.get_one::<u32>("interval").copied(),
            sub.get_flag("once"),
        );
        return Ok(ExitCode::from(code.clamp(0, 255) as u8));
    }
    // Like other command-line tools, end quietly when the output is cut short (`ak980 keys | head`)
    // SAFETY: restoring the default action of one signal before any thread starts
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let mut cfg = Config::load();
    device::set_calibration(cfg.settings.calibration());
    match name {
        "gui" => open_gui(sub.get_flag("tray"))?,
        "status" => cmd_status(sub, &cfg)?,
        "list" => cmd_list(),
        "battery" => cmd_battery(sub, &mut cfg)?,
        "time" => cmd_time(sub, &mut cfg)?,
        "lcd" => cmd_lcd(sub, &mut cfg)?,
        "effects" | "modes" => cmd_effects(),
        "light" => cmd_light(sub, &mut cfg)?,
        "fx" => cmd_fx(sub, &mut cfg)?,
        "side" => cmd_side(sub)?,
        "custom" => cmd_custom(sub, &mut cfg)?,
        "options" => cmd_options(sub, &mut cfg)?,
        "keys" => cmd_keys(),
        "remap" => cmd_remap(sub, &mut cfg)?,
        "macro" => cmd_macro(sub, &mut cfg)?,
        "launch" => cmd_launch(sub, &mut cfg)?,
        "remind" => cmd_remind(sub, &mut cfg)?,
        "profile" => cmd_profile(sub, &mut cfg)?,
        "auto" => cmd_auto(sub, &mut cfg)?,
        "service" => cmd_service(sub)?,
        "setup" => cmd_setup(sub)?,
        "apply" => cmd_apply(&cfg)?,
        "link" => cmd_link(sub)?,
        "reconnect" => cmd_reconnect()?,
        _ => unreachable!("clap only accepts the commands above"),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    // The language comes first: the help texts are translated
    i18n::set_language(&language_from_args(&args).unwrap_or_else(config::peek_language));
    let m = build().get_matches_from(&args);
    match run(&m) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{}", tr!("Error: {message}", message = e));
            ExitCode::FAILURE
        }
    }
}

/// What the tests of the commands share.
#[cfg(test)]
pub(crate) mod testing {
    use clap::ArgMatches;

    use ak980_core::config::Config;

    use crate::cli::build;

    /// Settings in a file of their own, so that the commands below never touch the user's.
    pub fn temp_config(name: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("ak980-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Config::load_from(&dir.join("config.json"))
    }

    /// The arguments of the command in `args`.
    pub fn command_args(args: &[&str]) -> ArgMatches {
        build().try_get_matches_from(args).unwrap().subcommand().unwrap().1.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_option() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(language_from_args(&a(&["ak980", "--lang", "uk", "status"])), Some("uk".into()));
        assert_eq!(language_from_args(&a(&["ak980", "status", "--lang=en"])), Some("en".into()));
        assert_eq!(language_from_args(&a(&["ak980", "status"])), None);
    }
}
