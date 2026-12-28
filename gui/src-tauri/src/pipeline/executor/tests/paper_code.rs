//! The Paper and Code Check's own steps through the real scheduler: each
//! reads the reports it selects, the list follows the comparison step's
//! limit, and the report is the output's rendered view.
use super::*;
use crate::pipeline_config::{AnalyzerSpec, ForEach, ForEachArtifact, StepContext, StepKind};

fn check(id: &str, analyzer: &str, include: Vec<ArtifactSelector>) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: id.into(),
        phase: Phase::Sequential,
        kind: StepKind::Analyzer,
        analyzer: Some(AnalyzerSpec {
            id: analyzer.into(),
            version: 1,
            options: serde_json::Value::Null,
        }),
        context: StepContext {
            include,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn report_of(step: &str) -> ArtifactSelector {
    ArtifactSelector::Step {
        step: step.into(),
        parts: vec![StepArtifactPart::Report],
        glob: String::new(),
    }
}

const PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Results}
Table~\ref{tab:main} reports the estimates.
\begin{table}
\caption{Main estimates}\label{tab:main}
\input{../output/table2}
\end{table}
\begin{table}
\caption{Second estimates}\label{tab:second}
\input{../output/table3}
\end{table}
\end{document}
";

#[tokio::test]
async fn the_checks_read_their_selected_reports_and_the_report_renders() {
    let package = tempfile::tempdir().unwrap();
    for (path, text) in [
        ("paper/main.tex", PAPER),
        (
            "code/analysis.do",
            "reg y x, vce(robust)\nesttab using \"output/table2.tex\"\nesttab using \"output/table3.tex\"\n",
        ),
        ("output/table2.tex", "x"),
        ("output/table3.tex", "x"),
    ] {
        let path = package.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let paper = package.path().join("paper");

    let mut compare = make_step("compare", Phase::Parallel);
    compare.for_each = Some(ForEach {
        glob: String::new(),
        max: 1,
        artifact: Some(ForEachArtifact {
            step: "plan".into(),
            pointer: "/items".into(),
        }),
    });
    // A comparison that fails while it is prepared, so no provider is needed.
    compare.context.include.push(ArtifactSelector::NamedInput {
        key: "appendix".into(),
        parts: vec![NamedInputArtifactPart::Text],
    });
    let workflow = PipelineConfig {
        steps: vec![
            check(
                "map",
                "paper_code_map",
                vec![ArtifactSelector::NamedInput {
                    key: "code".into(),
                    parts: vec![NamedInputArtifactPart::Source],
                }],
            ),
            check("plan", "paper_code_plan", vec![report_of("map")]),
            compare,
            check(
                "report",
                "paper_code_report",
                vec![report_of("plan"), report_of("compare")],
            ),
        ],
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: Default::default(),
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };
    let sources = std::collections::HashMap::from([(
        "code".to_string(),
        package.path().to_string_lossy().into_owned(),
    )]);
    let inputs = std::collections::HashMap::from([(
        "appendix".to_string(),
        package
            .path()
            .join("missing.md")
            .to_string_lossy()
            .into_owned(),
    )]);
    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let empty = std::collections::HashMap::new();
    let preloaded = std::collections::HashMap::new();
    let result = execute_steps(crate::pipeline::executor::ExecutionRequest {
        app: &bus,
        config: &workflow,
        variables: &empty,
        extra_inputs: &inputs,
        extra_input_sources: &sources,
        preloaded: &preloaded,
        write_dir: None,
        settings: &crate::settings::Settings::default(),
        author_note: None,
        sources: crate::pipeline::executor::ExecutionSources {
            orientation_path: "",
            orientation_value: &serde_json::Value::Null,
            paper_text_path: "",
            document_bundle_path: "",
            source_path: paper.to_str().unwrap(),
            paper_type: "",
            survey_hint: "",
        },
    })
    .await
    .unwrap();

    let ids: Vec<&str> = result
        .outputs
        .iter()
        .map(|output| output.step_id.as_str())
        .collect();
    assert_eq!(ids, ["map", "plan", "report"], "{:?}", result.failed_steps);
    assert_eq!(result.failed_steps.len(), 1);
    assert_eq!(result.failed_steps[0].step_id, "compare/item_001");

    let map: serde_json::Value = serde_json::from_str(&result.outputs[0].raw_text).unwrap();
    assert_eq!(map["coverage"]["tied"], 2);
    let plan: serde_json::Value = serde_json::from_str(&result.outputs[1].raw_text).unwrap();
    // The list holds as many items as the comparison step runs.
    assert_eq!(plan["limit"], 1);
    assert_eq!(plan["items"].as_array().unwrap().len(), 1);

    let report = &result.outputs[2];
    let product: serde_json::Value = serde_json::from_str(&report.raw_text).unwrap();
    assert!(product.get("report_markdown").is_none());
    let markdown = report.rendered_markdown.as_deref().unwrap();
    assert!(markdown.starts_with("## Coverage"), "{markdown}");
    assert!(
        markdown.contains("Not checked: The comparison did not finish."),
        "{markdown}"
    );
    assert!(
        markdown.contains("Not checked: This review compares at most 1"),
        "{markdown}"
    );
}
