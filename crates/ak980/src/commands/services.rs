//! Starting the agent automatically.

use clap::ArgMatches;

use ak980_core::i18n::{self, tr};
use ak980_core::{Result, service};

use crate::say;

pub(crate) fn cmd_service(m: &ArgMatches) -> Result<()> {
    let (action, sub) = m.subcommand().expect("required");
    if action == "list" {
        for method in service::methods() {
            let mark = if method.enabled { "●" } else { "○" };
            let note = if method.available {
                String::new()
            } else {
                format!("  {}", tr("(not available here)"))
            };
            let init = method.id.split_once('-').map(|(_, i)| i).unwrap_or(&method.id).to_string();
            let title = i18n::format(&tr(method.title), &[("init", &init)]);
            say(format!("{mark} {:14} {title}{note}", method.id));
            say(format!("  {:14} {}", "", tr(method.detail)));
        }
        return Ok(());
    }
    let id = sub.get_one::<String>("id").expect("required");
    if action == "enable" {
        service::enable(id)?
    } else {
        service::disable(id)?
    }
    say(tr("Done."));
    Ok(())
}
