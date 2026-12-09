//! Модуль user целиком: проверка токенов при старте и удаление аккаунта с отвязкой от профилей.

use std::sync::Arc;
use std::time::Duration;

use core_api::{BoxFuture, Ctx, Module};
use core_runtime::Builder;
use mod_user::store::{MemoryStore, TokenStore};
use mod_user::*;

/// Twitch понарошку: "good" — валиден (логин сменился), "bad" — недействителен, остальное — нет сети.
struct FakeValidator;
impl Validator for FakeValidator {
    fn validate(&self, token: String) -> BoxFuture<Result<Validated, String>> {
        Box::pin(async move {
            match token.as_str() {
                "good" => Ok(Validated { login: "renamed".into(), user_id: "1".into(), client_id: "c".into(), scopes: vec![] }),
                "bad" => Err("токен недействителен".into()),
                _ => Err("сеть: нет соединения".into()),
            }
        })
    }
}

mod probe {
    core_api::module! { static MANIFEST = { name: "probe", depends_on: ["user"], emits: [], listens: ["accounts.invalid", "accounts.changed"], serves: [], calls: ["profiles.create", "accounts.list", "accounts.remove", "profiles.edit", "settings.schema", "profiles.set", "profiles.copy", "profiles.migrate", "profiles.set_account", "pins.set_own", "profiles.list"], reads: ["profiles.active"], writes: [], streams: [] } }
}

/// Что увидел зонд; тест проверяет это снаружи.
#[derive(Debug, Default)]
struct Report {
    invalid: Vec<String>,
    logins_after_check: Vec<String>,
    detached: Vec<String>,
    profile_account_after_remove: Option<Option<String>>,
    schema_sections: usize,
    set_highlights: usize,
    copy_account: Option<Option<String>>,
    migrated_highlights: usize,
    bad_account_rejected: bool,
    pin_text: Option<String>,
    profiles_listed: usize,
}

/// Зонд прогоняет сценарий изнутри ядра (вызовы идут через его контекст и попадают в проверку шапок).
struct Probe(tokio::sync::oneshot::Sender<Report>);
impl Module for Probe {
    fn manifest(&self) -> &'static core_api::Manifest {
        &probe::MANIFEST
    }
    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let mut rep = Report::default();
            let mut renamed = false;
            // Проверка при старте: bad → событие, good → логин обновлён, нет сети → без изменений.
            while rep.invalid.is_empty() || !renamed {
                let Ok(Some(env)) = tokio::time::timeout(Duration::from_secs(3), ctx.recv()).await else {
                    break;
                };
                if let Some(e) = env.event::<AccountInvalid>() {
                    rep.invalid.push(e.account.login.clone());
                } else if let Some(e) = env.event::<AccountsChanged>() {
                    renamed |= e.0.iter().any(|a| a.login == "renamed");
                }
            }
            rep.logins_after_check = ctx.call(ListAccounts).await?.into_iter().map(|a| a.login).collect();
            // Удаление: токен стёрт, активный профиль отвязан в той же операции.
            ctx.call(EditProfile(Edit::SetAccount(Some("2".into())))).await?.map_err(anyhow::Error::msg)?;
            rep.detached = ctx.call(RemoveAccount("@Expired".into())).await?.map(|r| r.detached_profiles).unwrap_or_default();
            tokio::time::sleep(Duration::from_millis(50)).await;
            rep.profile_account_after_remove = ctx.read::<Profile>(keys::PROFILE).map(|p| p.account.clone());
            // Схема и запись поля профиля по ключу схемы.
            rep.schema_sections = ctx.call(mod_user::schema::GetSchema).await?.sections.len();
            let v = serde_json::json!([{"pattern": "бобр", "color": "#ff0000"}]);
            rep.set_highlights = ctx.call(SetProfileField { key: "highlights".into(), value: v }).await?.map_err(anyhow::Error::msg)?.highlights.len();
            // Копия (без аккаунта), перенос хайлайтов, привязка аккаунта, свой закреп.
            ctx.call(SetProfileAccount { profile: "default".into(), account: Some("1".into()) }).await?.map_err(anyhow::Error::msg)?;
            let copy = ctx.call(CopyProfile { from: "default".into(), name: "work".into() }).await?.map_err(anyhow::Error::msg)?;
            rep.copy_account = Some(copy.account.clone());
            ctx.call(CreateProfile("empty".into())).await?.map_err(anyhow::Error::msg)?;
            let m = ctx
                .call(MigrateProfile { from: "default".into(), to: "empty".into(), parts: vec![ProfilePart::Highlights], mode: MigrateMode::Merge })
                .await?
                .map_err(anyhow::Error::msg)?;
            rep.migrated_highlights = m.highlights.len();
            rep.bad_account_rejected = ctx.call(SetProfileAccount { profile: "empty".into(), account: Some("999".into()) }).await?.is_err();
            let p = ctx.call(SetOwnPin { channel: "#Forsen".into(), text: Some("свой закреп".into()), message_id: None }).await?.map_err(anyhow::Error::msg)?;
            rep.pin_text = p.pins.get("forsen").map(|x| x.text.clone());
            rep.profiles_listed = ctx.call(ListProfiles).await?.len();
            let _ = self.0.send(rep);
            Ok(())
        })
    }
}

#[tokio::test]
async fn token_check_and_remove() {
    let dir = std::env::temp_dir().join(format!("slino-user-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let accs = r#"[{"user_id":"1","login":"old","client_id":"c"},{"user_id":"2","login":"expired","client_id":"c"},{"user_id":"3","login":"offline","client_id":"c"}]"#;
    std::fs::write(dir.join("accounts.json"), accs).unwrap();
    let store = Arc::new(MemoryStore::default());
    store.set("1", "good").unwrap();
    store.set("2", "bad").unwrap();
    store.set("3", "whatever").unwrap();

    let (tx, rx) = tokio::sync::oneshot::channel();
    let _rt =
        Builder::new(dir.clone()).module(UserModule { validator: Arc::new(FakeValidator), store: Some(store.clone()) }).module(Probe(tx)).start().unwrap();
    let rep = tokio::time::timeout(Duration::from_secs(5), rx).await.unwrap().unwrap();

    assert_eq!(rep.invalid, vec!["expired"]);
    assert_eq!(rep.logins_after_check, vec!["renamed", "expired", "offline"]);
    assert_eq!(rep.detached, vec!["default"]);
    assert_eq!(rep.profile_account_after_remove, Some(None));
    assert!(rep.schema_sections >= 6);
    assert_eq!(rep.set_highlights, 1);
    assert_eq!(rep.copy_account, Some(None));
    assert_eq!(rep.migrated_highlights, 1);
    assert!(rep.bad_account_rejected);
    assert_eq!(rep.pin_text.as_deref(), Some("свой закреп"));
    assert_eq!(rep.profiles_listed, 3);
    assert!(store.get("2").unwrap().is_none());
    assert_eq!(store.get("3").unwrap().as_deref(), Some("whatever"));
    let _ = std::fs::remove_dir_all(&dir);
}
