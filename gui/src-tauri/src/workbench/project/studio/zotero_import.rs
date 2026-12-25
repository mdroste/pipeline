//! Adds references chosen in Zotero to a project's bibliography file. The file
//! stays the source of the references: entries go at its end, what is there
//! keeps its text and order, and the change is an ordinary project edit that
//! can be undone.
use super::super::{id, Store, WorkbenchError, WorkbenchResult};
use super::{editor_file, parse_bibtex, studio_mutate, BibEntry, StudioAction, StudioMutation};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// What an import did to the bibliography.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroImport {
    pub path: String,
    /// Citation keys added at the end of the file.
    pub added: Vec<String>,
    /// The keys the file already has for the others, by key or by DOI.
    pub present: Vec<String>,
}

fn doi(entry: &BibEntry) -> Option<String> {
    let doi = entry.fields.get("doi")?.trim().to_ascii_lowercase();
    let doi = doi
        .trim_start_matches("https://doi.org/")
        .trim_start_matches("http://dx.doi.org/");
    (!doi.is_empty()).then(|| doi.to_string())
}

/// `current` with the references it lacks after everything it holds.
fn merged(current: &str, incoming: &str) -> WorkbenchResult<(String, Vec<String>, Vec<String>)> {
    // A file the parser can't read is scanned for keys, so its entries still
    // count as there. BibTeX treats keys that differ only by case as one.
    let held = parse_bibtex(current);
    let mut keys: BTreeSet<String> = match &held {
        Ok(entries) => entries.iter().map(|e| e.key.to_lowercase()).collect(),
        Err(_) => crate::regex_cache::regex(r#"@[A-Za-z]+\s*[{(]\s*([^\s,{}()"]+)\s*,"#)
            .captures_iter(current)
            .map(|found| found[1].to_lowercase())
            .collect(),
    };
    // Each DOI with the key to cite it by.
    let mut dois: BTreeMap<String, String> = held
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| Some((doi(&entry)?, entry.key)))
        .collect();
    let (mut added, mut present, mut entries) = (Vec::new(), Vec::new(), Vec::new());
    for entry in parse_bibtex(incoming)? {
        let known = doi(&entry).and_then(|doi| match dois.entry(doi) {
            std::collections::btree_map::Entry::Occupied(held) => Some(held.get().clone()),
            std::collections::btree_map::Entry::Vacant(free) => {
                free.insert(entry.key.clone());
                None
            }
        });
        if let Some(held) = known {
            present.push(held);
        } else if !keys.insert(entry.key.to_lowercase()) {
            present.push(entry.key);
        } else {
            entries.push(entry.raw.trim().replace("\r\n", "\n"));
            added.push(entry.key);
        }
    }
    if added.is_empty() {
        return Ok((current.to_string(), added, present));
    }
    let mut addition = String::new();
    if !current.is_empty() {
        addition.push_str(if current.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        });
    }
    addition.push_str(&entries.join("\n\n"));
    addition.push('\n');
    if current.contains("\r\n") {
        addition = addition.replace('\n', "\r\n");
    }
    Ok((format!("{current}{addition}"), added, present))
}

/// Adds `bibtex` to the `.bib` file at `path`, creating the file if there is
/// none, in the project or in the edit copy named by `checkpoint_id`.
pub fn add_references(
    store: &Store,
    ws: &str,
    checkpoint_id: Option<&str>,
    path: &str,
    bibtex: &str,
) -> WorkbenchResult<ZoteroImport> {
    if !path.to_ascii_lowercase().ends_with(".bib") {
        return Err(WorkbenchError::invalid("Choose a .bib file"));
    }
    let existing = match editor_file(store, ws, checkpoint_id, path) {
        Ok(file) => Some(file),
        Err(error) if error.code == "file_missing" => None,
        Err(error) => return Err(error),
    };
    let current = existing.as_ref().map_or("", |file| file.content.as_str());
    let (content, added, present) = merged(current, bibtex)?;
    if !added.is_empty() {
        let checkpoint_id = checkpoint_id.map(str::to_owned);
        let path = path.to_string();
        let action = match &existing {
            Some(file) => StudioAction::SaveText {
                checkpoint_id,
                path,
                expected_hash: file.hash.clone(),
                content,
            },
            None => {
                use base64::Engine as _;
                StudioAction::CreateFile {
                    checkpoint_id,
                    path,
                    base64: base64::engine::general_purpose::STANDARD.encode(content),
                }
            }
        };
        studio_mutate(
            store,
            StudioMutation {
                workspace_id: ws.into(),
                operation_id: id("zotero-import")?,
                action,
            },
        )?;
    }
    Ok(ZoteroImport {
        path: path.into(),
        added,
        present,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZOTERO: &str = "\n@article{card_minimum_1994,\n\ttitle = {Minimum {Wages}},\n\tdoi = {10.1257/aer.84.4.772},\n\tyear = {1994},\n}\n\n@book{Angrist2009,\n\ttitle = {Mostly Harmless},\n}\n";

    #[test]
    fn references_go_after_everything_the_file_holds() {
        let kept = "% my notes\n@string{aer = \"AER\"}\n@article{z, title={Z}}\n@article{angrist2009, title={Mine}}";
        let (text, added, present) = merged(kept, ZOTERO).unwrap();
        assert!(text.starts_with(kept), "nothing there moves or changes");
        assert_eq!(added, ["card_minimum_1994"]);
        assert_eq!(present, ["Angrist2009"], "keys are one across case");
        assert!(text.ends_with("\tyear = {1994},\n}\n"));
        assert_eq!(parse_bibtex(&text).unwrap().len(), 3);
        // Once more changes nothing.
        let (again, added, _) = merged(&text, ZOTERO).unwrap();
        assert_eq!((again, added.len()), (text, 0));
    }

    #[test]
    fn the_same_paper_under_another_key_and_a_broken_entry_count_as_there() {
        let kept = "@article{ck94, doi={https://doi.org/10.1257/AER.84.4.772}}\r\n";
        let (text, added, present) = merged(kept, ZOTERO).unwrap();
        assert_eq!(
            (added, present),
            (vec!["Angrist2009".to_string()], vec!["ck94".to_string()]),
            "it is cited by the key the file has"
        );
        assert!(
            !text.replace("\r\n", "").contains('\n'),
            "line endings match"
        );
        // A draft entry that is commented out can't be cited yet.
        let kept = "% @book{Angrist2009, title={Mine}}\n@article{card(1994), title={C}}\n";
        let (text, added, _) = merged(kept, "@book{Angrist2009, title={M}}").unwrap();
        assert!(text.starts_with(kept));
        assert_eq!(added, ["Angrist2009"]);
        assert!(merged(&text, "@article{Card(1994), title={C}}")
            .unwrap()
            .1
            .is_empty());
        // The parser stops at the open brace; the key is still found.
        let broken = "@book{Angrist2009, title={Unclosed\n";
        let (text, _, present) = merged(broken, ZOTERO).unwrap();
        assert!(text.starts_with(broken));
        assert_eq!(present, ["Angrist2009"]);
    }
}
