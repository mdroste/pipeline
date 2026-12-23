//! Portable, bounded editorial records. The current workflow's comes first, then
//! the second's; the rest is the first contract's. Referees are unique scalar IDs rather
//! than objects: JSON Schema can then enforce uniqueness without trusting the
//! model to keep differently worded assignments from duplicating a specialty.

use serde_json::{json, Value};

fn text() -> Value {
    json!({"type": "string", "minLength": 1})
}

fn texts(max: usize) -> Value {
    json!({"type": "array", "maxItems": max, "items": text()})
}

/// What the planner records. The steps that follow judge sentences, so they are
/// not told how the document ought to read.
pub(super) fn document_schema() -> Value {
    let mut schema = brief_schema();
    schema
        .as_object_mut()
        .unwrap()
        .remove(crate::pipeline::editorial::STAGE_KEY);
    schema["title"] = json!("Deslopify document notes");
    schema["required"] = json!(["document", "extraction_quality_notes"]);
    let properties = schema["properties"].as_object_mut().unwrap();
    properties.retain(|name, _| name == "document" || name == "extraction_quality_notes");
    schema
}

/// The second workflow's notes for its editors.
pub(super) fn brief_schema() -> Value {
    json!({
        "type": "object",
        crate::pipeline::editorial::STAGE_KEY: crate::pipeline::editorial::BRIEF_V2,
        "title": "Deslopify editing notes",
        "required": ["document", "style_target", "style_anchors", "protected_content", "extraction_quality_notes"],
        "properties": {
            "document": {
                "type": "object",
                "required": ["title", "type", "subject", "audience", "purpose", "language"],
                "properties": {
                    "title": {"type": "string"},
                    "type": {"type": "string", "enum": ["paper", "slides", "website", "documentation", "grant", "policy_memo", "referee_response", "mixed", "other", "unknown"]},
                    "subject": text(), "audience": text(), "purpose": text(), "language": text()
                }
            },
            "style_target": text(),
            "style_anchors": {
                "type": "array", "maxItems": 3,
                "items": {"type": "object", "required": ["location", "quote", "qualities"],
                    "properties": {"location": text(), "quote": text(), "qualities": text()}}
            },
            "protected_content": texts(30),
            "extraction_quality_notes": {
                "type": "array",
                "description": "Preserve all host extraction diagnostics; include any other limitations.",
                "items": {"type": "object", "required": ["page_range", "description"],
                    "properties": {"page_range": text(), "description": text()}}
            }
        }
    })
}

pub(super) fn orientation_schema() -> Value {
    let roles: Vec<&str> = std::iter::once(super::v1::GENERAL_TOPIC)
        .chain(crate::auto_review::SUBJECTS.iter().map(|role| role.id))
        .collect();
    json!({
        "type": "object",
        "title": "Deslopify document and editing brief",
        "required": ["document", "style_target", "style_anchors", "referees", "selection_notes", "sections", "protected_content", "extraction_quality_notes"],
        "properties": {
            "document": {
                "type": "object",
                "required": ["type", "subject", "audience", "purpose", "language", "classification_evidence"],
                "properties": {
                    "type": {"type": "string", "enum": ["paper", "slides", "website", "documentation", "grant", "policy_memo", "referee_response", "mixed", "other", "unknown"]},
                    "subject": text(), "audience": text(), "purpose": text(), "language": text(),
                    "classification_evidence": text()
                }
            },
            "style_target": text(),
            "style_anchors": {
                "type": "array", "maxItems": 3,
                "items": {"type": "object", "required": ["location", "quote", "qualities"],
                    "properties": {"location": text(), "quote": text(), "qualities": text()}}
            },
            "referees": {"type": "array", "minItems": 1, "maxItems": 3, "uniqueItems": true,
                "description": "Ordered subject IDs. First covers the whole document; others cover distinct relevant topics.",
                "items": {"type": "string", "enum": roles}},
            "selection_notes": {"type": "string", "minLength": 1,
                "description": "Explain every selected ID with its readable specialty, evidence, and section coverage."},
            "sections": {"type": "array", "maxItems": 200,
                "items": {"type": "object", "required": ["location", "topic", "local_form"],
                    "properties": {"location": text(), "topic": text(), "local_form": text()}}},
            "protected_content": texts(100),
            "extraction_quality_notes": {
                "type": "array",
                "description": "Preserve all host extraction diagnostics; include any other limitations.",
                "items": {"type": "object", "required": ["page_range", "description"],
                    "properties": {"page_range": text(), "description": text()}}
            }
        }
    })
}

pub(super) fn edits_schema() -> Value {
    crate::pipeline::editorial::schemas::candidates(false)
}

pub(super) fn consolidated_schema() -> Value {
    crate::pipeline::editorial::schemas::candidates(true)
}

pub(super) fn verification_schema() -> Value {
    crate::pipeline::editorial::schemas::verification()
}
