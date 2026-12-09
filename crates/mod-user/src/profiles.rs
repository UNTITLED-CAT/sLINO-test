//! Часть «profiles» модуля user: профиль = аккаунт + свои каналы, хайлайты, игноры, цвета ников.
//! Профили изолированы: переключение закрывает каналы прошлого профиля.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_api::{Event, Request};
use serde::{Deserialize, Serialize};

pub(crate) const STATE_KEY: &str = "profiles.active";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct HighlightRule {
    /// Слово или фраза; при `regex` — регулярное выражение.
    pub pattern: String,
    /// Цвет `#rrggbb` или `#rrggbbaa`.
    pub color: String,
    #[serde(default)]
    pub alert: bool,
    #[serde(default)]
    pub sound: bool,
    /// `pattern` — регулярное выражение (иначе ищется слово или фраза целиком).
    #[serde(default)]
    pub regex: bool,
    #[serde(default)]
    pub case_sensitive: bool,
    /// Дополнительное условие: правило срабатывает, только если оно выполнено.
    /// Защита от случайных срабатываний: `{"not": {"author": ["nightbot"]}}`.
    #[serde(default)]
    #[ts(optional)]
    pub condition: Option<Condition>,
}

impl HighlightRule {
    pub fn word(pattern: &str, color: &str) -> Self {
        Self { pattern: pattern.into(), color: color.into(), alert: false, sound: false, regex: false, case_sensitive: false, condition: None }
    }
}

/// Условие над сообщением. Общий язык для хайлайтов и правил уведомлений: И / ИЛИ / НЕ + простые проверки.
/// В JSON: `{"all": [...]}`, `{"not": {...}}`, `{"author_role": "vip"}`, `{"text_contains": "бобр"}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    /// broadcaster | moderator | vip | subscriber (по бейджам).
    AuthorRole(String),
    /// Логины автора (без учёта регистра).
    Author(Vec<String>),
    /// Подстрока без учёта регистра.
    TextContains(String),
    TextRegex(String),
    /// Первое сообщение пользователя в канале.
    FirstMessage(bool),
    /// Сообщение — ответ на другое (в цитате ответа часто повторяют чужой текст).
    IsReply(bool),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, ts_rs::TS)]
#[ts(export)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// user_id аккаунта; None — анонимно (только чтение).
    pub account: Option<String>,
    pub channels: Vec<String>,
    pub active_channel: Option<String>,
    pub highlights: Vec<HighlightRule>,
    /// Пользователи, чьи сообщения скрываются (login).
    pub ignored_users: Vec<String>,
    /// Фразы, сообщения с которыми скрываются.
    pub ignored_phrases: Vec<String>,
    /// Свои цвета ников: login → `#rrggbb`.
    pub user_colors: BTreeMap<String, String>,
}

impl Profile {
    pub fn named(name: &str) -> Self {
        Self { name: name.into(), ..Default::default() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Store {
    pub active: String,
    pub profiles: Vec<Profile>,
}

impl Default for Store {
    fn default() -> Self {
        Self { active: "default".into(), profiles: vec![Profile::named("default")] }
    }
}

pub fn normalize_channel(c: &str) -> String {
    c.trim().trim_start_matches('#').to_lowercase()
}

/// Изменения профиля.
#[derive(Debug, Clone)]
pub enum Edit {
    Join(String),
    Part(String),
    SetActiveChannel(String),
    SetAccount(Option<String>),
    AddHighlight(HighlightRule),
    RemoveHighlight(usize),
    IgnoreUser(String),
    UnignoreUser(String),
    IgnorePhrase(String),
    UnignorePhrase(String),
    SetUserColor(String, Option<String>),
}

pub fn apply(p: &mut Profile, e: Edit) -> Result<(), String> {
    match e {
        Edit::Join(c) => {
            let c = normalize_channel(&c);
            if c.is_empty() || !c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
                return Err(format!("неверное имя канала «{c}»"));
            }
            if !p.channels.contains(&c) {
                p.channels.push(c.clone());
            }
            p.active_channel = Some(c);
        }
        Edit::Part(c) => {
            let c = normalize_channel(&c);
            let idx = p.channels.iter().position(|x| *x == c).ok_or(format!("канала {c} нет в профиле"))?;
            p.channels.remove(idx);
            if p.active_channel.as_deref() == Some(c.as_str()) {
                p.active_channel = p.channels.get(idx.min(p.channels.len().saturating_sub(1))).cloned();
            }
        }
        Edit::SetActiveChannel(c) => {
            let c = normalize_channel(&c);
            if !p.channels.contains(&c) {
                return Err(format!("канала {c} нет в профиле"));
            }
            p.active_channel = Some(c);
        }
        Edit::SetAccount(a) => p.account = a,
        Edit::AddHighlight(h) => {
            if h.pattern.trim().is_empty() {
                return Err("пустой хайлайт".into());
            }
            p.highlights.push(h)
        }
        Edit::RemoveHighlight(i) => {
            if i >= p.highlights.len() {
                return Err(format!("нет хайлайта №{}", i + 1));
            }
            p.highlights.remove(i);
        }
        Edit::IgnoreUser(u) => {
            let u = u.trim().trim_start_matches('@').to_lowercase();
            if !p.ignored_users.contains(&u) {
                p.ignored_users.push(u);
            }
        }
        Edit::UnignoreUser(u) => {
            let u = u.trim().trim_start_matches('@').to_lowercase();
            p.ignored_users.retain(|x| *x != u);
        }
        Edit::IgnorePhrase(s) => {
            if !p.ignored_phrases.contains(&s) {
                p.ignored_phrases.push(s);
            }
        }
        Edit::UnignorePhrase(s) => p.ignored_phrases.retain(|x| *x != s),
        Edit::SetUserColor(u, c) => {
            let u = u.trim().trim_start_matches('@').to_lowercase();
            match c {
                Some(c) => {
                    if !(c.starts_with('#') && (c.len() == 7 || c.len() == 9) && c[1..].chars().all(|x| x.is_ascii_hexdigit())) {
                        return Err(format!("цвет «{c}» должен быть вида #rrggbb"));
                    }
                    p.user_colors.insert(u, c);
                }
                None => {
                    p.user_colors.remove(&u);
                }
            }
        }
    }
    Ok(())
}

/// Ключи профиля, которые можно менять целиком через `profiles.set` (они же описаны в схеме).
/// Имя, аккаунт и каналы меняются своими запросами: там есть побочные действия (JOIN/PART).
pub const SETTABLE_KEYS: [&str; 4] = ["highlights", "ignored_users", "ignored_phrases", "user_colors"];

impl Profile {
    /// Заменить одно поле значением из JSON (как прислал интерфейс по схеме) с проверкой.
    pub fn with_json(&self, key: &str, value: serde_json::Value) -> Result<Profile, String> {
        if !SETTABLE_KEYS.contains(&key) {
            return Err(format!("поле профиля «{key}» так не меняется. Можно: {}", SETTABLE_KEYS.join(", ")));
        }
        let mut obj = serde_json::to_value(self).map_err(|e| e.to_string())?;
        obj.as_object_mut().unwrap().insert(key.into(), value);
        let next: Profile = serde_json::from_value(obj).map_err(|e| format!("неверное значение для {key}: {e}"))?;
        for h in &next.highlights {
            if h.pattern.trim().is_empty() {
                return Err("пустой шаблон хайлайта".into());
            }
            if !valid_color(&h.color) {
                return Err(format!("цвет «{}» должен быть вида #rrggbb", h.color));
            }
        }
        if let Some(c) = next.user_colors.values().find(|c| !valid_color(c)) {
            return Err(format!("цвет «{c}» должен быть вида #rrggbb"));
        }
        Ok(next)
    }
}

pub fn valid_color(c: &str) -> bool {
    c.starts_with('#') && (c.len() == 7 || c.len() == 9) && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

/// Записать поле активного профиля по ключу схемы.
pub struct SetProfileField {
    pub key: String,
    pub value: serde_json::Value,
}
impl Request for SetProfileField {
    const NAME: &'static str = "profiles.set";
    type Response = Result<Profile, String>;
}

/// Разница каналов при переключении: (выйти, войти).
pub fn channel_diff(old: &[String], new: &[String]) -> (Vec<String>, Vec<String>) {
    let part = old.iter().filter(|c| !new.contains(c)).cloned().collect();
    let join = new.iter().filter(|c| !old.contains(c)).cloned().collect();
    (part, join)
}

// ---- запросы и события ----

pub struct ListProfiles;
impl Request for ListProfiles {
    const NAME: &'static str = "profiles.list";
    /// (имена, активный)
    type Response = (Vec<String>, String);
}

pub struct CreateProfile(pub String);
impl Request for CreateProfile {
    const NAME: &'static str = "profiles.create";
    type Response = Result<(), String>;
}

pub struct UseProfile(pub String);
impl Request for UseProfile {
    const NAME: &'static str = "profiles.use";
    type Response = Result<Profile, String>;
}

pub struct DeleteProfile(pub String);
impl Request for DeleteProfile {
    const NAME: &'static str = "profiles.delete";
    type Response = Result<(), String>;
}

pub struct EditProfile(pub Edit);

impl Request for EditProfile {
    const NAME: &'static str = "profiles.edit";
    type Response = Result<Profile, String>;
}

#[derive(Debug, Clone)]
pub struct ProfileSwitched {
    pub old: Arc<Profile>,
    pub new: Arc<Profile>,
}
impl Event for ProfileSwitched {
    const NAME: &'static str = "profiles.switched";
}

#[derive(Debug, Clone)]
pub struct ProfileChanged {
    pub old: Arc<Profile>,
    pub new: Arc<Profile>,
}
impl Event for ProfileChanged {
    const NAME: &'static str = "profiles.changed";
}

fn path(dir: &Path) -> PathBuf {
    dir.join("profiles.json")
}

pub(crate) fn load(dir: &Path) -> Store {
    let mut s: Store = std::fs::read_to_string(path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if s.profiles.is_empty() {
        s = Store::default();
    }
    if !s.profiles.iter().any(|p| p.name == s.active) {
        s.active = s.profiles[0].name.clone();
    }
    s
}

pub(crate) fn save(dir: &Path, s: &Store) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(path(dir), serde_json::to_string_pretty(s).unwrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits() {
        let mut p = Profile::named("a");
        apply(&mut p, Edit::Join("#Forsen".into())).unwrap();
        apply(&mut p, Edit::Join("xqc".into())).unwrap();
        assert_eq!(p.channels, vec!["forsen", "xqc"]);
        assert_eq!(p.active_channel.as_deref(), Some("xqc"));
        apply(&mut p, Edit::Part("xqc".into())).unwrap();
        assert_eq!(p.active_channel.as_deref(), Some("forsen"));
        assert!(apply(&mut p, Edit::Join("bad name".into())).is_err());
        assert!(apply(&mut p, Edit::SetUserColor("a".into(), Some("red".into()))).is_err());
        apply(&mut p, Edit::SetUserColor("@Bob".into(), Some("#ff0000".into()))).unwrap();
        assert_eq!(p.user_colors["bob"], "#ff0000");
    }

    #[test]
    fn diff() {
        let (part, join) = channel_diff(&["a".into(), "b".into()], &["b".into(), "c".into()]);
        assert_eq!(part, vec!["a"]);
        assert_eq!(join, vec!["c"]);
    }
}
