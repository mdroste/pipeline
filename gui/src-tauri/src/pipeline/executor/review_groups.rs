//! Partition selected reviewer comments before any editorial decisions. Text
//! and citation overlap affect scheduling only. All input comments survive:
//! comments beyond the checking limit are recorded as deferred for manual
//! review, taking each report's later comments first.
//! Group-local ordinals are private; assembly restores the original IDs.
use super::finding_lineage::add_usage;
use crate::findings::{paper, review};
use crate::models::StepOutput;
use crate::pipeline_config::StepConfig;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

struct Comment {
    source: usize,
    position: usize,
    row: Value,
    terms: BTreeMap<String, f64>,
    citations: BTreeSet<String>,
}
impl Comment {
    fn new(source: usize, position: usize, row: Value) -> Self {
        let mut terms = BTreeMap::new();
        for key in ["title", "problem"] {
            for word in row[key]
                .as_str()
                .unwrap_or_default()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| s.len() >= 3)
                .take(512)
            {
                *terms
                    .entry(word.chars().take(64).collect::<String>().to_lowercase())
                    .or_default() += 1.;
            }
        }
        let mut citations = BTreeSet::new();
        for e in row["evidence"].as_array().into_iter().flatten().take(50) {
            for key in ["page", "doi", "url", "source_path", "node_id", "asset_id"] {
                if key == "asset_id" && e["page"].is_number() {
                    continue;
                }
                if !e[key].is_null() {
                    citations.insert(format!("{key}:{}", e[key]).chars().take(512).collect());
                }
            }
        }
        Self {
            source,
            position,
            row,
            terms,
            citations,
        }
    }

    fn similarity(&self, other: &Self) -> f64 {
        let cosine = self
            .terms
            .iter()
            .filter_map(|(w, v)| other.terms.get(w).map(|x| x * v))
            .sum::<f64>();
        let common = self.citations.intersection(&other.citations).count();
        let union = self.citations.len() + other.citations.len() - common;
        cosine + common as f64 / union.max(1) as f64
    }
}

// Average linkage on TF-IDF cosine and citation Jaccard similarity. Stable
// traversal breaks ties by input order. Limit group skew for the slowest call.
fn partition(rows: &mut [Comment], target: usize) -> Vec<Vec<usize>> {
    let n = rows.len();
    let count = n.div_ceil(target).clamp(1, review::MAX_GROUPS);
    if count == 1 {
        return vec![(0..n).collect()];
    }
    let mut df = HashMap::new();
    for row in rows.iter() {
        for term in row.terms.keys() {
            *df.entry(term.clone()).or_insert(0usize) += 1;
        }
    }
    for row in rows.iter_mut() {
        let mut norm = 0.;
        for (w, v) in &mut row.terms {
            *v = (1. + v.ln()) * (n as f64 / df[w] as f64).ln();
            norm += *v * *v;
        }
        if norm > 0. {
            for v in row.terms.values_mut() {
                *v /= norm.sqrt()
            }
        }
    }
    let cap = (n * 7 + count * 2) / (5 * count);
    let mut groups = (0..n).map(|i| vec![i]).collect::<Vec<_>>();
    let mut sums = vec![vec![0.; n]; n];
    for i in 0..n {
        for j in i + 1..n {
            sums[i][j] = rows[i].similarity(&rows[j]);
            sums[j][i] = sums[i][j];
        }
    }
    while groups.len() > count {
        let mut best = None;
        for (i, a) in groups.iter().enumerate() {
            for (j, b) in groups.iter().enumerate().skip(i + 1) {
                let score = sums[a[0]][b[0]] / (a.len() * b.len()) as f64;
                let key = (
                    (a.len() + b.len()).saturating_sub(cap),
                    -score,
                    a.len() + b.len(),
                    i,
                    j,
                );
                if best.is_none_or(|old| key < old) {
                    best = Some(key)
                }
            }
        }
        let (_, _, _, i, j) = best.unwrap();
        let a = groups[i][0];
        let b = groups[j][0];
        for g in &groups {
            let k = g[0];
            sums[a][k] += sums[b][k];
            sums[k][a] = sums[a][k];
        }
        let other = groups.remove(j);
        groups[i].extend(other);
    }
    for g in &mut groups {
        g.sort_unstable()
    }
    groups
}

#[cfg(test)]
#[test]
fn grouping_preserves_every_comment_and_follows_shared_evidence_across_reports() {
    let comment = |i: usize| {
        Comment::new(
            i / 2,
            i % 2,
            json!({
                "title": if i.is_multiple_of(2) { "Employer subsidies" } else { "Enrollment elasticity" },
                "evidence":[{"page":i%2+1}]
            }),
        )
    };
    assert_eq!(
        partition(&mut (0..6).map(comment).collect::<Vec<_>>(), 3),
        vec![vec![0, 2, 4], vec![1, 3, 5]]
    );
    let groups = partition(&mut (0..53).map(comment).collect::<Vec<_>>(), 14);
    assert_eq!(groups.len(), 4);
    let mut all = groups.into_iter().flatten().collect::<Vec<_>>();
    all.sort_unstable();
    assert_eq!(all, (0..53).collect::<Vec<_>>());
}

/// How many leading comments of each report one checking step takes: every
/// report's first comments before any report's later ones, up to `limit`.
fn checked_share(counts: &[usize], limit: usize) -> Vec<usize> {
    let mut share = vec![0; counts.len()];
    let mut left = limit;
    let mut position = 0;
    while left > 0 {
        let mut taken = false;
        for (share, &count) in share.iter_mut().zip(counts) {
            if position < count && left > 0 {
                *share += 1;
                left -= 1;
                taken = true;
            }
        }
        if !taken {
            break;
        }
        position += 1;
    }
    share
}

/// The reason recorded for a comment over the checking limit.
pub(super) const DEFERRED_OVER_LIMIT: &str =
    "Not checked: the reviewers returned more comments than one checking step can take. Check this comment yourself.";

pub(super) struct Plan {
    pub groups: Vec<Vec<StepOutput>>,
    pub packets: Vec<String>,
    pub retained: Vec<(Value, String)>,
    /// Original IDs of comments over the checking limit.
    pub deferred: Vec<String>,
    originals: Vec<HashMap<String, String>>,
    inputs: Vec<paper::Input>,
}
impl Plan {
    #[cfg(test)]
    pub fn new(step: &StepConfig, outputs: &[StepOutput]) -> Result<Self, String> {
        Self::prepare(step, outputs, None)
    }

    #[cfg(test)]
    pub fn prepare(
        step: &StepConfig,
        outputs: &[StepOutput],
        index: Option<&crate::pipeline::review_context::Index>,
    ) -> Result<Self, String> {
        Self::with_anchors(step, outputs, index, &Default::default())
    }
    pub fn with_anchors(
        step: &StepConfig,
        outputs: &[StepOutput],
        index: Option<&crate::pipeline::review_context::Index>,
        anchors: &crate::pipeline::review_context::Anchors,
    ) -> Result<Self, String> {
        let selected: HashSet<_> = review::reports(step).map(str::to_owned).collect();
        let mut reports = outputs
            .iter()
            .filter(|o| !o.skipped && selected.contains(super::schedule::base_id(&o.step_id)))
            .collect::<Vec<_>>();
        reports.sort_by(|a, b| a.step_id.cmp(&b.step_id));
        if reports.is_empty() {
            return Err("No reviewer reports were available to check".into());
        }
        let inputs = paper::inputs(reports.iter().copied(), &selected)?;
        let focused = matches!(review::mode(step), Some("focused" | "selective"));
        let mut pool = super::evidence::Pool::default();
        let mut rows = Vec::new();
        let mut deferred = Vec::new();
        let mut raws = reports
            .iter()
            .map(|report| {
                serde_json::from_str::<Value>(&report.raw_text).map_err(|e| e.to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let counts = raws
            .iter()
            .map(|raw| raw["findings"].as_array().map_or(0, Vec::len))
            .collect::<Vec<_>>();
        let share = checked_share(&counts, review::MAX_CHECKED_COMMENTS);
        for (source, (report, raw)) in reports.iter().zip(&mut raws).enumerate() {
            if focused {
                pool.collect(&raw["sources"], &report.step_id);
            }
            for (i, row) in raw["findings"]
                .as_array_mut()
                .ok_or("Missing reviewer comments")?
                .drain(..)
                .enumerate()
            {
                if i >= share[source] {
                    deferred.push(paper::comment_id(&report.step_id, i));
                    continue;
                }
                if focused {
                    pool.collect(&row["evidence"], &report.step_id);
                }
                rows.push(Comment::new(source, i, row));
            }
        }
        let mut retained = Vec::new();
        let mut packets = Vec::new();
        if let (Some("selective"), Some(index)) = (review::mode(step), index) {
            // Repeated objections can disagree in substance. Always send them
            // together. Audit one in five otherwise eligible local repairs.
            let mut eligible = 0;
            let mut routed = Vec::new();
            for (n, row) in rows.iter().enumerate() {
                let reviewer = &reports[row.source].step_id;
                if let Some(candidate) = super::evidence::local(&row.row, index, reviewer, n) {
                    let related = rows.iter().enumerate().any(|(j, other)| {
                        j != n
                            && (!row.citations.is_disjoint(&other.citations)
                                || row.row["title"] == other.row["title"])
                    });
                    if !related {
                        eligible += 1;
                        if eligible % 5 != 0 {
                            retained.push((candidate, paper::comment_id(reviewer, row.position)));
                            continue;
                        }
                    }
                }
                routed.push(n);
            }
            let mut pos = 0;
            rows.retain(|_| {
                let keep = routed.binary_search(&pos).is_ok();
                pos += 1;
                keep
            });
        }
        let target = step
            .output_schema
            .as_ref()
            .and_then(|s| s[review::SIZE].as_u64())
            .unwrap_or(14)
            .clamp(1, 24) as usize;
        let mut groups = Vec::new();
        let mut originals = Vec::new();
        if !rows.is_empty() {
            for group in partition(&mut rows, target) {
                if focused {
                    packets.push(
                        pool.packet(
                            index,
                            &group.iter().map(|&i| &rows[i].row).collect::<Vec<_>>(),
                            anchors,
                            super::artifact_context::selected_primary_parts(step)
                                .contains(&crate::pipeline_config::PrimaryArtifactPart::Visuals),
                        ),
                    );
                }
                let mut ids = HashMap::new();
                let mut by_report: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
                for index in group {
                    let row = &mut rows[index];
                    let id = &reports[row.source].step_id;
                    let batch = by_report.entry(row.source).or_default();
                    ids.insert(
                        paper::comment_id(id, batch.len()),
                        paper::comment_id(id, row.position),
                    );
                    batch.push(row.row.take());
                }
                originals.push(ids);
                groups.push(
                    by_report
                        .into_iter()
                        .map(|(i, items)| StepOutput {
                            step_id: reports[i].step_id.clone(),
                            step_label: reports[i].step_label.clone(),
                            structured_json: true,
                            raw_text: json!({"findings":items}).to_string(),
                            ..Default::default()
                        })
                        .collect(),
                );
            }
        }
        Ok(Self {
            groups,
            originals,
            packets,
            retained,
            deferred,
            inputs,
        })
    }

    pub fn assemble(
        self,
        step: &StepConfig,
        results: Vec<StepOutput>,
    ) -> Result<StepOutput, String> {
        if results.len() != self.originals.len() {
            return Err("Incomplete review groups".into());
        }
        let mut output = empty(step);
        let mut findings = vec![];
        let mut decisions = vec![];
        let mut used = HashSet::new();
        let mut bytes = 0usize;
        for (index, (mut part, ids)) in results.into_iter().zip(self.originals).enumerate() {
            bytes = bytes.saturating_add(part.raw_text.len());
            if bytes > crate::safety::MAX_RUN_OUTPUT_BYTES {
                return Err("Checked reports exceed run output limit".into());
            }
            let mut root: Value =
                serde_json::from_str(&part.raw_text).map_err(|e| e.to_string())?;
            let mut names = HashMap::new();
            for mut f in root["findings"]
                .as_array_mut()
                .ok_or("Missing checked findings")?
                .drain(..)
            {
                let old = f["id"].as_str().ok_or("Missing checked ID")?.to_owned();
                let mut id = old.clone();
                if !used.insert(id.clone()) {
                    id = format!("group-{}-{}", index + 1, findings.len() + 1);
                    while !used.insert(id.clone()) {
                        id.push('x')
                    }
                }
                f["id"] = json!(id);
                f["rank"] = json!(findings.len() + 1);
                names.insert(old, id);
                findings.push(f);
            }
            for mut d in root["comment_dispositions"]
                .as_array_mut()
                .ok_or("Missing comment decisions")?
                .drain(..)
            {
                d["comment_id"] = json!(ids
                    .get(d["comment_id"].as_str().unwrap_or_default())
                    .ok_or("Unknown comment in group")?);
                for target in d["finding_ids"]
                    .as_array_mut()
                    .ok_or("Missing comment targets")?
                {
                    *target = json!(names
                        .get(target.as_str().unwrap_or_default())
                        .ok_or("Unknown group finding")?);
                }
                decisions.push(d);
            }
            if index == 0 {
                part.raw_text.clear();
                output = part
            } else {
                add_usage(&mut output, &part)
            }
        }
        for (mut candidate, comment_id) in self.retained {
            if findings.len() >= review::MAX_CANDIDATES {
                return Err("Too many review candidates. Split the selected reports between checking steps.".into());
            }
            let mut id = candidate["id"].as_str().unwrap().to_owned();
            while !used.insert(id.clone()) {
                id.push('x');
            }
            candidate["id"] = json!(id);
            candidate["rank"] = json!(findings.len() + 1);
            findings.push(candidate);
            decisions.push(json!({"comment_id":comment_id,"disposition":"included","finding_ids":[id],
                "reason":"Minor textual repair. Pipeline matched the quoted wording on the cited page. No independent model check."}));
        }
        for comment_id in self.deferred {
            decisions.push(
                json!({"comment_id":comment_id,"disposition":"deferred","finding_ids":[],
                "reason":DEFERRED_OVER_LIMIT}),
            );
        }
        let root = json!({"schema_version":2,"findings":findings,"comment_dispositions":decisions});
        output.raw_text = crate::pipeline::structured::canonicalize(
            &review::checked_schema(),
            &root.to_string(),
        )?;
        paper::check_comments(&self.inputs, &output.raw_text)?;
        Ok(output)
    }
}

pub(super) fn empty(step: &StepConfig) -> StepOutput {
    StepOutput {
        step_id: step.id.clone(),
        step_label: step.label.clone(),
        phase: "sequential".into(),
        structured_json: true,
        ..Default::default()
    }
}
