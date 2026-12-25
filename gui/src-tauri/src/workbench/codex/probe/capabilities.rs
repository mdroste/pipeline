//! Verify conversation-local web/network overrides on start and resume without
//! sending a model prompt or using the researcher's credentials.
use super::{command_exec_request, response_for, send, thread_start_request};
use serde_json::json;
use std::path::Path;
use tokio::io::BufReader;

pub(super) async fn verify(
    stdin: &mut tokio::process::ChildStdin,
    reader: &mut BufReader<tokio::process::ChildStdout>,
    root: &Path,
) -> Result<(), String> {
    // A confined project must still load its own instructions. Disabling all
    // project documents would hide ancestor-discovery errors but lose behavior.
    let instructions = root.join("AGENTS.md");
    std::fs::write(
        &instructions,
        "Local qualification instructions. No model turn.\n",
    )
    .map_err(|e| e.to_string())?;
    let instructions = instructions.canonicalize().map_err(|e| e.to_string())?;
    for (network, profile) in [
        (false, "workbench-inspect"),
        (true, "workbench-inspect-network"),
        (true, "workbench-edit-network"),
    ] {
        let policy = crate::workbench::capabilities::ConversationCapabilities {
            command_domains: vec!["example.org".into()],
            shell_write: profile.contains("edit"),
            private_folder: false,
        };
        let config = policy.codex_config(network, profile);
        let id = json!(format!("capabilities-{profile}-start"));
        let mut request = thread_start_request(id.clone(), root);
        request["params"]["permissions"] = json!(profile);
        request["params"]["config"] = config.clone();
        send(stdin, &request).await?;
        let started = response_for(reader, &id).await?;
        let local_instructions = started["instructionSources"]
            .as_array()
            .filter(|sources| sources.len() == 1)
            .and_then(|sources| sources[0].as_str())
            .and_then(|path| Path::new(path).canonicalize().ok());
        if local_instructions.as_ref() != Some(&instructions) {
            return Err(format!(
                "Project-local instructions were not preserved: {started}"
            ));
        }
        if started["activePermissionProfile"]["id"] != profile {
            return Err(format!(
                "Conversation capability profile changed: {started}"
            ));
        }
        let thread = started["thread"]["id"]
            .as_str()
            .ok_or("Capability probe thread missing")?;
        let id = json!(format!("capabilities-{profile}-inject"));
        send(stdin,&json!({"method":"thread/inject_items","id":id,"params":{"threadId":thread,"items":[{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic capability fixture. No response requested."}]}]}})).await?;
        response_for(reader, &id).await?;
        let id = json!(format!("capabilities-{profile}-resume"));
        send(stdin,&json!({"method":"thread/resume","id":id,"params":{"threadId":thread,"permissions":profile,"cwd":root,"runtimeWorkspaceRoots":[root],"config":config}})).await?;
        let resumed = response_for(reader, &id).await?;
        if resumed["activePermissionProfile"]["id"] != profile {
            return Err("Conversation capability profile changed on resume".into());
        }
    }
    if std::env::var_os("PIPELINE_PROBE_NETWORK").is_some() {
        verify_network(stdin, reader, root).await?;
    }
    Ok(())
}

async fn verify_network(
    stdin: &mut tokio::process::ChildStdin,
    reader: &mut BufReader<tokio::process::ChildStdout>,
    root: &Path,
) -> Result<(), String> {
    let curl = if cfg!(windows) {
        "curl.exe"
    } else {
        "/usr/bin/curl"
    };
    for (label, url, bypass, allowed) in [
        ("allowed", "https://example.org", false, true),
        ("denied", "https://example.com", false, false),
        ("private", "http://127.0.0.1", false, false),
        ("bypass", "https://example.org", true, false),
    ] {
        let id = json!(format!("capability-network-{label}"));
        let mut command = vec![
            curl.into(),
            "--fail".into(),
            "--silent".into(),
            "--show-error".into(),
            "--max-time".into(),
            "10".into(),
        ];
        if bypass {
            command.extend(["--noproxy".into(), "*".into()]);
        }
        command.push(url.into());
        let mut request = command_exec_request(id.clone(), command, root);
        request["params"]["permissionProfile"] = json!("workbench-inspect-network");
        send(stdin, &request).await?;
        let result = response_for(reader, &id).await?;
        if (result["exitCode"] == 0) != allowed {
            return Err(format!("Command domain policy failed {label}: {result}"));
        }
    }
    Ok(())
}
