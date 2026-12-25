//! Creating, copying, renaming, deleting, importing and exporting saved workflows,
//! and which one is active.

use super::persistence::{load_profile_at, read_profile_at};
use super::settings_restore::restored_settings;
use super::{
    builtin_read_only_error, builtin_stock, convert_legacy_steps, customized_copy,
    default_parallel_template, ensure_migrated, generic_profile, generic_starter_steps,
    load_profile, lock_profile_mutations, matches_stock, older_step_with_context,
    post_step_to_step, profile_id_for, profile_path, profile_summary, profiles_dir, read_profile,
    read_profile_file, referee_to_step, resolve_renamed_profile_id, retired_builtin_stock,
    save_profile_unlocked, validate_dependencies, validate_enabled_sequential_step,
    validate_profile_data, validate_profile_id, validate_profile_steps, validate_unique_step_ids,
    wire_implicit_context, ContextCacheConfig, ExportEnvelope, ExtractionConfig,
    LegacyPostStepConfig, LegacyRefereeConfig, MergeConfig, OutputConfig, PipelineConfig,
    ProfileData, ProfileExport, ProfileSummary, StepConfig, VarSpec, WorkflowDocument,
    BUILTIN_PROFILES, CURRENT_SCHEMA_VERSION, PAPER_REVIEW_ID,
};
use std::fs;
use std::path::{Path, PathBuf};

pub fn save_for(profile_id: &str, config: &PipelineConfig) -> Result<(), String> {
    let _lock = lock_profile_mutations()?;
    validate_profile_id(profile_id)?;
    let profile_id = resolve_renamed_profile_id(&profiles_dir()?, profile_id);
    // Saving is how a profile that fails validation gets repaired.
    let name = read_profile(profile_id)?.name;
    if BUILTIN_PROFILES.contains(&profile_id) {
        return Err(builtin_read_only_error(&name));
    }
    validate_profile_steps(&config.steps)?;
    validate_enabled_sequential_step(&config.steps)?;
    let profile = ProfileData::from_config(name, config);
    save_profile_unlocked(profile_id, &profile)
}

// ── Profile management ──────────────────────────────────────────────

pub fn get_active_profile_id() -> String {
    crate::settings::load_persisted().active_profile
}

pub fn list_profiles() -> Result<Vec<ProfileSummary>, String> {
    ensure_migrated()?;
    list_profiles_at(&profiles_dir()?)
}

/// What can be read of a saved profile that can't be used, with the reason.
fn invalid_profile_summary(id: String, path: &Path, reason: String) -> ProfileSummary {
    let saved = read_profile_file(path)
        .ok()
        .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok());
    let field = |key: &str| saved.as_ref().and_then(|value| value.get(key).cloned());
    ProfileSummary {
        builtin: BUILTIN_PROFILES.contains(&id.as_str()),
        name: field("name")
            .and_then(|name| name.as_str().map(str::to_string))
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| id.clone()),
        step_count: field("steps")
            .and_then(|steps| steps.as_array().map(Vec::len))
            .unwrap_or(0),
        id,
        invalid: Some(reason),
    }
}

pub(super) fn list_profiles_at(dir: &Path) -> Result<Vec<ProfileSummary>, String> {
    let mut summaries = Vec::new();
    let mut walk = crate::safety::WalkBudget::new("Profile listing");
    for entry in fs::read_dir(dir).map_err(|e| format!("Failed to read profiles dir: {e}"))? {
        walk.entry()?;
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        // A file name no profile can have is not a saved profile.
        if let Err(error) = validate_profile_id(&id) {
            eprintln!("WARNING: skipped file '{id}' in profiles: {error}");
            continue;
        }
        match load_profile_at(&path, &id) {
            Ok(profile) => summaries.push(profile_summary(id, &profile)),
            Err(error) => summaries.push(invalid_profile_summary(id, &path, error)),
        }
    }
    summaries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(summaries)
}

pub fn create_profile(name: &str) -> Result<ProfileSummary, String> {
    let _ = ensure_migrated();
    let _lock = lock_profile_mutations()?;
    let id = profile_id_for(name, "profile", &profiles_dir()?)?;
    // New profiles start domain-neutral: generic starter steps, generic
    // context template, and an explicit generic survey prompt (empty would
    // fall back to the paper survey at runtime).
    let profile = generic_profile(
        name,
        generic_starter_steps(),
        ExtractionConfig::default(),
        &[],
    );
    save_profile_unlocked(&id, &profile)?;
    Ok(profile_summary(id, &profile))
}

pub fn duplicate_profile(source_id: &str, new_name: &str) -> Result<ProfileSummary, String> {
    let _ = ensure_migrated();
    let _lock = lock_profile_mutations()?;
    let source = load_profile(source_id)?;
    let new_id = profile_id_for(new_name, "profile", &profiles_dir()?)?;
    let profile = duplicate_profile_data(source, new_name);
    save_profile_unlocked(&new_id, &profile)?;
    Ok(profile_summary(new_id, &profile))
}

pub(super) fn duplicate_profile_data(mut source: ProfileData, new_name: &str) -> ProfileData {
    source.name = new_name.to_string();
    source
}

pub fn rename_profile(id: &str, new_name: &str) -> Result<ProfileSummary, String> {
    let _ = ensure_migrated();
    let _lock = lock_profile_mutations()?;
    let mut profile = load_profile(id)?;
    if BUILTIN_PROFILES.contains(&id) {
        return Err(builtin_read_only_error(&profile.name));
    }
    profile.name = new_name.to_string();
    save_profile_unlocked(id, &profile)?;
    Ok(profile_summary(id.to_string(), &profile))
}

pub fn delete_profile(id: &str) -> Result<(), String> {
    let _lock = lock_profile_mutations()?;
    if BUILTIN_PROFILES.contains(&id) {
        return Err(format!("Cannot delete the built-in profile '{id}'"));
    }
    let path = profile_path(id)?;
    if !path.exists() {
        return Err(format!("Profile '{id}' does not exist"));
    }
    delete_profile_file_transactionally(&path, || {
        // If this was the active profile, switch back to Paper Review. The
        // profile file remains recoverable until this settings write commits.
        crate::settings::replace_active_profile_if(id, PAPER_REVIEW_ID).map(|_| ())
    })
}

pub(super) fn delete_profile_file_transactionally(
    path: &Path,
    update_references: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Profile path has no valid file name")?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let tombstone = path.with_file_name(format!(
        ".{file_name}.deleting-{}-{nonce}",
        std::process::id()
    ));
    fs::rename(path, &tombstone).map_err(|e| format!("Failed to stage profile deletion: {e}"))?;

    if let Err(error) = update_references() {
        return match fs::rename(&tombstone, path) {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!(
                "{error}. The profile reference update failed and restoring {} also failed: {rollback}. Recover the profile from {}.",
                crate::external_path::display_path(path),
                crate::external_path::display_path(&tombstone)
            )),
        };
    }

    // Reference updates have committed. Failure to unlink the hidden
    // tombstone must not make the UI retry an already-committed deletion; keep
    // it as a recoverable backup and report the cleanup problem to diagnostics.
    if let Err(error) = fs::remove_file(&tombstone) {
        eprintln!(
            "WARNING: profile deletion committed but temporary backup {} could not be removed: {error}",
            tombstone.display()
        );
    }
    Ok(())
}

pub fn switch_profile(id: &str) -> Result<PipelineConfig, String> {
    let _ = ensure_migrated();
    let profile = read_profile(id)?;
    crate::settings::set_active_profile(id)?;
    Ok(profile.into())
}

// ── Export/Import ───────────────────────────────────────────────────

pub fn export_profile_data(id: &str) -> Result<String, String> {
    ensure_migrated()?;
    let profile = read_profile(id)?;
    let envelope = ExportEnvelope::Profile {
        schema_version: CURRENT_SCHEMA_VERSION,
        name: profile.name,
        steps: profile.steps,
        merge: profile.merge,
        outputs: profile.outputs,
        context_cache: profile.context_cache,
        use_orientation: profile.use_orientation,
        orientation_prompt: profile.orientation_prompt,
        orientation_schema: profile.orientation_schema,
        extraction: profile.extraction,
        parallel_context_template: profile.parallel_context_template,
        variables: profile.variables,
    };
    serde_json::to_string_pretty(&envelope).map_err(|e| format!("Serialize error: {e}"))
}

pub fn export_bundle() -> Result<String, String> {
    let _ = ensure_migrated();
    let mut settings = crate::settings::load_persisted_required()?;
    // Strip API keys from the export to prevent credential leakage
    settings.anthropic_api_key = String::new();
    settings.openai_api_key = String::new();
    settings.google_api_key = String::new();
    settings.local_api_key = String::new();
    let envelope = ExportEnvelope::Bundle {
        active_profile: settings.active_profile.clone(),
        settings,
        profiles: bundle_profiles_at(&profiles_dir()?)?,
    };
    serde_json::to_string_pretty(&envelope).map_err(|e| format!("Serialize error: {e}"))
}

/// Every saved profile, including those that need repair. Only a file too
/// damaged to read as a profile is left out, and the listing still shows it.
pub(super) fn bundle_profiles_at(dir: &Path) -> Result<Vec<ProfileExport>, String> {
    let mut profiles = Vec::new();
    for summary in list_profiles_at(dir)? {
        let path = dir.join(format!("{}.json", summary.id));
        match read_profile_at(&path, &summary.id) {
            Ok((profile, _)) => {
                let mut export = ProfileExport::from_profile(summary.id, profile);
                export.invalid = summary.invalid;
                profiles.push(export);
            }
            Err(error) => eprintln!("WARNING: backup left out a profile: {error}"),
        }
    }
    Ok(profiles)
}

/// An export file with its older steps given the context they implied. `raw`
/// is the same file before parsing, which still shows what each step left out.
fn with_older_steps_wired(
    envelope: ExportEnvelope,
    raw: &serde_json::Value,
) -> Result<ExportEnvelope, String> {
    Ok(match envelope {
        ExportEnvelope::Step { data } if raw["data"].get("context").is_none() => {
            ExportEnvelope::Step {
                data: older_step_with_context(data)?,
            }
        }
        ExportEnvelope::Profile {
            schema_version,
            name,
            steps,
            merge,
            outputs,
            context_cache,
            use_orientation,
            orientation_prompt,
            orientation_schema,
            extraction,
            parallel_context_template,
            variables,
        } => ExportEnvelope::Profile {
            schema_version,
            name,
            steps: wire_implicit_context(&raw["steps"], steps, &extraction.input_mode)?,
            merge,
            outputs,
            context_cache,
            use_orientation,
            orientation_prompt,
            orientation_schema,
            extraction,
            parallel_context_template,
            variables,
        },
        ExportEnvelope::Bundle {
            settings,
            mut profiles,
            active_profile,
        } => {
            for (index, profile) in profiles.iter_mut().enumerate() {
                let steps = std::mem::take(&mut profile.steps);
                profile.steps = wire_implicit_context(
                    &raw["profiles"][index]["steps"],
                    steps,
                    &profile.extraction.input_mode,
                )
                .map_err(|error| format!("Profile '{}': {error}", profile.name))?;
            }
            ExportEnvelope::Bundle {
                settings,
                profiles,
                active_profile,
            }
        }
        other => other,
    })
}

/// Auto-detect and parse an export file, handling legacy formats.
pub fn import_envelope(json: &str) -> Result<ExportEnvelope, String> {
    let json = json.strip_prefix('\u{feff}').unwrap_or(json);
    let parsed = serde_json::from_str::<ExportEnvelope>(json);
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid JSON: {e}"))?;
    // Try new format first
    if let Ok(envelope) = parsed {
        return with_older_steps_wired(envelope, &value);
    }

    // Otherwise look for a legacy format

    match value.get("type").and_then(|t| t.as_str()) {
        Some("referee") => {
            if let Some(data) = value.get("data") {
                let legacy: LegacyRefereeConfig = serde_json::from_value(data.clone())
                    .map_err(|e| format!("Invalid referee config: {e}"))?;
                return Ok(ExportEnvelope::Step {
                    data: older_step_with_context(referee_to_step(legacy))?,
                });
            }
        }
        Some("post_step") => {
            if let Some(data) = value.get("data") {
                let legacy: LegacyPostStepConfig = serde_json::from_value(data.clone())
                    .map_err(|e| format!("Invalid post-step config: {e}"))?;
                return Ok(ExportEnvelope::Step {
                    data: older_step_with_context(post_step_to_step(legacy))?,
                });
            }
        }
        Some("profile") if value.get("referees").is_some() => {
            // Legacy profile with separate referees/post_steps
            let name = value["name"].as_str().unwrap_or("Imported").to_string();
            let referees: Vec<LegacyRefereeConfig> =
                serde_json::from_value(value["referees"].clone()).unwrap_or_default();
            let post_steps: Vec<LegacyPostStepConfig> =
                serde_json::from_value(value["post_steps"].clone()).unwrap_or_default();
            let merge: MergeConfig = value
                .get("merge")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            return Ok(ExportEnvelope::Profile {
                schema_version: 1,
                name,
                steps: convert_legacy_steps(referees, post_steps),
                merge,
                outputs: OutputConfig::default(),
                context_cache: ContextCacheConfig::default(),
                use_orientation: true,
                orientation_prompt: String::new(),
                orientation_schema: None,
                extraction: ExtractionConfig::default(),
                parallel_context_template: default_parallel_template(),
                variables: Vec::new(),
            });
        }
        _ => {}
    }

    // Try bare legacy PipelineConfig (oldest format: top-level referees/post_steps)
    if value.get("referees").is_some() {
        let referees: Vec<LegacyRefereeConfig> =
            serde_json::from_value(value["referees"].clone()).unwrap_or_default();
        let post_steps: Vec<LegacyPostStepConfig> = value
            .get("post_steps")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let merge: MergeConfig = value
            .get("merge")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        return Ok(ExportEnvelope::Profile {
            schema_version: 1,
            name: "Imported".into(),
            steps: convert_legacy_steps(referees, post_steps),
            merge,
            outputs: OutputConfig::default(),
            context_cache: ContextCacheConfig::default(),
            use_orientation: true,
            orientation_prompt: String::new(),
            orientation_schema: None,
            extraction: ExtractionConfig::default(),
            parallel_context_template: default_parallel_template(),
            variables: Vec::new(),
        });
    }

    Err("Unrecognized file format".into())
}

#[allow(clippy::too_many_arguments)]
pub fn import_profile_data(
    name: &str,
    steps: Vec<StepConfig>,
    merge: MergeConfig,
    outputs: OutputConfig,
    context_cache: ContextCacheConfig,
    _use_orientation: bool,
    orientation_prompt: String,
    orientation_schema: Option<serde_json::Value>,
    extraction: ExtractionConfig,
    parallel_context_template: String,
    variables: Vec<VarSpec>,
) -> Result<ProfileSummary, String> {
    let _ = ensure_migrated();
    let _lock = lock_profile_mutations()?;
    validate_unique_step_ids(&steps)?;
    validate_dependencies(&steps)?;
    validate_enabled_sequential_step(&steps)?;
    let fallback = format!("imported-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let id = profile_id_for(name, &fallback, &profiles_dir()?)?;
    let mut profile = ProfileData::new(name, steps, merge);
    profile.outputs = outputs;
    profile.context_cache = context_cache;
    profile.use_orientation = true;
    profile.orientation_prompt = orientation_prompt;
    profile.orientation_schema = orientation_schema;
    profile.extraction = extraction;
    profile.parallel_context_template = parallel_context_template;
    profile.variables = variables;
    save_profile_unlocked(&id, &profile)?;
    Ok(profile_summary(id, &profile))
}

/// Install a validated portable workflow as a new profile. Installation is
/// explicit; `run --workflow` never mutates the profile store.
pub fn install_workflow_document(workflow: &WorkflowDocument) -> Result<ProfileSummary, String> {
    import_profile_data(
        &workflow.name,
        workflow.config.steps.clone(),
        workflow.config.merge.clone(),
        workflow.config.outputs.clone(),
        workflow.config.context_cache.clone(),
        workflow.config.use_orientation,
        workflow.config.orientation_prompt.clone(),
        workflow.config.orientation_schema.clone(),
        workflow.config.extraction.clone(),
        workflow.config.parallel_context_template.clone(),
        workflow.config.variables.clone(),
    )
}

pub fn import_bundle(json: &str) -> Result<(), String> {
    let json = json.strip_prefix('\u{feff}').unwrap_or(json);
    let raw: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid bundle: {e}"))?;
    let envelope: ExportEnvelope =
        serde_json::from_str(json).map_err(|e| format!("Invalid bundle: {e}"))?;
    match with_older_steps_wired(envelope, &raw)? {
        ExportEnvelope::Bundle {
            settings: imported_settings,
            profiles,
            active_profile,
        } => {
            let validated = validate_bundle_profiles(&profiles, &active_profile)?;
            // Older bundles carry values the loader normalizes on every launch
            // (retired providers, retired access modes); validate what the
            // app would actually load, not the raw export.
            let imported_settings = imported_settings.normalized_for_import();
            imported_settings.validate()?;
            if imported_settings.active_profile != active_profile {
                return Err(format!(
                    "Bundle active profile mismatch: settings name '{}', envelope names '{}'",
                    imported_settings.active_profile, active_profile
                ));
            }
            let _lock = lock_profile_mutations()?;
            let (validated, moved) = builtins_restored_as_copies(validated, &profiles_dir()?)?;
            let active_profile = moved
                .iter()
                .find(|(builtin, _)| *builtin == active_profile)
                .map_or(active_profile, |(_, copy)| copy.clone());
            // The backup's settings over this computer's. A bearer token is
            // scoped to its endpoint: carrying a local token across an imported
            // server URL can disclose it to a different host on the next request.
            let current = crate::settings::load_as_saved()?;
            let mut restored = restored_settings(&current, &imported_settings, &raw["settings"])?;
            if current.local_base_url != restored.local_base_url {
                restored.local_api_key.clear();
            }
            restored.active_profile = active_profile;

            // Snapshot every destination before the first mutation. If any
            // profile or the final settings write fails, restore the exact
            // previous bytes (or remove a newly-created file).
            let snapshots: Vec<(PathBuf, Option<Vec<u8>>)> = validated
                .iter()
                .map(|(id, _, _)| {
                    let path = profile_path(id)?;
                    let prior = match fs::symlink_metadata(&path) {
                        Ok(_) => Some(read_profile_file(&path)?.into_bytes()),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                        Err(error) => {
                            return Err(format!(
                                "Cannot snapshot existing profile '{}': {error}",
                                crate::external_path::display_path(&path)
                            ));
                        }
                    };
                    Ok((path, prior))
                })
                .collect::<Result<_, String>>()?;
            for (id, profile, keep_as_saved) in &validated {
                let saved = if keep_as_saved.is_some() {
                    write_profile_as_saved(id, profile)
                } else {
                    save_profile_unlocked(id, profile)
                };
                if let Err(error) = saved {
                    let rollback = restore_profile_snapshots(&snapshots);
                    return Err(match rollback {
                        Ok(()) => error,
                        Err(rollback_error) => {
                            format!("{error}; rollback also failed: {rollback_error}")
                        }
                    });
                }
            }
            // API keys are intentionally NOT overwritten from the import
            if let Err(error) = crate::settings::save(&restored) {
                let rollback = restore_profile_snapshots(&snapshots);
                return Err(match rollback {
                    Ok(()) => error,
                    Err(rollback_error) => {
                        format!("{error}; rollback also failed: {rollback_error}")
                    }
                });
            }
            Ok(())
        }
        _ => Err("Expected a bundle export file".into()),
    }
}

/// A bundle profile to restore: its id, its data, and why it is kept
/// exactly as saved when it does not pass today's validation.
pub(super) type BundleRestore = (String, ProfileData, Option<String>);

/// Check a bundle before anything is written. Only problems with the bundle
/// itself (a bad or duplicate id, a missing active profile, a saved secret)
/// stop the restore. A profile that fails today's validation, whether the
/// backup already marked it or it passed an older release's rules, is kept
/// as saved: every load validates, so it is listed as needing repair and
/// can't run until it is fixed.
pub(super) fn validate_bundle_profiles(
    profiles: &[ProfileExport],
    active_profile: &str,
) -> Result<Vec<BundleRestore>, String> {
    let mut ids = std::collections::HashSet::new();
    let mut validated = Vec::with_capacity(profiles.len());
    for profile in profiles {
        validate_profile_id(&profile.id)?;
        if !ids.insert(profile.id.clone()) {
            return Err(format!("Duplicate profile id '{}'", profile.id));
        }
        let data = profile.to_profile_data();
        let keep_as_saved = match &profile.invalid {
            Some(reason) => Some(reason.clone()),
            None => {
                if let Some(variable) = data
                    .variables
                    .iter()
                    .find(|variable| variable.secret && !variable.default.is_empty())
                {
                    return Err(format!(
                        "Profile '{}': Secret variable '{}' cannot have a saved default; supply it when the workflow runs",
                        profile.name, variable.key
                    ));
                }
                validate_profile_data(&data)
                    .and_then(|()| validate_enabled_sequential_step(&data.steps))
                    .err()
                    .inspect(|error| {
                        eprintln!(
                            "WARNING: restoring profile '{}' as saved; it needs repair: {error}",
                            profile.name
                        )
                    })
            }
        };
        validated.push((profile.id.clone(), data, keep_as_saved));
    }
    if !ids.contains(active_profile) {
        return Err(format!(
            "Active profile '{active_profile}' is not present in the bundle"
        ));
    }
    Ok(validated)
}

/// What to restore, and each built-in moved to a copy as (built-in ID, copy ID).
pub(super) type RestoredAsCopies = (Vec<BundleRestore>, Vec<(String, String)>);

/// Keep built-ins as shipped when a backup is restored. A backup's stock copy
/// of one is left out; a customized one is restored as a design of its own,
/// under a free ID. Returns what to restore and each built-in moved to a copy.
pub(super) fn builtins_restored_as_copies(
    validated: Vec<BundleRestore>,
    dir: &Path,
) -> Result<RestoredAsCopies, String> {
    let mut taken: std::collections::HashSet<String> =
        validated.iter().map(|(id, _, _)| id.clone()).collect();
    let mut restore = Vec::with_capacity(validated.len());
    let mut moved = Vec::new();
    for (id, data, keep_as_saved) in validated {
        // A retired built-in, as shipped, is not brought back.
        if let Some((stock, replacement)) = retired_builtin_stock(&id) {
            if matches_stock(&id, &data, &stock) {
                moved.push((id, replacement.to_string()));
                continue;
            }
        }
        let Some(stock) = builtin_stock(&id) else {
            restore.push((id, data, keep_as_saved));
            continue;
        };
        if matches_stock(&id, &data, &stock) {
            continue;
        }
        let copy = customized_copy(&id, data, &stock);
        let base = profile_id_for(&copy.name, "customized", dir)?;
        let copy_id = (0..10_000u32)
            .map(|n| match n {
                0 => base.clone(),
                n => format!("{base}-{n}"),
            })
            .find(|candidate| {
                !taken.contains(candidate) && !dir.join(format!("{candidate}.json")).exists()
            })
            .ok_or_else(|| format!("Could not find a free ID for '{}'", copy.name))?;
        taken.insert(copy_id.clone());
        moved.push((id, copy_id.clone()));
        restore.push((copy_id, copy, keep_as_saved));
    }
    Ok((restore, moved))
}

/// A restored profile that needs repair, written without the validator it is
/// already known to fail.
fn write_profile_as_saved(id: &str, profile: &ProfileData) -> Result<(), String> {
    let json =
        serde_json::to_string_pretty(profile).map_err(|e| format!("Failed to serialize: {e}"))?;
    restore_profile_bytes(&profile_path(id)?, json.as_bytes())
        .map_err(|e| format!("Failed to save profile '{id}': {e}"))
}

fn restore_profile_snapshots(snapshots: &[(PathBuf, Option<Vec<u8>>)]) -> Result<(), String> {
    let mut errors = Vec::new();
    for (path, prior) in snapshots {
        let result = match prior {
            Some(bytes) => restore_profile_bytes(path, bytes),
            None => {
                if path.exists() {
                    fs::remove_file(path)
                } else {
                    Ok(())
                }
            }
        };
        if let Err(error) = result {
            errors.push(format!(
                "{}: {error}",
                crate::external_path::display_path(path)
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

pub(super) fn restore_profile_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "profile has no parent")
    })?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.flush()?;
    crate::safety::sync_file(temp.as_file())?;
    crate::safety::persist_file(temp, path).map_err(|error| error.error)?;
    #[cfg(unix)]
    if let Ok(directory) = fs::File::open(parent) {
        crate::safety::sync_landed(&directory);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod flush_tests {
    use super::*;

    #[test]
    fn profile_restore_falls_back_from_full_flush_without_publishing_failed_writes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("profile.json");
        crate::safety::simulate_sync_failure(Some((libc::EINVAL, false)));
        let saved = restore_profile_bytes(&path, b"original");
        crate::safety::simulate_sync_failure(None);
        saved.unwrap();
        crate::safety::simulate_sync_failure(Some((libc::EIO, false)));
        let failed = restore_profile_bytes(&path, b"replacement");
        crate::safety::simulate_sync_failure(None);
        assert!(failed.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
    }
}
