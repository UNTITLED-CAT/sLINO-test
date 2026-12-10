// Всё состояние интерфейса в одном месте (разумная централизация).
// Данные приходят ТОЛЬКО из ядра через мост (core), сюда ничего не подмешивается из заглушек напрямую.
import { createStore, produce, reconcile } from "solid-js/store";
import type { ChatItem } from "./types/ChatItem";
import type { ChatMessage } from "./types/ChatMessage";
import type { Profile } from "./types/Profile";
import type { Account } from "./types/Account";
import type { Settings } from "./types/Settings";
import type { ReplyTo } from "./types/ReplyTo";
import type { ChannelInfo, ChannelPatch, EmoteSet, ModAction, NotifyEvent, PinnedMessage, Signal, WatchRule } from "./types/needed";
import type { BadgeImage, CoreBridge, Streams } from "./core/bridge";
import { demoLive, demoSimulate, mockCore } from "./core/mock";
import { authors, makeMessage } from "./mock/data";
import { away, beep, flash, osNotify } from "./core/signals";
import type { InputHelp } from "./types/InputHelp";
import type { LinkPreview } from "./types/LinkPreview";
import { isApp, tauriCore, view } from "./core/tauri";

/** Единственная точка подключения ядра. Для Tauri сюда встанет tauriCore. */
export const core: CoreBridge = isApp ? tauriCore : mockCore;

/** Взаимоисключающие слои поверх чата. Красное, зелёное и ⋮ никогда не открыты вместе. */
export type Overlay = "none" | "channels" | "emotes" | "more";

export const [ui, setUi] = createStore({
  overlay: "none" as Overlay,
  pinExpanded: false,
  pinHidden: false,
  /** кнопки при наведении на сообщение: код оставлен, по умолчанию выключены */
  hoverActions: false,
  sketchColors: false,
  profile: 0,
  channel: "meowkalka",
  draft: "",
  autoplay: false,
  scene: 1 as 1 | 2 | 3 | 4,
  /** id сообщения, к которому надо прокрутить ленту и мигнуть им */
  focus: null as string | null,
  /** открыто / свёрнуто (клик по ✕) / закрыто (Shift+клик или ПКМ по ✕) */
  win: "open" as "open" | "minimized" | "closed",
  greenTab: "emotes" as "emotes" | "more",
  /** ответ, на который пишем (плашка над полем ввода) */
  reply: null as ReplyTo | null,
  /** отдельные окна: карточка пользователя и тред */
  userCard: null as string | null,
  thread: null as string | null,
  /** меню по ПКМ: на сообщении или на канале в красном окне. x, y — координаты курсора на экране */
  ctx: null as { kind: "message" | "channel"; id: string; x: number; y: number } | null,
  /** короткая всплывашка «скопировано» и т. п., можно с кнопкой (например «Вернуть») */
  toast: null as { text: string; action?: { label: string; run: () => void } } | null,
  /** канал, который сейчас переименовывают в красном окне */
  renaming: null as string | null,
  /** окно настроек: null — закрыто, иначе id раздела схемы */
  settings: null as string | null,
  /** чаты, открытые отдельными окнами (в Tauri — отдельные WebviewWindow) */
  popouts: [] as string[],
  /** список уведомлений (ПКМ по индикатору) */
  notifyList: false,
  /** демо: живой чат */
  live: false,
});

// ---------- данные от ядра ----------
export const [feeds, setFeeds] = createStore<Record<string, ChatItem[]>>({});
export const [channels, setChannels] = createStore<ChannelInfo[]>([]);
export const [profiles, setProfiles] = createStore<Profile[]>([]);
export const [pins, setPins] = createStore<Record<string, PinnedMessage | null>>({});
export const [emoteSets, setEmoteSets] = createStore<EmoteSet[]>([]);
export const [rules, setRules] = createStore<WatchRule[]>([]);
export const [events, setEvents] = createStore<NotifyEvent[]>([]);
export const [appSettings, setAppSettings] = createStore<{ v: Settings | null }>({ v: null });
export const [accounts, setAccounts] = createStore<Account[]>([]);
/** Кто забанен: ключ «канал/логин». Заполняется из карточки (users.card.banned) и после своих действий. */
/** Картинки бейджей по каналам: канал → «имя/версия» → картинка. */
export const [badgeImages, setBadgeImages] = createStore<Record<string, Record<string, BadgeImage>>>({});
export const loadBadges = (ch: string) => core.call("badges.list", { channel: ch }).then((m) => setBadgeImages(ch, reconcile(m))).catch(() => {});
export const [bans, setBans] = createStore<Record<string, boolean>>({});

const NO_PROFILE: Profile = {
  name: "…", account: null, channels: [], active_channel: null, highlights: [], ignored_users: [], ignored_phrases: [], user_colors: {}, pins: {}, anonymous: false, channel_meta: {}, watch_rules: [], commands: [],
};
const NO_CHANNEL: ChannelInfo = {
  login: "", display_name: "…", live: false, title: null, category: null, viewers: null, started_at: null, unread: 0, mentions: 0,
  language: null, tags: [], modes: { slow_seconds: null, followers_minutes: null, subs_only: false, emote_only: false, unique: false },
  watched: false, self_is_mod: false, alias: null, muted: false, live_alert: false,
};
export const currentProfile = () => profiles[ui.profile] ?? NO_PROFILE;
export const currentChannel = () => channels.find((c) => c.login === ui.channel) ?? NO_CHANNEL;

/** Загрузка всего нужного из ядра при старте. */
async function boot() {
  const list = await core.call("profiles.list", {});
  const all = [...new Set(list.flatMap((p) => p.channels))];
  setChannels(await core.call("channels.info", { channels: all }));
  setProfiles(list); // после каналов: интерфейс сразу находит информацию о каждом канале профиля
  if (isApp && view.kind === "main") {
    // в главном окне приложения начинаем с активного профиля ядра и его канала
    const active = await core.call("profiles.active", {});
    const i = active ? list.findIndex((p) => p.name === active.name) : 0;
    setUi("profile", Math.max(0, i));
    const p = list[Math.max(0, i)];
    setUi("channel", p?.active_channel ?? p?.channels[0] ?? "");
  }
  for (const ch of all) {
    core.call("chat.history", { channel: ch, limit: 500 }).then((items) => setFeeds(ch, items));
    core.call("pins.get", { channel: ch }).then((p) => setPins(ch, p));
    loadBadges(ch);
  }
  await loadEmotes(ui.channel);
  setAppSettings("v", await core.call("settings.get", {}));
  setAccounts(await core.call("accounts.list", {}));
  setRules(await core.call("notify.rules", {}));
  loadInputHelp();
  setEvents(await core.call("notify.pending", {}));
  if (document.hasFocus()) markSeen(events.filter((e) => !e.seen && e.channel === ui.channel).map((e) => e.id));
}
boot();

// потоки от ядра
core.on("chat", (item) => {
  const ch = item.channel;
  // подгрузились недавние сообщения: история канала перестроена целиком
  if (item.type === "reloaded") { core.call("chat.history", { channel: ch, limit: 500 }).then((items) => setFeeds(ch, reconcile(items))); return; }
  setFeeds(produce((f) => { (f[ch] ??= []).push(item); }));
  if (item.type === "message") soundFor(item as ChatMessage);
  const info = channels.find((c) => c.login === ch);
  if (ch !== ui.channel && item.type === "message" && (item as ChatMessage).kind !== "system" && !info?.muted) {
    setChannels((c) => c.login === ch, produce((c) => { c.unread++; if ((item as ChatMessage).flags.mentions_self) c.mentions++; }));
  }
});
core.on("channels.changed", (info) => {
  // счётчики непрочитанного ведёт интерфейс: ядро их не знает, не затираем
  const i = channels.findIndex((c) => c.login === info.login);
  if (i < 0) setChannels(channels.length, info);
  else setChannels(i, { ...info, unread: channels[i].unread, mentions: channels[i].mentions });
});
core.on("pins.changed", ({ channel, pin }) => setPins(channel, pin));
core.on("settings.changed", (v) => setAppSettings("v", v));
core.on("accounts.changed", (list) => setAccounts(list));
core.on("profiles.changed", (p) => { const i = profiles.findIndex((x) => x.name === p.name); if (i >= 0) setProfiles(i, reconcile(p)); loadInputHelp(); });
/** Наборы эмоутов для пикера: свои у каждого канала. */
let emotesFor = "";
export async function loadEmotes(ch: string) {
  emotesFor = ch;
  const sets = await core.call("emotes.list", { channel: ch });
  if (emotesFor === ch) setEmoteSets(reconcile(sets));
}
core.on("emotes.changed", ({ channel }) => { if (!channel || channel === ui.channel) loadEmotes(ui.channel); });
core.on("badges.changed", ({ channel }) => {
  if (channel) loadBadges(channel);
  else for (const ch of new Set([...channels.map((c) => c.login), ...profiles.flatMap((p) => p.channels)])) loadBadges(ch);
});
/** Звук: хайлайт со «Звуком» или упоминание, если окно не в фокусе или открыт другой канал. */
function soundFor(m: ChatMessage) {
  const s = appSettings.v;
  if (view.kind !== "main" || !s?.alert_sound || m.flags.historic || m.flags.from_self) return;
  if (!(m.highlight?.sound || m.flags.mentions_self)) return;
  if (away() || m.channel !== ui.channel) beep();
}
core.on("notify.event", (e) => {
  // мигание и уведомление Windows — только когда окно не смотрит
  const s = appSettings.v;
  if (view.kind === "main" && s && away() && !channels.find((c) => c.login === e.channel)?.muted) {
    if (s.alert_flash && e.signal === "ping") flash();
    if (s.alert_windows && e.signal === "ping") {
      const m = e.message_id ? allMessages(e.channel).find((x) => x.id === e.message_id) : undefined;
      osNotify(`sLINO · ${channelName(e.channel)} · ${e.rule}`, m ? `${m.author.display_name}: ${m.text}` : e.rule);
    }
  }
  // уже смотрю этот чат в активном окне — уведомление сразу прочитано, индикатор не зажигаем
  if (e.channel === ui.channel && ui.win === "open" && document.hasFocus()) {
    core.call("notify.mark_seen", { ids: [e.id] });
    return;
  }
  setEvents(produce((l) => { l.push(e); }));
});
// окно снова в фокусе: всё непрочитанное по открытому чату считается увиденным
window.addEventListener("focus", () => markSeen(events.filter((e) => !e.seen && e.channel === ui.channel).map((e) => e.id)));

export function toggleOverlay(o: Overlay) {
  setUi("overlay", ui.overlay === o ? "none" : o);
}

let toastTimer: number | undefined;
export function toast(text: string, action?: { label: string; run: () => void }) {
  setUi("toast", { text, action });
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => setUi("toast", null), action ? 5000 : 1600);
}

// ---------- уведомления: ○ □ ▷ ----------
/** Что показывает индикатор: ▷ важнее □, □ важнее ○. */
export const signal = (): Signal =>
  events.some((e) => !e.seen && e.signal === "ping") ? "ping" : events.some((e) => !e.seen) ? "activity" : "none";
/** Непрочитанные уведомления каналов текущего профиля (события других профилей не горят). */
export const pending = () => events.filter((e) => !e.seen && currentProfile().channels.includes(e.channel));
export const channelSignal = (login: string): Signal => {
  const own = events.filter((e) => !e.seen && e.channel === login);
  return own.some((e) => e.signal === "ping") ? "ping" : own.length ? "activity" : "none";
};

export function markSeen(ids: string[]) {
  if (!ids.length) return;
  setEvents((e) => ids.includes(e.id), "seen", true);
  core.call("notify.mark_seen", { ids });
}

/** Клик по индикатору: в чат и к моменту уведомления. Сначала пинги, внутри — по порядку. */
export function jumpToNext() {
  const list = pending();
  jumpTo(list.find((e) => e.signal === "ping") ?? list[0]);
}
/** Прочитать все уведомления текущего профиля разом (список по ПКМ на индикаторе). */
export const markAllSeen = () => markSeen(pending().map((e) => e.id));
export function jumpTo(next: NotifyEvent | undefined) {
  if (!next) return;
  markSeen([next.id]);
  openChannel(next.channel, false);
  setUi("focus", null);
  queueMicrotask(() => setUi("focus", next.message_id));
}

export function openChannel(login: string, seeAll = true, keepOverlay = false) {
  // скрытие и развёртывание закрепа общие для всех каналов: при смене канала не сбрасываются
  if (login !== ui.channel) { setUi({ channel: login, reply: null, thread: null, ctx: null }); loadEmotes(login); }
  if (!keepOverlay) setUi("overlay", "none");
  setChannels((c) => c.login === login, { unread: 0, mentions: 0 });
  core.call("channels.mark_read", { channel: login });
  if (seeAll) markSeen(events.filter((e) => !e.seen && e.channel === login).map((e) => e.id));
}

/** Перечитать профили из ядра (после создания, копирования, удаления, переноса). Активный ищем по имени. */
export async function reloadProfiles() {
  const name = currentProfile().name;
  const list = await core.call("profiles.list", {});
  const missing = [...new Set(list.flatMap((p) => p.channels))].filter((c) => !channels.some((x) => x.login === c));
  if (missing.length) for (const info of await core.call("channels.info", { channels: missing })) setChannels(channels.length, info);
  setProfiles(list);
  setProfiles((l) => l.slice(0, list.length));
  const i = list.findIndex((p) => p.name === name);
  setUi("profile", i < 0 ? 0 : i);
}

/** Привязать аккаунт к профилю или снять (null — анонимно, только чтение). */
export async function setProfileAccount(profile: string, account: string | null) {
  const r = await core.call("profiles.set_account", { profile, account });
  if ("Err" in r) { toast(r.Err); return; }
  const i = profiles.findIndex((p) => p.name === profile);
  if (i >= 0) setProfiles(i, "account", r.Ok.account);
  const login = accounts.find((a) => a.user_id === account)?.login;
  toast(account ? `Профиль «${profile}»: аккаунт @${login}` : `Профиль «${profile}»: без аккаунта, только чтение`);
}
/** Первый запуск: аккаунты из Leafyrino (settings.json читается только локально) и сразу привязать первый к профилю. */
export async function importFromLeafyrino() {
  try {
    const r = await core.call("accounts.import_leafyrino", { path: null });
    if ("Err" in r) { toast(r.Err, { label: "Указать путь", run: () => openSettings("accounts") }); return; }
    setAccounts(await core.call("accounts.list", {}));
    const first = r.Ok[0];
    if (!first) { toast("В Leafyrino нет аккаунтов"); return; }
    if (!currentProfile().account) await setProfileAccount(currentProfile().name, first.user_id);
  } catch (e) { toast("Не вышло: " + String(e)); }
}

/** Анонимный режим (Profile.anonymous): включается и выключается одной кнопкой в ⋮, привязка аккаунта не теряется. */
export const isAnon = () => !currentProfile().account || !!currentProfile().anonymous;
/** Аккаунт, от имени которого сейчас идёт чат (null — только чтение). */
export const effectiveAccount = () => (isAnon() ? null : currentProfile().account);
export async function toggleAnon() {
  const p = currentProfile();
  if (!p.account) { toast("У профиля нет аккаунта: чат и так только для чтения"); return; }
  const on = !p.anonymous;
  const r = await core.call("profiles.set_anonymous", { profile: p.name, on });
  if ("Err" in r) { toast(r.Err); return; }
  setProfiles(ui.profile, "anonymous", on); // ядро ещё пришлёт profiles.changed
  toast(on ? "Анонимный режим: только чтение" : `Снова как @${accountLogin(p.account)}`);
}
export const accountLogin = (id: string | null) => (id ? accounts.find((a) => a.user_id === id)?.login ?? "аккаунт " + id : null);

export function openSettings(section: string | null = "chat") {
  setUi({ settings: section, overlay: "none" });
}

/** Свой закреп: текст или сообщение. null — снять. */
export async function setOwnPin(channel: string, text: string | null, messageId: string | null = null) {
  const r = await core.call("pins.set_own", { channel, text, message_id: messageId });
  if ("Err" in r) { toast(r.Err); return; }
  setProfiles(ui.profile, "pins", reconcile(r.Ok.pins));
}
/** Свой закреп канала (из Profile.pins) в виде PinnedMessage для жёлтой полосы. */
export function ownPin(channel: string): PinnedMessage | null {
  const o = currentProfile().pins?.[channel];
  if (!o) return null;
  const m = o.message_id ? findMessage(o.message_id, channel) : undefined;
  return {
    own: true, id: "own-" + channel, channel, author_login: m?.author.login ?? "", author_display_name: m?.author.display_name ?? "Я",
    author_color: m?.author.color ?? null, text: o.text, pinned_by: "вы", starts_at: o.at, ends_at: null,
  };
}

export function popout(login: string) {
  if (!ui.popouts.includes(login)) setUi("popouts", (l) => [...l, login]);
  setUi({ overlay: "none", ctx: null });
}
export const closePopout = (login: string) => setUi("popouts", (l) => l.filter((x) => x !== login));

export function useProfile(i: number) {
  setUi("profile", i);
  const p = profiles[i];
  core.call("profiles.use", { name: p.name });
  openChannel(p.active_channel ?? p.channels[0]);
}

// ---------- список каналов профиля ----------
/** Логин Twitch: 3–25 символов, латиница, цифры, _. Принимаем и ссылку twitch.tv/... */
export function parseLogin(input: string): string | null {
  const t = input.trim().toLowerCase().replace(/^@/, "").replace(/^(https?:\/\/)?(www\.)?twitch\.tv\//, "").split(/[/?#]/)[0];
  return /^[a-z0-9_]{3,25}$/.test(t) ? t : null;
}

const setProfileChannels = (list: string[]) => setProfiles(ui.profile, "channels", list);

export async function addChannel(login: string, open = true, index: number | null = null) {
  const p = currentProfile();
  if (!p.channels.includes(login)) {
    const info = await core.call("profiles.channels.add", { profile: p.name, channel: login, index });
    if (!channels.some((c) => c.login === login)) setChannels(channels.length, info);
    const list = [...p.channels];
    list.splice(index ?? list.length, 0, login);
    setProfileChannels(list);
    core.call("pins.get", { channel: login }).then((pin) => setPins(login, pin));
    loadBadges(login);
  }
  if (open) openChannel(login);
}

export function removeChannel(login: string) {
  const p = currentProfile();
  const index = p.channels.indexOf(login);
  if (index < 0) return;
  if (p.channels.length === 1) { toast("Это последний канал профиля"); return; }
  core.call("profiles.channels.remove", { profile: p.name, channel: login });
  const list = p.channels.filter((c) => c !== login);
  setProfileChannels(list);
  if (ui.channel === login) openChannel(list[Math.min(index, list.length - 1)], false), setUi("overlay", "channels");
  const name = channelName(login);
  toast(`Канал ${name} убран`, { label: "Вернуть", run: () => addChannel(login, false, index) });
}

export function moveChannel(login: string, to: number) {
  const p = currentProfile();
  const list = p.channels.filter((c) => c !== login);
  to = Math.max(0, Math.min(to, list.length));
  list.splice(to, 0, login);
  if (list.join() === p.channels.join()) return;
  setProfileChannels(list);
  core.call("profiles.channels.move", { profile: p.name, channel: login, to });
}

export function updateChannel(login: string, patch: ChannelPatch) {
  setChannels((c) => c.login === login, patch); // сразу в интерфейсе, ядро подтвердит потоком channels.changed
  core.call("channels.update", { channel: login, patch });
}

/** Очистить ленту канала у себя (на сервере ничего не удаляется). */
export function clearFeed(login: string) {
  setFeeds(login, []);
}

/** Переподключиться к каналу: выйти и снова войти (ядро сохраняет место канала в списке). */
export function rejoin(login: string) {
  core.call("irc.rejoin", { channel: login }).then(() => toast(`Переподключение к ${channelName(login)}`), (e) => toast("Не вышло: " + String(e)));
}

export const channelInfo = (login: string) => channels.find((c) => c.login === login);
export const channelName = (login: string) => channelInfo(login)?.alias || channelInfo(login)?.display_name || login;

// ---------- модерация ----------
export const isBanned = (login: string, ch = ui.channel) => !!bans[ch + "/" + login];
/** Одна кнопка Бан/Разбан: действие зависит от того, забанен ли человек сейчас. */
/** Поменять поле текущего профиля (то же, что делает страница настроек). */
export async function setProfileField(key: string, value: unknown): Promise<boolean> {
  const r = await core.call("profiles.set", { key, value: JSON.stringify(value) });
  if ("Err" in r) { toast(r.Err); return false; }
  setProfiles(ui.profile, reconcile(r.Ok as never));
  return true;
}

/** Действие модерации: тост об успехе только после ответа Twitch, иначе — текст ошибки. */
export async function modAction(ch: string, login: string, action: ModAction, done: string): Promise<boolean> {
  try { await core.call("mod.action", { channel: ch, login, action }); toast(done); return true; }
  catch (e) { toast("Не вышло: " + String(e)); return false; }
}
export async function toggleBan(login: string, ch = ui.channel) {
  const banned = isBanned(login, ch);
  if (await modAction(ch, login, banned ? { kind: "unban" } : { kind: "ban" }, banned ? `${login} разбанен` : `${login} забанен`)) setBans(ch + "/" + login, !banned);
}

// ---------- отправка ----------
/** Отправленные сообщения: ↑ в пустом поле листает их, как в Chatterino. */
export const sentHistory: string[] = [];

export async function sendText(text: string, replyTo: ReplyTo | null, channel = ui.channel): Promise<boolean> {
  text = text.trim();
  if (!text) return false;
  sentHistory.push(text);
  // Ядро (модуль input) раскрывает свои команды и плейсхолдеры, выполняет /timeout /ban /me /join…
  // Обычное сообщение вернётся потоком chat (эхо Twitch через конвейер ядра).
  try {
    const r = await core.call("input.submit", { channel, text, reply_parent_id: replyTo?.id ?? null });
    if ("Err" in r) { toast(r.Err); return false; }
    if (r.Ok.kind === "done") toast(r.Ok.note);
    if (r.Ok.kind === "local") localLine(channel, r.Ok.text);
    return true;
  } catch (e) { toast("Не отправлено: " + String(e)); return false; }
}

/** Системная строка только для себя (ответ /help, /uptime): в ленту канала, в Twitch не уходит. */
export function localLine(channel: string, text: string) {
  const m = makeMessage(authors.self, "", { channel, at: Date.now(), kind: "system", system_text: text });
  m.id = "local-" + Date.now() + "-" + Math.random().toString(36).slice(2, 6);
  setFeeds(produce((f) => { (f[channel] ??= []).push({ type: "message", ...m }); }));
}

// ---------- связь с Twitch (Д3) ----------
type Conn = Streams["irc.connection"];
export const [conn, setConn] = createStore<{ read: Conn | null; write: Conn | null }>({ read: null, write: null });
core.on("irc.connection", (c) => setConn(c.kind, c));
core.call("irc.status", {}).then((l) => l.forEach((c) => setConn(c.kind, c))).catch(() => {});
/** Что сказать о связи: null — всё хорошо. */
export const connProblem = (): { text: string; login: boolean } | null => {
  if (conn.read && conn.read.state !== "connected") return { text: conn.read.state === "reconnecting" ? "Нет связи с чатом, переподключаюсь…" : "Чат отключён", login: false };
  if (effectiveAccount() && conn.write?.state === "offline" && conn.write.detail) return { text: conn.write.detail + ": войдите заново", login: true };
  if (effectiveAccount() && conn.write?.state === "reconnecting") return { text: "Отправка: переподключаюсь…", login: false };
  return null;
};

// ---------- команды для подсказки «/» ----------
export const [inputHelp, setInputHelp] = createStore<InputHelp>({ commands: [], placeholders: [] });
export const loadInputHelp = () => core.call("input.commands", {}).then((h) => setInputHelp(reconcile(h))).catch(() => {});

// ---------- масштаб ----------
export const uiScale = () => appSettings.v?.ui_scale ?? 100;
/** Ctrl+= / Ctrl+- / Ctrl+0: шаг 10 %, от 50 до 250. */
export function stepScale(dir: 1 | -1 | 0) {
  const next = dir === 0 ? 100 : Math.min(250, Math.max(50, Math.round(uiScale() / 10) * 10 + dir * 10));
  if (next === uiScale()) return;
  if (appSettings.v) setAppSettings("v", "ui_scale", next);
  core.call("settings.set", { key: "ui_scale", value: String(next) }).then((r) => { if ("Err" in r) toast(r.Err); });
  toast(`Масштаб ${next} %`);
}

// ---------- предпросмотр ссылок ----------
const previews = new Map<string, Promise<LinkPreview | string>>();
/** Предпросмотр (из кэша, если уже спрашивали). Строка — ошибка для подписи. */
export function linkPreview(url: string): Promise<LinkPreview | string> {
  const full = /^https?:\/\//i.test(url) ? url : "https://" + url;
  let p = previews.get(full);
  if (!p) {
    p = core.call("links.preview", { url: full }).then((r) => ("Err" in r ? r.Err : r.Ok)).catch((e) => String(e));
    previews.set(full, p);
  }
  return p;
}

// ---------- загрузка файлов ----------
/** Файл ждёт подтверждения загрузки (плашка над полем ввода). */
export const [upload, setUpload] = createStore<{ file: File | null; busy: boolean }>({ file: null, busy: false });
export const uploaderHost = () => { try { return new URL(appSettings.v?.uploader_url ?? "").host; } catch { return ""; } };
export function offerUpload(file: File) {
  if (!uploaderHost()) { toast("Загрузчик не настроен", { label: "Настроить", run: () => openSettings("uploader") }); return; }
  setUpload({ file, busy: false });
}
/** Выбрать файл с диска и предложить загрузить. */
export function pickFile() {
  if (!uploaderHost()) { offerUpload(new File([], "")); return; }
  const inp = document.createElement("input");
  inp.type = "file";
  inp.onchange = () => { const f = inp.files?.[0]; if (f) offerUpload(f); };
  inp.click();
}
export async function confirmUpload() {
  const f = upload.file;
  if (!f || upload.busy) return;
  setUpload("busy", true);
  try {
    const buf = new Uint8Array(await f.arrayBuffer());
    let bin = "";
    for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
    const r = await core.call("files.upload", { name: f.name || "file", mime: f.type, data_base64: btoa(bin) });
    if ("Err" in r) { toast("Не загружено: " + r.Err); return; }
    insertText(r.Ok.link);
    toast(r.Ok.delete_link ? "Загружено. Ссылка удаления скопирована" : "Загружено: ссылка в поле ввода");
    if (r.Ok.delete_link) navigator.clipboard?.writeText(r.Ok.delete_link).catch(() => {});
  } catch (e) { toast("Не загружено: " + String(e)); }
  finally { setUpload({ file: null, busy: false }); }
}

export function sendDraft() {
  if (!ui.draft.trim()) return;
  const [text, reply] = [ui.draft, ui.reply];
  setUi({ draft: "", reply: null });
  // не вышло (неизвестная команда, нет прав) — вернуть текст в поле, чтобы поправить
  sendText(text, reply).then((ok) => { if (!ok && !ui.draft) setUi({ draft: text, reply }); });
}

/** Вставить текст в поле ввода (ПКМ по нику и т. п.). */
export function insertText(t: string) {
  setUi("draft", (d) => (d && !d.endsWith(" ") ? d + " " : d) + t + " ");
}

// ---------- сообщения, треды ----------
export const allMessages = (ch = ui.channel) =>
  (feeds[ch] ?? []).filter((i) => i.type === "message") as unknown as ChatMessage[];
export const findMessage = (id: string, ch = ui.channel) => allMessages(ch).find((m) => m.id === id);

/** Корень треда: идём по reply_to вверх. (В Twitch для этого есть reply-thread-parent-msg-id — в ядре пока нет.) */
export function threadRoot(m: ChatMessage): string {
  let cur = m;
  for (let i = 0; i < 20 && cur.reply_to; i++) {
    const parent = findMessage(cur.reply_to.id, cur.channel);
    if (!parent) return cur.reply_to.id;
    cur = parent;
  }
  return cur.id;
}
export const threadOf = (rootId: string) =>
  allMessages().filter((m) => m.id === rootId || (m.reply_to && threadRoot(m) === rootId));
export const replyCount = (id: string) => allMessages().filter((m) => m.reply_to?.id === id).length;

export function replyTo(m: ChatMessage) {
  setUi("reply", { id: m.id, login: m.author.login, display_name: m.author.display_name, body: m.text });
}

// ---------- только демо на странице ----------
export function setLive(on: boolean) {
  setUi("live", on);
  demoLive(on, () => ui.channel);
}
export const simulate = (kind: "activity" | "ping") => demoSimulate(kind, ui.channel);

/** Сцены = три окна с наброска (третье разбито на красное и зелёное). */
export function setScene(n: 1 | 2 | 3 | 4) {
  setUi({ scene: n, pinHidden: false, pinExpanded: n === 2, overlay: n === 3 ? "channels" : n === 4 ? "emotes" : "none" });
}

let timer: number | undefined;
export function play() {
  stop();
  setUi("autoplay", true);
  let n = ui.scene;
  const tick = () => { n = ((n % 4) + 1) as 1 | 2 | 3 | 4; setScene(n); };
  tick();
  timer = window.setInterval(tick, 2200);
}
export function stop() {
  if (timer) window.clearInterval(timer);
  timer = undefined;
  setUi("autoplay", false);
}

// ---------- масштаб: Ctrl+= / Ctrl+- / Ctrl+0 и Ctrl+колесо, в любом окне ----------
if (typeof document !== "undefined") {
  document.addEventListener("keydown", (e) => {
    if (!e.ctrlKey || e.altKey) return;
    const k = e.code;
    if (k === "Equal" || k === "NumpadAdd") { e.preventDefault(); stepScale(1); }
    else if (k === "Minus" || k === "NumpadSubtract") { e.preventDefault(); stepScale(-1); }
    else if ((k === "Digit0" || k === "Numpad0") && !e.shiftKey) { e.preventDefault(); stepScale(0); }
  });
  let wheelAt = 0;
  document.addEventListener("wheel", (e) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    if (Date.now() - wheelAt < 120) return; // тачпад шлёт много мелких событий
    wheelAt = Date.now();
    stepScale(e.deltaY < 0 ? 1 : -1);
  }, { passive: false });
}

// ---------- клавиши окна ----------
// Esc закрывает выезжающие панели; Ctrl+P — настройки; Ctrl+R — список каналов; Ctrl+E — эмоуты.
if (typeof document !== "undefined" && (view.kind === "main" || view.kind === "chat")) {
  document.addEventListener("keydown", (e) => {
    if (e.defaultPrevented) return;
    // Esc по очереди: список уведомлений, панели, загрузка, ответ, развёрнутая полоса (Д7: ответ закрывается и без фокуса в поле)
    if (e.key === "Escape") {
      if (ui.notifyList) setUi("notifyList", false);
      else if (ui.overlay !== "none") setUi("overlay", "none");
      else if (upload.file && !upload.busy) setUpload({ file: null, busy: false });
      else if (ui.reply) setUi("reply", null);
      else if (ui.pinExpanded) setUi("pinExpanded", false);
      return;
    }
    if (!e.ctrlKey || e.altKey || e.shiftKey) return;
    const k = e.code;
    if (k === "KeyP") { e.preventDefault(); openSettings(); }
    else if (k === "KeyR") { e.preventDefault(); toggleOverlay("channels"); }
    else if (k === "KeyE") { e.preventDefault(); toggleOverlay("emotes"); }
  });
}
