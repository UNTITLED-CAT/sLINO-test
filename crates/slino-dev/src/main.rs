//! Стенд проверки окна sLINO без Windows: настоящее ядро (все модули + ui-bridge), фейковые Twitch IRC,
//! Helix (бейджи) и BTTV (эмоуты). Интерфейс открывается в браузере, а вызовы Tauri подменяет
//! `ui/dev/shim.js`, который ходит сюда по WebSocket.
//!
//! Запуск: `cargo run -p slino-dev -- [порт]` (по умолчанию 8790). Протокол:
//! `{"id":1,"call":"profiles.list","args":{}}` → `{"id":1,"ok":…}` или `{"id":1,"err":"…"}`;
//! `{"sub":"chat","cb":7}` → далее `{"cb":7,"message":…}`.
//! Аккаунт `bobr` (токен фейковый) и каналы `alpha`, `beta`, `gamma` создаются при старте.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mod_emotes::{Bttv, EmotesModule, Ffz, SevenTv};
use mod_twitch_irc::TwitchIrcModule;
use mod_ui_bridge::{UiBridge, UiHandle};
use mod_user::store::MemoryStore;
use mod_user::{NoValidator, UserModule};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc};
use tokio_tungstenite::tungstenite::Message;

const CHANNELS: [(&str, &str); 3] = [("alpha", "101"), ("beta", "102"), ("gamma", "103")];

fn room_of(ch: &str) -> &'static str {
    CHANNELS.iter().find(|(c, _)| *c == ch).map(|(_, r)| *r).unwrap_or("199")
}

static MSG_ID: AtomicU64 = AtomicU64::new(1);

fn privmsg(ch: &str, login: &str, color: &str, badges: &str, text: &str) -> String {
    let id = MSG_ID.fetch_add(1, Ordering::Relaxed);
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let name = {
        let mut c = login.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    format!(
        "@badges={badges};color={color};display-name={name};id=m{id};room-id={};tmi-sent-ts={ts};user-id=u{login} :{login}!{login}@{login}.tmi.twitch.tv PRIVMSG #{ch} :{text}",
        room_of(ch)
    )
}

/// Фейковый Twitch IRC: каждому JOIN — ROOMSTATE; в каналах идёт «живой» чат; свои сообщения приходят эхом.
async fn fake_twitch(listener: TcpListener, live: broadcast::Sender<String>) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else { return };
        let live = live.clone();
        tokio::spawn(async move {
            let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else { return };
            let (mut tx, mut rx) = ws.split();
            let mut sub = live.subscribe();
            let mut joined: Vec<String> = Vec::new();
            let mut nick = String::new();
            loop {
                tokio::select! {
                    msg = rx.next() => {
                        let Some(Ok(Message::Text(t))) = msg else { return };
                        for line in t.lines() {
                            let mut out = Vec::new();
                            if let Some(n) = line.strip_prefix("NICK ") {
                                nick = n.to_string();
                                out.push(format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!"));
                            } else if let Some(ch) = line.strip_prefix("JOIN #") {
                                for ch in ch.split(",#") {
                                    joined.push(ch.to_string());
                                    out.push(format!(":{nick}!{nick}@{nick}.tmi.twitch.tv JOIN #{ch}"));
                                    out.push(format!("@emote-only=0;followers-only=-1;r9k=0;room-id={};slow=0;subs-only=0 :tmi.twitch.tv ROOMSTATE #{ch}", room_of(ch)));
                                    if !nick.starts_with("justinfan") {
                                        out.push(format!("@badges=moderator/1;color=#FF7F50;display-name=Bobr;mod=1 :tmi.twitch.tv USERSTATE #{ch}"));
                                    }
                                }
                            } else if let Some(ch) = line.strip_prefix("PART #") {
                                joined.retain(|c| c != ch);
                            } else if line.starts_with("PRIVMSG #") || line.starts_with("@reply-parent-msg-id") {
                                // эхо своего сообщения в читающие соединения
                                let body = line.splitn(2, "PRIVMSG #").nth(1).unwrap_or("");
                                if let Some((ch, text)) = body.split_once(" :") {
                                    let _ = live.send(privmsg(ch, "bobr", "#FF7F50", "moderator/1", text));
                                }
                            } else if line.starts_with("PING") {
                                out.push("PONG :tmi.twitch.tv".into());
                            }
                            for o in out {
                                if tx.send(Message::Text(o)).await.is_err() { return; }
                            }
                        }
                    }
                    line = sub.recv() => {
                        let Ok(line) = line else { continue };
                        let ch = line.split(" PRIVMSG #").nth(1).and_then(|r| r.split(' ').next()).unwrap_or("");
                        if nick.starts_with("justinfan") && joined.iter().any(|j| j == ch) && tx.send(Message::Text(line)).await.is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
}

/// Живой чат: реплики по кругу, иногда упоминание @bobr и слово «бобр» (под хайлайт).
async fn chatter(live: broadcast::Sender<String>, period: Duration) {
    let users = [
        ("alice", "#1E90FF", "subscriber/12"),
        ("carl", "", ""),
        ("dora", "#9ACD32", "vip/1"),
        ("eve", "#FF69B4", "subscriber/3,premium/1"),
        ("mod_max", "#00FF7F", "moderator/1"),
    ];
    let lines = [
        "всем привет",
        "catJAM catJAM",
        "кто-нибудь видел вчерашний стрим?",
        "Kappa",
        "@bobr глянь сюда",
        "lol",
        "бобр опять тут",
        "ссылка: chatterino.com",
        "длинное сообщение, чтобы проверить перенос строк в ленте и как выглядит текст, который не помещается в одну строку окна",
    ];
    let mut i = 0usize;
    loop {
        tokio::time::sleep(period).await;
        let (login, color, badges) = users[i % users.len()];
        let ch = CHANNELS[(i / 2) % CHANNELS.len()].0;
        let text = lines[(i * 7) % lines.len()];
        let mut line = privmsg(ch, login, color, badges, text);
        if text == "Kappa" {
            line = line.replacen("@badges=", "@emotes=25:0-4;badges=", 1);
        }
        let _ = live.send(line);
        i += 1;
    }
}

/// Фейковый HTTP: Helix (бейджи) и BTTV (эмоут catJAM).
async fn fake_http(listener: TcpListener) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let svg = |c: &str| {
        format!("data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='18'%20height='18'%3E%3Crect%20width='18'%20height='18'%20rx='3'%20fill='%23{c}'/%3E%3C/svg%3E")
    };
    let global = json!({"data": [
        {"set_id": "moderator", "versions": [{"id": "1", "title": "Moderator", "image_url_1x": svg("00ad03"), "image_url_2x": svg("00ad03")}]},
        {"set_id": "vip", "versions": [{"id": "1", "title": "VIP", "image_url_1x": svg("e005b9"), "image_url_2x": svg("e005b9")}]},
        {"set_id": "premium", "versions": [{"id": "1", "title": "Prime Gaming", "image_url_1x": svg("0aa0ff"), "image_url_2x": svg("0aa0ff")}]},
        {"set_id": "subscriber", "versions": [{"id": "3", "title": "Subscriber", "image_url_1x": svg("8205b4"), "image_url_2x": svg("8205b4")}]}
    ]})
    .to_string();
    let room = json!({"data": [{"set_id": "subscriber", "versions": [
        {"id": "3", "title": "3-Month Subscriber", "image_url_1x": svg("b44be1"), "image_url_2x": svg("b44be1")},
        {"id": "12", "title": "1-Year Subscriber", "image_url_1x": svg("ffb000"), "image_url_2x": svg("ffb000")}]}]})
    .to_string();
    loop {
        let Ok((mut tcp, _)) = listener.accept().await else { return };
        let (global, room) = (global.clone(), room.clone());
        tokio::spawn(async move {
            // читаем запрос целиком (POST загрузки файла приходит несколькими кусками)
            let mut buf = vec![0u8; 1 << 16];
            let mut got = Vec::new();
            loop {
                let n = tcp.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(h) = text.find("\r\n\r\n") {
                    let len = text[..h]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    if got.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            let req = String::from_utf8_lossy(&got).to_string();
            let path = req.split(' ').nth(1).unwrap_or("");
            let mut ctype = "application/json";
            let (status, body) = if path == "/page" {
                // страница для предпросмотра ссылок
                ctype = "text/html; charset=utf-8";
                ("200 OK", r#"<html><head><title>Стенд sLINO</title><meta property="og:title" content="Страница стенда sLINO"><meta property="og:description" content="Так выглядит предпросмотр ссылки: заголовок, описание и картинка."><meta property="og:image" content="/pic.svg"><meta property="og:site_name" content="slino-dev"></head><body>стенд</body></html>"#.to_string())
            } else if path == "/pic.svg" {
                ctype = "image/svg+xml";
                ("200 OK", r##"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120"><rect width="240" height="120" rx="12" fill="#2f6fae"/><text x="120" y="68" font-size="22" text-anchor="middle" fill="#fff">sLINO</text></svg>"##.to_string())
            } else if path == "/upload" {
                // загрузчик файлов: отвечает как imgur-подобные сайты
                let name = req.split("filename=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("file").to_string();
                ("200 OK", json!({ "data": { "link": format!("https://files.example/{name}"), "deletehash": "del-1" } }).to_string())
            } else if path == "/helix/chat/badges/global" {
                ("200 OK", global)
            } else if path.starts_with("/helix/chat/badges?broadcaster_id=") {
                ("200 OK", room)
            } else if path.starts_with("/helix/streams?") {
                ("200 OK", r#"{"data":[{"user_login":"alpha","user_name":"Alpha","game_name":"Just Chatting","title":"Вечерний стрим: отвечаем на вопросы","viewer_count":1234,"started_at":"2026-12-09T12:00:00Z","language":"ru","tags":["Русский","Общение"]},{"user_login":"gamma","user_name":"Gamma","game_name":"Chess","title":"Турнир по шахматам","viewer_count":87,"started_at":"2026-12-09T14:30:00Z","language":"ru","tags":[]}]}"#.to_string())
            } else if path.starts_with("/helix/users?login=") {
                let login = path.trim_start_matches("/helix/users?login=").to_string();
                (
                    if login.is_empty() { "404 Not Found" } else { "200 OK" },
                    format!(
                        r#"{{"data":[{{"id":"u{login}","login":"{login}","display_name":"{login}","profile_image_url":"","created_at":"2019-05-04T12:00:00Z"}}]}}"#
                    ),
                )
            } else if path.starts_with("/helix/search/channels?") {
                ("200 OK", r#"{"data":[{"broadcaster_login":"delta","display_name":"Delta","is_live":true,"game_name":"Art"},{"broadcaster_login":"deltarune_fan","display_name":"DeltaruneFan","is_live":false,"game_name":""}]}"#.to_string())
            } else if path.starts_with("/helix/moderation/") {
                ("200 OK", "{}".to_string())
            } else if let Some(rest) = path.strip_prefix("/recent/recent-messages/") {
                let ch = rest.split('?').next().unwrap_or("");
                let t0 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 - 600_000;
                let lines: Vec<String> = ["доброе утро", "кто тут был вчера?", "это сообщение из истории"]
                    .iter()
                    .enumerate()
                    .map(|(i, t)| format!("@historical=1;id=hist-{ch}-{i};tmi-sent-ts={};display-name=Old{i};color=#888888 :old{i}!old{i}@old{i}.tmi.twitch.tv PRIVMSG #{ch} :{t}", t0 + i as i64 * 60_000))
                    .collect();
                ("200 OK", serde_json::json!({ "messages": lines, "error": null }).to_string())
            } else if path.starts_with("/bttv/users/twitch/") {
                ("200 OK", r#"{"channelEmotes":[{"id":"5f1b0186cf6d2144653d2970","code":"catJAM"}],"sharedEmotes":[]}"#.to_string())
            } else {
                ("404 Not Found", "{}".to_string())
            };
            let resp = format!("HTTP/1.1 {status}\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = tcp.write_all(resp.as_bytes()).await;
        });
    }
}

/// Мост браузера: WebSocket ↔ UiHandle.
async fn serve_ui(listener: TcpListener, h: UiHandle) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else { return };
        let h = h.clone();
        tokio::spawn(async move {
            let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else { return };
            let (mut tx, mut rx) = ws.split();
            let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Value>();
            let writer = tokio::spawn(async move {
                while let Some(v) = out_rx.recv().await {
                    if tx.send(Message::Text(v.to_string())).await.is_err() {
                        break;
                    }
                }
            });
            while let Some(Ok(Message::Text(t))) = rx.next().await {
                let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                if let Some(name) = v["call"].as_str() {
                    let (h, out, id, name, args) = (h.clone(), out_tx.clone(), v["id"].clone(), name.to_string(), v["args"].clone());
                    tokio::spawn(async move {
                        let r = match h.call(&name, args).await {
                            Ok(ok) => json!({ "id": id, "ok": ok }),
                            Err(err) => json!({ "id": id, "err": err }),
                        };
                        let _ = out.send(r);
                    });
                } else if let Some(name) = v["sub"].as_str() {
                    let (out, cb) = (out_tx.clone(), v["cb"].clone());
                    let _ = h.on(name, Box::new(move |m| out.send(json!({ "cb": cb, "message": m })).is_ok()));
                }
            }
            writer.abort();
        });
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(8790);
    let period = Duration::from_millis(std::env::var("SLINO_DEV_PERIOD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500));
    let irc = TcpListener::bind("127.0.0.1:0").await?;
    let irc_url = format!("ws://{}", irc.local_addr()?);
    let http = TcpListener::bind("127.0.0.1:0").await?;
    let http_url = format!("http://{}", http.local_addr()?);
    let (live, _) = broadcast::channel(256);
    tokio::spawn(fake_twitch(irc, live.clone()));
    tokio::spawn(fake_http(http));
    tokio::spawn(chatter(live.clone(), period));

    let dir = std::env::temp_dir().join(format!("slino-dev-{port}"));
    let _ = std::fs::remove_dir_all(&dir);
    let (ui, h) = UiBridge::new();
    let deps = slino_cli::Deps {
        user: UserModule { validator: Arc::new(NoValidator), store: Some(Arc::new(MemoryStore::default())) },
        irc: TwitchIrcModule { url: irc_url, recent: Some(format!("{http_url}/recent")) },
        emotes: EmotesModule::with(vec![
            Arc::new(SevenTv { api: format!("{http_url}/7tv") }),
            Arc::new(Bttv { api: format!("{http_url}/bttv") }),
            Arc::new(Ffz { api: format!("{http_url}/ffz") }),
        ]),
        api: mod_twitch_api::TwitchApiModule::with(format!("{http_url}/helix")),
        input: mod_input::InputModule { allow_local: true },
    };
    let _rt = slino_cli::builder(&dir, deps)?.module(ui).start()?;

    // Аккаунт и каналы, как у живого пользователя.
    // SLINO_DEV_FRESH=1 — первый запуск: без аккаунта, каналов и правил
    if std::env::var("SLINO_DEV_FRESH").is_ok() {
        let ui_listener = TcpListener::bind(("127.0.0.1", port)).await?;
        println!("slino-dev (чистый): ws://127.0.0.1:{port}");
        serve_ui(ui_listener, h).await;
        return Ok(());
    }
    let active = h.call("profiles.active", json!({})).await.map_err(anyhow::Error::msg)?["name"].as_str().unwrap_or("default").to_string();
    h.call("accounts.add_login_string", json!({ "text": "username=bobr;user_id=777;client_id=dev;oauth_token=devtoken" })).await.map_err(anyhow::Error::msg)?;
    h.call("profiles.set_account", json!({ "profile": active, "account": "777" })).await.map_err(anyhow::Error::msg)?;
    h.call("profiles.set", json!({ "key": "highlights", "value": r##"[{"pattern":"бобр","color":"#7f3f49","alert":true}]"## }))
        .await
        .map_err(anyhow::Error::msg)?;
    for (ch, _) in CHANNELS {
        h.call("profiles.channels.add", json!({ "profile": active, "channel": ch, "index": null })).await.map_err(anyhow::Error::msg)?;
    }
    let rules = r##"[{"name":"вопрос в чате","channels":[],"when":{"text_contains":"?"},"signal":"activity","enabled":true,"cooldown_seconds":30}]"##;
    h.call("profiles.set", json!({ "key": "watch_rules", "value": rules })).await.map_err(anyhow::Error::msg)?;
    h.call("channels.update", json!({ "channel": "gamma", "patch": { "watched": true } })).await.map_err(anyhow::Error::msg)?;
    h.call("profiles.create", json!({ "name": "второй" })).await.map_err(anyhow::Error::msg)?;
    // своя команда и загрузчик файлов на фейковый сайт
    let cmds = r##"[{"trigger":"/hi","text":"привет, {1}! это {me} в {channel}","enabled":true}]"##;
    h.call("profiles.set", json!({ "key": "commands", "value": cmds })).await.map_err(anyhow::Error::msg)?;
    for (k, v) in [("uploader_url", format!("{http_url}/upload")), ("uploader_link", "{data.link}".into()), ("uploader_delete_link", "https://files.example/delete/{data.deletehash}".into())] {
        h.call("settings.set", json!({ "key": k, "value": v })).await.map_err(anyhow::Error::msg)?;
    }
    println!("slino-dev: страница для предпросмотра ссылок: {http_url}/page");

    let ui_listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!("slino-dev: ядро готово, интерфейс: ws://127.0.0.1:{port}, данные: {}", dir.display());
    serve_ui(ui_listener, h).await;
    Ok(())
}
