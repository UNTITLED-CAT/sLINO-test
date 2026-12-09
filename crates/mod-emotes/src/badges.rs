//! Бейджи Twitch (Helix chat/badges). Часть модуля emotes: те же «картинки чата», те же события канала.
//! Helix требует токен: берём первый аккаунт из `accounts.list`. Без аккаунтов бейджи не грузятся
//! (в чате остаются текстовые), после входа загружаются сами.

use core_api::emotes::{BadgeImage, BadgeMap};
use serde::Deserialize;

#[derive(Deserialize)]
struct Resp {
    data: Vec<Set>,
}
#[derive(Deserialize)]
struct Set {
    set_id: String,
    versions: Vec<Version>,
}
#[derive(Deserialize)]
struct Version {
    id: String,
    title: String,
    image_url_1x: String,
    #[serde(default)]
    image_url_2x: String,
}

pub fn parse(json: &str) -> Result<BadgeMap, String> {
    let r: Resp = serde_json::from_str(json).map_err(|e| format!("Helix badges: {e}"))?;
    Ok(r.data
        .into_iter()
        .flat_map(|s| {
            let set = s.set_id;
            s.versions.into_iter().map(move |v| {
                let url_2x = if v.image_url_2x.is_empty() { v.image_url_1x.clone() } else { v.image_url_2x };
                (format!("{set}/{}", v.id), BadgeImage { title: v.title, url: v.image_url_1x, url_2x })
            })
        })
        .collect())
}

/// Адрес Helix (для тестов — SLINO_HELIX_API).
pub fn helix() -> String {
    crate::api_base("SLINO_HELIX_API", "https://api.twitch.tv/helix")
}

pub async fn load(base: &str, room: Option<&str>, client_id: &str, token: &str) -> Result<BadgeMap, String> {
    let url = match room {
        None => format!("{base}/chat/badges/global"),
        Some(r) => format!("{base}/chat/badges?broadcaster_id={r}"),
    };
    let r = reqwest::Client::new().get(&url).header("Client-Id", client_id).bearer_auth(token).send().await.map_err(|e| format!("сеть: {e}"))?;
    let r = r.error_for_status().map_err(|e| format!("Helix badges: {}", e.status().map(|s| s.to_string()).unwrap_or_default()))?;
    parse(&r.text().await.map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_helix_badges() {
        let j = r#"{"data":[{"set_id":"subscriber","versions":[{"id":"12","title":"1-Year Subscriber","image_url_1x":"https://x/1","image_url_2x":"https://x/2","image_url_4x":"https://x/4"}]},
                   {"set_id":"moderator","versions":[{"id":"1","title":"Moderator","image_url_1x":"https://m/1","image_url_2x":"","image_url_4x":""}]}]}"#;
        let m = super::parse(j).unwrap();
        assert_eq!(m["subscriber/12"].title, "1-Year Subscriber");
        assert_eq!(m["subscriber/12"].url_2x, "https://x/2");
        assert_eq!(m["moderator/1"].url_2x, "https://m/1");
        assert!(super::parse("{}").is_err());
    }
}
