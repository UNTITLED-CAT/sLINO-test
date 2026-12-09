use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mod_twitch_irc::conn::{self, ConnCmd, ConnConfig, ConnEvent, ConnKind, ConnState};
use mod_twitch_irc::parser;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// 127 строк IRC из снапшотов Leafyrino разбираются, канал/автор/id совпадают.
#[test]
fn leafyrino_snapshots_parse() {
    let data: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/leafyrino_irc.json")).unwrap();
    let cases = data.as_array().unwrap();
    assert_eq!(cases.len(), 127);
    let mut checked = 0;
    for c in cases {
        let input = c["input"].as_str().unwrap();
        let m = parser::parse(input).unwrap_or_else(|| panic!("не разобрано: {}", c["name"]));
        assert!(!m.command.is_empty());
        if m.command != "PRIVMSG" || c["expect"].is_null() {
            continue;
        }
        let e = &c["expect"];
        assert_eq!(m.channel(), e["channelName"].as_str(), "{}", c["name"]);
        let id = e["id"].as_str().unwrap_or("");
        if !id.is_empty() {
            assert_eq!(m.tag("id"), Some(id), "{}", c["name"]);
        }
        let login = e["loginName"].as_str().unwrap_or("");
        if !login.is_empty() {
            assert_eq!(m.nick(), Some(login), "{}", c["name"]);
        }
        checked += 1;
    }
    assert!(checked >= 80, "проверено {checked}");
}

async fn next_text<S>(ws: &mut tokio_tungstenite::WebSocketStream<S>) -> String
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(3), ws.next()).await.expect("таймаут сервера").unwrap().unwrap() {
            Message::Text(t) => return t,
            _ => continue,
        }
    }
}

async fn next_event(rx: &mut mpsc::UnboundedReceiver<ConnEvent>) -> ConnEvent {
    tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.expect("таймаут клиента").unwrap()
}

/// Вход, JOIN после 001, доставка PRIVMSG, ответ на PING, закрытие.
#[tokio::test]
async fn handshake_join_ping() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        assert_eq!(next_text(&mut ws).await, "CAP REQ :twitch.tv/tags twitch.tv/commands");
        let nick = next_text(&mut ws).await;
        assert!(nick.starts_with("NICK justinfan"), "{nick}");
        ws.send(Message::Text(":tmi.twitch.tv 001 justinfan123 :Welcome, GLHF!".into())).await.unwrap();
        assert_eq!(next_text(&mut ws).await, "JOIN #forsen");
        ws.send(Message::Text("@id=1;display-name=Bob :bob!bob@bob.tmi.twitch.tv PRIVMSG #forsen :hi\r\nPING :tmi.twitch.tv".into())).await.unwrap();
        assert_eq!(next_text(&mut ws).await, "PONG :tmi.twitch.tv");
        assert_eq!(next_text(&mut ws).await, "JOIN #xqc");
        assert_eq!(next_text(&mut ws).await, "PART #forsen");
    });
    let (tx, mut rx) = mpsc::unbounded_channel();
    let cmd = conn::spawn(ConnConfig { url, kind: ConnKind::Read, login: None, channels: vec!["forsen".into()] }, tx);
    assert!(matches!(next_event(&mut rx).await, ConnEvent::State(_, ConnState::Connecting)));
    // 001 приходит строкой и состоянием
    let mut got_connected = false;
    let mut got_privmsg = false;
    while !(got_connected && got_privmsg) {
        match next_event(&mut rx).await {
            ConnEvent::State(_, ConnState::Connected) => got_connected = true,
            ConnEvent::Line(_, m) if m.command == "PRIVMSG" => {
                assert_eq!(m.trailing(), Some("hi"));
                got_privmsg = true;
            }
            _ => {}
        }
    }
    cmd.send(ConnCmd::Join("xqc".into())).unwrap();
    cmd.send(ConnCmd::Part("forsen".into())).unwrap();
    server.await.unwrap();
    cmd.send(ConnCmd::Close).unwrap();
}

/// Соединение записи шлёт PASS/NICK; отказ в авторизации не переподключается в цикле.
#[tokio::test]
async fn write_login_and_auth_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        next_text(&mut ws).await; // CAP
        assert_eq!(next_text(&mut ws).await, "PASS oauth:tok123");
        assert_eq!(next_text(&mut ws).await, "NICK bob");
        ws.send(Message::Text(":tmi.twitch.tv NOTICE * :Login authentication failed".into())).await.unwrap();
    });
    let (tx, mut rx) = mpsc::unbounded_channel();
    let cmd = conn::spawn(ConnConfig { url, kind: ConnKind::Write, login: Some(("Bob".into(), "oauth:tok123".into())), channels: vec![] }, tx);
    server.await.unwrap();
    loop {
        if let ConnEvent::State(_, s) = next_event(&mut rx).await {
            if s == ConnState::AuthFailed {
                break;
            }
            assert!(!matches!(s, ConnState::Disconnected(_)), "переподключение вместо AuthFailed: {s:?}");
        }
    }
    cmd.send(ConnCmd::Close).unwrap();
    loop {
        if let ConnEvent::State(_, ConnState::Closed) = next_event(&mut rx).await {
            break;
        }
    }
}
