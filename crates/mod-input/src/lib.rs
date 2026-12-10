//! Модуль «input»: всё, что происходит с вводом до отправки, и веб-вещи вокруг сообщений
//! (разумная централизация: один модуль вместо четырёх мелких).
//!
//! - `input.submit` — ввод из поля: свои команды профиля → плейсхолдеры → встроенные команды
//!   (`/me`, `/timeout`, `/ban`, `/join`…) → отправка в чат;
//! - `input.commands` — подсказка: встроенные и свои команды, плейсхолдеры;
//! - `input.preview` — предпросмотр ссылки;
//! - `input.upload` — загрузка файла на сайт из настроек (как image uploader в Leafyrino).

pub mod commands;
pub mod placeholders;
pub mod preview;
pub mod upload;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use core_api::{BoxFuture, Caller, Ctx, Manifest, Module, Request};
use mod_twitch_api::{ModAction, Moderate, StreamInfo};
use mod_twitch_irc::SendMessage;
use mod_user::{Account, Edit, EditProfile, Profile, Settings};
use serde::Serialize;

pub use commands::Action;
pub use preview::LinkPreview;
pub use upload::Uploaded;

core_api::module! {
    static MANIFEST = {
        name: "input",
        depends_on: ["user"],
        emits: [],
        listens: ["twitch.stream"],
        serves: ["input.submit", "input.commands", "input.preview", "input.upload"],
        calls: ["irc.send", "twitch.mod", "profiles.edit"],
        reads: ["settings", "profiles.active", "accounts.list"],
        writes: [],
        streams: [],
    }
}

/// Ввод из поля сообщения.
pub struct Submit {
    pub channel: String,
    pub text: String,
    pub reply_to: Option<String>,
}
/// Что вышло из ввода.
#[derive(Debug, Clone, Serialize, PartialEq, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Submitted {
    /// Ушло в чат (своё сообщение вернётся потоком chat).
    Sent,
    /// Команда выполнена: короткая подпись для всплывашки.
    Done { note: String },
    /// Ответ только для себя (/help, /uptime): показать в ленте как системную строку.
    Local { text: String },
}
impl Request for Submit {
    const NAME: &'static str = "input.submit";
    type Response = Result<Submitted, String>;
}

#[derive(Debug, Clone, Serialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct CommandHint {
    pub name: String,
    pub args: String,
    pub description: String,
    pub custom: bool,
}
#[derive(Debug, Clone, Serialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct InputHelp {
    pub commands: Vec<CommandHint>,
    /// (плейсхолдер, что значит)
    pub placeholders: Vec<(String, String)>,
}
pub struct ListCommands;
impl Request for ListCommands {
    const NAME: &'static str = "input.commands";
    type Response = InputHelp;
}

pub struct Preview(pub String);
impl Request for Preview {
    const NAME: &'static str = "input.preview";
    type Response = Result<LinkPreview, String>;
}

pub struct Upload {
    pub file_name: String,
    pub mime: String,
    pub data: Vec<u8>,
}
impl Request for Upload {
    const NAME: &'static str = "input.upload";
    type Response = Result<Uploaded, String>;
}

pub struct InputModule {
    /// Разрешить предпросмотр адресов локальной сети (стенд и тесты).
    pub allow_local: bool,
}
impl InputModule {
    pub fn new() -> Self {
        Self { allow_local: false }
    }
}
impl Default for InputModule {
    fn default() -> Self {
        Self::new()
    }
}

type Streams = Arc<Mutex<HashMap<String, StreamInfo>>>;

fn vars(c: &Caller, streams: &Streams, channel: &str) -> placeholders::Vars {
    let profile = c.read::<Profile>(mod_user::keys::PROFILE);
    let me = profile
        .as_ref()
        .and_then(|p| p.chat_account())
        .and_then(|id| c.read::<Vec<Account>>(mod_user::keys::ACCOUNTS).and_then(|l| l.iter().find(|a| a.user_id == id).map(|a| a.login.clone())))
        .unwrap_or_default();
    let s = streams.lock().unwrap().get(channel).cloned().unwrap_or_default();
    placeholders::Vars {
        channel: channel.to_string(),
        me,
        title: s.title.clone(),
        game: s.category.clone(),
        viewers: s.viewers,
        started_at: if s.live { s.started_at } else { None },
        now_ms: 0,
        args: None,
    }
}

async fn submit(c: &Caller, streams: &Streams, req: Submit) -> Result<Submitted, String> {
    let channel = mod_user::normalize_channel(&req.channel);
    let profile = c.read::<Profile>(mod_user::keys::PROFILE).ok_or("нет активного профиля")?;
    let settings = c.read::<Settings>(mod_user::keys::SETTINGS).unwrap_or_default();
    let v = vars(c, streams, &channel);
    let raw = req.text.trim();
    if raw.is_empty() {
        return Err("пустое сообщение".into());
    }
    let text = match commands::apply_custom(raw, &profile.commands, &v) {
        Some(t) => t,
        None if settings.placeholders_in_messages => placeholders::expand(raw, &v),
        None => raw.to_string(),
    };
    let action = commands::parse(&text, &v, &profile.commands)?;
    let moderate = |login: String, action: ModAction| Moderate { channel: channel.clone(), login, action };
    let call_err = |e: anyhow::Error| e.to_string();
    match action {
        Action::Say(t) => {
            c.call(SendMessage { channel: channel.clone(), text: t, reply_to: req.reply_to }).await.map_err(call_err)??;
            Ok(Submitted::Sent)
        }
        Action::Timeout { login, seconds } => {
            c.call(moderate(login.clone(), ModAction::Timeout(seconds))).await.map_err(call_err)??;
            Ok(Submitted::Done { note: format!("{login}: таймаут {}", human_seconds(seconds)) })
        }
        Action::Ban(login) => {
            c.call(moderate(login.clone(), ModAction::Ban)).await.map_err(call_err)??;
            Ok(Submitted::Done { note: format!("{login} забанен") })
        }
        Action::Unban(login) => {
            c.call(moderate(login.clone(), ModAction::Unban)).await.map_err(call_err)??;
            Ok(Submitted::Done { note: format!("{login}: бан и таймаут сняты") })
        }
        Action::Join(ch) => {
            c.call(EditProfile(Edit::Join(ch.clone()))).await.map_err(call_err)??;
            Ok(Submitted::Done { note: format!("канал {ch} добавлен") })
        }
        Action::Part(ch) => {
            c.call(EditProfile(Edit::Part(ch.clone()))).await.map_err(call_err)??;
            Ok(Submitted::Done { note: format!("канал {ch} убран") })
        }
        Action::Note(text) => Ok(Submitted::Local { text }),
    }
}

fn human_seconds(s: u32) -> String {
    match s {
        s if s % 604_800 == 0 => format!("{} нед.", s / 604_800),
        s if s % 86_400 == 0 => format!("{} дн.", s / 86_400),
        s if s % 3600 == 0 => format!("{} ч", s / 3600),
        s if s % 60 == 0 => format!("{} мин", s / 60),
        s => format!("{s} с"),
    }
}

fn help(c: &Caller) -> InputHelp {
    let mut cmds: Vec<CommandHint> = c
        .read::<Profile>(mod_user::keys::PROFILE)
        .map(|p| {
            p.commands
                .iter()
                .filter(|x| x.enabled)
                .map(|x| CommandHint { name: x.trigger.clone(), args: String::new(), description: x.text.clone(), custom: true })
                .collect()
        })
        .unwrap_or_default();
    cmds.extend(commands::BUILTIN.iter().map(|(n, a, d)| CommandHint { name: n.to_string(), args: a.to_string(), description: d.to_string(), custom: false }));
    InputHelp { commands: cmds, placeholders: placeholders::KNOWN.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
}

impl Module for InputModule {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let client = reqwest::Client::builder()
                .user_agent(concat!("sLINO/", env!("CARGO_PKG_VERSION"), " (link preview)"))
                .redirect(reqwest::redirect::Policy::limited(5))
                .build()?;
            let caller = ctx.caller();
            let streams: Streams = Arc::default();
            // кэш предпросмотров: одна ссылка в ленте встречается много раз
            let cache: Arc<Mutex<HashMap<String, Result<LinkPreview, String>>>> = Arc::default();
            while let Some(env) = ctx.recv().await {
                if let Some(s) = env.event::<StreamInfo>() {
                    streams.lock().unwrap().insert(s.channel.clone(), s.clone());
                    continue;
                }
                let env = match env.into_request::<Submit>() {
                    Ok((req, r)) => {
                        let (c, st) = (caller.clone(), streams.clone());
                        tokio::spawn(async move { r.send(submit(&c, &st, req).await) });
                        continue;
                    }
                    Err(env) => env,
                };
                let env = match env.into_request::<ListCommands>() {
                    Ok((_, r)) => {
                        r.send(help(&caller));
                        continue;
                    }
                    Err(env) => env,
                };
                let env = match env.into_request::<Preview>() {
                    Ok((Preview(url), r)) => {
                        if !caller.read::<Settings>(mod_user::keys::SETTINGS).map(|s| s.link_previews).unwrap_or(true) {
                            r.send(Err("предпросмотр ссылок выключен в настройках".into()));
                            continue;
                        }
                        if let Some(hit) = cache.lock().unwrap().get(&url).cloned() {
                            r.send(hit);
                            continue;
                        }
                        let (client, cache, allow) = (client.clone(), cache.clone(), self.allow_local);
                        tokio::spawn(async move {
                            let res = preview::fetch(&client, &url, allow).await;
                            let mut c = cache.lock().unwrap();
                            if c.len() > 500 {
                                c.clear();
                            }
                            c.insert(url, res.clone());
                            drop(c);
                            r.send(res);
                        });
                        continue;
                    }
                    Err(env) => env,
                };
                if let Ok((req, r)) = env.into_request::<Upload>() {
                    let s = caller.read::<Settings>(mod_user::keys::SETTINGS).unwrap_or_default();
                    let cfg = upload::Config {
                        url: s.uploader_url.clone(),
                        field: s.uploader_field.clone(),
                        headers: s.uploader_headers.clone(),
                        link: s.uploader_link.clone(),
                        delete_link: s.uploader_delete_link.clone(),
                    };
                    let client = client.clone();
                    tokio::spawn(async move {
                        let res = upload::upload(&client, &cfg, &req.file_name, &req.mime, req.data).await;
                        if let Err(e) = &res {
                            core_api::log::warn!("загрузка файла: {e}");
                        }
                        r.send(res);
                    });
                }
            }
            Ok(())
        })
    }
}
