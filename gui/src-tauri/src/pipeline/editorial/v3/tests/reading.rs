//! The current workflow: a verdict on every paragraph, the reader test, habits,
//! and what the author gets from them.
use super::super::verdicts::{Verdicts, TEST};
use super::super::*;
use super::{upstream, written};
use crate::models::{EditSet, Verdict};
use crate::pipeline::analyzers::REPORT_MARKDOWN_KEY;

const FILLER: &str = "We link the records of each school to the rosters of its classes, and we keep every school that reports both in every year, so that the comparison below uses the same schools throughout.";

/// An introduction, two sections, a conclusion, and a figure's note.
fn paper() -> String {
    format!(
        "# Class Size and Attendance

## 1. Introduction

We study how class size affects attendance in 412 schools. Enrollment also reflects demographics, migration, and grade retention. {FILLER}

Ask the teachers. {FILLER} We dropped twelve schools that changed how they count absences, three that closed, and one whose rosters were lost, and none of this changes what we find below.

## 2. Results

Attendance rises by 2.3% in smaller classes (Table 2), as Smith (2010) finds. This increase shows that attendance went up. {FILLER}

Here is the revised paragraph. The effect is largest in the first year, and it is near zero by the fourth. {FILLER}

This paragraph is much too short to judge.

## 3. Conclusion

Smaller classes raise attendance by 2.3%. The other cohorts tell the same story. {FILLER} A cap on class size would cost a district about as much as a longer school year, which we leave for others to compare.

Figure 1. Attendance by class size

Notes: Each point is a school and the line is a local average of its attendance. {FILLER}
"
    )
}

fn number(words: &str) -> usize {
    passages::read(&paper())
        .iter()
        .find(|passage| passage.text.contains(words))
        .unwrap()
        .number
}

fn row(paragraph: usize, score: f64) -> Value {
    json!({"paragraph": format!("P{paragraph}"), "score": score, "label": "revised",
        "evidence": "went up", "why": "Says it twice."})
}

/// The answer of a reader that gets `human` and `ai` of the test wrong.
fn tested(human: usize, ai: usize) -> Value {
    let item = verdicts::test_item();
    let kinds: Vec<bool> = serde_json::from_str::<Value>(include_str!(
        "../../../../../prompts/declaude/test_passages.json"
    ))
    .unwrap()["passages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|passage| passage["ai"].as_bool().unwrap())
        .collect();
    assert_eq!(
        item[ITEM_TEXT_KEY]
            .as_str()
            .unwrap()
            .matches("\n\n[P")
            .count()
            + 1,
        kinds.len()
    );
    let (mut human, mut ai) = (human, ai);
    let rows: Vec<_> = kinds
        .iter()
        .enumerate()
        .map(|(index, is_ai)| {
            let left = if *is_ai { &mut ai } else { &mut human };
            let wrong = *left > 0;
            *left = left.saturating_sub(1);
            row(index + 1, if *is_ai != wrong { 90.0 } else { 5.0 })
        })
        .collect();
    json!({ "paragraphs": rows })
}

fn options() -> Value {
    json!({ TEST_OPTION: true, PART_WORDS_OPTION: 50_000 })
}

fn read(source: &str, answers: Vec<Value>, test: Option<Value>) -> Verdicts {
    read_within(source, answers, test, 20)
}

/// `read`, when the second reader's step makes at most `calls` calls.
fn read_within(source: &str, answers: Vec<Value>, test: Option<Value>, calls: usize) -> Verdicts {
    let parts = run(FIND, &options(), source, None, &[], Some(8)).unwrap();
    let name = parts["parts"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(parts["parts"][1]["id"], TEST);
    let mut reports = vec![
        upstream(None, parts),
        upstream(Some(&name), json!({ "paragraphs": answers })),
    ];
    reports.extend(test.map(|test| upstream(Some(TEST), test)));
    let limit = Some(calls);
    serde_json::from_value(run(VERDICTS, &Value::Null, source, None, &reports, limit).unwrap())
        .unwrap()
}

/// Every paragraph read, the ones in `ai` as AI.
fn verdicts_for(ai: &[usize]) -> Verdicts {
    let rows = passages::read(&paper())
        .iter()
        .map(|passage| {
            row(
                passage.number,
                if ai.contains(&passage.number) {
                    80.0
                } else {
                    6.0
                },
            )
        })
        .collect();
    read(&paper(), rows, Some(tested(0, 0)))
}

fn habit(paragraph: usize, sentence: usize, habit: &str, words: &str) -> Value {
    json!({"paragraph": format!("P{paragraph}"), "sentence": sentence, "habit": habit,
        "words": words, "why": "The sentence before says it.", "says": "Nothing"})
}

fn marked_from(verdicts: &Verdicts, sentences: Vec<Value>) -> Marked {
    let mut reports = vec![upstream(None, to_value(verdicts).unwrap())];
    if let Some(batch) = verdicts.batches.first() {
        reports.push(upstream(
            batch["id"].as_str(),
            json!({ "sentences": sentences }),
        ));
    }
    serde_json::from_value(run(MARKS, &Value::Null, &paper(), None, &reports, Some(20)).unwrap())
        .unwrap()
}

#[test]
fn the_test_has_as_many_human_passages_as_ai_ones_and_names_their_papers() {
    let file: Value = serde_json::from_str(include_str!(
        "../../../../../prompts/declaude/test_passages.json"
    ))
    .unwrap();
    let passages = file["passages"].as_array().unwrap();
    let ai = passages
        .iter()
        .filter(|passage| passage["ai"] == true)
        .count();
    assert_eq!((passages.len(), ai), (48, 24));
    assert!(passages.iter().all(|passage| {
        let words = passage["text"].as_str().unwrap().split_whitespace().count();
        words >= 40
            && passage["source"].as_str().unwrap().starts_with("arXiv:")
            && (passage["ai"] == true) == passage["writer"].is_string()
    }));
}

#[test]
fn a_verdict_lands_on_its_paragraph_across_parts() {
    let source = format!(
        "## 1. Data\n\n{}",
        format!("{FILLER} {FILLER}\n\n").repeat(40)
    );
    let options = json!({ TEST_OPTION: true, PART_WORDS_OPTION: 1_000 });
    let parts = run(FIND, &options, &source, None, &[], Some(8)).unwrap();
    let found: Parts = serde_json::from_value(parts.clone()).unwrap();
    assert!(found.ranges.len() > 1 && found.parts.len() == found.ranges.len() + 1);
    let mut reports = vec![upstream(None, parts), upstream(Some(TEST), tested(0, 0))];
    // The last part's reader never answers.
    let (missing, answered) = found.ranges.split_last().unwrap();
    for (name, start, end) in answered {
        let rows: Vec<_> = (*start..*end)
            .map(|index| row(index + 1, if index % 7 == 0 { 90.0 } else { 4.0 }))
            .collect();
        reports.push(upstream(Some(name), json!({ "paragraphs": rows })));
    }
    let product = run(VERDICTS, &Value::Null, &source, None, &reports, Some(20)).unwrap();
    let verdicts: Verdicts = serde_json::from_value(product).unwrap();
    assert_eq!(verdicts.verdicts.len(), 40);
    for (index, reached) in verdicts.verdicts.iter().enumerate() {
        let expected = match index {
            _ if index >= missing.1 => Verdict::Unread,
            _ if index % 7 == 0 => Verdict::Ai,
            _ => Verdict::Clear,
        };
        assert_eq!((reached.paragraph, reached.verdict), (index + 1, expected));
        // What the reader noticed is only for a paragraph that reads as AI.
        assert_eq!(reached.quote.is_empty(), expected != Verdict::Ai);
    }
    assert_eq!(verdicts.parts_unread, std::slice::from_ref(&missing.0));
}

#[test]
fn a_paragraph_without_one_usable_answer_is_not_read() {
    let results = number("Attendance rises");
    let largest = number("The effect is largest");
    let intro = number("We study how");
    let short = number("much too short");
    let verdicts = read(
        &paper(),
        vec![
            row(results, 80.0),
            // Answered twice, scored off the scale, and too short to judge.
            row(largest, 80.0),
            row(largest, 5.0),
            row(intro, 400.0),
            row(short, 99.0),
            row(900, 80.0),
        ],
        Some(tested(1, 4)),
    );
    assert!(verdicts.test.passed);
    assert!(verdicts.is(results, Verdict::Ai));
    assert!(verdicts.is(largest, Verdict::Unread) && verdicts.is(intro, Verdict::Unread));
    assert!(verdicts.is(short, Verdict::Short));
    assert!(verdicts.reading_notes[0].contains("gave no answer for"));
}

#[test]
fn a_reader_that_cannot_tell_gives_no_verdicts_and_edits_nothing() {
    let everything: Vec<_> = (1..=8).map(|paragraph| row(paragraph, 90.0)).collect();
    for (test, finished, heading) in [
        (
            Some(tested(2, 0)),
            true,
            "## This model can’t tell AI writing from human writing",
        ),
        (
            Some(tested(0, 5)),
            true,
            "It got 5 of 48 test passages wrong",
        ),
        (None, false, "## The reader test didn’t finish"),
    ] {
        let verdicts = read(&paper(), everything.clone(), test);
        assert!(!verdicts.test.passed && verdicts.test.finished == finished);
        assert!(verdicts.verdicts.is_empty() && verdicts.batches.is_empty());
        // The steps after it have nothing to run on, and the report says why.
        let marked = marked_from(&verdicts, Vec::new());
        assert!(marked.marks.is_empty() && marked.batches.is_empty());
        let (set, markdown) = report(&verdicts, marked, Vec::new());
        assert!(set.edits.is_empty());
        assert!(set.reading.unwrap().paragraphs.is_empty());
        assert!(markdown.contains(heading), "{markdown}");
        assert!(!markdown.contains("Suggested edits"));
    }
}

#[test]
fn the_paragraphs_to_edit_come_with_numbered_sentences_and_their_copies() {
    let (intro, results) = (number("We study how"), number("Attendance rises"));
    let verdicts = verdicts_for(&[intro, results]);
    assert_eq!(verdicts.batches.len(), 1);
    let text = verdicts.batches[0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(text.starts_with(&format!("[P{intro}]\n(1) We study how class size")));
    assert!(text.contains("\n(2) Enrollment also reflects demographics"));
    // The filler sentence was said in the introduction first.
    assert!(text.contains(&format!("\nElsewhere, for sentence 3: [P{intro}] {FILLER}")));
    assert!(!text.contains("The effect is largest") && !text.contains("much too short"));
}

/// The paragraphs each call of the second reader gets.
fn sent(verdicts: &Verdicts) -> Vec<Vec<usize>> {
    let number = |row: &str| {
        let number = row.trim_start_matches("[P").split(']').next().unwrap();
        number.parse().unwrap()
    };
    verdicts
        .batches
        .iter()
        .map(|batch| {
            let text = batch[ITEM_TEXT_KEY].as_str().unwrap();
            text.split("\n\n[P").map(number).collect()
        })
        .collect()
}

#[test]
fn every_paragraph_that_reads_as_ai_is_edited_and_the_back_gives_way_first() {
    let body = |count: usize| format!("{FILLER} {FILLER}\n\n").repeat(count);
    let source = format!(
        "## 1. Introduction\n\n{}## 2. Results\n\n{}## 3. Conclusion\n\n{}## Appendix A. Data\n\n{}",
        body(3),
        body(60),
        body(2),
        body(5)
    );
    let total = passages::read(&source).len();
    assert_eq!(total, 70);
    let read = |calls: usize| {
        let rows = (1..=total).map(|paragraph| row(paragraph, 90.0)).collect();
        read_within(&source, rows, Some(tested(0, 0)), calls)
    };
    let sizes = |calls: &[Vec<usize>]| calls.iter().map(Vec::len).collect::<Vec<_>>();

    // The workflow's twenty calls take the whole paper, ten paragraphs each.
    let whole = read(20);
    let calls = sent(&whole);
    assert_eq!(sizes(&calls), [10; 7]);
    assert_eq!(calls.concat(), (1..=total).collect::<Vec<_>>());
    assert!(whole.reading_notes.is_empty(), "{:?}", whole.reading_notes);

    // Fewer calls take more each before any paragraph is left out.
    let fuller = sent(&read(5));
    assert_eq!(sizes(&fuller), [14; 5]);
    assert_eq!(fuller.concat().len(), total);

    // Four calls of fifteen leave ten out: the appendix, then the body's end.
    let short = read(4);
    let calls = sent(&short);
    assert_eq!(sizes(&calls), [15; 4]);
    let kept: Vec<usize> = (1..=58).chain([64, 65]).collect();
    assert_eq!(calls.concat(), kept);
    // Which of them get suggestions is for a later step to say.
    assert!(short.reading_notes[0].starts_with(
        "The review checks the sentences of up to 60 of the 70 paragraphs that read as AI:"
    ));
}

#[test]
fn a_habit_needs_its_words_and_a_paragraph_that_was_sent() {
    let (intro, results) = (number("We study how"), number("Attendance rises"));
    let conclusion = number("The other cohorts");
    let verdicts = verdicts_for(&[intro, results, conclusion]);
    let marked = marked_from(
        &verdicts,
        vec![
            habit(intro, 1, "fine", ""),
            habit(intro, 2, "Empty caveat", "also reflects demographics"),
            // The same sentence again, words that aren't in it, and a paragraph
            // nobody sent.
            habit(intro, 2, "Trailing comment", "migration"),
            habit(results, 2, "Said already", "nowhere in the sentence"),
            habit(number("Ask the teachers"), 1, "Closing verdict", "Ask"),
            // Several paragraphs are none of them.
            json!({"paragraph": "P1–P3", "sentence": 1, "habit": "Said already",
                "words": "We", "why": "", "says": ""}),
            // One closing verdict isn't a habit of the document.
            habit(conclusion, 2, "Closing verdict", "tell the same story"),
        ],
    );
    let kept: Vec<_> = marked
        .marks
        .iter()
        .map(|mark| (mark.paragraph, mark.pattern.as_str()))
        .collect();
    let leftover = number("The effect is largest");
    assert_eq!(kept, [(intro, "Empty caveat"), (leftover, "Chat leftover")]);
    assert_eq!(marked.marks[0].id, "M1");
    assert!(marked.notes[0].starts_with("2 habits were left out"));
    // The leftover needs no writer: only its deletion is offered.
    let text = marked.batches[0][ITEM_TEXT_KEY].as_str().unwrap();
    assert!(text.contains("## M1") && !text.contains("## M2"));
    assert!(text.contains("\nHabit: Empty caveat\n"));
}

#[test]
fn the_writer_follows_only_paragraphs_with_no_clear_signs() {
    let all: Vec<usize> = passages::read(&paper())
        .iter()
        .map(|passage| passage.number)
        .collect();
    let intro = number("We study how");
    let sentence = vec![habit(intro, 2, "Empty caveat", "also reflects")];
    let text = |ai: &[usize]| {
        let marked = marked_from(&verdicts_for(ai), sentence.clone());
        marked.batches[0][ITEM_TEXT_KEY]
            .as_str()
            .unwrap()
            .to_string()
    };
    let some = text(&[intro]);
    assert!(some.starts_with("PASSAGES FROM THE SAME DOCUMENT\n\nAsk the teachers."));
    // One paragraph is no voice, so with fewer than two there is none.
    let teachers = number("Ask the teachers");
    let most: Vec<usize> = all
        .into_iter()
        .filter(|number| *number != teachers)
        .collect();
    assert!(text(&most).starts_with("MARKED SENTENCES"));
}

#[test]
fn a_long_paper_leaves_its_back_without_suggestions_and_each_sentence_says_so() {
    // Three marks in each of 134 paragraphs are more than twenty writers take.
    let body = |count: usize| format!("{FILLER} {FILLER} {FILLER}\n\n").repeat(count);
    let source = format!(
        "## 1. Introduction\n\n{}## 2. Results\n\n{}## 3. Conclusion\n\n{}## Appendix A. Data\n\n{}",
        body(2),
        body(122),
        body(2),
        body(8)
    );
    let total = passages::read(&source).len();
    assert_eq!(total, 134);
    let rows = (1..=total).map(|paragraph| row(paragraph, 90.0)).collect();
    let verdicts = read(&source, rows, Some(tested(0, 0)));
    let screened = |sentences: Vec<Value>| -> Marked {
        let reports = [
            upstream(None, to_value(&verdicts).unwrap()),
            upstream(
                verdicts.batches[0]["id"].as_str(),
                json!({ "sentences": sentences }),
            ),
        ];
        let product = run(MARKS, &Value::Null, &source, None, &reports, Some(20));
        serde_json::from_value(product.unwrap()).unwrap()
    };
    let named: Vec<_> = (1..=total)
        .flat_map(|paragraph| (1..=3).map(move |at| (paragraph, at)))
        .map(|(paragraph, at)| habit(paragraph, at, "Trailing comment", "so that"))
        .collect();
    let marked = screened(named.clone());
    assert_eq!(marked.marks.len(), 402);
    assert_eq!(marked.batches.len(), 20);
    assert_eq!(
        marked.notes.last().unwrap(),
        "42 marks have no suggested versions: the review writes them for up to 360."
    );
    let listed = |batch: &Value| -> Vec<String> {
        let text = batch[ITEM_TEXT_KEY].as_str().unwrap();
        let rows = text.lines().filter_map(|line| line.strip_prefix("## "));
        rows.map(str::to_string).collect()
    };
    let sent: Vec<String> = marked.batches.iter().flat_map(listed).collect();
    assert_eq!(sent.len(), 360);
    // The appendix gives way, then the end of the body, and not the conclusion
    // between them.
    let left: Vec<usize> = marked
        .marks
        .iter()
        .filter(|mark| !sent.contains(&mark.id))
        .map(|mark| mark.paragraph)
        .collect();
    let expected: Vec<usize> = (119..=124)
        .chain(127..=134)
        .flat_map(|paragraph| [paragraph; 3])
        .collect();
    assert_eq!(left, expected);

    // One over the limit is as strong as the rest.
    let one = screened(named[..361].to_vec());
    assert_eq!(
        one.notes.last().unwrap(),
        "1 mark has no suggested versions: the review writes them for up to 360."
    );

    // The writers of the first batch have nothing good enough, and the call for
    // the second fails.
    let mut reports = vec![upstream(None, to_value(&marked).unwrap())];
    for (index, batch) in marked.batches.iter().enumerate() {
        let answer = |id: String| {
            let versions = match index {
                0 => Vec::new(),
                _ => vec![written("say it", "We keep schools that report both.")],
            };
            json!({"id": id, "question": "", "versions": versions})
        };
        if index != 1 {
            let marks: Vec<_> = listed(batch).into_iter().map(answer).collect();
            reports.push(upstream(batch["id"].as_str(), json!({ "marks": marks })));
        }
    }
    let product = run(VERSIONS, &Value::Null, &source, None, &reports, Some(20)).unwrap();
    let decisions: Vec<_> = serde_json::from_value::<Marked>(product.clone())
        .unwrap()
        .marks
        .iter()
        .flat_map(|mark| &mark.versions)
        .map(|version| {
            json!({"version": version.id, "decision": "accept", "certainty": "same",
                "reason": ""})
        })
        .collect();
    let reports = [
        upstream(None, to_value(&verdicts).unwrap()),
        upstream(None, product),
        upstream(Some("Sentences"), json!({ "decisions": decisions })),
    ];
    let product = run(REPORT, &Value::Null, &source, None, &reports, None).unwrap();
    let set: EditSet = serde_json::from_value(product["set"].clone()).unwrap();
    let (first, second) = (listed(&marked.batches[0]), listed(&marked.batches[1]));
    for edit in set.edits.iter().filter(|edit| !edit.whole) {
        let versions = edit.versions.as_ref().expect("a list, if an empty one");
        let unwritten = second.contains(&edit.id) || !sent.contains(&edit.id);
        assert_eq!(edit.unwritten, unwritten, "{}", edit.id);
        let none = unwritten || first.contains(&edit.id);
        assert_eq!(versions.is_empty(), none, "{}", edit.id);
        // Accepting one without a version must not delete the sentence.
        let accepted = crate::models::EditChoice {
            edit: edit.id.clone(),
            ..Default::default()
        };
        assert_eq!(edit.chosen(&[accepted]).is_none(), none, "{}", edit.id);
    }
}

/// What the last step publishes.
fn published(verdicts: &Verdicts, marked: Marked, decisions: Vec<Value>) -> Value {
    run(
        REPORT,
        &Value::Null,
        &paper(),
        None,
        &[
            upstream(None, to_value(verdicts).unwrap()),
            upstream(None, to_value(&marked).unwrap()),
            upstream(Some("Sentence 1"), json!({ "decisions": decisions })),
        ],
        None,
    )
    .unwrap()
}

fn report(verdicts: &Verdicts, marked: Marked, decisions: Vec<Value>) -> (EditSet, String) {
    let product = published(verdicts, marked, decisions);
    let set = serde_json::from_value(product["set"].clone()).unwrap();
    (
        set,
        product[REPORT_MARKDOWN_KEY].as_str().unwrap().to_string(),
    )
}

#[test]
fn a_cut_comes_first_unless_a_fact_goes_with_it_and_a_surer_version_is_left_out() {
    let (intro, results) = (number("We study how"), number("Attendance rises"));
    let verdicts = verdicts_for(&[intro, results]);
    let marked = marked_from(
        &verdicts,
        vec![
            habit(intro, 2, "Empty caveat", "also reflects"),
            habit(results, 1, "Dressed-up wording", "smaller classes"),
        ],
    );
    let versions: Marked = serde_json::from_value(
        run(
            VERSIONS,
            &Value::Null,
            &paper(), None,
            &[
                upstream(None, to_value(&marked).unwrap()),
                upstream(Some("Sentences 1–2"), json!({"marks": [
                    {"id": "M1", "question": "", "versions": [
                        written("say it", "Families move, and some pupils repeat a grade."),
                        written("say it", "Enrollment always changes when families move.")]},
                    {"id": "M2", "question": "", "versions": [
                        written("cut", ""),
                        written("trim", "Attendance rises by 2.3% in small classes (Table 2), as Smith (2010) finds.")]}
                ]})),
            ],
            Some(20),
        )
        .unwrap(),
    )
    .unwrap();
    let kinds = |mark: usize| -> Vec<&str> {
        versions.marks[mark]
            .versions
            .iter()
            .map(|version| version.kind.as_str())
            .collect()
    };
    assert_eq!(kinds(0), ["cut", "say it", "say it"]);
    assert_eq!(kinds(1), ["trim"]);

    let decision = |version: &str, certainty: &str| json!({"version": version, "decision": "accept", "certainty": certainty, "reason": ""});
    let (set, markdown) = report(
        &verdicts,
        versions,
        vec![
            decision("M1.1", "same"),
            decision("M1.2", "same"),
            decision("M1.3", "stronger"),
            decision("M2.1", "same"),
        ],
    );
    let ids: Vec<_> = set.edits.iter().map(|edit| edit.id.clone()).collect();
    let leftover = number("The effect is largest");
    assert_eq!(
        ids,
        [
            format!("P{intro}"),
            "M1".into(),
            format!("P{results}"),
            "M2".into(),
            "M3".into()
        ]
    );
    // The paragraph and its sentences are one card, so they share a number.
    assert_eq!(set.numbers(), [1, 1, 2, 2, 3]);
    let offered = |index: usize| set.edits[index].versions.clone().unwrap();
    assert_eq!(offered(1).len(), 2);
    assert_eq!(set.edits[4].paragraph, Some(leftover as u32));
    assert_eq!(offered(4)[0].kind, "cut");

    let whole = &set.edits[2];
    assert!(whole.whole && offered(2).is_empty());
    assert_eq!(whole.keep, ["2.3%", "Table 2", "Smith (2010)"]);
    // It says nothing until the author does.
    let choice = |text: Option<&str>| {
        [crate::models::EditChoice {
            edit: whole.id.clone(),
            text: text.map(str::to_string),
            ..Default::default()
        }]
    };
    assert!(whole.chosen(&choice(None)).is_none());
    assert_eq!(
        whole.chosen(&choice(Some("Mine."))).unwrap().replacement,
        "Mine."
    );

    let reading = set.reading.as_ref().unwrap();
    assert!(reading.test.passed && reading.paragraphs.len() == passages::read(&paper()).len());
    assert!(reading.paragraphs.iter().any(|paragraph| paragraph.behind));
    // Exports are shared, so they count and don't point.
    assert!(markdown.contains("2 of "), "{markdown}");
    assert!(
        markdown.contains("| 1. Introduction | 1 | 1 |"),
        "{markdown}"
    );
    assert!(markdown.contains("### 1. Empty caveat\n\n1. Introduction"));
    assert!(!markdown.contains("Says it twice") && !markdown.contains("Strong"));
}

#[test]
fn only_what_the_chat_window_left_is_offered_for_deletion() {
    let marked = |opening: &str| -> Vec<(String, (usize, usize))> {
        let source = paper().replace("Here is the revised paragraph. The effect", opening);
        let marks = habits::leftovers(&passages::read(&source));
        assert!(marks.iter().all(|mark| {
            mark.versions.len() == 1 && mark.versions[0].certain && mark.versions[0].text.is_empty()
        }));
        marks
            .into_iter()
            .map(|mark| (mark.original, mark.sentences))
            .collect()
    };
    // The finding it introduces isn't in what goes.
    assert_eq!(
        marked("Here is the revised paragraph: The effect"),
        [("Here is the revised paragraph:".into(), (0, 1))]
    );
    // An assistant's “Certainly!” is a sentence of its own, and goes too.
    assert_eq!(
        marked("Certainly! Here is a polished version: The effect"),
        [("Certainly! Here is a polished version:".into(), (0, 2))]
    );
    // Every marker in a sentence is found.
    assert_eq!(
        marked("Rosters【1†source】 come late【2†source】【3†source】. The effect"),
        [
            ("【1†source】".into(), (0, 1)),
            ("【2†source】【3†source】".into(), (0, 1))
        ]
    );
}

#[test]
fn the_front_and_the_end_are_told_by_the_whole_heading() {
    let rank = |chapter: &str| {
        verdicts::importance(&Passage {
            chapter: chapter.into(),
            ..Default::default()
        })
    };
    for front in [
        "Abstract and introduction",
        "Opening",
        "1. Introduction",
        "I. Introduction",
        "I Introduction",
        "Abstract & Introduction:",
        "",
        "1 Introduction and Motivation",
    ] {
        assert_eq!(rank(front), 0, "{front}");
    }
    for end in [
        "6. Conclusion",
        "Concluding Remarks",
        "V. Summary and Conclusions",
        "Policy Lessons and Conclusion",
        "Conclusion: What Schools Can Do",
    ] {
        assert_eq!(rank(end), 1, "{end}");
    }
    for body in [
        "3. The Introduction of the Cap",
        "4. Introduction of the Cap",
        "6. Drawing Conclusions from Attendance",
        "4. Teacher Job Openings",
        "5. Abstract and Routine Tasks",
        "2. Data",
    ] {
        assert_eq!(rank(body), 2, "{body}");
    }
}

#[test]
fn two_joins_never_take_in_the_same_sentence() {
    let intro = number("Ask the teachers");
    let sentence = |at: usize| {
        let passage = &passages::read(&paper())[intro - 1];
        passage.quote(&(at..at + 1)).to_string()
    };
    let verdicts = verdicts_for(&[intro]);
    // The sentence between the two marked ones.
    let middle = sentence(1);
    let marked = marked_from(
        &verdicts,
        vec![
            habit(intro, 1, "Empty caveat", "Ask"),
            habit(intro, 3, "Trailing comment", "none of this"),
        ],
    );
    let join = |text: &str| {
        let mut join = written("join", text);
        join["also_replaces"] = json!(middle);
        join
    };
    let product = run(
        VERSIONS,
        &Value::Null,
        &paper(),
        None,
        &[
            upstream(None, to_value(&marked).unwrap()),
            upstream(marked.batches[0]["id"].as_str(),
                json!({"marks": [
                    {"id": "M1", "question": "", "versions": [
                        join("We ask the teachers, link the records of each school to its rosters, and keep every school that reports both.")]},
                    {"id": "M2", "question": "", "versions": [
                        join("We link the records, keep every school that reports both, and drop twelve that changed how they count, three that closed, and one without rosters."),
                        written("trim", "We dropped twelve schools that changed how they count absences, three that closed, and one whose rosters were lost.")]}
                ]}),
            ),
        ],
        Some(20),
    )
    .unwrap();
    let versions: Marked = serde_json::from_value(product).unwrap();
    let joins = |mark: usize| {
        let versions = &versions.marks[mark].versions;
        versions
            .iter()
            .filter(|version| !version.original.is_empty())
            .count()
    };
    assert_eq!((joins(0), joins(1)), (1, 0));
    assert_eq!(versions.marks[1].versions[0].kind, "trim");
}

#[test]
fn an_amount_is_not_a_formula_and_a_dash_is_not_a_sign() {
    for (text, kept) in [
        (
            "Aid cost $5 million in towns and $6 in cities, or $1.2M a year, when $\\tau_{1} = 5$ and $x$ is 3.",
            &["$5 million", "$6", "$1.2M", "$\\tau_{1} = 5$", "$x$", "3"][..],
        ),
        ("Hourly pay of $10, $12, and $15 is common.", &["$10", "$12", "$15"]),
        ("Aides earn $10–$15 an hour.", &["$10", "$15"]),
        (
            "The mean is $45,000 (SD = $12,000), and $x$ is low.",
            &["$45,000", "$12,000", "$x$"],
        ),
        (
            "Aid was US$ 5 million in 2010 and US$ 6 million in 2011.",
            &["5 million", "2010", "6 million", "2011"],
        ),
        ("We set $ 2 x $ and $3$ and $0.5 < p$.", &["$ 2 x $", "$3$", "$0.5 < p$"]),
        // A range, a prefix, and a name with a number in it.
        (
            "From 1990--2000 the pre-2008 rate for ages 25-34 fell by −0.5 (-0.3).",
            &["1990", "2000", "2008", "25", "34", "−0.5", "-0.3"],
        ),
        // Only a name makes a year a citation.
        (
            "In 2010, pay rose, and between January 2011 and March 2012 it fell.",
            &["2010", "2011", "2012"],
        ),
        (
            "The Ohio 2013 cap, Maine’s 2014 cap, and Utah's (2015) follow others (Roe 2009; Lee 2011; Smith, 2012).",
            &["2013", "2014", "2015", "Roe 2009", "Lee 2011", "Smith, 2012"],
        ),
        (
            "However, Smith (2010) and Lee (2009, 2011) agree with Card, Roe, and Lim (2012) and Roe et al. (2013).",
            &[
                "Smith (2010)",
                "Lee (2009, 2011)",
                "Card, Roe, and Lim (2012)",
                "Roe et al. (2013)",
            ],
        ),
    ] {
        assert_eq!(facts::keep(text), kept, "{text}");
    }
    // Both amounts survive in another form, and formulas compare without spaces.
    assert!(facts::fixed("It costs $5–$10 in towns and $6 in cities.").is_empty());
    assert_eq!(facts::fixed("Set $ x = 1 $ and $y$."), ["$x=1$", "$y$"]);
    // The letters "ref" in a key or a formula don't make it a cross-reference.
    for fact in [
        "It costs $5 in towns.",
        "Tastes differ \\citep{becker-preferences}.",
        "Pay is $y_{ref}$ there.",
    ] {
        assert!(facts::holds_a_fact(fact), "{fact}");
    }
    assert!(!facts::holds_a_fact(
        "We discuss this in \\autoref{sec:data} and Section ??."
    ));
}

#[test]
fn new_wording_has_to_keep_what_the_paragraph_reports() {
    let kept = facts::keep(
        "Pay rose by $1,526 (s.e. 0.3) and hours by 2.3%, or −0.5 percentage points, as in Suárez Serrato and Zidar (2016) and \\citet{moretti}. See Figure A.9, Section ??, and \\ref{tab:pay}, where $\\beta = 2$ in 2012. Hours rose by 2.3%.",
    );
    assert_eq!(
        kept,
        [
            "$1,526",
            "0.3",
            "2.3%",
            "−0.5 percentage points",
            "Suárez Serrato and Zidar (2016)",
            "\\citet{moretti}",
            "Figure A.9",
            "Section ??",
            "\\ref{tab:pay}",
            "$\\beta = 2$",
            "2012"
        ]
    );
    assert!(facts::keep("Attendance rises when classes shrink.").is_empty());
}

#[test]
fn the_prompt_and_the_dated_list_name_the_same_habits() {
    let prompt = include_str!("../../../../../prompts/declaude/habits.md");
    let list: Value =
        serde_json::from_str(include_str!("../../../../../prompts/declaude/habits.json")).unwrap();
    let section = prompt
        .split("THE HABITS")
        .nth(1)
        .unwrap()
        .split("WHAT IS FINE")
        .next()
        .unwrap();
    let named: Vec<&str> = section
        .split("\n\n")
        .filter_map(|paragraph| paragraph.trim().split(". ").next())
        .filter(|name| !name.is_empty())
        .collect();
    assert_eq!(named, habits::names());
    for habit in list["habits"].as_array().unwrap() {
        assert!(["strong", "moderate", "weak"].contains(&habit["support"].as_str().unwrap()));
        assert!(habit["source"].as_str().unwrap().starts_with("https://"));
        assert!(!habit["evidence"].as_str().unwrap().is_empty());
    }
    let offered = schemas::habits();
    let names = &offered["properties"]["sentences"]["items"]["properties"]["habit"]["enum"];
    assert_eq!(names.as_array().unwrap().len(), named.len() + 1);
}

#[test]
fn an_earlier_draft_says_what_stood_there_and_what_was_written_over() {
    let flagged = [
        number("We study how"),
        number("Ask the teachers"),
        number("Attendance rises"),
    ];
    // Each flagged paragraph beside `earlier`: whether it stood there, and what
    // is offered in its place.
    let beside = |earlier: &str| -> Vec<(bool, Vec<crate::models::EditVersion>)> {
        let parts = run(FIND, &options(), &paper(), None, &[], Some(8)).unwrap();
        let name = parts["parts"][0]["id"].as_str().unwrap().to_string();
        let rows: Vec<_> = flagged.iter().map(|at| row(*at, 90.0)).collect();
        let reports = [
            upstream(None, parts),
            upstream(Some(&name), json!({ "paragraphs": rows })),
            upstream(Some(TEST), tested(0, 0)),
        ];
        let product = run(
            VERDICTS,
            &Value::Null,
            &paper(),
            Some(earlier),
            &reports,
            None,
        );
        let verdicts: Verdicts = serde_json::from_value(product.unwrap()).unwrap();
        let (set, _) = report(&verdicts, marked_from(&verdicts, Vec::new()), Vec::new());
        let reading = set.reading.unwrap();
        flagged
            .iter()
            .map(|at| {
                let id = format!("P{at}");
                let edit = set.edits.iter().find(|edit| edit.id == id).unwrap();
                (
                    reading.paragraphs[at - 1].stood,
                    edit.versions.clone().unwrap(),
                )
            })
            .collect()
    };
    let before = "We look at whether class size changes attendance in 412 schools. Demographics, migration, and grade retention change enrollment too. We link school records to rosters of classes, and we only keep a school when it reports both every year, so that we compare the same schools throughout.";
    let other = "Hiring one more teacher costs a district about as much as two aides, and a district that borrows to build pays for the rooms over thirty years.";
    let found = beside(&format!("## 1. Introduction\n\n{before}\n\n{other}\n"));
    assert_eq!(found[0].1[0].kind, "earlier draft");
    assert_eq!(found[0].1[0].text, before);
    assert!(found.iter().all(|(stood, _)| !stood));
    // The other two have no paragraph there that became them.
    assert!(found[1].1.is_empty() && found[2].1.is_empty());

    // A second paragraph on the same subject doesn't get it too.
    let mut befores = [before; 2].map(|text| {
        earlier::Earlier::read(&format!("## 1. Data\n\n{text}\n"), &[])
            .of(&passages::read(&paper())[flagged[0] - 1])
    });
    earlier::settle(befores.iter_mut());
    assert_eq!(
        befores
            .iter()
            .filter(|before| !before.text.is_empty())
            .count(),
        1
    );

    // One that the paper still has wasn't written over by its neighbor.
    let kept = format!("{}\n\n{before}\n", paper());
    let same = earlier::Earlier::read(&format!("## 1. Data\n\n{before}\n"), &passages::read(&kept));
    let before = same.of(&passages::read(&paper())[flagged[0] - 1]);
    assert!(before.text.is_empty() && !before.stood);

    // Word for word in the draft, it has nothing to go back to.
    let teachers = passages::read(&paper())[flagged[1] - 1].text.clone();
    let found = beside(&format!("## 2. Data\n\n{teachers}\n\n{other}\n"));
    assert!(found[1].0 && found[1].1.is_empty());
}

#[test]
fn a_paragraph_the_reader_gives_to_the_authors_does_not_read_as_ai() {
    let labeled = |paragraph: usize, score: f64, label: &str| {
        let mut row = row(paragraph, score);
        row["label"] = json!(label);
        row
    };
    let (intro, results) = (number("We study how"), number("Attendance rises"));
    let largest = number("The effect is largest");
    let verdicts = read(
        &paper(),
        vec![
            labeled(intro, 40.0, "authors"),
            labeled(results, 40.0, "revised"),
            labeled(largest, 80.0, "model"),
        ],
        Some(tested(0, 0)),
    );
    assert!(verdicts.is(intro, Verdict::Clear));
    assert!(verdicts.is(results, Verdict::Ai) && verdicts.is(largest, Verdict::Ai));

    // The test counts the same way, so an AI passage given to its authors is
    // one the reader missed.
    let mut test = tested(0, 0);
    for row in test["paragraphs"].as_array_mut().unwrap() {
        row["label"] = json!("authors");
    }
    let verdicts = read(&paper(), vec![labeled(results, 80.0, "model")], Some(test));
    assert!(verdicts.test.finished && !verdicts.test.passed);
}

#[test]
fn a_paragraph_that_reads_as_ai_says_whether_its_sentences_were_checked() {
    let (intro, results) = (number("We study how"), number("Attendance rises"));
    let conclusion = number("The other cohorts");
    let teachers = number("Ask the teachers");
    let verdicts = verdicts_for(&[intro, results, conclusion]);
    // The reader answered for two of the three and named a habit in one. An
    // answer for a paragraph that doesn't read as AI counts for nothing.
    let sentences = vec![
        habit(intro, 1, "fine", ""),
        habit(intro, 2, "Empty caveat", "also reflects demographics"),
        habit(results, 1, "fine", ""),
        habit(teachers, 1, "fine", ""),
    ];
    let marked = marked_from(&verdicts, sentences.clone());
    assert_eq!(marked.checked, [intro, results]);
    // The step that screens the versions passes it on.
    let screened = run(
        VERSIONS,
        &Value::Null,
        &paper(),
        None,
        &[upstream(None, to_value(&marked).unwrap())],
        None,
    )
    .unwrap();
    let screened: Marked = serde_json::from_value(screened).unwrap();
    assert_eq!(screened.checked, marked.checked);

    let mut product = published(&verdicts, screened, Vec::new());
    let said = |set: &EditSet| -> Vec<Option<bool>> {
        let reading = set.reading.as_ref().unwrap();
        [intro, results, conclusion, teachers]
            .iter()
            .map(|at| reading.paragraphs[at - 1].checked)
            .collect()
    };
    let set: EditSet = serde_json::from_value(product["set"].clone()).unwrap();
    assert_eq!(said(&set), [Some(true), Some(true), Some(false), None]);

    // A review finished before its record said so tells it from the answers
    // it saved, and says nothing when it saved none.
    for paragraph in product["set"]["reading"]["paragraphs"]
        .as_array_mut()
        .unwrap()
    {
        paragraph.as_object_mut().unwrap().remove("checked");
    }
    let output = |step: &str, text: String| crate::models::StepOutput {
        step_id: step.into(),
        raw_text: text,
        ..Default::default()
    };
    let list = output("declaude_list", product.to_string());
    let answers = output(
        "declaude_find_habits/item_001",
        json!({ "sentences": sentences }).to_string(),
    );
    let read = |outputs: &[crate::models::StepOutput]| {
        crate::pipeline::editorial::product::from_outputs(outputs, &Value::Null, || None).unwrap()
    };
    assert_eq!(
        said(&read(&[answers, list.clone()])),
        [Some(true), Some(true), Some(false), None]
    );
    assert_eq!(said(&read(&[list])), [None; 4]);
}
