//! One pass of the Dropbox sync: takes in what other computers wrote, then writes
//! what changed here.
use super::history::{
    self, baseline_value, pending_push, set_baseline, Baseline, LAYOUT, MAX_PENDING,
};
use super::protocol::{self, value_hash, Entity, Meta, Version, NULL_HASH};
use super::{
    active, blobs, err, locks, merge, records, transport, Config, Status, Store, WorkbenchError,
    WorkbenchResult,
};
use crate::workbench::project::{agent_locks, folders};
use rusqlite::{Connection, TransactionBehavior};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolveRequest {
    pub kind: String,
    pub entity_id: String,
    pub expected_heads: Vec<String>,
    /// None chooses the current local data; a hash chooses that reviewed version.
    pub version_id: Option<String>,
}

/// A device republishes a changing layout at most this often. Layouts are
/// per-device preferences; every revision of one would otherwise be kept.
const LAYOUT_INTERVAL_MINUTES: i64 = 5;

fn layout_due(connection: &Connection, before: Option<&Baseline>) -> WorkbenchResult<bool> {
    let Some(head) = before.and_then(|b| b.heads.first()) else {
        return Ok(true);
    };
    let Some(version) = history::load(connection, std::slice::from_ref(head))?.remove(head) else {
        return Ok(true);
    };
    Ok(
        chrono::DateTime::parse_from_rfc3339(&version.created_at).map_or(true, |at| {
            chrono::Utc::now().signed_duration_since(at)
                >= chrono::Duration::minutes(LAYOUT_INTERVAL_MINUTES)
        }),
    )
}

/// Records whose current revisions differ from where this device last synced.
struct Work {
    key: Entity,
    heads: Vec<String>,
    /// What competing revisions were edited from, when still known.
    bases: Option<Vec<String>>,
    removed: bool,
}

/// Admission applies to one complete merge, including all of its bases. The
/// previous record's bodies are dropped before the next record loads. A
/// single exceptionally wide conflict still admits individual manual choices.
const MERGE_BYTES: usize = 64 * 1024 * 1024;

struct Bodies {
    heads: Vec<Version>,
    bases: Option<Vec<Version>>,
}

impl Work {
    fn load(&self, connection: &Connection, mut left: usize) -> WorkbenchResult<Option<Bodies>> {
        let mut statement = connection
            .prepare(
                "SELECT length(CAST(body_json AS BLOB)),body_json FROM sync_versions WHERE id=?1",
            )
            .map_err(err)?;
        let mut heads = Vec::new();
        let mut bases = Vec::new();
        for (ids, loaded) in [
            (self.heads.as_slice(), &mut heads),
            (self.bases.as_deref().unwrap_or_default(), &mut bases),
        ] {
            for id in ids {
                let mut rows = statement.query([id]).map_err(err)?;
                let row = rows.next().map_err(err)?.ok_or_else(|| {
                    WorkbenchError::conflict("A sync revision changed. Sync again.")
                })?;
                let size: i64 = row.get(0).map_err(err)?;
                let Some(remaining) = left.checked_sub(size as usize) else {
                    return Ok(None);
                };
                left = remaining;
                let json = row.get_ref(1).map_err(err)?.as_str().map_err(err)?;
                loaded.push(serde_json::from_str::<Version>(json).map_err(err)?);
            }
        }
        Ok(Some(Bodies {
            heads,
            bases: self.bases.as_ref().map(|_| bases),
        }))
    }
}

struct Applied {
    received: usize,
    pending: Vec<String>,
    changed_papers: Vec<String>,
}

fn apply_incoming(
    store: &Store,
    connection: &Connection,
    root: &Path,
    work: &[Work],
    local: &BTreeMap<Entity, String>,
    waiting_papers: &BTreeSet<String>,
) -> WorkbenchResult<Applied> {
    let mut applied = Applied {
        received: 0,
        pending: Vec::new(),
        changed_papers: Vec::new(),
    };
    for record in work {
        let key = &record.key;
        let (kind, id) = key;
        let Some(Bodies { heads, bases }) = record.load(connection, MERGE_BYTES)? else {
            pending_push(
                &mut applied.pending,
                format!(
                    "{} has too many large changes to combine automatically. Review its versions.",
                    records::title(kind, &Value::Null, id)
                ),
            );
            continue;
        };
        if kind == "papers" && waiting_papers.contains(id) {
            let title = records::title(kind, &heads[0].value, id);
            pending_push(&mut applied.pending, format!("{title}: waiting for the document's complete revision and contents from Dropbox"));
            continue;
        }
        let merged;
        let head = match heads.as_slice() {
            [head] => head,
            _ => {
                let combined = merge::combine(kind, &heads, bases.as_deref())
                    .and_then(|value| Version::merge(&heads, value).ok());
                let Some(version) = combined else {
                    continue; // A conflict waits for review.
                };
                merged = version;
                history::insert(connection, &merged, false)?;
                &merged
            }
        };
        let value = &head.value;
        let local_hash = local.get(key).unwrap_or(&*NULL_HASH);
        if value_hash(&records::normalize(kind, value)) == *local_hash {
            set_baseline(connection, kind, id, value, std::slice::from_ref(&head.id))?;
            continue;
        }
        if value.is_null() {
            continue; // A remote deletion is a visible review item.
        }
        connection
            .execute_batch("SAVEPOINT incoming_sync_record")
            .map_err(err)?;
        match records::apply(store, connection, root, kind, value, &head.created_at) {
            Ok(held) => {
                // What this computer holds is the sync point, so an unchanged
                // record is neither applied again nor sent back.
                let held = held.as_ref().unwrap_or(value);
                set_baseline(connection, kind, id, held, std::slice::from_ref(&head.id))?;
                connection
                    .execute_batch("RELEASE incoming_sync_record")
                    .map_err(err)?;
                if kind == "papers" {
                    applied.changed_papers.push(id.clone());
                }
                applied.received += 1;
            }
            Err(error) => {
                connection
                    .execute_batch("ROLLBACK TO incoming_sync_record; RELEASE incoming_sync_record")
                    .map_err(err)?;
                pending_push(
                    &mut applied.pending,
                    format!("{}: {}", records::title(kind, value, id), error.message),
                );
            }
        }
    }
    Ok(applied)
}

/// Uses the folder's current spelling, so a case-only rename keeps syncing.
fn library_root(connection: &Connection, config: &mut Config) -> WorkbenchResult<PathBuf> {
    let root = super::identity::verified_root(connection, Path::new(&config.folder))?;
    let spelled = root.to_string_lossy().into_owned();
    if spelled != config.folder {
        connection
            .execute(
                "UPDATE sync_config SET folder=?1 WHERE singleton=1",
                [&spelled],
            )
            .map_err(err)?;
        config.folder = spelled;
    }
    Ok(root)
}

/// What one pass brings in, gathered while Pipeline stays usable: `receive`,
/// `read`, then `copy_files` until nothing is left to copy. It changes no
/// record.
pub struct Incoming {
    root: PathBuf,
    known: BTreeSet<String>,
    delivery: transport::Delivery,
    locks: Vec<agent_locks::Rule>,
    /// Stored heads are referenced by ID. New deliveries are borrowed by
    /// index, so neither work list owns a second copy of the payload.
    copies: Vec<String>,
    delivered_copies: Vec<usize>,
    missing: std::collections::HashSet<String>,
    library: Option<String>,
}

/// How long one call of `copy_files` holds back work that needs the whole
/// database, such as running code, unless one file takes longer.
const COPY_TURN: std::time::Duration = std::time::Duration::from_secs(1);

/// Finds the folder, and what of it this computer already has.
pub fn receive(store: &Store) -> WorkbenchResult<Incoming> {
    let connection = store.connection()?;
    let config = active(&connection)?;
    let root = super::identity::verified_root(&connection, Path::new(&config.folder))?;
    let (known, missing) = history::inventory(&connection)?;
    Ok(Incoming {
        root,
        known,
        missing,
        library: super::identity::bound(&connection)?,
        delivered_copies: Vec::new(),
        delivery: transport::Delivery::default(),
        locks: Vec::new(),
        copies: history::unapplied(&connection, &records::kinds_with_files())?,
    })
}
impl Incoming {
    /// Reads what the other computers sent. It uses the folder alone, so the
    /// caller holds nothing meanwhile.
    pub fn read(mut self) -> WorkbenchResult<Self> {
        self.delivery = transport::read_versions(&self.root, &self.known, &mut self.missing)?;
        self.locks = locks::read(&self.root);
        self.delivered_copies = records::with_files(&self.delivery.versions);
        Ok(self)
    }
    pub fn copying(&self) -> bool {
        !self.copies.is_empty() || !self.delivered_copies.is_empty()
    }
}
/// Copies the next files into private storage.
pub fn copy_files(store: &Store, mut incoming: Incoming) -> WorkbenchResult<Incoming> {
    let connection = store.connection()?;
    let started = std::time::Instant::now();
    while incoming.copying() {
        if let Some(index) = incoming.delivered_copies.pop() {
            records::import_files(
                store,
                &connection,
                &incoming.root,
                &incoming.delivery.versions[index],
            )?;
        } else if let Some(id) = incoming.copies.pop() {
            if let Some(version) =
                history::load(&connection, std::slice::from_ref(&id))?.remove(&id)
            {
                records::import_files(store, &connection, &incoming.root, &version)?;
            }
        }
        if started.elapsed() >= COPY_TURN {
            break;
        }
    }
    Ok(incoming)
}

/// Another computer took these folders out of their projects, and they are
/// still in use here. Copies nobody changed are given back first, on the
/// store's own connection, so that `records::apply` can let the folder go.
fn settle_removed_folders(
    store: &Store,
    connection: &Connection,
    delivered: &[Version],
) -> WorkbenchResult<()> {
    let ids = |sql: &str, id: &str| -> WorkbenchResult<Vec<String>> {
        let mut statement = connection.prepare(sql).map_err(err)?;
        let rows = statement
            .query_map([id], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err);
        rows
    };
    let used = ids(
        "SELECT id FROM workspaces WHERE parent_id IS NOT NULL AND archived_at IS NULL AND id<>?1",
        "",
    )?;
    for folder in used {
        let stored = ids(
            "SELECT id FROM sync_versions WHERE kind='workspaces' AND entity_id=?1",
            &folder,
        )?;
        let mut superseded = BTreeSet::new();
        let mut removals = Vec::new();
        let mut remember = |version: &Version| {
            superseded.extend(version.parents.iter().cloned());
            if records::removed_folder(&version.kind, &version.value) {
                removals.push(version.id.clone());
            }
        };
        for id in stored {
            if let Some(version) = history::load(connection, std::slice::from_ref(&id))?.remove(&id)
            {
                remember(&version);
            }
        }
        for version in delivered
            .iter()
            .filter(|v| v.kind == "workspaces" && v.entity_id == folder)
        {
            remember(version);
        }
        if removals.iter().any(|id| !superseded.contains(id)) {
            // One that fails stays, and `records::apply` reports the folder.
            let _ = folders::give_back_unchanged(store, &folder);
        }
    }
    Ok(())
}

/// Combines what arrived with this computer's changes, in one transaction. The
/// caller holds the database and every conversation meanwhile, so it reads and
/// writes no file in Dropbox: `Incoming` comes before it and `outbox::publish`
/// after. Without a `layout`, as when Pipeline quits, the one last sent stands.
pub fn pass(
    store: &Store,
    incoming: Incoming,
    layout: Option<Value>,
    resolution: Option<ResolveRequest>,
) -> WorkbenchResult<Status> {
    let Incoming {
        root: received_from,
        missing,
        library,
        known,
        delivery,
        locks,
        ..
    } = incoming;
    let timing = crate::workbench::timing::Timing::start();
    let mut connection = store.connection()?;
    let mut config = active(&connection)?;
    let root = library_root(&connection, &mut config)?;
    if root != received_from || super::identity::bound(&connection)? != library {
        return Err(WorkbenchError::conflict(
            "The Dropbox folder changed. Sync again to read it.",
        ));
    }
    let mut pending = Vec::new();
    // Routine catching up during a large sync, reported apart from problems.
    let mut progress = Vec::new();
    for message in &delivery.rejected {
        pending_push(&mut pending, message.clone());
    }
    if delivery.deferred > 0 {
        pending_push(
            &mut progress,
            format!(
                "{} more revisions will be read from Dropbox in the next sync.",
                delivery.deferred
            ),
        );
    }
    settle_removed_folders(store, &connection, &delivery.versions)?;
    // Stored files are copied before the pass (see `sync::export_files`): a
    // record whose files aren't copied yet waits for the next pass, or reports
    // why copying them failed.
    let mut exporter = blobs::Exporter::remembered_only(store, &root)?;
    timing.mark("sync_export");
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(err)?;
    timing.mark("sync_immediate");
    // A copy of a forgotten revision, such as Dropbox's conflicted copy of
    // its file, stays forgotten.
    for v in delivery.versions.iter().filter(|v| !known.contains(&v.id)) {
        history::insert(&tx, v, true)?;
    }
    super::outbox::queue_missing(&tx, &missing)?;
    drop(delivery);
    let previous = history::baselines(&tx, true)?;
    let synced = previous
        .iter()
        .map(|(key, b)| (key.clone(), b.hash.clone()))
        .collect();
    timing.mark("sync_capture_start");
    let mut captured = records::capture(&mut exporter, &tx, &synced)?;
    timing.mark("sync_capture_end");
    timing.count("captured", captured.hashes.len());
    timing.count("changed", captured.changed.len());
    timing.count("skipped", captured.skipped.len());
    timing.count("deferred", captured.deferred);
    timing.count("waiting", captured.waiting);
    for ((kind, id), reason) in &captured.skipped {
        if !reason.is_empty() {
            let title = records::described(&tx, kind, &Value::Null, id)?;
            pending_push(&mut pending, format!("{title} was not synced: {reason}"));
        }
    }
    if captured.deferred > 0 {
        pending_push(
            &mut progress,
            format!(
                "{} changed records will be sent in the next sync.",
                captured.deferred
            ),
        );
    }
    if captured.waiting > 0 {
        pending_push(
            &mut progress,
            format!(
                "{} records will sync once their files are copied to Dropbox.",
                captured.waiting
            ),
        );
    }
    let own_layout: Entity = (LAYOUT.into(), config.device_id.clone());
    let before = previous.get(&own_layout);
    match layout.map(|layout| records::validate_layout(&layout).map(|()| layout)) {
        None => {
            captured.skipped.insert(own_layout.clone(), String::new());
        }
        Some(Ok(layout)) => {
            let hash = value_hash(&layout);
            if before.is_some_and(|b| b.hash != hash) && !layout_due(&tx, before)? {
                captured.skipped.insert(own_layout.clone(), String::new());
            } else {
                if before.is_none_or(|b| b.hash != hash) {
                    captured.changed.insert(own_layout.clone(), layout);
                }
                captured.hashes.insert(own_layout.clone(), hash);
            }
        }
        // Preferences never hold back research records.
        Some(Err(_)) => {
            pending_push(
                &mut pending,
                "This computer's window layout is too large to sync. Your research still syncs."
                    .into(),
            );
            captured.skipped.insert(own_layout.clone(), String::new());
        }
    }
    let keys = captured
        .hashes
        .keys()
        .chain(previous.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    // Capture local changes before considering incoming heads. A concurrent edit
    // becomes a sibling revision, never a last-writer-wins overwrite.
    for key in keys {
        let (kind, id) = &key;
        if (kind == LAYOUT && id != &config.device_id) || captured.skipped.contains_key(&key) {
            continue;
        }
        let before = previous.get(&key);
        let hash = captured.hashes.get(&key).unwrap_or(&*NULL_HASH);
        if before.map_or(*hash == *NULL_HASH, |b| b.hash == *hash) {
            continue;
        }
        let value = captured.changed.remove(&key).unwrap_or(Value::Null);
        if let Some(before) = before {
            // A paper last synced by Pipeline 1.7.0 has no type fields yet.
            if value_hash(&records::normalize(kind, &baseline_value(&tx, &key)?)) == *hash
                && !value.is_null()
            {
                set_baseline(&tx, kind, id, &value, &before.heads)?;
                continue;
            }
        }
        // Layouts carry no history: each is a fresh revision replacing the last.
        let parents = match before {
            Some(before) if kind != LAYOUT => before.heads.clone(),
            _ => Vec::new(),
        };
        let v = Version::new(
            kind,
            id,
            parents,
            value.clone(),
            &config.device_id,
            &config.device_name,
        )?;
        history::insert(&tx, &v, false)?;
        set_baseline(&tx, kind, id, &value, std::slice::from_ref(&v.id))?;
    }
    history::prune_layouts(&tx, &config.device_id)?;
    let mut metas = history::index(&tx, true)?;
    let mut heads = protocol::heads(&metas)?;
    if let Some(choice) = resolution {
        let key = (choice.kind.clone(), choice.entity_id.clone());
        let current = heads.get(&key).ok_or_else(|| {
            WorkbenchError::conflict("This conflict is no longer available. Refresh sync status.")
        })?;
        let mut expected = choice.expected_heads;
        expected.sort();
        let actual = current.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        if expected != actual {
            return Err(WorkbenchError::conflict("This record changed since you reviewed it. Sync and review its latest versions before resolving."));
        }
        let value = if let Some(id) = choice.version_id {
            if !actual.contains(&id) {
                return Err(WorkbenchError::conflict(
                    "Choose one of the reviewed versions.",
                ));
            }
            history::load(&tx, std::slice::from_ref(&id))?
                .remove(&id)
                .ok_or_else(|| WorkbenchError::conflict("Choose one of the reviewed versions."))?
                .value
        } else if let Some(reason) = captured.skipped.get(&key) {
            return Err(WorkbenchError::invalid(format!(
                "This computer's copy can't be synced right now: {reason}"
            )));
        } else if captured.hashes.contains_key(&key) {
            baseline_value(&tx, &key)?
        } else {
            Value::Null
        };
        if value.is_null() {
            return Err(WorkbenchError::invalid("Sync never permanently deletes local research. Keep an existing version, or archive the project/conversation and sync that change."));
        }
        let v = Version::new(
            &choice.kind,
            &choice.entity_id,
            actual,
            value,
            &config.device_id,
            &config.device_name,
        )?;
        history::insert(&tx, &v, false)?;
        metas.push(Meta::from(&v));
        heads.insert(key, vec![Meta::from(&v)]);
        // Keeping a conversation another computer deleted keeps its turns and
        // messages too: their deletions were reviewed with it, as one item.
        if choice.kind == "sessions" {
            for kind in super::transcripts::KINDS {
                for id in super::transcripts::of_session(&tx, kind, &choice.entity_id)? {
                    let child = (kind.to_string(), id);
                    let deleted = match heads.get(&child).map(Vec::as_slice) {
                        Some([head]) if head.deleted() => head.id.clone(),
                        _ => continue,
                    };
                    if !captured.hashes.contains_key(&child) {
                        continue;
                    }
                    let v = Version::new(
                        kind,
                        &child.1,
                        vec![deleted],
                        baseline_value(&tx, &child)?,
                        &config.device_id,
                        &config.device_name,
                    )?;
                    history::insert(&tx, &v, false)?;
                    metas.push(Meta::from(&v));
                    heads.insert(child, vec![Meta::from(&v)]);
                }
            }
        }
    }
    for key in &captured.local {
        if let Some(heads) = heads.get(key) {
            history::settle(&tx, key, heads, previous.get(key))?;
        }
    }
    let current = history::baselines(&tx, true)?;
    // A long history keeps only what this computer still needs. Only records
    // this pass leaves alone are compacted.
    if metas.len() > history::COMPACT_AT {
        history::compact(&tx, &metas, &heads, &current, &known)?;
    }
    let by_id = metas
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect::<HashMap<_, _>>();
    let mut ordered = heads
        .into_iter()
        .filter(|((kind, _), _)| kind != LAYOUT)
        .filter(|(key, heads)| {
            current
                .get(key)
                .is_none_or(|b| b.heads.iter().ne(heads.iter().map(|h| &h.id)))
        })
        .collect::<Vec<_>>();
    ordered.sort_by_key(|((kind, id), _)| (records::rank(kind), id.clone()));
    let mut work = Vec::new();
    for (key, heads) in ordered {
        if captured.skipped.contains_key(&key) {
            continue;
        }
        if heads
            .iter()
            .any(|v| !protocol::complete(&v.id, &by_id, |id| known.contains(id)))
        {
            pending_push(
                &mut pending,
                format!(
                    "Waiting for Dropbox history: {}",
                    records::title(&key.0, &Value::Null, &key.1)
                ),
            );
            continue;
        }
        let ids = heads.iter().map(|h| h.id.clone()).collect::<Vec<_>>();
        let bases = if ids.len() > 1 {
            protocol::common_ancestors(&ids, &by_id)
        } else {
            None
        };
        let mut removed = false;
        if key.0 == "workspaces" {
            // A folder removal follows the record taking its place. Inspect
            // only the fields that decide ordering, not each full payload.
            let mut query = tx.prepare(
                "SELECT json_type(body_json,'$.value.parent_id') IS 'text' AND json_type(body_json,'$.value.archived_at') IS 'text' FROM sync_versions WHERE id=?1"
            ).map_err(err)?;
            for id in &ids {
                if query
                    .query_row([id], |r| r.get::<_, bool>(0))
                    .map_err(err)?
                {
                    removed = true;
                    break;
                }
            }
        }
        work.push(Work {
            key,
            heads: ids,
            bases,
            removed,
        });
    }
    drop(by_id);
    // A removed folder gives its place to another of its name, which may be
    // new here too, so removals come after every other project and folder.
    work.sort_by_key(|work| (records::rank(&work.key.0), work.removed));
    // Foreign keys are checked as each record applies, so a record whose parent
    // is missing waits on its own. A paper whose current revision didn't arrive
    // is held back by rerunning without it, never by failing the whole cycle.
    tx.execute_batch("SAVEPOINT incoming_apply").map_err(err)?;
    let mut waiting_papers = BTreeSet::new();
    let applied = loop {
        let applied = apply_incoming(store, &tx, &root, &work, &captured.hashes, &waiting_papers)?;
        let mut incomplete = Vec::new();
        for paper in &applied.changed_papers {
            let missing: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM papers p WHERE p.id=?1 AND p.current_revision_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM paper_revisions r WHERE r.id=p.current_revision_id AND r.paper_id=p.id))",[paper],|r|r.get(0)).map_err(err)?;
            if missing {
                incomplete.push(paper.clone());
            }
        }
        if incomplete.is_empty() {
            tx.execute_batch("RELEASE incoming_apply").map_err(err)?;
            break applied;
        }
        tx.execute_batch("ROLLBACK TO incoming_apply")
            .map_err(err)?;
        waiting_papers.extend(incomplete);
    };
    for message in applied.pending {
        pending_push(&mut pending, message);
    }
    let locked = agent_locks::adopt(&tx, &locks)?;
    tx.commit().map_err(|error| {
        WorkbenchError::conflict(format!(
            "Sync could not save its changes; nothing was committed. {error}"
        ))
    })?;
    timing.mark("sync_commit");
    let mut status = history::summarize(
        &connection,
        Some(config),
        &history::index(&connection, false)?,
        &history::baselines(&connection, false)?,
    )?;
    timing.mark("sync_summary");
    status.received = applied.received + locked;
    for item in pending {
        if status.pending.len() < MAX_PENDING && !status.pending.contains(&item) {
            status.pending.push(item);
        }
    }
    status.progress = progress;
    Ok(status)
}

/// One Sync now: what arrived, the pass, and everything there is to send.
#[cfg(test)]
pub fn cycle(
    store: &Store,
    layout: Value,
    resolution: Option<ResolveRequest>,
) -> WorkbenchResult<Status> {
    whole(store, Some(layout), resolution)
}
#[cfg(test)]
pub fn last_pass(store: &Store) -> WorkbenchResult<Status> {
    whole(store, None, None)
}
#[cfg(test)]
pub fn gather(store: &Store) -> WorkbenchResult<Incoming> {
    let mut incoming = receive(store)?.read()?;
    while incoming.copying() {
        incoming = copy_files(store, incoming)?;
    }
    Ok(incoming)
}
#[cfg(test)]
fn whole(
    store: &Store,
    layout: Option<Value>,
    resolution: Option<ResolveRequest>,
) -> WorkbenchResult<Status> {
    let closing = layout.is_none();
    let mut status = pass(store, gather(store)?, layout, resolution)?;
    loop {
        let sent = super::publish(store, closing)?;
        status.published += sent.published;
        if sent.remaining == 0 {
            status.unpublished = sent.unpublished;
            status.computers = sent.computers;
            return Ok(status);
        }
    }
}

#[cfg(test)]
mod tests;
