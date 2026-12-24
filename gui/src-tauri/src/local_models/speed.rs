//! How fast each model reads and writes on this computer, measured from its
//! own replies. A file's size doesn't say: a smaller model can be five times
//! slower. Nothing is estimated until a model has been used once.
//!
//! The numbers stay on this computer, in a cache that can be deleted.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// Recent measurements kept for each model.
const KEPT: usize = 15;
const MOST_MODELS: usize = 100;
/// Shorter replies say more about the server's overhead than its speed.
const LEAST_READ: f64 = 300.0;
const LEAST_WRITTEN: f64 = 15.0;
/// Calls needed before their size replaces the general estimate.
const ENOUGH_CALLS: usize = 3;
/// A step never gets longer than this, however slow the model.
const LONGEST_STEP: u64 = 4 * 60 * 60;

/// Tokens a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub read: f64,
    pub write: f64,
}

/// What a finished review step had to read anew and write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub read: u64,
    pub written: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Measured {
    /// Reading speeds from replies that said how much was already in memory.
    read: Vec<f64>,
    /// Ones that didn't. Reuse makes some of these far too fast.
    read_at_most: Vec<f64>,
    write: Vec<f64>,
    steps: Vec<Work>,
}

type All = BTreeMap<String, Measured>;

static KNOWN: LazyLock<Mutex<All>> = LazyLock::new(|| Mutex::new(load()));

fn known() -> std::sync::MutexGuard<'static, All> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tests keep theirs in memory.
fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let root = crate::storage::local_root().ok()?;
    Some(root.join("cache").join("local-model-speeds.json"))
}

fn load() -> All {
    file()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save(all: &All) {
    let Some(path) = file() else { return };
    // Only an estimate is lost if this fails.
    let _ = (|| {
        let folder = path.parent()?;
        std::fs::create_dir_all(folder).ok()?;
        let file = tempfile::NamedTempFile::new_in(folder).ok()?;
        serde_json::to_writer(&file, all).ok()?;
        crate::safety::persist_file(file, path).ok()
    })();
}

fn keep<T>(list: &mut Vec<T>, value: T) {
    if list.len() >= KEPT {
        list.remove(0);
    }
    list.push(value);
}

fn change(model: &str, change: impl FnOnce(&mut Measured)) {
    if model.is_empty() {
        return;
    }
    let mut all = known();
    if all.len() >= MOST_MODELS && !all.contains_key(model) {
        all.pop_first();
    }
    change(all.entry(model.to_owned()).or_default());
    save(&all);
}

/// Learns from one reply in the common format. llama.cpp times itself, and
/// Pipeline gives Ollama's reply the same fields. Returns the tokens the server
/// had to read, as opposed to those it still had in memory.
pub fn learn(model: &str, reply: &Value) -> u64 {
    let timings = &reply["timings"];
    let number = |name: &str| timings[name].as_f64().filter(|value| *value > 0.0);
    let rate = |tokens: Option<f64>, ms: Option<f64>, least: f64| {
        Some((tokens.filter(|tokens| *tokens >= least)? * 1000.0) / ms?)
    };
    let read = rate(number("prompt_n"), number("prompt_ms"), LEAST_READ);
    let write = rate(number("predicted_n"), number("predicted_ms"), LEAST_WRITTEN);
    // Ollama counts what it reused as read, so its rate can only be too high.
    let at_most = timings["prompt_n_includes_reused"] == true;
    let counted = number("prompt_n").unwrap_or(0.0);
    if read.is_none() && write.is_none() {
        return if at_most { 0 } else { counted as u64 };
    }
    change(model, |measured| {
        if let Some(read) = read {
            let list = if at_most {
                &mut measured.read_at_most
            } else {
                &mut measured.read
            };
            keep(list, read);
        }
        if let Some(write) = write {
            keep(&mut measured.write, write);
        }
    });
    // The time it took says how much of the count was really read.
    let by_time = || {
        let seconds = number("prompt_ms")? / 1000.0;
        Some(seconds * of(model)?.read)
    };
    let anew = if at_most { by_time() } else { None };
    anew.map_or(counted, |anew| anew.min(counted)) as u64
}

/// Learns from a streamed reply of a server that doesn't time itself: the wait
/// before the first word is the reading, and the rest is the writing.
pub fn learn_from_stream(model: &str, usage: &Value, before: f64, writing: f64) {
    let Some(prompt) = usage["prompt_tokens"].as_u64() else {
        return;
    };
    let reused = usage["prompt_tokens_details"]["cached_tokens"].as_u64();
    let written = usage["completion_tokens"].as_u64().unwrap_or(0);
    let reply = serde_json::json!({"timings": {
        "prompt_n": prompt.saturating_sub(reused.unwrap_or(0)),
        "prompt_ms": before * 1000.0,
        "predicted_n": written,
        "predicted_ms": writing * 1000.0,
        "prompt_n_includes_reused": reused.is_none(),
    }});
    learn(model, &reply);
}

/// Remembers how much work a review step was.
pub fn learn_step(model: &str, work: Work) {
    if work.read + work.written > 0 {
        change(model, |measured| keep(&mut measured.steps, work));
    }
}

fn at(list: &[f64], part: f64) -> Option<f64> {
    let mut sorted = list.to_vec();
    sorted.sort_by(f64::total_cmp);
    let last = sorted.len().checked_sub(1)?;
    Some(sorted[(last as f64 * part).round() as usize])
}

pub fn of(model: &str) -> Option<Speed> {
    let all = known();
    let measured = all.get(model)?;
    Some(Speed {
        read: at(&measured.read, 0.5).or_else(|| at(&measured.read_at_most, 0.25))?,
        write: at(&measured.write, 0.5)?,
    })
}

/// A small and a large recent step, once there are enough to tell.
pub fn usual_steps(model: &str) -> Option<(Work, Work)> {
    let all = known();
    let steps = &all.get(model)?.steps;
    (steps.len() >= ENOUGH_CALLS).then_some(())?;
    let part = |of: fn(&Work) -> u64, part: f64| {
        let list: Vec<f64> = steps.iter().map(|step| of(step) as f64).collect();
        at(&list, part).unwrap_or(0.0) as u64
    };
    let step = |share: f64| Work {
        read: part(|step| step.read, share),
        written: part(|step| step.written, share),
    };
    Some((step(0.25), step(0.75)))
}

impl Speed {
    pub fn seconds(self, work: Work) -> f64 {
        work.read as f64 / self.read.max(0.1) + work.written as f64 / self.write.max(0.1)
    }
}

/// How long a step may take: the researcher's limit, or longer for a model
/// that is known to need it. `read` is what the step starts with.
pub fn time_limit(chosen: u64, model: &str, read: u64) -> u64 {
    let Some(speed) = of(model) else {
        return chosen;
    };
    let usual = usual_steps(model).map_or(8_000, |(_, large)| large.written);
    let needed = speed.seconds(Work {
        read,
        written: usual.max(2_000),
    });
    // Three times what is expected leaves room for tools and a busy computer.
    chosen.max(((needed * 3.0) as u64).min(LONGEST_STEP))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn timed(read: (u64, u64), written: (u64, u64)) -> Value {
        json!({"timings":{"prompt_n":read.0,"prompt_ms":read.1,"predicted_n":written.0,"predicted_ms":written.1}})
    }

    #[test]
    fn a_model_is_timed_by_its_own_replies() {
        assert_eq!(of("timed"), None);
        learn("timed", &timed((5_000, 10_000), (100, 2_500)));
        let speed = of("timed").unwrap();
        assert_eq!((speed.read, speed.write), (500.0, 40.0));
        let work = Work {
            read: 10_000,
            written: 400,
        };
        assert_eq!(speed.seconds(work), 30.0);
        // A reply that reused the paper read too little to say how fast.
        learn("timed", &timed((30, 40), (100, 2_500)));
        assert_eq!(of("timed").unwrap().read, 500.0);
    }

    #[test]
    fn reading_that_may_have_been_reused_is_never_taken_as_fast() {
        for (tokens, ms) in [(5_000, 10_000), (5_000, 50), (5_000, 40), (5_000, 11_000)] {
            let mut reply = timed((tokens, ms), (100, 1_000));
            reply["timings"]["prompt_n_includes_reused"] = json!(true);
            learn("reused", &reply);
        }
        assert!(of("reused").unwrap().read <= 500.0);
        learn_from_stream(
            "stream",
            &json!({"prompt_tokens":1000,"completion_tokens":50}),
            2.0,
            5.0,
        );
        let speed = of("stream").unwrap();
        assert_eq!((speed.read, speed.write), (500.0, 10.0));
    }

    #[test]
    fn a_slow_model_gets_the_time_it_needs() {
        assert_eq!(time_limit(2_700, "unknown", 1_000_000), 2_700);
        learn("slow", &timed((1_000, 10_000), (100, 10_000)));
        // 50,000 tokens at 100 a second and 8,000 at 10 take 1,300 seconds.
        assert_eq!(time_limit(2_700, "slow", 50_000), 3_900);
        assert_eq!(time_limit(7_200, "slow", 50_000), 7_200);
        assert_eq!(time_limit(2_700, "slow", 90_000_000), LONGEST_STEP);
    }

    #[test]
    fn usual_steps_wait_for_a_few_calls() {
        let step = |written| Work {
            read: 1_000,
            written,
        };
        learn_step("steps", step(100));
        learn_step("steps", step(300));
        assert_eq!(usual_steps("steps"), None);
        learn_step("steps", step(200));
        let (small, large) = usual_steps("steps").unwrap();
        assert!(small.written <= 200 && large.written >= 200);
        for _ in 0..40 {
            learn_step("steps", step(700));
        }
        assert_eq!(usual_steps("steps").unwrap().0.written, 700);
    }
}
