// Чат в отдельном окне. В Tauri — отдельное WebviewWindow со своим каналом; данные те же (поток chat из ядра).
import { createEffect, createSignal, For, on, Show } from "solid-js";
import { Portal } from "solid-js/web";
import type { ChatMessage } from "../types/ChatMessage";
import { channelInfo, channelName, closePopout, effectiveAccount, feeds, openChannel, sendText } from "../state";
import { Icon } from "./Icon";
import { Message } from "./Message";

export function ChatPopout(p: { login: string; index: number }) {
  const [off, setOff] = createSignal({ x: 0, y: 0 });
  const [text, setText] = createSignal("");
  let list!: HTMLDivElement;
  let stick = true;
  const msgs = () => (feeds[p.login] ?? []).filter((i) => i.type === "message") as unknown as ChatMessage[];
  const info = () => channelInfo(p.login);

  createEffect(on(() => msgs().length, () => queueMicrotask(() => { if (stick && list) list.scrollTop = list.scrollHeight; })));
  const drag = (e: PointerEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    const start = { x: e.clientX - off().x, y: e.clientY - off().y };
    const move = (ev: PointerEvent) => setOff({ x: ev.clientX - start.x, y: ev.clientY - start.y });
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const send = () => { if (!text().trim()) return; sendText(text(), null, p.login); setText(""); stick = true; };

  return (
    <Portal>
      <div class="popout glass-strong" style={{ left: `${90 + p.index * 36}px`, top: `${150 + p.index * 36}px`, transform: `translate(${off().x}px, ${off().y}px)` }}>
        <div class="popup-title" onPointerDown={drag}>
          <span class="live-dot" classList={{ on: !!info()?.live }} />
          <b class="popout-name">{channelName(p.login)}</b>
          <span class="muted small">{info()?.live ? `${info()!.viewers} зрителей` : "не в эфире"}</span>
          <span class="grow" />
          <button class="icon-btn small-x" title="Открыть в главном окне" onClick={() => { openChannel(p.login); closePopout(p.login); }}>⤢</button>
          <button class="icon-btn small-x" title="Закрыть окно" onClick={() => closePopout(p.login)}><Icon name="close" size={14} /></button>
        </div>
        <div class="popout-feed" ref={list} onScroll={() => { stick = list.scrollHeight - list.scrollTop - list.clientHeight < 30; }}>
          <For each={msgs()} fallback={<div class="muted small pad">Сообщений пока нет</div>}>
            {(m, i) => <Message m={m} alt={i() % 2 === 1} focused={false} compact />}
          </For>
        </div>
        <div class="th-input">
          <input
            value={text()}
            disabled={!effectiveAccount()}
            onInput={(e) => setText(e.currentTarget.value)}
            onKeyDown={(e) => e.key === "Enter" && send()}
            placeholder={effectiveAccount() ? `Сообщение в ${channelName(p.login)}` : "Без аккаунта: только чтение"}
          />
          <button class="send hasText" onClick={send}><span class="ico-send"><Icon name="send" size={16} /></span></button>
        </div>
      </div>
    </Portal>
  );
}
