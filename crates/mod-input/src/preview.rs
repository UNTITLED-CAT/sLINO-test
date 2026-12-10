//! Предпросмотр ссылок: заголовок, описание и картинка страницы (Open Graph / <title>), картинка — сама ссылка.
//!
//! Страницу запрашивает сам sLINO (сайт видит IP пользователя), поэтому интерфейс зовёт это только
//! при наведении и только если включено `link_previews`. Адреса локальной сети не открываются.

use std::net::IpAddr;
use std::time::Duration;

use reqwest::Url;
use serde::Serialize;

/// Сколько страницы читать: <head> почти всегда в первых сотнях КБ.
const MAX_BODY: usize = 512 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Default, ts_rs::TS)]
#[ts(export)]
pub struct LinkPreview {
    /// Итоговый адрес (после переадресаций).
    pub url: String,
    /// `page` — страница, `image` — картинка, `video`, `file` — что-то другое.
    pub kind: String,
    pub site: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub content_type: Option<String>,
    #[ts(type = "number | null")]
    pub size: Option<u64>,
}

/// Адрес можно открывать: только http(s) и не локальная сеть.
pub fn check_url(raw: &str, allow_local: bool) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "это не ссылка".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("только http и https".into());
    }
    let host = url.host_str().ok_or("в ссылке нет сайта")?.trim_matches(['[', ']']).to_lowercase();
    if !allow_local {
        let local_name = host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") || !host.contains('.') && !host.contains(':');
        let local_ip = host.parse::<IpAddr>().is_ok_and(|ip| match ip {
            IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast(),
            IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
        });
        if local_name || local_ip {
            return Err("адреса локальной сети не открываются".into());
        }
    }
    Ok(url)
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|e| *e <= 12) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Атрибуты тега: `<meta property="og:title" content="…">` → [(property, og:title), (content, …)].
fn attrs(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = tag.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'>' {
            i += 1;
        }
        let name = tag[start..i].to_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let vs = i + 1;
                i = vs;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                value = tag[vs..i.min(tag.len())].to_string();
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = tag[vs..i].to_string();
            }
        }
        if !name.is_empty() {
            out.push((name, decode_entities(&value)));
        }
        if start == i {
            i += 1;
        }
    }
    out
}

fn clean(s: &str, max: usize) -> Option<String> {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() {
        return None;
    }
    Some(if s.chars().count() > max { s.chars().take(max).collect::<String>() + "…" } else { s })
}

/// Разобрать <head> страницы.
pub fn parse_html(html: &str, base: &Url) -> LinkPreview {
    let mut p = LinkPreview { url: base.to_string(), kind: "page".into(), ..Default::default() };
    let lower = html.to_lowercase();
    let (mut og_title, mut og_desc, mut desc, mut image, mut site, mut title) = (None, None, None, None, None, None);
    let mut pos = 0;
    while let Some(i) = lower[pos..].find("<meta") {
        let s = pos + i + 5;
        let Some(e) = lower[s..].find('>') else { break };
        let a = attrs(&html[s..s + e]);
        let get = |k: &str| a.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let key = get("property").or_else(|| get("name")).unwrap_or_default().to_lowercase();
        if let Some(c) = get("content") {
            match key.as_str() {
                "og:title" | "twitter:title" if og_title.is_none() => og_title = Some(c),
                "og:description" | "twitter:description" if og_desc.is_none() => og_desc = Some(c),
                "description" if desc.is_none() => desc = Some(c),
                "og:image" | "og:image:url" | "og:image:secure_url" | "twitter:image" | "twitter:image:src" if image.is_none() => image = Some(c),
                "og:site_name" if site.is_none() => site = Some(c),
                _ => {}
            }
        }
        pos = s + e;
    }
    if let Some(i) = lower.find("<title") {
        if let Some(gt) = lower[i..].find('>') {
            let s = i + gt + 1;
            if let Some(e) = lower[s..].find("</title") {
                title = Some(decode_entities(&html[s..s + e]));
            }
        }
    }
    p.title = og_title.or(title).and_then(|t| clean(&t, 200));
    p.description = og_desc.or(desc).and_then(|d| clean(&d, 300));
    p.image = image.and_then(|i| base.join(i.trim()).ok()).filter(|u| matches!(u.scheme(), "http" | "https")).map(|u| u.to_string());
    p.site = site.and_then(|s| clean(&s, 80)).or_else(|| base.host_str().map(|h| h.trim_start_matches("www.").to_string()));
    p
}

/// Сходить по ссылке и собрать предпросмотр.
pub async fn fetch(client: &reqwest::Client, raw: &str, allow_local: bool) -> Result<LinkPreview, String> {
    let url = check_url(raw, allow_local)?;
    let host = url.host_str().unwrap_or("").to_string();
    let mut resp = client
        .get(url)
        .header("accept", "text/html,application/xhtml+xml,image/*;q=0.9,*/*;q=0.5")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| format!("{host}: {}", if e.is_timeout() { "не ответил вовремя".to_string() } else { e.without_url().to_string() }))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{host}: ответ {}", status.as_u16()));
    }
    let final_url = resp.url().clone();
    check_url(final_url.as_str(), allow_local)?;
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).map(|s| s.split(';').next().unwrap_or("").trim().to_lowercase());
    let size = resp.content_length();
    let kind = match ct.as_deref() {
        Some(c) if c.starts_with("image/") => "image",
        Some(c) if c.starts_with("video/") => "video",
        Some("text/html") | Some("application/xhtml+xml") | None => "page",
        _ => "file",
    };
    if kind != "page" {
        let site = final_url.host_str().map(|h| h.trim_start_matches("www.").to_string());
        let image = (kind == "image").then(|| final_url.to_string());
        let title = final_url.path_segments().and_then(|mut s| s.next_back().map(String::from)).filter(|s| !s.is_empty());
        return Ok(LinkPreview { url: final_url.to_string(), kind: kind.into(), site, title, image, content_type: ct, size, ..Default::default() });
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("{host}: {}", e.without_url()))? {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_BODY || body.windows(7).rev().take(chunk.len() + 7).any(|w| w.eq_ignore_ascii_case(b"</head>")) {
            break;
        }
    }
    let html = String::from_utf8_lossy(&body);
    let mut p = parse_html(&html, &final_url);
    p.content_type = ct;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn og_tags_and_fallbacks() {
        let base = Url::parse("https://www.example.com/a/b").unwrap();
        let html = r#"<html><head><title> Запасной &amp; заголовок </title>
            <meta property="og:title" content="Заголовок &quot;OG&quot;">
            <meta name=description content='Описание страницы'>
            <META PROPERTY="og:image" CONTENT="/img/x.png" />
            </head><body>…</body></html>"#;
        let p = parse_html(html, &base);
        assert_eq!(p.title.as_deref(), Some("Заголовок \"OG\""));
        assert_eq!(p.description.as_deref(), Some("Описание страницы"));
        assert_eq!(p.image.as_deref(), Some("https://www.example.com/img/x.png"));
        assert_eq!(p.site.as_deref(), Some("example.com"));
        let p = parse_html("<title>Только &#1058;айтл</title>", &base);
        assert_eq!(p.title.as_deref(), Some("Только Тайтл"));
        assert_eq!(p.description, None);
    }

    #[test]
    fn local_addresses_are_refused() {
        for u in ["http://localhost:8080", "http://192.168.1.1/", "http://10.0.0.5", "http://[::1]/", "http://router/", "file:///C:/x", "ftp://a.b"] {
            assert!(check_url(u, false).is_err(), "{u}");
        }
        assert!(check_url("https://twitch.tv/forsen", false).is_ok());
        assert!(check_url("http://127.0.0.1:9000/x", true).is_ok());
    }
}
