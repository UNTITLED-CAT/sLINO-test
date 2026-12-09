//! Проверка хайлайтов и условий (`Condition`) над готовым сообщением.
//! Регулярные выражения компилируются один раз и кешируются; ошибочное выражение не срабатывает.

use std::collections::HashMap;
use std::sync::Mutex;

use mod_user::{Condition, HighlightRule};
use regex::{Regex, RegexBuilder};

use crate::colors::contains_word;
use crate::model::ChatMessage;

#[derive(Default)]
pub struct RegexCache(Mutex<HashMap<(String, bool), Option<Regex>>>);

impl RegexCache {
    pub fn is_match(&self, pattern: &str, case_sensitive: bool, text: &str) -> bool {
        let mut m = self.0.lock().unwrap();
        if m.len() > 1000 {
            m.clear();
        }
        let re = m
            .entry((pattern.to_string(), case_sensitive))
            .or_insert_with(|| RegexBuilder::new(pattern).case_insensitive(!case_sensitive).size_limit(1 << 20).build().ok());
        re.as_ref().map(|r| r.is_match(text)).unwrap_or(false)
    }
}

/// Сработало ли правило хайлайта на сообщении.
pub fn highlight_matches(rule: &HighlightRule, m: &ChatMessage, re: &RegexCache) -> bool {
    let hit = if rule.regex {
        re.is_match(&rule.pattern, rule.case_sensitive, &m.text)
    } else if rule.case_sensitive {
        contains_word_cs(&m.text, &rule.pattern)
    } else {
        contains_word(&m.text, &rule.pattern)
    };
    hit && rule.condition.as_ref().map(|c| eval(c, m, re)).unwrap_or(true)
}

/// Слово или фраза целиком с учётом регистра.
fn contains_word_cs(text: &str, phrase: &str) -> bool {
    let phrase = phrase.trim();
    if phrase.is_empty() {
        return false;
    }
    let is_w = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(phrase).any(|(i, _)| {
        let left_ok = text[..i].chars().next_back().map(|c| !is_w(c)).unwrap_or(true) || !phrase.starts_with(is_w);
        let right_ok = text[i + phrase.len()..].chars().next().map(|c| !is_w(c)).unwrap_or(true) || !phrase.ends_with(is_w);
        left_ok && right_ok
    })
}

pub fn eval(c: &Condition, m: &ChatMessage, re: &RegexCache) -> bool {
    match c {
        Condition::All(v) => v.iter().all(|x| eval(x, m, re)),
        Condition::Any(v) => v.iter().any(|x| eval(x, m, re)),
        Condition::Not(x) => !eval(x, m, re),
        Condition::AuthorRole(role) => m.badges.iter().any(|b| b.name.eq_ignore_ascii_case(role)),
        Condition::Author(logins) => logins.iter().any(|l| l.trim_start_matches('@').eq_ignore_ascii_case(&m.author.login)),
        Condition::TextContains(s) => m.text.to_lowercase().contains(&s.to_lowercase()),
        Condition::TextRegex(p) => re.is_match(p, false, &m.text),
        Condition::FirstMessage(want) => m.flags.first_message == *want,
        Condition::IsReply(want) => m.reply_to.is_some() == *want,
    }
}
