// Настоящее ядро в окне Tauri: запросы — команда core_call, потоки — core_on с Tauri Channel.
// Ядро (Rust, модуль ui-bridge) отвечает теми же именами и формами, что и заглушка ./mock.ts.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { CoreBridge, Requests, Streams } from "./bridge";

/** Запущено ли внутри окна Tauri (а не в браузере как макет). */
export const isApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const tauriCore: CoreBridge = {
  call<K extends keyof Requests>(name: K, args: Requests[K]["args"]) {
    return invoke<Requests[K]["result"]>("core_call", { name, args }).catch((e) => {
      console.warn(`[sLINO] ${String(name)}:`, e);
      throw e;
    });
  },
  on<K extends keyof Streams>(name: K, fn: (payload: Streams[K]) => void) {
    let live = true;
    const ch = new Channel<Streams[K] | { error: string }>();
    ch.onmessage = (m) => {
      if (!live) return;
      if (m && typeof m === "object" && "error" in m && Object.keys(m).length === 1) console.warn(`[sLINO] поток ${String(name)}:`, m.error);
      else fn(m as Streams[K]);
    };
    invoke("core_on", { name, channel: ch }).catch((e) => console.warn(`[sLINO] поток ${String(name)}:`, e));
    return () => { live = false; };
  },
};

// Windows: отпущенный Alt (в т.ч. после Shift+Alt — смены раскладки) включает «режим меню» окна,
// и следующая буква уходит в него, а не в поле ввода. Гасим Alt сами; смену раскладки это не трогает.
if (isApp) {
  const eatAlt = (e: KeyboardEvent) => { if (e.key === "Alt" || e.key === "AltGraph") e.preventDefault(); };
  window.addEventListener("keydown", eatAlt, true);
  window.addEventListener("keyup", eatAlt, true);
}

/** Масштаб интерфейса (1 = 100 %). В окне — масштаб WebView (как Ctrl+колесо в браузере), в браузере — CSS zoom. */
export async function applyScale(f: number) {
  document.documentElement.dataset.scale = String(Math.round(f * 100));
  if (isApp) {
    try {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      await getCurrentWebview().setZoom(f);
      return;
    } catch (e) { console.warn("[sLINO] масштаб окна:", e); }
  }
  (document.documentElement.style as CSSStyleDeclaration & { zoom: string }).zoom = f === 1 ? "" : String(f);
}

/** Окно приложения: свернуть / закрыть / таскать за шапку. */
export async function windowAction(a: "minimize" | "close") {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const w = getCurrentWindow();
  return a === "minimize" ? w.minimize() : w.close();
}

// ---------- какое окно ----------
export type View =
  | { kind: "main" }
  | { kind: "settings"; section: string }
  | { kind: "user"; login: string; channel: string }
  | { kind: "thread"; id: string; channel: string }
  | { kind: "chat"; login: string };

function parse(): View {
  const q = new URLSearchParams(typeof location === "undefined" ? "" : location.search);
  const g = (k: string) => q.get(k) ?? "";
  switch (q.get("view")) {
    case "settings": return { kind: "settings", section: g("section") || "chat" };
    case "user": return { kind: "user", login: g("login"), channel: g("channel") };
    case "thread": return { kind: "thread", id: g("id"), channel: g("channel") };
    case "chat": return { kind: "chat", login: g("login") };
    default: return { kind: "main" };
  }
}

/** Что показывает это окно. */
export const view: View = isApp ? parse() : { kind: "main" };


/** Открыть ссылку во внешнем браузере (в окне приложения window.open не работает). */
export function openUrl(url: string) {
  if (!/^https?:\/\//i.test(url)) url = "https://" + url;
  if (isApp) invoke("plugin:opener|open_url", { url }).catch((e) => console.warn("[sLINO] ссылка:", e));
  else openUrl(url);
}

// Ссылки <a href> в окне приложения уводят во внешний браузер.
if (isApp) {
  document.addEventListener("click", (e) => {
    const a = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
    if (a && /^https?:/i.test(a.href)) { e.preventDefault(); openUrl(a.href); }
  }, true);
}
