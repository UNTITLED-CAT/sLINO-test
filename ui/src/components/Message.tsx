import { For, Show } from "solid-js";
import type { Badge } from "../types/Badge";
import type { ChatMessage } from "../types/ChatMessage";
import type { Fragment } from "../types/Fragment";
import { Icon } from "./Icon";
import { linkEnter, linkLeave } from "./LinkPreview";
import { appSettings, badgeImages, currentProfile, insertText, replyCount, replyTo, setUi, threadRoot, ui } from "../state";

/** Подстройка цвета ника под тёмный фон (ядро отдаёт цвет как есть). */
export function readable(hex: string | null, fallback = "#9aa4bf"): string {
  if (!hex) return fallback;
  const n = parseInt(hex.slice(1, 7), 16);
  let r = (n >> 16) / 255, g = ((n >> 8) & 255) / 255, b = (n & 255) / 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  let h = 0, s = 0, l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    h = max === r ? (g - b) / d + (g < b ? 6 : 0) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    h /= 6;
  }
  l = Math.max(l, 0.62);
  return `hsl(${Math.round(h * 360)} ${Math.round(Math.min(s, 0.9) * 100)}% ${Math.round(l * 100)}%)`;
}

const BADGE: Record<string, [string, string, string]> = {
  // name: [символ, цвет, подпись] — картинок бейджей ядро пока не отдаёт
  broadcaster: ["▶", "#e91916", "Стример"],
  moderator: ["⚔", "#00ad03", "Модератор"],
  vip: ["◆", "#e005b9", "VIP"],
  subscriber: ["★", "#8205b4", "Подписчик"],
};

function BadgeView(props: { b: Badge; channel: string }) {
  // картинка Twitch, если ядро её загрузило (Helix, нужен вход в аккаунт); иначе значок-заглушка
  const img = () => badgeImages[props.channel]?.[props.b.name + "/" + props.b.version];
  const v = () => BADGE[props.b.name] ?? ["?", "#555", props.b.name];
  return (
    <Show when={img()} fallback={<span class="badge" style={{ background: v()[1] }} title={v()[2]}>{v()[0]}</span>}>
      {(i) => <img class="badge badge-img" src={i().url} srcset={`${i().url} 1x, ${i().url_2x} 2x`} alt={i().title} title={i().title} />}
    </Show>
  );
}

export function Fragments(props: { fragments: Fragment[] }) {
  return (
    <For each={props.fragments}>
      {(f, i) => {
        // zero-width ложится на предыдущий эмоут; без него рисуется как обычный
        const prev = () => props.fragments.slice(0, i()).reverse().find((x) => !(x.type === "text" && !x.text.trim()));
        switch (f.type) {
          case "text": return <>{f.text}</>;
          case "emote": return <img class={"emote" + (f.zero_width && prev()?.type === "emote" ? " zw" : "")} src={f.url} alt={f.name} title={`${f.name} · ${f.provider}`} />;
          case "mention": return <span class="mention">{f.text}</span>;
          case "link": return <a class="link" href={f.url} target="_blank" rel="noreferrer" onMouseEnter={(e) => linkEnter(e, f.url)} onMouseLeave={linkLeave} onClick={linkLeave}>{f.text}</a>;
        }
      }}
    </For>
  );
}

/** Время сообщения по местному часовому поясу и формату из настроек (%H %M %S, как strftime). */
const hhmm = (t: number) => {
  const d = new Date(t), two = (n: number) => String(n).padStart(2, "0");
  const f = appSettings.v?.timestamp_format || "%H:%M";
  return f.replace(/%([HMSd%m])/g, (_, k) => k === "H" ? two(d.getHours()) : k === "M" ? two(d.getMinutes()) : k === "S" ? two(d.getSeconds())
    : k === "d" ? two(d.getDate()) : k === "m" ? two(d.getMonth() + 1) : "%");
};

/** Строка в стиле Chatterino: время, бейджи, ник: текст. Без пузырей и аватарок. */
export function Message(props: { m: ChatMessage; alt: boolean; focused: boolean; compact?: boolean }) {
  const m = () => props.m;
  const color = () => readable(currentProfile().user_colors[m().author.login] ?? m().author.color);
  const stripes = () => m().highlight?.colors ?? [];
  const isSystem = () => m().kind === "system";
  const notice = () => m().kind === "user_notice";
  const bg = () => {
    if (m().flags.first_message) return "#2bd47d26";
    if (stripes().length) return `color-mix(in srgb, ${stripes()[0]} 22%, transparent)`;
    if (notice()) return "#9b7bff26";
    return undefined;
  };
  return (
    <div
      class="line"
      data-id={m().id}
      data-mark={stripes()[0] ?? (m().flags.first_message ? "#2bd47d" : undefined)}
      classList={{ focused: props.focused, alt: props.alt, system: isSystem(), deleted: m().flags.deleted, historic: !!m().flags.historic, striped: stripes().length > 0 }}
      style={{ background: bg() }}
      onContextMenu={(e) => {
        if (props.compact || isSystem()) return;
        e.preventDefault();
        setUi("ctx", { kind: "message", id: m().id, x: e.clientX, y: e.clientY });
      }}
      title={m().highlight ? "Хайлайт: " + m().highlight!.matched.join(", ") : undefined}
    >
      <Show when={stripes().length}>
        <div class="stripes"><For each={stripes()}>{(c) => <i style={{ background: c }} />}</For></div>
      </Show>
      <Show when={notice() && m().system_text}>
        <div class="sys-line">{m().system_text}</div>
      </Show>
      <Show when={m().reply_to}>
        {(r) => (
          <div class="reply-line" title="Открыть тред" onClick={() => !props.compact && setUi("thread", threadRoot(m()))}>
            <span class="reply-ico">↪</span> Ответ <b>@{r().display_name}</b>: {r().body}
          </div>
        )}
      </Show>
      <Show when={!isSystem() && !(notice() && !m().text)}>
        <div class="msg">
          <Show when={appSettings.v?.timestamps !== false}><span class="ts">{hhmm(m().timestamp)}</span></Show>
          <Show when={appSettings.v?.badges !== false}><For each={m().badges}>{(b) => <BadgeView b={b} channel={m().channel} />}</For></Show>
          <span
            class="nick"
            style={{ color: color() }}
            title="ЛКМ — карточка, ПКМ — вставить @ник в сообщение"
            onClick={() => setUi("userCard", m().author.login)}
            onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); insertText("@" + m().author.login); }}
          >
            {m().author.display_name}{m().kind === "action" ? " " : ": "}
          </span>
          <span class="body" style={m().kind === "action" ? { color: color() } : {}}>
            <Show when={!m().flags.deleted} fallback={<span class="del">{m().text} <em>(удалено)</em></span>}>
              <Fragments fragments={m().fragments} />
            </Show>
          </span>
          <Show when={!props.compact && replyCount(m().id) > 0}>
            <button class="thread-count" title="Открыть тред" onClick={() => setUi("thread", threadRoot(m()))}><Icon name="thread" size={12} /> {replyCount(m().id)}</button>
          </Show>
        </div>
        <Show when={ui.hoverActions && !props.compact && !m().flags.deleted}>
          {/* действия при наведении, как кнопки у сообщения в Chatterino. Оставлены в коде, выключены (ui.hoverActions) */}
          <div class="line-actions">
            <button title="Ответить" onClick={() => replyTo(m())}><Icon name="reply" size={14} /></button>
            <button title="Тред" onClick={() => setUi("thread", threadRoot(m()))}><Icon name="thread" size={14} /></button>
            <button title="Карточка пользователя" onClick={() => setUi("userCard", m().author.login)}><Icon name="user" size={14} /></button>
          </div>
        </Show>
      </Show>
      <Show when={isSystem()}>
        <div class="msg"><span class="ts">{hhmm(m().timestamp)}</span><span class="sys-text">{m().system_text}</span></div>
      </Show>
    </div>
  );
}
