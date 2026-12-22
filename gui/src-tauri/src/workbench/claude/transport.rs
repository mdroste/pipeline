//! One independently supervised CLI process per Workspace turn. No Review state.
use super::super::turn_loop::{ModelClock, TurnEvents, HOST_TIME_LIMIT};
use super::budget::OutputBudget;
use super::input::{Input, INPUT_FRAME_LIMIT};
use super::*;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStdout};

/// The largest tool reply that fits in an input frame with its envelope.
pub(super) const TOOL_REPLY_LIMIT: usize = INPUT_FRAME_LIMIT - 4096;
/// The most Claude Code may write in one frame. It echoes each tool result, and
/// the echo can carry the result twice, so this is twice the input limit.
const OUTPUT_FRAME_LIMIT: usize = 2 * INPUT_FRAME_LIMIT;

pub(super) struct Process {
    child: Child,
    pub(super) input: Input,
    stdout: BufReader<ChildStdout>,
    pid: u32,
    _directory: tempfile::TempDir,
    pub(super) usage_account: Option<String>,
    wsl: Option<super::wsl::OwnedGroup>,
}

impl Process {
    /// `sandbox` adds Claude Code's command sandbox settings for a turn that
    /// offers the Bash tool. `working` replaces the process's temporary
    /// working directory when Bash may write in a lasting root.
    pub async fn start(
        mode: crate::agent_runtime::claude::AuthMode,
        args: &[String],
        sandbox: Option<&Value>,
        working: Option<&std::path::Path>,
    ) -> Result<Self, String> {
        let wsl = super::wsl::detect_async().await.environment()?;
        Self::start_in(mode, args, sandbox, working, wsl).await
    }

    /// `start` for a turn that already asked whether WSL is available.
    pub async fn start_in(
        mode: crate::agent_runtime::claude::AuthMode,
        args: &[String],
        sandbox: Option<&Value>,
        working: Option<&std::path::Path>,
        wsl: Option<super::wsl::Environment>,
    ) -> Result<Self, String> {
        let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut args = args.to_vec();
        // macOS has a small argv budget. Keep large profile/context text in
        // private files; prompts themselves travel over the framed stdin pipe.
        for flag in ["--append-system-prompt", "--system-prompt"] {
            if let Some(i) = args.iter().position(|s| s == flag) {
                let path = directory.path().join(format!("{}.txt", &flag[2..]));
                std::fs::write(&path, &args[i + 1]).map_err(|e| e.to_string())?;
                args[i] = format!("{flag}-file");
                args[i + 1] = path.to_string_lossy().into_owned();
            }
        }
        let cwd = working.unwrap_or(directory.path()).to_str();
        let (command, status, wsl) = if let Some(environment) = wsl {
            let sandbox = sandbox.cloned();
            let args = args.clone();
            let directory = directory.path().to_owned();
            let working = working.map(std::path::Path::to_owned);
            let (command, status, group) = tokio::task::spawn_blocking(move || {
                environment.prepare(
                    mode,
                    sandbox.as_ref(),
                    &args,
                    &directory,
                    working.as_deref(),
                )
            })
            .await
            .map_err(|e| e.to_string())??;
            (command, status, Some(group))
        } else {
            let (resolved, status) =
                crate::agent_runtime::claude::verified_auth_with_status(mode).await?;
            (
                crate::agent_runtime::claude::verified_auth_command(
                    &resolved, mode, sandbox, &args, cwd,
                ),
                status,
                None,
            )
        };
        Self::attach(command, directory, super::usage::account_key(&status), wsl)
    }

    /// Takes ownership of a prepared CLI command and its private folder.
    pub(super) fn attach(
        mut command: tokio::process::Command,
        directory: tempfile::TempDir,
        usage_account: Option<String>,
        wsl: Option<super::wsl::OwnedGroup>,
    ) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start Claude Code: {e}"))?;
        let pid = child
            .id()
            .ok_or("Claude Code did not report a process ID")?;
        crate::process_tree::register_independent_child_pid(pid);
        let stdin = child
            .stdin
            .take()
            .ok_or("Claude Code stdin is unavailable")?;
        let stdout = BufReader::new(
            child
                .stdout
                .take()
                .ok_or("Claude Code stdout is unavailable")?,
        );
        if let Some(mut stderr) = child.stderr.take() {
            tokio::spawn(async move {
                // Drain without retaining credentials, prompt text, or unbounded logs.
                let mut buffer = [0; 8192];
                while matches!(stderr.read(&mut buffer).await, Ok(n) if n > 0) {}
            });
        }
        Ok(Self {
            child,
            input: Input::new(stdin),
            stdout,
            pid,
            _directory: directory,
            usage_account,
            wsl,
        })
    }

    pub async fn write(&mut self, value: &Value) -> Result<(), String> {
        self.write_sized(value).await.map(|_| ())
    }

    /// One frame, returning its size on the wire.
    async fn write_sized(&mut self, value: &Value) -> Result<usize, String> {
        self.input.write(value).await
    }

    pub async fn read(&mut self) -> Result<Value, String> {
        self.read_sized().await.map(|(value, _)| value)
    }

    /// One frame and its size on the wire, which a turn counts against its budget.
    async fn read_sized(&mut self) -> Result<(Value, usize), String> {
        let line = crate::pipeline::logging::next_bounded_line(&mut self.stdout, OUTPUT_FRAME_LIMIT).await.map_err(|e| e.to_string())?
            .ok_or("Claude Code closed its output before completing the turn. Check its selected sign-in and CLI version.")?;
        if line.truncated {
            return Err("Claude output exceeded its frame limit".into());
        }
        serde_json::from_str(&line.text)
            .map(|value| (value, line.text.len()))
            .map_err(|_| "Claude Code emitted invalid stream-json".into())
    }

    pub async fn initialize(&mut self, specs: &[Value]) -> Result<Value, String> {
        self.initialize_with(specs, false).await
    }

    /// `ask_unchecked` has Claude Code ask about a command that Automatic review
    /// can't check in this session, instead of refusing it. Set it only for a
    /// turn whose requests a person answers.
    pub async fn initialize_with(
        &mut self,
        specs: &[Value],
        ask_unchecked: bool,
    ) -> Result<Value, String> {
        let mut request = json!({"subtype":"initialize","hooks":{}});
        if ask_unchecked {
            request["askWhenAutoModeCannotCheck"] = json!(true);
        }
        tokio::time::timeout(Duration::from_secs(30), async {
            self.write(
                &json!({"type":"control_request","request_id":"pipeline-init","request":request}),
            )
            .await?;
            for _ in 0..128 {
                let value = self.read().await?;
                if value["type"] == "control_response"
                    && value["response"]["request_id"] == "pipeline-init"
                {
                    if value["response"]["subtype"] != "success" {
                        return Err("Claude Code initialization was rejected".into());
                    }
                    let initialization = value["response"]["response"].clone();
                    self.input.initialized(&initialization).await;
                    return Ok(initialization);
                }
                if value["type"] == "control_request" {
                    self.control(&value, specs, None).await?;
                }
            }
            Err("Claude Code initialization exceeded its message limit".into())
        })
        .await
        .map_err(|_| "Claude Code initialization timed out".to_string())?
    }

    pub(super) async fn control(
        &mut self,
        value: &Value,
        specs: &[Value],
        turn: Option<&Turn>,
    ) -> Result<(), String> {
        let answer = control_answer(value, specs, turn, None::<&tauri::AppHandle>).await?;
        self.write(&answer).await
    }

    pub async fn stop(&mut self) {
        if let Some(group) = self.wsl.take() {
            let _ = tokio::task::spawn_blocking(move || group.stop()).await;
        }
        self.input.shut_down().await;
        if self.pid > 0 {
            crate::process_tree::kill_independent_process(self.pid);
            let _ = self.child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await;
            crate::process_tree::unregister_independent_child_pid(self.pid);
            self.pid = 0;
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Some(group) = self.wsl.take() {
            group.stop();
        }
        if self.pid > 0 {
            crate::process_tree::kill_independent_process(self.pid);
            let _ = self.child.start_kill();
            crate::process_tree::unregister_independent_child_pid(self.pid);
        }
    }
}

/// Pipeline's control response frame for one of Claude's control requests.
async fn control_answer(
    value: &Value,
    specs: &[Value],
    turn: Option<&Turn>,
    events: Option<&impl TurnEvents>,
) -> Result<Value, String> {
    let request = &value["request"];
    let response = match request["subtype"].as_str() {
        Some("mcp_message") => tools::message(request, specs, turn).await?,
        Some("can_use_tool") => approval::answer(value, turn.zip(events)).await?,
        _ => return Err("Claude requested an unsupported control operation".into()),
    };
    Ok(protocol::control_response(&value["request_id"], response))
}

/// Model time allowed for one turn, including exchanges with Claude's stdin
/// and stdout. Time spent running a command in Claude's Bash tool or in
/// Pipeline's project tools, including a local job that a research run waits
/// for under its own profile timeout, is not counted.
const MODEL_TIME_LIMIT: Duration = Duration::from_secs(60 * 60);
const MODEL_TIMEOUT: &str = "Claude turn timed out after 60 minutes of model time. Time spent in commands, project tools and local jobs is not counted.";
const HOST_TIMEOUT: &str =
    "Claude turn stopped after 4 hours in commands, project tools and local jobs.";

pub(super) fn turn_clock() -> ModelClock {
    ModelClock::new(MODEL_TIME_LIMIT, HOST_TIME_LIMIT)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn drive(
    process: &mut Process,
    app: &impl TurnEvents,
    turn: &Turn,
    prompt: &protocol::Prompt,
    specs: Vec<Value>,
    clock: ModelClock,
    cancel: watch::Receiver<bool>,
) -> Result<(), String> {
    let budget = OutputBudget::default();
    drive_within(process, app, turn, prompt, specs, clock, cancel, budget).await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn drive_within(
    process: &mut Process,
    app: &impl TurnEvents,
    turn: &Turn,
    prompt: &protocol::Prompt,
    specs: Vec<Value>,
    mut clock: ModelClock,
    mut cancel: watch::Receiver<bool>,
    mut budget: OutputBudget,
) -> Result<(), String> {
    let work = async {
        turn.emit(
            app,
            NormalizedEvent::TurnStarted {
                epoch: turn.epoch,
                thread_id: turn.thread.clone(),
                turn_id: turn.id.clone(),
                turn: json!({"id":turn.id,"status":"inProgress"}),
            },
        )
        .await?;
        let message = json!({"type":"user","message":{"role":"user","content":prompt.text},"parent_tool_use_id":null,"session_id":""});
        clock
            .model(process.write(&message))
            .await
            .ok_or(MODEL_TIMEOUT)??;
        let mut answers = super::answers::Answers::default();
        let mut calls = 0;
        // A result arrived while an added message was waiting to be read.
        let mut held = false;
        let mut activity = super::activity::Activity::default();
        loop {
            // Claude's own tools run inside the CLI, so a command in progress
            // looks like silence here. It is host time, not model time.
            let frame = if activity.running() {
                clock.host(process.read_sized()).await.ok_or(HOST_TIMEOUT)?
            } else {
                clock
                    .model(process.read_sized())
                    .await
                    .ok_or(MODEL_TIMEOUT)?
            };
            let (value, size) = frame?;
            budget.frame(&value, size)?;
            activity.observe(&value, turn, app).await?;
            // An added message that Claude hasn't read yet gets its own answer
            // after this result, so the turn goes on.
            let succeeded = super::answers::succeeded(&value);
            let last = value["type"] == "result" && (!succeeded || process.input.finish().await);
            for event in answers.observe(&value, turn, last) {
                turn.emit(app, event.clone()).await?;
                match &event {
                    NormalizedEvent::ItemStarted { item_id, item, .. } => turn
                        .unsaved
                        .set(item_id, item["text"].as_str().unwrap_or_default()),
                    NormalizedEvent::ItemCompleted { item_id, .. } => turn.unsaved.saved(item_id),
                    _ => {}
                }
            }
            match value["type"].as_str() {
                Some("control_request") => {
                    calls += 1;
                    if calls > 128 {
                        return Err("Claude turn exceeded its tool/control request budget".into());
                    }
                    // Only the tool work is host time. Claude must still read
                    // the answer within the model time.
                    let answer = clock
                        .host(control_answer(&value, &specs, Some(turn), Some(app)))
                        .await
                        .ok_or(HOST_TIMEOUT)??;
                    let written = clock
                        .model(process.write_sized(&answer))
                        .await
                        .ok_or(MODEL_TIMEOUT)??;
                    budget.supplied(&value, written);
                }
                Some("stream_event") if value["parent_tool_use_id"].is_null() => {
                    if let Some(delta) = value["event"]["delta"]["text"].as_str() {
                        let item_id = format!("{}-assistant-{}", turn.id, answers.stream_index());
                        turn.unsaved.append(&item_id, delta);
                        let _ = app.publish(&NormalizedEvent::AgentMessageDelta {
                            epoch: turn.epoch,
                            thread_id: turn.thread.clone(),
                            turn_id: turn.id.clone(),
                            item_id,
                            delta: delta.into(),
                        });
                    }
                }
                Some("rate_limit_event") => {
                    super::usage::record(&value, process.usage_account.as_deref())
                }
                Some("command_lifecycle") => {
                    process.input.observe(&value).await;
                    // Claude Code dropped the message this turn was held open for.
                    if held
                        && !matches!(value["state"].as_str(), Some("queued" | "started"))
                        && process.input.finish().await
                    {
                        return Ok(());
                    }
                    held &= value["state"] != "started";
                }
                Some("result") if succeeded && !last => held = true,
                Some("result") => {
                    if !succeeded {
                        return Err(value["result"].as_str().map(str::to_owned).unwrap_or_else(
                            || format!("Claude run failed: {}", value["subtype"]),
                        ));
                    }
                    if !answers.final_received {
                        return Err("Claude returned no assistant response".into());
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
    };
    tokio::select! {
        result = work => result,
        _ = cancel.changed() => Err("interrupted".into()),
    }
}

#[tauri::command]
pub async fn workbench_claude_model_catalog(
    runtime: Option<String>,
) -> Result<crate::connections::models::ModelCatalog, String> {
    let args = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--safe-mode",
        "--tools",
        "",
        "--no-session-persistence",
    ]
    .map(str::to_owned);
    let mode = crate::agent_runtime::claude::AuthMode::from_runtime(
        runtime.as_deref().unwrap_or("claude"),
    )?;
    let mut process = Process::start(mode, &args, None, None).await?;
    let result = process.initialize(&[]).await;
    process.stop().await;
    let initialization = result?;
    protocol::validate_model(&initialization, None, None)?;
    let models = initialization["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| {
            let name = item["value"].as_str()?;
            if name == "default" {
                return None;
            }
            Some(crate::connections::models::WorkspaceModel {
                id: name.into(),
                model: name.into(),
                display_name: item["displayName"].as_str().unwrap_or(name).into(),
                description: item["description"].as_str().unwrap_or("").into(),
                is_default: false,
                default_reasoning_effort: String::new(),
                supported_reasoning_efforts: item["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|v| crate::connections::models::ReasoningEffortOption {
                        reasoning_effort: v.into(),
                        description: v.into(),
                    })
                    .collect(),
            })
        })
        .collect();
    Ok(crate::connections::models::ModelCatalog { models })
}
