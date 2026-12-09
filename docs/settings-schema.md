# Схема настроек (settings.schema)

Ядро описывает, что можно настроить. Интерфейс по описанию рисует страницу настроек и сам не знает про конкретные поля.
Новое поле в Rust-структуре появляется на странице без правки интерфейса. Тест `schema_matches_structs` не даёт схеме и структурам разойтись.

## Запросы

| Запрос | Ответ | Что делает |
| --- | --- | --- |
| `settings.schema` | `SettingsSchema` | разделы и поля страницы настроек |
| `settings.get` | `Settings` | значения общих настроек (`scope: "app"`) |
| `settings.set { key, value }` | `Settings` или ошибка | записать общее поле; `value` — JSON-текст или строка |
| состояние `profiles.active` | `Profile` | значения полей профиля (`scope: "profile"`) |
| `profiles.set { key, value }` | `Profile` или ошибка | заменить поле активного профиля целиком (JSON); ядро проверяет значение |

Типы: `bindings/ts/SettingsSchema.ts`, `Section.ts`, `Field.ts`, `FieldKind.ts`, `Scope.ts`, `Condition.ts`.
Текущая схема целиком: `bindings/settings-schema.json` (обновляется при `cargo test`).

## Виды полей (`FieldKind`)

| `type` | Как рисовать | Значение |
| --- | --- | --- |
| `bool` | переключатель | `true/false` |
| `int` | число с `min`/`max`/`unit` | число |
| `text` | строка с `placeholder`, `max_len` | строка |
| `choice` | выбор из `options` | `value` варианта |
| `color` | выбор цвета | `#rrggbb` / `#rrggbbaa` |
| `hotkey` | запись сочетания | `Ctrl+K` |
| `list` | список однородных значений `item` | массив |
| `table` | таблица: строка — запись, столбцы — `columns` (каждый тоже `Field`), кнопка `add_label` | массив объектов |
| `map` | две колонки: ключ и значение | объект |
| `custom` | компонент интерфейса по имени `component` | у каждого свой |

`optional: true` — поле (ячейка) может быть пустым (`null`).

## Компоненты `custom`, которые делает интерфейс

| `component` | Что это | Данные |
| --- | --- | --- |
| `condition` | редактор дерева условий: И / ИЛИ / НЕ + проверки | `Condition` (общий для хайлайтов и будущих правил уведомлений) |
| `accounts` | вход (строка client_login, импорт из Leafyrino), список аккаунтов, удаление | `accounts.*` |
| `profiles` | профили: создать, копировать, удалить, привязать аккаунт, снять аккаунт (аноним), перенос данных | `profiles.list` (Profile[]), `profiles.create`, `profiles.copy {from, name}` (аккаунт не копируется), `profiles.delete`, `profiles.set_account {profile, account\|null}`, `profiles.migrate {from, to, parts, mode}` |

## Хайлайты

Строка таблицы — `HighlightRule`: шаблон, `regex`, `case_sensitive`, цвет, звук, оповещение и необязательное `condition`.
Правило срабатывает, если совпал шаблон И выполнено условие. Защита от случайных срабатываний — через НЕ:
`{"not": {"any": [{"author": ["nightbot"]}, {"is_reply": true}]}}` — «не от nightbot и не в ответах».
Ошибочный regex просто не срабатывает.

## Профили: перенос и свои закрепы

- `profiles.migrate`: `parts` — любые из `channels`, `highlights`, `ignores` (пользователи и фразы), `user_colors`, `pins`; `mode` — `merge` (добавить недостающее, существующее не трогать) или `replace`. Если целевой профиль активный, ядро сразу заходит в новые каналы.
- `pins.set_own {channel, text|null, message_id}` — свой закреп канала в активном профиле (`Profile.pins`). Порядок показа в жёлтой полосе решает интерфейс: закреп Twitch → свой → данные стрима.
- События `settings.changed`, `accounts.changed`, `profiles.changed`, `profiles.switched` уже есть в ядре; в интерфейс их передаст `ui-bridge`.
