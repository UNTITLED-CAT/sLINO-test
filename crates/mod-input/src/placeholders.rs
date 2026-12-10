//! Плейсхолдеры в тексте: `{channel}`, `{me}`, `{time}`, `{1}`, `{1+}`, `{random:а|б}`…
//!
//! Незнакомое имя остаётся как есть (чтобы «{что-то}» в обычном сообщении не пропадало).
//! `{{` и `}}` — просто скобки.

/// Значения для подстановки.
#[derive(Debug, Clone, Default)]
pub struct Vars {
    pub channel: String,
    pub me: String,
    pub title: Option<String>,
    pub game: Option<String>,
    pub viewers: Option<u64>,
    /// мс с эпохи
    pub started_at: Option<i64>,
    /// сейчас, мс с эпохи (для {uptime}); 0 — взять часы
    pub now_ms: i64,
    /// слова после команды; None — обычное сообщение (тогда {1} не трогаем)
    pub args: Option<Vec<String>>,
}

/// Список для подсказки в интерфейсе: (плейсхолдер, что значит).
pub const KNOWN: &[(&str, &str)] = &[
    ("{1} {2} …", "слово после команды"),
    ("{1+}", "все слова, начиная с первого"),
    ("{channel}", "канал"),
    ("{me}", "свой ник"),
    ("{time}", "время ЧЧ:ММ"),
    ("{date}", "дата ДД.ММ.ГГГГ"),
    ("{title}", "название стрима"),
    ("{game}", "категория стрима"),
    ("{viewers}", "зрителей"),
    ("{uptime}", "сколько идёт стрим"),
    ("{random:а|б|в}", "случайный вариант"),
];

pub fn uptime(started_at: i64, now_ms: i64) -> String {
    let s = ((now_ms - started_at) / 1000).max(0);
    let (h, m) = (s / 3600, s / 60 % 60);
    if h > 0 {
        format!("{h} ч {m} мин")
    } else {
        format!("{m} мин")
    }
}

fn value(name: &str, v: &Vars, seed: &mut u64) -> Option<String> {
    let now = || chrono::Local::now();
    if let Some(args) = &v.args {
        if let Some(n) = name.strip_suffix('+') {
            if let Ok(i) = n.parse::<usize>() {
                return Some(args.iter().skip(i.saturating_sub(1)).cloned().collect::<Vec<_>>().join(" "));
            }
        }
        if let Ok(i) = name.parse::<usize>() {
            return Some(if i == 0 { String::new() } else { args.get(i - 1).cloned().unwrap_or_default() });
        }
    }
    if let Some(list) = name.strip_prefix("random:") {
        let opts: Vec<&str> = list.split('|').collect();
        // xorshift: детерминированность не нужна, но без зависимостей
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        return Some(opts[(*seed % opts.len() as u64) as usize].trim().to_string());
    }
    Some(match name {
        "channel" => v.channel.clone(),
        "me" => v.me.clone(),
        "time" => now().format("%H:%M").to_string(),
        "date" => now().format("%d.%m.%Y").to_string(),
        "title" => v.title.clone().unwrap_or_default(),
        "game" => v.game.clone().unwrap_or_default(),
        "viewers" => v.viewers.map(|x| x.to_string()).unwrap_or_default(),
        "uptime" => match v.started_at {
            Some(t) => uptime(t, if v.now_ms > 0 { v.now_ms } else { now().timestamp_millis() }),
            None => "не в эфире".into(),
        },
        _ => return None,
    })
}

/// Подставить значения. Незнакомые `{…}` остаются как были.
pub fn expand(text: &str, v: &Vars) -> String {
    let mut seed = (chrono::Local::now().timestamp_nanos_opt().unwrap_or(1) as u64) | 1;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if tail.starts_with('}') {
            out.push('}');
            rest = &tail[1..];
            continue;
        }
        match tail[1..].find('}') {
            Some(end) => {
                let name = &tail[1..1 + end];
                match (!name.contains('{')).then(|| value(name.trim(), v, &mut seed)).flatten() {
                    Some(val) => out.push_str(&val),
                    None => out.push_str(&tail[..end + 2]),
                }
                rest = &tail[end + 2..];
            }
            None => {
                out.push_str(tail);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(args: Option<&[&str]>) -> Vars {
        Vars {
            channel: "forsen".into(),
            me: "bobr".into(),
            title: Some("стрим".into()),
            started_at: Some(0),
            now_ms: 3_660_000,
            args: args.map(|a| a.iter().map(|s| s.to_string()).collect()),
            ..Default::default()
        }
    }

    #[test]
    fn expands_known_and_keeps_unknown() {
        let v = vars(None);
        assert_eq!(expand("привет из {channel} от {me}", &v), "привет из forsen от bobr");
        assert_eq!(expand("{неизвестно} и {1}", &v), "{неизвестно} и {1}", "без команды номера не трогаем");
        assert_eq!(expand("{{channel}} {uptime}", &v), "{channel} 1 ч 1 мин");
        assert_eq!(expand("скобка { без конца", &v), "скобка { без конца");
        assert_eq!(expand("{title}!", &v), "стрим!");
    }

    #[test]
    fn command_args() {
        let v = vars(Some(&["a", "b", "c"]));
        assert_eq!(expand("{1}-{2}-{4}|{2+}|{1+}", &v), "a-b-|b c|a b c");
        let r = expand("{random:x|y}", &v);
        assert!(r == "x" || r == "y");
    }
}
