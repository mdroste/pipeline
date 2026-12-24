//! Whether each exhibit still reflects its code and its data.
//!
//! An exhibit is behind when the script that writes it, or data that script
//! reads, changed after the exhibit's file was written. Times are compared,
//! never contents, so this says what to look at, not that a result is wrong.
//! When the times cannot say, the state is `unknown`: never current, and never
//! behind.
//! A file matched only by a looped file-name pattern is `unknown`: the pattern
//! cannot say which run wrote it, or whether a run still does.

use super::lineage::Lineage;
use super::{Changed, Context, Freshness, ProjectMap, Script};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// File systems and Git round times differently. Two changes this close
/// together are treated as one.
const SLACK_MS: u64 = 2_000;
/// The files one checkout writes have times within this of each other.
const ONE_CHECKOUT_MS: u64 = 2 * 60 * 1_000;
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

/// How a result stands to one thing it is made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Order {
    /// The result is as new.
    Current,
    /// The other changed later.
    Behind,
    /// The files' times say nothing, and the result was not committed on top
    /// of the other's last change. A result made again with the same bytes
    /// gets no new commit, so whether it was made again is not known.
    Unknown,
}

/// Two change times on one clock, in milliseconds.
#[derive(Debug, Clone, Copy)]
pub(super) struct Compared {
    pub order: Order,
    pub cause_ms: u64,
    pub result_ms: u64,
    /// Commit times were compared, not the files' own.
    pub git: bool,
}

/// Whether `result` was written after `cause` last changed.
///
/// The computer's clock decides, since it says when each file changed here. A
/// result written again after an edit is current even when its bytes, and so
/// its commit, stayed the same; and a script that was pulled after a result
/// was written leaves the result behind, however old the script's commit is.
///
/// The clock says nothing of a script Git wrote: a clone, a switch of branches
/// and back, or a discarded edit dates it anew. A result committed on top of
/// the script as it is now is current, whatever their times. When it was not,
/// and one checkout wrote both, nothing says whether it was made again.
pub(super) fn compare(cause: Changed, result: Changed, lineage: &Lineage) -> Compared {
    if let (Some(cause_ms), Some(commit_ms)) = (cause.checked_out(), result.commit_ms) {
        let one_checkout = result.checked_out().is_some()
            && cause.file_ms.abs_diff(result.file_ms) <= ONE_CHECKOUT_MS;
        let order = if cause.undated && result.undated {
            one_checkout.then_some(Order::Unknown)
        } else {
            match lineage.holds(result.commit, cause.commit) {
                // A script pulled between a run and its commit was not in the
                // run, though the commit holds it.
                Some(true) if result.checked_out().is_some() || cause.file_ms > commit_ms => {
                    Some(Order::Current)
                }
                // Two repositories have only their dates in common.
                None if one_checkout && cause_ms <= commit_ms.saturating_add(SLACK_MS) => {
                    Some(Order::Current)
                }
                _ => one_checkout.then_some(Order::Unknown),
            }
        };
        if let Some(order) = order {
            return Compared {
                order,
                cause_ms,
                result_ms: result.content_ms(),
                git: true,
            };
        }
    }
    // An archive gives every file one time, in whole seconds, and says nothing.
    let one_time = cause.file_ms == result.file_ms
        && cause.file_ms.is_multiple_of(1_000)
        && cause.commit_ms.is_none()
        && result.commit_ms.is_none();
    let later = cause.file_ms > result.file_ms.saturating_add(SLACK_MS);
    Compared {
        order: match (one_time, later) {
            (true, _) => Order::Unknown,
            (_, true) => Order::Behind,
            _ => Order::Current,
        },
        cause_ms: cause.file_ms,
        result_ms: result.file_ms,
        git: false,
    }
}

/// What comparing one file with each thing it is made from has found so far.
struct Verdict<'a> {
    result: Changed,
    lineage: &'a Lineage,
    compared: bool,
    from_git: bool,
    /// The file is current only by the computer's clock: something it is made
    /// from changed after its commit.
    by_clock: bool,
    /// The first comparison commit dates could not settle.
    unknown: Option<Freshness>,
}

impl<'a> Verdict<'a> {
    fn new(result: Changed, lineage: &'a Lineage) -> Self {
        Self {
            result,
            lineage,
            compared: false,
            from_git: false,
            by_clock: false,
            unknown: None,
        }
    }

    /// Hold the file to `because`, which changed at `cause`. Returns the
    /// state that settles the matter: that the file is behind.
    fn against(&mut self, state: &str, because: &str, cause: Changed) -> Option<Freshness> {
        let found = compare(cause, self.result, self.lineage);
        self.from_git |= found.git;
        self.by_clock |= !found.git && found.cause_ms > self.result.content_ms();
        self.settle(state, because, found, found.result_ms)
    }

    fn settle(
        &mut self,
        state: &str,
        because: &str,
        found: Compared,
        written_ms: u64,
    ) -> Option<Freshness> {
        let freshness = |state: &str| Freshness {
            state: state.into(),
            because: Some(because.to_owned()),
            because_ms: Some(found.cause_ms),
            upstream: BTreeMap::new(),
            written_ms: Some(written_ms),
            basis: Some(basis(found.git).into()),
        };
        match found.order {
            Order::Current => None,
            Order::Behind => Some(freshness(state)),
            Order::Unknown => {
                self.unknown.get_or_insert_with(|| {
                    if found.cause_ms > found.result_ms.max(written_ms) {
                        return freshness("unknown");
                    }
                    // Nothing was committed after this file: a shallow clone
                    // dates neither, or the data it is made from is in doubt.
                    Freshness {
                        state: "unknown".into(),
                        ..Freshness::default()
                    }
                });
                None
            }
        }
    }

    /// The state when nothing showed the file to be behind.
    fn state(self) -> Freshness {
        self.unknown.unwrap_or_else(|| Freshness {
            state: if self.compared { "current" } else { "unknown" }.into(),
            written_ms: Some(if self.by_clock {
                self.result.file_ms
            } else {
                self.result.content_ms()
            }),
            basis: Some(basis(self.from_git).into()),
            ..Freshness::default()
        })
    }
}

fn basis(git: bool) -> &'static str {
    if git {
        "git"
    } else {
        "file_times"
    }
}

struct Times<'a> {
    context: &'a Context,
    files_unlisted: bool,
    scripts: HashMap<&'a str, &'a Script>,
    /// The scripts that write each file.
    writers: HashMap<&'a str, Vec<&'a Script>>,
}

impl Times<'_> {
    fn at(&self, path: &str) -> Option<Changed> {
        self.context.changed.get(path).copied()
    }

    /// One file of an exhibit, given the scripts that write it.
    fn file(&self, path: &str, producers: &[&str]) -> Freshness {
        let Some(written) = self.at(path) else {
            return Freshness {
                state: "unknown".into(),
                ..Freshness::default()
            };
        };
        let mut verdict = Verdict::new(written, &self.context.lineage);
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
                verdict.compared = true;
                if let Some(state) = verdict.against("behind_script", &script.path, time) {
                    return state;
                }
            }
            if self.files_unlisted && script.reads_unlisted {
                // Its data may be there and newer.
                verdict.unknown.get_or_insert_with(|| Freshness {
                    state: "unknown".into(),
                    ..Freshness::default()
                });
            }
            // Code the script runs is part of it.
            for helper in &script.calls {
                pending.push(helper.as_str());
                let state = self
                    .at(helper)
                    .and_then(|time| verdict.against("behind_script", helper, time));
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
                // A later step of the same run may touch the data again
                // after this script has read it.
                let later_step = writers.is_some_and(|writers| {
                    writers.iter().any(|writer| {
                        matches!((writer.order, script.order), (Some(a), Some(b)) if a > b)
                    })
                });
                let found = compare(time, written, &self.context.lineage);
                let one_run = found.cause_ms.saturating_sub(found.result_ms) < ONE_RUN_MS;
                if !(later_step && found.order != Order::Current && one_run) {
                    if let Some(state) = verdict.against("behind_data", &input.path, time) {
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
                    let found = compare(changed, time, &self.context.lineage);
                    let shown = if found.git {
                        written.content_ms()
                    } else {
                        written.file_ms
                    };
                    let state = verdict.settle("behind_data", &writer.path, found, shown);
                    if let Some(state) = state {
                        return state;
                    }
                }
            }
        }
        verdict.state()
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
    // When each compared file was written, by the clock it was compared on.
    let mut written = HashMap::new();
    {
        let mut times = Times {
            context,
            files_unlisted: map.coverage.files_unlisted,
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
                    // The script may be among those that were not read.
                    let state = if map.coverage.code_unread {
                        "unknown"
                    } else {
                        "not_in_code"
                    };
                    Freshness {
                        state: state.into(),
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
                    let state = times.file(&file.path, &producers);
                    written.extend(state.written_ms.map(|ms| (file.path.clone(), ms)));
                    state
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
                    worst.basis = Some(basis(false).into());
                }
            }
            states.push(worst);
        }
    }
    let shown = |path: &str| context.changed.get(path).map(Changed::content_ms);
    for (exhibit, state) in map.exhibits.iter_mut().zip(states) {
        exhibit.state = state;
        for file in &mut exhibit.files {
            file.changed_ms = written
                .get(&file.path)
                .copied()
                .or_else(|| shown(&file.path));
        }
    }
    for script in &mut map.scripts {
        script.changed_ms = shown(&script.path);
    }
}
