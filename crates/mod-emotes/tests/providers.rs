use std::sync::Arc;

use core_api::emotes::{EmoteIndex, EmoteMap, EmoteScope, EmoteSetLoaded};
use mod_emotes::{bttv, ffz, seventv};

#[test]
fn seventv_fixture() {
    let m = seventv::parse_set(include_str!("../../../fixtures/7tv_global.json")).unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(m["EZ"].page_url, "https://7tv.app/emotes/01F6MQ33FG000FFJ97ZB8MWV52");
    assert_eq!(m["EZ"].image_url, "https://cdn.7tv.app/emote/01F6MQ33FG000FFJ97ZB8MWV52/2x.webp");
    assert!(m["RainTime"].zero_width);
    assert!(seventv::parse_user("{}").unwrap().is_empty());
}

#[test]
fn bttv_fixtures() {
    let g = bttv::parse_global(include_str!("../../../fixtures/bttv_global.json")).unwrap();
    assert_eq!(g.len(), 3);
    assert_eq!(g["catJAM"].page_url, "https://betterttv.com/emotes/566ca04265dbbdab32ec054a");
    assert_eq!(g["catJAM"].image_url, "https://cdn.betterttv.net/emote/566ca04265dbbdab32ec054a/2x.webp");
    assert!(g["cvHazmat"].zero_width && !g["catJAM"].zero_width);
    let u = bttv::parse_user(include_str!("../../../fixtures/bttv_user.json")).unwrap();
    assert_eq!(u["pajaW"].id, "chan1", "свой эмоут канала важнее общего");
    assert_eq!(u.len(), 2);
}

#[test]
fn ffz_fixtures() {
    let g = ffz::parse_global(include_str!("../../../fixtures/ffz_global.json")).unwrap();
    assert_eq!(g.len(), 2, "только default_sets");
    assert_eq!(g["ZrehplaR"].image_url, "https://cdn.frankerfacez.com/emote/9/2");
    assert_eq!(g["LilZ"].image_url, "https://cdn.frankerfacez.com/emote/28136/1");
    assert_eq!(g["LilZ"].page_url, "https://www.frankerfacez.com/emoticon/28136-LilZ");
    let r = ffz::parse_room(include_str!("../../../fixtures/ffz_room.json")).unwrap();
    assert_eq!(r["pajaW"].image_url, "https://cdn.frankerfacez.com/emote/5/animated/2");
}

fn set(provider: &'static str, priority: u8, scope: EmoteScope, m: EmoteMap) -> EmoteSetLoaded {
    EmoteSetLoaded { provider, priority, scope, emotes: Arc::new(m), error: None }
}

/// Порядок Leafyrino: FFZ канала → BTTV канала → 7TV канала → FFZ глоб. → BTTV глоб. → 7TV глоб.
#[test]
fn index_priority_like_leafyrino() {
    let mut ix = EmoteIndex::default();
    let room = || EmoteScope::Room("1".into());
    // набор добавляется в любом порядке — результат зависит только от приоритета
    ix.apply(&set("7tv", 30, EmoteScope::Global, seventv::parse_set(r#"{"emotes":[{"id":"7g","name":"X"},{"id":"7g2","name":"OnlySeven"}]}"#).unwrap()));
    ix.apply(&set("bttv", 20, room(), bttv::parse_user(r#"{"channelEmotes":[{"id":"bc","code":"X"},{"id":"bc2","code":"Y"}]}"#).unwrap()));
    ix.apply(&set(
        "ffz",
        10,
        EmoteScope::Global,
        ffz::parse_global(r#"{"default_sets":[1],"sets":{"1":{"id":1,"emoticons":[{"id":1,"name":"Y"},{"id":2,"name":"Z"}]}}}"#).unwrap(),
    ));
    ix.apply(&set("7tv", 30, room(), seventv::parse_user(r#"{"emote_set":{"emotes":[{"id":"7c","name":"Z"}]}}"#).unwrap()));
    assert_eq!(ix.find(Some("1"), "X").unwrap().id, "bc", "BTTV канала раньше 7TV глобального");
    assert_eq!(ix.find(Some("1"), "Z").unwrap().id, "7c", "любой канальный раньше любого глобального");
    assert_eq!(ix.find(Some("2"), "Z").unwrap().id, "2", "в другом канале — FFZ глобальный");
    assert_eq!(ix.find(None, "X").unwrap().id, "7g");
    assert_eq!(ix.find(None, "OnlySeven").unwrap().provider, "7tv");
    // повторная загрузка заменяет набор, ошибка — не трогает старый
    ix.apply(&set("bttv", 20, room(), EmoteMap::new()));
    assert_eq!(ix.find(Some("1"), "X").unwrap().id, "7g");
    let mut err = set("7tv", 30, EmoteScope::Global, EmoteMap::new());
    err.error = Some("сеть".into());
    ix.apply(&err);
    assert_eq!(ix.find(None, "X").unwrap().id, "7g");
}
