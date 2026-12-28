//! Pure cumulative mission budgets and adopted child scope accounting.
use super::model::{Mission, Phase};
use crate::orchestration::store::{now, TaskRun};

pub(crate) fn exhausted(m: &Mission) -> bool {
    m.actions_reserved >= m.definition.budget.max_actions
        || m.active_seconds + 30 > m.definition.budget.active_seconds as u64
        || (m.phase == Phase::Plan && m.rounds.len() >= m.definition.budget.max_rounds as usize)
}

pub(crate) fn account(m: &mut Mission, child: &TaskRun) {
    let elapsed = child
        .progress
        .active_seconds(child.chain.limits.action_timeout_secs, now());
    m.active_seconds = m.active_seconds.saturating_add(elapsed);
    let target = if child.scope.session_id == m.planner_scope.session_id {
        &mut m.planner_scope
    } else if child.scope.session_id == m.challenger_scope.session_id {
        &mut m.challenger_scope
    } else {
        &mut m.scope
    };
    *target = child.scope.clone();
}
