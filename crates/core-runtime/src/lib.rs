//! Центральная часть (реализация): реестр модулей, порядок запуска, маршрутизация
//! событий и запросов, общее состояние, перехват паник, трассировка для проверочной части.
//! Свободно меняется, пока не тронуты контракты `core-api`.

use std::collections::{BTreeMap, HashMap};
use std::panic::AssertUnwindSafe;

pub mod logfile;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use anyhow::{anyhow, bail, Result};
use core_api::bus::{AnyArc, AnyBox, Kernel};
use core_api::{Ctx, Envelope, Inbox, Manifest, Module, StreamHub};
use futures_util::FutureExt;
use inspector::{EdgeKey, ModuleRuntime, Snapshot, Violation};
use tokio::sync::{mpsc, oneshot};

struct Route {
    module: &'static str,
    tx: mpsc::UnboundedSender<Envelope>,
}

#[derive(Default)]
struct Trace {
    edges: HashMap<EdgeKey, u64>,
    violations: HashMap<(String, String, String), u64>,
    modules: BTreeMap<String, ModuleRuntime>,
}

pub struct Runtime {
    manifests: Vec<&'static Manifest>,
    by_name: HashMap<&'static str, &'static Manifest>,
    init_order: Vec<&'static str>,
    listeners: HashMap<&'static str, Vec<Route>>,
    servers: HashMap<&'static str, Route>,
    state: RwLock<HashMap<&'static str, AnyArc>>,
    state_owner: HashMap<&'static str, &'static str>,
    trace: Mutex<Trace>,
    streams: StreamHub,
    data_dir: PathBuf,
    started: Instant,
    /// Счётчик записей состояния: модули ждут по нему, пока владельцы ключей из `reads` их не заполнят.
    state_rev: tokio::sync::watch::Sender<u64>,
}

/// Сколько модуль ждёт при старте ключи из `reads`, прежде чем запуститься без них.
pub const STATE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn key(from: &str, to: &str, kind: &str, name: &str) -> EdgeKey {
    EdgeKey { from: from.into(), to: to.into(), kind: kind.into(), name: name.into() }
}

impl Runtime {
    /// Ждёт, пока ключи из `reads` модуля, у которых есть владелец, будут записаны (не дольше `STATE_WAIT`).
    async fn wait_reads(&self, name: &'static str) {
        let Some(m) = self.by_name.get(name) else { return };
        let keys: Vec<&'static str> = m.reads.iter().copied().filter(|k| self.state_owner.get(k).is_some_and(|o| *o != name)).collect();
        if keys.is_empty() {
            return;
        }
        let mut rx = self.state_rev.subscribe();
        let ready = |rt: &Self| {
            let st = rt.state.read().unwrap();
            keys.iter().all(|k| st.contains_key(k))
        };
        let wait = async {
            while !ready(self) {
                if rx.changed().await.is_err() {
                    return;
                }
            }
        };
        if tokio::time::timeout(STATE_WAIT, wait).await.is_err() {
            let st = self.state.read().unwrap();
            let missing: Vec<_> = keys.iter().filter(|k| !st.contains_key(*k)).collect();
            core_api::log::warn!("модуль {name}: не дождался состояния {missing:?}, запускаюсь без него");
        }
    }

    fn violation(&self, module: &str, kind: &str, name: &str) {
        let mut t = self.trace.lock().unwrap();
        let n = t.violations.entry((module.into(), kind.into(), name.into())).or_default();
        *n += 1;
        if *n == 1 {
            core_api::log::warn!("нарушение шапки: {module} {kind} {name}");
        }
    }

    fn edge(&self, k: EdgeKey) {
        *self.trace.lock().unwrap().edges.entry(k).or_default() += 1;
    }

    fn set_status(&self, module: &str, status: String) {
        self.trace.lock().unwrap().modules.entry(module.into()).or_default().status = status;
    }

    pub fn manifests(&self) -> &[&'static Manifest] {
        &self.manifests
    }

    pub fn init_order(&self) -> &[&'static str] {
        &self.init_order
    }

    pub fn module_status(&self, name: &str) -> Option<String> {
        self.trace.lock().unwrap().modules.get(name).map(|m| m.status.clone())
    }
}

impl Kernel for Runtime {
    fn publish(&self, from: &'static str, name: &'static str, payload: AnyArc) {
        if let Some(m) = self.by_name.get(from) {
            if !m.emits.contains(&name) {
                self.violation(from, "undeclared_emit", name);
            }
        }
        if let Some(routes) = self.listeners.get(name) {
            for r in routes {
                if r.tx.send(Envelope::Event { name, from, payload: payload.clone() }).is_ok() {
                    self.edge(key(from, r.module, "event", name));
                }
            }
        }
    }

    fn request(&self, from: &'static str, name: &'static str, payload: AnyBox) -> Result<oneshot::Receiver<AnyBox>> {
        if let Some(m) = self.by_name.get(from) {
            if !m.calls.contains(&name) {
                self.violation(from, "undeclared_call", name);
            }
        }
        let route = self.servers.get(name).ok_or_else(|| anyhow!("запрос {} никто не обслуживает", name))?;
        let (tx, rx) = oneshot::channel();
        route.tx.send(Envelope::Request { name, from, payload, reply: tx }).map_err(|_| anyhow!("модуль {} остановлен", route.module))?;
        self.edge(key(from, route.module, "request", name));
        Ok(rx)
    }

    fn state_get(&self, from: &'static str, key_: &'static str) -> Option<AnyArc> {
        if let Some(m) = self.by_name.get(from) {
            if !m.reads.contains(&key_) && !m.writes.contains(&key_) {
                self.violation(from, "undeclared_read", key_);
            }
        }
        let v = self.state.read().unwrap().get(key_).cloned();
        if let (Some(_), Some(owner)) = (&v, self.state_owner.get(key_)) {
            if *owner != from {
                self.edge(key(owner, from, "state_read", key_));
            }
        }
        v
    }

    fn state_set(&self, from: &'static str, key_: &'static str, value: AnyArc) {
        let is_metrics = key_.strip_prefix("metrics.").is_some_and(|m| m == from);
        let owner = self.state_owner.get(key_).copied();
        if !is_metrics && owner != Some(from) {
            self.violation(from, "write_not_owner", key_);
            return;
        }
        self.state.write().unwrap().insert(key_, value);
        self.state_rev.send_modify(|r| *r += 1);
    }

    fn streams(&self) -> &StreamHub {
        &self.streams
    }

    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }

    fn note_received(&self, module: &'static str, env: &Envelope, queue_len: usize) {
        if let Some(m) = self.by_name.get(module) {
            let declared = match env {
                Envelope::Event { name, .. } => m.listens.contains(name),
                Envelope::Request { name, .. } => m.serves.contains(name),
            };
            if !declared {
                self.violation(module, "undeclared_receive", env.name());
            }
        }
        let mut t = self.trace.lock().unwrap();
        let e = t.modules.entry(module.into()).or_default();
        e.received += 1;
        e.max_queue = e.max_queue.max(queue_len);
    }

    fn report_json(&self) -> serde_json::Value {
        let state = self.state.read().unwrap();
        let metrics: BTreeMap<String, serde_json::Value> = state
            .iter()
            .filter(|(k, _)| k.starts_with("metrics."))
            .filter_map(|(k, v)| v.downcast_ref::<serde_json::Value>().map(|j| (k.to_string(), j.clone())))
            .collect();
        drop(state);
        let t = self.trace.lock().unwrap();
        let streams = serde_json::to_value(self.streams.stats().into_iter().map(|(n, s)| (n.to_string(), s)).collect::<BTreeMap<_, _>>()).unwrap_or_default();
        let snap = Snapshot {
            manifests: self.manifests.clone(),
            init_order: self.init_order.clone(),
            actual_edges: &t.edges,
            violations: t.violations.iter().map(|((m, k, n), c)| Violation { module: m.clone(), kind: k.clone(), name: n.clone(), count: *c }).collect(),
            modules: t.modules.clone(),
            streams,
            metrics,
            uptime_ms: self.started.elapsed().as_millis(),
        };
        inspector::report(&snap)
    }
}

/// Сборка ядра: Bootstrap регистрирует модули, затем `start`.
pub struct Builder {
    modules: Vec<Box<dyn Module>>,
    data_dir: PathBuf,
}

impl Builder {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { modules: Vec::new(), data_dir }
    }

    pub fn module(mut self, m: impl Module) -> Self {
        self.modules.push(Box::new(m));
        self
    }

    /// Проверить шапки, построить маршруты, запустить модули в порядке зависимостей.
    pub fn start(self) -> Result<Arc<Runtime>> {
        let manifests: Vec<&'static Manifest> = self.modules.iter().map(|m| m.manifest()).collect();
        let mut by_name = HashMap::new();
        for m in &manifests {
            if by_name.insert(m.name, *m).is_some() {
                bail!("два модуля с именем {}", m.name);
            }
        }
        let init_order = inspector::init_order(&manifests).map_err(|e| anyhow!(e))?;

        let mut inboxes: HashMap<&'static str, (mpsc::UnboundedSender<Envelope>, Option<mpsc::UnboundedReceiver<Envelope>>)> = HashMap::new();
        for m in &manifests {
            let (tx, rx) = mpsc::unbounded_channel();
            inboxes.insert(m.name, (tx, Some(rx)));
        }
        let mut listeners: HashMap<&'static str, Vec<Route>> = HashMap::new();
        let mut servers: HashMap<&'static str, Route> = HashMap::new();
        let mut state_owner = HashMap::new();
        for m in &manifests {
            let tx = &inboxes[m.name].0;
            for l in m.listens {
                listeners.entry(l).or_default().push(Route { module: m.name, tx: tx.clone() });
            }
            for s in m.serves {
                if servers.insert(s, Route { module: m.name, tx: tx.clone() }).is_some() {
                    bail!("запрос {} обслуживают два модуля", s);
                }
            }
            for w in m.writes {
                if state_owner.insert(*w, m.name).is_some() {
                    bail!("ключом {} владеют два модуля", w);
                }
            }
        }

        let rt = Arc::new(Runtime {
            manifests: manifests.clone(),
            by_name,
            init_order: init_order.clone(),
            listeners,
            servers,
            state: RwLock::new(HashMap::new()),
            state_owner,
            trace: Mutex::new(Trace::default()),
            streams: StreamHub::default(),
            data_dir: self.data_dir,
            started: Instant::now(),
            state_rev: tokio::sync::watch::channel(0).0,
        });

        let mut modules: HashMap<&'static str, Box<dyn Module>> = self.modules.into_iter().map(|m| (m.manifest().name, m)).collect();
        // Отправители держит только рантайм (маршруты); локальные копии отпускаем.
        let mut receivers: HashMap<&'static str, mpsc::UnboundedReceiver<Envelope>> = inboxes.iter_mut().map(|(n, (_, rx))| (*n, rx.take().unwrap())).collect();
        drop(inboxes);
        for name in &init_order {
            let module = modules.remove(name).unwrap();
            let rx = receivers.remove(name).unwrap();
            let kernel: Arc<dyn Kernel> = rt.clone();
            let ctx = Ctx::new(name, kernel, Inbox::new(rx));
            rt.set_status(name, "running".into());
            core_api::log::info!("модуль {name} запущен");
            let rt2 = rt.clone();
            let name: &'static str = name;
            tokio::spawn(async move {
                // Модули стартуют параллельно; без ожидания читатель мог взять пустое состояние
                // раньше, чем владелец его записал (чат не подключался до смены профиля).
                rt2.wait_reads(name).await;
                let res = AssertUnwindSafe(module.run(ctx)).catch_unwind().await;
                let status = match res {
                    Ok(Ok(())) => "finished".to_string(),
                    Ok(Err(e)) => format!("failed: {e:#}"),
                    Err(p) => {
                        let msg =
                            p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "паника".into());
                        format!("panicked: {msg}")
                    }
                };
                if status == "finished" {
                    core_api::log::info!("модуль {name}: {status}");
                } else {
                    core_api::log::error!("модуль {name}: {status}");
                }
                rt2.set_status(name, status);
            });
        }
        Ok(rt)
    }
}
