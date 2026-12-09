//! Схема настроек модуля user: общие настройки приложения и данные профиля.
//! Тест ниже следит, чтобы каждое поле `Settings` и каждый `SETTABLE_KEYS` профиля были в схеме и наоборот.

use core_api::schema::{Field, FieldKind as K, Scope, Section, SettingsSchema, SCHEMA_VERSION};
use core_api::Request;

pub fn schema() -> SettingsSchema {
    let color = || K::Color;
    let condition = || K::custom("condition");
    SettingsSchema {
        version: SCHEMA_VERSION,
        sections: vec![
            Section::new(
                "chat",
                "Лента",
                Scope::App,
                vec![
                    Field::new("timestamps", "Показывать время", K::Bool),
                    Field::new("timestamp_format", "Формат времени", K::Text { placeholder: Some("%H:%M".into()), max_len: Some(32) })
                        .hint("strftime: %H часы, %M минуты, %S секунды"),
                    Field::new("badges", "Показывать бейджи", K::Bool),
                    Field::new("colorize_nicknames", "Цветные ники", K::Bool).hint("Если у пользователя нет своего цвета — цвет из палитры Twitch"),
                    Field::new("max_messages", "Сообщений в памяти на канал", K::int(100, 10_000, "сообщений")),
                    Field::new("history_on_join", "Подгружать недавние сообщения", K::Bool)
                        .hint("При входе в канал: сообщения, написанные до запуска (сервис recent-messages)"),
                    Field::new("history_limit", "Сколько недавних сообщений", K::int(10, 800, "сообщений")),
                ],
            ),
            Section::new(
                "highlights_app",
                "Подсветка: общее",
                Scope::App,
                vec![
                    Field::new("highlight_self", "Подсвечивать упоминания своего ника", K::Bool),
                    Field::new("self_highlight_color", "Цвет упоминания", color()),
                    Field::new("max_highlight_colors", "Сколько цветов полосами", K::int(1, 8, "")),
                ],
            ),
            Section::new(
                "user_notes",
                "Заметки о пользователях",
                Scope::App,
                vec![Field::new(
                    "user_notes",
                    "Заметки",
                    K::Map { key: Box::new(K::text()), key_label: "Логин".into(), value: Box::new(K::text()), value_label: "Заметка".into() },
                )
                .hint("Общие для всех профилей. Пишутся и в карточке пользователя.")],
            ),
            Section::new(
                "console",
                "Консоль (slino.exe)",
                Scope::App,
                vec![Field::new("colors", "Цвета", K::Bool), Field::new("links", "Кликабельные ссылки (OSC 8)", K::Bool)],
            ),
            Section::new(
                "highlights",
                "Хайлайты профиля",
                Scope::Profile,
                vec![Field::new(
                    "highlights",
                    "Правила",
                    K::Table {
                        columns: vec![
                            Field::new("pattern", "Слово или выражение", K::text()).default(serde_json::json!("слово")),
                            Field::new("regex", "Regex", K::Bool),
                            Field::new("case_sensitive", "С учётом регистра", K::Bool),
                            Field::new("color", "Цвет", color()),
                            Field::new("sound", "Звук", K::Bool),
                            Field::new("alert", "Оповещение", K::Bool),
                            Field::new("condition", "Условие", condition())
                                .hint("Срабатывать, только если условие выполнено. Например: НЕ автор ∈ [nightbot]")
                                .optional(),
                        ],
                        add_label: "Добавить хайлайт".into(),
                    },
                )],
            ),
            Section::new(
                "watch_rules",
                "Уведомления",
                Scope::Profile,
                vec![Field::new(
                    "watch_rules",
                    "Правила",
                    K::Table {
                        columns: vec![
                            Field::new("name", "Название", K::text()).default(serde_json::json!("Новое правило")),
                            Field::new("signal", "Сигнал", K::choice(&[("activity", "□ активность"), ("ping", "▷ пинг")])),
                            Field::new("enabled", "Вкл", K::Bool).default(serde_json::json!(true)),
                            Field::new("cooldown_seconds", "Не чаще, раз в", K::int(0, 86_400, "с")).default(serde_json::json!(60)),
                            Field::new("channels", "Каналы", K::List { item: Box::new(K::text()), item_label: "канал".into() })
                                .hint("Пусто — все отмеченные каналы (пункт «Отслеживать» в меню канала)"),
                            Field::new("when", "Условие", condition())
                                .hint("Без условия — любое сообщение. Например: ИЛИ(автор — модератор, текст содержит «розыгрыш»)")
                                .optional(),
                        ],
                        add_label: "Добавить правило".into(),
                    },
                )],
            ),
            Section::new(
                "ignores",
                "Игнор",
                Scope::Profile,
                vec![
                    Field::new("ignored_users", "Пользователи", K::List { item: Box::new(K::text()), item_label: "логин".into() }),
                    Field::new("ignored_phrases", "Фразы", K::List { item: Box::new(K::text()), item_label: "фраза".into() }),
                ],
            ),
            Section::new(
                "user_colors",
                "Свои цвета ников",
                Scope::Profile,
                vec![Field::new(
                    "user_colors",
                    "Цвета",
                    K::Map { key: Box::new(K::text()), key_label: "Логин".into(), value: Box::new(color()), value_label: "Цвет".into() },
                )],
            ),
            // Редакторы, которые интерфейс делает сам. Ключ = имя компонента, значения в профиле нет.
            Section::new("accounts", "Аккаунты и вход", Scope::App, vec![Field::new("accounts", "Аккаунты", K::custom("accounts"))]),
            Section::new("profiles", "Профили", Scope::App, vec![Field::new("profiles", "Профили и перенос данных", K::custom("profiles"))]),
        ],
    }
}

/// Схема настроек для интерфейса.
pub struct GetSchema;
impl Request for GetSchema {
    const NAME: &'static str = "settings.schema";
    type Response = SettingsSchema;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Profile, Settings, SETTABLE_KEYS};
    use core_api::schema::FieldKind;
    use std::collections::BTreeSet;

    fn plain_keys(s: &SettingsSchema, scope: Scope) -> BTreeSet<String> {
        s.sections
            .iter()
            .filter(|x| x.scope == scope)
            .flat_map(|x| x.fields.iter())
            .filter(|f| !matches!(f.kind, FieldKind::Custom { .. }))
            .map(|f| f.key.clone())
            .collect()
    }

    #[test]
    fn schema_matches_structs() {
        let s = schema();
        let settings: BTreeSet<String> = serde_json::to_value(Settings::default()).unwrap().as_object().unwrap().keys().cloned().collect();
        assert_eq!(plain_keys(&s, Scope::App), settings, "схема и Settings разошлись");
        let profile: BTreeSet<String> = SETTABLE_KEYS.iter().map(|k| k.to_string()).collect();
        assert_eq!(plain_keys(&s, Scope::Profile), profile, "схема и поля профиля разошлись");
        // Колонки таблицы хайлайтов = поля HighlightRule.
        let rule = serde_json::to_value(crate::HighlightRule::word("a", "#ffffff")).unwrap();
        let rule_keys: BTreeSet<String> = rule.as_object().unwrap().keys().cloned().collect();
        let table = s.sections.iter().flat_map(|x| &x.fields).find(|f| f.key == "highlights").unwrap();
        let FieldKind::Table { columns, .. } = &table.kind else { panic!() };
        let cols: BTreeSet<String> = columns.iter().map(|c| c.key.clone()).collect();
        assert!(cols.iter().all(|c| c == "condition" || rule_keys.contains(c)), "{cols:?} vs {rule_keys:?}");
        let _ = Profile::default();
    }

    #[test]
    fn profile_set_by_key() {
        let p = Profile::named("a");
        let v = serde_json::json!([{"pattern": "бобр", "color": "#ff0000", "regex": false,
            "condition": {"not": {"author": ["nightbot"]}}}]);
        let next = p.with_json("highlights", v).unwrap();
        assert_eq!(next.highlights[0].condition, Some(crate::Condition::Not(Box::new(crate::Condition::Author(vec!["nightbot".into()])))));
        assert!(p.with_json("highlights", serde_json::json!([{"pattern": "x", "color": "red"}])).is_err());
        assert!(p.with_json("channels", serde_json::json!(["x"])).is_err());
        assert!(p.with_json("user_colors", serde_json::json!({"bob": "#00ff00"})).is_ok());
    }
}

#[cfg(test)]
mod export {
    /// Пример схемы для интерфейса: bindings/settings-schema.json (обновляется при cargo test, как типы ts-rs).
    #[test]
    fn export_schema_json() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings-schema.json"), serde_json::to_string_pretty(&super::schema()).unwrap() + "\n").unwrap();
    }
}
