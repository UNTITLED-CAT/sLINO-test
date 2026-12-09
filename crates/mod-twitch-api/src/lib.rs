//! Модуль «twitch-api»: всё, что берётся из Twitch Helix, в одном модуле (разумная централизация).
//!
//! - бейджи (глобальные и канала) → событие `badges.set`;
//! - данные стрима активного профиля: опрос раз в минуту и сразу при смене каналов → событие `twitch.stream`;
//! - запросы: карточка пользователя `twitch.user`, поиск каналов `twitch.search`, модерация `twitch.mod`.
//!
//! Helix требует токен. Для чтения берётся аккаунт активного профиля (или первый аккаунт),
//! для модерации — только аккаунт активного профиля: модератор — это он.

pub mod badges;
pub mod helix;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

pub use core_api::emotes::BadgeMap;
use core_api::emotes::{BadgeSetLoaded, EmoteScope};
use core_api::{BoxFuture, Ctx, Event, Manifest, Module, Request};
use mod_twitch_irc::RoomJoined;
use mod_user::{Account, AccountsChanged, GetToken, Profile, ProfileChanged, ProfileSwitched};
use serde::Serialize;

pub use helix::{Auth, Helix};

core_api::module! {
    static MANIFEST = {
        name: "twitch-api",
        depends_on: ["user"],
        emits: ["badges.set", "twitch.stream"],
        listens: ["irc.room", "accounts.changed", "profiles.switched", "profiles.changed"],
        serves: ["twitch.user", "twitch.search", "twitch.mod"],
        calls: ["accounts.get_token"],
        reads: ["accounts.list", "profiles.active"],
        writes: [],
        streams: [],
    }
}

/// Данные стрима канала (Helix streams). Канала нет в ответе — не в эфире.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct StreamInfo {
    pub channel: String,
    pub live: bool,
    pub title: Option<String>,
    pub category: Option<String>,
    pub viewers: Option<u64>,
    /// мс с эпохи
    pub started_at: Option<i64>,
    pub language: Option<String>,
    pub tags: Vec<String>,
    pub display_name: Option<String>,
}
impl Event for StreamInfo {
    const NAME: &'static str = "twitch.stream";
}

/// Карточка пользователя из Helix.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct UserInfo {
    pub user_id: String,
    pub login: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    /// мс с эпохи
    pub created_at: Option<i64>,
    pub followed_at: Option<i64>,
}

pub struct GetUser {
    pub login: String,
    /// канал, для даты фолловинга (если хватает прав)
    pub channel: Option<String>,
}
impl Request for GetUser {
    const NAME: &'static str = "twitch.user";
    type Response = Result<UserInfo, String>;
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SearchHit {
    pub login: String,
    pub display_name: String,
    pub live: bool,
    pub category: Option<String>,
}

pub struct SearchChannels(pub String);
impl Request for SearchChannels {
    const NAME: &'static str = "twitch.search";
    type Response = Result<Vec<SearchHit>, String>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModAction {
    Timeout(u32),
    Ban,
    Unban,
    Delete(String),
}

pub struct Moderate {
    pub channel: String,
    pub login: String,
    pub action: ModAction,
}
impl Request for Moderate {
    const NAME: &'static str = "twitch.mod";
    type Response = Result<(), String>;
}

pub struct TwitchApiModule {
    pub helix: String,
    /// Как часто опрашивать стримы.
    pub poll: Duration,
}

impl TwitchApiModule {
    pub fn new() -> Self {
        Self { helix: helix::base(), poll: Duration::from_secs(60) }
    }
    pub fn with(helix: impl Into<String>) -> Self {
        Self { helix: helix.into(), poll: Duration::from_secs(60) }
    }
}
impl Default for TwitchApiModule {
    fn default() -> Self {
        Self::new()
    }
}

/// Токен для чтения: аккаунт активного профиля, иначе первый.
async fn read_auth(ctx: &core_api::Caller) -> Option<Auth> {
    let profile_acc = ctx.read::<Profile>(mod_user::keys::PROFILE).and_then(|p| p.account.clone());
    let first = ctx.read::<Vec<Account>>(mod_user::keys::ACCOUNTS).and_then(|l| l.first().map(|a| a.user_id.clone()));
    let id = profile_acc.or(first)?;
    let t = ctx.call(GetToken(id)).await.ok()??;
    Some(Auth { client_id: t.account.client_id, token: t.token, user_id: t.account.user_id })
}

/// Токен модератора: только аккаунт активного профиля.
async fn mod_auth(ctx: &core_api::Caller) -> Result<Auth, String> {
    let id = ctx.read::<Profile>(mod_user::keys::PROFILE).and_then(|p| p.chat_account()).ok_or("у профиля нет аккаунта (или включён анонимный режим)")?;
    let t = ctx.call(GetToken(id)).await.map_err(|e| e.to_string())?.ok_or("нет токена аккаунта")?;
    Ok(Auth { client_id: t.account.client_id, token: t.token, user_id: t.account.user_id })
}

enum Done {
    Badges(EmoteScope, Result<BadgeMap, String>),
    Streams(Vec<String>, Result<Vec<StreamInfo>, String>),
}

impl Module for TwitchApiModule {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let api = Arc::new(Helix::new(self.helix.clone()));
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Done>();
            let caller = ctx.caller();
            // room-id каналов (для бейджей канала и модерации)
            let rooms: Arc<std::sync::Mutex<HashMap<String, String>>> = Arc::default();
            let mut badge_done: HashSet<EmoteScope> = HashSet::new();
            let mut badge_wait: HashSet<EmoteScope> = HashSet::new();
            let mut channels: Vec<String> = ctx.read::<Profile>(mod_user::keys::PROFILE).map(|p| p.channels.clone()).unwrap_or_default();
            let mut last: HashMap<String, StreamInfo> = HashMap::new();
            let mut tick = tokio::time::interval(self.poll);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            let load_badges = |scopes: Vec<EmoteScope>, wait: &mut HashSet<EmoteScope>, done: &HashSet<EmoteScope>| {
                let todo: Vec<EmoteScope> = scopes.into_iter().filter(|s| !done.contains(s) && !wait.contains(s)).collect();
                for s in &todo {
                    wait.insert(s.clone());
                }
                let (api, tx, caller) = (api.clone(), tx.clone(), caller.clone());
                tokio::spawn(async move {
                    let Some(auth) = read_auth(&caller).await else {
                        for s in todo {
                            let _ = tx.send(Done::Badges(s, Err("нет аккаунта".into())));
                        }
                        return;
                    };
                    for s in todo {
                        let room = match &s {
                            EmoteScope::Global => None,
                            EmoteScope::Room(r) => Some(r.clone()),
                        };
                        let res = api.badges(&auth, room.as_deref()).await;
                        let _ = tx.send(Done::Badges(s, res));
                    }
                });
            };
            let poll_streams = |chs: Vec<String>| {
                let (api, tx, caller) = (api.clone(), tx.clone(), caller.clone());
                tokio::spawn(async move {
                    if chs.is_empty() {
                        return;
                    }
                    let res = match read_auth(&caller).await {
                        Some(auth) => api.streams(&auth, &chs).await,
                        None => Err("нет аккаунта".into()),
                    };
                    let _ = tx.send(Done::Streams(chs, res));
                });
            };

            load_badges(vec![EmoteScope::Global], &mut badge_wait, &badge_done);
            loop {
                tokio::select! {
                    _ = tick.tick() => poll_streams(channels.clone()),
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(r) = env.event::<RoomJoined>() {
                            rooms.lock().unwrap().insert(r.channel.trim_start_matches('#').to_lowercase(), r.room_id.clone());
                            load_badges(vec![EmoteScope::Room(r.room_id.clone())], &mut badge_wait, &badge_done);
                            continue;
                        }
                        if env.event::<AccountsChanged>().is_some() {
                            let mut all = vec![EmoteScope::Global];
                            all.extend(rooms.lock().unwrap().values().cloned().map(EmoteScope::Room));
                            load_badges(all, &mut badge_wait, &badge_done);
                            poll_streams(channels.clone());
                            continue;
                        }
                        let new = env.event::<ProfileSwitched>().map(|e| e.new.clone()).or_else(|| env.event::<ProfileChanged>().map(|e| e.new.clone()));
                        if let Some(p) = new {
                            let added: Vec<String> = p.channels.iter().filter(|c| !channels.contains(c)).cloned().collect();
                            channels = p.channels.clone();
                            if !added.is_empty() {
                                poll_streams(added);
                            }
                            continue;
                        }
                        // запросы
                        let env = match env.into_request::<GetUser>() {
                            Ok((req, r)) => {
                                let (api, caller, rooms) = (api.clone(), caller.clone(), rooms.clone());
                                tokio::spawn(async move {
                                    let res = match read_auth(&caller).await {
                                        None => Err("нужен вход в аккаунт".to_string()),
                                        Some(auth) => {
                                            let room = req.channel.as_ref().and_then(|c| rooms.lock().unwrap().get(&mod_user::normalize_channel(c)).cloned());
                                            api.user(&auth, &req.login, room.as_deref()).await
                                        }
                                    };
                                    r.send(res);
                                });
                                continue;
                            }
                            Err(env) => env,
                        };
                        let env = match env.into_request::<SearchChannels>() {
                            Ok((req, r)) => {
                                let (api, caller) = (api.clone(), caller.clone());
                                tokio::spawn(async move {
                                    let res = match read_auth(&caller).await {
                                        None => Err("нужен вход в аккаунт".to_string()),
                                        Some(auth) => api.search(&auth, &req.0).await,
                                    };
                                    r.send(res);
                                });
                                continue;
                            }
                            Err(env) => env,
                        };
                        if let Ok((req, r)) = env.into_request::<Moderate>() {
                            let (api, caller, rooms) = (api.clone(), caller.clone(), rooms.clone());
                            tokio::spawn(async move {
                                let res = async {
                                    let auth = mod_auth(&caller).await?;
                                    let ch = mod_user::normalize_channel(&req.channel);
                                    let room = rooms.lock().unwrap().get(&ch).cloned().ok_or(format!("канал {ch} ещё не подключён"))?;
                                    api.moderate(&auth, &room, &req.login, &req.action).await
                                }
                                .await;
                                if let Err(e) = &res {
                                    core_api::log::warn!("модерация в {}: {e}", req.channel);
                                }
                                r.send(res);
                            });
                        }
                    }
                    done = rx.recv() => {
                        let Some(done) = done else { break };
                        match done {
                            Done::Badges(scope, res) => {
                                badge_wait.remove(&scope);
                                match res {
                                    Ok(m) => {
                                        core_api::log::info!("бейджи Twitch {scope}: {}", m.len());
                                        badge_done.insert(scope.clone());
                                        ctx.emit(BadgeSetLoaded { scope, badges: Arc::new(m) });
                                    }
                                    Err(e) => core_api::log::warn!("бейджи Twitch {scope}: {e}"),
                                }
                            }
                            Done::Streams(asked, Ok(list)) => {
                                for ch in asked {
                                    let info = list.iter().find(|s| s.channel == ch).cloned().unwrap_or(StreamInfo { channel: ch.clone(), ..Default::default() });
                                    if last.get(&ch) != Some(&info) {
                                        last.insert(ch, info.clone());
                                        ctx.emit(info);
                                    }
                                }
                            }
                            Done::Streams(_, Err(e)) => core_api::log::warn!("данные стримов: {e}"),
                        }
                    }
                }
            }
            Ok(())
        })
    }
}
