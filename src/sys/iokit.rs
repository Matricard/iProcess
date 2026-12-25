//! GPU and disk counters from the IOKit registry.

use super::ffi::*;
use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use std::collections::HashMap;
use std::ffi::CStr;

/// An owned IOKit object, released on drop.
struct IoObject(u32);

impl Drop for IoObject {
    fn drop(&mut self) {
        unsafe { IOObjectRelease(self.0) };
    }
}

struct IoIter(IoObject);

impl Iterator for IoIter {
    type Item = IoObject;
    fn next(&mut self) -> Option<IoObject> {
        match unsafe { IOIteratorNext(self.0.0) } {
            0 => None,
            object => Some(IoObject(object)),
        }
    }
}

fn services(class: &CStr) -> Option<IoIter> {
    let mut iterator = 0;
    unsafe {
        let matching = IOServiceMatching(class.as_ptr());
        if matching.is_null() {
            return None;
        }
        // Consumes the matching dictionary.
        let result = IOServiceGetMatchingServices(0, matching.cast_const(), &mut iterator);
        (result == 0 && iterator != 0).then(|| IoIter(IoObject(iterator)))
    }
}

impl IoObject {
    fn children(&self) -> Option<IoIter> {
        let mut iterator = 0;
        let result = unsafe {
            IORegistryEntryGetChildIterator(self.0, c"IOService".as_ptr(), &mut iterator)
        };
        (result == 0 && iterator != 0).then(|| IoIter(IoObject(iterator)))
    }

    fn property(&self, key: &'static str) -> Option<CFType> {
        let key = CFString::from_static_string(key);
        unsafe {
            let value = IORegistryEntryCreateCFProperty(
                self.0,
                key.as_concrete_TypeRef(),
                std::ptr::null(),
                0,
            );
            (!value.is_null()).then(|| CFType::wrap_under_create_rule(value))
        }
    }

    /// What an APFS volume is for.
    fn has_role(&self, role: &str) -> bool {
        let roles = self.property("Role");
        let roles = roles.and_then(|r| r.downcast_into::<CFArray>());
        roles.is_some_and(|roles| {
            roles.iter().any(|item| {
                let item = unsafe { CFType::wrap_under_get_rule(*item) };
                item.downcast::<CFString>().is_some_and(|name| name == role)
            })
        })
    }

    fn dictionary(&self, key: &'static str) -> Option<CFDictionary<CFString, CFType>> {
        let dict = self.property(key)?.downcast_into::<CFDictionary>()?;
        Some(unsafe { CFDictionary::wrap_under_get_rule(dict.as_concrete_TypeRef()) })
    }
}

fn number(dict: &CFDictionary<CFString, CFType>, key: &'static str) -> Option<u64> {
    let value = dict.find(CFString::from_static_string(key))?;
    value
        .downcast::<CFNumber>()?
        .to_i64()
        .map(|n| n.max(0) as u64)
}

#[derive(Default)]
pub struct GpuReading {
    /// 0..=1, absent when the driver does not report it.
    pub utilization: Option<f32>,
    /// Unified memory the GPU is using right now, in bytes.
    pub memory: u64,
    /// Accumulated GPU nanoseconds per process.
    pub time_by_pid: HashMap<i32, u64>,
}

pub fn read_gpu() -> GpuReading {
    let mut reading = GpuReading::default();
    let Some(accelerators) = services(c"IOAccelerator") else {
        return reading;
    };
    for accelerator in accelerators {
        if let Some(stats) = accelerator.dictionary("PerformanceStatistics") {
            if let Some(percent) = number(&stats, "Device Utilization %") {
                let value = percent as f32 / 100.0;
                reading.utilization = Some(reading.utilization.unwrap_or(0.0).max(value));
            }
            reading.memory += number(&stats, "In use system memory").unwrap_or(0);
        }
        // Every process using Metal holds a client object under the accelerator.
        for client in accelerator.children().into_iter().flatten() {
            if let Some((pid, time)) = client_usage(&client) {
                *reading.time_by_pid.entry(pid).or_default() += time;
            }
        }
    }
    reading
}

fn client_usage(client: &IoObject) -> Option<(i32, u64)> {
    let creator = client
        .property("IOUserClientCreator")?
        .downcast_into::<CFString>()?
        .to_string();
    let pid = parse_creator_pid(&creator)?;
    let usage = client.property("AppUsage")?.downcast_into::<CFArray>()?;
    let mut total = 0;
    for item in usage.iter() {
        let entry = unsafe { CFType::wrap_under_get_rule(*item) };
        let Some(dict) = entry.downcast::<CFDictionary>() else {
            continue;
        };
        let dict: CFDictionary<CFString, CFType> =
            unsafe { CFDictionary::wrap_under_get_rule(dict.as_concrete_TypeRef()) };
        total += number(&dict, "accumulatedGPUTime").unwrap_or(0);
    }
    Some((pid, total))
}

/// Parses `"pid 172, WindowServer"`.
fn parse_creator_pid(creator: &str) -> Option<i32> {
    creator
        .strip_prefix("pid ")?
        .split(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

pub fn gpu_cores() -> Option<u64> {
    services(c"IOAccelerator")?.find_map(|gpu| {
        let count = gpu.property("gpu-core-count")?.downcast::<CFNumber>()?;
        u64::try_from(count.to_i64()?).ok()
    })
}

/// Bytes APFS wrote since boot: (swap, its own bookkeeping).
pub fn read_file_system() -> (u64, u64) {
    let sum = |objects: Option<IoIter>, key: &'static str, keep: fn(&IoObject) -> bool| {
        let objects = objects.into_iter().flatten().filter(keep);
        let values = objects.filter_map(|o| number(&o.dictionary("Statistics")?, key));
        values.sum()
    };
    (
        sum(
            services(c"AppleAPFSVolume"),
            "Bytes written to block device",
            |volume| volume.has_role("VM"),
        ),
        sum(
            services(c"AppleAPFSContainer"),
            "Metadata: Number of bytes written",
            |_| true,
        ),
    )
}

/// Name of the internal drive.
pub fn drive_model() -> Option<String> {
    services(c"IONVMeController")?.find_map(|drive| {
        let model = drive.property("Model Number")?;
        let model = model.downcast_into::<CFString>()?.to_string();
        Some(model.trim().to_owned())
    })
}

/// Total bytes (read, written) by every physical drive since boot.
pub fn read_disk() -> (u64, u64) {
    let mut total = (0, 0);
    for drive in services(c"IOBlockStorageDriver").into_iter().flatten() {
        if let Some(stats) = drive.dictionary("Statistics") {
            total.0 += number(&stats, "Bytes (Read)").unwrap_or(0);
            total.1 += number(&stats, "Bytes (Write)").unwrap_or(0);
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creator_pid() {
        assert_eq!(parse_creator_pid("pid 172, WindowServer"), Some(172));
        assert_eq!(parse_creator_pid("WindowServer"), None);
    }
}
