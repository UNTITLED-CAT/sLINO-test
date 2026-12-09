//! Провайдеры эмоутов: 7TV, BTTV, FFZ. Один общий модуль-обёртка [`ProviderModule`] загружает
//! глобальный набор при старте и набор канала по событию `irc.room`, а результат публикует
//! событием `emotes.set` (контракт в `core_api::emotes`). Конвейер про провайдеров не знает.
//!
//! Новый провайдер = реализация [`Provider`] + своя шапка + строка в Bootstrap.

pub mod bttv;
pub mod ffz;
pub mod seventv;

use std::collections::HashSet;
use std::sync::Arc;

use core_api::emotes::{EmoteMap, EmoteScope, EmoteSetLoaded};
use core_api::{BoxFuture, Ctx, Manifest, Module};
use mod_twitch_irc::RoomJoined;

pub use bttv::Bttv;
pub use ffz::Ffz;
pub use seventv::SevenTv;

/// Что отличает одного провайдера от другого.
pub trait Provider: Send + Sync + 'static {
    fn manifest(&self) -> &'static Manifest;
    fn name(&self) -> &'static str;
    /// Меньше — раньше в поиске.
    fn priority(&self) -> u8;
    fn global_url(&self) -> String;
    fn room_url(&self, room_id: &str) -> String;
    fn parse_global(&self, json: &str) -> Result<EmoteMap, String>;
    fn parse_room(&self, json: &str) -> Result<EmoteMap, String>;
}

pub struct ProviderModule<P: Provider> {
    pub provider: Arc<P>,
}

impl<P: Provider> ProviderModule<P> {
    pub fn new(p: P) -> Self {
        Self { provider: Arc::new(p) }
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

impl<P: Provider> Module for ProviderModule<P> {
    fn manifest(&self) -> &'static Manifest {
        self.provider.manifest()
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let p = self.provider.clone();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(EmoteScope, Result<EmoteMap, String>)>();
            let load = |scope: EmoteScope| {
                let p = p.clone();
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
                    let _ = tx.send((scope, res));
                });
            };
            load(EmoteScope::Global);
            let mut requested = HashSet::new();
            loop {
                tokio::select! {
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(r) = env.event::<RoomJoined>() {
                            if requested.insert(r.room_id.clone()) {
                                load(EmoteScope::Room(r.room_id.clone()));
                            }
                        }
                    }
                    got = rx.recv() => {
                        let Some((scope, res)) = got else { break };
                        let (emotes, error) = match res {
                            Ok(m) => (Arc::new(m), None),
                            Err(e) => {
                                if let EmoteScope::Room(r) = &scope { requested.remove(r); }
                                (Arc::new(EmoteMap::new()), Some(e))
                            }
                        };
                        ctx.emit(EmoteSetLoaded { provider: p.name(), priority: p.priority(), scope, emotes, error });
                    }
                }
            }
            Ok(())
        })
    }
}
