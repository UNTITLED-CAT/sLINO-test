// Мост «интерфейс ↔ ядро». Интерфейс получает данные и делает действия ТОЛЬКО через него.
// В Tauri: call = invoke("core_call", { name, args }), on = подписка на Tauri Channel / событие.
// Сейчас подключена заглушка ./mock.ts. Чтобы подключить настоящее ядро, достаточно второй реализации CoreBridge.
//
// Имена совпадают с запросами и событиями ядра sLINO (const NAME в crates/*).
// Помечено «ПРЕДЛОЖЕНО» — такого в ядре ещё нет, нужно добавить.
import type { ChatItem } from "../types/ChatItem";
import type { Profile } from "../types/Profile";
import type { Settings } from "../types/Settings";
import type { SettingsSchema } from "../types/SettingsSchema";
import type { Account } from "../types/Account";
import type { Submitted } from "../types/Submitted";
import type { InputHelp } from "../types/InputHelp";
import type { LinkPreview } from "../types/LinkPreview";
import type { Uploaded } from "../types/Uploaded";
import type {
  ChannelInfo, ChannelPatch, ChannelSearchHit, EmoteSet, MigratePart, ModAction, NotifyEvent, PinnedMessage, UserCardInfo, WatchRule,
} from "../types/needed";

export type Requests = {
  // есть в ядре
  "chat.history": { args: { channel: string; limit: number }; result: ChatItem[] };
  "irc.send": { args: { channel: string; text: string; reply_parent_id: string | null }; result: void };
  "profiles.list": { args: {}; result: Profile[] };
  "profiles.active": { args: {}; result: Profile | null };
  "profiles.use": { args: { name: string }; result: void };
  "settings.get": { args: {}; result: Settings };
  // страница настроек строится по схеме из ядра; value — JSON-текст значения
  "settings.schema": { args: {}; result: SettingsSchema };
  "settings.set": { args: { key: string; value: string }; result: CoreResult<Settings> };
  "profiles.set": { args: { key: string; value: string }; result: CoreResult<Profile> }; // поле АКТИВНОГО профиля
  "profiles.create": { args: { name: string }; result: CoreResult<null> };
  "profiles.delete": { args: { name: string }; result: CoreResult<null> };
  "accounts.list": { args: {}; result: Account[] };
  "accounts.add_login_string": { args: { text: string }; result: CoreResult<Account> };
  "accounts.import_leafyrino": { args: { path: string | null }; result: CoreResult<Account[]> };
  "accounts.remove": { args: { user_id: string }; result: { account: Account; detached_profiles: string[] } | null };
  // ПРЕДЛОЖЕНО
  "channels.info": { args: { channels: string[] }; result: ChannelInfo[] };
  "channels.mark_read": { args: { channel: string }; result: void };
  // управление списком каналов профиля (ядро сохраняет в профиль, делает JOIN/PART)
  "profiles.channels.add": { args: { profile: string; channel: string; index: number | null }; result: ChannelInfo };
  "profiles.channels.remove": { args: { profile: string; channel: string }; result: void };
  "profiles.channels.move": { args: { profile: string; channel: string; to: number }; result: void };
  "channels.update": { args: { channel: string; patch: ChannelPatch }; result: ChannelInfo };
  "channels.search": { args: { query: string }; result: ChannelSearchHit[] };
  "irc.rejoin": { args: { channel: string }; result: void };
  // профили: то, чего в ядре ещё нет
  "profiles.copy": { args: { from: string; name: string }; result: CoreResult<null> };
  // анонимный режим: аккаунт остаётся привязан к профилю, но подключение идёт как justinfan (только чтение)
  "profiles.set_anonymous": { args: { profile: string; on: boolean }; result: CoreResult<null> };
  "profiles.set_account": { args: { profile: string; account: string | null }; result: CoreResult<Profile> }; // null = анонимно
  "profiles.migrate": { args: { from: string; to: string; parts: MigratePart[]; mode: "merge" | "replace" }; result: CoreResult<Profile> };
  // свой закреп (хранится в профиле); null — снять
  "pins.set_own": { args: { channel: string; text: string | null; message_id: string | null }; result: CoreResult<Profile> }; // пишет в Profile.pins активного профиля
  "pins.get": { args: { channel: string }; result: PinnedMessage | null };
  "emotes.list": { args: { channel: string }; result: EmoteSet[] };
  "users.card": { args: { channel: string; login: string }; result: UserCardInfo };
  "mod.action": { args: { channel: string; login: string; action: ModAction }; result: void };
  "notify.pending": { args: {}; result: NotifyEvent[] };
  "notify.mark_seen": { args: { ids: string[] }; result: void };
  "notify.rules": { args: {}; result: WatchRule[] };
  // картинки бейджей Twitch для канала: «имя/версия» → картинка (глобальные + канала)
  "badges.list": { args: { channel: string }; result: Record<string, BadgeImage> };
  // ввод: свои команды профиля → плейсхолдеры → встроенные команды (/me /timeout /ban /join…) → чат
  "input.submit": { args: { channel: string; text: string; reply_parent_id: string | null }; result: CoreResult<Submitted> };
  "input.commands": { args: {}; result: InputHelp };
  // последнее состояние соединений чтения/записи (поток irc.connection шлёт изменения)
  "irc.status": { args: {}; result: Streams["irc.connection"][] };
  // предпросмотр ссылки (страницу открывает ядро, только при включённом link_previews)
  "links.preview": { args: { url: string }; result: CoreResult<LinkPreview> };
  // загрузка файла на сайт из настроек «Загрузчик файлов»
  "files.upload": { args: { name: string; mime: string; data_base64: string }; result: CoreResult<Uploaded> };
};

export type Streams = {
  // есть в ядре: поток «chat» (элементы ChatItem), в интерфейс через Tauri Channel
  chat: ChatItem;
  "settings.changed": Settings;
  "profiles.changed": Profile;
  "accounts.changed": Account[];
  // ПРЕДЛОЖЕНО
  "channels.changed": ChannelInfo;      // эфир, зрители, ROOMSTATE, счётчики
  "pins.changed": { channel: string; pin: PinnedMessage | null };
  "notify.event": NotifyEvent;
  "emotes.changed": { channel: string | null }; // null — глобальные наборы
  "badges.changed": { channel: string | null }; // null — глобальные (перечитать все каналы)
  "irc.connection": { kind: "read" | "write"; state: "connected" | "reconnecting" | "offline"; detail: string | null; login: string | null; since: number };
};

export type BadgeImage = { title: string; url: string; url_2x: string };

/** Как serde сериализует Result<T, String> из Rust. */
export type CoreResult<T> = { Ok: T } | { Err: string };

export interface CoreBridge {
  call<K extends keyof Requests>(name: K, args: Requests[K]["args"]): Promise<Requests[K]["result"]>;
  on<K extends keyof Streams>(name: K, fn: (payload: Streams[K]) => void): () => void;
}
