//! Keys: options, layers, macros and launcher keys.

use clap::ArgMatches;

use ak980_core::config::{Config, Launcher};
use ak980_core::device::WiredKeyboard;
use ak980_core::i18n::{plural, tr};
use ak980_core::keymap::{KeyAction, LAUNCHER_KEYS, encode_layer};
use ak980_core::lighting::SLEEP_CHOICES;
use ak980_core::macros::{self, BUDGET_BYTES, Macro};
use ak980_core::{Error, Result, layout, tr};

use crate::cli::hex;
use crate::say;

pub(crate) fn cmd_options(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let o = &mut cfg.profile_mut().options;
    let mut changed = false;
    for (id, field) in [
        ("win-lock", &mut o.disable_win),
        ("alt-tab-lock", &mut o.disable_alt_tab),
        ("alt-f4-lock", &mut o.disable_alt_f4),
        ("fn-toggle", &mut o.fn_switch),
    ] {
        if let Some(v) = m.get_one::<bool>(id) {
            *field = *v;
            changed = true;
        }
    }
    for (id, field) in [("sleep", &mut o.sleep_time), ("response", &mut o.key_response)] {
        if let Some(v) = m.get_one::<u8>(id) {
            *field = *v;
            changed = true;
        }
    }
    let o = o.clone();
    if changed {
        WiredKeyboard::open()?.set_options(&o)?;
        cfg.save()?;
    }
    let yn = |b: bool| if b { tr("yes") } else { tr("no") };
    say(tr!("Win key locked: {v}", v = yn(o.disable_win)));
    say(tr!("Alt+Tab locked: {v}", v = yn(o.disable_alt_tab)));
    say(tr!("Alt+F4 locked: {v}", v = yn(o.disable_alt_f4)));
    say(tr!("Fn toggles instead of being held: {v}", v = yn(o.fn_switch)));
    let sleep = SLEEP_CHOICES
        .get(o.sleep_time as usize)
        .map(|s| tr(s))
        .unwrap_or_else(|| o.sleep_time.to_string());
    say(tr!("Sleep after: {v}", v = sleep));
    say(tr!("Key response level: {v}", v = o.key_response));
    if !changed {
        say(tr("(saved values shown; nothing was sent)"));
    }
    Ok(())
}

pub(crate) fn cmd_keys() {
    let mut keys: Vec<_> = layout::keys().iter().collect();
    keys.sort_by_key(|k| (k.y, k.x));
    for k in keys {
        say(format!("{:4}  {:12} {}", k.index, k.id(), k.label));
    }
}

pub(crate) fn cmd_remap(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let fn_layer = m.get_flag("fn");
    if m.get_flag("list") {
        let p = cfg.profile();
        let names = p.macro_names();
        for (layer, table) in [(tr("base"), &p.keymap_top), ("Fn".to_string(), &p.keymap_fn)] {
            for (idx, act) in table {
                let key = layout::by_index(*idx).map(|k| k.id()).unwrap_or_else(|| idx.to_string());
                say(format!("[{layer}] {key} → {}  ({})", act.describe(&names), act.to_spec()));
            }
        }
        if p.keymap_top.is_empty() && p.keymap_fn.is_empty() {
            say(tr("No keys are remapped."));
        }
        return Ok(());
    }
    let p = cfg.profile_mut();
    let names = p.macro_names();
    if m.get_flag("reset") {
        p.layer_mut(fn_layer).clear();
    } else if let (Some(key), Some(action)) =
        (m.get_one::<String>("key"), m.get_one::<String>("action"))
    {
        let k = layout::find_key(key)?;
        let act = KeyAction::parse(action)?;
        say(format!("{} → {}  ({})", k.id(), act.describe(&names), hex(&act.to_entry())));
        if act.is_default() {
            p.layer_mut(fn_layer).remove(&k.index);
        } else {
            p.layer_mut(fn_layer).insert(k.index, act);
        }
    } else {
        return Err(Error::invalid(tr("Give KEY ACTION, --reset or --list")));
    }
    let table = p.layer(fn_layer).clone();
    if m.get_flag("dry") {
        for chunk in encode_layer(&table).chunks(64) {
            say(hex(chunk));
        }
        return Ok(());
    }
    WiredKeyboard::open()?.set_keymap(fn_layer, &table)?;
    cfg.save()?;
    say(tr("Layer written to the keyboard."));
    Ok(())
}

pub(crate) fn cmd_macro(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let (action, sub) = m.subcommand().expect("required");
    let p = cfg.profile_mut();
    match action {
        "list" => {
            for (i, mac) in p.macros.iter().enumerate() {
                say(format!("{i:3}  {}  ({})", mac.name, mac.steps.len()));
                if sub.get_flag("verbose") {
                    for s in &mac.steps {
                        say(format!("       {}", s.describe()));
                    }
                }
            }
            say(tr!(
                "Memory: {used} of {total} bytes",
                used = macros::used_bytes(&p.macros),
                total = BUDGET_BYTES
            ));
            return Ok(());
        }
        "add" => {
            let name = sub.get_one::<String>("name").expect("required");
            let mac = Macro::parse(sub.get_one::<String>("spec").expect("required"), Some(name))?;
            p.macros.push(mac);
            say(tr!(
                "Macro {n}: {name}. Assign it to a key: ak980 remap KEY macro:{n}",
                n = p.macros.len() - 1,
                name = name
            ));
        }
        "rm" => {
            let i = *sub.get_one::<usize>("index").expect("required");
            let Some((removed, reset)) = p.remove_macro(i) else {
                return Err(Error::invalid(tr!(
                    "There is no macro {n} (see `ak980 macro list`)",
                    n = i
                )));
            };
            say(tr!("Removed: {name}. The macros after it moved up by one.", name = removed.name));
            if reset > 0 {
                say(plural(
                    reset as i64,
                    "{n} key that played it does what is printed on it again.",
                    "{n} keys that played it do what is printed on them again.",
                ));
            }
        }
        "clear" => {
            for i in (0..p.macros.len()).rev() {
                p.remove_macro(i);
            }
        }
        _ => {} // upload: send what the profile has
    }
    let list = p.macros.clone();
    let (top, fn_layer) = (p.keymap_top.clone(), p.keymap_fn.clone());
    let mut kb = WiredKeyboard::open()?;
    kb.set_macros(&list)?;
    // Keys refer to macros by slot: the layers follow when a removal moved them
    if action == "rm" || action == "clear" {
        kb.set_keymap(false, &top)?;
        kb.set_keymap(true, &fn_layer)?;
    }
    cfg.save()?;
    say(tr!("Macros written to the keyboard ({n}).", n = list.len()));
    Ok(())
}

pub(crate) fn cmd_launch(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let s = &mut cfg.settings;
    let key = m.get_one::<String>("key");
    let rm = m.get_one::<String>("rm");
    if m.get_flag("list") || (key.is_none() && rm.is_none()) {
        for x in &s.launchers {
            say(format!("{:4} → {}", x.key, x.command));
        }
        if s.launchers.is_empty() {
            say(tr(
                "No launcher keys. Example: ak980 launch F13 firefox, then ak980 remap F1 key:F13 --fn",
            ));
        }
        return Ok(());
    }
    if let Some(rm) = rm {
        s.launchers.retain(|x| !x.key.eq_ignore_ascii_case(rm));
    } else {
        let key = key.expect("checked above").to_uppercase();
        if !LAUNCHER_KEYS.contains(&key.as_str()) {
            return Err(Error::invalid(tr("Launcher keys are F13–F24")));
        }
        let command = m
            .get_many::<String>("command")
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        if command.trim().is_empty() {
            return Err(Error::invalid(tr!("Give a program or a link for {key}", key = key)));
        }
        s.launchers.retain(|x| x.key != key);
        s.launchers.push(Launcher {
            key: key.clone(),
            command: command.clone(),
            label: String::new(),
        });
        say(tr!(
            "{key} runs: {cmd}. Now send {key} from a key: ak980 remap KEY key:{key}",
            key = key,
            cmd = command
        ));
    }
    cfg.save()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{command_args, temp_config};

    #[test]
    fn a_launcher_key_needs_a_command() {
        let mut cfg = temp_config("launch");
        let err = cmd_launch(&command_args(&["ak980", "launch", "F13"]), &mut cfg).unwrap_err();
        assert!(err.to_string().contains("F13"), "{err}");
        assert!(cfg.settings.launchers.is_empty());
    }

    #[test]
    fn removing_a_macro_that_is_not_there_says_where_to_look() {
        // It fails before anything is sent to a keyboard
        let mut cfg = temp_config("macro-rm");
        let err = cmd_macro(&command_args(&["ak980", "macro", "rm", "3"]), &mut cfg).unwrap_err();
        assert!(err.to_string().contains("ak980 macro list"), "{err}");
    }
}
