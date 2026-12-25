//! Pangram Check: which passages of a document Pangram labels as AI-generated
//! or AI-assisted, on the researcher's own Pangram account.
//!
//! - `key` keeps the API key they paste, encrypted in its own file on this
//!   computer. It never enters a settings snapshot, an exported workflow, a run
//!   record, or a synced folder, and is never sent back to the interface.
//!   Pipeline has no Pangram key of its own.
//! - `text` chooses the prose to send; `quote` counts and prices it.
//! - `receipt` makes sure one approval pays for one check.
//! - `check` sends the text, collects the result, and `place`s the labels.
//!
//! Three rules hold throughout. Only New review can approve a check, because it
//! shows the price, so automations, batches, and the command line can't spend
//! credits. No model receives Pangram's result: a check is the only step of its
//! workflow. And Pipeline never asks Pangram for a public link.

mod check;
mod client;
mod key;
mod place;
pub(crate) mod quote;
mod receipt;
mod text;

use crate::models::{PangramReport, StepOutput};
use crate::pipeline::analyzers::prose::layout;
use crate::pipeline_config::PipelineConfig;
use serde::Serialize;
use serde_json::{json, Value};

/// The analyzer that runs a check.
pub(crate) const ANALYZER: &str = "pangram_check";
/// Pangram's price for the Pangram 4 series, as listed on December 22, 2026.
/// Its API gives a balance but no prices.
const USD_PER_BLOCK: f64 = 0.05;
const BLOCK_WORDS: usize = 100;
/// Below this Pangram says it can't tell.
const MIN_WORDS: usize = 50;

/// A started block of 100 words is billed whole.
fn cost(words: usize) -> f64 {
    words.div_ceil(BLOCK_WORDS) as f64 * USD_PER_BLOCK
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Account {
    pub connected: bool,
    /// Credit left in US dollars; absent until read, or when Pangram's answer
    /// has no amount.
    pub credits: Option<f64>,
}

/// Whether a key is saved. Reads this computer only.
#[tauri::command]
pub(crate) async fn pangram_account() -> Result<Account, String> {
    Ok(Account {
        connected: key::load()?.is_some(),
        credits: None,
    })
}

/// Tries the key, then saves it. A key Pangram refuses, or one that couldn't
/// be tried, leaves the saved key as it was.
#[tauri::command]
pub(crate) async fn pangram_connect(key: String) -> Result<Account, String> {
    let key = key::clean(&key)?;
    let credits = client::credits(client::API, &key).await?;
    key::save(&key)?;
    Ok(Account {
        connected: true,
        credits,
    })
}

/// The credit left on the saved key.
#[tauri::command]
pub(crate) async fn pangram_credits() -> Result<Account, String> {
    let Some(key) = key::load()? else {
        return Ok(Account {
            connected: false,
            credits: None,
        });
    };
    Ok(Account {
        connected: true,
        credits: client::credits(client::API, &key).await?,
    })
}

#[tauri::command]
pub(crate) async fn pangram_disconnect() -> Result<Account, String> {
    key::remove()?;
    Ok(Account {
        connected: false,
        credits: None,
    })
}

/// Whether the text has two printed columns run together, which Pangram would
/// judge, and charge for, as sentences nobody wrote.
fn mixes_columns(source: &str, method: &str) -> bool {
    method == layout::METHOD && layout::has_columns(source)
}

fn two_columns() -> String {
    format!(
        "{} Nothing was sent. Read it with the Full Parser, or choose the paper’s LaTeX or Word file.",
        layout::COLUMNS
    )
}

fn is_check(step: &crate::pipeline_config::StepConfig) -> bool {
    step.analyzer
        .as_ref()
        .is_some_and(|spec| spec.id == ANALYZER)
}

/// Whether the workflow sends text to Pangram.
pub(crate) fn uses_pangram(config: &PipelineConfig) -> bool {
    config
        .steps
        .iter()
        .any(|step| step.enabled && is_check(step))
}

/// A check stands alone, so no step can act on its result.
pub(crate) fn validate_steps(steps: &[crate::pipeline_config::StepConfig]) -> Result<(), String> {
    if steps.len() > 1 && steps.iter().any(is_check) {
        return Err("A Pangram Check has to be the only step of its workflow.".into());
    }
    Ok(())
}

/// Refuses a run nobody was shown the price of.
pub(crate) fn require_approval(config: &PipelineConfig) -> Result<(), String> {
    let approved = config
        .steps
        .iter()
        .filter(|step| step.enabled && is_check(step))
        .all(|step| {
            step.analyzer
                .as_ref()
                .and_then(|spec| spec.options.get("approval")?.as_str())
                .is_some_and(receipt::is_approval)
        });
    if approved {
        Ok(())
    } else {
        Err("Start a Pangram Check from New review, which shows its price first.".into())
    }
}

/// What New review fixed for one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Approval {
    pub approval: String,
    pub max_words: usize,
    #[serde(default)]
    pub appendices: bool,
}

/// Puts an approval on the workflow's check, where the run record keeps it.
pub(crate) fn approve(config: &mut PipelineConfig, approval: &Approval) -> Result<(), String> {
    if !receipt::is_approval(&approval.approval) {
        return Err("This check’s price is out of date. Choose the document again.".into());
    }
    for step in config.steps.iter_mut().filter(|step| is_check(step)) {
        if let Some(spec) = &mut step.analyzer {
            spec.options = json!({
                "network": true,
                "approval": approval.approval.to_lowercase(),
                "max_words": approval.max_words,
                "appendices": approval.appendices,
            });
        }
    }
    Ok(())
}

/// The most a review may cost, when Settings has a limit.
fn spending_limit() -> Option<f64> {
    let limit = crate::review_run::settings::load().review_max_cost_usd;
    (limit.is_finite() && limit > 0.0).then_some(limit)
}

/// The report a review saved, as its step returned it.
fn saved(run: &str) -> Option<Value> {
    crate::runs::validate_run_id(run).ok()?;
    let folder = crate::runs::runs_dir().ok()?.join(run);
    let bytes =
        crate::runs::read_run_file_bytes(&folder, "report.json", 64 * 1024 * 1024).ok()??;
    let report: crate::models::PipelineReport = serde_json::from_slice(&bytes).ok()?;
    report
        .step_outputs
        .iter()
        .find(|output| check::from_output(&output.raw_text).is_some())
        .and_then(|output| {
            let mut value: Value = serde_json::from_str(output.raw_text.trim()).ok()?;
            value[crate::pipeline::analyzers::REPORT_MARKDOWN_KEY] =
                json!(output.rendered_markdown.clone().unwrap_or_default());
            Some(value)
        })
}

/// Runs a workflow's check. `document` is the readable text the run saved,
/// `method` how it was read, and `run` the review's ID.
pub(crate) async fn run_check(
    options: &Value,
    document: &str,
    method: &str,
    run: &str,
) -> Result<Value, String> {
    let options: check::Options =
        serde_json::from_value(options.clone()).map_err(|_| "Invalid Pangram Check options")?;
    let key = key::load()?
        .ok_or("Connect Pangram in Settings → Reviews → Pangram, then start this review again.")?;
    #[cfg(test)]
    let api = TEST_API.try_with(Clone::clone).unwrap_or_default();
    #[cfg(not(test))]
    let api = client::API.to_string();
    check::run(
        check::Request {
            options,
            source: document,
            method,
            run,
            key: &key,
            api: &api,
            receipts: &receipt::Receipts::on_this_computer()?,
            limit: spending_limit(),
            pause: std::time::Duration::from_secs(1),
        },
        &saved,
    )
    .await
}

#[cfg(test)]
tokio::task_local! {
    /// A local stand-in for Pangram.
    pub(crate) static TEST_API: String;
}

/// The stand-in, for tests that run a whole review, and a saved key for it.
/// Those tests need Unix.
#[cfg(all(test, unix))]
pub(crate) use check::tests as stand_in;
#[cfg(all(test, unix))]
pub(crate) fn save_test_key() {
    key::save("pk-test").unwrap();
}

/// The check a finished run made, for its report.
pub(crate) fn from_outputs(outputs: &[StepOutput]) -> Option<PangramReport> {
    outputs
        .iter()
        .filter(|output| !output.skipped && output.provider == "pipeline")
        .find_map(|output| check::from_output(&output.raw_text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline_config::{AnalyzerSpec, StepConfig, StepKind};

    fn check_step(options: Value) -> StepConfig {
        StepConfig {
            id: "check".into(),
            kind: StepKind::Analyzer,
            analyzer: Some(AnalyzerSpec {
                id: ANALYZER.into(),
                version: 1,
                options,
            }),
            ..Default::default()
        }
    }

    fn workflow(steps: Vec<StepConfig>) -> PipelineConfig {
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.steps = steps;
        config
    }

    #[test]
    fn a_check_stands_alone_so_nothing_can_act_on_its_result() {
        let check = check_step(json!({}));
        assert!(validate_steps(std::slice::from_ref(&check)).is_ok());
        let mut writer = StepConfig {
            id: "rewrite".into(),
            ..Default::default()
        };
        assert!(validate_steps(&[check.clone(), writer.clone()]).is_err());
        // Turned off now is still one click from turned on.
        writer.enabled = false;
        assert!(validate_steps(&[check, writer.clone()]).is_err());
        assert!(validate_steps(&[writer.clone(), writer]).is_ok());
    }

    #[test]
    fn a_run_needs_the_approval_new_review_gives() {
        let mut config = workflow(vec![check_step(json!({"network": true}))]);
        assert!(uses_pangram(&config));
        assert!(require_approval(&config)
            .unwrap_err()
            .contains("New review"));
        let approval = Approval {
            approval: receipt::new_approval().unwrap(),
            max_words: 900,
            appendices: true,
        };
        approve(&mut config, &approval).unwrap();
        require_approval(&config).unwrap();
        let options = &config.steps[0].analyzer.as_ref().unwrap().options;
        assert_eq!(options["max_words"], 900);
        assert_eq!(options["appendices"], true);
        let info = crate::pipeline::analyzers::registry::find(ANALYZER, 1).unwrap();
        crate::pipeline::analyzers::registry::validate_options(info, options).unwrap();
        assert!(approve(
            &mut config,
            &Approval {
                approval: "yes".into(),
                ..approval
            }
        )
        .is_err());

        // Other workflows need none.
        let other = workflow(vec![StepConfig::default()]);
        assert!(!uses_pangram(&other) && require_approval(&other).is_ok());
    }

    #[test]
    fn the_built_in_reads_the_paper_here_and_calls_no_model() {
        let config = crate::pipeline_config::stock_builtin("pangram-check");
        crate::pipeline_config::validate_runtime_config(&config).unwrap();
        assert!(!config.calls_model());
        // Neither answer is a model, whatever is installed.
        let method = crate::engines::resolve_pdf_extractor(&config.extraction.method).to_string();
        assert!(["paddleocr-vl-full", "pdftotext"].contains(&method.as_str()));
        assert!(require_approval(&config).is_err());
    }
}
