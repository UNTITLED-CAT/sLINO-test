//! Разбор команд консоли. Чистые функции: тестируются без ядра.

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Help,
    Login,
    LoginString(String),
    LoginImport(Option<String>),
    UseAccount(String),
    RemoveAccount(String),
    /// Анонимный режим вкл/выкл (привязка аккаунта сохраняется — как в окне).
    Anon,
    /// Снять аккаунт с профиля.
    DropAccount,
    Accounts,
    Join(Vec<String>),
    Part(Option<String>),
    Switch(String),
    Next,
    Prev,
    List,
    History(usize),
    ProfileList,
    ProfileNew(String),
    ProfileUse(String),
    ProfileDel(String),
    HlList,
    HlAdd { pattern: String, color: String, alert: bool, sound: bool },
    HlDel(usize),
    IgnoreList,
    IgnoreUser(String),
    UnignoreUser(String),
    IgnorePhrase(String),
    UnignorePhrase(String),
    Color(String, Option<String>),
    Settings,
    Set(String, String),
    Inspect(Option<String>),
    Open,
    Quit,
    Send(String),
    Empty,
    Error(String),
}

pub const HELP: &str = "\
Чаты:      /join <канал…>  /part [канал]  /c <канал|номер>  /n  /p  /list  /history [n]
Вход:      /login  /login import [путь к settings.json]  /account <логин>  /account del <логин>
           /account none — снять аккаунт  /anon — анонимный режим вкл/выкл  /accounts  /open
Профили:   /profile [list]  /profile new <имя>  /profile use <имя>  /profile del <имя>
Хайлайты:  /hl list  /hl add <фраза> <#цвет> [alert] [sound]  /hl del <номер>
Игноры:    /ignore list  /ignore user <логин>  /ignore phrase <текст>  /unignore user|phrase <…>
Цвета:     /color <логин> <#rrggbb|reset>
Настройки: /set  /set <ключ> <значение>
Проверка:  /inspect [файл]  — отчёт о связях модулей и времени шагов
Прочее:    /help  /quit   Текст без «/» уходит в активный чат; «//текст» отправляет «/текст».
Команды чата: /me /timeout /ban /unban /uptime и свои команды профиля — как в окне.";

fn is_hex_color(s: &str) -> bool {
    let h = s.trim_start_matches('#');
    s.starts_with('#') && matches!(h.len(), 3 | 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn parse(line: &str) -> Cmd {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.trim().is_empty() {
        return Cmd::Empty;
    }
    if line.starts_with("username=") {
        return Cmd::LoginString(line.trim().to_string());
    }
    if line.starts_with("//") {
        return Cmd::Send(line.to_string()); // модуль input отправит «/текст» как есть
    }
    let Some(cmdline) = line.strip_prefix('/') else {
        return Cmd::Send(line.to_string());
    };
    let mut words = cmdline.split_whitespace();
    let head = words.next().unwrap_or("").to_lowercase();
    let args: Vec<&str> = words.collect();
    let rest_from = |n: usize| args.iter().skip(n).cloned().collect::<Vec<_>>().join(" ");
    let need = |n: usize, usage: &str| {
        if args.len() < n {
            Some(Cmd::Error(format!("использование: {usage}")))
        } else {
            None
        }
    };
    match head.as_str() {
        "help" | "h" | "?" => Cmd::Help,
        "quit" | "q" | "exit" => Cmd::Quit,
        "login" => match args.first().copied() {
            None => Cmd::Login,
            Some("import") => Cmd::LoginImport(args.get(1).map(|_| rest_from(1))),
            Some(s) if s.starts_with("username=") => Cmd::LoginString(rest_from(0)),
            Some(_) => Cmd::Error("использование: /login или /login import [путь]".into()),
        },
        "account" => match (args.first().copied(), args.get(1)) {
            (Some("del" | "remove" | "rm"), Some(l)) => Cmd::RemoveAccount(l.trim_start_matches('@').to_lowercase()),
            (Some("del" | "remove" | "rm"), None) => Cmd::Error("использование: /account del <логин>".into()),
            (Some("none" | "-"), None) => Cmd::DropAccount,
            (Some(l), None) => Cmd::UseAccount(l.trim_start_matches('@').to_lowercase()),
            _ => Cmd::Error("использование: /account <логин> или /account del <логин>".into()),
        },
        "anon" | "logout" => Cmd::Anon,
        "accounts" => Cmd::Accounts,
        "open" => Cmd::Open,
        "join" => need(1, "/join <канал…>").unwrap_or_else(|| Cmd::Join(args.iter().map(|s| s.to_string()).collect())),
        "part" | "leave" => Cmd::Part(args.first().map(|s| s.to_string())),
        "c" | "switch" | "chan" => need(1, "/c <канал|номер>").unwrap_or_else(|| Cmd::Switch(args[0].to_string())),
        "n" | "next" => Cmd::Next,
        "p" | "prev" => Cmd::Prev,
        "list" | "ls" => Cmd::List,
        "history" => Cmd::History(args.first().and_then(|n| n.parse().ok()).unwrap_or(20)),
        "profile" | "profiles" => match (args.first().copied(), args.get(1)) {
            (None | Some("list"), _) => Cmd::ProfileList,
            (Some("new"), Some(n)) => Cmd::ProfileNew(n.to_string()),
            (Some("use"), Some(n)) => Cmd::ProfileUse(n.to_string()),
            (Some("del"), Some(n)) => Cmd::ProfileDel(n.to_string()),
            _ => Cmd::Error("использование: /profile [list] | new <имя> | use <имя> | del <имя>".into()),
        },
        "hl" | "highlight" => match args.first().copied() {
            None | Some("list") => Cmd::HlList,
            Some("del") => match args.get(1).and_then(|n| n.parse::<usize>().ok()) {
                Some(n) if n >= 1 => Cmd::HlDel(n),
                _ => Cmd::Error("использование: /hl del <номер из /hl list>".into()),
            },
            Some("add") => {
                let a = &args[1..];
                let Some(ci) = a.iter().position(|w| is_hex_color(w)) else {
                    return Cmd::Error("использование: /hl add <фраза> <#цвет> [alert] [sound]".into());
                };
                if ci == 0 {
                    return Cmd::Error("нужна фраза перед цветом".into());
                }
                let flags = &a[ci + 1..];
                Cmd::HlAdd { pattern: a[..ci].join(" "), color: a[ci].to_lowercase(), alert: flags.contains(&"alert"), sound: flags.contains(&"sound") }
            }
            _ => Cmd::Error("использование: /hl list | add | del".into()),
        },
        "ignore" => match args.first().copied() {
            None | Some("list") => Cmd::IgnoreList,
            Some("user") if args.len() > 1 => Cmd::IgnoreUser(args[1].trim_start_matches('@').to_lowercase()),
            Some("phrase") if args.len() > 1 => Cmd::IgnorePhrase(rest_from(1)),
            _ => Cmd::Error("использование: /ignore list | user <логин> | phrase <текст>".into()),
        },
        "unignore" => match args.first().copied() {
            Some("user") if args.len() > 1 => Cmd::UnignoreUser(args[1].trim_start_matches('@').to_lowercase()),
            Some("phrase") if args.len() > 1 => Cmd::UnignorePhrase(rest_from(1)),
            _ => Cmd::Error("использование: /unignore user <логин> | phrase <текст>".into()),
        },
        "color" => match (args.first(), args.get(1)) {
            (Some(u), Some(&"reset")) => Cmd::Color(u.trim_start_matches('@').to_lowercase(), None),
            (Some(u), Some(c)) if is_hex_color(c) => Cmd::Color(u.trim_start_matches('@').to_lowercase(), Some(c.to_lowercase())),
            _ => Cmd::Error("использование: /color <логин> <#rrggbb|reset>".into()),
        },
        "set" | "settings" => match args.len() {
            0 => Cmd::Settings,
            1 => Cmd::Error("использование: /set <ключ> <значение>".into()),
            _ => Cmd::Set(args[0].to_string(), rest_from(1)),
        },
        "inspect" => Cmd::Inspect(args.first().map(|_| rest_from(0))),
        // остальное (/me, /timeout, /ban, свои команды профиля…) разбирает модуль input ядра
        _ => Cmd::Send(line.trim().to_string()),
    }
}

/// Выбор канала по имени или номеру (с 1) из списка профиля.
pub fn resolve_channel(channels: &[String], arg: &str) -> Option<String> {
    if let Ok(n) = arg.parse::<usize>() {
        return channels.get(n.checked_sub(1)?).cloned();
    }
    let a = mod_user::normalize_channel(arg);
    channels.iter().find(|c| **c == a).cloned().or_else(|| channels.iter().find(|c| c.starts_with(&a)).cloned())
}

/// Соседний канал по кругу.
pub fn neighbour(channels: &[String], current: Option<&str>, step: isize) -> Option<String> {
    if channels.is_empty() {
        return None;
    }
    let i = current.and_then(|c| channels.iter().position(|x| x == c)).unwrap_or(0) as isize;
    let n = channels.len() as isize;
    Some(channels[((i + step) % n + n) as usize % channels.len()].clone())
}
