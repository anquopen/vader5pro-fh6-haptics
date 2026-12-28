//! Shared library for the vader5-fh6 GUI (`vader5-fh6-haptics`) and console
//! (`vader5-fh6-cli`) binaries.

pub mod cli;
pub mod config;
pub mod haptics;
pub mod hid;
pub mod icon_art;
pub mod keeper;
pub mod logging;
pub mod metrics;
pub mod mock;
pub mod net;
pub mod runtime;
pub mod telemetry;

use std::path::PathBuf;

/// Directory containing the running executable (falls back to the current dir).
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `config.json` next to the executable.
pub fn config_path() -> PathBuf {
    exe_dir().join("config.json")
}

/// `vader5-fh6.log` next to the executable.
pub fn log_path() -> PathBuf {
    exe_dir().join(logging::LOG_FILE_NAME)
}
