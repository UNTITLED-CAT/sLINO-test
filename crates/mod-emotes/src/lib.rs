//! Модуль «emotes»: все провайдеры эмоутов (7TV, BTTV, FFZ) в одном модуле.
//! Загружает глобальные наборы при старте и наборы канала по событию `irc.room`, каждый набор
//! публикует событием `emotes.set` (контракт в `core_api::emotes`). Конвейер про провайдеров не знает.
//!
//! Новый провайдер = реализация [`Provider`] + строка в [`EmotesModule::standard`]. Шапку модуля
//! трогать не нужно: связи у всех провайдеров одни и те же.

pub mod bttv;
pub mod ffz;
pub mod seventv;

use std::collections::HashSet;
use std::sync::Arc;

use core_api::emotes::{EmoteMap, EmoteScope, EmoteSetLoaded};
use core_api::{BoxFuture, Ctx, Manifest, Module};

core_api::module! {
    static MANIFEST = {
        name: "emotes",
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
use mod_twitch_irc::RoomJoined;

pub use bttv::Bttv;
pub use ffz::Ffz;
pub use seventv::SevenTv;

/// Что отличает одного провайдера от другого.
pub trait Provider: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    /// Меньше — раньше в поиске.
    fn priority(&self) -> u8;
    fn global_url(&self) -> String;
    fn room_url(&self, room_id: &str) -> String;
    fn parse_global(&self, json: &str) -> Result<EmoteMap, String>;
    fn parse_room(&self, json: &str) -> Result<EmoteMap, String>;
}

pub struct EmotesModule {
    pub providers: Vec<Arc<dyn Provider>>,
}

impl EmotesModule {
    /// Все провайдеры с адресами по умолчанию (или из переменных SLINO_*_API).
    pub fn standard() -> Self {
        Self::with(vec![Arc::new(SevenTv::default()), Arc::new(Bttv::default()), Arc::new(Ffz::default())])
    }
    pub fn with(providers: Vec<Arc<dyn Provider>>) -> Self {
        Self { providers }
    }
}

impl Default for EmotesModule {
    fn default() -> Self {
        Self::standard()
    }
}

/// GET; 404 = у канала нет эмоутов у этого провайдера.
pub async fn fetch(url: String) -> Result<Option<String>, String> {
    let r = reqwest::Client::new().get(&url).send().await.map_err(|e| format!("сеть: {e}"))?;
    if r.status().as_u16() == 404 {
        return Ok(None);
    }
    let r = r.error_for_status().map_err(|e| e.to_string())?;
    r.text().await.map(Some).map_err(|e| e.to_string())
}

/// Базовый адрес API из переменной окружения (для тестов) или по умолчанию.
pub fn api_base(env: &str, default: &str) -> String {
    std::env::var(env).unwrap_or_else(|_| default.to_string())
}

impl Module for EmotesModule {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let providers = self.providers.clone();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, EmoteScope, Result<EmoteMap, String>)>();
            let load = |i: usize, scope: EmoteScope| {
                let p = providers[i].clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let url = match &scope {
                        EmoteScope::Global => p.global_url(),
                        EmoteScope::Room(r) => p.room_url(r),
                    };
                    let res = match fetch(url).await {
                        Ok(None) => Ok(EmoteMap::new()),
                        Ok(Some(j)) => match &scope {
                            EmoteScope::Global => p.parse_global(&j),
                            EmoteScope::Room(_) => p.parse_room(&j),
                        },
                        Err(e) => Err(e),
                    };
                    let _ = tx.send((i, scope, res));
                });
            };
            for i in 0..providers.len() {
                load(i, EmoteScope::Global);
            }
            // (провайдер, канал), уже запрошенные.
            let mut requested: HashSet<(usize, String)> = HashSet::new();
            loop {
                tokio::select! {
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(r) = env.event::<RoomJoined>() {
                            for i in 0..providers.len() {
                                if requested.insert((i, r.room_id.clone())) {
                                    load(i, EmoteScope::Room(r.room_id.clone()));
                                }
                            }
                        }
                    }
                    got = rx.recv() => {
                        let Some((i, scope, res)) = got else { break };
                        let p = &providers[i];
                        let (emotes, error) = match res {
                            Ok(m) => (Arc::new(m), None),
                            Err(e) => {
                                if let EmoteScope::Room(r) = &scope { requested.remove(&(i, r.clone())); }
                                (Arc::new(EmoteMap::new()), Some(e))
                            }
                        };
                        match &error {
                            Some(e) => core_api::log::warn!("{} {scope}: {e}", p.name()),
                            None => core_api::log::info!("{} {scope}: {} эмоутов", p.name(), emotes.len()),
                        }
                        ctx.emit(EmoteSetLoaded { provider: p.name(), priority: p.priority(), scope, emotes, error });
                    }
                }
            }
            Ok(())
        })
    }
}
