//! ui-bridge на настоящем ядре: фейковый IRC Twitch, вызовы по именам интерфейса и потоки.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_runtime::Builder;
use futures_util::{SinkExt, StreamExt};
use mod_emotes::{Bttv, EmotesModule, Ffz, SevenTv};
use mod_twitch_irc::TwitchIrcModule;
use mod_ui_bridge::{UiBridge, UiHandle};
use mod_user::store::MemoryStore;
use mod_user::{NoValidator, UserModule};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// На JOIN #alpha сервер отвечает одним сообщением.
async fn fake_twitch(listener: TcpListener) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else { return };
        tokio::spawn(async move {
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else { return };
            while let Some(Ok(msg)) = ws.next().await {
                let Message::Text(t) = msg else { continue };
                for line in t.lines() {
                    let reply = if let Some(nick) = line.strip_prefix("NICK ") {
                        format!(":tmi.twitch.tv 001 {nick} :Welcome")
                    } else if line == "JOIN #alpha" {
                        "@room-id=1;user-id=11;display-name=Alice;color=#0000FF;id=a1;tmi-sent-ts=1700000000000 :alice!alice@alice.tmi.twitch.tv PRIVMSG #alpha :привет из окна".into()
                    } else {
                        continue;
                    };
                    if ws.send(Message::Text(reply)).await.is_err() {
                        return;
                    }
                }
            }
        });
    }
}

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn sink(seen: &Seen, name: &'static str) -> mod_ui_bridge::Sink {
    let seen = seen.clone();
    Box::new(move |v| {
        seen.lock().unwrap().push((name.to_string(), v));
        true
    })
}

async fn wait(seen: &Seen, pred: impl Fn(&str, &Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        if let Some((_, v)) = seen.lock().unwrap().iter().find(|(n, v)| pred(n, v)) {
            return v.clone();
        }
        assert!(t.elapsed() < Duration::from_secs(5), "не дождались. Было: {:?}", seen.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn ok(h: &UiHandle, name: &str, args: Value) -> Value {
    h.call(name, args).await.unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ui_bridge_on_real_core() {
    let started = Instant::now();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(fake_twitch(listener));
    let dir = std::env::temp_dir().join(format!("slino-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let (ui, h) = UiBridge::new();
    let dead = "http://127.0.0.1:9".to_string();
    let rt = Builder::new(dir.clone())
        .module(UserModule { validator: Arc::new(NoValidator), store: Some(Arc::new(MemoryStore::default())) })
        .module(TwitchIrcModule { url })
        .module(EmotesModule::with(vec![Arc::new(SevenTv { api: dead.clone() }), Arc::new(Bttv { api: dead.clone() }), Arc::new(Ffz { api: dead })]))
        .module(mod_chat_pipeline::ChatPipelineModule)
        .module(ui)
        .start()
        .unwrap();

    let seen: Seen = Arc::default();
    for s in ["chat", "profiles.changed", "settings.changed", "irc.connection", "notify.event"] {
        h.on(s, sink(&seen, s)).unwrap();
    }
    h.on("nope", sink(&seen, "nope")).unwrap();
    wait(&seen, |n, v| n == "nope" && v["error"].is_string()).await;
    assert!(!seen.lock().unwrap().iter().any(|(n, _)| n == "notify.event"), "запасной поток не должен давать ошибку");

    // Профили и настройки: обычные ответы и {Ok}|{Err}, как их ждёт макет.
    let profiles = ok(&h, "profiles.list", json!({})).await;
    let active = ok(&h, "profiles.active", json!({})).await["name"].as_str().unwrap().to_string();
    assert!(profiles.as_array().unwrap().iter().any(|p| p["name"] == active.as_str()));
    let s = ok(&h, "settings.set", json!({ "key": "timestamps", "value": "false" })).await;
    assert_eq!(s["Ok"]["timestamps"], false);
    wait(&seen, |n, v| n == "settings.changed" && v["timestamps"] == false).await;
    let bad = ok(&h, "profiles.set", json!({ "key": "highlights", "value": r#"[{"pattern":"x","color":"red"}]"# })).await;
    assert!(bad["Err"].as_str().unwrap().contains("#rrggbb"), "{bad}");
    assert!(ok(&h, "settings.schema", json!({})).await["sections"].as_array().unwrap().len() > 3);

    // Канал: добавление в активный профиль → JOIN → сообщение в потоке chat и в истории.
    let info = ok(&h, "profiles.channels.add", json!({ "profile": active, "channel": "#Alpha", "index": null })).await;
    assert_eq!(info["login"], "alpha");
    wait(&seen, |n, v| n == "profiles.changed" && v["channels"] == json!(["alpha"])).await;
    let msg = wait(&seen, |n, v| n == "chat" && v["type"] == "message").await;
    assert_eq!(msg["channel"], "alpha");
    let hist = ok(&h, "chat.history", json!({ "channel": "alpha", "limit": 10 })).await;
    assert_eq!(hist[0]["type"], "message");
    wait(&seen, |n, v| n == "irc.connection" && v["state"] == "connected").await;

    ok(&h, "profiles.channels.add", json!({ "profile": active, "channel": "beta", "index": 0 })).await;
    ok(&h, "profiles.channels.move", json!({ "profile": active, "channel": "beta", "to": 5 })).await;
    wait(&seen, |n, v| n == "profiles.changed" && v["channels"] == json!(["alpha", "beta"])).await;
    ok(&h, "profiles.channels.remove", json!({ "profile": active, "channel": "beta" })).await;
    let err = h.call("profiles.channels.add", json!({ "profile": "чужой", "channel": "x" })).await.unwrap_err();
    assert!(err.contains("активного"), "{err}");

    // Анонимный режим: флаг в профиле, привязка аккаунта не трогается.
    let r = ok(&h, "profiles.set_anonymous", json!({ "profile": active, "on": true })).await;
    assert!(r.get("Ok").is_some(), "{r}");
    wait(&seen, |n, v| n == "profiles.changed" && v["anonymous"] == true).await;

    // Заглушки и ошибки.
    assert_eq!(ok(&h, "emotes.list", json!({ "channel": "alpha" })).await, json!([]));
    assert!(ok(&h, "pins.get", json!({ "channel": "alpha" })).await.is_null());
    assert!(h.call("users.card", json!({})).await.unwrap_err().contains("пока нет"));
    assert!(h.call("нет.такого", json!({})).await.is_err());
    assert!(h.call("chat.history", json!({ "channel": 1 })).await.unwrap_err().contains("аргументы"));

    // Проверочная часть: фактические связи моста укладываются в его шапку.
    let problems = core_api::bus::Kernel::report_json(&*rt)["problems"].to_string();
    assert!(!problems.contains("ui-bridge"), "{problems}");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// Каждый запрос и поток из макета (ui/src/core/bridge.ts) мост знает: настоящий, заглушка или «пока нет».
#[test]
fn every_ui_request_is_known() {
    let ts = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/core/bridge.ts")).unwrap();
    let block = |start: &str| -> Vec<String> {
        let body = &ts[ts.find(start).unwrap()..];
        let body = &body[..body.find("\n};").unwrap()];
        body.lines()
            .filter_map(|l| {
                let l = l.trim();
                let name = l
                    .strip_prefix('"')
                    .and_then(|r| r.split('"').next())
                    .or_else(|| l.split(':').next().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric())))?;
                (l.contains(':') && !l.starts_with("//")).then(|| name.to_string())
            })
            .collect()
    };
    let requests = block("export type Requests");
    let streams = block("export type Streams");
    assert!(requests.len() > 20 && streams.len() >= 5, "{requests:?} {streams:?}");
    let known: Vec<&str> = mod_ui_bridge::IMPLEMENTED.iter().chain(mod_ui_bridge::STUBBED).chain(mod_ui_bridge::NOT_YET).copied().collect();
    let missing: Vec<_> = requests.iter().filter(|r| !known.contains(&r.as_str())).collect();
    assert!(missing.is_empty(), "мост не знает запросы макета: {missing:?}");
    let missing: Vec<_> = streams.iter().filter(|s| !mod_ui_bridge::STREAMS.contains(&s.as_str()) && !mod_ui_bridge::RESERVED.contains(&s.as_str())).collect();
    assert!(missing.is_empty(), "мост не знает потоки макета: {missing:?}");
}
