//! BetterTTV (по src/providers/bttv/BttvEmotes.cpp Leafyrino):
//! `GET /3/cached/emotes/global` → массив; `GET /3/cached/users/twitch/<room-id>` → channelEmotes + sharedEmotes.

use std::sync::Arc;

use core_api::emotes::{Emote, EmoteMap};
use serde::Deserialize;

core_api::module! {
    static MANIFEST = {
        name: "emotes-bttv",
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

pub const API: &str = "https://api.betterttv.net/3/cached";

/// Глобальные zero-width эмоуты BTTV (BttvEmotes.cpp:38).
const ZERO_WIDTH: [&str; 8] = ["SoSnowy", "IceCold", "SantaHat", "TopHat", "ReinDeer", "CandyCane", "cvMask", "cvHazmat"];

#[derive(Deserialize)]
struct ApiEmote {
    id: String,
    code: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiUser {
    #[serde(default)]
    channel_emotes: Vec<ApiEmote>,
    #[serde(default)]
    shared_emotes: Vec<ApiEmote>,
}

fn emote(e: ApiEmote, global: bool) -> (String, Arc<Emote>) {
    let zero_width = global && ZERO_WIDTH.contains(&e.code.as_str());
    let em = Emote {
        image_url: format!("https://cdn.betterttv.net/emote/{}/2x.webp", e.id),
        page_url: format!("https://betterttv.com/emotes/{}", e.id),
        id: e.id,
        name: e.code.clone(),
        provider: "bttv",
        zero_width,
    };
    (e.code, Arc::new(em))
}

pub fn parse_global(json: &str) -> Result<EmoteMap, String> {
    let v: Vec<ApiEmote> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(v.into_iter().map(|e| emote(e, true)).collect())
}

pub fn parse_user(json: &str) -> Result<EmoteMap, String> {
    let u: ApiUser = serde_json::from_str(json).map_err(|e| e.to_string())?;
    // Как в Leafyrino: сначала свои эмоуты канала, затем общие (shared) — свои важнее.
    let mut m: EmoteMap = u.shared_emotes.into_iter().map(|e| emote(e, false)).collect();
    m.extend(u.channel_emotes.into_iter().map(|e| emote(e, false)));
    Ok(m)
}

pub struct Bttv {
    pub api: String,
}

impl Default for Bttv {
    fn default() -> Self {
        Self { api: crate::api_base("SLINO_BTTV_API", API) }
    }
}

impl crate::Provider for Bttv {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }
    fn name(&self) -> &'static str {
        "bttv"
    }
    fn priority(&self) -> u8 {
        20
    }
    fn global_url(&self) -> String {
        format!("{}/emotes/global", self.api)
    }
    fn room_url(&self, room: &str) -> String {
        format!("{}/users/twitch/{room}", self.api)
    }
    fn parse_global(&self, json: &str) -> Result<EmoteMap, String> {
        parse_global(json)
    }
    fn parse_room(&self, json: &str) -> Result<EmoteMap, String> {
        parse_user(json)
    }
}
