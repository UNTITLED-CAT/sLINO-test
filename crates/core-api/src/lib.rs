//! Контракты ядра sLINO: шапка модуля, виды связи, типы сообщений шины.
//! Этот crate меняется редко: любое изменение = проверка всех модулей.

pub mod bus;
pub mod emotes;
pub mod manifest;
pub mod pipeline;
pub mod schema;
pub mod stream;

/// Журнал: модули пишут через `core_api::log::{info, warn, error}`; куда писать, решает Bootstrap.
/// Токены и строки IRC целиком в журнал не попадают.
pub use log;

pub use bus::{Caller, Ctx, Envelope, Event, Inbox, Request};
pub use manifest::{Manifest, StepDecl};
pub use stream::{StreamHub, StreamSubscriber};

use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Модуль ядра. Каждый модуль — актор: одна задача tokio со своей очередью.
pub trait Module: Send + 'static {
    fn manifest(&self) -> &'static Manifest;
    /// Запуск: модуль получает контекст и крутит свой цикл до закрытия очереди.
    fn run(self: Box<Self>, ctx: Ctx) -> BoxFuture<anyhow::Result<()>>;
}

/// Шапка модуля. Объявляет все взаимодействия, проверочная часть сверяет их с реальностью.
///
/// ```ignore
/// core_api::module! {
///     static MANIFEST = {
///         name: "twitch-irc",
///         depends_on: ["accounts"],
///         emits: ["irc.message"],
///         listens: ["profiles.switched"],
///         serves: ["irc.send"],
///         calls: ["accounts.get_token"],
///         reads: ["profiles.active"],
///         writes: [],
///         streams: [],
///     }
/// }
/// ```
#[macro_export]
macro_rules! module {
    (static $id:ident = {
        name: $name:expr,
        depends_on: [$($dep:expr),* $(,)?],
        emits: [$($emit:expr),* $(,)?],
        listens: [$($listen:expr),* $(,)?],
        serves: [$($serve:expr),* $(,)?],
        calls: [$($call:expr),* $(,)?],
        reads: [$($read:expr),* $(,)?],
        writes: [$($write:expr),* $(,)?],
        streams: [$($stream:expr),* $(,)?]
        $(, steps: [$($step:expr),* $(,)?])? $(,)?
    }) => {
        pub static $id: $crate::Manifest = $crate::Manifest {
            name: $name,
            version: env!("CARGO_PKG_VERSION"),
            crate_name: env!("CARGO_PKG_NAME"),
            depends_on: &[$($dep),*],
            emits: &[$($emit),*],
            listens: &[$($listen),*],
            serves: &[$($serve),*],
            calls: &[$($call),*],
            reads: &[$($read),*],
            writes: &[$($write),*],
            streams: &[$($stream),*],
            steps: &[$($($step),*)?],
        };
    };
}
