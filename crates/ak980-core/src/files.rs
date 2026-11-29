//! Files that other processes read at any moment (settings, records, service descriptions): each
//! is replaced whole, in one rename.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

/// Replaces `path` in one rename, so that at any moment it is the old file or the whole new one,
/// even if the computer goes off half-way.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // A name of its own for every write: writers at the same time (the window, the agent and the
    // CLI, or two threads) would otherwise rename each other's half-written file into place
    static WRITES: AtomicU32 = AtomicU32::new(0);
    let n = WRITES.fetch_add(1, Ordering::Relaxed);
    let new = dir.join(format!(".{name}.{}-{n}.ak980-new", std::process::id()));
    let mut f = fs::File::create(&new)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&new, path)?;
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ak980-files-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn writes_replace_whole_files() {
        let d = temp("atomic");
        let f = d.join("sub/ak980-agent");
        write_atomic(&f, "one\n").unwrap();
        write_atomic(&f, "two\n").unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "two\n");
        let left: Vec<_> =
            fs::read_dir(d.join("sub")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "no temporary file stays: {left:?}");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn writers_at_the_same_time_each_put_a_whole_file_in_place() {
        // The window, the agent and the CLI write the same files; so do threads of one process
        let d = temp("atomic-race");
        let f = d.join("battery.json");
        let texts: Vec<String> = (0..8).map(|i| format!("{i}").repeat(4096)).collect();
        std::thread::scope(|scope| {
            for text in &texts {
                scope.spawn(|| {
                    for _ in 0..200 {
                        write_atomic(&f, text).expect("every write succeeds");
                        let now = fs::read_to_string(&f).unwrap();
                        assert!(texts.contains(&now), "a broken file: {} bytes", now.len());
                    }
                });
            }
        });
        let left = fs::read_dir(&d).unwrap().count();
        assert_eq!(left, 1, "no temporary file stays");
        let _ = fs::remove_dir_all(d);
    }
}
