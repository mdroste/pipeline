//! Whether each exhibit still reflects its code and its data.
//!
//! An exhibit is behind when the script that writes it, or data that script
//! reads, changed after the exhibit's file was written. Times are compared,
//! never contents, so this says what to look at, not that a result is wrong.
//! A file matched only by a looped file-name pattern is `unknown`: the pattern
//! cannot say which run wrote it, or whether a run still does.

use super::{Changed, Context, Freshness, ProjectMap, Script};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// File systems and Git round times differently. Two changes this close
/// together are treated as one.
const SLACK_MS: u64 = 2_000;
/// Scripts of one run finish within this of each other.
const ONE_RUN_MS: u64 = 6 * 60 * 60 * 1_000;

fn severity(state: &str) -> u8 {
    match state {
        "missing" => 7,
        "older_copy" => 6,
        "behind_script" => 5,
        "behind_data" => 4,
        "not_in_code" => 3,
        "unknown" => 2,
        "current" => 1,
        _ => 0,
    }
}

/// When `cause` changed, if that was after `result` was written.
///
/// A cause that is committed and unchanged is compared by content time on
/// both sides, because a checkout gives every file the same modified time.
/// A cause being edited is compared by the clock alone: a result rewritten
/// after the edit is current even when its bytes, and so its commit, did not
/// change.
fn later(cause: Changed, result: Changed) -> Option<u64> {
    let (cause, result) = match cause.commit_ms {
        Some(_) => (cause.content_ms(), result.content_ms()),
        None => (cause.file_ms, result.file_ms),
    };
    (cause > result.saturating_add(SLACK_MS)).then_some(cause)
}

fn basis(cause: Changed, result: Changed) -> &'static str {
    let from_commit = |time: Changed| time.commit_ms.is_some_and(|commit| commit <= time.file_ms);
    if cause.commit_ms.is_some() && (from_commit(cause) || from_commit(result)) {
        "git"
    } else {
        "file_times"
    }
}

struct Times<'a> {
    context: &'a Context,
    scripts: HashMap<&'a str, &'a Script>,
    /// The scripts that write each file.
    writers: HashMap<&'a str, Vec<&'a Script>>,
}

impl Times<'_> {
    fn at(&self, path: &str) -> Option<Changed> {
        self.context.changed.get(path).copied()
    }

    fn behind(
        &self,
        state: &str,
        because: &str,
        cause: Changed,
        result: Changed,
    ) -> Option<Freshness> {
        let because_ms = later(cause, result)?;
        Some(Freshness {
            state: state.into(),
            because: Some(because.to_owned()),
            because_ms: Some(because_ms),
            upstream: BTreeMap::new(),
            written_ms: Some(result.content_ms()),
            basis: Some(basis(cause, result).into()),
        })
    }

    /// One file of an exhibit, given the scripts that write it.
    fn file(&self, path: &str, producers: &[&str]) -> Freshness {
        let Some(written) = self.at(path) else {
            return Freshness {
                state: "unknown".into(),
                ..Freshness::default()
            };
        };
        let mut compared = false;
        let mut from_git = false;
        let mut pending = producers.to_vec();
        let mut visited = HashSet::new();
        while let Some(producer) = pending.pop() {
            if !visited.insert(producer) {
                continue;
            }
            let Some(script) = self.scripts.get(producer) else {
                continue;
            };
            if let Some(time) = self.at(&script.path) {
                compared = true;
                from_git |= basis(time, written) == "git";
                if let Some(state) = self.behind("behind_script", &script.path, time, written) {
                    return state;
                }
            }
            // Code the script runs is part of it.
            for helper in &script.calls {
                pending.push(helper.as_str());
                let state = self
                    .at(helper)
                    .and_then(|time| self.behind("behind_script", helper, time, written));
                if let Some(state) = state {
                    return state;
                }
            }
            for input in &script.reads {
                // A script that also writes its input rewrites it every run.
                if input.path == path || script.writes.iter().any(|link| link.path == input.path) {
                    continue;
                }
                let Some(time) = self.at(&input.path) else {
                    continue;
                };
                let writers = self.writers.get(input.path.as_str());
                if let Some(state) = self.behind("behind_data", &input.path, time, written) {
                    // A later step of the same run may touch the data again
                    // after this script has read it.
                    let later_step = writers.is_some_and(|writers| {
                        writers.iter().any(|writer| {
                            matches!((writer.order, script.order), (Some(a), Some(b)) if a > b)
                        })
                    });
                    let gap = state
                        .because_ms
                        .unwrap_or(0)
                        .saturating_sub(written.content_ms());
                    if !(later_step && gap < ONE_RUN_MS) {
                        return state;
                    }
                }
                // The data itself may be behind the script that builds it.
                for writer in writers.into_iter().flatten() {
                    if writer.path == script.path {
                        continue;
                    }
                    let Some(changed) = self.at(&writer.path) else {
                        continue;
                    };
                    if let Some(when) = later(changed, time) {
                        return Freshness {
                            state: "behind_data".into(),
                            because: Some(writer.path.clone()),
                            because_ms: Some(when),
                            upstream: BTreeMap::new(),
                            written_ms: Some(written.content_ms()),
                            basis: Some(basis(changed, time).into()),
                        };
                    }
                }
            }
        }
        Freshness {
            state: if compared { "current" } else { "unknown" }.into(),
            written_ms: Some(written.content_ms()),
            basis: Some(if from_git { "git" } else { "file_times" }.into()),
            ..Freshness::default()
        }
    }
}

/// Intermediate outputs needing a rebuild, including consumers of stale inputs.
fn stale_intermediates<'a>(times: &Times<'a>) -> HashMap<&'a str, Vec<&'a Script>> {
    let mut stale = HashMap::<&str, Vec<&Script>>::new();
    let mut downstream = HashMap::<&str, Vec<(&str, &Script)>>::new();
    let mut queue = VecDeque::new();
    let inputs: HashSet<&str> = times
        .scripts
        .values()
        .flat_map(|s| s.reads.iter().map(|l| l.path.as_str()))
        .collect();
    for (&output, writers) in &times.writers {
        if !inputs.contains(output) {
            continue;
        }
        for &writer in writers {
            if writer.reads.iter().any(|r| r.path == output) {
                continue;
            }
            for input in &writer.reads {
                downstream
                    .entry(&input.path)
                    .or_default()
                    .push((output, writer));
            }
            if matches!(
                times.file(output, &[&writer.path]).state.as_str(),
                "behind_script" | "behind_data"
            ) {
                queue.push_back((output, writer));
            }
        }
    }
    while let Some((output, writer)) = queue.pop_front() {
        let builders = stale.entry(output).or_default();
        if builders.iter().any(|s| s.path == writer.path) {
            continue;
        }
        let first = builders.is_empty();
        builders.push(writer);
        if first {
            queue.extend(downstream.get(output).into_iter().flatten().copied());
        }
    }
    stale
}

/// Set every exhibit's state, and the change time of each file shown.
pub(super) fn assess(map: &mut ProjectMap, context: &Context) {
    let mut states = Vec::with_capacity(map.exhibits.len());
    {
        let mut times = Times {
            context,
            scripts: map
                .scripts
                .iter()
                .map(|script| (script.path.as_str(), script))
                .collect(),
            writers: HashMap::new(),
        };
        for script in &map.scripts {
            for link in &script.writes {
                times
                    .writers
                    .entry(link.path.as_str())
                    .or_default()
                    .push(script);
            }
        }
        // What a chunk makes is as new as the paper's last render, and depends
        // on every file of the paper that runs code: chunks share one session.
        let paper_files: Vec<&str> = map
            .paper
            .iter()
            .flat_map(|paper| paper.files.iter().map(String::as_str))
            .collect();
        let rendered = map
            .paper
            .as_ref()
            .and_then(|paper| paper.rendered.as_deref());
        let paper_scripts: Vec<&str> = paper_files
            .iter()
            .copied()
            .filter(|path| times.scripts.contains_key(path))
            .collect();
        let stale = stale_intermediates(&times);
        for exhibit in &map.exhibits {
            // A table typed into the paper has no file to compare.
            let mut worst = Freshness {
                state: if exhibit.files.is_empty() {
                    "in_paper"
                } else {
                    "current"
                }
                .into(),
                ..Freshness::default()
            };
            for file in &exhibit.files {
                let state = if !file.exists {
                    Freshness {
                        state: "missing".into(),
                        because: Some(file.path.clone()),
                        ..Freshness::default()
                    }
                } else if file.copy.as_deref() == Some("older") {
                    // The picture in the paper is named for this file, and
                    // its bytes are not the file's. Nothing says when it was
                    // pasted, so there is no time to give for it.
                    Freshness {
                        state: "older_copy".into(),
                        because: Some(file.path.clone()),
                        because_ms: times.at(&file.path).map(|time| time.content_ms()),
                        ..Freshness::default()
                    }
                } else if file
                    .producers
                    .first()
                    .is_some_and(|producer| producer.matched == "chunk")
                {
                    // The figure the render left, else the render itself.
                    let made = if paper_files.contains(&file.path.as_str()) {
                        rendered
                    } else {
                        Some(file.path.as_str())
                    };
                    match made {
                        Some(made) => times.file(made, &paper_scripts),
                        None => Freshness {
                            state: "unknown".into(),
                            ..Freshness::default()
                        },
                    }
                } else if file.producers.is_empty() {
                    Freshness {
                        state: "not_in_code".into(),
                        written_ms: times.at(&file.path).map(|time| time.content_ms()),
                        ..Freshness::default()
                    }
                } else if file.producers.iter().all(|p| p.matched == "pattern") {
                    Freshness {
                        state: "unknown".into(),
                        written_ms: times.at(&file.path).map(|time| time.content_ms()),
                        ..Freshness::default()
                    }
                } else {
                    let producers: Vec<&str> = file
                        .producers
                        .iter()
                        .map(|producer| producer.script.as_str())
                        .collect();
                    times.file(&file.path, &producers)
                };
                // A picture Word stored in another form may be an older copy:
                // the file being current says nothing of the copy.
                let state = if file.copy.as_deref() == Some("named") && state.state == "current" {
                    Freshness {
                        state: "unknown".into(),
                        ..state
                    }
                } else {
                    state
                };
                if severity(&state.state) > severity(&worst.state)
                    || (worst.written_ms.is_none() && state.state == worst.state)
                {
                    worst = state;
                }
            }
            let mut pending: Vec<&Script> = exhibit
                .files
                .iter()
                .flat_map(|file| &file.producers)
                .filter(|p| p.matched != "pattern")
                .filter_map(|p| times.scripts.get(p.script.as_str()).copied())
                .collect();
            let mut visited = HashSet::new();
            while let Some(script) = pending.pop() {
                if !visited.insert(&script.path) {
                    continue;
                }
                pending.extend(
                    script
                        .calls
                        .iter()
                        .filter_map(|path| times.scripts.get(path.as_str()).copied()),
                );
                for input in &script.reads {
                    for &builder in stale.get(input.path.as_str()).into_iter().flatten() {
                        if builder.path == script.path {
                            continue;
                        }
                        worst
                            .upstream
                            .insert(builder.path.clone(), input.path.clone());
                        pending.push(builder);
                    }
                }
            }
            if matches!(worst.state.as_str(), "current" | "unknown") {
                if let Some((script, _)) = worst.upstream.first_key_value() {
                    worst.state = "behind_data".into();
                    worst.because = Some(script.clone());
                    worst.because_ms = times.at(script).map(|time| time.content_ms());
                }
            }
            states.push(worst);
        }
    }
    let shown = |path: &str| context.changed.get(path).map(Changed::content_ms);
    for (exhibit, state) in map.exhibits.iter_mut().zip(states) {
        exhibit.state = state;
        for file in &mut exhibit.files {
            file.changed_ms = shown(&file.path);
        }
    }
    for script in &mut map.scripts {
        script.changed_ms = shown(&script.path);
    }
}
