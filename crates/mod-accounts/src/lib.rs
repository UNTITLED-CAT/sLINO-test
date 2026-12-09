//! Модуль «accounts»: аккаунты Twitch и их токены.
//! Источники токенов: строка с chatterino.com/client_login, импорт из Leafyrino.
//! Токены — в Windows Credential Manager (на других ОС — файл в папке данных).

pub mod store;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_api::{BoxFuture, Ctx, Event, Module, Request};
use serde::{Deserialize, Serialize};
use store::TokenStore;

core_api::module! {
    static MANIFEST = {
        name: "accounts",
        depends_on: [],
        emits: ["accounts.changed"],
        listens: [],
        serves: ["accounts.add_login_string", "accounts.import_leafyrino", "accounts.list", "accounts.get_token", "accounts.remove"],
        calls: [],
        reads: [],
        writes: ["accounts.list"],
        streams: [],
    }
}

pub const LOGIN_URL: &str = "https://chatterino.com/client_login";
pub const STATE_KEY: &str = "accounts.list";

/// Аккаунт без токена (токен лежит в хранилище).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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

pub struct RemoveAccount(pub String);
impl Request for RemoveAccount {
    const NAME: &'static str = "accounts.remove";
    type Response = Option<Account>;
}

#[derive(Debug, Clone)]
pub struct AccountsChanged(pub Arc<Vec<Account>>);
impl Event for AccountsChanged {
    const NAME: &'static str = "accounts.changed";
}

// ---- модуль ----

pub struct AccountsModule {
    pub validator: Arc<dyn Validator>,
    pub store: Option<Arc<dyn TokenStore>>,
}

impl AccountsModule {
    pub fn new() -> Self {
        Self { validator: Arc::new(HttpValidator), store: None }
    }
}

impl Default for AccountsModule {
    fn default() -> Self {
        Self::new()
    }
}

fn list_path(dir: &Path) -> PathBuf {
    dir.join("accounts.json")
}

fn load_list(dir: &Path) -> Vec<Account> {
    std::fs::read_to_string(list_path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_list(dir: &Path, l: &[Account]) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(list_path(dir), serde_json::to_string_pretty(l).unwrap());
}

struct State {
    dir: PathBuf,
    list: Vec<Account>,
    store: Arc<dyn TokenStore>,
    validator: Arc<dyn Validator>,
}

impl State {
    /// Добавить аккаунт. Токен проверяется в Twitch; если проверка недоступна — принимаем как есть.
    async fn add(&mut self, info: LoginInfo) -> Result<Account, String> {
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

impl Module for AccountsModule {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let dir = ctx.data_dir();
            let store = self.store.clone().unwrap_or_else(|| store::default_store(&dir));
            let mut st = State { list: load_list(&dir), dir, store, validator: self.validator.clone() };
            ctx.write(STATE_KEY, st.list.clone());
            while let Some(env) = ctx.recv().await {
                let before = st.list.clone();
                let env = match env.into_request::<AddLoginString>() {
                    Ok((req, r)) => {
                        let res = match parse_login_string(&req.0) {
                            Ok(info) => st.add(info).await,
                            Err(e) => Err(e),
                        };
                        r.send(res);
                        None
                    }
                    Err(e) => Some(e),
                };
                let env = match env.map(|e| e.into_request::<ImportLeafyrino>()) {
                    Some(Ok((req, r))) => {
                        let path = req.0.or_else(default_leafyrino_settings);
                        let res = match path {
                            None => Err("не найден путь к настройкам Leafyrino".to_string()),
                            Some(p) => match import_leafyrino(&p) {
                                Err(e) => Err(e),
                                Ok(infos) => {
                                    let mut added = Vec::new();
                                    for i in infos {
                                        if let Ok(a) = st.add(i).await {
                                            added.push(a);
                                        }
                                    }
                                    Ok(added)
                                }
                            },
                        };
                        r.send(res);
                        None
                    }
                    Some(Err(e)) => Some(e),
                    None => None,
                };
                let env = match env.map(|e| e.into_request::<ListAccounts>()) {
                    Some(Ok((_, r))) => {
                        r.send(st.list.clone());
                        None
                    }
                    Some(Err(e)) => Some(e),
                    None => None,
                };
                let env = match env.map(|e| e.into_request::<GetToken>()) {
                    Some(Ok((req, r))) => {
                        let acc = st.list.iter().find(|a| a.user_id == req.0 || a.login == req.0.to_lowercase()).cloned();
                        r.send(acc.and_then(|a| st.store.get(&a.user_id).ok().flatten().map(|token| TokenInfo { account: a, token })));
                        None
                    }
                    Some(Err(e)) => Some(e),
                    None => None,
                };
                if let Some(Ok((req, r))) = env.map(|e| e.into_request::<RemoveAccount>()) {
                    // Удаляем по user_id или логину; токен в хранилище лежит под user_id.
                    let key = req.0.trim().trim_start_matches('@').to_lowercase();
                    let found = st.list.iter().find(|a| a.user_id == key || a.login == key).cloned();
                    if let Some(acc) = &found {
                        st.list.retain(|a| a.user_id != acc.user_id);
                        let _ = st.store.delete(&acc.user_id);
                        save_list(&st.dir, &st.list);
                    }
                    r.send(found);
                }
                if st.list != before {
                    ctx.write(STATE_KEY, st.list.clone());
                    ctx.emit(AccountsChanged(Arc::new(st.list.clone())));
                }
            }
            Ok(())
        })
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
