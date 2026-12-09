//! Недавние сообщения канала из сервиса recent-messages (тот же, что у Chatterino).
//! Ответ: `{"messages": ["@tags :... PRIVMSG #ch :text", ...], "error": null}`.

use std::time::Duration;

use tokio::sync::mpsc;

use crate::conn::ConnEvent;
use crate::parser::{self, IrcMessage};

pub const DEFAULT_URL: &str = "https://recent-messages.robotty.de/api/v2";

/// Команды, которые имеет смысл показывать из истории.
const KEEP: [&str; 4] = ["PRIVMSG", "USERNOTICE", "CLEARCHAT", "CLEARMSG"];

pub fn parse_body(body: &serde_json::Value) -> Vec<IrcMessage> {
    body.get("messages")
        .and_then(|m| m.as_array())
        .map(|a| a.iter().filter_map(|l| parser::parse(l.as_str()?)).filter(|m| KEEP.contains(&m.command.as_str())).collect())
        .unwrap_or_default()
}

/// Загрузить в фоне; результат придёт как `ConnEvent::History`. Ошибка сети — пустая история (только в журнал).
pub fn spawn(base: String, channel: String, limit: usize, tx: mpsc::UnboundedSender<ConnEvent>) {
    tokio::spawn(async move {
        let url = format!("{}/recent-messages/{}?limit={}", base.trim_end_matches('/'), channel, limit.clamp(1, 800));
        let res = async {
            let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build()?;
            client.get(&url).send().await?.error_for_status()?.json::<serde_json::Value>().await
        }
        .await;
        match res {
            Ok(body) => {
                let _ = tx.send(ConnEvent::History(channel, parse_body(&body)));
            }
            Err(e) => core_api::log::warn!("недавние сообщения {channel}: {}", e.without_url()),
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_chat_lines_only() {
        let body = serde_json::json!({"messages": [
            "@tmi-sent-ts=1;id=a :al!al@al.tmi.twitch.tv PRIVMSG #x :привет",
            ":tmi.twitch.tv ROOMSTATE #x",
            "@target-msg-id=a :tmi.twitch.tv CLEARMSG #x :привет",
            "мусор"
        ], "error": null});
        let v = super::parse_body(&body);
        assert_eq!(v.iter().map(|m| m.command.as_str()).collect::<Vec<_>>(), ["PRIVMSG", "CLEARMSG"]);
    }
}
