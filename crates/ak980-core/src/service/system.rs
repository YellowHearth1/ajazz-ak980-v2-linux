//! System services (root, the clock only) of systemd, OpenRC, dinit, runit and s6.

use std::path::Path;

use crate::process::{run, shell_quote};
use crate::{Error, Result, tr};

use super::check::{root_only, shell_syntax};
use super::dinit::{dinit_accepts, dinit_version, fit_dinit};
use super::{SHORT, lexists, plain, render};

// ------------------------------------------------------------ system services (root)

/// (template, destination, packaged copy that makes writing unnecessary, mode)
pub type SystemFile = (&'static str, &'static str, Option<&'static str>, u32);

/// The files of each init system's service.
pub const SYSTEM_FILES: &[(&str, &[SystemFile])] = &[
    (
        "systemd",
        &[(
            "systemd/ak980d.service",
            "/etc/systemd/system/ak980d.service",
            Some("/usr/lib/systemd/system/ak980d.service"),
            0o644,
        )],
    ),
    ("openrc", &[("openrc/ak980d", "/etc/init.d/ak980d", None, 0o755)]),
    ("dinit", &[("dinit/ak980d", "/etc/dinit.d/ak980d", None, 0o644)]),
    ("runit", &[("runit/ak980d/run", "{runit_sv}/ak980d/run", None, 0o755)]),
    (
        "s6",
        &[
            ("s6/ak980d-srv/type", "/etc/s6/sv/ak980d-srv/type", None, 0o644),
            ("s6/ak980d-srv/run", "/etc/s6/sv/ak980d-srv/run", None, 0o755),
            (
                "s6/ak980d-srv/dependencies.d/base",
                "/etc/s6/sv/ak980d-srv/dependencies.d/base",
                None,
                0o644,
            ),
        ],
    ),
];

pub const INIT_TITLES: [(&str, &str); 5] = [
    ("systemd", "systemd"),
    ("openrc", "OpenRC"),
    ("dinit", "dinit"),
    ("runit", "runit"),
    ("s6", "s6"),
];

pub(super) fn system_files(init: &str) -> &'static [SystemFile] {
    SYSTEM_FILES.iter().find(|(name, _)| *name == init).map(|(_, files)| *files).unwrap_or(&[])
}

/// (service definitions, enabled services) for Artix-style or Void-style runit. On Artix the link
/// goes into the default runlevel, where its own packages put theirs, so it outlasts a reboot.
fn runit_dirs() -> (&'static str, &'static str) {
    if Path::new("/etc/runit/runsvdir/default").is_dir() {
        ("/etc/runit/sv", "/etc/runit/runsvdir/default")
    } else if Path::new("/etc/runit/sv").is_dir() {
        ("/etc/runit/sv", "/run/runit/service")
    } else {
        ("/etc/sv", "/var/service")
    }
}

pub fn system_enabled(init: &str) -> bool {
    match init {
        "systemd" => {
            run(&["systemctl", "is-enabled", "ak980d.service"], SHORT).stdout.trim() == "enabled"
        }
        "openrc" => lexists("/etc/runlevels/default/ak980d"),
        "dinit" => lexists("/etc/dinit.d/boot.d/ak980d"),
        "runit" => lexists(Path::new(runit_dirs().1).join("ak980d")),
        "s6" => lexists("/etc/s6/adminsv/default/contents.d/ak980d-srv"),
        _ => false,
    }
}

/// A file a system service needs written: (destination, contents, mode).
pub type FileToWrite = (String, String, u32);

/// The files that enabling the system service of `init` has to write, each checked first: by dinit's
/// checker, or by `sh -n` for scripts. Files that a package ships or that are there already stay as
/// they are; they belong to the package or to whoever wrote them.
pub(super) fn system_writes(init: &str, exe: &str) -> Result<Vec<FileToWrite>> {
    let (sv, _) = runit_dirs();
    let mut writes = vec![];
    for (template, dest, packaged, mode) in system_files(init) {
        let dest = dest.replace("{runit_sv}", sv);
        if packaged.is_some_and(|p| Path::new(p).exists()) || lexists(&dest) {
            continue;
        }
        if !plain(exe) || !root_only(Path::new(exe)) {
            return Err(Error::invalid(tr!(
                "A system service may only start a program that nobody but root can change. Install the package, or copy the program to /usr/local/bin and start it from there (now: {path}).",
                path = exe
            )));
        }
        let mut text = render(template, exe);
        if init == "dinit" {
            text = fit_dinit(&text, dinit_version());
            dinit_accepts("ak980d", &text)?;
        } else if mode & 0o111 != 0 {
            shell_syntax(&text)?;
        }
        writes.push((dest, text, *mode));
    }
    Ok(writes)
}

/// Shell script (run as root) that writes `writes` and enables, or disables, the system service.
/// Each file goes in with one rename; a service the init system refuses is taken out again, so
/// that nothing it cannot load stays where boot would look for it.
pub fn system_script(init: &str, enable: bool, writes: &[FileToWrite]) -> String {
    let (sv, active) = runit_dirs();
    let mut lines = vec!["set -e".to_string()];
    for (dest, text, mode) in writes {
        let parent =
            Path::new(dest).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let new = shell_quote(&format!("{dest}.ak980-new"));
        lines.push(format!("mkdir -p {}", shell_quote(&parent)));
        lines.push(format!("cat > {new} <<'AK980_EOF'\n{text}AK980_EOF"));
        lines.push(format!("chmod {mode:o} {new}"));
        lines.push(format!("mv -f {new} {}", shell_quote(dest)));
    }
    let written: Vec<String> = writes.iter().map(|(dest, ..)| shell_quote(dest)).collect();
    let undo =
        if written.is_empty() { String::new() } else { format!("rm -f {}; ", written.join(" ")) };
    let command = match (init, enable) {
        ("systemd", true) => "systemctl daemon-reload && systemctl enable --now ak980d.service".to_string(),
        ("systemd", false) => "systemctl disable --now ak980d.service".into(),
        ("openrc", true) => "rc-update add ak980d default && rc-service ak980d start".into(),
        ("openrc", false) => "rc-service ak980d stop || true\nrc-update del ak980d default".into(),
        // dinit loads the description before it links it into boot.d
        ("dinit", true) => format!("dinitctl enable ak980d || {{ {undo}exit 1; }}"),
        ("dinit", false) => "dinitctl disable ak980d || true\ndinitctl stop ak980d || true".into(),
        ("runit", true) => format!("ln -sfn {sv}/ak980d {active}/ak980d"),
        ("runit", false) => format!("rm -f {active}/ak980d"),
        // s6-rc compiles every service at once: one that does not compile leaves the bundle again,
        // or no later change to any service would go through
        ("s6", true) => "s6-service add default ak980d-srv\n\
                         s6-db-reload || { s6-service delete default ak980d-srv; s6-db-reload || true; exit 1; }".into(),
        ("s6", false) => "s6-service delete default ak980d-srv && s6-db-reload".into(),
        _ => "true".into(),
    };
    lines.push(command);
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::service::testing::{program, temp};

    #[test]
    fn system_scripts() {
        let writes =
            vec![("/etc/dinit.d/ak980d".to_string(), "type = process\n".to_string(), 0o644)];
        for (init, _) in SYSTEM_FILES {
            let on = system_script(init, true, &[]);
            let off = system_script(init, false, &[]);
            assert!(on.starts_with("set -e\n") && off.starts_with("set -e\n"));
            assert_ne!(on, off, "{init}");
            shell_syntax(&on).unwrap();
            shell_syntax(&off).unwrap();
        }
        let on = system_script("dinit", true, &writes);
        shell_syntax(&on).unwrap();
        // written next to its place, moved in with one rename, and taken out again if dinit refuses it
        assert!(on.contains(
            "cat > /etc/dinit.d/ak980d.ak980-new <<'AK980_EOF'\ntype = process\nAK980_EOF\n"
        ));
        assert!(on.contains("mv -f /etc/dinit.d/ak980d.ak980-new /etc/dinit.d/ak980d\n"));
        assert!(on.ends_with("dinitctl enable ak980d || { rm -f /etc/dinit.d/ak980d; exit 1; }\n"));
        assert!(
            system_script("s6", true, &[])
                .contains("s6-db-reload || { s6-service delete default ak980d-srv;")
        );
        assert!(
            system_script("openrc", true, &[])
                .ends_with("rc-update add ak980d default && rc-service ak980d start\n")
        );
    }

    #[test]
    fn system_services_only_start_what_root_owns() {
        assert!(root_only(Path::new("/bin/sh")));
        let d = temp("owner");
        let mine = program(&d, "ak980");
        assert!(!root_only(Path::new(&mine)), "a program the user can change");
        assert!(!root_only(Path::new("/nonexistent/ak980")));
        let refused = system_writes("dinit", &mine);
        assert!(
            refused.is_err() || lexists("/etc/dinit.d/ak980d"),
            "refused unless there is nothing to write"
        );
        let _ = fs::remove_dir_all(d);
    }
}
