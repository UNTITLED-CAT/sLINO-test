//! Модуль «settings»: базовые настройки приложения, общие для всех профилей.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_api::{BoxFuture, Ctx, Event, Module, Request};
use serde::{Deserialize, Serialize};

core_api::module! {
    static MANIFEST = {
        name: "settings",
        depends_on: [],
        emits: ["settings.changed"],
        listens: [],
        serves: ["settings.get", "settings.set"],
        calls: [],
        reads: [],
        writes: ["settings"],
        streams: [],
    }
}

pub const STATE_KEY: &str = "settings";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Показывать время сообщения.
    pub timestamps: bool,
    /// Формат времени (strftime).
    pub timestamp_format: String,
    /// Цвета в консоли.
    pub colors: bool,
    /// Цвет из палитры Twitch, если у пользователя нет своего.
    pub colorize_nicknames: bool,
    /// Ссылки OSC 8 (кликабельные слова) в консоли.
    pub links: bool,
    /// Сообщений в памяти на канал.
    pub max_messages: usize,
    /// Максимум полос (цветов) хайлайта.
    pub max_highlight_colors: usize,
    /// Подсвечивать упоминания своего ника.
    pub highlight_self: bool,
    /// Цвет хайлайта своего ника.
    pub self_highlight_color: String,
    /// Показывать бейджи.
    pub badges: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timestamps: true,
            timestamp_format: "%H:%M".into(),
            colors: true,
            colorize_nicknames: true,
            links: true,
            max_messages: 1000,
            max_highlight_colors: 4,
            highlight_self: true,
            self_highlight_color: "#7f3f49".into(),
            badges: true,
        }
    }
}

impl Settings {
    /// Поменять одно поле по имени. Значение — JSON или просто строка.
    pub fn with(&self, key: &str, value: &str) -> Result<Settings, String> {
        let mut obj = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let map = obj.as_object_mut().unwrap();
        if !map.contains_key(key) {
            return Err(format!("нет настройки «{key}». Есть: {}", map.keys().cloned().collect::<Vec<_>>().join(", ")));
        }
        let v = serde_json::from_str::<serde_json::Value>(value).unwrap_or_else(|_| serde_json::Value::String(value.into()));
        map.insert(key.into(), v);
        serde_json::from_value(obj).map_err(|e| format!("неверное значение для {key}: {e}"))
    }
}

pub struct GetSettings;
impl Request for GetSettings {
    const NAME: &'static str = "settings.get";
    type Response = Settings;
}

pub struct SetSetting {
    pub key: String,
    pub value: String,
}
impl Request for SetSetting {
    const NAME: &'static str = "settings.set";
    type Response = Result<Settings, String>;
}

#[derive(Debug, Clone)]
pub struct SettingsChanged(pub Arc<Settings>);
impl Event for SettingsChanged {
    const NAME: &'static str = "settings.changed";
}

fn path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

pub fn load(dir: &Path) -> Settings {
    std::fs::read_to_string(path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(dir: &Path, s: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(path(dir), serde_json::to_string_pretty(s).unwrap())
}

pub struct SettingsModule;

impl Module for SettingsModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let dir = ctx.data_dir();
            let mut current = load(&dir);
            ctx.write(STATE_KEY, current.clone());
            while let Some(env) = ctx.recv().await {
                let env = match env.into_request::<GetSettings>() {
                    Ok((_, r)) => {
                        r.send(current.clone());
                        continue;
                    }
                    Err(e) => e,
                };
                if let Ok((req, r)) = env.into_request::<SetSetting>() {
                    match current.with(&req.key, &req.value) {
                        Ok(next) => {
                            current = next;
                            let _ = save(&dir, &current);
                            ctx.write(STATE_KEY, current.clone());
                            ctx.emit(SettingsChanged(Arc::new(current.clone())));
                            r.send(Ok(current.clone()));
                        }
                        Err(e) => r.send(Err(e)),
                    }
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_by_name() {
        let s = Settings::default();
        assert!(!s.with("timestamps", "false").unwrap().timestamps);
        assert_eq!(s.with("timestamp_format", "%H:%M:%S").unwrap().timestamp_format, "%H:%M:%S");
        assert_eq!(s.with("max_messages", "50").unwrap().max_messages, 50);
        assert!(s.with("nope", "1").is_err());
        assert!(s.with("max_messages", "abc").is_err());
    }
}
