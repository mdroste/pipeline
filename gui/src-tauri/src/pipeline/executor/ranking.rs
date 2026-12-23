//! A ranker can order, label and select immutable candidates. Only the host
//! copies their substantive fields. Cross-group duplicates must point directly
//! to a surviving item and all candidates require a decision.
use crate::findings::review;
use crate::pipeline::structured::canonicalize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

pub(super) enum Check {
    Comments(Vec<crate::findings::paper::Input>),
    Focused(
        Vec<crate::findings::paper::Input>,
        super::evidence::Confirmations,
    ),
    Ranking(Candidates),
}
impl Check {
    pub fn accept(&self, text: String) -> Result<String, String> {
        match self {
            Self::Comments(inputs) => credited(inputs, text),
            Self::Focused(inputs, records) => credited(inputs, records.expand(&text)?),
            Self::Ranking(candidates) => candidates.apply(&text),
        }
    }
}

fn credited(inputs: &[crate::findings::paper::Input], text: String) -> Result<String, String> {
    let text = crate::findings::paper::credit_reviewers(inputs, text)?;
    crate::findings::paper::check_comments(inputs, &text)?;
    Ok(text)
}

pub(super) struct Candidates {
    items: Vec<Value>,
    deferred: Vec<Value>,
    concerns: Vec<Value>,
}
impl Candidates {
    pub fn read(text: &str) -> Result<Self, String> {
        let raw = canonicalize(&review::checked_schema(), text)?;
        let mut doc: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let items = std::mem::take(
            doc["findings"]
                .as_array_mut()
                .ok_or("Missing checked findings")?,
        );
        let records = doc["comment_dispositions"]
            .as_array()
            .ok_or("Missing comment decisions")?;
        // A second group can have contrary evidence on the same issue. Let
        // the editor flag a conflict without promoting an unchecked comment.
        let concerns = records
            .iter()
            .filter(|d| d["disposition"] != "included")
            .map(|d| {
                let reason: String = d["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(400)
                    .collect();
                json!({"outcome":d["disposition"], "reason":reason})
            })
            .collect();
        let deferred = records
            .iter()
            .filter(|d| d["disposition"] == "deferred")
            .map(|d| {
                let id = d["comment_id"].as_str().unwrap_or_default();
                json!({
                    "finding_id": format!("comment/{id}"),
                    "disposition": "deferred_manual_review",
                    "reason": d["reason"]
                })
            })
            .collect();
        Ok(Self {
            items,
            deferred,
            concerns,
        })
    }
    /// Omit the audit trail and provisional order from the editor's input.
    /// The host keeps the original records for attribution and manual checks.
    pub fn editor_input(&self) -> String {
        let mut items = self.items.clone();
        for item in &mut items {
            if let Some(fields) = item.as_object_mut() {
                for key in [
                    "reviewer_ids",
                    "source_call_ids",
                    "rank",
                    "verification_status",
                ] {
                    fields.remove(key);
                }
            }
        }
        json!({"findings":items, "check_notes": self.concerns}).to_string()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn apply(&self, text: &str) -> Result<String, String> {
        let choices: Value =
            serde_json::from_str(&canonicalize(&review::decisions_schema(), text)?)
                .map_err(|e| e.to_string())?;
        let mut pool = BTreeMap::new();
        for item in &self.items {
            pool.insert(item["id"].as_str().ok_or("Missing checked ID")?, item);
        }
        let mut findings = vec![];
        let mut topics = vec![];
        let mut decisions = BTreeMap::new();
        let mut survivors = BTreeMap::new();
        for choice in choices["selected"].as_array().unwrap() {
            let id = choice["finding_id"].as_str().unwrap();
            let mut item = pool
                .remove(id)
                .ok_or_else(|| format!("Unknown or repeated selected ID '{id}'"))?
                .clone();
            let topic = choice["topic"].as_str().unwrap().trim();
            let short = choice["short_title"].as_str().unwrap().trim();
            if topic.is_empty()
                || short.is_empty()
                || topic.chars().count() > 64
                || short.chars().count() > 110
                || topic.contains(char::is_control)
                || short.contains(char::is_control)
            {
                return Err(format!("Use a one-line topic up to 64 characters and short title up to 110 characters for '{id}'"));
            }
            survivors.insert(id, findings.len());
            item["rank"] = json!(findings.len() + 1);
            item["severity"] = choice["severity"].clone();
            topics.push(json!({"finding_id":id,"topic":topic,"short_title":short}));
            findings.push(item);
            decisions.insert(
                id,
                json!({
                    "finding_id": id, "disposition": "selected",
                    "reason": format!("Selected as finding {}.", findings.len())
                }),
            );
        }
        for omission in choices["omitted"].as_array().unwrap() {
            let id = omission["finding_id"].as_str().unwrap();
            let item = pool
                .remove(id)
                .ok_or_else(|| format!("Unknown or repeated omitted ID '{id}'"))?;
            if omission["reason"].as_str().unwrap().trim().is_empty() {
                return Err(format!("Missing omission reason for '{id}'"));
            }
            let target = omission["merged_into"].as_str().unwrap_or_default();
            if omission["disposition"] == "merged_into" {
                let index = *survivors
                    .get(target)
                    .ok_or_else(|| format!("Duplicate '{id}' needs a selected target"))?;
                for key in ["reviewer_ids", "source_call_ids"] {
                    if let Some(credits) = item[key].as_array() {
                        let arr = &mut findings[index][key];
                        if arr.is_null() {
                            *arr = json!([])
                        }
                        for credit in credits {
                            if !arr.as_array().unwrap().contains(credit) {
                                arr.as_array_mut().unwrap().push(credit.clone())
                            }
                        }
                    }
                }
            } else if !target.is_empty() {
                return Err(format!(
                    "Only a duplicate can specify merged_into for '{id}'"
                ));
            }
            if omission["disposition"] == "overflow" && findings.len() != 40 {
                return Err("Overflow requires 40 selected findings".into());
            }
            let mut record = json!({"finding_id":id,"disposition":omission["disposition"],"reason":omission["reason"]});
            if !target.is_empty() {
                record["merged_into"] = json!(target)
            }
            decisions.insert(id, record);
        }
        if !pool.is_empty() {
            return Err(format!(
                "Missing editorial decisions for {:?}",
                pool.keys().take(10).collect::<Vec<_>>()
            ));
        }
        for (index, id) in choices["priorities"].as_array().unwrap().iter().enumerate() {
            if survivors.get(id.as_str().unwrap()) != Some(&index) {
                return Err("Priorities must list the leading selected IDs in order".into());
            }
        }
        let ledger = self
            .items
            .iter()
            .map(|item| decisions.remove(item["id"].as_str().unwrap()).unwrap())
            .chain(self.deferred.iter().cloned())
            .collect::<Vec<_>>();
        let ids: HashSet<_> = ledger.iter().map(|v| &v["finding_id"]).collect();
        if ids.len() != ledger.len() {
            return Err("Duplicate editorial or deferred ID".into());
        }
        let product = json!({"schema_version":2,"findings":findings,"topic_index":topics,"priorities":choices["priorities"],
            "validation_dispositions":ledger});
        canonicalize(&review::ranked_schema(), &product.to_string())
    }
}
