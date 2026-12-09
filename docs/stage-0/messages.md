# Этап 0. Логика сообщений в Leafyrino

Справочник по пути сообщения Twitch от сокета до экрана. Источник: ветка `leafyrino` форка, коммит `5b88363` (6 декабря 2026). Ссылки ведут на этот коммит, строки не уедут.

Kick, YouTube и сторонние бейдж-провайдеры не разбирались.

## 1. Подключение к Twitch IRC

| Что | Как в Leafyrino | Источник |
| --- | --- | --- |
| Сервер | `irc.chat.twitch.tv`, TLS-порт 6697 (без TLS 6667) | [TwitchIrcServer.cpp:550](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L550) |
| Возможности (CAP) | `twitch.tv/tags`, `twitch.tv/commands`; для чтения ещё `twitch.tv/membership` | [TwitchIrcServer.cpp:494](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L494) |
| Вход | `PASS oauth:<token>` + `NICK <login>`; анонимно — `justinfanNNNNNN` без пароля | [TwitchIrcServer.cpp:511](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L511) |
| Разделение соединений | отдельно соединение записи (аккаунт) и чтения; режимы чтения: `Authenticated`, `Anonymous`, `AnonymousParallel` | [TwitchIrcServer.cpp:230](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L230), [Settings.hpp:143](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/singletons/Settings.hpp#L143) |
| Пул чтения | до 18 каналов на соединение | [TwitchReadConnectionPool.cpp:29](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchReadConnectionPool.cpp#L29) |
| Лимит JOIN | 18 JOIN за 12,5 с (для ботов 2000) | [TwitchReadConnectionPool.cpp:25](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchReadConnectionPool.cpp#L25) |
| Пинг | раз в 5 с, если не было входящих; нет PONG за 15 с — разрыв | [IrcConnection2.cpp:63](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/irc/IrcConnection2.cpp#L63) |
| Переподключение | экспоненциально от 1 с, 5 шагов (до ~32 с); `RECONNECT` от сервера — переподключиться и заново войти в каналы | [IrcConnection2.hpp:38](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/irc/IrcConnection2.hpp#L38), [TwitchIrcServer.cpp:680](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L680) |
| Разбор IRC | библиотека libcommuni (`lib/libcommuni`) | [IrcConnection2.hpp](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/irc/IrcConnection2.hpp) |

## 2. Маршрутизация входящих команд

Соединение чтения ([TwitchIrcServer.cpp:616](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L616)): `PRIVMSG`, `JOIN`, `PART`, `USERSTATE`, `ROOMSTATE`, `CLEARCHAT` (бан/таймаут/очистка), `CLEARMSG` (удаление сообщения), `USERNOTICE` (сабки, рейды, анонсы), `NOTICE`.

Соединение записи ([TwitchIrcServer.cpp:661](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L661)): `USERSTATE` (свои бейджи и статус в канале), `NOTICE` (ответы на команды), `RECONNECT`, `WHISPER`.

Обработчики — [IrcMessageHandler.cpp](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp): `handlePrivMessage` [:452](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L452), `handleRoomStateMessage` [:514](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L514), `handleClearChatMessage` [:569](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L569), `handleClearMessageMessage` [:634](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L634), `handleUserStateMessage` [:687](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L687), `handleWhisperMessage` [:755](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L755), `handleUserNoticeMessage` [:801](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L801), `handleNoticeMessage` [:1006](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L1006).

## 3. Путь обычного сообщения (PRIVMSG)

1. `handlePrivMessage` находит канал по цели `#name` ([:452](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L452)).
2. `parsePrivMessageInto`: если автор — текущий пользователь, обновляет его статус в канале (mod, VIP) и ожидание медленного режима ([:470](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L470)).
3. `addMessage` ([:1226](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L1226)): ответы и треды по тегам `reply-parent-msg-id` / `reply-thread-parent-msg-id`, затем сборка сообщения.
4. `MessageBuilder::makeIrcMessage` ([MessageBuilder.cpp:2162](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L2162)) по порядку:
    - проверка игнора **до** сборки (`isIgnored`, [:1573](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L1573) → [IgnoreController.cpp:112](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/controllers/ignores/IgnoreController.cpp#L112)): фразы-блокировки и заблокированные пользователи аккаунта;
    - цвет и имя автора, id сообщения, room-id, общий чат (shared chat);
    - награда за баллы канала, флаги (первое сообщение, cheer), тред;
    - бейджи: Twitch из тега `badges`, затем ~14 сторонних провайдеров ([:2336](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L2336));
    - текст: позиции Twitch-эмоутов из тега `emotes` (`parseTwitchOccurrences`, [:2364](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L2364)), разбор слов (`addWords`), опционально markdown-AST;
    - каждое слово проверяется как эмоут (`tryAppendEmote` → `parseEmote`, [:703](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L703)), ссылка, упоминание, cheermote;
    - хайлайты в конце (`parseHighlights`, [:3258](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L3258)).
5. Фильтр похожих сообщений, звук и алерт, копия в канал `/mentions` при хайлайте ([IrcMessageHandler.cpp:1427](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/IrcMessageHandler.cpp#L1427)).
6. `Channel::addMessage` ([Channel.cpp:174](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/common/Channel.cpp#L174)): запись в лог, кольцевой буфер и сигнал `messageAppended` для UI.

## 4. Эмоуты

Порядок поиска слова ([MessageBuilder.cpp:703](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L703)): 7TV персональные → FFZ канала → BTTV канала → 7TV канала → FFZ глобальные → BTTV глобальные → 7TV глобальные. Twitch-эмоуты не ищутся по словам: их позиции приходят в теге `emotes`. 7TV-модификаторы (zero-width) накладываются на предыдущий эмоут (`appendModifier`, [:3413](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/MessageBuilder.cpp#L3413)).

| Провайдер | API |
| --- | --- |
| 7TV | `https://7tv.io/v3/users/twitch/<id>`, `/v3/emote-sets/<id>`; живые обновления по 7TV Event API |
| BTTV | `https://api.betterttv.net/3/cached/users/twitch/<id>`, `/3/cached/emotes/global` |
| FFZ | `https://api.frankerfacez.com/v1/room/id/<id>`, `/v1/set/global` |

## 5. Хайлайты и игноры

- Проверки — список `checks_`, собирается из настроек ([HighlightController.cpp:102](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/controllers/highlights/HighlightController.cpp#L102)). Типы: своё имя, пользователи, бейджи, фразы, первое сообщение, сабки, шепоты, баллы канала и др. (`controllers/highlights/types/`).
- Слияние ([HighlightController.cpp:112](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/controllers/highlights/HighlightController.cpp#L112)): каждое свойство результата (`alert`, `sound`, `color`, `showInMentions`) берётся у **первой** сработавшей проверки; когда все заполнены — выход.
- Игноры блокируют сообщение до сборки; режим «плейсхолдер» показывает заглушку вместо скрытия.

## 6. Хранение

- Кольцевой буфер на канал, 1000 сообщений по умолчанию (`scrollbackSplitLimit`, [Settings.hpp:904](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/singletons/Settings.hpp#L904)).
- Сообщение после сборки неизменяемо, кроме флагов (`Message`, [Message.hpp:37](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/messages/Message.hpp#L37)). Удаление и таймаут помечают старые сообщения флагом `Disabled`, а не стирают.
- История при входе в канал — сервис recent-messages ([recentmessages/Impl.cpp:91](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/recentmessages/Impl.cpp#L91)).

## 7. Отправка

| Что | Значение | Источник |
| --- | --- | --- |
| Проверка перед отправкой | `prepareToSend` | [TwitchIrcServer.cpp:981](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L981) |
| Обычный пользователь | ≤ 19 сообщений за 32 с, интервал ≥ 1,1 с | там же |
| Модератор / VIP / стример | ≤ 99 за 32 с, интервал ≥ 100 мс | там же |
| Длина сообщения | 500 символов | [TwitchCommon.hpp:16](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchCommon.hpp#L16) |
| Протокол | IRC `PRIVMSG` по умолчанию; Helix Send Chat Message по настройке | [TwitchIrcServer.cpp:1031](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L1031), [:132](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L132) |
| Ответ на сообщение | тег `reply-parent-msg-id` | [TwitchIrcServer.cpp:1056](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchIrcServer.cpp#L1056) |

## 8. Аккаунты

- Хранятся в `settings.json` по ключам `/accounts/uid<ID>/{username,userID,clientID,oauthToken}` ([TwitchAccountManager.cpp:254](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchAccountManager.cpp#L254)). Токены без refresh, с Client ID приложения Chatterino.
- Проверка токена: `https://id.twitch.tv/oauth2/validate` ([Helix.cpp:3906](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/api/Helix.cpp#L3906)).
- Смена аккаунта: сигналы `currentUserAboutToChange` / `currentUserChanged` ([TwitchAccountManager.hpp:57](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchAccountManager.hpp#L57)).

## 9. EventSub и статус стримов

- EventSub WebSocket `eventsub.wss.twitch.tv:443/ws` ([eventsub/Controller.cpp:40](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/eventsub/Controller.cpp#L40)). Используется только для модерации: `channel.moderate`, `automod.message.hold/update`, `channel.suspicious_user.*`, `channel.chat.user_message_hold/update`, `channel.follow` ([TwitchChannel.cpp:3552](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/providers/twitch/TwitchChannel.cpp#L3552)). Сам чат идёт по IRC.
- Статус стримов: Helix пачками по 100 каналов раз в 30 с ([LiveController.hpp:35](https://github.com/UNTITLED-CAT/leafyrino/blob/5b88363a88a75068a4102235d5418dacc23bafda/src/controllers/twitch/LiveController.hpp#L35)).

## 10. Готовые тестовые данные

`tests/snapshots/IrcMessageHandler/` — 127 JSON-файлов. Поле `input` — сырая строка IRC с тегами, `output` — собранное сообщение Chatterino. Входы годятся как фикстуры парсера sLINO без изменений; выходы — как сверка смысла (автор, флаги, эмоуты), не формата.
