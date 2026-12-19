//! Resolve native print markers after pagination. Only the renderer creates
//! pipeline-pdf links (the report sanitizer rejects this scheme). Their
//! rectangles give both ends of each link even across wrapped headings,
//! multi-page contents and tables. No text extraction or page estimates.
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use std::collections::BTreeMap;
use std::fmt::Write;

struct Position {
    page: ObjectId,
    number: u32,
    rect: [f32; 4],
}

#[derive(Default)]
struct Finding {
    title: String,
    rows: Vec<Position>,
    heading: Option<Position>,
}

#[derive(Default)]
pub(super) struct Navigation {
    links: BTreeMap<ObjectId, Vec<Object>>,
    references: BTreeMap<ObjectId, String>,
    contents: Option<ObjectId>,
}

fn marker(pdf: &Document, annotation: &Dictionary) -> Option<tauri::Url> {
    let action = annotation.get_deref(b"A", pdf).ok()?.as_dict().ok()?;
    let uri = action.get_deref(b"URI", pdf).ok()?.as_str().ok()?;
    if !uri.starts_with(b"pipeline-pdf://") {
        return None;
    }
    tauri::Url::parse(std::str::from_utf8(uri).ok()?).ok()
}

fn position(
    pdf: &Document,
    annotation: &Dictionary,
    page: ObjectId,
    number: u32,
) -> Option<Position> {
    let rect = annotation.get_deref(b"Rect", pdf).ok()?.as_array().ok()?;
    let [left, bottom, right, top] = rect.as_slice() else {
        return None;
    };
    Some(Position {
        page,
        number,
        rect: [
            left.as_float().ok()?,
            bottom.as_float().ok()?,
            right.as_float().ok()?,
            top.as_float().ok()?,
        ],
    })
}

fn link(rect: [f32; 4], destination: Object) -> Object {
    dictionary! {
        "Type" => "Annot", "Subtype" => "Link", "Dest" => destination,
        "Rect" => rect.into_iter().map(Object::Real).collect::<Vec<_>>(),
        "Border" => vec![0.into(), 0.into(), 0.into()],
    }
    .into()
}

fn page_top(page: ObjectId) -> Object {
    Object::Array(vec![page.into(), "FitH".into(), 792.into()])
}

impl Navigation {
    pub(super) fn collect(
        pdf: &mut Document,
        pages: &BTreeMap<u32, ObjectId>,
    ) -> lopdf::Result<Self> {
        let mut findings = BTreeMap::<usize, Finding>::new();
        // Marker annotations leave every page. A tagged PDF (WebView2) still
        // refers to them from its structure tree, so pruning keeps them;
        // drop their actions so no internal URI survives in the file.
        let mut markers = Vec::new();
        for (&number, &page) in pages {
            let Ok(annotations) = pdf
                .get_dictionary(page)?
                .get_deref(b"Annots", pdf)
                .and_then(Object::as_array)
            else {
                continue;
            };
            let mut keep = Vec::new();
            for item in annotations {
                let annotation = pdf.dereference(item)?.1.as_dict()?;
                let Some(url) = marker(pdf, annotation) else {
                    keep.push(item.clone());
                    continue;
                };
                if let Object::Reference(id) = item {
                    markers.push(*id);
                }
                let Some(pos) = position(pdf, annotation, page, number) else {
                    continue;
                };
                let Ok(index) = url.path().trim_start_matches('/').parse::<usize>() else {
                    continue;
                };
                let finding = findings.entry(index).or_default();
                match url.host_str() {
                    Some("contents") => {
                        if let Some((_, title)) = url.query_pairs().find(|(key, _)| key == "title")
                        {
                            finding.title = title.into_owned();
                        }
                        finding.rows.push(pos);
                    }
                    Some("finding") => finding.heading = Some(pos),
                    _ => {}
                }
            }
            if keep.len() != annotations.len() {
                pdf.get_dictionary_mut(page)?.set("Annots", keep);
            }
        }
        for id in markers {
            if let Ok(annotation) = pdf.get_object_mut(id).and_then(Object::as_dict_mut) {
                annotation.remove(b"A");
            }
        }
        let mut result = Self::default();
        let mut outline = vec![];
        for finding in findings.into_values() {
            let (Some(head), Some(first)) = (finding.heading, finding.rows.first()) else {
                continue;
            };
            result.contents.get_or_insert(first.page);
            let dest = Object::Array(vec![
                head.page.into(),
                "XYZ".into(),
                0.into(),
                (head.rect[3] + 12.).into(),
                Object::Null,
            ]);
            outline.push((finding.title, dest.clone()));
            result
                .links
                .entry(head.page)
                .or_default()
                .push(link(head.rect, page_top(first.page)));
            let [_, bottom, right, top] = first.rect;
            // Right-align Helvetica digits with the Page heading. Keep the
            // reference on the first line when the title wraps.
            let x = right - head.number.to_string().len() as f32 * 9. * 0.556;
            let y = top - ((top - bottom) / 2. + 3.).min(12.);
            let text = result.references.entry(first.page).or_default();
            writeln!(text, "1 0 0 1 {x:.2} {y:.2} Tm ({}) Tj", head.number).unwrap();
            for row in finding.rows {
                result
                    .links
                    .entry(row.page)
                    .or_default()
                    .push(link(row.rect, dest.clone()));
            }
        }
        if let Some(page) = result.contents {
            outline.insert(0, ("Contents".into(), page_top(page)));
            add_outline(pdf, outline)?;
            // Discard the original, now unreachable URI actions as well.
            pdf.prune_objects();
        }
        Ok(result)
    }

    pub(super) fn decorate(
        &mut self,
        pdf: &mut Document,
        page: ObjectId,
        font: &str,
    ) -> lopdf::Result<String> {
        let mut text = String::new();
        if let Some(contents) = self.contents {
            if page != contents {
                writeln!(text,"BT /{font} 9 Tf 0.11 0.14 0.19 rg 59 761 Td (Pipeline) Tj ET\nBT /{font} 9 Tf 0.13 0.30 0.73 rg 517 761 Td (Contents) Tj ET\n0.81 0.84 0.88 RG 0.5 w 59 753 m 553 753 l S").unwrap();
                self.links
                    .entry(page)
                    .or_default()
                    .push(link([513., 757., 553., 772.], page_top(contents)));
            }
            if let Some(rows) = self.references.get(&page) {
                writeln!(text, "BT /{font} 9 Tf 0.32 0.37 0.44 rg\n{rows}ET").unwrap();
            }
        }
        if let Some(links) = self.links.remove(&page) {
            let mut annotations = pdf
                .get_dictionary(page)?
                .get_deref(b"Annots", pdf)
                .and_then(Object::as_array)
                .cloned()
                .unwrap_or_default();
            annotations.extend(
                links
                    .into_iter()
                    .map(|item| Object::Reference(pdf.add_object(item))),
            );
            pdf.get_dictionary_mut(page)?.set("Annots", annotations);
        }
        Ok(text)
    }
}

// lopdf's page-only bookmarks cannot distinguish two findings on one page.
// Use the same precise destination for a bookmark and its contents entry.
fn add_outline(pdf: &mut Document, entries: Vec<(String, Object)>) -> lopdf::Result<()> {
    let parent = pdf.new_object_id();
    let ids: Vec<_> = entries.iter().map(|_| pdf.new_object_id()).collect();
    for (i, (title, dest)) in entries.into_iter().enumerate() {
        let mut item =
            dictionary! {"Parent" => parent, "Title" => lopdf::text_string(&title), "Dest" => dest};
        if i > 0 {
            item.set("Prev", ids[i - 1]);
        }
        if let Some(next) = ids.get(i + 1) {
            item.set("Next", *next);
        }
        pdf.objects.insert(ids[i], item.into());
    }
    pdf.objects.insert(parent,dictionary! {"Type" => "Outlines", "First" => ids[0], "Last" => ids[ids.len()-1], "Count" => ids.len() as i64}.into());
    pdf.catalog_mut()?.set("Outlines", parent);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_positions_resolve_to_page_numbers_and_precise_internal_links() {
        let mut pdf = Document::with_version("1.5");
        let pages = pdf.new_object_id();
        let annot = |uri: &str, top: i32| {
            Object::Dictionary(dictionary! {
                "Subtype" => "Link",
                "Rect" => vec![60.into(), (top-14).into(), 550.into(), top.into()],
                "A" => dictionary! {"S" => "URI", "URI" => Object::string_literal(uri)}
            })
        };
        let mut wrapped = annot("pipeline-pdf://contents/0?title=01%20R%26D", 700);
        wrapped
            .as_dict_mut()
            .unwrap()
            .set("Rect", vec![60.into(), 670.into(), 550.into(), 700.into()]);
        let first = pdf.add_object(wrapped);
        let end = pdf.add_object(annot("pipeline-pdf://finding/0", 310));
        let contents = pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "Annots" => vec![first.into(), annot("https://example.org/", 400)]
        });
        let findings = pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Annots" => vec![end.into()]
        });
        pdf.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![contents.into(),findings.into()], "Count" => 2
            }
            .into(),
        );
        let root = pdf.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
        pdf.trailer.set("Root", root);
        let ids = pdf.get_pages();
        let mut nav = Navigation::collect(&mut pdf, &ids).unwrap();
        let page = nav.decorate(&mut pdf, contents, "F1").unwrap();
        // The page number follows the first line of the two-line title.
        assert!(page.contains("688.00 Tm (2) Tj"));
        let links = pdf.get_page_annotations(contents).unwrap();
        assert_eq!(links.len(), 2);
        assert!(links[0].has(b"A"));
        let dest = links[1].get(b"Dest").unwrap().as_array().unwrap();
        assert_eq!(dest[0].as_reference().unwrap(), findings);
        assert_eq!(dest[3].as_float().unwrap(), 322.);
        assert_eq!(pdf.get_toc().unwrap().toc[1].title, "01 R&D");
        nav.decorate(&mut pdf, findings, "F1").unwrap();
        for annotation in pdf.get_page_annotations(findings).unwrap() {
            let dest = annotation.get(b"Dest").unwrap().as_array().unwrap();
            assert_eq!(dest[0].as_reference().unwrap(), contents);
        }
    }
    #[test]
    fn a_marker_the_structure_tree_keeps_loses_its_internal_uri() {
        let mut pdf = Document::with_version("1.5");
        let pages = pdf.new_object_id();
        let marker = |uri: &str| {
            Object::Dictionary(dictionary! {
                "Subtype" => "Link",
                "Rect" => vec![60.into(), 600.into(), 550.into(), 614.into()],
                "A" => dictionary! {"S" => "URI", "URI" => Object::string_literal(uri)}
            })
        };
        let row = pdf.add_object(marker("pipeline-pdf://contents/0?title=01%20Scope"));
        let heading = pdf.add_object(marker("pipeline-pdf://finding/0"));
        let page = pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Annots" => vec![row.into(), heading.into()]
        });
        pdf.objects.insert(
            pages,
            dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1}.into(),
        );
        // WebView2 tags its PDFs: Link elements refer to each annotation.
        let tree = pdf.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => vec![
                dictionary! {"Type" => "OBJR", "Obj" => row}.into(),
                dictionary! {"Type" => "OBJR", "Obj" => heading}.into(),
            ]
        });
        let root = pdf.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages, "StructTreeRoot" => tree
        });
        pdf.trailer.set("Root", root);
        let ids = pdf.get_pages();
        Navigation::collect(&mut pdf, &ids).unwrap();
        let mut bytes = Vec::new();
        pdf.save_to(&mut bytes).unwrap();
        assert!(!bytes
            .windows(b"pipeline-pdf://".len())
            .any(|s| s == b"pipeline-pdf://"));
    }
}
