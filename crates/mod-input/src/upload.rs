//! Загрузчик файлов (как image uploader в Leafyrino): POST multipart на адрес из настроек.
//! Какие файлы принимаются — решает сайт; ядро ограничивает только размер.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

pub const MAX_FILE: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct Uploaded {
    pub link: String,
    pub delete_link: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub url: String,
    pub field: String,
    pub headers: BTreeMap<String, String>,
    pub link: String,
    pub delete_link: String,
}

fn lookup<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').filter(|p| !p.is_empty()).try_fold(v, |cur, key| match cur {
        Value::Array(a) => key.parse::<usize>().ok().and_then(|i| a.get(i)),
        Value::Object(o) => o.get(key),
        _ => None,
    })
}

/// Шаблон `https://i.site/{data.id}` по ответу. Пустой шаблон — весь ответ (обрезанный).
pub fn render(template: &str, body: &str) -> Result<String, String> {
    if template.trim().is_empty() {
        let t = body.trim();
        return if t.is_empty() { Err("сайт вернул пустой ответ".into()) } else { Ok(t.to_string()) };
    }
    let json: Value = serde_json::from_str(body).map_err(|_| "ответ сайта не JSON, а в шаблоне есть {поле}".to_string())?;
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find('}') else {
            out.push_str(&rest[i..]);
            rest = "";
            break;
        };
        let path = rest[i + 1..i + end].trim();
        let v = lookup(&json, path).ok_or(format!("в ответе нет поля «{path}»"))?;
        match v {
            Value::String(s) => out.push_str(s),
            Value::Null => return Err(format!("поле «{path}» пустое")),
            other => out.push_str(&other.to_string()),
        }
        rest = &rest[i + end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub async fn upload(client: &reqwest::Client, cfg: &Config, file_name: &str, mime: &str, data: Vec<u8>) -> Result<Uploaded, String> {
    if cfg.url.trim().is_empty() {
        return Err("загрузчик не настроен: Настройки → Загрузчик файлов".into());
    }
    if data.is_empty() {
        return Err("пустой файл".into());
    }
    if data.len() > MAX_FILE {
        return Err(format!("файл больше {} МБ", MAX_FILE / 1024 / 1024));
    }
    let url = reqwest::Url::parse(cfg.url.trim()).map_err(|_| "адрес загрузки — не ссылка".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("адрес загрузки должен быть http(s)".into());
    }
    let host = url.host_str().unwrap_or("").to_string();
    let mut part = reqwest::multipart::Part::bytes(data).file_name(if file_name.is_empty() { "file".to_string() } else { file_name.to_string() });
    if !mime.is_empty() {
        part = part.mime_str(mime).map_err(|_| format!("странный тип файла {mime}"))?;
    }
    let field = if cfg.field.trim().is_empty() { "file" } else { cfg.field.trim() };
    let form = reqwest::multipart::Form::new().part(field.to_string(), part);
    let mut req = client.post(url).multipart(form).timeout(Duration::from_secs(120));
    for (k, v) in &cfg.headers {
        req = req.header(k.trim(), v.trim());
    }
    let resp = req.send().await.map_err(|e| format!("{host}: {}", if e.is_timeout() { "не ответил вовремя".into() } else { e.without_url().to_string() }))?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| format!("{host}: {}", e.without_url()))?;
    if !status.is_success() {
        let short: String = body.trim().chars().take(200).collect();
        return Err(format!("{host}: ответ {} {short}", status.as_u16()));
    }
    let link = render(&cfg.link, &body)?;
    let delete_link = if cfg.delete_link.trim().is_empty() { None } else { render(&cfg.delete_link, &body).ok() };
    Ok(Uploaded { link, delete_link })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates() {
        let body = r#"{"data":{"link":"https://i.site/a.png","deletehash":"xyz","list":[{"id":7}]},"ok":true}"#;
        assert_eq!(render("{data.link}", body).unwrap(), "https://i.site/a.png");
        assert_eq!(render("https://i.site/del/{data.deletehash}", body).unwrap(), "https://i.site/del/xyz");
        assert_eq!(render("id={data.list.0.id}", body).unwrap(), "id=7");
        assert!(render("{data.nope}", body).unwrap_err().contains("nope"));
        assert_eq!(render("", " https://nuuls.com/x.png\n").unwrap(), "https://nuuls.com/x.png");
        assert!(render("{a}", "plain text").is_err());
    }
}
