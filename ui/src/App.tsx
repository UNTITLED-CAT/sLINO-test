import { createEffect, For } from "solid-js";
import { pending, play, rules, setLive, setScene, setUi, signal, simulate, stop, ui, uiScale } from "./state";
import { ChatWindow } from "./components/Window";
import { SignalIcon } from "./components/Icon";
import type { Signal } from "./types/needed";
import { SIGNAL_INFO } from "./components/Window";
import { conditionText } from "./condition";
import { applyScale, isApp, view } from "./core/tauri";
import { applyView, wireWindows } from "./core/windows";
import { SettingsWindow } from "./components/Settings";
import { ThreadWindow, UserCard } from "./components/Popups";

const SCENES: { n: 1 | 2 | 3 | 4; title: string; sub: string }[] = [
  { n: 1, title: "Окно 1", sub: "обычный чат" },
  { n: 2, title: "Окно 2", sub: "жёлтое: морф закрепа" },
  { n: 3, title: "Окно 3 · красное", sub: "каналы и профили" },
  { n: 4, title: "Окно 3 · зелёное", sub: "эмоуты" },
];


const LEGEND: [string, string, string][] = [
  ["#b97a57", "Коричневое", "Лента сообщений строками, как в Chatterino: время, бейджи, ник, текст; хайлайты фоном и полосами. Шапка, закреп и поле ввода лежат стеклом поверх ленты."],
  ["#ffffff", "Белая шапка", "Кружок, красный список, крестик. ✕: клик сворачивает окно, Shift+клик или ПКМ закрывает."],
  ["#ffffff", "Кружок ○ □ ▷", "Индикатор уведомлений: ○ ничего нет, □ активность в отмеченных чатах (по правилам), ▷ пинг. В списке каналов тип виден по цвету счётчика. Клик переводит в нужный чат и прокручивает к моменту уведомления, сообщение мигает."],
  ["#ed1c24", "Красный список ⌄ и красное окно", "Текущий канал и профиль. Окно появляется «2 в 1» (выезд + проявление) из списка поверх закрепа. Сверху поле «найти или добавить» (логин, @логин или ссылка, поиск по Twitch, ↑↓ Enter). Нажатие на плашку сразу переключает канал, удержание поднимает её для перетаскивания, ✕ убирает (с «Вернуть»), F2 или пункт меню переименовывает, ПКМ открывает меню канала: отслеживание □, оповещение о стриме, заглушить, порядок, переподключение. Внизу смена профиля; анонимный режим включается переключателем в ⋮ (аккаунт остаётся привязан, чат только для чтения). Shift+клик по каналу открывает его в отдельном окне."],
  ["#fff200", "Жёлтая полоса и жёлтое окно", "По умолчанию данные стрима (эфир, категория, зрители, название), даже если закрепа нет. Закреп Twitch важнее, дальше свой закреп (виден только вам: «+ Свой закреп» в развёрнутом окне или ПКМ по сообщению → «Закрепить у себя»). Клик по полосе морфом растягивает её в большое окно."],
  ["#ffffff", "Два квадратика", "Левый: скрыть закреп (вернуть из зелёного окна → «Ещё» или из ⋯). Правый: ⋮ меню канала: вверху «Настройки», дальше пункты меню сплита Leafyrino по нужности."],
  ["#22b14c", "Зелёная кнопка › и зелёное окно", "Пустое поле: кнопка открывает зелёное окно (эмоуты и вкладка «Ещё» под будущие функции). С текстом: отправляет. Окно проявляется (fade) у кнопки внутри окна чата."],
  ["#000000", "▷ □ над окнами", "Понял как управление демо: ▷ проигрывает сцены по кругу, □ останавливает."],
];

const QUESTIONS = [
  "Красный список: сделал «канал + профиль вместе». Если нужен только канал или только профиль, разведу.",
  "Зелёное окно: сделал эмоуты по провайдерам. Нужны ли там ещё команды или вложения?",
  "Два квадратика: угадал «смотреть стрим» и «скрыть закреп». Если они про другое, скажи.",
  "Порядок перехода по клику: сначала все △, потом □, внутри по времени. Если удобнее «самое свежее первым», переверну.",
];

const GAPS: [string, string][] = [
  ["Страница настроек", "Готово в ядре: settings.schema, settings.set, profiles.set. Окно ⚙ рисует любую схему (bool, int, text, choice, color, hotkey, list, table, map, custom). Ещё нет в ядре: profiles.copy, profiles.migrate, profiles.set_account (для неактивного профиля), поток settings.changed в интерфейс."],
  ["Свои закрепы", "pins.set_own { channel, text, message_id }: хранить в профиле, отдавать вместе с pins.get."],
  ["Отдельные окна чатов", "В Tauri — WebviewWindow на канал; ядру нужно держать канал подключённым, пока открыто хоть одно окно с ним."],
  ["Правила наблюдения", "WatchRule с деревом условий Condition (и / или / не, роль автора, логины, слова, regex, хайлайт, первое сообщение, начало стрима, скорость чата, кулдаун). Хранятся в профиле, считает их ядро."],
  ["События уведомлений", "NotifyEvent { канал, id сообщения, □ или △, правило, время, прочитано } в отдельный поток; команда «отметить прочитанным»; итоговый Signal для индикатора."],
  ["Скролл к сообщению", "Сообщение уведомления может уже выпасть из max_messages: ядру нужно держать его или отдавать по id."],
  ["Информация о канале", "ChannelInfo: эфир, название, категория, зрители, время начала (Helix streams + EventSub online/offline)."],
  ["Данные стрима и режимы чата", "ChannelInfo.language, tags (Helix streams) и ChatModes из ROOMSTATE: медленный, фолловеры, сабы, эмоуты, R9K."],
  ["История и обрывы связи", "Сейчас ядро помнит только то, что пришло после запуска. Нужно: при входе в канал и после переподключения подгружать недавние сообщения (как recent-messages в Chatterino), убирать дубли по id, помечать их «из истории» и писать в ленту «связь потеряна / восстановлена»."],
  ["Треды", "В ReplyTo нет id корня треда (тег reply-thread-parent-msg-id): без него тред собирается обходом цепочки и ломается, если начало выпало из памяти."],
  ["Карточка пользователя", "Helix users (аватар, дата создания), фолловинг канала, подписка, мод-лог, история сообщений пользователя из памяти ядра, общие заметки."],
  ["Автодополнение", "Списки для подсказок: все эмоуты канала и глобальные по провайдерам, недавние чаттеры, доступные команды с учётом роли."],
  ["Счётчики", "Непрочитанные и упоминания на канал, сброс при открытии канала; событие в поток."],
  ["Пауза ленты", "Чисто интерфейс, ядру ничего не нужно; но при паузе ядро не должно выкидывать сообщения по max_messages, пока их не покажут."],
  ["Отметки на скролле", "Хватает текущих полей (highlight.colors, flags.first_message), ядру ничего не нужно."],
  ["Закреп", "PinnedMessage: Twitch pinned chat (EventSub channel.chat.pin / unpin), кто закрепил, до какого времени."],
  ["Эмоуты для пикера", "EmoteSet: списки эмоутов канала и глобальных по провайдерам (Twitch, 7TV, BTTV, FFZ) + недавние. Сейчас ядро отдаёт эмоут только внутри сообщения."],
  ["Бейджи", "Badge = { name, version } без картинки: нужны URL и подпись (Helix chat/badges)."],
  ["Аватарки", "У Author нет profile_image_url; сейчас кружок с буквой."],
  ["Цвет в цитате ответа", "ReplyTo без цвета автора: нужен color или ссылка на Author."],
  ["Отправка сообщений", "Команда send(channel, text, reply_to?) и статус доставки (отправлено / отклонено, причина)."],
  ["Профиль и аккаунт", "Имя и аватар аккаунта для красного окна (Account сейчас только user_id, login, client_id)."],
  ["Смена профиля и канала", "Команды set_active_channel / switch_profile с событием в интерфейс."],
  ["Список каналов профиля", "profiles.channels.add / remove / move (ядро сохраняет порядок в профиль и делает JOIN/PART), channels.update для своего имени, отслеживания, оповещения о стриме и заглушения, channels.search (Helix search/channels) для добавления, irc.rejoin."],
  ["Бан / разбан одной кнопкой", "users.card.banned: забанен ли человек сейчас (Helix moderation/banned, CLEARCHAT); после своего действия ядро шлёт обновление."],
  ["Контекстное меню вне окна", "В Tauri меню рисуется отдельным окном без рамки (или нативным меню) по экранным координатам курсора, чтобы не обрезалось краем окна чата."],
];

export function App() {
  // масштаб из настроек (общий для всех окон: каждое окно слышит settings.changed)
  createEffect(() => applyScale(uiScale() / 100));
  // В окне приложения — только само окно чата, без демо-панелей и пояснений.
  if (isApp) {
    document.body.classList.add("app", "view-" + view.kind);
    applyView();
    wireWindows();
    switch (view.kind) {
      case "settings": return <SettingsWindow />;
      case "user": return <UserCard />;
      case "thread": return <ThreadWindow />;
      default: return <ChatWindow />; // главное окно и чат канала в отдельном окне
    }
  }
  return (
    <div class="page">
      <header class="page-head">
        <h1>sLINO — макет окна</h1>
        <p>Примерный итоговый вид по наброску из Paint. Цвета наброска означают принадлежность, а не палитру: включи «Цвета наброска», чтобы увидеть, какая часть макета какой цвет. Всё кликается вживую.</p>
      </header>

      <div class="layout">
        <aside class="controls">
          <div class="ctl-title">Сцены с наброска</div>
          <div class="play-row">
            <button class="sk-btn" classList={{ on: ui.autoplay }} onClick={() => (ui.autoplay ? stop() : play())} title="Проиграть по кругу">▷</button>
            <button class="sk-btn" onClick={() => { stop(); setScene(1); }} title="Стоп и сброс">□</button>
            <span class="muted">{ui.autoplay ? "проигрываю…" : "по кругу"}</span>
          </div>
          <For each={SCENES}>
            {(s) => (
              <button class="scene" classList={{ on: ui.scene === s.n }} onClick={() => { stop(); setScene(s.n); }}>
                <b>{s.title}</b><small>{s.sub}</small>
              </button>
            )}
          </For>

          <div class="ctl-title">Уведомления</div>
          <div class="notify-cycle">
            <span style={{ color: SIGNAL_INFO[signal()].color }}><SignalIcon signal={signal()} size={20} /></span>
            <span class="n-name">{SIGNAL_INFO[signal()].title}{pending().length ? ` · ${pending().length}` : ""}</span>
          </div>
          <div class="seg">
            <button onClick={() => simulate("activity")}>+ □ активность</button>
            <button onClick={() => simulate("ping")}>+ ▷ пинг</button>
          </div>
          <small class="muted">Прилетит сообщение в другой чат. Клик по индикатору в окне — переход к нему.</small>

          <div class="ctl-title">Лента</div>
          <label class="check tight">
            <input type="checkbox" checked={ui.live} onChange={(e) => setLive(e.currentTarget.checked)} />
            Живой чат (сообщение в 0,8 с)
          </label>
          <label class="check tight">
            <input type="checkbox" checked={ui.hoverActions} onChange={(e) => setUi("hoverActions", e.currentTarget.checked)} />
            Кнопки при наведении на сообщение (выкл.)
          </label>
          <small class="muted">Наведи курсор на ленту или прокрути вверх — лента встанет на паузу, внизу появится «N новых ↓».</small>

          <label class="check">
            <input type="checkbox" checked={ui.sketchColors} onChange={(e) => setUi("sketchColors", e.currentTarget.checked)} />
            Цвета наброска
          </label>
        </aside>

        <main class="stage">
          <ChatWindow />
        </main>

        <section class="notes">
          <h2>Что чему соответствует</h2>
          <ul class="legend">
            <For each={LEGEND}>
              {([c, t, d]) => (
                <li><i style={{ background: c }} /><div><b>{t}</b><span>{d}</span></div></li>
              )}
            </For>
          </ul>
          <p class="muted small">Красное, зелёное и ⋮ взаимоисключают друг друга: открытие одного закрывает другое. Клик по ленте закрывает оба.</p>

          <h2>Правила наблюдения (пример)</h2>
          <ul class="rules">
            <For each={rules}>
              {(r) => (
                <li>
                  <span style={{ color: SIGNAL_INFO[r.signal as Signal].color }}><SignalIcon signal={r.signal as Signal} size={14} /></span>
                  <div><b>{r.name}</b><code>{r.channels.length ? r.channels.join(", ") : "все отмеченные"}: {r.when ? conditionText(r.when as any) : "любое сообщение"}</code></div>
                </li>
              )}
            </For>
          </ul>

          <h2>Что я угадал (поправь)</h2>
          <ul class="plain">
            <For each={QUESTIONS}>{(q) => <li>{q}</li>}</For>
          </ul>
        </section>
      </div>

      <section class="gaps">
        <h2>Что нужно от ядра сверх текущих типов</h2>
        <p class="muted">Лента собрана строго по типам ядра (ChatMessage, Fragment, Author, Badge, Highlight, Profile, Settings). Для остального макет придумал типы сам, они лежат в <code>src/types/needed.ts</code>.</p>
        <ol>
          <For each={GAPS}>{([t, d]) => <li><b>{t}.</b> {d}</li>}</For>
        </ol>
      </section>
    </div>
  );
}
