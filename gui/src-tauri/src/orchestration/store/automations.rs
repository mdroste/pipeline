//! Read-only index of top-level automations. Filtering and pagination happen
//! across all three kinds before loading summaries; child tasks stay with their owner.
use super::{err, Result, Store};
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationSummary {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub state: String,
    pub reason: Option<String>,
    pub updated_at: i64,
    pub due_at: Option<i64>,
    pub project_name: Option<String>,
    pub workspace_id: Option<String>,
    pub shortlist_count: Option<u32>,
    /// The starting point a step automation was made from, recognized from
    /// its top-level steps: review, followUp, input, or custom. None for
    /// investigations and discoveries.
    pub template: Option<String>,
}

/// Recognizes the New automation starting point from a task body's steps.
/// The shapes are those the builder's templates create; anything else,
/// including a template whose outline the researcher replaced, is custom.
macro_rules! template_sql {
    ($body:literal) => {
        concat!(
            "(CASE WHEN json_type(", $body, ",'$.chain.steps') IS NULL THEN NULL",
            " WHEN EXISTS (SELECT 1 FROM json_each(", $body, ",'$.chain.steps')",
            " WHERE json_extract(value,'$.id')='reviewCycle' AND json_extract(value,'$.kind')='repeat') THEN 'review'",
            " WHEN json_array_length(", $body, ",'$.chain.steps')=1",
            " AND json_extract(", $body, ",'$.chain.steps[0].id')='followup'",
            " AND json_extract(", $body, ",'$.chain.steps[0].kind')='workspace' THEN 'followUp'",
            " WHEN json_array_length(", $body, ",'$.chain.steps')=2",
            " AND json_extract(", $body, ",'$.chain.steps[0].kind')='input'",
            " AND json_extract(", $body, ",'$.chain.steps[1].id')='followup'",
            " AND json_extract(", $body, ",'$.chain.steps[1].kind')='workspace' THEN 'input'",
            " ELSE 'custom' END)"
        )
    };
}

/// The state the lists show and filter by. A run that waits for the researcher's
/// answer is `awaitingInput`, whatever its other branches do, and one whose
/// action waits to try again is `retrying`; the saved state says neither. A
/// paused run stays paused.
macro_rules! listed_state_sql {
    ($state:literal, $body:literal) => {
        concat!(
            "(CASE WHEN ",
            $state,
            " IN ('waiting','running','queued')",
            " AND EXISTS (SELECT 1 FROM json_each(",
            $body,
            ",'$.progress.receipts')",
            " WHERE json_extract(value,'$.state')='input') THEN 'awaitingInput'",
            " WHEN ",
            $state,
            "='waiting' AND json_type(",
            $body,
            ",'$.rounds')='array'",
            " AND json_extract(",
            $body,
            ",'$.rounds[#-1].plan.disposition') IS NOT 'waitForChange'",
            " THEN 'awaitingInput'",
            " WHEN ",
            $state,
            "='running' AND json_extract(",
            $body,
            ",'$.retryAt') IS NOT NULL",
            " THEN 'retrying' ELSE ",
            $state,
            " END)"
        )
    };
}

/// One page of top-level automations, newest first. Each kind reads its
/// newest-first index and stops once the page is full, so validating bodies
/// stays proportional to the page rather than to all history.
pub(super) const PAGE: &str = concat!(
    "WITH candidates AS (
                SELECT 'task' kind, id, updated_at FROM runs
                WHERE (state IN ('finished','cancelled','failed')) = ?1
                  AND state<>'unreadable' AND json_valid(body)
                  AND NOT EXISTS (SELECT 1 FROM mission_children WHERE task_id=runs.id)
                  AND NOT EXISTS (SELECT 1 FROM discovery_children WHERE task_id=runs.id)
                UNION ALL
                SELECT 'research', id, updated_at FROM missions
                WHERE (state IN ('completed','exhausted','stopped')) = ?1 AND json_valid(body)
                UNION ALL
                SELECT 'discovery', id, updated_at FROM discovery_runs
                WHERE (state IN ('completed','partial','exhausted','blocked','failed','cancelled')) = ?1 AND json_valid(body)
            ), page AS (
                SELECT * FROM candidates ORDER BY updated_at DESC, kind, id LIMIT 50 OFFSET ?2
            )
            SELECT page.id, page.kind,
                CASE page.kind
                    WHEN 'task' THEN json_extract(r.body,'$.name')
                    WHEN 'research' THEN json_extract(m.body,'$.definition.name')
                    ELSE substr(json_extract(d.body,'$.definition.prompt'),1,240) END,
                ",
    listed_state_sql!(
        "COALESCE(r.state,m.state,d.state)",
        "COALESCE(r.body,m.body,d.body)"
    ),
    ",
                json_extract(COALESCE(r.body,m.body,d.body),'$.reason'),
                page.updated_at,
                CASE page.kind WHEN 'task' THEN r.due_at ELSE NULL END,
                COALESCE(json_extract(COALESCE(r.body,m.body,d.body),'$.scope.projectName'),json_extract(d.body,'$.sourceScope.projectName')),
                COALESCE(json_extract(r.body,'$.scope.workspaceId'),m.workspace_id,d.workspace_id),
                json_array_length(d.body,'$.selection.shortlist'),
                ",
    template_sql!("r.body"),
    "
            FROM page
            LEFT JOIN runs r ON page.kind='task' AND r.id=page.id
            LEFT JOIN missions m ON page.kind='research' AND m.id=page.id
            LEFT JOIN discovery_runs d ON page.kind='discovery' AND d.id=page.id
            ORDER BY page.updated_at DESC, page.kind, page.id"
);

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationFilters {
    pub query: String,
    pub project: String,
    pub workspace_id: String,
    pub attention_only: bool,
    pub kind: String,
    pub state: String,
    /// Any of these states; the Automations page filters by status group.
    pub states: Vec<String>,
    /// A step automation's starting point, as in [`AutomationSummary::template`].
    pub template: String,
}

impl Store {
    #[cfg(test)]
    pub fn automations(&self, view: &str, offset: u32) -> Result<Vec<AutomationSummary>> {
        self.filtered_automations(view, offset, &AutomationFilters::default())
    }

    pub fn filtered_automations(
        &self,
        view: &str,
        offset: u32,
        filters: &AutomationFilters,
    ) -> Result<Vec<AutomationSummary>> {
        let history = match view {
            "active" => false,
            "history" => true,
            _ => return Err("Choose Active or History to list automation runs".into()),
        };
        let c = self.connection()?;
        // Bind filters before LIMIT/OFFSET, preserving the newest-first indexes.
        let predicate = concat!(
            "AND json_valid(body)
            AND (?3='' OR instr(lower(COALESCE(json_extract(body,'$.name'),json_extract(body,'$.definition.name'),json_extract(body,'$.definition.prompt'),'')),lower(?3))>0)
            AND (?4='' OR instr(lower(COALESCE(json_extract(body,'$.scope.projectName'),json_extract(body,'$.sourceScope.projectName'),'')),lower(?4))>0)
            AND (?6='' OR ",
            listed_state_sql!("state", "body"),
            "=?6)
            AND (?9='[]' OR ",
            listed_state_sql!("state", "body"),
            " IN (SELECT value FROM json_each(?9)))
            AND (NOT ?8 OR ",
            listed_state_sql!("state", "body"),
            " IN ('attention','awaitingInput','awaitingSelection','awaitingApproval','waitingForApproval','interrupted','blocked'))
            AND (?10='' OR ",
            template_sql!("body"),
            "=?10)"
        );
        let mut sql = PAGE.replace("AND json_valid(body)", predicate);
        for kind in ["task", "research", "discovery"] {
            let project = if kind == "task" {
                "CASE WHEN json_valid(body) THEN json_extract(body,'$.scope.workspaceId') END"
            } else {
                "workspace_id"
            };
            sql = sql.replacen(
                "WHERE (state",
                &format!("WHERE (?5='' OR ?5='{kind}') AND (?7='' OR {project}=?7) AND (state"),
                1,
            );
        }
        let states = serde_json::to_string(&filters.states).map_err(err)?;
        let mut q = c.prepare(&sql).map_err(err)?;
        let rows = q
            .query_map(
                params![
                    history,
                    offset,
                    filters.query.trim(),
                    filters.project.trim(),
                    filters.kind,
                    filters.state,
                    filters.workspace_id,
                    filters.attention_only,
                    states,
                    filters.template
                ],
                |r| {
                    Ok(AutomationSummary {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        name: r.get(2)?,
                        state: r.get(3)?,
                        reason: r.get(4)?,
                        updated_at: r.get(5)?,
                        due_at: r.get(6)?,
                        project_name: r.get(7)?,
                        workspace_id: r.get(8)?,
                        shortlist_count: r.get(9)?,
                        template: r.get(10)?,
                    })
                },
            )
            .map_err(err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(err)?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
