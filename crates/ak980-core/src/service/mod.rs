//! Starting the agent automatically, whatever the init system.
//!
//! Per-user (the full agent: clock, PC lighting effects, profile switching, launcher keys):
//! session autostart (XDG, `~/.config/autostart`) with any init, a systemd user service, or a
//! service of the user's own dinit or runsvdir. Those two are started at login by turnstile (it
//! has its own PAM module and suits seatd) or by userspawn (it follows logind, so elogind), each
//! with its own directories; they are read from the running instance, never assumed.
//!
//! System-wide (clock only, works without logging in), installed with root rights: systemd,
//! OpenRC, dinit, runit and s6. The package ships only the systemd units; every other service is
//! written when it is switched on, from the templates in `data/init` (built into the
//! program) with the path to the program.
//!
//! None of this may keep a system from booting. dinit will not start `boot` at all while a service
//! it waits for has a description it cannot load (a missing description it skips), and the user's
//! `boot` brings up dbus and the sound server too. So every description is checked by the installed
//! dinit's own checker before it is written, every file is replaced in one rename and is never
//! half-written, services are switched on only through the init system's own tool, which loads them
//! first, and what such a tool refuses is taken away again. A system service only ever runs a
//! program that nobody but root can change.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::process::{run_as_root, shell_quote, which};
use crate::{Error, Result, paths, runtime, tr};

mod check;
mod dinit;
mod system;
mod user;

pub use check::root_only;
use system::{system_files, system_writes};
use user::user_runsvdir;

pub use dinit::{dinit_user_available, dinit_user_disable, dinit_user_enable, dinit_user_enabled};
pub use system::{
    FileToWrite, INIT_TITLES, SYSTEM_FILES, SystemFile, system_enabled, system_script,
};
pub use user::{
    Xdg, runit_user_disable, runit_user_enable, runit_user_enabled, systemd_user_available,
    systemd_user_disable, systemd_user_enable, systemd_user_enabled,
};

/// How long a quick command of an init system may take.
const SHORT: Duration = Duration::from_secs(10);

/// Init templates; `@AK980@` stands for the command that starts this program.
const TEMPLATES: &[(&str, &str)] = &[
    (
        "systemd/ak980-agent.service",
        include_str!("../../../../data/init/systemd/ak980-agent.service"),
    ),
    ("systemd/ak980d.service", include_str!("../../../../data/init/systemd/ak980d.service")),
    ("openrc/ak980d", include_str!("../../../../data/init/openrc/ak980d")),
    ("dinit/ak980d", include_str!("../../../../data/init/dinit/ak980d")),
    ("dinit/user/ak980-agent", include_str!("../../../../data/init/dinit/user/ak980-agent")),
    ("runit/ak980d/run", include_str!("../../../../data/init/runit/ak980d/run")),
    (
        "runit/user/ak980-agent/run",
        include_str!("../../../../data/init/runit/user/ak980-agent/run"),
    ),
    ("s6/ak980d-srv/type", include_str!("../../../../data/init/s6/ak980d-srv/type")),
    ("s6/ak980d-srv/run", include_str!("../../../../data/init/s6/ak980d-srv/run")),
    (
        "s6/ak980d-srv/dependencies.d/base",
        include_str!("../../../../data/init/s6/ak980d-srv/dependencies.d/base"),
    ),
    ("xdg/ak980-agent.desktop", include_str!("../../../../data/init/xdg/ak980-agent.desktop")),
];

/// The path of the `ak980` program that service files start: the AppImage, the CLI next to whichever
/// of our programs runs, or the one on `PATH`.
pub fn executable() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE")
        && Path::new(&appimage).is_file()
    {
        return appimage;
    }
    if let Ok(me) = std::env::current_exe() {
        let sibling = me.with_file_name("ak980");
        if sibling.is_file() {
            return sibling.to_string_lossy().into_owned();
        }
    }
    which("ak980").map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "ak980".into())
}

/// How the program's path is written in each kind of service file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Syntax {
    Shell,
    Dinit,
    Systemd,
    Desktop,
}

fn syntax(template: &str) -> Syntax {
    match template.split('/').next() {
        Some("dinit") => Syntax::Dinit,
        Some("systemd") => Syntax::Systemd,
        Some("xdg") => Syntax::Desktop,
        _ => Syntax::Shell,
    }
}

/// A path that every kind of service file takes as it is.
fn plain(path: &str) -> bool {
    !path.is_empty() && path.chars().all(|c| c.is_ascii_alphanumeric() || "/._+-".contains(c))
}

/// `path` as one argument in a file of this syntax. dinit, for one, knows no single quotes: a path
/// the shell way would split at its first space.
fn quote(path: &str, syntax: Syntax) -> String {
    if plain(path) {
        return path.to_string();
    }
    let escaped = |special: &str| {
        let mut s = String::new();
        for c in path.chars() {
            if special.contains(c) {
                s.push('\\');
            }
            s.push(c);
        }
        s
    };
    match syntax {
        Syntax::Shell => shell_quote(path),
        // Double quotes and backslash escapes; `$` starts a variable in both, `%` a systemd specifier
        Syntax::Dinit => format!("\"{}\"", escaped("\\\"").replace('$', "$$")),
        Syntax::Systemd => format!("\"{}\"", escaped("\\\"").replace('$', "$$").replace('%', "%%")),
        // The Exec quoting, then the escaping of every string value, which doubles each backslash
        Syntax::Desktop => {
            format!("\"{}\"", escaped("\"`$\\")).replace('\\', "\\\\").replace('%', "%%")
        }
    }
}

/// The template with `exe` as the program, written the way that kind of file reads it.
pub fn render(template: &str, exe: &str) -> String {
    let text =
        TEMPLATES.iter().find(|(name, _)| *name == template).map(|(_, t)| *t).unwrap_or_default();
    text.replace("@AK980@", &quote(exe, syntax(template)))
}

/// The path of the program for a service file; one with a line break or another control character
/// cannot be written into any of them.
fn service_exe() -> Result<String> {
    let exe = executable();
    if exe.chars().any(char::is_control) {
        return Err(Error::invalid(tr!(
            "The path to the program cannot be used in a service: {path}",
            path = exe
        )));
    }
    Ok(exe)
}

pub fn detect_init() -> &'static str {
    let pid1 = fs::read_to_string("/proc/1/comm").unwrap_or_default();
    let pid1 = pid1.trim();
    if Path::new("/run/systemd/system").is_dir() {
        "systemd"
    } else if pid1 == "dinit" {
        "dinit"
    } else if Path::new("/run/openrc").is_dir() {
        "openrc"
    } else if pid1 == "runit" || pid1 == "runit-init" || Path::new("/run/runit").is_dir() {
        "runit"
    } else if pid1 == "s6-svscan" || Path::new("/run/s6-rc").is_dir() {
        "s6"
    } else {
        "unknown"
    }
}

/// The command lines of this user's processes.
fn own_processes() -> Vec<Vec<String>> {
    // SAFETY: getuid has no preconditions
    let uid = unsafe { libc::getuid() };
    let Ok(entries) = fs::read_dir("/proc") else { return vec![] };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter(|e| e.metadata().is_ok_and(|m| m.uid() == uid))
        .filter_map(|e| fs::read(e.path().join("cmdline")).ok())
        .map(|raw| {
            raw.split(|b| *b == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect()
        })
        .collect()
}

fn program_is(args: &[String], name: &str) -> bool {
    args.first().is_some_and(|a| Path::new(a).file_name().is_some_and(|n| n == name))
}

fn lexists(path: impl AsRef<Path>) -> bool {
    path.as_ref().symlink_metadata().is_ok()
}

// ------------------------------------------------------------ the agent process

/// The PID of the running agent, from its instance lock, if that process really is our agent.
pub fn agent_pid() -> Option<i32> {
    if !runtime::agent_running() {
        return None;
    }
    let pid: i32 = fs::read_to_string(runtime::lock_path("agent")).ok()?.trim().parse().ok()?;
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args: Vec<&[u8]> = cmdline.split(|b| *b == 0).collect();
    let ours = args.iter().any(|a| *a == b"agent")
        && args.iter().any(|a| a.windows(5).any(|w| w == b"ak980"));
    ours.then_some(pid)
}

pub fn start_agent_now() -> Result<()> {
    if runtime::agent_running() {
        return Ok(());
    }
    let log = paths::state_home().join("ak980.log");
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir)?;
    }
    let out = fs::OpenOptions::new().create(true).append(true).open(&log)?;
    let mut cmd = Command::new(executable());
    cmd.arg("agent").stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
    // SAFETY: setsid only detaches the child from the agent's session
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn()?;
    Ok(())
}

/// Stops the agent that holds the instance lock: by its PID, never by a name pattern, so nothing
/// else in the session can be hit.
pub fn stop_agent_now() {
    if let Some(pid) = agent_pid() {
        // SAFETY: a plain signal to a process we just identified
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

// ------------------------------------------------------------ listing

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub id: String,
    /// English; translate with `i18n::tr`.
    pub title: &'static str,
    /// English; translate with `i18n::tr`.
    pub detail: &'static str,
    /// session, user or system
    pub scope: &'static str,
    pub available: bool,
    pub enabled: bool,
}

pub const USER_METHODS: [&str; 4] = ["session", "systemd-user", "dinit-user", "runit-user"];

pub fn methods() -> Vec<Method> {
    let init = detect_init();
    let mut out = vec![Method {
        id: "session".into(),
        title: "Start with the desktop session",
        detail: "XDG autostart. The full agent, with any init system.",
        scope: "session",
        available: true,
        enabled: Xdg::real().enabled(),
    }];
    if systemd_user_available() {
        out.push(Method {
            id: "systemd-user".into(),
            title: "systemd user service",
            detail: "The full agent, managed with systemctl --user.",
            scope: "user",
            available: true,
            enabled: systemd_user_enabled(),
        });
    }
    if which("dinitctl").is_some() {
        let available = dinit_user_available();
        let mut m = Method {
            id: "dinit-user".into(),
            title: "dinit user service",
            detail: "The full agent, managed with dinitctl --user.",
            scope: "user",
            available,
            enabled: available && dinit_user_enabled(),
        };
        if !available {
            m.detail = "Needs a dinit of your own, started at login by turnstile (seatd or elogind) or userspawn (elogind).";
        }
        out.push(m);
    }
    if which("runsvdir").is_some() {
        let available = user_runsvdir().is_some();
        let mut m = Method {
            id: "runit-user".into(),
            title: "runit user service",
            detail: "The full agent, supervised by your own runsvdir.",
            scope: "user",
            available,
            enabled: available && runit_user_enabled(),
        };
        if !available {
            m.detail = "Needs a runsvdir of your own, started at login by turnstile or userspawn.";
        }
        out.push(m);
    }
    if !system_files(init).is_empty() {
        out.push(Method {
            id: format!("system-{init}"),
            title: "System service ({init})",
            detail: "Clock only, also before you log in. Needs root rights once.",
            scope: "system",
            available: true,
            enabled: system_enabled(init),
        });
    }
    out
}

/// The native per-user service manager when there is one, session autostart otherwise.
pub fn preferred_user_method() -> String {
    methods()
        .into_iter()
        .find(|m| m.scope == "user" && m.available)
        .map(|m| m.id)
        .unwrap_or_else(|| "session".into())
}

/// Enables one way to start the agent; once it is on, the other per-user ways are turned off, so one
/// agent runs. They stay as they were when it cannot be turned on, so a failure never leaves the user
/// without the agent they had.
pub fn enable(method_id: &str) -> Result<()> {
    match method_id {
        "session" => Xdg::real().enable(true),
        "systemd-user" => systemd_user_enable(),
        "dinit-user" => dinit_user_enable(),
        "runit-user" => runit_user_enable(),
        id if id.starts_with("system-") => {
            let init = &id["system-".len()..];
            let writes = system_writes(init, &service_exe()?)?;
            run_as_root(&system_script(init, true, &writes))
        }
        id => Err(Error::invalid(id.to_string())),
    }?;
    if USER_METHODS.contains(&method_id) {
        let mut stopped = false;
        for other in USER_METHODS.iter().filter(|m| **m != method_id) {
            stopped |= disable_user(other).unwrap_or(false);
        }
        // A service manager's agent stops with its service. A new one started by a service manager
        // waited for it as a standby; the session's starts only while none runs, so it starts now
        if method_id == "session" && stopped {
            let deadline = Instant::now() + Duration::from_secs(3);
            while runtime::agent_running() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(100));
            }
            start_agent_now()?;
        }
    }
    Ok(())
}

/// Turns a per-user way off if it is on; `true` when it was on (its agent stops with it).
fn disable_user(method_id: &str) -> Result<bool> {
    match method_id {
        "session" if Xdg::real().enabled() => Xdg::real().disable(false).map(|_| false),
        "systemd-user" if systemd_user_available() && systemd_user_enabled() => {
            systemd_user_disable();
            Ok(true)
        }
        "dinit-user" if which("dinitctl").is_some() && dinit_user_enabled() => {
            dinit_user_disable();
            Ok(true)
        }
        "runit-user" if runit_user_enabled() => {
            runit_user_disable();
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub fn disable(method_id: &str) -> Result<()> {
    match method_id {
        "session" => Xdg::real().disable(true),
        "systemd-user" => {
            systemd_user_disable();
            Ok(())
        }
        "dinit-user" => {
            dinit_user_disable();
            Ok(())
        }
        "runit-user" => {
            runit_user_disable();
            Ok(())
        }
        id if id.starts_with("system-") => {
            run_as_root(&system_script(&id["system-".len()..], false, &[]))
        }
        id => Err(Error::invalid(id.to_string())),
    }
}

/// What the tests of every part of this module share.
#[cfg(test)]
pub(crate) mod testing {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    pub fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ak980-service-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// An executable file at `dir/rel`, for checkers that look for the program.
    pub fn program(dir: &Path, rel: &str) -> String {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::check::shell_syntax;
    use super::*;

    #[test]
    fn templates_render() {
        for (name, _) in TEMPLATES {
            let text = render(name, "/opt/ak980");
            assert!(!text.contains("@AK980@"), "{name} keeps the placeholder");
        }
        assert!(
            render("systemd/ak980-agent.service", "/opt/ak980")
                .contains("ExecStart=/opt/ak980 agent\n")
        );
    }

    #[test]
    fn every_file_quotes_the_path_its_own_way() {
        let p = "/home/x/My Apps/ak980.AppImage";
        assert_eq!(quote(p, Syntax::Shell), "'/home/x/My Apps/ak980.AppImage'");
        assert_eq!(quote(p, Syntax::Dinit), "\"/home/x/My Apps/ak980.AppImage\"");
        assert_eq!(quote(p, Syntax::Systemd), "\"/home/x/My Apps/ak980.AppImage\"");
        assert_eq!(quote(p, Syntax::Desktop), "\"/home/x/My Apps/ak980.AppImage\"");
        let odd = r#"/x/a"b$c%d\e"#;
        assert_eq!(quote(odd, Syntax::Dinit), r#""/x/a\"b$$c%d\\e""#);
        assert_eq!(quote(odd, Syntax::Systemd), r#""/x/a\"b$$c%%d\\e""#);
        assert_eq!(quote(odd, Syntax::Desktop), r#""/x/a\\"b\\$c%%d\\\\e""#);
        assert_eq!(syntax("dinit/user/ak980-agent"), Syntax::Dinit);
        assert_eq!(syntax("runit/ak980d/run"), Syntax::Shell);
    }

    #[test]
    fn service_scripts_are_valid_shell() {
        for template in
            ["openrc/ak980d", "runit/ak980d/run", "runit/user/ak980-agent/run", "s6/ak980d-srv/run"]
        {
            shell_syntax(&render(template, "/usr/bin/ak980")).unwrap();
            shell_syntax(&render(template, "/opt/My Apps/ak980")).unwrap();
        }
        assert!(shell_syntax("if true; then\n").is_err());
    }

    #[test]
    fn session_method_always_offered() {
        assert_eq!(methods()[0].id, "session");
    }
}
