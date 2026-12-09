// Меню по ПКМ: на сообщении (по образцу Chatterino/Leafyrino) и на канале в красном окне.
// Рисуется поверх всего (Portal в body, position: fixed) прямо под курсором, а не внутри окна чата.
// Если снизу или справа не хватает места на экране, меню разворачивается вверх или влево от курсора.
// В Tauri это будет отдельное окно без рамки (или нативное меню) по экранным координатам курсора.
import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import { Portal } from "solid-js/web";
import { openUrl } from "../core/tauri";
import {
  channelInfo, channelName, core, currentChannel, currentProfile, findMessage, insertText, isBanned, moveChannel, openChannel,
  removeChannel, popout, setOwnPin, replyCount, replyTo, setUi, threadRoot, toast, toggleBan, ui, updateChannel,
} from "../state";

type Item = { label: string; key?: string; run: () => void; danger?: boolean; check?: boolean } | "sep";

export function ContextMenu() {
  let box: HTMLDivElement | undefined;
  const close = () => setUi("ctx", null);
  const copy = (t: string, what: string) => { navigator.clipboard?.writeText(t).catch(() => {}); toast(`Скопировано: ${what}`); close(); };
  const [pos, setPos] = createSignal({ left: 0, top: 0, ready: false });

  createEffect(() => {
    if (!ui.ctx) return;
    const down = (e: PointerEvent) => { if (box && !box.contains(e.target as Node)) close(); };
    const key = (e: KeyboardEvent) => e.key === "Escape" && close();
    document.addEventListener("pointerdown", down, true);
    document.addEventListener("keydown", key);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    onCleanup(() => {
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("keydown", key);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    });
  });

  // Позиция: левый верхний угол меню в точке курсора, как при клике в верхней части окна.
  // Не помещается — переворачиваем относительно курсора, а не прижимаем к краю окна чата.
  createEffect(() => {
    const c = ui.ctx;
    items(); // пересчёт при смене набора пунктов
    if (!c) return;
    setPos({ left: c.x, top: c.y, ready: false });
    requestAnimationFrame(() => {
      if (!box) return;
      const w = box.offsetWidth, h = box.offsetHeight, vw = window.innerWidth, vh = window.innerHeight, gap = 2;
      let left = c.x + gap, top = c.y + gap;
      if (left + w > vw - 4) left = Math.max(4, c.x - w - gap);
      if (top + h > vh - 4) top = c.y - h - gap >= 4 ? c.y - h - gap : Math.max(4, vh - h - 4);
      setPos({ left, top, ready: true });
    });
  });

  const messageItems = (): Item[] => {
    const msg = findMessage(ui.ctx!.id);
    if (!msg) return [];
    const link = msg.fragments.find((f) => f.type === "link");
    const inThread = !!msg.reply_to || replyCount(msg.id) > 0;
    const mod = currentChannel().self_is_mod;
    const list: Item[] = [
      { label: "Ответить", run: () => { replyTo(msg); close(); } },
      ...(inThread ? [{ label: "Открыть тред", run: () => { setUi("thread", threadRoot(msg)); close(); } }] : []),
      { label: "Упомянуть @" + msg.author.display_name, run: () => { insertText("@" + msg.author.login); close(); } },
      { label: "Карточка пользователя", run: () => { setUi("userCard", msg.author.login); close(); } },
      { label: "Закрепить у себя", run: () => { setOwnPin(msg.channel, `${msg.author.display_name}: ${msg.text}`, msg.id); toast("Свой закреп обновлён"); close(); } },
      "sep",
      { label: "Копировать текст", key: "Ctrl+C", run: () => copy(msg.text, "текст") },
      { label: "Копировать с ником и временем", run: () => copy(`${new Date(msg.timestamp).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })} ${msg.author.display_name}: ${msg.text}`, "сообщение") },
      ...(link && link.type === "link" ? [
        { label: "Открыть ссылку", run: () => { openUrl(link.url); close(); } },
        { label: "Копировать ссылку", run: () => copy(link.url, "ссылка") },
      ] : []),
      { label: "Копировать ID сообщения", run: () => copy(msg.id, "ID") },
      { label: "Искать сообщения пользователя", run: () => { toast("Поиск: from:" + msg.author.login); close(); } },
    ];
    if (mod && !msg.flags.from_self) {
      const login = msg.author.login;
      list.push("sep",
        { label: "Удалить сообщение", danger: true, run: () => { core.call("mod.action", { channel: msg.channel, login, action: { kind: "delete", message_id: msg.id } }); toast("Сообщение удалено"); close(); } },
        { label: "Таймаут 10m", danger: true, run: () => { core.call("mod.action", { channel: msg.channel, login, action: { kind: "timeout", seconds: 600 } }); toast("Таймаут 10m"); close(); } },
        { label: isBanned(login) ? "Разбан" : "Бан", danger: !isBanned(login), run: () => { toggleBan(login); close(); } });
    }
    return list;
  };

  const channelItems = (): Item[] => {
    const login = ui.ctx!.id;
    const c = channelInfo(login);
    if (!c) return [];
    const list = currentProfile().channels;
    const i = list.indexOf(login);
    return [
      { label: "Открыть", run: () => { openChannel(login); close(); } },
      { label: "Открыть в отдельном окне", key: "Shift+клик", run: () => popout(login) },
      { label: "Переименовать…", key: "F2", run: () => { setUi("renaming", login); close(); } },
      ...(c.alias ? [{ label: "Вернуть имя " + c.display_name, run: () => { updateChannel(login, { alias: null }); close(); } }] : []),
      "sep",
      { label: "Отслеживать (□ по правилам)", check: c.watched, run: () => updateChannel(login, { watched: !c.watched }) },
      { label: "Оповещать о начале стрима", check: c.live_alert, run: () => updateChannel(login, { live_alert: !c.live_alert }) },
      { label: "Заглушить счётчики", check: c.muted, run: () => updateChannel(login, { muted: !c.muted }) },
      "sep",
      ...(i > 0 ? [{ label: "Наверх списка", run: () => { moveChannel(login, 0); close(); } }] : []),
      ...(i < list.length - 1 ? [{ label: "В конец списка", run: () => { moveChannel(login, list.length); close(); } }] : []),
      { label: "Открыть на Twitch", run: () => { openUrl("https://twitch.tv/" + login); close(); } },
      { label: "Копировать ссылку", run: () => copy("https://twitch.tv/" + login, "ссылка") },
      { label: "Переподключиться", run: () => { core.call("irc.rejoin", { channel: login }); toast("Переподключение к " + channelName(login)); close(); } },
      "sep",
      { label: "Убрать из профиля", key: "Del", danger: true, run: () => { removeChannel(login); close(); } },
    ];
  };

  const items = (): Item[] => (!ui.ctx ? [] : ui.ctx.kind === "channel" ? channelItems() : messageItems());

  return (
    <Show when={ui.ctx && items().length}>
      <Portal>
        <div
          class="ctx-menu glass-strong"
          ref={box}
          style={{ left: pos().left + "px", top: pos().top + "px", visibility: pos().ready ? "visible" : "hidden" }}
          onContextMenu={(e) => e.preventDefault()}
        >
          <For each={items()}>
            {(it) => it === "sep" ? <div class="panel-sep" /> : (
              <button class="menu-row" classList={{ danger: !!it.danger }} onClick={it.run}>
                <span>{it.check !== undefined ? <span class="tick">{it.check ? "✓" : ""}</span> : null}{it.label}</span>
                <Show when={it.key}><kbd>{it.key}</kbd></Show>
              </button>
            )}
          </For>
        </div>
      </Portal>
    </Show>
  );
}
