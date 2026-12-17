//! Log: every decision is recorded (shown in the GUI, written to a file, optionally to stderr).
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn tag(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO ",
            Level::Warn => "WARN ",
            Level::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub secs: f64,
    pub level: Level,
    pub msg: String,
}

impl Entry {
    pub fn line(&self) -> String {
        let s = self.secs as u64;
        format!("{:02}:{:02}:{:02}.{:03} {} {}", s / 3600, s / 60 % 60, s % 60, (self.secs.fract() * 1000.0) as u32, self.level.tag(), self.msg)
    }
}

const MAX_ENTRIES: usize = 20_000;

struct State {
    start: Instant,
    entries: VecDeque<Entry>,
    total: u64,
    file: Option<std::fs::File>,
    stderr: bool,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { start: Instant::now(), entries: VecDeque::new(), total: 0, file: None, stderr: false }))
}

pub fn log(level: Level, msg: impl Into<String>) {
    let mut s = state().lock().unwrap();
    let e = Entry { secs: s.start.elapsed().as_secs_f64(), level, msg: msg.into() };
    let line = e.line();
    if let Some(f) = s.file.as_mut() {
        let _ = writeln!(f, "{line}");
    }
    if s.stderr && level >= Level::Info {
        eprintln!("{line}");
    }
    if s.entries.len() >= MAX_ENTRIES {
        s.entries.pop_front();
    }
    s.entries.push_back(e);
    s.total += 1;
}

pub fn debug(m: impl Into<String>) {
    log(Level::Debug, m)
}
pub fn info(m: impl Into<String>) {
    log(Level::Info, m)
}
pub fn warn(m: impl Into<String>) {
    log(Level::Warn, m)
}
pub fn error(m: impl Into<String>) {
    log(Level::Error, m)
}

/// From now on also writes to a file (appended).
pub fn set_file(path: &std::path::Path) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        state().lock().unwrap().file = Some(f);
    }
}

pub fn set_stderr(on: bool) {
    state().lock().unwrap().stderr = on;
}

/// New entries since `last` (running number); returns them together with the new number.
pub fn since(last: u64, min: Level) -> (Vec<Entry>, u64) {
    let s = state().lock().unwrap();
    let first = s.total - s.entries.len() as u64;
    let skip = last.saturating_sub(first) as usize;
    (s.entries.iter().skip(skip).filter(|e| e.level >= min).cloned().collect(), s.total)
}

pub fn clear() {
    state().lock().unwrap().entries.clear();
}

/// Accesses the entries under the lock (for display).
pub fn with_entries<R>(f: impl FnOnce(&VecDeque<Entry>) -> R) -> R {
    f(&state().lock().unwrap().entries)
}

pub fn text(min: Level) -> String {
    with_entries(|e| e.iter().filter(|x| x.level >= min).map(|x| x.line()).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logs_and_filters() {
        info("log-test-one");
        debug("log-test-two");
        assert!(text(Level::Info).contains("log-test-one"));
        assert!(!text(Level::Info).contains("log-test-two"));
    }
}
