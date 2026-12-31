//! File names, links and DOIs in messages, copied as they were written.
//!
//! A file name with a space can't be told from two words, so only its last
//! word is found.

use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// How many are kept, the most recently mentioned first.
const MOST: usize = 60;

static KIND: LazyLock<regex::Regex> = LazyLock::new(|| {
    // Older Wiley DOIs, as in 10.1002/(SICI)1099-1255(199601)11:1<1::AID-JAE380>3.0.CO;2-1,
    // are the only ones that hold angle brackets.
    regex::Regex::new(
        r#"(?x)
        https?://[^\s"'`<>\]]+
        | \b10\.\d{4,9}/\(SICI\)[^\s"'`\]]+
        | \b10\.\d{4,9}/[^\s"'`<>\]]+
        | (?:\b[A-Za-z]:[\\/]|~/|/)?(?:[\w.-]+[\\/])*[\w-](?:[\w.-]*[\w-])?
          \.(?:tex|bib|sty|cls|pdf|docx?|md|do|ado|dta|csv|tsv|xlsx?|py|R|Rmd|qmd|jl|sh|ipynb|txt|log|png|jpe?g|svg|eps|parquet|json)\b
        "#,
    )
    .expect("a valid pattern")
});

/// Those in `messages`, then those of `earlier`, without repeats.
pub(super) fn add(messages: &[Value], earlier: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    let newest = messages
        .iter()
        .rev()
        .filter_map(|message| message["text"].as_str())
        .flat_map(mentioned);
    for one in newest.chain(earlier.iter().map(String::as_str)) {
        if found.len() == MOST {
            break;
        }
        if seen.insert(one) {
            found.push(one.to_owned());
        }
    }
    found
}

fn mentioned(text: &str) -> impl Iterator<Item = &str> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let found = KIND.find_at(text, from)?;
        let one = without_the_sentence(found.as_str());
        // What was cut off can hold the next one, as in "(link),(link)".
        from = found.start() + one.len();
        Some(one)
    })
}

/// The match without a closing bracket that opened before it, whatever follows
/// that bracket, or the punctuation of the sentence around it.
fn without_the_sentence(found: &str) -> &str {
    let mut open = Vec::new();
    let end = found.char_indices().find_map(|(at, letter)| {
        match letter {
            '(' => open.push(')'),
            '{' => open.push('}'),
            ')' | '}' if open.pop() != Some(letter) => return Some(at),
            _ => {}
        }
        None
    });
    found[..end.unwrap_or(found.len())].trim_end_matches(['.', ',', ';', ':', '!', '?', '*'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn found(text: &str) -> Vec<String> {
        add(&[json!({ "text": text })], &[])
    }

    #[test]
    fn a_name_is_copied_whole_and_without_its_sentence() {
        for whole in [
            "10.1016/S0304-3932(03)00029-1",
            "10.1257/aer.20180779",
            "10.1002/(SICI)1099-1255(199601)11:1<1::AID-JAE380>3.0.CO;2-1",
            "https://doi.org/10.1016/0304-405X(94)90034-5",
            "https://en.wikipedia.org/wiki/Difference_(mathematics)",
            "https://example.org/data?year=2020&state=CA",
            "/Users/me/proj/main.tex",
            "~/proj/a.b/c.d.csv",
            "../tables/table1.tex",
            r"C:\work\data\panel.dta",
            "my.paper.v2.tex",
            "code/clean-panel.do",
        ] {
            for sentence in [
                format!("See {whole}."),
                format!("It is there ({whole}), as before."),
                format!("doi = {{{whole}}},"),
                format!("Run `{whole}` first"),
                format!("**{whole}**"),
                whole.to_owned(),
            ] {
                assert_eq!(found(&sentence), [whole], "{sentence}");
            }
        }
    }

    #[test]
    fn each_one_in_a_list_is_found() {
        assert_eq!(
            found("[a](https://a.org/x),[b](https://b.org/y_(z)) and \\input{tables/one.tex}"),
            ["https://a.org/x", "https://b.org/y_(z)", "tables/one.tex"]
        );
        assert!(found("Nothing here, e.g. a mean of 3.5 (see above).").is_empty());
    }

    #[test]
    fn the_newest_come_first_and_the_oldest_give_way() {
        let message = |n: usize| json!({"text": format!("Read t{n}.csv and t0.csv")});
        let earlier = add(&(1..50).map(message).collect::<Vec<_>>(), &[]);
        assert_eq!(earlier[..3], ["t49.csv", "t0.csv", "t48.csv"]);
        let all = add(&(50..80).map(message).collect::<Vec<_>>(), &earlier);
        assert_eq!(all.len(), MOST);
        assert_eq!(all[..2], ["t79.csv", "t0.csv"]);
        assert_eq!(all[MOST - 1], "t21.csv");
        assert_eq!(all.iter().filter(|one| *one == "t0.csv").count(), 1);
    }
}
