//! Журнал в файл `<папка данных>/logs/slino.log`. При 1 МБ файл переименовывается в
//! `slino.log.1` (старый .1 удаляется). Уровень — переменная SLINO_LOG (error|warn|info|debug), по умолчанию info.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use core_api::log::{self, Level, LevelFilter, Log, Metadata, Record};

const MAX_BYTES: u64 = 1024 * 1024;

pub struct FileLogger {
    path: PathBuf,
    level: LevelFilter,
    file: Mutex<Option<File>>,
}

impl FileLogger {
    pub fn new(dir: &Path, level: LevelFilter) -> std::io::Result<Self> {
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs)?;
        let path = logs.join("slino.log");
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self { path, level, file: Mutex::new(Some(file)) })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn rotate_if_big(&self, slot: &mut Option<File>) {
        let big = slot.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len() >= MAX_BYTES).unwrap_or(false);
        if big {
            *slot = None;
            let _ = std::fs::rename(&self.path, self.path.with_extension("log.1"));
            *slot = OpenOptions::new().create(true).append(true).open(&self.path).ok();
        }
    }
}

impl Log for FileLogger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= self.level
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let mut slot = self.file.lock().unwrap();
        self.rotate_if_big(&mut slot);
        if let Some(f) = slot.as_mut() {
            let lvl = match r.level() {
                Level::Error => "ERROR",
                Level::Warn => "WARN ",
                Level::Info => "INFO ",
                Level::Debug => "DEBUG",
                Level::Trace => "TRACE",
            };
            let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
            let _ = writeln!(f, "{ts} {lvl} [{}] {}", r.target(), r.args());
        }
    }

    fn flush(&self) {
        if let Some(f) = self.file.lock().unwrap().as_mut() {
            let _ = f.flush();
        }
    }
}

pub fn level_from_env() -> LevelFilter {
    match std::env::var("SLINO_LOG").unwrap_or_default().to_lowercase().as_str() {
        "error" => LevelFilter::Error,
        "warn" => LevelFilter::Warn,
        "debug" => LevelFilter::Debug,
        "trace" => LevelFilter::Trace,
        "off" => LevelFilter::Off,
        _ => LevelFilter::Info,
    }
}

/// Включить журнал в файл. Повторный вызов в том же процессе ничего не меняет (журнал один на процесс).
/// Возвращает путь к файлу журнала.
pub fn init(dir: &Path) -> std::io::Result<PathBuf> {
    let level = level_from_env();
    let logger = FileLogger::new(dir, level)?;
    let path = logger.path().to_path_buf();
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(level);
    }
    Ok(path)
}
