// Отдельные окна Tauri: настройки, карточка пользователя, тред, чат канала.
// Каждое окно — тот же интерфейс (index.html) с параметром ?view=…, данные берёт из ядра само.
// В браузере (макет) ничего этого нет: окна рисуются внутри страницы, как раньше.
import { createEffect } from "solid-js";
import { isApp, view, windowAction, type View } from "./tauri";
import { setUi, ui } from "../state";

/** Окна рисуются как отдельные окна Tauri (а не внутри окна чата). */
export const nativeWindows = isApp;

type Size = { width: number; height: number; minWidth: number; minHeight: number };
const SIZES: Record<Exclude<View["kind"], "main">, Size> = {
  settings: { width: 860, height: 640, minWidth: 560, minHeight: 420 },
  user: { width: 380, height: 560, minWidth: 320, minHeight: 360 },
  thread: { width: 440, height: 620, minWidth: 340, minHeight: 360 },
  chat: { width: 420, height: 760, minWidth: 320, minHeight: 420 },
};

function labelOf(v: Exclude<View, { kind: "main" }>) {
  const safe = (s: string) => s.replace(/[^a-zA-Z0-9_-]/g, "_");
  switch (v.kind) {
    case "settings": return "settings";
    case "user": return `user-${safe(v.channel)}-${safe(v.login)}`;
    case "thread": return `thread-${safe(v.id)}`;
    case "chat": return `chat-${safe(v.login)}`;
  }
}

/** Размер окна не больше 90 % рабочей области экрана (на маленьком экране окно не вылезает за край). */
async function fitToScreen(size: Size): Promise<Size> {
  try {
    const { currentMonitor } = await import("@tauri-apps/api/window");
    const m = await currentMonitor();
    if (!m) return size;
    const area = m.workArea?.size ?? m.size;
    const maxW = Math.floor(area.width / m.scaleFactor * 0.9), maxH = Math.floor(area.height / m.scaleFactor * 0.9);
    const width = Math.min(size.width, maxW), height = Math.min(size.height, maxH);
    return { width, height, minWidth: Math.min(size.minWidth, width), minHeight: Math.min(size.minHeight, height) };
  } catch {
    return size;
  }
}

export async function openWindow(v: Exclude<View, { kind: "main" }>) {
  const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  const label = labelOf(v);
  const old = await WebviewWindow.getByLabel(label);
  if (old) { await old.unminimize().catch(() => {}); await old.setFocus(); return; }
  const params = new URLSearchParams({ view: v.kind, ...Object.fromEntries(Object.entries(v).filter(([k]) => k !== "kind")) });
  const title = v.kind === "settings" ? "sLINO — настройки" : v.kind === "user" ? `sLINO — ${v.login}` : v.kind === "thread" ? "sLINO — тред" : `sLINO — ${v.login}`;
  const w = new WebviewWindow(label, {
    url: "index.html?" + params.toString(), title, ...(await fitToScreen(SIZES[v.kind])), center: true,
    decorations: false, shadow: true, resizable: true, dragDropEnabled: false, transparent: v.kind === "chat", focus: true,
  });
  w.once("tauri://error", (e) => console.warn("[sLINO] окно не открылось:", e));
}

/** Подготовить состояние окна-вида до первой отрисовки. */
export function applyView() {
  switch (view.kind) {
    case "settings": setUi("settings", view.section); break;
    case "user": setUi({ channel: view.channel, userCard: view.login }); break;
    case "thread": setUi({ channel: view.channel, thread: view.id }); break;
    case "chat": setUi("channel", view.login); break;
  }
}

/** Связь состояния с окнами: открыть отдельное окно вместо встроенного, закрыть своё окно, когда его закрыли в интерфейсе. */
export function wireWindows() {
  if (!nativeWindows) return;
  const own = view.kind;
  createEffect(() => {
    const s = ui.settings;
    if (s !== null && own !== "settings") { setUi("settings", null); openWindow({ kind: "settings", section: s }); }
    if (s === null && own === "settings") windowAction("close");
  });
  createEffect(() => {
    const u = ui.userCard;
    if (u && own !== "user") { setUi("userCard", null); openWindow({ kind: "user", login: u, channel: ui.channel }); }
    if (!u && own === "user") windowAction("close");
  });
  createEffect(() => {
    const t = ui.thread;
    if (t && own !== "thread") { setUi("thread", null); openWindow({ kind: "thread", id: t, channel: ui.channel }); }
    if (!t && own === "thread") windowAction("close");
  });
  createEffect(() => {
    const list = ui.popouts;
    if (list.length) { setUi("popouts", []); for (const login of list) openWindow({ kind: "chat", login }); }
  });
  // заголовки встроенных окон таскают само окно Tauri
  if (own !== "main" && own !== "chat") {
    document.addEventListener("pointerdown", (e) => {
      const t = e.target as HTMLElement;
      if (e.button === 0 && t.closest(".popup-title") && !t.closest("button, input, select, textarea")) {
        import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().startDragging());
      }
    });
  }
}
