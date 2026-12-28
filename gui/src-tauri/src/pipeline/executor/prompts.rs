//! Prompt construction, bounded substitutions and evidence instructions.
use crate::models::StepOutput;
use crate::output::{structured_output_format, text_artifact_output_format};
use crate::pipeline_config::StepConfig;

/// Build the OUTPUT FORMAT block appended to every step prompt.
pub(super) fn output_format_block(
    write_dir: Option<&str>,
    output_schema: Option<&serde_json::Value>,
) -> String {
    if output_schema.is_some() {
        structured_output_format(write_dir)
    } else {
        text_artifact_output_format(write_dir, "Markdown report")
    }
}

/// Replaces the usual survey hint when the call's shared context already
/// holds the survey, so the model doesn't fetch the same map from its file.
pub(super) const SHARED_SURVEY_HINT: &str =
    "The shared context already holds this map under <orientation_map>. Use it there and do not read the file.";

/// Tells the model what the shared context already holds. Callers use this
/// only when that is the complete text, so the model should not read the
/// staged copy again. The compact review view shortens image paths to visual
/// keys, which its readers look up in the original.
pub(super) fn append_shared_context_note(
    mut prompt: String,
    includes_primary_text: bool,
    includes_survey: bool,
    compact: bool,
) -> Result<String, String> {
    let material = match (includes_primary_text, includes_survey) {
        (true, true) => "extracted input text and survey",
        (true, false) => "extracted input text",
        (false, true) => "survey",
        (false, false) => "selected shared material",
    };
    let reread = if compact {
        "Its text is complete. Read its staged file only for visual key lookups, and open the page or exhibit image to settle a detail the text leaves unclear."
    } else {
        "Do not read its staged file again."
    };
    crate::safety::push_str_limited(
        &mut prompt,
        &format!(
            "\n\nSHARED CONTEXT NOTE:\n\
             The selected {material} is already present in the shared context for this call. \
             {reread} You may still use the other artifacts listed \
             in this step's artifact context."
        ),
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Shared-context prompt",
    )?;
    Ok(prompt)
}

pub(super) fn append_evidence_retrieval_guidance(
    mut prompt: String,
    tools: &[String],
) -> Result<String, String> {
    let can_read_text = tools.iter().any(|tool| tool == "Read");
    let can_read_visuals = tools.iter().any(|tool| tool == "ReadDocumentAsset");
    let can_search_web = tools.iter().any(|tool| tool == "WebSearch");
    if !can_read_text && !can_read_visuals && !can_search_web {
        return Ok(prompt);
    }

    crate::safety::push_str_limited(
        &mut prompt,
        "\n\nEVIDENCE RETRIEVAL:\n\
         For evidence not already present in shared context, identify the independent items you \
         need before calling tools.",
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Evidence-retrieval prompt",
    )?;
    if can_read_text {
        crate::safety::push_str_limited(
            &mut prompt,
            "\nWhen multiple bounded text ranges are needed, prefer ReadTextBatch when it is \
             offered; otherwise issue independent bounded reads together in one tool turn when \
             supported.",
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
            "Evidence-retrieval prompt",
        )?;
    }
    if can_read_visuals {
        crate::safety::push_str_limited(
            &mut prompt,
            "\nWhen multiple visual assets are needed, prefer ReadDocumentAssetsBatch when it is \
             offered; otherwise inspect independent images together in one tool turn when \
             supported.",
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
            "Evidence-retrieval prompt",
        )?;
    }
    if can_search_web {
        crate::safety::push_str_limited(
            &mut prompt,
            "\nForm the complete set of independent web queries first and issue them together in \
             one tool turn when supported.",
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
            "Evidence-retrieval prompt",
        )?;
    }
    crate::safety::push_str_limited(
        &mut prompt,
        "\nIf batching or parallel calls are unavailable, or any item is missing, truncated, or \
         fails, continue sequentially while the reader remains available. Batching saves time, \
         but never omit evidence for convenience. If a read, media or tool limit is reached, \
         stop requesting unavailable items. Finish without asking the user and identify any \
         required checks you could not perform.",
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Evidence-retrieval prompt",
    )?;
    if can_read_visuals {
        crate::safety::push_str_limited(
            &mut prompt,
            " Never substitute extracted text for a required visual inspection.",
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
            "Evidence-retrieval prompt",
        )?;
    }
    Ok(prompt)
}

/// Derive filesystem tools from the resolved artifact view. Profiles declare
/// optional external capabilities; they never grant Read or Write directly.
pub(super) fn tools_with_write(
    step_tools: &[String],
    has_readable_artifacts: bool,
    has_visuals: bool,
    write_dir: Option<&str>,
) -> Vec<String> {
    let mut tools: Vec<String> = step_tools
        .iter()
        .filter(|tool| !matches!(tool.as_str(), "Read" | "Write"))
        .cloned()
        .collect();
    if has_readable_artifacts {
        tools.push("Read".to_string());
    }
    if has_visuals {
        tools.push("ReadDocumentAsset".to_string());
    }
    if write_dir.is_some() && !tools.iter().any(|t| t == "Write") {
        tools.push("Write".to_string());
    }
    tools
}

// ── Parallel execution ──────────────────────────────────────────────

/// Build the prompt for a parallel step (referee-style).
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(super) fn build_parallel_prompt(
    step: &StepConfig,
    paper_type: &str,
    orientation_path: &str,
    survey_hint: &str,
    paper_text_path: &str,
    document_bundle_path: &str,
    source_path: &str,
    template: &str,
    output_format: &str,
    artifact_root: Option<&str>,
) -> Result<String, String> {
    build_parallel_prompt_with_context(
        step,
        paper_type,
        template,
        output_format,
        "{item}",
        &PromptPaths {
            orientation_path,
            survey_hint,
            paper_text_path,
            document_bundle_path,
            source_path,
            artifact_root,
            vars: &Default::default(),
            inputs: &Default::default(),
        },
    )
}

/// Where a step's prompt sends the model, and the values its placeholders take.
/// An empty path means the step does not receive that file.
pub(super) struct PromptPaths<'a> {
    pub(super) orientation_path: &'a str,
    pub(super) survey_hint: &'a str,
    pub(super) paper_text_path: &'a str,
    pub(super) document_bundle_path: &'a str,
    pub(super) source_path: &'a str,
    pub(super) artifact_root: Option<&'a str>,
    pub(super) vars: &'a std::collections::HashMap<String, String>,
    pub(super) inputs: &'a std::collections::HashMap<String, String>,
}

pub(super) fn build_parallel_prompt_with_context(
    step: &StepConfig,
    paper_type: &str,
    template: &str,
    output_format: &str,
    item: &str,
    paths: &PromptPaths<'_>,
) -> Result<String, String> {
    let PromptPaths {
        orientation_path,
        survey_hint,
        paper_text_path,
        document_bundle_path,
        source_path,
        artifact_root,
        vars,
        inputs,
    } = *paths;
    let normalized_path = paper_text_path.replace('\\', "/");
    let normalized_source = source_path.replace('\\', "/");

    let is_pdf = normalized_source.to_ascii_lowercase().ends_with(".pdf");
    let source_hint = if normalized_source.is_empty() {
        "The original source is not available to this step.".to_string()
    } else if is_pdf {
        format!(
            "The original PDF is at: {normalized_source}\n\
             When the orientation map lists a figure or table with a page number, you can read that page of the PDF to inspect the visual content."
        )
    } else {
        let source = std::path::Path::new(&normalized_source);
        let source_root = if source.is_dir() {
            normalized_source.clone()
        } else {
            source
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| normalized_source.clone())
        };
        format!(
            "The selected source context is at: {source_root}\n\
             For LaTeX inputs, this private view contains the main source and the bounded local dependencies discovered from it (such as included sections, bibliography files, and referenced figures)."
        )
    };
    let normalized_bundle = document_bundle_path.replace('\\', "/");
    let artifact_root = artifact_root.map(|directory| directory.replace('\\', "/"));
    let figure_hint = if normalized_bundle.is_empty() {
        source_hint
    } else {
        format!(
            "A compact DocumentBundle index (JSON) is at: {normalized_bundle}\n\
             Use the readable document for prose. Use this index selectively to locate equations, tables, figures, page references, provenance, and asset IDs; do not read it wholesale.\n\
             Asset rel_path values are relative to the run directory: {}\n\
             Inspect images with ReadDocumentAsset on direct APIs or the provider's native Read tool on CLI transports.\n{source_hint}",
            artifact_root
                .as_deref()
                .unwrap_or("(run artifact root unavailable)")
        )
    };

    let orientation_block = if orientation_path.is_empty() {
        String::new()
    } else {
        let normalized_orient = orientation_path.replace('\\', "/");
        format!("The orientation map (JSON) is at: {normalized_orient}\n{survey_hint}")
    };

    let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES;
    let replacements = [
        ("{paper_type}", paper_type),
        ("{orientation}", orientation_block.as_str()),
        ("{paper_path}", normalized_path.as_str()),
        ("{input_path}", normalized_path.as_str()),
        ("{document_bundle}", normalized_bundle.as_str()),
        ("{figure_hint}", figure_hint.as_str()),
        ("{item}", item),
        ("{output_format}", output_format),
    ];
    // Both authored templates may contain placeholders. Each is expanded once;
    // values inserted into either template are never interpreted as templates.
    let step_prompt = interpolate(&step.prompt, &replacements, vars, inputs)?;
    let mut outer = replacements.to_vec();
    outer.push(("{step_prompt}", &step_prompt));
    let mut expanded = interpolate(template, &outer, vars, inputs)?;
    if !template.contains("{output_format}") && !output_format.is_empty() {
        crate::safety::push_str_limited(&mut expanded, "\n\n", limit, "Parallel prompt")?;
        crate::safety::push_str_limited(&mut expanded, output_format, limit, "Parallel prompt")?;
    }
    Ok(expanded)
}

// ── Sequential execution ────────────────────────────────────────────

/// Expand template placeholders in a sequential step's prompt.
#[cfg(test)]
pub(super) fn expand_template(
    template: &str,
    orientation_path: &str,
    survey_hint: &str,
    prior_outputs: &[StepOutput],
    paper_text_path: &str,
    document_bundle_path: &str,
    source_path: &str,
) -> Result<String, String> {
    expand_template_with_context(
        template,
        prior_outputs,
        &PromptPaths {
            orientation_path,
            survey_hint,
            paper_text_path,
            document_bundle_path,
            source_path,
            artifact_root: None,
            vars: &Default::default(),
            inputs: &Default::default(),
        },
    )
}

// Write only the reports the template actually requests. A last-answer
// reference need not fit the entire history into the prompt.
fn append_reports(
    out: &mut String,
    prior_outputs: &[StepOutput],
    limit: usize,
) -> Result<(), String> {
    for (index, output) in prior_outputs
        .iter()
        .filter(|output| !output.skipped)
        .enumerate()
    {
        if index > 0 {
            crate::safety::push_str_limited(out, "\n\n---\n\n", limit, "Prior-step context")?;
        }
        crate::safety::push_str_limited(out, "## ", limit, "Prior-step context")?;
        crate::safety::push_str_limited(out, &output.step_label, limit, "Prior-step context")?;
        crate::safety::push_str_limited(out, "\n\n", limit, "Prior-step context")?;
        crate::safety::push_str_limited(out, &output.raw_text, limit, "Prior-step context")?;
    }

    Ok(())
}

pub(super) fn expand_template_with_context(
    template: &str,
    prior_outputs: &[StepOutput],
    paths: &PromptPaths<'_>,
) -> Result<String, String> {
    let PromptPaths {
        orientation_path,
        survey_hint,
        paper_text_path,
        document_bundle_path,
        source_path,
        vars,
        inputs,
        ..
    } = *paths;
    let orientation_ref = if orientation_path.is_empty() {
        String::new()
    } else {
        let normalized_orient = orientation_path.replace('\\', "/");
        format!("The orientation map (JSON) is at: {normalized_orient}\n{survey_hint}")
    };

    let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES;
    let last_output_text = prior_outputs
        .iter()
        .rev()
        .find(|output| !output.skipped)
        .map(|o| o.raw_text.as_str())
        .unwrap_or("(not yet generated)");

    // Substitute in ONE pass over the template only. Inserted values include
    // model-produced step outputs, which may quote placeholder-shaped text
    // from the reviewed document; rescanning them (as sequential
    // replace_all_limited calls did) would let that text pull in other step
    // reports, inject artifact paths, or balloon the prompt past the byte cap.
    // `{step:<id>}` references resolve exact composite ids ("technical/claude")
    // or base ids (joining all agents' outputs); unknown ids become a
    // parenthesized notice so the prompt stays readable.
    let replacements: [(&str, &str); 7] = [
        ("{orientation}", orientation_ref.as_str()),
        ("{last_output}", last_output_text),
        ("{editor_synthesis}", last_output_text),
        ("{paper_path}", paper_text_path),
        ("{input_path}", paper_text_path),
        ("{document_bundle}", document_bundle_path),
        ("{source_path}", source_path),
    ];
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        crate::safety::push_str_limited(&mut out, &rest[..start], limit, "Sequential prompt")?;
        let candidate = &rest[start..];
        if let Some(tail) = candidate
            .strip_prefix("{prior_outputs}")
            .or_else(|| candidate.strip_prefix("{referee_reports}"))
        {
            append_reports(&mut out, prior_outputs, limit)?;
            rest = tail;
        } else if let Some((needle, value)) = replacements
            .iter()
            .find(|(needle, _)| candidate.starts_with(needle))
        {
            crate::safety::push_str_limited(&mut out, value, limit, "Sequential prompt")?;
            rest = &candidate[needle.len()..];
        } else if let Some((after_open, end_rel)) = candidate
            .strip_prefix("{step:")
            .and_then(|after_open| after_open.find('}').map(|end| (after_open, end)))
        {
            let id = after_open[..end_rel].trim();
            append_step_ref(&mut out, id, prior_outputs, limit)?;
            rest = &after_open[end_rel + 1..];
        } else if let Some((consumed, value)) = runtime_placeholder(candidate, vars, inputs) {
            crate::safety::push_str_limited(&mut out, &value, limit, "Sequential prompt")?;
            rest = &candidate[consumed..];
        } else {
            crate::safety::push_str_limited(&mut out, "{", limit, "Sequential prompt")?;
            rest = &candidate[1..];
        }
    }
    crate::safety::push_str_limited(&mut out, rest, limit, "Sequential prompt")?;
    Ok(out)
}

/// A step output's contribution to a prompt: the whole artifact, or — for
/// `{step:<id>#/json/pointer}` references — the selected slice of its
/// canonical JSON. String slices insert verbatim; other values insert as
/// pretty JSON. Unresolvable pointers become a readable parenthesized notice.
pub(super) fn step_ref_text(output: &StepOutput, pointer: Option<&str>) -> String {
    let Some(pointer) = pointer else {
        return output.raw_text.clone();
    };
    if pointer.is_empty() {
        return output.raw_text.clone();
    }
    if !pointer.starts_with('/') {
        return format!(
            "(invalid JSON pointer '{pointer}' for step '{}'; pointers start with '/')",
            output.step_id
        );
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(output.raw_text.trim()) else {
        return format!(
            "(step '{}' output is not structured JSON, so '{pointer}' cannot be selected)",
            output.step_id
        );
    };
    match value.pointer(pointer) {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(slice) => serde_json::to_string_pretty(slice).unwrap_or_else(|_| slice.to_string()),
        None => format!("(step '{}' has no value at '{pointer}')", output.step_id),
    }
}

pub(super) fn append_step_ref(
    out: &mut String,
    id: &str,
    prior_outputs: &[StepOutput],
    limit: usize,
) -> Result<(), String> {
    // `{step:<id>#/json/pointer}` selects into a structured artifact.
    let (id, pointer) = match id.split_once('#') {
        Some((id, pointer)) => (id.trim(), Some(pointer.trim())),
        None => (id, None),
    };
    if id.is_empty() {
        return crate::safety::push_str_limited(
            out,
            "(empty step reference)",
            limit,
            "Sequential prompt",
        );
    }
    // Exact id match wins (covers both "technical" and "technical/claude").
    if let Some(o) = prior_outputs.iter().find(|o| o.step_id == id) {
        return crate::safety::push_str_limited(
            out,
            &step_ref_text(o, pointer),
            limit,
            "Sequential prompt",
        );
    }
    // Otherwise, gather all step outputs whose base id (before any '/') matches.
    let matches: Vec<&StepOutput> = prior_outputs
        .iter()
        .filter(|o| o.step_id.split('/').next() == Some(id))
        .collect();
    if matches.is_empty() {
        return crate::safety::push_str_limited(
            out,
            &format!("(no output for step '{id}')"),
            limit,
            "Sequential prompt",
        );
    }
    if matches.len() == 1 {
        return crate::safety::push_str_limited(
            out,
            &step_ref_text(matches[0], pointer),
            limit,
            "Sequential prompt",
        );
    }
    for (index, output) in matches.iter().enumerate() {
        if index > 0 {
            crate::safety::push_str_limited(out, "\n\n---\n\n", limit, "Sequential prompt")?;
        }
        let text = step_ref_text(output, pointer);
        for value in ["### ", output.step_label.as_str(), "\n\n", text.as_str()] {
            crate::safety::push_str_limited(out, value, limit, "Sequential prompt")?;
        }
    }
    Ok(())
}

/// Apply both run-time substitutions to a prompt: `{var:key}` (values) and
/// `{input:key}` (paths to extra named inputs' extracted text).
#[cfg(test)]
pub(super) fn substitute_run_context(
    text: &str,
    vars: &std::collections::HashMap<String, String>,
    inputs: &std::collections::HashMap<String, String>,
) -> Result<String, String> {
    interpolate(text, &[], vars, inputs)
}

/// Replace specialist-schema JSON artifacts with their deterministic readable
/// rendering (plus a stable `Report id` line) when building sequential
/// context. Keyed by the producing step's schema, so canonical findings JSON
/// — for example a consolidation product feeding validation — passes through
/// verbatim.
pub(super) fn specialist_context_outputs<'a>(
    outputs: &'a [StepOutput],
    specialist_steps: &std::collections::HashSet<String>,
    tracked: bool,
) -> std::borrow::Cow<'a, [StepOutput]> {
    let mut result = std::borrow::Cow::Borrowed(outputs);
    for (index, output) in outputs.iter().enumerate() {
        let base_id = output.step_id.split('/').next().unwrap_or(&output.step_id);
        if !output.skipped && specialist_steps.contains(base_id) {
            if let Some(rendered) = crate::auto_review::specialist_context_text(
                &output.step_id,
                &output.raw_text,
                tracked,
            ) {
                result.to_mut()[index].raw_text = rendered;
            }
        }
    }
    result
}

fn runtime_placeholder(
    candidate: &str,
    vars: &std::collections::HashMap<String, String>,
    inputs: &std::collections::HashMap<String, String>,
) -> Option<(usize, String)> {
    for (prefix, map) in [("{var:", vars), ("{input:", inputs)] {
        if let Some(after) = candidate.strip_prefix(prefix) {
            let end = after.find('}')?;
            let key = after[..end].trim();
            return Some((
                prefix.len() + end + 1,
                map.get(key)
                    .cloned()
                    .unwrap_or_else(|| format!("(optional value '{key}' not supplied)")),
            ));
        }
    }
    None
}
fn interpolate(
    template: &str,
    replacements: &[(&str, &str)],
    vars: &std::collections::HashMap<String, String>,
    inputs: &std::collections::HashMap<String, String>,
) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = template;
    let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES;
    while let Some(start) = rest.find('{') {
        crate::safety::push_str_limited(&mut out, &rest[..start], limit, "Run prompt")?;
        let candidate = &rest[start..];
        if let Some((needle, value)) = replacements
            .iter()
            .find(|(needle, _)| candidate.starts_with(needle))
        {
            crate::safety::push_str_limited(&mut out, value, limit, "Run prompt")?;
            rest = &candidate[needle.len()..];
        } else if let Some((consumed, value)) = runtime_placeholder(candidate, vars, inputs) {
            crate::safety::push_str_limited(&mut out, &value, limit, "Run prompt")?;
            rest = &candidate[consumed..];
        } else {
            crate::safety::push_str_limited(&mut out, "{", limit, "Run prompt")?;
            rest = &candidate[1..];
        }
    }
    crate::safety::push_str_limited(&mut out, rest, limit, "Run prompt")?;
    Ok(out)
}
