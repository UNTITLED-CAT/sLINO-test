//! Рантайм ядра: порядок запуска, маршрутизация, проверка шапок, перехват паники, пачки потоков.

use std::sync::Arc;
use std::time::Duration;

use core_api::bus::Kernel;
use core_api::{BoxFuture, Ctx, Event, Module, Request};
use core_runtime::Builder;

struct Ping(u32);
impl Event for Ping {
    const NAME: &'static str = "test.ping";
}
struct Double(u32);
impl Request for Double {
    const NAME: &'static str = "test.double";
    type Response = u32;
}

mod server {
    core_api::module! { static MANIFEST = { name: "server", depends_on: [], emits: [], listens: ["test.ping"], serves: ["test.double"], calls: [], reads: [], writes: ["test.value"], streams: ["nums"] } }
}
mod client {
    core_api::module! { static MANIFEST = { name: "client", depends_on: ["server"], emits: ["test.ping"], listens: [], serves: [], calls: ["test.double"], reads: ["test.value"], writes: [], streams: [] } }
}
mod rogue {
    core_api::module! { static MANIFEST = { name: "rogue", depends_on: [], emits: [], listens: [], serves: [], calls: [], reads: [], writes: [], streams: [] } }
}
mod cyc_a {
    core_api::module! { static MANIFEST = { name: "a", depends_on: ["b"], emits: [], listens: [], serves: [], calls: [], reads: [], writes: [], streams: [] } }
}
mod cyc_b {
    core_api::module! { static MANIFEST = { name: "b", depends_on: ["a"], emits: [], listens: [], serves: [], calls: [], reads: [], writes: [], streams: [] } }
}

struct Server;
impl Module for Server {
    fn manifest(&self) -> &'static core_api::Manifest {
        &server::MANIFEST
    }
    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let sink = ctx.streams().open::<u32>("nums", "server");
            ctx.write("test.value", 41u32);
            while let Some(env) = ctx.recv().await {
                if let Some(p) = env.event::<Ping>() {
                    for i in 0..250 {
                        sink.push(p.0 + i);
                    }
                    continue;
                }
                if let Ok((req, r)) = env.into_request::<Double>() {
                    if req.0 == 13 {
                        panic!("несчастливое число");
                    }
                    r.send(req.0 * 2);
                }
            }
            Ok(())
        })
    }
}

struct Client(tokio::sync::mpsc::UnboundedSender<u32>, tokio::sync::oneshot::Receiver<()>);
impl Module for Client {
    fn manifest(&self) -> &'static core_api::Manifest {
        &client::MANIFEST
    }
    fn run(self: Box<Self>, ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let this = *self;
            let _ = this.1.await; // тест успел подписаться на поток
            let mut v = None;
            for _ in 0..100 {
                v = ctx.read::<u32>("test.value");
                if v.is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let d = ctx.call(Double(*v.unwrap())).await?;
            this.0.send(d).unwrap();
            ctx.emit(Ping(1000));
            // запрос, на котором сервер падает: ответа нет, ошибка вместо зависания
            let r = ctx.call(Double(13)).await;
            this.0.send(if r.is_err() { 1 } else { 0 }).unwrap();
            Ok(())
        })
    }
}

/// Нарушает шапку: публикует необъявленное, пишет чужой ключ.
struct Rogue;
impl Module for Rogue {
    fn manifest(&self) -> &'static core_api::Manifest {
        &rogue::MANIFEST
    }
    fn run(self: Box<Self>, ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            ctx.emit(Ping(0));
            ctx.write("test.value", 0u32);
            Ok(())
        })
    }
}

struct Nop(&'static core_api::Manifest);
impl Module for Nop {
    fn manifest(&self) -> &'static core_api::Manifest {
        self.0
    }
    fn run(self: Box<Self>, _ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn routing_violations_panic_and_streams() {
    let dir = std::env::temp_dir().join("slino-rt-test");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (go_tx, go_rx) = tokio::sync::oneshot::channel();
    // Клиент регистрируется раньше сервера, но запускается после него (depends_on).
    let rt = Builder::new(dir).module(Client(tx, go_rx)).module(Rogue).module(Server).start().unwrap();
    assert_eq!(rt.init_order().iter().position(|n| *n == "server").unwrap() < rt.init_order().iter().position(|n| *n == "client").unwrap(), true);

    // подписка на поток до того, как клиент пошлёт Ping
    let mut sub = None;
    for _ in 0..100 {
        sub = rt.streams().subscribe::<u32>("nums", "test");
        if sub.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut sub = sub.expect("поток nums не открыт");
    go_tx.send(()).unwrap();

    let got = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
    assert_eq!(got, 82, "запрос → ответ");

    // 250 элементов приходят пачками не больше 100
    let mut total = 0;
    while total < 250 {
        let batch = tokio::time::timeout(Duration::from_secs(2), sub.recv()).await.unwrap().unwrap();
        assert!(batch.len() <= 100);
        total += batch.len();
    }

    let failed = tokio::time::timeout(Duration::from_secs(12), rx.recv()).await.unwrap().unwrap();
    assert_eq!(failed, 1, "запрос к упавшему модулю должен вернуть ошибку");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(rt.module_status("server").unwrap().starts_with("panicked: несчастливое число"));

    let report = rt.report_json();
    let problems = report["problems"].to_string();
    assert!(problems.contains("undeclared_emit") || problems.contains("manifest_violation"), "{problems}");
    assert!(problems.contains("write_not_owner"), "{problems}");
    assert!(problems.contains("module_down"), "{problems}");
    assert!(report["streams"]["nums"]["items"].as_u64().unwrap() >= 250);
}

#[tokio::test]
async fn dependency_cycle_is_rejected() {
    let err = Builder::new(std::env::temp_dir()).module(Nop(&cyc_a::MANIFEST)).module(Nop(&cyc_b::MANIFEST)).start().err().unwrap();
    assert!(err.to_string().contains("цикл"), "{err}");
}

#[tokio::test]
async fn duplicate_server_is_rejected() {
    let err = Builder::new(std::env::temp_dir()).module(Nop(&server::MANIFEST)).module(Nop(&server::MANIFEST)).start().err().unwrap();
    assert!(err.to_string().contains("server"), "{err}");
}

#[allow(dead_code)]
fn _kernel_is_object_safe(_: Arc<dyn Kernel>) {}

mod slow_owner {
    core_api::module! { static MANIFEST = { name: "slow_owner", depends_on: [], emits: [], listens: [], serves: [], calls: [], reads: [], writes: ["test.slow"], streams: [] } }
}
mod eager_reader {
    core_api::module! { static MANIFEST = { name: "eager_reader", depends_on: [], emits: [], listens: [], serves: [], calls: [], reads: ["test.slow"], writes: [], streams: [] } }
}
struct SlowOwner;
impl Module for SlowOwner {
    fn manifest(&self) -> &'static core_api::Manifest {
        &slow_owner::MANIFEST
    }
    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(200)).await; // как загрузка профилей с диска
            ctx.write("test.slow", 7u32);
            while ctx.recv().await.is_some() {}
            Ok(())
        })
    }
}
struct EagerReader(tokio::sync::oneshot::Sender<Option<u32>>);
impl Module for EagerReader {
    fn manifest(&self) -> &'static core_api::Manifest {
        &eager_reader::MANIFEST
    }
    fn run(self: Box<Self>, mut ctx: Ctx) -> BoxFuture<anyhow::Result<()>> {
        Box::pin(async move {
            let _ = self.0.send(ctx.read::<u32>("test.slow").map(|v| *v));
            while ctx.recv().await.is_some() {}
            Ok(())
        })
    }
}

/// Читатель без depends_on запускается одновременно с владельцем, но видит уже записанное состояние.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reader_waits_for_owned_state_at_start() {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let _rt = Builder::new(std::env::temp_dir()).module(EagerReader(tx)).module(SlowOwner).start().unwrap();
    let got = tokio::time::timeout(Duration::from_secs(3), rx).await.unwrap().unwrap();
    assert_eq!(got, Some(7));
}
