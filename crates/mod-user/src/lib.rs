//! Модуль «user»: всё, что описывает пользователя и его выбор, в одном модуле:
//! общие настройки приложения, аккаунты Twitch с токенами и профили.
//!
//! Раньше это были три модуля (settings, accounts, profiles). Объединены по решению
//! 2026-12-09: потребители (конвейер, IRC, интерфейс) зависят от одного модуля, а связанные
//! операции (удалить аккаунт и отвязать его от профилей) выполняются атомарно внутри него.
//! Внутри — три независимые части со своими файлами данных и своими ключами общего состояния.

pub mod accounts;
pub mod profiles;
pub mod schema;
pub mod settings;
pub mod store;

use std::sync::Arc;

pub use accounts::*;
pub use profiles::*;
pub use settings::*;

use core_api::{BoxFuture, Ctx, Module};
use store::TokenStore;

core_api::module! {
    static MANIFEST = {
        name: "user",
        depends_on: [],
        emits: ["settings.changed", "accounts.changed", "accounts.invalid", "profiles.switched", "profiles.changed"],
        listens: [],
        serves: [
            "settings.get", "settings.set", "settings.schema",
            "accounts.add_login_string", "accounts.import_leafyrino", "accounts.list", "accounts.get_token", "accounts.remove",
            "profiles.list", "profiles.create", "profiles.use", "profiles.delete", "profiles.edit", "profiles.set",
            "profiles.copy", "profiles.migrate", "profiles.set_account", "profiles.set_anonymous", "profiles.channel_meta", "pins.set_own",
        ],
        calls: [],
        reads: [],
        writes: ["settings", "accounts.list", "profiles.active"],
        streams: [],
    }
}

/// Ключи общего состояния модуля.
pub mod keys {
    pub const SETTINGS: &str = crate::settings::STATE_KEY;
    pub const ACCOUNTS: &str = crate::accounts::STATE_KEY;
    pub const PROFILE: &str = crate::profiles::STATE_KEY;
}

pub struct UserModule {
    pub validator: Arc<dyn Validator>,
    /// Хранилище токенов; None — по умолчанию для ОС (Credential Manager на Windows).
    pub store: Option<Arc<dyn TokenStore>>,
}

impl UserModule {
    pub fn new() -> Self {
        Self { validator: Arc::new(HttpValidator), store: None }
    }
}

impl Default for UserModule {
    fn default() -> Self {
        Self::new()
    }
}

/// Разбор входящего: пробуем запрос типа `$T`; если подошёл — выполняем тело и выходим из блока-метки.
macro_rules! on {
    ($l:lifetime, $env:ident, $T:ty, |$req:pat_param, $r:ident| $body:block) => {
        let $env = match $env.into_request::<$T>() {
            Ok(($req, $r)) => {
                $body;
                break $l;
            }
            Err(e) => e,
        };
    };
}

impl Module for UserModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let dir = ctx.data_dir();
            // настройки
            let mut set = settings::load(&dir);
            ctx.write(keys::SETTINGS, set.clone());
            // аккаунты
            let store = self.store.clone().unwrap_or_else(|| store::default_store(&dir));
            let mut acc = accounts::State { list: accounts::load_list(&dir), dir: dir.clone(), store, validator: self.validator.clone() };
            ctx.write(keys::ACCOUNTS, acc.list.clone());
            // профили
            let mut prof = profiles::load(&dir);
            let active = |s: &profiles::Store| s.profiles.iter().find(|p| p.name == s.active).cloned().unwrap();
            ctx.write(keys::PROFILE, active(&prof));

            // Проверка токенов при старте — в фоне, чтобы не держать остальные запросы.
            let (check_tx, mut check_rx) = tokio::sync::mpsc::unbounded_channel::<(Account, Result<Validated, String>)>();
            for a in acc.list.clone() {
                let Ok(Some(token)) = acc.store.get(&a.user_id) else {
                    continue;
                };
                let (v, tx) = (acc.validator.clone(), check_tx.clone());
                tokio::spawn(async move {
                    let res = v.validate(token).await;
                    let _ = tx.send((a, res));
                });
            }
            drop(check_tx);

            loop {
                let accounts_before = acc.list.clone();
                let profile_before = active(&prof);
                let env = tokio::select! {
                    env = ctx.recv() => match env {
                        Some(env) => Some(env),
                        None => break,
                    },
                    Some((a, res)) = check_rx.recv() => {
                        match check_outcome(&a, res) {
                            CheckOutcome::Updated(new) => {
                                if let Some(x) = acc.list.iter_mut().find(|x| x.user_id == new.user_id) {
                                    *x = new;
                                    accounts::save_list(&acc.dir, &acc.list);
                                }
                            }
                            CheckOutcome::Invalid(reason) => {
                                core_api::log::warn!("токен аккаунта {} не принят: {reason}", a.login);
                                ctx.emit(AccountInvalid { account: a, reason })
                            }
                            CheckOutcome::Ok | CheckOutcome::Unknown => {}
                        }
                        None
                    }
                };
                if let Some(env) = env {
                    'h: {
                        // ---- настройки ----
                        on!('h, env, schema::GetSchema, |_, r| { r.send(schema::schema()) });
                        on!('h, env, GetSettings, |_, r| { r.send(set.clone()) });
                        on!('h, env, SetSetting, |req, r| {
                            match set.with(&req.key, &req.value) {
                                Ok(next) => {
                                    set = next;
                                    let _ = settings::save(&dir, &set);
                                    ctx.write(keys::SETTINGS, set.clone());
                                    ctx.emit(SettingsChanged(Arc::new(set.clone())));
                                    r.send(Ok(set.clone()));
                                }
                                Err(e) => r.send(Err(e)),
                            }
                        });

                        // ---- аккаунты ----
                        on!('h, env, AddLoginString, |req, r| {
                            let res = match parse_login_string(&req.0) {
                                Ok(info) => acc.add(info).await,
                                Err(e) => Err(e),
                            };
                            r.send(res);
                        });
                        on!('h, env, ImportLeafyrino, |req, r| {
                            let res = match req.0.or_else(default_leafyrino_settings) {
                                None => Err("Leafyrino не найден: укажите путь к его папке или settings.json".to_string()),
                                Some(p) => match import_leafyrino(&p) {
                                    Err(e) => Err(e),
                                    Ok(infos) => {
                                        let mut added = Vec::new();
                                        for i in infos {
                                            if let Ok(a) = acc.add(i).await {
                                                added.push(a);
                                            }
                                        }
                                        Ok(added)
                                    }
                                },
                            };
                            r.send(res);
                        });
                        on!('h, env, ListAccounts, |_, r| { r.send(acc.list.clone()) });
                        on!('h, env, GetToken, |req, r| {
                            let a = acc.list.iter().find(|a| a.user_id == req.0 || a.login == req.0.to_lowercase()).cloned();
                            r.send(a.and_then(|a| acc.store.get(&a.user_id).ok().flatten().map(|token| TokenInfo { account: a, token })));
                        });
                        on!('h, env, RemoveAccount, |req, r| {
                            // По user_id или логину; токен в хранилище лежит под user_id.
                            let key = req.0.trim().trim_start_matches('@').to_lowercase();
                            let found = acc.list.iter().find(|a| a.user_id == key || a.login == key).cloned();
                            let res = found.map(|account| {
                                acc.list.retain(|a| a.user_id != account.user_id);
                                let _ = acc.store.delete(&account.user_id);
                                accounts::save_list(&acc.dir, &acc.list);
                                // Сразу отвязываем от профилей: они продолжают работать анонимно.
                                let mut detached = Vec::new();
                                for p in prof.profiles.iter_mut().filter(|p| p.account.as_deref() == Some(account.user_id.as_str())) {
                                    p.account = None;
                                    detached.push(p.name.clone());
                                }
                                if !detached.is_empty() {
                                    profiles::save(&dir, &prof);
                                }
                                Removed { account, detached_profiles: detached }
                            });
                            r.send(res);
                        });

                        // ---- профили ----
                        on!('h, env, ListProfiles, |_, r| { r.send(prof.profiles.clone()) });
                        on!('h, env, CopyProfile, |req, r| {
                            let name = req.name.trim().to_string();
                            let res = match prof.profiles.iter().find(|p| p.name == req.from).cloned() {
                                None => Err(format!("нет профиля «{}»", req.from)),
                                Some(_) if name.is_empty() || prof.profiles.iter().any(|p| p.name == name) => Err(format!("профиль «{name}» уже есть или имя пустое")),
                                Some(src) => {
                                    let copy = Profile { name, account: None, ..src };
                                    prof.profiles.push(copy.clone());
                                    profiles::save(&dir, &prof);
                                    Ok(copy)
                                }
                            };
                            r.send(res);
                        });
                        on!('h, env, MigrateProfile, |req, r| {
                            let src = prof.profiles.iter().find(|p| p.name == req.from).cloned();
                            let dst = prof.profiles.iter().position(|p| p.name == req.to);
                            let res = match (src, dst) {
                                (None, _) => Err(format!("нет профиля «{}»", req.from)),
                                (_, None) => Err(format!("нет профиля «{}»", req.to)),
                                (Some(_), Some(_)) if req.from == req.to => Err("перенос в тот же профиль".to_string()),
                                (Some(src), Some(i)) => {
                                    profiles::migrate(&src, &mut prof.profiles[i], &req.parts, req.mode);
                                    profiles::save(&dir, &prof);
                                    Ok(prof.profiles[i].clone())
                                }
                            };
                            r.send(res);
                        });
                        on!('h, env, SetProfileAccount, |req, r| {
                            let res = match (prof.profiles.iter().position(|p| p.name == req.profile), &req.account) {
                                (None, _) => Err(format!("нет профиля «{}»", req.profile)),
                                (Some(_), Some(id)) if !acc.list.iter().any(|a| &a.user_id == id) => Err(format!("нет аккаунта {id}")),
                                (Some(i), _) => {
                                    prof.profiles[i].account = req.account.clone();
                                    profiles::save(&dir, &prof);
                                    Ok(prof.profiles[i].clone())
                                }
                            };
                            r.send(res);
                        });
                        on!('h, env, SetChannelMeta, |req, r| {
                            let idx = prof.profiles.iter().position(|p| p.name == prof.active).unwrap();
                            let ch = normalize_channel(&req.channel);
                            let cur = prof.profiles[idx].channel_meta.get(&ch).cloned().unwrap_or_default();
                            let mut v = serde_json::to_value(&cur).unwrap_or_default();
                            let res = match (v.as_object_mut(), req.patch.as_object()) {
                                (Some(o), Some(patch)) => {
                                    for (k, val) in patch {
                                        if !o.contains_key(k) {
                                            continue;
                                        }
                                        o.insert(k.clone(), val.clone());
                                    }
                                    serde_json::from_value::<ChannelMeta>(v).map_err(|e| format!("неверные настройки канала: {e}"))
                                }
                                _ => Err("patch должен быть объектом".into()),
                            };
                            let res = res.map(|mut m| {
                                m.alias = m.alias.filter(|a| !a.trim().is_empty()).map(|a| a.trim().to_string());
                                let meta = &mut prof.profiles[idx].channel_meta;
                                if m == ChannelMeta::default() {
                                    meta.remove(&ch);
                                } else {
                                    meta.insert(ch, m.clone());
                                }
                                profiles::save(&dir, &prof);
                                m
                            });
                            r.send(res);
                        });
                        on!('h, env, SetAnonymous, |req, r| {
                            let res = match prof.profiles.iter_mut().find(|p| p.name == req.profile) {
                                None => Err(format!("нет профиля «{}»", req.profile)),
                                Some(p) => {
                                    p.anonymous = req.on;
                                    profiles::save(&dir, &prof);
                                    Ok(())
                                }
                            };
                            r.send(res);
                        });
                        on!('h, env, SetOwnPin, |req, r| {
                            let idx = prof.profiles.iter().position(|p| p.name == prof.active).unwrap();
                            let ch = normalize_channel(&req.channel);
                            let p = &mut prof.profiles[idx];
                            match req.text.filter(|t| !t.trim().is_empty()) {
                                Some(text) => {
                                    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                                    p.pins.insert(ch, OwnPin { text, message_id: req.message_id, at });
                                }
                                None => {
                                    p.pins.remove(&ch);
                                }
                            }
                            let res = Ok(p.clone());
                            profiles::save(&dir, &prof);
                            r.send(res);
                        });
                        on!('h, env, CreateProfile, |req, r| {
                            let name = req.0.trim().to_string();
                            if name.is_empty() || prof.profiles.iter().any(|p| p.name == name) {
                                r.send(Err(format!("профиль «{name}» уже есть или имя пустое")));
                            } else {
                                prof.profiles.push(Profile::named(&name));
                                profiles::save(&dir, &prof);
                                r.send(Ok(()));
                            }
                        });
                        on!('h, env, UseProfile, |req, r| {
                            match prof.profiles.iter().find(|p| p.name == req.0).cloned() {
                                None => r.send(Err(format!("нет профиля «{}»", req.0))),
                                Some(new) => {
                                    prof.active = new.name.clone();
                                    profiles::save(&dir, &prof);
                                    r.send(Ok(new));
                                }
                            }
                        });
                        on!('h, env, DeleteProfile, |req, r| {
                            if req.0 == prof.active {
                                r.send(Err("нельзя удалить активный профиль".into()));
                            } else if !prof.profiles.iter().any(|p| p.name == req.0) {
                                r.send(Err(format!("нет профиля «{}»", req.0)));
                            } else {
                                prof.profiles.retain(|p| p.name != req.0);
                                profiles::save(&dir, &prof);
                                r.send(Ok(()));
                            }
                        });
                        on!('h, env, SetProfileField, |req, r| {
                            let idx = prof.profiles.iter().position(|p| p.name == prof.active).unwrap();
                            match prof.profiles[idx].with_json(&req.key, req.value) {
                                Err(e) => r.send(Err(e)),
                                Ok(new) => {
                                    prof.profiles[idx] = new.clone();
                                    profiles::save(&dir, &prof);
                                    r.send(Ok(new));
                                }
                            }
                        });
                        if let Ok((req, r)) = env.into_request::<EditProfile>() {
                            let idx = prof.profiles.iter().position(|p| p.name == prof.active).unwrap();
                            let mut new = prof.profiles[idx].clone();
                            match apply(&mut new, req.0) {
                                Err(e) => r.send(Err(e)),
                                Ok(()) => {
                                    prof.profiles[idx] = new.clone();
                                    profiles::save(&dir, &prof);
                                    r.send(Ok(new));
                                }
                            }
                        }
                    }
                }

                // События и общее состояние — по факту изменений, в одном месте.
                if acc.list != accounts_before {
                    ctx.write(keys::ACCOUNTS, acc.list.clone());
                    ctx.emit(AccountsChanged(Arc::new(acc.list.clone())));
                }
                let profile_now = active(&prof);
                if profile_now.name != profile_before.name {
                    ctx.write(keys::PROFILE, profile_now.clone());
                    ctx.emit(ProfileSwitched { old: Arc::new(profile_before), new: Arc::new(profile_now) });
                } else if profile_now != profile_before {
                    ctx.write(keys::PROFILE, profile_now.clone());
                    ctx.emit(ProfileChanged { old: Arc::new(profile_before), new: Arc::new(profile_now) });
                }
            }
            Ok(())
        })
    }
}
