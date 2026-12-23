use super::marks::FoundMark;
use super::versions::WrittenVersion;
use super::*;
use crate::models::{EditChoice, StepOutput};
use std::collections::HashMap;

/// The copy the steps read opens with an inventory; the saved document doesn't.
const PREAMBLE: &str = "## Document structure\n\n- 3 pages\n\n## Extracted document\n\nPipeline read this text from a file.\n\n";

const PAPER: &str = "\
# Class Size and Attendance

## Abstract

We study how class size affects attendance in 412 schools. Attendance rises by 2.3% when classes shrink.

<!-- PAGE 2 -->

We compare schools on either side of an enrollment cap. We describe the cap in Section ??. Our data cover 2009 to 2015.

## 1. Data

We link attendance records to class rosters. Attendance also reflects illness, weather, and transport. The estimates describe public schools (Table ??). We drop schools

$ ^{1} $The cap applied to every public school in the state from 2009 onward.

<!-- PAGE 3 -->

with fewer than 40 students because their rosters are incomplete.

## 2. Results

Attendance rises by 2.3% in smaller classes, with an interval of [1.1, 3.5]. The enrollment margin governs the response. Our estimates cannot rule out effects on test scores.

Attendance rises by 2.3% in smaller classes, with an interval of [1.1, 3.5].

## 3. Conclusion

We find that smaller classes raise attendance. The policy may matter less where classes are already small.

Figure 1. Attendance by class size

Notes: Each point is a school. The line plots a local average of attendance rates.
";

fn paper() -> String {
    format!("{PREAMBLE}{PAPER}")
}

fn found(paragraph: usize, quote: &str, words: &str, strength: &str) -> Value {
    json!({"paragraph": format!("P{paragraph}"), "quote": quote, "words": words,
        "pattern": "Stranded caveat", "strength": strength, "why": "It never says what follows.",
        "says": "Attendance has several causes."})
}

fn upstream(step: &str, item: Option<&str>, value: Value) -> UpstreamReport {
    UpstreamReport {
        step: step.into(),
        item: item.map(str::to_string),
        value,
    }
}

fn written(kind: &str, text: &str) -> Value {
    json!({"kind": kind, "text": text, "also_replaces": "", "source": ""})
}

/// The paragraph that has `words`.
fn number(words: &str) -> usize {
    passages::read(&paper())
        .iter()
        .find(|passage| passage.text.contains(words))
        .unwrap()
        .number
}

/// The marks step's product for `marks`, all from the first part.
fn marks(marks: Vec<Value>) -> Value {
    let parts = run(FIND, &Value::Null, &paper(), &[], Some(40)).unwrap();
    let name = parts["parts"][0]["id"].as_str().unwrap().to_string();
    run(
        MARKS,
        &Value::Null,
        &paper(),
        &[
            upstream("parts", None, parts),
            upstream("find", Some(&name), json!({"marks": marks})),
        ],
        Some(20),
    )
    .unwrap()
}

#[test]
fn paragraphs_keep_their_place_and_say_where_they_are() {
    let passages = passages::read(&paper());
    let by = |words: &str| {
        passages
            .iter()
            .find(|passage| passage.text.contains(words))
            .unwrap()
    };
    // The saved document, without the inventory, numbers them the same way.
    assert_eq!(passages, passages::read(PAPER));
    // A page break and a footnote don't split a sentence.
    let data = by("We link attendance");
    assert!(data
        .text
        .contains("We drop schools with fewer than 40 students because"));
    assert_eq!(data.section, "1. Data");
    let footnote = by("The cap applied");
    assert!(footnote.footnote && footnote.number == data.number + 1);
    // The abstract's heading also covers an introduction without one.
    assert_eq!(by("We study how").section, "Abstract");
    let note = by("Each point is");
    assert!(note.note);
    assert_eq!(note.section, "Figure 1");
    let last = data.sentences.len() - 1;
    assert_eq!(data.pages[0], Some(2));
    assert!(data.quote(&(last..last + 1)).starts_with("We drop schools"));
}

#[test]
fn lines_broken_into_paragraphs_are_one_sentence_again() {
    let source = "## 2. Results\n\nReported profits rise by 0.006 (s.e.\n\n0.003), while pay falls, with\n\nintervals that exclude zero. Sales do not change.\n\nWe estimate\n\n$$ y = x $$\n\nwhere x is the rate in each year.\n";
    let passages = passages::read(source);
    assert_eq!(
        passages[0].text,
        "Reported profits rise by 0.006 (s.e. 0.003), while pay falls, with intervals that exclude zero. Sales do not change."
    );
    // An equation between two halves keeps them apart.
    assert_eq!(passages[1].text, "where x is the rate in each year.");
}

/// The marks step's product for what each search found in the first part.
fn searched(searches: &[(&str, Vec<Value>)]) -> Value {
    let parts = run(FIND, &Value::Null, &paper(), &[], Some(40)).unwrap();
    let name = parts["parts"][0]["id"].as_str().unwrap().to_string();
    let mut reports = vec![upstream("parts", None, parts)];
    reports.extend(
        searches
            .iter()
            .map(|(step, marks)| upstream(step, Some(&name), json!({"marks": marks}))),
    );
    run(MARKS, &Value::Null, &paper(), &reports, Some(20)).unwrap()
}

#[test]
fn a_sentence_two_searches_stop_at_is_one_strong_mark() {
    let at = number("We link attendance");
    let caveat = "Attendance also reflects illness, weather, and transport.";
    let both = searched(&[
        (
            "caveats",
            vec![found(at, caveat, "also reflects", "likely")],
        ),
        (
            "wording",
            vec![found(
                at,
                caveat,
                "illness, weather, and transport",
                "likely",
            )],
        ),
    ]);
    let marks = both["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0]["strong"], true);
    assert_eq!(
        marks[0]["words"],
        json!(["also reflects", "illness, weather, and transport"])
    );
    // One search that marks a sentence twice agrees only with itself.
    let twice = searched(&[(
        "caveats",
        vec![
            found(at, caveat, "also reflects", "likely"),
            found(at, caveat, "transport", "likely"),
        ],
    )]);
    assert_eq!(twice["marks"].as_array().unwrap().len(), 1);
    assert_eq!(twice["marks"][0]["strong"], false);
}

#[test]
fn marks_from_different_searches_never_share_a_sentence() {
    let at = number("We link attendance");
    let (one, two, three) = (
        "We link attendance records to class rosters.",
        "Attendance also reflects illness, weather, and transport.",
        "The estimates describe public schools (Table ??).",
    );
    // The last search's mark spans the two marks the others made.
    let joined = searched(&[
        ("caveats", vec![found(at, one, "link", "likely")]),
        ("staging", vec![found(at, three, "describe", "likely")]),
        (
            "wording",
            vec![found(
                at,
                &format!("{one} {two} {three}"),
                "records",
                "likely",
            )],
        ),
    ]);
    let marks = joined["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0]["original"], format!("{one} {two} {three}"));
    assert_eq!(marks[0]["words"], json!(["link", "records", "describe"]));
}

#[test]
fn a_repeated_caveat_names_the_place_that_keeps_it() {
    let first = number("We link attendance");
    let again = number("We find that smaller");
    let quote = "The policy may matter less where classes are already small.";
    let caveat = |why: &str| {
        let mut mark = found(again, quote, "may matter less", "likely");
        mark["pattern"] = json!(REPEATED_CAVEAT);
        mark["why"] = json!(why);
        mark
    };
    let marked = searched(&[(
        "defensive",
        vec![caveat(&format!("P{first} explains this."))],
    )]);
    // The author sees a page, and the writer sees the passage that stays.
    assert_eq!(marked["marks"][0]["why"], "Page 2 explains this.");
    let batch = marked["batches"][0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(batch.contains("\nSaid elsewhere: We link attendance records"));

    let versions = run(
        VERSIONS,
        &Value::Null,
        &paper(),
        &[
            upstream("marks", None, marked),
            upstream(
                "rewrite",
                Some("Sentence 1"),
                json!({"marks": [{"id": "M1", "question": "", "versions": [written("cut", "")]}]}),
            ),
        ],
        Some(20),
    )
    .unwrap();
    // The checker sees it too, so it doesn't reject the cut as a lost limit.
    let batch = versions["batches"][0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(batch.contains("\nSaid elsewhere: We link attendance records"));

    // Without another place that says it, a repeat is only a claim.
    for why in [
        "It repeats an earlier limit.".to_string(),
        format!("P{again} explains this."),
        "P900 explains this.".to_string(),
    ] {
        let marked = searched(&[("defensive", vec![caveat(&why)])]);
        assert_eq!(marked["marks"], json!([]), "{why}");
        assert_eq!(marked["notes"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn a_reason_names_pages_and_never_paragraph_numbers() {
    let at = number("We link attendance");
    let other = number("We find that smaller");
    let quote = "We link attendance records to class rosters.";
    let mut mark = found(at, quote, "link", "likely");
    mark["why"] = json!(format!("P{other} and P{at} agree, unlike P900."));
    let marked = searched(&[("jargon", vec![mark])]);
    assert_eq!(
        marked["marks"][0]["why"],
        "Page 3 and this paragraph agree, unlike another paragraph."
    );
}

#[test]
fn deleting_an_empty_caveat_is_always_a_choice() {
    let at = number("We link attendance");
    let quote = "Attendance also reflects illness, weather, and transport.";
    let offered = |pattern: &str, versions: Vec<Value>| {
        let mut mark = found(at, quote, "also reflects", "strong");
        mark["pattern"] = json!(pattern);
        let marks = searched(&[("defensive", vec![mark])]);
        let written = json!({"marks": [{"id": "M1", "question": "", "versions": versions}]});
        let screened = run(
            VERSIONS,
            &Value::Null,
            &paper(),
            &[
                upstream("marks", None, marks),
                upstream("rewrite", Some("Sentence 1"), written),
            ],
            Some(20),
        )
        .unwrap();
        let kinds: Vec<String> = screened["marks"][0]["versions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|version| version["kind"].as_str().unwrap().to_string())
            .collect();
        let batch = screened["batches"][0][ITEM_TEXT_KEY].to_string();
        // The checker knows which words a version is meant to lose.
        assert!(batch.contains("Marked words: also reflects"));
        kinds
    };
    let say = |text: &str| written("say it", text);
    let three = vec![
        say("Pupils miss school when they are ill."),
        say("Weather keeps some pupils at home."),
        say("Some pupils have no way to get to school."),
    ];
    assert_eq!(
        offered("Stranded caveat", three.clone()),
        ["say it", "say it", "cut"]
    );
    // The writer's own cut stays where the writer put it.
    assert_eq!(
        offered(
            "Stranded caveat",
            vec![written("cut", ""), three[0].clone()]
        ),
        ["cut", "say it"]
    );
    assert_eq!(offered("Stand-in word", three).len(), 3);
}

#[test]
fn a_cut_is_added_only_when_no_fact_goes_with_it() {
    for (text, holds) in [
        ("The estimates describe public schools (Table ??).", false),
        ("We discuss this in Section \\ref{sec:data}.", false),
        ("Attendance rises by 2.3% in some schools.", true),
        ("Others find the same \\citep{smith}.", true),
        (
            "Rosters may be wrong\\footnote{We drop them.} in places.",
            true,
        ),
        ("The share $s$ may differ.", true),
    ] {
        assert_eq!(versions::holds_a_fact(text), holds, "{text}");
    }
}

#[test]
fn a_search_that_missed_a_part_is_named_in_the_notes() {
    let paragraph = "Attendance rises when classes shrink and falls when they grow. ".repeat(30);
    let source = format!("## 1. Data\n\n{}", format!("{paragraph}\n\n").repeat(12));
    let options = json!({ PART_WORDS_OPTION: 2_000 });
    let parts = run(FIND, &options, &source, &[], Some(10)).unwrap();
    let names: Vec<_> = parts["parts"].as_array().unwrap().iter().collect();
    assert_eq!(names.len(), 2);
    let name = |index: usize| names[index]["id"].as_str().unwrap().to_string();
    let none = json!({"marks": []});
    let reports = [
        upstream("parts", None, parts.clone()),
        upstream("caveats", Some(&name(0)), none.clone()),
        upstream("caveats", Some(&name(1)), none.clone()),
        upstream("staging", Some(&name(0)), none),
    ];
    let marked = run(MARKS, &Value::Null, &source, &reports, Some(20)).unwrap();
    assert_eq!(marked["not_read"], json!([]));
    assert_eq!(
        marked["notes"],
        json!([format!("{}: 1 search didn’t finish.", name(1))])
    );
}

#[test]
fn the_title_comes_from_the_document() {
    assert_eq!(
        passages::title(&paper().replace("Attendance\n\n## Abs", "Attendance?*\n\n## Abs")),
        Some("Class Size and Attendance?".into())
    );
    let latex = "\\documentclass{article}\n\\title[Short]{Class Size \\\\ and \\textbf{Attendance}\\thanks{We thank many.}}\n\\begin{document}\n";
    assert_eq!(
        passages::title(latex),
        Some("Class Size and Attendance".into())
    );
    for untitled in [
        "# 1. Data\n\nWe link.",
        "# Abstract\n\nWe link.",
        "We link.",
    ] {
        assert_eq!(passages::title(untitled), None);
    }
}

#[test]
fn a_paper_is_one_part_when_the_workflow_allows_it() {
    let paragraph = "Attendance rises when classes shrink and falls when they grow. ".repeat(30);
    let source = format!("## 1. Data\n\n{}", format!("{paragraph}\n\n").repeat(60));
    let count = |options: &Value| {
        let parts = run(FIND, options, &source, &[], Some(40)).unwrap();
        parts["parts"].as_array().unwrap().len()
    };
    let whole = json!({ PART_WORDS_OPTION: 40_000 });
    assert_eq!(count(&whole), 1);
    let parts = run(FIND, &whole, &source, &[], Some(40)).unwrap();
    assert_eq!(parts["parts"][0]["id"], "Whole document");
    assert!(count(&Value::Null) > 5);
}

#[test]
fn a_long_document_is_divided_within_the_steps_limit() {
    let paragraph = "Attendance rises when classes shrink and falls when they grow. ".repeat(30);
    let source = format!("## 1. Data\n\n{}", format!("{paragraph}\n\n").repeat(60));
    let passages = passages::read(&source);
    let words: usize = passages.iter().map(|passage| passage.words()).sum();
    let parts = passages::parts(&passages, 40, passages::PART_WORDS);
    assert!(parts.len() > 3 && parts.len() < words / 1_500);
    assert_eq!(passages::parts(&passages, 2, passages::PART_WORDS).len(), 2);
    for parts in [parts, passages::parts(&passages, 2, passages::PART_WORDS)] {
        assert_eq!(parts[0].start, 0);
        assert_eq!(parts.last().unwrap().end, passages.len());
        assert!(parts.windows(2).all(|pair| pair[0].end == pair[1].start));
    }
    assert!(run(FIND, &Value::Null, "# Title\n", &[], None).is_err());
}

#[test]
fn a_reader_gets_plain_paragraphs_and_not_json() {
    let parts = run(FIND, &Value::Null, &paper(), &[], Some(40)).unwrap();
    let text = parts["parts"][0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(text.starts_with("[P1] We study"));
    assert!(text.contains("\n\n[P2] We compare schools"));
    assert!(!text.contains("Document structure"));
}

#[test]
fn a_mark_needs_its_sentence_and_the_words_that_give_it_away() {
    let passages = passages::read(&paper());
    let mark = |quote: &str, words: &str| {
        super::marks::accept(
            &passages,
            &serde_json::from_value::<FoundMark>(found(
                number("We link attendance"),
                quote,
                words,
                "strong",
            ))
            .unwrap(),
        )
    };
    let sentence = "Attendance also reflects illness, weather, and transport.";
    assert_eq!(
        mark(sentence, "also reflects illness").unwrap().original,
        sentence
    );
    // A clause stands for its sentence, so a version replaces a whole one.
    let clause = mark("reflects illness, weather", "reflects illness").unwrap();
    assert_eq!(clause.original, sentence);
    assert_eq!(clause.words, ["reflects illness"]);
    assert_eq!(mark(sentence, "also depends on"), None);
    assert_eq!(
        mark("Attendance also reflects luck.", "reflects luck"),
        None
    );
    // A whole paragraph is a rewrite, which is not what this is for.
    let whole = &passages[number("We link attendance") - 1].text;
    assert_eq!(mark(whole, "also reflects illness"), None);
    // The words settle it when the number is wrong.
    let elsewhere = mark(
        "The enrollment margin governs the response.",
        "margin governs",
    );
    assert_eq!(elsewhere.unwrap().paragraph, number("enrollment margin"));
}

#[test]
fn marks_are_numbered_in_order_and_shared_sentences_join() {
    let data = number("We link attendance");
    let results = number("enrollment margin");
    let product = marks(vec![
        found(results, "The enrollment margin governs the response.", "margin governs", "likely"),
        found(data, "Attendance also reflects illness, weather, and transport.", "also reflects illness", "likely"),
        found(data, "Attendance also reflects illness, weather, and transport. The estimates describe public schools (Table ??).", "The estimates describe", "strong"),
        found(data, "Nothing like this is there.", "Nothing", "strong"),
    ]);
    let marked: Marked = serde_json::from_value(product).unwrap();
    assert_eq!(marked.marks.len(), 2);
    let first = &marked.marks[0];
    assert_eq!(first.id, "M1");
    assert!(first.strong);
    assert_eq!(
        first.words,
        ["also reflects illness", "The estimates describe"]
    );
    assert!(first.original.ends_with("(Table ??)."));
    assert_eq!(marked.marks[1].id, "M2");
    assert!(marked.notes[0].starts_with("1 mark was left out"));
    assert_eq!(marked.batches[0]["id"], "Sentences 1–2");
    let text = marked.batches[0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(text.contains("## M1\nParagraph: We link attendance"));
}

#[test]
fn a_part_nobody_read_is_named() {
    let parts = run(FIND, &Value::Null, &paper(), &[], Some(40)).unwrap();
    let name = parts["parts"][0]["id"].clone();
    let mut two = parts.clone();
    two["ranges"] = json!([[name, 0, 2], ["Pages 9–12", 2, 3]]);
    let product = run(
        MARKS,
        &Value::Null,
        &paper(),
        &[
            upstream("parts", None, two),
            upstream("find", name.as_str(), json!({"marks": []})),
        ],
        None,
    )
    .unwrap();
    assert_eq!(product["not_read"], json!(["Pages 9–12"]));
    assert_eq!(product["batches"], json!([]));
    // Nothing read at all is a failure, not a clean document.
    assert!(run(
        MARKS,
        &Value::Null,
        &paper(),
        &[upstream("parts", None, parts)],
        None
    )
    .is_err());
}

#[test]
fn a_version_keeps_what_pipeline_can_check() {
    let source = paper();
    let passages = passages::read(&source);
    let person = super::versions::person(&"We compare our schools. ".repeat(10));
    assert_eq!(person, Some("we"));
    let accept = |mark: &Mark, version: Value| {
        super::versions::accept(
            mark,
            &serde_json::from_value::<WrittenVersion>(version).unwrap(),
            &passages[mark.paragraph - 1],
            &source,
            person,
        )
    };
    let mark = |quote: &str, words: &str| {
        super::marks::accept(
            &passages,
            &serde_json::from_value(found(number(quote), quote, words, "strong")).unwrap(),
        )
        .unwrap()
    };
    let result = mark(
        "Attendance rises by 2.3% in smaller classes, with an interval of [1.1, 3.5].",
        "with an interval of",
    );
    assert!(accept(
        &result,
        written(
            "say it",
            "In smaller classes, attendance is 2.3% higher [1.1, 3.5]."
        )
    )
    .is_some());
    for wrong in [
        // Loses a number, adds one, changes who speaks, and slips.
        "Attendance is 2.3% higher in smaller classes.",
        "In all 512 schools, attendance is 2.3% higher [1.1, 3.5].",
        "I find that attendance is 2.3% higher [1.1, 3.5].",
        "Attendance is 2.3% higher [1.1, 3.5], not lower.",
    ] {
        assert_eq!(accept(&result, written("say it", wrong)), None, "{wrong}");
    }
    let table = mark(
        "The estimates describe public schools (Table ??).",
        "The estimates describe",
    );
    assert_eq!(
        accept(&table, written("trim", "We study public schools.")),
        None
    );
    assert!(accept(
        &table,
        written("trim", "We study public schools (Table ??).")
    )
    .is_some());
    assert_eq!(accept(&table, written("trim", "")).unwrap().kind, "cut");

    // A join replaces the sentence beside it, and only that one.
    let caveat = mark(
        "Attendance also reflects illness, weather, and transport.",
        "also reflects illness",
    );
    let mut join = written(
        "join",
        "We link attendance, which illness and weather also affect, to class rosters.",
    );
    join["also_replaces"] = json!("We link attendance records to class rosters.");
    assert_eq!(
        accept(&caveat, join.clone()).unwrap().original,
        "We link attendance records to class rosters. Attendance also reflects illness, weather, and transport."
    );
    join["also_replaces"] = json!("The enrollment margin governs the response.");
    assert_eq!(accept(&caveat, join), None);

    // A finished caveat quotes where the document says it, outside itself.
    let mut finish = written(
        "finish it",
        "Attendance falls when children are ill, so we drop small schools.",
    );
    assert_eq!(accept(&caveat, finish.clone()), None);
    finish["source"] = json!("Attendance also reflects illness");
    assert_eq!(accept(&caveat, finish.clone()), None);
    finish["source"] = json!("because their rosters are incomplete");
    assert!(accept(&caveat, finish).is_some());
}

#[test]
fn two_dollar_amounts_are_not_a_formula() {
    let source = "## 1. Data\n\nPay averages $214,000 in Ohio and $305K elsewhere, where $ \\tau = 0 $ applies.\n";
    let passages = passages::read(source);
    let mark = super::marks::accept(
        &passages,
        &serde_json::from_value(found(
            1,
            "Pay averages $214,000 in Ohio",
            "Pay averages",
            "strong",
        ))
        .unwrap(),
    )
    .unwrap();
    let accept = |text: &str| {
        super::versions::accept(
            &mark,
            &serde_json::from_value(written("say it", text)).unwrap(),
            &passages[0],
            source,
            None,
        )
    };
    assert!(
        accept("Ohio firms pay \\$214,000 on average. Others, with $\\tau = 0$, pay \\$305K.")
            .is_some()
    );
    assert!(accept("Ohio firms pay \\$214,000 on average. Others pay \\$305K.").is_none());
}

/// A finished run's last step, from two marks through the meaning check.
fn finished(decisions: Value) -> StepOutput {
    let data = number("We link attendance");
    let list = marks(vec![
        found(
            data,
            "Attendance also reflects illness, weather, and transport.",
            "also reflects illness",
            "strong",
        ),
        found(
            number("enrollment margin"),
            "The enrollment margin governs the response.",
            "margin governs",
            "likely",
        ),
    ]);
    let versions = run(
        VERSIONS,
        &Value::Null,
        &paper(),
        &[
            upstream("marks", None, list),
            upstream("rewrite", Some("Sentences 1–2"), json!({"marks": [
                {"id": "M1", "question": "Should readers discount the result?", "versions": [
                    written("cut", ""), written("say it", "Illness and weather also keep children home."),
                    written("say it", "Illness and weather also keep children home.")]},
                {"id": "M2", "question": "", "versions": [written("say it", "Most of the response comes from larger schools.")]}
            ]})),
        ],
        None,
    )
    .unwrap();
    let checked: Marked = serde_json::from_value(versions.clone()).unwrap();
    assert_eq!(checked.marks[0].versions.len(), 2);
    let text = checked.batches[0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(text.contains("  M1.1 (cut): [delete the sentence]\n  M1.2 (say it): Illness"));
    // The checker judges meaning and isn't told what was wrong with the sentence.
    assert!(!text.contains("give it away"));
    let mut report = run(
        REPORT,
        &Value::Null,
        &paper(),
        &[
            upstream("versions", None, versions),
            upstream(
                "meaning",
                Some("Sentences 1–2"),
                json!({"decisions": decisions}),
            ),
        ],
        None,
    )
    .unwrap();
    let markdown = report
        .as_object_mut()
        .unwrap()
        .remove(crate::pipeline::analyzers::REPORT_MARKDOWN_KEY)
        .unwrap();
    StepOutput {
        step_id: "declaude_list".into(),
        raw_text: report.to_string(),
        rendered_markdown: markdown.as_str().map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn the_report_lists_every_mark_with_the_versions_that_kept_the_meaning() {
    let output = finished(json!([
        {"version": "M1.1", "decision": "accept", "reason": ""},
        {"version": "M1.2", "decision": "accept", "reason": ""},
        {"version": "M2.1", "decision": "reject", "reason": "Names larger schools."}
    ]));
    let markdown = output.rendered_markdown.clone().unwrap();
    assert!(markdown.contains("### 1. Stranded caveat\n\n1. Data, p. 2 · Strong"));
    assert!(markdown.contains("**Cut:** delete the sentence."));
    assert!(!markdown.contains("larger schools"));

    let set = crate::pipeline::editorial::product::from_outputs(
        &[output],
        &json!({"document": {"audience": "Economists"}}),
        || Some(PAPER.to_string()),
    )
    .unwrap();
    assert_eq!(set.brief.audience, "Economists");
    assert_eq!(set.source_step_id, "declaude_list");
    let [caveat, margin] = &set.edits[..] else {
        panic!("two marks")
    };
    let (start, end) = caveat.span.unwrap();
    assert_eq!(&PAPER[start..end], caveat.original);
    assert_eq!(caveat.words, ["also reflects illness"]);
    assert!(!caveat.optional && margin.optional);
    assert_eq!(caveat.question, "Should readers discount the result?");
    // A mark whose versions all failed stays, for the author's own wording.
    assert_eq!(margin.versions.as_deref(), Some(&[][..]));
    let counts: HashMap<_, _> = set
        .sections
        .iter()
        .map(|section| (section.name.as_str(), (section.strong, section.likely)))
        .collect();
    assert_eq!(counts["1. Data"], (1, 0));
    assert_eq!(counts["2. Results"], (0, 1));
    assert_eq!(counts["3. Conclusion"], (0, 0));
}

#[test]
fn a_version_nobody_checked_is_not_offered() {
    let output = finished(json!([{"version": "M1.2", "decision": "accept", "reason": ""}]));
    let set = crate::pipeline::editorial::product::from_outputs(&[output], &Value::Null, || None)
        .unwrap();
    let versions = set.edits[0].versions.as_ref().unwrap();
    assert_eq!(versions.len(), 1);
    // It keeps the number it was written with, which a saved choice names.
    assert_eq!(versions[0].id, "2");
    assert_eq!(set.edits[0].span, None);
}

#[test]
fn a_choice_decides_the_text_that_is_used() {
    let output = finished(json!([
        {"version": "M1.1", "decision": "accept", "reason": ""},
        {"version": "M1.2", "decision": "accept", "reason": ""}
    ]));
    let set = crate::pipeline::editorial::product::from_outputs(&[output], &Value::Null, || {
        Some(PAPER.to_string())
    })
    .unwrap();
    let choice = |edit: &str, version: Option<&str>, text: Option<&str>| EditChoice {
        edit: edit.into(),
        version: version.map(str::to_string),
        text: text.map(str::to_string),
    };
    let text = |index: usize, choices: &[EditChoice]| {
        set.edits[index]
            .chosen(choices)
            .map(|edit| edit.replacement)
    };
    assert_eq!(text(0, &[choice("M1", None, None)]).as_deref(), Some(""));
    assert_eq!(
        text(0, &[choice("M1", Some("2"), None)]).as_deref(),
        Some("Illness and weather also keep children home.")
    );
    assert_eq!(
        text(0, &[choice("M1", Some("2"), Some(" Illness matters. "))]).as_deref(),
        Some("Illness matters.")
    );
    assert_eq!(text(0, &[choice("M1", Some("9"), None)]), None);
    assert_eq!(text(0, &[choice("M2", None, None)]), None);
    // Accepting a mark that has no version changes nothing.
    assert_eq!(text(1, &[choice("M2", None, None)]), None);
}

#[test]
fn a_latex_paragraph_is_marked_and_found_in_the_file_again() {
    let tex = "\\documentclass{article}\n\\begin{document}\n\\section{Data}\n\\noindent We link attendance records\nto class rosters. The enrollment margin governs the response\\footnote{See the rosters. They cover every school.} of each school.\n\\begin{equation}\ny = x\n\\end{equation}\n\\end{document}\n";
    let source = format!("{PREAMBLE}{tex}");
    let parts = run(FIND, &Value::Null, &source, &[], None).unwrap();
    let name = parts["parts"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        parts["parts"][0][ITEM_TEXT_KEY],
        "[P1] We link attendance records to class rosters. The enrollment margin governs the response\\footnote{See the rosters. They cover every school.} of each school."
    );
    let list = run(
        MARKS,
        &Value::Null,
        &source,
        &[
            upstream("parts", None, parts),
            upstream(
                "find",
                Some(&name),
                json!({"marks": [
                    found(1, "We link attendance records to class rosters.", "We link", "likely"),
                    found(1, "The enrollment margin governs the response", "margin governs", "strong"),
                ]}),
            ),
        ],
        None,
    )
    .unwrap();
    let versions = run(
        VERSIONS,
        &Value::Null,
        &source,
        &[
            upstream("marks", None, list),
            upstream(
                "rewrite",
                Some("Sentences 1–2"),
                json!({"marks": [
                    {"id": "M1", "question": "", "versions": [written("say it", "Class rosters give us attendance.")]},
                    // The first of these would lose the footnote.
                    {"id": "M2", "question": "", "versions": [
                        written("say it", "Most of the response comes from larger schools."),
                        written("say it", "Most of the response\\footnote{See the rosters. They cover every school.} comes from larger schools."),
                    ]},
                ]}),
            ),
        ],
        None,
    )
    .unwrap();
    let kept: Marked = serde_json::from_value(versions.clone()).unwrap();
    assert_eq!(kept.marks[1].versions.len(), 1);
    assert!(kept.marks[1].versions[0].text.contains("\\footnote{"));
    let report = run(
        REPORT,
        &Value::Null,
        &source,
        &[upstream("versions", None, versions)],
        None,
    )
    .unwrap();
    let output = StepOutput {
        step_id: "report".into(),
        raw_text: report.to_string(),
        ..Default::default()
    };
    let set = crate::pipeline::editorial::product::from_outputs(&[output], &Value::Null, || {
        Some(tex.to_string())
    })
    .unwrap();
    // The passage is the file's own, line break and footnote included.
    let places: Vec<&str> = set
        .edits
        .iter()
        .map(|edit| {
            let (start, end) = edit.span.unwrap();
            assert_eq!(edit.original, tex[start..end]);
            &tex[start..end]
        })
        .collect();
    assert_eq!(
        places,
        [
            "We link attendance records\nto class rosters.",
            "The enrollment margin governs the response\\footnote{See the rosters. They cover every school.} of each school.",
        ]
    );
}
