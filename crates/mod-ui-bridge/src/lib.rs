//! Модуль «ui-bridge»: мост ядра к оконному интерфейсу (Tauri), второй мост рядом с `cli-bridge`.
//!
//! Интерфейс говорит с ядром двумя вызовами:
//! - `call(name, args JSON) -> JSON` — запрос по имени (имена = `const NAME` запросов ядра);
//! - `on(name, sink)` — подписка на поток: `chat` и события ядра.
//!
//! Модуль не зависит от Tauri: приложение передаёт ему JSON и функцию-приёмник. Поэтому всё
//! сопоставление «имя → запрос ядра» проверяется обычными тестами без окна.

mod dispatch;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use core_api::emotes::{BadgeMap, BadgeSetLoaded, EmoteScope};
use mod_twitch_irc::RoomJoined;

use core_api::{BoxFuture, Ctx, Module};
use mod_chat_pipeline::model::ChatItem;
use mod_twitch_irc::conn::ConnState;
use mod_twitch_irc::ConnectionChanged;
use mod_user::{AccountsChanged, ProfileChanged, ProfileSwitched, SettingsChanged};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

pub use dispatch::{IMPLEMENTED, NOT_YET, STUBBED};

core_api::module! {
    static MANIFEST = {
        name: "ui-bridge",
        depends_on: ["user", "twitch-irc", "chat-pipeline"],
        emits: [],
        listens: ["settings.changed", "accounts.changed", "profiles.changed", "profiles.switched", "irc.connection", "irc.room", "irc.roomstate", "irc.self_state", "badges.set", "twitch.stream", "emotes.set"],
        serves: [],
        calls: [
            "chat.history", "irc.send",
            "settings.get", "settings.set", "settings.schema",
            "accounts.list", "accounts.add_login_string", "accounts.import_leafyrino", "accounts.remove",
            "profiles.list", "profiles.use", "profiles.create", "profiles.delete", "profiles.edit", "profiles.set",
            "profiles.copy", "profiles.migrate", "profiles.set_account", "profiles.set_anonymous", "profiles.channel_meta", "pins.set_own",
            "twitch.user", "twitch.search", "twitch.mod",
            "input.submit", "input.commands", "input.preview", "input.upload",
        ],
        reads: ["profiles.active", "accounts.list"],
        writes: [],
        streams: ["chat"],
    }
}

/// Приёмник потока в интерфейсе (в Tauri — `Channel::send`). false — приёмник закрыт, отписать.
pub type Sink = Box<dyn Fn(Value) -> bool + Send + Sync>;

enum Cmd {
    Call { name: String, args: Value, reply: oneshot::Sender<Result<Value, String>> },
    Subscribe { name: String, sink: Sink },
}

/// Ручка для приложения: можно клонировать и звать из обработчиков команд окна.
#[derive(Clone)]
pub struct UiHandle {
    tx: mpsc::UnboundedSender<Cmd>,
}

impl UiHandle {
    pub async fn call(&self, name: &str, args: Value) -> Result<Value, String> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Cmd::Call { name: name.into(), args, reply }).map_err(|_| "ядро остановлено".to_string())?;
        rx.await.map_err(|_| "ядро не ответило".to_string())?
    }

    pub fn on(&self, name: &str, sink: Sink) -> Result<(), String> {
        self.tx.send(Cmd::Subscribe { name: name.into(), sink }).map_err(|_| "ядро остановлено".to_string())
    }
}

pub struct UiBridge {
    rx: mpsc::UnboundedReceiver<Cmd>,
}

impl UiBridge {
    pub fn new() -> (Self, UiHandle) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self { rx }, UiHandle { tx })
    }
}

/// Потоки, на которые можно подписаться.
pub const STREAMS: [&str; 9] = [
    "chat",
    "settings.changed",
    "accounts.changed",
    "profiles.changed",
    "irc.connection",
    "notify.event",
    "badges.changed",
    "channels.changed",
    "emotes.changed",
];
/// Потоки, которые макет уже слушает, но ядро ещё не шлёт (нужен twitch-api):
/// подписка принимается молча, без ошибки.
pub const RESERVED: [&str; 1] = ["pins.changed"];

/// Что мост помнит сам: уведомления и бейджи (их читают запросы из отдельных задач).
#[derive(Default)]
pub(crate) struct Shared {
    pub notify: Mutex<Vec<Value>>,
    pub badges: Mutex<Badges>,
    /// что ядро знает о каналах: данные стрима, режимы чата, мои права
    pub chans: Mutex<HashMap<String, Chan>>,
    /// наборы эмоутов: (провайдер, область) → (приоритет, набор)
    pub emotes: Mutex<HashMap<(&'static str, EmoteScope), (u8, Arc<core_api::emotes::EmoteMap>)>>,
    /// последнее состояние соединений чтения и записи (для окон, открытых позже события)
    pub conn: Mutex<HashMap<String, Value>>,
}

const PROVIDER_TITLE: [(&str, &str); 3] = [("7tv", "7TV"), ("bttv", "BetterTTV"), ("ffz", "FrankerFaceZ")];

/// Наборы для пикера: сначала канала, потом глобальные; внутри — по приоритету провайдера, эмоуты по имени.
pub(crate) fn emote_sets(sh: &Shared, room: Option<&str>) -> Value {
    let all = sh.emotes.lock().unwrap();
    let mut keys: Vec<_> = all
        .iter()
        .filter(|((_, sc), (_, m))| !m.is_empty() && (*sc == EmoteScope::Global || Some(sc) == room.map(|r| EmoteScope::Room(r.to_string())).as_ref()))
        .collect();
    keys.sort_by_key(|((p, sc), (prio, _))| (*sc == EmoteScope::Global, *prio, *p));
    Value::Array(
        keys.into_iter()
            .map(|((p, sc), (_, m))| {
                let name = PROVIDER_TITLE.iter().find(|(k, _)| k == p).map(|(_, t)| *t).unwrap_or(p);
                let mut list: Vec<_> = m.values().collect();
                list.sort_by_key(|e| e.name.to_lowercase());
                json!({
                    "provider": p,
                    "title": format!("{name} · {}", if *sc == EmoteScope::Global { "глобальные" } else { "канал" }),
                    "emotes": list.iter().map(|e| json!({ "id": e.id, "name": e.name, "url": e.image_url, "zero_width": e.zero_width })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

#[derive(Default, Clone)]
pub(crate) struct Chan {
    pub stream: Option<mod_twitch_api::StreamInfo>,
    pub slow: Option<u32>,
    pub followers: Option<i32>,
    pub subs: bool,
    pub emote: bool,
    pub r9k: bool,
    pub self_mod: bool,
}

/// ChannelInfo для интерфейса (тип в ui/src/types/needed.ts).
pub(crate) fn channel_info(sh: &Shared, profile: Option<&mod_user::Profile>, login: &str) -> Value {
    let c = sh.chans.lock().unwrap().get(login).cloned().unwrap_or_default();
    let meta = profile.and_then(|p| p.channel_meta.get(login).cloned()).unwrap_or_default();
    let s = c.stream.clone().unwrap_or_default();
    json!({
        "login": login,
        "display_name": s.display_name.clone().unwrap_or_else(|| login.to_string()),
        "live": s.live, "title": s.title, "category": s.category, "viewers": s.viewers, "started_at": s.started_at,
        "unread": 0, "mentions": 0, "language": s.language, "tags": s.tags,
        "modes": {
            "slow_seconds": c.slow.filter(|v| *v > 0),
            "followers_minutes": c.followers.filter(|v| *v >= 0),
            "subs_only": c.subs, "emote_only": c.emote, "unique": c.r9k,
        },
        "watched": meta.watched, "self_is_mod": c.self_mod, "alias": meta.alias, "muted": meta.muted, "live_alert": meta.live_alert,
    })
}

#[derive(Default)]
pub(crate) struct Badges {
    pub global: Arc<BadgeMap>,
    pub rooms: HashMap<String, Arc<BadgeMap>>,
    /// канал → room-id
    pub room_of: HashMap<String, String>,
}

/// Сколько уведомлений держать.
const NOTIFY_KEEP: usize = 500;

/// Уведомление по сообщению: ▷ пинг — упоминание меня, □ активность — сработал хайлайт.
pub fn notify_for(m: &mod_chat_pipeline::model::ChatMessage, n: u64) -> Option<Value> {
    if m.flags.from_self || m.flags.deleted {
        return None;
    }
    let (signal, rule) = if m.flags.mentions_self {
        ("ping", "упоминание")
    } else if let Some(w) = &m.watch {
        (w.signal.as_str(), w.rule.as_str())
    } else if m.highlight.as_ref().is_some_and(|h| h.alert) {
        ("activity", "хайлайт")
    } else {
        return None;
    };
    Some(json!({ "id": format!("n{n}"), "channel": m.channel, "message_id": m.id, "signal": signal, "rule": rule, "at": m.timestamp, "seen": false }))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn push_notify(shared: &Shared, subs: &mut Subs, ev: Value) {
    {
        let mut l = shared.notify.lock().unwrap();
        l.push(ev.clone());
        let extra = l.len().saturating_sub(NOTIFY_KEEP);
        l.drain(..extra);
    }
    subs.send("notify.event", &ev);
}

/// Запомнить состояние стрима; вернуть прошлое «в эфире» (None — ещё не знали).
trait InsertStream {
    fn insert_stream(&mut self, e: &mod_twitch_api::StreamInfo) -> Option<bool>;
}
impl InsertStream for HashMap<String, Chan> {
    fn insert_stream(&mut self, e: &mod_twitch_api::StreamInfo) -> Option<bool> {
        let c = self.entry(e.channel.clone()).or_default();
        let was = c.stream.as_ref().map(|s| s.live);
        c.stream = Some(e.clone());
        was
    }
}

struct Subs(HashMap<String, Vec<Sink>>);

impl Subs {
    fn send(&mut self, name: &str, v: &Value) {
        if let Some(list) = self.0.get_mut(name) {
            list.retain(|s| s(v.clone()));
        }
    }
    fn has(&self, name: &str) -> bool {
        self.0.get(name).map(|l| !l.is_empty()).unwrap_or(false)
    }
}

fn connection_json(e: &ConnectionChanged) -> Value {
    let state = match &e.state {
        ConnState::Connected => "connected",
        ConnState::Connecting | ConnState::Disconnected(_) => "reconnecting",
        ConnState::AuthFailed | ConnState::Closed => "offline",
    };
    let detail = match &e.state {
        ConnState::Disconnected(d) => Some(d.clone()),
        ConnState::AuthFailed => Some("Twitch не принял токен".into()),
        _ => None,
    };
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    json!({ "kind": e.kind, "state": state, "detail": detail, "login": e.login, "since": since })
}

impl Module for UiBridge {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let mut rx = self.rx;
            let mut subs = Subs(HashMap::new());
            let shared = Arc::new(Shared::default());
            let mut notify_n = 0u64;
            let mut chat = None;
            for _ in 0..200 {
                chat = ctx.streams().subscribe::<ChatItem>(mod_chat_pipeline::STREAM, MANIFEST.name);
                if chat.is_some() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            let mut chat = chat.ok_or_else(|| anyhow::anyhow!("поток chat не открыт"))?;
            loop {
                tokio::select! {
                    cmd = rx.recv() => {
                        let Some(cmd) = cmd else { break };
                        match cmd {
                            Cmd::Call { name, args, reply } => {
                                // Каждый запрос — своя задача: медленный (проверка токена) не держит остальные.
                                let caller = ctx.caller();
                                let shared = shared.clone();
                                tokio::spawn(async move {
                                    let _ = reply.send(dispatch::call(&caller, &shared, &name, args).await);
                                });
                            }
                            Cmd::Subscribe { name, sink } => {
                                if STREAMS.contains(&name.as_str()) || RESERVED.contains(&name.as_str()) {
                                    subs.0.entry(name).or_default().push(sink);
                                } else {
                                    sink(json!({ "error": format!("нет потока «{name}». Есть: {}", STREAMS.join(", ")) }));
                                }
                            }
                        }
                    }
                    batch = chat.recv() => {
                        let Some(batch) = batch else { break };
                        for item in batch.iter() {
                            if let ChatItem::Message(m) = item {
                                notify_n += 1;
                                if let Some(ev) = notify_for(m, notify_n) {
                                    push_notify(&shared, &mut subs, ev);
                                }
                            }
                        }
                        if subs.has("chat") {
                            for item in batch.iter() {
                                if let Ok(v) = serde_json::to_value(item) {
                                    subs.send("chat", &v);
                                }
                            }
                        }
                    }
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(e) = env.event::<SettingsChanged>() {
                            subs.send("settings.changed", &serde_json::to_value(&*e.0)?);
                        } else if let Some(e) = env.event::<AccountsChanged>() {
                            subs.send("accounts.changed", &serde_json::to_value(&*e.0)?);
                        } else if let Some(e) = env.event::<ProfileChanged>() {
                            subs.send("profiles.changed", &serde_json::to_value(&*e.new)?);
                            for ch in &e.new.channels {
                                if e.old.channel_meta.get(ch) != e.new.channel_meta.get(ch) {
                                    subs.send("channels.changed", &channel_info(&shared, Some(&e.new), ch));
                                }
                            }
                        } else if let Some(e) = env.event::<ProfileSwitched>() {
                            subs.send("profiles.changed", &serde_json::to_value(&*e.new)?);
                        } else if let Some(e) = env.event::<ConnectionChanged>() {
                            let v = connection_json(e);
                            shared.conn.lock().unwrap().insert(v["kind"].as_str().unwrap_or("").to_string(), v.clone());
                            subs.send("irc.connection", &v);
                        } else if let Some(e) = env.event::<RoomJoined>() {
                            let has = {
                                let mut b = shared.badges.lock().unwrap();
                                b.room_of.insert(e.channel.trim_start_matches('#').to_lowercase(), e.room_id.clone());
                                b.rooms.contains_key(&e.room_id)
                            };
                            if has {
                                subs.send("badges.changed", &json!({ "channel": e.channel.trim_start_matches('#').to_lowercase() }));
                            }
                        } else if let Some(e) = env.event::<core_api::emotes::EmoteSetLoaded>() {
                            if e.error.is_none() {
                                shared.emotes.lock().unwrap().insert((e.provider, e.scope.clone()), (e.priority, e.emotes.clone()));
                                let channel = match &e.scope {
                                    EmoteScope::Global => None,
                                    EmoteScope::Room(r) => shared.badges.lock().unwrap().room_of.iter().find(|(_, id)| *id == r).map(|(c, _)| c.clone()),
                                };
                                subs.send("emotes.changed", &json!({ "channel": channel }));
                            }
                        } else if let Some(e) = env.event::<mod_twitch_api::StreamInfo>() {
                            let was_live = shared.chans.lock().unwrap().insert_stream(e);
                            let p = ctx.read::<mod_user::Profile>(mod_user::keys::PROFILE);
                            // оповещение о начале стрима (пункт меню канала); первый опрос после запуска не считается
                            if was_live == Some(false) && e.live && p.as_deref().is_some_and(|p| p.channel_meta.get(&e.channel).is_some_and(|m| m.live_alert)) {
                                notify_n += 1;
                                let ev = json!({ "id": format!("n{notify_n}"), "channel": e.channel, "message_id": null, "signal": "activity",
                                    "rule": "стрим начался", "at": now_ms(), "seen": false });
                                push_notify(&shared, &mut subs, ev);
                            }
                            subs.send("channels.changed", &channel_info(&shared, p.as_deref(), &e.channel));
                        } else if let Some(e) = env.event::<mod_twitch_irc::RoomModes>() {
                            {
                                let mut l = shared.chans.lock().unwrap();
                                let c = l.entry(e.channel.clone()).or_default();
                                if e.slow.is_some() { c.slow = e.slow; }
                                if e.followers.is_some() { c.followers = e.followers; }
                                if let Some(v) = e.subs { c.subs = v; }
                                if let Some(v) = e.emote { c.emote = v; }
                                if let Some(v) = e.r9k { c.r9k = v; }
                            }
                            let p = ctx.read::<mod_user::Profile>(mod_user::keys::PROFILE);
                            subs.send("channels.changed", &channel_info(&shared, p.as_deref(), &e.channel));
                        } else if let Some(e) = env.event::<mod_twitch_irc::SelfState>() {
                            let ch = e.channel.trim_start_matches('#').to_lowercase();
                            shared.chans.lock().unwrap().entry(ch.clone()).or_default().self_mod = e.moderator || e.broadcaster;
                            let p = ctx.read::<mod_user::Profile>(mod_user::keys::PROFILE);
                            subs.send("channels.changed", &channel_info(&shared, p.as_deref(), &ch));
                        } else if let Some(e) = env.event::<BadgeSetLoaded>() {
                            let channel = {
                                let mut b = shared.badges.lock().unwrap();
                                match &e.scope {
                                    EmoteScope::Global => {
                                        b.global = e.badges.clone();
                                        None
                                    }
                                    EmoteScope::Room(r) => {
                                        b.rooms.insert(r.clone(), e.badges.clone());
                                        b.room_of.iter().find(|(_, id)| *id == r).map(|(c, _)| c.clone())
                                    }
                                }
                            };
                            subs.send("badges.changed", &json!({ "channel": channel }));
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

pub fn version_info() -> Arc<Value> {
    Arc::new(json!({ "core": env!("CARGO_PKG_VERSION"), "implemented": IMPLEMENTED, "stubbed": STUBBED, "streams": STREAMS, "reserved_streams": RESERVED }))
}
