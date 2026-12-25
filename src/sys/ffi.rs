//! Raw macOS interfaces that the `libc` crate does not expose.

use core_foundation::base::CFTypeRef;
use core_foundation::dictionary::{CFDictionaryRef, CFMutableDictionaryRef};
use core_foundation::string::CFStringRef;
use std::os::raw::{c_char, c_int, c_void};

pub const RUSAGE_INFO_V6: c_int = 6;
pub const PROC_PIDT_SHORTBSDINFO: c_int = 13;
/// Any region, with its page counts but no path.
pub const PROC_PIDREGIONINFO: c_int = 7;
/// Same, with the path of the file it maps.
pub const PROC_PIDREGIONPATHINFO: c_int = 8;
/// Next region that maps a file, without page counts.
pub const PROC_PIDREGIONPATHINFO2: c_int = 22;

/// `struct rusage_info_v6` from `<sys/resource.h>`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RusageInfoV6 {
    pub uuid: [u8; 16],
    pub user_time: u64,
    pub system_time: u64,
    pub pkg_idle_wkups: u64,
    pub interrupt_wkups: u64,
    pub pageins: u64,
    pub wired_size: u64,
    pub resident_size: u64,
    pub phys_footprint: u64,
    pub proc_start_abstime: u64,
    pub proc_exit_abstime: u64,
    pub child: [u64; 6],
    pub diskio_bytesread: u64,
    pub diskio_byteswritten: u64,
    pub cpu_time_qos: [u64; 7],
    pub billed_system_time: u64,
    pub serviced_system_time: u64,
    pub logical_writes: u64,
    pub lifetime_max_phys_footprint: u64,
    pub instructions: u64,
    pub cycles: u64,
    pub billed_energy: u64,
    pub serviced_energy: u64,
    pub interval_max_phys_footprint: u64,
    pub runnable_time: u64,
    pub flags: u64,
    pub user_ptime: u64,
    pub system_ptime: u64,
    pub pinstructions: u64,
    pub pcycles: u64,
    pub energy_nj: u64,
    pub penergy_nj: u64,
    pub secure_time: [u64; 2],
    pub neural_footprint: u64,
    pub tail: [u64; 5],
    pub reserved: [u64; 6],
}

const _: () = assert!(size_of::<RusageInfoV6>() == 464);

/// `struct proc_bsdshortinfo` from `<sys/proc_info.h>`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BsdShortInfo {
    pub pid: u32,
    pub ppid: u32,
    pub pgid: u32,
    pub status: u32,
    pub comm: [c_char; 16],
    pub flags: u32,
    pub uid: u32,
    pub gid: u32,
    pub ruid: u32,
    pub rgid: u32,
    pub svuid: u32,
    pub svgid: u32,
    pub rfu: u32,
}

const _: () = assert!(size_of::<BsdShortInfo>() == 64);

/// `struct proc_regionwithpathinfo` from `<sys/proc_info.h>`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegionWithPath {
    pub protection: [u32; 4],
    pub offset: u64,
    pub usage: [u32; 3],
    pub pages_resident: u32,
    pub counts: [u32; 10],
    pub address: u64,
    pub size: u64,
    pub vnode: [u64; 19],
    pub path: [c_char; 1024],
}

const _: () = assert!(size_of::<RegionWithPath>() == 1272);

/// Size of `struct proc_regioninfo`, which `RegionWithPath` starts with.
pub const REGION_INFO_SIZE: usize = 96;

// From `<net/if_mib.h>`.
pub const NETLINK_GENERIC: c_int = 0;
pub const IFMIB_SYSTEM: c_int = 1;
pub const IFMIB_IFCOUNT: c_int = 1;
pub const IFMIB_IFDATA: c_int = 2;
pub const IFDATA_GENERAL: c_int = 1;

/// `struct ifmibdata` from `<net/if_mib.h>`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IfMibData {
    pub name: [c_char; 16],
    pub other: [u32; 9],
    pub data: libc::if_data64,
}

const _: () = assert!(size_of::<IfMibData>() == 180);

/// Leading part of `struct vm_statistics64`. The kernel copies only as many
/// words as we ask for, so newer trailing fields can be left out.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VmStatistics64 {
    pub free_count: u32,
    pub active_count: u32,
    pub inactive_count: u32,
    pub wire_count: u32,
    pub zero_fill_count: u64,
    pub reactivations: u64,
    pub pageins: u64,
    pub pageouts: u64,
    pub faults: u64,
    pub cow_faults: u64,
    pub lookups: u64,
    pub hits: u64,
    pub purges: u64,
    pub purgeable_count: u32,
    pub speculative_count: u32,
    pub decompressions: u64,
    pub compressions: u64,
    pub swapins: u64,
    pub swapouts: u64,
    pub compressor_page_count: u32,
    pub throttled_count: u32,
    pub external_page_count: u32,
    pub internal_page_count: u32,
    pub total_uncompressed_pages_in_compressor: u64,
}

#[repr(C)]
pub struct MachTimebase {
    pub numer: u32,
    pub denom: u32,
}

pub const HOST_VM_INFO64: c_int = 4;
pub const PROCESSOR_CPU_LOAD_INFO: c_int = 2;
pub const PROCESSOR_SET_LOAD_INFO: c_int = 4;

unsafe extern "C" {
    #[link_name = "vm_page_shift"]
    pub static VM_PAGE_SHIFT: c_int;
    pub fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    pub fn mach_timebase_info(info: *mut MachTimebase) -> c_int;
    pub fn mach_host_self() -> u32;
    pub fn host_statistics64(host: u32, flavor: c_int, info: *mut c_void, count: *mut u32)
    -> c_int;
    pub fn host_processor_info(
        host: u32,
        flavor: c_int,
        cpu_count: *mut u32,
        info: *mut *mut u32,
        info_count: *mut u32,
    ) -> c_int;
    pub fn processor_set_default(host: u32, set: *mut u32) -> c_int;
    pub fn processor_set_statistics(
        set: u32,
        flavor: c_int,
        info: *mut u32,
        count: *mut u32,
    ) -> c_int;
    pub fn mach_port_deallocate(task: u32, name: u32) -> c_int;
    pub static mach_task_self_: u32;
    pub fn vm_deallocate(task: u32, address: usize, size: usize) -> c_int;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    pub fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    pub fn IOServiceGetMatchingServices(
        port: u32,
        matching: CFDictionaryRef,
        iterator: *mut u32,
    ) -> c_int;
    pub fn IOIteratorNext(iterator: u32) -> u32;
    pub fn IOObjectRelease(object: u32) -> c_int;
    pub fn IORegistryEntryGetChildIterator(
        entry: u32,
        plane: *const c_char,
        iterator: *mut u32,
    ) -> c_int;
    pub fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CFStringRef,
        allocator: *const c_void,
        options: u32,
    ) -> CFTypeRef;
}
