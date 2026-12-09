//! Контракт провайдеров эмоутов. Провайдер (7TV, BTTV, FFZ, …) загружает наборы и публикует
//! событие `emotes.set`; конвейер собирает их в индекс, не зная провайдеров по имени.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;

use crate::Event;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Emote {
    pub id: String,
    pub name: String,
    pub provider: &'static str,
    pub image_url: String,
    pub page_url: String,
    pub zero_width: bool,
}

pub type EmoteMap = HashMap<String, Arc<Emote>>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EmoteScope {
    Global,
    /// room-id канала Twitch.
    Room(String),
}

impl std::fmt::Display for EmoteScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EmoteScope::Global => write!(f, "global"),
            EmoteScope::Room(r) => write!(f, "room:{r}"),
        }
    }
}

/// Набор эмоутов провайдера загружен (или не загрузился: `error`).
#[derive(Debug, Clone)]
pub struct EmoteSetLoaded {
    pub provider: &'static str,
    /// Меньше — раньше. Как в Leafyrino: FFZ 10, BTTV 20, 7TV 30.
    pub priority: u8,
    pub scope: EmoteScope,
    pub emotes: Arc<EmoteMap>,
    pub error: Option<String>,
}
impl Event for EmoteSetLoaded {
    const NAME: &'static str = "emotes.set";
}

/// Индекс всех провайдеров. Порядок поиска как в Leafyrino:
/// сначала наборы канала по приоритету провайдера, затем глобальные по приоритету.
#[derive(Debug, Clone, Default)]
pub struct EmoteIndex {
    /// (приоритет, провайдер, область) → набор; держим отсортированным.
    sets: Vec<((u8, &'static str), EmoteScope, Arc<EmoteMap>)>,
}

impl EmoteIndex {
    /// Добавить или заменить набор провайдера для области.
    pub fn apply(&mut self, e: &EmoteSetLoaded) {
        if e.error.is_some() {
            return; // старый набор остаётся
        }
        self.sets.retain(|(k, s, _)| !(k.1 == e.provider && *s == e.scope));
        self.sets.push(((e.priority, e.provider), e.scope.clone(), e.emotes.clone()));
        self.sets.sort_by(|a, b| a.0.cmp(&b.0));
    }

    pub fn find(&self, room_id: Option<&str>, name: &str) -> Option<Arc<Emote>> {
        if let Some(r) = room_id {
            for (_, s, m) in &self.sets {
                if matches!(s, EmoteScope::Room(x) if x == r) {
                    if let Some(e) = m.get(name) {
                        return Some(e.clone());
                    }
                }
            }
        }
        self.sets.iter().filter(|(_, s, _)| *s == EmoteScope::Global).find_map(|(_, _, m)| m.get(name).cloned())
    }

    /// Сколько эмоутов у каждого провайдера (для отчёта).
    pub fn counts(&self) -> Vec<(String, String, usize)> {
        self.sets.iter().map(|(k, s, m)| (k.1.to_string(), s.to_string(), m.len())).collect()
    }
}

/// Картинка бейджа Twitch (Helix chat/badges).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BadgeImage {
    pub title: String,
    pub url: String,
    pub url_2x: String,
}

/// Бейджи: ключ «имя/версия», например `subscriber/12`.
pub type BadgeMap = HashMap<String, BadgeImage>;

/// Бейджи загружены: глобальные (`Global`) или канала (`Room(room_id)`).
#[derive(Debug, Clone)]
pub struct BadgeSetLoaded {
    pub scope: EmoteScope,
    pub badges: Arc<BadgeMap>,
}
impl Event for BadgeSetLoaded {
    const NAME: &'static str = "badges.set";
}
