//! One independently supervised CLI process per Workspace turn. No Review state.
use super::super::turn_loop::{ModelClock, TurnEvents, HOST_TIME_LIMIT};
use super::budget::OutputBudget;
use super::input::{Input, INPUT_FRAME_LIMIT};
use super::output::Output;
use super::{approval, protocol, tools, NormalizedEvent, Turn};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Child;
use tokio::sync::watch;

/// The largest tool reply that fits in an input frame with its envelope.
pub(super) const TOOL_REPLY_LIMIT: usize = INPUT_FRAME_LIMIT - 4096;
/// How much of the WSL launcher's error output is kept.
const LAUNCH_ERROR_BYTES: usize = 2048;
/// Limits Claude Code sets on a tool that is still working. Pipeline bounds the
/// turn itself, and a request may wait hours for the researcher.
const TOOL_TIMEOUT: &str = "MCP_TOOL_TIMEOUT";
const TOOL_IDLE_TIMEOUTS: [&str; 2] = [
    "CLAUDE_CODE_SDK_MCP_TOOL_IDLE_TIMEOUT",
    "CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT",
];

/// Removes an inherited limit for each call, whose default is over a day, and
/// turns off the one for a call that reports no progress.
pub(super) fn let_tools_wait(command: &mut tokio::process::Command) {
    command.env_remove(TOOL_TIMEOUT);
    for limit in TOOL_IDLE_TIMEOUTS {
        command.env(limit, "0");
    }
}

/// The temporary folders of one turn, removed when the turn ends.
pub(super) struct TurnFolders {
    /// The turn's instructions and launch files. Its commands may not read it.
    pub(super) private: tempfile::TempDir,
    /// Where the turn's commands start.
    pub(super) working: PathBuf,
    /// The empty folder `working` names when Bash has no lasting root to
    /// write in. Commands can read this one, so nothing is staged in it.
    _empty: Option<tempfile::TempDir>,
}

impl TurnFolders {
    /// Moves the instructions in `args` into private files. macOS has a small
    /// argv budget; prompts themselves travel over the framed stdin pipe.
    pub(super) fn stage(args: &mut [String], working: Option<&Path>) -> Result<Self, String> {
        let private = crate::private_temp::dir("pipeline-turn-").map_err(|e| e.to_string())?;
        for flag in ["--append-system-prompt", "--system-prompt"] {
            if let Some(i) = args.iter().position(|s| s == flag) {
                let path = private.path().join(format!("{}.txt", &flag[2..]));
                std::fs::write(&path, &args[i + 1]).map_err(|e| e.to_string())?;
                args[i] = format!("{flag}-file");
                args[i + 1] = path.to_string_lossy().into_owned();
            }
        }
        let (working, empty) = match working {
            Some(root) => (root.to_path_buf(), None),
            None => {
                let empty =
                    crate::private_temp::scratch("pipeline-working-").map_err(|e| e.to_string())?;
                (empty.path().to_path_buf(), Some(empty))
            }
        };
        Ok(Self {
            private,
            working,
            _empty: empty,
        })
    }
}

pub(super) struct Process {
    child: Child,
    pub(super) input: Input,
    output: Output,
    pid: u32,
    _folders: TurnFolders,
    pub(super) usage_account: Option<String>,
    wsl: Option<super::wsl::OwnedGroup>,
    /// Drains stderr and returns its end for a WSL launcher.
    stderr: Option<tokio::task::JoinHandle<Vec<u8>>>,
}

impl Process {
    /// `sandbox` adds Claude Code's command sandbox settings for a turn that
    /// offers the Bash tool. `working` replaces the process's temporary
    /// working directory when Bash may write in a lasting root.
    pub async fn start(
        mode: crate::agent_runtime::claude::AuthMode,
        args: &[String],
        sandbox: Option<&Value>,
        working: Option<&Path>,
    ) -> Result<Self, String> {
        let wsl = super::wsl::detect_async().await.environment()?;
        Self::start_in(mode, args, sandbox, working, wsl).await
    }

    /// `start` for a turn that already asked whether WSL is available.
    pub async fn start_in(
        mode: crate::agent_runtime::claude::AuthMode,
        args: &[String],
        sandbox: Option<&Value>,
        working: Option<&Path>,
        wsl: Option<super::wsl::Environment>,
    ) -> Result<Self, String> {
        let mut args = args.to_vec();
        let folders = TurnFolders::stage(&mut args, working)?;
        let cwd = folders.working.to_str();
        let (command, status, wsl) = if let Some(environment) = wsl {
            let sandbox = sandbox.cloned();
            let args = args.clone();
            let directory = folders.private.path().to_owned();
            let working = folders.working.clone();
            let (command, status, group) = tokio::task::spawn_blocking(move || {
                environment.prepare(mode, sandbox.as_ref(), &args, &directory, &working)
            })
            .await
            .map_err(|e| e.to_string())??;
            (command, status, Some(group))
        } else {
            let (resolved, status) =
                crate::agent_runtime::claude::verified_auth_with_status(mode).await?;
            let mut command = crate::agent_runtime::claude::verified_auth_command(
                &resolved, mode, sandbox, &args, cwd,
            );
            let_tools_wait(&mut command);
            (command, status, None)
        };
        Self::attach(command, folders, super::usage::account_key(&status), wsl)
    }

    /// Takes ownership of a prepared CLI command and its temporary folders.
    pub(super) fn attach(
        mut command: tokio::process::Command,
        folders: TurnFolders,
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
        let output = Output::new(
            child
                .stdout
                .take()
                .ok_or("Claude Code stdout is unavailable")?,
        );
        let launcher = wsl.is_some();
        let stderr = child.stderr.take().map(|mut stderr| {
            tokio::spawn(async move {
                // Drain without retaining credentials, prompt text, or unbounded
                // logs. The end is kept only for the WSL launcher, and read only
                // when it failed before it started Claude Code.
                let mut tail = Vec::new();
                let mut buffer = [0; 8192];
                while let Ok(read @ 1..) = stderr.read(&mut buffer).await {
                    if launcher {
                        tail.extend_from_slice(&buffer[..read]);
                        tail.drain(..tail.len().saturating_sub(LAUNCH_ERROR_BYTES));
                    }
                }
                tail
            })
        });
        Ok(Self {
            child,
            input: Input::new(stdin),
            output,
            pid,
            _folders: folders,
            usage_account,
            wsl,
            stderr,
        })
    }

    /// `error`, unless Claude Code never started inside WSL. The launcher's own
    /// last line then says more than a closed pipe does.
    async fn launch_error(&mut self, error: String) -> String {
        if self
            .wsl
            .as_ref()
            .is_none_or(super::wsl::OwnedGroup::launched)
        {
            return error;
        }
        let tail = match self.stderr.take() {
            Some(stderr) => tokio::time::timeout(Duration::from_secs(2), stderr)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            None => Vec::new(),
        };
        // wsl.exe writes its own messages in UTF-16.
        let text = String::from_utf8_lossy(&tail).replace('\0', "");
        match text.lines().map(str::trim).rfind(|line| !line.is_empty()) {
            Some(reason) => format!("Pipeline could not start Claude Code inside WSL: {reason}"),
            None => "Pipeline could not start Claude Code inside WSL. Check that WSL starts and that Python 3 runs there.".into(),
        }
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
        self.output.read().await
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
        let initialized = tokio::time::timeout(Duration::from_secs(30), async {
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
        .unwrap_or_else(|_| Err("Claude Code initialization timed out".into()));
        match initialized {
            Ok(initialization) => Ok(initialization),
            Err(error) => Err(self.launch_error(error).await),
        }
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
        Some("mcp_message") => {
            let turn = turn.zip(events.map(|events| events as &dyn TurnEvents));
            tools::message(request, specs, turn).await?
        }
        Some("can_use_tool") => approval::answer(value, turn.zip(events)).await?,
        _ => return Err("Claude requested an unsupported control operation".into()),
    };
    Ok(protocol::control_response(&value["request_id"], response))
}

/// Tool and approval requests one turn may make, as an API turn may
/// (`api::drive`). Those over the limit are refused, so Claude can still answer.
/// One that goes on asking ends the turn.
const TOOL_REQUESTS: usize = 400;
const REFUSED_REQUESTS: usize = 50;
const STEPS_USED: &str = "This did not run: this message has used all the tool requests it may make. Do not use any more tools. Say what you did, what you found and what remains to be done, so the researcher can ask you to continue.";

/// The answer to a tool or approval request over the limit. Claude's other
/// requests are answered as usual.
pub(super) fn over_limit(value: &Value) -> Option<Value> {
    let request = &value["request"];
    let response = match request["subtype"].as_str()? {
        "mcp_message" if request["message"]["method"] == "tools/call" => {
            tools::refused(&request["message"]["id"], STEPS_USED)
        }
        "can_use_tool" => json!({"behavior":"deny","message":STEPS_USED}),
        _ => return None,
    };
    Some(protocol::control_response(&value["request_id"], response))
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

/// What a turn is run with, once its Claude Code process is up.
pub(super) struct Drive<'a, E> {
    pub(super) app: &'a E,
    pub(super) turn: &'a Turn,
    pub(super) prompt: &'a str,
    pub(super) specs: Vec<Value>,
    pub(super) clock: ModelClock,
    pub(super) cancel: watch::Receiver<bool>,
}

pub(super) async fn drive(
    process: &mut Process,
    run: Drive<'_, impl TurnEvents>,
) -> Result<(), String> {
    drive_within(process, run, OutputBudget::default()).await
}

pub(super) async fn drive_within(
    process: &mut Process,
    run: Drive<'_, impl TurnEvents>,
    mut budget: OutputBudget,
) -> Result<(), String> {
    let Drive {
        app,
        turn,
        prompt,
        specs,
        mut clock,
        mut cancel,
    } = run;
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
        let message = json!({"type":"user","message":{"role":"user","content":prompt},"parent_tool_use_id":null,"session_id":""});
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
                    if calls > TOOL_REQUESTS + REFUSED_REQUESTS {
                        return Err("Claude kept asking for tools after this message had used all it may make. Send another message to continue.".into());
                    }
                    if let Some(refusal) = over_limit(&value).filter(|_| calls > TOOL_REQUESTS) {
                        answers.cut_off = true;
                        let written = clock
                            .model(process.write_sized(&refusal))
                            .await
                            .ok_or(MODEL_TIMEOUT)?
                            .map_err(|error| process.output.ended().unwrap_or(error))?;
                        budget.supplied(&value, written);
                        continue;
                    }
                    // Only the tool work is host time. Claude must still read
                    // the answer within the model time. When Claude no longer
                    // waits for it, a request to the researcher is withdrawn.
                    // Other work, such as a local job, still finishes and is
                    // recorded.
                    let answer = clock
                        .host(async {
                            let work = control_answer(&value, &specs, Some(turn), Some(app));
                            tokio::pin!(work);
                            tokio::select! {
                                biased;
                                answer = &mut work => return answer,
                                () = process.output.given_up(&value) => {}
                            }
                            super::super::conversation_tools::calls::give_up_all(&turn.thread);
                            // A command's question can still be on its way. Dropping
                            // it withdraws the card, or keeps it from appearing.
                            if value["request"]["subtype"] == "can_use_tool" {
                                return Ok(protocol::control_response(
                                    &value["request_id"],
                                    json!({"behavior":"deny","message":"The sandboxed command was not approved."}),
                                ));
                            }
                            super::super::host_requests::withdraw_turn(&turn.thread, &turn.id);
                            work.await
                        })
                        .await
                        .ok_or(HOST_TIMEOUT)??;
                    let written = clock
                        .model(process.write_sized(&answer))
                        .await
                        .ok_or(MODEL_TIMEOUT)?
                        .map_err(|error| process.output.ended().unwrap_or(error))?;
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
