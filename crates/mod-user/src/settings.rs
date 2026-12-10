//! Часть «settings» модуля user: базовые настройки приложения, общие для всех профилей.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_api::{Event, Request};
use serde::{Deserialize, Serialize};

pub(crate) const STATE_KEY: &str = "settings";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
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
    #[ts(type = "number")]
    pub max_messages: usize,
    /// Максимум полос (цветов) хайлайта.
    #[ts(type = "number")]
    pub max_highlight_colors: usize,
    /// Подсвечивать упоминания своего ника.
    pub highlight_self: bool,
    /// Цвет хайлайта своего ника.
    pub self_highlight_color: String,
    /// Показывать бейджи.
    pub badges: bool,
    /// Подгружать недавние сообщения при входе в канал (recent-messages).
    pub history_on_join: bool,
    /// Сколько недавних сообщений подгружать.
    #[ts(type = "number")]
    pub history_limit: usize,
    /// Заметки о пользователях: login → текст. Общие для всех профилей.
    pub user_notes: std::collections::BTreeMap<String, String>,
    /// Масштаб интерфейса окна, % (Ctrl+= / Ctrl+- / Ctrl+0).
    #[ts(type = "number")]
    pub ui_scale: u32,
    /// Предпросмотр ссылок при наведении (заголовок, описание, картинка). Страницу запрашивает сам sLINO.
    pub link_previews: bool,
    /// Плейсхолдеры вида {channel}, {time} в обычных сообщениях (в своих командах работают всегда).
    pub placeholders_in_messages: bool,
    /// Загрузчик файлов: адрес, куда отправлять файл (POST multipart). Пусто — загрузка выключена.
    pub uploader_url: String,
    /// Имя поля формы с файлом.
    pub uploader_field: String,
    /// Дополнительные заголовки запроса (например, Authorization).
    pub uploader_headers: std::collections::BTreeMap<String, String>,
    /// Шаблон ссылки из ответа: {путь.в.json}; пусто — весь ответ как текст.
    pub uploader_link: String,
    /// Шаблон ссылки удаления из ответа (необязательно).
    pub uploader_delete_link: String,
    /// Звук при упоминании и хайлайте со «Звуком», когда окно не в фокусе.
    pub alert_sound: bool,
    /// Мигать кнопкой на панели задач при ▷ и оповещениях.
    pub alert_flash: bool,
    /// Уведомление Windows при ▷ (пинг, оповещение), когда окно не в фокусе.
    pub alert_windows: bool,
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
            history_on_join: true,
            history_limit: 200,
            user_notes: Default::default(),
            ui_scale: 100,
            link_previews: true,
            placeholders_in_messages: true,
            uploader_url: String::new(),
            uploader_field: "file".into(),
            uploader_headers: Default::default(),
            uploader_link: String::new(),
            uploader_delete_link: String::new(),
            alert_sound: true,
            alert_flash: true,
            alert_windows: true,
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

pub(crate) fn save(dir: &Path, s: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(path(dir), serde_json::to_string_pretty(s).unwrap())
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
