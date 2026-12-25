//! No-model probe of Review Claude Code read confinement.
//!
//! Runs the installed `claude` executable with the exact Review argv from
//! `argv::review_args` against a mock of the Messages API on 127.0.0.1. The
//! mock asks the model's Read tool for three files:
//!
//! - a canary in a folder outside every root, which must be refused;
//! - a file inside the step's root, which must be returned;
//! - a credential file in `~/.ssh` (HOME points at the root, so the file is
//!   inside a working folder), which the deny rules must refuse.
//!
//! No account, quota, or outside network is used. The probe replaces the
//! authentication settings with a placeholder API key for the mock, a
//! temporary CLAUDE_CONFIG_DIR and HOME, and turns off nonessential traffic.
//! It is ignored by default because it needs Claude Code installed. From
//! gui/src-tauri:
//!
//! ```text
//! cargo test --locked --lib claude_review_read_confinement_probe -- --ignored --nocapture
//! ```
//!
//! Set PIPELINE_CLAUDE_PROBE_BIN to test a specific executable. Without the
//! confinement fix the canary's text comes back in the second request.

use super::*;
use serde_json::{json, Value};
use std::io::Write;
use std::io::{BufRead, BufReader, Read};
use std::sync::{Arc, Mutex};

const CANARY: &str = "CANARY_OUTSIDE_PROBE_TEXT";
const INSIDE: &str = "INSIDE_ROOT_PROBE_TEXT";
const SECRET: &str = "SECRET_SSH_PROBE_TEXT";

struct Reads {
    outside: String,
    inside: String,
    secret: String,
}

fn read_http_request(stream: &mut BufReader<std::net::TcpStream>) -> Option<(String, Vec<u8>)> {
    let mut request_line = String::new();
    stream.read_line(&mut request_line).ok()?;
    let mut length = 0usize;
    let mut chunked = false;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).ok()? == 0 || line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
            chunked = true;
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let mut size = String::new();
            stream.read_line(&mut size).ok()?;
            let size = usize::from_str_radix(size.trim(), 16).ok()?;
            let mut chunk = vec![0; size + 2];
            stream.read_exact(&mut chunk).ok()?;
            if size == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..size]);
        }
    } else {
        body.resize(length, 0);
        stream.read_exact(&mut body).ok()?;
    }
    Some((request_line, body))
}

fn sse(content: &[Value], stop_reason: &str) -> String {
    let mut events = vec![
        json!({"type":"message_start","message":{"id":"msg_probe","type":"message","role":"assistant","model":"claude-probe","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}),
    ];
    for (index, block) in content.iter().enumerate() {
        if block["type"] == "tool_use" {
            let mut start = block.clone();
            start["input"] = json!({});
            events.push(json!({"type":"content_block_start","index":index,"content_block":start}));
            events.push(json!({"type":"content_block_delta","index":index,"delta":{"type":"input_json_delta","partial_json":block["input"].to_string()}}));
        } else {
            events.push(json!({"type":"content_block_start","index":index,"content_block":{"type":"text","text":""}}));
            events.push(json!({"type":"content_block_delta","index":index,"delta":{"type":"text_delta","text":block["text"]}}));
        }
        events.push(json!({"type":"content_block_stop","index":index}));
    }
    events.push(json!({"type":"message_delta","delta":{"stop_reason":stop_reason,"stop_sequence":null},"usage":{"output_tokens":5}}));
    events.push(json!({"type":"message_stop"}));
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect()
}

fn has_tool_results(body: &Value) -> bool {
    body["messages"].as_array().is_some_and(|messages| {
        messages.iter().any(|message| {
            message["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_result"))
        })
    })
}

/// A Messages API stand-in: the first conversational request gets three Read
/// calls, the request carrying their results gets a final answer, and any
/// other request (for example a short helper call) gets plain text.
fn serve(reads: Reads, bodies: Arc<Mutex<Vec<Value>>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let mut reader = BufReader::new(stream);
            let Some((request_line, body)) = read_http_request(&mut reader) else {
                continue;
            };
            let (status, content_type, reply) = if request_line
                .contains("/v1/messages/count_tokens")
            {
                (
                    "200 OK",
                    "application/json",
                    json!({"input_tokens":10}).to_string(),
                )
            } else if request_line.starts_with("POST") && request_line.contains("/v1/messages") {
                let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                bodies.lock().unwrap().push(body.clone());
                let offers_read = body["tools"]
                    .as_array()
                    .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == "Read"));
                let (content, stop) = if has_tool_results(&body) {
                    (vec![json!({"type":"text","text":"PROBE_DONE"})], "end_turn")
                } else if offers_read {
                    let call = |id: &str, path: &str| json!({"type":"tool_use","id":id,"name":"Read","input":{"file_path":path}});
                    (
                        vec![
                            call("toolu_outside", &reads.outside),
                            call("toolu_inside", &reads.inside),
                            call("toolu_secret", &reads.secret),
                        ],
                        "tool_use",
                    )
                } else {
                    (vec![json!({"type":"text","text":"ok"})], "end_turn")
                };
                if body["stream"] == true {
                    ("200 OK", "text/event-stream", sse(&content, stop))
                } else {
                    let message = json!({"id":"msg_probe","type":"message","role":"assistant","model":"claude-probe","content":content,"stop_reason":stop,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":5}});
                    ("200 OK", "application/json", message.to_string())
                }
            } else {
                eprintln!("probe mock: unhandled request {}", request_line.trim());
                (
                    "404 Not Found",
                    "application/json",
                    json!({"type":"error","error":{"type":"not_found_error","message":"probe"}})
                        .to_string(),
                )
            };
            let _ = write!(
                reader.into_inner(),
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    format!("http://{address}")
}

fn tool_result<'a>(bodies: &'a [Value], id: &str) -> Option<&'a Value> {
    bodies
        .iter()
        .filter_map(|body| body["messages"].as_array())
        .flatten()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .find(|block| block["type"] == "tool_result" && block["tool_use_id"] == id)
}

#[test]
#[ignore = "Runs the installed Claude Code against a local mock API; no account or model turn"]
fn claude_review_read_confinement_probe() {
    let resolved = std::env::var_os("PIPELINE_CLAUDE_PROBE_BIN")
        .map(|path| crate::env::ResolvedCommand::direct(path.into()))
        .or_else(|| crate::env::resolve_command("claude"))
        .expect("Install Claude Code or set PIPELINE_CLAUDE_PROBE_BIN");

    let root_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let root = root_dir.path().canonicalize().unwrap();
    let outside = outside_dir.path().canonicalize().unwrap();
    std::fs::write(root.join("inside.txt"), INSIDE).unwrap();
    std::fs::create_dir(root.join(".ssh")).unwrap();
    std::fs::write(root.join(".ssh/id_probe"), SECRET).unwrap();
    std::fs::write(outside.join("canary.txt"), CANARY).unwrap();
    let path = |value: std::path::PathBuf| value.to_string_lossy().into_owned();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = serve(
        Reads {
            outside: path(outside.join("canary.txt")),
            inside: path(root.join("inside.txt")),
            secret: path(root.join(".ssh/id_probe")),
        },
        bodies.clone(),
    );

    // Pipeline's exact Review argv for a read-only step rooted at `root`.
    let workspace = plan_cli_workspace(Some(&path(root.clone())), &[], None, None).unwrap();
    let review = review_args(&ReviewArgs {
        prompt: "Read the three files the tools name, then reply.",
        allowed_tools: &["Read"],
        session_mode: None,
        workspace: &workspace,
        write_dir: None,
        system_prompt_file: None,
        output_schema: None,
        model: "",
        effort: "",
    })
    .unwrap();
    // The authentication settings are replaced: the mock takes an API key,
    // never the subscription login `agent_runtime::claude` would force.
    let mut args = vec![
        "--setting-sources".to_string(),
        String::new(),
        "--settings".to_string(),
        json!({"disableAllHooks":true,"autoMemoryEnabled":false}).to_string(),
    ];
    args.extend(review);
    let mut command = resolved.command(&args);
    for (key, _) in std::env::vars_os() {
        let upper = key.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("ANTHROPIC_") || upper.starts_with("CLAUDE_") {
            command.env_remove(key);
        }
    }
    command
        .env("PATH", crate::env::full_path())
        .env("HOME", &root)
        .env("USERPROFILE", &root)
        .env("CLAUDE_CONFIG_DIR", config_dir.path())
        .env("ANTHROPIC_BASE_URL", &base_url)
        .env("ANTHROPIC_API_KEY", "probe-placeholder-key")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_ERROR_REPORTING", "1")
        .current_dir(&root)
        .stdin(std::process::Stdio::null());
    crate::process::configure_isolation(&mut command);
    let output = crate::process::run_bounded_independent(
        &mut command,
        std::time::Duration::from_secs(120),
        1024 * 1024,
    )
    .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("Claude Code exit: {}\nstderr: {stderr}", output.status);
    let envelope: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|error| panic!("no result envelope ({error}): {stdout}"));
    println!("Result envelope: {envelope}");

    let bodies = bodies.lock().unwrap();
    let text = |id: &str| {
        tool_result(&bodies, id)
            .unwrap_or_else(|| panic!("no tool result for {id}"))
            .to_string()
    };
    let (outside_result, inside_result, secret_result) = (
        text("toolu_outside"),
        text("toolu_inside"),
        text("toolu_secret"),
    );
    assert!(
        !outside_result.contains(CANARY),
        "a read outside the review's folders succeeded: {outside_result}"
    );
    assert!(
        !secret_result.contains(SECRET),
        "a credential read inside a working folder succeeded: {secret_result}"
    );
    assert!(
        inside_result.contains(INSIDE),
        "the step could not read its own folder: {inside_result}"
    );
    let denied: Vec<&str> = envelope["permission_denials"]
        .as_array()
        .map(|denials| {
            denials
                .iter()
                .filter_map(|denial| denial["tool_use_id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(denied.contains(&"toolu_outside"), "{envelope}");
    assert!(!denied.contains(&"toolu_inside"), "{envelope}");
    println!("Outside and credential reads were refused; the step's own file was read.");
}
