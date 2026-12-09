// Типы, которых в ядре пока НЕТ. Макет придумал их сам, чтобы сверстать задумку.
// Каждый тип = пункт в списке «что добавить в ядро» (см. src/components/CoreGaps.tsx).

/** Индикатор уведомлений (кружок слева от красного списка): ○ ничего, □ активность в отмеченных чатах, △ пинг. */
export type Signal = "none" | "activity" | "ping";

/** Условие правила наблюдения. Дерево: и / или / не + простые проверки. */
export type Condition =
  | { all: Condition[] }
  | { any: Condition[] }
  | { not: Condition }
  | { author_role: "broadcaster" | "moderator" | "vip" | "subscriber" }
  | { author: string[] }                 // логины
  | { text_contains: string }            // без учёта регистра
  | { text_regex: string }
  | { highlight: string }                // сработало правило хайлайта с таким названием
  | { first_message: boolean }
  | { is_reply: boolean }
  | { stream: "online" | "offline" }     // событие начала/конца стрима
  | { rate_over: { messages: number; per_seconds: number } }  // чат «оживился»
  | { cooldown_seconds: number };        // не чаще, чем раз в N секунд

/** Правило наблюдения за чатами: когда сработало, зажигается □ (или △). */
export type WatchRule = {
  id: string;
  name: string;
  channels: string[] | "all";
  when: Condition;
  signal: "activity" | "ping";
  enabled: boolean;
};

/** Сработавшее уведомление: клик по индикатору ведёт в этот чат к этому сообщению. */
export type NotifyEvent = {
  id: string;
  channel: string;
  message_id: string | null; // null — событие без сообщения (начало стрима)
  signal: "activity" | "ping";
  rule: string;              // название правила или «упоминание»
  at: number;
  seen: boolean;
};

/** Состояние канала для красного списка. */
export type ChannelInfo = {
  login: string;
  display_name: string;
  live: boolean;
  title: string | null;
  category: string | null;
  viewers: number | null;
  started_at: number | null; // мс с эпохи
  unread: number;
  mentions: number;
  language: string | null;    // Helix streams.language
  tags: string[];             // Helix streams.tags
  modes: ChatModes;           // ROOMSTATE
  watched: boolean;           // «отмеченный» чат: на него действуют правила наблюдения (□)
  self_is_mod: boolean;       // мой аккаунт модератор (или стример) в этом канале — от этого зависит модерация в интерфейсе
  alias: string | null;       // своё имя канала в списке (как переименование вкладки в Chatterino), хранится в профиле
  muted: boolean;             // без счётчиков и уведомлений
  live_alert: boolean;        // оповещать о начале стрима
};

/** Что можно поменять у канала в профиле. */
export type ChannelPatch = Partial<Pick<ChannelInfo, "alias" | "muted" | "live_alert" | "watched">>;

/** Результат поиска канала (Helix search/channels). */
export type ChannelSearchHit = { login: string; display_name: string; live: boolean; category: string | null };

/** Закреплённое сообщение Twitch (жёлтая полоса). */
export type PinnedMessage = {
  own?: boolean;               // свой закреп (не Twitch), хранится в профиле
  id: string;
  channel: string;
  author_login: string;
  author_display_name: string;
  author_color: string | null;
  text: string;
  pinned_by: string;
  starts_at: number;
  ends_at: number | null;
};

/** Набор эмоутов для пикера (зелёное окно). */
export type EmoteSet = {
  provider: "twitch" | "7tv" | "bttv" | "ffz" | "recent";
  title: string;
  emotes: { id: string; name: string; url: string; zero_width: boolean }[];
};

/** Картинка бейджа: сейчас Badge = { name, version } без URL. */
export type BadgeInfo = { name: string; version: string; title: string; url: string };

/** Режимы чата (ROOMSTATE): показываются в развёрнутом закрепе. */
export type ChatModes = {
  slow_seconds: number | null;
  followers_minutes: number | null; // null — выключено, 0 — любые фолловеры
  subs_only: boolean;
  emote_only: boolean;
  unique: boolean; // R9K
};

/** Данные карточки пользователя (Helix users + followers + subscriptions + мод-лог). */
export type UserCardInfo = {
  login: string;
  display_name: string;
  user_id: string;
  avatar_url: string | null;
  color: string | null;
  created_at: number;
  followed_at: number | null;
  sub_months: number | null;
  sub_tier: 1 | 2 | 3 | null;
  badges: string[];
  mod_log: { at: number; action: string; by: string }[]; // только если я модератор
  banned: boolean;            // забанен в этом канале сейчас (только если я модератор): от этого зависит кнопка Бан/Разбан
};

/** Действие модерации. */
export type ModAction =
  | { kind: "timeout"; seconds: number }
  | { kind: "ban" }
  | { kind: "unban" }
  | { kind: "delete"; message_id: string };

/** Что переносится между профилями. */
export type { ProfilePart as MigratePart } from "./ProfilePart";
