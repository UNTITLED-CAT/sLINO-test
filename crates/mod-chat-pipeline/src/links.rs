//! Порт LinkParser из Leafyrino (src/common/LinkParser.cpp, MIT).
//! Работает по символам (code points); у Leafyrino — по UTF-16, разница только для символов вне BMP.

use std::collections::HashSet;
use std::sync::OnceLock;

fn tlds() -> &'static HashSet<String> {
    static T: OnceLock<HashSet<String>> = OnceLock::new();
    T.get_or_init(|| include_str!("../../../fixtures/tlds.txt").lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect())
}

/// Результат разбора: индексы в символах исходного слова.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub protocol: String,
    pub host: String,
    pub rest: String,
    pub link: String,
    /// Начало и конец ссылки в слове (символы).
    pub start: usize,
    pub end: usize,
}

impl Parsed {
    /// Ссылка для открытия: без протокола добавляем https://.
    pub fn url(&self) -> String {
        if self.protocol.is_empty() {
            format!("https://{}", self.link)
        } else {
            self.link.clone()
        }
    }
}

fn is_valid_ipv4(host: &[char]) -> bool {
    let (mut value, mut octet, mut digits, mut last_dot) = (0u32, 0u8, 0u8, true);
    for &c in host {
        if c == '.' {
            if last_dot || octet == 3 {
                return false;
            }
            last_dot = true;
            octet += 1;
            value = 0;
            digits = 0;
            continue;
        }
        last_dot = false;
        if !c.is_ascii_digit() {
            return false;
        }
        value = value * 10 + (c as u32 - '0' as u32);
        digits += 1;
        if value >= 256 || digits > 3 {
            return false;
        }
    }
    octet == 3 && !last_dot
}

fn starts_with_port(s: &[char]) -> bool {
    for (i, &c) in s.iter().take(5).enumerate() {
        if i >= 1 && (c == '/' || c == '?' || c == '#') {
            return true;
        }
        if !c.is_numeric() {
            return false;
        }
    }
    true
}

fn is_valid_domain_char(c: char) -> bool {
    c as u32 >= 0x80 || c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'
}

pub fn parse(source: &str) -> Option<Parsed> {
    let src: Vec<char> = source.chars().collect();
    let (mut ls, mut le) = (0usize, src.len());
    while ls < le && matches!(src[ls], '<' | '*' | '_' | '~' | '(') {
        ls += 1;
    }
    while le > ls && matches!(src[le - 1], '>' | '?' | '!' | '.' | ',' | ':' | '*' | '~' | ')') {
        le -= 1;
    }
    let link = &src[ls..le];
    let mut rem_start = 0usize; // относительно link
    let mut proto_len = 0usize;
    if link.len() >= 8 && link[..4].iter().collect::<String>().eq_ignore_ascii_case("http") {
        let mut p = 4;
        if link[p] == 's' || link[p] == 'S' {
            p += 1;
        }
        if link.len() >= p + 3 && link[p..p + 3] == [':', '/', '/'] {
            rem_start = p + 3;
            proto_len = p + 3;
        }
    }
    let remaining = &link[rem_start..];
    let mut host_end = remaining.len();
    let mut rest_start: Option<usize> = None;
    let mut last_was_dot = true;
    let mut last_dot: isize = -1;
    let mut n_dots = 0;
    for (i, &c) in remaining.iter().enumerate() {
        if c == '.' {
            if last_was_dot {
                return None;
            }
            last_dot = i as isize;
            last_was_dot = true;
            n_dots += 1;
        } else {
            last_was_dot = false;
        }
        if c == ':' {
            host_end = i;
            rest_start = Some(i);
            if !starts_with_port(&remaining[i + 1..]) {
                return None;
            }
            break;
        }
        if c == '/' || c == '?' || c == '#' {
            host_end = i;
            rest_start = Some(i);
            break;
        }
        if !is_valid_domain_char(c) {
            return None;
        }
    }
    if last_was_dot || last_dot <= 0 {
        return None;
    }
    let host = &remaining[..host_end];
    let tld: String = host.get(last_dot as usize + 1..).unwrap_or(&[]).iter().collect::<String>().to_lowercase();
    if !((n_dots == 3 && is_valid_ipv4(host)) || tlds().contains(&tld)) {
        return None;
    }
    // Абсолютные индексы в src.
    let rest_abs = rest_start.map(|r| ls + rem_start + r);
    let mut link_end = le;
    if le != src.len() {
        if let Some(rs) = rest_abs {
            if rs < le {
                let mut nesting = 0usize;
                let mut last_close = le;
                for (k, &c) in src.iter().enumerate().skip(rs) {
                    if c == '(' {
                        nesting += 1;
                        continue;
                    }
                    if nesting != 0 && c == ')' {
                        nesting -= 1;
                        if nesting == 0 {
                            last_close = k + 1;
                        }
                    }
                }
                link_end = le.max(last_close);
            }
        }
    }
    let s = |a: usize, b: usize| src[a..b].iter().collect::<String>();
    Some(Parsed {
        protocol: s(ls, ls + proto_len),
        host: host.iter().collect(),
        rest: rest_abs.map(|r| s(r, link_end)).unwrap_or_default(),
        link: s(ls, link_end),
        start: ls,
        end: link_end,
    })
}
