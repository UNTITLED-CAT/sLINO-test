//! Модуль «cli-bridge»: второй мост интерфейса (первый будет Tauri). Читает поток "chat",
//! показывает активный чат, считает непрочитанное в фоновых, выполняет команды.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use core_api::emotes::EmoteSetLoaded;
use core_api::{BoxFuture, Ctx, Envelope, Module, StreamSubscriber};
use mod_chat_pipeline::model::{ChatItem, ChatMessage, MessageKind};
use mod_chat_pipeline::ChatHistory;
use mod_twitch_irc::conn::{ConnKind, ConnState};
use mod_twitch_irc::ConnectionChanged;
use mod_user::{Account, AddLoginString, ImportLeafyrino, RemoveAccount, LOGIN_URL};
use mod_user::{CreateProfile, DeleteProfile, Edit, EditProfile, HighlightRule, ListProfiles, Profile, ProfileSwitched, UseProfile};
use mod_user::{SetSetting, Settings};
use tokio::sync::{mpsc, oneshot};

use crate::commands::{self, Cmd};
use crate::render::{self, Style, GREY, RESET};

core_api::module! {
    static MANIFEST = {
        name: "cli-bridge",
        depends_on: ["user", "twitch-irc", "chat-pipeline"],
        emits: [],
        listens: ["irc.connection", "profiles.switched", "emotes.set", "accounts.invalid"],
        serves: [],
        calls: [
            "settings.set", "accounts.add_login_string", "accounts.import_leafyrino", "accounts.remove",
            "profiles.list", "profiles.create", "profiles.use", "profiles.delete", "profiles.edit",
            "irc.send", "chat.history", "input.submit", "profiles.set_anonymous"
        ],
        reads: ["settings", "profiles.active", "accounts.list"],
        writes: [],
        streams: ["chat"],
    }
}

/// Куда печатать: строка для человека (`note`) или результат (`out`).
pub trait Printer: Send + Sync + 'static {
    fn out(&self, line: &str);
    fn note(&self, line: &str);
}

pub struct StdPrinter {
    pub json: bool,
}
impl Printer for StdPrinter {
    fn out(&self, line: &str) {
        println!("{line}");
    }
    fn note(&self, line: &str) {
        if self.json {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    Login,
}

pub struct Options {
    pub json: bool,
    /// None — брать из настроек; Some(false) — выключено флагом.
    pub color: Option<bool>,
    pub links: Option<bool>,
    /// Открывать ли экран входа при старте без аккаунта.
    pub login_screen: bool,
}

pub struct CliBridge {
    pub input: mpsc::UnboundedReceiver<String>,
    pub printer: Arc<dyn Printer>,
    pub opts: Options,
    pub quit: Option<oneshot::Sender<()>>,
    pub clipboard: Arc<dyn Clipboard>,
}

/// Буфер обмена (на Windows — arboard; в тестах — подставной).
pub trait Clipboard: Send + Sync + 'static {
    fn take_text(&self) -> Result<String, String>;
}

pub struct SystemClipboard;
impl Clipboard for SystemClipboard {
    #[cfg(windows)]
    fn take_text(&self) -> Result<String, String> {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        let text = cb.get_text().map_err(|e| format!("в буфере нет текста ({e})"))?;
        if text.trim_start().starts_with("username=") {
            // Токен не должен оставаться в буфере.
            let _ = cb.set_text(String::new());
        }
        Ok(text)
    }
    #[cfg(not(windows))]
    fn take_text(&self) -> Result<String, String> {
        Err("буфер обмена здесь недоступен: вставьте строку вручную".into())
    }
}

struct St {
    printer: Arc<dyn Printer>,
    opts: Options,
    mode: Mode,
    unread: HashMap<String, (u32, u32)>,
    clipboard: Arc<dyn Clipboard>,
    quit: Option<oneshot::Sender<()>>,
}

fn osc8(style: &Style, url: &str, text: &str) -> String {
    if style.links {
        format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\")
    } else {
        text.to_string()
    }
}

impl St {
    fn style(&self, ctx: &Ctx) -> (Style, Arc<Settings>) {
        let s = ctx.read::<Settings>(mod_user::keys::SETTINGS).unwrap_or_default();
        let color = self.opts.color.unwrap_or(s.colors) && !self.opts.json;
        let links = self.opts.links.unwrap_or(s.links) && !self.opts.json;
        (Style { color, links, timestamps: s.timestamps, badges: s.badges }, s)
    }

    fn note(&self, ctx: &Ctx, text: &str) {
        let (st, _) = self.style(ctx);
        if st.color {
            let (r, g, b) = GREY;
            self.printer.note(&format!("\x1b[38;2;{r};{g};{b}m{text}{RESET}"));
        } else {
            self.printer.note(text);
        }
    }

    fn warn(&self, ctx: &Ctx, text: &str) {
        let (st, _) = self.style(ctx);
        if st.color {
            self.printer.note(&format!("\x1b[38;2;255;170;0m⚠ {text}{RESET}"));
        } else {
            self.printer.note(&format!("⚠ {text}"));
        }
    }

    fn profile(&self, ctx: &Ctx) -> Arc<Profile> {
        ctx.read::<Profile>(mod_user::keys::PROFILE).unwrap_or_default()
    }

    fn accounts(&self, ctx: &Ctx) -> Arc<Vec<Account>> {
        ctx.read::<Vec<Account>>(mod_user::keys::ACCOUNTS).unwrap_or_default()
    }

    fn account_label(&self, ctx: &Ctx, p: &Profile) -> String {
        match &p.account {
            None => "аноним (только чтение)".into(),
            Some(id) => self.accounts(ctx).iter().find(|a| &a.user_id == id).map(|a| a.login.clone()).unwrap_or_else(|| format!("аккаунт {id} (нет в списке)")),
        }
    }

    fn print_message(&self, ctx: &Ctx, m: &ChatMessage) {
        let (st, s) = self.style(ctx);
        self.printer.out(&render::render(m, &st, &s.timestamp_format));
    }

    fn show_login_screen(&mut self, ctx: &Ctx) {
        let (st, _) = self.style(ctx);
        let link = osc8(&st, LOGIN_URL, LOGIN_URL);
        let lines = [
            "╭─ Вход не выполнен ─────────────────────────────────────────".to_string(),
            "│ Сейчас чат работает только на чтение (анонимно).".into(),
            format!("│ 1. Откройте {link}  (или введите /open)"),
            "│ 2. Войдите через Twitch и нажмите «Copy»: в буфер попадёт строка входа.".into(),
            "│ 3. Вернитесь сюда и нажмите Enter — строка будет взята из буфера,".into(),
            "│    а буфер очищен. Можно и вставить строку вручную.".into(),
            "│ Ещё: /login import — взять аккаунты из Leafyrino; /skip — остаться анонимом.".into(),
            "╰────────────────────────────────────────────────────────────".into(),
        ];
        for l in lines {
            self.printer.note(&l);
        }
        self.mode = Mode::Login;
    }

    fn show_channel(&mut self, ctx: &Ctx, ch: &str, history: Vec<Arc<ChatMessage>>) {
        self.unread.remove(ch);
        let (st, _) = self.style(ctx);
        let url = format!("https://twitch.tv/{ch}");
        self.note(ctx, &format!("──── #{} ────", osc8(&st, &url, ch)));
        for m in history {
            self.print_message(ctx, &m);
        }
    }

    async fn switch_to(&mut self, ctx: &Ctx, ch: String) {
        match ctx.call(EditProfile(Edit::SetActiveChannel(ch.clone()))).await {
            Ok(Ok(_)) => {
                let hist = ctx.call(ChatHistory { channel: ch.clone(), limit: 20 }).await.unwrap_or_default();
                self.show_channel(ctx, &ch, hist);
            }
            Ok(Err(e)) => self.warn(ctx, &e),
            Err(e) => self.warn(ctx, &e.to_string()),
        }
    }

    async fn edit(&mut self, ctx: &Ctx, e: Edit, ok: &str) -> Option<Profile> {
        match ctx.call(EditProfile(e)).await {
            Ok(Ok(p)) => {
                if !ok.is_empty() {
                    self.note(ctx, ok);
                }
                Some(p)
            }
            Ok(Err(e)) => {
                self.warn(ctx, &e);
                None
            }
            Err(e) => {
                self.warn(ctx, &e.to_string());
                None
            }
        }
    }

    async fn login_with(&mut self, ctx: &Ctx, s: String) {
        self.note(ctx, "Проверяю строку входа…");
        match ctx.call(AddLoginString(s)).await {
            Ok(Ok(acc)) => {
                self.mode = Mode::Normal;
                if self.edit(ctx, Edit::SetAccount(Some(acc.user_id.clone())), "").await.is_some() {
                    self.note(ctx, &format!("Вход выполнен: {}. Токен сохранён в хранилище системы.", acc.login));
                }
            }
            Ok(Err(e)) => self.warn(ctx, &format!("вход не удался: {e}")),
            Err(e) => self.warn(ctx, &e.to_string()),
        }
    }

    fn unread_line(&self) -> Option<String> {
        let mut v: Vec<_> = self.unread.iter().filter(|(_, (n, _))| *n > 0).collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(|a, b| a.0.cmp(b.0));
        Some(v.iter().map(|(c, (n, m))| if *m > 0 { format!("#{c} {n} (@{m})") } else { format!("#{c} {n}") }).collect::<Vec<_>>().join(", "))
    }

    async fn command(&mut self, ctx: &Ctx, line: String) {
        if self.mode == Mode::Login {
            let t = line.trim();
            if t.is_empty() {
                match self.clipboard.take_text() {
                    Ok(s) if s.trim_start().starts_with("username=") => return self.login_with(ctx, s.trim().to_string()).await,
                    Ok(_) => return self.warn(ctx, "в буфере не строка входа. Нажмите «Copy» на странице входа и снова Enter"),
                    Err(e) => return self.warn(ctx, &e),
                }
            }
            if t == "/skip" || t == "skip" {
                self.mode = Mode::Normal;
                return self.note(ctx, "Остаёмся анонимом. /login — вернуться к входу.");
            }
            if !t.starts_with('/') && !t.starts_with("username=") {
                return self.warn(ctx, "это не строка входа (она начинается с username=). /skip — пропустить вход");
            }
        }
        let profile = self.profile(ctx);
        match commands::parse(&line) {
            Cmd::Empty => {}
            Cmd::Help => self.printer.note(commands::HELP),
            Cmd::Error(e) => self.warn(ctx, &e),
            Cmd::Quit => {
                if let Some(q) = self.quit.take() {
                    let _ = q.send(());
                }
            }
            Cmd::Login => self.show_login_screen(ctx),
            Cmd::LoginString(s) => self.login_with(ctx, s).await,
            Cmd::LoginImport(path) => match ctx.call(ImportLeafyrino(path.map(PathBuf::from))).await {
                Ok(Ok(list)) if !list.is_empty() => {
                    self.mode = Mode::Normal;
                    let names: Vec<_> = list.iter().map(|a| a.login.clone()).collect();
                    self.note(ctx, &format!("Импортировано из Leafyrino: {}", names.join(", ")));
                    if profile.account.is_none() {
                        let first = list[0].clone();
                        self.edit(
                            ctx,
                            Edit::SetAccount(Some(first.user_id)),
                            &format!("Профиль «{}» теперь от имени {}. Другой: /account <логин>", profile.name, first.login),
                        )
                        .await;
                    }
                }
                Ok(Ok(_)) => self.warn(ctx, "в settings.json Leafyrino не нашлось рабочих аккаунтов"),
                Ok(Err(e)) => self.warn(ctx, &e),
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::UseAccount(login) => match self.accounts(ctx).iter().find(|a| a.login == login).cloned() {
                Some(a) => {
                    self.edit(ctx, Edit::SetAccount(Some(a.user_id)), &format!("Профиль «{}» теперь от имени {}", profile.name, a.login)).await;
                }
                None => self.warn(ctx, &format!("нет аккаунта {login}. /accounts — список, /login — добавить")),
            },
            Cmd::RemoveAccount(login) => match ctx.call(RemoveAccount(login.clone())).await {
                Ok(Some(removed)) => {
                    let (acc, detached) = (removed.account, removed.detached_profiles);
                    let tail = if detached.is_empty() {
                        String::new()
                    } else {
                        format!(" Профили без аккаунта (читают анонимно): {}.", detached.join(", "))
                    };
                    self.note(ctx, &format!("Аккаунт {} удалён, токен стёрт из хранилища.{tail}", acc.login));
                }
                Ok(None) => self.warn(ctx, &format!("нет аккаунта {login}. /accounts — список")),
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::Anon => {
                // как в окне: анонимный режим не снимает привязку аккаунта
                if profile.account.is_none() {
                    return self.warn(ctx, "у профиля нет аккаунта: чат и так только для чтения. /login — войти");
                }
                let on = !profile.anonymous;
                match ctx.call(mod_user::SetAnonymous { profile: profile.name.clone(), on }).await {
                    Ok(Ok(())) => self.note(ctx, if on { "Анонимный режим: только чтение, аккаунт остаётся привязан. /anon — выключить" } else { "Анонимный режим выключен" }),
                    Ok(Err(e)) => self.warn(ctx, &e),
                    Err(e) => self.warn(ctx, &e.to_string()),
                }
            }
            Cmd::DropAccount => {
                self.edit(ctx, Edit::SetAccount(None), "Аккаунт снят: профиль читает чат анонимно. Каналы и настройки профиля сохранены.").await;
            }
            Cmd::Accounts => {
                let list = self.accounts(ctx);
                if list.is_empty() {
                    self.note(ctx, "Аккаунтов нет. /login — войти, /login import — взять из Leafyrino");
                }
                for a in list.iter() {
                    let mark = if profile.account.as_deref() == Some(a.user_id.as_str()) { "●" } else { " " };
                    self.note(ctx, &format!("{mark} {} (id {})", a.login, a.user_id));
                }
            }
            Cmd::Open => match open_url(LOGIN_URL) {
                Ok(()) => self.note(ctx, "Страница входа открыта в браузере."),
                Err(e) => self.warn(ctx, &format!("не удалось открыть браузер: {e}. Ссылка: {LOGIN_URL}")),
            },
            Cmd::Join(chs) => {
                let mut last = None;
                for c in chs {
                    if self.edit(ctx, Edit::Join(c.clone()), "").await.is_some() {
                        last = Some(mod_user::normalize_channel(&c));
                    }
                }
                if let Some(c) = last {
                    let hist = ctx.call(ChatHistory { channel: c.clone(), limit: 20 }).await.unwrap_or_default();
                    self.show_channel(ctx, &c, hist);
                }
            }
            Cmd::Part(c) => {
                let Some(c) = c.map(|c| mod_user::normalize_channel(&c)).or(profile.active_channel.clone()) else {
                    return self.warn(ctx, "нет активного канала");
                };
                if let Some(p) = self.edit(ctx, Edit::Part(c.clone()), &format!("Вышли из #{c}")).await {
                    self.unread.remove(&c);
                    if let Some(a) = p.active_channel.clone() {
                        if profile.active_channel.as_deref() == Some(c.as_str()) {
                            let hist = ctx.call(ChatHistory { channel: a.clone(), limit: 20 }).await.unwrap_or_default();
                            self.show_channel(ctx, &a, hist);
                        }
                    }
                }
            }
            Cmd::Switch(arg) => match commands::resolve_channel(&profile.channels, &arg) {
                Some(c) => self.switch_to(ctx, c).await,
                None => self.warn(ctx, &format!("нет канала «{arg}» в профиле. /list — список, /join — добавить")),
            },
            Cmd::Next | Cmd::Prev => {
                let step = if matches!(commands::parse(&line), Cmd::Next) { 1 } else { -1 };
                match commands::neighbour(&profile.channels, profile.active_channel.as_deref(), step) {
                    Some(c) => self.switch_to(ctx, c).await,
                    None => self.warn(ctx, "в профиле нет каналов. /join <канал>"),
                }
            }
            Cmd::List => {
                if profile.channels.is_empty() {
                    self.note(ctx, "Каналов нет. /join <канал>");
                }
                for (i, c) in profile.channels.iter().enumerate() {
                    let mark = if profile.active_channel.as_deref() == Some(c.as_str()) { "●" } else { " " };
                    let (n, m) = self.unread.get(c).copied().unwrap_or_default();
                    let extra = match (n, m) {
                        (0, _) => String::new(),
                        (n, 0) => format!("  непрочитано: {n}"),
                        (n, m) => format!("  непрочитано: {n}, упоминаний: {m}"),
                    };
                    self.note(ctx, &format!("{mark} {}. #{c}{extra}", i + 1));
                }
            }
            Cmd::History(n) => match profile.active_channel.clone() {
                Some(c) => {
                    let hist = ctx.call(ChatHistory { channel: c.clone(), limit: n }).await.unwrap_or_default();
                    self.show_channel(ctx, &c, hist);
                }
                None => self.warn(ctx, "нет активного канала"),
            },
            Cmd::ProfileList => match ctx.call(ListProfiles).await {
                Ok(all) => {
                    for p in all {
                        let mark = if p.name == profile.name { "●" } else { " " };
                        self.note(ctx, &format!("{mark} {}", p.name));
                    }
                    self.note(ctx, &format!("Активный: {} — {}, каналов: {}", profile.name, self.account_label(ctx, &profile), profile.channels.len()));
                }
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::ProfileNew(n) => match ctx.call(CreateProfile(n.clone())).await {
                Ok(Ok(())) => self.note(ctx, &format!("Профиль «{n}» создан с базовыми настройками. /profile use {n} — переключиться")),
                Ok(Err(e)) => self.warn(ctx, &e),
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::ProfileUse(n) => match ctx.call(UseProfile(n)).await {
                Ok(Ok(_)) => {} // покажем по событию profiles.switched
                Ok(Err(e)) => self.warn(ctx, &e),
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::ProfileDel(n) => match ctx.call(DeleteProfile(n.clone())).await {
                Ok(Ok(())) => self.note(ctx, &format!("Профиль «{n}» удалён")),
                Ok(Err(e)) => self.warn(ctx, &e),
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::HlList => {
                if profile.highlights.is_empty() {
                    self.note(ctx, "Хайлайтов нет. /hl add <фраза> <#цвет> [alert] [sound]");
                }
                let (st, _) = self.style(ctx);
                for (i, h) in profile.highlights.iter().enumerate() {
                    let sw = match (st.color, mod_chat_pipeline::colors::parse_hex(&h.color)) {
                        (true, Some((r, g, b, _))) => format!("\x1b[38;2;{r};{g};{b}m▌{RESET}"),
                        _ => "▌".into(),
                    };
                    let flags = [(h.alert, "alert"), (h.sound, "sound")].iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(" ");
                    self.printer.note(&format!("{}. {sw} «{}» {} {flags}", i + 1, h.pattern, h.color));
                }
            }
            Cmd::HlAdd { pattern, color, alert, sound } => {
                self.edit(
                    ctx,
                    Edit::AddHighlight(HighlightRule { alert, sound, ..HighlightRule::word(&pattern, &color) }),
                    &format!("Хайлайт «{pattern}» добавлен в профиль «{}»", profile.name),
                )
                .await;
            }
            Cmd::HlDel(n) => {
                self.edit(ctx, Edit::RemoveHighlight(n - 1), &format!("Хайлайт №{n} удалён")).await;
            }
            Cmd::IgnoreList => {
                self.note(ctx, &format!("Пользователи: {}", if profile.ignored_users.is_empty() { "—".into() } else { profile.ignored_users.join(", ") }));
                self.note(
                    ctx,
                    &format!(
                        "Фразы: {}",
                        if profile.ignored_phrases.is_empty() {
                            "—".into()
                        } else {
                            profile.ignored_phrases.iter().map(|p| format!("«{p}»")).collect::<Vec<_>>().join(", ")
                        }
                    ),
                );
            }
            Cmd::IgnoreUser(u) => {
                self.edit(ctx, Edit::IgnoreUser(u.clone()), &format!("Сообщения {u} скрыты")).await;
            }
            Cmd::UnignoreUser(u) => {
                self.edit(ctx, Edit::UnignoreUser(u.clone()), &format!("Сообщения {u} снова видны")).await;
            }
            Cmd::IgnorePhrase(p) => {
                self.edit(ctx, Edit::IgnorePhrase(p.clone()), &format!("Сообщения с «{p}» скрыты")).await;
            }
            Cmd::UnignorePhrase(p) => {
                self.edit(ctx, Edit::UnignorePhrase(p.clone()), &format!("Фраза «{p}» больше не скрывает сообщения")).await;
            }
            Cmd::Color(u, c) => {
                let msg = match &c {
                    Some(c) => format!("Цвет {u}: {c} (для новых сообщений)"),
                    None => format!("Свой цвет {u} снят"),
                };
                self.edit(ctx, Edit::SetUserColor(u, c), &msg).await;
            }
            Cmd::Settings => {
                let (_, s) = self.style(ctx);
                if let Ok(serde_json::Value::Object(m)) = serde_json::to_value(&*s) {
                    for (k, v) in m {
                        self.note(ctx, &format!("{k} = {v}"));
                    }
                }
                self.note(ctx, "Изменить: /set <ключ> <значение>");
            }
            Cmd::Set(key, value) => match ctx.call(SetSetting { key: key.clone(), value }).await {
                Ok(Ok(_)) => self.note(ctx, &format!("Настройка {key} изменена")),
                Ok(Err(e)) => self.warn(ctx, &e),
                Err(e) => self.warn(ctx, &e.to_string()),
            },
            Cmd::Inspect(file) => {
                let report = ctx.kernel().report_json();
                let path = file.map(PathBuf::from).unwrap_or_else(|| ctx.data_dir().join("inspect.json"));
                let _ = std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap_or_default());
                for l in crate::inspect_summary(&report) {
                    self.note(ctx, &l);
                }
                self.note(ctx, &format!("Полный отчёт: {}", path.display()));
            }
            Cmd::Send(text) => {
                let Some(ch) = profile.active_channel.clone() else {
                    return self.warn(ctx, "нет активного канала. /join <канал>");
                };
                // свои команды профиля и плейсхолдеры раскрывает модуль input
                match ctx.call(mod_input::Submit { channel: ch, text, reply_to: None }).await {
                    Ok(Ok(mod_input::Submitted::Sent)) => {}
                    Ok(Ok(mod_input::Submitted::Done { note })) => self.note(ctx, &note),
                    Ok(Ok(mod_input::Submitted::Local { text })) => {
                        for l in text.lines() {
                            self.note(ctx, l);
                        }
                    }
                    Ok(Err(e)) => {
                        if profile.chat_account().is_none() {
                            self.warn(ctx, "вы не вошли: отправка недоступна. /login — войти");
                        } else {
                            self.warn(ctx, &e);
                        }
                    }
                    Err(e) => self.warn(ctx, &e.to_string()),
                }
            }
        }
    }

    fn on_chat(&mut self, ctx: &Ctx, items: &[ChatItem]) {
        let active = self.profile(ctx).active_channel.clone();
        for item in items {
            if self.opts.json {
                self.printer.out(&serde_json::to_string(item).unwrap_or_default());
                continue;
            }
            match item {
                ChatItem::Message(m) => {
                    let is_active =
                        active.as_deref() == Some(m.channel.as_str()) || m.channel.is_empty() || (m.kind == MessageKind::System && m.channel == "*");
                    if is_active {
                        self.print_message(ctx, m);
                    } else {
                        let e = self.unread.entry(m.channel.clone()).or_default();
                        e.0 += 1;
                        if m.flags.mentions_self || m.flags.highlighted {
                            e.1 += 1;
                            let (st, s) = self.style(ctx);
                            self.printer.note(&format!("[#{}] {}", m.channel, render::render(m, &st, &s.timestamp_format)));
                        }
                    }
                }
                ChatItem::Deleted { channel, .. } if active.as_deref() == Some(channel.as_str()) => {
                    self.note(ctx, "✂ модератор удалил сообщение");
                }
                _ => {}
            }
        }
    }

    fn on_event(&mut self, ctx: &Ctx, env: &Envelope) {
        if let Some(c) = env.event::<ConnectionChanged>() {
            let who = c.login.clone().unwrap_or_default();
            match (c.kind, &c.state) {
                (_, ConnState::Connecting) | (_, ConnState::Closed) => {}
                (ConnKind::Read, ConnState::Connected) => self.note(ctx, "● Чтение чата: подключено"),
                (ConnKind::Write, ConnState::Connected) => self.note(ctx, &format!("● Отправка: подключено как {who}")),
                (ConnKind::Write, ConnState::AuthFailed) => self.warn(ctx, &format!("Twitch отклонил токен {who}. Войдите заново: /login")),
                (ConnKind::Read, ConnState::AuthFailed) => self.warn(ctx, "Twitch отклонил анонимное подключение"),
                (k, ConnState::Disconnected(r)) => self.warn(ctx, &format!("{}: {r}", if k == ConnKind::Read { "чтение" } else { "отправка" })),
            }
            return;
        }
        if let Some(e) = env.event::<EmoteSetLoaded>() {
            let who = e.provider.to_uppercase();
            match &e.error {
                Some(err) => self.warn(ctx, &format!("{who} ({}): {err}", e.scope)),
                None if e.scope == core_api::emotes::EmoteScope::Global => self.note(ctx, &format!("{who}: {} глобальных эмоутов", e.emotes.len())),
                None => {} // наборы каналов не шумят в консоли
            }
            return;
        }
        if let Some(e) = env.event::<mod_user::AccountInvalid>() {
            self.warn(
                ctx,
                &format!("Токен аккаунта {} не принят Twitch ({}). Войдите заново через /login: запись аккаунта обновится.", e.account.login, e.reason),
            );
        }
    }

    fn banner(&mut self, ctx: &Ctx) {
        let p = self.profile(ctx);
        self.note(ctx, &format!("sLINO {} — профиль «{}», {}. /help — команды", env!("CARGO_PKG_VERSION"), p.name, self.account_label(ctx, &p)));
        if p.channels.is_empty() {
            self.note(ctx, "Каналов нет: /join <канал> (можно несколько через пробел)");
        } else {
            self.note(ctx, &format!("Каналы: {}. Активный: {}", p.channels.join(", "), p.active_channel.clone().unwrap_or("—".into())));
        }
        if p.account.is_none() && self.opts.login_screen && !self.opts.json {
            if self.accounts(ctx).is_empty() {
                self.show_login_screen(ctx);
            } else {
                self.note(ctx, "Профиль без аккаунта: /accounts — список, /account <логин> — выбрать, /login — новый");
            }
        }
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let r = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

async fn subscribe(ctx: &Ctx) -> Option<StreamSubscriber<ChatItem>> {
    for _ in 0..200 {
        if let Some(s) = ctx.streams().subscribe::<ChatItem>(mod_chat_pipeline::STREAM, MANIFEST.name) {
            return Some(s);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    None
}

impl Module for CliBridge {
    fn manifest(&self) -> &'static core_api::Manifest {
        &MANIFEST
    }

    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let this = *self;
            let mut input = this.input;
            let mut st = St { printer: this.printer, opts: this.opts, mode: Mode::Normal, unread: HashMap::new(), clipboard: this.clipboard, quit: this.quit };
            let mut chat = subscribe(&ctx).await.ok_or_else(|| anyhow::anyhow!("поток chat не открыт"))?;
            // Даём модулям записать начальное состояние.
            for _ in 0..100 {
                if ctx.read::<Profile>(mod_user::keys::PROFILE).is_some() && ctx.read::<Settings>(mod_user::keys::SETTINGS).is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            st.banner(&ctx);
            let mut last_unread = None;
            let mut tick = tokio::time::interval(Duration::from_secs(15));
            loop {
                tokio::select! {
                    batch = chat.recv() => {
                        let Some(batch) = batch else { break };
                        st.on_chat(&ctx, &batch);
                    }
                    line = input.recv() => {
                        let Some(line) = line else { break };
                        st.command(&ctx, line).await;
                        if st.quit.is_none() { break; }
                    }
                    env = ctx.recv() => {
                        let Some(env) = env else { break };
                        if let Some(e) = env.event::<ProfileSwitched>() {
                            st.unread.clear();
                            let p = e.new.clone();
                            st.note(&ctx, &format!("Профиль «{}» — {}", p.name, st.account_label(&ctx, &p)));
                            if let Some(a) = p.active_channel.clone() {
                                let hist = ctx.call(ChatHistory { channel: a.clone(), limit: 20 }).await.unwrap_or_default();
                                st.show_channel(&ctx, &a, hist);
                            } else {
                                st.note(&ctx, "В профиле нет каналов: /join <канал>");
                            }
                            continue;
                        }
                        st.on_event(&ctx, &env);
                    }
                    _ = tick.tick() => {
                        // Раз в 15 с напоминаем о непрочитанном в фоновых чатах (только если изменилось).
                        let u = st.unread_line();
                        if u.is_some() && u != last_unread {
                            st.note(&ctx, &format!("Непрочитано: {}", u.clone().unwrap()));
                        }
                        last_unread = u;
                    }
                }
            }
            if let Some(q) = st.quit.take() {
                let _ = q.send(());
            }
            Ok(())
        })
    }
}
