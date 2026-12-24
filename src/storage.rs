//! Small text files in `~/Library/Application Support/iProcess`.

use std::io;
use std::path::{Path, PathBuf};

pub fn file(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let folder = Path::new(&home).join("Library/Application Support/iProcess");
    Some(folder.join(name))
}

pub fn read(file: Option<&Path>) -> String {
    file.and_then(|f| std::fs::read_to_string(f).ok())
        .unwrap_or_default()
}

pub fn write(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // A crash in the middle must not leave half a file.
    let draft = file.with_extension("tmp");
    std::fs::write(&draft, text)?;
    std::fs::rename(draft, file)
}
