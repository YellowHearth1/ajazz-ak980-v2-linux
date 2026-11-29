//! Profiles and switching between them when a program starts.

use std::path::PathBuf;

use clap::ArgMatches;

use ak980_core::config::{self, Config, Profile, Rule};
use ak980_core::device::WiredKeyboard;
use ak980_core::i18n::tr;
use ak980_core::profiles::{self, ALL_PARTS};
use ak980_core::{Error, Result, tr};

use crate::say;

fn apply_with_steps(cfg: &Config) -> Result<()> {
    let mut kb = WiredKeyboard::open()?;
    profiles::apply_profile(&mut kb, cfg.profile(), &ALL_PARTS, &mut |s| say(format!("… {s}")))
}

pub(crate) fn cmd_profile(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let (action, sub) = m.subcommand().expect("required");
    let name = sub.try_get_one::<String>("name").ok().flatten().cloned().unwrap_or_default();
    let missing = |n: &str| Error::invalid(tr!("No profile named “{name}”", name = n));
    match action {
        "list" => {
            for p in &cfg.profiles {
                say(format!("{}{}", if p.name == cfg.active { "* " } else { "  " }, p.name));
            }
            return Ok(());
        }
        "new" => {
            let base = if sub.get_flag("copy") {
                Profile { name: name.clone(), ..cfg.profile().clone() }
            } else {
                Profile::named(name.clone())
            };
            let created = cfg.add(base);
            say(tr!("Profile created: {name}", name = created));
        }
        "rm" => cfg.remove(&name)?,
        "rename" => {
            cfg.rename(&name, sub.get_one::<String>("new").expect("required"))?;
        }
        "export" => {
            let p = cfg.get(&name).ok_or_else(|| missing(&name))?;
            config::export_profile(p, sub.get_one::<PathBuf>("file").expect("required"))?;
        }
        "import" => {
            let p = config::import_profile(sub.get_one::<PathBuf>("file").expect("required"))?;
            let added = cfg.add(p);
            say(tr!("Profile imported: {name}", name = added));
        }
        _ => {
            // use, apply
            if action == "use" {
                if cfg.get(&name).is_none() {
                    return Err(missing(&name));
                }
                cfg.active = name.clone();
            }
            apply_with_steps(cfg)?;
            say(tr!("Profile “{name}” is on the keyboard.", name = cfg.active));
        }
    }
    cfg.save()
}

pub(crate) fn cmd_auto(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let (action, sub) = m.subcommand().expect("required");
    match action {
        "on" => cfg.settings.auto_switch = true,
        "off" => cfg.settings.auto_switch = false,
        "add" => {
            let process = sub.get_one::<String>("process").expect("required");
            let profile = sub.get_one::<String>("profile").expect("required");
            if cfg.get(profile).is_none() {
                return Err(Error::invalid(tr!("No profile named “{name}”", name = profile)));
            }
            cfg.settings.rules.retain(|r| !r.process.eq_ignore_ascii_case(process));
            cfg.settings.rules.push(Rule { process: process.clone(), profile: profile.clone() });
        }
        "rm" => {
            let process = sub.get_one::<String>("process").expect("required");
            cfg.settings.rules.retain(|r| !r.process.eq_ignore_ascii_case(process));
        }
        "default" => {
            cfg.settings.default_profile =
                sub.get_one::<String>("profile").cloned().unwrap_or_default()
        }
        _ => {}
    }
    cfg.save()?;
    let state = if cfg.settings.auto_switch { tr("on") } else { tr("off") };
    say(tr!("Automatic switching: {state}", state = state));
    for r in &cfg.settings.rules {
        say(format!("  {} → {}", r.process, r.profile));
    }
    if !cfg.settings.default_profile.is_empty() {
        say(tr!("After the program exits: {name}", name = cfg.settings.default_profile));
    }
    Ok(())
}
