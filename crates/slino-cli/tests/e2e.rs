//! Сквозной тест: фейковый IRC-сервер Twitch + всё ядро + мост консоли.
//! Проверяет экран входа, вход из буфера, несколько чатов, эмоуты/ссылки OSC 8,
//! хайлайт упоминания, смену профиля (каналы реально выходят) и отчёт проверочной части.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
const HELIX: &str = "http://127.0.0.1:9";
use mod_emotes::{Bttv, EmotesModule, Ffz, SevenTv};
use mod_twitch_irc::TwitchIrcModule;
use mod_user::store::MemoryStore;
use mod_user::{NoValidator, UserModule};
use slino_cli::bridge::{CliBridge, Clipboard, Options, Printer};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Captured(Mutex<Vec<String>>);
impl Printer for Captured {
    fn out(&self, line: &str) {
        self.0.lock().unwrap().push(line.to_string());
    }
    fn note(&self, line: &str) {
        self.0.lock().unwrap().push(line.to_string());
    }
}

struct FakeClipboard;
impl Clipboard for FakeClipboard {
    fn take_text(&self) -> Result<String, String> {
        Ok("username=bobr;user_id=777;client_id=cid;oauth_token=secret123".into())
    }
}

async fn wait_for(out: &Captured, needle: &str) -> String {
    let t = Instant::now();
    loop {
        if let Some(l) = out.0.lock().unwrap().iter().find(|l| l.contains(needle)) {
            return l.clone();
        }
        if t.elapsed() > Duration::from_secs(5) {
            panic!("не дождались «{needle}». Вывод:\n{}", out.0.lock().unwrap().join("\n"));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Фейковый BTTV: канал room 1 отдаёт эмоут catJAM, всё остальное — 404 (пустой набор).
async fn fake_bttv(listener: TcpListener) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    loop {
        let Ok((mut tcp, _)) = listener.accept().await else {
            return;
        };
        tokio::spawn(async move {
            let mut buf = vec![0u8; 4096];
            let n = tcp.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let (status, body) = if req.starts_with("GET /users/twitch/1 ") {
                ("200 OK", r#"{"channelEmotes":[{"id":"bt1","code":"catJAM"}],"sharedEmotes":[]}"#)
            } else {
                ("404 Not Found", "{}")
            };
            let resp = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = tcp.write_all(resp.as_bytes()).await;
        });
    }
}

/// Сервер: каждому соединению шлёт 001, на JOIN — заготовленные сообщения. Пишет все строки в журнал.
async fn fake_twitch(listener: TcpListener, log: Arc<Mutex<Vec<String>>>) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            return;
        };
        let log = log.clone();
        tokio::spawn(async move {
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
                return;
            };
            while let Some(Ok(msg)) = ws.next().await {
                let Message::Text(t) = msg else { continue };
                for line in t.lines() {
                    log.lock().unwrap().push(line.to_string());
                    let reply = if line.starts_with("NICK ") {
                        let nick = line.trim_start_matches("NICK ").to_string();
                        format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!")
                    } else if line == "JOIN #alpha" {
                        "@room-id=1 :tmi.twitch.tv ROOMSTATE #alpha\r\n@room-id=1;user-id=11;display-name=Alice;color=#0000FF;emotes=25:0-4;id=a1;tmi-sent-ts=1700000000000 :alice!alice@alice.tmi.twitch.tv PRIVMSG #alpha :Kappa look chatterino.com/x".into()
                    } else if line == "JOIN #beta" {
                        "@room-id=2;user-id=12;display-name=Carl;color=;id=b1;tmi-sent-ts=1700000001000 :carl!carl@carl.tmi.twitch.tv PRIVMSG #beta :hey @bobr"
                            .into()
                    } else {
                        continue;
                    };
                    let alpha = line == "JOIN #alpha";
                    if ws.send(Message::Text(reply)).await.is_err() {
                        return;
                    }
                    if alpha {
                        // Второе сообщение позже: к этому времени набор BTTV канала уже загружен.
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let m = "@room-id=1;user-id=11;display-name=Alice;color=#0000FF;id=a2;tmi-sent-ts=1700000002000 :alice!alice@alice.tmi.twitch.tv PRIVMSG #alpha :party catJAM";
                        if ws.send(Message::Text(m.into())).await.is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_end_to_end() {
    let started = Instant::now();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    tokio::spawn(fake_twitch(listener, log.clone()));
    let bttv_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bttv_url = format!("http://{}", bttv_listener.local_addr().unwrap());
    tokio::spawn(fake_bttv(bttv_listener));

    let dir = std::env::temp_dir().join(format!("slino-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = Arc::new(Captured::default());
    let (tx, rx) = mpsc::unbounded_channel();
    let (quit_tx, quit_rx) = tokio::sync::oneshot::channel();
    let bridge = CliBridge {
        input: rx,
        printer: out.clone(),
        opts: Options { json: false, color: Some(false), links: Some(true), login_screen: true },
        quit: Some(quit_tx),
        clipboard: Arc::new(FakeClipboard),
    };
    let tokens = Arc::new(MemoryStore::default());
    let deps = slino_cli::Deps {
        user: UserModule { validator: Arc::new(NoValidator), store: Some(tokens.clone()) },
        irc: TwitchIrcModule { url, recent: None },
        emotes: EmotesModule::with(vec![
            Arc::new(SevenTv { api: "http://127.0.0.1:9".into() }),
            Arc::new(Bttv { api: bttv_url }),
            Arc::new(Ffz { api: "http://127.0.0.1:9".into() }),
        ]),
        api: mod_twitch_api::TwitchApiModule::with(HELIX),
        input: mod_input::InputModule { allow_local: true },
    };
    let rt = slino_cli::build_with(&dir, deps, Some(bridge)).unwrap();

    // 1. Экран входа при старте без аккаунта; Enter берёт строку из буфера.
    wait_for(&out, "Вход не выполнен").await;
    tx.send(String::new()).unwrap();
    wait_for(&out, "Вход выполнен: bobr").await;
    wait_for(&out, "Отправка: подключено как bobr").await;
    assert!(log.lock().unwrap().iter().any(|l| l == "PASS oauth:secret123"));
    assert!(!out.0.lock().unwrap().iter().any(|l| l.contains("secret123")), "токен попал в вывод");

    // 2. Два чата: активный — последний добавленный (beta); упоминание подсвечено.
    tx.send("/join alpha beta".into()).unwrap();
    let mention = wait_for(&out, "hey @bobr").await;
    assert!(mention.starts_with("▌ "), "нет полосы хайлайта: {mention}");
    // alpha в фоне: в /list видно непрочитанное
    tokio::time::sleep(Duration::from_millis(200)).await;
    tx.send("/list".into()).unwrap();
    wait_for(&out, "1. #alpha  непрочитано: 2").await;

    // 3. Переключение: история alpha с кликабельным эмоутом, ником и ссылкой.
    tx.send("/c alpha".into()).unwrap();
    let line = wait_for(&out, "look").await;
    assert!(line.contains("\x1b]8;;https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/3.0\x1b\\Kappa\x1b]8;;\x1b\\"), "{line:?}");
    assert!(line.contains("\x1b]8;;https://twitch.tv/alice\x1b\\Alice"), "{line:?}");
    assert!(line.contains("\x1b]8;;https://chatterino.com/x\x1b\\chatterino.com/x"), "{line:?}");

    // 4. Отправка в активный чат уходит в соединение записи.
    tx.send("привет".into()).unwrap();
    let t = Instant::now();
    while !log.lock().unwrap().iter().any(|l| l == "PRIVMSG #alpha :привет") {
        assert!(t.elapsed() < Duration::from_secs(5), "PRIVMSG не дошёл: {:?}", log.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // 4б. Эмоут BTTV канала: провайдер подключён без правки конвейера, ссылка на страницу эмоута.
    let line = wait_for(&out, "party").await;
    assert!(line.contains("\x1b]8;;https://betterttv.com/emotes/bt1\x1b\\catJAM\x1b]8;;\x1b\\"), "{line:?}");

    // 5. Новый профиль: каналы прошлого реально закрываются (PART), аккаунт свой (аноним).
    tx.send("/profile new second".into()).unwrap();
    wait_for(&out, "Профиль «second» создан").await;
    tx.send("/profile use second".into()).unwrap();
    wait_for(&out, "В профиле нет каналов").await;
    let t = Instant::now();
    loop {
        let l = log.lock().unwrap().clone();
        if l.contains(&"PART #alpha".to_string()) && l.contains(&"PART #beta".to_string()) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "нет PART: {l:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 5б. Удаление аккаунта: токен стёрт, профиль default отвязан и при возврате читает анонимно.
    use mod_user::store::TokenStore;
    assert!(tokens.get("777").unwrap().is_some());
    tx.send("/account del @Bobr".into()).unwrap();
    wait_for(&out, "Аккаунт bobr удалён, токен стёрт из хранилища. Профили без аккаунта (читают анонимно): default.").await;
    assert!(tokens.get("777").unwrap().is_none());
    tx.send("/accounts".into()).unwrap();
    wait_for(&out, "Аккаунтов нет").await;
    tx.send("/profile use default".into()).unwrap();
    wait_for(&out, "Профиль «default» — аноним (только чтение)").await;

    // 6. Отчёт проверочной части: нет необъявленных связей и нарушений шапок.
    tx.send(format!("/inspect {}", dir.join("r.json").display())).unwrap();
    wait_for(&out, "Полный отчёт").await;
    let report: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("r.json")).unwrap()).unwrap();
    let errors: Vec<_> = report["problems"].as_array().unwrap().iter().filter(|p| p["severity"] == "error").collect();
    assert!(errors.is_empty(), "ошибки проверки: {errors:#?}");
    assert!(report["metrics"]["metrics.chat-pipeline"]["processed"].as_u64().unwrap() >= 1);
    let _ = core_api::bus::Kernel::report_json(&*rt);

    // 7. Журнал в файл: есть запуск модулей и соединения, нет токена.
    let log = std::fs::read_to_string(dir.join("logs").join("slino.log")).unwrap();
    assert!(log.contains("модуль user запущен"), "{log}");
    assert!(log.contains("соединение Write"), "{log}");
    assert!(!log.contains("secret123"), "токен попал в журнал");

    tx.send("/quit".into()).unwrap();
    tokio::time::timeout(Duration::from_secs(2), quit_rx).await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(started.elapsed() < Duration::from_secs(10), "тест дольше 10 с: {:?}", started.elapsed());
}
