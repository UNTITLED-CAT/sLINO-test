//! Команды ввода: свои (из профиля) и встроенные (`/me`, `/timeout`, `/ban`, `/join`…).
//!
//! Порядок: своя команда раскрывается один раз (с плейсхолдерами), результат — уже обычный ввод:
//! если он начинается с `/`, это встроенная команда, иначе текст в чат.

use mod_user::CustomCommand;

use crate::placeholders::{expand, Vars};

/// Что сделать с вводом.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Отправить текст в чат.
    Say(String),
    Timeout { login: String, seconds: u32 },
    Ban(String),
    Unban(String),
    Join(String),
    Part(String),
    /// Ответ только для себя (не уходит в чат): /help, /uptime.
    Note(String),
}

/// Встроенные команды: (команда, аргументы, что делает). Порядок = порядок в подсказке.
pub const BUILTIN: &[(&str, &str, &str)] = &[
    ("/me", "текст", "сообщение от третьего лица"),
    ("/timeout", "ник [время]", "таймаут: 600, 30s, 10m, 1h, 1d, 1w"),
    ("/untimeout", "ник", "снять таймаут"),
    ("/ban", "ник", "бан"),
    ("/unban", "ник", "разбан"),
    ("/join", "канал", "добавить канал"),
    ("/part", "[канал]", "убрать канал (без имени — текущий)"),
    ("/uptime", "", "сколько идёт стрим"),
    ("/help", "", "список команд"),
];

/// «10m» → 600. Без единицы — секунды. Twitch разрешает до двух недель.
pub fn parse_duration(s: &str) -> Option<u32> {
    let s = s.trim().to_lowercase();
    let (num, unit) = s.find(|c: char| !c.is_ascii_digit()).map(|i| s.split_at(i)).unwrap_or((&s, ""));
    let n: u64 = num.parse().ok()?;
    let mul = match unit {
        "" | "s" | "с" => 1,
        "m" | "м" => 60,
        "h" | "ч" => 3600,
        "d" | "д" => 86_400,
        "w" | "н" => 604_800,
        _ => return None,
    };
    let total = n.checked_mul(mul)?;
    (1..=1_209_600).contains(&total).then_some(total as u32)
}

fn login(s: Option<&&str>) -> Result<String, String> {
    let l = s.map(|x| x.trim_start_matches('@').to_lowercase()).unwrap_or_default();
    if l.is_empty() {
        Err("нужен ник".into())
    } else {
        Ok(l)
    }
}

/// Раскрыть свою команду, если ввод с неё начинается.
pub fn apply_custom(input: &str, commands: &[CustomCommand], vars: &Vars) -> Option<String> {
    let mut words = input.split_whitespace();
    let first = words.next()?;
    let cmd = commands.iter().find(|c| c.enabled && c.trigger.eq_ignore_ascii_case(first))?;
    let v = Vars { args: Some(words.map(String::from).collect()), ..vars.clone() };
    Some(expand(&cmd.text, &v))
}

/// Разобрать ввод (после своих команд) в действие.
pub fn parse(input: &str, vars: &Vars, custom: &[CustomCommand]) -> Result<Action, String> {
    let text = input.trim();
    if !text.starts_with('/') {
        return Ok(Action::Say(text.to_string()));
    }
    // «//текст» — отправить текст, начинающийся с «/», как есть
    if let Some(rest) = text.strip_prefix("//") {
        return Ok(Action::Say(format!("/{rest}")));
    }
    let parts: Vec<&str> = text.split_whitespace().collect();
    let cmd = parts[0].to_lowercase();
    let rest = text[parts[0].len()..].trim();
    Ok(match cmd.as_str() {
        "/me" => {
            if rest.is_empty() {
                return Err("/me: нужен текст".into());
            }
            Action::Say(format!("\u{1}ACTION {rest}\u{1}"))
        }
        "/timeout" | "/to" => {
            let l = login(parts.get(1))?;
            let seconds = match parts.get(2) {
                Some(d) => parse_duration(d).ok_or(format!("не понял время «{d}»: 600, 30s, 10m, 1h, 1d, 1w (до 2 недель)"))?,
                None => 600,
            };
            Action::Timeout { login: l, seconds }
        }
        "/untimeout" | "/unban" => Action::Unban(login(parts.get(1))?),
        "/ban" => Action::Ban(login(parts.get(1))?),
        "/join" => Action::Join(login(parts.get(1)).map_err(|_| "/join: нужен канал".to_string())?),
        "/part" => Action::Part(parts.get(1).map(|c| c.trim_start_matches('#').to_lowercase()).unwrap_or_else(|| vars.channel.clone())),
        "/uptime" => Action::Note(match vars.started_at {
            Some(_) => format!("{} в эфире {}", vars.channel, expand("{uptime}", vars)),
            None => format!("{} не в эфире", vars.channel),
        }),
        "/help" => {
            let mut lines: Vec<String> = BUILTIN.iter().map(|(c, a, d)| format!("{c} {a} — {d}").replace("  ", " ")).collect();
            lines.extend(custom.iter().filter(|c| c.enabled).map(|c| format!("{} — своя команда", c.trigger)));
            Action::Note(lines.join("\n"))
        }
        _ => return Err(format!("неизвестная команда {cmd}. /help — список")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v() -> Vars {
        Vars { channel: "alpha".into(), me: "bobr".into(), ..Default::default() }
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("600"), Some(600));
        assert_eq!(parse_duration("10m"), Some(600));
        assert_eq!(parse_duration("1ч"), Some(3600));
        assert_eq!(parse_duration("3w"), None);
        assert_eq!(parse_duration("0"), None);
        assert_eq!(parse_duration("x"), None);
    }

    #[test]
    fn builtins() {
        assert_eq!(parse("привет", &v(), &[]), Ok(Action::Say("привет".into())));
        assert_eq!(parse("/me машет", &v(), &[]), Ok(Action::Say("\u{1}ACTION машет\u{1}".into())));
        assert_eq!(parse("/timeout @Troll 1h", &v(), &[]), Ok(Action::Timeout { login: "troll".into(), seconds: 3600 }));
        assert_eq!(parse("/timeout troll", &v(), &[]), Ok(Action::Timeout { login: "troll".into(), seconds: 600 }));
        assert_eq!(parse("/ban", &v(), &[]), Err("нужен ник".into()));
        assert_eq!(parse("/part", &v(), &[]), Ok(Action::Part("alpha".into())));
        assert_eq!(parse("//shrug", &v(), &[]), Ok(Action::Say("/shrug".into())));
        assert!(parse("/что", &v(), &[]).unwrap_err().contains("неизвестная"));
        assert!(matches!(parse("/help", &v(), &[]), Ok(Action::Note(s)) if s.contains("/timeout")));
    }

    #[test]
    fn custom_commands() {
        let cmds = vec![
            CustomCommand { trigger: "/hi".into(), text: "привет, {1}! я {me} в {channel}".into(), enabled: true },
            CustomCommand { trigger: "/off".into(), text: "x".into(), enabled: false },
            CustomCommand { trigger: "/t".into(), text: "/timeout {1} 10m".into(), enabled: true },
        ];
        assert_eq!(apply_custom("/HI Bob", &cmds, &v()).as_deref(), Some("привет, Bob! я bobr в alpha"));
        assert_eq!(apply_custom("/off", &cmds, &v()), None);
        assert_eq!(apply_custom("обычный текст", &cmds, &v()), None);
        let expanded = apply_custom("/t troll", &cmds, &v()).unwrap();
        assert_eq!(parse(&expanded, &v(), &cmds), Ok(Action::Timeout { login: "troll".into(), seconds: 600 }));
    }
}
