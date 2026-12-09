//! Модель обработанного сообщения: её получают мосты интерфейса (CLI, позже Tauri).

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// Обычное сообщение.
    Chat,
    /// /me
    Action,
    /// Подписка, рейд, объявление… (USERNOTICE): system_text + возможный текст пользователя.
    UserNotice,
    /// Системное: NOTICE, таймауты, баны, очистка чата.
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum ColorSource {
    /// Свой цвет из профиля.
    Custom,
    /// Цвет, выбранный пользователем на Twitch (тег color).
    Twitch,
    /// Палитра Twitch по user-id (цвет не выбран).
    Palette,
    None,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
pub struct Author {
    pub id: String,
    pub login: String,
    pub display_name: String,
    /// `#rrggbb`; подстройку яркости под фон делает интерфейс.
    pub color: Option<String>,
    pub color_source: Option<ColorSource>,
}

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[ts(export)]
pub struct Badge {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Fragment {
    Text { text: String },
    Emote { provider: String, id: String, name: String, url: String, page_url: String, zero_width: bool },
    Mention { text: String, login: String },
    Link { text: String, url: String },
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ReplyTo {
    pub id: String,
    pub login: String,
    pub display_name: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
pub struct Flags {
    pub highlighted: bool,
    pub first_message: bool,
    pub from_self: bool,
    pub mentions_self: bool,
    pub deleted: bool,
    /// Из недавних сообщений (написано до входа в канал): без уведомлений, приглушено.
    pub historic: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default, TS)]
#[ts(export)]
pub struct Highlight {
    /// Цвета всех сработавших правил без повторов (полосы), не больше max_highlight_colors.
    pub colors: Vec<String>,
    /// Звук — от первого сработавшего правила со звуком.
    pub sound: bool,
    pub alert: bool,
    /// Названия сработавших правил (для отладки и интерфейса).
    pub matched: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ChatMessage {
    pub id: String,
    pub channel: String,
    /// Время в мс с эпохи (tmi-sent-ts или время приёма).
    #[ts(type = "number")]
    pub timestamp: i64,
    pub kind: MessageKind,
    pub author: Author,
    pub badges: Vec<Badge>,
    /// Текст системной части (USERNOTICE system-msg, NOTICE, таймаут).
    pub system_text: Option<String>,
    pub text: String,
    pub fragments: Vec<Fragment>,
    pub reply_to: Option<ReplyTo>,
    pub flags: Flags,
    pub highlight: Option<Highlight>,
    /// Сработало правило уведомлений профиля.
    pub watch: Option<WatchHit>,
}

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[ts(export)]
pub struct WatchHit {
    pub rule: String,
    /// `activity` | `ping`
    pub signal: String,
}

/// Элемент потока "chat".
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatItem {
    Message(std::sync::Arc<ChatMessage>),
    /// Сообщение удалено модератором (CLEARMSG).
    Deleted {
        channel: String,
        id: String,
    },
    /// Сообщения пользователя скрыты (таймаут/бан) или весь чат очищен (login = None).
    Cleared {
        channel: String,
        login: Option<String>,
    },
    /// История канала изменилась целиком (подгружены недавние сообщения): перечитать chat.history.
    Reloaded {
        channel: String,
    },
}
