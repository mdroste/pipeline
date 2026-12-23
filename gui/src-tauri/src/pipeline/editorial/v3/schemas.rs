//! What the three model steps return. Every field is required, as providers'
//! strict modes need; an empty string stands for none.
use super::super::schemas::{object, text};
use serde_json::{json, Value};

/// The patterns a mark can name, as the prompt lists them.
pub(crate) const PATTERNS: [&str; 9] = [
    "Denied alternative",
    "Stranded caveat",
    "Staged contrast",
    "Stand-in word",
    "Packed label",
    "Narrated exhibit",
    "Echo",
    "Overprecision",
    "Hidden author",
];

/// What a version does, as the prompt names it.
pub(crate) const KINDS: [&str; 5] = ["cut", "trim", "say it", "join", "finish it"];

fn titled(title: &str, mut schema: Value) -> Value {
    schema["title"] = json!(title);
    schema
}

pub(crate) fn marks() -> Value {
    titled(
        "Marked sentences",
        object(json!({
            "marks": {"type": "array", "maxItems": 80, "description": "A ceiling, not a target. No marks is a valid answer.", "items": object(json!({
                "paragraph": {"type": "string", "minLength": 1, "description": "The paragraph's number, such as P12."},
                "quote": {"type": "string", "minLength": 1, "description": "The exact sentence, or up to three that make one move."},
                "words": {"type": "string", "minLength": 1, "description": "The words inside quote that give it away, at most 12."},
                "pattern": {"type": "string", "enum": PATTERNS},
                "strength": {"type": "string", "enum": ["strong", "likely"]},
                "why": text(),
                "says": text()
            }))}
        })),
    )
}

pub(crate) fn versions() -> Value {
    titled(
        "New versions",
        object(json!({
            "marks": {"type": "array", "maxItems": 40, "description": "One entry for every marked sentence.", "items": object(json!({
                "id": text(),
                "versions": {"type": "array", "maxItems": 3, "description": "The one you would choose first.", "items": object(json!({
                    "kind": {"type": "string", "enum": KINDS},
                    "text": {"type": "string", "description": "The new text, or empty for a cut."},
                    "also_replaces": {"type": "string", "description": "The neighboring sentence a join also replaces; otherwise empty."},
                    "source": {"type": "string", "description": "The document's words that supply a finished caveat; otherwise empty."}
                }))},
                "question": {"type": "string", "description": "A question only the author can answer; otherwise empty."}
            }))}
        })),
    )
}

pub(crate) fn decisions() -> Value {
    titled(
        "Checked versions",
        object(json!({
            "decisions": {"type": "array", "maxItems": 120, "description": "One decision for every version.", "items": object(json!({
                "version": {"type": "string", "minLength": 1, "description": "The version's ID, such as M7.2."},
                "decision": {"type": "string", "enum": ["accept", "reject"]},
                "reason": {"type": "string", "description": "What a rejected version loses or changes; empty when accepted."}
            }))}
        })),
    )
}
