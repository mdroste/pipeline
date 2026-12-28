//! A merge reads its heads and common ancestors within one payload allowance.
use super::super::tests::{seed, Device};
use super::{history, Work};
use crate::workbench::sync::protocol::Version;
use serde_json::json;

#[test]
fn merge_budget_counts_bases_and_resets_for_the_next_record() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new(folder.path(), "A");
    seed(&device);
    let connection = device.store.connection().unwrap();
    let record = |name: &str, parents: Vec<String>| {
        let version = Version::new("sessions","chat",parents,
            json!({"id":"chat","workspace_id":"project","paper_id":null,"title":name,"archived_at":null,"created_at":"t"}),
            "a","A").unwrap();
        history::insert(&connection, &version, true).unwrap();
        version
    };
    let base = record("Original", vec![]);
    let a = record("First", vec![base.id.clone()]);
    let b = record("Second", vec![base.id.clone()]);
    let bytes = [&base, &a, &b]
        .iter()
        .map(|v| serde_json::to_vec(v).unwrap().len())
        .sum::<usize>();
    let mut work = Work {
        key: ("sessions".into(), "chat".into()),
        heads: vec![a.id, b.id],
        bases: Some(vec![base.id]),
        removed: false,
    };
    assert!(work.load(&connection, bytes - 1).unwrap().is_none());
    let loaded = work.load(&connection, bytes).unwrap().unwrap();
    assert_eq!(loaded.heads.len(), 2);
    assert_eq!(loaded.bases.unwrap().len(), 1);
    work.bases = None;
    assert!(work.load(&connection, bytes - 1).unwrap().is_some());
}
