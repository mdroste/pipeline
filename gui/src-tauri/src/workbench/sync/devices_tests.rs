use super::tests::{seed, Device};
use super::*;
use serde_json::json;
use std::path::PathBuf;

fn report_file(device: &Device) -> PathBuf {
    let config = config(&device.store.connection().unwrap())
        .unwrap()
        .unwrap();
    Path::new(&config.folder).join(format!("devices/{}.json", config.device_id))
}
fn other(status: &Status) -> &devices::Computer {
    let [computer] = status.computers.as_slice() else {
        panic!("{:?}", status.computers)
    };
    computer
}

#[test]
fn a_computer_knows_what_is_still_arriving_and_what_the_other_has_received() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "Office"),
        Device::new(folder.path(), "Laptop"),
    );
    seed(&a);
    let alone = a.run();
    assert!(alone.computers.is_empty());

    // The report arrived before one of the changes it counts.
    let revisions = folder.path().join("Pipeline Sync/revisions");
    let late = std::fs::read_dir(&revisions)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            std::fs::read_to_string(path)
                .unwrap()
                .contains("\"kind\":\"sessions\"")
        })
        .unwrap();
    let held = folder.path().join("late.json");
    std::fs::rename(&late, &held).unwrap();
    let status = b.run();
    let office = other(&status);
    assert_eq!(
        (
            office.device_name.as_str(),
            office.arriving,
            office.outstanding
        ),
        ("Office", 1, 0)
    );
    std::fs::rename(&held, &late).unwrap();
    assert_eq!(other(&b.run()).arriving, 0);

    // What Laptop received, Office learns from Laptop's next report.
    assert_eq!(other(&a.run()).outstanding, 0);
    a.sql("UPDATE sessions SET title='Renamed'");
    assert_eq!(other(&a.run()).outstanding, 1);
    b.run();
    assert_eq!(other(&a.run()).outstanding, 0);
    // Opening Settings shows the same without a pass.
    assert_eq!(other(&status_of(&a)).outstanding, 0);
}
fn status_of(device: &Device) -> Status {
    status(&device.store).unwrap()
}

#[test]
fn an_unchanged_report_is_left_alone_until_pipeline_quits() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "Office");
    seed(&a);
    cycle(
        &a.store,
        json!({"pipeline.workspace.workspaceId":"project"}),
        None,
    )
    .unwrap();
    let path = report_file(&a);
    let first = std::fs::read_to_string(&path).unwrap();
    cycle(
        &a.store,
        json!({"pipeline.workspace.workspaceId":"project"}),
        None,
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), first);

    let layouts = "SELECT id FROM sync_versions WHERE kind='layout'";
    let layout = |device: &Device| -> String {
        let connection = device.store.connection().unwrap();
        connection.query_row(layouts, [], |r| r.get(0)).unwrap()
    };
    let before = layout(&a);
    a.sql("UPDATE sessions SET title='Edited just before quitting'");
    let status = last_pass(&a.store).unwrap();
    assert_eq!(
        (status.published, status.pending.len()),
        (1, 0),
        "{:?}",
        status.pending
    );
    assert_eq!(layout(&a), before);
    assert_ne!(std::fs::read_to_string(&path).unwrap(), first);
}

#[test]
fn a_damaged_or_foreign_report_never_stops_a_pass() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "Office"),
        Device::new(folder.path(), "Laptop"),
    );
    seed(&a);
    a.run();
    b.run();
    let path = report_file(&a);
    let good = std::fs::read_to_string(&path).unwrap();
    let reports = path.parent().unwrap();
    std::fs::write(reports.join("Office (conflicted copy).json"), &good).unwrap();
    std::fs::write(reports.join("someone-else.json"), &good).unwrap();
    for damaged in [
        "",
        "{\"deviceId\":",
        &good.replace("Office", &"x".repeat(200)),
    ] {
        std::fs::write(&path, damaged).unwrap();
        let status = b.run();
        assert_eq!(other(&status).device_name, "Office");
        assert!(status.pending.is_empty(), "{:?}", status.pending);
    }
    // Neither is a folder that can't hold reports.
    std::fs::remove_dir_all(reports).unwrap();
    std::fs::write(reports, "not a folder").unwrap();
    a.sql("UPDATE sessions SET title='Still syncs'");
    assert_eq!(a.run().published, 1);
    assert_eq!(b.run().received, 1);
}

#[test]
fn a_library_from_before_reports_learns_who_wrote_its_revisions() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "Office");
    seed(&a);
    a.run();
    let bodies: Vec<(String, String)> = {
        let connection = a.store.connection().unwrap();
        let mut statement = connection
            .prepare("SELECT id,body_json FROM sync_versions")
            .unwrap();
        let rows = statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let temp = tempfile::tempdir().unwrap();
    {
        let old = crate::workbench::store::historical_test_database(temp.path(), 45);
        for (id, body) in &bodies {
            old.execute("INSERT INTO sync_versions(id,kind,entity_id,body_json,published) VALUES(?1,'sessions','chat',?2,1)", params![id, body]).unwrap();
        }
    }
    let upgraded = Store::open_at(temp.path()).unwrap();
    let writer: String = upgraded
        .connection()
        .unwrap()
        .query_row("SELECT DISTINCT device_id FROM sync_versions", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        writer,
        config(&a.store.connection().unwrap())
            .unwrap()
            .unwrap()
            .device_id
    );
}

#[test]
fn a_replaced_computer_can_be_forgotten_until_it_syncs_again() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "Office"),
        Device::new(folder.path(), "Old laptop"),
    );
    seed(&a);
    let layout = json!({"pipeline.workspace.workspaceId":"project"});
    cycle(&b.store, layout, None).unwrap();
    let status = a.run();
    let old = other(&status).device_id.clone();
    let layouts = |status: &Status| status.devices.iter().any(|d| d.device_id == old);
    assert!(layouts(&status));

    assert!(forget_computer(&b.store, &old).is_err());
    let status = forget_computer(&a.store, &old).unwrap();
    assert!(status.computers.is_empty() && !layouts(&status));
    let status = a.run();
    assert!(status.computers.is_empty() && !layouts(&status));
    assert_eq!(status.conflict_count + status.pending.len(), 0);
    b.run();
    assert_eq!(other(&a.run()).device_name, "Old laptop");
}
