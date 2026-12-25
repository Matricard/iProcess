//! What the Mac and each app downloaded and wrote to the SSD, one startup of
//! the Mac after the other.
//!
//! macOS counts for the whole Mac, but starts again from zero at each startup,
//! so the last figures of every startup are kept. Only writing is kept: reading
//! does not wear an SSD. The history stays on this Mac, in one small text file.

use crate::model::Group;
use crate::storage;
use crate::sys::process::ProcKey;
use crate::sys::traffic::{self, Traffic};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Where to find the icon.
    pub path: String,
    pub downloaded: u64,
    pub written: u64,
}

/// Bytes of the whole Mac, macOS included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub received: u64,
    pub written: u64,
    /// Part of `written`: memory that did not fit in RAM.
    pub swap: u64,
    /// Part of `written`: bookkeeping of the file system.
    pub upkeep: u64,
}

impl Totals {
    /// Combines each figure with its counterpart.
    fn with(self, other: Self, mix: impl Fn(u64, u64) -> u64) -> Self {
        Self {
            received: mix(self.received, other.received),
            written: mix(self.written, other.written),
            swap: mix(self.swap, other.swap),
            upkeep: mix(self.upkeep, other.upkeep),
        }
    }

    fn format(self) -> String {
        let Self {
            received,
            written,
            swap,
            upkeep,
        } = self;
        format!("{received},{written},{swap},{upkeep}")
    }

    fn parse(text: &str) -> Self {
        let mut numbers = text.split(',').map(|n| n.parse().unwrap_or(0));
        let mut next = || numbers.next().unwrap_or(0);
        Self {
            received: next(),
            written: next(),
            swap: next(),
            upkeep: next(),
        }
    }
}

/// From one startup of the Mac to the next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Session {
    /// Given by macOS, new at each startup.
    id: String,
    /// Seconds since 1970.
    start: i64,
    totals: Totals,
    /// Part of the totals the user cleared, and when.
    cleared: Option<(i64, Totals)>,
    apps: HashMap<String, Usage>,
}

#[derive(Default)]
pub struct History {
    file: Option<PathBuf>,
    /// Oldest first. The last one is the current one.
    sessions: Vec<Session>,
    /// Counters at the previous reading. None before the first one.
    written: Option<HashMap<ProcKey, u64>>,
    received: HashMap<String, u64>,
    totals: Totals,
    /// Name and path of the app each PID belongs to, or last belonged to.
    owners: HashMap<i32, (String, String)>,
}

/// Totals of a period.
#[derive(Debug, Default)]
pub struct Summary {
    pub apps: Vec<(String, Usage)>,
    /// By the whole Mac.
    pub totals: Totals,
    /// Received by no app we know of.
    pub received_by_others: u64,
    /// Written by the apps we know of.
    pub written_by_apps: u64,
    /// Seconds since 1970.
    pub since: i64,
}

impl History {
    /// `id` and `start` tell which startup of the Mac this is.
    pub fn load(id: String, start: i64) -> Self {
        let file = storage::file("history.tsv");
        let text = storage::read(file.as_deref());
        Self {
            file,
            ..Self::resume(&text, id, start)
        }
    }

    fn resume(text: &str, id: String, start: i64) -> Self {
        let mut sessions = parse(text);
        if sessions.last().is_none_or(|s| s.id != id) {
            sessions.push(Session {
                id,
                start,
                ..Default::default()
            });
        }
        Self {
            sessions,
            ..Default::default()
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        storage::write(file, &format(&self.sessions))
    }

    pub fn clear(&mut self, now: i64) {
        if let Some(mut session) = self.sessions.pop() {
            session.apps.clear();
            session.cleared = Some((now, session.totals));
            self.sessions = vec![session];
        }
    }

    /// Adds what changed since the previous call. `totals` are the counters of
    /// macOS, which start at zero with the Mac.
    pub fn record(&mut self, groups: &[Group], traffic: &Traffic, totals: Totals) {
        if self.sessions.is_empty() {
            self.sessions.push(Session::default());
        }
        let session = self.sessions.last_mut().unwrap();
        let mut written = HashMap::new();
        let mut apps: HashMap<(&str, &str), u64> = HashMap::new();
        for group in groups {
            let bytes = apps.entry((&group.name, &group.path)).or_default();
            for process in &group.members {
                let owner = (group.name.clone(), group.path.clone());
                self.owners.insert(process.key.pid, owner);
                if process.key.start == 0 {
                    continue;
                }
                written.insert(process.key, process.written);
                // A process we did not know started since: all of it is new.
                let before = self.written.as_ref().and_then(|w| w.get(&process.key));
                *bytes += process.written.saturating_sub(before.copied().unwrap_or(0));
            }
        }
        let first = self.written.is_none();
        for ((name, path), bytes) in apps {
            if bytes == 0 || first && session.cleared.is_some() {
                continue;
            }
            let app = session.apps.entry(name.to_owned()).or_default();
            path.clone_into(&mut app.path);
            app.written = if first {
                // Catches up with what running apps wrote without iProcess.
                app.written.max(bytes)
            } else {
                app.written + bytes
            };
        }
        // Remember the owner of a process that ended only while it can still
        // have traffic to count.
        let alive: HashSet<i32> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(|p| p.key.pid))
            .collect();
        let counted = traffic.received.keys().filter_map(|p| traffic::split(p));
        let counted: HashSet<i32> = counted.map(|(_, pid)| pid).collect();
        self.owners
            .retain(|pid, _| alive.contains(pid) || counted.contains(pid));
        for (process, bytes) in &traffic.received {
            let before = self.received.get(process).copied().unwrap_or(0);
            // A smaller count means the PID was reused.
            let bytes = if *bytes >= before {
                bytes - before
            } else {
                *bytes
            };
            if !traffic.settled || bytes == 0 {
                continue;
            }
            if let Some((name, pid)) = traffic::split(process) {
                let (name, path) = match self.owners.get(&pid) {
                    Some((name, path)) => (name.as_str(), path.as_str()),
                    None => (name, ""),
                };
                let app = session.apps.entry(name.to_owned()).or_default();
                app.downloaded += bytes;
                if !path.is_empty() {
                    path.clone_into(&mut app.path);
                }
            }
        }
        // A counter shrinks when a drive or a network adapter is unplugged.
        let new = if first {
            totals.with(session.totals, |now, known| now.saturating_sub(known))
        } else {
            totals.with(self.totals, u64::saturating_sub)
        };
        session.totals = session.totals.with(new, |known, new| known + new);
        self.totals = totals;
        self.written = Some(written);
        self.received.clone_from(&traffic.received);
    }

    /// Everything since the Mac started.
    pub fn since_startup(&self) -> Summary {
        self.sessions.last().map_or_else(Summary::default, |s| {
            let apps = s.apps.iter().map(|(n, u)| (n.clone(), u.clone()));
            summary(apps.collect(), s.totals, s.start)
        })
    }

    /// Everything known, all startups together.
    pub fn complete(&self) -> Summary {
        let mut totals = Totals::default();
        let mut apps: HashMap<String, Usage> = HashMap::new();
        for session in &self.sessions {
            let cleared = session.cleared.map_or(Totals::default(), |(_, c)| c);
            let kept = session.totals.with(cleared, u64::saturating_sub);
            totals = totals.with(kept, |sum, more| sum + more);
            for (name, usage) in &session.apps {
                let app = apps.entry(name.clone()).or_default();
                app.downloaded += usage.downloaded;
                app.written += usage.written;
                if !usage.path.is_empty() {
                    app.path.clone_from(&usage.path);
                }
            }
        }
        let since = self.sessions.first().map_or(0, |s| {
            s.cleared.map_or(s.start, |(cleared_at, _)| cleared_at)
        });
        summary(apps, totals, since)
    }
}

fn summary(apps: HashMap<String, Usage>, mac: Totals, since: i64) -> Summary {
    let received: u64 = apps.values().map(|a| a.downloaded).sum();
    let written = apps.values().map(|a| a.written).sum();
    let totals = Totals {
        received: mac.received.max(received),
        written: mac.written.max(written),
        ..mac
    };
    Summary {
        apps: apps.into_iter().collect(),
        totals,
        received_by_others: totals.received - received,
        written_by_apps: written,
        since,
    }
}

/// A line for each startup, followed by one line per app.
fn format(sessions: &[Session]) -> String {
    let clean = |text: &str| text.replace(['\t', '\n', '\r'], " ");
    let mut text = String::new();
    for session in sessions {
        let (at, cleared) = session.cleared.unwrap_or_default();
        text += &format!(
            "startup\t{}\t{}\t{}\t{at}\t{}\n",
            session.id,
            session.start,
            session.totals.format(),
            cleared.format()
        );
        for (name, usage) in &session.apps {
            text += &format!(
                "app\t{}\t{}\t{}\t{}\n",
                usage.downloaded,
                usage.written,
                clean(name),
                clean(&usage.path)
            );
        }
    }
    text
}

/// Skips lines it does not understand.
fn parse(text: &str) -> Vec<Session> {
    let mut sessions: Vec<Session> = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let number = |index: usize| fields[index].parse::<u64>().unwrap_or(0);
        match fields[..] {
            ["startup", id, start, totals, at, cleared] => {
                let at = at.parse().unwrap_or(0);
                sessions.push(Session {
                    id: id.to_owned(),
                    start: start.parse().unwrap_or(0),
                    totals: Totals::parse(totals),
                    cleared: (at != 0).then(|| (at, Totals::parse(cleared))),
                    apps: HashMap::new(),
                });
            }
            ["app", _, _, name, path] => {
                if let Some(session) = sessions.last_mut() {
                    let usage = Usage {
                        path: path.to_owned(),
                        downloaded: number(1),
                        written: number(2),
                    };
                    session.apps.insert(name.to_owned(), usage);
                }
            }
            _ => {}
        }
    }
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;
    use crate::sys::process::Process;

    fn app(name: &str, processes: &[(i32, u64)]) -> Group {
        let members: Vec<Process> = processes
            .iter()
            .map(|(pid, written)| Process {
                key: ProcKey {
                    pid: *pid,
                    start: 1,
                },
                written: *written,
                ..Default::default()
            })
            .collect();
        Group {
            key: members[0].key,
            name: name.into(),
            path: format!("/Applications/{name}.app"),
            kind: Kind::App,
            total: members[0].clone(),
            members,
        }
    }

    fn traffic(settled: bool, received: &[(&str, u64)]) -> Traffic {
        Traffic {
            settled,
            received: received.iter().map(|(n, b)| ((*n).into(), *b)).collect(),
        }
    }

    fn mac(received: u64, written: u64) -> Totals {
        // Swap and upkeep follow the same path as the others.
        Totals {
            received,
            written,
            swap: written / 2,
            upkeep: written / 10,
        }
    }

    fn usage(summary: &Summary, name: &str) -> (u64, u64) {
        let found = summary.apps.iter().find(|(n, _)| n == name);
        found.map_or((0, 0), |(_, u)| (u.downloaded, u.written))
    }

    #[test]
    fn follows_apps_and_the_mac() {
        let mut history = History::resume("", "A".into(), 100);
        let web = |written| app("Web", &[(1, written)]);
        let before = traffic(false, &[("web.1", 900)]);
        history.record(&[web(500)], &before, mac(7_000, 9_000));
        let summary = history.since_startup();
        // What it wrote before is known, what it downloaded is not.
        assert_eq!(usage(&summary, "Web"), (0, 500));
        assert_eq!(summary.totals, mac(7_000, 9_000));
        assert_eq!(summary.received_by_others, 7_000);
        assert_eq!(summary.written_by_apps, 500);
        assert_eq!(summary.since, 100);

        // More from a known process, and all of a new helper.
        let grown = app("Web", &[(1, 530), (2, 70)]);
        let now = traffic(true, &[("web.1", 950), ("helper.2", 8)]);
        history.record(&[grown], &now, mac(7_100, 9_250));
        assert_eq!(usage(&history.since_startup(), "Web"), (58, 600));

        // Traffic of a process that just ended still goes to its app, and an
        // unplugged drive takes nothing away.
        let now = traffic(true, &[("web.1", 950), ("helper.2", 10), ("curl.7", 5)]);
        history.record(&[web(530)], &now, mac(7_200, 40));
        let summary = history.since_startup();
        assert_eq!(usage(&summary, "Web"), (60, 600));
        assert_eq!(usage(&summary, "curl"), (5, 0));
        assert_eq!(summary.totals, mac(7_200, 9_250));
    }

    #[test]
    fn startups_add_up() {
        let quiet = traffic(true, &[]);
        let mut first = History::resume("", "A".into(), 100);
        first.record(&[app("A\tB", &[(1, 50)])], &quiet, mac(600, 4_000));

        // iProcess reopens during the same startup: nothing counts twice.
        let text = format(&first.sessions) + "garbage\nstartup\tx\n";
        let mut again = History::resume(&text, "A".into(), 100);
        again.record(&[app("A B", &[(1, 80)])], &quiet, mac(650, 4_100));
        assert_eq!(again.complete().totals, mac(650, 4_100));
        assert_eq!(usage(&again.complete(), "A B"), (0, 80));

        // The Mac restarts: its counters are back to zero.
        let mut next = History::resume(&format(&again.sessions), "B".into(), 900);
        next.record(&[app("A B", &[(1, 5)])], &quiet, mac(20, 30));
        assert_eq!(next.since_startup().totals, mac(20, 30));
        assert_eq!(next.since_startup().since, 900);
        assert_eq!(usage(&next.since_startup(), "A B"), (0, 5));
        assert_eq!(next.complete().totals, mac(670, 4_130));
        assert_eq!(next.complete().since, 100);
        assert_eq!(usage(&next.complete(), "A B"), (0, 85));
    }

    #[test]
    fn clearing_lasts() {
        let quiet = traffic(true, &[]);
        let mut history = History::resume("", "A".into(), 100);
        history.record(&[app("Web", &[(1, 50)])], &quiet, mac(600, 4_000));
        history.clear(500);
        assert_eq!(history.complete().totals, mac(0, 0));

        let mut again = History::resume(&format(&history.sessions), "A".into(), 100);
        again.record(&[app("Web", &[(1, 60)])], &quiet, mac(610, 4_020));
        again.record(&[app("Web", &[(1, 64)])], &quiet, mac(610, 4_020));
        let summary = again.complete();
        assert_eq!((summary.totals, summary.since), (mac(10, 20), 500));
        assert_eq!(usage(&summary, "Web"), (0, 4));
        // The counters of macOS itself cannot be cleared.
        assert_eq!(again.since_startup().totals, mac(610, 4_020));
    }
}
