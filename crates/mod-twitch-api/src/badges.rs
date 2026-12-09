//! Бейджи Twitch (Helix chat/badges): разбор ответа.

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
