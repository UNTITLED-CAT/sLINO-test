# Окно Tauri: макет на настоящем ядре (2026-12-09)

## Что получилось

- `slino-app.exe` — окно чата из макета (`ui/`), но данные идут из ядра sLINO, а не из заглушки.
  Рядом с exe должен лежать `WebView2Loader.dll`. Нужен WebView2 Runtime (в Windows 10/11 обычно уже стоит).
- Папка данных та же, что у консоли (`slino.exe`): портативный режим (файл `portable` рядом с exe → `data\`),
  иначе `%APPDATA%\sLINO`. Профили, аккаунты и настройки общие. **Не запускать окно и консоль одновременно**:
  оба пишут в одни файлы.
- Окно без рамки, с тенью и эффектом Mica (Windows 11; в Windows 10 будет просто тёмный фон).
  Таскать за пустое место шапки. ✕: клик сворачивает, Shift+клик или ПКМ закрывает.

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

| Есть в ядре | Заглушка (пустой ответ) | Ошибка «пока нет» |
|---|---|---|
| chat.history, irc.send, settings.get/set/schema, profiles.list/active/use/create/delete/set/copy/migrate/set_account/set_anonymous, profiles.channels.add/remove/move, pins.set_own, accounts.list/add_login_string/import_leafyrino/remove, channels.info (без данных Helix) | pins.get, emotes.list, notify.pending/rules/mark_seen, channels.search/mark_read/update | users.card, mod.action, irc.rejoin |

Потоки: chat, settings.changed, accounts.changed, profiles.changed, irc.connection.
channels.changed, pins.changed, notify.event принимаются молча (ядро их пока не шлёт).

Для заглушек нужен модуль `twitch-api` (Helix + EventSub): эфир, зрители, поиск каналов, карточка,
модерация, бейджи с картинками, эмоуты для пикера. Уведомления (□ ▷) — отдельная часть.

## Сборка

```
cd ui && npm install && npm run build          # ui/dist/index.html (один файл)
cargo build --release --target x86_64-pc-windows-gnu -p slino-app
# target/x86_64-pc-windows-gnu/release/slino-app.exe + WebView2Loader.dll
```

`cargo test` без `-p` окно не собирает (`default-members`): Tauri на Linux требует WebKitGTK.
Первая сборка окна в облаке ~3 мин, повторная ~1 мин. exe ~14 МБ.

## Известные ограничения

- Отдельные окна чатов (Shift+клик) пока рисуются внутри главного окна, как в макете.
- Контекстное меню обрезается краем окна (нужно отдельное окно или нативное меню).
- В браузерной проверке окно открывается без ошибок; в Windows окно ещё не запускалось — это первая сборка.
