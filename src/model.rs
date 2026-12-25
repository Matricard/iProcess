//! Turns raw samples into what the window shows: apps, history, sorting.

use crate::history::History;
use crate::sys::host::Memory;
use crate::sys::process::{ProcKey, Process};
use crate::sys::{Sample, apps};
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};

/// Usual number of seconds between two samples. Apple's graphics driver holds a few hundred
/// megabytes for about a second after each redraw, so refreshing faster would
/// keep iProcess itself near the top of its own list.
pub const INTERVAL: usize = 2;

/// Samples kept per curve: two minutes at the usual pace, so that a spike is
/// easy to see.
pub const HISTORY: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    App,
    Background,
    System,
}

/// An app with all of its helpers, or a lone process.
#[derive(Clone, Debug)]
pub struct Group {
    /// The main process.
    pub key: ProcKey,
    pub name: String,
    /// App bundle, or the executable when there is none.
    pub path: String,
    pub kind: Kind,
    pub total: Process,
    /// Largest first. Always holds at least the main process.
    pub members: Vec<Process>,
}

/// Recent values, oldest first.
pub type Series = VecDeque<f32>;

fn push<T>(series: &mut VecDeque<T>, value: T) {
    if series.len() == HISTORY {
        series.pop_front();
    }
    series.push_back(value);
}

/// A line of the list. A group and its main process share a PID.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Group(ProcKey),
    Process(ProcKey),
}

#[derive(Default)]
pub struct Model {
    pub sample: Sample,
    pub groups: Vec<Group>,
    pub cpu: Series,
    pub gpu: Series,
    pub disk: Series,
    pub network: Series,
    pub history: History,
    /// Seconds between two values of the curves.
    pub interval: usize,
    /// The interval to use from the next sample on.
    pub wanted_interval: usize,
}

impl Model {
    pub fn update(&mut self, sample: Sample, running: &HashMap<i32, String>) {
        self.groups = group(&sample.processes, running);
        if self.interval != self.wanted_interval {
            // Values of two different paces cannot share one time axis.
            self.interval = self.wanted_interval;
            for series in [
                &mut self.cpu,
                &mut self.gpu,
                &mut self.disk,
                &mut self.network,
            ] {
                series.clear();
            }
        }
        push(&mut self.cpu, sample.cpu());
        push(&mut self.gpu, sample.gpu.unwrap_or(0.0));
        push(&mut self.disk, sample.disk.0 + sample.disk.1);
        push(&mut self.network, sample.network.0 + sample.network.1);
        self.history
            .record(&self.groups, &sample.traffic, sample.totals);
        self.sample = sample;
    }
}

/// Memory in use by apps, background processes, and the system with its kernel,
/// as the list shows them, then shared and compressed memory.
pub fn memory_parts(groups: &[Group], memory: &Memory) -> [u64; 5] {
    let of = |kind| {
        let groups = groups.iter().filter(|g| g.kind == kind);
        groups.map(|g| g.total.memory).sum()
    };
    [
        of(Kind::App),
        of(Kind::Background),
        of(Kind::System),
        memory.shared,
        memory.compressed,
    ]
}

fn group(processes: &[Process], running: &HashMap<i32, String>) -> Vec<Group> {
    let by_pid: HashMap<i32, &Process> = processes.iter().map(|p| (p.key.pid, p)).collect();
    let mut members: HashMap<i32, Vec<Process>> = HashMap::new();
    for process in processes {
        // A Dock app stands on its own, even when another app launched it. So
        // does an AI model, so that it can be seen and closed by itself.
        let own = running.contains_key(&process.key.pid)
            || process.model.is_some()
            || !by_pid.contains_key(&process.leader);
        let leader = if own { process.key.pid } else { process.leader };
        members.entry(leader).or_default().push(process.clone());
    }
    members
        .into_iter()
        .map(|(pid, mut members)| {
            members.sort_by_key(|p| std::cmp::Reverse(p.memory));
            let main = by_pid[&pid];
            let bundle = apps::bundle_of(&main.path);
            let bundle_name = bundle
                .and_then(|b| b.rsplit('/').next())
                .map(|n| n.trim_end_matches(".app").to_owned());
            let model_name = main
                .model
                .as_ref()
                .filter(|m| !m.name.is_empty())
                .map(|m| format!("{} · {}", m.name, main.name));
            let name = running
                .get(&pid)
                .filter(|n| !n.is_empty())
                .cloned()
                .or(model_name)
                .or(bundle_name)
                .unwrap_or_else(|| main.name.clone());
            let kind = if running.contains_key(&pid) {
                Kind::App
            } else if !main.mine || is_system_path(&main.path) {
                Kind::System
            } else {
                Kind::Background
            };
            let mut total = Process {
                name: name.clone(),
                ..main.clone()
            };
            total.memory = members.iter().map(|p| p.memory).sum();
            total.packed = members.iter().map(|p| p.packed).sum();
            total.cpu = members.iter().map(|p| p.cpu).sum();
            total.gpu = members.iter().map(|p| p.gpu).sum();
            total.disk = members.iter().map(|p| p.disk).sum();
            let path = bundle.unwrap_or(&main.path).to_owned();
            Group {
                key: main.key,
                name,
                path,
                kind,
                total,
                members,
            }
        })
        .collect()
}

fn is_system_path(path: &str) -> bool {
    [
        "/System/",
        "/usr/libexec/",
        "/usr/sbin/",
        "/sbin/",
        "/Library/Apple/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Name,
    Memory,
    Packed,
    Cpu,
    Gpu,
    Disk,
}

/// Order for `a` before `b`. Numbers go largest first, names from A to Z;
/// `reversed` flips both. PIDs break ties so rows never swap at random.
pub fn compare(column: Column, reversed: bool, a: &Process, b: &Process) -> Ordering {
    let order = match column {
        Column::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        Column::Memory => b.memory.cmp(&a.memory),
        Column::Packed => b.packed.cmp(&a.packed),
        // Sort on what is displayed, so that rows do not jump over invisible digits.
        Column::Cpu => tenths(b.cpu).cmp(&tenths(a.cpu)),
        Column::Gpu => tenths(b.gpu).cmp(&tenths(a.gpu)),
        Column::Disk => b.disk.total_cmp(&a.disk),
    };
    let order = if reversed { order.reverse() } else { order };
    order.then(b.memory.cmp(&a.memory)).then(a.key.cmp(&b.key))
}

fn tenths(share: f32) -> i32 {
    (share * 1000.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: i32, leader: i32, memory: u64, path: &str) -> Process {
        Process {
            key: ProcKey {
                pid,
                start: pid as u64,
            },
            leader,
            memory,
            mine: true,
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_model_is_not_hidden_in_the_app_that_loaded_it() {
        let mut server = process(2, 1, 20, "/opt/llama-server");
        server.model = Some(crate::sys::models::Loaded {
            name: "Qwen".into(),
            memory: 18,
        });
        let terminal = process(
            1,
            1,
            5,
            "/Applications/Terminal.app/Contents/MacOS/Terminal",
        );
        let groups = group(&[terminal, server], &HashMap::new());
        let find = |pid| groups.iter().find(|g| g.key.pid == pid).unwrap();
        assert_eq!(find(1).total.memory, 5);
        assert_eq!(find(2).total.memory, 20);
        assert_eq!(find(2).name, "Qwen · llama-server");
    }

    #[test]
    fn helpers_count_toward_their_app() {
        let list = [
            process(10, 10, 100, "/Applications/Web.app/Contents/MacOS/web"),
            process(11, 10, 700, "/Applications/Web.app/Contents/MacOS/tab"),
            process(12, 10, 50, "/Applications/Other.app/Contents/MacOS/other"),
            process(13, 99, 5, "/opt/tool"),
        ];
        let running = HashMap::from([(10, "Web".into()), (12, "Other".into())]);
        let groups = group(&list, &running);
        let find = |pid| groups.iter().find(|g| g.key.pid == pid).unwrap();
        assert_eq!(groups.len(), 3);
        assert_eq!(find(10).total.memory, 800);
        assert_eq!(find(10).members[0].key.pid, 11);
        assert_eq!(find(12).kind, Kind::App);
        // Its leader is gone: it stands alone rather than disappearing.
        assert_eq!(find(13).kind, Kind::Background);
    }

    #[test]
    fn no_byte_is_lost_by_grouping() {
        let list: Vec<_> = (1..50)
            .map(|i| process(i, i / 3, i as u64, "/opt/x"))
            .collect();
        let total: u64 = group(&list, &HashMap::new())
            .iter()
            .map(|g| g.total.memory)
            .sum();
        assert_eq!(total, list.iter().map(|p| p.memory).sum::<u64>());
    }

    #[test]
    fn history_is_bounded() {
        let mut series = Series::new();
        for i in 0..HISTORY + 10 {
            push(&mut series, i as f32);
        }
        assert_eq!(series.len(), HISTORY);
        assert_eq!(series.back(), Some(&((HISTORY + 9) as f32)));
    }
}
