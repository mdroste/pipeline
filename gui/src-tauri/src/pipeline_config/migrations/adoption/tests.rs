use super::super::super::{
    builtin_stock, generic_starter_steps, refresh_builtin_profiles, MergeConfig,
};
use super::super::update_builtins;
use super::*;
use std::cell::RefCell;

/// A store as a release without Pangram Check left it, with a workflow the
/// researcher called by that name.
fn store_with_own_pangram_check() -> (tempfile::TempDir, ProfileData) {
    let store = tempfile::tempdir().unwrap();
    super::super::record_fresh_install_markers(store.path()).unwrap();
    for id in BEFORE_RECORD {
        write(store.path(), id, &builtin_stock(id).unwrap());
    }
    let mut own = ProfileData::new(
        "Pangram Check",
        generic_starter_steps(),
        MergeConfig::default(),
    );
    own.steps[0].prompt = "Compare the text with my own earlier drafts.".into();
    // Kept in a map whose order differs each time it is read and saved.
    own.steps[0].effort_overrides = ["claude", "codex", "antigravity", "local"]
        .map(|provider| (provider.to_string(), "high".to_string()))
        .into();
    write(store.path(), PANGRAM_CHECK_ID, &own);
    (store, own)
}

fn write(store: &Path, id: &str, profile: &ProfileData) {
    let json = serde_json::to_string_pretty(profile).unwrap();
    fs::write(store.join(format!("{id}.json")), json).unwrap();
}

fn read(store: &Path, id: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(store.join(format!("{id}.json"))).unwrap()).unwrap()
}

fn value(profile: &ProfileData) -> serde_json::Value {
    serde_json::to_value(profile).unwrap()
}

/// The workflows a researcher sees that are not built in.
fn own_designs(store: &Path) -> Vec<String> {
    let mut ids: Vec<String> = fs::read_dir(store)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
        .filter(|id| !BUILTIN_PROFILES.contains(&id.as_str()))
        .collect();
    ids.sort();
    ids
}

fn stay(_: &str, _: &str) -> Result<bool, String> {
    Ok(false)
}

#[test]
fn a_workflow_with_the_id_of_a_new_builtin_is_kept_as_a_copy() {
    let (store, own) = store_with_own_pangram_check();
    let store = store.path();
    let active = RefCell::new(PANGRAM_CHECK_ID.to_string());
    let switch = |old: &str, new: &str| {
        let matches = *active.borrow() == old;
        if matches {
            active.replace(new.to_string());
        }
        Ok(matches)
    };
    update_builtins(store, &switch).unwrap();

    assert_eq!(own_designs(store), ["pangram-check-customized"]);
    let copy = read(store, "pangram-check-customized");
    assert_eq!(copy["name"], "Pangram Check (customized)");
    assert_eq!(copy["steps"], value(&own)["steps"]);
    assert_eq!(*active.borrow(), "pangram-check-customized");
    let shipped = value(&builtin_stock(PANGRAM_CHECK_ID).unwrap());
    assert_eq!(read(store, PANGRAM_CHECK_ID), shipped);

    // Later launches leave the copy alone, and a built-in stays a built-in.
    let mut edited = own.clone();
    edited.name = "My comparison".into();
    write(store, "pangram-check-customized", &edited);
    write(store, PANGRAM_CHECK_ID, &own);
    update_builtins(store, &stay).unwrap();
    refresh_builtin_profiles(store).unwrap();
    assert_eq!(own_designs(store), ["pangram-check-customized"]);
    assert_eq!(read(store, "pangram-check-customized"), value(&edited));
    assert_eq!(read(store, PANGRAM_CHECK_ID), shipped);
}

#[test]
fn a_shipped_file_from_before_the_record_gets_no_copy() {
    let (store, _) = store_with_own_pangram_check();
    let store = store.path();
    // Written while the researcher's prompts folder held other default texts.
    let mut shipped = builtin_stock(PANGRAM_CHECK_ID).unwrap();
    shipped.merge.prompt = "Combine {agent_reports} the way our group does.".into();
    shipped.parallel_context_template = "{step_prompt}".into();
    write(store, PANGRAM_CHECK_ID, &shipped);
    update_builtins(store, &stay).unwrap();
    assert!(own_designs(store).is_empty());
    assert!(store.join(RECORD).exists());
}

#[test]
fn an_adoption_that_stops_halfway_overwrites_nothing_and_finishes_with_one_copy() {
    let (store, own) = store_with_own_pangram_check();
    let store = store.path();
    let stopped = update_builtins(store, &|_: &str, _: &str| Err("the disk was full".into()));
    assert!(stopped.is_err());
    assert_eq!(read(store, PANGRAM_CHECK_ID), value(&own));
    assert!(!store.join(RECORD).exists());
    update_builtins(store, &stay).unwrap();
    assert_eq!(own_designs(store), ["pangram-check-customized"]);
}

#[test]
fn a_copy_edited_before_the_adoption_finished_is_not_overwritten() {
    let (store, own) = store_with_own_pangram_check();
    let store = store.path();
    let stop = |_: &str, _: &str| Err("the disk was full".into());
    update_builtins(store, &stop).unwrap_err();
    let mut edited = own.clone();
    edited.name = "My comparison".into();
    write(store, "pangram-check-customized", &edited);
    update_builtins(store, &stay).unwrap();
    assert_eq!(
        own_designs(store),
        ["pangram-check-customized", "pangram-check-customized-1"]
    );
    assert_eq!(read(store, "pangram-check-customized"), value(&edited));
    assert_eq!(
        read(store, "pangram-check-customized-1")["steps"],
        value(&own)["steps"]
    );
}

#[test]
fn the_record_holds_the_builtins_of_the_release_that_ran_last() {
    let (store, own) = store_with_own_pangram_check();
    let store = store.path();
    // A release that has another built-in and not Pangram Check.
    let other = BEFORE_RECORD.join("\n") + "\nreplication-review\n";
    fs::write(store.join(RECORD), other).unwrap();
    update_builtins(store, &stay).unwrap();
    assert_eq!(own_designs(store), ["pangram-check-customized"]);
    assert_eq!(
        read(store, "pangram-check-customized")["steps"],
        value(&own)["steps"]
    );
    let record = fs::read_to_string(store.join(RECORD)).unwrap();
    assert_eq!(record.lines().collect::<Vec<_>>(), BUILTIN_PROFILES);
}

#[test]
fn a_store_that_becomes_read_only_now_records_every_builtin() {
    let (store, _) = store_with_own_pangram_check();
    let store = store.path();
    fs::remove_file(store.join(read_only::MARKER)).unwrap();
    // Without the marker, nothing is adopted or rewritten here.
    adopt_new_builtins(store, &stay).unwrap();
    assert!(own_designs(store).is_empty());
    update_builtins(store, &stay).unwrap();
    assert_eq!(own_designs(store), ["pangram-check-customized"]);
    let record = fs::read_to_string(store.join(RECORD)).unwrap();
    assert_eq!(record.lines().collect::<Vec<_>>(), BUILTIN_PROFILES);
}
