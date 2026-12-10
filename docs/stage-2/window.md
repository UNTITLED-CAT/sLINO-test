# Окно Tauri: макет на настоящем ядре (2026-12-09)

## Что получилось

- `slino-app.exe` — окно чата из макета (`ui/`), но данные идут из ядра sLINO, а не из заглушки.
  Рядом с exe должен лежать `WebView2Loader.dll`. Нужен WebView2 Runtime (в Windows 10/11 обычно уже стоит).
- Папка данных та же, что у консоли (`slino.exe`): портативный режим (файл `portable` рядом с exe → `data\`),
  иначе `%APPDATA%\sLINO`. Профили, аккаунты и настройки общие. **Не запускать окно и консоль одновременно**:
  оба пишут в одни файлы.
- Окно без рамки, с тенью и эффектом Mica (Windows 11; в Windows 10 будет просто тёмный фон).
  Таскать за всю шапку, включая плашку канала: сдвиг мыши больше 5 px — перетаскивание, клик без сдвига —
  обычный клик. ✕: клик сворачивает, Shift+клик или ПКМ закрывает.
- Настройки, карточка пользователя, тред и чат канала (Shift+клик) открываются отдельными окнами Tauri
  (`ui/src/core/windows.ts`, `index.html?view=…`), у каждого свой минимальный размер. Повторное открытие
  поднимает уже открытое окно.
- Уведомления: ▷ — упоминание вашего ника, □ — хайлайт с флажком «Оповещение», правило уведомлений
  (`Profile.watch_rules`, считает chat-pipeline) или начало стрима (пункт меню канала). Ядро (ui-bridge)
  держит последние 500, клик по индикатору ведёт к сообщению.
- Бейджи, данные стримов, карточка, поиск, модерация — модуль `twitch-api` (Helix, токен аккаунта
  активного профиля). Без аккаунта остаются значки-заглушки и «нет данных о стриме».

## Как устроено

```
ui/ (SolidJS) ──invoke("core_call", {name, args})──▶ slino-app (Tauri) ──▶ ui-bridge ──▶ запросы ядра
             ◀──Channel ("core_on", {name})─────────                       ◀── поток chat, события
```

- `crates/mod-ui-bridge` — обычный модуль ядра со своей шапкой. Не зависит от Tauri: принимает JSON и
  функцию-приёмник, поэтому всё проверяется тестами без окна (`tests/bridge.rs`: фейковый Twitch, вызовы
  по именам макета, потоки, проверочная часть без нарушений).
- `crates/slino-app` — 50 строк: две команды Tauri и запуск ядра через общий bootstrap
  (`slino_cli::builder`, тот же набор модулей, что у консоли).
- `ui/src/core/tauri.ts` — вторая реализация `CoreBridge` (первая — `mock.ts`). Выбор автоматический:
  внутри Tauri — ядро, в браузере — заглушка и демо-страница.
- Тест `every_ui_request_is_known` читает `ui/src/core/bridge.ts` и падает, если в макете появился
  запрос или поток, которого мост не знает.

## Что работает, а что заглушка

| Есть в ядре (1.0) | Заглушка |
|---|---|
| chat.history, irc.send, irc.rejoin, settings.get/set/schema, profiles.*, pins.set_own, accounts.*, channels.info/update/search, badges.list, emotes.list, notify.pending/mark_seen/rules, users.card, mod.action | pins.get (закреп Twitch не входит в релиз: нет API), channels.mark_read (счётчики живут в окне) |

Потоки: chat (в т.ч. `reloaded` после недавних сообщений), settings.changed, accounts.changed, profiles.changed,
irc.connection, notify.event, badges.changed, channels.changed, emotes.changed. pins.changed зарезервирован.

## Сборка

```
cd ui && npm install && npm run build          # ui/dist/index.html (один файл)
cargo build --release --target x86_64-pc-windows-gnu -p slino-app
# target/x86_64-pc-windows-gnu/release/slino-app.exe + WebView2Loader.dll
```

`cargo test` без `-p` окно не собирает (`default-members`): Tauri на Linux требует WebKitGTK.
Первая сборка окна в облаке ~3 мин, повторная ~1 мин. exe ~14 МБ.

## Проверка

Стенд `crates/slino-dev`: настоящее ядро, фейковые Twitch IRC (живой чат), Helix, BTTV и recent-messages, мост по
WebSocket. `ui/dev/shim.js` подменяет Tauri в браузере, `ui/dev/scenario.cjs` проходит 16 шагов и делает скриншоты,
`ui/dev/widths.cjs` — скриншоты на 320–1200 px и масштабе 100–150 %, `ui/dev/empty.cjs` и `ui/dev/card.cjs` —
пустой профиль и карточка.

## Известные ограничения

- Контекстное меню обрезается краем окна (нужно отдельное окно или нативное меню).
- Картинки эмоутов и бейджей с CDN в облаке не грузятся (прокси), на ПК — грузятся.
- Первая живая проверка (15:34): не было места для перетаскивания, окна открывались внутри, не было уведомлений и бейджей — исправлено во второй сборке.

## 1.1 (2026-12-10)

| Что | Где |
|---|---|
| Запуск без гонки: модуль ждёт ключи из `reads` (≤5 с) | core-runtime `wait_reads`, тест `reader_waits_for_owned_state_at_start` |
| Размер окон: window-state только для `main`, отдельные окна ≤90 % экрана, по центру | slino-app main.rs, ui/src/core/windows.ts |
| Модуль `input`: `input.submit`, `input.commands`, `input.preview`, `input.upload` | crates/mod-input (13 юнит + 3 интеграционных теста) |
| Запросы окна: `input.submit`, `input.commands`, `links.preview`, `files.upload` (base64), `irc.status` | mod-ui-bridge/dispatch.rs, ui/src/core/bridge.ts |
| Масштаб: `Settings.ui_scale`, `setZoom` WebView (право `core:webview:allow-set-webview-zoom`) | ui/src/core/tauri.ts `applyScale` |
| Сигналы: звук (WebAudio), `requestUserAttention`, плагин `notification` | ui/src/core/signals.ts |
| Перетаскивание файлов: `dragDropEnabled: false`, иначе WebView2 не отдаёт drop странице | tauri.conf.json, windows.ts |
| Соединение записи входит в каналы — USERSTATE (модератор) приходит сразу | mod-twitch-irc `sync_channels` |

Проверка на стенде: `scenario.cjs` 16/16, `features.cjs` 16/16, `audit-fixes.cjs` 16/16 + первый запуск 2/2. На Windows не проверено: масштаб WebView, звук, мигание, уведомления Windows, перетаскивание файла из проводника, размер окон при масштабе Windows.
