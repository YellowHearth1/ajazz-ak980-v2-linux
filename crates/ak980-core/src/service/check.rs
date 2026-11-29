//! Checking what goes into a service file before it is written: shell scripts, and the program a
//! system service may start.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::process::run;
use crate::{Error, Result, tr};

use super::SHORT;

// ------------------------------------------------------------ writing service files safely

/// A new private directory for files that only exist to be checked.
pub(super) fn scratch_dir(tag: &str) -> io::Result<PathBuf> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ak980-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

/// Whether `sh` reads `script` without a syntax error.
pub(super) fn shell_syntax(script: &str) -> Result<()> {
    let dir = scratch_dir("sh-check")?;
    let file = dir.join("script");
    fs::write(&file, script)?;
    let r = run(&["sh", "-n", &file.to_string_lossy()], SHORT);
    let _ = fs::remove_dir_all(&dir);
    if r.code == 0 {
        Ok(())
    } else {
        Err(Error::invalid(tr!("The service script has an error:\n{msg}", msg = r.stderr.trim())))
    }
}

/// Whether a system service may start `exe`: a file that only root can change, in folders that only
/// root can change. One that ran a program from a home folder would give root (or the `input`
/// group, and with it every keystroke) to whatever can write there.
pub fn root_only(exe: &Path) -> bool {
    let Ok(real) = fs::canonicalize(exe) else { return false };
    real.is_file()
        && real
            .ancestors()
            .all(|p| p.metadata().is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0))
}
