//! Проверочная часть: сверяет шапки модулей с фактическими связями и выдаёт отчёт в JSON.
//! Визуализация — вне приложения.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use core_api::Manifest;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeKey {
    pub from: String,
    pub to: String,
    /// event | request | state_read | state_write | stream
    pub kind: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ModuleRuntime {
    pub status: String,
    pub received: u64,
    pub max_queue: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Violation {
    pub module: String,
    pub kind: String,
    pub name: String,
    pub count: u64,
}

/// Всё, что рантайм знает к моменту отчёта.
pub struct Snapshot<'a> {
    pub manifests: Vec<&'static Manifest>,
    pub init_order: Vec<&'static str>,
    pub actual_edges: &'a HashMap<EdgeKey, u64>,
    pub violations: Vec<Violation>,
    pub modules: BTreeMap<String, ModuleRuntime>,
    pub streams: serde_json::Value,
    pub metrics: BTreeMap<String, serde_json::Value>,
    pub uptime_ms: u128,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub severity: &'static str,
    pub kind: &'static str,
    pub detail: String,
}

/// Объявленные связи: из шапок (emits↔listens, calls↔serves, reads/writes, streams).
pub fn declared_edges(manifests: &[&'static Manifest]) -> BTreeSet<EdgeKey> {
    let mut edges = BTreeSet::new();
    let mut state_owner: HashMap<&str, &str> = HashMap::new();
    for m in manifests {
        for w in m.writes {
            state_owner.insert(w, m.name);
        }
    }
    for from in manifests {
        for e in from.emits {
            for to in manifests.iter().filter(|m| m.listens.contains(e)) {
                edges.insert(EdgeKey { from: from.name.into(), to: to.name.into(), kind: "event".into(), name: (*e).into() });
            }
        }
        for c in from.calls {
            for to in manifests.iter().filter(|m| m.serves.contains(c)) {
                edges.insert(EdgeKey { from: from.name.into(), to: to.name.into(), kind: "request".into(), name: (*c).into() });
            }
        }
        for r in from.reads {
            if let Some(owner) = state_owner.get(r) {
                edges.insert(EdgeKey { from: (*owner).into(), to: from.name.into(), kind: "state_read".into(), name: (*r).into() });
            }
        }
    }
    edges
}

/// Циклы в графе запросов: риск взаимной блокировки (A ждёт B, B ждёт A).
pub fn request_cycles(manifests: &[&'static Manifest]) -> Vec<Vec<String>> {
    let mut graph: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for from in manifests {
        for c in from.calls {
            for to in manifests.iter().filter(|m| m.serves.contains(c)) {
                if to.name != from.name {
                    graph.entry(from.name).or_default().insert(to.name);
                }
            }
        }
    }
    let mut cycles = Vec::new();
    fn dfs<'a>(n: &'a str, g: &BTreeMap<&'a str, BTreeSet<&'a str>>, stack: &mut Vec<&'a str>, cycles: &mut Vec<Vec<String>>) {
        if let Some(pos) = stack.iter().position(|s| *s == n) {
            let mut c: Vec<String> = stack[pos..].iter().map(|s| s.to_string()).collect();
            let min = c.iter().enumerate().min_by_key(|(_, s)| (*s).clone()).map(|(i, _)| i).unwrap_or(0);
            c.rotate_left(min);
            if !cycles.contains(&c) {
                cycles.push(c);
            }
            return;
        }
        stack.push(n);
        if let Some(next) = g.get(n) {
            for m in next {
                dfs(m, g, stack, cycles);
            }
        }
        stack.pop();
    }
    for n in graph.keys() {
        dfs(n, &graph, &mut Vec::new(), &mut cycles);
    }
    cycles
}

/// Статические проблемы шапок (без запуска).
pub fn static_problems(manifests: &[&'static Manifest]) -> Vec<Problem> {
    let mut p = Vec::new();
    let names: BTreeSet<&str> = manifests.iter().map(|m| m.name).collect();
    let mut servers: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut owners: HashMap<&str, Vec<&str>> = HashMap::new();
    for m in manifests {
        for s in m.serves {
            servers.entry(s).or_default().push(m.name);
        }
        for w in m.writes {
            owners.entry(w).or_default().push(m.name);
        }
        for d in m.depends_on {
            if !names.contains(d) {
                p.push(Problem {
                    severity: "error", kind: "missing_dependency", detail: format!("{} зависит от несуществующего модуля {}", m.name, d)
                });
            }
        }
    }
    for (s, v) in &servers {
        if v.len() > 1 {
            p.push(Problem { severity: "error", kind: "duplicate_server", detail: format!("запрос {} обслуживают сразу {:?}", s, v) });
        }
    }
    for (k, v) in &owners {
        if v.len() > 1 {
            p.push(Problem { severity: "error", kind: "duplicate_state_owner", detail: format!("ключом {} владеют сразу {:?}", k, v) });
        }
    }
    for m in manifests {
        for c in m.calls {
            if !servers.contains_key(c) {
                p.push(Problem {
                    severity: "error", kind: "no_server", detail: format!("{} вызывает {}, но его никто не обслуживает", m.name, c)
                });
            }
        }
        for l in m.listens {
            if !manifests.iter().any(|o| o.emits.contains(l)) {
                p.push(Problem {
                    severity: "warning", kind: "no_emitter", detail: format!("{} слушает {}, но его никто не публикует", m.name, l)
                });
            }
        }
        for e in m.emits {
            if !manifests.iter().any(|o| o.listens.contains(e)) {
                p.push(Problem {
                    severity: "info", kind: "no_listener", detail: format!("{} публикует {}, но подписчиков нет", m.name, e)
                });
            }
        }
        for r in m.reads {
            if !owners.contains_key(r) {
                p.push(Problem {
                    severity: "warning", kind: "no_state_owner", detail: format!("{} читает {}, но владельца нет", m.name, r)
                });
            }
        }
    }
    for c in request_cycles(manifests) {
        p.push(Problem { severity: "warning", kind: "request_cycle", detail: format!("цикл запросов: {}", c.join(" → ")) });
    }
    p.sort_by_key(|x| (x.severity, x.kind));
    p
}

/// Полный отчёт в JSON.
pub fn report(s: &Snapshot) -> serde_json::Value {
    let declared = declared_edges(&s.manifests);
    let mut problems = static_problems(&s.manifests);
    let actual: BTreeMap<&EdgeKey, &u64> = s.actual_edges.iter().collect();
    let mut undeclared = Vec::new();
    for (k, n) in &actual {
        if (k.kind == "event" || k.kind == "request" || k.kind == "state_read") && !declared.contains(*k) {
            undeclared.push(serde_json::json!({ "edge": k, "count": n }));
            problems.push(Problem {
                severity: "error",
                kind: "undeclared_edge",
                detail: format!("{} → {} ({} {}) нет в шапках", k.from, k.to, k.kind, k.name),
            });
        }
    }
    let unused: Vec<&EdgeKey> = declared.iter().filter(|k| !s.actual_edges.contains_key(*k)).collect();
    for v in &s.violations {
        problems.push(Problem { severity: "error", kind: "manifest_violation", detail: format!("{}: {} {} ({} раз)", v.module, v.kind, v.name, v.count) });
    }
    for (name, m) in &s.modules {
        if m.status.starts_with("panicked") || m.status.starts_with("failed") {
            problems.push(Problem { severity: "error", kind: "module_down", detail: format!("{}: {}", name, m.status) });
        }
    }
    serde_json::json!({
        "uptime_ms": s.uptime_ms,
        "init_order": s.init_order,
        "modules": s.manifests.iter().map(|m| serde_json::json!({
            "manifest": m,
            "runtime": s.modules.get(m.name),
        })).collect::<Vec<_>>(),
        "edges": {
            "declared": declared,
            "actual": actual.iter().map(|(k, n)| serde_json::json!({ "edge": k, "count": n })).collect::<Vec<_>>(),
            "undeclared": undeclared,
            "declared_but_unused": unused,
        },
        "streams": s.streams,
        "metrics": s.metrics,
        "problems": problems,
    })
}

/// Порядок инициализации по `depends_on` (топологическая сортировка). Err — цикл.
pub fn init_order(manifests: &[&'static Manifest]) -> Result<Vec<&'static str>, String> {
    let mut order = Vec::new();
    let mut state: HashMap<&str, u8> = HashMap::new(); // 1 — в стеке, 2 — готов
    fn visit(
        m: &'static Manifest,
        all: &[&'static Manifest],
        st: &mut HashMap<&'static str, u8>,
        out: &mut Vec<&'static str>,
        path: &mut Vec<&'static str>,
    ) -> Result<(), String> {
        match st.get(m.name) {
            Some(2) => return Ok(()),
            Some(1) => {
                path.push(m.name);
                return Err(format!("цикл зависимостей: {}", path.join(" → ")));
            }
            _ => {}
        }
        st.insert(m.name, 1);
        path.push(m.name);
        for d in m.depends_on {
            if let Some(dm) = all.iter().find(|x| x.name == *d) {
                visit(dm, all, st, out, path)?;
            }
        }
        path.pop();
        st.insert(m.name, 2);
        out.push(m.name);
        Ok(())
    }
    for m in manifests {
        visit(m, manifests, &mut state, &mut order, &mut Vec::new())?;
    }
    Ok(order)
}
