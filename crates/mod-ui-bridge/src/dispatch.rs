//! Сопоставление «имя запроса интерфейса + JSON» → запрос ядра → JSON.
//!
//! Имена и аргументы — как в макете (`ui-mockup/src/core/bridge.ts`, тип `Requests`).
//! Ответы ядра вида `Result<T, String>` уходят как `{ "Ok": T } | { "Err": "…" }` (так их
//! сериализует serde и так их ждёт интерфейс). Ошибка самого вызова (нет такого запроса,
//! неверные аргументы, ядро не ответило) — это `Err` функции: в окне она становится исключением.

use core_api::{Caller, Request};
use mod_chat_pipeline::model::ChatItem;
use mod_chat_pipeline::ChatHistory;
use mod_twitch_irc::SendMessage;
use mod_user::schema::GetSchema;
use mod_user::*;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use crate::Shared;

/// Запросы, которые доходят до ядра.
pub const IMPLEMENTED: &[&str] = &[
    "chat.history",
    "irc.send",
    "settings.get",
    "settings.set",
    "settings.schema",
    "profiles.list",
    "profiles.active",
    "profiles.use",
    "profiles.create",
    "profiles.delete",
    "profiles.set",
    "profiles.copy",
    "profiles.migrate",
    "profiles.set_account",
    "profiles.set_anonymous",
    "profiles.channels.add",
    "profiles.channels.remove",
    "profiles.channels.move",
    "pins.set_own",
    "accounts.list",
    "accounts.add_login_string",
    "accounts.import_leafyrino",
    "accounts.remove",
    "channels.info",
    "badges.list",
    "emotes.list",
    "notify.pending",
    "notify.mark_seen",
    "users.card",
    "channels.update",
    "channels.search",
    "mod.action",
    "irc.rejoin",
    "notify.rules",
    "input.submit",
    "input.commands",
    "links.preview",
    "files.upload",
    "irc.status",
];

/// Запросы-заглушки: отвечают пустым значением, пока нет модуля twitch-api / уведомлений.
/// pins.get: закреп Twitch не входит в релиз (официального API нет) — интерфейс показывает свой закреп или данные стрима.
/// channels.mark_read: счётчики непрочитанного живут в интерфейсе.
pub const STUBBED: &[&str] = &["pins.get", "channels.mark_read"];

/// Есть в макете, но ядро пока не умеет: вызов даёт понятную ошибку.
pub const NOT_YET: &[&str] = &[];

fn args<T: DeserializeOwned>(name: &str, v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("{name}: неверные аргументы: {e}"))
}

fn to_json<T: Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

async fn ask<R: Request>(c: &Caller, req: R) -> Result<R::Response, String> {
    c.call(req).await.map_err(|e| e.to_string())
}

/// `Result<T, String>` ядра → `{Ok}|{Err}`.
fn core_result<T: Serialize>(r: Result<T, String>) -> Result<Value, String> {
    to_json(r)
}

fn info(c: &Caller, sh: &Shared, login: &str) -> Value {
    let p = c.read::<Profile>(mod_user::keys::PROFILE);
    crate::channel_info(sh, p.as_deref(), login)
}

fn norm_channel(c: &str) -> String {
    c.trim().trim_start_matches('#').to_lowercase()
}

/// Правка каналов разрешена только для активного профиля: другие профили не держат соединений.
fn check_active(c: &Caller, profile: &str) -> Result<(), String> {
    let active = c.read::<Profile>(mod_user::keys::PROFILE).map(|p| p.name.clone());
    match active {
        Some(a) if a == profile => Ok(()),
        Some(a) => Err(format!("каналы меняются только у активного профиля («{a}»), а не у «{profile}»")),
        None => Err("нет активного профиля".into()),
    }
}

pub(crate) async fn call(c: &Caller, sh: &Shared, name: &str, a: Value) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    struct Name {
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct KeyValue {
        key: String,
        value: String,
    }

    match name {
        "chat.history" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                limit: usize,
            }
            let A { channel, limit } = args(name, a)?;
            let msgs = ask(c, ChatHistory { channel: norm_channel(&channel), limit }).await?;
            to_json(msgs.into_iter().map(ChatItem::Message).collect::<Vec<_>>())
        }
        "irc.send" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                text: String,
                #[serde(default)]
                reply_parent_id: Option<String>,
            }
            let A { channel, text, reply_parent_id } = args(name, a)?;
            ask(c, SendMessage { channel: norm_channel(&channel), text, reply_to: reply_parent_id }).await??;
            Ok(Value::Null)
        }
        "settings.get" => to_json(ask(c, GetSettings).await?),
        "settings.schema" => to_json(ask(c, GetSchema).await?),
        "settings.set" => {
            let KeyValue { key, value } = args(name, a)?;
            core_result(ask(c, SetSetting { key, value }).await?)
        }
        "profiles.list" => to_json(ask(c, ListProfiles).await?),
        // активный профиль целиком (с какого профиля и канала открыть окно)
        "profiles.active" => to_json(c.read::<Profile>(mod_user::keys::PROFILE).map(|p| (*p).clone())),
        "profiles.use" => {
            let Name { name: n } = args(name, a)?;
            ask(c, UseProfile(n)).await??;
            Ok(Value::Null)
        }
        "profiles.create" => {
            let Name { name: n } = args(name, a)?;
            core_result(ask(c, CreateProfile(n)).await?)
        }
        "profiles.delete" => {
            let Name { name: n } = args(name, a)?;
            core_result(ask(c, DeleteProfile(n)).await?)
        }
        "profiles.set" => {
            // value — JSON-текст значения (так же, как settings.set)
            let KeyValue { key, value } = args(name, a)?;
            let value: Value = serde_json::from_str(&value).map_err(|e| format!("profiles.set: value не JSON: {e}"))?;
            core_result(ask(c, SetProfileField { key, value }).await?)
        }
        "profiles.copy" => {
            #[derive(serde::Deserialize)]
            struct A {
                from: String,
                name: String,
            }
            let A { from, name: n } = args(name, a)?;
            core_result(ask(c, CopyProfile { from, name: n }).await?.map(|_| ()))
        }
        "profiles.migrate" => {
            #[derive(serde::Deserialize)]
            struct A {
                from: String,
                to: String,
                parts: Vec<ProfilePart>,
                mode: MigrateMode,
            }
            let A { from, to, parts, mode } = args(name, a)?;
            core_result(ask(c, MigrateProfile { from, to, parts, mode }).await?)
        }
        "profiles.set_account" => {
            #[derive(serde::Deserialize)]
            struct A {
                profile: String,
                account: Option<String>,
            }
            let A { profile, account } = args(name, a)?;
            core_result(ask(c, SetProfileAccount { profile, account }).await?)
        }
        "profiles.set_anonymous" => {
            #[derive(serde::Deserialize)]
            struct A {
                profile: String,
                on: bool,
            }
            let A { profile, on } = args(name, a)?;
            core_result(ask(c, SetAnonymous { profile, on }).await?)
        }
        "profiles.channels.add" => {
            #[derive(serde::Deserialize)]
            struct A {
                profile: String,
                channel: String,
                #[serde(default)]
                index: Option<usize>,
            }
            let A { profile, channel, index } = args(name, a)?;
            check_active(c, &profile)?;
            let ch = norm_channel(&channel);
            if ch.is_empty() {
                return Err("пустое имя канала".into());
            }
            ask(c, EditProfile(Edit::Join(ch.clone()))).await??;
            if let Some(i) = index {
                ask(c, EditProfile(Edit::Move(ch.clone(), i))).await??;
            }
            Ok(info(c, sh, &ch))
        }
        "profiles.channels.remove" => {
            #[derive(serde::Deserialize)]
            struct A {
                profile: String,
                channel: String,
            }
            let A { profile, channel } = args(name, a)?;
            check_active(c, &profile)?;
            ask(c, EditProfile(Edit::Part(norm_channel(&channel)))).await??;
            Ok(Value::Null)
        }
        "profiles.channels.move" => {
            #[derive(serde::Deserialize)]
            struct A {
                profile: String,
                channel: String,
                to: usize,
            }
            let A { profile, channel, to } = args(name, a)?;
            check_active(c, &profile)?;
            ask(c, EditProfile(Edit::Move(norm_channel(&channel), to))).await??;
            Ok(Value::Null)
        }
        "pins.set_own" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                text: Option<String>,
                #[serde(default)]
                message_id: Option<String>,
            }
            let A { channel, text, message_id } = args(name, a)?;
            core_result(ask(c, SetOwnPin { channel: norm_channel(&channel), text, message_id }).await?)
        }
        "accounts.list" => to_json(ask(c, ListAccounts).await?),
        "accounts.add_login_string" => {
            #[derive(serde::Deserialize)]
            struct A {
                text: String,
            }
            let A { text } = args(name, a)?;
            core_result(ask(c, AddLoginString(text)).await?)
        }
        "accounts.import_leafyrino" => {
            #[derive(serde::Deserialize)]
            struct A {
                #[serde(default)]
                path: Option<String>,
            }
            let A { path } = args(name, a)?;
            core_result(ask(c, ImportLeafyrino(path.map(Into::into))).await?)
        }
        "accounts.remove" => {
            #[derive(serde::Deserialize)]
            struct A {
                user_id: String,
            }
            let A { user_id } = args(name, a)?;
            to_json(ask(c, RemoveAccount(user_id)).await?)
        }
        "channels.info" => {
            #[derive(serde::Deserialize)]
            struct A {
                channels: Vec<String>,
            }
            let A { channels } = args(name, a)?;
            Ok(Value::Array(channels.iter().map(|ch| info(c, sh, &norm_channel(ch))).collect()))
        }
        "badges.list" => {
            // глобальные + канала (канал важнее): ключ «имя/версия» → { title, url, url_2x }
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
            }
            let A { channel } = args(name, a)?;
            let b = sh.badges.lock().unwrap();
            let mut out = serde_json::Map::new();
            for (k, v) in b.global.iter() {
                out.insert(k.clone(), to_json(v)?);
            }
            if let Some(room) = b.room_of.get(&norm_channel(&channel)).and_then(|r| b.rooms.get(r)) {
                for (k, v) in room.iter() {
                    out.insert(k.clone(), to_json(v)?);
                }
            }
            Ok(Value::Object(out))
        }
        "notify.pending" => Ok(Value::Array(sh.notify.lock().unwrap().iter().filter(|e| e["seen"] == false).cloned().collect())),
        "notify.mark_seen" => {
            #[derive(serde::Deserialize)]
            struct A {
                ids: Vec<String>,
            }
            let A { ids } = args(name, a)?;
            for e in sh.notify.lock().unwrap().iter_mut() {
                if e["id"].as_str().is_some_and(|id| ids.iter().any(|x| x == id)) {
                    e["seen"] = json!(true);
                }
            }
            Ok(Value::Null)
        }
        "users.card" => {
            // Helix (аватар, даты) + то, что видно в чате (цвет, бейджи). Нет сети или входа — только чат.
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                login: String,
            }
            let A { channel, login } = args(name, a)?;
            let login = login.trim_start_matches('@').to_lowercase();
            let helix = ask(c, mod_twitch_api::GetUser { login: login.clone(), channel: Some(norm_channel(&channel)) }).await.ok().and_then(|r| r.ok());
            let msgs = ask(c, ChatHistory { channel: norm_channel(&channel), limit: usize::MAX }).await?;
            let last = msgs.iter().rev().find(|m| m.author.login == login);
            let titles: Vec<String> = {
                let b = sh.badges.lock().unwrap();
                let room = b.room_of.get(&norm_channel(&channel)).and_then(|r| b.rooms.get(r)).cloned();
                last.map(|m| {
                    m.badges
                        .iter()
                        .map(|x| {
                            let k = format!("{}/{}", x.name, x.version);
                            room.as_ref().and_then(|r| r.get(&k)).or_else(|| b.global.get(&k)).map(|i| i.title.clone()).unwrap_or(x.name.clone())
                        })
                        .collect()
                })
                .unwrap_or_default()
            };
            // подписка по бейджу subscriber/<версия>: 0–999 — T1, 2000+ — T2, 3000+ — T3; число — ступень месяцев бейджа
            let sub = last.and_then(|m| m.badges.iter().find(|b| b.name == "subscriber" || b.name == "founder")).map(|b| {
                let v: u32 = b.version.parse().unwrap_or(0);
                ((v % 1000).max(1), (v / 1000).clamp(1, 3))
            });
            Ok(json!({
                "login": login,
                "display_name": helix.as_ref().map(|u| u.display_name.clone()).or_else(|| last.map(|m| m.author.display_name.clone())).unwrap_or_else(|| login.clone()),
                "user_id": helix.as_ref().map(|u| u.user_id.clone()).or_else(|| last.map(|m| m.author.id.clone())).unwrap_or_default(),
                "avatar_url": helix.as_ref().and_then(|u| u.avatar_url.clone()),
                "color": last.and_then(|m| m.author.color.clone()),
                "created_at": helix.as_ref().and_then(|u| u.created_at).unwrap_or(0),
                "followed_at": helix.as_ref().and_then(|u| u.followed_at),
                "sub_months": sub.map(|s| s.0),
                "sub_tier": sub.map(|s| s.1),
                "badges": titles,
                "mod_log": [],
                "banned": false,
            }))
        }
        // ---- заглушки ----
        "pins.get" | "channels.mark_read" => Ok(Value::Null),
        "emotes.list" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
            }
            let A { channel } = args(name, a)?;
            let room = sh.badges.lock().unwrap().room_of.get(&norm_channel(&channel)).cloned();
            Ok(crate::emote_sets(sh, room.as_deref()))
        }
        "notify.rules" => Ok(json!(c.read::<Profile>(mod_user::keys::PROFILE).map(|p| p.watch_rules.clone()).unwrap_or_default())),
        "channels.update" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                patch: Value,
            }
            let A { channel, patch } = args(name, a)?;
            let ch = norm_channel(&channel);
            ask(c, SetChannelMeta { channel: ch.clone(), patch }).await??;
            Ok(info(c, sh, &ch))
        }
        "channels.search" => {
            #[derive(serde::Deserialize)]
            struct A {
                query: String,
            }
            let A { query } = args(name, a)?;
            to_json(ask(c, mod_twitch_api::SearchChannels(query)).await??)
        }
        "mod.action" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                login: String,
                action: Value,
            }
            let A { channel, login, action } = args(name, a)?;
            let act = match action["kind"].as_str() {
                Some("timeout") => mod_twitch_api::ModAction::Timeout(action["seconds"].as_u64().unwrap_or(600) as u32),
                Some("ban") => mod_twitch_api::ModAction::Ban,
                Some("unban") => mod_twitch_api::ModAction::Unban,
                Some("delete") => mod_twitch_api::ModAction::Delete(action["message_id"].as_str().ok_or("нет message_id")?.to_string()),
                _ => return Err(format!("неизвестное действие модерации: {action}")),
            };
            ask(c, mod_twitch_api::Moderate { channel: norm_channel(&channel), login: login.trim_start_matches('@').to_lowercase(), action: act }).await??;
            Ok(Value::Null)
        }
        "irc.rejoin" => {
            // выйти и снова войти, сохранив место канала в списке
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
            }
            let A { channel } = args(name, a)?;
            let ch = norm_channel(&channel);
            let pos = c
                .read::<Profile>(mod_user::keys::PROFILE)
                .and_then(|p| p.channels.iter().position(|x| *x == ch))
                .ok_or(format!("канала {ch} нет в профиле"))?;
            ask(c, EditProfile(Edit::Part(ch.clone()))).await??;
            ask(c, EditProfile(Edit::Join(ch.clone()))).await??;
            ask(c, EditProfile(Edit::Move(ch, pos))).await??;
            Ok(Value::Null)
        }
        "input.submit" => {
            #[derive(serde::Deserialize)]
            struct A {
                channel: String,
                text: String,
                #[serde(default)]
                reply_parent_id: Option<String>,
            }
            let A { channel, text, reply_parent_id } = args(name, a)?;
            core_result(ask(c, mod_input::Submit { channel: norm_channel(&channel), text, reply_to: reply_parent_id }).await?)
        }
        "irc.status" => Ok(Value::Array(sh.conn.lock().unwrap().values().cloned().collect())),
        "input.commands" => to_json(ask(c, mod_input::ListCommands).await?),
        "links.preview" => {
            #[derive(serde::Deserialize)]
            struct A {
                url: String,
            }
            let A { url } = args(name, a)?;
            core_result(ask(c, mod_input::Preview(url)).await?)
        }
        "files.upload" => {
            // файл приходит из окна как base64 (вставка из буфера или перетаскивание)
            #[derive(serde::Deserialize)]
            struct A {
                name: String,
                #[serde(default)]
                mime: String,
                data_base64: String,
            }
            let A { name: file_name, mime, data_base64 } = args(name, a)?;
            use base64::Engine;
            let data = base64::engine::general_purpose::STANDARD.decode(data_base64.as_bytes()).map_err(|_| "files.upload: файл не в base64".to_string())?;
            core_result(ask(c, mod_input::Upload { file_name, mime, data }).await?)
        }
        n if NOT_YET.contains(&n) => Err(format!("{n}: в ядре пока нет (нужен модуль twitch-api)")),
        n => Err(format!("нет запроса «{n}»")),
    }
}
