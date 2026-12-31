//! Runs one model at a time inside Pipeline, with llama.cpp.
//!
//! Loading a model is the riskiest thing Pipeline does to a computer: one that
//! doesn't fit can make it stall and restart. So a model is measured first,
//! loaded only when there is room this minute, watched while it is loaded, and
//! unloaded when memory runs low, after a few idle minutes, before another
//! model, before the PDF parser, and when Pipeline quits. An engine that
//! outlives a Pipeline that crashed is ended when Pipeline next starts. If the
//! computer restarted before the model was unloaded, nothing is loaded until
//! the researcher says so.
//!
//! The server listens on this computer only, behind a random key, never uses
//! the internet, and knows nothing about projects. Reviews and Conversations
//! each hold their own claim, so neither can unload it under the other.

pub mod install;
mod measure;
mod record;

#[cfg(test)]
use super::memory::Memory;
use super::memory::{self, Verdict, Watch};
use super::store::{self, Stored};
use std::collections::VecDeque;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Stands for the engine until a model is loaded and it has a real address.
/// Nothing can listen on port 0.
pub const ADDRESS: &str = "http://127.0.0.1:0/v1";
/// A large model on a slow disk takes minutes.
const LOAD_LIMIT: Duration = Duration::from_secs(10 * 60);
/// How long an unused model keeps its memory.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// Windows tried when the researcher hasn't chosen one, best first.
const WINDOWS: [u64; 3] = [32_768, 16_384, 8_192];
/// Memory the server may use to remember earlier prompts. Its own default is
/// 8 GB, beside the model and without a word about it.
const PROMPT_MEMORY_MIB: u64 = 1_024;

struct Running {
    // Outlives Drop, including cleanup of this owner's loaded.json.
    _owner: record::Ownership,
    child: Child,
    model: String,
    file: std::path::PathBuf,
    eyes: Option<std::path::PathBuf>,
    window: u64,
    address: String,
    key: String,
    log: Log,
    claims: usize,
    unused_since: Instant,
    number: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        let pid = self.child.id();
        crate::process_tree::kill_process(pid);
        crate::process_tree::unregister_independent_child_pid(pid);
        let _ = self.child.kill();
        let _ = self.child.wait();
        record::clear();
    }
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
// A replacement wakes pending callers even when the value remains false.
// Only shutdown permanently closes admission.
static STOP: LazyLock<tokio::sync::watch::Sender<bool>> =
    LazyLock::new(|| tokio::sync::watch::channel(false).0);
static LOADING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Why Pipeline last took a model away while it was in use.
static TAKEN: LazyLock<Mutex<Option<(Instant, String)>>> = LazyLock::new(Default::default);

fn running() -> std::sync::MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// A model to have loaded before the first request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// Its name in [`store`].
    pub model: String,
    /// The chosen window, or none to let Pipeline pick one that fits.
    pub window: Option<u64>,
}

#[derive(Debug)]
pub struct Ready {
    pub address: String,
    pub key: String,
    pub window: u64,
    pub claim: Arc<Claim>,
}

/// Keeps the loaded model in memory while it is held.
#[derive(Debug)]
pub struct Claim {
    number: u64,
    runtime: tokio::runtime::Handle,
}

impl PartialEq for Claim {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}
impl Eq for Claim {}

impl Drop for Claim {
    fn drop(&mut self) {
        let number = self.number;
        let released = Instant::now();
        {
            let mut running = running();
            let Some(own) = running.as_mut().filter(|own| own.number == number) else {
                return;
            };
            own.claims = own.claims.saturating_sub(1);
            own.unused_since = released;
            if own.claims > 0 {
                return;
            }
        }
        self.runtime.spawn(async move {
            tokio::time::sleep(IDLE).await;
            unload(|own| own.number == number && own.claims == 0 && own.unused_since == released);
        });
    }
}

/// What is loaded now: the model's name and the tokens it reads at once.
pub fn loaded() -> Option<(String, u64)> {
    let mut running = running();
    let own = running.as_mut()?;
    if matches!(own.child.try_wait(), Ok(None)) {
        return Some((own.model.clone(), own.window));
    }
    *running = None; // It ended by itself.
    None
}

fn unload(which: impl Fn(&Running) -> bool) -> bool {
    let gone = {
        let mut running = running();
        let leaves = running.as_ref().is_some_and(which);
        leaves.then(|| running.take()).flatten()
    };
    // Dropped outside the lock, because ending the process takes a moment.
    gone.is_some()
}

/// Unloads the model if nothing is using it. The PDF parser asks for this
/// before it takes memory of its own.
pub fn make_room() {
    unload(|own| own.claims == 0);
}

/// Unloads the model at the researcher's word, or when Pipeline quits.
pub fn stop() {
    STOP.send_modify(|_| {});
    unload(|_| true);
}

/// A load may already own a child during its health check. Wait until that
/// future has dropped its child and released the engine lock before returning.
pub async fn stop_and_wait() {
    stop();
    let _turn = LOADING.lock().await;
}

/// Ends an engine that a crash, a Force Quit or a closed terminal left behind,
/// with its model still in memory. Called once when the app or a command starts.
pub async fn end_leftover() {
    // A load in this process tidies up for itself, and must not find the lock
    // taken by this.
    let _turn = LOADING.lock().await;
    crate::run_scope::blocking(record::sweep).await;
}

pub async fn shutdown() {
    STOP.send_replace(true);
    stop_and_wait().await;
}

pub async fn remove() -> Result<(), String> {
    stop();
    let _turn = LOADING.lock().await;
    let _owner = record::acquire()?;
    install::remove();
    Ok(())
}

/// Adds the reason when Pipeline itself took the model away.
pub fn explain(error: String) -> String {
    let taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    match taken.as_ref() {
        Some((at, reason)) if at.elapsed() < Duration::from_secs(30) => reason.clone(),
        _ => error,
    }
}

/// Has a model loaded, if there is room for it.
pub async fn ready(wanted: &Wanted) -> Result<Ready, String> {
    let wanted = wanted.clone();
    // A stopped review must not leave a load half done and unwatched.
    let stop = STOP.subscribe();
    if *stop.borrow() {
        return Err("Pipeline is closing.".into());
    }
    tokio::spawn(async move {
        let _turn = LOADING.lock().await;
        if stop.has_changed().unwrap_or(true) {
            return Err("The model was unloaded.".into());
        }
        ready_now(wanted, stop).await
    })
    .await
    .map_err(|_| "Loading the model stopped unexpectedly.".to_owned())?
}

async fn ready_now(
    wanted: Wanted,
    mut guard: tokio::sync::watch::Receiver<bool>,
) -> Result<Ready, String> {
    let model = wanted.model.clone();
    let stored = tokio::select! {
        _ = guard.changed() => return Err("The model was unloaded.".into()),
        found = crate::run_scope::blocking(move || store::find(&model)) => found,
    };
    let stored = stored.ok_or(
        "This model’s file is no longer on this computer. Choose another in Settings → Models.",
    )?;
    let longest = stored.facts.longest.unwrap_or(u64::MAX);
    let chosen = wanted.window.map(|window| window.min(longest));
    if let Some((model, window)) = loaded() {
        // Used by something else, it stays as it is even if a larger window
        // was chosen since.
        // A model keeps its public name across updates. Never give a new
        // caller a server loaded from an older revision of that name.
        let (in_use, same_files) = running().as_ref().map_or((false, false), |own| {
            (
                own.claims > 0,
                own.file == stored.file && own.eyes == stored.eyes,
            )
        });
        if model == wanted.model
            && same_files
            && (in_use || chosen.is_none_or(|chosen| chosen <= window))
        {
            return claim().ok_or_else(|| "The model was unloaded. Try again.".to_owned());
        }
        if in_use {
            if model == wanted.model {
                return Err("The previous version of this model is still in use. Wait for it to finish before using the update.".into());
            }
            return Err(format!(
                "Pipeline runs one model at a time, and {model} is in use. Wait for it to finish, or use one model for the whole review."
            ));
        }
        unload(|_| true);
        // The system takes a moment to give the memory back.
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let owner = record::acquire()?;
    record::check(&owner)?;
    let programs = install::installed()
        .ok_or("To run this model, set up Pipeline to run models in Settings → Models.")?;
    let windows = match chosen {
        Some(chosen) => vec![chosen],
        None => WINDOWS.iter().map(|window| *window.min(&longest)).collect(),
    };
    let mut refused = None;
    for window in windows {
        // The probe runs on a blocking worker. Dropping its future would leave
        // it running after the engine lock was released. Let it stop and reap.
        let measured =
            measure::needed(&programs, &stored, window, PROMPT_MEMORY_MIB, guard.clone()).await;
        if guard.has_changed().unwrap_or(true) {
            return Err("The model was unloaded.".into());
        }
        let needed = measured?;
        match memory::now().allows(needed) {
            Ok(()) => {
                let own = tokio::select! {
                    biased;
                    _ = guard.changed() => return Err("The model was unloaded.".into()),
                    result = load(&programs, &stored, window, owner) => result?,
                };
                {
                    let mut loaded = running();
                    if guard.has_changed().unwrap_or(true) {
                        return Err("The model was unloaded.".into());
                    }
                    *loaded = Some(own);
                }
                watch();
                return claim().ok_or_else(|| "The model was unloaded. Try again.".to_owned());
            }
            Err(reason) => refused = Some(reason),
        }
    }
    Err(refused.map_or_else(String::new, |reason| reason.to_string()))
}

fn claim() -> Option<Ready> {
    let mut running = running();
    let own = running.as_mut()?;
    own.claims += 1;
    Some(Ready {
        address: own.address.clone(),
        key: own.key.clone(),
        window: own.window,
        claim: Arc::new(Claim {
            number: own.number,
            runtime: tokio::runtime::Handle::current(),
        }),
    })
}

fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("No key for the engine: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The engine's options. Everything it could do beyond answering is off.
fn arguments(model: &Stored, window: u64, port: u16) -> Vec<std::ffi::OsString> {
    let mut all: Vec<std::ffi::OsString> = vec!["--model".into(), model.file.clone().into()];
    if let Some(eyes) = &model.eyes {
        all.extend(["--mmproj".into(), eyes.clone().into()]);
    }
    let window = window.to_string();
    let prompts = PROMPT_MEMORY_MIB.to_string();
    let port = port.to_string();
    all.extend(
        [
            "--host",
            "127.0.0.1",
            "--port",
            &port,
            "--ctx-size",
            &window,
            // One long request at a time, and what it began with kept for the
            // next.
            "--parallel",
            "1",
            "--cache-ram",
            &prompts,
            "--alias",
            "model",
            "--jinja",
            "--no-ui",
            "--offline",
        ]
        .map(Into::into),
    );
    all
}

async fn load(
    programs: &install::Programs,
    model: &Stored,
    window: u64,
    owner: record::Ownership,
) -> Result<Running, String> {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map_err(|error| format!("No free port for the engine: {error}"))?
        .port();
    let key = random_key()?;
    let mut command = Command::new(&programs.server);
    command.args(arguments(model, window, port));
    // The researcher's own llama.cpp settings are not meant for this one. The
    // key goes in the environment, where other users can't list it.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("LLAMA_") {
            command.env_remove(name);
        }
    }
    command.env("LLAMA_API_KEY", &key);
    crate::process::configure_isolation(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Couldn’t start the engine: {error}"))?;
    let pid = child.id();
    crate::process_tree::register_independent_child_pid(pid);
    record::write(&model.name, pid);
    let log = child.stderr.take().map(Log::follow).unwrap_or_default();
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    // From here on, giving up drops `own`, which ends the process.
    let mut own = Running {
        _owner: owner,
        child,
        model: model.id.clone(),
        file: model.file.clone(),
        eyes: model.eyes.clone(),
        window,
        address: format!("http://127.0.0.1:{port}/v1"),
        key,
        log,
        claims: 0,
        unused_since: Instant::now(),
        number: NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    };
    let started = Instant::now();
    let mut watch = Watch::new(memory::now());
    let mut checked = Instant::now();
    loop {
        if let Ok(Some(_)) = own.child.try_wait() {
            tokio::time::sleep(Duration::from_millis(100)).await; // Its last words.
            return Err(own.log.reason(&model.name));
        }
        if answers(&own).await {
            return Ok(own);
        }
        if checked.elapsed() >= memory::WATCH_EVERY {
            checked = Instant::now();
            if watch.check(memory::now()) == Verdict::UnloadNow {
                return Err("This computer ran low on memory, so Pipeline stopped loading the model. Close some apps, or choose a smaller model.".into());
            }
        }
        if started.elapsed() > LOAD_LIMIT {
            return Err(format!("{} took more than 10 minutes to load.", model.name));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn answers(own: &Running) -> bool {
    let root = own.address.trim_end_matches("/v1");
    let client = &*crate::http_client::api::LOCAL_HTTP_CLIENT;
    let request = client
        .get(format!("{root}/health"))
        .timeout(Duration::from_secs(2));
    request
        .send()
        .await
        .is_ok_and(|answer| answer.status().is_success())
}

/// Follows memory until the model is gone.
fn watch() {
    let Some(number) = running().as_ref().map(|own| own.number) else {
        return;
    };
    tokio::spawn(async move {
        let mut watch = Watch::new(memory::now());
        loop {
            tokio::time::sleep(memory::WATCH_EVERY).await;
            if loaded().is_none() || !running().as_ref().is_some_and(|own| own.number == number) {
                return;
            }
            act(number, watch.check(memory::now()));
        }
    });
}

fn act(number: u64, verdict: Verdict) {
    match verdict {
        Verdict::Fine => (),
        Verdict::UnloadWhenIdle => {
            unload(|own| own.number == number && own.claims == 0);
        }
        Verdict::UnloadNow => {
            let used = running().as_ref().is_some_and(|own| own.claims > 0);
            if used {
                let why = "This computer ran low on memory, so Pipeline unloaded the model to keep it working. Close some apps, or choose a smaller model or Context size.";
                *TAKEN.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((Instant::now(), why.into()));
            }
            unload(|own| own.number == number);
        }
    }
}

/// The window the loaded copy has, or the one that would be asked for.
pub fn window(model: &str, chosen: Option<u64>) -> Option<u64> {
    match loaded() {
        Some((name, window)) if name == model => Some(window),
        _ => chosen,
    }
}

pub use record::{allow_again, interrupted};

/// Whether a model would fit now, by its size alone. The engine measures it
/// properly before loading.
pub fn fits(bytes: u64) -> Result<(), memory::Refusal> {
    memory::now().allows(bytes + bytes / 10 + measure::BESIDE)
}

/// The end of the engine's own messages, for the reason it stopped.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<VecDeque<String>>>);

impl Log {
    fn follow(output: impl std::io::Read + Send + 'static) -> Self {
        let log = Self::default();
        let kept = log.clone();
        std::thread::spawn(move || {
            use std::io::{BufRead as _, Read as _};
            let mut reader = std::io::BufReader::new(output);
            let mut line = Vec::new();
            // Read to the end, so the engine never waits for a full pipe.
            while reader
                .by_ref()
                .take(4_096)
                .read_until(b'\n', &mut line)
                .is_ok_and(|count| count > 0)
            {
                let mut kept = kept.0.lock().unwrap_or_else(|e| e.into_inner());
                if kept.len() >= 100 {
                    kept.pop_front();
                }
                kept.push_back(String::from_utf8_lossy(&line).trim().to_owned());
                line.clear();
            }
        });
        log
    }

    fn reason(&self, name: &str) -> String {
        let kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let said = |words: &str| kept.iter().any(|line| line.contains(words));
        if said("unknown model architecture") {
            return format!("{name} is a newer kind of model than this version of Pipeline can run. Use it in LM Studio or Ollama, or update Pipeline.");
        }
        if said("out of memory") || said("failed to allocate") || said("OutOfMemory") {
            return format!("There wasn’t enough memory to load {name}. Close some apps, or choose a smaller model or Context size.");
        }
        let last = kept.iter().rev().find(|line| {
            let line = line.to_ascii_lowercase();
            line.contains("error") || line.contains("fail")
        });
        match last {
            Some(line) => format!(
                "{name} didn’t load: {}",
                line.chars().take(300).collect::<String>()
            ),
            None => format!("{name} didn’t load."),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
