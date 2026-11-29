//! Starting the agent with the user: session autostart (XDG), a systemd user service, or the
//! user's own runsvdir.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::files::write_atomic;
use crate::process::{check, run, which};
use crate::{Error, Result, paths, tr};

use super::check::shell_syntax;
use super::{
    SHORT, own_processes, program_is, render, service_exe, start_agent_now, stop_agent_now,
};

// ------------------------------------------------------------ session autostart (XDG)

const XDG_SYSTEM: &str = "/etc/xdg/autostart/ak980-agent.desktop";
const XDG_HIDDEN: &str =
    "[Desktop Entry]\nType=Application\nName=Ajazz AK980 V2 agent\nHidden=true\n";

/// The autostart entries: the user's own and the one a package installs.
pub struct Xdg {
    pub user: PathBuf,
    pub system: PathBuf,
}

impl Xdg {
    pub fn real() -> Self {
        Self {
            user: paths::config_home().join("autostart").join("ak980-agent.desktop"),
            system: XDG_SYSTEM.into(),
        }
    }

    fn hidden(path: &Path) -> bool {
        match fs::read_to_string(path) {
            Ok(text) => {
                text.contains("Hidden=true") || text.contains("X-GNOME-Autostart-enabled=false")
            }
            Err(_) => true,
        }
    }

    pub fn enabled(&self) -> bool {
        if self.user.exists() {
            return !Self::hidden(&self.user);
        }
        self.system.exists() && !Self::hidden(&self.system)
    }

    pub fn enable(&self, start: bool) -> Result<()> {
        if self.system.exists() {
            if self.user.exists() {
                fs::remove_file(&self.user)?; // the packaged entry applies again
            }
        } else {
            write_atomic(&self.user, &render("xdg/ak980-agent.desktop", &service_exe()?))?;
        }
        if start {
            start_agent_now()?;
        }
        Ok(())
    }

    pub fn disable(&self, stop: bool) -> Result<()> {
        if self.system.exists() {
            write_atomic(&self.user, XDG_HIDDEN)?;
        } else if self.user.exists() {
            fs::remove_file(&self.user)?;
        }
        if stop {
            stop_agent_now();
        }
        Ok(())
    }
}

// ------------------------------------------------------------ systemd user service

const SYSTEMD_USER_PACKAGED: &str = "/usr/lib/systemd/user/ak980-agent.service";

fn systemd_user_unit() -> PathBuf {
    paths::config_home().join("systemd").join("user").join("ak980-agent.service")
}

pub fn systemd_user_available() -> bool {
    which("systemctl").is_some() && Path::new("/run/systemd/system").is_dir()
}

pub fn systemd_user_enabled() -> bool {
    run(&["systemctl", "--user", "is-enabled", "ak980-agent.service"], SHORT).stdout.trim()
        == "enabled"
}

/// systemd loads a unit before it enables it and never holds up the boot for a unit it cannot load.
pub fn systemd_user_enable() -> Result<()> {
    if !Path::new(SYSTEMD_USER_PACKAGED).exists() {
        let unit = systemd_user_unit();
        let text = render("systemd/ak980-agent.service", &service_exe()?);
        if fs::read_to_string(&unit).ok().as_deref() != Some(text.as_str()) {
            write_atomic(&unit, &text)?;
            run(&["systemctl", "--user", "daemon-reload"], SHORT);
        }
    }
    check(run(&["systemctl", "--user", "enable", "--now", "ak980-agent.service"], SHORT))
}

pub fn systemd_user_disable() {
    run(&["systemctl", "--user", "disable", "--now", "ak980-agent.service"], SHORT);
}

// ------------------------------------------------------------ runit user service

/// The directory that this user's own runsvdir supervises, if one runs: turnstile's runit backend
/// uses `~/.config/service`, userspawn's runit setup a directory of its choice.
pub(super) fn user_runsvdir() -> Option<PathBuf> {
    own_processes()
        .into_iter()
        .find(|args| program_is(args, "runsvdir"))
        .and_then(|args| args[1..].iter().find(|a| !a.starts_with('-')).map(PathBuf::from))
        .filter(|dir| dir.is_dir())
}

pub fn runit_user_enabled() -> bool {
    user_runsvdir().is_some_and(|dir| dir.join("ak980-agent").join("run").is_file())
}

/// A service directory that runsvdir takes up within five seconds. A new one appears whole: it is
/// built under a name runsvdir skips (a leading dot) and then renamed. A broken script would only
/// be restarted once a second; it cannot hold anything else up.
fn runit_install(dir: &Path, script: &str) -> Result<()> {
    shell_syntax(script)?;
    let service = dir.join("ak980-agent");
    if service.is_dir() {
        write_atomic(&service.join("run"), script)?;
        return Ok(fs::set_permissions(service.join("run"), fs::Permissions::from_mode(0o755))?);
    }
    let staging = dir.join(".ak980-agent.new");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir(&staging)?;
    write_atomic(&staging.join("run"), script)?;
    fs::set_permissions(staging.join("run"), fs::Permissions::from_mode(0o755))?;
    Ok(fs::rename(&staging, &service)?)
}

/// Takes the service directory away; runsvdir then stops what ran from it.
fn runit_remove(dir: &Path) {
    let service = dir.join("ak980-agent");
    if !service.is_dir() {
        return;
    }
    run(&["sv", "down", &service.to_string_lossy()], SHORT);
    let gone = dir.join(".ak980-agent.old");
    let _ = fs::remove_dir_all(&gone);
    if fs::rename(&service, &gone).is_ok() {
        let _ = fs::remove_dir_all(&gone);
    }
}

pub fn runit_user_enable() -> Result<()> {
    let Some(dir) = user_runsvdir() else {
        return Err(Error::invalid(tr!(
            "No runsvdir runs for this user: start one with turnstile or userspawn."
        )));
    };
    runit_install(&dir, &render("runit/user/ak980-agent/run", &service_exe()?))
}

pub fn runit_user_disable() {
    if let Some(dir) = user_runsvdir() {
        runit_remove(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::testing::temp;

    #[test]
    fn runit_user_service_comes_and_goes_whole() {
        let d = temp("runsvdir");
        let script = render("runit/user/ak980-agent/run", "/usr/bin/ak980");
        assert!(script.contains("exec chpst -e \"$TURNSTILE_ENV_DIR\" /usr/bin/ak980 agent"));
        runit_install(&d, &script).unwrap();
        let run_file = d.join("ak980-agent/run");
        assert_eq!(fs::read_to_string(&run_file).unwrap(), script);
        assert_ne!(fs::metadata(&run_file).unwrap().permissions().mode() & 0o111, 0, "executable");
        runit_install(&d, &script.replace("/usr/bin/ak980", "/opt/ak980")).unwrap(); // in place
        assert!(fs::read_to_string(&run_file).unwrap().contains("/opt/ak980 agent"));
        assert!(runit_install(&d, "if true; then\n").is_err(), "a broken script is not installed");
        runit_remove(&d);
        assert_eq!(
            fs::read_dir(&d).unwrap().count(),
            0,
            "nothing stays, not even a hidden directory"
        );
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn xdg_without_packaged_entry() {
        let d = temp("plain");
        let x = Xdg { user: d.join("user/ak980-agent.desktop"), system: d.join("missing.desktop") };
        assert!(!x.enabled());
        x.enable(false).unwrap();
        assert!(x.enabled() && fs::read_to_string(&x.user).unwrap().contains(" agent"));
        x.disable(false).unwrap();
        assert!(!x.enabled() && !x.user.exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn xdg_with_packaged_entry() {
        let d = temp("packaged");
        let x = Xdg { user: d.join("user/ak980-agent.desktop"), system: d.join("system.desktop") };
        fs::write(&x.system, render("xdg/ak980-agent.desktop", "/usr/bin/ak980")).unwrap();
        assert!(x.enabled());
        x.disable(false).unwrap(); // a Hidden=true override, the packaged file stays
        assert!(!x.enabled() && x.system.exists());
        x.enable(false).unwrap(); // the override goes, the packaged entry applies again
        assert!(x.enabled() && !x.user.exists());
        let _ = fs::remove_dir_all(d);
    }
}
