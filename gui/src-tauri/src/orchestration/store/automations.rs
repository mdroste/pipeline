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
}

/// One page of top-level automations, newest first. Each kind reads its
/// newest-first index and stops once the page is full, so validating bodies
/// stays proportional to the page rather than to all history.
pub(super) const PAGE: &str = "WITH candidates AS (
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
                COALESCE(r.state,m.state,d.state),
                json_extract(COALESCE(r.body,m.body,d.body),'$.reason'),
                page.updated_at,
                CASE page.kind WHEN 'task' THEN r.due_at ELSE NULL END,
                COALESCE(json_extract(COALESCE(r.body,m.body,d.body),'$.scope.projectName'),json_extract(d.body,'$.sourceScope.projectName')),
                COALESCE(json_extract(r.body,'$.scope.workspaceId'),m.workspace_id,d.workspace_id),
                json_array_length(d.body,'$.selection.shortlist')
            FROM page
            LEFT JOIN runs r ON page.kind='task' AND r.id=page.id
            LEFT JOIN missions m ON page.kind='research' AND m.id=page.id
            LEFT JOIN discovery_runs d ON page.kind='discovery' AND d.id=page.id
            ORDER BY page.updated_at DESC, page.kind, page.id";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationFilters {
    pub query: String,
    pub project: String,
    pub workspace_id: String,
    pub attention_only: bool,
    pub kind: String,
    pub state: String,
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
        let predicate = "AND json_valid(body)
            AND (?3='' OR instr(lower(COALESCE(json_extract(body,'$.name'),json_extract(body,'$.definition.name'),json_extract(body,'$.definition.prompt'),'')),lower(?3))>0)
            AND (?4='' OR instr(lower(COALESCE(json_extract(body,'$.scope.projectName'),json_extract(body,'$.sourceScope.projectName'),'')),lower(?4))>0)
            AND (?6='' OR state=?6)
            AND (NOT ?8 OR state IN ('attention','awaitingSelection','awaitingApproval','waitingForApproval','interrupted','blocked'))";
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
                    filters.attention_only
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
