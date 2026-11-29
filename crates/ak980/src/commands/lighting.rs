//! Lighting: the keyboard's own effects, PC effects, the side light and per-key colours.

use clap::ArgMatches;

use ak980_core::config::{Config, LightSource};
use ak980_core::device::{self, WiredKeyboard};
use ak980_core::effects::{self, EFFECTS, ParamKind};
use ak980_core::i18n::tr;
use ak980_core::lighting::{self, CAP_COLOR, LIGHT_MODES, SIDE_LIGHT_MODES};
use ak980_core::{Error, Result, layout, runtime, tr};

use crate::cli::{hex, html, parse_color, parse_onoff};
use crate::say;

pub(crate) fn cmd_effects() {
    say(tr("Keyboard effects (stored in the keyboard, `ak980 light`):"));
    for m in &LIGHT_MODES {
        say(format!("  {:2}  {}", m.id, tr(m.name)));
    }
    say(tr("PC effects (need the agent or the app running, and the cable; `ak980 fx`):"));
    for e in &EFFECTS {
        say(format!("  {:10} {} — {}", e.id, tr(e.name), tr(e.description)));
    }
}

pub(crate) fn cmd_light(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    if let Some(gains) = m.get_one::<[u8; 3]>("balance") {
        cfg.settings.white_balance = *gains;
        device::set_calibration(cfg.settings.calibration());
    }
    let p = cfg.profile_mut();
    let s = &mut p.lighting;
    if let Some(mode) = m.get_one::<String>("mode") {
        s.mode = lighting::mode_by_name(mode)?.id;
    }
    if let Some(c) = m.get_one::<[u8; 3]>("color") {
        s.set_rgb(*c);
        s.rainbow = false;
    }
    if let Some(r) = m.get_one::<bool>("rainbow") {
        s.rainbow = *r;
    }
    if let Some(v) = m.get_one::<u8>("brightness") {
        s.brightness = *v;
    }
    if let Some(v) = m.get_one::<u8>("speed") {
        s.speed = *v;
    }
    if let Some(v) = m.get_one::<u8>("direction") {
        s.direction = *v;
    }
    p.light_source = LightSource::Firmware;
    let s = p.lighting.clone();
    WiredKeyboard::open()?.set_lighting(&s)?;
    cfg.save()?;
    let mode = lighting::mode_by_id(s.mode);
    let colour = if mode.has(CAP_COLOR) && !s.rainbow {
        format!(", {}", html(s.rgb()))
    } else {
        String::new()
    };
    say(tr!(
        "Lighting: {name}, brightness {b}, speed {s}",
        name = tr(mode.name),
        b = s.brightness,
        s = s.speed
    ) + &colour);
    Ok(())
}

pub(crate) fn cmd_fx(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    let effect = m.get_one::<String>("effect");
    if m.get_flag("list") || effect.is_none() {
        for e in &EFFECTS {
            say(format!("{:10} {}", e.id, tr(e.name)));
            for prm in e.params {
                let extra = match prm.kind {
                    ParamKind::Choice { choices, .. } => {
                        choices.iter().map(|(id, _)| *id).collect::<Vec<_>>().join("|")
                    }
                    ParamKind::Range { lo, hi, .. } => format!("{lo}..{hi}"),
                    ParamKind::Color(_) => "RRGGBB".into(),
                    ParamKind::Toggle(_) => "on|off".into(),
                };
                say(format!("    {}={extra}  ({})", prm.id, tr(prm.label)));
            }
        }
        return Ok(());
    }
    let id = effect.expect("checked above");
    let info = effects::info(id)
        .ok_or_else(|| Error::invalid(tr!("Unknown PC effect: {name}", name = id)))?;
    let p = cfg.profile_mut();
    let mut values = p.host_values.get(info.id).cloned().unwrap_or_default();
    for item in m.get_many::<String>("values").into_iter().flatten() {
        let (key, value) = item.split_once('=').unwrap_or((item.as_str(), ""));
        let prm = info.params.iter().find(|x| x.id == key).ok_or_else(|| {
            Error::invalid(tr!("{effect} has no setting “{name}”", effect = info.id, name = key))
        })?;
        let v = match prm.kind {
            ParamKind::Color(_) => {
                serde_json::Value::from(parse_color(value).map_err(Error::invalid)?.to_vec())
            }
            ParamKind::Range { lo, hi, .. } => {
                let n: i32 =
                    value.trim().parse().map_err(|_| Error::invalid(format!("{key}={value}")))?;
                serde_json::Value::from(n.clamp(lo, hi))
            }
            ParamKind::Toggle(_) => {
                serde_json::Value::from(parse_onoff(value).map_err(Error::invalid)?)
            }
            ParamKind::Choice { choices, .. } => {
                if !choices.iter().any(|(c, _)| *c == value) {
                    let all = choices.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ");
                    return Err(Error::invalid(tr!(
                        "{name} is one of: {choices}",
                        name = key,
                        choices = all
                    )));
                }
                serde_json::Value::from(value)
            }
        };
        values.insert(key.to_string(), v);
    }
    p.host_effect = info.id.to_string();
    p.host_values.insert(info.id.to_string(), values);
    if let Some(b) = m.get_one::<u8>("brightness") {
        p.host_brightness = *b;
    }
    p.light_source = LightSource::Host;
    cfg.save()?;
    say(tr!("PC effect: {name}", name = tr(info.name)));
    if !runtime::agent_running() {
        say(tr(
            "The agent is not running, so nothing is streamed yet. Start it with `ak980 agent` or enable it: \
                `ak980 service enable session`.",
        ));
    }
    Ok(())
}

pub(crate) fn cmd_side(m: &ArgMatches) -> Result<()> {
    let name = m.get_one::<String>("mode").expect("required");
    let mode = SIDE_LIGHT_MODES.iter().find(|(n, _)| n == name).map(|(_, v)| *v).unwrap_or(0x29);
    WiredKeyboard::open()?.set_side_light(mode)
}

pub(crate) fn cmd_custom(m: &ArgMatches, cfg: &mut Config) -> Result<()> {
    if m.get_flag("read") {
        let table = WiredKeyboard::open()?.read_custom_table()?;
        for chunk in table.chunks(64) {
            say(hex(chunk));
        }
        return Ok(());
    }
    let p = cfg.profile_mut();
    let mut colors = if m.get_flag("clear") { Default::default() } else { p.custom_colors.clone() };
    if let Some(c) = m.get_one::<[u8; 3]>("all") {
        colors = layout::keys().iter().map(|k| (k.index, *c)).collect();
    }
    if let Some(c) = m.get_one::<[u8; 3]>("wasd") {
        for name in ["W", "A", "S", "D"] {
            colors.insert(layout::find_key(name)?.index, *c);
        }
    }
    for spec in m.get_many::<String>("key").into_iter().flatten() {
        let (name, col) = spec.rsplit_once('=').unwrap_or((spec.as_str(), ""));
        colors.insert(layout::find_key(name)?.index, parse_color(col).map_err(Error::invalid)?);
    }
    if let Some(b) = m.get_one::<u8>("brightness") {
        p.custom_brightness = *b;
    }
    p.custom_colors = colors.clone();
    p.light_source = LightSource::Custom;
    let brightness = p.custom_brightness;
    WiredKeyboard::open()?.set_custom_colors(&colors, brightness)?;
    cfg.save()?;
    say(tr!("Colours of {n} keys written.", n = colors.len()));
    Ok(())
}
