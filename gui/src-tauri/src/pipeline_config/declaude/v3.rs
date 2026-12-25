//! Deslopify as release 1.8.4 shipped it. Workflows copied from it still run, and
//! an untouched installed copy has to be recognized as the built-in rather than
//! as someone's own. Nothing new is created from it.
//!
//! After a planning call, one reader took each part of about 2,500 words and
//! looked for all nine patterns at once. A writer and a checker followed.
use super::super::ProfileData;
use super::{
    each, prose, publishing, schemas, screen, LIST, MARKS, MAX_BATCHES, MEANING, PARTS, REWRITE,
    VERSIONS,
};

/// The patterns a mark could name, as its prompt lists them.
pub(super) const PATTERNS: [&str; 9] = [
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
const FIND: &str = "declaude_find";
const MAX_PARTS: u32 = 40;

pub(in crate::pipeline_config) fn third_declaude_profile() -> ProfileData {
    let steps = vec![
        screen(PARTS, "Divide the document", prose::FIND, &[]),
        each(
            FIND,
            "Find sentences",
            include_str!("../../../prompts/declaude/v3/find.md").into(),
            prose::schemas::marks(&PATTERNS),
            (PARTS, "/parts", MAX_PARTS),
        ),
        screen(MARKS, "Check what was found", prose::MARKS, &[PARTS, FIND]),
        each(
            REWRITE,
            "Write new versions",
            include_str!("../../../prompts/declaude/v3/rewrite.md").into(),
            prose::schemas::versions(),
            (MARKS, "/batches", MAX_BATCHES),
        ),
        screen(
            VERSIONS,
            "Check the versions",
            prose::VERSIONS,
            &[MARKS, REWRITE],
        ),
        each(
            MEANING,
            "Check the meaning",
            include_str!("../../../prompts/declaude/v3/meaning.md").into(),
            prose::schemas::decisions(),
            (VERSIONS, "/batches", MAX_BATCHES),
        ),
        screen(
            LIST,
            "Write the report",
            prose::REPORT,
            &[VERSIONS, MEANING],
        ),
    ];
    let mut profile = publishing(steps);
    profile.orientation_prompt = include_str!("../../../prompts/declaude/v3/orientation.md").into();
    profile.orientation_schema = Some(schemas::document_schema());
    profile
}
