//! Portable review stages. The workflow declares producers through its report
//! selectors. Neither the executor nor the reader needs built-in step names.
use crate::pipeline::structured::SCHEMA_REFERENCE_KEY;
use crate::pipeline_config::{ArtifactSelector, Phase, StepArtifactPart, StepConfig};
use serde_json::{json, Value};

pub(crate) const COMMENTS: &str = "review-comments";
pub(crate) const CHECK: &str = "checked-findings";
pub(crate) const RANK: &str = "ranked-findings";
pub(crate) const SIZE: &str = "x-pipeline-group-size";
pub(crate) const MODE: &str = "x-pipeline-review-mode";

pub(crate) fn mode(step: &StepConfig) -> Option<&str> {
    step.output_schema.as_ref()?.get(MODE)?.as_str()
}

pub(crate) fn comment_schema(mode: Option<&str>) -> Value {
    let mut schema = crate::auto_review::specialist_schema();
    if mode == Some("sources") {
        let mut sources = super::evidence_schema();
        sources["minItems"] = json!(0);
        sources["maxItems"] = json!(8);
        sources["description"]=json!("Short primary-source passages with URL or DOI, locator and scope for downstream checks, including evidence against a criticism.");
        sources["items"]["properties"]["evidence_type"]["enum"] = json!(["external"]);
        schema["properties"]["sources"] = sources;
        schema["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("sources"));
    }
    if mode == Some("challenge") {
        schema["properties"]["findings"]["maxItems"] = json!(3);
    }
    if mode.is_some() {
        let item = &mut schema["properties"]["findings"]["items"];
        item["required"].as_array_mut().unwrap().extend([
            json!("risk"),
            json!("counterevidence"),
            json!("remaining_check"),
        ]);
        item["properties"]["risk"] = json!({"type":"string","enum":["local","material","calculation","external","absence","uncertain"],
            "description":"Use local only for a minor textual repair established entirely by direct quotations."});
        item["properties"]["counterevidence"] = json!({"type":"string","minLength":1,"description":"Strongest reply or contrary evidence and its effect on the objection."});
        item["properties"]["remaining_check"] = json!({"type":"string","description":"Precise unresolved question and source or exhibit needed. Empty when resolved."});
        item["properties"]["arithmetic"] = json!({"type":"string","description":"Optional single arithmetic check in common units, e.g. 3743 - 3483 = 260. Use + - * / only. Empty otherwise."});
    }
    schema
}

pub(crate) const MAX_GROUPS: usize = 8;
pub(crate) const MAX_CANDIDATES: usize = MAX_GROUPS * 40;
/// Reviewer comments one checking step sends to the model. Comments beyond
/// this are deferred to manual review rather than failing the Review.
pub(crate) const MAX_CHECKED_COMMENTS: usize = MAX_GROUPS * 32;

pub(crate) fn stage(step: &StepConfig) -> Option<&str> {
    step.output_schema
        .as_ref()?
        .get(SCHEMA_REFERENCE_KEY)?
        .as_str()
}

pub(crate) fn reports(step: &StepConfig) -> impl Iterator<Item = &str> {
    step.context.include.iter().filter_map(|s| match s {
        ArtifactSelector::Step { step, parts, .. } if parts.contains(&StepArtifactPart::Report) => {
            Some(step.as_str())
        }
        _ => None,
    })
}

pub(crate) fn validate(step: &StepConfig, steps: &[StepConfig]) -> Result<(), String> {
    let Some(kind @ (CHECK | RANK)) = stage(step) else {
        return Ok(());
    };
    let sources: Vec<_> = reports(step).collect();
    if step.phase != Phase::Sequential || step.for_each.is_some() || step.agents.len() > 1 {
        return Err(format!(
            "'{}' needs a sequential step with a single model. Pipeline schedules related comments in parallel.",
            step.label
        ));
    }
    if kind == CHECK {
        if sources.is_empty()
            || sources.iter().any(|id| {
                !steps.iter().any(|s| {
                    s.id == *id
                        && s.output_schema
                            .as_ref()
                            .is_some_and(crate::auto_review::is_specialist_schema)
                })
            })
        {
            return Err(format!(
                "'{}' needs reports from one or more steps that produce review comments.",
                step.label
            ));
        }
    } else if sources.len() != 1
        || !steps
            .iter()
            .any(|s| s.id == sources[0] && stage(s) == Some(CHECK))
    {
        return Err(format!(
            "'{}' needs exactly one report with checked findings.",
            step.label
        ));
    }
    Ok(())
}

pub(crate) fn checked_schema() -> Value {
    let mut schema = super::paper::schema(false);
    schema["title"] = json!("Checked findings");
    schema["properties"]["findings"]["maxItems"] = json!(MAX_CANDIDATES);
    // The global limit applies after comparing all groups, never locally.
    schema["properties"]["comment_dispositions"]["items"]["properties"]["disposition"]["enum"] =
        json!(["included", "excluded", "deferred"]);
    schema
}

/// Only the individual checking calls consume the validation read allowance.
pub(crate) fn group_schema() -> Value {
    let mut schema = checked_schema();
    schema["properties"]["findings"]["maxItems"] = json!(40);
    schema[crate::pipeline::structured::VALIDATION_LEDGER_KEY] = json!("comments");
    schema
}

/// A confirmation copies one complete, unchanged reviewer finding. This
/// disposition exists only on the wire and is expanded before publication.
pub(crate) fn check_response(mode: Option<&str>) -> Value {
    let mut schema = group_schema();
    if matches!(mode, Some("selective" | "focused")) {
        schema["properties"]["comment_dispositions"]["items"]["properties"]["disposition"]["enum"]
            .as_array_mut()
            .unwrap()
            .push(json!("confirmed"));
    }
    schema
}

pub(crate) fn ranked_schema() -> Value {
    let mut schema = super::paper::schema(true);
    schema
        .as_object_mut()
        .unwrap()
        .remove(crate::pipeline::structured::PRESERVE_FINDINGS_KEY);
    schema["title"] = json!("Ranked findings");
    schema["properties"]["validation_dispositions"]["items"]["properties"]["disposition"]["enum"] =
        json!([
            "selected",
            "merged_into",
            "excluded",
            "overflow",
            "deferred_manual_review"
        ]);
    schema["properties"]["priorities"] =
        json!({"type":"array","maxItems":5,"uniqueItems":true,"items":{"type":"string"}});
    schema
}

/// Only this compact decision contract reaches the final model. The published
/// artifact always satisfies ranked_schema, including the original evidence.
pub(crate) fn decisions_schema() -> Value {
    json!({"type":"object","required":["selected","omitted","priorities"],"properties":{
      "selected":{"type":"array","maxItems":40,"items":{"type":"object",
        "required":["finding_id","severity","topic","short_title"],
        "properties":{"finding_id":{"type":"string","minLength":1},
          "severity":{"type":"string","enum":["critical","high","medium","low"]},
          "topic":{"type":"string","minLength":1},"short_title":{"type":"string","minLength":1}}}},
      "omitted":{"type":"array","maxItems":MAX_CANDIDATES,"items":{"type":"object",
        "required":["finding_id","disposition","reason"],
        "properties":{"finding_id":{"type":"string","minLength":1},
          "disposition":{"type":"string","enum":["merged_into","excluded","overflow","deferred_manual_review"]},
          "merged_into":{"type":"string"},"reason":{"type":"string","minLength":1}}}},
      "priorities":{"type":"array","maxItems":5,"uniqueItems":true,"items":{"type":"string","minLength":1}}
    }})
}
