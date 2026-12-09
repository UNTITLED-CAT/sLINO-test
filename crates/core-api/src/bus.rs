//! Виды связи 1–3: события, запрос → ответ, общее состояние.

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use tokio::sync::{mpsc, oneshot};

use crate::stream::StreamHub;

/// Событие: один отправитель, много подписчиков.
pub trait Event: Send + Sync + 'static {
    const NAME: &'static str;
}

/// Запрос с типизированным ответом.
pub trait Request: Send + 'static {
    const NAME: &'static str;
    type Response: Send + 'static;
}

pub type AnyArc = Arc<dyn Any + Send + Sync>;
pub type AnyBox = Box<dyn Any + Send>;

/// Конверт в очереди модуля.
pub enum Envelope {
    Event { name: &'static str, from: &'static str, payload: AnyArc },
    Request { name: &'static str, from: &'static str, payload: AnyBox, reply: oneshot::Sender<AnyBox> },
}

impl Envelope {
    pub fn name(&self) -> &'static str {
        match self {
            Envelope::Event { name, .. } | Envelope::Request { name, .. } => name,
        }
    }

    pub fn from(&self) -> &'static str {
        match self {
            Envelope::Event { from, .. } | Envelope::Request { from, .. } => from,
        }
    }

    /// Событие нужного типа, если конверт — оно.
    pub fn event<E: Event>(&self) -> Option<&E> {
        match self {
            Envelope::Event { name, payload, .. } if *name == E::NAME => payload.downcast_ref::<E>(),
            _ => None,
        }
    }

    /// Забрать запрос нужного типа; иначе вернуть конверт обратно.
    pub fn into_request<R: Request>(self) -> std::result::Result<(R, Replier<R>), Envelope> {
        match self {
            Envelope::Request { name, from, payload, reply } if name == R::NAME => match payload.downcast::<R>() {
                Ok(req) => Ok((*req, Replier { tx: reply, _p: std::marker::PhantomData })),
                Err(payload) => Err(Envelope::Request { name, from, payload, reply }),
            },
            other => Err(other),
        }
    }
}

/// Отправка ответа на запрос.
pub struct Replier<R: Request> {
    tx: oneshot::Sender<AnyBox>,
    _p: std::marker::PhantomData<R>,
}

impl<R: Request> Replier<R> {
    pub fn send(self, response: R::Response) {
        let _ = self.tx.send(Box::new(response));
    }
}

/// То, что рантайм даёт модулям. Модули зависят только от этого трейта, а не от реализации.
pub trait Kernel: Send + Sync + 'static {
    fn publish(&self, from: &'static str, name: &'static str, payload: AnyArc);
    fn request(&self, from: &'static str, name: &'static str, payload: AnyBox) -> Result<oneshot::Receiver<AnyBox>>;
    fn state_get(&self, from: &'static str, key: &'static str) -> Option<AnyArc>;
    fn state_set(&self, from: &'static str, key: &'static str, value: AnyArc);
    fn streams(&self) -> &StreamHub;
    fn data_dir(&self) -> PathBuf;
    fn note_received(&self, module: &'static str, env: &Envelope, queue_len: usize);
    fn report_json(&self) -> serde_json::Value;
}

/// Очередь модуля.
pub struct Inbox {
    pub(crate) rx: mpsc::UnboundedReceiver<Envelope>,
}

impl Inbox {
    pub fn new(rx: mpsc::UnboundedReceiver<Envelope>) -> Self {
        Self { rx }
    }
}

/// Контекст модуля: всё общение с ядром идёт через него и попадает в трассировку.
pub struct Ctx {
    pub module: &'static str,
    kernel: Arc<dyn Kernel>,
    inbox: Inbox,
}

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

impl Ctx {
    pub fn new(module: &'static str, kernel: Arc<dyn Kernel>, inbox: Inbox) -> Self {
        Self { module, kernel, inbox }
    }

    /// Следующий конверт из очереди (None — ядро остановлено).
    pub async fn recv(&mut self) -> Option<Envelope> {
        let env = self.inbox.rx.recv().await?;
        self.kernel.note_received(self.module, &env, self.inbox.rx.len());
        Some(env)
    }

    pub fn emit<E: Event>(&self, event: E) {
        self.kernel.publish(self.module, E::NAME, Arc::new(event));
    }

    /// Запрос к модулю, который его обслуживает. Таймаут 10 с.
    pub async fn call<R: Request>(&self, req: R) -> Result<R::Response> {
        let rx = self.kernel.request(self.module, R::NAME, Box::new(req))?;
        let any = tokio::time::timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| anyhow!("запрос {} не получил ответа за {:?}", R::NAME, REQUEST_TIMEOUT))?
            .map_err(|_| anyhow!("модуль, обслуживающий {}, закрыл ответ", R::NAME))?;
        any.downcast::<R::Response>().map(|b| *b).map_err(|_| anyhow!("ответ на {} другого типа", R::NAME))
    }

    /// Чтение общего состояния (снимок).
    pub fn read<T: Any + Send + Sync>(&self, key: &'static str) -> Option<Arc<T>> {
        self.kernel.state_get(self.module, key)?.downcast::<T>().ok()
    }

    /// Запись общего состояния: разрешена только владельцу ключа (`writes` в шапке).
    pub fn write<T: Any + Send + Sync>(&self, key: &'static str, value: T) {
        self.kernel.state_set(self.module, key, Arc::new(value));
    }

    pub fn streams(&self) -> &StreamHub {
        self.kernel.streams()
    }

    pub fn data_dir(&self) -> PathBuf {
        self.kernel.data_dir()
    }

    pub fn kernel(&self) -> Arc<dyn Kernel> {
        self.kernel.clone()
    }

    /// Ручка для запросов из отдельных задач (несколько запросов сразу, не держа очередь модуля).
    /// Запросы идут от имени модуля и проверяются по его шапке так же, как `call`.
    pub fn caller(&self) -> Caller {
        Caller { module: self.module, kernel: self.kernel.clone() }
    }
}

#[derive(Clone)]
pub struct Caller {
    pub module: &'static str,
    kernel: Arc<dyn Kernel>,
}

impl Caller {
    pub async fn call<R: Request>(&self, req: R) -> Result<R::Response> {
        let rx = self.kernel.request(self.module, R::NAME, Box::new(req))?;
        let any = tokio::time::timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| anyhow!("запрос {} не получил ответа за {:?}", R::NAME, REQUEST_TIMEOUT))?
            .map_err(|_| anyhow!("модуль, обслуживающий {}, закрыл ответ", R::NAME))?;
        any.downcast::<R::Response>().map(|b| *b).map_err(|_| anyhow!("ответ на {} другого типа", R::NAME))
    }

    pub fn read<T: Any + Send + Sync>(&self, key: &'static str) -> Option<Arc<T>> {
        self.kernel.state_get(self.module, key)?.downcast::<T>().ok()
    }
}

/// Запрос отчёта проверочной части (обслуживает ядро-рантайм через модуль inspector).
pub struct InspectReport;
impl Request for InspectReport {
    const NAME: &'static str = "inspector.report";
    type Response = serde_json::Value;
}
