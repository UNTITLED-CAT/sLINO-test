// Заглушка ядра: ведёт себя как настоящее ядро за мостом (асинхронные ответы, поток chat, эхо своих сообщений).
import type { ChatItem } from "../types/ChatItem";
import type { ChatMessage } from "../types/ChatMessage";
import type { ChannelInfo, ChannelSearchHit, NotifyEvent, PinnedMessage, UserCardInfo } from "../types/needed";
import type { Author } from "../types/Author";
import { accounts, authors, channelInfos, initialFeeds, makeMessage, pins, profiles, settings, SELF_LOGIN, watchRules } from "../mock/data";
import { EMOTE_SETS } from "../mock/emotes";
import type { CoreBridge, CoreResult, Requests, Streams } from "./bridge";
import SCHEMA from "./settings-schema.json";
import type { SettingsSchema } from "../types/SettingsSchema";
import type { Field } from "../types/Field";
import type { Profile } from "../types/Profile";
import type { Submitted } from "../types/Submitted";
import type { LinkPreview } from "../types/LinkPreview";

const feeds: Record<string, ChatItem[]> = initialFeeds();
const listeners: { [K in keyof Streams]?: ((p: Streams[K]) => void)[] } = {};
const emit = <K extends keyof Streams>(name: K, payload: Streams[K]) =>
  (listeners[name] as ((p: Streams[K]) => void)[] | undefined)?.forEach((fn) => fn(payload));

const msgs = (ch: string) => (feeds[ch] ?? []).filter((i) => i.type === "message") as unknown as ChatMessage[];
const pushChat = (m: ChatMessage) => {
  const item: ChatItem = { type: "message", ...m };
  (feeds[m.channel] ??= []).push(item);
  emit("chat", item);
};

let evSeq = 0;
const ev = (channel: string, m: ChatMessage | undefined, signal: NotifyEvent["signal"], rule: string): NotifyEvent => ({
  id: "e" + ++evSeq, channel, message_id: m?.id ?? null, signal, rule, at: m?.timestamp ?? Date.now(), seen: false,
});
const pendingEvents: NotifyEvent[] = [
  ev("slino_dev", msgs("slino_dev").find((m) => m.author.login === "rustacean42"), "activity", "Стример пишет в чат"),
  ev("manul_live", msgs("manul_live").find((m) => m.flags.mentions_self), "ping", "Упоминание или ответ мне"),
];

// Заглушки Helix, детерминированные по логину.
const hash = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
function userCard(channel: string, login: string): UserCardInfo {
  const h = hash(login);
  const last = msgs(channel).filter((m) => m.author.login === login).at(-1);
  const created = Date.UTC(2014 + (h % 6), h % 12, 1 + (h % 27));
  const isMod = channelInfos.find((c) => c.login === channel)?.self_is_mod ?? false;
  return {
    login, display_name: last?.author.display_name ?? login, user_id: String(100000 + (h % 900000)), avatar_url: null,
    color: last?.author.color ?? null, created_at: created,
    followed_at: h % 5 ? Date.UTC(2020 + ((h >>> 3) % 6), (h >>> 3) % 12, 1 + ((h >>> 3) % 27)) : null,
    sub_months: last?.badges.some((b) => b.name === "subscriber") ? (h % 30) + 1 : null,
    sub_tier: last?.badges.some((b) => b.name === "subscriber") ? (((h % 3) + 1) as 1 | 2 | 3) : null,
    badges: last?.badges.map((b) => b.name) ?? [],
    mod_log: isMod && h % 3 === 0 ? [{ at: Date.now() - 86_400_000, action: "таймаут 600 с", by: "StrictMod" }] : [],
    banned: isMod && bans.has(channel + "/" + login),
  };
}

/** Кого я забанил (в настоящем ядре — из CLEARCHAT / Helix moderation/banned). */
const bans = new Set<string>(["meowkalka/spam_bot_9000"]);

/** «Twitch»: каналы, которые находит поиск. */
const DIRECTORY: ChannelSearchHit[] = [
  { login: "meowkalka", display_name: "Мяукалка", live: true, category: "Just Chatting" },
  { login: "manul_live", display_name: "Боженька_манул", live: false, category: "Animals" },
  { login: "slino_dev", display_name: "slino_dev", live: true, category: "Software and Game Development" },
  { login: "bobrito", display_name: "Бобрито", live: false, category: null },
  { login: "rustacean42", display_name: "rustacean42", live: true, category: "Software and Game Development" },
  { login: "kot_v_sapogah", display_name: "Кот_в_сапогах", live: false, category: "Minecraft" },
  { login: "strictmod", display_name: "StrictMod", live: false, category: null },
  { login: "manulfan", display_name: "manulfan", live: true, category: "Animals" },
  { login: "meowcraft", display_name: "MeowCraft", live: true, category: "Minecraft" },
  { login: "bobr_kurwa", display_name: "bobr_kurwa", live: false, category: "Just Chatting" },
];
const infoOf = (login: string): ChannelInfo => {
  const known = channelInfos.find((c) => c.login === login);
  if (known) return structuredClone(known);
  const d = DIRECTORY.find((x) => x.login === login);
  const info: ChannelInfo = {
    login, display_name: d?.display_name ?? login, live: d?.live ?? false, title: d?.live ? "Стрим" : null, category: d?.category ?? null,
    viewers: d?.live ? 40 + (hash(login) % 900) : null, started_at: d?.live ? Date.now() - (hash(login) % 200) * 60_000 : null,
    unread: 0, mentions: 0, language: "ru", tags: [], watched: false, self_is_mod: false, alias: null, muted: false, live_alert: false,
    modes: { slow_seconds: null, followers_minutes: null, subs_only: false, emote_only: false, unique: false },
  };
  channelInfos.push(info);
  return structuredClone(info);
};
const profileByName = (name: string) => profiles.find((p) => p.name === name)!;

const later = <T>(v: T) => new Promise<T>((r) => setTimeout(() => r(v), 0));

const handlers: Partial<{ [K in keyof Requests]: (a: Requests[K]["args"]) => Requests[K]["result"] }> = {
  "chat.history": ({ channel, limit }) => (feeds[channel] ?? []).slice(-limit),
  "irc.send": ({ channel, text, reply_parent_id }) => {
    const parent = reply_parent_id ? msgs(channel).find((m) => m.id === reply_parent_id) : undefined;
    // настоящий Twitch вернёт своё сообщение эхом; ядро прогонит его через конвейер
    setTimeout(() => pushChat(makeMessage(authors.self, text, {
      channel, at: Date.now(),
      replyTo: parent ? { id: parent.id, login: parent.author.login, display_name: parent.author.display_name, body: parent.text } : undefined,
    })), 60);
  },
  "profiles.list": () => structuredClone(profiles),
  "profiles.active": () => structuredClone(profiles[0] ?? null),
  "settings.get": () => structuredClone(settings),
  "channels.info": ({ channels }) => channels.map(infoOf),
  "profiles.channels.add": ({ profile, channel, index }) => {
    const p = profileByName(profile);
    if (!p.channels.includes(channel)) p.channels.splice(index ?? p.channels.length, 0, channel);
    // ядро делает JOIN и отдаёт историю; в заглушке канал просто пустой
    if (!feeds[channel]) {
      feeds[channel] = [];
      pushChat(makeMessage(authors.self, "", { channel, at: Date.now(), kind: "system", system_text: "Вы подключились к чату " + channel }));
    }
    return infoOf(channel);
  },
  "profiles.channels.remove": ({ profile, channel }) => {
    const p = profileByName(profile);
    p.channels = p.channels.filter((c) => c !== channel); // ядро делает PART, если канал не нужен другим окнам
  },
  "profiles.channels.move": ({ profile, channel, to }) => {
    const p = profileByName(profile);
    p.channels = p.channels.filter((c) => c !== channel);
    p.channels.splice(to, 0, channel);
  },
  "channels.update": ({ channel, patch }) => {
    const c = channelInfos.find((x) => x.login === channel)!;
    Object.assign(c, patch);
    return structuredClone(c);
  },
  "channels.search": ({ query }) => {
    const q = query.toLowerCase();
    return DIRECTORY.filter((d) => d.login.includes(q) || d.display_name.toLowerCase().includes(q)).slice(0, 6);
  },
  "irc.rejoin": () => {},
  "channels.mark_read": () => {},
  "emotes.list": () => EMOTE_SETS,
  "users.card": ({ channel, login }) => userCard(channel, login),
  "mod.action": ({ channel, login, action }) => {
    if (action.kind === "ban") bans.add(channel + "/" + login);
    if (action.kind === "unban") bans.delete(channel + "/" + login);
  },
  "notify.pending": () => pendingEvents.filter((e) => !e.seen),
  "notify.mark_seen": ({ ids }) => pendingEvents.forEach((e) => { if (ids.includes(e.id)) e.seen = true; }),
  "notify.rules": () => watchRules,
  "badges.list": () => ({}),
  // макет: упрощённая копия модуля input ядра (свои команды, {channel} {me} {1}, /me /help)
  "input.submit": ({ channel, text, reply_parent_id }) => {
    const p = profiles.find((x) => x.name === activeProfile) ?? profiles[0];
    const words = text.trim().split(/\s+/);
    const cmd = p.commands.find((c) => c.enabled && c.trigger.toLowerCase() === words[0].toLowerCase());
    const fill = (t: string, args: string[] | null) => t.replace(/\{(\w+\+?)\}/g, (all, k: string) =>
      k === "channel" ? channel : k === "me" ? SELF_LOGIN : args && /^\d+$/.test(k) ? args[+k - 1] ?? "" : args && /^\d+\+$/.test(k) ? args.slice(+k.slice(0, -1) - 1).join(" ") : all);
    let out = cmd ? fill(cmd.text, words.slice(1)) : fill(text.trim(), null);
    if (out.startsWith("/me ")) out = "\u0001ACTION " + out.slice(4) + "\u0001";
    else if (out === "/help") return ok({ kind: "local", text: "/me текст — от третьего лица\n/timeout ник [время] — таймаут\n/ban ник — бан" } as Submitted);
    else if (out.startsWith("/")) return err(`неизвестная команда ${out.split(" ")[0]}. /help — список`);
    handlers["irc.send"]!({ channel, text: out, reply_parent_id });
    return ok({ kind: "sent" } as Submitted);
  },
  "irc.status": () => [],
  "input.commands": () => ({
    commands: [
      ...profiles[0].commands.map((c) => ({ name: c.trigger, args: "", description: c.text, custom: true })),
      { name: "/me", args: "текст", description: "сообщение от третьего лица", custom: false },
      { name: "/timeout", args: "ник [время]", description: "таймаут: 600, 30s, 10m, 1h", custom: false },
      { name: "/help", args: "", description: "список команд", custom: false },
    ],
    placeholders: [["{channel}", "канал"], ["{me}", "свой ник"], ["{1}", "слово после команды"]],
  }),
  "links.preview": ({ url }) => ok({
    url, kind: /\.(png|jpe?g|gif|webp)$/i.test(url) ? "image" : "page", site: new URL(url.includes("://") ? url : "https://" + url).hostname,
    title: "Заголовок страницы (макет)", description: "Так выглядит предпросмотр ссылки: описание страницы из её Open Graph.", image: null, content_type: "text/html", size: null,
  } as LinkPreview),
  "files.upload": ({ name }) => (settings.uploader_url ? ok({ link: "https://files.example/" + encodeURIComponent(name), delete_link: null }) : err("загрузчик не настроен: Настройки → Загрузчик файлов")),
};

// ---------- настройки, профили, аккаунты ----------
const schema = SCHEMA as unknown as SettingsSchema;
let activeProfile = profiles[0].name;
const active = () => profiles.find((p) => p.name === activeProfile)!;
const ok = <T>(v: T): CoreResult<T> => ({ Ok: v });
const err = (e: string): CoreResult<never> => ({ Err: e });
const fieldOf = (scope: "app" | "profile", key: string): Field | undefined =>
  schema.sections.filter((s) => s.scope === scope).flatMap((s) => s.fields).find((f) => f.key === key);
/** Проверка значения по схеме, как это делает ядро. */
function check(f: Field, v: unknown): string | null {
  const k = f.kind;
  if (v === null || v === undefined) return f.optional ? null : `«${f.label}»: нужно значение`;
  switch (k.type) {
    case "bool": return typeof v === "boolean" ? null : "ожидается да/нет";
    case "int": return typeof v !== "number" || !Number.isInteger(v) ? "ожидается целое число"
      : k.min !== null && v < k.min ? `«${f.label}»: не меньше ${k.min}` : k.max !== null && v > k.max ? `«${f.label}»: не больше ${k.max}` : null;
    case "text": return typeof v !== "string" ? "ожидается текст" : k.max_len !== null && v.length > k.max_len ? `«${f.label}»: не длиннее ${k.max_len}` : null;
    case "color": return typeof v === "string" && /^#([0-9a-f]{6}|[0-9a-f]{8})$/i.test(v) ? null : `«${f.label}»: цвет вида #rrggbb`;
    case "table": {
      if (!Array.isArray(v)) return "ожидается список";
      for (const row of v) for (const c of k.columns) { const e = check(c, (row as Record<string, unknown>)[c.key]); if (e) return e; }
      return null;
    }
    default: return null;
  }
}
const ACCOUNTS = accounts;
const migrate = (from: Profile, to: Profile, parts: string[], mode: "merge" | "replace") => {
  const uniq = <T>(a: T[]) => [...new Set(a)];
  if (parts.includes("channels")) to.channels = mode === "replace" ? [...from.channels] : uniq([...to.channels, ...from.channels]);
  if (parts.includes("highlights")) to.highlights = mode === "replace" ? structuredClone(from.highlights)
    : [...to.highlights, ...structuredClone(from.highlights).filter((h) => !to.highlights.some((x) => x.pattern === h.pattern))];
  if (parts.includes("ignores")) {
    to.ignored_users = mode === "replace" ? [...from.ignored_users] : uniq([...to.ignored_users, ...from.ignored_users]);
    to.ignored_phrases = mode === "replace" ? [...from.ignored_phrases] : uniq([...to.ignored_phrases, ...from.ignored_phrases]);
  }
  if (parts.includes("pins")) to.pins = mode === "replace" ? structuredClone(from.pins) : { ...structuredClone(from.pins), ...to.pins };
  if (parts.includes("user_colors")) to.user_colors = mode === "replace" ? { ...from.user_colors } : { ...from.user_colors, ...to.user_colors };
};

Object.assign(handlers, {
  "settings.schema": () => schema,
  "settings.set": ({ key, value }: { key: string; value: string }) => {
    const f = fieldOf("app", key);
    if (!f) return err(`нет такой настройки: ${key}`);
    let v: unknown;
    try { v = JSON.parse(value); } catch { v = value; }
    const e = check(f, v);
    if (e) return err(e);
    (settings as Record<string, unknown>)[key] = v;
    emit("settings.changed", structuredClone(settings));
    return ok(structuredClone(settings));
  },
  "profiles.set": ({ key, value }: { key: string; value: string }) => {
    const f = fieldOf("profile", key);
    if (!f) return err(`нет такого поля профиля: ${key}`);
    let v: unknown;
    try { v = JSON.parse(value); } catch { return err("значение должно быть JSON"); }
    const e = check(f, v);
    if (e) return err(e);
    (active() as Record<string, unknown>)[key] = v;
    return ok(structuredClone(active()));
  },
  "profiles.use": ({ name }: { name: string }) => { activeProfile = name; },
  "profiles.create": ({ name }: { name: string }) => {
    name = name.trim();
    if (!name) return err("пустое имя");
    if (profiles.some((p) => p.name === name)) return err(`профиль «${name}» уже есть`);
    profiles.push({ name, account: null, channels: [], active_channel: null, highlights: [], ignored_users: [], ignored_phrases: [], user_colors: {}, pins: {}, anonymous: false, channel_meta: {}, watch_rules: [], commands: [] });
    return ok(null);
  },
  "profiles.copy": ({ from, name }: { from: string; name: string }) => {
    const src = profiles.find((p) => p.name === from);
    if (!src) return err("нет профиля " + from);
    if (profiles.some((p) => p.name === name)) return err(`профиль «${name}» уже есть`);
    profiles.push({ ...structuredClone(src), name, account: null });
    return ok(null);
  },
  "profiles.delete": ({ name }: { name: string }) => {
    if (name === activeProfile) return err("нельзя удалить активный профиль");
    const i = profiles.findIndex((p) => p.name === name);
    if (i < 0) return err("нет профиля " + name);
    profiles.splice(i, 1);
    return ok(null);
  },
  "profiles.set_account": ({ profile, account }: { profile: string; account: string | null }) => {
    const p = profiles.find((x) => x.name === profile);
    if (!p) return err("нет профиля " + profile);
    if (account && !ACCOUNTS.some((a) => a.user_id === account)) return err("нет такого аккаунта");
    p.account = account; // ядро переподключается: аноним — justinfan, только чтение
    return ok(structuredClone(p));
  },
  "profiles.migrate": ({ from, to, parts, mode }: { from: string; to: string; parts: string[]; mode: "merge" | "replace" }) => {
    const a = profiles.find((p) => p.name === from), b = profiles.find((p) => p.name === to);
    if (!a || !b) return err("нет такого профиля");
    if (a === b) return err("выберите разные профили");
    migrate(a, b, parts, mode);
    return ok(structuredClone(b));
  },
  "profiles.set_anonymous": ({ profile, on }: { profile: string; on: boolean }) => {
    const p = profiles.find((x) => x.name === profile);
    if (!p) return err("нет профиля " + profile);
    p.anonymous = on; // ядро закрывает/открывает соединение записи
    setTimeout(() => emit("profiles.changed", structuredClone(p)), 0);
    return ok(null);
  },
  "accounts.list": () => structuredClone(ACCOUNTS),
  "accounts.add_login_string": ({ text }: { text: string }) => {
    // строка с chatterino.com/client_login: username=...;user_id=...;client_id=...;oauth_token=...
    const kv = Object.fromEntries(text.split(";").map((p) => p.trim().split("=")).filter((p) => p.length === 2));
    if (!kv.username || !kv.user_id || !kv.oauth_token) return err("это не строка входа: нужны username, user_id и oauth_token");
    const acc = { user_id: kv.user_id, login: kv.username, client_id: kv.client_id ?? "" };
    if (!ACCOUNTS.some((a) => a.user_id === acc.user_id)) ACCOUNTS.push(acc);
    emit("accounts.changed", structuredClone(ACCOUNTS));
    return ok(acc);
  },
  "accounts.import_leafyrino": () => {
    const found = [{ user_id: "77700042", login: "bobr_alt", client_id: "chatterino-client" }].filter((a) => !ACCOUNTS.some((x) => x.user_id === a.user_id));
    ACCOUNTS.push(...found);
    emit("accounts.changed", structuredClone(ACCOUNTS));
    return ok(found);
  },
  "accounts.remove": ({ user_id }: { user_id: string }) => {
    const i = ACCOUNTS.findIndex((a) => a.user_id === user_id);
    if (i < 0) return null;
    const [account] = ACCOUNTS.splice(i, 1);
    const detached = profiles.filter((p) => p.account === user_id).map((p) => { p.account = null; return p.name; });
    emit("accounts.changed", structuredClone(ACCOUNTS));
    return { account, detached_profiles: detached };
  },
  "pins.get": ({ channel }: { channel: string }) => pins[channel] ?? null,
  "pins.set_own": ({ channel, text, message_id }: { channel: string; text: string | null; message_id: string | null }) => {
    // свои закрепы лежат в профиле: Profile.pins[канал] = { text, message_id, at }
    const p = active();
    if (text === null) delete p.pins[channel];
    else p.pins[channel] = { text, message_id, at: Date.now() };
    return ok(structuredClone(p));
  },
});

export const mockCore: CoreBridge = {
  call: (name, args) => later((handlers[name] as (a: unknown) => never)(args)),
  on(name, fn) {
    const list = (listeners[name] ??= []) as unknown[];
    list.push(fn);
    return () => { list.splice(list.indexOf(fn), 1); };
  },
};

// ---------- только для демо на странице макета ----------
const LIVE_LINES: [Author, string, string[]][] = [
  [authors.kot, "LULz", ["subscriber"]], [authors.manul, "manulStare", []], [authors.vip, "ну наконец-то стрим meowYes", ["vip"]],
  [authors.sub, "slinoHype slinoHype", ["subscriber"]], [authors.newbie, "а когда розыгрыш?", []], [authors.dev, "чат летит, ядро держит coolBobr", ["vip"]],
  [authors.mod, "без спама в чате пожалуйста", ["moderator"]], [authors.kot, "heartEyes heartEyes", ["subscriber"]], [authors.vip, `@${SELF_LOGIN} ты тут?`, ["vip"]],
  [authors.manul, "sadge звук тихий", []], [authors.sub, "okHand", ["subscriber"]], [authors.kot, "мяу meowYes partyHat", ["subscriber"]],
];
let liveTimer: number | undefined, liveI = 0;
export function demoLive(on: boolean, channel: () => string) {
  if (liveTimer) window.clearInterval(liveTimer);
  liveTimer = on ? window.setInterval(() => {
    const [au, text, badges] = LIVE_LINES[liveI++ % LIVE_LINES.length];
    pushChat(makeMessage(au, text, { channel: channel(), at: Date.now(), badges }));
  }, 800) : undefined;
}

const SIM: Record<"activity" | "ping", [string, Author, string, string][]> = {
  activity: [
    ["slino_dev", authors.dev, "запушил фикс переподключения, проверяйте", "Стример пишет в чат"],
    ["meowkalka", authors.kot, "чат резко ожил LULz LULz", "Чат оживился"],
    ["manul_live", authors.manul, "камеру поправил manulStare", "Стример пишет в чат"],
  ],
  ping: [
    ["slino_dev", authors.mod, `@${SELF_LOGIN} глянь баг в трекере`, "Упоминание или ответ мне"],
    ["manul_live", authors.mod, `розыгрыш через 5 минут, @${SELF_LOGIN} ты участвуешь?`, "Розыгрыш от модера"],
    ["meowkalka", authors.meow, `@${SELF_LOGIN} заходи на стрим bobrHi`, "Упоминание или ответ мне"],
  ],
};
const simIdx = { activity: 0, ping: 0 };
/** Демо: в другой канал прилетает сообщение, ядро считает правила и шлёт notify.event. */
export function demoSimulate(kind: "activity" | "ping", currentChannel: string) {
  const opts = SIM[kind].filter(([ch]) => ch !== currentChannel);
  const [ch, au, text, rule] = opts[simIdx[kind]++ % opts.length];
  const m = makeMessage(au, text, { channel: ch, at: Date.now() });
  pushChat(m);
  const e = ev(ch, m, kind, rule);
  pendingEvents.push(e);
  emit("notify.event", e);
}
