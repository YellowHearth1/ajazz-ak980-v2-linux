//! The programs that run (for switching profiles) and the ones launcher keys start.

use std::collections::HashSet;
use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use log::{info, warn};

use crate::config::Settings;

/// Lower-case names of running programs: /proc/<pid>/comm and the executable's file name.
pub fn running_processes() -> HashSet<String> {
    let mut names = HashSet::new();
    let Ok(entries) = fs::read_dir("/proc") else { return names };
    for e in entries.flatten() {
        if !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let dir = e.path();
        let Ok(comm) = fs::read_to_string(dir.join("comm")) else { continue };
        names.insert(comm.trim().to_lowercase());
        if let Ok(exe) = fs::read_link(dir.join("exe"))
            && let Some(name) = exe.file_name()
        {
            names.insert(name.to_string_lossy().to_lowercase());
        }
        if let Ok(cmdline) = fs::read(dir.join("cmdline")) {
            let first = cmdline.split(|b| *b == 0).next().unwrap_or_default();
            let first = String::from_utf8_lossy(&first[..first.len().min(512)]).replace('\\', "/");
            if let Some(name) = first.rsplit('/').next().filter(|n| !n.is_empty()) {
                names.insert(name.to_lowercase());
            }
        }
    }
    names
}

pub fn matching_profile(settings: &Settings, names: &HashSet<String>) -> Option<String> {
    settings
        .rules
        .iter()
        .find(|r| names.contains(&r.process.trim().to_lowercase()))
        .map(|r| r.profile.clone())
}

/// Starts a launcher key's program or link, detached from the agent.
pub fn run_launcher(command: &str) {
    let cmd = command.trim();
    if cmd.is_empty() {
        return;
    }
    let mut c = if cmd.contains("://") && !cmd.contains(' ') {
        let mut c = Command::new("xdg-open");
        c.arg(cmd);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    };
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid only detaches the child from the agent's session
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match c.spawn() {
        Ok(mut child) => {
            info!("launched: {cmd}");
            // Collect the exit status, or every launch would leave a zombie behind
            std::thread::spawn(move || child.wait());
        }
        Err(e) => warn!("cannot launch {cmd}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::config::Rule;

    use super::*;

    #[test]
    fn processes_and_rules() {
        let me = fs::read_to_string("/proc/self/comm").unwrap().trim().to_lowercase();
        let names = running_processes();
        assert!(names.contains(&me), "{me} missing");
        let s = Settings {
            rules: vec![Rule { process: " CS2 ".into(), profile: "Game".into() }],
            ..Settings::default()
        };
        assert_eq!(matching_profile(&s, &["cs2".to_string()].into()), Some("Game".into()));
        assert_eq!(matching_profile(&s, &names), None);
    }
}
