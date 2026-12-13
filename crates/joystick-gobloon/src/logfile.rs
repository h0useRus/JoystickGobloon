//! Technical log: one file per run in `logs/` next to the settings (`settings::data_dir`), named by
//! when the run started (`JoystickGobloon_2026-12-13_12-15-07.log`); the newest [`KEEP`] are kept.
//! Processing results, warnings, errors; messages are English, not translated. How much is written
//! follows the `log_level` setting ([`set_level`]).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use log::{LevelFilter, Log, Metadata, Record};

use crate::settings::LogLevel;

/// The current [`LogLevel`] as its index.
static LEVEL: AtomicU8 = AtomicU8::new(LogLevel::Critical as u8);

struct FileLog(Mutex<File>);

/// The most detailed level written for our crates and for libraries (eframe, winit, glow...):
/// libraries stay quieter, their details are of no use in a report. Nothing goes below debug, so
/// the trace calls of libraries never reach the logger.
fn filters(level: LogLevel) -> (LevelFilter, LevelFilter) {
    match level {
        LogLevel::All => (LevelFilter::Debug, LevelFilter::Info),
        LogLevel::Important => (LevelFilter::Info, LevelFilter::Warn),
        LogLevel::Critical => (LevelFilter::Warn, LevelFilter::Warn),
    }
}

fn level() -> LogLevel {
    match LEVEL.load(Ordering::Relaxed) {
        0 => LogLevel::All,
        1 => LogLevel::Important,
        _ => LogLevel::Critical,
    }
}

/// Writes from now on what `level` asks for.
pub fn set_level(level: LogLevel) {
    LEVEL.store(level as u8, Ordering::Relaxed);
    log::set_max_level(filters(level).0);
}

fn enabled(level: LogLevel, metadata: &Metadata) -> bool {
    let target = metadata.target();
    let ours = target.starts_with("gob_")
        || target.starts_with("joystick_gobloon")
        || target.starts_with("JoystickGobloon");
    let (own, libraries) = filters(level);
    metadata.level() <= if ours { own } else { libraries }
}

impl Log for FileLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        enabled(level(), metadata)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {}: {}\r\n",
            timestamp(),
            record.level(),
            record.target(),
            record.args()
        );
        if let Ok(mut f) = self.0.lock() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut f) = self.0.lock() {
            let _ = f.flush();
        }
    }
}

/// How many runs' logs are kept, this one included.
const KEEP: usize = 10;
const PREFIX: &str = "JoystickGobloon_";

/// This run's log file, once [`init`] made it.
static PATH: OnceLock<PathBuf> = OnceLock::new();

/// This run's log file; `None` when nothing is logged.
pub fn path() -> Option<PathBuf> {
    PATH.get().cloned()
}

/// Starts logging to a new file at `level`; without a writable file nothing is logged.
pub fn init(level: LogLevel) {
    let Some(data) = crate::settings::data_dir() else {
        return;
    };
    // The single log of earlier versions and its copy of the run before.
    for old in ["JoystickGobloon.log", "JoystickGobloon.old.log"] {
        let _ = std::fs::remove_file(data.join(old));
    }
    let dir = data.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    prune(&dir, KEEP - 1);
    let Some((path, mut file)) = create(&dir, &file_stamp(&timestamp())) else {
        return;
    };
    let _ = PATH.set(path);
    // Whatever the level: which version wrote the log.
    let _ = write!(
        file,
        "{} INFO  JoystickGobloon: {} {} started, log level {level:?}\r\n",
        timestamp(),
        crate::APP_NAME,
        crate::VERSION
    );
    if log::set_boxed_logger(Box::new(FileLog(Mutex::new(file)))).is_ok() {
        set_level(level);
    }
}

/// Local time like `2026-10-16 14:03:27.512`.
fn timestamp() -> String {
    crate::platform::local_time()
}

/// `2026-10-16 14:03:27.512` as it goes into a file name: `2026-10-16_14-03-27`.
fn file_stamp(time: &str) -> String {
    let time = time.split('.').next().unwrap_or(time);
    time.replace(' ', "_").replace(':', "-")
}

/// A new log file named after `stamp`; a second run started in the same second gets `_2`, `_3`...
fn create(dir: &Path, stamp: &str) -> Option<(PathBuf, File)> {
    (1..100).find_map(|n| {
        let name = match n {
            1 => format!("{PREFIX}{stamp}.log"),
            n => format!("{PREFIX}{stamp}_{n}.log"),
        };
        let path = dir.join(name);
        File::create_new(&path).ok().map(|file| (path, file))
    })
}

/// Deletes the oldest logs in `dir` until `keep` are left (names sort by start time).
fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut logs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(".log"))
        })
        .collect();
    logs.sort();
    let extra = logs.len().saturating_sub(keep);
    for old in &logs[..extra] {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writes(level: LogLevel, target: &str, l: log::Level) -> bool {
        enabled(level, &Metadata::builder().target(target).level(l).build())
    }

    #[test]
    fn levels() {
        use log::Level::*;
        assert!(writes(LogLevel::All, "gob_voice::service", Debug));
        assert!(writes(LogLevel::All, "winit", Info));
        assert!(!writes(LogLevel::All, "winit", Debug));
        assert!(writes(LogLevel::Important, "joystick_gobloon::app", Info));
        assert!(!writes(LogLevel::Important, "gob_engine", Debug));
        assert!(!writes(LogLevel::Important, "eframe", Info));
        assert!(writes(LogLevel::Critical, "gob_engine", Warn));
        assert!(!writes(LogLevel::Critical, "gob_engine", Info));
        assert!(writes(LogLevel::Critical, "eframe", Error));
    }

    #[test]
    fn file_names_sort_by_start_and_old_ones_go() {
        assert_eq!(file_stamp("2026-12-13 09:05:07.512"), "2026-12-13_09-05-07");
        let dir = std::env::temp_dir().join(format!("gobloon-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        for day in 1..=12 {
            create(&dir, &format!("2026-12-{day:02}_10-00-00")).unwrap();
        }
        // Same second: a file of its own.
        let (second, _) = create(&dir, "2026-12-12_10-00-00").unwrap();
        assert!(second.ends_with("JoystickGobloon_2026-12-12_10-00-00_2.log"));
        prune(&dir, KEEP - 1);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left.len(), KEEP);
        assert_eq!(left[0], "JoystickGobloon_2026-12-05_10-00-00.log");
        assert_eq!(left[KEEP - 1], "notes.txt");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
