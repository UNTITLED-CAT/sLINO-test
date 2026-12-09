//! Модуль «emotes»: все провайдеры эмоутов (7TV, BTTV, FFZ) в одном модуле.
//! Загружает глобальные наборы при старте и наборы канала по событию `irc.room`, каждый набор
//! публикует событием `emotes.set` (контракт в `core_api::emotes`). Конвейер про провайдеров не знает.
//!
//! Новый провайдер = реализация [`Provider`] + строка в [`EmotesModule::standard`]. Шапку модуля
//! трогать не нужно: связи у всех провайдеров одни и те же.

pub mod badges;
pub mod bttv;
pub mod ffz;
pub mod seventv;

use std::collections::HashSet;
use std::sync::Arc;

use core_api::emotes::{BadgeMap, BadgeSetLoaded, EmoteMap, EmoteScope, EmoteSetLoaded};
use core_api::{BoxFuture, Ctx, Manifest, Module};

core_api::module! {
    static MANIFEST = {
        name: "emotes",
        depends_on: ["user"],
        emits: ["emotes.set", "badges.set"],
        listens: ["irc.room", "accounts.changed"],
        serves: [],
        calls: ["accounts.get_token"],
        reads: ["accounts.list"],
        writes: [],
        streams: [],
    }
}
use mod_twitch_irc::RoomJoined;
use mod_user::{Account, AccountsChanged, GetToken};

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
    /// Адрес Helix для бейджей Twitch.
    pub helix: String,
}

impl EmotesModule {
    /// Все провайдеры с адресами по умолчанию (или из переменных SLINO_*_API).
    pub fn standard() -> Self {
        Self::with(vec![Arc::new(SevenTv::default()), Arc::new(Bttv::default()), Arc::new(Ffz::default())])
    }
    pub fn with(providers: Vec<Arc<dyn Provider>>) -> Self {
        Self { providers, helix: badges::helix() }
    }
    /// Другой адрес Helix (тесты).
    pub fn helix(mut self, url: impl Into<String>) -> Self {
        self.helix = url.into();
        self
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
            // Бейджи Twitch: глобальные + канала; ждут токен, если аккаунтов ещё нет.
            let helix = self.helix.clone();
            let (btx, mut brx) = tokio::sync::mpsc::unbounded_channel::<(EmoteScope, Result<BadgeMap, String>)>();
            let mut badge_rooms: Vec<String> = Vec::new();
            let mut badge_done: HashSet<EmoteScope> = HashSet::new();
            let mut badge_wait: HashSet<EmoteScope> = HashSet::new();
            badge_load(&ctx, &helix, &btx, &mut badge_wait, &badge_done, std::iter::once(EmoteScope::Global)).await;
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
                            if !badge_rooms.contains(&r.room_id) {
                                badge_rooms.push(r.room_id.clone());
                            }
                            badge_load(&ctx, &helix, &btx, &mut badge_wait, &badge_done, std::iter::once(EmoteScope::Room(r.room_id.clone()))).await;
                        } else if env.event::<AccountsChanged>().is_some() {
                            let all = std::iter::once(EmoteScope::Global).chain(badge_rooms.iter().cloned().map(EmoteScope::Room));
                            badge_load(&ctx, &helix, &btx, &mut badge_wait, &badge_done, all).await;
                        }
                    }
                    got = brx.recv() => {
                        let Some((scope, res)) = got else { break };
                        badge_wait.remove(&scope);
                        match res {
                            Ok(m) => {
                                core_api::log::info!("бейджи Twitch {scope}: {}", m.len());
                                badge_done.insert(scope.clone());
                                ctx.emit(BadgeSetLoaded { scope, badges: Arc::new(m) });
                            }
                            Err(e) => core_api::log::warn!("бейджи Twitch {scope}: {e}"),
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

/// Запустить загрузку бейджей для областей, которые ещё не загружены и не грузятся. Нужен токен любого аккаунта.
async fn badge_load(
    ctx: &Ctx,
    helix: &str,
    tx: &tokio::sync::mpsc::UnboundedSender<(EmoteScope, Result<BadgeMap, String>)>,
    wait: &mut HashSet<EmoteScope>,
    done: &HashSet<EmoteScope>,
    scopes: impl Iterator<Item = EmoteScope>,
) {
    let todo: Vec<EmoteScope> = scopes.filter(|s| !done.contains(s) && !wait.contains(s)).collect();
    if todo.is_empty() {
        return;
    }
    let Some(first) = ctx.read::<Vec<Account>>("accounts.list").and_then(|l| l.first().cloned()) else { return };
    let Ok(Some(t)) = ctx.call(GetToken(first.user_id.clone())).await else { return };
    for scope in todo {
        wait.insert(scope.clone());
        let (tx, helix, cid, token) = (tx.clone(), helix.to_string(), t.account.client_id.clone(), t.token.clone());
        tokio::spawn(async move {
            let room = match &scope {
                EmoteScope::Global => None,
                EmoteScope::Room(r) => Some(r.clone()),
            };
            let res = badges::load(&helix, room.as_deref(), &cid, &token).await;
            let _ = tx.send((scope, res));
        });
    }
}
