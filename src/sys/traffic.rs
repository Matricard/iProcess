//! Bytes received by each process.
//!
//! macOS keeps these counters per connection and forgets them when it closes.
//! `/usr/bin/nettop`, which ships with macOS, adds them up while it runs, so
//! one quiet copy runs for as long as iProcess does.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct Traffic {
    /// False during the first round, which lists what came before iProcess.
    pub settled: bool,
    /// `name.pid` → bytes received since that process was first seen.
    pub received: HashMap<String, u64>,
}

/// Starts watching. The shared value is refreshed every few seconds.
pub fn watch() -> Arc<Mutex<Traffic>> {
    let traffic = Arc::new(Mutex::new(Traffic::default()));
    let shared = traffic.clone();
    std::thread::spawn(move || {
        loop {
            *shared.lock().unwrap() = Traffic::default();
            if let Some((mut child, output)) = start() {
                let mut rounds = 0;
                let mut seen = HashSet::new();
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    let mut traffic = shared.lock().unwrap();
                    match parse(&line) {
                        Some((process, bytes)) => {
                            seen.insert(process.to_owned());
                            traffic.received.insert(process.to_owned(), bytes);
                        }
                        // Each round starts with the column names.
                        None if line.contains("bytes_in") => {
                            rounds += 1;
                            traffic.settled = rounds > 1;
                            // Forget processes that nettop itself forgot.
                            traffic.received.retain(|p, _| seen.contains(p));
                            seen.clear();
                        }
                        None => {}
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    });
    traffic
}

/// Runs in a terminal of its own: nettop holds its output back when writing to
/// a pipe, and macOS ends it with the terminal, even if iProcess crashes.
fn start() -> Option<(std::process::Child, File)> {
    let (mut master, mut slave) = (0, 0);
    let null = std::ptr::null_mut();
    let (output, terminal) = unsafe {
        if libc::openpty(&mut master, &mut slave, null, null.cast(), null.cast()) != 0 {
            return None;
        }
        for end in [master, slave] {
            libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
    };
    // With an empty input, nettop would keep a whole core busy.
    let input = terminal.try_clone().ok()?;
    let mut command = Command::new("/usr/bin/nettop");
    command
        .args(["-P", "-x", "-n", "-L", "0", "-s", "5"])
        .args(["-t", "external", "-J", "bytes_in"])
        .stdin(input)
        .stdout(terminal)
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            // The signal that ends it with the terminal may have been turned off.
            libc::signal(libc::SIGHUP, libc::SIG_DFL);
            libc::setsid();
            libc::ioctl(1, libc::TIOCSCTTY.into(), 0);
            Ok(())
        });
    }
    Some((command.spawn().ok()?, output))
}

/// Parses `"Spotify Helper.3699,47092221,"`.
fn parse(line: &str) -> Option<(&str, u64)> {
    let mut fields = line.trim().trim_end_matches(',').rsplitn(2, ',');
    let bytes = fields.next()?.parse().ok()?;
    let process = fields.next()?;
    split(process).map(|_| (process, bytes))
}

/// Splits `"com.apple.Web.3699"` into its name and PID.
pub fn split(process: &str) -> Option<(&str, i32)> {
    let (name, pid) = process.rsplit_once('.')?;
    Some((name, pid.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(
            parse("Spotify Helper.3699,47092221,\r"),
            Some(("Spotify Helper.3699", 47_092_221))
        );
        assert_eq!(parse("a,b.12,7,"), Some(("a,b.12", 7)));
        assert_eq!(parse(",bytes_in,"), None);
        assert_eq!(split("com.apple.Web.9"), Some(("com.apple.Web", 9)));
    }
}
