//! What the editors and the checker return. Every field is required, as
//! providers' strict modes need; the host fills in anything a slip leaves out.
use super::super::schemas::{object, text};
use super::super::{EDITS_V2, STAGE_KEY, VERIFIED_V2};
use serde_json::{json, Value};

/// The patterns an edit can name, as the prompt numbers them and the reader
/// shows them. The first marks an edit about repeated text.
pub(crate) const KINDS: [&str; 13] = [
    "Repetition",
    "Denied alternative",
    "Unasked defense",
    "Announcement",
    "Commentary on the text",
    "Abstract jargon",
    "Packed sentence",
    "Staged rhythm",
    "Overprecision",
    "Inflation",
    "Shifting name",
    "Hidden author",
    "Drafting note",
];

/// Duplicates are harmless, so they are not worth sending an answer back for.
fn strings(max: usize) -> Value {
    json!({"type": "array", "maxItems": max, "items": text()})
}

pub(crate) fn edits() -> Value {
    let mut schema = object(json!({
        "stage": {"type": "string", "enum": [EDITS_V2]},
        "coverage": object(json!({
            "reviewed": strings(60),
            "not_read": strings(60),
            "caveats": strings(20)
        })),
        "leads": {"type": "array", "maxItems": 40, "description": "One answer for every lead the host gave you.", "items": object(json!({
            "lead": text(),
            "outcome": {"type": "string", "enum": ["edit", "keep", "ask"]},
            "reason": text()
        }))},
        "edits": {"type": "array", "maxItems": 80, "items": object(json!({
            "title": text(),
            "kind": {"type": "string", "enum": KINDS},
            "priority": {"type": "string", "enum": ["recommended", "optional"]},
            "reason": text(),
            "leads": strings(20),
            "together": {"type": "boolean", "description": "True when no change here works without the others."},
            "changes": {"type": "array", "minItems": 1, "maxItems": 12, "description": "Every place this one problem occurs.", "items": object(json!({
                "location": text(),
                "original": text(),
                // Answers are written in the order of these names, so the
                // point has to sort before the replacement written from it.
                "point": {"type": "string", "description": "What the passage has to tell the reader, in plain words."},
                "prefix": {"type": "string", "description": "A few words just before original when it occurs more than once; otherwise empty."},
                "suffix": {"type": "string", "description": "A few words just after original when it occurs more than once; otherwise empty."},
                "replacement": {"type": "string", "description": "The new text, or empty to delete the passage."},
                "keeps": strings(12),
                "said_elsewhere": strings(6)
            }))}
        }))},
        "questions": {"type": "array", "maxItems": 20, "items": object(json!({
            "location": text(), "original": text(), "question": text()
        }))}
    }));
    schema["title"] = json!("Proposed edits");
    schema[STAGE_KEY] = json!(EDITS_V2);
    schema
}

pub(crate) fn verdicts() -> Value {
    let mut schema = object(json!({
        "stage": {"type": "string", "enum": [VERIFIED_V2]},
        "decisions": {"type": "array", "maxItems": 400, "items": object(json!({
            "change": text(),
            "decision": {"type": "string", "enum": ["accept", "reject"]},
            "reason": text()
        }))},
        "caveats": strings(20)
    }));
    schema["title"] = json!("Checked edits");
    schema[STAGE_KEY] = json!(VERIFIED_V2);
    schema
}
