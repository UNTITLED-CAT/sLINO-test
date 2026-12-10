//! Модуль input в настоящем рантайме: фейковый «user + irc + twitch-api» отвечает на его запросы,
//! предпросмотр и загрузка идут на крошечный локальный HTTP-сервер.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_api::{BoxFuture, Ctx, Module};
use mod_input::*;
use mod_twitch_api::{ModAction, Moderate, StreamInfo};
use mod_twitch_irc::SendMessage;
use mod_user::{Account, CustomCommand, Edit, EditProfile, Profile, Settings};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod fake {
    core_api::module! { static MANIFEST = { name: "fake", depends_on: [], emits: ["twitch.stream"], listens: [],
        serves: ["irc.send", "twitch.mod", "profiles.edit"], calls: [], reads: [],
        writes: ["settings", "profiles.active", "accounts.list"], streams: [] } }
}
mod driver {
    core_api::module! { static MANIFEST = { name: "driver", depends_on: ["input"], emits: [], listens: [], serves: [],
        calls: ["input.submit", "input.commands", "input.preview", "input.upload"], reads: [], writes: [], streams: [] } }
}

type Log = Arc<Mutex<Vec<String>>>;

struct Fake(Log, Settings);
impl Module for Fake {
    fn manifest(&self) -> &'static core_api::Manifest {
        &fake::MANIFEST
    }
    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let mut p = Profile::named("main");
            p.account = Some("1".into());
            p.channels = vec!["alpha".into()];
            p.commands = vec![
                CustomCommand { trigger: "/hi".into(), text: "привет, {1}! это {me} в {channel}, {title}".into(), enabled: true },
                CustomCommand { trigger: "/t".into(), text: "/timeout {1} 5m".into(), enabled: true },
            ];
            ctx.write("settings", self.1.clone());
            ctx.write("accounts.list", vec![Account { user_id: "1".into(), login: "bobr".into(), client_id: "c".into() }]);
            ctx.write("profiles.active", p);
            ctx.emit(StreamInfo { channel: "alpha".into(), live: true, title: Some("стрим".into()), started_at: Some(chrono_now() - 3_600_000), ..Default::default() });
            while let Some(env) = ctx.recv().await {
                let env = match env.into_request::<SendMessage>() {
                    Ok((m, r)) => {
                        self.0.lock().unwrap().push(format!("say {} {} {:?}", m.channel, m.text, m.reply_to));
                        r.send(Ok(()));
                        continue;
                    }
                    Err(e) => e,
                };
                let env = match env.into_request::<Moderate>() {
                    Ok((m, r)) => {
                        let a = match m.action {
                            ModAction::Timeout(s) => format!("timeout {s}"),
                            ModAction::Ban => "ban".into(),
                            ModAction::Unban => "unban".into(),
                            ModAction::Delete(id) => format!("delete {id}"),
                        };
                        self.0.lock().unwrap().push(format!("mod {} {} {a}", m.channel, m.login));
                        r.send(Ok(()));
                        continue;
                    }
                    Err(e) => e,
                };
                if let Ok((EditProfile(e), r)) = env.into_request::<EditProfile>() {
                    let s = match e {
                        Edit::Join(c) => format!("join {c}"),
                        Edit::Part(c) => format!("part {c}"),
                        _ => "other".into(),
                    };
                    self.0.lock().unwrap().push(s);
                    r.send(Ok(Profile::default()));
                }
            }
            Ok(())
        })
    }
}

type Job = Box<dyn FnOnce(Ctx) -> BoxFuture<anyhow::Result<()>> + Send>;
struct Driver(Job);
impl Module for Driver {
    fn manifest(&self) -> &'static core_api::Manifest {
        &driver::MANIFEST
    }
    fn run(self: Box<Self>, ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        (self.0)(ctx)
    }
}

fn start(settings: Settings, job: Job) -> (Log, Arc<core_runtime::Runtime>) {
    let log: Log = Arc::default();
    let rt = core_runtime::Builder::new(std::env::temp_dir())
        .module(Fake(log.clone(), settings))
        .module(InputModule { allow_local: true })
        .module(Driver(job))
        .start()
        .unwrap();
    (log, rt)
}

async fn submit(ctx: &Ctx, text: &str) -> Result<Submitted, String> {
    ctx.call(Submit { channel: "#Alpha".into(), text: text.into(), reply_to: None }).await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn submit_commands_placeholders_builtins() {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<Vec<(String, Result<Submitted, String>)>>();
    let job: Job = Box::new(move |ctx| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(100)).await; // StreamInfo дошло до input
            let mut out = Vec::new();
            for t in ["/hi Боб", "/t troll", "просто {channel} {{x}}", "/me машет", "/ban @Troll", "/unban troll", "/join Beta", "/part", "/uptime", "/нет", "/timeout x 3w"] {
                out.push((t.to_string(), submit(&ctx, t).await));
            }
            let help = ctx.call(ListCommands).await?;
            assert!(help.commands.iter().any(|c| c.name == "/hi" && c.custom));
            assert!(help.commands.iter().any(|c| c.name == "/timeout" && !c.custom));
            let _ = done_tx.send(out);
            Ok(())
        })
    });
    let (log, _rt) = start(Settings::default(), job);
    let out = tokio::time::timeout(Duration::from_secs(5), done_rx).await.unwrap().unwrap();
    let res = |t: &str| out.iter().find(|(x, _)| x == t).unwrap().1.clone();
    assert_eq!(res("/hi Боб"), Ok(Submitted::Sent));
    assert!(matches!(res("/t troll"), Ok(Submitted::Done { note }) if note.contains("5 мин")));
    assert!(matches!(res("/uptime"), Ok(Submitted::Local { text }) if text.contains("alpha в эфире")));
    assert!(res("/нет").unwrap_err().contains("неизвестная команда"));
    assert!(res("/timeout x 3w").unwrap_err().contains("не понял время"));
    let log = log.lock().unwrap().clone();
    assert_eq!(
        log,
        vec![
            "say alpha привет, Боб! это bobr в alpha, стрим None",
            "mod alpha troll timeout 300",
            "say alpha просто alpha {x} None",
            "say alpha \u{1}ACTION машет\u{1} None",
            "mod alpha troll ban",
            "mod alpha troll unban",
            "join beta",
            "part alpha",
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn placeholders_can_be_turned_off_for_messages() {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let job: Job = Box::new(move |ctx| {
        Box::pin(async move {
            submit(&ctx, "в {channel}").await.unwrap();
            submit(&ctx, "/hi x").await.unwrap(); // в своих командах работают всегда
            let _ = done_tx.send(());
            Ok(())
        })
    });
    let (log, _rt) = start(Settings { placeholders_in_messages: false, ..Default::default() }, job);
    tokio::time::timeout(Duration::from_secs(5), done_rx).await.unwrap().unwrap();
    let log = log.lock().unwrap().clone();
    assert_eq!(log[0], "say alpha в {channel} None");
    assert!(log[1].starts_with("say alpha привет, x! это bobr в alpha"), "{log:?}");
}

/// Мини-сервер: отвечает одним и тем же ответом на любой запрос, тела запросов складывает.
async fn http_server(content_type: &'static str, body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s2 = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l.accept().await {
            let seen = s2.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 1 << 16];
                let mut got = Vec::new();
                // читаем, пока не придёт весь запрос (по Content-Length)
                loop {
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    if let Some(h) = text.find("\r\n\r\n") {
                        let len = text[..h]
                            .lines()
                            .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                            .unwrap_or(0);
                        if got.len() >= h + 4 + len {
                            break;
                        }
                    }
                }
                seen.lock().unwrap().push(String::from_utf8_lossy(&got).to_string());
                let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, seen)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_and_upload() {
    let (page, _) = http_server("text/html; charset=utf-8", r#"<head><meta property="og:title" content="Страница"><meta property="og:image" content="/i.png"></head>"#).await;
    let (img, _) = http_server("image/png", "PNG").await;
    let (up, seen) = http_server("application/json", r#"{"data":{"link":"https://f.example/a.png","del":"k1"}}"#).await;
    let mut settings = Settings::default();
    settings.uploader_url = format!("{up}/upload");
    settings.uploader_field = "image".into();
    settings.uploader_headers.insert("Authorization".into(), "Client-ID test".into());
    settings.uploader_link = "{data.link}".into();
    settings.uploader_delete_link = "https://f.example/del/{data.del}".into();
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let (page2, img2) = (page.clone(), img.clone());
    let job: Job = Box::new(move |ctx| {
        Box::pin(async move {
            let p = ctx.call(Preview(format!("{page2}/x"))).await?.unwrap();
            assert_eq!(p.title.as_deref(), Some("Страница"));
            assert_eq!(p.image, Some(format!("{page2}/i.png")));
            let i = ctx.call(Preview(format!("{img2}/cat.png"))).await?.unwrap();
            assert_eq!(i.kind, "image");
            assert!(ctx.call(Preview("ftp://x.y".into())).await?.is_err());
            let u = ctx.call(Upload { file_name: "кот.png".into(), mime: "image/png".into(), data: b"\x89PNG data".to_vec() }).await?.unwrap();
            assert_eq!(u.link, "https://f.example/a.png");
            assert_eq!(u.delete_link.as_deref(), Some("https://f.example/del/k1"));
            assert!(ctx.call(Upload { file_name: "x".into(), mime: String::new(), data: vec![] }).await?.is_err());
            let _ = done_tx.send(());
            Ok(())
        })
    });
    let (_log, _rt) = start(settings, job);
    tokio::time::timeout(Duration::from_secs(8), done_rx).await.unwrap().unwrap();
    let req = seen.lock().unwrap().join("\n");
    assert!(req.starts_with("POST /upload"), "{req}");
    assert!(req.to_lowercase().contains("authorization: client-id test"));
    assert!(req.contains("name=\"image\""), "{req}");
    assert!(req.contains("PNG data"));
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}
