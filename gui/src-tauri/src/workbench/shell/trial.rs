//! Whether this Linux system lets Pipeline build the sandbox commands run in.
//! Bubblewrap can be installed and `/dev/fuse` open to this account while the
//! system forbids the user namespaces a command is confined with, and then every
//! command fails. So one command is tried, the way every command runs.
//!
//! Rules:
//! - `allows` answers each time a turn shows a model its tools, so it never
//!   waits. It says what is known, and starts a trial in the background when one
//!   is due. Commands are shown until a trial has failed: one that can't be
//!   confined doesn't run, and says why.
//! - Only that list changes. What a conversation may use, and the fingerprint
//!   made of it, don't depend on a trial.
//! - A success holds until Pipeline quits. A refusal is an administrator's to
//!   change, so it is tried again when someone opens **Access**.
//!   Any other failure may pass by itself, and is also tried again after a while.
//! - Internet access needs more of the system, so it has a trial of its own,
//!   run only once a conversation has that access on.
//!
//! The decisions here are plain functions, tested on every system.

use serde_json::Value;
#[cfg(target_os = "linux")]
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const REFUSED: &str = "This system doesn't let Pipeline create the sandbox commands need. An administrator can allow unprivileged user namespaces.";
const NETWORK_TOOLS: &str =
    "Install slirp4netns, iproute2, iptables and util-linux to give commands internet access.";
/// How long a failure that isn't a refusal stands before a turn has it tried again.
const RETRY: Duration = Duration::from_secs(5 * 60);
const ANSWER: &str = "pipeline-ready";

/// What a trial showed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Works,
    /// The system forbids the sandbox.
    Refused,
    /// It failed in another way, described for the researcher.
    Failed(String),
}

/// What is known about one kind of command: with internet access, or without.
struct Known {
    last: Option<(Outcome, Instant)>,
    running: bool,
}

impl Known {
    const fn nothing() -> Self {
        Self {
            last: None,
            running: false,
        }
    }

    fn works(&self) -> bool {
        matches!(self.last, Some((Outcome::Works, _)))
    }

    /// Whether to show a model these commands.
    fn allows(&self) -> bool {
        self.last.is_none() || self.works()
    }

    /// Whether a turn that shows them should start a trial.
    fn due(&self, now: Instant) -> bool {
        !self.running
            && match &self.last {
                None => true,
                Some((Outcome::Failed(_), ended)) => now.duration_since(*ended) >= RETRY,
                Some(_) => false,
            }
    }

    /// Whether any conversation has asked for these commands.
    fn asked(&self) -> bool {
        self.running || self.last.is_some()
    }

    fn learn(&mut self, outcome: Outcome, now: Instant) {
        self.running = false;
        if !self.works() {
            self.last = Some((outcome, now));
        }
    }

    fn reason(&self) -> Option<String> {
        match &self.last {
            None | Some((Outcome::Works, _)) => None,
            Some((Outcome::Refused, _)) => Some(REFUSED.into()),
            Some((Outcome::Failed(reason), _)) => Some(reason.clone()),
        }
    }
}

/// What the trial command's result says about every other command.
fn judge(result: Result<Value, String>) -> Outcome {
    match result {
        Ok(value)
            if value["exitCode"] == 0
                && value["stdout"].as_str().map(str::trim) == Some(ANSWER) =>
        {
            Outcome::Works
        }
        // The folder opened, and the guard stopped before the command.
        Ok(value) => Outcome::Failed(could_not_start(said(&value))),
        Err(reason) if reason.starts_with(REFUSED) => Outcome::Refused,
        Err(reason) => Outcome::Failed(reason),
    }
}

/// A finished command's result, once the server of its folder has stopped.
/// `opened` is this side's own record that the guard mounted the folder, which
/// comes before the command's first instruction. Without it the command never
/// ran, and whatever stopped it is the answer: Bubblewrap's words or the
/// guard's. The server only noticed that the guard had gone, so its error counts
/// when they said nothing. A command that did run keeps its result, whatever its
/// exit code.
pub(super) fn settle(
    result: Result<Value, String>,
    opened: bool,
    server: Result<(), String>,
) -> Result<Value, String> {
    let value = result?;
    if opened {
        return server.map(|()| value);
    }
    let said = said(&value);
    if said.is_empty() {
        server?;
    }
    if !refuses(said) {
        return Err(could_not_start(said));
    }
    Err(format!("{REFUSED} The system said: {}", brief(said)))
}

/// The sandbox library's own reason for not starting a command.
pub(super) fn not_started(reason: &str) -> String {
    let network = reason.contains("networkProxy requires");
    if network && reason.contains("which this host refused") {
        format!("{REFUSED} The system said: {}", brief(reason))
    } else if network && (reason.contains("on PATH") || reason.contains("util-linux")) {
        NETWORK_TOOLS.into()
    } else {
        could_not_start(reason)
    }
}

fn could_not_start(reason: &str) -> String {
    if reason.is_empty() {
        "The command sandbox stopped before the command could start.".into()
    } else {
        format!("The command sandbox could not start: {}", brief(reason))
    }
}

fn said(value: &Value) -> &str {
    value["stderr"].as_str().unwrap_or_default().trim()
}

fn brief(reason: &str) -> &str {
    crate::text::prefix(reason, 1000)
}

/// Whether Bubblewrap or the guard was denied a namespace, or the mounts and
/// address maps inside one. Error 28 is a limit of zero namespaces. A folder
/// Bubblewrap can't reach is not the system's refusal.
fn refuses(said: &str) -> bool {
    let said = said.to_lowercase();
    let folder = ["can't find source path", "can't bind mount"];
    let refusal = [
        "namespace",
        "permission denied",
        "operation not permitted",
        "os error 28",
    ];
    !folder.iter().any(|words| said.contains(words))
        && refusal.iter().any(|words| said.contains(words))
}

#[cfg(target_os = "linux")]
static OFFLINE: Mutex<Known> = Mutex::new(Known::nothing());
#[cfg(target_os = "linux")]
static ONLINE: Mutex<Known> = Mutex::new(Known::nothing());

#[cfg(target_os = "linux")]
fn known(network: bool) -> MutexGuard<'static, Known> {
    let known = if network { &ONLINE } else { &OFFLINE };
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether to show a model commands, as far as is known now.
#[cfg(target_os = "linux")]
pub(super) fn allows(network: bool) -> bool {
    let ask = |network: bool| {
        let mut known = known(network);
        // The test program can't act as the guard, so a trial there fails.
        if !cfg!(test) && known.due(Instant::now()) {
            known.running = true;
            tauri::async_runtime::spawn(attempt(network));
        }
        known.allows()
    };
    ask(false) && (!network || ask(true))
}

/// Why commands can't run, after trying again whatever isn't known to work.
#[cfg(target_os = "linux")]
pub(super) async fn check() -> Option<String> {
    if let Some(reason) = recheck(false).await {
        return Some(reason);
    }
    if !known(true).asked() {
        return None;
    }
    let reason = recheck(true).await?;
    Some(format!(
        "Commands can run here, but not with internet access. {reason}"
    ))
}

#[cfg(target_os = "linux")]
async fn recheck(network: bool) -> Option<String> {
    let works = known(network).works();
    if !works {
        attempt(network).await;
    }
    known(network).reason()
}

#[cfg(target_os = "linux")]
async fn attempt(network: bool) {
    let outcome = judge(run(network).await);
    known(network).learn(outcome, Instant::now());
}

#[cfg(target_os = "linux")]
async fn run(network: bool) -> Result<Value, String> {
    const LIMIT: Duration = Duration::from_secs(30);
    let folder =
        crate::private_temp::scratch("pipeline-command-check-").map_err(|e| e.to_string())?;
    // Internet access takes at least one site. The command contacts none.
    let sites = if network {
        vec!["example.com".to_owned()]
    } else {
        Vec::new()
    };
    let command = format!("echo {ANSWER}");
    // Giving up on the command also stops it.
    let trial = super::run_reading(folder.path(), false, &[], &sites, network, &command);
    tokio::time::timeout(LIMIT, trial)
        .await
        .unwrap_or_else(|_| {
            Err("The command sandbox didn't start a test command within 30 seconds.".into())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn output(code: i32, stdout: &str, stderr: &str) -> Result<Value, String> {
        Ok(json!({"exitCode":code,"stdout":stdout,"stderr":stderr,"truncated":false}))
    }

    fn known(outcome: Outcome, ended: Instant) -> Known {
        let mut known = Known::nothing();
        known.learn(outcome, ended);
        known
    }

    #[test]
    fn a_system_that_forbids_the_sandbox_is_named_as_the_cause() {
        for said in [
            "bwrap: setting up uid map: Permission denied\n",
            "bwrap: No permissions to create new namespace, likely because the kernel does not allow non-privileged user namespaces.",
            "bwrap: Creating new namespace failed: nesting depth or /proc/sys/user/max_*_namespaces exceeded (ENOSPC)",
            "bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted",
            "Could not isolate the command folder: Permission denied (os error 13)\n",
            "Could not isolate the command folder: Operation not permitted (os error 1)",
            "Could not isolate the command folder: No space left on device (os error 28)",
        ] {
            // The server's own error only says that the guard has gone.
            let gone = Err("Command filesystem server failed: Filesystem control pipe closed".into());
            for (code, server) in [(1, Ok(())), (125, gone)] {
                let error = settle(output(code, "", said), false, server).unwrap_err();
                assert!(error.starts_with(REFUSED), "{error}");
                assert!(error.ends_with(said.trim()), "{error}");
                assert_eq!(judge(Err(error)), Outcome::Refused);
            }
        }
    }

    #[test]
    fn another_failure_to_start_keeps_its_own_words() {
        for said in [
            "bwrap: Unknown option --unshare-user",
            "bwrap: Can't find source path /mnt/data: Permission denied",
            "Could not isolate the command folder: No such device (os error 19)",
        ] {
            let error = settle(output(125, "", said), false, Ok(())).unwrap_err();
            assert_eq!(
                error,
                format!("The command sandbox could not start: {said}")
            );
            assert_eq!(judge(Err(error.clone())), Outcome::Failed(error));
        }
        let silent = settle(output(-1, "", ""), false, Ok(())).unwrap_err();
        assert_eq!(
            silent,
            "The command sandbox stopped before the command could start."
        );
        let late = Err("Command filesystem handshake timed out".to_owned());
        assert_eq!(
            settle(output(-1, "", ""), false, late.clone()),
            late.map(|()| json!(null))
        );
        let long = settle(output(1, "", &"é".repeat(5000)), false, Ok(())).unwrap_err();
        assert!(long.len() < 1100);
    }

    #[test]
    fn a_command_that_ran_keeps_its_result_whatever_it_printed() {
        let own = output(125, "", "mkdir: Permission denied");
        assert_eq!(settle(own.clone(), true, Ok(())), own);
        let server = "Command filesystem server failed: Input/output error".to_owned();
        assert_eq!(
            settle(own.clone(), true, Err(server.clone())).unwrap_err(),
            server
        );
        // A stopped command isn't a refused one.
        let stopped = Err("Command cancelled.".to_owned());
        assert_eq!(settle(stopped.clone(), false, Ok(())), stopped);
    }

    #[test]
    fn only_the_answer_of_the_trial_command_counts_as_working() {
        assert_eq!(judge(output(0, "pipeline-ready\n", "")), Outcome::Works);
        assert!(matches!(judge(output(0, "", "")), Outcome::Failed(_)));
        assert_eq!(
            judge(output(125, "", "Could not restrict command system calls: Invalid argument")),
            Outcome::Failed("The command sandbox could not start: Could not restrict command system calls: Invalid argument".into())
        );
    }

    #[test]
    fn missing_network_tools_are_told_from_a_refusal() {
        let refused = "Bubblewrap: runtimeConfig.networkProxy requires unprivileged user and network namespaces, which this host refused (unshare --user --net exited with exit status: 1).";
        assert!(not_started(refused).starts_with(REFUSED));
        for missing in [
            "Bubblewrap: runtimeConfig.networkProxy requires 'slirp4netns' on PATH: not found. Install slirp4netns or omit runtimeConfig.networkProxy.",
            "Bubblewrap: runtimeConfig.networkProxy requires util-linux unshare with --map-current-user and --keep-caps support",
        ] {
            assert_eq!(not_started(missing), NETWORK_TOOLS);
        }
        let other = "Bubblewrap (bwrap) is not installed or not on PATH.";
        assert_eq!(
            not_started(other),
            format!("The command sandbox could not start: {other}")
        );
    }

    #[test]
    fn commands_are_shown_until_a_trial_fails_and_again_once_one_works() {
        let start = Instant::now();
        let mut trial = Known::nothing();
        assert!(trial.allows() && trial.due(start) && !trial.asked());
        trial.running = true;
        assert!(trial.allows() && !trial.due(start) && trial.asked());

        trial.learn(Outcome::Refused, start);
        assert!(!trial.allows());
        assert_eq!(trial.reason().as_deref(), Some(REFUSED));

        // An administrator allowed it, and Access tried again.
        trial.learn(Outcome::Works, start);
        assert!(trial.allows() && trial.reason().is_none());
        // One bad trial later doesn't take a working sandbox away.
        trial.learn(Outcome::Failed("slow".into()), start);
        assert!(trial.works() && trial.reason().is_none());
    }

    #[test]
    fn a_turn_repeats_only_a_failure_that_may_have_passed() {
        let start = Instant::now();
        let later = start + RETRY;
        assert!(!known(Outcome::Works, start).due(later));
        assert!(!known(Outcome::Refused, start).due(later));
        let mut failed = known(Outcome::Failed("slow".into()), start);
        assert_eq!(failed.reason().as_deref(), Some("slow"));
        assert!(!failed.due(start) && failed.due(later));
        failed.running = true;
        assert!(!failed.due(later));
    }
}
