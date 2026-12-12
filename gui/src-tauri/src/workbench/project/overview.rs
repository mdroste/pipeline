//! Overview is a local display preference, independent of the project's
//! research records and document viewer. Read it in the home transaction.
use super::{hash, scope, Store, WorkbenchResult};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OverviewLayout {
    #[default]
    CompactDesk,
    ActionInbox,
    WorkingSet,
    QuickJump,
}

fn key(workspace_id: &str) -> String {
    // Keep even the longest workspace IDs inside the preference key limit.
    format!("project_overview_{}", hash(workspace_id.as_bytes()))
}

pub(super) fn read(
    connection: &rusqlite::Connection,
    workspace_id: &str,
) -> WorkbenchResult<OverviewLayout> {
    Ok(Store::preference_on(connection, &key(workspace_id))?
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

pub fn save(store: &Store, workspace_id: &str, layout: OverviewLayout) -> WorkbenchResult<()> {
    scope(store, workspace_id)?;
    store.set_preference(&key(workspace_id), &serde_json::json!(layout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::project::home;
    use crate::workbench::store::CreateWorkspaceRequest;

    #[test]
    fn layout_is_local_to_one_project_and_does_not_revise_home() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let create = |name: &str| {
            store
                .create_legacy_workspace(CreateWorkspaceRequest {
                    name: name.into(),
                    root: None,
                    operation_id: name.into(),
                })
                .unwrap()
                .record
                .id
        };
        let first = create("first");
        let other = create("other");
        let initial = home(&store, &first).unwrap();
        assert_eq!(initial.overview_layout, OverviewLayout::CompactDesk);
        for name in ["workingSet", "actionInbox", "compactDesk", "quickJump"] {
            let layout = serde_json::from_value(serde_json::json!(name)).unwrap();
            save(&store, &first, layout).unwrap();
            let after = home(&store, &first).unwrap();
            assert_eq!(after.overview_layout, layout);
            assert_eq!(after.settings.revision, initial.settings.revision);
            assert_eq!(after.settings.body, initial.settings.body);
            assert_eq!(
                serde_json::to_value(&after).unwrap()["overviewLayout"],
                name
            );
        }
        assert_eq!(
            home(&store, &other).unwrap().overview_layout,
            OverviewLayout::CompactDesk
        );
        assert!(save(&store, "unknown", OverviewLayout::QuickJump).is_err());
        assert!(serde_json::from_str::<OverviewLayout>(r#""paperMap""#).is_err());
        store
            .set_preference(&key(&first), &serde_json::json!("unknown"))
            .unwrap();
        assert_eq!(
            home(&store, &first).unwrap().overview_layout,
            OverviewLayout::CompactDesk
        );
    }
}
