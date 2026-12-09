//! Тонкий клиент Helix: только нужные sLINO вызовы. Токен не попадает ни в журнал, ни в ошибки.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::{ModAction, SearchHit, StreamInfo, UserInfo};

/// Адрес Helix (для тестов — SLINO_HELIX_API).
pub fn base() -> String {
    std::env::var("SLINO_HELIX_API").unwrap_or_else(|_| "https://api.twitch.tv/helix".to_string())
}

#[derive(Clone)]
pub struct Auth {
    pub client_id: String,
    pub token: String,
    /// чей токен (moderator_id для модерации)
    pub user_id: String,
}

pub struct Helix {
    base: String,
    http: reqwest::Client,
}

fn ms(rfc3339: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(rfc3339).ok().map(|d| d.timestamp_millis())
}

/// Понятная ошибка по коду Helix.
fn http_error(status: u16, body: &str) -> String {
    let msg = serde_json::from_str::<Value>(body).ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_default();
    match status {
        401 => format!("Twitch не принял токен (401){}", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
        403 => format!("нет прав (403){}", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
        429 => "слишком много запросов к Twitch, попробуйте позже".into(),
        _ => format!("Twitch ответил {status}{}", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
    }
}

impl Helix {
    pub fn new(base: String) -> Self {
        Self { base, http: reqwest::Client::new() }
    }

    async fn send(&self, auth: &crate::Auth, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<String, String> {
        let mut rq = self.http.request(method, format!("{}{path}", self.base)).header("Client-Id", &auth.client_id).bearer_auth(&auth.token);
        if let Some(b) = body {
            rq = rq.json(&b);
        }
        let r = rq.send().await.map_err(|e| format!("сеть: {}", e.without_url()))?;
        let status = r.status().as_u16();
        let text = r.text().await.map_err(|e| e.without_url().to_string())?;
        if (200..300).contains(&status) {
            Ok(text)
        } else {
            Err(http_error(status, &text))
        }
    }

    async fn get(&self, auth: &crate::Auth, path: &str) -> Result<String, String> {
        self.send(auth, reqwest::Method::GET, path, None).await
    }

    pub async fn badges(&self, auth: &crate::Auth, room: Option<&str>) -> Result<crate::BadgeMap, String> {
        let path = match room {
            None => "/chat/badges/global".to_string(),
            Some(r) => format!("/chat/badges?broadcaster_id={r}"),
        };
        crate::badges::parse(&self.get(auth, &path).await?)
    }

    /// До 100 каналов за запрос.
    pub async fn streams(&self, auth: &crate::Auth, channels: &[String]) -> Result<Vec<StreamInfo>, String> {
        #[derive(Deserialize)]
        struct S {
            user_login: String,
            user_name: String,
            game_name: String,
            title: String,
            viewer_count: u64,
            started_at: String,
            #[serde(default)]
            language: String,
            #[serde(default)]
            tags: Option<Vec<String>>,
        }
        #[derive(Deserialize)]
        struct R {
            data: Vec<S>,
        }
        let mut out = Vec::new();
        for chunk in channels.chunks(100) {
            let q: Vec<String> = chunk.iter().map(|c| format!("user_login={c}")).collect();
            let r: R =
                serde_json::from_str(&self.get(auth, &format!("/streams?first=100&{}", q.join("&"))).await?).map_err(|e| format!("Helix streams: {e}"))?;
            out.extend(r.data.into_iter().map(|s| StreamInfo {
                channel: s.user_login.to_lowercase(),
                live: true,
                title: Some(s.title),
                category: (!s.game_name.is_empty()).then_some(s.game_name),
                viewers: Some(s.viewer_count),
                started_at: ms(&s.started_at),
                language: (!s.language.is_empty()).then_some(s.language),
                tags: s.tags.unwrap_or_default(),
                display_name: Some(s.user_name),
            }));
        }
        Ok(out)
    }

    async fn user_id(&self, auth: &crate::Auth, login: &str) -> Result<Value, String> {
        let v: Value = serde_json::from_str(&self.get(auth, &format!("/users?login={}", login.trim_start_matches('@').to_lowercase())).await?)
            .map_err(|e| e.to_string())?;
        v["data"].get(0).cloned().ok_or_else(|| format!("пользователь {login} не найден"))
    }

    pub async fn user(&self, auth: &crate::Auth, login: &str, room: Option<&str>) -> Result<UserInfo, String> {
        let u = self.user_id(auth, login).await?;
        let id = u["id"].as_str().unwrap_or_default().to_string();
        // дата фолловинга: нужны права модератора канала; без них — просто нет даты
        let followed_at = match room {
            Some(r) => self
                .get(auth, &format!("/channels/followers?broadcaster_id={r}&user_id={id}"))
                .await
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| v["data"].get(0).and_then(|d| d["followed_at"].as_str()).and_then(ms)),
            None => None,
        };
        Ok(UserInfo {
            user_id: id,
            login: u["login"].as_str().unwrap_or(login).to_string(),
            display_name: u["display_name"].as_str().unwrap_or(login).to_string(),
            avatar_url: u["profile_image_url"].as_str().filter(|s| !s.is_empty()).map(String::from),
            created_at: u["created_at"].as_str().and_then(ms),
            followed_at,
        })
    }

    pub async fn search(&self, auth: &crate::Auth, query: &str) -> Result<Vec<SearchHit>, String> {
        let q: String = query.chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == ' ').collect();
        if q.trim().is_empty() {
            return Ok(vec![]);
        }
        let v: Value = serde_json::from_str(&self.get(auth, &format!("/search/channels?first=10&query={}", q.trim().replace(' ', "%20"))).await?)
            .map_err(|e| e.to_string())?;
        Ok(v["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| SearchHit {
                        login: c["broadcaster_login"].as_str().unwrap_or_default().to_string(),
                        display_name: c["display_name"].as_str().unwrap_or_default().to_string(),
                        live: c["is_live"].as_bool().unwrap_or(false),
                        category: c["game_name"].as_str().filter(|s| !s.is_empty()).map(String::from),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn moderate(&self, auth: &crate::Auth, room: &str, login: &str, action: &ModAction) -> Result<(), String> {
        let m = &auth.user_id;
        match action {
            ModAction::Delete(id) => {
                self.send(auth, reqwest::Method::DELETE, &format!("/moderation/chat?broadcaster_id={room}&moderator_id={m}&message_id={id}"), None).await?;
            }
            ModAction::Unban => {
                let uid = self.user_id(auth, login).await?["id"].as_str().unwrap_or_default().to_string();
                self.send(auth, reqwest::Method::DELETE, &format!("/moderation/bans?broadcaster_id={room}&moderator_id={m}&user_id={uid}"), None).await?;
            }
            ModAction::Ban | ModAction::Timeout(_) => {
                let uid = self.user_id(auth, login).await?["id"].as_str().unwrap_or_default().to_string();
                let mut data = json!({ "user_id": uid });
                if let ModAction::Timeout(s) = action {
                    data["duration"] = json!(s);
                }
                self.send(auth, reqwest::Method::POST, &format!("/moderation/bans?broadcaster_id={room}&moderator_id={m}"), Some(json!({ "data": data })))
                    .await?;
            }
        }
        Ok(())
    }
}
