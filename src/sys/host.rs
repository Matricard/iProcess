//! Machine-wide counters: unified memory, CPU cores, swap, network.

use super::ffi::*;
use std::ffi::CStr;
use std::mem::{size_of, zeroed};

pub fn sysctl<T: Copy>(name: &CStr) -> Option<T> {
    unsafe {
        let mut value: T = zeroed();
        let mut size = size_of::<T>();
        let result = libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        );
        (result == 0 && size == size_of::<T>()).then_some(value)
    }
}

/// Raw value of a setting whose size is not known in advance, such as a text.
pub fn sysctl_bytes(name: &CStr) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 256];
    let mut size = buffer.len();
    let null = std::ptr::null_mut();
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            null,
            0,
        )
    };
    (result == 0).then_some(buffer)
}

/// Bytes (free, total) of the startup disk.
pub fn disk_space() -> (u64, u64) {
    unsafe {
        let mut stat: libc::statfs = zeroed();
        if libc::statfs(c"/".as_ptr(), &mut stat) != 0 {
            return (0, 0);
        }
        let block = u64::from(stat.f_bsize);
        (stat.f_bavail * block, stat.f_blocks * block)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

/// Where every byte of physical memory is. The six parts add up to `total`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Memory {
    pub total: u64,
    /// Memory of the processes in the list, not compressed.
    pub apps: u64,
    /// Same kind of memory, but that no single process accounts for.
    pub shared: u64,
    /// Memory macOS cannot move: kernel, drivers, firmware reservations.
    pub system: u64,
    /// Physical space taken by the compressor.
    pub compressed: u64,
    /// File cache and purgeable memory: given back as soon as an app needs it.
    pub cache: u64,
    pub free: u64,
    /// What the compressor holds, once unpacked.
    pub compressed_original: u64,
    pub swap_used: u64,
    /// Bytes read back from swap, and written to it, since boot.
    pub swapped: (u64, u64),
    pub pressure: Pressure,
}

impl Memory {
    pub fn used(&self) -> u64 {
        self.apps + self.shared + self.system + self.compressed
    }

    /// Counts loaded AI models as used by apps. macOS counts their pages with
    /// its own while the GPU holds them, and as cache when the model rests.
    pub fn claim_models(&mut self, models: u64, on_gpu: u64) {
        let (first, second) = if on_gpu >= models / 2 {
            (&mut self.system, &mut self.cache)
        } else {
            (&mut self.cache, &mut self.system)
        };
        let mut left = models;
        for part in [first, second] {
            let taken = left.min(*part);
            *part -= taken;
            left -= taken;
        }
        self.apps += models - left;
        // Graphics memory belongs to processes too, but macOS counts it with
        // the kernel's for as long as the GPU uses it.
        let counted = if on_gpu >= models / 2 { models } else { 0 };
        let graphics = on_gpu.saturating_sub(counted).min(self.system);
        self.system -= graphics;
        self.apps += graphics;
    }

    /// Sets apart what the listed processes do not account for.
    pub fn assign(&mut self, listed: u64) {
        let all = self.apps + self.shared;
        self.apps = listed.min(all);
        self.shared = all - self.apps;
    }

    fn from_pages(total: u64, page: u64, vm: &VmStatistics64) -> Self {
        let bytes = |pages: u64| pages * page;
        let purgeable = u64::from(vm.purgeable_count).min(vm.internal_page_count.into());
        // The kernel counts speculative pages as both free and file-backed.
        let free = bytes(vm.free_count.saturating_sub(vm.speculative_count).into());
        let cache = bytes(u64::from(vm.external_page_count) + purgeable);
        let compressed = bytes(vm.compressor_page_count.into());
        let apps = bytes(u64::from(vm.internal_page_count) - purgeable);
        // Wired pages plus what the firmware reserved before macOS booted.
        let system = total.saturating_sub(free + cache + compressed + apps);
        Self {
            total,
            apps,
            system,
            compressed,
            cache,
            free,
            compressed_original: bytes(vm.total_uncompressed_pages_in_compressor),
            swapped: (bytes(vm.swapins), bytes(vm.swapouts)),
            ..Default::default()
        }
    }
}

pub struct Host {
    port: u32,
    pub memory_total: u64,
    page_size: u64,
    previous_ticks: Vec<[u32; 4]>,
}

impl Host {
    pub fn new() -> Self {
        Self {
            port: unsafe { mach_host_self() },
            memory_total: sysctl(c"hw.memsize").unwrap_or(0),
            page_size: unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64,
            previous_ticks: Vec::new(),
        }
    }

    pub fn memory(&self) -> Memory {
        let mut vm = VmStatistics64::default();
        let mut count = (size_of::<VmStatistics64>() / 4) as u32;
        let result = unsafe {
            host_statistics64(self.port, HOST_VM_INFO64, (&raw mut vm).cast(), &mut count)
        };
        if result != 0 {
            return Memory {
                total: self.memory_total,
                ..Default::default()
            };
        }
        let mut memory = Memory::from_pages(self.memory_total, self.page_size, &vm);
        if let Some(swap) = sysctl::<libc::xsw_usage>(c"vm.swapusage") {
            memory.swap_used = swap.xsu_used;
        }
        memory.pressure = match sysctl::<i32>(c"kern.memorystatus_vm_pressure_level") {
            Some(4) => Pressure::Critical,
            Some(2) => Pressure::Warning,
            _ => Pressure::Normal,
        };
        memory
    }

    /// Threads of all processes together.
    pub fn threads(&self) -> u32 {
        // task count, thread count, load average, Mach factor
        let mut info = [0u32; 4];
        let (mut set, mut count) = (0, info.len() as u32);
        unsafe {
            if processor_set_default(self.port, &mut set) != 0 {
                return 0;
            }
            processor_set_statistics(set, PROCESSOR_SET_LOAD_INFO, info.as_mut_ptr(), &mut count);
            mach_port_deallocate(mach_task_self_, set);
        }
        info[1]
    }

    /// Load of each core since the previous call, 0..=1.
    pub fn cores(&mut self) -> Vec<f32> {
        let mut ticks: Vec<[u32; 4]> = Vec::new();
        unsafe {
            let (mut cpus, mut info, mut words) = (0u32, std::ptr::null_mut::<u32>(), 0u32);
            if host_processor_info(
                self.port,
                PROCESSOR_CPU_LOAD_INFO,
                &mut cpus,
                &mut info,
                &mut words,
            ) != 0
            {
                return Vec::new();
            }
            for core in std::slice::from_raw_parts(info, words as usize)
                .as_chunks::<4>()
                .0
            {
                ticks.push(*core);
            }
            vm_deallocate(mach_task_self_, info as usize, words as usize * 4);
        }
        let loads = if self.previous_ticks.len() == ticks.len() {
            ticks
                .iter()
                .zip(&self.previous_ticks)
                .map(|(now, before)| load(now, before))
                .collect()
        } else {
            vec![0.0; ticks.len()]
        };
        self.previous_ticks = ticks;
        loads
    }
}

/// Ticks are [user, system, idle, nice].
fn load(now: &[u32; 4], before: &[u32; 4]) -> f32 {
    let delta: Vec<u32> = now
        .iter()
        .zip(before)
        .map(|(n, b)| n.wrapping_sub(*b))
        .collect();
    let total: u64 = delta.iter().map(|d| u64::from(*d)).sum();
    if total == 0 {
        0.0
    } else {
        1.0 - delta[2] as f32 / total as f32
    }
}

/// Total bytes (received, sent) on physical interfaces since boot.
///
/// The usual list of interfaces (`NET_RT_IFLIST2`) cuts these counters to 32
/// bits, so they start again every 4 GB. This table has them whole.
pub fn read_network() -> (u64, u64) {
    let count = net_table::<u32>(&[IFMIB_SYSTEM, IFMIB_IFCOUNT]).unwrap_or(0);
    let mut total = (0, 0);
    for index in 1..=count as i32 {
        let row = [IFMIB_IFDATA, index, IFDATA_GENERAL];
        let Some(interface) = net_table::<IfMibData>(&row) else {
            continue;
        };
        // Ethernet and Wi-Fi are `en*`. VPN tunnels would count the same bytes twice.
        if interface
            .name
            .starts_with(&[b'e' as libc::c_char, b'n' as libc::c_char])
        {
            total.0 += interface.data.ifi_ibytes;
            total.1 += interface.data.ifi_obytes;
        }
    }
    total
}

fn net_table<T: Copy>(path: &[i32]) -> Option<T> {
    let mut mib = vec![libc::CTL_NET, libc::PF_LINK, NETLINK_GENERIC];
    mib.extend(path);
    unsafe {
        let mut value: T = zeroed();
        let mut size = size_of::<T>();
        let result = libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            (&raw mut value).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        );
        (result == 0 && size == size_of::<T>()).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_belong_to_apps() {
        let memory = Memory {
            apps: 5,
            system: 24,
            cache: 3,
            ..Default::default()
        };
        let parts = |m: Memory| (m.apps, m.system, m.cache);
        let mut busy = memory;
        busy.claim_models(20, 21);
        assert_eq!(parts(busy), (26, 3, 3));
        let mut resting = Memory {
            system: 4,
            cache: 23,
            ..memory
        };
        resting.claim_models(20, 1);
        assert_eq!(parts(resting), (26, 3, 3));
        resting.claim_models(100, 0);
        assert_eq!(parts(resting), (32, 0, 0));
    }

    #[test]
    fn the_list_and_the_shared_part_make_the_whole() {
        let mut memory = Memory {
            apps: 10,
            system: 4,
            compressed: 1,
            ..Default::default()
        };
        memory.assign(7);
        assert_eq!((memory.apps, memory.shared, memory.used()), (7, 3, 15));
        memory.assign(12);
        assert_eq!((memory.apps, memory.shared, memory.used()), (10, 0, 15));
    }

    #[test]
    fn memory_parts_add_up_to_total() {
        let vm = VmStatistics64 {
            free_count: 97_229,
            speculative_count: 27_518,
            wire_count: 309_108,
            purgeable_count: 62_435,
            external_page_count: 625_096,
            internal_page_count: 1_291_200,
            compressor_page_count: 25_265,
            ..Default::default()
        };
        let m = Memory::from_pages(38_654_705_664, 16_384, &vm);
        assert_eq!(m.used() + m.cache + m.free, m.total);
        assert!(m.system >= 309_108 * 16_384);
    }

    #[test]
    fn live_threads_and_disk() {
        assert!(Host::new().threads() > 0);
        let (free, total) = disk_space();
        assert!(free <= total && total > 0);
    }

    #[test]
    fn live_memory_adds_up() {
        let m = Host::new().memory();
        assert!(m.total > 0 && m.apps > 0 && m.system > 0);
        assert_eq!(m.used() + m.cache + m.free, m.total);
    }

    #[test]
    fn core_load_survives_counter_wrap() {
        assert_eq!(load(&[4, 0, 5, 0], &[u32::MAX, 0, 0, 0]), 0.5);
        assert_eq!(load(&[1, 1, 1, 1], &[1, 1, 1, 1]), 0.0);
    }
}
