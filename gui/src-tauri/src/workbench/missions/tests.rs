use super::*;
fn fixture() -> (tempfile::TempDir, Store, String, String) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let s = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = s
        .create_workspace(CreateWorkspaceRequest {
            name: "Mission fixture".into(),
            root: Some(root.to_string_lossy().into()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    let session = s
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.clone()),
            title: "Research source".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    (temp, s, ws, session)
}
#[test]
fn claim_inspection_can_only_read_a_terminal_check_in_its_own_project() {
    let (_tmp, store, ws, _) = fixture();
    let c = store.connection().unwrap();
    c.execute("INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES('claim-check',?1,'python','[]','/tmp','{}','test','running','{}','{}','complete','2026-09-07')",[&ws]).unwrap();
    let ids = || vec!["claim-check".to_string()];
    assert!(execution_evidence(&store, &ws, ids()).is_err());
    c.execute("UPDATE research_executions SET outcome='completed', stdout_text='slope=0' WHERE id='claim-check'",[]).unwrap();
    assert!(execution_evidence(&store, "another-project", ids()).is_err());
    let r = execution_evidence(&store, &ws, ids()).unwrap();
    assert_eq!(r[0]["result"]["passed"], true);
    assert_eq!(r[0]["result"]["receipt"]["stdout"], "slope=0");
}
#[test]
fn role_preparation_is_idempotent_scoped_and_preserves_the_source_draft() {
    let (_temp, s, _ws, session) = fixture();
    let current = s.session_snapshot(&session).unwrap().session;
    s.update_session(UpdateSessionRequest {
        draft: Some("An unsent research idea".into()),
        ..UpdateSessionRequest::at(session.clone(), current.revision, "draft")
    })
    .unwrap();
    let source = tasks::binding(&s, &session).unwrap();
    let (scopes, fingerprints, _) = roles(
        &s,
        &source,
        "fixture",
        "Research mission",
        &Policy::default(),
    )
    .unwrap();
    assert!(scopes
        .iter()
        .all(|scope| is_role(&s, scope.session_id.as_deref().unwrap()).unwrap()));
    let (again, _, _) = roles(
        &s,
        &source,
        "fixture",
        "Research mission",
        &Policy::default(),
    )
    .unwrap();
    assert_eq!(
        scopes.iter().map(|s| &s.session_id).collect::<Vec<_>>(),
        again.iter().map(|s| &s.session_id).collect::<Vec<_>>()
    );
    for scope in &scopes {
        let id = scope.session_id.as_ref().unwrap();
        let h = research::resolve_harness(&s, id).unwrap();
        assert_eq!(h.mode, "inspect");
        assert!(h
            .dynamic_tools
            .iter()
            .any(|t| t["name"] == "workbench_research_object_v1"));
        assert!(!h.dynamic_tools.iter().any(
            |t| t["name"] == "workbench_research_run" || t["name"] == "workbench_task_propose"
        ));
        assert!(refresh_scope(&s, scope, &fingerprints[id]).is_ok());
    }
    assert_eq!(
        s.session_snapshot(&session).unwrap().session.draft,
        "An unsent research idea"
    );
    assert_ne!(scopes[0].session_id, scopes[1].session_id);
    assert_ne!(scopes[1].session_id, scopes[2].session_id);
}
fn select_runtime(s: &Store, session: &str, runtime: &str) {
    let current = s.session_snapshot(session).unwrap().session;
    s.update_session(UpdateSessionRequest {
        overrides: Some(json!({"runtime":runtime})),
        ..UpdateSessionRequest::at(session, current.revision, format!("select-{runtime}"))
    })
    .unwrap();
}
#[test]
fn role_scopes_pass_the_check_every_submitted_turn_runs() {
    for runtime in [
        "codex",
        "claude",
        "openai-api",
        "anthropic-api",
        "google-api",
        "local",
    ] {
        let (_temp, s, _ws, session) = fixture();
        select_runtime(&s, &session, runtime);
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, _, _) = roles(&s, &source, "gate", "Mission", &Policy::default()).unwrap();
        for scope in &scopes {
            assert_eq!(scope.connection_id, source.connection_id);
            let binding = crate::orchestration::adapters::task_binding(scope).unwrap();
            tasks::validate_binding(&s, &binding).unwrap();
        }
    }
}
#[test]
fn saved_scopes_without_a_connection_recover_through_refresh() {
    let (_temp, s, _ws, session) = fixture();
    let source = tasks::binding(&s, &session).unwrap();
    let (scopes, fingerprints, _) =
        roles(&s, &source, "saved", "Mission", &Policy::default()).unwrap();
    let mut saved = scopes[0].clone();
    saved.connection_id = None;
    let stale = crate::orchestration::adapters::task_binding(&saved).unwrap();
    assert!(tasks::validate_binding(&s, &stale)
        .unwrap_err()
        .message
        .contains("connection"));
    let authority = &fingerprints[saved.session_id.as_ref().unwrap()];
    for recovered in [
        refresh_scope(&s, &saved, authority).unwrap(),
        readopt_scope(&s, &saved, authority, true).unwrap(),
    ] {
        assert_eq!(recovered.connection_id, source.connection_id);
        let binding = crate::orchestration::adapters::task_binding(&recovered).unwrap();
        tasks::validate_binding(&s, &binding).unwrap();
    }
}
#[test]
fn mission_cannot_upgrade_edit_or_network_permissions() {
    let (_temp, s, _ws, session) = fixture();
    let source = tasks::binding(&s, &session).unwrap();
    let policy = Policy {
        allow_edits: true,
        ..Policy::default()
    };
    assert!(roles(&s, &source, "edit", "Mission", &policy).is_err());
    let policy = Policy {
        command_network: true,
        ..Policy::default()
    };
    assert!(roles(&s, &source, "network", "Mission", &policy).is_err());
}
#[test]
fn permission_changes_are_distinct_from_evolving_research_context() {
    let (_temp, s, _ws, session) = fixture();
    let source = tasks::binding(&s, &session).unwrap();
    let (scopes, fp, _) = roles(&s, &source, "roles", "Mission", &Policy::default()).unwrap();
    let scope = &scopes[0];
    let id = scope.session_id.as_ref().unwrap();
    tasks::deliver(
        &s,
        id,
        "retained-finding",
        json!({"finding":"An explicit new counterexample"}),
    )
    .unwrap();
    assert!(refresh_scope(&s, scope, &fp[id]).is_ok());
    let current = s.session_snapshot(id).unwrap().session;
    let mut overrides = current.overrides;
    overrides["commandNetwork"] = json!(true);
    s.update_session(UpdateSessionRequest {
        overrides: Some(overrides),
        ..UpdateSessionRequest::at(id.clone(), current.revision, "changed-network")
    })
    .unwrap();
    assert!(refresh_scope(&s, scope, &fp[id]).is_err());
}
/// Lists these modules in a role's preset, as a researcher editing it would.
fn list_modules(s: &Store, session: &str, modules: &[&str]) {
    let h = research::resolve_harness(s, session).unwrap();
    let mut listed = h.preset.modules.clone();
    listed.extend(modules.iter().map(|m| m.to_string()));
    let workspace = s.session_snapshot(session).unwrap().session.workspace_id;
    let preset = research::harness_catalog(s, workspace.as_deref())
        .unwrap()
        .presets
        .into_iter()
        .find(|p| p.id == h.preset.id)
        .unwrap();
    research::update_preset(
        s,
        research::UpdatePresetRequest {
            base_prompt: None,
            preset_id: preset.id,
            expected_revision: preset.revision,
            name: preset.name,
            description: preset.description,
            instructions: preset.instructions,
            modules: listed,
            operation_id: format!("list-modules-{}", modules.join("-")),
        },
    )
    .unwrap();
}
fn set_mode(s: &Store, session: &str, mode: &str) {
    let current = s.session_snapshot(session).unwrap().session;
    let mut overrides = current.overrides;
    overrides["mode"] = json!(mode);
    s.update_session(UpdateSessionRequest {
        overrides: Some(overrides),
        ..UpdateSessionRequest::at(session, current.revision, format!("mode-{mode}"))
    })
    .unwrap();
}
/// A profile in this project passes its test, as the end of a test run records.
fn profile_passes(s: &Store, ws: &str, root: &std::path::Path) {
    let profile = research::save_execution_profile(
        s,
        research::SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: ws.into(),
            name: "Tested".into(),
            adapter: "command".into(),
            argv: vec!["/usr/bin/true".into()],
            cwd: root.to_string_lossy().into(),
            environment: json!({}),
            inputs: Vec::new(),
            timeout_seconds: 30,
            outputs: Vec::new(),
            expected_revision: None,
            operation_id: "tested-profile".into(),
        },
    )
    .unwrap();
    s.connection()
        .unwrap()
        .execute(
            "UPDATE execution_profiles SET test_status='passed' WHERE id=?1",
            [&profile.id],
        )
        .unwrap();
}
#[test]
fn a_profile_passing_mid_run_neither_stops_a_role_nor_gives_it_the_run_tool() {
    let (temp, s, ws, session) = fixture();
    let source = tasks::binding(&s, &session).unwrap();
    let (scopes, fp, _) = roles(&s, &source, "tested", "Mission", &Policy::default()).unwrap();
    // The widest case: a role that is in Edit with the module listed.
    let role = scopes[0].session_id.clone().unwrap();
    list_modules(&s, &role, &["research_execution"]);
    set_mode(&s, &role, "edit");
    let saved = authority(&s, &role).unwrap();
    for scope in &scopes[1..] {
        let id = scope.session_id.as_ref().unwrap();
        assert_eq!(authority(&s, id).unwrap(), fp[id]);
    }

    profile_passes(&s, &ws, &temp.path().join("project"));

    assert_eq!(authority(&s, &role).unwrap(), saved);
    let h = research::resolve_harness(&s, &role).unwrap();
    assert!(!h.enabled_modules.iter().any(|m| m == "research_execution"));
    assert!(!h
        .dynamic_tools
        .iter()
        .any(|t| t["name"] == "workbench_research_run"));
    for scope in &scopes[1..] {
        let id = scope.session_id.as_ref().unwrap();
        refresh_scope(&s, scope, &fp[id]).unwrap();
        readopt_scope(&s, scope, &fp[id], true).unwrap();
    }
    // Outside a role the same preset and mode do gain the tool.
    let plain = s
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws),
            title: "Interactive".into(),
            operation_id: "interactive".into(),
        })
        .unwrap()
        .record;
    let preset = research::resolve_harness(&s, &role).unwrap().preset.id;
    s.update_session(UpdateSessionRequest {
        overrides: Some(json!({"mode":"edit"})),
        preset_id: Some(preset),
        ..UpdateSessionRequest::at(plain.id.clone(), plain.revision, "interactive-setup")
    })
    .unwrap();
    assert!(research::resolve_harness(&s, &plain.id)
        .unwrap()
        .enabled_modules
        .iter()
        .any(|m| m == "research_execution"));
}
#[test]
fn a_new_read_only_module_leaves_a_run_alone_but_real_access_changes_stop_it() {
    let (_temp, s, _ws, session) = fixture();
    let source = tasks::binding(&s, &session).unwrap();
    let (scopes, fp, _) = roles(&s, &source, "reach", "Mission", &Policy::default()).unwrap();
    let scope = &scopes[0];
    let id = scope.session_id.as_ref().unwrap();
    list_modules(&s, id, &["evidence_inspector"]);
    refresh_scope(&s, scope, &fp[id]).unwrap();

    // Proposing automations is what the mission's preset took away.
    list_modules(&s, id, &["task_tools"]);
    assert!(refresh_scope(&s, scope, &fp[id]).is_err());
    assert!(readopt_scope(&s, scope, &fp[id], true).is_err());

    let other = &scopes[1];
    let other_id = other.session_id.as_ref().unwrap();
    set_mode(&s, other_id, "edit");
    assert!(refresh_scope(&s, other, &fp[other_id]).is_err());
    assert!(readopt_scope(&s, other, &fp[other_id], true).is_err());
}
#[test]
fn a_run_saved_with_the_earlier_format_keeps_its_comparison() {
    let (_temp, s, _ws, session) = fixture();
    let source = tasks::binding(&s, &session).unwrap();
    let (scopes, _, _) = roles(&s, &source, "saved-v2", "Mission", &Policy::default()).unwrap();
    let scope = &scopes[0];
    let id = scope.session_id.as_ref().unwrap();
    let saved = authority_v2(&s, id).unwrap();
    assert!(saved.starts_with("access-v2:"));
    refresh_scope(&s, scope, &saved).unwrap();
    // That format counts every module, so this still stops such a run.
    list_modules(&s, id, &["evidence_inspector"]);
    assert!(refresh_scope(&s, scope, &saved).is_err());
}
#[test]
fn exact_sources_cannot_cross_projects_or_invent_revisions() {
    let (_temp, s, ws, _session) = fixture();
    let reference = desk::ResearchObjectRef {
        kind: "result".into(),
        id: "invented-result".into(),
        revision: "invented-revision".into(),
        start: None,
        end: None,
    };
    assert!(sources(&s, &ws, &[reference]).is_err());
}
#[cfg(unix)] // Unix tools or journalled project writes
#[test]
fn authorized_parameter_variants_run_from_the_capture_after_live_script_changes() {
    let (temp, s, ws, _session) = fixture();
    let root = temp.path().join("project");
    let script="import json, os\np=json.load(open(os.environ['PIPELINE_PARAMETERS_FILE']))\njson.dump({'value':p['x']**2},open('results.json','w'))\n";
    std::fs::write(root.join("analysis.py"), script).unwrap();
    let profile = research::save_execution_profile(
        &s,
        research::SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: ws.clone(),
            name: "Captured quadratic".into(),
            adapter: "command".into(),
            argv: vec!["/usr/bin/python3".into(), "analysis.py".into()],
            cwd: root.to_string_lossy().into(),
            environment: json!({}),
            inputs: vec!["analysis.py".into()],
            timeout_seconds: 30,
            outputs: vec!["results.json".into()],
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let base =
        research::execution_plan::capture(&s, &profile.id, json!({"x":1}), "capture").unwrap();
    // An experiment grid as earlier versions saved one: a captured plan for
    // each value, and the record that lists them.
    let variants: Vec<_> = [2, 3]
        .into_iter()
        .map(|x| {
            let mut plan = base.body.clone();
            plan["parameters"]["x"] = json!(x);
            let operation = format!("variant-{x}");
            let saved = desk::insert(&s, &ws, "execution_plan", "Variant", plan, None, &operation);
            json!({"ordinal":x-2,"factors":{"x":x},"planId":saved.unwrap().id,"excludedReason":null})
        })
        .collect();
    let grid = desk::insert(
        &s,
        &ws,
        "experiment_plan",
        "Two variants",
        json!({"schemaVersion":1,"basePlanId":base.id,"specifications":variants}),
        None,
        "grid",
    )
    .unwrap();
    let policy = Policy {
        experiment_ids: vec![grid.id],
        ..Policy::default()
    };
    let caps = capabilities(&s, &ws, &policy).unwrap();
    assert_eq!(caps.len(), 2);
    authorize_experiments(&s, &ws, &caps).unwrap();
    std::fs::write(
        root.join("analysis.py"),
        "raise RuntimeError('This live script must not run')\n",
    )
    .unwrap();
    for cap in caps {
        let receipt = research::run_execution(
            &s,
            research::RunExecutionRequest {
                profile_id: profile.id.clone(),
                plan_id: Some(cap.id.clone()),
                session_id: None,
                test_only: true,
                operation_id: format!("mission-fixture-{}", cap.id),
            },
        )
        .unwrap();
        assert_eq!(receipt.outcome, "completed");
        let output: Value = serde_json::from_slice(
            &std::fs::read(std::path::Path::new(&receipt.cwd).join("results.json")).unwrap(),
        )
        .unwrap();
        let x = cap.parameters["x"].as_i64().unwrap();
        assert_eq!(output["value"], x * x);
    }
}
