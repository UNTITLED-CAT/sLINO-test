// Тестовые данные. Поля ChatItem/Profile/Settings строго по типам ядра (src/types/*),
// а ChannelInfo/PinnedMessage — по придуманным src/types/needed.ts.
import type { Account } from "../types/Account";
import type { Author } from "../types/Author";
import type { Badge } from "../types/Badge";
import type { ChatItem } from "../types/ChatItem";
import type { ChatMessage } from "../types/ChatMessage";
import type { Fragment } from "../types/Fragment";
import type { Highlight } from "../types/Highlight";
import type { MessageKind } from "../types/MessageKind";
import type { Profile } from "../types/Profile";
import type { ReplyTo } from "../types/ReplyTo";
import type { Settings } from "../types/Settings";
import type { ChannelInfo, PinnedMessage, WatchRule } from "../types/needed";
import { EMOTE_ART } from "./emotes";

export const SELF_LOGIN = "bobrito";

export const settings: Settings = {
  timestamps: true, timestamp_format: "%H:%M", colors: true, colorize_nicknames: true, links: true,
  max_messages: 500, max_highlight_colors: 3, highlight_self: true, self_highlight_color: "#ff4d6d", badges: true,
  history_on_join: true, history_limit: 200,
};

export const profiles: Profile[] = [
  {
    name: "Бобр", account: "53261748",
    channels: ["meowkalka", "manul_live", "slino_dev", "bobrito"], active_channel: "meowkalka",
    highlights: [
      { pattern: "slino", color: "#ffb02e", alert: false, sound: false, regex: false, case_sensitive: false },
      { pattern: "стрим", color: "#3fa7ff", alert: true, sound: true, regex: false, case_sensitive: false,
        condition: { not: { any: [{ author: ["nightbot"] }, { is_reply: true }] } } },
      { pattern: "баг(и|ов)?", color: "#2bd47d", alert: false, sound: false, regex: true, case_sensitive: false },
    ],
    ignored_users: ["spam_bot_9000"], ignored_phrases: [], user_colors: { meowkalka: "#c792ff" }, pins: {}, anonymous: false, channel_meta: {},
  },
  {
    name: "Модерка", account: "99000111", channels: ["slino_dev"], active_channel: "slino_dev",
    highlights: [], ignored_users: [], ignored_phrases: [], user_colors: {}, pins: {}, anonymous: false, channel_meta: {},
  },
];

/** Аккаунты (без токенов). «Аноним» — это не профиль, а профиль с account: null. */
export const accounts: Account[] = [
  { user_id: "53261748", login: "bobrito", client_id: "chatterino-client" },
  { user_id: "99000111", login: "bobr_mod", client_id: "chatterino-client" },
];

const A = (login: string, display: string, color: string | null): Author => ({
  id: "u_" + login, login, display_name: display, color, color_source: color ? "twitch" : "palette",
});

export const authors = {
  self: A(SELF_LOGIN, "Бобрито", "#5aa9ff"),
  meow: A("meowkalka", "Мяукалка", "#c792ff"),
  manul: A("bozhenka_manul", "Боженька_манул", "#ff7a59"),
  kot: A("kot_v_sapogah", "кот_в_сапогах", "#2e8b57"),
  dev: A("rustacean42", "rustacean42", "#ff6b00"),
  mod: A("strict_mod", "StrictMod", "#00b5ad"),
  vip: A("vip_lisa", "Лиса", "#ff4fa3"),
  newbie: A("first_timer", "first_timer", null),
  sub: A("subchik", "Сабчик", "#8a2be2"),
};

const B = (...names: string[]): Badge[] => names.map((n) => ({ name: n, version: "1" }));

/** Разбивка текста на фрагменты — в настоящем клиенте это делает ядро. */
export function fragmentize(text: string): Fragment[] {
  const out: Fragment[] = [];
  let buf = "";
  const flush = () => { if (buf) { out.push({ type: "text", text: buf }); buf = ""; } };
  for (const word of text.split(/(\s+)/)) {
    const art = EMOTE_ART[word];
    if (art) {
      flush();
      out.push({ type: "emote", provider: art.provider, id: word, name: word, url: art.url, page_url: "#", zero_width: !!art.zw });
    } else if (/^@\w+$/.test(word)) {
      flush(); out.push({ type: "mention", text: word, login: word.slice(1).toLowerCase() });
    } else if (/^https?:\/\//.test(word)) {
      flush(); out.push({ type: "link", text: word.replace(/^https?:\/\//, ""), url: word });
    } else buf += word;
  }
  flush();
  return out;
}

/** Подсветка по правилам профиля — тоже работа ядра, здесь заглушка. */
export function highlightFor(text: string, profile: Profile, mentionsSelf: boolean): Highlight | null {
  const colors: string[] = [];
  const matched: string[] = [];
  let sound = false, alert = false;
  if (mentionsSelf && settings.highlight_self) { colors.push(settings.self_highlight_color); matched.push("мой ник"); }
  for (const r of profile.highlights) {
    if (text.toLowerCase().includes(r.pattern.toLowerCase()) && !colors.includes(r.color)) {
      colors.push(r.color); matched.push(r.pattern); sound ||= r.sound; alert ||= r.alert;
    }
  }
  if (!colors.length) return null;
  return { colors: colors.slice(0, settings.max_highlight_colors), sound, alert, matched };
}

let seq = 0;
const T0 = Date.UTC(2026, 11, 9, 11, 40);

type MsgOpts = {
  badges?: string[]; kind?: MessageKind; system_text?: string; reply?: ChatMessage; replyTo?: ReplyTo;
  first?: boolean; deleted?: boolean; historic?: boolean; channel?: string; at?: number;
};

export function makeMessage(author: Author, text: string, o: MsgOpts = {}): ChatMessage {
  const reply_to: ReplyTo | null = o.replyTo ?? (o.reply
    ? { id: o.reply.id, login: o.reply.author.login, display_name: o.reply.author.display_name, body: o.reply.text }
    : null);
  const mentions_self = new RegExp(`@${SELF_LOGIN}\\b`, "i").test(text) || (reply_to?.login === SELF_LOGIN && author.login !== SELF_LOGIN);
  return {
    id: "m" + ++seq,
    channel: o.channel ?? "meowkalka",
    timestamp: o.at ?? T0 + seq * 23_000,
    kind: o.kind ?? "chat",
    author,
    badges: B(...(o.badges ?? [])),
    system_text: o.system_text ?? null,
    text,
    fragments: fragmentize(text),
    reply_to,
    flags: {
      highlighted: false, first_message: !!o.first, from_self: author.login === SELF_LOGIN,
      mentions_self, deleted: !!o.deleted, historic: !!o.historic,
    },
    highlight: highlightFor(text, profiles[0], mentions_self),
  };
}

const item = (m: ChatMessage): ChatItem => ({ type: "message", ...m });

function meowkalkaFeed(): ChatItem[] {
  const a = authors;
  const m: ChatMessage[] = [];
  const push = (x: ChatMessage) => (m.push(x), x);
  push(makeMessage(a.meow, "", { kind: "system", system_text: "Вы подключились к чату meowkalka" }));
  push(makeMessage(a.meow, "всем привет, стрим через 10 минут bobrHi", { badges: ["broadcaster", "subscriber"] }));
  push(makeMessage(a.kot, "мяу meowYes meowYes", { badges: ["subscriber"] }));
  const q = push(makeMessage(a.manul, "о, живое", {}));
  const r1 = push(makeMessage(a.self, "твой или старый?", { reply: q, badges: ["subscriber"] }));
  push(makeMessage(a.manul, "старый", { reply: r1 }));
  push(makeMessage(a.manul, "9 дней? мдеее sadge", {}));
  push(makeMessage(a.sub, "год с вами slinoHype partyHat", { kind: "user_notice", badges: ["subscriber"], system_text: "Сабчик подписался на 12 месяцев подряд!" }));
  const q2 = push(makeMessage(a.dev, "кстати новый sLINO собрал, ядро на Rust летает", { badges: ["vip"] }));
  push(makeMessage(a.self, "@rustacean42 а интерфейс уже есть? coolBobr", { reply: q2 }));
  push(makeMessage(a.dev, "@bobrito пока только консоль, макет вот делают https://github.com/UNTITLED-CAT/sLINO-test", { badges: ["vip"] }));
  push(makeMessage(a.newbie, "а что тут происходит?", { first: true }));
  push(makeMessage(a.mod, "@first_timer тут ждут стрим и обсуждают клиенты для чата", { badges: ["moderator"] }));
  push(makeMessage(a.vip, "танцует под музыку", { kind: "action", badges: ["vip"] }));
  push(makeMessage(a.kot, "нашёл баг: эмоут partyHat без шапки... стоп, так и задумано LULz", { badges: ["subscriber"] }));
  push(makeMessage(a.manul, "manulStare", {}));
  push(makeMessage(a.manul, "manulStare manulStare", {}));
  push(makeMessage(a.newbie, "купите дешёвых зрителей тут", { deleted: true }));
  push(makeMessage(a.mod, "", { kind: "system", system_text: "first_timer получил таймаут на 600 с." }));
  const q3 = push(makeMessage(a.meow, "@bobrito ты на стрим придёшь вечером?", { badges: ["broadcaster", "subscriber"] }));
  push(makeMessage(a.self, "конечно, уже с sLINO буду сидеть slinoHype", { reply: q3, badges: ["subscriber"] }));
  push(makeMessage(a.vip, "особенно когда на 90% стримов доставка эмоутов ~день heartEyes", { badges: ["vip"] }));
  push(makeMessage(a.kot, "LULz LULz LULz", { badges: ["subscriber"] }));
  push(makeMessage(a.kot, "@bozhenka_manul всё ещё живое?", { reply: q, badges: ["subscriber"] }));
  push(makeMessage(a.dev, "в slino хайлайты полосками, смотрите какие цвета", { badges: ["vip"] }));
  push(makeMessage(a.mod, "напоминаю правила: без спама и рекламы okHand", { badges: ["moderator"] }));
  push(makeMessage(a.meow, "всё, запускаю стрим bobrHi bobrHi", { badges: ["broadcaster", "subscriber"] }));
  return m.map(item);
}

function shortFeed(channel: string, lines: [Author, string, string[]?][]): ChatItem[] {
  return lines.map(([au, t, b]) => item(makeMessage(au, t, { channel, badges: b })));
}

export function initialFeeds(): Record<string, ChatItem[]> {
  const a = authors;
  return {
    meowkalka: meowkalkaFeed(),
    manul_live: shortFeed("manul_live", [
      [a.manul, "доброе утро manulStare", ["broadcaster"]],
      [a.kot, "утро meowYes"],
      [a.self, "@bozhenka_manul а стрим сегодня будет?"],
      [a.kot, "мне кажется будет meowYes"],
      [a.manul, "@bobrito будет, в 15:00 manulStare", ["broadcaster"]],
    ]),
    slino_dev: shortFeed("slino_dev", [
      [a.dev, "собрал slino под windows, артефакт в Actions", ["broadcaster"]],
      [a.mod, "проверил, баг с переподключением ушёл okHand", ["moderator"]],
    ]),
    bobrito: shortFeed("bobrito", [[a.self, "тестирую свой канал bobrHi", ["broadcaster"]]]),
  };
}

const now = Date.UTC(2026, 11, 9, 11, 52);

export const channelInfos: ChannelInfo[] = [
  { login: "meowkalka", display_name: "Мяукалка", live: true, title: "Скоро! Новый стрим на канале", category: "Just Chatting", viewers: 84, started_at: now - 47 * 60_000, unread: 0, mentions: 0, language: "ru", tags: ["Русский", "Общение", "Подписчики"], modes: { slow_seconds: 3, followers_minutes: 10, subs_only: false, emote_only: false, unique: false }, watched: true, self_is_mod: true, alias: null, muted: false, live_alert: true },
  { login: "manul_live", display_name: "Боженька_манул", live: false, title: "Смотрим в камеру 8 часов", category: "Animals", viewers: null, started_at: null, unread: 3, mentions: 1, language: "ru", tags: ["Животные"], modes: { slow_seconds: null, followers_minutes: null, subs_only: false, emote_only: false, unique: false }, watched: true, self_is_mod: false, alias: null, muted: false, live_alert: true },
  { login: "slino_dev", display_name: "slino_dev", live: true, title: "Пишем ядро на Rust", category: "Software and Game Development", viewers: 12, started_at: now - 130 * 60_000, unread: 17, mentions: 0, language: "ru", tags: ["Rust", "Программирование"], modes: { slow_seconds: null, followers_minutes: 0, subs_only: false, emote_only: false, unique: true }, watched: true, self_is_mod: true, alias: null, muted: false, live_alert: true },
  { login: "bobrito", display_name: "Бобрито", live: false, title: null, category: null, viewers: null, started_at: null, unread: 0, mentions: 0, language: null, tags: [], modes: { slow_seconds: null, followers_minutes: null, subs_only: false, emote_only: false, unique: false }, watched: false, self_is_mod: false, alias: null, muted: false, live_alert: false },
];

export const pins: Record<string, PinnedMessage> = {
  meowkalka: {
    id: "p1", channel: "meowkalka", author_login: "meowkalka", author_display_name: "Мяукалка", author_color: "#c792ff",
    text: "Новый стрим на канале! Сегодня в 19:00 по Москве играем с подписчиками. Правила: без спойлеров и спама, моды банят сразу. Ссылка на дискорд в описании.",
    pinned_by: "StrictMod", starts_at: now - 20 * 60_000, ends_at: now + 40 * 60_000,
  },
  slino_dev: {
    id: "p2", channel: "slino_dev", author_login: "rustacean42", author_display_name: "rustacean42", author_color: "#ff6b00",
    text: "Сборки sLINO лежат в Actions. Баги пишите с тегом [баг].",
    pinned_by: "rustacean42", starts_at: now - 3600_000, ends_at: null,
  },
};

/** Правила наблюдения (что зажигает □ и △). Пример того, как могут выглядеть «полноценные» условия. */
export const watchRules: WatchRule[] = [
  { id: "w1", name: "Упоминание или ответ мне", channels: "all", signal: "ping", enabled: true,
    when: { any: [{ text_regex: "@bobrito\\b" }, { highlight: "мой ник" }] } },
  { id: "w2", name: "Стример пишет в чат", channels: ["slino_dev", "manul_live"], signal: "activity", enabled: true,
    when: { all: [{ author_role: "broadcaster" }, { cooldown_seconds: 300 }] } },
  { id: "w3", name: "Начался стрим", channels: "all", signal: "activity", enabled: true, when: { stream: "online" } },
  { id: "w4", name: "Чат оживился", channels: ["meowkalka"], signal: "activity", enabled: true,
    when: { all: [{ rate_over: { messages: 30, per_seconds: 60 } }, { not: { author: ["spam_bot_9000"] } }] } },
  { id: "w5", name: "Розыгрыш от модера", channels: "all", signal: "ping", enabled: true,
    when: { all: [{ any: [{ author_role: "moderator" }, { author_role: "broadcaster" }] }, { text_contains: "розыгрыш" }] } },
];
