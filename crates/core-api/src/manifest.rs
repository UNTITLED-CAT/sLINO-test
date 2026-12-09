use serde::Serialize;

/// Шапка модуля: всё, с чем модуль взаимодействует.
#[derive(Debug, Serialize)]
pub struct Manifest {
    pub name: &'static str,
    pub version: &'static str,
    pub crate_name: &'static str,
    /// Модули, которые должны стартовать раньше.
    pub depends_on: &'static [&'static str],
    /// События, которые модуль публикует (один ко многим).
    pub emits: &'static [&'static str],
    /// События, на которые модуль подписан.
    pub listens: &'static [&'static str],
    /// Запросы, на которые модуль отвечает.
    pub serves: &'static [&'static str],
    /// Запросы, которые модуль отправляет другим.
    pub calls: &'static [&'static str],
    /// Ключи общего состояния, которые модуль читает.
    pub reads: &'static [&'static str],
    /// Ключи общего состояния, которыми модуль владеет (пишет только он).
    pub writes: &'static [&'static str],
    /// Потоки данных к мостам интерфейса ("имя потока").
    pub streams: &'static [&'static str],
    /// Шаги конвейера, которые модуль добавляет.
    pub steps: &'static [StepDecl],
}

/// Объявление шага конвейера сообщений.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct StepDecl {
    pub name: &'static str,
    /// Место на ленте: меньше — раньше.
    pub order: u32,
    /// Шаги, после которых этот обязан стоять.
    pub after: &'static [&'static str],
    pub reads: &'static [&'static str],
}
