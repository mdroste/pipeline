//! Structural targets supplement lexical page matches only for a checking
//! step whose selectors include structure. A label can have several targets.
use super::references;
use crate::document_bundle::{DocumentBundle, MAX_DOCUMENT_BUNDLE_BYTES};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

#[derive(Default)]
pub(crate) struct Anchors {
    by_id: BTreeMap<String, u32>,
    titles: BTreeMap<String, BTreeSet<u32>>,
    linked: BTreeMap<u32, BTreeSet<u32>>,
    assets: BTreeMap<u32, (String, String)>,
}

impl Anchors {
    pub fn read(path: &str) -> Result<Self, String> {
        let mut buf = Vec::new();
        crate::safety::open_regular_file(std::path::Path::new(path))?
            .take(MAX_DOCUMENT_BUNDLE_BYTES as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        if buf.len() > MAX_DOCUMENT_BUNDLE_BYTES {
            return Err("Document index exceeds the size limit".into());
        }
        let bundle: DocumentBundle = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
        bundle.validate()?;
        Ok(Self::from_bundle(&bundle))
    }

    pub fn from_bundle(bundle: &DocumentBundle) -> Self {
        let mut index = Self::default();
        for asset in &bundle.assets {
            if let Some(p) = asset.page {
                index.by_id.insert(asset.id.clone(), p);
                if asset.kind == "page" {
                    index
                        .assets
                        .insert(p, (asset.id.clone(), asset.rel_path.clone()));
                }
            }
        }
        for node in &bundle.nodes {
            let Some(p) = node.page else { continue };
            index.by_id.insert(node.id.clone(), p);
            if let Some(number) = &node.number {
                let key =
                    format!("{} {}", node.kind, number.trim_matches(['(', ')'])).to_lowercase();
                index.titles.entry(key).or_default().insert(p);
            }
            if matches!(node.kind.as_str(), "section" | "caption" | "footnote") {
                for label in references(&node.text).take(3) {
                    index.titles.entry(label).or_default().insert(p);
                }
            }
        }
        for edge in &bundle.links {
            if let (Some(&a), Some(&b)) =
                (index.by_id.get(&edge.from_id), index.by_id.get(&edge.to_id))
            {
                index.linked.entry(a).or_default().insert(b);
                index.linked.entry(b).or_default().insert(a);
            }
        }
        index
    }

    pub(super) fn targets(&self, label: &str) -> impl Iterator<Item = u32> + '_ {
        self.titles
            .get(label)
            .into_iter()
            .flatten()
            .copied()
            .take(8)
    }
    pub(super) fn related(&self, p: u32) -> impl Iterator<Item = u32> + '_ {
        self.linked.get(&p).into_iter().flatten().copied().take(12)
    }
    pub fn locate(&self, e: &Value) -> impl Iterator<Item = u32> + '_ {
        let ids = ["asset_id", "node_id"]
            .map(|key| e[key].as_str().and_then(|id| self.by_id.get(id)).copied());
        ids.into_iter().flatten()
    }

    /// Problems with one evidence item's document IDs. Each note names the
    /// ID, so notes from different comments stay distinct and actionable.
    pub fn locator_notes(&self, e: &Value) -> Vec<String> {
        let page = page_of(e);
        let mut notes = Vec::new();
        for field in ["asset_id", "node_id"] {
            let Some(raw) = e[field].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let id: String = raw.chars().take(120).collect();
            match self.by_id.get(raw) {
                None => notes.push(format!(
                    "{field} '{id}' is not in the document index. Check the original."
                )),
                Some(p) if page.is_some_and(|x| x != *p) => notes.push(format!(
                    "Conflicting locator. {field} '{id}' points to page {p}, not page {}.",
                    page.unwrap_or_default()
                )),
                _ => {}
            }
        }
        notes
    }

    /// The page renders for one evidence item's cited and located pages.
    pub fn page_assets(&self, e: &Value) -> Vec<String> {
        page_of(e)
            .into_iter()
            .chain(self.locate(e))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|p| {
                let (id, path) = self.assets.get(&p)?;
                (id.len() + path.len() <= 512).then(|| format!("Page {p} · {id} · {path}"))
            })
            .collect()
    }
}

fn page_of(e: &Value) -> Option<u32> {
    e["page"]
        .as_u64()
        .and_then(|p| u32::try_from(p).ok())
        .filter(|p| *p > 0)
}
