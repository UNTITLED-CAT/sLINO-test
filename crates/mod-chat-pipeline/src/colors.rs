//! Цвета ников (Р12) и слияние хайлайтов в полосы (Р7).

use crate::model::{ColorSource, Highlight};

/// Палитра Twitch для пользователей без выбранного цвета (как в Leafyrino).
pub const TWITCH_PALETTE: [(u8, u8, u8); 15] = [
    (255, 0, 0),
    (0, 0, 255),
    (0, 255, 0),
    (178, 34, 34),
    (255, 127, 80),
    (154, 205, 50),
    (255, 69, 0),
    (46, 139, 87),
    (218, 165, 32),
    (210, 105, 30),
    (95, 158, 160),
    (30, 144, 255),
    (255, 105, 180),
    (138, 43, 226),
    (0, 255, 127),
];

pub fn hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `#rgb`, `#rrggbb`, `#rrggbbaa` → (r,g,b,a).
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8, u8)> {
    let h = s.trim().strip_prefix('#')?;
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1].repeat(2), 16).ok();
            Some((d(0)?, d(1)?, d(2)?, 255))
        }
        6 => Some((p(0)?, p(2)?, p(4)?, 255)),
        8 => Some((p(0)?, p(2)?, p(4)?, p(6)?)),
        _ => None,
    }
}

/// Цвет ника: свой из профиля → тег color → палитра по user-id (если включено).
pub fn resolve_name_color(custom: Option<&str>, tag: Option<&str>, user_id: &str, colorize: bool) -> (Option<String>, Option<ColorSource>) {
    if let Some(c) = custom.and_then(|c| parse_hex(c).map(|_| c)) {
        return (Some(c.to_lowercase()), Some(ColorSource::Custom));
    }
    if let Some(c) = tag.and_then(|c| parse_hex(c).map(|_| c)) {
        return (Some(c.to_lowercase()), Some(ColorSource::Twitch));
    }
    if colorize {
        if let Ok(id) = user_id.parse::<u64>() {
            return (Some(hex(TWITCH_PALETTE[(id % 15) as usize])), Some(ColorSource::Palette));
        }
    }
    (None, Some(ColorSource::None))
}

/// Одно сработавшее правило.
pub struct Hit<'a> {
    pub name: &'a str,
    pub color: &'a str,
    pub sound: bool,
    pub alert: bool,
}

/// Р7: все сработавшие правила в порядке приоритета → полосы без повторов (не больше `max`).
pub fn merge_highlights(hits: &[Hit], max: usize) -> Option<Highlight> {
    if hits.is_empty() {
        return None;
    }
    let mut h = Highlight::default();
    for hit in hits {
        let c = hit.color.to_lowercase();
        if h.colors.len() < max.max(1) && !h.colors.contains(&c) {
            h.colors.push(c);
        }
        h.alert |= hit.alert;
        h.matched.push(hit.name.to_string());
    }
    h.sound = hits.iter().any(|x| x.sound);
    Some(h)
}

/// Поиск фразы как отдельного слова (без учёта регистра), как правило Leafyrino `\bphrase\b`.
pub fn contains_word(text: &str, phrase: &str) -> bool {
    let phrase = phrase.trim();
    if phrase.is_empty() {
        return false;
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let p: Vec<char> = phrase.to_lowercase().chars().collect();
    let is_w = |c: char| c.is_alphanumeric() || c == '_';
    if p.len() > t.len() {
        return false;
    }
    for i in 0..=t.len() - p.len() {
        if t[i..i + p.len()] == p[..] {
            let left_ok = i == 0 || !is_w(t[i - 1]) || !is_w(p[0]);
            let right_ok = i + p.len() == t.len() || !is_w(t[i + p.len()]) || !is_w(p[p.len() - 1]);
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}
