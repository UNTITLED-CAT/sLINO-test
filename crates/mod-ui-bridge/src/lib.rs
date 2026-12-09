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
use std::sync::Arc;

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
        listens: ["settings.changed", "accounts.changed", "profiles.changed", "profiles.switched", "irc.connection"],
        serves: [],
        calls: [
            "chat.history", "irc.send",
            "settings.get", "settings.set", "settings.schema",
            "accounts.list", "accounts.add_login_string", "accounts.import_leafyrino", "accounts.remove",
            "profiles.list", "profiles.use", "profiles.create", "profiles.delete", "profiles.edit", "profiles.set",
            "profiles.copy", "profiles.migrate", "profiles.set_account", "profiles.set_anonymous", "pins.set_own",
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
pub const STREAMS: [&str; 5] = ["chat", "settings.changed", "accounts.changed", "profiles.changed", "irc.connection"];
/// Потоки, которые макет уже слушает, но ядро ещё не шлёт (нужен twitch-api / уведомления):
/// подписка принимается молча, без ошибки.
pub const RESERVED: [&str; 3] = ["channels.changed", "pins.changed", "notify.event"];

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
                                tokio::spawn(async move {
                                    let _ = reply.send(dispatch::call(&caller, &name, args).await);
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
                        } else if let Some(e) = env.event::<ProfileSwitched>() {
                            subs.send("profiles.changed", &serde_json::to_value(&*e.new)?);
                        } else if let Some(e) = env.event::<ConnectionChanged>() {
                            subs.send("irc.connection", &connection_json(e));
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
