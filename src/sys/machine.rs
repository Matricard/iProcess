//! What the Mac is made of. Read once: none of it changes while it runs.

use super::{host, iokit};
use std::ffi::{CStr, CString};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Cores of one kind, named by macOS: "Super", "Performance", "Efficiency"…
pub struct CoreKind {
    pub name: String,
    pub count: u32,
}

#[derive(Default)]
pub struct Machine {
    pub chip: String,
    pub cores: Vec<CoreKind>,
    pub gpu_cores: Option<u64>,
    pub drive: Option<String>,
    /// Changes each time the Mac starts.
    pub session: String,
    boot: Option<SystemTime>,
}

impl Machine {
    pub fn read() -> Self {
        let mut machine = Self {
            chip: text(c"machdep.cpu.brand_string").unwrap_or_default(),
            gpu_cores: iokit::gpu_cores(),
            session: text(c"kern.bootsessionuuid").unwrap_or_default(),
            drive: iokit::drive_model(),
            boot: host::sysctl::<libc::timeval>(c"kern.boottime")
                .map(|t| UNIX_EPOCH + Duration::from_secs(t.tv_sec.max(0) as u64)),
            ..Default::default()
        };
        for level in 0..host::sysctl::<u32>(c"hw.nperflevels").unwrap_or(0) {
            let key = |field: &str| CString::new(format!("hw.perflevel{level}.{field}")).unwrap();
            let read = |field: &str| host::sysctl::<u32>(&key(field)).unwrap_or(0);
            let count = read("logicalcpu");
            machine.cores.push(CoreKind {
                name: text(&key("name")).unwrap_or_default(),
                count,
            });
        }
        machine
    }

    /// Seconds since 1970.
    pub fn started(&self) -> i64 {
        let since = self.boot.and_then(|b| b.duration_since(UNIX_EPOCH).ok());
        since.map_or(0, |t| t.as_secs() as i64)
    }

    pub fn uptime(&self) -> Option<Duration> {
        self.boot?.elapsed().ok()
    }
}

fn text(name: &CStr) -> Option<String> {
    let bytes = host::sysctl_bytes(name)?;
    let text = CStr::from_bytes_until_nul(&bytes).ok()?.to_str().ok()?;
    Some(text.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_mac() {
        let machine = Machine::read();
        assert!(!machine.chip.is_empty() && !machine.session.is_empty());
        assert!(machine.uptime().is_some_and(|t| t > Duration::ZERO));
    }
}
