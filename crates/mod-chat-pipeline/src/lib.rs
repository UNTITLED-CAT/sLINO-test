//! Модуль «chat-pipeline»: строки IRC → готовые сообщения (ники, эмоуты, ссылки, хайлайты).
//! Шаги живут внутри одного актора; их порядок и время видны в отчёте проверочной части.

pub mod colors;
pub mod links;
pub mod model;
pub mod rules;
pub mod steps;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use core_api::emotes::{EmoteIndex, EmoteSetLoaded};
use core_api::pipeline::Pipeline;
use core_api::{BoxFuture, Ctx, Module, Request};
use mod_twitch_irc::conn::{ConnKind, ConnState};
use mod_twitch_irc::parser::IrcMessage;
use mod_twitch_irc::{ConnectionChanged, HistoryLoaded, IrcLine};
use mod_user::Account;
use mod_user::Settings;
use mod_user::{Profile, ProfileSwitched};
use model::*;
use steps::{Draft, Snap};

core_api::module! {
    static MANIFEST = {
        name: "chat-pipeline",
        depends_on: ["user", "twitch-irc"],
        emits: [],
        listens: ["irc.message", "irc.history", "irc.connection", "profiles.switched", "emotes.set"],
        serves: ["chat.history"],
        calls: [],
        reads: ["settings", "profiles.active", "accounts.list"],
        writes: ["metrics.chat-pipeline"],
        streams: ["chat"],
        steps: [steps::IGNORE, steps::AUTHOR, steps::FRAGMENTS, steps::HIGHLIGHTS],
    }
}

pub const STREAM: &str = "chat";
pub const METRICS_KEY: &str = "metrics.chat-pipeline";

/// Последние сообщения канала (новые в конце).
pub struct ChatHistory {
    pub channel: String,
    pub limit: usize,
}
impl Request for ChatHistory {
    const NAME: &'static str = "chat.history";
    type Response = Vec<Arc<ChatMessage>>;
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Обработчик без рантайма: удобно тестировать.
pub struct Processor {
    pipeline: Pipeline<Draft, Snap>,
    history: HashMap<String, VecDeque<Arc<ChatMessage>>>,
    local_id: u64,
    pub processed: u64,
    pub dropped: HashMap<&'static str, u64>,
    regex: rules::RegexCache,
    /// Правило → когда сработало последний раз (мс).
    fired: HashMap<String, i64>,
}

impl Default for Processor {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor {
    pub fn new() -> Self {
        Self {
            pipeline: Pipeline::build(steps::all_steps()),
            history: HashMap::new(),
            local_id: 0,
            processed: 0,
            dropped: HashMap::new(),
            regex: Default::default(),
            fired: HashMap::new(),
        }
    }

    fn blank(&mut self, irc: &IrcMessage, kind: MessageKind) -> ChatMessage {
        let id = irc.tag("id").map(String::from).unwrap_or_else(|| {
            self.local_id += 1;
            format!("local-{}", self.local_id)
        });
        ChatMessage {
            id,
            channel: irc.channel().unwrap_or("").to_lowercase(),
            timestamp: irc.tag("tmi-sent-ts").and_then(|t| t.parse().ok()).unwrap_or_else(now_ms),
            kind,
            author: Author::default(),
            badges: vec![],
            system_text: None,
            text: String::new(),
            fragments: vec![],
            reply_to: None,
            flags: Flags::default(),
            highlight: None,
            watch: None,
        }
    }

    fn system(&mut self, irc: &IrcMessage, text: String) -> ChatMessage {
        let mut m = self.blank(irc, MessageKind::System);
        m.system_text = Some(text);
        m
    }

    /// Обработать строку IRC. Возвращает элементы для потока "chat".
    pub fn handle(&mut self, irc: Arc<IrcMessage>, snap: &Snap) -> Vec<ChatItem> {
        let mut out = Vec::new();
        let draft_msg = match irc.command.as_str() {
            "PRIVMSG" => {
                let raw = irc.trailing().unwrap_or("");
                let (kind, text) = match raw.strip_prefix("\u{1}ACTION ").map(|t| t.trim_end_matches('\u{1}')) {
                    Some(t) => (MessageKind::Action, t.to_string()),
                    None => (MessageKind::Chat, raw.to_string()),
                };
                let mut m = self.blank(&irc, kind);
                m.text = text;
                Some(m)
            }
            "USERNOTICE" => {
                let mut m = self.blank(&irc, MessageKind::UserNotice);
                m.system_text = irc.tag("system-msg").map(String::from);
                if irc.params.len() > 1 {
                    m.text = irc.trailing().unwrap_or("").to_string();
                }
                Some(m)
            }
            "NOTICE" => {
                let t = irc.trailing().unwrap_or("").to_string();
                Some(self.system(&irc, t))
            }
            "CLEARCHAT" => {
                let ch = irc.channel().unwrap_or("").to_lowercase();
                let user = if irc.params.len() > 1 { irc.trailing().map(|u| u.to_lowercase()) } else { None };
                let text = match (&user, irc.tag("ban-duration")) {
                    (Some(u), Some(d)) => format!("{u} получил таймаут на {d} с"),
                    (Some(u), None) => format!("{u} забанен"),
                    (None, _) => "Чат очищен модератором".to_string(),
                };
                self.mark_deleted(&ch, |m| user.as_deref().is_none_or(|u| m.author.login == u));
                out.push(ChatItem::Cleared { channel: ch, login: user });
                Some(self.system(&irc, text))
            }
            "CLEARMSG" => {
                let ch = irc.channel().unwrap_or("").to_lowercase();
                if let Some(id) = irc.tag("target-msg-id") {
                    self.mark_deleted(&ch, |m| m.id == id);
                    out.push(ChatItem::Deleted { channel: ch, id: id.to_string() });
                }
                None
            }
            _ => None,
        };
        let Some(msg) = draft_msg else { return out };
        let mut draft = Draft { irc, msg };
        match self.pipeline.run(&mut draft, snap) {
            Ok(()) => {
                self.processed += 1;
                if draft.irc.tag("historical") != Some("1") {
                    draft.msg.watch = self.watch(&draft.msg, snap);
                }
                let m = Arc::new(draft.msg);
                let max = snap.settings.max_messages.max(1);
                let h = self.history.entry(m.channel.clone()).or_default();
                h.push_back(m.clone());
                while h.len() > max {
                    h.pop_front();
                }
                out.push(ChatItem::Message(m));
            }
            Err((_, reason)) => *self.dropped.entry(reason).or_default() += 1,
        }
        out
    }

    /// Правила уведомлений профиля: первое подходящее (с учётом паузы между срабатываниями).
    fn watch(&mut self, m: &ChatMessage, snap: &Snap) -> Option<WatchHit> {
        if m.kind == MessageKind::System || m.flags.from_self {
            return None;
        }
        let p = &snap.profile;
        let watched = p.channel_meta.get(&m.channel).is_some_and(|c| c.watched);
        for r in p.watch_rules.iter().filter(|r| r.enabled) {
            let in_scope = if r.channels.is_empty() { watched } else { r.channels.contains(&m.channel) };
            if !in_scope || !r.when.as_ref().is_none_or(|c| rules::eval(c, m, &self.regex)) {
                continue;
            }
            let key = format!("{}\u{0}{}", r.name, m.channel);
            let last = self.fired.get(&key).copied().unwrap_or(i64::MIN / 2);
            if m.timestamp - last < r.cooldown_seconds as i64 * 1000 {
                continue;
            }
            self.fired.insert(key, m.timestamp);
            return Some(WatchHit { rule: r.name.clone(), signal: r.signal.clone() });
        }
        None
    }

    /// Недавние сообщения канала: встают перед живыми (по времени), без повторов, помечены как история.
    /// Возвращает один `Reloaded` — интерфейс перечитывает историю канала целиком.
    pub fn handle_history(&mut self, channel: &str, lines: &[Arc<IrcMessage>], snap: &Snap) -> Vec<ChatItem> {
        let ch = mod_user::normalize_channel(channel);
        let live = self.history.remove(&ch).unwrap_or_default();
        for l in lines {
            self.handle(l.clone(), snap);
        }
        let mut merged: Vec<Arc<ChatMessage>> = self
            .history
            .remove(&ch)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| !live.iter().any(|x| x.id == m.id))
            .map(|m| {
                let mut c = (*m).clone();
                c.flags.historic = true;
                Arc::new(c)
            })
            .collect();
        let cut = live.front().map(|m| m.timestamp).unwrap_or(i64::MAX);
        merged.retain(|m| m.timestamp <= cut);
        merged.extend(live);
        let max = snap.settings.max_messages.max(1);
        let skip = merged.len().saturating_sub(max);
        self.history.insert(ch.clone(), merged.into_iter().skip(skip).collect());
        vec![ChatItem::Reloaded { channel: ch }]
    }

    /// Системная строка без IRC (связь потеряна/восстановлена): в историю канала и в поток.
    pub fn local_system(&mut self, channel: &str, text: &str, snap: &Snap) -> ChatItem {
        self.local_id += 1;
        let m = Arc::new(ChatMessage {
            id: format!("local-{}", self.local_id),
            channel: channel.to_string(),
            timestamp: now_ms(),
            kind: MessageKind::System,
            author: Author::default(),
            badges: vec![],
            system_text: Some(text.to_string()),
            text: String::new(),
            fragments: vec![],
            reply_to: None,
            flags: Flags::default(),
            highlight: None,
            watch: None,
        });
        let h = self.history.entry(channel.to_string()).or_default();
        h.push_back(m.clone());
        while h.len() > snap.settings.max_messages.max(1) {
            h.pop_front();
        }
        ChatItem::Message(m)
    }

    fn mark_deleted(&mut self, channel: &str, pred: impl Fn(&ChatMessage) -> bool) {
        if let Some(h) = self.history.get_mut(channel) {
            for m in h.iter_mut() {
                if m.kind != MessageKind::System && pred(m) && !m.flags.deleted {
                    let mut c = (**m).clone();
                    c.flags.deleted = true;
                    *m = Arc::new(c);
                }
            }
        }
    }

    pub fn history(&self, channel: &str, limit: usize) -> Vec<Arc<ChatMessage>> {
        let ch = mod_user::normalize_channel(channel);
        self.history.get(&ch).map(|h| h.iter().skip(h.len().saturating_sub(limit)).cloned().collect()).unwrap_or_default()
    }

    /// Профиль сменился: история каналов, которых нет в новом профиле, удаляется.
    pub fn retain_channels(&mut self, channels: &[String]) {
        self.history.retain(|c, _| channels.contains(c));
    }

    pub fn metrics(&self) -> serde_json::Value {
        serde_json::json!({
            "order": self.pipeline.order(),
            "steps": self.pipeline.stats(),
            "problems": self.pipeline.problems,
            "processed": self.processed,
            "dropped": self.dropped,
        })
    }
}

/// Снимок состояния для шагов. Индекс эмоутов собирает сам конвейер из событий `emotes.set`.
pub fn snapshot(ctx: &Ctx, emotes: &Arc<EmoteIndex>) -> Snap {
    let profile = ctx.read::<Profile>(mod_user::keys::PROFILE).unwrap_or_default();
    let self_login = profile
        .account
        .as_ref()
        .and_then(|id| ctx.read::<Vec<Account>>(mod_user::keys::ACCOUNTS).and_then(|l| l.iter().find(|a| &a.user_id == id).map(|a| a.login.clone())));
    Snap { settings: ctx.read::<Settings>(mod_user::keys::SETTINGS).unwrap_or_default(), profile, emotes: Some(emotes.clone()), self_login }
}

pub struct ChatPipelineModule;

impl Module for ChatPipelineModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let sink = ctx.streams().open::<ChatItem>(STREAM, MANIFEST.name);
            let mut p = Processor::new();
            let mut emotes = Arc::new(EmoteIndex::default());
            ctx.write(METRICS_KEY, p.metrics());
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            let mut last_written = 0u64;
            let mut last_write_at = std::time::Instant::now() - Duration::from_secs(1);
            // Чтение было подключено и пропало: при восстановлении пишем в ленты.
            let (mut was_connected, mut lost) = (false, false);
            loop {
                tokio::select! {
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(e) = env.event::<EmoteSetLoaded>() {
                            Arc::make_mut(&mut emotes).apply(e);
                            continue;
                        }
                        if let Some(line) = env.event::<IrcLine>() {
                            let snap = snapshot(&ctx, &emotes);
                            for item in p.handle(line.msg.clone(), &snap) {
                                sink.push(item);
                            }
                            // Метрики: сразу, если не писали дольше 200 мс; иначе — по таймеру раз в секунду.
                            if last_write_at.elapsed() >= Duration::from_millis(200) {
                                last_write_at = std::time::Instant::now();
                                last_written = p.processed + p.dropped.values().sum::<u64>();
                                ctx.write(METRICS_KEY, p.metrics());
                            }
                            continue;
                        }
                        if let Some(h) = env.event::<HistoryLoaded>() {
                            let snap = snapshot(&ctx, &emotes);
                            for item in p.handle_history(&h.channel, &h.lines, &snap) {
                                sink.push(item);
                            }
                            continue;
                        }
                        if let Some(c) = env.event::<ConnectionChanged>() {
                            if c.kind != ConnKind::Read {
                                continue;
                            }
                            let text = match &c.state {
                                ConnState::Connected if lost => Some("Связь с чатом восстановлена".to_string()),
                                ConnState::Disconnected(why) if was_connected && !lost => Some(format!("Связь с чатом потеряна ({why}), переподключаюсь…")),
                                _ => None,
                            };
                            match &c.state {
                                ConnState::Connected => (was_connected, lost) = (true, false),
                                ConnState::Disconnected(_) if was_connected => lost = true,
                                _ => {}
                            }
                            if let Some(text) = text {
                                let snap = snapshot(&ctx, &emotes);
                                for ch in snap.profile.channels.clone() {
                                    sink.push(p.local_system(&ch, &text, &snap));
                                }
                            }
                            continue;
                        }
                        if let Some(e) = env.event::<ProfileSwitched>() {
                            p.retain_channels(&e.new.channels);
                            continue;
                        }
                        if let Ok((req, r)) = env.into_request::<ChatHistory>() {
                            r.send(p.history(&req.channel, req.limit));
                        }
                    }
                    _ = tick.tick() => {
                        let total = p.processed + p.dropped.values().sum::<u64>();
                        if total != last_written {
                            last_written = total;
                            last_write_at = std::time::Instant::now();
                            ctx.write(METRICS_KEY, p.metrics());
                        }
                    }
                }
            }
            Ok(())
        })
    }
}
