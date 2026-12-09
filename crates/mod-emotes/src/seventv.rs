//! 7TV: `GET /v3/emote-sets/global`, `GET /v3/users/twitch/<room-id>`.

use std::sync::Arc;

use core_api::emotes::{Emote, EmoteMap};
use serde::Deserialize;

core_api::module! {
    static MANIFEST = {
        name: "emotes-7tv",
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

pub const API: &str = "https://7tv.io/v3";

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

pub fn parse_set(json: &str) -> Result<EmoteMap, String> {
    let set: ApiSet = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(convert(set))
}

pub fn parse_user(json: &str) -> Result<EmoteMap, String> {
    let u: ApiUser = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(u.emote_set.map(convert).unwrap_or_default())
}

fn convert(set: ApiSet) -> EmoteMap {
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

pub struct SevenTv {
    pub api: String,
}

impl Default for SevenTv {
    fn default() -> Self {
        Self { api: crate::api_base("SLINO_7TV_API", API) }
    }
}

impl crate::Provider for SevenTv {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }
    fn name(&self) -> &'static str {
        "7tv"
    }
    fn priority(&self) -> u8 {
        30
    }
    fn global_url(&self) -> String {
        format!("{}/emote-sets/global", self.api)
    }
    fn room_url(&self, room: &str) -> String {
        format!("{}/users/twitch/{room}", self.api)
    }
    fn parse_global(&self, json: &str) -> Result<EmoteMap, String> {
        parse_set(json)
    }
    fn parse_room(&self, json: &str) -> Result<EmoteMap, String> {
        parse_user(json)
    }
}
