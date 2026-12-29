//! Minimal timestamped logger.
//!
//! Every emitted line starts with local time `[HH:MM:SS]`, goes to stdout
//! (Info) or stderr (Warn/Error), and is duplicated to `vader5-fh6.log` next to
//! the exe when file logging is enabled. The file rotates to `vader5-fh6.log.1`
//! before exceeding 5 MB. Important events ([race], [hid], [safety], [exit],
//! [config], warnings and errors) are flushed and synced.

use std::collections::VecDeque;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const LOG_FILE_NAME: &str = "vader5-fh6.log";
pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// Number of most recent formatted log lines kept in memory for the GUI log tab.
pub const LOG_RING_CAPACITY: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Default)]
struct State {
    path: Option<PathBuf>,
    file: Option<File>,
    file_enabled: bool,
    bytes: u64,
    open_error: Option<String>,
}

static LOGGER: OnceLock<Mutex<State>> = OnceLock::new();
static LOG_RING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static RING_REVISION: AtomicU64 = AtomicU64::new(0);

fn logger() -> &'static Mutex<State> {
    LOGGER.get_or_init(|| Mutex::new(State::default()))
}

fn log_ring() -> &'static Mutex<VecDeque<String>> {
    LOG_RING.get_or_init(|| Mutex::new(VecDeque::with_capacity(LOG_RING_CAPACITY)))
}

fn push_ring_lines(lines: &[String]) {
    if let Ok(mut ring) = log_ring().lock() {
        for line in lines {
            if ring.len() >= LOG_RING_CAPACITY {
                ring.pop_front();
            }
            ring.push_back(line.clone());
        }
        RING_REVISION.fetch_add(1, Ordering::SeqCst);
    }
}

/// Revision counter bumped whenever the in-memory ring changes, so the GUI can
/// skip copying up to 2000 log lines when nothing new was logged.
pub fn ring_revision() -> u64 {
    RING_REVISION.load(Ordering::SeqCst)
}

/// Returns a snapshot of the in-memory log ring (oldest first, up to 2000 lines).
pub fn ring_lines() -> Vec<String> {
    log_ring()
        .lock()
        .map(|ring| ring.iter().cloned().collect())
        .unwrap_or_default()
}

/// Clears the in-memory log ring (the log file on disk is left untouched).
pub fn clear_ring() {
    if let Ok(mut ring) = log_ring().lock() {
        ring.clear();
        RING_REVISION.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(windows)]
fn local_hms() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct WinSystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut WinSystemTime);
    }

    let mut st = WinSystemTime::default();
    // SAFETY: WinSystemTime is repr(C) and has the same 8 x u16 layout as Win32 SYSTEMTIME.
    unsafe { GetLocalTime(&mut st) };
    format!("{:02}:{:02}:{:02}", st.hour, st.minute, st.second)
}

#[cfg(not(windows))]
fn local_hms() -> String {
    // Fallback for non-Windows builds (the product target is Windows).
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!(
        "{:02}:{:02}:{:02}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Formats a message into one or more `[HH:MM:SS] ...` lines. Empty lines are
/// dropped, so intentional `\n` separators never produce untimestamped lines.
fn format_lines(hms: &str, level: Level, text: &str) -> Vec<String> {
    let tag = match level {
        Level::Info => "",
        Level::Warn => "[warn] ",
        Level::Error => "[error] ",
    };
    text.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty())
        .map(|line| format!("[{hms}] {tag}{line}"))
        .collect()
}

fn is_important_prefix(text: &str) -> bool {
    let Some(first) = text.lines().find(|l| !l.trim().is_empty()) else {
        return false;
    };
    let first = first.trim_start();
    [
        "[race]", "[hid]", "[safety]", "[exit]", "[config]", "[error]",
    ]
    .iter()
    .any(|prefix| first.starts_with(prefix))
}

fn backup_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.1", path.display()))
}

impl State {
    fn open_if_needed(&mut self) -> Result<(), String> {
        if !self.file_enabled || self.file.is_some() {
            return Ok(());
        }
        let Some(path) = self.path.clone() else {
            return Err("путь файла лога не задан".to_string());
        };
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => {
                self.bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
                self.file = Some(file);
                self.open_error = None;
                Ok(())
            }
            Err(e) => {
                let msg = format!("{}: {e}", path.display());
                self.open_error = Some(msg.clone());
                Err(msg)
            }
        }
    }

    fn rotate(&mut self, path: &Path) -> Result<(), String> {
        // Close the current handle before renaming (required on Windows).
        self.file = None;
        let backup = backup_path(path);
        let _ = fs::remove_file(&backup);
        if let Err(e) = fs::rename(path, &backup) {
            return Err(format!(
                "не удалось ротировать {} в {}: {e}",
                path.display(),
                backup.display()
            ));
        }
        match OpenOptions::new().create(true).append(true).open(path) {
            Ok(file) => {
                self.file = Some(file);
                self.bytes = 0;
                Ok(())
            }
            Err(e) => Err(format!("не удалось открыть новый {}: {e}", path.display())),
        }
    }

    fn write_block(&mut self, lines: &[String], hard_flush: bool) -> Result<(), String> {
        if !self.file_enabled || lines.is_empty() {
            return Ok(());
        }
        if let Err(e) = self.open_if_needed() {
            // Do not retry and spam a warning on every subsequent log line.
            self.file_enabled = false;
            return Err(e);
        }
        let Some(path) = self.path.clone() else {
            return Ok(());
        };

        let mut block = String::new();
        for line in lines {
            block.push_str(line);
            block.push('\n');
        }
        let block_bytes = block.len() as u64;

        if self.bytes > 0 && self.bytes + block_bytes > MAX_LOG_BYTES {
            if let Err(e) = self.rotate(&path) {
                self.file_enabled = false;
                return Err(e);
            }
        }

        let result = match self.file.as_mut() {
            Some(file) => {
                let write_result = file.write_all(block.as_bytes()).and_then(|_| {
                    file.flush()?;
                    if hard_flush {
                        file.sync_data()?;
                    }
                    Ok(())
                });
                write_result.map_err(|e| format!("запись в {}: {e}", path.display()))
            }
            None => Err("файл лога не открыт".to_string()),
        };

        match result {
            Ok(()) => {
                self.bytes += block_bytes;
                Ok(())
            }
            Err(e) => {
                self.file = None;
                self.file_enabled = false;
                self.open_error = Some(e.clone());
                Err(e)
            }
        }
    }
}

/// Sets the log file path without opening it yet. Call once at startup.
pub fn init(path: Option<PathBuf>) {
    if let Ok(mut state) = logger().lock() {
        state.path = path;
    }
}

/// Enables/disables file duplication. When enabling, opens the file in append
/// mode and returns an error string if that failed.
pub fn set_file_enabled(enabled: bool) -> Option<String> {
    let Ok(mut state) = logger().lock() else {
        return Some("мьютекс лога заблокирован".to_string());
    };
    state.file_enabled = enabled;
    if !enabled {
        state.file = None;
        return None;
    }
    match state.open_if_needed() {
        Ok(()) => None,
        Err(e) => {
            state.file_enabled = false;
            Some(e)
        }
    }
}

/// Core log function used by the `log_info!`, `log_warn!`, `log_error!` macros.
pub fn log(level: Level, args: fmt::Arguments) {
    let text = args.to_string();
    let hms = local_hms();
    let lines = format_lines(&hms, level, &text);
    if lines.is_empty() {
        return;
    }

    // GUI ring buffer: keep the last 2000 formatted lines for the debug log tab.
    push_ring_lines(&lines);

    for line in &lines {
        // Ignore closed-pipe errors: a detached console must never panic the haptics loop.
        match level {
            Level::Info => {
                let _ = writeln!(io::stdout().lock(), "{line}");
            }
            Level::Warn | Level::Error => {
                let _ = writeln!(io::stderr().lock(), "{line}");
            }
        }
    }

    let hard_flush = level != Level::Info || is_important_prefix(&text);
    let file_error = match logger().lock() {
        Ok(mut state) => state.write_block(&lines, hard_flush).err(),
        Err(_) => Some("мьютекс лога заблокирован".to_string()),
    };
    if let Some(err) = file_error {
        // Console fallback; never recurse into the logger.
        let _ = writeln!(
            io::stderr().lock(),
            "[{hms}] [warn] [log] файл лога недоступен: {err}"
        );
    }
}

#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => {
        $crate::logging::log($crate::logging::Level::Info, format_args!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => {
        $crate::logging::log($crate::logging::Level::Warn, format_args!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => {
        $crate::logging::log($crate::logging::Level::Error, format_args!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_lines_adds_timestamp_and_severity_tags() {
        assert_eq!(
            format_lines("09:05:07", Level::Info, "[status] L=1"),
            vec!["[09:05:07] [status] L=1"]
        );
        assert_eq!(
            format_lines("23:59:59", Level::Warn, "[hid] slow write"),
            vec!["[23:59:59] [warn] [hid] slow write"]
        );
        assert_eq!(
            format_lines("00:00:00", Level::Error, "[hid] write failed"),
            vec!["[00:00:00] [error] [hid] write failed"]
        );
    }

    #[test]
    fn format_lines_timestamps_every_line_of_multiline_messages() {
        let lines = format_lines(
            "12:34:56",
            Level::Info,
            "\n[test] first line\n[test] second line\n",
        );
        assert_eq!(
            lines,
            vec![
                "[12:34:56] [test] first line",
                "[12:34:56] [test] second line"
            ]
        );
    }

    #[test]
    fn local_hms_is_valid_hh_mm_ss() {
        let hms = local_hms();
        let bytes = hms.as_bytes();
        assert_eq!(bytes.len(), 8, "hms={hms}");
        assert_eq!(bytes[2], b':');
        assert_eq!(bytes[5], b':');
        for (i, byte) in bytes.iter().enumerate() {
            if i == 2 || i == 5 {
                continue;
            }
            assert!(byte.is_ascii_digit(), "hms={hms}");
        }
        let hour: u32 = hms[0..2].parse().unwrap();
        let minute: u32 = hms[3..5].parse().unwrap();
        let second: u32 = hms[6..8].parse().unwrap();
        assert!(hour < 24 && minute < 60 && second < 60, "hms={hms}");
    }

    #[test]
    fn ring_buffer_keeps_latest_lines_and_is_capped() {
        // Isolated local ring logic mirror (global ring is shared between parallel tests).
        let mut ring = VecDeque::with_capacity(LOG_RING_CAPACITY);
        for i in 0..(LOG_RING_CAPACITY + 25) {
            if ring.len() >= LOG_RING_CAPACITY {
                ring.pop_front();
            }
            ring.push_back(format!("[{i:04}] line"));
        }
        assert_eq!(ring.len(), LOG_RING_CAPACITY);
        assert_eq!(ring.front().unwrap(), "[0025] line");
        assert_eq!(
            ring.back().unwrap(),
            &format!("[{:04}] line", LOG_RING_CAPACITY + 24)
        );
    }

    #[test]
    fn ring_revision_advances_on_push_and_clear() {
        // Global ring: only this test touches it directly.
        let before = ring_revision();
        push_ring_lines(&["[00:00:00] [test] revision".to_string()]);
        let after_push = ring_revision();
        assert!(after_push > before);
        clear_ring();
        let after_clear = ring_revision();
        assert!(after_clear > after_push);
    }

    #[test]
    fn file_sink_writes_lines_and_rotates_over_limit() {
        let dir = std::env::temp_dir().join("vader5_fh6_log_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vader5-fh6.log");
        let backup = backup_path(&path);

        let mut state = State {
            path: Some(path.clone()),
            file_enabled: true,
            ..State::default()
        };
        state
            .write_block(&["[12:00:00] [hid] first".to_string()], true)
            .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[12:00:00] [hid] first\n"
        );

        // Pretend the file is already at the 5 MB limit: the next block must rotate it.
        state.bytes = MAX_LOG_BYTES;
        state
            .write_block(&["[12:00:01] [hid] second".to_string()], false)
            .unwrap();
        assert_eq!(
            fs::read_to_string(&backup).unwrap(),
            "[12:00:00] [hid] first\n"
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[12:00:01] [hid] second\n"
        );

        // Disabled file logging writes nothing.
        state.file_enabled = false;
        state.bytes = 0;
        state.file = None;
        state
            .write_block(&["[12:00:02] [hid] muted".to_string()], true)
            .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[12:00:01] [hid] second\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
