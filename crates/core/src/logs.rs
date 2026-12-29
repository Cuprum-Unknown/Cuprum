//! Session log files, in-memory tail, and zero-coupling read-only task log routing.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Local;

const MAX_ENTRIES: usize = 500;
const KEPT_FILES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Activity,
    Warn,
    Error,
}

impl LogLevel {
    fn tag(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Activity => "ACTIVITY",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskLogEntry {
    pub task_id: String,
    pub level: LogLevel,
    pub line: String,
}

pub type LogSink = Arc<dyn Fn(TaskLogEntry) + Send + Sync>;

thread_local! {
    static CURRENT_TASK_ID: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs `f` on the current thread with `task_id` attached so any `Logs` write is mirrored
/// to the installed read-only task sink without coupling `cuprum-core` to UI state.
pub fn with_task_log_scope<T>(task_id: impl Into<String>, f: impl FnOnce() -> T) -> T {
    struct Guard(Option<String>);
    impl Drop for Guard {
        fn drop(&mut self) {
            let previous = self.0.take();
            CURRENT_TASK_ID.with(|slot| *slot.borrow_mut() = previous);
        }
    }
    let previous = CURRENT_TASK_ID.with(|slot| slot.borrow_mut().replace(task_id.into()));
    let _guard = Guard(previous);
    f()
}

/// Masks local user home and game directories before diagnostic text is copied or shared.
pub fn redact_paths(text: &str, home_dir: Option<&Path>, game_dir: Option<&Path>) -> String {
    let mut out = text.to_owned();
    for (dir, token) in [(game_dir, "<GAME_DIR>"), (home_dir, "<HOME>")] {
        let Some(path) = dir else {
            continue;
        };
        let raw = path.display().to_string();
        let trimmed = raw.trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            continue;
        }
        out = out.replace(trimmed, token);
        let slash_variant = trimmed.replace('\\', "/");
        if slash_variant != trimmed {
            out = out.replace(&slash_variant, token);
        }
    }
    out
}

pub struct Logs {
    session: PathBuf,
    entries: Mutex<VecDeque<String>>,
    sink: Mutex<Option<LogSink>>,
}

impl Logs {
    pub fn start(app_data: &Path) -> Self {
        let log_dir = app_data.join("Logs");
        let _ = fs::create_dir_all(&log_dir);
        Self::prune(&log_dir);
        let session = log_dir.join(format!(
            "Log {}.log",
            Local::now().format("%Y-%m-%d_%H-%M-%S")
        ));
        Self {
            session,
            entries: Mutex::new(VecDeque::new()),
            sink: Mutex::new(None),
        }
    }

    pub fn set_task_sink(&self, sink: Option<LogSink>) {
        let mut slot = self
            .sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = sink;
    }

    pub fn session_path(&self) -> &Path {
        &self.session
    }

    pub fn entries(&self) -> Vec<String> {
        self.lock().iter().cloned().collect()
    }

    pub fn info(&self, message: &str) {
        self.write(LogLevel::Info, message);
    }

    pub fn activity(&self, area: &str, message: &str) {
        self.write(LogLevel::Activity, &format!("[{area}] {message}"));
    }

    pub fn warn(&self, message: &str) {
        self.write(LogLevel::Warn, message);
    }

    pub fn error(&self, message: &str, error: &dyn std::error::Error) {
        self.write(LogLevel::Error, &format!("{message}: {error}"));
    }

    fn write(&self, level: LogLevel, message: &str) {
        let line = format!(
            "[{}] {}  {message}",
            Local::now().format("%H:%M:%S"),
            level.tag()
        );
        {
            let mut entries = self.lock();
            if entries.len() == MAX_ENTRIES {
                entries.pop_back();
            }
            entries.push_front(line.clone());
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.session)
        {
            let _ = writeln!(file, "{line}");
        }
        let task_id = CURRENT_TASK_ID.with(|slot| slot.borrow().clone());
        if let Some(task_id) = task_id {
            let sink = self
                .sink
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            if let Some(sink) = sink {
                sink(TaskLogEntry {
                    task_id,
                    level,
                    line,
                });
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<String>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn prune(dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_type()
                    .map(|kind| kind.is_file())
                    .unwrap_or(false)
            })
            .filter_map(|entry| {
                let modified = entry.metadata().ok()?.modified().ok()?;
                Some((modified, entry.path()))
            })
            .collect();
        if files.len() <= KEPT_FILES {
            return;
        }
        files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
        for (_, path) in files.split_off(KEPT_FILES) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    #[test]
    fn writes_session_lines_and_keeps_newest_first() {
        let dir = temp_dir("logs-write");
        let logs = Logs::start(&dir);
        logs.info("hello");
        logs.activity("mods", "loaded");
        let entries = logs.entries();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].contains("ACTIVITY  [mods] loaded"));
        assert!(entries[1].contains("INFO  hello"));
        let raw = fs::read_to_string(logs.session_path()).unwrap();
        assert!(raw.contains("INFO  hello"));
        assert!(raw.contains("ACTIVITY  [mods] loaded"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn error_includes_the_source_message() {
        let dir = temp_dir("logs-error");
        let logs = Logs::start(&dir);
        logs.error("save failed", &std::io::Error::other("denied"));
        assert!(logs.entries()[0].contains("ERROR  save failed: denied"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn task_sink_receives_only_scoped_entries() {
        let dir = temp_dir("logs-task-sink");
        let logs = Logs::start(&dir);
        let captured = Arc::new(Mutex::new(Vec::<TaskLogEntry>::new()));
        let sink_buf = Arc::clone(&captured);
        logs.set_task_sink(Some(Arc::new(move |entry| {
            sink_buf.lock().unwrap().push(entry);
        })));
        logs.info("unscoped background log");
        with_task_log_scope("task-42", || {
            logs.info("step 1");
            logs.warn("slow mirror");
        });
        logs.info("after scope");

        let captured = captured.lock().unwrap();
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].task_id, "task-42");
        assert_eq!(captured[0].level, LogLevel::Info);
        assert_eq!(captured[1].level, LogLevel::Warn);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn redacts_home_and_game_directories() {
        let home = Path::new("/home/alice");
        let game = Path::new("/home/alice/Steam/Casualties Unknown");
        let raw = "Failed reading /home/alice/Steam/Casualties Unknown/BepInEx/plugins and /home/alice/.config/cuprum";
        let masked = redact_paths(raw, Some(home), Some(game));
        assert_eq!(
            masked,
            "Failed reading <GAME_DIR>/BepInEx/plugins and <HOME>/.config/cuprum"
        );
    }

    #[test]
    fn session_logs_are_pruned_to_five() {
        let dir = temp_dir("logs-prune");
        let logs_dir = dir.join("Logs");
        fs::create_dir_all(&logs_dir).unwrap();
        for day in 1..=7 {
            fs::write(
                logs_dir.join(format!("Log 2020-01-0{day}_00-00-00.log")),
                "old",
            )
            .unwrap();
        }
        let _ = Logs::start(&dir);
        let count = fs::read_dir(&logs_dir)
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .map(|ext| ext == "log")
                    .unwrap_or(false)
            })
            .count();
        assert_eq!(count, KEPT_FILES);
        let _ = fs::remove_dir_all(dir);
    }
}
