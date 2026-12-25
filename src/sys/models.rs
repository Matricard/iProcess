//! AI models loaded in memory.
//!
//! llama.cpp and others do not copy a model: they map its file and hand the
//! pages to the GPU. macOS leaves mapped files out of a process's footprint, so
//! tens of gigabytes would show up under nobody's name.
//!
//! MLX and others copy the model to graphics memory and close its file. That
//! memory is in the footprint, but nothing tells it holds a model, except the
//! engine the process runs.

use super::ffi::{
    PROC_PIDREGIONINFO, PROC_PIDREGIONPATHINFO, PROC_PIDREGIONPATHINFO2, REGION_INFO_SIZE,
    RegionWithPath, VM_PAGE_SHIFT,
};
use std::ffi::CStr;
use std::io::{Read, Write};
use std::mem::{size_of, zeroed};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::Command;
use std::time::Duration;

/// Smaller files are vocabularies and the like.
const SMALLEST: u64 = 64 << 20;

/// Graphics memory an engine must hold to count as having a model loaded.
const SMALLEST_COPY: u64 = 256 << 20;

/// `VM_MEMORY_IOACCELERATOR` from `<mach/vm_statistics.h>`.
const GRAPHICS_TAG: u32 = 100;

/// How long a server on this Mac gets to name its model.
const PATIENCE: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Name of the largest model, empty when its file does not tell.
    pub name: String,
    /// Bytes of mapped model files present in physical memory. A model copied to
    /// graphics memory adds none: it is in the footprint already.
    pub memory: u64,
}

/// Models held by a process of the current user.
pub fn loaded(pid: i32) -> Option<Loaded> {
    let mut largest = 0;
    let mut found: Option<Loaded> = None;
    let mut engine = false;
    let mut address = 0;
    // Jumps from one mapped file to the next, which is quick. Only the regions
    // of a model are then measured, because macOS counts their pages one by one.
    while let Some(region) = region(pid, PROC_PIDREGIONPATHINFO2, address) {
        let end = region.address + region.size;
        if end <= address {
            break;
        }
        address = end;
        let path = unsafe { CStr::from_ptr(region.path.as_ptr()) }.to_string_lossy();
        engine = engine || is_engine(&path);
        if region.size < SMALLEST {
            continue;
        }
        let Some(name) = model_name(&path) else {
            continue;
        };
        let resident = self::region(pid, PROC_PIDREGIONPATHINFO, region.address).map_or(0, |r| {
            u64::from(r.pages_resident) << unsafe { VM_PAGE_SHIFT }
        });
        let loaded = found.get_or_insert_default();
        loaded.memory += resident;
        if region.size > largest {
            largest = region.size;
            loaded.name = name;
        }
    }
    if found.is_none() && engine && pages(pid).graphics >= SMALLEST_COPY {
        found = Some(Loaded {
            name: ask_name(pid).unwrap_or_default(),
            memory: 0,
        });
    }
    found
}

/// Bytes of a process of the current user, by kind.
#[derive(Default)]
pub struct Pages {
    /// Graphics memory present in RAM.
    pub graphics: u64,
    /// Compressed, or swapped to disk.
    pub packed: u64,
}

/// Goes through all the memory of a process: about 50 ms for a large model.
pub fn pages(pid: i32) -> Pages {
    let mut pages = Pages::default();
    let mut address = 0;
    while let Some(region) = region(pid, PROC_PIDREGIONINFO, address) {
        let end = region.address + region.size;
        if end <= address {
            break;
        }
        address = end;
        let bytes = |count: u32| u64::from(count) << unsafe { VM_PAGE_SHIFT };
        pages.packed += bytes(region.counts[1]);
        if region.usage[2] == GRAPHICS_TAG {
            pages.graphics += bytes(region.pages_resident);
        }
    }
    pages
}

/// Whether a mapped file is the program or the library of an AI engine.
fn is_engine(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or_default();
    let engines = [
        "libmlx", "libllama", "libggml", "libtorch", "llama-", "ollama",
    ];
    engines.iter().any(|engine| file.starts_with(engine))
}

/// Asks the server which model it holds. Only this Mac is ever contacted.
fn ask_name(pid: i32) -> Option<String> {
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pid.to_string()])
        .args(["-iTCP", "-sTCP:LISTEN", "-Fn"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut ports: Vec<u16> = text
        .lines()
        .filter_map(|line| line.strip_prefix('n')?.rsplit_once(':')?.1.parse().ok())
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports.into_iter().take(3).find_map(|port| {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let mut stream = TcpStream::connect_timeout(&address, PATIENCE).ok()?;
        stream.set_read_timeout(Some(PATIENCE)).ok()?;
        stream.set_write_timeout(Some(PATIENCE)).ok()?;
        stream
            .write_all(b"GET /api/status HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .ok()?;
        let mut answer = Vec::new();
        // An answer cut short can still hold the name.
        let _ = stream.take(64 << 10).read_to_end(&mut answer);
        loaded_name(&String::from_utf8_lossy(&answer))
    })
}

/// First of the "loaded_models" in the status of a server.
fn loaded_name(status: &str) -> Option<String> {
    let (_, rest) = status.split_once("\"loaded_models\"")?;
    let list = rest.trim_start().strip_prefix(':')?.trim_start();
    let first = list.strip_prefix('[')?.trim_start().strip_prefix('"')?;
    let name = first.split_once('"')?.0;
    // "author/model"
    name.rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

/// First region of the given kind that ends after `address`.
fn region(pid: i32, flavor: i32, address: u64) -> Option<RegionWithPath> {
    let mut region: RegionWithPath = unsafe { zeroed() };
    let room = size_of::<RegionWithPath>() as i32;
    let size = if flavor == PROC_PIDREGIONINFO {
        REGION_INFO_SIZE as i32
    } else {
        room
    };
    let read = unsafe { libc::proc_pidinfo(pid, flavor, address, (&raw mut region).cast(), room) };
    // Always ends the path, even one that fills the whole field.
    *region.path.last_mut()? = 0;
    (read == size).then_some(region)
}

/// None when the file is not a model.
fn model_name(path: &str) -> Option<String> {
    let mut parts = path.rsplit('/');
    let file = parts.next()?;
    let folder = parts.next().unwrap_or_default();
    // Ollama names its files after their checksum.
    if folder == "blobs" && file.starts_with("sha256-") {
        return Some(String::new());
    }
    let (stem, extension) = file.rsplit_once('.')?;
    if !["gguf", "ggml", "safetensors"].contains(&extension.to_lowercase().as_str()) {
        return None;
    }
    // "Name-00001-of-00004"
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let stem = stem
        .rsplit_once("-of-")
        .filter(|(_, count)| is_number(count))
        .and_then(|(rest, _)| rest.rsplit_once('-'))
        .filter(|(_, index)| is_number(index))
        .map_or(stem, |(name, _)| name);
    // "model" alone says nothing: its folder does.
    let name = if stem == "model" { folder } else { stem };
    Some(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let name = |path| model_name(path);
        assert_eq!(
            name("/m/Qwen-7B-00001-of-00002.gguf").as_deref(),
            Some("Qwen-7B")
        );
        assert_eq!(name("/m/Tiny-of-3.gguf").as_deref(), Some("Tiny-of-3"));
        assert_eq!(
            name("/m/Mini/model-00001-of-00004.safetensors").as_deref(),
            Some("Mini")
        );
        assert_eq!(name("/o/blobs/sha256-ab12").as_deref(), Some(""));
        assert_eq!(name("/usr/lib/libz.dylib"), None);
        assert_eq!(name("/usr/lib/dyld"), None);
    }

    #[test]
    fn engines() {
        assert!(is_engine("/v/mlx/lib/libmlx.dylib"));
        assert!(is_engine("/opt/llama-server"));
        assert!(!is_engine("/Users/me/ollama/notes.txt"));
        assert!(!is_engine("/usr/lib/libz.dylib"));
    }

    #[test]
    fn a_server_names_its_model() {
        let name = |status| loaded_name(status);
        assert_eq!(
            name(r#"{"default_model":"A","loaded_models":["org/Mini-4bit","B"]}"#).as_deref(),
            Some("Mini-4bit")
        );
        assert_eq!(name(r#"{"loaded_models": []}"#), None);
        assert_eq!(name("HTTP/1.0 404 Not Found"), None);
    }

    #[test]
    fn counts_the_pages_of_a_process() {
        let pid = std::process::id() as i32;
        let pages = pages(pid);
        assert!(pages.packed < 1 << 40 && pages.graphics < 1 << 40);
        assert!(region(pid, PROC_PIDREGIONINFO, 0).is_some_and(|r| r.size > 0));
    }

    #[test]
    fn finds_a_mapped_model() {
        use std::os::fd::AsRawFd;
        let path = std::env::temp_dir().join(format!("iprocess-{}.gguf", std::process::id()));
        let length = SMALLEST as usize;
        std::fs::write(&path, vec![7u8; length]).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let pages = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        assert_ne!(pages, libc::MAP_FAILED);
        let bytes = unsafe { std::slice::from_raw_parts(pages.cast::<u8>(), length) };
        assert!(bytes.iter().step_by(4096).all(|b| *b == 7));
        let model = loaded(std::process::id() as i32);
        unsafe { libc::munmap(pages, length) };
        std::fs::remove_file(&path).unwrap();
        let model = model.unwrap();
        assert!(model.name.starts_with("iprocess-"));
        assert!(model.memory > SMALLEST / 2 && model.memory <= SMALLEST);
    }
}
