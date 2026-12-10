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

/// Правило наблюдения за чатами: сработало — загорается □ (активность) или ▷ (пинг).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
#[serde(default)]
pub struct WatchRule {
    pub name: String,
    /// Каналы; пусто — все отмеченные (👁) каналы профиля.
    pub channels: Vec<String>,
    /// Условие над сообщением; нет — любое сообщение.
    #[ts(optional)]
    pub when: Option<Condition>,
    /// `activity` (□) или `ping` (▷).
    pub signal: String,
    pub enabled: bool,
    /// Не чаще, чем раз в N секунд (0 — без ограничения).
    pub cooldown_seconds: u32,
}

impl Default for WatchRule {
    fn default() -> Self {
        Self { name: String::new(), channels: vec![], when: None, signal: "activity".into(), enabled: true, cooldown_seconds: 60 }
    }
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
    /// Свои закрепы: канал → закреп. Показываются, когда у канала нет закрепа Twitch.
    pub pins: BTreeMap<String, OwnPin>,
    /// Анонимный режим: читать без аккаунта, не снимая привязку (переключатель в меню ⋮).
    pub anonymous: bool,
    /// Свои настройки каналов: имя в списке, заглушение, отслеживание, оповещение о стриме.
    pub channel_meta: BTreeMap<String, ChannelMeta>,
    /// Правила уведомлений □/▷ по условиям.
    pub watch_rules: Vec<WatchRule>,
    /// Свои команды: `/hi` → «привет, {1}!».
    pub commands: Vec<CustomCommand>,
}

/// Своя команда: ввод, начинающийся с `trigger`, заменяется текстом с плейсхолдерами ({1}, {1+}, {channel}…).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
#[serde(default)]
pub struct CustomCommand {
    pub trigger: String,
    pub text: String,
    pub enabled: bool,
}

impl Default for CustomCommand {
    fn default() -> Self {
        Self { trigger: "/команда".into(), text: String::new(), enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, ts_rs::TS)]
#[ts(export)]
#[serde(default)]
pub struct ChannelMeta {
    /// своё имя канала в списке
    pub alias: Option<String>,
    /// без счётчиков и уведомлений
    pub muted: bool,
    /// оповещать о начале стрима
    pub live_alert: bool,
    /// «отмеченный» чат: на него действуют правила наблюдения
    pub watched: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct OwnPin {
    pub text: String,
    /// Сообщение чата, из которого сделан закреп (если из сообщения).
    pub message_id: Option<String>,
    /// Время, мс с эпохи.
    #[ts(type = "number")]
    pub at: i64,
}

/// Части профиля для переноса между профилями.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProfilePart {
    Channels,
    Highlights,
    /// Игнорируемые пользователи и фразы.
    Ignores,
    UserColors,
    Pins,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MigrateMode {
    /// Добавить недостающее, существующее в целевом профиле не трогать.
    Merge,
    /// Заменить часть целиком.
    Replace,
}

/// Перенести части `from` в `to`.
pub fn migrate(from: &Profile, to: &mut Profile, parts: &[ProfilePart], mode: MigrateMode) {
    fn merge_vec<T: Clone + PartialEq>(dst: &mut Vec<T>, src: &[T], mode: MigrateMode) {
        match mode {
            MigrateMode::Replace => *dst = src.to_vec(),
            MigrateMode::Merge => {
                for x in src {
                    if !dst.contains(x) {
                        dst.push(x.clone());
                    }
                }
            }
        }
    }
    fn merge_map<V: Clone>(dst: &mut BTreeMap<String, V>, src: &BTreeMap<String, V>, mode: MigrateMode) {
        match mode {
            MigrateMode::Replace => *dst = src.clone(),
            MigrateMode::Merge => {
                for (k, v) in src {
                    dst.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
    }
    for part in parts {
        match part {
            ProfilePart::Channels => {
                merge_vec(&mut to.channels, &from.channels, mode);
                if to.active_channel.as_ref().map(|c| !to.channels.contains(c)).unwrap_or(true) {
                    to.active_channel = to.channels.first().cloned();
                }
            }
            ProfilePart::Highlights => {
                // при слиянии одинаковым считается правило с тем же шаблоном
                if mode == MigrateMode::Merge {
                    for h in &from.highlights {
                        if !to.highlights.iter().any(|x| x.pattern == h.pattern && x.regex == h.regex) {
                            to.highlights.push(h.clone());
                        }
                    }
                } else {
                    to.highlights = from.highlights.clone();
                }
            }
            ProfilePart::Ignores => {
                merge_vec(&mut to.ignored_users, &from.ignored_users, mode);
                merge_vec(&mut to.ignored_phrases, &from.ignored_phrases, mode);
            }
            ProfilePart::UserColors => merge_map(&mut to.user_colors, &from.user_colors, mode),
            ProfilePart::Pins => merge_map(&mut to.pins, &from.pins, mode),
            ProfilePart::Commands => {
                // при слиянии своя команда с тем же триггером остаётся
                if mode == MigrateMode::Merge {
                    for c in &from.commands {
                        if !to.commands.iter().any(|x| x.trigger == c.trigger) {
                            to.commands.push(c.clone());
                        }
                    }
                } else {
                    to.commands = from.commands.clone();
                }
            }
        }
    }
}

impl Profile {
    pub fn named(name: &str) -> Self {
        Self { name: name.into(), ..Default::default() }
    }

    /// Аккаунт, от имени которого идёт чат: в анонимном режиме — никакого.
    pub fn chat_account(&self) -> Option<String> {
        if self.anonymous {
            None
        } else {
            self.account.clone()
        }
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
    /// Переставить канал на позицию (0 — первый).
    Move(String, usize),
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
        Edit::Move(c, to) => {
            let c = normalize_channel(&c);
            let idx = p.channels.iter().position(|x| *x == c).ok_or(format!("канала {c} нет в профиле"))?;
            let ch = p.channels.remove(idx);
            p.channels.insert(to.min(p.channels.len()), ch);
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
pub const SETTABLE_KEYS: [&str; 6] = ["highlights", "ignored_users", "ignored_phrases", "user_colors", "watch_rules", "commands"];

impl Profile {
    /// Заменить одно поле значением из JSON (как прислал интерфейс по схеме) с проверкой.
    pub fn with_json(&self, key: &str, value: serde_json::Value) -> Result<Profile, String> {
        if !SETTABLE_KEYS.contains(&key) {
            return Err(format!("поле профиля «{key}» так не меняется. Можно: {}", SETTABLE_KEYS.join(", ")));
        }
        let mut obj = serde_json::to_value(self).map_err(|e| e.to_string())?;
        obj.as_object_mut().unwrap().insert(key.into(), value);
        let mut next: Profile = serde_json::from_value(obj).map_err(|e| format!("неверное значение для {key}: {e}"))?;
        for r in next.watch_rules.iter_mut() {
            r.name = r.name.trim().to_string();
            r.channels = r.channels.iter().map(|c| normalize_channel(c)).filter(|c| !c.is_empty()).collect();
        }
        for (i, r) in next.watch_rules.iter().enumerate() {
            if r.name.is_empty() {
                return Err(format!("у правила уведомлений №{} нет названия", i + 1));
            }
            if r.signal != "activity" && r.signal != "ping" {
                return Err(format!("правило «{}»: сигнал должен быть activity или ping", r.name));
            }
        }
        for c in next.commands.iter_mut() {
            c.trigger = c.trigger.trim().to_string();
        }
        for (i, c) in next.commands.iter().enumerate() {
            if c.trigger.is_empty() || c.trigger.contains(char::is_whitespace) {
                return Err(format!("у команды №{} триггер пустой или с пробелом", i + 1));
            }
            if next.commands[..i].iter().any(|x| x.trigger.eq_ignore_ascii_case(&c.trigger)) {
                return Err(format!("команда {} записана дважды", c.trigger));
            }
        }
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

/// Все профили целиком; активный — в состоянии `profiles.active`.
pub struct ListProfiles;
impl Request for ListProfiles {
    const NAME: &'static str = "profiles.list";
    type Response = Vec<Profile>;
}

/// Копия профиля под новым именем. Аккаунт не копируется: один аккаунт — один профиль.
pub struct CopyProfile {
    pub from: String,
    pub name: String,
}
impl Request for CopyProfile {
    const NAME: &'static str = "profiles.copy";
    type Response = Result<Profile, String>;
}

pub struct MigrateProfile {
    pub from: String,
    pub to: String,
    pub parts: Vec<ProfilePart>,
    pub mode: MigrateMode,
}
impl Request for MigrateProfile {
    const NAME: &'static str = "profiles.migrate";
    /// Целевой профиль после переноса.
    type Response = Result<Profile, String>;
}

/// Привязать аккаунт (user_id) к любому профилю или снять (None — анонимное чтение).
pub struct SetProfileAccount {
    pub profile: String,
    pub account: Option<String>,
}
impl Request for SetProfileAccount {
    const NAME: &'static str = "profiles.set_account";
    type Response = Result<Profile, String>;
}

/// Включить/выключить анонимный режим профиля. Привязка аккаунта не меняется.
pub struct SetAnonymous {
    pub profile: String,
    pub on: bool,
}
impl Request for SetAnonymous {
    const NAME: &'static str = "profiles.set_anonymous";
    type Response = Result<(), String>;
}

/// Поменять свои настройки канала в активном профиле. `patch` — поля ChannelMeta (alias, muted, live_alert, watched).
pub struct SetChannelMeta {
    pub channel: String,
    pub patch: serde_json::Value,
}
impl Request for SetChannelMeta {
    const NAME: &'static str = "profiles.channel_meta";
    type Response = Result<ChannelMeta, String>;
}

/// Свой закреп канала в активном профиле; `text: None` — убрать.
pub struct SetOwnPin {
    pub channel: String,
    pub text: Option<String>,
    pub message_id: Option<String>,
}
impl Request for SetOwnPin {
    const NAME: &'static str = "pins.set_own";
    type Response = Result<Profile, String>;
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
    fn migrate_parts() {
        let mut a = Profile::named("a");
        a.channels = vec!["x".into(), "y".into()];
        a.highlights = vec![HighlightRule::word("бобр", "#ff0000")];
        a.user_colors.insert("bob".into(), "#111111".into());
        a.ignored_users = vec!["spam".into()];
        let mut b = Profile::named("b");
        b.channels = vec!["y".into(), "z".into()];
        b.user_colors.insert("bob".into(), "#222222".into());
        migrate(&a, &mut b, &[ProfilePart::Channels, ProfilePart::UserColors, ProfilePart::Highlights], MigrateMode::Merge);
        assert_eq!(b.channels, vec!["y", "z", "x"]);
        assert_eq!(b.user_colors["bob"], "#222222", "слияние не трогает существующее");
        assert_eq!(b.highlights.len(), 1);
        assert!(b.ignored_users.is_empty(), "игноры не выбраны — не переносятся");
        migrate(&a, &mut b, &[ProfilePart::Channels, ProfilePart::UserColors], MigrateMode::Replace);
        assert_eq!(b.channels, vec!["x", "y"]);
        assert_eq!(b.user_colors["bob"], "#111111");
        assert_eq!(b.active_channel.as_deref(), Some("y"), "активный канал сохраняется, если он остался");
    }

    #[test]
    fn diff() {
        let (part, join) = channel_diff(&["a".into(), "b".into()], &["b".into(), "c".into()]);
        assert_eq!(part, vec!["a"]);
        assert_eq!(join, vec!["c"]);
    }
}
