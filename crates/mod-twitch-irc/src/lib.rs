//! Модуль «twitch-irc»: анонимное соединение чтения + соединение записи от аккаунта профиля.
//! Переключение профиля не рвёт чтение: каналы прошлого профиля выходят, нового — входят.

pub mod conn;
pub mod history;
pub mod parser;
pub mod ratelimit;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use conn::{ConnCmd, ConnConfig, ConnEvent, ConnKind, ConnState};
use core_api::{BoxFuture, Ctx, Envelope, Event, Module, Request};
use mod_user::GetToken;
use mod_user::{channel_diff, Profile, ProfileChanged, ProfileSwitched};
use parser::IrcMessage;
use ratelimit::{SendLimiter, MAX_MESSAGE_LEN};
use tokio::sync::mpsc;

core_api::module! {
    static MANIFEST = {
        name: "twitch-irc",
        depends_on: ["user"],
        emits: ["irc.message", "irc.history", "irc.connection", "irc.room", "irc.roomstate", "irc.self_state"],
        listens: ["profiles.switched", "profiles.changed"],
        serves: ["irc.send"],
        calls: ["accounts.get_token"],
        reads: ["profiles.active", "settings"],
        writes: [],
        streams: [],
    }
}

/// Строка IRC для обработки (PRIVMSG, USERNOTICE, CLEARCHAT, CLEARMSG, NOTICE...).
#[derive(Debug, Clone)]
pub struct IrcLine {
    pub from: ConnKind,
    pub msg: Arc<IrcMessage>,
}
impl Event for IrcLine {
    const NAME: &'static str = "irc.message";
}

/// Недавние сообщения канала, загруженные при входе (старые первыми). Помечены как история.
#[derive(Debug, Clone)]
pub struct HistoryLoaded {
    pub channel: String,
    pub lines: Vec<Arc<IrcMessage>>,
}
impl Event for HistoryLoaded {
    const NAME: &'static str = "irc.history";
}

#[derive(Debug, Clone)]
pub struct ConnectionChanged {
    pub kind: ConnKind,
    pub state: ConnState,
    /// Для соединения записи — от чьего имени.
    pub login: Option<String>,
}
impl Event for ConnectionChanged {
    const NAME: &'static str = "irc.connection";
}

/// ROOMSTATE: канал получил room-id (нужен для эмоутов 7TV).
#[derive(Debug, Clone)]
pub struct RoomJoined {
    pub channel: String,
    pub room_id: String,
}
impl Event for RoomJoined {
    const NAME: &'static str = "irc.room";
}

/// Режимы чата из ROOMSTATE. `None` — в этой строке поля не было (Twitch шлёт только изменившиеся).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoomModes {
    pub channel: String,
    /// секунды, 0 — выключен
    pub slow: Option<u32>,
    /// минуты, -1 — выключено, 0 — любые фолловеры
    pub followers: Option<i32>,
    pub subs: Option<bool>,
    pub emote: Option<bool>,
    pub r9k: Option<bool>,
}
impl Event for RoomModes {
    const NAME: &'static str = "irc.roomstate";
}

pub fn parse_room_modes(m: &IrcMessage) -> Option<RoomModes> {
    let flag = |k: &str| m.tag(k).map(|v| v == "1");
    Some(RoomModes {
        channel: m.channel()?.trim_start_matches('#').to_lowercase(),
        slow: m.tag("slow").and_then(|v| v.parse().ok()),
        followers: m.tag("followers-only").and_then(|v| v.parse().ok()),
        subs: flag("subs-only"),
        emote: flag("emote-only"),
        r9k: flag("r9k"),
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelfState {
    pub channel: String,
    pub moderator: bool,
    pub vip: bool,
    pub broadcaster: bool,
}
impl SelfState {
    pub fn privileged(&self) -> bool {
        self.moderator || self.vip || self.broadcaster
    }
}
impl Event for SelfState {
    const NAME: &'static str = "irc.self_state";
}

pub struct SendMessage {
    pub channel: String,
    pub text: String,
    pub reply_to: Option<String>,
}
impl Request for SendMessage {
    const NAME: &'static str = "irc.send";
    type Response = Result<(), String>;
}

pub fn parse_self_state(m: &IrcMessage) -> Option<SelfState> {
    let ch = m.channel()?.to_string();
    let badges = m.tag("badges").unwrap_or("");
    let has = |b: &str| badges.split(',').any(|x| x.split('/').next() == Some(b));
    Some(SelfState {
        channel: ch,
        moderator: has("moderator") || has("lead_moderator") || m.tag("mod") == Some("1"),
        vip: has("vip"),
        broadcaster: has("broadcaster"),
    })
}

pub struct TwitchIrcModule {
    pub url: String,
    /// Адрес сервиса недавних сообщений; `None` — не подгружать вовсе.
    pub recent: Option<String>,
}

impl TwitchIrcModule {
    pub fn new() -> Self {
        Self {
            url: std::env::var("SLINO_IRC_URL").unwrap_or_else(|_| conn::DEFAULT_URL.into()),
            recent: Some(std::env::var("SLINO_RECENT_URL").unwrap_or_else(|_| history::DEFAULT_URL.into())),
        }
    }
}

impl Default for TwitchIrcModule {
    fn default() -> Self {
        Self::new()
    }
}

struct Write {
    tx: mpsc::UnboundedSender<ConnCmd>,
    login: String,
    user_id: String,
    connected: bool,
}

struct St {
    url: String,
    recent: Option<String>,
    settings: Arc<mod_user::Settings>,
    events_tx: mpsc::UnboundedSender<ConnEvent>,
    read: mpsc::UnboundedSender<ConnCmd>,
    write: Option<Write>,
    channels: Vec<String>,
    self_states: HashMap<String, SelfState>,
    limiter: SendLimiter,
}

impl St {
    async fn set_account(&mut self, ctx: &Ctx, account: Option<String>) {
        if self.write.as_ref().map(|w| w.user_id.clone()) == account && self.write.is_some() {
            return;
        }
        if let Some(w) = self.write.take() {
            let _ = w.tx.send(ConnCmd::Close);
        }
        self.self_states.clear();
        let Some(id) = account else { return };
        match ctx.call(GetToken(id.clone())).await {
            Ok(Some(t)) => {
                let tx = conn::spawn(
                    ConnConfig { url: self.url.clone(), kind: ConnKind::Write, login: Some((t.account.login.clone(), t.token)), channels: self.channels.clone() },
                    self.events_tx.clone(),
                );
                self.write = Some(Write { tx, login: t.account.login, user_id: t.account.user_id, connected: false });
            }
            _ => ctx.emit(ConnectionChanged {
                kind: ConnKind::Write, state: ConnState::Disconnected(format!("нет токена для аккаунта {id}")), login: None
            }),
        }
    }

    fn sync_channels(&mut self, new: &[String]) {
        let (part, join) = channel_diff(&self.channels, new);
        for c in part {
            let _ = self.read.send(ConnCmd::Part(c.clone()));
            if let Some(w) = &self.write {
                let _ = w.tx.send(ConnCmd::Part(c.clone()));
            }
            self.self_states.remove(&c);
        }
        for c in join {
            self.fetch_history(&c);
            // соединение записи тоже входит в каналы: Twitch присылает USERSTATE (модератор ли я) сразу,
            // а не только после первого своего сообщения
            if let Some(w) = &self.write {
                let _ = w.tx.send(ConnCmd::Join(c.clone()));
            }
            let _ = self.read.send(ConnCmd::Join(c));
        }
        self.channels = new.to_vec();
    }

    fn fetch_history(&self, channel: &str) {
        if let (Some(url), true) = (&self.recent, self.settings.history_on_join) {
            history::spawn(url.clone(), channel.to_string(), self.settings.history_limit, self.events_tx.clone());
        }
    }

    fn send(&mut self, req: &SendMessage) -> Result<(), String> {
        let w = self.write.as_ref().ok_or("вы не вошли в аккаунт: отправка недоступна")?;
        if !w.connected {
            return Err("соединение записи ещё не готово".into());
        }
        let ch = mod_user::normalize_channel(&req.channel);
        if !self.channels.contains(&ch) {
            return Err(format!("канала {ch} нет в профиле"));
        }
        let text = req.text.trim();
        if text.is_empty() {
            return Err("пустое сообщение".into());
        }
        if text.chars().count() > MAX_MESSAGE_LEN {
            return Err(format!("длиннее {MAX_MESSAGE_LEN} символов"));
        }
        let privileged = self.self_states.get(&ch).is_some_and(|s| s.privileged());
        self.limiter.check(privileged, Instant::now())?;
        w.tx.send(ConnCmd::Raw(parser::privmsg(&ch, text, req.reply_to.as_deref()))).map_err(|_| "соединение записи закрыто".to_string())
    }
}

impl Module for TwitchIrcModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let (events_tx, mut events_rx) = mpsc::unbounded_channel();
            let profile = ctx.read::<Profile>(mod_user::keys::PROFILE).map(|p| (*p).clone()).unwrap_or_default();
            let read =
                conn::spawn(ConnConfig { url: self.url.clone(), kind: ConnKind::Read, login: None, channels: profile.channels.clone() }, events_tx.clone());
            let settings = ctx.read::<mod_user::Settings>(mod_user::keys::SETTINGS).unwrap_or_default();
            let mut st = St {
                url: self.url.clone(),
                recent: self.recent.clone(),
                settings,
                events_tx,
                read,
                write: None,
                channels: profile.channels.clone(),
                self_states: HashMap::new(),
                limiter: SendLimiter::default(),
            };
            for c in &profile.channels {
                st.fetch_history(c);
            }
            st.set_account(&ctx, profile.chat_account()).await;

            loop {
                tokio::select! {
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        handle_env(&mut st, &ctx, env).await;
                    }
                    ev = events_rx.recv() => {
                        let Some(ev) = ev else { break };
                        handle_conn(&mut st, &ctx, ev);
                    }
                }
            }
            let _ = st.read.send(ConnCmd::Close);
            if let Some(w) = st.write {
                let _ = w.tx.send(ConnCmd::Close);
            }
            Ok(())
        })
    }
}

async fn handle_env(st: &mut St, ctx: &Ctx, env: Envelope) {
    if let Some(s) = ctx.read::<mod_user::Settings>(mod_user::keys::SETTINGS) {
        st.settings = s;
    }
    if let Some(e) = env.event::<ProfileSwitched>() {
        let new = e.new.clone();
        st.sync_channels(&new.channels);
        st.set_account(ctx, new.chat_account()).await;
        return;
    }
    if let Some(e) = env.event::<ProfileChanged>() {
        let new = e.new.clone();
        st.sync_channels(&new.channels);
        st.set_account(ctx, new.chat_account()).await;
        return;
    }
    if let Ok((req, r)) = env.into_request::<SendMessage>() {
        r.send(st.send(&req));
    }
}

fn handle_conn(st: &mut St, ctx: &Ctx, ev: ConnEvent) {
    match ev {
        ConnEvent::History(channel, lines) => {
            if st.channels.contains(&channel) && !lines.is_empty() {
                ctx.emit(HistoryLoaded { channel, lines: lines.into_iter().map(Arc::new).collect() });
            }
        }
        ConnEvent::State(kind, state) => {
            let login = if kind == ConnKind::Write {
                if let Some(w) = st.write.as_mut() {
                    w.connected = state == ConnState::Connected;
                }
                st.write.as_ref().map(|w| w.login.clone())
            } else {
                None
            };
            core_api::log::info!("соединение {kind:?}: {state:?}{}", login.as_deref().map(|l| format!(" как {l}")).unwrap_or_default());
            ctx.emit(ConnectionChanged { kind, state, login });
        }
        ConnEvent::Line(kind, m) => match (kind, m.command.as_str()) {
            (ConnKind::Read, "ROOMSTATE") => {
                if let (Some(ch), Some(id)) = (m.channel(), m.tag("room-id")) {
                    ctx.emit(RoomJoined { channel: ch.to_string(), room_id: id.to_string() });
                }
                if let Some(modes) = parse_room_modes(&m) {
                    ctx.emit(modes);
                }
            }
            (ConnKind::Read, "PRIVMSG" | "USERNOTICE" | "CLEARCHAT" | "CLEARMSG" | "NOTICE") => {
                ctx.emit(IrcLine { from: kind, msg: Arc::new(m) });
            }
            (ConnKind::Write, "USERSTATE") => {
                if let Some(s) = parse_self_state(&m) {
                    if st.self_states.get(&s.channel) != Some(&s) {
                        st.self_states.insert(s.channel.clone(), s.clone());
                        ctx.emit(s);
                    }
                }
            }
            (ConnKind::Write, "NOTICE") => {
                ctx.emit(IrcLine { from: kind, msg: Arc::new(m) });
            }
            _ => {}
        },
    }
}
