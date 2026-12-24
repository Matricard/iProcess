//! AI models loaded in memory.
//!
//! llama.cpp and others do not copy a model: they map its file and hand the
//! pages to the GPU. macOS leaves mapped files out of a process's footprint, so
//! tens of gigabytes would show up under nobody's name.

use super::ffi::{PROC_PIDREGIONPATHINFO, PROC_PIDREGIONPATHINFO2, RegionWithPath, VM_PAGE_SHIFT};
use std::ffi::CStr;
use std::mem::{size_of, zeroed};

/// Smaller files are vocabularies and the like.
const SMALLEST: u64 = 64 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Name of the largest model, empty when its file does not tell.
    pub name: String,
    /// Bytes of the model files present in physical memory.
    pub memory: u64,
}

/// Models mapped by a process of the current user.
pub fn loaded(pid: i32) -> Option<Loaded> {
    let mut largest = 0;
    let mut found: Option<Loaded> = None;
    let mut address = 0;
    // Jumps from one mapped file to the next, which is quick. Only the regions
    // of a model are then measured, because macOS counts their pages one by one.
    while let Some(region) = region(pid, PROC_PIDREGIONPATHINFO2, address) {
        let end = region.address + region.size;
        if end <= address {
            break;
        }
        address = end;
        if region.size < SMALLEST {
            continue;
        }
        let path = unsafe { CStr::from_ptr(region.path.as_ptr()) }.to_string_lossy();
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
    found
}

/// First region of the given kind that ends after `address`.
fn region(pid: i32, flavor: i32, address: u64) -> Option<RegionWithPath> {
    let mut region: RegionWithPath = unsafe { zeroed() };
    let size = size_of::<RegionWithPath>() as i32;
    let read = unsafe { libc::proc_pidinfo(pid, flavor, address, (&raw mut region).cast(), size) };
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
