//! dinit: its own checker, the user's running instance and where it looks, and the user service.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::files::write_atomic;
use crate::process::{Output, check, run, which};
use crate::{Error, Result, paths, runtime, tr};

use super::check::scratch_dir;
use super::{SHORT, lexists, own_processes, program_is, render, service_exe};

// ------------------------------------------------------------ dinit

/// dinit's own checker: `dinit-check` since dinit 0.20, `dinitcheck` before.
fn dinit_checker() -> Option<PathBuf> {
    which("dinit-check").or_else(|| which("dinitcheck"))
}

/// The installed dinit's (major, minor) version, from `Dinit version 0.22.1.`
pub(super) fn dinit_version() -> Option<(u32, u32)> {
    which("dinit")?;
    parse_dinit_version(&run(&["dinit", "--version"], Duration::from_secs(3)).stdout)
}

fn parse_dinit_version(text: &str) -> Option<(u32, u32)> {
    let version = text.lines().next()?.split_whitespace().nth(2)?;
    let mut parts = version.trim_end_matches('.').split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Our description with only the settings this dinit knows: `log-type` came with 0.17, and an
/// unknown setting makes the whole description unloadable.
pub(super) fn fit_dinit(text: &str, version: Option<(u32, u32)>) -> String {
    if version.is_some_and(|v| v >= (0, 17)) {
        return text.to_string();
    }
    text.lines()
        .filter(|l| !l.trim_start().starts_with("log-type"))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Whether dinit's checker reads `text` as the description `name` without a single error or
/// warning (a program that is not there is a warning too). `Ok(false)`: there is no checker.
pub(super) fn dinit_accepts(name: &str, text: &str) -> Result<bool> {
    let Some(checker) = dinit_checker() else { return Ok(false) };
    let dir = scratch_dir("dinit-check")?;
    fs::write(dir.join(name), text)?;
    let r = run(&[&checker.to_string_lossy(), "-d", &dir.to_string_lossy(), name], SHORT);
    let _ = fs::remove_dir_all(&dir);
    if r.code == 0 {
        return Ok(true);
    }
    let found: Vec<&str> = r
        .stdout
        .lines()
        .chain(r.stderr.lines())
        .filter(|l| l.contains("error") || l.contains("warning") || l.contains("unknown"))
        .collect();
    Err(Error::invalid(tr!(
        "dinit does not accept the service description, so it was not written:\n{msg}",
        msg = found.join("\n")
    )))
}

/// The service directories of a dinit started with `args`, in its order of search: the ones it was
/// given (turnstile gives its generated `boot` first, then `~/.config/dinit.d` and the system's),
/// or dinit's defaults for a user (a plain `dinit --user`, as userspawn starts it).
fn dinit_dirs(args: &[String]) -> Vec<PathBuf> {
    let mut dirs = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--services-dir" || a == "-d" {
            dirs.extend(it.next().map(PathBuf::from));
        } else if let Some(d) = a.strip_prefix("--services-dir=") {
            dirs.push(d.into());
        }
    }
    if dirs.is_empty() {
        dirs = vec![
            paths::config_home().join("dinit.d"),
            "/etc/dinit.d/user".into(),
            "/usr/lib/dinit.d/user".into(),
            "/usr/local/lib/dinit.d/user".into(),
        ];
    }
    dirs
}

/// What `boot` waits for, as `dinitctl enable` finds it: the `waits-for.d` of the first `boot`
/// description in `dirs`, relative to that description's directory.
fn boot_dir(dirs: &[PathBuf]) -> Option<PathBuf> {
    let boot = dirs.iter().map(|d| d.join("boot")).find(|p| p.is_file())?;
    let text = fs::read_to_string(&boot).ok()?;
    text.lines().find_map(|line| {
        let line = line.split(" #").next().unwrap_or_default().trim();
        let value = line
            .strip_prefix("waits-for.d")?
            .trim_start()
            .strip_prefix(['=', ':'])?
            .trim()
            .trim_matches('"');
        let path = Path::new(value);
        Some(if path.is_absolute() { path.to_path_buf() } else { boot.parent()?.join(path) })
    })
}

/// A dinit instance whose services we manage: the user's own, or a private one in the tests.
struct Dinit {
    /// The directory our descriptions go to.
    dir: PathBuf,
    /// Where the links of the services that `boot` waits for are.
    boot_dir: PathBuf,
    /// What dinitctl needs to reach this instance.
    ctl: Vec<String>,
}

impl Dinit {
    /// The user's running dinit, whoever started it; without one, where dinit looks by default.
    fn user() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let runtime = runtime::runtime_dir();
        let dirs = own_processes()
            .into_iter()
            .find(|args| {
                program_is(args, "dinit") && args.iter().any(|a| a == "--user" || a == "-u")
            })
            .map(|args| dinit_dirs(&args[1..]))
            .unwrap_or_else(|| dinit_dirs(&[]));
        // The first one of the user's own, not turnstile's generated one in the runtime directory
        let dir = dirs
            .iter()
            .find(|d| d.starts_with(&home) && !d.starts_with(&runtime))
            .cloned()
            .unwrap_or_else(|| paths::config_home().join("dinit.d"));
        let boot_dir = boot_dir(&dirs).unwrap_or_else(|| dir.join("boot.d"));
        Self { dir, boot_dir, ctl: vec!["--user".into()] }
    }

    fn ctl(&self, args: &[&str]) -> Output {
        let mut argv = vec!["dinitctl"];
        argv.extend(self.ctl.iter().map(String::as_str));
        argv.extend(args);
        run(&argv, SHORT)
    }

    /// A link whose description has gone (with the package that shipped it, say) does not count:
    /// dinit skips it at boot.
    fn enabled(&self, name: &str) -> bool {
        self.boot_dir.join(name).exists()
    }

    /// Puts `text` in place as the description `name` once dinit's checker has accepted it.
    /// Returns whether a description went in that nothing has checked yet (there is no checker):
    /// the running dinit judges that one when the service is enabled.
    fn write(&self, name: &str, text: &str) -> Result<bool> {
        let path = self.dir.join(name);
        if fs::read_to_string(&path).is_ok_and(|old| old == text) {
            return Ok(false);
        }
        let checked = dinit_accepts(name, text)?;
        if !checked && lexists(&path) {
            // This one may be linked from boot.d already, and dinit loads it only at the next boot
            return Err(Error::invalid(tr!(
                "dinit-check is not installed, so the new service description cannot be checked. Remove {path} and try again.",
                path = path.display()
            )));
        }
        write_atomic(&path, text)?;
        // A loaded service takes the new description now, or when it next starts
        let _ = self.ctl(&["reload", name]);
        Ok(!checked)
    }

    /// Enables `name` (dinit loads it first and refuses one it cannot load); a description we just
    /// wrote unchecked goes again if dinit refused it.
    fn enable(&self, name: &str, unchecked: bool) -> Result<()> {
        // dinitctl answers "already enabled" to any link of that name, even one to a description
        // that has gone, so such a link makes way for the new one (and comes back if dinit refuses)
        let link = self.boot_dir.join(name);
        let stale = fs::read_link(&link).ok().filter(|_| !link.exists());
        if stale.is_some() {
            let _ = fs::remove_file(&link);
        }
        let r = self.ctl(&["enable", name]);
        if r.code != 0 {
            if let Some(target) = stale.filter(|_| !lexists(&link)) {
                let _ = std::os::unix::fs::symlink(target, &link);
            }
            if unchecked && !self.enabled(name) {
                let _ = fs::remove_file(self.dir.join(name));
            }
        }
        check(r)
    }

    fn disable(&self, name: &str) {
        self.ctl(&["disable", name]);
        self.ctl(&["stop", name]);
        // Without a running instance dinitctl cannot reach boot.d; the link goes all the same
        let link = self.boot_dir.join(name);
        if lexists(&link) {
            let _ = fs::remove_file(link);
        }
    }
}

// ------------------------------------------------------------ dinit user service

const DINIT_USER_PACKAGED: &str = "/etc/dinit.d/user/ak980-agent";

pub fn dinit_user_available() -> bool {
    which("dinitctl").is_some()
        && run(&["dinitctl", "--user", "list"], Duration::from_secs(3)).code == 0
}

pub fn dinit_user_enabled() -> bool {
    Dinit::user().enabled("ak980-agent")
}

pub fn dinit_user_enable() -> Result<()> {
    let d = Dinit::user();
    let mut unchecked = false;
    if !Path::new(DINIT_USER_PACKAGED).exists() {
        let text = fit_dinit(&render("dinit/user/ak980-agent", &service_exe()?), dinit_version());
        unchecked = d.write("ak980-agent", &text)?;
    }
    d.enable("ak980-agent", unchecked)
}

pub fn dinit_user_disable() {
    Dinit::user().disable("ak980-agent");
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use super::*;
    use crate::process::shell_quote;
    use crate::service::testing::{program, temp};

    #[test]
    fn dinit_versions() {
        assert_eq!(
            parse_dinit_version("Dinit version 0.22.1.\nSupported features: cgroups\n"),
            Some((0, 22))
        );
        assert_eq!(parse_dinit_version("Dinit version 0.16.1.\n"), Some((0, 16)));
        assert_eq!(parse_dinit_version(""), None);
        let text = render("dinit/user/ak980-agent", "/usr/bin/ak980");
        assert!(fit_dinit(&text, Some((0, 22))).contains("log-type"));
        let old = fit_dinit(&text, Some((0, 16)));
        assert!(!old.contains("log-type") && old.contains("command  = /usr/bin/ak980 agent\n"));
        assert!(
            !fit_dinit(&text, None).contains("log-type"),
            "unknown: only what every dinit knows"
        );
    }

    /// The descriptions as the installed dinit reads them, also with a path that needs quoting, and
    /// a broken one refused. Runs where dinit's checker is installed (CI installs dinit too).

    #[test]
    fn dinit_checker_accepts_ours_and_refuses_broken_ones() {
        if dinit_checker().is_none() {
            eprintln!("no dinit-check here; skipped");
            return;
        }
        let d = temp("dinit-check");
        let version = dinit_version();
        for exe in [program(&d, "bin/ak980"), program(&d, "My Apps/ak980 \"new\".AppImage")] {
            for (template, name) in
                [("dinit/user/ak980-agent", "ak980-agent"), ("dinit/ak980d", "ak980d")]
            {
                let text = fit_dinit(&render(template, &exe), version);
                assert!(dinit_accepts(name, &text).unwrap(), "{text}");
            }
        }
        assert!(
            dinit_accepts("x", "type = process\ncommand = /bin/sh\nbogus-setting = 1\n").is_err()
        );
        // What the checker of dinit 0.22 warns about too; older ones may not look at the program
        if version >= Some((0, 22)) {
            assert!(
                dinit_accepts("x", "type = process\ncommand = /nonexistent/ak980 agent\n").is_err(),
                "a missing program"
            );
            let shell_quoted = format!(
                "type = process\ncommand = {} agent\n",
                shell_quote(&program(&d, "a b/ak980"))
            );
            assert!(
                dinit_accepts("x", &shell_quoted).is_err(),
                "single quotes split the path in dinit"
            );
        }
        let _ = fs::remove_dir_all(d);
    }

    /// A private dinit instance, as turnstile runs one for each user: a description that does not
    /// load never gets into boot.d, a good one does, and disabling takes it out again.

    #[test]
    fn private_dinit_never_links_a_broken_service() {
        if which("dinit").is_none() || dinit_checker().is_none() {
            eprintln!("no dinit here; skipped");
            return;
        }
        let d = temp("dinit-instance");
        let sv = d.join("sv");
        fs::create_dir_all(sv.join("boot.d")).unwrap();
        fs::write(sv.join("boot"), "type = internal\nwaits-for.d: ./boot.d/\n").unwrap();
        let socket = d.join("s");
        let mut daemon = Command::new("dinit")
            .args([
                "-u",
                "-q",
                "-d",
                &sv.to_string_lossy(),
                "-p",
                &socket.to_string_lossy(),
                "boot",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let ready = Instant::now();
        while !socket.exists() && ready.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let dinit = Dinit {
            dir: sv.clone(),
            boot_dir: boot_dir(std::slice::from_ref(&sv)).unwrap(),
            ctl: vec!["-p".into(), socket.to_string_lossy().into_owned()],
        };

        let broken = "type = process\ncommand = /bin/sleep 60\nbogus-setting = 1\n";
        assert!(dinit.write("ak980-agent", broken).is_err());
        assert!(!sv.join("ak980-agent").exists(), "nothing written");
        assert!(dinit.enable("ak980-agent", false).is_err() && !dinit.enabled("ak980-agent"));

        let good = fit_dinit(&render("dinit/user/ak980-agent", "/bin/sleep"), dinit_version())
            .replace(" agent", " 60");
        assert!(
            !dinit.write("ak980-agent", &good).unwrap(),
            "checked, so not left for dinitctl to judge"
        );
        dinit.enable("ak980-agent", false).unwrap();
        assert!(dinit.enabled("ak980-agent"));

        // The link left by a description that went with its package: off, and switching on mends it
        let link = dinit.boot_dir.join("ak980-agent");
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(d.join("gone/ak980-agent"), &link).unwrap();
        assert!(!dinit.enabled("ak980-agent"));
        dinit.enable("ak980-agent", false).unwrap();
        assert!(dinit.enabled("ak980-agent"), "a fresh link to the description");

        dinit.disable("ak980-agent");
        assert!(!dinit.enabled("ak980-agent"));

        let _ = dinit.ctl(&["shutdown"]);
        let _ = daemon.kill(); // our own child, by its handle
        let _ = daemon.wait();
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn dinit_link_to_a_description_that_went_is_not_enabled() {
        let d = temp("dinit-stale");
        let boot = d.join("boot.d");
        fs::create_dir_all(&boot).unwrap();
        let dinit = Dinit { dir: d.clone(), boot_dir: boot.clone(), ctl: vec![] };
        std::os::unix::fs::symlink(d.join("gone/ak980-agent"), boot.join("ak980-agent")).unwrap();
        assert!(!dinit.enabled("ak980-agent"));
        fs::write(d.join("ak980-agent"), "type = process\n").unwrap();
        fs::remove_file(boot.join("ak980-agent")).unwrap();
        std::os::unix::fs::symlink(d.join("ak980-agent"), boot.join("ak980-agent")).unwrap();
        assert!(dinit.enabled("ak980-agent"));
        let _ = fs::remove_dir_all(d);
    }

    /// turnstile names its directories and generates `boot` with an absolute `waits-for.d`;
    /// userspawn runs a plain `dinit --user` with `boot` in `~/.config/dinit.d`.

    #[test]
    fn user_dinit_directories_from_whoever_started_it() {
        let d = temp("user-dinit");
        let generated = d.join("run/dinit");
        let own = d.join("home/.config/dinit.d");
        fs::create_dir_all(&generated).unwrap();
        fs::create_dir_all(&own).unwrap();
        fs::write(generated.join("boot"), format!(
            "type = internal\ndepends-on = system\nwaits-for.d = {}\ndepends-on = login.target\n",
            own.join("boot.d").display())).unwrap();
        let args: Vec<String> = [
            "--user",
            "--ready-fd",
            "3",
            "--services-dir",
            &generated.to_string_lossy(),
            "--services-dir",
            &own.to_string_lossy(),
            "--services-dir",
            "/etc/dinit.d/user",
        ]
        .map(String::from)
        .to_vec();
        let dirs = dinit_dirs(&args);
        assert_eq!(dirs, vec![generated.clone(), own.clone(), PathBuf::from("/etc/dinit.d/user")]);
        assert_eq!(boot_dir(&dirs), Some(own.join("boot.d")), "turnstile");

        fs::remove_file(generated.join("boot")).unwrap();
        fs::write(
            own.join("boot"),
            "type = internal\nwaits-for.d: ./boot.d/  # what starts at login\n",
        )
        .unwrap();
        assert_eq!(boot_dir(std::slice::from_ref(&own)), Some(own.join("./boot.d/")), "userspawn");
        assert_eq!(
            dinit_dirs(&["--user".to_string()])[1],
            PathBuf::from("/etc/dinit.d/user"),
            "defaults"
        );
        assert!(program_is(&["/usr/bin/dinit".into(), "--user".into()], "dinit"));
        assert!(!program_is(&["dinitctl".into()], "dinit"));
        let _ = fs::remove_dir_all(d);
    }
}
