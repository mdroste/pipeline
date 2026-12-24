//! Whole checks against a local stand-in for Pangram.

use super::*;
use crate::pipeline::analyzers::REPORT_MARKDOWN_KEY;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const APPROVAL: &str = "0123456789abcdef0123456789abcdef";

/// Answers requests in order with `replies`, then repeats the last. A reply of
/// `""` closes the connection without one.
pub(crate) struct Stand {
    pub(crate) api: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Stand {
    pub(crate) async fn with(replies: Vec<String>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        tokio::spawn(async move {
            let mut next = 0;
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 8192];
                loop {
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request).into_owned();
                    let Some(head) = text.find("\r\n\r\n") else {
                        continue;
                    };
                    let length = text[..head]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if request.len() >= head + 4 + length || read == 0 {
                        break;
                    }
                }
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&request).into_owned());
                let reply = &replies[next.min(replies.len() - 1)];
                next += 1;
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        Self { api, asked }
    }

    /// How often text was sent.
    pub(crate) fn sent(&self) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.starts_with("POST "))
            .count()
    }
}

fn reply(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub(crate) fn accepted() -> String {
    reply("200 OK", r#"{"task_id":"task-1"}"#)
}

pub(crate) fn paper() -> String {
    let intro =
        "The first line opened in 2009 and cut the trip to the port to thirty-five minutes. "
            .repeat(4);
    let slop = "The findings underscore the pivotal role of transport in shaping opportunity. ";
    format!(
        "# 1 Introduction\n\n{intro}\n\n{slop}\n\n# 2 Conclusion\n\nIt mattered because it reached the harbor, and it did little for the hills.\n\n# References\n\nCard, David. 1994. Minimum wages. AER.\n"
    )
}

/// Pangram's answer for `text`: the sentence about a pivotal role is
/// AI-generated, the conclusion AI-assisted, the rest human.
pub(crate) fn result(text: &str) -> String {
    let chars = |at: usize| text[..at].chars().count();
    let slop = text.find("The findings").unwrap();
    let end = text.find("It mattered").unwrap();
    let windows: Vec<_> = [
        (0, slop, "Human Written", "High"),
        (slop, end, "AI-Generated", "High"),
        (end, text.len(), "AI-Assisted", "Low"),
    ]
    .into_iter()
    .map(|(from, to, label, confidence)| {
        json!({
            "text": &text[from..to],
            "label": label,
            "confidence": confidence,
            "start_index": chars(from),
            "end_index": chars(to),
            "word_count": 1,
            "is_humanized": true,
        })
    })
    .collect();
    reply(
        "200 OK",
        &json!({
            "stage": "STAGE_SUCCESS",
            "text": text,
            "version": "4.1",
            "headline": "AI Detected",
            "fraction_ai": 0.25,
            "fraction_ai_assisted": 0.15,
            "fraction_human": 0.6,
            "windows": windows,
        })
        .to_string(),
    )
}

struct Setup {
    _folder: tempfile::TempDir,
    receipts: Receipts,
}

fn setup() -> Setup {
    let folder = tempfile::tempdir().unwrap();
    let receipts = Receipts::at(&folder.path().join("checks"));
    Setup {
        _folder: folder,
        receipts,
    }
}

async fn check(
    setup: &Setup,
    stand: &Stand,
    change: impl FnOnce(&mut Request),
) -> Result<Value, String> {
    let source = paper();
    let mut request = Request {
        options: Options {
            approval: APPROVAL.into(),
            appendices: false,
            max_words: 1_000,
        },
        source: &source,
        method: "llm",
        run: "run-1",
        key: "pk-secret",
        api: &stand.api,
        receipts: &setup.receipts,
        limit: None,
        pause: Duration::from_millis(5),
    };
    change(&mut request);
    run(request, &|_| None).await
}

pub(crate) fn sent_text() -> String {
    text::select(&paper(), "llm", false).text
}

#[tokio::test]
async fn a_check_sends_the_prose_once_and_places_the_labels() {
    let setup = setup();
    let stand = Stand::with(vec![
        accepted(),
        reply("200 OK", r#"{"task_id":"task-1","stage":"STAGE_RUNNING"}"#),
        result(&sent_text()),
    ])
    .await;
    let value = check(&setup, &stand, |_| {}).await.unwrap();

    let asked = stand.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 3);
    assert!(asked[0].starts_with("POST /task HTTP/1.1"));
    let body: Value = serde_json::from_str(asked[0].split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["text"], sent_text());
    assert_eq!(body["public_dashboard_link"], false);
    assert_eq!(body.as_object().unwrap().len(), 3, "{body}");
    assert!(asked[1].starts_with("GET /task/task-1 HTTP/1.1"));

    let report = from_output(&value.to_string()).unwrap();
    assert_eq!(report.version, "4.1");
    assert_eq!(report.placement, PangramPlacement::Document);
    assert_eq!(
        (report.generated, report.assisted, report.human),
        (0.25, 0.15, 0.6)
    );
    assert_eq!(report.unchecked, ["References"]);
    let labels: Vec<_> = report
        .segments
        .iter()
        .map(|segment| segment.label)
        .collect();
    assert_eq!(
        labels,
        [
            PangramLabel::Human,
            PangramLabel::Generated,
            PangramLabel::Assisted
        ]
    );
    assert_eq!(report.segments[2].confidence, "low");
    assert_eq!(report.segments[1].words, 11);
    // The introduction is part labeled, the conclusion all of it.
    assert_eq!(report.sections.len(), 2);
    assert!(report.sections[0].generated > 0.1 && report.sections[0].generated < 0.4);
    assert_eq!(report.sections[1].assisted, 1.0);

    let markdown = value[REPORT_MARKDOWN_KEY].as_str().unwrap();
    assert!(markdown.contains("**25% AI-generated**"), "{markdown}");
    assert!(markdown.contains("don’t prove who wrote"), "{markdown}");
    assert!(markdown.contains("Not checked: References."), "{markdown}");
    assert!(markdown.contains("> The findings underscore"), "{markdown}");
    // Pangram's guess about intent is kept in the record, not the report.
    assert!(value["response"]["windows"][0]["is_humanized"]
        .as_bool()
        .unwrap());
    assert!(!markdown.contains("humanized"));
    // The record repeats neither the text nor the key.
    assert!(value["response"].get("text").is_none());
    assert!(value["response"]["windows"][0].get("text").is_none());
    assert!(!value.to_string().contains("pk-secret"));

    let receipt = setup.receipts.find(APPROVAL).unwrap().unwrap();
    assert_eq!(
        (receipt.state, receipt.run.as_str()),
        (State::Done, "run-1")
    );
}

#[tokio::test]
async fn a_resumed_review_collects_the_result_without_sending_again() {
    let setup = setup();
    // The first review ends while Pangram works.
    let working = reply("200 OK", r#"{"stage":"STAGE_RUNNING"}"#);
    let stand = Stand::with(vec![accepted(), working]).await;
    let stopped =
        tokio::time::timeout(Duration::from_millis(200), check(&setup, &stand, |_| {})).await;
    assert!(stopped.is_err());
    assert_eq!(
        setup.receipts.find(APPROVAL).unwrap().unwrap().state,
        State::Sent
    );

    let later = Stand::with(vec![result(&sent_text())]).await;
    let value = check(&setup, &later, |request| {
        // Even a limit lowered since doesn't stop what is already paid for.
        request.limit = Some(0.01);
        request.run = "run-2";
    })
    .await
    .unwrap();
    assert_eq!(later.sent(), 0);
    assert!(from_output(&value.to_string()).is_some());

    // A repeat of the finished review uses the saved report, offline.
    let gone = Stand::with(vec![reply("404 Not Found", "")]).await;
    let source = paper();
    let request = Request {
        options: Options {
            approval: APPROVAL.into(),
            max_words: 1_000,
            ..Default::default()
        },
        source: &source,
        method: "llm",
        run: "run-3",
        key: "pk-secret",
        api: &gone.api,
        receipts: &setup.receipts,
        limit: None,
        pause: Duration::from_millis(5),
    };
    let again = run(request, &|run| {
        (run == "run-2").then(|| json!({"kept": true}))
    })
    .await
    .unwrap();
    assert_eq!(again["kept"], true);
    assert!(gone.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn nothing_is_sent_when_the_check_should_not_start() {
    let setup = setup();
    let stand = Stand::with(vec![accepted()]).await;
    let over = check(&setup, &stand, |request| request.options.max_words = 60)
        .await
        .unwrap_err();
    assert!(
        over.contains("more than the 60") && over.contains("nothing was sent"),
        "{over}"
    );
    let dear = check(&setup, &stand, |request| request.limit = Some(0.04))
        .await
        .unwrap_err();
    assert!(dear.contains("$0.04 limit"), "{dear}");
    let short = check(&setup, &stand, |request| {
        request.source = "# Memo\n\nOnly a few words are here to check today.\n";
    })
    .await
    .unwrap_err();
    assert!(short.contains("at least 50 words"), "{short}");
    let unapproved = check(&setup, &stand, |request| {
        request.options.approval = String::new()
    })
    .await
    .unwrap_err();
    assert!(unapproved.contains("New review"), "{unapproved}");
    let row = format!(
        "{:<58}{}\n",
        "Attendance rises when classes are smaller, and the",
        "effect is largest in the first grade of a school."
    );
    let columns: &'static str = format!("<!-- PAGE 1 -->\n{}", row.repeat(30)).leak();
    let mixed = check(&setup, &stand, |request| {
        request.source = columns;
        request.method = "pdftotext";
    })
    .await
    .unwrap_err();
    assert!(
        mixed.contains("two columns") && mixed.contains("Nothing was sent"),
        "{mixed}"
    );
    assert!(stand.asked.lock().unwrap().is_empty());
    assert!(setup.receipts.all().is_empty());
}

/// The view of a document that a review's steps read.
fn view(text: &str, method: &str) -> String {
    let run = tempfile::tempdir().unwrap();
    crate::document_bundle::build(
        &crate::models::ExtractionResult {
            text: text.into(),
            method: method.into(),
            source_path: "paper.pdf".into(),
            paper_hash: "0123456789abcdef".into(),
            quality_notes: vec!["Some symbols in this document could not be read.".into()],
        },
        run.path(),
    )
    .unwrap()
    .bundle
    .to_markdown_with_text(text)
}

/// A document without an abstract or an introduction, as each method reads it.
fn memo(method: &str) -> String {
    let line = "The first line opened in 2009 and cut the trip to the port by half an hour.\n";
    let prose = line.repeat(6);
    match method {
        "pdftotext" => format!("<!-- PAGE 1 -->\n{prose}\n<!-- PAGE 2 -->\n{prose}"),
        _ => format!("# Bus lines\n\n{prose}\n## Costs\n\n{prose}\n## Routes\n\n{prose}"),
    }
}

#[tokio::test]
async fn a_check_sends_the_text_its_price_was_for() {
    for method in ["pdftotext", "docx", "llm"] {
        let text = memo(method);
        let priced = text::select(&text, method, false);
        let view: &'static str = view(&text, method).leak();
        let (setup, stand) = (setup(), Stand::with(vec![accepted()]).await);
        let _ = tokio::time::timeout(
            Duration::from_millis(200),
            check(&setup, &stand, |request| {
                request.source = view;
                request.method = method;
                request.options.max_words = priced.words();
            }),
        )
        .await;
        let asked = stand.asked.lock().unwrap().clone();
        let sent = asked
            .first()
            .unwrap_or_else(|| panic!("{method} was refused"));
        let body: Value = serde_json::from_str(sent.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body["text"], priced.text, "{method}");
    }
}

/// Pipeline once sent a Word file's table cells too. A check sent that way is
/// collected for the text that was sent, not refused as another text.
#[tokio::test]
async fn a_word_check_sent_with_its_cells_can_still_be_collected() {
    let cell = "Coverage starts in 2009 and ends in 2015.";
    let word: &'static str = format!(
        "{}\n\n## Extracted tables\n\n### Table 1\n\n| District | {cell} |\n| --- | --- |\n\n",
        paper().trim_end().replace(
            "# 2 Conclusion",
            &format!("District\n\n{cell}\n\n# 2 Conclusion")
        )
    )
    .leak();
    let setup = setup();
    let earlier = text::select(word, "", false).text;
    assert!(earlier.contains(cell));
    assert!(!text::select(word, "docx", false).text.contains(cell));
    let receipt = |text: &str| Receipt {
        approval: APPROVAL.into(),
        state: State::Failed,
        task: "task".into(),
        text: format!("{:x}", Sha256::digest(text.as_bytes())),
        words: 100,
        appendices: false,
        run: "run-1".into(),
        created: chrono::Utc::now().to_rfc3339(),
    };
    let stand = Stand::with(vec![accepted()]).await;
    for (sent, answer) in [
        (earlier.as_str(), "couldn’t finish"),
        ("Else.", "text changed"),
    ] {
        setup.receipts.save(&receipt(sent)).unwrap();
        let error = check(&setup, &stand, |request| {
            request.source = word;
            request.method = "docx";
        })
        .await
        .unwrap_err();
        assert!(error.contains(answer), "{error}");
    }
}

#[tokio::test]
async fn a_refusal_leaves_the_approval_unused() {
    for (status, says) in [
        ("402 Payment Required", "enough credits"),
        ("401 Unauthorized", "didn’t accept this key"),
        ("422 Unprocessable Entity", "too long"),
        ("503 Service Unavailable", "isn’t available"),
    ] {
        let setup = setup();
        let stand = Stand::with(vec![reply(status, "pk-secret detail")]).await;
        let error = check(&setup, &stand, |_| {}).await.unwrap_err();
        assert!(
            error.contains(says) && !error.contains("detail"),
            "{status}: {error}"
        );
        assert_eq!(setup.receipts.find(APPROVAL).unwrap(), None);
        // The same approval works once the problem is fixed.
        let fixed = Stand::with(vec![accepted(), result(&sent_text())]).await;
        check(&setup, &fixed, |_| {}).await.unwrap();
    }
    let setup = setup();
    let nobody = check(
        &setup,
        &Stand {
            api: "http://127.0.0.1:1".into(),
            asked: Default::default(),
        },
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(nobody.contains("Couldn’t reach Pangram"), "{nobody}");
    assert_eq!(setup.receipts.find(APPROVAL).unwrap(), None);
}

#[tokio::test]
async fn a_text_that_may_have_arrived_is_never_sent_again() {
    // The connection drops, a server error, and an answer without a number.
    for lost in [
        String::new(),
        reply("500 Internal Server Error", ""),
        reply("200 OK", "{}"),
    ] {
        let setup = setup();
        let stand = Stand::with(vec![lost, accepted()]).await;
        let error = check(&setup, &stand, |_| {}).await.unwrap_err();
        assert!(error.contains("may have charged"), "{error}");
        assert_eq!(
            setup.receipts.find(APPROVAL).unwrap().unwrap().state,
            State::Sending
        );
        let again = check(&setup, &stand, |_| {}).await.unwrap_err();
        assert!(again.contains("may have charged"), "{again}");
        assert_eq!(stand.sent(), 1);
    }
}

#[tokio::test]
async fn a_busy_service_is_asked_again_and_a_dropped_answer_is_waited_out() {
    let setup = setup();
    let busy = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let stand = Stand::with(vec![
        busy.into(),
        accepted(),
        String::new(),
        reply("503 Service Unavailable", ""),
        result(&sent_text()),
    ])
    .await;
    let value = check(&setup, &stand, |_| {}).await.unwrap();
    assert!(from_output(&value.to_string()).is_some());
    // The first was refused outright, so only the second was a submission.
    assert_eq!(stand.sent(), 2);

    let setup = self::setup();
    let stand = Stand::with(vec![busy.into()]).await;
    let error = check(&setup, &stand, |_| {}).await.unwrap_err();
    assert!(error.contains("Nothing was sent"), "{error}");
    assert_eq!(setup.receipts.find(APPROVAL).unwrap(), None);
}

#[tokio::test]
async fn a_failed_or_forgotten_check_says_so() {
    let setup = setup();
    let stand = Stand::with(vec![
        accepted(),
        reply(
            "200 OK",
            r#"{"stage":"STAGE_FAILED","headline":"preprocessing"}"#,
        ),
    ])
    .await;
    let failed = check(&setup, &stand, |_| {}).await.unwrap_err();
    assert!(failed.contains("couldn’t finish"), "{failed}");
    assert!(check(&setup, &stand, |_| {})
        .await
        .unwrap_err()
        .contains("couldn’t finish"));
    assert_eq!(stand.sent(), 1);

    let setup = self::setup();
    let stand = Stand::with(vec![accepted(), reply("404 Not Found", "")]).await;
    let gone = check(&setup, &stand, |_| {}).await.unwrap_err();
    assert!(gone.contains("no longer has the result"), "{gone}");
}

#[tokio::test]
async fn an_approval_is_for_one_text() {
    let setup = setup();
    let stand = Stand::with(vec![accepted(), result(&sent_text())]).await;
    check(&setup, &stand, |_| {}).await.unwrap();
    let changed = paper().replace("2009", "2010");
    let error = check(&setup, &stand, |request| {
        request.source = Box::leak(changed.into_boxed_str());
    })
    .await
    .unwrap_err();
    assert!(error.contains("text changed"), "{error}");
    assert_eq!(stand.sent(), 1);
}

#[tokio::test]
async fn labels_that_cannot_be_placed_still_leave_the_shares() {
    let setup = setup();
    let own = "Something different came back from the service, and nothing in it matches.";
    let windows = json!([{"text": own, "label": "AI-Generated", "confidence": "High", "start_index": 0, "end_index": own.len()}]);
    let answer = |windows: &Value| {
        reply(
            "200 OK",
            &json!({"stage": "STAGE_SUCCESS", "text": own, "version": "4.1", "fraction_ai": 1.0, "windows": windows}).to_string(),
        )
    };
    let stand = Stand::with(vec![accepted(), answer(&windows)]).await;
    let value = check(&setup, &stand, |_| {}).await.unwrap();
    let report = from_output(&value.to_string()).unwrap();
    assert_eq!(report.placement, PangramPlacement::Returned);
    assert_eq!(report.paragraphs[0].pieces[0].text, own);
    assert_eq!((report.generated, report.human), (1.0, 0.0));

    // Overlapping segments from an older model can't be drawn at all.
    let setup = self::setup();
    let overlap = json!([
        {"text": "", "label": "AI", "start_index": 0, "end_index": 30},
        {"text": "", "label": "Human", "start_index": 10, "end_index": 40},
    ]);
    let stand = Stand::with(vec![accepted(), answer(&overlap)]).await;
    let value = check(&setup, &stand, |_| {}).await.unwrap();
    let report = from_output(&value.to_string()).unwrap();
    assert_eq!(report.placement, PangramPlacement::Missing);
    assert!(report.paragraphs.is_empty());
    assert_eq!(report.generated, 1.0);
}

#[test]
fn labels_are_read_by_their_words() {
    for (value, expected) in [
        ("AI-Generated", PangramLabel::Generated),
        ("AI-Assisted", PangramLabel::Assisted),
        ("Human Written", PangramLabel::Human),
        ("Uncertain", PangramLabel::Unknown),
    ] {
        assert_eq!(label(value), expected, "{value}");
    }
    assert_eq!(number(11_420), "11,420");
    assert_eq!(number(420), "420");
}
