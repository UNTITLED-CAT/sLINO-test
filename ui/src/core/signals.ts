// Д1: сигналы, когда окно не в фокусе — звук, мигание кнопки на панели задач, уведомление Windows.
// Включаются в ⚙ → Сигналы. Работают только в главном окне (иначе отдельные окна чата дублировали бы звук).
import { invoke } from "@tauri-apps/api/core";
import { isApp } from "./tauri";

let audio: AudioContext | null = null;
/** Короткий двухтоновый сигнал без файлов. */
export function beep() {
  try {
    audio ??= new AudioContext();
    const t = audio.currentTime;
    for (const [f, d] of [[880, 0], [1320, 0.12]] as const) {
      const o = audio.createOscillator(), g = audio.createGain();
      o.frequency.value = f;
      g.gain.setValueAtTime(0.0001, t + d);
      g.gain.exponentialRampToValueAtTime(0.18, t + d + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, t + d + 0.16);
      o.connect(g).connect(audio.destination);
      o.start(t + d); o.stop(t + d + 0.18);
    }
    document.documentElement.dataset.beeps = String(Number(document.documentElement.dataset.beeps ?? 0) + 1);
  } catch { /* звук недоступен — не мешаем остальному */ }
}

/** Мигнуть кнопкой окна на панели задач. */
export async function flash() {
  document.documentElement.dataset.flashes = String(Number(document.documentElement.dataset.flashes ?? 0) + 1);
  if (!isApp) return;
  try {
    const { getCurrentWindow, UserAttentionType } = await import("@tauri-apps/api/window");
    await getCurrentWindow().requestUserAttention(UserAttentionType.Informational);
  } catch (e) { console.warn("[sLINO] мигание окна:", e); }
}

/** Уведомление Windows (плагин notification). */
export async function osNotify(title: string, body: string) {
  document.documentElement.dataset.toasts = String(Number(document.documentElement.dataset.toasts ?? 0) + 1);
  if (!isApp) return;
  try { await invoke("plugin:notification|notify", { options: { title, body } }); }
  catch (e) { console.warn("[sLINO] уведомление Windows:", e); }
}

/** Окно «не смотрит»: свёрнуто, скрыто или без фокуса. */
export const away = () => document.hidden || !document.hasFocus();
