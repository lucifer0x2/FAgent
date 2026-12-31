//! One running app per config dir: a file lock decides, and a Unix socket beside it carries
//! "come to the front" from a second launch. No TCP port is involved.
use crate::agents;
use std::{
    fs::{self, File},
    io,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const LOCK: &str = "instance.lock";
#[cfg(unix)]
const SOCKET: &str = "focus.sock";

/// How long a launch waits for an app that quits: longer than that takes at most, with open
/// requests of agents, a running export and an Apply on its way (20 s), and a change to an agent's
/// settings, which is never cut off. One that does not quit answers at once.
const QUIT: Duration = Duration::from_secs(20).saturating_add(agents::CHANGE);
/// How long each side of the socket waits for the other's one byte.
#[cfg(unix)]
const WORD: Duration = Duration::from_secs(1);

/// Held until the app has quit; the OS releases the lock even after a crash.
pub struct Instance {
    _lock: File,
    leaving: Arc<AtomicBool>,
}

impl Instance {
    /// The app begins to quit. A launch from now on gets no answer: it waits for the lock and
    /// starts in this one's place.
    pub fn leave(&self) {
        self.leaving.store(true, Ordering::SeqCst);
    }
}

pub enum Claim {
    First(Instance),
    /// Another instance runs. `answered`: it goes on, and in front if that was asked for.
    Running {
        answered: bool,
    },
}

/// Claims `dir`, and waits for an instance that is just quitting. One that goes on running is
/// asked to come to the front if `front`. `focus` runs on a background thread whenever a later
/// launch asks for that.
pub fn claim(dir: &Path, front: bool, focus: impl Fn() + Send + 'static) -> io::Result<Claim> {
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))?;
    let deadline = Instant::now() + QUIT;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) => {}
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
        let answered = ask(dir, front);
        // Without a socket nobody can tell whether the other one quits.
        if answered || !cfg!(unix) || Instant::now() >= deadline {
            return Ok(Claim::Running { answered });
        }
        thread::sleep(Duration::from_millis(50));
    }
    let leaving = Arc::new(AtomicBool::new(false));
    // Without the socket the app still runs; a second launch then only exits.
    if let Err(error) = listen(dir, leaving.clone(), focus) {
        eprintln!("focus socket: {error}");
    }
    Ok(Claim::First(Instance {
        _lock: lock,
        leaving,
    }))
}

#[cfg(unix)]
fn listen(
    dir: &Path,
    leaving: Arc<AtomicBool>,
    focus: impl Fn() + Send + 'static,
) -> io::Result<()> {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixListener,
    };
    let path = dir.join(SOCKET);
    // Left by a crashed run: this process holds the lock, so nobody listens on it.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    thread::Builder::new()
        .name("fagent-focus".into())
        .spawn(move || loop {
            let Ok((mut stream, _)) = listener.accept() else {
                // Too many open files, for example. That passes.
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let mut front = [0];
            let asked = stream.set_read_timeout(Some(WORD));
            let asked = asked.and_then(|()| stream.read_exact(&mut front));
            if asked.is_err() || leaving.load(Ordering::SeqCst) {
                continue;
            }
            if front != [0] {
                focus();
            }
            let _ = stream.write_all(&[1]);
        })?;
    Ok(())
}

/// Whether the running instance answers. One that quits does not, nor one that has the lock and
/// does not listen yet.
#[cfg(unix)]
fn ask(dir: &Path, front: bool) -> bool {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
    };
    let answer = UnixStream::connect(dir.join(SOCKET)).and_then(|mut stream| {
        stream.set_read_timeout(Some(WORD))?;
        stream.write_all(&[front.into()])?;
        stream.read_exact(&mut [0])
    });
    answer.is_ok()
}

#[cfg(not(unix))]
fn listen(_: &Path, _: Arc<AtomicBool>, _: impl Fn() + Send + 'static) -> io::Result<()> {
    Ok(())
}

#[cfg(not(unix))]
fn ask(_: &Path, _: bool) -> bool {
    false
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_second_launch_focuses_the_first_and_a_crash_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let (asked, focused) = mpsc::channel();
        let first = claim(dir.path(), true, move || asked.send(()).unwrap()).unwrap();
        assert!(matches!(first, Claim::First(_)));
        let second = claim(dir.path(), true, || {}).unwrap();
        assert!(matches!(second, Claim::Running { answered: true }));
        focused.recv_timeout(Duration::from_secs(5)).unwrap();
        // One without a window leaves the first as it is.
        let hidden = claim(dir.path(), false, || {}).unwrap();
        assert!(matches!(hidden, Claim::Running { answered: true }));
        assert!(focused.try_recv().is_err());
        // The socket file outlives the first instance, the lock does not.
        drop(first);
        assert!(dir.path().join(SOCKET).exists());
        let next = claim(dir.path(), true, || {}).unwrap();
        assert!(matches!(next, Claim::First(_)));
    }

    /// Both ends of a wait that are far apart in the code.
    #[test]
    fn a_launch_waits_longer_than_an_app_needs_that_changes_an_agent_as_it_quits() {
        // Exports, the server, its jobs, the storage and the runtime.
        let rest = Duration::from_secs(16);
        assert!(QUIT > agents::CHANGE + rest, "{QUIT:?}");
    }

    #[test]
    fn a_launch_while_the_app_quits_waits_for_it_and_starts() {
        for front in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let (asked, focused) = mpsc::channel();
            let Claim::First(first) =
                claim(dir.path(), true, move || asked.send(()).unwrap()).unwrap()
            else {
                panic!("nobody else has it")
            };
            first.leave();
            let path = dir.path().to_path_buf();
            let second = thread::spawn(move || claim(&path, front, || {}).unwrap());
            thread::sleep(Duration::from_millis(300));
            assert!(!second.is_finished(), "the first one still has files open");
            drop(first);
            let second = second.join().unwrap();
            assert!(matches!(second, Claim::First(_)));
            assert!(focused.try_recv().is_err(), "there is no window any more");
            // It listens in the first one's place.
            let third = claim(dir.path(), true, || {}).unwrap();
            assert!(matches!(third, Claim::Running { answered: true }));
        }
    }
}
