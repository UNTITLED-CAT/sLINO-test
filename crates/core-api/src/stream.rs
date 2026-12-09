//! Вид связи 4: потоки высокочастотных данных к мостам интерфейса.
//! Семантика как у Tauri Channels: упорядоченно, пачками. Мост Tauri просто
//! перекладывает пачку в `tauri::ipc::Channel`, CLI печатает её.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::mpsc;

/// Пачка отправляется по таймеру или по размеру — что раньше.
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(16);
pub const MAX_BATCH: usize = 100;

#[derive(Debug, Default, Clone, Serialize)]
pub struct StreamStats {
    pub owner: &'static str,
    pub item_type: &'static str,
    pub items: u64,
    pub batches: u64,
    pub max_batch: usize,
    pub subscribers: Vec<&'static str>,
    pub dropped_batches: u64,
}

struct Core<T> {
    buffer: Mutex<Vec<T>>,
    subs: Mutex<Vec<(&'static str, mpsc::Sender<Arc<Vec<T>>>)>>,
    stats: Mutex<StreamStats>,
    first_pending: Mutex<Option<Instant>>,
}

impl<T: Send + Sync + 'static> Core<T> {
    fn flush(&self) {
        let batch: Vec<T> = {
            let mut buf = self.buffer.lock().unwrap();
            if buf.is_empty() {
                return;
            }
            std::mem::take(&mut *buf)
        };
        *self.first_pending.lock().unwrap() = None;
        let n = batch.len();
        let batch = Arc::new(batch);
        let mut dropped = 0;
        {
            let mut subs = self.subs.lock().unwrap();
            subs.retain(|(_, tx)| !tx.is_closed());
            for (_, tx) in subs.iter() {
                if tx.try_send(batch.clone()).is_err() {
                    dropped += 1;
                }
            }
        }
        let mut st = self.stats.lock().unwrap();
        st.items += n as u64;
        st.batches += 1;
        st.max_batch = st.max_batch.max(n);
        st.dropped_batches += dropped;
    }
}

/// Отправляющий конец потока.
pub struct StreamSink<T> {
    core: Arc<Core<T>>,
}

impl<T: Send + Sync + 'static> StreamSink<T> {
    pub fn push(&self, item: T) {
        let full = {
            let mut buf = self.core.buffer.lock().unwrap();
            buf.push(item);
            buf.len() >= MAX_BATCH
        };
        {
            let mut fp = self.core.first_pending.lock().unwrap();
            if fp.is_none() {
                *fp = Some(Instant::now());
            }
        }
        if full {
            self.core.flush();
        }
    }

    pub fn flush(&self) {
        self.core.flush();
    }
}

impl<T> Clone for StreamSink<T> {
    fn clone(&self) -> Self {
        Self { core: self.core.clone() }
    }
}

/// Принимающий конец: пачки элементов.
pub type StreamSubscriber<T> = mpsc::Receiver<Arc<Vec<T>>>;

trait AnyCore: Send + Sync {
    fn stats(&self) -> StreamStats;
    fn as_any(&self) -> &dyn Any;
}

impl<T: Send + Sync + 'static> AnyCore for Arc<Core<T>> {
    fn stats(&self) -> StreamStats {
        let mut st = self.stats.lock().unwrap().clone();
        st.subscribers = self.subs.lock().unwrap().iter().map(|(n, _)| *n).collect();
        st
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Реестр потоков ядра.
#[derive(Default)]
pub struct StreamHub {
    streams: Mutex<HashMap<&'static str, Box<dyn AnyCore>>>,
}

impl StreamHub {
    /// Открыть поток (делает владелец). Запускает таймер пачек.
    pub fn open<T: Send + Sync + 'static>(&self, name: &'static str, owner: &'static str) -> StreamSink<T> {
        let core = Arc::new(Core::<T> {
            buffer: Mutex::new(Vec::new()),
            subs: Mutex::new(Vec::new()),
            stats: Mutex::new(StreamStats {
                owner,
                item_type: std::any::type_name::<T>(),
                ..Default::default()
            }),
            first_pending: Mutex::new(None),
        });
        let weak = Arc::downgrade(&core);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut tick = tokio::time::interval(FLUSH_INTERVAL);
                loop {
                    tick.tick().await;
                    match weak.upgrade() {
                        Some(core) => core.flush(),
                        None => break,
                    }
                }
            });
        }
        self.streams.lock().unwrap().insert(name, Box::new(core.clone()));
        StreamSink { core }
    }

    /// Подписаться на поток (делает мост). None — потока нет или тип другой.
    pub fn subscribe<T: Send + Sync + 'static>(&self, name: &'static str, subscriber: &'static str) -> Option<StreamSubscriber<T>> {
        let streams = self.streams.lock().unwrap();
        let core = streams.get(name)?.as_any().downcast_ref::<Arc<Core<T>>>()?;
        let (tx, rx) = mpsc::channel(1024);
        core.subs.lock().unwrap().push((subscriber, tx));
        Some(rx)
    }

    pub fn stats(&self) -> Vec<(&'static str, StreamStats)> {
        let streams = self.streams.lock().unwrap();
        let mut v: Vec<_> = streams.iter().map(|(n, c)| (*n, c.stats())).collect();
        v.sort_by_key(|(n, _)| *n);
        v
    }
}
