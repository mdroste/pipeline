use super::super::{
    CreateSessionRequest, CreateWorkspaceRequest, RegisterWorkspaceRootRequest,
    UpdateWorkspaceRequest,
};
use super::*;

struct Fixture {
    temp: tempfile::TempDir,
    store: Store,
    project: String,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        for name in ["paper", "code", "data", "elsewhere"] {
            std::fs::create_dir(temp.path().join(name)).unwrap();
        }
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let project = project(&store, &temp.path().join("paper"), "Study");
        Self {
            temp,
            store,
            project,
        }
    }
    fn path(&self, name: &str) -> String {
        self.temp.path().join(name).to_string_lossy().into_owned()
    }
    fn add(&self, folder: &str, name: Option<&str>) -> WorkbenchResult<ProjectFolder> {
        self.store.add_project_folder(AddFolderRequest {
            workspace_id: self.project.clone(),
            root: self.path(folder),
            name: name.map(str::to_owned),
            operation_id: new_id("op").unwrap(),
        })
    }
    fn on(&self, folder: &str) -> FolderRequest {
        FolderRequest {
            workspace_id: self.project.clone(),
            folder_id: folder.into(),
            operation_id: new_id("op").unwrap(),
        }
    }
    fn names(&self) -> Vec<String> {
        self.store
            .project_folders(&self.project)
            .unwrap()
            .into_iter()
            .map(|folder| folder.name)
            .collect()
    }
}
fn project(store: &Store, root: &Path, name: &str) -> String {
    store
        .create_workspace(CreateWorkspaceRequest {
            name: name.into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: new_id("op").unwrap(),
        })
        .unwrap()
        .record
        .id
}

#[test]
fn a_project_lists_its_folders_and_no_list_of_projects_does() {
    let f = Fixture::new();
    let code = f.add("code", None).unwrap();
    f.add("data", Some("Raw data")).unwrap();
    assert_eq!(f.names(), ["paper", "code", "Raw data"]);
    assert!(f.store.project_folders(&f.project).unwrap()[0].main);
    let listed = f.store.list_workspaces(true).unwrap().workspaces;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].parent_id, None);
    let index = crate::workbench::project::project_index(&f.store).unwrap();
    assert_eq!(index.len(), 1);
    // Opening the folder itself finds its project.
    let opened = f.store.workspace_for_folder(&f.path("code")).unwrap();
    assert_eq!(opened.unwrap().id, f.project);
    // A deleted project's folders are deleted with it.
    let saved = f.store.workspace(&f.project).unwrap();
    f.store
        .update_workspace(UpdateWorkspaceRequest {
            workspace_id: f.project.clone(),
            expected_revision: saved.revision,
            operation_id: new_id("op").unwrap(),
            name: None,
            archived: Some(true),
        })
        .unwrap();
    assert!(f.store.workspace(&code.id).unwrap().archived_at.is_some());
    assert!(f.add("elsewhere", None).is_err());
}

#[test]
fn folders_stay_apart_and_belong_to_one_project() {
    let f = Fixture::new();
    std::fs::create_dir(f.temp.path().join("paper/figures")).unwrap();
    let refused = |folder: &str| f.add(folder, None).unwrap_err().message;
    assert!(refused("paper").contains("already uses"));
    assert!(refused("paper/figures").contains("already uses"));
    // The store, and a folder around the whole project.
    assert!(!refused("store").is_empty());
    project(&f.store, &f.temp.path().join("elsewhere"), "Other study");
    assert!(refused("elsewhere").contains("“Other study”"));
    f.add("code", None).unwrap();
    // Nor can the main folder move into one of the others.
    let saved = f.store.workspace(&f.project).unwrap();
    std::fs::create_dir(f.temp.path().join("code/paper")).unwrap();
    let moved = f
        .store
        .register_workspace_root(RegisterWorkspaceRootRequest {
            workspace_id: f.project.clone(),
            root: f.path("code/paper"),
            operation_id: new_id("op").unwrap(),
            expected_revision: saved.revision,
        });
    assert!(moved.unwrap_err().message.contains("already uses"));
}

#[test]
fn names_are_unique_and_can_start_a_path() {
    let f = Fixture::new();
    let code = f.add("code", None).unwrap();
    for name in ["a/b", "@x", "", "x.", "CODE", "Paper", &"n".repeat(61)] {
        assert!(f.add("data", Some(name)).is_err(), "{name}");
    }
    std::fs::create_dir_all(f.temp.path().join("old/code")).unwrap();
    assert_eq!(f.add("old/code", None).unwrap().name, "code 2");
    let renamed = f.store.rename_project_folder(f.on(&code.id), " Analysis ");
    assert_eq!(renamed.unwrap().name, "Analysis");
    assert!(f
        .store
        .rename_project_folder(f.on(&code.id), "code 2")
        .is_err());

    let folders = f.store.project_folders(&f.project).unwrap();
    let split = |path| {
        split_folder_path(path, &folders, |f| &f.name).map(|(f, rest)| (f.name.clone(), rest))
    };
    assert_eq!(
        split("@analysis/do/main.do"),
        Some(("Analysis".into(), "do/main.do"))
    );
    assert_eq!(split("@types/index.d.ts"), None);
    assert_eq!(split("Analysis/do/main.do"), None);
}

#[test]
fn a_removed_folder_keeps_its_history_and_frees_its_conversations() {
    let f = Fixture::new();
    let code = f.add("code", None).unwrap();
    let session = f
        .store
        .create_session(CreateSessionRequest {
            workspace_id: Some(f.project.clone()),
            title: "Chat".into(),
            operation_id: new_id("op").unwrap(),
        })
        .unwrap()
        .record;
    let working = |f: &Fixture| {
        let snapshot = f.store.session_snapshot(&session.id).unwrap();
        snapshot.working_folder().unwrap().id.clone()
    };
    assert_eq!(working(&f), f.project);
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE sessions SET overrides_json=json_object('projectFolderId',?1,'mode','edit')",
            [&code.id],
        )
        .unwrap();
    assert_eq!(working(&f), code.id);
    assert_eq!(
        f.store.runtime_root(&session.id).unwrap(),
        f.temp.path().join("code").canonicalize().unwrap()
    );
    let snapshot = f.store.session_snapshot(&session.id).unwrap();
    let readable = f.store.readable_folders(&snapshot).unwrap();
    assert_eq!(readable.len(), 1);
    assert!(readable[0].0.main);

    f.store.remove_project_folder(f.on(&code.id)).unwrap();
    assert_eq!(f.names(), ["paper"]);
    assert_eq!(working(&f), f.project);
    let overrides = f
        .store
        .session_snapshot(&session.id)
        .unwrap()
        .session
        .overrides;
    assert_eq!(overrides, json!({"mode":"edit"}));
    assert!(f.path("code").len() > 1 && Path::new(&f.path("code")).is_dir());
    // Added again, it is the same folder.
    assert_eq!(f.add("code", None).unwrap().id, code.id);
}

#[test]
fn a_missing_or_replaced_folder_is_not_read() {
    let f = Fixture::new();
    f.add("code", None).unwrap();
    let session = f
        .store
        .create_session(CreateSessionRequest {
            workspace_id: Some(f.project.clone()),
            title: "Chat".into(),
            operation_id: new_id("op").unwrap(),
        })
        .unwrap()
        .record;
    let snapshot = f.store.session_snapshot(&session.id).unwrap();
    assert_eq!(f.store.readable_folders(&snapshot).unwrap().len(), 1);
    std::fs::rename(f.path("code"), f.path("moved")).unwrap();
    assert!(f.store.readable_folders(&snapshot).unwrap().is_empty());
    std::fs::create_dir(f.path("code")).unwrap();
    assert!(f.store.readable_folders(&snapshot).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn a_folder_handed_to_its_twin_is_still_known_after_its_drive_is_connected_again() {
    let drive = roots::test_drive::TestDrive::new("uuid:a");
    let f = Fixture::new();
    let code = f.add("code", None).unwrap();
    let saved = f.store.workspace(&code.id).unwrap();
    f.store.registered_root(&saved).unwrap();
    // The same folder, added on another computer and not located here yet.
    let connection = f.store.connection().unwrap();
    connection
        .execute(
            "INSERT INTO workspaces(id,name,settings_revision,revision,created_at,updated_at,parent_id) VALUES('folder_twin','code',0,1,'now','now',?1)",
            [&f.project],
        )
        .unwrap();
    drive.connect_again();
    detach(&connection, &code.id).unwrap();
    let twin = f.store.workspace("folder_twin").unwrap();
    assert_eq!(twin.root, saved.root);
    f.store.registered_root(&twin).unwrap();
}
