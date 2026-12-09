//! Отрисовка сообщений в консоль: 24-битные цвета ANSI и кликабельные слова (OSC 8).

use mod_chat_pipeline::colors::parse_hex;
use mod_chat_pipeline::model::*;

#[derive(Debug, Clone, Copy)]
pub struct Style {
    /// ANSI-цвета.
    pub color: bool,
    /// Гиперссылки OSC 8.
    pub links: bool,
    pub timestamps: bool,
    pub badges: bool,
}

impl Style {
    pub fn plain() -> Self {
        Self { color: false, links: false, timestamps: false, badges: true }
    }
}

pub const RESET: &str = "\x1b[0m";
pub const TWITCH_PURPLE: (u8, u8, u8) = (0x91, 0x46, 0xff);
pub const SEVENTV_BLUE: (u8, u8, u8) = (0x29, 0xb6, 0xf6);
pub const LINK_BLUE: (u8, u8, u8) = (0x4e, 0xa1, 0xff);
pub const GREY: (u8, u8, u8) = (0x8a, 0x8a, 0x8a);

fn rgb_to_hsl((r, g, b): (u8, u8, u8)) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (-1.0, 0.0, l); // как в Qt: оттенок -1 у серого
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    if s == 0.0 || h < 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

/// Порт Theme::normalizeColor (тёмная тема) из Leafyrino: тёмные ники светлеют, синие — ещё сильнее.
pub fn normalize_for_dark(c: (u8, u8, u8)) -> (u8, u8, u8) {
    let (h, s, mut l) = rgb_to_hsl(c);
    if l < 0.5 {
        l = 0.5;
    }
    if l < 0.6 && h > 0.54444 && h < 0.83333 {
        l += ((h - 0.54444) / (0.8333 - 0.54444) * std::f64::consts::PI).sin() * s * 0.4;
    }
    hsl_to_rgb(h, s, l.min(1.0))
}

fn hex3(s: &str) -> Option<(u8, u8, u8)> {
    parse_hex(s).map(|(r, g, b, _)| (r, g, b))
}

struct Out<'a> {
    s: String,
    st: &'a Style,
}

impl Out<'_> {
    fn fg(&mut self, c: (u8, u8, u8)) {
        if self.st.color {
            self.s.push_str(&format!("\x1b[38;2;{};{};{}m", c.0, c.1, c.2));
        }
    }
    fn bg(&mut self, c: (u8, u8, u8)) {
        if self.st.color {
            self.s.push_str(&format!("\x1b[48;2;{};{};{}m", c.0, c.1, c.2));
        }
    }
    fn sgr(&mut self, code: &str) {
        if self.st.color {
            self.s.push_str(&format!("\x1b[{code}m"));
        }
    }
    fn reset(&mut self, bg: Option<(u8, u8, u8)>) {
        if self.st.color {
            self.s.push_str(RESET);
            if let Some(b) = bg {
                self.bg(b);
            }
        }
    }
    fn link(&mut self, url: &str, text: &str) {
        if self.st.links && !url.is_empty() {
            self.s.push_str(&format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\"));
        } else {
            self.s.push_str(text);
        }
    }
    fn text(&mut self, t: &str) {
        self.s.push_str(t);
    }
}

fn badge_short(name: &str) -> Option<(&'static str, (u8, u8, u8))> {
    Some(match name {
        "broadcaster" => ("B", (0xe9, 0x19, 0x16)),
        "moderator" | "lead_moderator" => ("M", (0x00, 0xad, 0x03)),
        "vip" => ("V", (0xe0, 0x05, 0xb9)),
        "subscriber" | "founder" => ("S", TWITCH_PURPLE),
        "staff" | "admin" => ("T", (0xff, 0xff, 0xff)),
        _ => return None,
    })
}

pub fn format_time(ms: i64, fmt: &str) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map(|t| t.format(fmt).to_string()).unwrap_or_default()
}

/// Одна строка консоли для сообщения.
pub fn render(m: &ChatMessage, st: &Style, ts_format: &str) -> String {
    let mut o = Out { s: String::new(), st };
    // Полосы хайлайта: по маркеру на цвет; при одном цвете ещё и фон строки.
    let hl: Vec<(u8, u8, u8)> = m.highlight.as_ref().map(|h| h.colors.iter().filter_map(|c| hex3(c)).collect()).unwrap_or_default();
    let line_bg = if hl.len() == 1 && st.color { Some(hl[0]) } else { None };
    if !hl.is_empty() {
        for c in &hl {
            o.fg(*c);
            o.text("▌");
        }
        o.reset(None);
        if !st.color {
            o.text(" ");
        }
    }
    if let Some(b) = line_bg {
        o.bg(b);
    }
    if st.timestamps {
        o.fg(GREY);
        o.text(&format_time(m.timestamp, ts_format));
        o.text(" ");
        o.reset(line_bg);
    }
    if m.flags.deleted {
        o.sgr("2;9");
    }
    if let Some(sys) = &m.system_text {
        o.fg(if m.kind == MessageKind::UserNotice { TWITCH_PURPLE } else { GREY });
        o.sgr("3");
        o.text(sys);
        o.reset(line_bg);
        if m.text.is_empty() {
            if st.color {
                o.text(RESET);
            }
            return o.s;
        }
        o.text(" ");
    }
    if let Some(r) = &m.reply_to {
        o.fg(GREY);
        let body: String = r.body.chars().take(40).collect();
        o.text(&format!("↪ @{}: {}{} ", r.display_name, body, if r.body.chars().count() > 40 { "…" } else { "" }));
        o.reset(line_bg);
    }
    if st.badges {
        for b in &m.badges {
            if let Some((s, c)) = badge_short(&b.name) {
                o.fg(c);
                o.sgr("1");
                o.text(&format!("[{s}]"));
                o.reset(line_bg);
            }
        }
        if m.badges.iter().any(|b| badge_short(&b.name).is_some()) {
            o.text(" ");
        }
    }
    let name_color = m.author.color.as_deref().and_then(hex3).map(normalize_for_dark);
    if !m.author.login.is_empty() || !m.author.display_name.is_empty() {
        if let Some(c) = name_color {
            o.fg(c);
        }
        o.sgr("1");
        let shown = if m.author.display_name.is_empty() {
            m.author.login.clone()
        } else if m.author.display_name.to_lowercase() == m.author.login {
            m.author.display_name.clone()
        } else {
            format!("{} ({})", m.author.display_name, m.author.login)
        };
        o.link(&format!("https://twitch.tv/{}", m.author.login), &shown);
        o.reset(line_bg);
        if m.flags.deleted {
            o.sgr("2;9");
        }
        o.text(if m.kind == MessageKind::Action { " " } else { ": " });
    }
    let text_color = if m.kind == MessageKind::Action { name_color } else { None };
    for f in &m.fragments {
        match f {
            Fragment::Text { text } => {
                if let Some(c) = text_color {
                    o.fg(c);
                }
                o.text(text);
            }
            Fragment::Emote { provider, name, page_url, .. } => {
                o.fg(if provider == "twitch" { TWITCH_PURPLE } else { SEVENTV_BLUE });
                o.sgr("4");
                o.link(page_url, name);
                o.reset(line_bg);
            }
            Fragment::Mention { text, .. } => {
                o.sgr("1");
                o.text(text);
                o.reset(line_bg);
            }
            Fragment::Link { text, url } => {
                o.fg(LINK_BLUE);
                o.sgr("4");
                o.link(url, text);
                o.reset(line_bg);
            }
        }
        if m.flags.deleted {
            o.sgr("2;9");
        }
    }
    if m.flags.deleted {
        o.reset(line_bg);
        o.fg(GREY);
        o.text(" (удалено)");
    }
    if st.color {
        o.text(RESET);
    }
    o.s
}
