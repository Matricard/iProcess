//! Everything that talks to macOS. No UI code here.

pub mod apps;
mod ffi;
pub mod host;
mod iokit;
pub mod kill;
pub mod machine;
pub mod models;
pub mod process;
pub mod traffic;

use crate::history::Totals;
use host::{Host, Memory};
use process::{Process, ProcessReader};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use traffic::Traffic;

/// One reading of the whole machine.
#[derive(Clone, Default)]
pub struct Sample {
    pub memory: Memory,
    pub gpu_memory: u64,
    /// Load per core, 0..=1.
    pub cores: Vec<f32>,
    pub gpu: Option<f32>,
    /// Bytes per second: read, written.
    pub disk: (f32, f32),
    /// Bytes per second: read back from swap, written to it. Part of `disk`.
    pub swap: (f32, f32),
    /// Bytes per second: received, sent.
    pub network: (f32, f32),
    /// Startup disk, in bytes: free, total.
    pub disk_space: (u64, u64),
    pub threads: u32,
    /// Whole Mac, since it started.
    pub totals: Totals,
    pub traffic: Traffic,
    pub processes: Vec<Process>,
}

impl Sample {
    pub fn cpu(&self) -> f32 {
        self.cores.iter().sum::<f32>() / self.cores.len().max(1) as f32
    }
}

/// When, then bytes of the disk, the network and swap. Cumulative since boot.
type Counters = (Instant, [(u64, u64); 3]);

pub struct Sampler {
    host: Host,
    processes: ProcessReader,
    previous: Option<Counters>,
    traffic: Arc<Mutex<Traffic>>,
}

impl Sampler {
    pub fn new() -> Self {
        let mut host = Host::new();
        let cores = host.cores().len();
        Self {
            host,
            processes: ProcessReader::new(cores),
            previous: None,
            traffic: traffic::watch(),
        }
    }

    pub fn sample(&mut self) -> Sample {
        // Side by side, since pages move between what these two count.
        let gpu = iokit::read_gpu();
        let mut memory = self.host.memory();
        let mut processes = self.processes.read(&gpu.time_by_pid);
        let (disk, network, now) = (iokit::read_disk(), host::read_network(), Instant::now());
        let (mut disk_rate, mut network_rate, mut swap_rate) = Default::default();
        if let Some((at, [old_disk, old_network, old_swap])) = self.previous {
            let secs = (now - at).as_secs_f32();
            let rate = |new: (u64, u64), old: (u64, u64)| {
                (
                    new.0.saturating_sub(old.0) as f32 / secs,
                    new.1.saturating_sub(old.1) as f32 / secs,
                )
            };
            disk_rate = rate(disk, old_disk);
            network_rate = rate(network, old_network);
            swap_rate = rate(memory.swapped, old_swap);
        }
        self.previous = Some((now, [disk, network, memory.swapped]));
        let models = processes.iter().filter_map(|p| p.model.as_ref());
        memory.claim_models(models.map(|m| m.memory).sum(), gpu.memory);
        let listed = processes.iter().filter(|p| p.key.pid != 0);
        memory.assign(listed.map(|p| p.memory).sum());
        // Tools give the kernel a few megabytes, and count the rest nowhere.
        if let Some(kernel) = processes.iter_mut().find(|p| p.key.pid == 0) {
            (kernel.memory, kernel.packed) = (memory.system, 0);
        }
        let (swap, upkeep) = iokit::read_file_system();
        Sample {
            memory,
            gpu_memory: gpu.memory,
            cores: self.host.cores(),
            gpu: gpu.utilization,
            disk: disk_rate,
            swap: swap_rate,
            network: network_rate,
            disk_space: host::disk_space(),
            threads: self.host.threads(),
            totals: Totals {
                received: network.0,
                written: disk.1,
                swap,
                upkeep,
            },
            traffic: self.traffic.lock().unwrap().clone(),
            processes,
        }
    }
}
