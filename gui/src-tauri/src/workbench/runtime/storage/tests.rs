use super::*;
use crate::workbench::runtime::{admit_turn, Busy};

#[tokio::test]
async fn storage_maintenance_and_native_setup_exclude_each_other() {
    let _turns = crate::test_support::exclusive_turn_state().await;
    let setup = admit_turn("storage-setup").unwrap();
    assert!(storage_turn_hold().is_err());
    drop(setup);
    let maintenance = storage_turn_hold().unwrap();
    // Maintenance touches every project, so no conversation may start.
    assert_eq!(admit_turn("storage-setup").err(), Some(Busy::Maintenance));
    assert_eq!(
        admit_turn("storage-elsewhere").err(),
        Some(Busy::Maintenance)
    );
    drop(maintenance);
    assert!(admit_turn("storage-setup").is_ok());
}
