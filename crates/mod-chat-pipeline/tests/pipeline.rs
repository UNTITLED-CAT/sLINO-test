use std::collections::HashMap;
use std::sync::Arc;

use core_api::emotes::{Emote, EmoteIndex, EmoteMap, EmoteScope, EmoteSetLoaded};
use mod_chat_pipeline::colors::*;
use mod_chat_pipeline::links;
use mod_chat_pipeline::model::*;
use mod_chat_pipeline::steps::{build_fragments, Snap};
use mod_chat_pipeline::Processor;
use mod_twitch_irc::parser::parse;
use mod_user::Settings;
use mod_user::{HighlightRule, Profile};

// ---------- ссылки: кейсы из tests/src/LinkParser.cpp Leafyrino ----------

fn check_link(protocol: &str, host: &str, rest: &str) {
    let prefixes = ["", "_", "__", "<", "<<", "<_<", "(((", "<*_~(", "**", "~~"];
    let suffixes = ["", ">", "?", "!", ".", ",", ":", "*", "~", ">>", "?!.", "~~,*!?", "**", ").", "),", ",)", ")),.", ")?"];
    let link = format!("{protocol}{host}{rest}");
    for p in prefixes {
        for s in suffixes {
            let input = format!("{p}{link}{s}");
            let r = links::parse(&input).unwrap_or_else(|| panic!("не разобрано: {input}"));
            assert_eq!(r.link, link, "{input}");
            assert_eq!(r.protocol, protocol, "{input}");
            assert_eq!(r.host, host, "{input}");
            assert_eq!(r.rest, rest, "{input}");
            assert_eq!(r.start, p.chars().count(), "{input}");
        }
    }
}

#[test]
fn links_valid() {
    let cases: &[(&str, &str, &str)] = &[
        ("https://", "chatterino.com", ""),
        ("http://", "chatterino.com", ""),
        ("", "chatterino.com", ""),
        ("", "wiki.chatterino.com", ""),
        ("http://", "chatterino.co.uk", ""),
        ("http://", "a.io", ""),
        ("", "chatterino.com", ":80"),
        ("", "wiki.chatterino.com", ":80/foo/bar"),
        ("", "wiki.chatterino.com", ":80?foo"),
        ("", "wiki.chatterino.com", "/:80?foo/bar"),
        ("", "wiki.chatterino.com", "/127.0.0.1"),
        ("https://", "a.b.c.chatterino.com", "/foo"),
        ("http://", "xd.chatterino.com", "/#?foo"),
        ("", "1.com", ""),
        ("https://", "127.0.0.1.com", ""),
        ("https://", "http.cat", "/200"),
        ("", "http.cat", ":8080"),
        ("", "httpsd.cat", ""),
        ("", "http.cat", "/200()"),
        ("", "a.com", "?()"),
        ("", "a.com", "/__my_user__"),
        ("", "a.b.c.-._.1.com", ""),
        ("", "example.com", "/foo(bar)"),
        ("", "example.com", "/foo((bar))"),
        ("", "example.com", "/(f)(o)(o)(b)(a)r"),
        ("", "example.com", "/foobar()(())baz"),
        ("", "example.com", "/()"),
        ("", "köln.de", ""),
        ("", "ü.com", ""),
        ("HtTpS://", "127.0.0.1.CoM", ""),
        ("HTTP://", "XD.CHATTERINO.COM", "/#?FOO"),
        ("", "chatterino.Org", "#foo"),
        ("https://", "127.0.0.1", ""),
        ("", "127.0.0.1", ":8080"),
        ("", "255.255.255.255", ""),
        ("", "001.001.01.1", ""),
        ("", "196.168.4.2", "/foo"),
        ("http://", "196.168.4.0", "#foo"),
        ("", "196.168.4.0", "#?/foo"),
        ("httpS://", "127.0.0.1", ""),
    ];
    for (p, h, r) in cases {
        check_link(p, h, r);
    }
}

#[test]
fn links_invalid() {
    for s in [
        "196.162.a.1",
        "https://127.0.0.",
        "http://127.0.01",
        "127.0.0000.1",
        "1.",
        ".127.0.0.1",
        "1.2",
        "1.2.3",
        "256.255.255.255",
        "255.255.255.256",
        ":127.0.0.1",
        "+196.162.8.1",
        "196.162.8.1(())",
        "127...",
        "1.1.1.:80",
        "h://foo.com",
        "spotify:1234",
        "ftp://chatterino.com",
        "httpsx://chatterino.com",
        "https:chatterino.com",
        "https:/chatterino.com",
        "/chatterino.com",
        "word",
        ".",
        "a",
        "://chatterino.com",
        "//chatterino.com",
        "http://pn.",
        "pn./foo",
        "http/chatterino.com",
        "http:cat.com",
        "chatterino.com-",
        "<<>>",
        "a.com>><<",
        "~~a.com()",
        "https://chatterino.com><https://chatterino.com",
        "info@example.com",
        "user:pass@example.com",
        ":.com",
        "a:.com",
        "[a].com",
        "a.com:pass@example.com",
        "*.com",
        "example.com(foo)",
        "example.com()",
    ] {
        assert!(links::parse(s).is_none(), "разобрано, а не должно: {s}");
    }
}

// ---------- цвета ----------

#[test]
fn name_colors() {
    assert_eq!(resolve_name_color(Some("#AABBCC"), Some("#FF0000"), "1", true), (Some("#aabbcc".into()), Some(ColorSource::Custom)));
    assert_eq!(resolve_name_color(None, Some("#FF0000"), "1", true), (Some("#ff0000".into()), Some(ColorSource::Twitch)));
    // палитра по user-id % 15 (кейсы из снапшотов Leafyrino: sub-multi-month, shared-chat)
    assert_eq!(resolve_name_color(None, None, "441166175", true).0.as_deref(), Some("#9acd32"));
    assert_eq!(resolve_name_color(None, None, "106940612", true).0.as_deref(), Some("#00ff00"));
    assert_eq!(resolve_name_color(None, None, "106940612", false).0, None);
}

#[test]
fn highlight_stripes_merge() {
    let hits = [
        Hit { name: "a", color: "#FF0000", sound: false, alert: false },
        Hit { name: "b", color: "#ff0000", sound: true, alert: false },
        Hit { name: "c", color: "#00ff00", sound: false, alert: true },
        Hit { name: "d", color: "#0000ff", sound: false, alert: false },
    ];
    let h = merge_highlights(&hits, 2).unwrap();
    assert_eq!(h.colors, vec!["#ff0000", "#00ff00"]);
    assert!(h.sound && h.alert);
    assert_eq!(h.matched.len(), 4);
    assert!(merge_highlights(&[], 4).is_none());
    assert!(contains_word("Привет, Bobr!", "bobr"));
    assert!(!contains_word("bobrovich", "bobr"));
    assert!(contains_word("x @bobr y", "@bobr"));
}

// ---------- фрагменты ----------

fn emote(name: &str, id: &str) -> Arc<Emote> {
    Arc::new(Emote {
        id: id.into(),
        name: name.into(),
        provider: "7tv",
        image_url: format!("https://cdn.7tv.app/emote/{id}/2x.webp"),
        page_url: format!("https://7tv.app/emotes/{id}"),
        zero_width: false,
    })
}

fn index() -> EmoteIndex {
    let mut ix = EmoteIndex::default();
    let set = |scope, m: EmoteMap| EmoteSetLoaded { provider: "7tv", priority: 30, scope, emotes: Arc::new(m), error: None };
    ix.apply(&set(EmoteScope::Global, HashMap::from([("EZ".to_string(), emote("EZ", "g1"))])));
    ix.apply(&set(EmoteScope::Room("42".into()), HashMap::from([("EZ".to_string(), emote("EZ", "c1"))])));
    ix
}

#[test]
fn fragments_mixed() {
    let ix = index();
    // "Kappa" — Twitch (0-4), EZ — 7TV канала, ссылка, упоминание; кириллица перед эмоутом проверяет code points
    let text = "Kappa ЁЖ EZ (chatterino.com/x) @Bobr, hi";
    let f = build_fragments(text, Some("25:0-4"), Some("42"), Some(&ix));
    assert!(matches!(&f[0], Fragment::Emote { provider, id, .. } if provider == "twitch" && id == "25"));
    assert_eq!(f[1], Fragment::Text { text: " ЁЖ ".into() });
    assert!(matches!(&f[2], Fragment::Emote { id, page_url, .. } if id == "c1" && page_url == "https://7tv.app/emotes/c1"));
    assert_eq!(f[3], Fragment::Text { text: " (".into() });
    assert_eq!(f[4], Fragment::Link { text: "chatterino.com/x".into(), url: "https://chatterino.com/x".into() });
    assert_eq!(f[5], Fragment::Text { text: ") ".into() });
    assert_eq!(f[6], Fragment::Mention { text: "@Bobr".into(), login: "bobr".into() });
    assert_eq!(f[7], Fragment::Text { text: ", hi".into() });
    // без room-id — глобальный
    let g = build_fragments("EZ", None, None, Some(&ix));
    assert!(matches!(&g[0], Fragment::Emote { id, .. } if id == "g1"));
    // эмоут после символа вне BMP: позиции в code points
    let e = build_fragments("😀 Kappa", Some("25:2-6"), None, None);
    assert!(matches!(&e[1], Fragment::Emote { name, .. } if name == "Kappa"));
}

// ---------- весь процессор ----------

fn snap(profile: Profile, me: Option<&str>) -> Snap {
    Snap { settings: Arc::new(Settings::default()), profile: Arc::new(profile), emotes: Some(Arc::new(index())), self_login: me.map(String::from) }
}

fn line(s: &str) -> Arc<mod_twitch_irc::parser::IrcMessage> {
    Arc::new(parse(s).expect("irc"))
}

fn first_msg(items: &[ChatItem]) -> Arc<ChatMessage> {
    items.iter().find_map(|i| if let ChatItem::Message(m) = i { Some(m.clone()) } else { None }).expect("нет сообщения")
}

#[test]
fn processor_highlights_ignores_history() {
    let mut profile = Profile::named("p");
    profile.highlights = vec![HighlightRule::word("rust", "#ff8800"), HighlightRule { alert: true, sound: true, ..HighlightRule::word("tauri", "#0088ff") }];
    profile.ignored_users = vec!["spammer".into()];
    profile.user_colors.insert("alice".into(), "#123456".into());
    let s = snap(profile, Some("bobr"));
    let mut p = Processor::new();

    let m = first_msg(&p.handle(line("@color=#FF0000;display-name=Alice;user-id=7;id=m1;room-id=42;tmi-sent-ts=1000 :alice!alice@alice.tmi.twitch.tv PRIVMSG #chan :bobr rust and tauri EZ"), &s));
    assert_eq!(m.author.color.as_deref(), Some("#123456"));
    assert_eq!(m.author.color_source, Some(ColorSource::Custom));
    let h = m.highlight.as_ref().unwrap();
    assert_eq!(h.colors, vec![Settings::default().self_highlight_color, "#ff8800".into(), "#0088ff".into()]);
    assert!(m.flags.mentions_self && h.alert && h.sound);
    assert_eq!(m.timestamp, 1000);

    assert!(p.handle(line("@user-id=9;id=m2 :spammer!s@s PRIVMSG #chan :buy"), &s).is_empty());
    assert_eq!(p.dropped.get("ignored_user"), Some(&1));

    let a = first_msg(&p.handle(line("@user-id=8;id=m3 :carl!c@c PRIVMSG #chan :\u{1}ACTION waves\u{1}"), &s));
    assert_eq!((a.kind, a.text.as_str()), (MessageKind::Action, "waves"));

    // CLEARMSG помечает сообщение удалённым в истории
    let items = p.handle(line("@target-msg-id=m1 :tmi.twitch.tv CLEARMSG #chan :x"), &s);
    assert!(matches!(&items[0], ChatItem::Deleted { id, .. } if id == "m1"));
    let hist = p.history("#Chan", 10);
    assert_eq!(hist.len(), 2);
    assert!(hist[0].flags.deleted && !hist[1].flags.deleted);

    // таймаут: системное сообщение + Cleared
    let items = p.handle(line("@ban-duration=600 :tmi.twitch.tv CLEARCHAT #chan :carl"), &s);
    assert!(matches!(&items[0], ChatItem::Cleared { login: Some(l), .. } if l == "carl"));
    assert_eq!(first_msg(&items).system_text.as_deref(), Some("carl получил таймаут на 600 с"));

    // смена профиля без канала — история уходит
    p.retain_channels(&["other".into()]);
    assert!(p.history("chan", 10).is_empty());
    assert_eq!(p.metrics()["order"], serde_json::json!(["ignore", "author", "fragments", "highlights"]));
}

#[test]
fn leafyrino_snapshots_author_and_text() {
    let data: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/leafyrino_irc.json")).unwrap();
    // Как в tests/src/IrcMessageHandler.cpp:575 Leafyrino: у mm2pl свой цвет #DAA521.
    let mut prof = Profile::named("t");
    prof.user_colors.insert("mm2pl".into(), "#DAA521".into());
    let s = Snap { profile: Arc::new(prof), ..Snap::default() };
    let mut checked = 0;
    for case in data.as_array().unwrap() {
        let Some(exp) = case["expect"].as_object() else {
            continue;
        };
        let Some(irc) = parse(case["input"].as_str().unwrap()) else {
            continue;
        };
        if irc.command != "PRIVMSG" {
            continue;
        }
        let name = case["name"].as_str().unwrap();
        if name == "blocked-user-placeholder" {
            continue; // блокировки пользователей не входят в MVP
        }
        let mut p = Processor::new();
        let items = p.handle(Arc::new(irc.clone()), &s);
        let m = first_msg(&items);
        assert_eq!(m.channel, exp["channelName"].as_str().unwrap(), "{name}");
        assert_eq!(m.author.login, exp["loginName"].as_str().unwrap(), "{name}");
        let want_id = exp["id"].as_str().unwrap();
        if !want_id.is_empty() {
            assert_eq!(m.id, want_id, "{name}");
        }
        // Цвет из тега color сверяем с Leafyrino (#AARRGGBB)
        let want = exp["usernameColor"].as_str().unwrap().to_lowercase();
        // #ff000000 — заглушка Leafyrino (заблокированный пользователь и т. п.)
        if irc.tag("color").is_some() && want != "#ff000000" {
            let got = m.author.color.clone().unwrap_or_else(|| panic!("{name}: нет цвета"));
            assert_eq!(format!("#ff{}", &got[1..]), want, "{name}");
        }
        checked += 1;
    }
    assert!(checked > 50, "проверено только {checked}");
}

#[test]
fn highlight_regex_case_condition() {
    use mod_user::Condition;
    let mut profile = Profile::named("p");
    profile.highlights = vec![
        HighlightRule { regex: true, ..HighlightRule::word(r"\bбобр\w*", "#ff0000") },
        HighlightRule { case_sensitive: true, ..HighlightRule::word("LINO", "#00ff00") },
        HighlightRule {
            condition: Some(Condition::Not(Box::new(Condition::Any(vec![Condition::Author(vec!["nightbot".into()]), Condition::IsReply(true)])))),
            ..HighlightRule::word("стрим", "#0000ff")
        },
        HighlightRule { regex: true, ..HighlightRule::word("(сломан", "#ffffff") }, // ошибочный regex — не срабатывает и не падает
    ];
    let s = snap(profile, None);
    let mut p = Processor::new();
    let colors =
        |p: &mut Processor, raw: &str| -> Vec<String> { first_msg(&p.handle(line(raw), &s)).highlight.as_ref().map(|h| h.colors.clone()).unwrap_or_default() };
    assert_eq!(colors(&mut p, "@id=1 :a!a@a PRIVMSG #c :Бобрито LINO стрим (сломан"), vec!["#ff0000", "#00ff00", "#0000ff"]);
    assert_eq!(colors(&mut p, "@id=2 :a!a@a PRIVMSG #c :lino"), Vec::<String>::new());
    assert_eq!(colors(&mut p, "@id=3 :nightbot!n@n PRIVMSG #c :стрим скоро"), Vec::<String>::new());
    assert_eq!(
        colors(&mut p, "@id=4;reply-parent-msg-id=1;reply-parent-user-login=a;reply-parent-display-name=a;reply-parent-msg-body=x :b!b@b PRIVMSG #c :стрим"),
        Vec::<String>::new()
    );
}

#[test]
fn recent_messages_go_before_live_without_duplicates() {
    let s = snap(Profile::named("p"), Some("bobr"));
    let mut p = Processor::new();
    // живое пришло раньше истории
    p.handle(line("@id=live1;tmi-sent-ts=5000 :alice!a@a PRIVMSG #chan :живое"), &s);
    let hist = [
        line("@historical=1;id=h1;tmi-sent-ts=1000 :old!o@o PRIVMSG #chan :bobr старое"),
        line("@historical=1;id=h2;tmi-sent-ts=2000 :old!o@o PRIVMSG #chan :ещё"),
        line("@historical=1;id=live1;tmi-sent-ts=5000 :alice!a@a PRIVMSG #chan :живое"),
    ];
    let items = p.handle_history("chan", &hist, &s);
    assert!(matches!(&items[..], [ChatItem::Reloaded { channel }] if channel == "chan"));
    let h = p.history("chan", 10);
    assert_eq!(h.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["h1", "h2", "live1"]);
    assert!(h[0].flags.historic && h[1].flags.historic && !h[2].flags.historic);
    // системная строка о связи попадает в историю канала
    let item = p.local_system("chan", "Связь с чатом потеряна", &s);
    assert_eq!(first_msg(&[item]).kind, MessageKind::System);
    assert_eq!(p.history("chan", 10).len(), 4);
}

#[test]
fn watch_rules_scope_condition_cooldown() {
    use mod_user::{ChannelMeta, Condition, WatchRule};
    let mut profile = Profile::named("p");
    profile.watch_rules = vec![
        WatchRule {
            name: "розыгрыш".into(),
            channels: vec!["chan".into()],
            when: Some(Condition::TextContains("розыгрыш".into())),
            signal: "ping".into(),
            ..Default::default()
        },
        WatchRule { name: "отмеченные".into(), cooldown_seconds: 0, ..Default::default() },
    ];
    profile.channel_meta.insert("eye".into(), ChannelMeta { watched: true, ..Default::default() });
    let s = snap(profile, Some("bobr"));
    let mut p = Processor::new();
    let hit = |p: &mut Processor, ch: &str, ts: i64, text: &str| {
        first_msg(&p.handle(line(&format!("@id=x{ts};tmi-sent-ts={ts} :al!a@a PRIVMSG #{ch} :{text}")), &s)).watch.clone().map(|w| (w.rule, w.signal))
    };
    assert_eq!(hit(&mut p, "chan", 1_000, "РОЗЫГРЫШ!"), Some(("розыгрыш".into(), "ping".into())));
    assert_eq!(hit(&mut p, "chan", 30_000, "розыгрыш снова"), None, "пауза 60 с");
    assert_eq!(hit(&mut p, "chan", 62_000, "розыгрыш снова"), Some(("розыгрыш".into(), "ping".into())));
    assert_eq!(hit(&mut p, "chan", 70_000, "просто текст"), None, "условие");
    assert_eq!(hit(&mut p, "other", 1_000, "розыгрыш"), None, "канал не в правиле и не отмечен");
    assert_eq!(hit(&mut p, "eye", 1_000, "что угодно"), Some(("отмеченные".into(), "activity".into())));
    // история не зажигает уведомлений
    let m = first_msg(&p.handle(line("@historical=1;id=h;tmi-sent-ts=90000 :al!a@a PRIVMSG #chan :розыгрыш"), &s));
    assert!(m.watch.is_none());
}
