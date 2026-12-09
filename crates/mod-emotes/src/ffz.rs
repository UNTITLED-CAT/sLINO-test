//! FrankerFaceZ (по src/providers/ffz/FfzEmotes.cpp Leafyrino):
//! `GET /v1/set/global` → наборы из `default_sets`; `GET /v1/room/id/<room-id>` → все наборы из `sets`.

use std::collections::HashMap;
use std::sync::Arc;

use core_api::emotes::{Emote, EmoteMap};
use serde::Deserialize;

core_api::module! {
    static MANIFEST = {
        name: "emotes-ffz",
        depends_on: [],
        emits: ["emotes.set"],
        listens: ["irc.room"],
        serves: [],
        calls: [],
        reads: [],
        writes: [],
        streams: [],
    }
}

pub const API: &str = "https://api.frankerfacez.com/v1";

#[derive(Deserialize)]
struct ApiEmote {
    id: u64,
    name: String,
    #[serde(default)]
    urls: HashMap<String, String>,
    #[serde(default)]
    animated: Option<HashMap<String, String>>,
    #[serde(default)]
    modifier: bool,
}
#[derive(Deserialize)]
struct ApiSet {
    id: u64,
    #[serde(default)]
    emoticons: Vec<ApiEmote>,
}
#[derive(Deserialize)]
struct ApiRoot {
    #[serde(default)]
    default_sets: Vec<u64>,
    #[serde(default)]
    sets: HashMap<String, ApiSet>,
}

fn url(urls: &HashMap<String, String>) -> String {
    let u = urls.get("2").or_else(|| urls.get("1")).cloned().unwrap_or_default();
    if u.starts_with("//") {
        format!("https:{u}")
    } else {
        u
    }
}

fn add(set: ApiSet, m: &mut EmoteMap) {
    for e in set.emoticons {
        let urls = e.animated.as_ref().unwrap_or(&e.urls);
        let em = Emote {
            image_url: url(urls),
            page_url: format!("https://www.frankerfacez.com/emoticon/{}-{}", e.id, e.name),
            id: e.id.to_string(),
            name: e.name.clone(),
            provider: "ffz",
            zero_width: e.modifier,
        };
        m.insert(e.name, Arc::new(em));
    }
}

pub fn parse_global(json: &str) -> Result<EmoteMap, String> {
    let r: ApiRoot = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut m = EmoteMap::new();
    for (_, set) in r.sets.into_iter().filter(|(_, s)| r.default_sets.contains(&s.id)) {
        add(set, &mut m);
    }
    Ok(m)
}

pub fn parse_room(json: &str) -> Result<EmoteMap, String> {
    let r: ApiRoot = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut m = EmoteMap::new();
    for (_, set) in r.sets {
        add(set, &mut m);
    }
    Ok(m)
}

pub struct Ffz {
    pub api: String,
}

impl Default for Ffz {
    fn default() -> Self {
        Self { api: crate::api_base("SLINO_FFZ_API", API) }
    }
}

impl crate::Provider for Ffz {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }
    fn name(&self) -> &'static str {
        "ffz"
    }
    fn priority(&self) -> u8 {
        10
    }
    fn global_url(&self) -> String {
        format!("{}/set/global", self.api)
    }
    fn room_url(&self, room: &str) -> String {
        format!("{}/room/id/{room}", self.api)
    }
    fn parse_global(&self, json: &str) -> Result<EmoteMap, String> {
        parse_global(json)
    }
    fn parse_room(&self, json: &str) -> Result<EmoteMap, String> {
        parse_room(json)
    }
}
