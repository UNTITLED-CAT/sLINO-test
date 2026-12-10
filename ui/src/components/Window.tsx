import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { isApp, openUrl, windowAction } from "../core/tauri";
import type { ChatItem } from "../types/ChatItem";
import type { ChatMessage } from "../types/ChatMessage";
import type { ChannelInfo, ChannelSearchHit, NotifyEvent } from "../types/needed";
import {
  addChannel, channelName, channels, channelSignal, core, currentChannel, currentProfile, emoteSets, feeds, moveChannel, parseLogin, pins, profiles,
  removeChannel, updateChannel, openSettings, clearFeed, rejoin, appSettings, ownPin, popout, setOwnPin, accountLogin, isAnon, effectiveAccount, toggleAnon, useProfile, jumpToNext, jumpTo, markAllSeen, openChannel, pending, sendDraft, sentHistory, setUi, signal, toggleOverlay, ui,
  upload, setUpload, offerUpload, confirmUpload, uploaderHost, pickFile, importFromLeafyrino, connProblem,
} from "../state";

const fileSize = (b: number) => (b < 1024 * 1024 ? Math.max(1, Math.round(b / 1024)) + " КБ" : (b / 1024 / 1024).toFixed(1) + " МБ");
import { Icon, SignalIcon } from "./Icon";
import { Message, readable } from "./Message";
import { suggest, wordAt, type Suggestion } from "../complete";
import { ThreadWindow, UserCard } from "./Popups";
import { ContextMenu } from "./ContextMenu";
import { SettingsWindow } from "./Settings";
import { ChatPopout } from "./Popout";
import { LinkPreviewCard } from "./LinkPreview";

// часы для времени в эфире: тикают раз в 20 с
const [now, setNow] = createSignal(Date.now());
setInterval(() => setNow(Date.now()), 20_000);
const uptime = (t: number | null) => {
  if (!t) return "";
  const min = Math.max(0, Math.floor((now() - t) / 60000));
  return `${Math.floor(min / 60)}:${String(min % 60).padStart(2, "0")}`;
};

export const SIGNAL_INFO = {
  none: { color: "#8a8a93", title: "Ничего нового" },
  activity: { color: "#ffb02e", title: "Активность в отмеченных чатах" },
  ping: { color: "#ff4d6d", title: "Вас упомянули" },
} as const;

/** Индикатор: ○ ничего, □ активность, △ пинг. Клик ведёт в чат к моменту уведомления. */
function NotifyButton() {
  const info = () => SIGNAL_INFO[signal()];
  const next = () => pending().find((e) => e.signal === "ping") ?? pending()[0];
  const title = () => {
    const n = next();
    if (!n) return info().title;
    const ch = channelName(n.channel);
    return `${info().title}: ${ch} · ${n.rule}. Клик: перейти к сообщению`;
  };
  return (
    <button
      class="notify-btn sk-notify"
      classList={{ ping: signal() === "ping", idle: signal() === "none" }}
      style={{ color: info().color, "border-color": info().color }}
      title={title() + " · ПКМ: список"}
      onClick={() => { setUi("notifyList", false); jumpToNext(); }}
      onContextMenu={(e) => { e.preventDefault(); setUi("notifyList", !ui.notifyList); }}
    >
      <SignalIcon signal={signal()} />
      <Show when={pending().length > 1}><span class="n-count">{pending().length}</span></Show>
    </button>
  );
}

/** В2: список уведомлений с «Прочитать все». Открывается правым кликом по индикатору. */
function NotifyList() {
  const text = (e: NotifyEvent) => {
    if (!e.message_id) return "";
    const m = (feeds[e.channel] ?? []).find((i) => i.type === "message" && (i as ChatMessage).id === e.message_id) as ChatMessage | undefined;
    return m ? `${m.author.display_name}: ${m.text}` : "";
  };
  const time = (at: number) => new Date(at).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  return (
    <Show when={ui.notifyList}>
      <div class="notify-list glass-strong" onClick={(e) => e.stopPropagation()}>
        <div class="nl-head">
          <b>Уведомления</b>
          <button class="mini" disabled={!pending().length} onClick={() => { markAllSeen(); setUi("notifyList", false); }}>Прочитать все</button>
        </div>
        <For each={[...pending()].reverse()} fallback={<div class="muted small nl-empty">Ничего нового</div>}>
          {(e) => (
            <button class="nl-row" onClick={() => { setUi("notifyList", false); jumpTo(e); }}>
              <span style={{ color: SIGNAL_INFO[e.signal].color }}><SignalIcon signal={e.signal} size={14} /></span>
              <span class="nl-main"><b>{channelName(e.channel)}</b> · {e.rule}<small>{text(e)}</small></span>
              <small class="muted">{time(e.at)}</small>
            </button>
          )}
        </For>
      </div>
    </Show>
  );
}

// Окно приложения таскается за всю шапку, включая плашку канала: сдвиг больше 5 px — перетаскивание,
// без сдвига — обычный клик (открыть список каналов и т. п.).
let dragFrom: { x: number; y: number } | null = null;
let dragged = false;
function dragStart(e: PointerEvent) {
  if (!isApp || e.button !== 0 || (e.target as HTMLElement).closest(".icon-btn, .notify-btn")) return;
  dragFrom = { x: e.clientX, y: e.clientY };
  dragged = false;
  const move = (ev: PointerEvent) => {
    if (!dragFrom || Math.hypot(ev.clientX - dragFrom.x, ev.clientY - dragFrom.y) < 5) return;
    dragged = true;
    dragFrom = null;
    stop();
    import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().startDragging());
  };
  const stop = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", stop); };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", stop);
}
function dragClick(e: MouseEvent) {
  if (dragged) { dragged = false; e.stopPropagation(); e.preventDefault(); }
}

function Header() {
  const ch = () => currentChannel();
  return (
    <header class="topbar glass" data-tauri-drag-region onPointerDown={dragStart} ref={(el) => el.addEventListener("click", dragClick, true)}>
      <NotifyButton />
      <button class="channel-select sk-red" classList={{ open: ui.overlay === "channels" }} onClick={() => toggleOverlay("channels")}>
        <span class="live-dot" classList={{ on: ch().live }} />
        <span class="ch-text">
          <b>{ui.channel ? channelName(ch().login) : "Нет каналов"}</b>
          <small>{ui.channel ? (ch().live ? `в эфире · ${ch().viewers} зрителей · ` : "не в эфире · ") : ""}{currentProfile().name}{!currentProfile().account ? " · без аккаунта" : isAnon() ? " · 👁 аноним" : ""}</small>
        </span>
        <span class="chev"><Icon name="chevron" /></span>
      </button>
      <button
        class="icon-btn close"
        title="Клик: свернуть. Shift+клик или ПКМ: закрыть"
        onClick={(e) => (isApp ? windowAction(e.shiftKey ? "close" : "minimize") : setUi("win", e.shiftKey ? "closed" : "minimized"))}
        onContextMenu={(e) => { e.preventDefault(); isApp ? windowAction("close") : setUi("win", "closed"); }}
      >
        <Icon name="close" />
      </button>
    </header>
  );
}

const MODE_LABELS = (m: ChannelInfo["modes"]) => [
  m.slow_seconds ? `Медленный ${m.slow_seconds} с` : null,
  m.followers_minutes !== null ? (m.followers_minutes ? `Фолловеры ${m.followers_minutes} мин` : "Только фолловеры") : null,
  m.subs_only ? "Только сабы" : null,
  m.emote_only ? "Только эмоуты" : null,
  m.unique ? "Уникальный чат (R9K)" : null,
].filter(Boolean) as string[];

/** Жёлтое: закреп + данные о стриме. Полоса морфом растягивается в большое окно. */
function Pin() {
  // Жёлтая полоса: закреп Twitch, иначе свой закреп, иначе данные стрима (они есть всегда)
  const pin = () => pins[ui.channel] ?? ownPin(ui.channel);
  const own = () => ownPin(ui.channel);
  const ch = () => currentChannel();
  const [draft, setDraft] = createSignal("");
  const [editing, setEditing] = createSignal(false);
  let wrap!: HTMLDivElement;
  // развёрнутое жёлтое закрывается кликом вне него
  const outside = (e: PointerEvent) => { if (ui.pinExpanded && !wrap.contains(e.target as Node)) setUi("pinExpanded", false); };
  onMount(() => { document.addEventListener("pointerdown", outside, true); onCleanup(() => document.removeEventListener("pointerdown", outside, true)); });
  const streamLine = () => (ch().live ? `${ch().category ?? ""} · ${ch().viewers} зрителей · ${uptime(ch().started_at)}` : ch().category ? `последний стрим: ${ch().category}` : "");
  const saveOwn = () => { const t = draft().trim(); if (t) setOwnPin(ui.channel, t); setDraft(""); setEditing(false); };
  return (
    <div class="pin-wrap" ref={wrap} classList={{ expanded: ui.pinExpanded && !ui.pinHidden }}>
      <div class="pin glass sk-yellow" classList={{ gone: ui.pinHidden, stream: !pin(), live: !pin() && ch().live }} onClick={() => setUi("pinExpanded", !ui.pinExpanded)}>
        <div class="pin-compact">
          <span class="pin-bar" />
          <div class="pin-lines">
            <Show when={pin()} fallback={
              <>
                <b>{ch().live ? "● В эфире" : "Не в эфире"}<Show when={streamLine()}><span class="pin-sub"> · {streamLine()}</span></Show></b>
                <span>{ch().title ?? "Нет данных о стриме"}</span>
              </>
            }>
              {(p) => (
                <>
                  <b>{p().own ? "Мой закреп" : "Закреплённое сообщение"}</b>
                  <span>{p().text}</span>
                </>
              )}
            </Show>
          </div>
        </div>
        <div class="pin-full" inert={!(ui.pinExpanded && !ui.pinHidden)} onClick={(e) => e.stopPropagation()}>
          <div class="pin-full-head" title="Свернуть" onClick={() => setUi("pinExpanded", false)}>
            <Icon name="pin" size={16} />
            <b>{pins[ui.channel] ? "Закреп" : own() ? "Мой закреп" : "Стрим"}</b>
            <Show when={pin()}><span class="muted">{pin()!.own ? "виден только вам" : "закрепил " + pin()!.pinned_by}</span></Show>
            <span class="icon-btn small"><Icon name="chevron" /></span>
          </div>
          <Show when={pins[ui.channel]}>
            {(p) => (
              <>
                <div class="pin-author" style={{ color: readable(p().author_color) }}>{p().author_display_name}</div>
                <p class="pin-text">{p().text}</p>
              </>
            )}
          </Show>
          <div class="stream-card">
            <div class="thumb" classList={{ off: !ch().live }}><Icon name="play" size={22} /></div>
            <div class="stream-main">
              <b>{ch().title ?? "Без названия"}</b>
              <span class="muted">
                {ch().live ? `${ch().category} · ${ch().viewers} зрителей · в эфире ${uptime(ch().started_at)}` : (ch().category ? `не в эфире · ${ch().category}` : "не в эфире")}
              </span>
            </div>
          </div>
          <div class="chips">
            <Show when={ch().language}><span class="chip">{ch().language!.toUpperCase()}</span></Show>
            <For each={MODE_LABELS(ch().modes)}>{(t) => <span class="chip mode">{t}</span>}</For>
          </div>
          {/* свой закреп: заметка к каналу, видна только мне; хранится в профиле */}
          <div class="own-pin">
            <Show when={own() && !editing()} fallback={
              <Show when={editing()} fallback={<button class="mini" onClick={() => { setDraft(own()?.text ?? ""); setEditing(true); }}>+ Свой закреп</button>}>
                <textarea rows={2} placeholder="Текст своего закрепа (виден только вам)" value={draft()} onInput={(e) => setDraft(e.currentTarget.value)}
                  ref={(el) => requestAnimationFrame(() => el.focus())}
                  onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); saveOwn(); } if (e.key === "Escape") setEditing(false); }} />
                <div class="pin-actions">
                  <button class="pill accent" onClick={saveOwn}>Закрепить</button>
                  <button class="pill" onClick={() => setEditing(false)}>Отмена</button>
                </div>
              </Show>
            }>
              <Show when={pins[ui.channel]}><div class="panel-title">Мой закреп</div></Show>
              <p class="pin-text small">{own()!.text}</p>
              <div class="pin-actions">
                <button class="mini" onClick={() => { setDraft(own()!.text); setEditing(true); }}>Изменить</button>
                <button class="mini" onClick={() => setOwnPin(ui.channel, null)}>Открепить</button>
              </div>
            </Show>
          </div>
          <div class="pin-actions">
            <button class="pill accent" onClick={() => openUrl("https://twitch.tv/" + ui.channel)}>Смотреть на Twitch</button>
          </div>
        </div>
      </div>
      <div class="pin-squares">
        <button class="square glass sk-white hide-sq" classList={{ gone: ui.pinHidden }} title="Скрыть жёлтую полосу (вернуть: ⋮ → «Вернуть жёлтую полосу»)" onClick={() => setUi({ pinHidden: true, pinExpanded: false })}>
          <Icon name="eyeOff" size={16} />
        </button>
        <button class="square glass sk-white" classList={{ on: ui.overlay === "more" }} title="Меню канала" onClick={() => toggleOverlay("more")}>
          <Icon name="dots" size={18} />
        </button>
      </div>
    </div>
  );
}

/** ⋮ Меню канала: только то, что работает. Переключатели — свойства канала в профиле. */
type MoreItem = { label: string; key?: string; run?: () => void; toggle?: () => boolean; hint?: string };
const moreMenu = (): { title: string; items: MoreItem[] }[] => {
  const ch = ui.channel;
  const info = () => channels.find((c) => c.login === ch);
  const flip = (k: "watched" | "live_alert" | "muted") => updateChannel(ch, { [k]: !info()?.[k] });
  const close = () => setUi("overlay", "none");
  return [
    { title: "Канал", items: [
      { label: "Отдельное окно", run: () => popout(ch) },
      { label: "Открыть канал в браузере", run: () => { openUrl("https://www.twitch.tv/" + ch); close(); } },
      { label: "Чат в браузере", run: () => { openUrl(`https://www.twitch.tv/popout/${ch}/chat`); close(); } },
      { label: "Переподключиться", run: () => { rejoin(ch); close(); } },
    ] },
    { title: "Уведомления", items: [
      { label: "Отслеживать чат", toggle: () => !!info()?.watched, run: () => flip("watched"), hint: "На отмеченные чаты действуют правила уведомлений □ (⚙ → Уведомления)" },
      { label: "Уведомлять о начале стрима", toggle: () => !!info()?.live_alert, run: () => flip("live_alert") },
      { label: "Заглушить (без счётчиков)", toggle: () => !!info()?.muted, run: () => flip("muted") },
      { label: "Правила уведомлений…", run: () => openSettings("watch_rules") },
    ] },
    { title: "Ввод", items: [
      { label: "Загрузить файл…", run: () => { close(); pickFile(); }, hint: "Или вставьте файл (Ctrl+V) / перетащите в окно. Сайт — ⚙ → Загрузчик файлов" },
      { label: "Свои команды…", run: () => openSettings("commands") },
    ] },
    { title: "Лента", items: [
      { label: "Очистить сообщения", run: () => { clearFeed(ch); close(); }, hint: "Только у вас; на Twitch ничего не удаляется" },
      { label: "Закрыть канал", run: () => { close(); removeChannel(ch); } },
    ] },
  ];
};

function MorePanel() {
  return (
    <div class="panel more-panel glass-strong" data-anim="both" inert={ui.overlay !== "more"} classList={{ open: ui.overlay === "more" }}>
      <button class="menu-row settings" onClick={() => openSettings()}><span>⚙ Настройки</span><kbd>Ctrl+P</kbd></button>
      {/* анонимный режим: вкл/выкл, привязка аккаунта к профилю не меняется; разные аккаунты — через профили */}
      <button class="menu-row anon-row" disabled={!currentProfile().account} onClick={() => toggleAnon()}
        title={currentProfile().account ? "Читать чат без аккаунта: ник не виден в списке зрителей, отправка выключена" : "У профиля нет аккаунта"}>
        <span>👁 Анонимный режим</span>
        <span class="toggle" classList={{ on: isAnon() }}><i /></span>
      </button>
      <div class="more-banners">
        <span class="panel-title">Баннеры</span>
        <button class="mini" onClick={() => setUi({ pinHidden: !ui.pinHidden, pinExpanded: false, overlay: "none" })}>
          {ui.pinHidden ? "Вернуть жёлтую полосу" : "Скрыть жёлтую полосу"}
        </button>
      </div>
      <For each={moreMenu()}>
        {(g) => (
          <section>
            <div class="panel-title">{g.title}</div>
            <For each={g.items}>
              {(it) => (
                <button class="menu-row" title={it.hint ?? ""} onClick={() => it.run?.()}>
                  <span>{it.label}</span>
                  <Show when={it.toggle}><span class="toggle" classList={{ on: it.toggle!() }}><i /></span></Show>
                  <Show when={it.key}><kbd>{it.key}</kbd></Show>
                </button>
              )}
            </For>
          </section>
        )}
      </For>
    </div>
  );
}

function Feed() {
  let el!: HTMLDivElement;
  const items = () => feeds[ui.channel] ?? [];
  const msg = (i: ChatItem | undefined) => (i && i.type === "message" ? (i as ChatMessage) : undefined);
  const ignored = (m: ChatMessage) => currentProfile().ignored_users.includes(m.author.login);

  // пауза ленты, как в Chatterino: пока курсор над лентой или она прокручена вверх,
  // новые сообщения не сдвигают текст, а копятся в кнопке «N новых ↓»
  const [hover, setHover] = createSignal(false);
  const [atBottom, setAtBottom] = createSignal(true);
  const [newCount, setNewCount] = createSignal(0);
  const paused = () => hover() || !atBottom();
  const toBottom = (smooth = true) => {
    el.scrollTo({ top: el.scrollHeight, behavior: smooth ? "smooth" : "auto" });
    setAtBottom(true);
    setNewCount(0);
  };

  let lastPt = { x: -1, y: -1 };
  // смена канала: сразу вниз, пауза и счётчик сбрасываются
  createEffect(on(() => ui.channel, () => { setHover(false); lastPt = { x: -1, y: -1 }; queueMicrotask(() => { toBottom(false); measure(); }); }));
  // новые сообщения: вниз, если нет паузы и не идёт переход к уведомлению
  let prevLen = items().length;
  createEffect(on(() => items().length, (len) => {
    const added = Math.max(0, len - prevLen);
    prevLen = len;
    queueMicrotask(() => {
      // лента ещё не заполнила окно — прокручивать некуда, паузы нет
      if (el.scrollHeight <= el.clientHeight + 24) setAtBottom(true);
      if (paused() || ui.focus) setNewCount((n) => n + added);
      else el.scrollTop = el.scrollHeight; // мгновенно: плавная прокрутка не успевает за быстрым чатом и «застревает» на паузе
      measure();
    });
  }, { defer: true }));
  createEffect(on(() => ui.channel, () => { prevLen = items().length; }, { defer: true }));
  // переход к моменту уведомления
  createEffect(on(() => ui.focus, (id) => {
    if (!id) return;
    requestAnimationFrame(() => {
      const n = el.querySelector<HTMLElement>(`[data-id="${id}"]`);
      if (n) el.scrollTo({ top: n.offsetTop - el.clientHeight / 2 + n.offsetHeight / 2, behavior: "smooth" });
    });
    const t = setTimeout(() => setUi("focus", (f) => (f === id ? null : f)), 2400);
    onCleanup(() => clearTimeout(t));
  }));

  // при показе/скрытии закрепа и росте поля ввода отступы ленты меняются:
  // держим ту же позицию относительно низа, чтобы лента не прыгала
  let fromBottom = 0;
  let keeping = false;
  const remember = () => {
    if (keeping) return;
    fromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    setAtBottom(fromBottom < 24);
    if (fromBottom < 24 && !hover()) setNewCount(0);
  };
  createEffect(on(() => [!!pins[ui.channel] && !ui.pinHidden, ui.draft, ui.reply], () => {
    // отступ меняется плавно (≈0.35 с): весь этот срок держим низ на месте
    const keep = fromBottom;
    const until = performance.now() + 420;
    keeping = true;
    const step = () => {
      el.scrollTop = el.scrollHeight - el.clientHeight - keep;
      measure();
      if (performance.now() < until) requestAnimationFrame(step);
      else keeping = false;
    };
    requestAnimationFrame(step);
  }, { defer: true }));

  // отметки на полосе прокрутки, как в Chatterino
  const [marks, setMarks] = createSignal<{ id: string; at: number; color: string }[]>([]);
  const [thumb, setThumb] = createSignal({ top: 0, h: 100 });
  function measure() {
    const H = el.scrollHeight || 1;
    setThumb({ top: (el.scrollTop / H) * 100, h: Math.min(100, (el.clientHeight / H) * 100) });
    setMarks([...el.querySelectorAll<HTMLElement>("[data-mark]")].map((n) => ({
      id: n.dataset.id!, at: ((n.offsetTop + n.offsetHeight / 2) / H) * 100, color: n.dataset.mark!,
    })));
  }
  onMount(() => {
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    onCleanup(() => ro.disconnect());
  });
  // ползунок тянется мышью; текст при этом не выделяется
  const [dragging, setDragging] = createSignal(false);
  let dragged = false;
  const dragThumb = (e: PointerEvent) => {
    e.preventDefault();
    const thumbEl = e.currentTarget as HTMLElement;
    const track = thumbEl.parentElement!.getBoundingClientRect();
    const startY = e.clientY, startTop = el.scrollTop;
    thumbEl.setPointerCapture(e.pointerId);
    setDragging(true);
    dragged = false;
    document.body.classList.add("no-select");
    const move = (ev: PointerEvent) => {
      dragged = true;
      el.scrollTop = startTop + ((ev.clientY - startY) / track.height) * el.scrollHeight;
    };
    const up = () => {
      thumbEl.removeEventListener("pointermove", move);
      thumbEl.removeEventListener("pointerup", up);
      setDragging(false);
      document.body.classList.remove("no-select");
      setTimeout(() => { dragged = false; }, 0);
    };
    thumbEl.addEventListener("pointermove", move);
    thumbEl.addEventListener("pointerup", up);
  };
  const jumpTrack = (e: MouseEvent) => {
    if ((e.target as HTMLElement).classList.contains("scroll-thumb") || dragged) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    el.scrollTo({ top: ((e.clientY - r.top) / r.height) * el.scrollHeight - el.clientHeight / 2, behavior: "smooth" });
  };

  return (
    <>
      <div
        class="feed sk-brown"
        ref={el}
        onMouseMove={(e) => {
          // пауза только от настоящего движения мыши: окно, открытое или переключённое под курсором, не встаёт на паузу.
          // Chromium шлёт «пустые» mousemove после прокрутки и перестройки — их отсекаем по координатам.
          if (e.screenX === lastPt.x && e.screenY === lastPt.y) return;
          const first = lastPt.x < 0;
          lastPt = { x: e.screenX, y: e.screenY };
          if (!first) setHover(true);
        }}
        onMouseLeave={() => { setHover(false); if (atBottom()) toBottom(); }}
        onScroll={() => { remember(); measure(); }} classList={{ "with-pin": !!pins[ui.channel] && !ui.pinHidden }} onClick={() => setUi({ overlay: "none", notifyList: false })}>
        <div class="feed-inner">
          <Show when={!ui.channel}>
            {/* первый запуск: два шага — войти и добавить канал (К2) */}
            <div class="feed-empty first-run" onClick={(e) => e.stopPropagation()}>
              <b>Начнём</b>
              <div class="step" classList={{ done: !!currentProfile().account }}>
                <i>{currentProfile().account ? "✓" : "1"}</i>
                <div>
                  <b>{currentProfile().account ? `Вход: @${accountLogin(currentProfile().account)}` : "Войдите в Twitch"}</b>
                  <Show when={!currentProfile().account}>
                    <span>Без входа чат только читается, а поиск каналов не работает.</span>
                    <div class="row-gap">
                      <button class="pill accent" onClick={() => importFromLeafyrino()}>Взять аккаунт из Leafyrino</button>
                      <button class="pill" onClick={() => openSettings("accounts")}>Войти строкой…</button>
                    </div>
                  </Show>
                </div>
              </div>
              <div class="step">
                <i>2</i>
                <div>
                  <b>Добавьте канал</b>
                  <span>Поиск по названию{currentProfile().account ? "" : " (после входа)"} или логин Twitch.</span>
                  <div class="row-gap"><button class="pill accent" onClick={() => toggleOverlay("channels")}>Добавить канал</button></div>
                </div>
              </div>
            </div>
          </Show>
          <Show when={ui.channel && items().length === 0}>
            <div class="feed-empty">
              <b>Пока тихо</b>
              <span>Новые сообщения в {channelName(ui.channel)} появятся здесь.{appSettings.v?.history_on_join === false ? " Подгрузка недавних сообщений выключена в настройках." : ""}</span>
            </div>
          </Show>
          <For each={items()}>
            {(it, i) => {
              const m = msg(it);
              if (!m || ignored(m)) return null;
              // М7: граница между недавними сообщениями (до входа) и живыми
              const lastHistoric = () => !!m.flags.historic && !msg(items()[i() + 1])?.flags.historic;
              return (
                <>
                  <Message m={m} alt={i() % 2 === 1} focused={ui.focus === m.id} />
                  <Show when={lastHistoric()}><div class="history-line"><span>до входа</span></div></Show>
                </>
              );
            }}
          </For>
        </div>
      </div>
      <Show when={newCount() > 0}>
        <button class="new-msgs" onClick={() => toBottom()}>
          {hover() && atBottom() ? "⏸ пауза · " : ""}{newCount()} {newCount() === 1 ? "новое" : "новых"} ↓
        </button>
      </Show>
      <div class="scroll-track" classList={{ "with-pin": !!pins[ui.channel] && !ui.pinHidden }} onClick={jumpTrack}>
        <div class="scroll-thumb" classList={{ dragging: dragging() }} style={{ top: thumb().top + "%", height: thumb().h + "%" }} onPointerDown={dragThumb} />
        <For each={marks()}>
          {(k) => (
            <i
              class="scroll-mark"
              style={{ top: k.at + "%", background: k.color }}
              onClick={(e) => { e.stopPropagation(); setUi("focus", k.id); }}
            />
          )}
        </For>
      </div>
    </>
  );
}

function Composer() {
  let input!: HTMLTextAreaElement;
  let box!: HTMLDivElement;
  const [sugs, setSugs] = createSignal<Suggestion[]>([]);
  const [sel, setSel] = createSignal(0);
  let histPos = -1;

  // ➤ отправляет (видна только при тексте), 😊 всегда открывает эмоуты: одна кнопка на два дела путала
  const send = () => {
    if (ui.draft.trim()) { sendDraft(); histPos = -1; }
    input.focus();
  };
  // поле растёт вверх, когда текст не влезает в строку
  const fit = () => { input.style.height = "auto"; input.style.height = Math.min(input.scrollHeight, 132) + "px"; };
  createEffect(on(() => ui.draft, () => queueMicrotask(fit)));
  onMount(() => {
    const ro = new ResizeObserver(() => box.closest<HTMLElement>(".win")!.style.setProperty("--composer-h", box.offsetHeight + "px"));
    ro.observe(box);
    // файл можно бросить в любое место окна чата: предложим загрузить
    const over = (e: DragEvent) => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault(); };
    const drop = (e: DragEvent) => {
      const f = e.dataTransfer?.files?.[0];
      if (!f) return;
      e.preventDefault();
      offerUpload(f);
    };
    document.addEventListener("dragover", over);
    document.addEventListener("drop", drop);
    onCleanup(() => { ro.disconnect(); document.removeEventListener("dragover", over); document.removeEventListener("drop", drop); });
  });
  const onPaste = (e: ClipboardEvent) => {
    const f = e.clipboardData?.files?.[0];
    if (!f) return; // обычный текст вставляется как обычно
    e.preventDefault();
    offerUpload(f);
  };

  const refresh = (tab = false) => {
    const [a, , w] = wordAt(input.value, input.selectionStart);
    const list = suggest(w, a === 0, tab);
    setSugs(list);
    setSel(0);
    return list;
  };
  const accept = (sg: Suggestion) => {
    const [a, b] = wordAt(input.value, input.selectionStart);
    const v = input.value;
    const next = v.slice(0, a) + sg.value + " " + v.slice(b).replace(/^\s/, "");
    setUi("draft", next);
    setSugs([]);
    queueMicrotask(() => { const pos = a + sg.value.length + 1; input.setSelectionRange(pos, pos); input.focus(); });
  };

  const onKey = (e: KeyboardEvent) => {
    const list = sugs();
    if (list.length) {
      if (e.key === "ArrowDown" || (e.key === "Tab" && !e.shiftKey)) { e.preventDefault(); setSel((i) => (i + 1) % list.length); if (e.key === "Tab" && list.length === 1) accept(list[0]); return; }
      if (e.key === "ArrowUp" || (e.key === "Tab" && e.shiftKey)) { e.preventDefault(); setSel((i) => (i - 1 + list.length) % list.length); return; }
      // слово уже набрано целиком (например «/help») — Enter отправляет, а не дополняет
      if (e.key === "Enter" && list[sel()].value !== wordAt(input.value, input.selectionStart)[2]) { e.preventDefault(); accept(list[sel()]); return; }
      if (e.key === "Enter") setSugs([]);
      if (e.key === "Escape") { e.preventDefault(); setSugs([]); return; }
    }
    if (e.key === "Tab") {
      e.preventDefault();
      const l = refresh(true);
      if (l.length === 1) accept(l[0]);
      return;
    }
    if (e.key === "Escape" && ui.reply) { e.preventDefault(); setUi("reply", null); return; }
    // ↑ ↓ в пустом поле (или при листании) — история отправленного
    if ((e.key === "ArrowUp" || e.key === "ArrowDown") && (!ui.draft || histPos >= 0) && sentHistory.length) {
      e.preventDefault();
      histPos = e.key === "ArrowUp" ? Math.min(histPos + 1, sentHistory.length - 1) : histPos - 1;
      setUi("draft", histPos >= 0 ? sentHistory[sentHistory.length - 1 - histPos] : "");
      return;
    }
    if (e.key === "Enter") { e.preventDefault(); send(); }
  };

  return (
    <div class="composer" ref={box}>
      <Show when={sugs().length}>
        <div class="suggest glass-strong">
          <For each={sugs()}>
            {(sg, i) => (
              <button class="sug" classList={{ on: i() === sel() }} onMouseDown={(e) => { e.preventDefault(); accept(sg); }} onMouseEnter={() => setSel(i())}>
                <Show when={sg.img} fallback={<span class="sug-ico">{sg.kind === "command" ? "/" : "@"}</span>}>
                  <img src={sg.img} alt="" />
                </Show>
                <b>{sg.label}</b>
                <small>{sg.hint}</small>
              </button>
            )}
          </For>
          <div class="sug-help">↑↓ или Tab выбрать · Enter вставить · Esc закрыть</div>
        </div>
      </Show>
      <Show when={connProblem()}>
        {(c) => (
          <div class="reply-bar conn-bar glass">
            <span class="reply-ico">⚠</span>
            <span class="reply-txt">{c().text}</span>
            <Show when={c().login}><button class="mini" onClick={() => openSettings("accounts")}>Аккаунты</button></Show>
          </div>
        )}
      </Show>
      <Show when={upload.file}>
        {(f) => (
          <div class="reply-bar upload-bar glass">
            <span class="reply-ico">⇪</span>
            <span class="reply-txt">{upload.busy ? "Загружаю" : "Загрузить"} <b>{f().name || "файл"}</b> ({fileSize(f().size)}) на {uploaderHost()}{upload.busy ? "…" : "?"}</span>
            <Show when={!upload.busy}>
              <button class="mini" onClick={confirmUpload}>Загрузить</button>
              <button class="icon-btn small-x" title="Не загружать" onClick={() => setUpload({ file: null, busy: false })}><Icon name="close" size={14} /></button>
            </Show>
          </div>
        )}
      </Show>
      <Show when={ui.reply}>
        {(r) => (
          <div class="reply-bar glass">
            <span class="reply-ico">↪</span>
            <span class="reply-txt">Ответ <b>@{r().display_name}</b>: {r().body}</span>
            <button class="icon-btn small-x" title="Отменить ответ (Esc)" onClick={() => setUi("reply", null)}><Icon name="close" size={14} /></button>
          </div>
        )}
      </Show>
      <div class="input glass sk-white">
        <textarea
          ref={input}
          title="«:» эмоуты, «/» команды, «@» ники, Tab — дополнить слово, ↑ — прошлые сообщения"
          rows={1}
          placeholder={effectiveAccount() ? `Сообщение в ${channelName(ui.channel)}` : currentProfile().account ? "Анонимно: только чтение" : "Без аккаунта: только чтение (⚙ → Аккаунты)"}
          disabled={!effectiveAccount()}
          value={ui.draft}
          onInput={(e) => { setUi("draft", e.currentTarget.value.replace(/\n/g, " ")); histPos = -1; refresh(); }}
          onKeyDown={onKey}
          onPaste={onPaste}
          onBlur={() => setTimeout(() => setSugs([]), 100)}
        />
        <button class="emote-btn sk-green" classList={{ open: ui.overlay === "emotes" }} title="Эмоуты (Ctrl+E)" onClick={() => { toggleOverlay("emotes"); input.focus(); }}>
          <Icon name="smile" size={20} />
        </button>
        <Show when={ui.draft.trim()}>
          <button class="send hasText" title="Отправить (Enter)" onClick={send}>
            <span class="ico-send"><Icon name="send" size={18} /></span>
          </button>
        </Show>
      </div>
    </div>
  );
}

/** Красное: каналы профиля + смена профиля. Выезжает из красного списка. */
function ChannelsPanel() {
  // Поле сверху: и поиск по своему списку, и добавление нового канала (логин, @логин или ссылка twitch.tv/...)
  const [query, setQuery] = createSignal("");
  const [hits, setHits] = createSignal<ChannelSearchHit[]>([]);
  const [sel, setSel] = createSignal(0);
  let input!: HTMLInputElement;
  let list!: HTMLDivElement;

  const q = () => query().trim().toLowerCase();
  const mine = () => currentProfile().channels;
  const shown = () => (q() ? mine().filter((l) => l.includes(q()) || channelName(l).toLowerCase().includes(q())) : mine());
  /** Что можно добавить: точный логин из ввода + находки поиска Twitch, которых ещё нет в профиле. */
  const toAdd = () => {
    if (!q()) return [];
    const exact = parseLogin(query());
    const out: { login: string; name: string; sub: string; live: boolean }[] = [];
    // сначала находки поиска Twitch, «добавить по логину как есть» — последним, чтобы Enter не добавлял опечатку
    for (const h of hits()) {
      if (mine().includes(h.login)) continue;
      out.push({ login: h.login, name: h.display_name, sub: h.live ? `в эфире · ${h.category ?? ""}` : "не в эфире", live: h.live });
    }
    if (exact && !mine().includes(exact) && !out.some((o) => o.login === exact)) {
      out.push({ login: exact, name: exact, sub: "добавить по логину", live: false });
    }
    return out.slice(0, 5);
  };
  /** Общий список для стрелок ↑↓ и Enter: сначала свои, потом добавляемые. */
  const flat = () => [...shown().map((l) => ({ kind: "mine" as const, login: l })), ...toAdd().map((a) => ({ kind: "add" as const, login: a.login }))];

  let searchTimer: number | undefined;
  createEffect(on(q, (text) => {
    setSel(0);
    clearTimeout(searchTimer);
    if (text.length < 2) { setHits([]); return; }
    // поиск Twitch через ядро (Helix search/channels), с задержкой, чтобы не дёргать на каждую букву
    searchTimer = window.setTimeout(() => core.call("channels.search", { query: text }).then((r) => q() === text && setHits(r)), 180);
  }));
  // при открытии окна — фокус в поле, при закрытии — сброс
  createEffect(on(() => ui.overlay === "channels", (open) => {
    if (open) requestAnimationFrame(() => input?.focus({ preventScroll: true }));
    else { setQuery(""); setUi("renaming", null); }
  }));

  const pick = (i = sel()) => {
    const it = flat()[i];
    if (!it) return;
    if (it.kind === "add") addChannel(it.login); else openChannel(it.login);
    setQuery("");
  };
  const onKey = (e: KeyboardEvent) => {
    const n = flat().length;
    if (e.key === "ArrowDown") { e.preventDefault(); setSel((sel() + 1) % Math.max(n, 1)); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setSel((sel() - 1 + n) % Math.max(n, 1)); }
    else if (e.key === "Enter") { e.preventDefault(); pick(); }
    else if (e.key === "F2") { e.preventDefault(); const it = flat()[sel()]; setUi("renaming", q() && it?.kind === "mine" ? it.login : ui.channel); }
    else if (e.key === "Escape") { e.preventDefault(); if (query()) setQuery(""); else setUi("overlay", "none"); }
  };

  // ---- нажатие на плашку: канал переключается сразу при нажатии; удержание поднимает плашку для перетаскивания ----
  const HOLD_MS = 500; // сколько держать, чтобы поднять плашку
  const [drag, setDrag] = createSignal<{ login: string; dy: number; over: number; h: number } | null>(null);
  const press = (e: PointerEvent, login: string) => {
    if (e.button === 0 && e.shiftKey) { popout(login); return; } // Shift+клик — отдельное окно
    if (e.button !== 0 || ui.renaming === login || (e.target as HTMLElement).closest(".ch-remove")) return;
    openChannel(login, true, true); // переключение на нажатии, окно пока не закрываем
    const y0 = e.clientY, x0 = e.clientX;
    let lifted = false;
    let from = -1, rowH = 46;
    const hold = window.setTimeout(() => {
      if (q()) return; // при фильтре порядок не меняем
      lifted = true;
      from = mine().indexOf(login);
      rowH = list.querySelector<HTMLElement>(".ch-item")?.offsetHeight ?? 46;
      document.body.classList.add("no-select");
      setDrag({ login, dy: 0, over: from, h: rowH });
    }, HOLD_MS);
    const move = (ev: PointerEvent) => {
      if (!lifted) {
        if (Math.hypot(ev.clientX - x0, ev.clientY - y0) > 6) clearTimeout(hold); // повёл мышь до подъёма — это не удержание
        return;
      }
      const dy = ev.clientY - y0;
      setDrag({ login, dy, h: rowH, over: Math.max(0, Math.min(mine().length - 1, from + Math.round(dy / rowH))) });
    };
    const up = () => {
      clearTimeout(hold);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (!lifted) { setUi("overlay", "none"); return; } // обычный клик: канал уже открыт, закрываем окно
      document.body.classList.remove("no-select");
      const d = drag();
      setDrag(null);
      if (d && d.over !== from) moveChannel(login, d.over); // после перетаскивания окно остаётся открытым
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  /** Сдвиг строки во время перетаскивания: тащимая едет за мышью, остальные расступаются. */
  const shift = (login: string, i: number) => {
    const d = drag();
    if (!d) return 0;
    if (d.login === login) return d.dy;
    const from = mine().indexOf(d.login);
    const h = d.h;
    if (from < d.over && i > from && i <= d.over) return -h;
    if (from > d.over && i < from && i >= d.over) return h;
    return 0;
  };

  return (
    <div class="panel channels-panel glass-strong sk-red-panel" data-anim="both" inert={ui.overlay !== "channels"} classList={{ open: ui.overlay === "channels" }}>
      <div class="ch-search">
        <input
          ref={input}
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={onKey}
          placeholder="Найти или добавить канал…"
          spellcheck={false}
        />
        <Show when={query()}><button class="icon-btn small-x" title="Очистить" onClick={() => { setQuery(""); input.focus(); }}><Icon name="close" size={12} /></button></Show>
      </div>
      <div class="ch-list" ref={list}>
        <For each={shown()} fallback={<Show when={q() && !toAdd().length}><div class="muted small pad">Ничего не нашлось</div></Show>}>
          {(login, i) => {
            const c = () => channels.find((x) => x.login === login) ?? { ...currentChannel(), login, display_name: login, alias: null, muted: false };
            const renaming = () => ui.renaming === login;
            return (
              <div
                class="ch-item"
                classList={{ dragging: drag()?.login === login, moving: !!drag() }}
                style={{ transform: `translateY(${shift(login, i())}px)` }}
              >
                <div
                  class="ch-row"
                  role="button"
                  tabIndex={-1}
                  classList={{ active: ui.channel === login, muted: c().muted, sel: !!q() && sel() === i() }}
                  title="Клик — открыть, удерживать — перетащить, ПКМ — меню"
                  onPointerDown={(e) => press(e, login)}
                  onContextMenu={(e) => { e.preventDefault(); setUi("ctx", { kind: "channel", id: login, x: e.clientX, y: e.clientY }); }}
                >
                  <span class="live-dot" classList={{ on: c().live }} />
                  <span class="ch-row-text">
                    <Show when={renaming()} fallback={
                      <b>
                        {channelName(login)}<Show when={c().alias}><i class="real-name"> {c().display_name}</i></Show>
                      </b>
                    }>
                      <input
                        class="rename"
                        value={c().alias ?? c().display_name}
                        ref={(el) => requestAnimationFrame(() => { el.focus(); el.select(); })}
                        onClick={(e) => e.stopPropagation()}
                        onKeyDown={(e) => {
                          e.stopPropagation();
                          if (e.key === "Enter") e.currentTarget.blur();
                          if (e.key === "Escape") { e.currentTarget.dataset.cancel = "1"; e.currentTarget.blur(); }
                        }}
                        onBlur={(e) => {
                          if (!e.currentTarget.dataset.cancel) {
                            const v = e.currentTarget.value.trim();
                            updateChannel(login, { alias: v && v !== c().display_name ? v : null });
                          }
                          setUi("renaming", null);
                        }}
                      />
                    </Show>
                    <small>{c().live ? `${c().category} · ${c().viewers}` : "не в эфире"}</small>
                  </span>
                  <Show when={c().unread && !c().muted}>
                    {/* цвет счётчика = тип уведомления: ▷ пинг, □ активность, иначе нейтральный */}
                    <span
                      class="count"
                      classList={{ plain: channelSignal(login) === "none" }}
                      style={channelSignal(login) !== "none" ? { background: SIGNAL_INFO[channelSignal(login)].color } : {}}
                      title={SIGNAL_INFO[channelSignal(login)].title}
                    >
                      {c().unread}
                    </span>
                  </Show>
                  <button class="ch-remove" title="Убрать из профиля" onClick={(e) => { e.stopPropagation(); removeChannel(login); }}>
                    <Icon name="close" size={12} />
                  </button>
                </div>
              </div>
            );
          }}
        </For>
        <Show when={toAdd().length}>
          <div class="panel-title">Добавить</div>
          <For each={toAdd()}>
            {(a, j) => (
              <button class="ch-row add" classList={{ sel: sel() === shown().length + j() }} onClick={() => { addChannel(a.login); setQuery(""); }}>
                <span class="plus">+</span>
                <span class="live-dot" classList={{ on: a.live }} />
                <span class="ch-row-text"><b>{a.name}</b><small>{a.sub}</small></span>
              </button>
            )}
          </For>
        </Show>
      </div>
      <div class="panel-sep" />
      <div class="profiles">
        <For each={profiles}>
          {(p, i) => (
            <button
              class="profile-chip"
              classList={{ active: ui.profile === i(), anon: !!p.account && !!p.anonymous, noacc: !p.account }}
              onClick={() => { useProfile(i()); setUi("overlay", "channels"); }}
              title={!p.account ? "Без аккаунта: только чтение" : p.anonymous ? `Анонимный режим (аккаунт @${accountLogin(p.account)} сохранён)` : "Аккаунт @" + accountLogin(p.account)}
            >
              {p.name}
            </button>
          )}
        </For>
        <button class="profile-chip add" title="Профили: создать, копировать, перенести данные" onClick={() => openSettings("profiles")}>+</button>
      </div>
    </div>
  );
}

/** Зелёное: эмоуты с поиском и недавними. Пикер не закрывается после выбора, можно набрать несколько. */
const RECENT_KEY = "slino.recentEmotes";
function EmotesPanel() {
  const [q, setQ] = createSignal("");
  const [recent, setRecent] = createSignal<string[]>(JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]"));
  const insert = (name: string) => {
    setUi("draft", (d) => (d && !d.endsWith(" ") ? d + " " : d) + name + " ");
    const next = [name, ...recent().filter((n) => n !== name)].slice(0, 24);
    setRecent(next);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  };
  const all = () => {
    const seen = new Map<string, { name: string; url: string; zero_width: boolean }>();
    for (const s of emoteSets) for (const e of s.emotes) if (!seen.has(e.name)) seen.set(e.name, e);
    return seen;
  };
  const sets = () => {
    const needle = q().trim().toLowerCase();
    const rec = recent().map((n) => all().get(n)).filter((e): e is NonNullable<typeof e> => !!e);
    const base = [...(rec.length ? [{ title: "Недавние", emotes: rec }] : []), ...emoteSets.filter((s) => s.provider !== "recent")];
    if (!needle) return base;
    const found = [...all().values()].filter((e) => e.name.toLowerCase().includes(needle))
      .sort((a, b) => Number(b.name.toLowerCase().startsWith(needle)) - Number(a.name.toLowerCase().startsWith(needle)));
    return [{ title: found.length ? `Найдено: ${found.length}` : "Ничего не найдено", emotes: found }];
  };
  const cell = (e: { name: string; url: string; zero_width: boolean }) => (
    <button class="emote-cell" title={e.name + (e.zero_width ? " (zero-width)" : "")} onClick={() => insert(e.name)}>
      <img src={e.url} alt={e.name} />
    </button>
  );
  return (
    <div class="panel emotes-panel glass-strong sk-green-panel" data-anim="fade" inert={ui.overlay !== "emotes"} classList={{ open: ui.overlay === "emotes" }}>
      <input class="emote-search" placeholder="Поиск эмоута" value={q()} onInput={(e) => setQ(e.currentTarget.value)}
        onKeyDown={(e) => { if (e.key === "Enter") { const first = sets()[0]?.emotes[0]; if (first && q()) { insert(first.name); setQ(""); } } }} />
      <div class="tab-body">
        <Show when={emoteSets.length} fallback={<div class="muted small">Эмоуты канала ещё загружаются (7TV, BTTV, FFZ)</div>}>
          <For each={sets()}>
            {(s) => (
              <section>
                <div class="panel-title">{s.title}</div>
                <div class="emote-grid"><For each={s.emotes}>{(e) => cell(e)}</For></div>
              </section>
            )}
          </For>
        </Show>
      </div>
    </div>
  );
}

export function ChatWindow() {
  return (
    <div class="win-wrap" classList={{ sketch: ui.sketchColors }}>
      <Show when={ui.win !== "open"}>
        <div class="win-gone">
          <b>{ui.win === "minimized" ? "Окно свёрнуто" : "Окно закрыто"}</b>
          <span class="muted">{ui.win === "minimized" ? "Обычный клик по ✕ сворачивает." : "Shift+клик или ПКМ по ✕ закрывает."}</span>
          <button class="pill accent" onClick={() => setUi("win", "open")}>{ui.win === "minimized" ? "Развернуть" : "Открыть снова"}</button>
        </div>
      </Show>
      <div class="win" classList={{ minimized: ui.win === "minimized", closed: ui.win === "closed" }}>
        <Feed />
        <LinkPreviewCard />
        <NotifyList />
        <Show when={ui.channel}><Pin /></Show>
        <Header />
        <Composer />
        <ChannelsPanel />
        <MorePanel />
        <ContextMenu />
        <EmotesPanel />
        <Show when={ui.toast}>
          {(t) => (
            <div class="toast" classList={{ "with-action": !!t().action }}>
              {t().text}
              <Show when={t().action}>{(a) => <button onClick={() => { a().run(); setUi("toast", null); }}>{a().label}</button>}</Show>
            </div>
          )}
        </Show>
      </div>
      <Show when={!isApp && ui.userCard && ui.win === "open"}><UserCard /></Show>
      <Show when={!isApp && ui.thread && ui.win === "open"}><ThreadWindow /></Show>
      <Show when={!isApp && ui.settings !== null}><SettingsWindow /></Show>
      <For each={isApp ? [] : ui.popouts}>{(login, i) => <ChatPopout login={login} index={i()} />}</For>
    </div>
  );
}
