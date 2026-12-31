//! A small local log. Callers pass times, paths, codes and ids; never titles, bodies or headers.
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX_BYTES: u64 = 1_000_000;

fn open(path: &Path) -> Option<(File, u64)> {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let file = OpenOptions::new().create(true).append(true).open(path).ok()?;
    let size = file.metadata().map_or(0, |m| m.len());
    Some((file, size))
}

pub struct Log {
    path: Option<PathBuf>,
    /// Kept open: virus scanners look at a file each time it is opened or closed.
    file: Mutex<Option<(File, u64)>>,
}

impl Log {
    pub fn to(path: PathBuf) -> Self {
        Self { path: Some(path), file: Mutex::default() }
    }
    pub fn off() -> Self {
        Self { path: None, file: Mutex::default() }
    }
    pub fn line(&self, text: &str) {
        let Some(path) = &self.path else { return };
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if file.is_none() {
            *file = open(path);
        }
        if file.as_ref().is_some_and(|(_, size)| *size > MAX_BYTES) {
            // Windows can't put a new file in its place while this one is open.
            *file = None;
            let _ = fs::rename(path, path.with_extension("old.log"));
            *file = open(path);
        }
        let Some((f, size)) = file.as_mut() else { return };
        let line = format!("{} {}\n", crate::now_ms(), text.replace(['\r', '\n'], " "));
        match f.write_all(line.as_bytes()) {
            Ok(()) => *size += line.len() as u64,
            Err(_) => *file = None,
        }
    }
    /// The query string is dropped, because it can hold names.
    pub fn request(&self, method: &str, url: &str, status: &str, ms: u128) {
        self.line(&format!("{method} {} {status} {ms}ms", url.split('?').next().unwrap_or("")));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rotates_and_drops_query_strings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yepbar.log");
        std::fs::write(&path, vec![b'x'; super::MAX_BYTES as usize + 1]).unwrap();
        let log = super::Log::to(path.clone());
        log.request("GET", "https://dev.azure.com/o/_apis/x?secret=1", "200", 5);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("/_apis/x 200") && !text.contains("secret"));
        assert!(dir.path().join("yepbar.old.log").exists());
        // It also rotates while the file stays open.
        log.line(&"y".repeat(super::MAX_BYTES as usize));
        log.line("after");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with(" after\n") && text.lines().count() == 1);
    }
}
