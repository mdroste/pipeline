//! A scripted App Server for the review call tests. No account, installed CLI,
//! network or billable turn.
use super::{connection::Connection, connection::PROFILE, invocation::run_connected};
use crate::agent_runtime::codex::AppServerClient;
use crate::pipeline::context_cache::PreparedContext;
use crate::pipeline::correction::Correction;
use crate::pipeline::request::LlmOverrides;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub(super) const PROMPT: &str = "Review the fixture.";
/// What Codex runs a new or copied thread on when the request names no model.
/// A copy doesn't take its parent's.
const DEFAULT_MODEL: &str = "codex-default";

/// Where the server departs from a healthy one.
#[derive(Clone, Copy, Default)]
pub(super) struct Behavior {
    /// Reject every turn after a thread's first before it starts.
    pub refuse_second_turn: bool,
    pub refuse_forks: bool,
    /// Refuse only the first fork, as a server that is briefly busy does.
    pub refuse_one_fork: bool,
    /// Bill a fork's first turn for everything its parent already loaded.
    pub forks_miss: bool,
    /// Accept a fork's turn and never finish it.
    pub forks_hang: bool,
    /// Bury a fork's events under far more than the shared queue holds.
    pub flood: bool,
}

pub(super) struct Fixture {
    pub root: tempfile::TempDir,
    output: tempfile::TempDir,
    pub c: Arc<Connection>,
    app: crate::emit::EventBus,
    seen: Seen,
}

/// Every thread and turn request: method, thread, and any prompt text.
type Seen = Arc<Mutex<Vec<(String, String, String)>>>;

#[derive(Clone, Copy, Default)]
struct Thread {
    turns: u64,
    fork: bool,
    /// Input, output and cached tokens, including a fork's inheritance.
    total: [u64; 3],
}

/// Serves threads `thread-1`, `thread-2`, … and forks `fork-1`, `fork-2`, …
/// Each turn uses 100 more input and 10 more output tokens. Usage totals run on
/// across a thread's turns and start from the parent's on a fork, as the App
/// Server's do.
pub(super) fn fixture(behavior: Behavior) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let seen = Seen::default();
    Fixture {
        c: serve(root.path(), 7, behavior, seen.clone()),
        root,
        output: tempfile::tempdir().unwrap(),
        app: Arc::new(crate::emit::NullEvents),
        seen,
    }
}

fn serve(root: &Path, epoch: u64, behavior: Behavior, log: Seen) -> Arc<Connection> {
    let (client_io, server_io) = tokio::io::duplex(256 * 1024);
    let (read, write) = tokio::io::split(client_io);
    let c = Connection::simulated(root, AppServerClient::from_io(epoch, read, write));
    let cwd = c.cwd.clone();
    tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(server_io);
        let mut lines = BufReader::new(read).lines();
        let mut threads = HashMap::<String, Thread>::new();
        let mut refuse_next_fork = behavior.refuse_one_fork;
        let opened = |id: &str, ephemeral: bool, model: &Value| json!({"thread":{"id":id,"ephemeral":ephemeral},"model":model.as_str().unwrap_or(DEFAULT_MODEL),"modelProvider":crate::agent_runtime::codex::chatgpt::provider::PROVIDER,"cwd":cwd,"runtimeWorkspaceRoots":[],"instructionSources":[],"activePermissionProfile":{"id":PROFILE},"approvalPolicy":"never","approvalsReviewer":"user","sandbox":{"type":"readOnly"}});
        while let Ok(Some(line)) = lines.next_line().await {
            let request: Value = serde_json::from_str(&line).unwrap();
            let method = request["method"].as_str().unwrap().to_string();
            let mut thread = request["params"]["threadId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let text = request["params"]["input"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let (mut before, mut after) = (Vec::new(), Vec::new());
            let refused = || Err(json!({"code":-32600,"message":"thread not found"}));
            let count = |fork: bool| threads.values().filter(|t| t.fork == fork).count() + 1;
            let result = match method.as_str() {
                "account/read" => Ok(
                    json!({"account":{"type":"chatgpt","email":"fixture@example.invalid","planType":"plus"},"requiresOpenaiAuth":true}),
                ),
                "model/list" => Ok(
                    json!({"data":[{"id":"fixture","model":"fixture","displayName":"Fixture","description":"Test","isDefault":true,"defaultReasoningEffort":"high","supportedReasoningEfforts":[{"reasoningEffort":"high","description":"High"},{"reasoningEffort":"low","description":"Low"}]}],"nextCursor":null}),
                ),
                "thread/start" => {
                    thread = format!("thread-{}", count(false));
                    threads.insert(thread.clone(), Thread::default());
                    Ok(opened(&thread, false, &request["params"]["model"]))
                }
                "thread/fork" if behavior.refuse_forks => refused(),
                "thread/fork" if std::mem::take(&mut refuse_next_fork) => refused(),
                "thread/fork" => {
                    assert_eq!(request["params"]["ephemeral"], true);
                    let parent = threads[&thread];
                    assert_eq!(parent.turns, 1, "only a finished thread is forked");
                    thread = format!("fork-{}", count(true));
                    threads.insert(
                        thread.clone(),
                        Thread {
                            turns: 0,
                            fork: true,
                            total: parent.total,
                        },
                    );
                    Ok(opened(&thread, true, &request["params"]["model"]))
                }
                "turn/start" => {
                    let state = threads.get_mut(&thread).unwrap();
                    state.turns += 1;
                    if behavior.refuse_second_turn && state.turns > 1 {
                        refused()
                    } else {
                        let cached = match (state.fork && state.turns == 1, behavior.forks_miss) {
                            (true, false) => 90,
                            (true, true) => 0,
                            (false, _) => 40,
                        };
                        let last = [100, 10, cached];
                        for (total, used) in state.total.iter_mut().zip(last) {
                            *total += used;
                        }
                        let usage = |[input, output, cached]: [u64; 3]| json!({"inputTokens":input,"outputTokens":output,"cachedInputTokens":cached});
                        let turn = format!("{thread}/turn-{}", state.turns);
                        let params = |mut value: Value| {
                            value["threadId"] = json!(thread);
                            value["turnId"] = json!(turn);
                            value
                        };
                        if behavior.flood && state.fork {
                            for index in 0..5_000 {
                                before.push(json!({"method":"item/agentMessage/delta","params":{"threadId":"other","turnId":"other","itemId":"other","delta":format!("token {index}")}}));
                            }
                        }
                        if !(behavior.forks_hang && state.fork) {
                            after = vec![
                                json!({"method":"item/completed","params":params(json!({"item":{"id":format!("{turn}/m"),"type":"agentMessage","phase":"final_answer","text":format!("Report {turn}")}}))}),
                                json!({"method":"thread/tokenUsage/updated","params":params(json!({"tokenUsage":{"total":usage(state.total),"last":usage(last)}}))}),
                                json!({"method":"turn/completed","params":{"threadId":thread,"turn":{"id":turn,"status":"completed"}}}),
                            ];
                            if behavior.flood && state.fork {
                                // Everything arrives before the call reads again.
                                before.append(&mut after);
                            }
                        }
                        Ok(json!({"turn":{"id":turn}}))
                    }
                }
                "thread/read" => {
                    let fork = threads[&thread].fork;
                    assert_eq!(
                        request["params"]["includeTurns"], !fork,
                        "an unsaved thread can't list its turns"
                    );
                    Ok(json!({"thread":{"id":thread,"status":{"type":"idle"},"turns":[]}}))
                }
                "thread/delete" => {
                    assert!(
                        !threads[&thread].fork,
                        "an unsaved thread has nothing to delete"
                    );
                    Ok(json!({}))
                }
                "thread/unsubscribe" | "turn/interrupt" => Ok(json!({})),
                other => panic!("Unexpected request {other}"),
            };
            if method.starts_with("thread/") || method.starts_with("turn/") {
                log.lock().unwrap().push((method, thread, text));
            }
            let reply = match result {
                Ok(result) => json!({"id":request["id"],"result":result}),
                Err(error) => json!({"id":request["id"],"error":error}),
            };
            for frame in before.into_iter().chain([reply]).chain(after) {
                write
                    .write_all(format!("{frame}\n").as_bytes())
                    .await
                    .unwrap();
            }
        }
    });
    c
}

impl Fixture {
    /// Let go of the connection, as a finished call does.
    pub fn leave(&mut self) {
        let (client_io, _) = tokio::io::duplex(1);
        let (read, write) = tokio::io::split(client_io);
        self.c =
            Connection::simulated(self.output.path(), AppServerClient::from_io(0, read, write));
    }

    /// Another process on the same folder, which numbers its threads anew.
    pub fn serve_again(&self, epoch: u64) -> Arc<Connection> {
        serve(
            self.root.path(),
            epoch,
            Behavior::default(),
            self.seen.clone(),
        )
    }

    /// A review call whose material is `context`.
    pub async fn review(&self, prompt: &str, context: &Arc<PreparedContext>) -> String {
        self.call(prompt, "high", Some(context.clone()), None)
            .await
            .unwrap()
    }

    /// One review call, as the executor makes it.
    pub async fn call(
        &self,
        prompt: &str,
        effort: &str,
        shared_context: Option<Arc<PreparedContext>>,
        correction: Option<Correction>,
    ) -> Result<String, String> {
        let overrides = LlmOverrides {
            model: Some("fixture"),
            effort: Some(effort),
            write_dir: self.output.path().to_str(),
            shared_context,
            correction,
            ..Default::default()
        };
        tokio::time::timeout(
            Duration::from_secs(20),
            run_connected(
                self.c.clone(),
                &self.app,
                prompt,
                &["Write"],
                Some("Review evidence carefully."),
                "Fixture",
                &[],
                &overrides,
            ),
        )
        .await
        .unwrap()
    }

    pub async fn correct(&self, correction: Correction, effort: &str) -> Result<String, String> {
        self.call(PROMPT, effort, None, Some(correction)).await
    }

    pub fn seen(&self) -> Vec<(String, String)> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(method, thread, _)| (method.clone(), thread.clone()))
            .collect()
    }

    pub fn count(&self, method: &str) -> usize {
        self.seen()
            .iter()
            .filter(|(seen, _)| seen == method)
            .count()
    }

    /// The prompt of each submitted turn, in order.
    pub fn sent(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .filter(|(method, ..)| method == "turn/start")
            .map(|(_, _, text)| text.clone())
            .collect()
    }

    pub async fn wait_for(&self, method: &str, thread: &str) {
        for _ in 0..500 {
            if self.seen().contains(&step(method, thread)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no {method} for {thread}: {:?}", self.seen());
    }

    pub fn receipts(&self) -> Vec<Value> {
        std::fs::read_dir(self.root.path().join("attempts"))
            .unwrap()
            .map(|entry| {
                serde_json::from_slice(&std::fs::read(entry.unwrap().path()).unwrap()).unwrap()
            })
            .collect()
    }

    pub fn receipt(&self, turn: &str) -> Value {
        self.receipts()
            .into_iter()
            .find(|record| record["turn_id"] == turn)
            .unwrap_or_else(|| panic!("no receipt for {turn}"))
    }
}

pub(super) fn step(method: &str, thread: &str) -> (String, String) {
    (method.to_string(), thread.to_string())
}
