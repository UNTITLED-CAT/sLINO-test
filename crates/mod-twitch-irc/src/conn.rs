//! Одно соединение с Twitch IRC по WebSocket: вход, JOIN с лимитом, PING/PONG,
//! переподключение с экспоненциальной задержкой, RECONNECT от сервера.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use crate::parser::{self, IrcMessage};
use crate::ratelimit::{Backoff, JoinBucket};

pub const DEFAULT_URL: &str = "wss://irc-ws.chat.twitch.tv:443";
pub const PING_IDLE: Duration = Duration::from_secs(5);
pub const PONG_TIMEOUT: Duration = Duration::from_secs(10);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnKind {
    Read,
    Write,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", content = "detail", rename_all = "snake_case")]
pub enum ConnState {
    Connecting,
    Connected,
    Disconnected(String),
    AuthFailed,
    Closed,
}

#[derive(Debug, Clone)]
pub struct ConnConfig {
    pub url: String,
    pub kind: ConnKind,
    /// (login, token) — None = анонимно (justinfan).
    pub login: Option<(String, String)>,
    pub channels: Vec<String>,
}

#[derive(Debug)]
pub enum ConnCmd {
    Raw(String),
    Join(String),
    Part(String),
    Close,
}

#[derive(Debug)]
pub enum ConnEvent {
    State(ConnKind, ConnState),
    Line(ConnKind, IrcMessage),
    /// Недавние сообщения канала (recent-messages), старые первыми.
    History(String, Vec<IrcMessage>),
}

pub fn anon_nick() -> String {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    format!("justinfan{}", 10000 + n % 89999)
}

enum Exit {
    Closed,
    Reconnect(String),
    AuthFailed,
}

pub fn spawn(cfg: ConnConfig, events: mpsc::UnboundedSender<ConnEvent>) -> mpsc::UnboundedSender<ConnCmd> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(run(cfg, rx, events));
    tx
}

async fn run(cfg: ConnConfig, mut cmds: mpsc::UnboundedReceiver<ConnCmd>, events: mpsc::UnboundedSender<ConnEvent>) {
    let kind = cfg.kind;
    let mut channels: BTreeSet<String> = cfg.channels.iter().cloned().collect();
    let mut backoff = Backoff::default();
    let send_state = |s: ConnState| {
        let _ = events.send(ConnEvent::State(kind, s));
    };
    loop {
        send_state(ConnState::Connecting);
        let res = tokio::time::timeout(CONNECT_TIMEOUT, tokio_tungstenite::connect_async(cfg.url.as_str())).await;
        let ws = match res {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(e)) => {
                send_state(ConnState::Disconnected(format!("подключение: {e}")));
                if wait_or_close(&mut cmds, &mut channels, backoff.next()).await {
                    send_state(ConnState::Closed);
                    return;
                }
                continue;
            }
            Err(_) => {
                send_state(ConnState::Disconnected("таймаут подключения".into()));
                if wait_or_close(&mut cmds, &mut channels, backoff.next()).await {
                    send_state(ConnState::Closed);
                    return;
                }
                continue;
            }
        };
        match session(&cfg, ws, &mut cmds, &events, &mut channels, &mut backoff).await {
            Exit::Closed => {
                send_state(ConnState::Closed);
                return;
            }
            Exit::AuthFailed => {
                send_state(ConnState::AuthFailed);
                // Без нового токена повторять бессмысленно: ждём закрытия.
                while let Some(c) = cmds.recv().await {
                    if matches!(c, ConnCmd::Close) {
                        break;
                    }
                }
                send_state(ConnState::Closed);
                return;
            }
            Exit::Reconnect(reason) => {
                send_state(ConnState::Disconnected(reason));
                if wait_or_close(&mut cmds, &mut channels, backoff.next()).await {
                    send_state(ConnState::Closed);
                    return;
                }
            }
        }
    }
}

/// Пауза перед переподключением; команды JOIN/PART копятся. true — пришёл Close.
async fn wait_or_close(cmds: &mut mpsc::UnboundedReceiver<ConnCmd>, channels: &mut BTreeSet<String>, d: Duration) -> bool {
    let until = Instant::now() + d;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(until) => return false,
            c = cmds.recv() => match c {
                None | Some(ConnCmd::Close) => return true,
                Some(ConnCmd::Join(ch)) => { channels.insert(ch); }
                Some(ConnCmd::Part(ch)) => { channels.remove(&ch); }
                Some(ConnCmd::Raw(_)) => {}
            }
        }
    }
}

async fn session<S>(
    cfg: &ConnConfig,
    ws: tokio_tungstenite::WebSocketStream<S>,
    cmds: &mut mpsc::UnboundedReceiver<ConnCmd>,
    events: &mpsc::UnboundedSender<ConnEvent>,
    channels: &mut BTreeSet<String>,
    backoff: &mut Backoff,
) -> Exit
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut sink, mut stream) = ws.split();
    let mut out: Vec<String> = vec!["CAP REQ :twitch.tv/tags twitch.tv/commands".into()];
    match &cfg.login {
        Some((login, token)) => {
            out.push(format!("PASS oauth:{}", token.trim_start_matches("oauth:")));
            out.push(format!("NICK {}", login.to_lowercase()));
        }
        None => out.push(format!("NICK {}", anon_nick())),
    }
    for l in out {
        if sink.send(Message::Text(l)).await.is_err() {
            return Exit::Reconnect("запись при входе".into());
        }
    }
    let mut bucket = JoinBucket::twitch();
    let mut join_queue: VecDeque<String> = VecDeque::new();
    let mut next_join: Option<Instant> = None;
    let mut registered = false;
    let mut last_rx = Instant::now();
    let mut ping_sent: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_secs(1));

    loop {
        // Отправить JOIN из очереди, если корзина позволяет.
        if registered && next_join.is_none_or(|t| t <= Instant::now()) {
            next_join = None;
            while let Some(ch) = join_queue.front().cloned() {
                let wait = bucket.take(std::time::Instant::now());
                if wait.is_zero() {
                    join_queue.pop_front();
                    if sink.send(Message::Text(format!("JOIN #{ch}"))).await.is_err() {
                        return Exit::Reconnect("запись JOIN".into());
                    }
                } else {
                    next_join = Some(Instant::now() + wait);
                    break;
                }
            }
        }
        let join_sleep = async {
            match next_join {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            msg = stream.next() => {
                let text = match msg {
                    None => return Exit::Reconnect("сервер закрыл соединение".into()),
                    Some(Err(e)) => return Exit::Reconnect(format!("чтение: {e}")),
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(_))) => return Exit::Reconnect("сервер закрыл соединение".into()),
                    Some(Ok(_)) => continue,
                };
                last_rx = Instant::now();
                ping_sent = None;
                for line in text.split("\r\n").filter(|l| !l.is_empty()) {
                    let Some(m) = parser::parse(line) else { continue };
                    match m.command.as_str() {
                        "PING" => {
                            let arg = m.trailing().unwrap_or("tmi.twitch.tv").to_string();
                            if sink.send(Message::Text(format!("PONG :{arg}"))).await.is_err() {
                                return Exit::Reconnect("запись PONG".into());
                            }
                            continue;
                        }
                        "PONG" => continue,
                        "RECONNECT" => return Exit::Reconnect("сервер попросил переподключиться".into()),
                        "001" => {
                            registered = true;
                            backoff.reset();
                            join_queue = channels.iter().cloned().collect();
                            let _ = events.send(ConnEvent::State(cfg.kind, ConnState::Connected));
                        }
                        "NOTICE" if m.trailing().is_some_and(|t| t.contains("Login authentication failed") || t.contains("Improperly formatted auth")) => {
                            return Exit::AuthFailed;
                        }
                        _ => {}
                    }
                    let _ = events.send(ConnEvent::Line(cfg.kind, m));
                }
            }
            c = cmds.recv() => match c {
                None | Some(ConnCmd::Close) => {
                    let _ = sink.send(Message::Close(None)).await;
                    return Exit::Closed;
                }
                Some(ConnCmd::Raw(l)) => {
                    if sink.send(Message::Text(l)).await.is_err() {
                        return Exit::Reconnect("запись".into());
                    }
                }
                Some(ConnCmd::Join(ch)) => {
                    if channels.insert(ch.clone()) && registered {
                        join_queue.push_back(ch);
                    }
                }
                Some(ConnCmd::Part(ch)) => {
                    channels.remove(&ch);
                    join_queue.retain(|c| *c != ch);
                    if registered && sink.send(Message::Text(format!("PART #{ch}"))).await.is_err() {
                        return Exit::Reconnect("запись PART".into());
                    }
                }
            },
            _ = join_sleep => {}
            _ = tick.tick() => {
                let now = Instant::now();
                match ping_sent {
                    Some(t) if now - t > PONG_TIMEOUT => return Exit::Reconnect("нет ответа на PING".into()),
                    None if now - last_rx > PING_IDLE => {
                        ping_sent = Some(now);
                        if sink.send(Message::Text("PING :slino".into())).await.is_err() {
                            return Exit::Reconnect("запись PING".into());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
