//! The edit list as Markdown, for exports, the CLI, and Tasks. Pipeline's own
//! reader draws the structured list instead. Passages are block quotes, so they
//! wrap and typeset like the document; the exact text to insert is in the
//! structured list.
use crate::models::{DocumentEdit, EditSet};

/// `text` on one line, cut at a word near `limit` characters.
pub(super) fn clip(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= limit {
        return flat;
    }
    let cut: String = flat.chars().take(limit).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", &cut[..end])
}

/// A passage quoted from the document. Every line stays inside the quote, and
/// a comment in the source can't pass for one of Pipeline's own markers.
fn quote(text: &str) -> String {
    let mut quoted = String::new();
    for line in text.trim().replace("<!--", "&lt;!--").lines() {
        quoted.push_str(format!("> {line}").trim_end());
        quoted.push('\n');
    }
    quoted.push('\n');
    quoted
}

// Explanatory prose is escaped for display; quoted passages are not.
fn prose(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut escaped = String::new();
    for character in flat.chars() {
        if "\\`*_{}[]<>#!|$".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn place(page: Option<u32>, section: &str) -> String {
    match (page, section.is_empty()) {
        (Some(page), true) => format!("p. {page}"),
        (Some(page), false) => format!("{}, p. {page}", prose(section)),
        (None, _) => prose(section),
    }
}

fn change(original: &str, replacement: &str) -> String {
    if replacement.is_empty() {
        return format!("**Delete**\n\n{}", quote(original));
    }
    format!(
        "**Original**\n\n{}**Suggested**\n\n{}",
        quote(original),
        quote(replacement)
    )
}

fn edit(number: usize, edit: &DocumentEdit, set: &EditSet) -> String {
    let place = place(edit.page, &edit.section);
    let heading = if edit.title.is_empty() {
        place.clone()
    } else {
        prose(&edit.title)
    };
    let mut details = Vec::new();
    if !edit.title.is_empty() {
        details.push(place);
    }
    if !edit.kind.is_empty() {
        details.push(prose(&edit.kind));
    }
    if edit.optional {
        details.push("Optional".into());
    }
    details.retain(|detail| !detail.is_empty());
    let mut text = format!("### {number}. {heading}\n\n");
    if !details.is_empty() {
        text.push_str(&format!("{}\n\n", details.join(" · ")));
    }
    text.push_str(&change(&edit.original, &edit.replacement));
    for other in &edit.more {
        text.push_str(&format!(
            "**Also at {}**\n\n",
            self::place(other.page, &other.section)
        ));
        text.push_str(&change(&other.original, &other.replacement));
    }
    text.push_str(&format!("{}\n\n", prose(&edit.reason)));
    let companions: Vec<_> = set
        .edits
        .iter()
        .enumerate()
        .filter(|(_, companion)| edit.requires.contains(&companion.id))
        .map(|(index, _)| (index + 1).to_string())
        .collect();
    if !companions.is_empty() {
        text.push_str(&format!(
            "Accept together with edit {}.\n\n",
            companions.join(", ")
        ));
    }
    text
}

pub(super) fn report(set: &EditSet) -> Result<String, String> {
    let mut report = String::new();
    if !set.repeats.is_empty() {
        report.push_str("## Repeated sentences\n\n");
        for row in &set.repeats {
            let pages: Vec<_> = row.pages.iter().map(u32::to_string).collect();
            let pages = if pages.is_empty() {
                String::new()
            } else {
                format!(" (pp. {})", pages.join(", "))
            };
            report.push_str(&format!(
                "{}{} {} times{pages}.\n\n",
                quote(&row.text),
                match row.following {
                    0 => "Appears".to_string(),
                    1 => "With the sentence after it, appears".to_string(),
                    more => format!("With the {more} sentences after it, appears"),
                },
                row.count
            ));
        }
    }
    report.push_str("## Suggested edits\n\n");
    if set.edits.is_empty() {
        report.push_str("No edits met the review standard in the material the editors read.\n\n");
    }
    for (index, item) in set.edits.iter().enumerate() {
        report.push_str(&edit(index + 1, item, set));
    }
    if !set.questions.is_empty() {
        report.push_str("## Questions for you\n\n");
        for item in &set.questions {
            let place = place(item.page, &item.section);
            if !place.is_empty() {
                report.push_str(&format!("**{place}**\n\n"));
            }
            report.push_str(&quote(&item.original));
            report.push_str(&format!("{}\n\n", prose(&item.question)));
        }
    }
    if report.len() > crate::safety::MAX_EXPANDED_PROMPT_BYTES {
        return Err("Editorial report exceeds the text safety limit".into());
    }
    Ok(report)
}
