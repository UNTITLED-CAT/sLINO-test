//! Конвейер шагов внутри одного актора. Шаги объявляют порядок в шапке,
//! рантайм конвейера сортирует их и меряет время каждого шага.

use std::collections::HashSet;
use std::time::Instant;

use serde::Serialize;

use crate::manifest::StepDecl;

pub enum StepOutcome {
    Continue,
    /// Сообщение выброшено (например, игнор); дальше не обрабатывается.
    Drop(&'static str),
}

/// Шаг конвейера над черновиком `D` с контекстом `C` (снимки состояния).
pub trait Step<D, C>: Send + Sync {
    fn decl(&self) -> &'static StepDecl;
    fn process(&self, draft: &mut D, ctx: &C) -> StepOutcome;
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct StepStats {
    pub name: &'static str,
    pub order: u32,
    pub calls: u64,
    pub dropped: u64,
    pub total_ns: u128,
    pub max_ns: u128,
}

#[derive(Debug, Clone, Serialize)]
pub struct PipelineProblem {
    pub kind: &'static str,
    pub detail: String,
}

pub struct Pipeline<D, C> {
    steps: Vec<Box<dyn Step<D, C>>>,
    stats: Vec<StepStats>,
    pub problems: Vec<PipelineProblem>,
}

impl<D, C> Pipeline<D, C> {
    /// Собрать конвейер: сортировка по `order`, проверка `after` и повторов.
    pub fn build(mut steps: Vec<Box<dyn Step<D, C>>>) -> Self {
        steps.sort_by_key(|s| s.decl().order);
        let mut problems = Vec::new();
        let mut seen_orders = HashSet::new();
        let names: Vec<&str> = steps.iter().map(|s| s.decl().name).collect();
        for (i, s) in steps.iter().enumerate() {
            let d = s.decl();
            if !seen_orders.insert(d.order) {
                problems.push(PipelineProblem {
                    kind: "duplicate_order", detail: format!("шаг {} делит order {} с другим шагом", d.name, d.order)
                });
            }
            for a in d.after {
                match names.iter().position(|n| n == a) {
                    None => problems.push(PipelineProblem {
                        kind: "missing_after", detail: format!("шаг {} ждёт несуществующий шаг {}", d.name, a)
                    }),
                    Some(p) if p > i => problems
                        .push(PipelineProblem {
                            kind: "order_conflict", detail: format!("шаг {} должен идти после {}, но order меньше", d.name, a)
                        }),
                    _ => {}
                }
            }
        }
        let stats = steps.iter().map(|s| StepStats { name: s.decl().name, order: s.decl().order, ..Default::default() }).collect();
        Self { steps, stats, problems }
    }

    /// Прогнать черновик через все шаги. Err — сообщение выброшено шагом.
    pub fn run(&mut self, draft: &mut D, ctx: &C) -> Result<(), (&'static str, &'static str)> {
        for (step, st) in self.steps.iter().zip(self.stats.iter_mut()) {
            let t = Instant::now();
            let outcome = step.process(draft, ctx);
            let ns = t.elapsed().as_nanos();
            st.calls += 1;
            st.total_ns += ns;
            st.max_ns = st.max_ns.max(ns);
            if let StepOutcome::Drop(reason) = outcome {
                st.dropped += 1;
                return Err((step.decl().name, reason));
            }
        }
        Ok(())
    }

    pub fn stats(&self) -> &[StepStats] {
        &self.stats
    }

    pub fn order(&self) -> Vec<&'static str> {
        self.steps.iter().map(|s| s.decl().name).collect()
    }
}
