//! Reports follow what a run published, never which workflow ran.

use super::*;
use std::fs;
use std::path::{Path, PathBuf};

/// Everything that lays out, exports or titles a finished report.
const REPORT_CODE: &[&str] = &[
    "src/output",
    "../src/components/ExportControls.tsx",
    "../src/components/IssuesTable.tsx",
    "../src/components/ReportViewer.tsx",
    "../src/components/ReportWorkspace.tsx",
    "../src/components/report-viewer",
    "../src/components/report-workspace",
    "../src/lib/issues.ts",
    "../src/lib/reportNavigation.ts",
    "../src/lib/reportPresentation.ts",
];

fn sources(path: &Path, found: &mut Vec<PathBuf>) {
    let name = path.file_name().unwrap().to_string_lossy();
    if name.contains("tests") || name.contains(".test.") {
        return;
    }
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            sources(&entry.unwrap().path(), found);
        }
    } else if name.ends_with(".rs") || name.ends_with(".ts") || name.ends_with(".tsx") {
        found.push(path.to_path_buf());
    }
}

/// A report that checks for a built-in's step gives every other workflow a
/// lesser one. Publish the difference as data and check for that instead.
#[test]
fn report_code_names_no_built_in_workflow_or_step() {
    let mut names = std::collections::BTreeSet::new();
    for id in BUILTIN_PROFILES {
        names.insert(id.to_string());
        names.extend(
            builtin_stock(id)
                .unwrap()
                .steps
                .into_iter()
                .map(|step| step.id),
        );
    }
    assert!(names.contains("auto_validate"));

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for path in REPORT_CODE {
        let before = files.len();
        sources(&root.join(path), &mut files);
        assert!(files.len() > before, "{path} has no source files");
    }
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        // Test modules inside a source file may name real steps.
        let text = text.split("#[cfg(test)]").next().unwrap_or_default();
        for name in &names {
            for quoted in [
                format!("\"{name}\""),
                format!("'{name}'"),
                format!("`{name}`"),
            ] {
                assert!(
                    !text.contains(&quoted),
                    "{} checks for {quoted}",
                    file.display()
                );
            }
        }
    }
}
