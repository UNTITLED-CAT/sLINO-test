// Отдельные окна (в sLINO это будут отдельные окна Tauri): карточка пользователя и тред.
import { createEffect, createResource, createSignal, For, type JSX, Show } from "solid-js";
import { allMessages, core, currentChannel, currentProfile, isBanned, sendText, setBans, setUi, threadOf, toast, toggleBan, ui, modAction, setProfileField, appSettings, setAppSettings } from "../state";
import type { ModAction } from "../types/needed";
import { reconcile } from "solid-js/store";
import { Icon } from "./Icon";
import { Message, readable } from "./Message";

/** Окно с заголовком, которое можно таскать мышью. */
function PopupWindow(props: { title: string; class: string; onClose: () => void; children: JSX.Element; extra?: JSX.Element }) {
  const [off, setOff] = createSignal({ x: 0, y: 0 });
  const drag = (e: PointerEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    const start = { x: e.clientX - off().x, y: e.clientY - off().y };
    const move = (ev: PointerEvent) => setOff({ x: ev.clientX - start.x, y: ev.clientY - start.y });
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  return (
    <div class={"popup " + props.class} style={{ transform: `translate(${off().x}px, ${off().y}px)` }}>
      <div class="popup-title" onPointerDown={drag}>
        <span>{props.title}</span>
        <span class="grow" />
        {props.extra}
        <button class="icon-btn small-x" title="Закрыть окно" onClick={props.onClose}><Icon name="close" size={14} /></button>
      </div>
      <div class="popup-body">{props.children}</div>
    </div>
  );
}

const fmtDate = (t: number | null) =>
  t ? new Date(t).toLocaleDateString("ru-RU", { day: "numeric", month: "long", year: "numeric" }) : "—";

const TIMEOUTS: [string, number][] = [["1m", 60], ["10m", 600], ["1h", 3600], ["1d", 86400], ["7d", 604800]];

export function UserCard() {
  const login = () => ui.userCard!;
  // данные карточки — запрос к ядру (Helix + мод-лог), сообщения — из ленты
  const [info] = createResource(() => [ui.channel, ui.userCard] as const, ([channel, l]) => core.call("users.card", { channel, login: l! }));
  // ядро знает, забанен ли человек: от этого одна кнопка становится «Бан» или «Разбан»
  createEffect(() => { const i = info(); if (i) setBans(ui.channel + "/" + i.login, i.banned); });
  const msgs = () => allMessages().filter((m) => m.author.login === login());
  const name = () => info()?.display_name ?? login();
  const color = () => readable(currentProfile().user_colors[login()] ?? info()?.color ?? null);
  const [gear, setGear] = createSignal(false);
  const savedNote = () => appSettings.v?.user_notes?.[login()] ?? "";
  const saveNote = async (text: string) => {
    text = text.trim();
    if (text === savedNote()) return;
    const notes = { ...(appSettings.v?.user_notes ?? {}) };
    if (text) notes[login()] = text; else delete notes[login()];
    const r = await core.call("settings.set", { key: "user_notes", value: JSON.stringify(notes) });
    if ("Err" in r) toast(r.Err); else { setAppSettings("v", reconcile(r.Ok as never)); toast("Заметка сохранена"); }
  };
  const copyName = () => { navigator.clipboard?.writeText(login()).catch(() => {}); toast("Скопировано: " + login()); };
  const mod = (action: ModAction, label: string) => modAction(ui.channel, login(), action, `${login()}: ${label.toLowerCase()}`);
  const ignored = () => currentProfile().ignored_users.includes(login());
  const toggleIgnore = async () => {
    const list = ignored() ? currentProfile().ignored_users.filter((u) => u !== login()) : [...currentProfile().ignored_users, login()];
    if (await setProfileField("ignored_users", list)) toast(ignored() ? `${login()} в игноре` : `${login()} больше не в игноре`);
    setGear(false);
  };
  const setColor = async (c: string | null) => {
    const map = { ...currentProfile().user_colors };
    if (c) map[login()] = c; else delete map[login()];
    await setProfileField("user_colors", map);
  };

  return (
    <PopupWindow
      title={`Пользователь · ${name()}`}
      class="usercard"
      onClose={() => setUi("userCard", null)}
      extra={<button class="icon-btn small-x" classList={{ on: gear() }} title="Ещё действия" onClick={() => setGear(!gear())}>⚙</button>}
    >
      <Show when={gear()}>
        <div class="uc-gear glass-strong">
          <label class="menu-row">
            <span>Свой цвет ника</span>
            <input type="color" value={currentProfile().user_colors[login()] ?? info()?.color ?? "#ffffff"} onChange={(e) => setColor(e.currentTarget.value)} />
          </label>
          <Show when={currentProfile().user_colors[login()]}>
            <button class="menu-row" onClick={() => { setColor(null); setGear(false); }}><span>Вернуть цвет Twitch</span></button>
          </Show>
          <button class="menu-row" onClick={() => { navigator.clipboard?.writeText(info()?.user_id ?? "").catch(() => {}); toast("Скопировано: ID"); setGear(false); }}><span>Копировать ID</span></button>
          <div class="panel-sep" />
          <button class="menu-row danger" onClick={toggleIgnore}><span>{ignored() ? "Не игнорировать" : "Игнорировать"}</span></button>
        </div>
      </Show>
      <div class="uc-head">
        <div class="uc-avatar" style={{ background: color() }}>{name()[0]?.toUpperCase()}</div>
        <div class="uc-id">
          <b class="uc-name" style={{ color: color() }} title="Нажми, чтобы скопировать ник" onClick={copyName}>{name()}</b>
          <a class="uc-login" href={`https://twitch.tv/${login()}`} target="_blank" rel="noreferrer" title="Открыть на Twitch">@{login()} ↗</a>
          <div class="chips">
            <For each={info()?.badges ?? []}>{(b) => <span class="chip">{b}</span>}</For>
            <Show when={currentChannel().self_is_mod && isBanned(login())}><span class="chip banned">забанен</span></Show>
          </div>
        </div>
      </div>
      <div class="uc-grid">
        <span>Создан</span><b>{fmtDate(info()?.created_at ?? null)}</b>
        <span>Фолловит</span><b>{info()?.followed_at ? fmtDate(info()!.followed_at) : "нет"}</b>
        <span>Подписка</span><b>{info()?.sub_months ? `от ${info()!.sub_months} мес. · T${info()!.sub_tier}` : "не видно"}</b>
        <span>Сообщений</span><b>{msgs().length} за сессию</b>
      </div>
      {/* модерация видна только если мой аккаунт модератор в этом канале */}
      <Show when={currentChannel().self_is_mod && !msgs().some((m) => m.flags.from_self)}>
        <div class="uc-mod">
          <For each={TIMEOUTS}>{([t, sec]) => <button class="mod-btn" title={`Таймаут ${t}`} onClick={() => mod({ kind: "timeout", seconds: sec }, "Таймаут " + t)}>{t}</button>}</For>
          <button
            class="mod-btn"
            classList={{ danger: !isBanned(login()), unban: isBanned(login()) }}
            title={isBanned(login()) ? "Сейчас забанен: снять бан" : "Забанить"}
            onClick={() => toggleBan(login())}
          >
            {isBanned(login()) ? "Разбан" : "Бан"}
          </button>
        </div>
        <Show when={info()?.mod_log.length}>
          <div class="uc-log muted">{info()!.mod_log.map((l) => `${l.action} · ${l.by}`).join("; ")}</div>
        </Show>
      </Show>
      <input class="uc-note-input" value={savedNote()} onChange={(e) => saveNote(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} placeholder="Заметка (общая для всех профилей)" />
      <div class="panel-title">Сообщения в канале</div>
      <div class="uc-msgs">
        <For each={msgs()} fallback={<div class="muted small pad">Пока ничего</div>}>
          {(m, i) => <Message m={m} alt={i() % 2 === 1} focused={false} compact />}
        </For>
      </div>
    </PopupWindow>
  );
}

const plural = (n: number, one: string, few: string, many: string) =>
  `${n} ${n % 10 === 1 && n % 100 !== 11 ? one : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 10 || n % 100 >= 20) ? few : many}`;

export function ThreadWindow() {
  const list = () => threadOf(ui.thread!);
  const root = () => list()[0];
  const [text, setText] = createSignal("");
  const send = () => {
    const r = root();
    if (!r || !text().trim()) return;
    sendText(text(), { id: r.id, login: r.author.login, display_name: r.author.display_name, body: r.text });
    setText("");
  };
  return (
    <PopupWindow title={list().length ? `Тред · ${plural(list().length - 1, "ответ", "ответа", "ответов")}` : "Тред: сообщение не найдено (могло уйти из памяти)"} class={ui.userCard ? "thread" : "thread alone"} onClose={() => setUi("thread", null)}>
      <div class="th-list">
        <For each={list()}>
          {(m, i) => (
            <div classList={{ "th-root": i() === 0 }}>
              <Message m={m} alt={i() % 2 === 1} focused={false} compact />
            </div>
          )}
        </For>
      </div>
      <div class="th-input">
        <input
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && send()}
          placeholder={root() ? `Ответить в тред @${root()!.author.display_name}` : ""}
        />
        <button class="send hasText" onClick={send}><span class="ico-send"><Icon name="send" size={16} /></span></button>
      </div>
    </PopupWindow>
  );
}
