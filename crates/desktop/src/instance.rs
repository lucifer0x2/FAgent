//! One running app per config dir: a file lock decides, and a Unix socket beside it carries
//! "come to the front" from a second launch. No TCP port is involved.
use std::{
    fs::{self, File},
    io,
    path::Path,
};

const LOCK: &str = "instance.lock";
#[cfg(unix)]
const SOCKET: &str = "focus.sock";

/// Held for the life of the process; the OS releases the lock even after a crash.
pub struct Instance {
    _lock: File,
}

pub enum Claim {
    First(Instance),
    /// Another instance runs. `focused` tells whether it was asked to come to the front.
    Running {
        focused: bool,
    },
}

/// Claims `dir`. `focus` runs on a background thread whenever a later launch asks for it.
pub fn claim(dir: &Path, focus: impl Fn() + Send + 'static) -> io::Result<Claim> {
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => {
            // Without the socket the app still runs; a second launch then only exits.
            if let Err(error) = listen(dir, focus) {
                eprintln!("focus socket: {error}");
            }
            Ok(Claim::First(Instance { _lock: lock }))
        }
        Err(fs::TryLockError::WouldBlock) => Ok(Claim::Running {
            focused: ask(dir).is_ok(),
        }),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(unix)]
fn listen(dir: &Path, focus: impl Fn() + Send + 'static) -> io::Result<()> {
    use std::os::unix::net::UnixListener;
    let path = dir.join(SOCKET);
    // Left by a crashed run: this process holds the lock, so nobody listens on it.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    std::thread::Builder::new()
        .name("fagent-focus".into())
        .spawn(move || {
            // The connection itself is the message.
            while listener.accept().is_ok() {
                focus();
            }
        })?;
    Ok(())
}

#[cfg(unix)]
fn ask(dir: &Path) -> io::Result<()> {
    use std::{os::unix::net::UnixStream, time::Duration};
    let path = dir.join(SOCKET);
    // The first instance may hold the lock and not listen yet.
    for _ in 0..20 {
        if UnixStream::connect(&path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(io::ErrorKind::TimedOut.into())
}

#[cfg(not(unix))]
fn listen(_: &Path, _: impl Fn() + Send + 'static) -> io::Result<()> {
    Ok(())
}

#[cfg(not(unix))]
fn ask(_: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn a_second_launch_focuses_the_first_and_a_crash_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let (asked, focused) = mpsc::channel();
        let first = claim(dir.path(), move || asked.send(()).unwrap()).unwrap();
        assert!(matches!(first, Claim::First(_)));
        let second = claim(dir.path(), || {}).unwrap();
        assert!(matches!(second, Claim::Running { focused: true }));
        focused.recv_timeout(Duration::from_secs(5)).unwrap();
        // The socket file outlives the first instance, the lock does not.
        drop(first);
        assert!(dir.path().join(SOCKET).exists());
        assert!(matches!(claim(dir.path(), || {}).unwrap(), Claim::First(_)));
    }
}
