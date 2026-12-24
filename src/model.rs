//! Turns raw samples into what the window shows: apps, history, sorting.

use crate::sys::process::{ProcKey, Process};
use crate::sys::{Sample, apps};
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};

/// Seconds between two samples. Apple's graphics driver holds a few hundred
/// megabytes for about a second after each redraw, so refreshing faster would
/// keep iProcess itself near the top of its own list.
pub const INTERVAL: usize = 2;

/// Samples kept per curve: five minutes.
pub const HISTORY: usize = 300 / INTERVAL;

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

#[derive(Clone, Default)]
pub struct Track {
    pub memory: VecDeque<f32>,
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
}

impl Track {
    fn push(&mut self, memory: f32, cpu: f32, gpu: f32) {
        for (series, value) in [
            (&mut self.memory, memory),
            (&mut self.cpu, cpu),
            (&mut self.gpu, gpu),
        ] {
            if series.len() == HISTORY {
                series.pop_front();
            }
            series.push_back(value);
        }
    }

    /// Memory gained or lost over the recorded period, in bytes.
    pub fn growth(&self) -> f32 {
        match (self.memory.front(), self.memory.back()) {
            (Some(first), Some(last)) => last - first,
            _ => 0.0,
        }
    }
}

/// History key. A group and its main process share a PID but not a curve.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Group(ProcKey),
    Process(ProcKey),
}

#[derive(Default)]
pub struct Model {
    pub sample: Sample,
    pub groups: Vec<Group>,
    /// Memory of the largest group, the scale of the bars in the list.
    pub largest: u64,
    pub tracks: HashMap<Item, Track>,
    pub machine: Track,
    pub disk: VecDeque<f32>,
    pub network: VecDeque<f32>,
}

impl Model {
    pub fn update(&mut self, sample: Sample, running: &HashMap<i32, String>) {
        self.groups = group(&sample.processes, running);
        self.largest = self
            .groups
            .iter()
            .map(|g| g.total.memory)
            .max()
            .unwrap_or(0);
        self.machine.push(
            sample.memory.used() as f32,
            sample.cpu(),
            sample.gpu.unwrap_or(0.0),
        );
        for (series, value) in [
            (&mut self.disk, sample.disk.0 + sample.disk.1),
            (&mut self.network, sample.network.0 + sample.network.1),
        ] {
            if series.len() == HISTORY {
                series.pop_front();
            }
            series.push_back(value);
        }

        let mut old = std::mem::take(&mut self.tracks);
        let mut record = |item: Item, p: &Process| {
            let mut track = old.remove(&item).unwrap_or_default();
            track.push(p.memory as f32, p.cpu, p.gpu);
            self.tracks.insert(item, track);
        };
        for group in &self.groups {
            record(Item::Group(group.key), &group.total);
            for process in &group.members {
                record(Item::Process(process.key), process);
            }
        }
        self.sample = sample;
    }

    pub fn growth(&self, item: Item) -> f32 {
        self.tracks.get(&item).map_or(0.0, Track::growth)
    }
}

fn group(processes: &[Process], running: &HashMap<i32, String>) -> Vec<Group> {
    let by_pid: HashMap<i32, &Process> = processes.iter().map(|p| (p.key.pid, p)).collect();
    let mut members: HashMap<i32, Vec<Process>> = HashMap::new();
    for process in processes {
        // A Dock app stands on its own, even when another app launched it.
        let own = running.contains_key(&process.key.pid) || !by_pid.contains_key(&process.leader);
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
            let name = running
                .get(&pid)
                .filter(|n| !n.is_empty())
                .cloned()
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
            total.resident = members.iter().map(|p| p.resident).sum();
            total.neural = members.iter().map(|p| p.neural).sum();
            total.cpu = members.iter().map(|p| p.cpu).sum();
            total.gpu = members.iter().map(|p| p.gpu).sum();
            total.disk = members.iter().map(|p| p.disk).sum();
            total.watts = members.iter().map(|p| p.watts).sum();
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
    Growth,
    Cpu,
    Gpu,
    Disk,
}

/// Order for `a` before `b`. Numbers go largest first, names from A to Z;
/// `reversed` flips both. PIDs break ties so rows never swap at random.
pub fn compare(column: Column, reversed: bool, a: (&Process, f32), b: (&Process, f32)) -> Ordering {
    let ((pa, growth_a), (pb, growth_b)) = (a, b);
    let order = match column {
        Column::Name => pa.name.to_lowercase().cmp(&pb.name.to_lowercase()),
        Column::Memory => pb.memory.cmp(&pa.memory),
        Column::Growth => growth_b.total_cmp(&growth_a),
        // Sort on what is displayed, so that rows do not jump over invisible digits.
        Column::Cpu => tenths(pb.cpu).cmp(&tenths(pa.cpu)),
        Column::Gpu => tenths(pb.gpu).cmp(&tenths(pa.gpu)),
        Column::Disk => pb.disk.total_cmp(&pa.disk),
    };
    let order = if reversed { order.reverse() } else { order };
    order
        .then(pb.memory.cmp(&pa.memory))
        .then(pa.key.cmp(&pb.key))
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
    fn history_is_bounded_and_measures_growth() {
        let mut track = Track::default();
        for i in 0..HISTORY + 10 {
            track.push(i as f32, 0.0, 0.0);
        }
        assert_eq!(track.memory.len(), HISTORY);
        assert_eq!(track.growth(), (HISTORY - 1) as f32);
    }
}
