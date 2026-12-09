import type { JSX } from "solid-js";
import type { Signal } from "../types/needed";

const bell = "M6 9a6 6 0 0 1 12 0c0 6 2.5 8 2.5 8h-17S6 15 6 9Z";
const clap = "M10 20.5a2.2 2.2 0 0 0 4 0";

/** ○ ничего, □ активность в отмеченных чатах, △ пинг. */
export function SignalIcon(props: { signal: Signal; size?: number }) {
  const s = () => props.size ?? 18;
  return (
    <svg width={s()} height={s()} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linejoin="round">
      {props.signal === "none" ? <circle cx="12" cy="12" r="7.5" />
        : props.signal === "activity" ? <rect x="5" y="5" width="14" height="14" rx="1.5" fill="currentColor" fill-opacity=".25" />
        : <path d="M5 3.5 20.5 12 5 20.5Z" fill="currentColor" fill-opacity=".3" />}
    </svg>
  );
}

export function Icon(props: { name: "chevron" | "close" | "send" | "play" | "eyeOff" | "smile" | "pin" | "dots" | "reply" | "thread" | "user"; size?: number }) {
  const s = () => props.size ?? 18;
  const d: Record<string, JSX.Element> = {
    chevron: <path d="m6 9 6 6 6-6" />,
    close: <path d="M6 6l12 12M18 6 6 18" />,
    send: <path d="m9 5 7 7-7 7" />,
    play: <path d="M8 5.5v13l10.5-6.5Z" />,
    eyeOff: <><path d="M3 3l18 18" /><path d="M10.6 5.1A9.8 9.8 0 0 1 12 5c5 0 9 5 9 7a9 9 0 0 1-2.4 3.4M6.5 6.6C4.3 8 3 10.4 3 12c0 2 4 7 9 7a9.4 9.4 0 0 0 4.2-1" /></>,
    smile: <><circle cx="12" cy="12" r="9" /><path d="M8.5 14.5a4.5 4.5 0 0 0 7 0M9 9.5h.01M15 9.5h.01" /></>,
    dots: <><circle cx="12" cy="5" r="1.6" fill="currentColor" /><circle cx="12" cy="12" r="1.6" fill="currentColor" /><circle cx="12" cy="19" r="1.6" fill="currentColor" /></>,
    reply: <path d="M9 14 4 9l5-5M4 9h10a6 6 0 0 1 6 6v3" />,
    thread: <path d="M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12Z" />,
    user: <><circle cx="12" cy="8" r="3.6" /><path d="M5 20c.8-3.6 3.6-5.5 7-5.5s6.2 1.9 7 5.5" /></>,
    pin: <><path d="M9 3h6l-1 6 4 4H6l4-4Z" /><path d="M12 13v8" /></>,
  };
  return (
    <svg width={s()} height={s()} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
      {d[props.name]}
    </svg>
  );
}
