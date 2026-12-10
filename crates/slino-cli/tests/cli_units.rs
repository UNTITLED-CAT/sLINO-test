use mod_chat_pipeline::model::*;
use slino_cli::commands::{neighbour, parse, resolve_channel, Cmd};
use slino_cli::render::{normalize_for_dark, render, Style};

#[test]
fn command_parsing() {
    assert_eq!(parse("hello"), Cmd::Send("hello".into()));
    assert_eq!(parse("//me hi"), Cmd::Send("//me hi".into()));
    assert_eq!(parse("/join a B"), Cmd::Join(vec!["a".into(), "B".into()]));
    assert_eq!(parse("/hl add rust lang #FF8800 alert"), Cmd::HlAdd { pattern: "rust lang".into(), color: "#ff8800".into(), alert: true, sound: false });
    assert!(matches!(parse("/hl add #ff0000"), Cmd::Error(_)));
    assert_eq!(parse("/color @Bob reset"), Cmd::Color("bob".into(), None));
    assert_eq!(parse("/set timestamps false"), Cmd::Set("timestamps".into(), "false".into()));
    assert_eq!(parse("username=a;user_id=1;client_id=c;oauth_token=t"), Cmd::LoginString("username=a;user_id=1;client_id=c;oauth_token=t".into()));
    assert_eq!(parse("/login import C:\\Users\\x y\\settings.json"), Cmd::LoginImport(Some("C:\\Users\\x y\\settings.json".into())));
    assert_eq!(parse("/wat x"), Cmd::Send("/wat x".into()), "незнакомое уходит в модуль input (свои и встроенные команды)");
    assert_eq!(parse("/account none"), Cmd::DropAccount);
    assert_eq!(parse("/account del @Bobr"), Cmd::RemoveAccount("bobr".into()));
    assert_eq!(parse("/account Bobr"), Cmd::UseAccount("bobr".into()));
    assert!(matches!(parse("/account del"), Cmd::Error(_)));
    let ch = vec!["alpha".to_string(), "beta".into(), "gamma".into()];
    assert_eq!(resolve_channel(&ch, "2").as_deref(), Some("beta"));
    assert_eq!(resolve_channel(&ch, "#GAM").as_deref(), Some("gamma"));
    assert_eq!(resolve_channel(&ch, "4"), None);
    assert_eq!(neighbour(&ch, Some("gamma"), 1).as_deref(), Some("alpha"));
    assert_eq!(neighbour(&ch, Some("alpha"), -1).as_deref(), Some("gamma"));
}

fn msg() -> ChatMessage {
    ChatMessage {
        id: "1".into(),
        channel: "c".into(),
        timestamp: 0,
        kind: MessageKind::Chat,
        author: Author {
            id: "1".into(),
            login: "bob".into(),
            display_name: "Bob".into(),
            color: Some("#0000ff".into()),
            color_source: Some(ColorSource::Twitch),
        },
        badges: vec![Badge { name: "moderator".into(), version: "1".into() }],
        system_text: None,
        text: "Kappa x".into(),
        fragments: vec![
            Fragment::Emote {
                provider: "7tv".into(),
                id: "e".into(),
                name: "EZ".into(),
                url: String::new(),
                page_url: "https://7tv.app/emotes/e".into(),
                zero_width: false,
            },
            Fragment::Text { text: " see ".into() },
            Fragment::Link { text: "a.com".into(), url: "https://a.com".into() },
        ],
        reply_to: None,
        flags: Flags::default(),
        highlight: Some(Highlight { colors: vec!["#ff0000".into(), "#00ff00".into()], ..Default::default() }),
        watch: None,
    }
}

#[test]
fn render_plain_and_colored() {
    let m = msg();
    assert_eq!(render(&m, &Style::plain(), "%H:%M"), "▌▌ [M] Bob: EZ see a.com");
    let st = Style { color: true, links: true, timestamps: false, badges: true };
    let s = render(&m, &st, "%H:%M");
    assert!(s.starts_with("\x1b[38;2;255;0;0m▌\x1b[38;2;0;255;0m▌"), "{s:?}");
    assert!(s.contains("\x1b]8;;https://7tv.app/emotes/e\x1b\\EZ\x1b]8;;\x1b\\"));
    assert!(s.ends_with("\x1b[0m"));
    // один цвет хайлайта — фон строки
    let mut one = msg();
    one.highlight = Some(Highlight { colors: vec!["#7f3f49".into()], ..Default::default() });
    assert!(render(&one, &st, "%H:%M").contains("\x1b[48;2;127;63;73m"));
    // удалённое
    let mut del = msg();
    del.flags.deleted = true;
    del.highlight = None;
    assert!(render(&del, &Style::plain(), "").ends_with("(удалено)"));
}

#[test]
fn dark_theme_normalization() {
    // чисто синий на тёмном фоне светлеет, жёлтый не меняется
    let (r, g, b) = normalize_for_dark((0, 0, 255));
    assert!(r > 0 && g > 0 && b == 255, "{r} {g} {b}");
    assert_eq!(normalize_for_dark((255, 255, 0)), (255, 255, 0));
    assert_eq!(normalize_for_dark((0, 0, 0)), (128, 128, 128));
}
