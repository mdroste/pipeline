//! Asks LM Studio to load a model with the context size the researcher chose,
//! and to unload it when Pipeline is done.
//!
//! Without a chosen size LM Studio loads the model itself, with its own size,
//! and unloads it on its own schedule. A copy someone else loaded is used as it
//! is and never unloaded. A model Pipeline loaded is held by the calls using
//! it, is unloaded before Pipeline loads another, after a few idle minutes, and
//! when Pipeline quits. Reviews and Conversations each hold their own claim, so
//! neither can unload a model under the other.

use crate::agent_runtime::api::http::custom_endpoint_client;
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// A large model on a slow disk takes minutes.
const LOAD_LIMIT: Duration = Duration::from_secs(15 * 60);
const ASK_LIMIT: Duration = Duration::from_secs(10);
/// How long an unused model keeps its memory.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// Quitting doesn't wait longer than this.
const QUIT_LIMIT: Duration = Duration::from_secs(3);

/// A model to have ready before the first request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// LM Studio's address, without `/v1`.
    pub root: String,
    pub model: String,
    pub window: u64,
}

/// What a call may count on.
#[derive(Debug, Default)]
pub struct Ready {
    pub window: Option<u64>,
    pub claim: Option<Arc<Claim>>,
}

struct Loaded {
    wanted: Wanted,
    key: String,
    /// LM Studio's name for this copy.
    instance: String,
    claims: usize,
    unused_since: Instant,
}

static LOADED: LazyLock<Mutex<Vec<Loaded>>> = LazyLock::new(Default::default);
/// One load at a time: a review's readers start together and want one copy.
static LOADING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn loaded() -> std::sync::MutexGuard<'static, Vec<Loaded>> {
    LOADED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps a model Pipeline loaded in memory while it is held.
#[derive(Debug)]
pub struct Claim {
    root: String,
    instance: String,
    runtime: tokio::runtime::Handle,
}

impl PartialEq for Claim {
    fn eq(&self, other: &Self) -> bool {
        (&self.root, &self.instance) == (&other.root, &other.instance)
    }
}
impl Eq for Claim {}

impl Claim {
    fn take(root: &str, instance: &str) -> Option<Arc<Self>> {
        let mut all = loaded();
        let copy = all
            .iter_mut()
            .find(|copy| copy.wanted.root == root && copy.instance == instance)?;
        copy.claims += 1;
        Some(Arc::new(Self {
            root: root.into(),
            instance: instance.into(),
            runtime: tokio::runtime::Handle::current(),
        }))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let released = Instant::now();
        {
            let mut all = loaded();
            let Some(copy) = all
                .iter_mut()
                .find(|copy| copy.wanted.root == self.root && copy.instance == self.instance)
            else {
                return;
            };
            copy.claims = copy.claims.saturating_sub(1);
            copy.unused_since = released;
            if copy.claims > 0 {
                return;
            }
        }
        let (root, instance) = (self.root.clone(), self.instance.clone());
        self.runtime.spawn(async move {
            tokio::time::sleep(IDLE).await;
            let _turn = LOADING.lock().await;
            unload(|copy| {
                copy.wanted.root == root
                    && copy.instance == instance
                    && copy.claims == 0
                    && copy.unused_since == released
            })
            .await;
        });
    }
}

/// Has the model loaded with at least the wanted window, if Pipeline may.
pub async fn ready(wanted: &Wanted, key: &str) -> Result<Ready, String> {
    let (wanted, key) = (wanted.clone(), key.to_owned());
    // A stopped review must not leave a model nobody remembers loading, so the
    // work finishes and is recorded even when its caller goes away.
    tokio::spawn(async move { ready_now(wanted, key).await })
        .await
        .map_err(|_| "Loading the model in LM Studio stopped unexpectedly.".to_owned())?
}

async fn ready_now(wanted: Wanted, key: String) -> Result<Ready, String> {
    let _turn = LOADING.lock().await;
    let copies = copies(&wanted, &key).await;
    let Some((copies, longest)) = copies else {
        return Ok(Ready::default()); // Not a model LM Studio lists.
    };
    let window = longest.map_or(wanted.window, |longest| wanted.window.min(longest));
    // LM Studio forgets a copy someone ejects there, so Pipeline does too.
    loaded().retain(|copy| {
        copy.wanted.root != wanted.root
            || copy.wanted.model != wanted.model
            || copies
                .iter()
                .any(|(instance, _)| *instance == copy.instance)
    });
    let largest = copies.iter().max_by_key(|(_, window)| *window);
    if let Some((instance, current)) = largest {
        let claim = Claim::take(&wanted.root, instance);
        let shared = loaded().iter().any(|copy| {
            copy.wanted.root == wanted.root && copy.instance == *instance && copy.claims > 1
        });
        if *current >= window || claim.is_none() || shared {
            return Ok(Ready {
                window: Some(*current),
                claim,
            });
        }
        // Pipeline's own copy, too small now and used by nothing else.
        drop(claim);
    }
    unload(|copy| copy.wanted.root == wanted.root && copy.claims == 0).await;
    let body = json!({"model": wanted.model, "context_length": window, "echo_load_config": true});
    let answer = ask(
        &wanted.root,
        &key,
        "/api/v1/models/load",
        Some(body),
        LOAD_LIMIT,
    )
    .await
    .map_err(|reason| format!("LM Studio couldn’t load this model. {reason}"))?;
    let instance = answer["instance_id"].as_str().unwrap_or(&wanted.model);
    let given = answer["load_config"]["context_length"].as_u64();
    loaded().push(Loaded {
        wanted: wanted.clone(),
        key,
        instance: instance.to_owned(),
        claims: 0,
        unused_since: Instant::now(),
    });
    Ok(Ready {
        window: given.or(Some(window)),
        claim: Claim::take(&wanted.root, instance),
    })
}

/// The copies of a model in memory with their windows, and the most the model
/// can read.
#[allow(clippy::type_complexity)]
async fn copies(wanted: &Wanted, key: &str) -> Option<(Vec<(String, u64)>, Option<u64>)> {
    let answer = ask(&wanted.root, key, "/api/v1/models", None, ASK_LIMIT)
        .await
        .ok()?;
    let models = answer["models"].as_array()?;
    let model = models.iter().find(|model| model["key"] == *wanted.model)?;
    let copies = model["loaded_instances"].as_array().into_iter().flatten();
    let copies = copies
        .filter_map(|copy| {
            let window = copy["config"]["context_length"].as_u64()?;
            Some((copy["id"].as_str()?.to_owned(), window))
        })
        .collect();
    Some((copies, model["max_context_length"].as_u64()))
}

/// Unloads the copies Pipeline loaded that `which` picks.
async fn unload(which: impl Fn(&Loaded) -> bool) {
    let mut leaving = Vec::new();
    loaded().retain_mut(|copy| {
        let leaves = which(copy);
        if leaves {
            let place = (copy.wanted.root.clone(), copy.key.clone());
            leaving.push((place, copy.instance.clone()));
        }
        !leaves
    });
    for ((root, key), instance) in leaving {
        let body = json!({ "instance_id": instance });
        // LM Studio may have quit or let the model go already.
        let _ = ask(&root, &key, "/api/v1/models/unload", Some(body), ASK_LIMIT).await;
    }
}

/// Gives back the memory when Pipeline quits.
pub async fn shutdown() {
    let _ = tokio::time::timeout(QUIT_LIMIT, unload(|_| true)).await;
}

async fn ask(
    root: &str,
    key: &str,
    path: &str,
    body: Option<Value>,
    limit: Duration,
) -> Result<Value, String> {
    let client = custom_endpoint_client(root);
    let url = format!("{root}{path}");
    let mut request = match &body {
        Some(body) => client.post(url).json(body),
        None => client.get(url),
    }
    .timeout(limit);
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            "It took too long.".to_owned()
        } else {
            "It didn’t answer.".to_owned()
        }
    })?;
    let good = response.status().is_success();
    let status = response.status().as_u16();
    let answer = crate::connections::local_server::json_within(response)
        .await
        .unwrap_or_default();
    // LM Studio also reports a refusal inside a normal answer.
    let refusal = [&answer["error"]["message"], &answer["error"]]
        .into_iter()
        .find_map(Value::as_str);
    match (good, refusal) {
        (true, None) => Ok(answer),
        (_, Some(reason)) => Err(reason.chars().take(300).collect()),
        (false, None) => Err(format!("It answered with HTTP {status}.")),
    }
}

#[cfg(test)]
pub(crate) mod tests;
