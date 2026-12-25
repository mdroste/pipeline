//! What a paper's reviewer finds in its isolated folder.
//!
//! A paper's evidence grows every round, but one action may copy at most
//! 64 MiB. The folder is filled in order of what the reviewer needs most and
//! stops at the limit, so a long or data-heavy paper is still reviewed; the
//! prompt names whatever was left out.
use super::{PaperVersion, Phase, Portfolio};
use serde_json::Value;
use std::collections::BTreeMap;

const BUDGET: u64 = 64 * 1024 * 1024;

pub(super) struct ReviewerBundle {
    /// Folder name to captured artifact.
    pub files: BTreeMap<String, Value>,
    /// Evidence ids and version files captured but left out to stay within the limit.
    pub omitted: Vec<String>,
    /// Evidence ids whose identical bytes are already in the folder, by the
    /// folder name holding them.
    pub duplicates: BTreeMap<String, String>,
}

/// The folder for a reviewer of paper `index` in the current phase.
pub(super) fn for_paper(p: &Portfolio, index: usize) -> ReviewerBundle {
    let paper = &p.papers[index];
    reviewer_bundle(
        &p.run.input_artifacts,
        &paper.evidence,
        paper.versions.last(),
        matches!(p.run.phase, Phase::Challenge { .. }),
    )
}

/// Fills the folder in priority order, skipping (never failing on) what does
/// not fit: the latest version's manuscript sources, the evidence it cites,
/// its other attachments, the run's inputs, then the remaining evidence from
/// the newest round back. A challenge, which judges the latest round, takes
/// that round's files first. A file whose bytes are already present is not
/// copied again.
pub(super) fn reviewer_bundle<'a>(
    inputs: &'a BTreeMap<String, Value>,
    evidence: &'a BTreeMap<String, Value>,
    version: Option<&'a PaperVersion>,
    latest_round_first: bool,
) -> ReviewerBundle {
    // (id, folder name, artifact), most needed first. Inputs keep their id as
    // their name, as they also sit in the paper's evidence under that id.
    let mut items: Vec<(String, String, &'a Value)> = Vec::new();
    let evidence_item = |id: &String, a: &'a Value| -> (String, String, &'a Value) {
        let name = if inputs.contains_key(id) {
            id.clone()
        } else {
            format!("{id}-{}", a["filename"].as_str().unwrap_or("evidence"))
        };
        (id.clone(), name, a)
    };
    let mut newest_first: Vec<(&String, &Value)> = evidence.iter().collect();
    newest_first.sort_by_key(|(id, _)| std::cmp::Reverse(round(id)));
    if latest_round_first {
        let latest = newest_first.first().map(|(id, _)| round(id)).unwrap_or(0);
        items.extend(
            newest_first
                .iter()
                .filter(|(id, _)| latest > 0 && round(id) == latest)
                .map(|(id, a)| evidence_item(id, a)),
        );
    }
    if let Some(version) = version {
        let canonical = ["paper.md", "paper.tex", "references.bib"];
        for name in canonical {
            if let Some(a) = version.artifacts.get(name) {
                items.push((name.into(), name.into(), a));
            }
        }
        for id in &version.manuscript.evidence_ids {
            if let Some(a) = evidence.get(id) {
                items.push(evidence_item(id, a));
            }
        }
        for (name, a) in &version.artifacts {
            if !canonical.contains(&name.as_str()) {
                items.push((name.clone(), name.clone(), a));
            }
        }
    }
    items.extend(inputs.iter().map(|(id, a)| (id.clone(), id.clone(), a)));
    items.extend(newest_first.iter().map(|(id, a)| evidence_item(id, a)));

    let mut bundle = ReviewerBundle {
        files: BTreeMap::new(),
        omitted: Vec::new(),
        duplicates: BTreeMap::new(),
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut held: BTreeMap<String, String> = BTreeMap::new();
    let mut used = 0u64;
    for (id, name, a) in items {
        if a["kind"] != "artifact" || !seen.insert(id.clone()) {
            continue;
        }
        let hash = a["hash"].as_str().unwrap_or_default();
        if let Some(existing) = held.get(hash).filter(|_| !hash.is_empty()) {
            bundle.duplicates.insert(id, existing.clone());
            continue;
        }
        match a["bytes"]
            .as_u64()
            .and_then(|bytes| used.checked_add(bytes))
            .filter(|total| *total <= BUDGET)
        {
            Some(total) if !bundle.files.contains_key(&name) => {
                used = total;
                held.insert(hash.to_string(), name.clone());
                bundle.files.insert(name, a.clone());
            }
            _ => bundle.omitted.push(id),
        }
    }
    bundle
}

/// The research round an evidence id was captured in; 0 for inputs.
fn round(id: &str) -> usize {
    id.strip_prefix('r')
        .and_then(|rest| rest.split_once('-'))
        .and_then(|(n, _)| n.parse().ok())
        .unwrap_or(0)
}
