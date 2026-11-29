//! Process coordination: one background agent per user, one window per user.

use std::ffi::CString;
use std::fs;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Where the locks and the lighting hold file go: `$XDG_RUNTIME_DIR`, or without one a folder of
/// this user in /tmp.
///
/// Anyone can make that folder in /tmp first and leave links in it to this user's files, which the
/// locks would then be written through. So it is used only when it is a real folder of this user
/// that nobody else can read or change; otherwise this user's state folder takes its place.
pub fn runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir())
    {
        return dir;
    }
    // SAFETY: getuid has no preconditions
    let uid = unsafe { libc::getuid() };
    let tmp = PathBuf::from(format!("/tmp/ak980-{uid}"));
    let _ = fs::DirBuilder::new().mode(0o700).create(&tmp); // fails when it is there already
    if private_dir(&tmp, uid) {
        return tmp;
    }
    log::warn!("{} is not a private folder of this user, so it is not used", tmp.display());
    let state = crate::paths::state_dir();
    let _ = fs::create_dir_all(&state);
    state
}

pub fn lock_path(name: &str) -> PathBuf {
    runtime_dir().join(format!("ak980-{name}.lock"))
}

/// A real folder (not a link to one) of the user `uid` that nobody else may read or change.
fn private_dir(dir: &Path, uid: u32) -> bool {
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
}

fn open_lock(name: &str) -> io::Result<OwnedFd> {
    open_lock_at(&lock_path(name))
}

/// Opens (or makes) a lock file; a link in its place is refused rather than followed.
fn open_lock_at(path: &Path) -> io::Result<OwnedFd> {
    let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(io::Error::other)?;
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    // SAFETY: a valid C string; the fd is owned from here on
    let fd = unsafe { libc::open(path.as_ptr(), flags, 0o600) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: open returned a new descriptor that nothing else owns
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Held for the lifetime of a process; the kernel releases it if the process dies.
pub struct InstanceLock {
    name: String,
    fd: Option<OwnedFd>,
}

impl InstanceLock {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), fd: None }
    }

    /// Takes the lock; with `wait` blocks until the current holder exits.
    pub fn acquire(&mut self, wait: bool) -> io::Result<bool> {
        let fd = open_lock(&self.name)?;
        let flags = libc::LOCK_EX | if wait { 0 } else { libc::LOCK_NB };
        // SAFETY: flock on our own fd
        if unsafe { libc::flock(fd.as_raw_fd(), flags) } < 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
                return Ok(false);
            }
            return Err(e);
        }
        let mut f = std::fs::File::from(fd);
        f.set_len(0)?;
        write!(f, "{}", std::process::id())?;
        self.fd = Some(OwnedFd::from(f));
        Ok(true)
    }

    pub fn release(&mut self) {
        self.fd = None;
    }
}

pub fn is_held(name: &str) -> bool {
    if !lock_path(name).exists() {
        return false;
    }
    let Ok(fd) = open_lock(name) else { return false };
    // SAFETY: flock on our own fd
    if unsafe { libc::flock(fd.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } < 0 {
        return true;
    }
    // SAFETY: flock on our own fd
    unsafe { libc::flock(fd.as_raw_fd(), libc::LOCK_UN) };
    false
}

/// Sleeps for `d`, or less once `stop` is set, which it looks at every `step`.
pub fn sleep_unless(stop: &AtomicBool, d: Duration, step: Duration) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::Relaxed) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(step));
    }
}

pub fn agent_running() -> bool {
    is_held("agent")
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A fresh folder with `mode` in the temporary folder.
    fn temp_dir(tag: &str, mode: u32) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ak980-runtime-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::DirBuilder::new().mode(mode).create(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap(); // past the umask
        dir
    }

    #[test]
    fn only_a_private_folder_of_this_user_holds_the_locks() {
        // SAFETY: getuid has no preconditions
        let uid = unsafe { libc::getuid() };
        let private = temp_dir("private", 0o700);
        assert!(private_dir(&private, uid));
        assert!(!private_dir(&private, uid.wrapping_add(1)), "another user's");
        let open = temp_dir("open", 0o755);
        assert!(!private_dir(&open, uid), "others can look in and leave links there");
        let link = private.with_extension("link");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&private, &link).unwrap();
        assert!(!private_dir(&link, uid), "a link can lead anywhere");
        assert!(!private_dir(Path::new("/"), uid));
        for path in [&private, &open] {
            let _ = fs::remove_dir_all(path);
        }
        let _ = fs::remove_file(&link);
    }

    #[test]
    fn a_lock_is_never_opened_through_a_link() {
        let dir = temp_dir("link-lock", 0o700);
        let victim = dir.join("someone's file");
        fs::write(&victim, "keep me").unwrap();
        let lock = dir.join("ak980-agent.lock");
        std::os::unix::fs::symlink(&victim, &lock).unwrap();
        assert!(open_lock_at(&lock).is_err(), "opened through the link");
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_is_exclusive() {
        let name = format!("test-{}", std::process::id());
        let mut a = InstanceLock::new(&name);
        assert!(a.acquire(false).unwrap());
        assert!(is_held(&name));
        let mut b = InstanceLock::new(&name);
        assert!(!b.acquire(false).unwrap());
        a.release();
        // Other tests start child processes; between fork and exec a child shares the lock's open
        // file, so the lock can outlive release() by a moment
        let freed = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            !is_held(&name)
        });
        assert!(freed);
        let _ = std::fs::remove_file(lock_path(&name));
    }
}
