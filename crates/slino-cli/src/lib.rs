//! sLINO CLI: Bootstrap (сборка ядра из модулей) + мост консоли.

pub mod bridge;
pub mod commands;
pub mod render;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_runtime::{Builder, Runtime};

/// Модули, которые в тестах заменяются (сеть, хранилище токенов).
pub struct Deps {
    pub user: mod_user::UserModule,
    pub irc: mod_twitch_irc::TwitchIrcModule,
    pub emotes: mod_emotes::EmotesModule,
    pub api: mod_twitch_api::TwitchApiModule,
    pub input: mod_input::InputModule,
}

impl Default for Deps {
    fn default() -> Self {
        Self {
            user: mod_user::UserModule::new(),
            irc: mod_twitch_irc::TwitchIrcModule::new(),
            emotes: mod_emotes::EmotesModule::standard(),
            api: mod_twitch_api::TwitchApiModule::new(),
            input: mod_input::InputModule::new(),
        }
    }
}

/// Bootstrap: единственное место, где перечислены модули приложения.
pub fn build(data_dir: &Path, bridge: Option<bridge::CliBridge>) -> anyhow::Result<Arc<Runtime>> {
    build_with(data_dir, Deps::default(), bridge)
}

pub fn build_with(data_dir: &Path, deps: Deps, bridge: Option<bridge::CliBridge>) -> anyhow::Result<Arc<Runtime>> {
    let mut b = builder(data_dir, deps)?;
    if let Some(br) = bridge {
        b = b.module(br);
    }
    b.start()
}

/// Модули ядра без моста: мост (консоль или окно) добавляет тот, кто запускает.
/// Окно (`slino-app`) берёт отсюда тот же набор модулей, что и консоль.
pub fn builder(data_dir: &Path, deps: Deps) -> anyhow::Result<core_runtime::Builder> {
    std::fs::create_dir_all(data_dir)?;
    let log = core_runtime::logfile::init(data_dir)?;
    core_api::log::info!("sLINO {} старт, папка данных {}, журнал {}", env!("CARGO_PKG_VERSION"), data_dir.display(), log.display());
    Ok(Builder::new(data_dir.to_path_buf())
        .module(deps.user)
        .module(deps.irc)
        .module(deps.emotes)
        .module(deps.api)
        .module(deps.input)
        .module(mod_chat_pipeline::ChatPipelineModule))
}

/// Папка данных: --data-dir > SLINO_DATA > portable (файл `portable` рядом с exe) > %APPDATA%\sLINO.
pub fn default_data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SLINO_DATA") {
        return PathBuf::from(d);
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        if dir.join("portable").exists() {
            return dir.join("data");
        }
    }
    if let Ok(a) = std::env::var("APPDATA") {
        return PathBuf::from(a).join("sLINO");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/share/slino")
}

/// Короткая сводка отчёта проверочной части для консоли.
pub fn inspect_summary(r: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    let order: Vec<String> = r["init_order"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    out.push(format!("Порядок запуска: {}", order.join(" → ")));
    if let Some(mods) = r["modules"].as_array() {
        for m in mods {
            let name = m["manifest"]["name"].as_str().unwrap_or("?");
            let status = m["runtime"]["status"].as_str().unwrap_or("?");
            let recv = m["runtime"]["received"].as_u64().unwrap_or(0);
            let maxq = m["runtime"]["max_queue"].as_u64().unwrap_or(0);
            out.push(format!("  {name}: {status}, принято {recv}, очередь макс. {maxq}"));
        }
    }
    let actual = r["edges"]["actual"].as_array().map(|a| a.len()).unwrap_or(0);
    let declared = r["edges"]["declared"].as_array().map(|a| a.len()).unwrap_or(0);
    let unused = r["edges"]["declared_but_unused"].as_array().map(|a| a.len()).unwrap_or(0);
    out.push(format!("Связи: объявлено {declared}, использовано {actual}, пока не использовано {unused}"));
    if let Some(steps) = r["metrics"]["metrics.chat-pipeline"]["steps"].as_array() {
        let parts: Vec<String> = steps
            .iter()
            .map(|s| {
                let calls = s["calls"].as_u64().unwrap_or(0);
                let total = s["total_ns"].as_f64().unwrap_or(0.0);
                let avg = if calls > 0 { total / calls as f64 / 1000.0 } else { 0.0 };
                format!("{} {:.1} мкс", s["name"].as_str().unwrap_or("?"), avg)
            })
            .collect();
        let n = r["metrics"]["metrics.chat-pipeline"]["processed"].as_u64().unwrap_or(0);
        out.push(format!("Конвейер ({n} сообщ., среднее на шаг): {}", parts.join(", ")));
    }
    if let Some(st) = r["streams"].as_object() {
        for (name, s) in st {
            out.push(format!(
                "Поток {name}: {} элементов, {} пачек, макс. пачка {}, потеряно пачек {}",
                s["items"], s["batches"], s["max_batch"], s["dropped_batches"]
            ));
        }
    }
    let problems = r["problems"].as_array().cloned().unwrap_or_default();
    if problems.is_empty() {
        out.push("Проблем не найдено".into());
    } else {
        for p in problems {
            out.push(format!("! {} {}: {}", p["severity"].as_str().unwrap_or(""), p["kind"].as_str().unwrap_or(""), p["detail"].as_str().unwrap_or("")));
        }
    }
    out
}
