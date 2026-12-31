//! Model download ownership, recovery and shared cache tests.

use super::super::download::tests::host;
use super::super::engine::tests::Bench;
use super::super::hub::tests::SITE_FOR_TEST;
use super::*;
use crate::local_models::server::tests::serve;
use serde_json::json;
use std::time::Duration;

fn version(label: &str, body: &[u8]) -> Version {
    let piece = Piece {
        name: format!("Q/Toy-{label}.gguf"),
        bytes: body.len() as u64,
        sha256: crate::sha256::hex(body),
    };
    Version {
        label: label.into(),
        bytes: piece.bytes,
        pieces: vec![piece],
        images: false,
        quality: hub::versions::Quality::Good,
    }
}

async fn settled(wanted: State) -> Shown {
    for _ in 0..400 {
        let list = list().unwrap();
        if list.iter().any(|one| one.item.state == wanted) && lock(&RUNNING).is_none() {
            return list
                .into_iter()
                .find(|one| one.item.state == wanted)
                .unwrap();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never {wanted:?}: {:?}", list());
}

#[tokio::test]
async fn a_download_lands_in_the_shared_folder_and_only_pipelines_own_are_removed() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let body = b"a small model".to_vec();
    let (url, _) = host(body.clone(), None);
    let site = url.trim_end_matches("/model.gguf").to_owned();
    // The queue's own task needs the stand-in's address too.
    let revision = "a".repeat(40);
    let one = version("Q4_K_M", &body);
    let folder = home(&shared().unwrap(), "pub/Toy-GGUF");
    let item = SITE_FOR_TEST
        .scope(site, async {
            let item = Item {
                model: "pub/Toy-GGUF".into(),
                label: one.label.clone(),
                revision: revision.clone(),
                pieces: one.pieces.clone(),
                state: State::Downloading,
                problem: None,
                update: false,
                job: new_job(),
                owned: Default::default(),
            };
            items(|list| list.push(item.clone())).unwrap();
            let result = download(&item, &Handle::default()).await;
            finish(&item, result).unwrap();
            item
        })
        .await;
    let shown = settled(State::Done).await;
    assert_eq!((shown.bytes, shown.received), (13, 13));
    let link = folder
        .join("snapshots")
        .join(&revision)
        .join("Q/Toy-Q4_K_M.gguf");
    assert_eq!(std::fs::read(&link).unwrap(), body);
    assert_eq!(
        std::fs::read_to_string(folder.join("refs/main")).unwrap(),
        revision
    );
    // Another program's version of the model links to the same file.
    let theirs = folder.join("snapshots").join("b".repeat(40));
    std::fs::create_dir_all(&theirs).unwrap();
    let blob = folder.join("blobs").join(&item.pieces[0].sha256);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&blob, theirs.join("Toy.gguf")).unwrap();
    remove("pub/Toy-GGUF", "Q4_K_M").unwrap();
    assert!(!link.exists());
    if cfg!(unix) {
        assert!(theirs.join("Toy.gguf").exists() && blob.exists());
    }
    assert!(remove("pub/Toy-GGUF", "Q4_K_M").is_err());
    assert!(list().unwrap().is_empty());
}

#[tokio::test]
async fn an_unfinished_download_is_paused_after_a_restart_and_failures_are_kept() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    // No stand-in answers here, so the queue's download fails.
    add(
        "pub/Toy-GGUF",
        &"a".repeat(40),
        &version("Q4_K_M", b"model"),
    )
    .unwrap();
    let failed = settled(State::Failed).await;
    assert!(failed.item.problem.is_some());
    items(|list| list[0].state = State::Downloading).unwrap();
    assert_eq!(list().unwrap()[0].item.state, State::Paused);
    remove("pub/Toy-GGUF", "Q4_K_M").unwrap();
}

fn toy(state: State, revision: &str) -> Item {
    let v = version("Q4", b"old");
    Item {
        model: "pub/Toy".into(),
        label: v.label,
        revision: revision.into(),
        pieces: v.pieces,
        state,
        problem: None,
        update: false,
        job: new_job(),
        owned: Default::default(),
    }
}

#[tokio::test]
async fn cancel_keeps_installed_revision_and_ignores_late_clicks() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let a = toy(State::Done, "a");
    let folder = home(&shared().unwrap(), &a.model);
    let piece = &a.pieces[0];
    let blob = folder.join("blobs").join(&piece.sha256);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"old").unwrap();
    place(&folder, &a.revision, piece, &blob).unwrap();
    let b = toy(State::Waiting, "b");
    items(|v| *v = vec![a.clone(), b.clone()]).unwrap();
    let installed = installed_paths(root.path());
    assert_eq!(installed.len(), 1);
    assert!(installed.contains(
        &home(root.path(), &a.model)
            .join("snapshots/a")
            .join(&a.pieces[0].name)
    ));
    remove_job(&b.job, false).unwrap();
    assert!(remove_job(&a.job, false).is_err());
    assert_eq!(items(|v| v.clone()).unwrap(), vec![a.clone()]);
    for state in [State::Paused, State::Downloading] {
        let b = toy(state, "b");
        items(|v| v.push(b.clone())).unwrap();
        *lock(&RUNNING) = Some(Running {
            lease: own_queue().unwrap(),
            job: b.job.clone(),
            before: 0,
            cancelled: false,
            handle: Handle::default(),
        });
        remove_job(&b.job, false).unwrap();
        assert!(list().unwrap()[1].cancelling);
        complete_worker(&b, Ok(())).unwrap();
        assert_eq!(items(|v| v.clone()).unwrap(), vec![a.clone()]);
    }
}
#[tokio::test]
async fn cancel_and_removal_leave_reused_cache_paths_intact() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let item = toy(State::Waiting, "a");
    let folder = home(&shared().unwrap(), &item.model);
    let piece = &item.pieces[0];
    let blob = folder.join("blobs").join(&piece.sha256);
    let link = folder.join("snapshots/a").join(&piece.name);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"old").unwrap();
    place(&folder, "a", piece, &blob).unwrap();
    for installed in [false, true] {
        items(|v| *v = vec![item.clone()]).unwrap();
        if installed {
            items(|v| v[0].state = State::Downloading).unwrap();
            let result = download(&item, &Handle::default()).await;
            assert!(result.is_ok());
            finish(&item, result).unwrap();
        }
        remove_job(&item.job, installed).unwrap();
        assert_eq!(std::fs::read(&link).unwrap(), b"old");
        assert!(blob.is_file());
    }
}
#[tokio::test]
async fn stopped_worker_cannot_undo_a_newer_resume() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let item = toy(State::Downloading, "a");
    items(|v| *v = vec![item.clone()]).unwrap();
    *lock(&RUNNING) = Some(Running {
        lease: own_queue().unwrap(),
        job: item.job.clone(),
        before: 0,
        cancelled: false,
        handle: Handle::default(),
    });
    pause(&item.job).unwrap();
    resume(&item.job).unwrap();
    *lock(&RUNNING) = None;
    finish(&item, Err(STOPPED.into())).unwrap();
    assert_eq!(items(|v| v[0].state).unwrap(), State::Waiting);
}

#[tokio::test]
async fn a_second_writer_is_retained_and_unreadable_records_are_never_replaced() {
    const OTHER: &str = "PIPELINE_TEST_LIBRARY_WRITER";
    let mut other = toy(State::Paused, "other");
    other.job = "second-writer".into();
    other
        .owned
        .insert("other-file".into(), "other-stamp".into());
    if let Some(dir) = std::env::var_os(OTHER) {
        let _child = Bench::set(Some(dir.into()), Vec::new(), None).await;
        assert!(own_queue().is_err());
        items(|v| v.push(other)).unwrap();
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let first = toy(State::Paused, "first");
    items(|v| v.push(first)).unwrap();
    let queue_owner = own_queue().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(crate::test_home::test_name(
            module_path!(),
            "a_second_writer_is_retained_and_unreadable_records_are_never_replaced",
        ))
        .env(OTHER, root.path())
        .status()
        .unwrap();
    assert!(status.success());
    drop(queue_owner);
    let path = record().unwrap();
    items(|v| v[0].update = true).unwrap();
    let rows: Vec<Item> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(rows[0].update);
    assert_eq!(rows[1], other);
    std::fs::write(&path, "[").unwrap();
    assert!(items(|v| v.clear()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"[");
}

#[tokio::test]
async fn another_owner_prevents_a_live_download_being_paused_or_removed() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let other = own_queue().unwrap();
    let job = toy(State::Downloading, "live");
    items(|v| v.push(job.clone())).unwrap();
    assert_eq!(list().unwrap()[0].item.state, State::Downloading);
    assert!(remove_job(&job.job, false).is_err());
    assert!(resume(&job.job).is_err());
    drop(other);
    assert_eq!(list().unwrap()[0].item.state, State::Paused);
}

#[tokio::test]
async fn reinstall_repairs_a_missing_link_and_refuses_to_report_missing_blobs_ready() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let item = toy(State::Done, &"a".repeat(40));
    let version = version("Q4", b"old");
    let folder = home(&shared().unwrap(), &item.model);
    let piece = &item.pieces[0];
    let blob = folder.join("blobs").join(&piece.sha256);
    let link = folder
        .join("snapshots")
        .join(&item.revision)
        .join(&piece.name);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"old").unwrap();
    items(|v| v.push(item.clone())).unwrap();
    add(&item.model, &item.revision, &version).unwrap();
    let repaired = settled(State::Done).await;
    assert_eq!(repaired.item.job, item.job);
    assert_eq!(std::fs::read(&link).unwrap(), b"old");
    assert!(!repaired
        .item
        .owned
        .contains_key(blob.to_string_lossy().as_ref()));
    add(&item.model, &item.revision, &version).unwrap();
    assert!(lock(&RUNNING).is_none());
    std::fs::remove_file(&blob).unwrap();
    assert_eq!(list().unwrap()[0].item.state, State::Failed);
    add(&item.model, &item.revision, &version).unwrap();
    // No mock publisher is active, so this must try the missing file and fail.
    assert!(settled(State::Failed).await.item.problem.is_some());
}

#[test]
fn an_update_is_a_change_in_the_files_themselves() {
    let (old, new) = (version("Q4_K_M", b"old"), version("Q4_K_M", b"new"));
    assert!(changed(&old.pieces, &new.pieces));
    assert!(!changed(&old.pieces, &old.pieces));
}

#[tokio::test]
async fn legacy_job_identity_survives_reloads_without_creating_a_shared_cache() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let mut legacy = serde_json::to_value(toy(State::Paused, "old")).unwrap();
    legacy.as_object_mut().unwrap().remove("job");
    let path = record().unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_vec(&[legacy]).unwrap()).unwrap();
    let job = list().unwrap().remove(0).item.job;
    assert!(!job.is_empty());
    assert_eq!(list().unwrap()[0].item.job, job);
    assert!(!shared_root().unwrap().exists());
}

#[tokio::test]
async fn a_live_download_cannot_mask_another_models_missing_shard() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let mut item = toy(State::Done, "a");
    let folder = home(&shared().unwrap(), &item.model);
    let piece = &item.pieces[0];
    let blob = folder.join("blobs").join(&piece.sha256);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"old").unwrap();
    place(&folder, &item.revision, piece, &blob).unwrap();
    item.pieces.extend(version("second", b"missing").pieces);
    let mut live = toy(State::Downloading, "b");
    live.model = "pub/Else".into();
    items(|list| list.extend([item.clone(), live])).unwrap();
    let other = own_queue().unwrap();
    let rows = list().unwrap();
    assert_eq!(rows[0].item.state, State::Failed);
    assert_eq!(rows[1].item.state, State::Downloading);
    drop(other);
    let new = version("Q4", b"updated");
    assert!(add(&item.model, "another", &new)
        .unwrap_err()
        .contains("revision"));
    assert_eq!(list().unwrap()[0].item.job, item.job);
}

/// A version of `pub/X-GGUF` with one file.
fn file_version(label: &str, name: &str, body: &[u8]) -> Version {
    let mut version = version(label, body);
    version.pieces[0].name = name.into();
    version
}

/// Puts a version in the shared folder and the library, as a download does.
fn installed_item(version: &Version, revision: &str, body: &[u8]) -> Item {
    let item = Item {
        model: "pub/X-GGUF".into(),
        label: version.label.clone(),
        pieces: version.pieces.clone(),
        ..toy(State::Done, revision)
    };
    let folder = home(&shared().unwrap(), &item.model);
    let piece = &item.pieces[0];
    let blob = folder.join("blobs").join(&piece.sha256);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, body).unwrap();
    place(&folder, revision, piece, &blob).unwrap();
    items(|list| list.push(item.clone())).unwrap();
    item
}

#[tokio::test]
async fn a_version_is_known_by_its_file_when_labels_were_shared() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let revision = "a".repeat(40);
    // Recorded when both files were called BF16.
    let small = file_version("BF16", "X-bf16-q4_k.gguf", b"small");
    let first = installed_item(&small, &revision, b"small");
    let offered = [
        file_version("X-bf16-q4_k", "X-bf16-q4_k.gguf", b"newer"),
        file_version("X-bf16", "X-bf16.gguf", b"whole"),
    ];
    let named = |label| version_named(&offered, "pub/X-GGUF", label).map(Version::file);
    assert_eq!(named("X-bf16").as_deref(), Some("X-bf16"));
    assert_eq!(named("BF16").as_deref(), Some("X-bf16-q4_k"));
    assert_eq!(named("Q8_0"), None);
    // The other file is a download of its own. Nothing answers for the
    // website here, so it fails, but it was the one asked for.
    add("pub/X-GGUF", &revision, &offered[1]).unwrap();
    let asked = settled(State::Failed).await.item;
    assert_eq!(asked.pieces[0].name, "X-bf16.gguf");
    assert_eq!(items(|list| list[0].clone()).unwrap(), first);
    // A newer copy of the first replaces it, and nothing else.
    let newer = Item {
        label: "X-bf16-q4_k".into(),
        pieces: offered[0].pieces.clone(),
        ..toy(State::Downloading, "b")
    };
    let newer = Item {
        model: "pub/X-GGUF".into(),
        ..newer
    };
    items(|list| list.push(newer.clone())).unwrap();
    finish(&newer, Ok(())).unwrap();
    let left = items(|list| list.iter().map(|item| item.job.clone()).collect::<Vec<_>>());
    assert_eq!(left.unwrap(), [asked.job, newer.job]);
}

#[tokio::test]
async fn the_chosen_one_of_two_versions_with_one_tag_is_queued() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let (url, _) = serve(|_, _| {
        let file = |name: &str, size: u64, mark: &str| json!({"rfilename":name,"size":size,"lfs":{"sha256":mark.repeat(64)}});
        let answer = json!({"id":"pub/X-GGUF","sha":"a".repeat(40),"gated":false,
            "siblings":[file("a/m-f16.gguf", 5, "a"), file("b/m-f16.gguf", 9, "b")]});
        (200, "application/json", answer.to_string())
    });
    let site = url.trim_end_matches("/v1").to_owned();
    let download = |label: &str| {
        let label = label.to_owned();
        let asked = crate::local_models::commands::local_model_download("pub/X-GGUF".into(), label);
        SITE_FOR_TEST.scope(site.clone(), asked)
    };
    download("b/m-f16").await.unwrap();
    let asked = settled(State::Failed).await.item;
    assert_eq!(asked.pieces[0].name, "b/m-f16.gguf");
    // Models are listed by file name, so the other one would never be seen.
    let refused = download("a/m-f16").await.unwrap_err();
    assert!(refused.contains("Remove b/m-f16 first"), "{refused}");
    assert_eq!(list().unwrap().len(), 1);
    remove("pub/X-GGUF", "b/m-f16").unwrap();
    download("a/m-f16").await.unwrap();
    let asked = settled(State::Failed).await.item;
    assert_eq!(asked.pieces[0].name, "a/m-f16.gguf");
}

#[tokio::test]
async fn a_model_in_several_files_needs_room_for_all_of_them_at_the_start() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let body = b"the first part".to_vec();
    let (url, asked) = host(body.clone(), None);
    let site = url.trim_end_matches("/model.gguf").to_owned();
    let mut item = toy(State::Downloading, "a");
    item.pieces = version("one", &body).pieces;
    // No disk has room for the second part.
    let mut second = version("two", b"the second part").pieces.remove(0);
    second.bytes = 1_000_000_000_000_000_000;
    item.pieces.push(second);
    let refused = SITE_FOR_TEST
        .scope(site.clone(), download(&item, &Handle::default()))
        .await
        .unwrap_err();
    assert!(
        refused.contains("This needs 1000000005.0 GB of free disk space"),
        "{refused}"
    );
    assert!(asked.lock().unwrap().is_empty(), "a part was downloaded");
    // Parts that are here already need no more room.
    let folder = home(&shared().unwrap(), &item.model);
    let whole = missing(&folder, &item);
    let part = partial(&stage(
        &folder.join("blobs").join(&item.pieces[0].sha256),
        &item,
    ));
    std::fs::create_dir_all(part.parent().unwrap()).unwrap();
    std::fs::write(&part, &body[..4]).unwrap();
    assert_eq!(missing(&folder, &item), whole - 4);
    std::fs::write(folder.join("blobs").join(&item.pieces[0].sha256), &body).unwrap();
    assert_eq!(missing(&folder, &item), item.pieces[1].bytes);
}

#[tokio::test]
async fn a_finished_file_is_counted_once_while_the_next_one_is_checked() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let body = b"a large first file".to_vec();
    let (url, _) = host(body.clone(), None);
    let site = url.trim_end_matches("/model.gguf").to_owned();
    let mut item = toy(State::Downloading, "a");
    item.pieces = version("one", &body).pieces;
    item.pieces.extend(version("two", b"small").pieces);
    let blobs = home(&shared().unwrap(), &item.model).join("blobs");
    std::fs::create_dir_all(&blobs).unwrap();
    // The second file is here already, so nothing of it is received.
    std::fs::write(blobs.join(&item.pieces[1].sha256), b"small").unwrap();
    items(|list| list.push(item.clone())).unwrap();
    let handle = Handle::default();
    *lock(&RUNNING) = Some(Running {
        lease: own_queue().unwrap(),
        job: item.job.clone(),
        before: 0,
        cancelled: false,
        handle: handle.clone(),
    });
    SITE_FOR_TEST
        .scope(site, download(&item, &handle))
        .await
        .unwrap();
    let shown = list().unwrap().remove(0);
    *lock(&RUNNING) = None;
    assert_eq!((shown.received, shown.bytes), (18, 23));
}

#[tokio::test]
async fn a_model_that_cannot_be_checked_does_not_hide_other_updates() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let (url, asked) = serve(|path, _| {
        if path.starts_with("/api/models/pub/Busy") {
            return (429, "application/json", "{}".into());
        }
        if !path.starts_with("/api/models/pub/Toy") {
            return (404, "application/json", "{}".into());
        }
        let file = json!({"rfilename":"Q/Toy-Q4.gguf","size":3,"lfs":{"sha256":"c".repeat(64)}});
        let answer = json!({"id":"pub/Toy","sha":"b".repeat(40),"gated":false,"siblings":[file]});
        (200, "application/json", answer.to_string())
    });
    let site = url.trim_end_matches("/v1").to_owned();
    let of = |model: &str| Item {
        model: model.into(),
        ..toy(State::Done, "a")
    };
    items(|list| *list = vec![of("pub/Gone"), of("pub/Toy")]).unwrap();
    let said = SITE_FOR_TEST
        .scope(site.clone(), look_for_updates())
        .await
        .unwrap_err();
    assert_eq!(
        said,
        "Couldn’t check pub/Gone. Hugging Face has no model at that address."
    );
    let updates = items(|list| list.iter().map(|item| item.update).collect::<Vec<_>>());
    assert_eq!(updates.unwrap(), [false, true]);
    // An answer about the website holds for every model after it too.
    items(|list| *list = vec![of("pub/Busy"), of("pub/Toy")]).unwrap();
    let before = asked.lock().unwrap().len();
    let said = SITE_FOR_TEST
        .scope(site, look_for_updates())
        .await
        .unwrap_err();
    assert_eq!(said, hub::TOO_MANY);
    assert_eq!(asked.lock().unwrap().len(), before + 1);
}
