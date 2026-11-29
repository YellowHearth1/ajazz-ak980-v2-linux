//! Desktop notifications from the agent.

use std::process::{Command, Stdio};

use log::warn;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub summary: String,
    pub body: String,
    pub urgent: bool,
}

/// Shows a notice through the desktop's notification service (`notify-send`).
pub fn notify(n: &Notice) {
    let Some(exe) = crate::process::which("notify-send") else {
        warn!("cannot show a notification: notify-send is not installed");
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg(format!("--app-name={}", crate::APP_NAME))
        .arg(format!("--icon={}", crate::APP_ID))
        .arg(if n.urgent { "--urgency=critical" } else { "--urgency=normal" })
        .arg(&n.summary)
        .arg(&n.body)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        // Waited for on a thread of its own, so no zombie is left behind
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => warn!("cannot show a notification: {e}"),
    }
}
