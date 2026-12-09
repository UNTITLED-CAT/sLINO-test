//! Минимальный парсер IRCv3 с тегами Twitch.

use std::collections::HashMap;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct IrcMessage {
    pub tags: HashMap<String, String>,
    /// Ник из префикса `nick!user@host` (или сервер).
    pub prefix: Option<String>,
    pub command: String,
    pub params: Vec<String>,
}

impl IrcMessage {
    pub fn tag(&self, k: &str) -> Option<&str> {
        self.tags.get(k).map(|s| s.as_str()).filter(|s| !s.is_empty())
    }

    /// Канал из первого параметра `#name`.
    pub fn channel(&self) -> Option<&str> {
        self.params.first().and_then(|p| p.strip_prefix('#'))
    }

    /// Последний параметр (текст сообщения).
    pub fn trailing(&self) -> Option<&str> {
        self.params.last().map(|s| s.as_str())
    }

    pub fn nick(&self) -> Option<&str> {
        self.prefix.as_deref().map(|p| p.split('!').next().unwrap_or(p))
    }
}

/// Значения тегов экранированы: `\s` пробел, `\:` `;`, `\\` `\`, `\r`, `\n`.
pub fn unescape_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('s') => out.push(' '),
                Some(':') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape_tag(v: &str) -> String {
    v.replace('\\', "\\\\").replace(';', "\\:").replace(' ', "\\s").replace('\r', "\\r").replace('\n', "\\n")
}

pub fn parse(line: &str) -> Option<IrcMessage> {
    let mut rest = line.trim_end_matches(['\r', '\n']);
    let mut msg = IrcMessage::default();
    if let Some(r) = rest.strip_prefix('@') {
        let (tags, r) = r.split_once(' ')?;
        for t in tags.split(';') {
            let (k, v) = t.split_once('=').unwrap_or((t, ""));
            msg.tags.insert(k.to_string(), unescape_tag(v));
        }
        rest = r.trim_start_matches(' ');
    }
    if let Some(r) = rest.strip_prefix(':') {
        let (p, r) = r.split_once(' ')?;
        msg.prefix = Some(p.to_string());
        rest = r.trim_start_matches(' ');
    }
    let (cmd, mut r) = match rest.split_once(' ') {
        Some((c, r)) => (c, r),
        None => (rest, ""),
    };
    if cmd.is_empty() {
        return None;
    }
    msg.command = cmd.to_ascii_uppercase();
    loop {
        r = r.trim_start_matches(' ');
        if r.is_empty() {
            break;
        }
        if let Some(t) = r.strip_prefix(':') {
            msg.params.push(t.to_string());
            break;
        }
        match r.split_once(' ') {
            Some((p, n)) => {
                msg.params.push(p.to_string());
                r = n;
            }
            None => {
                msg.params.push(r.to_string());
                break;
            }
        }
    }
    Some(msg)
}

/// `\u{1}ACTION текст\u{1}` → (true, текст).
pub fn split_action(text: &str) -> (bool, &str) {
    if let Some(t) = text.strip_prefix("\u{1}ACTION ") {
        (true, t.strip_suffix('\u{1}').unwrap_or(t))
    } else {
        (false, text)
    }
}

pub fn privmsg(channel: &str, text: &str, reply_to: Option<&str>) -> String {
    let text = text.replace(['\r', '\n'], " ");
    match reply_to {
        Some(id) => format!("@reply-parent-msg-id={} PRIVMSG #{} :{}", escape_tag(id), channel, text),
        None => format!("PRIVMSG #{} :{}", channel, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic() {
        let m = parse("@badges=moderator/1;display-name=Foo\\sBar;emotes= :foo!foo@foo.tmi.twitch.tv PRIVMSG #chan :hello : world").unwrap();
        assert_eq!(m.command, "PRIVMSG");
        assert_eq!(m.channel(), Some("chan"));
        assert_eq!(m.trailing(), Some("hello : world"));
        assert_eq!(m.nick(), Some("foo"));
        assert_eq!(m.tag("display-name"), Some("Foo Bar"));
        assert_eq!(m.tag("emotes"), None);
        let p = parse("PING :tmi.twitch.tv").unwrap();
        assert_eq!((p.command.as_str(), p.trailing()), ("PING", Some("tmi.twitch.tv")));
        let c = parse(":tmi.twitch.tv CAP * ACK :twitch.tv/tags twitch.tv/commands").unwrap();
        assert_eq!(c.params, vec!["*", "ACK", "twitch.tv/tags twitch.tv/commands"]);
        assert!(parse("").is_none());
    }

    #[test]
    fn escape_roundtrip() {
        let s = "a b;c\\d";
        assert_eq!(unescape_tag(&escape_tag(s)), s);
    }

    #[test]
    fn action() {
        assert_eq!(split_action("\u{1}ACTION waves\u{1}"), (true, "waves"));
        assert_eq!(split_action("hi"), (false, "hi"));
    }
}
