//! Closing processes, with the checks that keep it safe.

use super::apps;
use super::process::{ProcKey, start_time};

/// Closing one of these ends the user's session.
const PROTECTED: [&str; 3] = ["loginwindow", "launchd", "WindowServer"];

pub fn is_protected(name: &str) -> bool {
    PROTECTED.contains(&name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Lets the process save its work and clean up.
    Quit,
    /// Ends it at once. Unsaved work is lost.
    Force,
}

/// Same process as when it was listed? PIDs get reused.
pub fn is_alive(key: ProcKey) -> bool {
    key.start != 0 && start_time(key.pid) == Some(key.start)
}

/// Closes one process. False when macOS refused or it is already gone.
pub fn close(key: ProcKey, method: Method) -> bool {
    if key.pid <= 1 || key.pid == std::process::id() as i32 || !is_alive(key) {
        return false;
    }
    if apps::quit_app(key.pid, method == Method::Force) {
        return true;
    }
    let signal = match method {
        Method::Quit => libc::SIGTERM,
        Method::Force => libc::SIGKILL,
    };
    unsafe { libc::kill(key.pid, signal) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn closes_only_the_exact_process() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let pid = child.id() as i32;
        let start = start_time(pid).unwrap();
        // A stale key, as after PID reuse, must not touch the process.
        assert!(!close(
            ProcKey {
                pid,
                start: start + 1
            },
            Method::Force
        ));
        assert!(!close(ProcKey { pid, start: 0 }, Method::Force));
        assert!(child.try_wait().unwrap().is_none());
        assert!(close(ProcKey { pid, start }, Method::Quit));
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn never_closes_itself_or_launchd() {
        let pid = std::process::id() as i32;
        assert!(!close(
            ProcKey {
                pid,
                start: start_time(pid).unwrap()
            },
            Method::Force
        ));
        assert!(!close(ProcKey { pid: 1, start: 1 }, Method::Force));
    }
}
