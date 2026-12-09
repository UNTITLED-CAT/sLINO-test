//! Модуль «emotes-7tv»: глобальные и канальные эмоуты 7TV.
//! Загружает наборы и публикует их снимком в общее состояние; конвейер только читает.

use std::collections::HashMap;
use std::sync::Arc;

use core_api::{BoxFuture, Ctx, Event, Module};
use mod_twitch_irc::RoomJoined;
use serde::{Deserialize, Serialize};

core_api::module! {
    static MANIFEST = {
        name: "emotes-7tv",
        depends_on: [],
        emits: ["emotes.loaded"],
        listens: ["irc.room"],
        serves: [],
        calls: [],
        reads: [],
        writes: ["emotes.7tv"],
        streams: [],
    }
}

pub const STATE_KEY: &str = "emotes.7tv";
pub const API: &str = "https://7tv.io/v3";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Emote {
    pub id: String,
    pub name: String,
    pub provider: &'static str,
    pub image_url: String,
    pub page_url: String,
    pub zero_width: bool,
}

/// Снимок: глобальные + по room-id канала.
#[derive(Debug, Clone, Default)]
pub struct EmoteIndex {
    pub global: HashMap<String, Arc<Emote>>,
    pub channels: HashMap<String, HashMap<String, Arc<Emote>>>,
}

impl EmoteIndex {
    /// Порядок как в Leafyrino: сначала канал, затем глобальные.
    pub fn find(&self, room_id: Option<&str>, name: &str) -> Option<Arc<Emote>> {
        room_id.and_then(|r| self.channels.get(r)).and_then(|m| m.get(name)).or_else(|| self.global.get(name)).cloned()
    }
}

#[derive(Debug, Clone)]
pub struct EmotesLoaded {
    pub scope: String,
    pub count: usize,
    pub error: Option<String>,
}
impl Event for EmotesLoaded {
    const NAME: &'static str = "emotes.loaded";
}

#[derive(Deserialize)]
struct ApiSet {
    #[serde(default)]
    emotes: Vec<ApiEmote>,
}
#[derive(Deserialize)]
struct ApiEmote {
    id: String,
    name: String,
    #[serde(default)]
    flags: u32,
    data: Option<ApiData>,
}
#[derive(Deserialize)]
struct ApiData {
    #[serde(default)]
    flags: u32,
    host: Option<ApiHost>,
}
#[derive(Deserialize)]
struct ApiHost {
    url: String,
}
#[derive(Deserialize)]
struct ApiUser {
    emote_set: Option<ApiSet>,
}

/// Разбор набора эмоутов 7TV (`/v3/emote-sets/<id>`).
pub fn parse_set(json: &str) -> Result<HashMap<String, Arc<Emote>>, String> {
    let set: ApiSet = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(convert(set))
}

/// Разбор пользователя 7TV (`/v3/users/twitch/<room-id>`).
pub fn parse_user(json: &str) -> Result<HashMap<String, Arc<Emote>>, String> {
    let u: ApiUser = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(u.emote_set.map(convert).unwrap_or_default())
}

fn convert(set: ApiSet) -> HashMap<String, Arc<Emote>> {
    set.emotes
        .into_iter()
        .map(|e| {
            let host = e.data.as_ref().and_then(|d| d.host.as_ref()).map(|h| h.url.clone()).unwrap_or_else(|| format!("//cdn.7tv.app/emote/{}", e.id));
            let zero_width = e.flags & 1 != 0 || e.data.as_ref().is_some_and(|d| d.flags & 256 != 0);
            let em = Emote {
                page_url: format!("https://7tv.app/emotes/{}", e.id),
                image_url: format!("https:{host}/2x.webp"),
                id: e.id,
                name: e.name.clone(),
                provider: "7tv",
                zero_width,
            };
            (e.name, Arc::new(em))
        })
        .collect()
}

async fn fetch(url: String) -> Result<String, String> {
    let r = reqwest::Client::new().get(&url).send().await.map_err(|e| format!("сеть: {e}"))?;
    if r.status().as_u16() == 404 {
        return Ok("{}".into()); // у канала нет 7TV
    }
    r.error_for_status().map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())
}

pub struct SevenTvModule {
    pub api: String,
}

impl SevenTvModule {
    pub fn new() -> Self {
        Self { api: std::env::var("SLINO_7TV_API").unwrap_or_else(|_| API.into()) }
    }
}

impl Default for SevenTvModule {
    fn default() -> Self {
        Self::new()
    }
}

enum Loaded {
    Global(Result<HashMap<String, Arc<Emote>>, String>),
    Channel(String, Result<HashMap<String, Arc<Emote>>, String>),
}

impl Module for SevenTvModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let mut index = EmoteIndex::default();
            ctx.write(STATE_KEY, index.clone());
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Loaded>();
            {
                let tx = tx.clone();
                let url = format!("{}/emote-sets/global", self.api);
                tokio::spawn(async move {
                    let r = fetch(url).await.and_then(|j| parse_set(&j));
                    let _ = tx.send(Loaded::Global(r));
                });
            }
            let mut requested = std::collections::HashSet::new();
            loop {
                tokio::select! {
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(r) = env.event::<RoomJoined>() {
                            if requested.insert(r.room_id.clone()) {
                                let tx = tx.clone();
                                let room = r.room_id.clone();
                                let url = format!("{}/users/twitch/{}", self.api, room);
                                tokio::spawn(async move {
                                    let res = fetch(url).await.and_then(|j| parse_user(&j));
                                    let _ = tx.send(Loaded::Channel(room, res));
                                });
                            }
                        }
                    }
                    l = rx.recv() => {
                        let Some(l) = l else { break };
                        let (scope, res) = match l {
                            Loaded::Global(r) => ("global".to_string(), r.map(|m| { index.global = m; index.global.len() })),
                            Loaded::Channel(room, r) => {
                                let scope = format!("room:{room}");
                                let res = r.map(|m| { let n = m.len(); index.channels.insert(room.clone(), m); n });
                                if res.is_err() { requested.remove(&room); }
                                (scope, res)
                            }
                        };
                        ctx.write(STATE_KEY, index.clone());
                        match res {
                            Ok(n) => ctx.emit(EmotesLoaded { scope, count: n, error: None }),
                            Err(e) => ctx.emit(EmotesLoaded { scope, count: 0, error: Some(e) }),
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_global_fixture() {
        let m = parse_set(include_str!("../../../fixtures/7tv_global.json")).unwrap();
        assert_eq!(m.len(), 3);
        let ez = &m["EZ"];
        assert_eq!(ez.page_url, "https://7tv.app/emotes/01F6MQ33FG000FFJ97ZB8MWV52");
        assert_eq!(ez.image_url, "https://cdn.7tv.app/emote/01F6MQ33FG000FFJ97ZB8MWV52/2x.webp");
        assert!(!ez.zero_width);
        assert!(m["RainTime"].zero_width);
    }

    #[test]
    fn channel_before_global() {
        let mut idx = EmoteIndex::default();
        idx.global = parse_set(include_str!("../../../fixtures/7tv_global.json")).unwrap();
        let mut ch = HashMap::new();
        ch.insert("EZ".into(), Arc::new(Emote { id: "chan".into(), name: "EZ".into(), provider: "7tv", image_url: String::new(), page_url: String::new(), zero_width: false }));
        idx.channels.insert("1".into(), ch);
        assert_eq!(idx.find(Some("1"), "EZ").unwrap().id, "chan");
        assert_eq!(idx.find(Some("2"), "EZ").unwrap().id, "01F6MQ33FG000FFJ97ZB8MWV52");
        assert!(idx.find(None, "nope").is_none());
        assert!(parse_user("{}").unwrap().is_empty());
    }
}
