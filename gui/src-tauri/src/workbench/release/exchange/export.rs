//! Exchange preview, manifest/README assembly, and package publication.
use super::limits::{Limits, LIMITS};
use super::selection::{collect, resolve_all, Package};
use super::types::{
    BlobArtifact, BlobEntry, ExchangeManifest, ExchangePreview, ExchangeReport, ExchangeSelection,
    ExportExchangeRequest, ObjectEntry, EXCHANGE_FORMAT, EXCHANGE_FORMAT_VERSION,
    MAX_PACKAGE_BYTES,
};
use super::{err, fingerprint, hash_file, instance_id, now, safe_archive_name, validate_path};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult, CURRENT_SCHEMA_VERSION};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use zip::write::SimpleFileOptions;

fn readme(manifest: &ExchangeManifest, pkg: &Package) -> String {
    let mut md = format!(
        "# Research exchange: {}\n\nExported {} from Workspace `{}` (namespace `{}`). Format {} v{}.\n\n",
        manifest.workspace_name,
        manifest.created_at,
        manifest.workspace_id,
        &manifest.source_namespace[..12.min(manifest.source_namespace.len())],
        manifest.format,
        manifest.format_version
    );
    md.push_str("This package is readable without Pipeline: every object is a JSON file under `objects/<kind>/`, immutable text and artifacts are under `blobs/`, and this file lists them. Statuses and dispositions are the exporting researcher's; model assessments are labeled as such and are not verification.\n\n");
    let mut by_kind: BTreeMap<&str, Vec<&ObjectEntry>> = BTreeMap::new();
    for o in &manifest.objects {
        by_kind.entry(o.kind.as_str()).or_default().push(o);
    }
    md.push_str("## Contents\n\n| Kind | Count |\n|---|---|\n");
    for (kind, items) in &by_kind {
        md.push_str(&format!("| {kind} | {} |\n", items.len()));
    }
    md.push_str(&format!(
        "| immutable blobs | {} |\n\n",
        manifest.blobs.len()
    ));
    for (kind, items) in &by_kind {
        md.push_str(&format!("## {}\n\n", kind.replace('_', " ")));
        if *kind == "response" {
            md.push_str("| Comment | Disposition | Category | Intended response | Links |\n|---|---|---|---|---|\n");
            for o in items {
                let v = &pkg.objects[&(o.kind.clone(), o.id.clone())];
                let d = &v["body"]["decision"];
                let links = [
                    "taskId",
                    "manuscriptRevisionId",
                    "applicationId",
                    "executionId",
                ]
                .iter()
                .filter_map(|k| d[*k].as_str().map(|s| format!("{k}={s}")))
                .collect::<Vec<_>>()
                .join(", ");
                md.push_str(&format!(
                    "| {} | {} | {} | {} | {} |\n",
                    d["number"].as_str().unwrap_or("?"),
                    d["disposition"].as_str().unwrap_or(""),
                    d["category"].as_str().unwrap_or(""),
                    d["intendedResponse"]
                        .as_str()
                        .unwrap_or("")
                        .replace('|', "\\|")
                        .replace('\n', " "),
                    links
                ));
            }
            md.push('\n');
            continue;
        }
        for o in items {
            let v = &pkg.objects[&(o.kind.clone(), o.id.clone())];
            let status = ["status", "state", "outcome", "disposition"]
                .iter()
                .find_map(|k| {
                    v.get(*k)
                        .or_else(|| v["body"].get(*k))
                        .and_then(Value::as_str)
                })
                .unwrap_or("");
            md.push_str(&format!(
                "- `{}` {}{}\n",
                o.id,
                o.title.replace('\n', " "),
                if status.is_empty() {
                    String::new()
                } else {
                    format!(" — {status}")
                }
            ));
        }
        md.push('\n');
    }
    md.push_str("## Excluded by default\n\n");
    for e in &manifest.exclusions {
        md.push_str(&format!("- {e}\n"));
    }
    if !manifest.external_references.is_empty() {
        md.push_str("\n## External references not packaged\n\n");
        for e in manifest.external_references.iter().take(500) {
            md.push_str(&format!("- {} `{}`: {}\n", e.kind, e.id, e.reason));
        }
        if manifest.external_references.len() > 500 {
            md.push_str("- … further references are listed in manifest.json\n");
        }
    }
    md.push_str("\n## Limitations\n\n");
    for l in &manifest.limitations {
        md.push_str(&format!("- {l}\n"));
    }
    md.push_str(&format!("\n{}\n", manifest.reproducibility));
    md
}

fn exclusions() -> Vec<String> {
    vec![
        "Conversations, transcripts, drafts and native thread bindings".into(),
        "Managed sign-in, Codex home and any credential".into(),
        "Execution profiles, host authorizations and other machine-specific executable settings"
            .into(),
        "Harness presets, Workspace settings and recipe runs".into(),
        "Declared execution inputs and unselected or raw datasets (hashes remain in receipts)"
            .into(),
        "Performance samples, evaluations and Workflow runs".into(),
    ]
}
fn manifest_for(
    store: &Store,
    ws: &str,
    selection: &ExchangeSelection,
    pkg: &Package,
) -> WorkbenchResult<ExchangeManifest> {
    let workspace = store.workspace(ws)?;
    let objects = pkg
        .objects
        .iter()
        .map(|((kind, id), value)| ObjectEntry {
            kind: kind.clone(),
            id: id.clone(),
            fingerprint: fingerprint(value),
            title: pkg
                .titles
                .get(&(kind.clone(), id.clone()))
                .cloned()
                .unwrap_or_default(),
        })
        .collect();
    let blobs = pkg
        .blobs
        .iter()
        .map(|(name, (_, hash, size, role))| BlobEntry {
            archive_path: name.clone(),
            sha256: hash.clone(),
            size_bytes: *size,
            role: role.clone(),
            artifacts: pkg
                .blob_artifacts
                .get(name)
                .into_iter()
                .flatten()
                .map(|(id, media_kind)| BlobArtifact {
                    id: id.clone(),
                    media_kind: media_kind.clone(),
                })
                .collect(),
        })
        .collect();
    let mut limitations: Vec<String> = pkg.limitations.iter().cloned().collect();
    if pkg.external.iter().any(|e| e.kind == "execution_input") {
        limitations.push("Declared execution inputs (possibly large or restricted datasets) are not included; results are not reproducible from this package alone.".into());
    }
    Ok(ExchangeManifest {
        format: EXCHANGE_FORMAT.into(),
        format_version: EXCHANGE_FORMAT_VERSION,
        store_schema_version: CURRENT_SCHEMA_VERSION,
        created_at: now(),
        source_namespace: format!("{}:{}", instance_id(store)?, ws),
        workspace_id: ws.into(),
        workspace_name: workspace.name,
        workspace_root: None,
        selection: selection.clone(),
        objects,
        blobs,
        exclusions: exclusions(),
        external_references: pkg.external.clone(),
        limitations,
        reproducibility: "Reproducibility statement: receipts, hashes and outputs are evidence of what ran on the exporting machine. Nothing in this package reruns automatically, and missing inputs or excluded artifacts are listed above rather than assumed present.".into(),
    })
}
/// Preview uses the same pretty printer and includes the human-readable
/// README. Export hashes the exact bytes written, even if a source changed.
fn contents(
    manifest: &ExchangeManifest,
    pkg: &Package,
    mut budget: Limits,
    mut zip: Option<&mut zip::ZipWriter<File>>,
) -> WorkbenchResult<()> {
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600);
    let mut names = super::archive::PortablePaths::default();
    let mut text = |name: &str, encoded: String| -> WorkbenchResult<()> {
        names.insert(name)?;
        budget.charge(name, encoded.len() as u64)?;
        if let Some(writer) = zip.as_deref_mut() {
            writer.start_file(name, options).map_err(err)?;
            writer.write_all(encoded.as_bytes()).map_err(err)?;
        }
        Ok(())
    };
    text(
        "manifest.json",
        serde_json::to_string_pretty(manifest).map_err(err)?,
    )?;
    text("README.md", readme(manifest, pkg))?;
    for ((kind, id), value) in &pkg.objects {
        if !safe_archive_name(id) {
            return Err(WorkbenchError::invalid("Object ID is not a safe file name"));
        }
        text(
            &format!("objects/{kind}/{id}.json"),
            serde_json::to_string_pretty(value).map_err(err)?,
        )?;
    }
    for (name, (path, hash, size, _)) in &pkg.blobs {
        names.insert(name)?;
        budget.charge(name, *size)?;
        if let Some(writer) = zip.as_deref_mut() {
            writer.start_file(name, options).map_err(err)?;
            let file = crate::safety::open_regular_file(path).map_err(err)?;
            let (actual, written) =
                crate::sha256::copy(file.take(*size + 1), writer).map_err(err)?;
            if &actual != hash || written != *size {
                return Err(WorkbenchError::invalid(
                    "An immutable blob changed during export; retry",
                ));
            }
        }
    }
    Ok(())
}

pub fn preview_exchange(
    store: &Store,
    ws: &str,
    selection: &ExchangeSelection,
) -> WorkbenchResult<ExchangePreview> {
    store.workspace(ws)?;
    let selection = resolve_all(store, ws, selection)?;
    let pkg = collect(store, ws, &selection)?;
    let manifest = manifest_for(store, ws, &selection, &pkg)?;
    contents(&manifest, &pkg, LIMITS, None)?;
    Ok(ExchangePreview {
        objects: manifest.objects,
        blob_count: manifest.blobs.len(),
        blob_bytes: manifest.blobs.iter().map(|b| b.size_bytes).sum(),
        exclusions: manifest.exclusions,
        external_references: manifest.external_references,
        limitations: manifest.limitations,
    })
}
pub fn export_exchange(
    store: &Store,
    request: ExportExchangeRequest,
) -> WorkbenchResult<ExchangeReport> {
    export_with_limits(store, request, LIMITS)
}

pub(super) fn export_with_limits(
    store: &Store,
    request: ExportExchangeRequest,
    limits: Limits,
) -> WorkbenchResult<ExchangeReport> {
    let target = validate_path(&request.path, "pwex")?;
    if target.starts_with(store.root_path()) {
        return Err(WorkbenchError::invalid(
            "Choose a destination outside Pipeline's private storage",
        ));
    }
    let ws = &request.workspace_id;
    store.workspace(ws)?;
    let selection = resolve_all(store, ws, &request.selection)?;
    let pkg = collect(store, ws, &selection)?;
    if pkg.objects.is_empty() {
        return Err(WorkbenchError::invalid("The selection contains no objects"));
    }
    if !pkg.unpackaged.is_empty() {
        return Err(WorkbenchError::invalid(format!(
            "This package can't hold everything you selected: {}. Turn off Paper files to send the extracted text only.",
            pkg.unpackaged.join("; ")
        )));
    }
    let manifest = manifest_for(store, ws, &selection, &pkg)?;
    let parent = target
        .parent()
        .ok_or_else(|| WorkbenchError::invalid("Package destination has no parent directory"))?;
    fs::create_dir_all(parent).map_err(err)?;
    let temporary = tempfile::Builder::new()
        .prefix(".project-exchange-")
        .suffix(".pwex.partial")
        .tempfile_in(parent)
        .map_err(err)?;
    let file = temporary.reopen().map_err(err)?;
    let mut zip = zip::ZipWriter::new(file);
    contents(&manifest, &pkg, limits, Some(&mut zip))?;
    let file = zip.finish().map_err(err)?;
    if file.metadata().map_err(err)?.len() > MAX_PACKAGE_BYTES {
        return Err(WorkbenchError::invalid("Package exceeds 2 GiB"));
    }
    crate::safety::sync_file(&file).map_err(err)?;
    drop(file);
    let (package_hash, bytes) = hash_file(temporary.path())?;
    crate::safety::persist_file(temporary, &target)
        .map_err(|e| WorkbenchError::storage("Failed to publish package", e.error))?;
    Ok(ExchangeReport {
        path: target.to_string_lossy().into_owned(),
        bytes,
        package_hash,
        object_count: manifest.objects.len(),
        blob_count: manifest.blobs.len(),
        exclusions: manifest.exclusions,
        external_references: manifest.external_references,
        limitations: manifest.limitations,
    })
}
