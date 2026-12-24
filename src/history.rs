//! What each app downloaded and wrote to the SSD, day by day.
//!
//! Only writing is kept: reading does not wear an SSD. The history stays on
//! this Mac, in one small text file.

use crate::model::Group;
use crate::sys::process::ProcKey;
use crate::sys::traffic::{self, Traffic};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};

/// Days kept, today included.
pub const DAYS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Where to find the icon.
    pub path: String,
    pub downloaded: u64,
    pub written: u64,
}

#[derive(Default)]
struct Day {
    apps: HashMap<String, Usage>,
    /// Written by the whole Mac, macOS included.
    written: u64,
}

#[derive(Default)]
pub struct History {
    file: Option<PathBuf>,
    days: BTreeMap<i64, Day>,
    /// Counters at the previous reading. None before the first one.
    written: Option<HashMap<ProcKey, u64>>,
    received: HashMap<String, u64>,
    device: u64,
    /// Name and path of the app each PID belongs to, or last belonged to.
    owners: HashMap<i32, (String, String)>,
}

/// Totals of a period.
#[derive(Debug, Default)]
pub struct Summary {
    pub apps: Vec<(String, Usage)>,
    pub downloaded: u64,
    /// By the whole Mac.
    pub written: u64,
    /// Part of `written` that belongs to no app: macOS itself, mostly.
    pub written_by_others: u64,
    /// First day that holds something.
    pub since: Option<i64>,
}

impl History {
    pub fn load() -> Self {
        let file = std::env::var_os("HOME")
            .map(|home| Path::new(&home).join("Library/Application Support/iProcess/history.tsv"));
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        Self {
            file,
            days: parse(&text.unwrap_or_default()),
            ..Default::default()
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // A crash in the middle must not leave half a file.
        let draft = file.with_extension("tmp");
        std::fs::write(&draft, format(&self.days))?;
        std::fs::rename(draft, file)
    }

    pub fn clear(&mut self) {
        self.days.clear();
    }

    /// Adds what changed since the previous call. `device` counts all bytes
    /// written to the drives since the Mac started.
    pub fn record(&mut self, today: i64, groups: &[Group], traffic: &Traffic, device: u64) {
        let mut written = HashMap::new();
        let mut added: Vec<((String, String), u64, u64)> = Vec::new();
        for group in groups {
            let mut bytes = 0;
            for process in &group.members {
                let owner = (group.name.clone(), group.path.clone());
                self.owners.insert(process.key.pid, owner);
                if process.key.start == 0 {
                    continue;
                }
                written.insert(process.key, process.written);
                if let Some(before) = &self.written {
                    // A process we did not know started since: all of it is new.
                    let before = before.get(&process.key).copied().unwrap_or(0);
                    bytes += process.written.saturating_sub(before);
                }
            }
            added.push(((group.name.clone(), group.path.clone()), 0, bytes));
        }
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
                let owner = self.owners.get(&pid).cloned();
                let owner = owner.unwrap_or_else(|| (name.to_owned(), String::new()));
                added.push((owner, bytes, 0));
            }
        }

        self.days.retain(|day, _| *day > today - DAYS);
        let day = self.days.entry(today).or_default();
        for ((name, path), downloaded, bytes) in added {
            if downloaded + bytes == 0 {
                continue;
            }
            let app = day.apps.entry(name).or_default();
            app.downloaded += downloaded;
            app.written += bytes;
            if !path.is_empty() {
                app.path = path;
            }
        }
        if self.written.is_some() {
            day.written += device.saturating_sub(self.device);
        }
        self.device = device;
        self.written = Some(written);
        self.received.clone_from(&traffic.received);
    }

    /// Adds up the last `days` days, today included.
    pub fn summary(&self, today: i64, days: i64) -> Summary {
        let mut summary = Summary::default();
        let mut apps: HashMap<&str, Usage> = HashMap::new();
        for (number, day) in self.days.range(today - days + 1..) {
            if !day.apps.is_empty() {
                summary.since.get_or_insert(*number);
            }
            summary.written += day.written;
            for (name, usage) in &day.apps {
                let app = apps.entry(name).or_default();
                app.downloaded += usage.downloaded;
                app.written += usage.written;
                if !usage.path.is_empty() {
                    app.path.clone_from(&usage.path);
                }
            }
        }
        summary.downloaded = apps.values().map(|a| a.downloaded).sum();
        let by_apps = apps.values().map(|a| a.written).sum();
        summary.written = summary.written.max(by_apps);
        summary.written_by_others = summary.written - by_apps;
        summary.apps = apps.into_iter().map(|(n, u)| (n.to_owned(), u)).collect();
        summary
    }
}

/// What the apps open now have written since each was launched, and the whole
/// Mac since it started. macOS shows nobody but itself the share of each of its
/// own processes, so that part stays in one piece.
pub fn since_start(groups: &[Group], device: u64) -> Summary {
    let mut apps: HashMap<&str, Usage> = HashMap::new();
    for group in groups {
        let app = apps.entry(&group.name).or_default();
        app.path.clone_from(&group.path);
        app.written += group.members.iter().map(|p| p.written).sum::<u64>();
    }
    let by_apps = apps.values().map(|a| a.written).sum();
    let written = device.max(by_apps);
    Summary {
        apps: apps.into_iter().map(|(n, u)| (n.to_owned(), u)).collect(),
        written,
        written_by_others: written - by_apps,
        ..Default::default()
    }
}

/// Days since 1970 on the user's own calendar.
pub fn today() -> i64 {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        (now + local.tm_gmtoff).div_euclid(86_400)
    }
}

/// One line per day and app: day, downloaded, written, name, path. The line
/// without a name holds the whole Mac.
fn format(days: &BTreeMap<i64, Day>) -> String {
    let clean = |text: &str| text.replace(['\t', '\n', '\r'], " ");
    let mut text = String::new();
    for (number, day) in days {
        text += &format!("{number}\t0\t{}\t\t\n", day.written);
        for (name, usage) in &day.apps {
            let (name, path) = (clean(name), clean(&usage.path));
            let Usage {
                downloaded,
                written,
                ..
            } = usage;
            text += &format!("{number}\t{downloaded}\t{written}\t{name}\t{path}\n");
        }
    }
    text
}

/// Skips lines it does not understand.
fn parse(text: &str) -> BTreeMap<i64, Day> {
    let mut days: BTreeMap<i64, Day> = BTreeMap::new();
    let line = |line: &str| {
        let mut fields = line.split('\t');
        let number: i64 = fields.next()?.parse().ok()?;
        let downloaded = fields.next()?.parse().ok()?;
        let written = fields.next()?.parse().ok()?;
        let (name, path) = (fields.next()?, fields.next()?.to_owned());
        Some((number, name.to_owned(), path, downloaded, written))
    };
    for (number, name, path, downloaded, written) in text.lines().filter_map(line) {
        let day = days.entry(number).or_default();
        if name.is_empty() {
            day.written = written;
        } else {
            let usage = Usage {
                path,
                downloaded,
                written,
            };
            day.apps.insert(name, usage);
        }
    }
    days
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

    fn usage(summary: &Summary, name: &str) -> (u64, u64) {
        let found = summary.apps.iter().find(|(n, _)| n == name);
        found.map_or((0, 0), |(_, u)| (u.downloaded, u.written))
    }

    #[test]
    fn counts_only_what_is_new() {
        let mut history = History::default();
        let web = |written| app("Web", &[(1, written)]);
        history.record(9, &[web(500)], &traffic(false, &[("web.1", 900)]), 10_000);
        assert!(history.summary(9, 1).apps.is_empty());

        // More from a known process, all of a new helper, and the rest is macOS.
        let grown = app("Web", &[(1, 530), (2, 70)]);
        let now = traffic(true, &[("web.1", 950), ("helper.2", 8)]);
        history.record(9, &[grown], &now, 10_250);
        let summary = history.summary(9, 1);
        assert_eq!(usage(&summary, "Web"), (58, 100));
        assert_eq!((summary.written, summary.written_by_others), (250, 150));

        // Traffic of a process that just ended still goes to its app.
        let now = traffic(true, &[("web.1", 950), ("helper.2", 10), ("curl.7", 5)]);
        history.record(9, &[web(530)], &now, 10_250);
        let summary = history.summary(9, 1);
        assert_eq!(usage(&summary, "Web"), (60, 100));
        assert_eq!(usage(&summary, "curl"), (5, 0));
    }

    #[test]
    fn periods_and_storage() {
        let mut history = History::default();
        for (day, written) in [(1, 0), (2, 10), (30, 30), (31, 60)] {
            history.record(day, &[app("A\tB", &[(1, written)])], &traffic(true, &[]), 0);
        }
        // Day 1 is out: only 30 days are kept.
        assert_eq!(history.days.keys().copied().min(), Some(2));
        assert_eq!(usage(&history.summary(31, 1), "A\tB").1, 30);
        assert_eq!(usage(&history.summary(31, 7), "A\tB").1, 50);
        assert_eq!(usage(&history.summary(31, 30), "A\tB").1, 60);
        assert_eq!(history.summary(31, 7).since, Some(30));

        let text = format(&history.days);
        let read = parse(&(text.clone() + "garbage\n1\tx\n"));
        assert_eq!(read[&31].apps["A B"].written, 30);
        assert_eq!(read.len(), history.days.len());
    }
}
