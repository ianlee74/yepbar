//! A small local log. Callers pass times, paths, codes and ids; never titles, bodies or headers.
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::Mutex,
};

const MAX_BYTES: u64 = 1_000_000;

pub struct Log {
    path: Option<PathBuf>,
    lock: Mutex<()>,
}

impl Log {
    pub fn to(path: PathBuf) -> Self {
        Self { path: Some(path), lock: Mutex::new(()) }
    }
    pub fn off() -> Self {
        Self { path: None, lock: Mutex::new(()) }
    }
    pub fn line(&self, text: &str) {
        let Some(path) = &self.path else { return };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
            let _ = fs::rename(path, path.with_extension("old.log"));
        }
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{} {}", crate::now_ms(), text.replace(['\r', '\n'], " "));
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
    }
}
