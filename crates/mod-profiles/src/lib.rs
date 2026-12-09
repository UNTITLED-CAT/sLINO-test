//! Модуль «profiles»: профиль = аккаунт + свои каналы, хайлайты, игноры, цвета ников.
//! Профили изолированы: переключение закрывает каналы прошлого профиля.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_api::{BoxFuture, Ctx, Event, Module, Request};
use serde::{Deserialize, Serialize};

core_api::module! {
    static MANIFEST = {
        name: "profiles",
        depends_on: [],
        emits: ["profiles.switched", "profiles.changed"],
        listens: [],
        serves: ["profiles.list", "profiles.create", "profiles.use", "profiles.delete", "profiles.edit", "profiles.forget_account"],
        calls: [],
        reads: [],
        writes: ["profiles.active"],
        streams: [],
    }
}

pub const STATE_KEY: &str = "profiles.active";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HighlightRule {
    /// Слово или фраза (без учёта регистра).
    pub pattern: String,
    /// Цвет `#rrggbb` или `#rrggbbaa`.
    pub color: String,
    #[serde(default)]
    pub alert: bool,
    #[serde(default)]
    pub sound: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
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
struct Store {
    active: String,
    profiles: Vec<Profile>,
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

/// Аккаунт удалён: отвязать его от всех профилей (они становятся анонимными). Ответ — имена профилей.
pub struct ForgetAccount(pub String);
impl Request for ForgetAccount {
    const NAME: &'static str = "profiles.forget_account";
    type Response = Vec<String>;
}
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

// ---- модуль ----

pub struct ProfilesModule;

fn path(dir: &Path) -> PathBuf {
    dir.join("profiles.json")
}

fn load(dir: &Path) -> Store {
    let mut s: Store = std::fs::read_to_string(path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if s.profiles.is_empty() {
        s = Store::default();
    }
    if !s.profiles.iter().any(|p| p.name == s.active) {
        s.active = s.profiles[0].name.clone();
    }
    s
}

fn save(dir: &Path, s: &Store) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(path(dir), serde_json::to_string_pretty(s).unwrap());
}

impl Module for ProfilesModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let dir = ctx.data_dir();
            let mut s = load(&dir);
            let active = |s: &Store| s.profiles.iter().find(|p| p.name == s.active).cloned().unwrap();
            ctx.write(STATE_KEY, active(&s));
            while let Some(env) = ctx.recv().await {
                let env = match env.into_request::<ListProfiles>() {
                    Ok((_, r)) => {
                        r.send((s.profiles.iter().map(|p| p.name.clone()).collect(), s.active.clone()));
                        continue;
                    }
                    Err(e) => e,
                };
                let env = match env.into_request::<CreateProfile>() {
                    Ok((req, r)) => {
                        let name = req.0.trim().to_string();
                        if name.is_empty() || s.profiles.iter().any(|p| p.name == name) {
                            r.send(Err(format!("профиль «{name}» уже есть или имя пустое")));
                        } else {
                            s.profiles.push(Profile::named(&name));
                            save(&dir, &s);
                            r.send(Ok(()));
                        }
                        continue;
                    }
                    Err(e) => e,
                };
                let env = match env.into_request::<UseProfile>() {
                    Ok((req, r)) => {
                        match s.profiles.iter().find(|p| p.name == req.0).cloned() {
                            None => r.send(Err(format!("нет профиля «{}»", req.0))),
                            Some(new) => {
                                let old = active(&s);
                                s.active = new.name.clone();
                                save(&dir, &s);
                                ctx.write(STATE_KEY, new.clone());
                                if old.name != new.name {
                                    ctx.emit(ProfileSwitched { old: Arc::new(old), new: Arc::new(new.clone()) });
                                }
                                r.send(Ok(new));
                            }
                        }
                        continue;
                    }
                    Err(e) => e,
                };
                let env = match env.into_request::<DeleteProfile>() {
                    Ok((req, r)) => {
                        if req.0 == s.active {
                            r.send(Err("нельзя удалить активный профиль".into()));
                        } else if !s.profiles.iter().any(|p| p.name == req.0) {
                            r.send(Err(format!("нет профиля «{}»", req.0)));
                        } else {
                            s.profiles.retain(|p| p.name != req.0);
                            save(&dir, &s);
                            r.send(Ok(()));
                        }
                        continue;
                    }
                    Err(e) => e,
                };
                let env = match env.into_request::<ForgetAccount>() {
                    Ok((req, r)) => {
                        let old = active(&s);
                        let mut names = Vec::new();
                        for p in s.profiles.iter_mut().filter(|p| p.account.as_deref() == Some(req.0.as_str())) {
                            p.account = None;
                            names.push(p.name.clone());
                        }
                        if !names.is_empty() {
                            save(&dir, &s);
                            let new = active(&s);
                            if old != new {
                                ctx.write(STATE_KEY, new.clone());
                                ctx.emit(ProfileChanged { old: Arc::new(old), new: Arc::new(new) });
                            }
                        }
                        r.send(names);
                        continue;
                    }
                    Err(e) => e,
                };
                if let Ok((req, r)) = env.into_request::<EditProfile>() {
                    let idx = s.profiles.iter().position(|p| p.name == s.active).unwrap();
                    let old = s.profiles[idx].clone();
                    let mut new = old.clone();
                    match apply(&mut new, req.0) {
                        Err(e) => r.send(Err(e)),
                        Ok(()) => {
                            s.profiles[idx] = new.clone();
                            save(&dir, &s);
                            ctx.write(STATE_KEY, new.clone());
                            if old != new {
                                ctx.emit(ProfileChanged { old: Arc::new(old), new: Arc::new(new.clone()) });
                            }
                            r.send(Ok(new));
                        }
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
