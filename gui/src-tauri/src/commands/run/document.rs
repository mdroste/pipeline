//! Document-bundle construction and persistence before review planning.

use crate::document_bundle::DocumentBundle;
use crate::models::ExtractionResult;
use crate::runs::RunWriter;

/// The bundle and the serialized context saved from it.
pub(super) struct PersistedDocument {
    pub bundle: Option<DocumentBundle>,
    pub json: Option<String>,
    pub markdown: Option<String>,
}

/// Build and persist the document bundle on a blocking worker. Copying media,
/// scanning page images, hashing and writing a bundle of a few megabytes would
/// otherwise hold a runtime worker shared with streaming and commands. The
/// writer goes with the work and comes back; without one there is no bundle.
pub(super) async fn build_and_persist_document_bundle(
    app: &crate::emit::EventBus,
    extraction: std::sync::Arc<ExtractionResult>,
    captured_document_path: std::path::PathBuf,
    run_writer: &mut Option<RunWriter>,
) -> Result<PersistedDocument, String> {
    let app = app.clone();
    let work = move |w: &mut RunWriter| {
        let bundle = build_document_bundle(&app, &extraction, &captured_document_path, w);
        let (json, markdown) = persist_document_bundle(&app, bundle.as_ref(), &extraction, w)?;
        Ok::<_, String>(PersistedDocument {
            bundle,
            json,
            markdown,
        })
    };
    match super::visuals::with_writer_blocking(run_writer, work).await {
        None => Ok(PersistedDocument {
            bundle: None,
            json: None,
            markdown: None,
        }),
        Some(Ok(persisted)) => persisted,
        Some(Err(error)) => Err(format!("Document bundling failed: {error}")),
    }
}

fn build_document_bundle(
    app: &crate::emit::EventBus,
    extraction: &ExtractionResult,
    captured_document_path: &std::path::Path,
    w: &mut RunWriter,
) -> Option<DocumentBundle> {
    // Build the durable, source-neutral document model after visual artifacts
    // have been collected. Persist it before model planning so routing cannot
    // rewrite the captured source structure.
    match crate::commands::reuse_artifacts::build_bundle(
        extraction,
        Some(captured_document_path),
        w.dir(),
    ) {
        Ok(mut build) => {
            for (rel_path, label, group) in &build.added_artifacts {
                if let Err(error) = w.register_existing(rel_path, label, group) {
                    let _ = app.emit_event(
                        "pipeline:log",
                        serde_json::json!({
                            "line": format!("WARNING: {error}")
                        }),
                    );
                }
            }
            w.bind_visual_identities(&mut build.bundle);
            Some(build.bundle)
        }
        Err(error) => {
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({
                    "line": format!(
                        "WARNING: could not build the structured document bundle: {error}"
                    )
                }),
            );
            None
        }
    }
}

/// Save the bundle before orientation and, once it validates, the review
/// context. Both JSON files hold the same bytes, so the bundle is serialized
/// once: the base copy is written before validation, the context copy after.
fn persist_document_bundle(
    app: &crate::emit::EventBus,
    document_bundle: Option<&DocumentBundle>,
    extraction: &ExtractionResult,
    writer: &mut RunWriter,
) -> Result<(Option<String>, Option<String>), String> {
    // Model annotations remain in the document overview. The bundle keeps
    // the extraction and its observed structure independently of the plan.
    let mut bundle_json = None;
    let mut bundle_markdown = None;
    if let Some(bundle) = document_bundle {
        let json = bundle.to_json_pretty()?;
        crate::commands::run_contract::save_base_bundle_json(writer, &json)?;
        if let Err(error) = bundle.validate() {
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({
                    "line": format!("WARNING: document bundle validation failed: {error}")
                }),
            );
        } else {
            let markdown = bundle.to_markdown_with_text(&extraction.text);
            bundle_markdown = Some(markdown);
            match bundle.to_jsonl() {
                Ok(jsonl) => {
                    writer
                        .add_text(
                            "context/document_bundle.json",
                            "Document bundle",
                            "document",
                            &json,
                        )
                        .map_err(|error| format!("Could not save the document bundle: {error}"))?;
                    writer
                        .add_text(
                            "context/blocks.jsonl",
                            "Document blocks",
                            "document",
                            &jsonl,
                        )
                        .map_err(|error| format!("Could not save document blocks: {error}"))?;
                    bundle_json = Some(json);
                }
                Err(error) => {
                    let _ = app.emit_event(
                        "pipeline:log",
                        serde_json::json!({
                            "line": format!(
                                "WARNING: structured document context was omitted: {error}"
                            )
                        }),
                    );
                }
            }
        }
    }

    Ok((bundle_json, bundle_markdown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_bundle_is_built_off_the_runtime_and_both_copies_match() {
        let temp = tempfile::tempdir().unwrap();
        let mut run_writer = Some(RunWriter::create_in(temp.path(), "bundle").unwrap());
        let extraction = std::sync::Arc::new(ExtractionResult {
            text: "<!-- PAGE 1 -->\n# Introduction\n\nText\n\nFigure 1: Impulse response"
                .to_string(),
            method: "llm".to_string(),
            source_path: temp.path().join("paper.pdf").to_string_lossy().into_owned(),
            paper_hash: "0123456789abcdef".to_string(),
            quality_notes: Vec::new(),
        });
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let persisted = build_and_persist_document_bundle(
            &app,
            extraction.clone(),
            temp.path().join("paper.pdf"),
            &mut run_writer,
        )
        .await
        .unwrap();
        let writer = run_writer.as_ref().expect("the writer is returned");
        let bundle = persisted.bundle.expect("a bundle");
        let json = persisted.json.expect("validated context");
        assert_eq!(json, bundle.to_json_pretty().unwrap());
        assert!(persisted.markdown.is_some());
        let base = std::fs::read(writer.dir().join("context/document_base.json")).unwrap();
        let context = std::fs::read(writer.dir().join("context/document_bundle.json")).unwrap();
        assert_eq!(base, json.as_bytes());
        assert_eq!(context, json.as_bytes());
        assert_eq!(
            std::fs::read_to_string(writer.dir().join("context/blocks.jsonl")).unwrap(),
            bundle.to_jsonl().unwrap()
        );

        // Without a writer there is nothing to build into.
        let mut none = None;
        let persisted =
            build_and_persist_document_bundle(&app, extraction, temp.path().join("x"), &mut none)
                .await
                .unwrap();
        assert!(persisted.bundle.is_none() && persisted.json.is_none());
    }
}
