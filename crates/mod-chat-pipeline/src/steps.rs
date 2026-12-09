//! Шаги конвейера. Каждый шаг читает только снимки состояния (`Snap`), поэтому их можно
//! перенести в другие модули без изменения остальных.

use std::sync::Arc;

use core_api::emotes::EmoteIndex;
use core_api::pipeline::{Step, StepOutcome};
use core_api::StepDecl;
use mod_twitch_irc::parser::IrcMessage;
use mod_user::Profile;
use mod_user::Settings;

use crate::colors::{contains_word, merge_highlights, resolve_name_color, Hit};
use crate::links;
use crate::model::*;

/// Снимки состояния на момент обработки сообщения.
#[derive(Clone, Default)]
pub struct Snap {
    pub settings: Arc<Settings>,
    pub profile: Arc<Profile>,
    pub emotes: Option<Arc<EmoteIndex>>,
    /// Логин аккаунта профиля (для упоминаний и from_self).
    pub self_login: Option<String>,
}

/// Черновик: исходная строка IRC + собираемое сообщение.
pub struct Draft {
    pub irc: Arc<IrcMessage>,
    pub msg: ChatMessage,
}

pub static IGNORE: StepDecl = StepDecl { name: "ignore", order: 100, after: &[], reads: &["profiles.active"] };
pub static AUTHOR: StepDecl = StepDecl { name: "author", order: 200, after: &["ignore"], reads: &["profiles.active", "settings", "accounts.list"] };
pub static FRAGMENTS: StepDecl = StepDecl { name: "fragments", order: 300, after: &["author"], reads: &["emotes.7tv"] };
pub static HIGHLIGHTS: StepDecl = StepDecl { name: "highlights", order: 400, after: &["fragments"], reads: &["profiles.active", "settings"] };

pub struct IgnoreStep;
impl Step<Draft, Snap> for IgnoreStep {
    fn decl(&self) -> &'static StepDecl {
        &IGNORE
    }
    fn process(&self, d: &mut Draft, s: &Snap) -> StepOutcome {
        if d.msg.kind == MessageKind::System {
            return StepOutcome::Continue;
        }
        let login = d.irc.nick().unwrap_or("").to_lowercase();
        if !login.is_empty() && s.profile.ignored_users.iter().any(|u| u.eq_ignore_ascii_case(&login)) {
            return StepOutcome::Drop("ignored_user");
        }
        if s.profile.ignored_phrases.iter().any(|p| !p.is_empty() && d.msg.text.to_lowercase().contains(&p.to_lowercase())) {
            return StepOutcome::Drop("ignored_phrase");
        }
        StepOutcome::Continue
    }
}

pub struct AuthorStep;
impl Step<Draft, Snap> for AuthorStep {
    fn decl(&self) -> &'static StepDecl {
        &AUTHOR
    }
    fn process(&self, d: &mut Draft, s: &Snap) -> StepOutcome {
        let m = &d.irc;
        let login = m.tag("login").or(m.nick()).unwrap_or("").to_lowercase();
        if login.contains('.') {
            return StepOutcome::Continue; // сервер, а не пользователь
        }
        let id = m.tag("user-id").unwrap_or("").to_string();
        let display = m.tag("display-name").map(|x| x.trim().to_string()).unwrap_or_else(|| login.clone());
        let custom = s.profile.user_colors.get(&login).map(|c| c.as_str());
        let (color, color_source) = resolve_name_color(custom, m.tag("color"), &id, s.settings.colorize_nicknames);
        d.msg.author = Author { id, login: login.clone(), display_name: display, color, color_source };
        d.msg.badges =
            m.tag("badges").unwrap_or("").split(',').filter_map(|b| b.split_once('/')).map(|(n, v)| Badge { name: n.into(), version: v.into() }).collect();
        d.msg.flags.first_message = m.tag("first-msg") == Some("1");
        d.msg.flags.from_self = s.self_login.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&login));
        if let Some(pid) = m.tag("reply-parent-msg-id") {
            d.msg.reply_to = Some(ReplyTo {
                id: pid.into(),
                login: m.tag("reply-parent-user-login").unwrap_or("").into(),
                display_name: m.tag("reply-parent-display-name").unwrap_or("").into(),
                body: m.tag("reply-parent-msg-body").unwrap_or("").into(),
            });
        }
        StepOutcome::Continue
    }
}

/// Позиции Twitch-эмоутов из тега `emotes` (индексы в code points).
pub fn twitch_emote_ranges(tag: Option<&str>) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for part in tag.unwrap_or("").split('/') {
        let Some((id, ranges)) = part.split_once(':') else {
            continue;
        };
        for r in ranges.split(',') {
            if let Some((a, b)) = r.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    if a <= b {
                        out.push((a, b, id.to_string()));
                    }
                }
            }
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

pub fn twitch_emote_url(id: &str) -> String {
    format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/3.0")
}

fn push_text(out: &mut Vec<Fragment>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(Fragment::Text { text }) = out.last_mut() {
        text.push_str(s);
    } else {
        out.push(Fragment::Text { text: s.to_string() });
    }
}

fn word_fragments(out: &mut Vec<Fragment>, segment: &str, room_id: Option<&str>, emotes: Option<&EmoteIndex>) {
    let mut first = true;
    for word in segment.split(' ') {
        if !first {
            push_text(out, " ");
        }
        first = false;
        if word.is_empty() {
            continue;
        }
        if let Some(e) = emotes.and_then(|ix| ix.find(room_id, word)) {
            out.push(Fragment::Emote {
                provider: e.provider.into(),
                id: e.id.clone(),
                name: e.name.clone(),
                url: e.image_url.clone(),
                page_url: e.page_url.clone(),
                zero_width: e.zero_width,
            });
            continue;
        }
        if let Some(login) = word.strip_prefix('@') {
            let login: String = login.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !login.is_empty() {
                let rest = &word[1 + login.len()..];
                out.push(Fragment::Mention { text: format!("@{login}"), login: login.to_lowercase() });
                push_text(out, rest);
                continue;
            }
        }
        if let Some(p) = links::parse(word) {
            let chars: Vec<char> = word.chars().collect();
            push_text(out, &chars[..p.start].iter().collect::<String>());
            out.push(Fragment::Link { text: p.link.clone(), url: p.url() });
            push_text(out, &chars[p.end..].iter().collect::<String>());
            continue;
        }
        push_text(out, word);
    }
}

/// Разбить текст на фрагменты: Twitch-эмоуты по позициям, затем 7TV, упоминания, ссылки.
pub fn build_fragments(text: &str, emotes_tag: Option<&str>, room_id: Option<&str>, emotes: Option<&EmoteIndex>) -> Vec<Fragment> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut pos = 0usize;
    for (a, b, id) in twitch_emote_ranges(emotes_tag) {
        if a < pos || b >= chars.len() {
            continue; // пересечение или выход за текст — пропускаем, как Leafyrino
        }
        word_fragments(&mut out, &chars[pos..a].iter().collect::<String>(), room_id, emotes);
        let name: String = chars[a..=b].iter().collect();
        let url = twitch_emote_url(&id);
        out.push(Fragment::Emote { provider: "twitch".into(), id, name, page_url: url.clone(), url, zero_width: false });
        pos = b + 1;
    }
    word_fragments(&mut out, &chars[pos..].iter().collect::<String>(), room_id, emotes);
    out
}

pub struct FragmentsStep;
impl Step<Draft, Snap> for FragmentsStep {
    fn decl(&self) -> &'static StepDecl {
        &FRAGMENTS
    }
    fn process(&self, d: &mut Draft, s: &Snap) -> StepOutcome {
        let room = d.irc.tag("room-id");
        d.msg.fragments = build_fragments(&d.msg.text, d.irc.tag("emotes"), room, s.emotes.as_deref());
        StepOutcome::Continue
    }
}

#[derive(Default)]
pub struct HighlightsStep {
    regex: crate::rules::RegexCache,
}
impl Step<Draft, Snap> for HighlightsStep {
    fn decl(&self) -> &'static StepDecl {
        &HIGHLIGHTS
    }
    fn process(&self, d: &mut Draft, s: &Snap) -> StepOutcome {
        if d.msg.text.is_empty() || d.msg.flags.from_self {
            return StepOutcome::Continue;
        }
        let mut hits = Vec::new();
        let self_name;
        if let Some(me) = s.self_login.as_deref() {
            if contains_word(&d.msg.text, me) {
                d.msg.flags.mentions_self = true;
                if s.settings.highlight_self {
                    self_name = format!("@{me}");
                    hits.push(Hit { name: &self_name, color: &s.settings.self_highlight_color, sound: true, alert: true });
                }
            }
        }
        for rule in &s.profile.highlights {
            if crate::rules::highlight_matches(rule, &d.msg, &self.regex) {
                hits.push(Hit { name: &rule.pattern, color: &rule.color, sound: rule.sound, alert: rule.alert });
            }
        }
        if let Some(h) = merge_highlights(&hits, s.settings.max_highlight_colors) {
            d.msg.flags.highlighted = true;
            d.msg.highlight = Some(h);
        }
        StepOutcome::Continue
    }
}

pub fn all_steps() -> Vec<Box<dyn Step<Draft, Snap>>> {
    vec![Box::new(IgnoreStep), Box::new(AuthorStep), Box::new(FragmentsStep), Box::new(HighlightsStep::default())]
}
