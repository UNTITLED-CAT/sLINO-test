//! Схема настроек: ядро описывает, ЧТО можно настроить, интерфейс по ней рисует страницу.
//!
//! Простые поля (переключатель, число, строка, выбор, цвет, клавиша) и коллекции (список,
//! таблица записей, словарь) интерфейс рисует сам, без своего кода под каждое поле.
//! Сложное, что полем не описать (дерево условий, профили с миграцией, вход), схема лишь
//! называет: `Custom { component }`, а редактор под это имя делает интерфейс.
//!
//! Значения не лежат в схеме: их отдают обычные запросы (`settings.get`, состояние профиля),
//! а пишут `settings.set` / `profiles.set` по ключу поля.

use serde::Serialize;
use ts_rs::TS;

/// Чьё это значение: общее для всего приложения или своё у каждого профиля.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Scope {
    /// `settings.get` / `settings.set`.
    App,
    /// Активный профиль: состояние `profiles.active`, запись `profiles.set`.
    Profile,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
}

/// Вид поля. Интерфейс обязан уметь рисовать все варианты, кроме `Custom`, где он рисует
/// компонент по имени (или заглушку «редактор ещё не сделан»).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum FieldKind {
    Bool,
    Int {
        min: Option<i32>,
        max: Option<i32>,
        /// Единица для подписи: «сообщений», «с».
        unit: Option<String>,
    },
    Text {
        placeholder: Option<String>,
        max_len: Option<u32>,
    },
    Choice {
        options: Vec<ChoiceOption>,
    },
    /// `#rrggbb` или `#rrggbbaa`.
    Color,
    /// Сочетание клавиш, например `Ctrl+K`.
    Hotkey,
    /// Список однородных значений (игнорируемые логины).
    List {
        item: Box<FieldKind>,
        item_label: String,
    },
    /// Список записей: строка = запись, столбец = поле записи (хайлайты).
    Table {
        columns: Vec<Field>,
        /// Подпись кнопки добавления: «Добавить хайлайт».
        add_label: String,
    },
    /// Словарь «ключ → значение» (свои цвета ников: логин → цвет).
    Map {
        key: Box<FieldKind>,
        key_label: String,
        value: Box<FieldKind>,
        value_label: String,
    },
    /// Редактор, который интерфейс делает сам: `condition`, `watch_rules`, `profiles`, `accounts`.
    Custom {
        component: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Field {
    /// Имя поля в JSON значения (в таблице — имя поля записи).
    pub key: String,
    pub label: String,
    pub hint: Option<String>,
    pub kind: FieldKind,
    /// Можно не заполнять (в таблице — ячейка может быть пустой).
    pub optional: bool,
    /// Значение для новой строки таблицы (иначе интерфейс берёт пустое по виду поля).
    #[ts(type = "unknown")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Section {
    pub id: String,
    pub title: String,
    pub scope: Scope,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct SettingsSchema {
    /// Версия формата схемы: растёт при несовместимых изменениях.
    pub version: u32,
    pub sections: Vec<Section>,
}

pub const SCHEMA_VERSION: u32 = 1;

// ---- короткие конструкторы, чтобы схема читалась как список ----

impl Field {
    pub fn new(key: &str, label: &str, kind: FieldKind) -> Self {
        Self { key: key.into(), label: label.into(), hint: None, kind, optional: false, default: None }
    }
    pub fn default(mut self, v: serde_json::Value) -> Self {
        self.default = Some(v);
        self
    }
    pub fn hint(mut self, h: &str) -> Self {
        self.hint = Some(h.into());
        self
    }
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

impl FieldKind {
    pub fn int(min: i32, max: i32, unit: &str) -> Self {
        FieldKind::Int { min: Some(min), max: Some(max), unit: (!unit.is_empty()).then(|| unit.into()) }
    }
    pub fn text() -> Self {
        FieldKind::Text { placeholder: None, max_len: None }
    }
    pub fn custom(component: &str) -> Self {
        FieldKind::Custom { component: component.into() }
    }
    pub fn choice(options: &[(&str, &str)]) -> Self {
        FieldKind::Choice { options: options.iter().map(|(v, l)| ChoiceOption { value: (*v).into(), label: (*l).into() }).collect() }
    }
}

impl Section {
    pub fn new(id: &str, title: &str, scope: Scope, fields: Vec<Field>) -> Self {
        Self { id: id.into(), title: title.into(), scope, fields }
    }
}

impl SettingsSchema {
    /// Все ключи верхнего уровня раздела данного вида (для проверки, что схема и структура совпадают).
    pub fn keys(&self, scope: Scope) -> Vec<&str> {
        self.sections.iter().filter(|s| s.scope == scope).flat_map(|s| s.fields.iter().map(|f| f.key.as_str())).collect()
    }
}
