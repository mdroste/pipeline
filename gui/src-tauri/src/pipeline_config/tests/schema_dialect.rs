//! The designer's schema check, held to the backend's.
//!
//! `outputSchemaError` keeps the schema editor responsive while a draft is
//! typed, and only Rust decides what saves, so the two share this fixture.
//! `contracts` must equal what the backend really publishes.

use crate::pipeline::structured::{resolve_schema_reference, SCHEMA_REFERENCE_KEY};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../../../../tests/fixtures/workflow/schema-dialect.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn published_contracts() -> Value {
    let schema_of = |profile: &super::ProfileData, id: &str| {
        profile
            .steps
            .iter()
            .find(|step| step.id == id)
            .and_then(|step| step.output_schema.clone())
            .unwrap_or_else(|| panic!("{id} publishes an output schema"))
    };
    let grant = super::super::builtins::grant_review_profile();
    let declaude = super::super::declaude::declaude_profile();
    let first = super::super::declaude::first_declaude_profile();
    let second = super::super::declaude::second_declaude_profile();
    json!({
        "findings": crate::findings::output_schema(),
        "grant_synthesis": schema_of(&grant, "grant_synthesis"),
        "grant_validate": schema_of(&grant, "grant_validate"),
        "declaude_referee": schema_of(&first, "declaude_referee_1"),
        "declaude_editor": schema_of(&first, "declaude_editor"),
        "declaude_report": schema_of(&first, "declaude_report"),
        "declaude_edits": schema_of(&second, "declaude_edit_opening"),
        "declaude_check": schema_of(&second, "declaude_check"),
        "declaude_read": schema_of(&declaude, "declaude_find_read"),
        "declaude_habits": schema_of(&declaude, "declaude_find_habits"),
        "declaude_rewrite": schema_of(&declaude, "declaude_rewrite"),
        "declaude_meaning": schema_of(&declaude, "declaude_meaning"),
    })
}

#[test]
fn the_fixture_holds_the_contracts_the_backend_publishes() {
    assert_eq!(fixture()["contracts"], published_contracts());
}

#[test]
fn accepted_and_refused_schemas_match_the_backend() {
    let fixture = fixture();
    for (name, schema) in fixture["contracts"].as_object().unwrap() {
        resolve_schema_reference(schema).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    for case in fixture["accepted"].as_array().unwrap() {
        resolve_schema_reference(&case["schema"]).unwrap_or_else(|error| panic!("{case}: {error}"));
    }
    for case in fixture["refused"].as_array().unwrap() {
        assert!(
            resolve_schema_reference(&case["schema"]).is_err(),
            "{} should be refused",
            case["name"]
        );
    }
}

#[test]
fn the_reference_preview_is_what_the_structure_view_shows() {
    let fixture = fixture();
    let reference = &fixture["reference"];
    assert!(reference["schema"].get(SCHEMA_REFERENCE_KEY).is_some());
    let preview = tauri::async_runtime::block_on(
        crate::commands::review_setup::preview_provider_schema(reference["schema"].clone()),
    )
    .unwrap();
    assert_eq!(preview.projected, reference["projected"]);
}
