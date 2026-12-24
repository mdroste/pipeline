//! What the three model steps return. Every field is required, as providers'
//! strict modes need; an empty string stands for none.
use super::super::schemas::{object, text};
use serde_json::{json, Value};

/// What a version does, as the prompt names it.
pub(crate) const KINDS: [&str; 5] = ["cut", "trim", "say it", "join", "finish it"];

fn titled(title: &str, mut schema: Value) -> Value {
    schema["title"] = json!(title);
    schema
}

/// `patterns` are the ones a mark can name, as the prompt lists them.
pub(crate) fn marks(patterns: &[&str]) -> Value {
    titled(
        "Marked sentences",
        object(json!({
            "marks": {"type": "array", "maxItems": 80, "description": "A ceiling, not a target. No marks is a valid answer.", "items": object(json!({
                "paragraph": {"type": "string", "minLength": 1, "description": "The paragraph's number, such as P12."},
                "quote": {"type": "string", "minLength": 1, "description": "The exact sentence, or up to three that make one move."},
                "words": {"type": "string", "minLength": 1, "description": "The words inside quote that give it away, at most 12."},
                "pattern": {"type": "string", "enum": patterns},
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

/// The reader's answer: one row for every paragraph, as its prompt was tested.
pub(crate) fn readings() -> Value {
    titled(
        "Paragraphs read",
        object(json!({
            "paragraphs": {"type": "array", "description": "One entry for every paragraph.", "items": object(json!({
                "paragraph": {"type": "string", "minLength": 1, "description": "The paragraph's number, such as P12."},
                "score": {"type": "number", "description": "0 to 100."},
                "label": {"type": "string", "enum": ["authors", "revised", "model"]},
                "evidence": {"type": "string", "description": "The words that decided it, at most 12; empty when there are none."},
                "why": {"type": "string", "description": "At most 15 words."}
            }))}
        })),
    )
}

/// The habits of every sentence sent, "fine" included, so that none is skipped.
pub(crate) fn habits() -> Value {
    let mut names = super::habits::names();
    names.push(super::habits::FINE);
    titled(
        "Habits",
        object(json!({
            "sentences": {"type": "array", "description": "One entry for every sentence.", "items": object(json!({
                "paragraph": {"type": "string", "minLength": 1, "description": "The paragraph's number, such as P12."},
                "sentence": {"type": "integer", "description": "The sentence's number in the paragraph."},
                "habit": {"type": "string", "enum": names},
                "words": {"type": "string", "description": "The words that show the habit, at most 12; otherwise empty."},
                "why": {"type": "string", "description": "What a colleague would think; empty when fine."},
                "says": {"type": "string", "description": "What the sentence tells the reader; empty when fine."}
            }))}
        })),
    )
}

/// `decisions`, with how sure each version is beside the sentence it replaces.
pub(crate) fn compared() -> Value {
    let mut schema = decisions();
    let row = &mut schema["properties"]["decisions"]["items"];
    row["properties"]["certainty"] = json!({
        "type": "string", "enum": ["stronger", "weaker", "same"],
        "description": "The version's claims against the sentence's. Same for a cut."
    });
    if let Some(required) = row["required"].as_array_mut() {
        required.push(json!("certainty"));
    }
    schema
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
