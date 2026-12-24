//! Everything Yepbar decides, with no screen, operating system or platform API in it.
pub mod engine;
pub mod log;
pub mod model;
pub mod provider;
pub mod rules;
pub mod service;
pub mod settings;
pub mod view;

/// Milliseconds since 1970.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
