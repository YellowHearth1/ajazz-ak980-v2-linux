//! The command line itself: every command with its arguments, and the parsers of their values.

use std::path::PathBuf;

use clap::{Arg, ArgAction, Command, value_parser};

use ak980_core::config;
use ak980_core::effects;
use ak980_core::i18n::tr;
use ak980_core::lcd::TEXT_POSITIONS;
use ak980_core::lighting::{DIRECTIONS, SIDE_LIGHT_MODES, SLEEP_CHOICES};
use ak980_core::tr;

pub(crate) fn parse_color(s: &str) -> std::result::Result<[u8; 3], String> {
    let h = s.trim().trim_start_matches('#');
    let channel = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("x"), 16);
    match (h.len(), channel(0), channel(2), channel(4)) {
        (6, Ok(r), Ok(g), Ok(b)) => Ok([r, g, b]),
        _ => Err(tr!("a colour is written as RRGGBB: {value}", value = h)),
    }
}

pub(crate) fn parse_onoff(s: &str) -> std::result::Result<bool, String> {
    match s.to_lowercase().as_str() {
        "on" | "1" | "yes" | "true" => Ok(true),
        "off" | "0" | "no" | "false" => Ok(false),
        _ => Err(tr("expected on or off")),
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

pub(crate) fn html(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn flag(id: &'static str, help: String) -> Arg {
    Arg::new(id).long(id).action(ArgAction::SetTrue).help(help)
}

fn color_arg(id: &'static str) -> Arg {
    Arg::new(id).long(id).value_name("RRGGBB").value_parser(parse_color)
}

fn onoff_arg(id: &'static str) -> Arg {
    Arg::new(id).long(id).value_name("on|off").value_parser(parse_onoff)
}

fn numbered(items: &[&str], first: usize) -> String {
    items
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{} {}", i + first, tr(s)))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn build() -> Command {
    let sub =
        |name: &'static str, help: String| Command::new(name).about(help.clone()).long_about(help);
    Command::new("ak980")
        .about(ak980_core::APP_TITLE)
        .version(ak980_core::VERSION)
        .after_help(tr!("Without a command the app window opens. Docs: {url}", url = ak980_core::HOMEPAGE))
        .subcommand_value_name(tr("command"))
        .arg(Arg::new("lang").long("lang").global(true).value_parser(["auto", "en", "uk"]).help(tr("interface language")))
        // --tray is still taken (an autostart entry may have it) but there is no tray yet: it opens the window
        .subcommand(sub("gui", tr("open the app window")).arg(flag("tray", tr("start hidden in the tray")).hide(true)))
        .subcommand(
            sub("status", tr("connection, battery, profile, agent"))
                .arg(flag("json", tr("print it as JSON, for scripts")))
                .arg(flag("waybar", tr("print it as a Waybar custom module (return-type json) reads it"))),
        )
        .subcommand(sub("list", tr("the keyboard's HID interfaces")))
        .subcommand(
            sub("battery", tr("battery measurements: how long a charge lasts, charging time, condition"))
                .arg(Arg::new("show").long("show").value_name("on|off").value_parser(parse_onoff)
                    .help(tr("show the estimates in the window and in `ak980 status`")))
                .arg(flag("reset", tr("forget the measured cycles and measure again (the readings stay)"))),
        )
        .subcommand(
            sub("time", tr("sync the screen clock with the system time"))
                .arg(Arg::new("slot").long("slot").value_parser(value_parser!(u8))
                    .help(tr("screen page sent with the time (default 1)")))
                .arg(Arg::new("auto").long("auto").value_parser(["hourly", "daily", "weekly", "manual"])
                    .help(tr("how often the agent sets it by itself; each time the screen shows its clock page"))),
        )
        .subcommand(
            sub("agent", tr("background agent: clock, PC effects, profiles, launcher keys"))
                .visible_alias("daemon")
                .arg(flag("system", tr("system service mode: clock only")))
                .arg(Arg::new("interval").long("interval").value_parser(value_parser!(u32).range(1..))
                    .help(tr("minutes between clock syncs (default 60)")))
                .arg(flag("once", tr("sync once and exit"))),
        )
        .subcommand(
            sub("lcd", tr("upload a GIF, an image or a folder of frames to the screen"))
                .arg(Arg::new("file").value_parser(value_parser!(PathBuf)))
                .arg(Arg::new("fit").long("fit").value_parser(["fit", "fill", "stretch"]).default_value("fit"))
                .arg(color_arg("background").default_value("000000"))
                .arg(Arg::new("rotate").long("rotate").value_parser(["0", "90", "180", "270"]).default_value("0")
                    .help(tr("turn the picture clockwise, in degrees")))
                .arg(Arg::new("zoom").long("zoom").value_parser(value_parser!(f32)).default_value("1.0")
                    .help(tr("show a part of the picture: 2 is its middle half")))
                .arg(Arg::new("pan").long("pan").value_name("X,Y").value_parser(parse_pan).allow_hyphen_values(true)
                    .help(tr("which part a zoom shows, -1..1 each: -1,-1 the top left corner")))
                .arg(flag("sharp", tr("no smoothing when scaling, for pixel art")))
                .arg(Arg::new("flip-h").long("flip-h").action(ArgAction::SetTrue))
                .arg(Arg::new("flip-v").long("flip-v").action(ArgAction::SetTrue))
                .arg(Arg::new("tone").long("tone").value_parser(["natural", "grey", "sepia", "negative"]).default_value("natural"))
                .arg(Arg::new("hue").long("hue").value_parser(value_parser!(i32).range(-180..=180)).default_value("0")
                    .allow_hyphen_values(true).help(tr("shift every colour's hue, in degrees")))
                .arg(Arg::new("order").long("order").value_parser(["forward", "backward", "bounce"]).default_value("forward")
                    .help(tr("play order; bounce plays forward and back again")))
                .arg(Arg::new("brightness").long("brightness").value_parser(value_parser!(f32)).default_value("1.0"))
                .arg(Arg::new("contrast").long("contrast").value_parser(value_parser!(f32)).default_value("1.0"))
                .arg(Arg::new("saturation").long("saturation").value_parser(value_parser!(f32)).default_value("1.0"))
                .arg(Arg::new("speed").long("speed").value_parser(value_parser!(f32)).default_value("1.0"))
                .arg(Arg::new("delay").long("delay").value_parser(value_parser!(u32).range(2..=510))
                    .help(tr("fixed frame delay in ms (2..510)")))
                .arg(Arg::new("trim-start").long("trim-start").value_parser(value_parser!(usize)).default_value("0"))
                .arg(Arg::new("trim-end").long("trim-end").value_parser(value_parser!(usize)).default_value("0"))
                .arg(Arg::new("step").long("step").value_parser(value_parser!(usize)).default_value("1")
                    .help(tr("keep every Nth frame")))
                .arg(Arg::new("text").long("text"))
                .arg(color_arg("text-color").default_value("ffffff"))
                .arg(Arg::new("text-size").long("text-size").value_parser(value_parser!(u32)).default_value("18"))
                .arg(Arg::new("text-pos").long("text-pos").value_parser(TEXT_POSITIONS).default_value("bottom-right"))
                .arg(Arg::new("scroll").long("scroll").value_name("PX").num_args(0..=1).default_missing_value("6")
                    .value_parser(value_parser!(u32).range(1..=20))
                    .help(tr("run the text across the screen, PX pixels a frame (6 without a number)")))
                .arg(flag("outline", tr("a dark outline around the text instead of a shadow")))
                .arg(Arg::new("no-dither").long("no-dither").action(ArgAction::SetTrue))
                .arg(Arg::new("slot").long("slot").value_parser(value_parser!(u8)))
                .arg(Arg::new("preview").long("preview").value_name("OUT.gif").value_parser(value_parser!(PathBuf))
                    .help(tr("only save how it will look")))
                .arg(flag("history", tr("list earlier uploads"))),
        )
        .subcommand(sub("effects", tr("list keyboard and PC lighting effects")).visible_alias("modes"))
        .subcommand(
            sub("light", tr("keyboard lighting effect (stored in the keyboard)"))
                .arg(Arg::new("mode"))
                .arg(color_arg("color"))
                .arg(onoff_arg("rainbow"))
                .arg(Arg::new("brightness").long("brightness").value_parser(value_parser!(u8).range(0..=5)))
                .arg(Arg::new("speed").long("speed").value_parser(value_parser!(u8).range(0..=5)))
                .arg(Arg::new("direction").long("direction").value_parser(value_parser!(u8).range(0..=3))
                    .help(numbered(&DIRECTIONS, 0)))
                .arg(Arg::new("balance").long("balance").value_name("R,G,B").value_parser(parse_balance)
                    .help(tr("white balance in percent, e.g. 85,100,95 when white looks pink; 100,100,100 is none"))),
        )
        .subcommand(
            sub("fx", tr("PC lighting effect, e.g. ak980 fx spectrum palette=fire"))
                .arg(Arg::new("effect"))
                .arg(Arg::new("values").value_name("setting=value").num_args(0..))
                .arg(Arg::new("brightness").long("brightness").value_name("0..100")
                    .value_parser(value_parser!(u8).range(0..=100)))
                .arg(Arg::new("list").long("list").action(ArgAction::SetTrue)),
        )
        .subcommand(
            sub("side", tr("side light (hidden in the vendor driver, may do nothing)"))
                .arg(Arg::new("mode").required(true).value_parser(SIDE_LIGHT_MODES.map(|(n, _)| n))),
        )
        .subcommand(
            sub("custom", tr("per-key colours stored in the keyboard"))
                .arg(color_arg("all"))
                .arg(Arg::new("key").long("key").value_name("KEY=RRGGBB").action(ArgAction::Append))
                .arg(color_arg("wasd"))
                .arg(Arg::new("clear").long("clear").action(ArgAction::SetTrue))
                .arg(Arg::new("brightness").long("brightness").value_parser(value_parser!(u8).range(0..=5)))
                .arg(flag("read", tr("print the keyboard's colour table (diagnostics)"))),
        )
        .subcommand(
            sub("options", tr("Win/Alt+Tab/Alt+F4 locks, Fn, sleep, key response"))
                .arg(onoff_arg("win-lock"))
                .arg(onoff_arg("alt-tab-lock"))
                .arg(onoff_arg("alt-f4-lock"))
                .arg(onoff_arg("fn-toggle"))
                .arg(Arg::new("sleep").long("sleep").value_parser(value_parser!(u8).range(0..=3))
                    .help(numbered(&SLEEP_CHOICES, 0)))
                .arg(Arg::new("response").long("response").value_parser(value_parser!(u8).range(1..=5))),
        )
        .subcommand(sub("keys", tr("key names for remap and custom")))
        .subcommand(
            sub("remap", tr("remap a key"))
                .after_help("default | off | key:ctrl+shift+A | mouse:left|right|middle|double|btn4|btn5|wheelup|\
                             wheeldown | media:play|next|prev|volup|voldown|mute|calc|... | \
                             macro:N[:once|repeat:K|toggle|hold|click] | multi:A,B,C")
                .arg(Arg::new("key"))
                .arg(Arg::new("action"))
                .arg(flag("fn", tr("the Fn layer (while Fn is held)")))
                .arg(flag("reset", tr("reset the whole layer")))
                .arg(Arg::new("list").long("list").action(ArgAction::SetTrue))
                .arg(flag("dry", tr("only print the bytes"))),
        )
        .subcommand(
            sub("macro", tr("macros"))
                .subcommand_required(true)
                .subcommand(Command::new("list").arg(Arg::new("verbose").short('v').long("verbose").action(ArgAction::SetTrue)))
                .subcommand(
                    Command::new("add")
                        .about("text:Hello | combo:ctrl+shift+esc | steps:down:A,wait:50,up:A,click:left")
                        .arg(Arg::new("name").required(true))
                        .arg(Arg::new("spec").required(true)),
                )
                .subcommand(Command::new("rm").arg(Arg::new("index").required(true).value_parser(value_parser!(usize))))
                .subcommand(Command::new("clear"))
                .subcommand(Command::new("upload")),
        )
        .subcommand(
            sub("remind", tr("reminders: a notification, the keys calling for attention, the text on the screen"))
                .subcommand_required(true)
                .subcommand(Command::new("list"))
                .subcommand(
                    Command::new("add")
                        .arg(Arg::new("time").required(true).help("HH:MM"))
                        .arg(Arg::new("text").num_args(0..).trailing_var_arg(true))
                        .arg(Arg::new("minutes").long("minutes").value_parser(value_parser!(u32).range(1..=60)))
                        .arg(Arg::new("effect").long("effect")
                            .value_parser(effects::ATTENTION.map(|(id, _)| id).to_vec()))
                        .arg(color_arg("color"))
                        .arg(Arg::new("days").long("days").value_name("1,2,3").value_parser(parse_days)
                            .help(tr("days of the week: numbers (Sunday = 0 or 7) or mon, tue, …; none: every day")))
                        .arg(flag("screen", tr("show the text on the screen too (writes the screen twice)"))),
                )
                .subcommand(Command::new("rm").arg(Arg::new("index").required(true).value_parser(value_parser!(usize))))
                .subcommand(
                    Command::new("try")
                        .arg(Arg::new("effect").default_value("flash")
                            .value_parser(effects::ATTENTION.map(|(id, _)| id).to_vec()))
                        .arg(color_arg("color")),
                ),
        )
        .subcommand(
            sub("launch", tr("launcher keys F13–F24: run a program or open a link"))
                .after_help(tr!("A command can also switch profiles: {next} for the next one, {named} for one by name.",
                                next = config::PROFILE_NEXT, named = format!("{}NAME", config::PROFILE_USE)))
                .arg(Arg::new("key"))
                .arg(Arg::new("command").num_args(0..).trailing_var_arg(true).allow_hyphen_values(true))
                .arg(Arg::new("rm").long("rm").value_name("KEY"))
                .arg(Arg::new("list").long("list").action(ArgAction::SetTrue)),
        )
        .subcommand(
            sub("profile", tr("profiles"))
                .subcommand_required(true)
                .subcommand(Command::new("list"))
                .subcommand(Command::new("use").arg(Arg::new("name").required(true)))
                .subcommand(Command::new("apply"))
                .subcommand(
                    Command::new("new")
                        .arg(Arg::new("name").required(true))
                        .arg(flag("copy", tr("start from the active profile"))),
                )
                .subcommand(Command::new("rm").arg(Arg::new("name").required(true)))
                .subcommand(Command::new("rename").arg(Arg::new("name").required(true)).arg(Arg::new("new").required(true)))
                .subcommand(
                    Command::new("export")
                        .arg(Arg::new("name").required(true))
                        .arg(Arg::new("file").required(true).value_parser(value_parser!(PathBuf))),
                )
                .subcommand(Command::new("import").arg(Arg::new("file").required(true).value_parser(value_parser!(PathBuf)))),
        )
        .subcommand(
            sub("auto", tr("switch profiles when a program starts"))
                .subcommand_required(true)
                .subcommand(Command::new("on"))
                .subcommand(Command::new("off"))
                .subcommand(Command::new("list"))
                .subcommand(Command::new("add").arg(Arg::new("process").required(true)).arg(Arg::new("profile").required(true)))
                .subcommand(Command::new("rm").arg(Arg::new("process").required(true)))
                .subcommand(Command::new("default").arg(Arg::new("profile"))),
        )
        .subcommand(
            sub("service", tr("start the agent automatically (XDG, systemd, dinit, OpenRC, runit, s6)"))
                .subcommand_required(true)
                .subcommand(Command::new("list"))
                .subcommand(Command::new("enable").arg(Arg::new("id").required(true)
                    .help("session | systemd-user | dinit-user | runit-user | system-<init>")))
                .subcommand(Command::new("disable").arg(Arg::new("id").required(true)
                    .help("session | systemd-user | dinit-user | runit-user | system-<init>"))),
        )
        .subcommand(
            sub("setup", tr("let your user access the keyboard (installs the udev rule)"))
                .arg(Arg::new("force").long("force").action(ArgAction::SetTrue)),
        )
        .subcommand(sub("apply", tr("send the active profile and the time to the keyboard")))
        .subcommand(
            sub("link", tr("the 2.4 GHz link record: when the keyboard answered and when it switched"))
                .arg(Arg::new("lines").short('n').long("lines").value_parser(value_parser!(usize)).default_value("20")),
        )
        .subcommand(sub("reconnect", tr("reconnect the 2.4 GHz receiver as if it had been plugged in again (asks for your password)")))
}

/// `X,Y` with each between -1 and 1.
fn parse_pan(s: &str) -> std::result::Result<(f32, f32), String> {
    let (x, y) = s.split_once(',').ok_or_else(|| tr("write it as X,Y, for example 0.5,-1"))?;
    let num = |v: &str| v.trim().parse::<f32>().ok().filter(|n| (-1.0..=1.0).contains(n));
    num(x).zip(num(y)).ok_or_else(|| tr("write it as X,Y, for example 0.5,-1"))
}

/// `1,3,5` or `mon,wed,fri` as `Reminder::days` (Sunday = 0); anything else is an error rather
/// than a day dropped, which could leave none and so mean every day.
fn parse_days(s: &str) -> std::result::Result<Vec<u8>, String> {
    const NAMES: [&str; 7] =
        ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    let mut days = vec![];
    for part in s.split(',').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()) {
        let day = match part.parse::<u8>() {
            Ok(n @ 0..=6) => n,
            Ok(7) => 0,
            _ => NAMES
                .iter()
                .position(|n| part.len() >= 3 && n.starts_with(part.as_str()))
                .ok_or_else(|| {
                    tr!("Not a day of the week: {day} (write 0–7 or mon, tue, …)", day = part)
                })? as u8,
        };
        if !days.contains(&day) {
            days.push(day);
        }
    }
    Ok(days)
}

/// `R,G,B`, each 40–100.
fn parse_balance(s: &str) -> std::result::Result<[u8; 3], String> {
    let parts: Vec<u8> = s
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .filter(|v| (40..=100).contains(v))
        .collect();
    <[u8; 3]>::try_from(parts)
        .map_err(|_| tr("write it as R,G,B, each from 40 to 100, for example 85,100,95"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_well_formed() {
        build().debug_assert();
    }

    #[test]
    fn reminder_days_are_numbers_or_names_and_nothing_is_dropped() {
        assert_eq!(parse_days("1,3,5"), Ok(vec![1, 3, 5]));
        assert_eq!(parse_days("mon, Fri,sunday,7"), Ok(vec![1, 5, 0]));
        assert!(parse_days("mon,funday").is_err(), "an unknown day is an error, not every day");
        assert!(parse_days("8").is_err());
        assert!(parse_days("mo").is_err(), "too short to tell");
    }

    #[test]
    fn colours_and_switches() {
        assert_eq!(parse_color("#FFD200"), Ok([0xFF, 0xD2, 0x00]));
        assert!(parse_color("FFD2").is_err());
        assert!(parse_color("zzzzzz").is_err());
        assert_eq!(parse_onoff("ON"), Ok(true));
        assert!(parse_onoff("maybe").is_err());
    }

    #[test]
    fn subcommands_parse() {
        let m = build()
            .try_get_matches_from(["ak980", "remap", "Delete", "key:PageDown", "--fn", "--dry"])
            .unwrap();
        let (name, sub) = m.subcommand().unwrap();
        assert_eq!(name, "remap");
        assert!(sub.get_flag("fn") && sub.get_flag("dry"));
        let m = build()
            .try_get_matches_from([
                "ak980",
                "light",
                "single on",
                "--color",
                "ffd200",
                "--brightness",
                "5",
            ])
            .unwrap();
        assert_eq!(m.subcommand().unwrap().1.get_one::<[u8; 3]>("color"), Some(&[0xFF, 0xD2, 0]));
        assert!(build().try_get_matches_from(["ak980", "light", "--brightness", "9"]).is_err());
        let m = build()
            .try_get_matches_from(["ak980", "launch", "F13", "xdg-open", "https://example.org"])
            .unwrap();
        let cmd: Vec<&String> =
            m.subcommand().unwrap().1.get_many::<String>("command").unwrap().collect();
        assert_eq!(cmd, ["xdg-open", "https://example.org"]);
    }
}
