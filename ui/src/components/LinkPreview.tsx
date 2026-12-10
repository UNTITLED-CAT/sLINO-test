// Предпросмотр ссылки при наведении: заголовок, сайт, описание, картинка. Данные даёт ядро (links.preview).
import { createResource, createSignal, Match, Show, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import { appSettings, linkPreview } from "../state";
import type { LinkPreview as LP } from "../types/LinkPreview";

const [hover, setHover] = createSignal<{ url: string; x: number; y: number } | null>(null);
let timer: number | undefined;

/** Навели на ссылку: через 350 мс показать предпросмотр (если он включён в настройках). */
export function linkEnter(e: MouseEvent, url: string) {
  clearTimeout(timer);
  if (appSettings.v && !appSettings.v.link_previews) return;
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  timer = window.setTimeout(() => setHover({ url, x: r.left, y: r.bottom }), 350);
}
export function linkLeave() {
  clearTimeout(timer);
  setHover(null);
}

export function LinkPreviewCard() {
  const [data] = createResource(() => hover()?.url, (u) => linkPreview(u));
  const pos = () => {
    const h = hover()!;
    const w = Math.min(300, window.innerWidth - 16);
    const left = Math.max(8, Math.min(h.x, window.innerWidth - w - 8));
    // снизу ссылки, а если внизу мало места — над ней
    const below = h.y + 8 + 220 < window.innerHeight;
    return below ? { left: left + "px", top: h.y + 6 + "px" } : { left: left + "px", bottom: window.innerHeight - h.y + 26 + "px" };
  };
  return (
    <Show when={hover()}>
      <Portal>
      <div class="link-preview glass-strong" style={pos()}>
        <Switch fallback={<span class="lp-wait">Загружаю предпросмотр…</span>}>
          <Match when={typeof data() === "string"}>
            <span class="lp-wait">Нет предпросмотра: {data() as string}</span>
          </Match>
          <Match when={data() && typeof data() === "object"}>
            {(() => {
              const p = data() as LP;
              return (
                <>
                  <div class="lp-site">{p.site ?? ""}{p.kind !== "page" && p.content_type ? " · " + p.content_type : ""}</div>
                  <Show when={p.title}><b class="lp-title">{p.title}</b></Show>
                  <Show when={p.description}><div class="lp-desc">{p.description}</div></Show>
                  <Show when={p.image}><img src={p.image!} alt="" referrerpolicy="no-referrer" /></Show>
                </>
              );
            })()}
          </Match>
        </Switch>
      </div>
      </Portal>
    </Show>
  );
}
