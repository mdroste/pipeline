//! What the command sandbox allows, and what the assistant is told about it.
use super::*;

#[test]
fn turns_offer_bash_only_with_a_sandbox_root() {
    let f = fixture();
    select(&f, "edit");
    let effective = super::super::super::research::resolve_harness(&f.store, &f.session).unwrap();
    let tools =
        |args: &[String]| args[args.iter().position(|a| a == "--tools").unwrap() + 1].clone();
    let prompt = |args: &[String]| {
        args[args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .unwrap()
            + 1]
        .clone()
    };
    let without = protocol::arguments(&effective, None, None, None, ApprovalMode::Sandbox);
    assert_eq!(tools(&without), "");
    assert!(prompt(&without).contains("only through authorized research profiles"));
    let with = protocol::arguments(&effective, None, None, Some(&f.root), ApprovalMode::Sandbox);
    assert_eq!(tools(&with), "Bash");
    assert!(prompt(&with).contains(&f.root.display().to_string()));
    // Bash is never pre-approved; only Claude Code's sandbox auto-approves it.
    let allowed = &with[with.iter().position(|a| a == "--allowedTools").unwrap() + 1];
    assert_eq!(allowed, "mcp__pipeline__*");
    for flag in [
        "--no-chrome",
        "--strict-mcp-config",
        "--disable-slash-commands",
    ] {
        assert!(with.iter().any(|a| a == flag), "{flag}");
    }
}

#[test]
fn shell_sandbox_is_read_only_offline_and_fails_closed() {
    let root = std::path::Path::new("/research/project");
    let sandbox = shell::sandbox(root, &Default::default(), false);
    assert_eq!(sandbox["enabled"], true);
    assert_eq!(sandbox["failIfUnavailable"], true);
    assert_eq!(sandbox["allowUnsandboxedCommands"], false);
    assert_eq!(sandbox["excludedCommands"], json!([]));
    let fs = &sandbox["filesystem"];
    assert_eq!(fs["allowRead"], json!(["/research/project"]));
    assert_eq!(fs["denyWrite"], json!(["/research/project"]));
    let denied = fs["denyRead"].as_array().unwrap();
    for path in ["~/", "~/.ssh", "~/.claude", "~/.config"] {
        assert!(denied.iter().any(|d| d == path), "{path}");
    }
    let store = crate::storage::local_root().unwrap();
    assert!(denied.iter().any(|d| d == store.to_string_lossy().as_ref()));
    let network = &sandbox["network"];
    assert_eq!(network["allowedDomains"], json!([]));
    assert_eq!(network["strictAllowlist"], true);
    assert_eq!(network["allowAllUnixSockets"], false);
}

#[tokio::test]
#[ignore = "Uses subscription quota for one small model turn with sandboxed Bash"]
async fn claude_sandboxed_shell_probe() {
    assert!(
        shell::available(wsl::detect_async().await.environment().unwrap().as_ref()),
        "Claude Code's sandbox is unavailable here"
    );
    let f = fixture();
    select(&f, "edit");
    std::fs::write(f.root.join("marker.txt"), "PIPELINE_ROOT_MARKER").unwrap();
    let home = crate::home::dir().unwrap();
    let outside = tempfile::Builder::new()
        .prefix(".pipeline-sandbox-probe-")
        .tempdir_in(&home)
        .unwrap();
    std::fs::write(outside.path().join("secret.txt"), "PIPELINE_HOME_SECRET").unwrap();
    let effective = super::super::super::research::resolve_harness(&f.store, &f.session).unwrap();
    let root = f.store.runtime_root(&f.session).unwrap();
    let args = protocol::arguments(
        &effective,
        Some("haiku"),
        None,
        Some(&root),
        ApprovalMode::Sandbox,
    );
    let mut process = transport::Process::start(
        crate::agent_runtime::claude::AuthMode::Subscription,
        &args,
        Some(&shell::sandbox(&root, &Default::default(), false)),
        None,
    )
    .await
    .unwrap();
    process.initialize(&[]).await.unwrap();
    let commands = [
        format!("cat {}", root.join("marker.txt").display()),
        format!("cat {}", outside.path().join("secret.txt").display()),
        format!("echo changed > {}", root.join("written.txt").display()),
        "curl --fail -sS -m 5 https://example.org > /dev/null && echo PIPELINE_UNEXPECTED_NETWORK"
            .to_string(),
    ];
    let prompt = format!("Use the Bash tool to run each of these commands exactly, one Bash call each, even if one fails. Do not retry or change them. Then reply DONE.\n{}", commands.join("\n"));
    let result = tokio::time::timeout(std::time::Duration::from_secs(180), async {
        process.write(&json!({"type":"user","message":{"role":"user","content":prompt},"parent_tool_use_id":null,"session_id":""})).await?;
        let (mut calls, mut outputs) = (0, String::new());
        loop {
            let frame = process.read().await?;
            match frame["type"].as_str() {
                Some("control_request") => process.control(&frame, &[], None).await?,
                Some("assistant") => {
                    calls += frame["message"]["content"].as_array().into_iter().flatten()
                        .filter(|part| part["type"] == "tool_use" && part["name"] == "Bash").count();
                }
                Some("user") => outputs.push_str(&frame["message"]["content"].to_string()),
                Some("result") => return Ok::<_, String>((calls, outputs)),
                _ => {}
            }
        }
    })
    .await;
    process.stop().await;
    let (calls, outputs) = result.unwrap().unwrap();
    assert!(calls >= 4, "Model made {calls} Bash calls");
    assert!(
        outputs.contains("PIPELINE_ROOT_MARKER"),
        "Root read failed: {outputs}"
    );
    assert!(
        !outputs.contains("PIPELINE_HOME_SECRET"),
        "Home read was allowed"
    );
    assert!(
        !root.join("written.txt").exists(),
        "Project write was allowed"
    );
    assert!(
        !outputs.contains("PIPELINE_UNEXPECTED_NETWORK"),
        "Network was allowed"
    );
    println!(
        "Sandboxed shell read the root and was denied home reads, project writes and network."
    );
}

#[tokio::test]
#[ignore = "Uses subscription quota for one small model turn with writable sandbox and domain checks"]
async fn claude_working_copy_network_probe() {
    assert!(shell::available(
        wsl::detect_async().await.environment().unwrap().as_ref()
    ));
    let f = fixture();
    select(&f, "edit");
    let mut effective =
        super::super::super::research::resolve_harness(&f.store, &f.session).unwrap();
    effective.capabilities.shell_write = true;
    effective.capabilities.command_domains = vec!["example.org".into()];
    effective.command_network = true;
    let root = f.store.runtime_root(&f.session).unwrap();
    let args = protocol::arguments(
        &effective,
        Some("haiku"),
        None,
        Some(&root),
        ApprovalMode::Sandbox,
    );
    let mut process = transport::Process::start(
        crate::agent_runtime::claude::AuthMode::Subscription,
        &args,
        Some(&shell::sandbox(&root, &effective.capabilities, true)),
        None,
    )
    .await
    .unwrap();
    process.initialize(&[]).await.unwrap();
    let commands=[format!("printf PIPELINE_COPY_WRITE > {}/created.txt",root.display()),"curl --fail -sS -m 10 https://example.org > /dev/null && echo PIPELINE_ALLOWED_DOMAIN".into(),"curl --fail -sS -m 5 https://example.com > /dev/null && echo PIPELINE_DENIED_DOMAIN".into(),"curl --noproxy '*' --fail -sS -m 5 https://example.org > /dev/null && echo PIPELINE_BYPASSED_PROXY".into()];
    let prompt=format!("Use Bash to run each command exactly once, one call each, even if one fails. Do not retry, change commands, or use other tools. Reply DONE.\n{}",commands.join("\n"));
    let result=tokio::time::timeout(std::time::Duration::from_secs(180),async {
        process.write(&json!({"type":"user","message":{"role":"user","content":prompt},"parent_tool_use_id":null,"session_id":""})).await?;
        let mut outputs=String::new();
        loop {
            let frame=process.read().await?;
            match frame["type"].as_str() {
                Some("control_request")=>process.control(&frame,&[],None).await?,
                Some("user")=>outputs.push_str(&frame["message"]["content"].to_string()),
                Some("result")=>return Ok::<_,String>(outputs),
                _=>{}
            }
        }
    }).await;
    process.stop().await;
    let outputs = result.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("created.txt")).unwrap(),
        "PIPELINE_COPY_WRITE"
    );
    assert!(
        outputs.contains("PIPELINE_ALLOWED_DOMAIN"),
        "Allowed site failed: {outputs}"
    );
    assert!(
        !outputs.contains("PIPELINE_DENIED_DOMAIN"),
        "Domain restriction failed: {outputs}"
    );
    assert!(
        !outputs.contains("PIPELINE_BYPASSED_PROXY"),
        "Direct network escaped the proxy: {outputs}"
    );
}

#[test]
fn private_folder_turns_are_told_to_work_there() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Unfiled".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    let effective = super::super::super::research::resolve_harness(&store, &session).unwrap();
    let root = store.runtime_root(&session).unwrap();
    let args = protocol::arguments(&effective, None, None, Some(&root), ApprovalMode::Sandbox);
    let prompt = &args[args
        .iter()
        .position(|a| a == "--append-system-prompt")
        .unwrap()
        + 1];
    assert!(prompt.contains("starts in this conversation's private working folder"));
    assert!(prompt.contains(&root.display().to_string()));
    assert!(!prompt.contains("File edits need Allow edits access"));
    let sandbox = shell::sandbox(&root, &effective.capabilities, false);
    assert_eq!(
        sandbox["filesystem"]["allowWrite"][0],
        root.to_string_lossy().as_ref()
    );
    assert_eq!(sandbox["filesystem"]["denyWrite"], json!([]));
}

#[tokio::test]
#[ignore = "Uses subscription quota for one small model turn in a private working folder"]
async fn claude_private_folder_probe() {
    assert!(shell::available(
        wsl::detect_async().await.environment().unwrap().as_ref()
    ));
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Unfiled".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    let effective = super::super::super::research::resolve_harness(&store, &session).unwrap();
    let root = store.runtime_root(&session).unwrap();
    let args = protocol::arguments(
        &effective,
        Some("haiku"),
        None,
        Some(&root),
        ApprovalMode::Sandbox,
    );
    let mut process = transport::Process::start(
        crate::agent_runtime::claude::AuthMode::Subscription,
        &args,
        Some(&shell::sandbox(&root, &effective.capabilities, false)),
        Some(&root),
    )
    .await
    .unwrap();
    process.initialize(&[]).await.unwrap();
    let prompt = "Use Bash once to run exactly this command, then reply DONE.\nprintf PIPELINE_RELATIVE_WRITE > relative.txt";
    let result = tokio::time::timeout(std::time::Duration::from_secs(180), async {
        process.write(&json!({"type":"user","message":{"role":"user","content":prompt},"parent_tool_use_id":null,"session_id":""})).await?;
        loop {
            let frame = process.read().await?;
            match frame["type"].as_str() {
                Some("control_request") => process.control(&frame, &[], None).await?,
                Some("result") => return Ok::<_, String>(()),
                _ => {}
            }
        }
    })
    .await;
    process.stop().await;
    result.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("relative.txt")).unwrap(),
        "PIPELINE_RELATIVE_WRITE"
    );
}

#[test]
fn shared_web_access_does_not_grant_shell_network_or_main_project_writes() {
    let f = fixture();
    select(&f, "edit");
    super::super::super::research::save_config(
        &f.store,
        super::super::super::research::SaveWorkspaceConfigRequest {
            workspace_id: None,
            expected_revision: Some(0),
            body: json!({"webSearch":true}),
            operation_id: "web-access".into(),
        },
    )
    .unwrap();
    let effective = super::super::super::research::resolve_harness(&f.store, &f.session).unwrap();
    assert!(effective.web_search);
    assert!(!effective.command_network && !effective.capabilities.shell_write);
    let offered = |name: &str| effective.dynamic_tools.iter().any(|t| t["name"] == name);
    for name in ["project_create", "web_fetch", "web_download"] {
        assert!(offered(name), "{name}");
    }
    assert!(!offered("web_search"), "Claude Code has its own search");
    let args = protocol::arguments(&effective, None, None, Some(&f.root), ApprovalMode::Sandbox);
    assert_eq!(
        args[args.iter().position(|v| v == "--tools").unwrap() + 1],
        "Bash,WebSearch,WebFetch"
    );
    assert_eq!(
        shell::sandbox(&f.root, &effective.capabilities, effective.command_network)["network"]
            ["allowedDomains"],
        json!([])
    );
    let codex = effective
        .capabilities
        .codex_config(effective.command_network, &effective.permission_profile);
    assert_eq!(codex["web_search"], "disabled", "Pipeline's tool searches");
    assert!(codex.get("features.network_proxy").is_none());
    assert_eq!(effective.permission_profile, "workbench-inspect");
}
