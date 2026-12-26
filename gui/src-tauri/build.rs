use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogManifest {
    schema_version: u32,
    kind: String,
    id: String,
    label: String,
    order: usize,
    #[serde(default)]
    group: Option<CatalogGroup>,
    #[serde(default)]
    level: Option<String>,
    routing: CatalogRouting,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogGroup {
    id: String,
    label: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogRouting {
    description: String,
    exclusions: String,
}

fn rust_string(value: &str) -> String {
    serde_json::to_string(value).expect("catalog strings must serialize")
}

fn catalog_path(manifest_dir: &Path, suffix: impl AsRef<Path>) -> PathBuf {
    manifest_dir.join("prompts/auto_review").join(suffix)
}

fn relative_prompt(suffix: &str) -> String {
    format!(
        "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/prompts/auto_review/{suffix}\"))"
    )
}

/// Files that Finder and Explorer write into folders a developer browses, such
/// as `.DS_Store`, `Thumbs.db` and `desktop.ini`. Any other stray file still
/// fails the build.
fn is_os_metadata(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        name.starts_with('.')
            || name.eq_ignore_ascii_case("thumbs.db")
            || name.eq_ignore_ascii_case("desktop.ini")
    })
}

fn is_catalog_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_'))
}

/// The rules of `specialist.schema.json` that the types and the checks below don't
/// cover. They are written out here because checking against the schema itself would
/// compile a second copy of that library. A test checks every manifest against it.
fn manifest_problem(manifest: &CatalogManifest, value: &serde_json::Value) -> Option<String> {
    if manifest.schema_version != 1 {
        return Some(format!(
            "has schemaVersion {}; expected 1",
            manifest.schema_version
        ));
    }
    let group = manifest.group.as_ref().map(|group| group.id.as_str());
    if let Some(id) = [Some(manifest.id.as_str()), group]
        .into_iter()
        .flatten()
        .find(|id| !is_catalog_id(id))
    {
        return Some(format!("has id '{id}'; only a-z, 0-9 and _ are allowed"));
    }
    let levels: &[&str] = match manifest.kind.as_str() {
        "subject" => &["discipline", "subfield"],
        "method" => &["family", "method"],
        // Read from the JSON, since a field set to null is there too.
        _ if value.get("group").is_some() || value.get("level").is_some() => {
            return Some("must have no group and no level".into());
        }
        _ => return None,
    };
    if group.is_none() {
        return Some("needs a group".into());
    }
    match manifest.level.as_deref() {
        Some(level) if levels.contains(&level) => None,
        level => Some(format!("has level {level:?}; expected one of {levels:?}")),
    }
}

fn load_catalog_kind(
    manifest_dir: &Path,
    directory: &str,
    expected_kind: &str,
) -> Vec<CatalogManifest> {
    let root = catalog_path(manifest_dir, format!("catalog/{directory}"));
    println!("cargo:rerun-if-changed={}", root.display());
    let entries = std::fs::read_dir(&root).unwrap_or_else(|error| {
        panic!(
            "failed to read specialist catalog '{}': {error}",
            root.display()
        )
    });
    let mut manifests = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("failed to read catalog entry: {error}"));
        let path = entry.path();
        if is_os_metadata(&entry.file_name()) {
            continue;
        }
        if !path.is_dir() {
            panic!(
                "catalog '{}' may contain only role directories",
                root.display()
            );
        }
        let manifest_path = path.join("specialist.json");
        println!("cargo:rerun-if-changed={}", manifest_path.display());
        let bytes = std::fs::read(&manifest_path).unwrap_or_else(|error| {
            panic!(
                "failed to read catalog manifest '{}': {error}",
                manifest_path.display()
            )
        });
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "catalog manifest '{}' is not valid JSON: {error}",
                manifest_path.display()
            )
        });
        let manifest = CatalogManifest::deserialize(&value).unwrap_or_else(|error| {
            panic!(
                "catalog manifest '{}' could not be read: {error}",
                manifest_path.display()
            )
        });
        if manifest.kind != expected_kind {
            panic!(
                "catalog manifest '{}' declares kind '{}'; expected '{}'",
                manifest_path.display(),
                manifest.kind,
                expected_kind
            );
        }
        if let Some(problem) = manifest_problem(&manifest, &value) {
            panic!("catalog manifest '{}' {problem}", manifest_path.display());
        }
        let directory_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if manifest.id != directory_name {
            panic!(
                "catalog manifest '{}' declares id '{}'; directory name must match",
                manifest_path.display(),
                manifest.id
            );
        }
        if manifest.label.trim().is_empty()
            || manifest.routing.description.trim().is_empty()
            || manifest.routing.exclusions.trim().is_empty()
        {
            panic!("catalog role '{}' has blank routing metadata", manifest.id);
        }
        manifests.push(manifest);
    }
    manifests.sort_by_key(|manifest| manifest.order);
    for (expected, manifest) in manifests.iter().enumerate() {
        if manifest.order != expected {
            panic!(
                "catalog '{directory}' orders must be contiguous from zero; expected {expected}, found {} on '{}'",
                manifest.order,
                manifest.id
            );
        }
    }
    manifests
}

fn validate_group_order(manifests: &[CatalogManifest], directory: &str) {
    let mut closed = HashSet::new();
    let mut current = None::<&str>;
    for manifest in manifests {
        let group = manifest
            .group
            .as_ref()
            .unwrap_or_else(|| panic!("catalog role '{}' needs a group", manifest.id));
        if group.id.trim().is_empty() || group.label.trim().is_empty() {
            panic!("catalog role '{}' has a blank group", manifest.id);
        }
        if current != Some(group.id.as_str()) {
            if closed.contains(group.id.as_str()) {
                panic!(
                    "catalog '{directory}' group '{}' is not contiguous",
                    group.id
                );
            }
            if let Some(previous) = current {
                closed.insert(previous.to_string());
            }
            current = Some(group.id.as_str());
        }
    }
}

fn generate_catalog(manifest_dir: &Path) {
    let subjects = load_catalog_kind(manifest_dir, "subjects", "subject");
    let methods = load_catalog_kind(manifest_dir, "methods", "method");
    let genres = load_catalog_kind(manifest_dir, "genres", "genre");
    validate_group_order(&subjects, "subjects");
    validate_group_order(&methods, "methods");

    let mut all_ids = HashSet::new();
    for manifest in subjects.iter().chain(methods.iter()).chain(genres.iter()) {
        if !all_ids.insert(manifest.id.as_str()) {
            panic!("duplicate catalog id '{}'", manifest.id);
        }
    }

    let mut generated =
        String::from("// Generated by build.rs from prompts/auto_review/catalog.\n");
    generated.push_str("pub const SUBJECTS: &[SubjectSpec] = &[\n");
    let mut subject_fallbacks = BTreeMap::<&str, usize>::new();
    for manifest in &subjects {
        if !manifest.id.starts_with("subject_") {
            panic!(
                "subject catalog id '{}' must start with 'subject_'",
                manifest.id
            );
        }
        let group = manifest.group.as_ref().expect("validated subject group");
        let level = match manifest.level.as_deref() {
            Some("discipline") => {
                *subject_fallbacks.entry(group.id.as_str()).or_default() += 1;
                "SubjectLevel::Discipline"
            }
            Some("subfield") => "SubjectLevel::Subfield",
            other => panic!("subject '{}' has invalid level {other:?}", manifest.id),
        };
        let discipline_prompt = format!("subjects/{}.md", group.id);
        let discipline_path = catalog_path(manifest_dir, &discipline_prompt);
        if !discipline_path.is_file() {
            panic!(
                "subject '{}' needs discipline prompt '{}'",
                manifest.id,
                discipline_path.display()
            );
        }
        let focus_suffix = format!("catalog/subjects/{}/focus.md", manifest.id);
        let focus_path = catalog_path(manifest_dir, &focus_suffix);
        if !focus_path.is_file() {
            panic!(
                "subject '{}' needs focus prompt '{}'",
                manifest.id,
                focus_path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", discipline_path.display());
        println!("cargo:rerun-if-changed={}", focus_path.display());
        writeln!(
            generated,
            "    SubjectSpec {{ id: {}, label: {}, discipline_id: {}, discipline_label: {}, level: {level}, routing_description: {}, routing_exclusions: {}, discipline_prompt: {}, review_focus: {} }},",
            rust_string(&manifest.id),
            rust_string(&manifest.label),
            rust_string(&group.id),
            rust_string(&group.label),
            rust_string(&manifest.routing.description),
            rust_string(&manifest.routing.exclusions),
            relative_prompt(&discipline_prompt),
            relative_prompt(&focus_suffix),
        )
        .unwrap();
    }
    for (group, count) in subject_fallbacks {
        if count > 1 {
            panic!("subject group '{group}' declares more than one discipline fallback");
        }
    }
    generated.push_str("];\n\n");

    generated.push_str("pub const METHODS: &[MethodSpec] = &[\n");
    let mut method_fallbacks = BTreeMap::<&str, usize>::new();
    for manifest in &methods {
        let group = manifest.group.as_ref().expect("validated method group");
        let level = match manifest.level.as_deref() {
            Some("family") => {
                *method_fallbacks.entry(group.id.as_str()).or_default() += 1;
                "MethodLevel::Family"
            }
            Some("method") => "MethodLevel::Specific",
            other => panic!("method '{}' has invalid level {other:?}", manifest.id),
        };
        let prompt_suffix = format!("catalog/methods/{}/prompt.md", manifest.id);
        let prompt_path = catalog_path(manifest_dir, &prompt_suffix);
        if !prompt_path.is_file() {
            panic!(
                "method '{}' needs prompt '{}'",
                manifest.id,
                prompt_path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", prompt_path.display());
        writeln!(
            generated,
            "    MethodSpec {{ id: {}, label: {}, family_id: {}, family_label: {}, level: {level}, routing_description: {}, routing_exclusions: {}, prompt: {} }},",
            rust_string(&manifest.id),
            rust_string(&manifest.label),
            rust_string(&group.id),
            rust_string(&group.label),
            rust_string(&manifest.routing.description),
            rust_string(&manifest.routing.exclusions),
            relative_prompt(&prompt_suffix),
        )
        .unwrap();
    }
    for (group, count) in method_fallbacks {
        if count > 1 {
            panic!("method group '{group}' declares more than one family fallback");
        }
    }
    generated.push_str("];\n\n");

    generated.push_str("pub const GENRES: &[GenreSpec] = &[\n");
    for manifest in &genres {
        if !manifest.id.starts_with("genre_") {
            panic!(
                "genre catalog id '{}' must start with 'genre_'",
                manifest.id
            );
        }
        if manifest.group.is_some() || manifest.level.is_some() {
            panic!("genre '{}' may not declare a group or level", manifest.id);
        }
        let prompt_suffix = format!("catalog/genres/{}/prompt.md", manifest.id);
        let prompt_path = catalog_path(manifest_dir, &prompt_suffix);
        if !prompt_path.is_file() {
            panic!(
                "genre '{}' needs prompt '{}'",
                manifest.id,
                prompt_path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", prompt_path.display());
        writeln!(
            generated,
            "    GenreSpec {{ id: {}, label: {}, routing_description: {}, routing_exclusions: {}, prompt: {} }},",
            rust_string(&manifest.id),
            rust_string(&manifest.label),
            rust_string(&manifest.routing.description),
            rust_string(&manifest.routing.exclusions),
            relative_prompt(&prompt_suffix),
        )
        .unwrap();
    }
    generated.push_str("];\n");

    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
        .join("auto_review_catalog.rs");
    std::fs::write(&output, generated)
        .unwrap_or_else(|error| panic!("failed to write '{}': {error}", output.display()));
}

/// The code behind each group of Pipeline checks, under `src`: a module's file
/// and its folder, or a folder of data. A resumed review reuses a check's
/// result only while this is unchanged, so list a module that decides what a
/// check returns.
const CHECK_CODE: [(&str, &[&str]); 5] = [
    (
        "REFERENCES",
        &["pipeline/analyzers/references", "pipeline/analyzers/fold"],
    ),
    ("REPLICATION", &["replication", "stata"]),
    (
        "PAPER_CODE",
        &["pipeline/analyzers/paper_code", "workbench/project/map"],
    ),
    (
        "PROSE",
        &[
            "pipeline/analyzers/prose",
            "pipeline/editorial",
            "../prompts/declaude",
        ],
    ),
    ("PANGRAM", &["pangram", "pipeline/analyzers/prose"]),
];

/// Rust and JSON files at `path`, without tests.
fn code_files(path: &Path, found: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).expect("a check's folder can be read") {
            code_files(&entry.expect("a check's file can be read").path(), found);
        }
        return;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let test = name.ends_with("tests.rs") || path.iter().any(|part| part == "tests");
    if !test && (name.ends_with(".rs") || name.ends_with(".json")) {
        found.push(path.to_path_buf());
    }
}

/// Sets `PIPELINE_CHECK_<GROUP>` to a digest of the code in `CHECK_CODE`.
/// Comments and indentation don't count.
fn identify_checks(manifest_dir: &Path) {
    use sha2::{Digest, Sha256};
    let source = manifest_dir.join("src");
    for (group, modules) in CHECK_CODE {
        let mut files = Vec::new();
        for module in modules {
            let folder = source.join(module);
            let file = source.join(format!("{module}.rs"));
            assert!(
                folder.is_dir() || file.is_file(),
                "check code '{module}' is missing"
            );
            for path in [folder, file].iter().filter(|path| path.exists()) {
                println!("cargo:rerun-if-changed={}", path.display());
                code_files(path, &mut files);
            }
        }
        files.sort();
        let mut digest = Sha256::new();
        for path in files {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("failed to read '{}': {error}", path.display()));
            for line in text.lines().map(str::trim) {
                if !line.is_empty() && !line.starts_with("//") {
                    digest.update(line);
                    digest.update("\n");
                }
            }
        }
        let hash: String = digest
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        println!("cargo:rustc-env=PIPELINE_CHECK_{group}={hash}");
    }
}

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set"));
    generate_catalog(&manifest_dir);
    identify_checks(&manifest_dir);

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let source = "src/workbench/voice/macos.m";
        println!("cargo:rerun-if-changed={source}");
        // Plain cargo builds otherwise target the build machine's SDK.
        let config: serde_json::Value = serde_json::from_str(include_str!("tauri.conf.json"))
            .expect("invalid Tauri configuration");
        let minimum = config["bundle"]["macOS"]["minimumSystemVersion"]
            .as_str()
            .expect("missing minimum macOS version");
        cc::Build::new()
            .env("MACOSX_DEPLOYMENT_TARGET", minimum)
            .file(source)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("pipeline_voice");
        for framework in ["AVFoundation", "Speech", "AppKit"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        // Nothing loads the app as a library, so leave out the list of names
        // the linker would keep for that: about 1 MB.
        println!("cargo:rustc-link-arg-bins=-Wl,-no_exported_symbols");
    }

    // Match Tauri's default Windows manifest (the Common-Controls dependency
    // that native dialogs need) and additionally opt the exe into long-path
    // awareness — still gated on the OS LongPathsEnabled policy — so deep
    // per-step artifact directories under %USERPROFILE%\.pipeline\runs\…
    // cannot hit MAX_PATH. Ignored on other platforms.
    const WINDOWS_APP_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">
      <longPathAware>true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;
    // Tauri embeds the manifest only in binaries, so library test executables
    // on Windows fail to load Common-Controls v6 (STATUS_ENTRYPOINT_NOT_FOUND).
    // Test jobs set PIPELINE_LINK_TEST_MANIFEST=1 to have the linker embed the
    // same manifest in every target instead. Packaged builds leave it unset.
    println!("cargo:rerun-if-env-changed=PIPELINE_LINK_TEST_MANIFEST");
    let link_manifest = std::env::var_os("PIPELINE_LINK_TEST_MANIFEST").is_some_and(|v| v == "1")
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let windows = if link_manifest {
        let path = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
            .join("windows-app-manifest.xml");
        std::fs::write(&path, WINDOWS_APP_MANIFEST)
            .unwrap_or_else(|error| panic!("failed to write '{}': {error}", path.display()));
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", path.display());
        tauri_build::WindowsAttributes::new_without_app_manifest()
    } else {
        tauri_build::WindowsAttributes::new().app_manifest(WINDOWS_APP_MANIFEST)
    };
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
}
