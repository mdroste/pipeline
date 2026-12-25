//! What a researcher reads back from the studio: build messages and referee
//! comments.
use super::super::super::record;
use super::*;

fn report(f: &Fixture, name: &str, paragraphs: usize) -> String {
    let text = (1..=paragraphs)
        .map(|n| format!("Comment paragraph {n}."))
        .collect::<Vec<_>>()
        .join("\n\n");
    paper(f, name, &text).revision.unwrap().id
}

#[test]
fn a_fatal_error_survives_hundreds_of_warnings_ahead_of_it() {
    let log = format!(
        "{}./main.tex:3: Undefined control sequence\n! Emergency stop.\n",
        "Underfull \\hbox (badness 10000) in paragraph\n".repeat(600)
    );
    let messages = parse_diagnostics(&log);
    assert_eq!(messages.len(), 500);
    assert_eq!(messages[0].message, "Undefined control sequence");
    assert_eq!(messages[0].path.as_deref(), Some("main.tex"));
    assert_eq!(messages[1].message, "! Emergency stop.");
    assert!(messages[2].message.starts_with("Underfull"));
    assert_eq!(
        messages[499].message,
        "103 more build messages are not shown."
    );
}

#[test]
fn a_short_log_keeps_every_message_and_no_note() {
    let messages = parse_diagnostics("LaTeX Warning: one\n! Fatal\nLaTeX Warning: two\n");
    let order: Vec<_> = messages.iter().map(|m| m.message.as_str()).collect();
    assert_eq!(
        order,
        ["! Fatal", "LaTeX Warning: one", "LaTeX Warning: two"]
    );
}

#[test]
fn a_new_referee_comment_shows_what_its_response_still_lacks() {
    let f = fixture();
    let revision = report(&f, "report.md", 2);
    let comments = preview_report(&f.store, &f.ws, &revision).unwrap().comments;
    let imported = import_report(&f.store, &f.ws, &revision, comments).unwrap();
    let flags = imported[0]["body"]["flags"].as_array().unwrap();
    assert!(!flags.is_empty(), "{imported}");
    let id = imported[0]["id"].as_str().unwrap();
    let letter = export_responses(&f.store, &f.ws, &[id.into()], "markdown").unwrap();
    assert_eq!(letter["warnings"].as_array().unwrap().len(), flags.len());
}

#[test]
fn the_letter_follows_comment_numbers_whatever_the_click_order() {
    let f = fixture();
    let revision = report(&f, "report.md", 12);
    let comments = preview_report(&f.store, &f.ws, &revision).unwrap().comments;
    let imported = import_report(&f.store, &f.ws, &revision, comments).unwrap();
    let clicked: Vec<String> = imported
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    let letter = export_responses(&f.store, &f.ws, &clicked, "markdown").unwrap();
    let text = letter["text"].as_str().unwrap();
    let at = |n: u32| text.find(&format!("## Comment {n}\n")).unwrap();
    assert!((1..12).all(|n| at(n) < at(n + 1)), "{text}");
    for (number, id) in (1..=12).rev().zip(&clicked) {
        let saved = record(&f.store, &f.ws, id, "response").unwrap();
        assert_eq!(saved.body["decision"]["number"], number.to_string());
    }
}

#[test]
fn equal_comment_numbers_follow_their_place_in_the_report() {
    let f = fixture();
    let first = report(&f, "first.md", 2);
    let second = report(&f, "second.md", 3);
    let import = |revision: &str, keep: usize| {
        let mut comments = preview_report(&f.store, &f.ws, revision).unwrap().comments;
        let mut comment = comments.remove(keep);
        comment.number = "R1.10".into();
        let text = comment.text.clone();
        let imported = import_report(&f.store, &f.ws, revision, vec![comment]).unwrap();
        (imported[0]["id"].as_str().unwrap().to_string(), text)
    };
    let (later, later_text) = import(&second, 2);
    let (earlier, earlier_text) = import(&first, 0);
    let mut plain = preview_report(&f.store, &f.ws, &first).unwrap().comments;
    let mut lower = plain.remove(1);
    lower.number = "R1.2".into();
    let lower = import_report(&f.store, &f.ws, &first, vec![lower]).unwrap();
    let selected = [later, earlier, lower[0]["id"].as_str().unwrap().to_string()];
    let letter = export_responses(&f.store, &f.ws, &selected, "markdown").unwrap();
    let text = letter["text"].as_str().unwrap();
    assert!(text.find("## Comment R1.2\n").unwrap() < text.find("## Comment R1.10\n").unwrap());
    assert!(text.find(&earlier_text).unwrap() < text.find(&later_text).unwrap());
}
