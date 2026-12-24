//! Which paragraph styles of a Word file are headings. Word gives a built-in
//! style an ID in its own language, such as `berschrift1`, but keeps its name
//! in English, and a style of the author's own can be based on one.

use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use std::collections::BTreeMap;

/// Heading levels, 1 to 6, by style ID.
pub(super) type HeadingStyles = BTreeMap<Vec<u8>, usize>;

/// A style based on this many others isn't one anybody made.
const DEEPEST: usize = 16;

#[derive(Default)]
struct Style {
    name: String,
    based_on: Vec<u8>,
    /// What `w:outlineLvl` says, when the style has one: None is body text.
    outline: Option<Option<usize>>,
}

/// The level `w:outlineLvl` gives, from 0 for the first to 9 for body text.
pub(super) fn outline_level(element: &BytesStart<'_>) -> Option<usize> {
    let value = element.try_get_attribute("w:val").ok().flatten()?;
    let level: usize = std::str::from_utf8(&value.value).ok()?.parse().ok()?;
    (level < 9).then(|| (level + 1).min(6))
}

/// The heading styles of `word/styles.xml`. Text that can't be read to its end
/// gives the styles before the problem.
pub(super) fn headings(xml: &str) -> HeadingStyles {
    let value = |element: &BytesStart<'_>, name: &str| {
        element
            .try_get_attribute(name)
            .ok()
            .flatten()
            .map(|value| value.value.into_owned())
            .unwrap_or_default()
    };
    let mut styles: BTreeMap<Vec<u8>, Style> = BTreeMap::new();
    let mut open: Option<(Vec<u8>, Style)> = None;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                if element.name().as_ref() == b"w:style" {
                    open = (value(&element, "w:type") == b"paragraph")
                        .then(|| (value(&element, "w:styleId"), Style::default()));
                } else if let Some((_, style)) = &mut open {
                    match element.name().as_ref() {
                        b"w:name" => {
                            style.name =
                                String::from_utf8_lossy(&value(&element, "w:val")).to_lowercase();
                        }
                        b"w:basedOn" => style.based_on = value(&element, "w:val"),
                        b"w:outlineLvl" => style.outline = Some(outline_level(&element)),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(element)) if element.name().as_ref() == b"w:style" => {
                styles.extend(open.take());
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let level = |id: &[u8]| {
        let mut style = styles.get(id)?;
        for _ in 0..DEEPEST {
            if let Some(level) = style.name.strip_prefix("heading ") {
                return level.trim().parse::<usize>().ok().map(|n| n.clamp(1, 6));
            }
            if let Some(level) = style.outline {
                return level;
            }
            style = styles.get(&style.based_on)?;
        }
        None
    };
    styles
        .keys()
        .filter_map(|id| Some((id.clone(), level(id)?)))
        .collect()
}
