//! Running other programs: finding them on `PATH`, quoting for the shell, running them with a time
//! limit while reading what they print, and running a script as root through pkexec.

use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{Error, Result, tr};

/// `shlex.quote`: the text as it is when the shell takes it literally, otherwise in single quotes.
pub fn shell_quote(s: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
    if !s.is_empty() && s.chars().all(safe) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

/// An executable called `name` on `PATH`.
pub fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// What a finished command left behind; code 127 when it could not start, 124 on timeout.
pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    argv: Vec<String>,
}

/// Runs `argv` without a shell and waits for it at most `timeout`, reading what it prints.
pub fn run(argv: &[&str], timeout: Duration) -> Output {
    let fail = |code, e: String| Output {
        code,
        stdout: String::new(),
        stderr: e,
        argv: argv.iter().map(|s| s.to_string()).collect(),
    };
    let mut child = match Command::new(argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return fail(127, e.to_string()),
    };
    // Read both pipes while waiting, so a chatty command cannot block on a full pipe
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_string(&mut s);
            }
            s
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill(); // our own child, by its handle
                let _ = child.wait();
                break 124;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break -1,
        }
    };
    Output {
        code,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
        argv: argv.iter().map(|s| s.to_string()).collect(),
    }
}

pub(crate) fn check(r: Output) -> Result<()> {
    if r.code == 0 {
        return Ok(());
    }
    let mut message = if r.stderr.trim().is_empty() {
        r.stdout.trim().to_string()
    } else {
        r.stderr.trim().to_string()
    };
    if message.is_empty() {
        let cmd: Vec<String> = r.argv.iter().map(|a| shell_quote(a)).collect();
        message = tr!("Command failed: {cmd}", cmd = cmd.join(" "));
    }
    // pkexec answers 126 (dismissed) or 127 (not authorised) with "Error executing command as
    // another user"; a 127 of the script itself (a command it did not find) keeps its own message
    let refused = r.stderr.contains("another user") || r.stderr.trim().is_empty();
    if (r.code == 126 || r.code == 127) && refused && r.argv.first().is_some_and(|a| a == "pkexec")
    {
        message = tr!("Authorisation was cancelled");
    }
    Err(Error::Io(io::Error::other(message)))
}

/// Runs a script as root: directly when we are root, otherwise through pkexec, which asks the user.
pub fn run_as_root(script: &str) -> Result<()> {
    // SAFETY: geteuid has no preconditions
    if unsafe { libc::geteuid() } == 0 {
        return check(run(&["sh", "-c", script], Duration::from_secs(60)));
    }
    if which("pkexec").is_none() {
        return Err(Error::Permission(tr!(
            "Root rights are needed. Run it with sudo:\n{cmd}",
            cmd = format!("sudo sh -c {}", shell_quote(script))
        )));
    }
    check(run(&["pkexec", "sh", "-c", script], Duration::from_secs(300)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_secs(10);

    #[test]
    fn quoting_and_commands() {
        assert_eq!(shell_quote("/usr/bin/ak980"), "/usr/bin/ak980");
        assert_eq!(
            shell_quote("/home/x/My Apps/a'b.AppImage"),
            "'/home/x/My Apps/a'\"'\"'b.AppImage'"
        );
        let r = run(&["sh", "-c", "echo out; echo err >&2; exit 3"], SHORT);
        assert_eq!((r.code, r.stdout.trim(), r.stderr.trim()), (3, "out", "err"));
        assert_eq!(run(&["/nonexistent/ak980-command"], SHORT).code, 127);
        assert_eq!(run(&["sleep", "5"], Duration::from_millis(100)).code, 124);
    }
}
