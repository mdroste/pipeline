use super::*;
use crate::workbench::store::CreateWorkspaceRequest;

#[test]
fn an_idle_session_holds_nothing_and_a_command_claims_the_project_while_it_runs() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("project");
    fs::create_dir(&folder).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Idle console".into(),
            root: Some(folder.to_string_lossy().into_owned()),
            operation_id: "idle-console-fixture".into(),
        })
        .unwrap()
        .record
        .id;
    let root = project::root(&store, &ws).unwrap();
    let session = open_test_session(&ws, &root, false);
    let command = || Command {
        workspace_id: ws.clone(),
        session_id: Some(session.id.clone()),
        path: "analysis.py".into(),
        code: "x = 1".into(),
        line: 1,
        python: None,
        persistent: true,
    };

    // Between commands nothing waits for the session, builds included.
    assert!(!jobs::workspace_busy(&ws));
    jobs::ensure_project_idle(&ws, "testing").unwrap();
    drop(project::job_slot(&store, &ws).unwrap());
    assert!(jobs::ensure_project_free(&ws).is_err());

    // A job in the project keeps the next command waiting, by name.
    let job = jobs::hold_folder_for_test(&ws, &root);
    let refused = submit(&store, command()).err().unwrap();
    assert!(refused.message.contains("\"Test job\""), "{refused:?}");
    drop(job);

    let pending = submit(&store, command()).unwrap();
    assert!(jobs::workspace_busy(&ws));
    let refused = jobs::ensure_project_idle(&ws, "testing").unwrap_err();
    assert_eq!(
        refused.message,
        "The Files interpreter session in this project is running a command. Wait for it to finish, or stop it in Files, before testing."
    );
    assert!(project::job_slot(&store, &ws).is_err());

    // The interpreter answers, and the session lets go of the project.
    let step = pending.step;
    fs::write(pending.dir.path().join(format!("{step}.log")), "done\n").unwrap();
    fs::write(pending.dir.path().join(format!("{step}.ok")), "").unwrap();
    let result = finish(pending).unwrap();
    assert!(result.success, "{}", result.output);
    assert!(result.session.is_some_and(|s| !s.busy));
    assert!(!jobs::workspace_busy(&ws));
    drop(project::job_slot(&store, &ws).unwrap());
}
fn exercise(path: &str, source: &str, second: &str, fail: &str) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Live console".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "live-fixture".into(),
        })
        .unwrap()
        .record
        .id;
    let command = |session_id: Option<String>, code: &str| Command {
        workspace_id: ws.clone(),
        session_id,
        path: path.into(),
        code: code.into(),
        line: 12,
        python: std::env::var("PIPELINE_PROGRAM_PYTHON").ok(),
        persistent: true,
    };
    assert!(submit(&store, command(None, " ")).is_err());
    let pending = submit(&store, command(None, source)).unwrap();
    let id = Some(pending.id.clone());
    assert!(submit(&store, command(id.clone(), second)).is_err());
    let result = finish(pending).unwrap();
    assert!(result.success, "{}", result.output);
    assert!(!result.plots.is_empty(), "{}", result.output);
    let again = finish(submit(&store, command(id.clone(), second)).unwrap()).unwrap();
    assert!(again.output.contains("75"), "{}", again.output);
    assert!(again.plots.is_empty());
    assert!(submit(&store, command(Some("wrong".into()), second)).is_err());
    let error = finish(submit(&store, command(id.clone(), fail)).unwrap()).unwrap();
    assert!(!error.success, "{}", error.output);
    if path.ends_with(".py") {
        assert!(error.output.contains("line 12"), "{}", error.output);
        let save=submit(&store,command(id.clone(),"plt.figure(); plt.plot([3,1]); plt.savefig('saved.png'); plt.close()\nplt.figure(); plt.plot([5,6])")).unwrap();
        let saved = finish(save).unwrap();
        assert_eq!(saved.plots.len(), 2, "{}", saved.output);
        assert!(root.join("saved.png").is_file());
        // Stop ends the command and keeps the session with its variables.
        let waiting = submit(&store, command(id.clone(), "import time; time.sleep(60)")).unwrap();
        let started = Instant::now();
        let stopped = std::thread::spawn(move || finish(waiting).unwrap());
        stop(&ws, id.as_deref().unwrap()).unwrap();
        let stopped = stopped.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!stopped.success);
        assert!(stopped.output.contains("KeyboardInterrupt"));
        assert_eq!(stopped.session.map(|s| s.id), id);
        // Code that closes its output costs only that command its output.
        let close = "import sys; sys.stdout.close()";
        finish(submit(&store, command(id.clone(), close)).unwrap()).unwrap();
        let kept = finish(submit(&store, command(id.clone(), "x")).unwrap()).unwrap();
        assert_eq!(kept.output.trim(), "72");
        // Code that ignores the request loses the session after a wait.
        let deaf = "while True:\n    try: time.sleep(60)\n    except KeyboardInterrupt: pass";
        let waiting = submit(&store, command(id.clone(), deaf)).unwrap();
        let ended = std::thread::spawn(move || finish(waiting).is_err());
        stop(&ws, id.as_deref().unwrap()).unwrap();
        assert!(ended.join().unwrap());
    } else {
        assert!(error.output.contains("r(198)"));
        // Closing every log leaves Stata's own, which has the output.
        let closed = "capture log close _all\ndisplay 40 + 2\nmacro drop _all";
        let closed = finish(submit(&store, command(id.clone(), closed)).unwrap()).unwrap();
        assert!(closed.output.contains("\n42"), "{}", closed.output);
        let rows = finish(submit(&store, command(id.clone(), "display _N")).unwrap()).unwrap();
        assert!(rows.output.contains("\n74"), "{}", rows.output);
        assert!(!rows.output.contains("\n42"));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        // A busy Stata ends at once, without the wait for a launcher.
        let busy = "forvalues i = 1/1000000000 {\nlocal z = `i'\n}";
        let waiting = submit(&store, command(id.clone(), busy)).unwrap();
        let ended = std::thread::spawn(move || finish(waiting).is_err());
        std::thread::sleep(Duration::from_secs(1));
        let started = Instant::now();
        stop(&ws, id.as_deref().unwrap()).unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(ended.join().unwrap());
    }
    assert!(status(&ws).is_none());
    let clean = finish(
        submit(
            &store,
            Command {
                persistent: false,
                ..command(None, second)
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert!(!clean.output.contains("75"), "{}", clean.output);
    assert!(status(&ws).is_none());
}
#[test]
#[ignore = "Needs Python with Matplotlib"]
fn live_python_console() {
    exercise(
        "figures.py",
        "import matplotlib.pyplot as plt\nx=72\nplt.plot([1,2]); plt.show(); plt.close()",
        "x+3",
        "raise ValueError('bad input')",
    )
}
#[test]
#[ignore = "Needs licensed Stata"]
fn live_stata_console() {
    exercise(
        "figures.do",
        "clear all\nmacro drop _all\nlocal x 72\nsysuse auto, clear\nscatter price mpg\nsummarize mpg",
        "display `x' + r(N) - 71",
        "error 198",
    )
}
