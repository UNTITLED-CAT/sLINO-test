//! Часть «accounts» модуля user: аккаунты Twitch и их токены.
//! Источники токенов: строка с chatterino.com/client_login, импорт из Leafyrino.
//! Токены — в Windows Credential Manager (на других ОС — файл в папке данных).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::store::TokenStore;
use core_api::{BoxFuture, Event, Request};
use serde::{Deserialize, Serialize};

pub const LOGIN_URL: &str = "https://chatterino.com/client_login";
pub(crate) const STATE_KEY: &str = "accounts.list";

/// Аккаунт без токена (токен лежит в хранилище).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct Account {
    pub user_id: String,
    pub login: String,
    pub client_id: String,
}

/// Данные входа: то, что даёт client_login или хранит Leafyrino.
#[derive(Debug, Clone, PartialEq)]
pub struct LoginInfo {
    pub username: String,
    pub user_id: String,
    pub client_id: String,
    pub oauth_token: String,
}

/// Разбор строки `username=…;user_id=…;client_id=…;oauth_token=…` (как LoginDialog.cpp:126).
pub fn parse_login_string(s: &str) -> Result<LoginInfo, String> {
    let mut m: HashMap<&str, &str> = HashMap::new();
    for part in s.trim().split(';') {
        let mut kv = part.splitn(2, '=');
        if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
            m.insert(k.trim(), v.trim());
        }
    }
    let get = |k: &str| m.get(k).filter(|v| !v.is_empty()).map(|v| v.to_string()).ok_or_else(|| format!("в строке нет поля {k}"));
    Ok(LoginInfo {
        username: get("username")?,
        user_id: get("user_id")?,
        client_id: get("client_id")?,
        oauth_token: get("oauth_token")?.trim_start_matches("oauth:").to_string(),
    })
}

/// Путь к настройкам Leafyrino по умолчанию.
pub fn default_leafyrino_settings() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Chatterino2").join("Settings").join("settings.json"))
}

/// Аккаунты из `settings.json` Leafyrino: `/accounts/uid<ID>/{username,userID,clientID,oauthToken}`.
pub fn import_leafyrino(path: &Path) -> Result<Vec<LoginInfo>, String> {
    // можно указать папку Leafyrino (Chatterino2) или её Settings — файл найдём сами
    let candidates = [path.to_path_buf(), path.join("settings.json"), path.join("Settings").join("settings.json")];
    let path = candidates.iter().find(|p| p.is_file()).map(|p| p.as_path()).unwrap_or(path);
    let text = std::fs::read_to_string(path).map_err(|e| format!("не прочитать {}: {e}", path.display()))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("не JSON: {e}"))?;
    let accounts = v.get("accounts").and_then(|a| a.as_object()).ok_or("в файле нет раздела accounts")?;
    let mut out = Vec::new();
    for (k, a) in accounts {
        if !k.starts_with("uid") {
            continue;
        }
        let f = |n: &str| a.get(n).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let info = LoginInfo { username: f("username"), user_id: f("userID"), client_id: f("clientID"), oauth_token: f("oauthToken") };
        if !info.username.is_empty() && !info.user_id.is_empty() && !info.client_id.is_empty() && !info.oauth_token.is_empty() {
            out.push(info);
        }
    }
    Ok(out)
}

/// Проверка токена в Twitch.
pub trait Validator: Send + Sync + 'static {
    fn validate(&self, token: String) -> BoxFuture<Result<Validated, String>>;
}

#[derive(Debug, Clone, Deserialize)]
pub struct Validated {
    pub login: String,
    pub user_id: String,
    pub client_id: String,
    #[serde(default)]
    pub scopes: Vec<String>,
}

pub struct HttpValidator;
impl Validator for HttpValidator {
    fn validate(&self, token: String) -> BoxFuture<Result<Validated, String>> {
        Box::pin(async move {
            let resp = reqwest::Client::new()
                .get("https://id.twitch.tv/oauth2/validate")
                .header("Authorization", format!("OAuth {token}"))
                .send()
                .await
                .map_err(|e| format!("сеть: {e}"))?;
            if resp.status().as_u16() == 401 {
                return Err("токен недействителен".into());
            }
            resp.error_for_status().map_err(|e| e.to_string())?.json::<Validated>().await.map_err(|e| e.to_string())
        })
    }
}

/// Без проверки (тесты, офлайн).
pub struct NoValidator;
impl Validator for NoValidator {
    fn validate(&self, _token: String) -> BoxFuture<Result<Validated, String>> {
        Box::pin(async { Err("проверка отключена".into()) })
    }
}

// ---- запросы ----

pub struct AddLoginString(pub String);
impl Request for AddLoginString {
    const NAME: &'static str = "accounts.add_login_string";
    type Response = Result<Account, String>;
}

pub struct ImportLeafyrino(pub Option<PathBuf>);
impl Request for ImportLeafyrino {
    const NAME: &'static str = "accounts.import_leafyrino";
    type Response = Result<Vec<Account>, String>;
}

pub struct ListAccounts;
impl Request for ListAccounts {
    const NAME: &'static str = "accounts.list";
    type Response = Vec<Account>;
}

pub struct GetToken(pub String);
#[derive(Debug, Clone)]
pub struct TokenInfo {
    pub account: Account,
    pub token: String,
}
impl Request for GetToken {
    const NAME: &'static str = "accounts.get_token";
    type Response = Option<TokenInfo>;
}

/// Удалить аккаунт (по user_id или логину): токен стирается, профили с ним становятся анонимными.
pub struct RemoveAccount(pub String);
#[derive(Debug, Clone, Serialize)]
pub struct Removed {
    pub account: Account,
    /// Профили, от которых отвязан аккаунт.
    pub detached_profiles: Vec<String>,
}
impl Request for RemoveAccount {
    const NAME: &'static str = "accounts.remove";
    type Response = Option<Removed>;
}

/// При старте токен аккаунта не прошёл проверку в Twitch: нужен повторный вход.
#[derive(Debug, Clone)]
pub struct AccountInvalid {
    pub account: Account,
    pub reason: String,
}
impl Event for AccountInvalid {
    const NAME: &'static str = "accounts.invalid";
}

/// Итог проверки одного токена при старте. Ошибки сети и отключённая проверка — не повод
/// считать токен плохим: офлайн-запуск не должен разлогинивать.
#[derive(Debug, PartialEq)]
pub enum CheckOutcome {
    Ok,
    /// Twitch сменил логин или client_id: обновить запись.
    Updated(Account),
    Invalid(String),
    Unknown,
}

pub fn check_outcome(acc: &Account, res: Result<Validated, String>) -> CheckOutcome {
    match res {
        Ok(v) if v.user_id != acc.user_id => CheckOutcome::Invalid(format!("токен принадлежит {} ({})", v.login, v.user_id)),
        Ok(v) if v.login != acc.login || v.client_id != acc.client_id => {
            CheckOutcome::Updated(Account { user_id: acc.user_id.clone(), login: v.login, client_id: v.client_id })
        }
        Ok(_) => CheckOutcome::Ok,
        Err(e) if e == "токен недействителен" => CheckOutcome::Invalid(e),
        Err(_) => CheckOutcome::Unknown,
    }
}

#[derive(Debug, Clone)]
pub struct AccountsChanged(pub Arc<Vec<Account>>);
impl Event for AccountsChanged {
    const NAME: &'static str = "accounts.changed";
}

fn list_path(dir: &Path) -> PathBuf {
    dir.join("accounts.json")
}

pub(crate) fn load_list(dir: &Path) -> Vec<Account> {
    std::fs::read_to_string(list_path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub(crate) fn save_list(dir: &Path, l: &[Account]) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(list_path(dir), serde_json::to_string_pretty(l).unwrap());
}

pub(crate) struct State {
    pub dir: PathBuf,
    pub list: Vec<Account>,
    pub store: Arc<dyn TokenStore>,
    pub validator: Arc<dyn Validator>,
}

impl State {
    /// Добавить аккаунт. Токен проверяется в Twitch; если проверка недоступна — принимаем как есть.
    pub async fn add(&mut self, info: LoginInfo) -> Result<Account, String> {
        let mut acc = Account { user_id: info.user_id.clone(), login: info.username.to_lowercase(), client_id: info.client_id.clone() };
        match self.validator.validate(info.oauth_token.clone()).await {
            Ok(v) => {
                if v.user_id != info.user_id {
                    return Err(format!("токен принадлежит {} ({}), а не {}", v.login, v.user_id, info.username));
                }
                acc.login = v.login;
                acc.client_id = v.client_id;
            }
            Err(e) if e == "токен недействителен" => return Err(e),
            Err(_) => {}
        }
        self.store.set(&acc.user_id, &info.oauth_token).map_err(|e| format!("не сохранить токен: {e}"))?;
        self.list.retain(|a| a.user_id != acc.user_id);
        self.list.push(acc.clone());
        save_list(&self.dir, &self.list);
        Ok(acc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_string() {
        let i = parse_login_string("username=Forsen;user_id=22484632;client_id=abc;oauth_token=oauth:tok123").unwrap();
        assert_eq!(i.username, "Forsen");
        assert_eq!(i.user_id, "22484632");
        assert_eq!(i.oauth_token, "tok123");
        assert!(parse_login_string("username=a;user_id=1").is_err());
        assert!(parse_login_string("мусор").is_err());
    }

    #[test]
    fn leafyrino_import() {
        let dir = std::env::temp_dir().join(format!("slino-acc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        std::fs::write(&p, r#"{"accounts":{"current":"bob","uid1":{"username":"bob","userID":"1","clientID":"c","oauthToken":"t"},"uid2":{"username":"bad","userID":"","clientID":"c","oauthToken":"t"}},"other":1}"#).unwrap();
        let v = import_leafyrino(&p).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].username, "bob");
        let _ = std::fs::remove_dir_all(dir);
    }
}
