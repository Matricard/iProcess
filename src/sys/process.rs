//! Per-process readings.
//!
//! macOS lets us read detailed counters only for the user's own processes. For
//! the others we ask `/usr/bin/top` and `/bin/ps`, which Apple ships with the
//! rights to read them, so iProcess itself never needs an administrator password.

use super::ffi::*;
use super::models::{self, Loaded};
use crate::text::tr;
use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::mem::{size_of, zeroed};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `top` costs about 0.25 s of CPU per run, and measuring a large model about
/// 0.1 s, so both happen rarely.
const TOP_INTERVAL: Duration = Duration::from_secs(10);

/// `top` counts graphics memory in use by the GPU as compressed. From this much
/// on, count the compressed pages ourselves.
const DOUBTFUL: u64 = 512 << 20;

/// Identifies a process even if macOS reuses its PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ProcKey {
    pub pid: i32,
    /// Start time in mach units, 0 when macOS does not disclose it.
    pub start: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Process {
    pub key: ProcKey,
    /// PID of the app macOS holds responsible for this process.
    pub leader: i32,
    pub name: String,
    pub path: String,
    /// Belongs to the current user, so it can be closed.
    pub mine: bool,
    /// What it holds in RAM right now, GPU memory and mapped AI model included.
    pub memory: u64,
    /// The rest of its physical footprint: compressed, or swapped to disk.
    pub packed: u64,
    /// AI model it holds in memory. Its name can be empty.
    pub model: Option<Loaded>,
    /// Share of the whole machine, 0..=1.
    pub cpu: f32,
    pub gpu: f32,
    /// Bytes per second.
    pub disk: f32,
    /// Bytes written to disk since it started.
    pub written: u64,
}

impl Process {
    /// All the memory it uses, compressed or not.
    pub fn footprint(&self) -> u64 {
        self.memory + self.packed
    }
}

#[derive(Clone)]
struct Identity {
    name: String,
    path: String,
    leader: i32,
    comm: [libc::c_char; 16],
}

#[derive(Clone, Copy, Default)]
struct Counters {
    cpu_ns: u64,
    gpu_ns: u64,
    disk: u64,
}

/// Average of the values added since it was last taken.
#[derive(Default)]
struct Average {
    sum: u64,
    count: u64,
}

impl Average {
    fn take(&mut self) -> Option<u64> {
        let Self { sum, count } = std::mem::take(self);
        sum.checked_div(count)
    }
}

/// Our own memory rises at each redraw, right after the processes are read. One
/// reading per round would always catch its lowest point, so take several.
fn watch_own_memory() -> Arc<Mutex<Average>> {
    let average = Arc::new(Mutex::new(Average::default()));
    let shared = Arc::downgrade(&average);
    std::thread::spawn(move || {
        while let Some(average) = shared.upgrade() {
            if let Some(usage) = rusage(std::process::id() as i32) {
                let mut average = average.lock().unwrap();
                average.sum += usage.phys_footprint;
                average.count += 1;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    average
}

type ResponsibleFn = unsafe extern "C" fn(i32) -> i32;

pub struct ProcessReader {
    uid: u32,
    cores: f32,
    /// Mach time units to nanoseconds.
    timebase: f64,
    responsible: Option<ResponsibleFn>,
    identities: HashMap<ProcKey, Identity>,
    previous: HashMap<ProcKey, Counters>,
    previous_at: Option<Instant>,
    /// PID → (physical footprint, compressed or swapped part of it).
    top: HashMap<i32, (u64, u64)>,
    own: Arc<Mutex<Average>>,
    models: HashMap<ProcKey, Loaded>,
    top_at: Option<Instant>,
}

impl ProcessReader {
    pub fn new(cores: usize) -> Self {
        let mut timebase = MachTimebase { numer: 1, denom: 1 };
        unsafe { mach_timebase_info(&mut timebase) };
        // Not in the public SDK, so look it up at run time and live without it if needed.
        let responsible = unsafe {
            let symbol = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_get_pid_responsible_for_pid".as_ptr(),
            );
            (!symbol.is_null()).then(|| std::mem::transmute::<*mut c_void, ResponsibleFn>(symbol))
        };
        Self {
            uid: unsafe { libc::getuid() },
            cores: cores.max(1) as f32,
            timebase: f64::from(timebase.numer) / f64::from(timebase.denom),
            responsible,
            identities: HashMap::new(),
            previous: HashMap::new(),
            previous_at: None,
            top: HashMap::new(),
            own: watch_own_memory(),
            models: HashMap::new(),
            top_at: None,
        }
    }

    pub fn read(&mut self, gpu_time: &HashMap<i32, u64>) -> Vec<Process> {
        let refresh = self.top_at.is_none_or(|at| at.elapsed() >= TOP_INTERVAL);
        if refresh {
            self.models.clear();
            self.top = read_top();
            self.top_at = Some(Instant::now());
        }
        let ps = read_ps();
        let now = Instant::now();
        let elapsed = self.previous_at.map(|at| (now - at).as_secs_f32());

        let mut processes = Vec::with_capacity(1024);
        let mut counters = HashMap::with_capacity(1024);
        let mut identities = HashMap::with_capacity(1024);

        for pid in all_pids() {
            let Some(info) = short_info(pid) else {
                continue;
            };
            let usage = rusage(pid);
            let key = ProcKey {
                pid,
                start: usage.map_or(0, |u| u.proc_start_abstime),
            };
            let identity = match self.identities.remove(&key) {
                // `comm` changes when a process execs another program.
                Some(known) if known.comm == info.comm => known,
                _ => self.identify(pid, &info),
            };

            let mut process = Process {
                key,
                leader: identity.leader,
                name: identity.name.clone(),
                path: identity.path.clone(),
                mine: info.uid == self.uid,
                ..Default::default()
            };
            let mut current = Counters {
                gpu_ns: gpu_time.get(&pid).copied().unwrap_or(0),
                ..Default::default()
            };
            if let Some(u) = usage {
                // A model shows as GPU use or as memory the footprint leaves out.
                let suspect = current.gpu_ns > 0
                    || u.resident_size > u.phys_footprint.saturating_add(256 << 20);
                if refresh
                    && suspect
                    && let Some(model) = models::loaded(pid)
                {
                    self.models.insert(key, model);
                }
                process.model = self.models.get(&key).cloned();
                let mapped = process.model.as_ref().map_or(0, |m| m.memory);
                let mut footprint = u.phys_footprint;
                if pid == std::process::id() as i32 {
                    footprint = self.own.lock().unwrap().take().unwrap_or(footprint);
                }
                if refresh
                    && let Some((_, packed)) = self.top.get_mut(&pid)
                    && *packed >= DOUBTFUL
                {
                    *packed = models::pages(pid).packed;
                }
                let packed = self.top.get(&pid).map_or(0, |(_, packed)| *packed);
                process.packed = packed.min(footprint);
                process.memory = footprint - process.packed + mapped;
                current.cpu_ns = ((u.user_time + u.system_time) as f64 * self.timebase) as u64;
                process.written = u.diskio_byteswritten;
                current.disk = u.diskio_bytesread + u.diskio_byteswritten;
            } else {
                let (resident, cpu_ns) = ps.get(&pid).copied().unwrap_or_default();
                let (footprint, packed) = self.top.get(&pid).copied().unwrap_or((resident, 0));
                process.packed = packed.min(footprint);
                process.memory = footprint - process.packed;
                current.cpu_ns = cpu_ns;
            }
            if let (Some(before), Some(secs)) = (self.previous.get(&key), elapsed) {
                let rate = |now: u64, before: u64| now.saturating_sub(before) as f32 / secs;
                process.cpu = (rate(current.cpu_ns, before.cpu_ns) / 1e9 / self.cores).min(1.0);
                process.gpu = (rate(current.gpu_ns, before.gpu_ns) / 1e9).min(1.0);
                process.disk = rate(current.disk, before.disk);
            }
            counters.insert(key, current);
            identities.insert(key, identity);
            processes.push(process);
        }
        self.previous = counters;
        self.previous_at = Some(now);
        self.identities = identities;
        processes
    }

    fn identify(&self, pid: i32, info: &BsdShortInfo) -> Identity {
        let comm = unsafe { CStr::from_ptr(info.comm.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        let path = path_of(pid).unwrap_or_default();
        let base = path
            .rsplit('/')
            .next()
            .filter(|b| !b.is_empty())
            .unwrap_or(&comm);
        let mut name = if pid == 0 {
            tr("Kernel (kernel_task)", "Noyau (kernel_task)").to_owned()
        } else {
            base.to_owned()
        };
        if is_interpreter(base) {
            name = match script_of(pid) {
                // Some servers replace the interpreter's name with their own.
                Some(Program::Named(own)) => own,
                Some(Program::Script(script)) => format!("{base} · {script}"),
                None => name,
            };
        }
        let leader = match self.responsible.map(|f| unsafe { f(pid) }) {
            Some(leader) if leader > 0 => leader,
            _ => pid,
        };
        Identity {
            name,
            path,
            leader,
            comm: info.comm,
        }
    }
}

fn all_pids() -> Vec<i32> {
    let mut pids = vec![0i32; 8192];
    loop {
        let bytes = (pids.len() * size_of::<i32>()) as i32;
        let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        let count = count.max(0) as usize;
        if count < pids.len() {
            pids.truncate(count);
            return pids;
        }
        pids.resize(count * 2, 0);
    }
}

fn short_info(pid: i32) -> Option<BsdShortInfo> {
    let mut info: BsdShortInfo = unsafe { zeroed() };
    let size = size_of::<BsdShortInfo>() as i32;
    let read =
        unsafe { libc::proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, (&raw mut info).cast(), size) };
    (read == size).then_some(info)
}

fn rusage(pid: i32) -> Option<RusageInfoV6> {
    let mut usage: RusageInfoV6 = unsafe { zeroed() };
    let result = unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V6, (&raw mut usage).cast()) };
    (result == 0).then_some(usage)
}

/// Start time of a live process, to make sure a PID still means what we think.
pub fn start_time(pid: i32) -> Option<u64> {
    rusage(pid).map(|u| u.proc_start_abstime)
}

fn path_of(pid: i32) -> Option<String> {
    let mut buffer = vec![0u8; 4096];
    let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), 4096) };
    if length <= 0 {
        return None;
    }
    buffer.truncate(length as usize);
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

fn is_interpreter(name: &str) -> bool {
    let stem = name
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')
        .to_lowercase();
    [
        "node", "python", "ruby", "deno", "bun", "perl", "php", "java",
    ]
    .contains(&stem.as_str())
}

/// What an interpreter runs.
#[derive(Debug, PartialEq)]
enum Program {
    Script(String),
    Named(String),
}

/// File name of the script an interpreter runs, or the name it goes by. Only that name is kept: full
/// command lines can hold secrets.
fn script_of(pid: i32) -> Option<Program> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut buffer = vec![0u8; 64 * 1024];
    let mut size = buffer.len();
    let result = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return None;
    }
    let raw = &buffer[..size];
    parse_name(raw)
        .map(Program::Named)
        .or_else(|| parse_script(raw).map(Program::Script))
}

/// Name in the first argument, unless it is the interpreter's. Only its first
/// word is kept, for the same reason as above.
fn parse_name(raw: &[u8]) -> Option<String> {
    let rest = raw.get(4..)?;
    let end = rest.iter().position(|b| *b == 0)?;
    let start = end + rest[end..].iter().position(|b| *b != 0)?;
    let first = String::from_utf8_lossy(rest[start..].split(|b| *b == 0).next()?);
    let name = first.split_whitespace().next()?.rsplit('/').next()?;
    let name = name.trim_start_matches('-').trim_end_matches(':');
    let own = name.chars().any(char::is_alphabetic) && !is_interpreter(name);
    own.then(|| name.to_owned())
}

/// Layout: argc (i32), executable path, NUL padding, then argc NUL-ended arguments.
fn parse_script(raw: &[u8]) -> Option<String> {
    let argc = i32::from_ne_bytes(raw.get(..4)?.try_into().ok()?) as usize;
    let rest = &raw[4..];
    let end = rest.iter().position(|b| *b == 0)?;
    let args = end + rest[end..].iter().position(|b| *b != 0)?;
    let mut list = rest[args..]
        .split(|b| *b == 0)
        .take(argc)
        .skip(1)
        .map(String::from_utf8_lossy);
    let mut first = list.next()?;
    if first == "-m" {
        return Some(list.next()?.into_owned());
    }
    // Stop at inline code (`-c`, `-e`) and at options that may take a value.
    while first.starts_with("--") && first.contains('=') || first == "-u" {
        first = list.next()?;
    }
    if first.starts_with('-') {
        return None;
    }
    let mut parts = first.rsplit('/').filter(|p| !p.is_empty());
    let file = parts.next()?;
    // "index.js" alone says nothing: add the folder.
    let generic = ["index", "main", "cli", "server", "__main__"];
    let is_generic = generic.contains(&file.split('.').next().unwrap_or(""));
    match parts.next().filter(|_| is_generic) {
        Some(folder) => Some(format!("{folder}/{file}")),
        None => Some(file.to_owned()),
    }
}

/// PID → (physical footprint, compressed or swapped part), as reported by `top`.
fn read_top() -> HashMap<i32, (u64, u64)> {
    let output = Command::new("/usr/bin/top")
        .args(["-l", "1", "-stats", "pid,mem,cmprs"])
        .output();
    let Ok(output) = output else {
        return HashMap::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .skip_while(|line| !line.starts_with("PID"))
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let footprint = parse_size(fields.next()?)?;
            Some((pid, (footprint, parse_size(fields.next()?)?)))
        })
        .collect()
}

/// PID → (resident bytes, CPU nanoseconds), as reported by `ps`.
fn read_ps() -> HashMap<i32, (u64, u64)> {
    let output = Command::new("/bin/ps")
        .args(["-axo", "pid=,rss=,time="])
        .env("LC_ALL", "C")
        .output();
    let Ok(output) = output else {
        return HashMap::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let resident = fields.next()?.parse::<u64>().ok()? * 1024;
            Some((pid, (resident, parse_time(fields.next()?)?)))
        })
        .collect()
}

/// Parses `"1518M"`, `"7232K"`, `"2G+"`.
fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim_end_matches(['+', '-']);
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let value: f64 = text[..split].parse().ok()?;
    let unit = match text[split..].chars().next() {
        None | Some('B') => 1u64,
        Some('K') => 1 << 10,
        Some('M') => 1 << 20,
        Some('G') => 1 << 30,
        Some('T') => 1 << 40,
        Some(_) => return None,
    };
    Some((value * unit as f64) as u64)
}

/// Parses `"3257:50.18"` (minutes:seconds) into nanoseconds.
fn parse_time(text: &str) -> Option<u64> {
    let mut seconds = 0.0;
    for part in text.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    Some((seconds * 1e9) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("1518M"), Some(1518 << 20));
        assert_eq!(parse_size("7232K+"), Some(7232 << 10));
        assert_eq!(parse_size("0B"), Some(0));
        assert_eq!(parse_size("N/A"), None);
    }

    #[test]
    fn programs_that_rename_themselves() {
        let name = |first| parse_name(&raw_args(&[first, "--key=SECRET"]));
        assert_eq!(name("omlx-server").as_deref(), Some("omlx-server"));
        assert_eq!(name("gunicorn: master [x]").as_deref(), Some("gunicorn"));
        assert_eq!(name("/opt/bin/python3.12"), None);
    }

    #[test]
    fn own_average_starts_over() {
        let mut average = Average { sum: 400, count: 4 };
        assert_eq!(average.take(), Some(100));
        assert_eq!(average.take(), None);
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("99:24.50"), Some(5_964_500_000_000));
        assert_eq!(parse_time("1:00:00"), Some(3_600_000_000_000));
    }

    fn raw_args(args: &[&str]) -> Vec<u8> {
        let mut raw = (args.len() as i32).to_ne_bytes().to_vec();
        raw.extend(b"/usr/bin/node\0\0\0\0");
        for arg in args {
            raw.extend(arg.as_bytes());
            raw.push(0);
        }
        raw.extend(b"SECRET=1\0");
        raw
    }

    #[test]
    fn script_names() {
        let script = |args: &[&str]| parse_script(&raw_args(args));
        assert_eq!(
            script(&["node", "/a/vite/bin/vite.js", "x"]).as_deref(),
            Some("vite.js")
        );
        assert_eq!(
            script(&["node", "/a/shop/server.js"]).as_deref(),
            Some("shop/server.js")
        );
        assert_eq!(
            script(&["python3", "-m", "http.server"]).as_deref(),
            Some("http.server")
        );
        // Inline code and environment variables must never show up.
        assert_eq!(script(&["python3", "-c", "password"]), None);
        assert_eq!(script(&["node"]), None);
    }

    #[test]
    fn reads_itself() {
        let mut reader = ProcessReader::new(1);
        let processes = reader.read(&HashMap::new());
        let me = processes
            .iter()
            .find(|p| p.key.pid == std::process::id() as i32)
            .unwrap();
        assert!(me.mine && me.memory > 0 && me.key.start > 0);
        assert!(processes.iter().any(|p| !p.mine && p.memory > 0));
    }
}
