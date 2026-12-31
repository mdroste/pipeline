//! The Crossref path through a local HTTP server, so that lookups, notices,
//! and the report go through the real client.

use super::super::*;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;

/// Serves a JSON body chosen from each request's path and query.
fn fake_crossref(answer: impl Fn(&str) -> (u16, Value) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buffer = [0u8; 8192];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let target = request.split_whitespace().nth(1).unwrap_or_default();
            let (status, body) = answer(target);
            let body = body.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{address}")
}

fn record(doi: &str, title: &str, family: &str, year: u16, kind: &str) -> Value {
    json!({
        "DOI": doi,
        "title": [title],
        "author": [{"family": family}],
        "issued": {"date-parts": [[year]]},
        "container-title": ["Journal"],
        "type": kind,
    })
}

fn retraction_of(doi: &str) -> Value {
    json!({"message": {"items": [{
        "DOI": "10.1/notice",
        "update-to": [{"DOI": doi, "type": "retraction", "source": "retraction-watch"}]
    }]}})
}

fn listed(text: &str, doi: Option<&str>) -> Reference {
    Reference {
        index: 1,
        text: text.into(),
        first_author: bibliography::first_family(text),
        year: bibliography::year(text),
        doi: doi.map(str::to_string),
        origin: "bibliography",
        status: "not_checked",
        ..Default::default()
    }
}

/// The finding about `CITED`, which has no key or DOI.
fn cited_id(status: &str) -> String {
    format!("reference-{}-{status}", identity(&listed(CITED, None)))
}

fn options(max_references: usize) -> Options {
    Options {
        network: true,
        check_retractions: true,
        max_references,
    }
}

fn finding_ids(output: &Value) -> Vec<String> {
    output["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

fn whole_report(output: &Value) -> String {
    output["findings"].to_string()
}

const TITLE: &str = "Wage Effects of the Regional Minimum Standard";
const CITED: &str =
    "Rivera, Ana. 2013. Wage Effects of the Regional Minimum Standard. American Economic Review.";

#[tokio::test]
async fn a_confirmed_match_reports_its_retraction() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, retraction_of("10.1/real"))
        } else {
            (
                200,
                json!({"message": {"items": [record("10.1/real", TITLE, "Rivera", 2013, "journal-article")]}}),
            )
        }
    });
    let output = report(
        vec![listed(CITED, None)],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "retracted");
    assert!(finding_ids(&output).contains(&cited_id("retracted")));
    assert_eq!(output["references"][0]["notices"][0]["type"], "retraction");
}

fn update_of(doi: &str, kind: &str) -> Value {
    json!({"message": {"items": [{
        "DOI": "10.1/notice",
        "update-to": [{"DOI": doi, "type": kind, "source": "publisher"}]
    }]}})
}

#[tokio::test]
async fn a_confirmed_match_reports_a_partial_retraction_however_crossref_names_it() {
    for kind in [
        "partial_retraction",
        "partial-retraction",
        "Partial Retraction",
    ] {
        let api = fake_crossref(move |target| {
            if target.contains("filter=updates") {
                (200, update_of("10.1/real", kind))
            } else {
                (
                    200,
                    json!({"message": {"items": [record("10.1/real", TITLE, "Rivera", 2013, "journal-article")]}}),
                )
            }
        });
        let output = report(
            vec![listed(CITED, None)],
            LocalChecks::default(),
            &options(10),
            &api,
        )
        .await
        .unwrap();
        assert_eq!(
            output["references"][0]["status"], "partially_retracted",
            "{kind}"
        );
        let finding = finding_with_id(&output, &cited_id("partially_retracted"));
        assert_eq!(finding["severity"], "medium");
        assert!(finding["problem"]
            .as_str()
            .unwrap()
            .contains("has been partly retracted"));
    }
}

#[test]
fn any_notice_worded_as_a_retraction_is_flagged() {
    let notice = |kind: &str| crossref::Notice {
        kind: kind.into(),
        notice_doi: "10.1/notice".into(),
        source: String::new(),
    };
    for (kinds, expected) in [
        (vec!["retraction"], Some("retracted")),
        (vec!["retraction_notice"], Some("retracted")),
        (vec!["partial_retraction", "retraction"], Some("retracted")),
        (vec!["retraction_partial"], Some("partially_retracted")),
        (vec!["partial_withdrawal"], Some("partially_retracted")),
        (
            vec!["correction", "partial_retraction"],
            Some("partially_retracted"),
        ),
        (vec!["correction"], Some("corrected")),
        (vec!["new_version"], None),
    ] {
        let notices: Vec<_> = kinds.iter().map(|kind| notice(kind)).collect();
        assert_eq!(notice_flag(&notices), expected, "{kinds:?}");
    }
}

#[tokio::test]
async fn a_serial_item_doi_is_looked_up_whole() {
    const DOI: &str = "10.1002/(sici)1099-1255(199601)11:1<1::aid-jae372>3.0.co;2-d";
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, json!({"message": {"items": []}}))
        } else if target.contains("3.0.co;2-d") {
            (
                200,
                json!({"message": record(DOI, TITLE, "Rivera", 2013, "journal-article")}),
            )
        } else {
            (404, json!({}))
        }
    });
    let text = format!("{CITED} doi:10.1002/(SICI)1099-1255(199601)11:1<1::AID-JAE372>3.0.CO;2-D");
    let output = report(
        vec![listed(&text, bibliography::doi(&text).as_deref())],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "matched");
}

#[tokio::test]
async fn a_retraction_on_a_different_authors_record_never_reaches_the_citation() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, retraction_of("10.1/other"))
        } else {
            (
                200,
                json!({"message": {"items": [record("10.1/other", TITLE, "Stranger", 2013, "journal-article")]}}),
            )
        }
    });
    let output = report(
        vec![listed(CITED, None)],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    let reference = &output["references"][0];
    assert_eq!(reference["status"], "metadata_mismatch");
    assert!(reference.get("notices").is_none());
    let ids = finding_ids(&output);
    assert!(!ids.iter().any(|id| id.ends_with("-retracted")), "{ids:?}");
    let text = whole_report(&output);
    assert!(text.contains("could not be confirmed"), "{text}");
    assert!(!text.contains("has been retracted"), "{text}");
}

#[tokio::test]
async fn a_retraction_on_a_partly_matching_record_keeps_the_reference_ambiguous() {
    let partial = "Wage Effects of the Regional Minimum Standard in Towns";
    let api = fake_crossref(move |target| {
        if target.contains("filter=updates") {
            (200, retraction_of("10.1/near"))
        } else {
            (
                200,
                json!({"message": {"items": [record("10.1/near", partial, "Rivera", 2013, "journal-article")]}}),
            )
        }
    });
    let output = report(
        vec![listed(CITED, None)],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "ambiguous");
    let ids = finding_ids(&output);
    assert_eq!(ids, vec![cited_id("ambiguous")]);
    let text = whole_report(&output);
    assert!(text.contains("could not be confirmed"), "{text}");
    assert!(!text.contains("has been retracted"), "{text}");
}

#[tokio::test]
async fn a_record_too_thin_to_identify_the_work_never_retracts_it() {
    for (title, family) in [(TITLE, ""), ("Regional Standard", "Rivera")] {
        let api = fake_crossref(move |target| {
            if target.contains("filter=updates") {
                return (200, retraction_of("10.1/thin"));
            }
            let mut work = record("10.1/thin", title, family, 2013, "journal-article");
            if family.is_empty() {
                work["author"] = json!([]);
            }
            (200, json!({"message": {"items": [work]}}))
        });
        let output = report(
            vec![listed(CITED, None)],
            LocalChecks::default(),
            &options(10),
            &api,
        )
        .await
        .unwrap();
        assert_eq!(output["references"][0]["status"], "ambiguous");
        let text = whole_report(&output);
        assert!(text.contains("could not be confirmed"), "{text}");
        assert!(!text.contains("has been retracted"), "{text}");
    }
}

#[tokio::test]
async fn a_published_version_found_by_search_does_not_retract_the_cited_working_paper() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, retraction_of("10.1/journal"))
        } else {
            (
                200,
                json!({"message": {"items": [record("10.1/journal", TITLE, "Rivera", 2016, "journal-article")]}}),
            )
        }
    });
    let cited = CITED.replace("American Economic Review", "NBER Working Paper 1234");
    let output = report(
        vec![listed(&cited, None)],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "other_version");
    let text = whole_report(&output);
    assert!(text.contains("could not be confirmed"), "{text}");
    assert!(!text.contains("has been retracted"), "{text}");
}

#[tokio::test]
async fn a_cited_doi_with_a_different_year_still_reports_its_retraction() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, retraction_of("10.1/real"))
        } else {
            (
                200,
                json!({"message": record("10.1/real", TITLE, "Rivera", 2016, "journal-article")}),
            )
        }
    });
    let output = report(
        vec![listed(CITED, Some("10.1/real"))],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "retracted");
}

#[tokio::test]
async fn a_journal_article_beats_the_same_titled_working_paper_ranked_below_it() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, retraction_of("10.1/journal"))
        } else {
            (
                200,
                json!({"message": {"items": [
                    record("10.1/journal", TITLE, "Rivera", 2013, "journal-article"),
                    record("10.3386/w1", TITLE, "Rivera", 2010, "report"),
                ]}}),
            )
        }
    });
    let output = report(
        vec![listed(CITED, None)],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["matched"]["doi"], "10.1/journal");
    assert_eq!(
        output["references"][0]["status"], "retracted",
        "the retraction lookup follows the selected record"
    );
}

fn candidate(doi: &str, year: u16, kind: &str) -> crossref::Work {
    crossref::Work {
        doi: doi.into(),
        title: TITLE.into(),
        families: vec!["Rivera".into()],
        year: Some(year),
        kind: kind.into(),
        ..Default::default()
    }
}

#[test]
fn a_full_title_beats_a_prefix_from_the_same_author_and_year() {
    let full = candidate("10.1/full", 2013, "journal-article");
    let mut short = candidate("10.1/short", 2013, "journal-article");
    short.title = "Wage Effects of the Regional Minimum".into();
    let works = [short, full];
    let picked = best_candidate(&works, &listed(CITED, None)).unwrap();
    assert_eq!(picked.doi, "10.1/full");
}

#[test]
fn candidate_ties_break_on_year_kind_and_then_crossrefs_order() {
    let journal = candidate("10.1/journal", 2013, "journal-article");
    let report_record = candidate("10.3386/w1", 2010, "report");

    let works = [report_record.clone(), journal.clone()];
    let picked = best_candidate(&works, &listed(CITED, None)).unwrap();
    assert_eq!(picked.doi, "10.1/journal", "the cited year decides");

    let undated = CITED.replace("2013. ", "");
    let picked = best_candidate(&works, &listed(&undated, None)).unwrap();
    assert_eq!(picked.doi, "10.1/journal", "published work by default");

    let working = undated.replace("American Economic Review", "NBER Working Paper 1234");
    let picked = best_candidate(&works, &listed(&working, None)).unwrap();
    assert_eq!(
        picked.doi, "10.3386/w1",
        "a cited working paper keeps its kind"
    );

    let same = [
        journal.clone(),
        candidate("10.1/second", 2013, "journal-article"),
    ];
    let picked = best_candidate(&same, &listed(CITED, None)).unwrap();
    assert_eq!(picked.doi, "10.1/journal", "Crossref's ranking stands");
}

fn finding_with_id<'a>(output: &'a Value, id: &str) -> &'a Value {
    output["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("no finding {id}: {}", output["findings"]))
}

/// A bibliography with a duplicate, a malformed DOI, and an undefined key.
fn flawed_bibliography(dir: &std::path::Path) -> (Vec<Reference>, LocalChecks) {
    std::fs::write(
        dir.join("refs.bib"),
        "@article{a, author={Card, David}, title={Minimum Wages}, year={1994}, doi={10.1257/aer.84.4.772}}\n@article{b, author={Neumark, David}, title={Comment}, year={2000}, doi={not a doi}}\n@article{c, author={Card, David}, title={Minimum Wages}, year={1994}, doi={10.1257/AER.84.4.772}}",
    )
    .unwrap();
    let tex = dir.join("paper.tex");
    std::fs::write(&tex, "x").unwrap();
    collect(
        None,
        r"\cite{a,b,c} \citep{missing} \bibliography{refs}",
        tex.to_str().unwrap(),
    )
}

fn assert_local_results_and_the_outage_are_reported(output: &Value, retractions: bool) {
    assert_eq!(output["summary"]["matched"], Value::Null);
    let outage = finding_with_id(output, "references-crossref-unavailable");
    assert_eq!(outage["severity"], "medium");
    assert_eq!(output["findings"][0]["id"], outage["id"]);
    let problem = outage["problem"].as_str().unwrap();
    assert!(problem.contains("could not be reached"), "{problem}");
    assert!(
        problem.contains("whether each work can be found"),
        "{problem}"
    );
    assert_eq!(problem.contains("retractions"), retractions, "{problem}");
    assert_eq!(
        finding_with_id(output, "references-undefined-citations")["problem"]
            .as_str()
            .unwrap(),
        "This key is cited but missing from the bibliography files: missing."
    );
    finding_with_id(output, "references-duplicate-key-a-key-c");
    finding_with_id(output, "references-malformed-dois");
    assert!(crate::findings::parse_value(output, "refs", "References").is_some());
}

#[tokio::test]
async fn an_unreachable_crossref_keeps_local_results_and_says_what_did_not_run() {
    // A port with no listener: every connection is refused.
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (references, checks) = flawed_bibliography(dir.path());
    let output = report(
        references,
        checks,
        &options(10),
        &format!("http://{closed}"),
    )
    .await
    .unwrap();
    assert_local_results_and_the_outage_are_reported(&output, true);
}

#[tokio::test]
async fn crossref_errors_on_every_lookup_count_as_an_outage_without_retraction_checks() {
    let api = fake_crossref(|_| (400, json!({})));
    let dir = tempfile::tempdir().unwrap();
    let (references, checks) = flawed_bibliography(dir.path());
    let without_retractions = Options {
        check_retractions: false,
        ..options(10)
    };
    let output = report(references, checks, &without_retractions, &api)
        .await
        .unwrap();
    assert_local_results_and_the_outage_are_reported(&output, false);
}

#[tokio::test]
async fn an_outage_part_way_through_reports_every_unchecked_reference() {
    let served = std::sync::atomic::AtomicUsize::new(0);
    let api = fake_crossref(move |target| {
        if target.contains("filter=updates") {
            return (200, json!({"message": {"items": []}}));
        }
        match served.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => (
                200,
                json!({"message": record("10.1/real", TITLE, "Rivera", 2013, "journal-article")}),
            ),
            _ => (400, json!({})),
        }
    });
    let references: Vec<Reference> = (0..6)
        .map(|index| {
            let mut item = listed(CITED, Some("10.1/real"));
            item.index = index + 1;
            item
        })
        .collect();
    let output = report(references, LocalChecks::default(), &options(10), &api)
        .await
        .unwrap();
    assert_eq!(output["summary"]["matched"], 1);
    assert_eq!(output["summary"]["lookup_failed"], 3);
    assert_eq!(output["summary"]["not_checked"], 2);
    let finding = output["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "references-not-checked-failed-lookups")
        .unwrap();
    assert!(finding["problem"]
        .as_str()
        .unwrap()
        .starts_with("5 of 6 references were not checked"));
}

#[tokio::test]
async fn references_past_the_limit_are_reported() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, json!({"message": {"items": []}}))
        } else {
            (
                200,
                json!({"message": record("10.1/real", TITLE, "Rivera", 2013, "journal-article")}),
            )
        }
    });
    let references: Vec<Reference> = (0..3)
        .map(|index| {
            let mut item = listed(CITED, Some("10.1/real"));
            item.index = index + 1;
            item
        })
        .collect();
    let output = report(references, LocalChecks::default(), &options(2), &api)
        .await
        .unwrap();
    assert_eq!(output["summary"]["not_checked"], 1);
    let text = whole_report(&output);
    assert!(
        text.contains("Only the first 2 of 3 references were checked"),
        "{text}"
    );
}

#[tokio::test]
async fn a_failed_retraction_lookup_is_reported() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (400, json!({}))
        } else {
            (
                200,
                json!({"message": record("10.1/real", TITLE, "Rivera", 2013, "journal-article")}),
            )
        }
    });
    let output = report(
        vec![listed(CITED, Some("10.1/real"))],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "matched");
    let text = whole_report(&output);
    assert!(
        text.contains("The retraction check failed for 1 reference, so a retraction or correction of this work would not appear"),
        "{text}"
    );
}

#[tokio::test]
async fn offline_runs_report_malformed_dois_in_a_document_bibliography() {
    let text = "Intro.\n\nReferences\n[1] Card, D. 1994. Minimum wages. AER. doi:10.1257.\n[2] Neumark, D. 2000. A comment on wages. AER. https://doi.org/not-a-doi\n[3] Autor, D. 2013. The China syndrome. AER. doi:10.1257/aer.103.6.2121";
    let output = run(None, text, "", &json!({}), crossref::API)
        .await
        .unwrap();
    assert_eq!(output["local_checks"]["malformed_dois"], json!([1, 2]));
    let finding = output["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "references-malformed-dois")
        .unwrap();
    let problem = finding["problem"].as_str().unwrap();
    assert!(problem.contains("Reference 1, Reference 2"), "{problem}");
    assert!(crate::findings::parse_value(&output, "refs", "References").is_some());
}

#[tokio::test]
async fn offline_runs_report_malformed_dois_in_a_bib_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("refs.bib"),
        "@article{a, author={Card, David}, title={Minimum Wages}, year={1994}, doi={not a doi}}",
    )
    .unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "x").unwrap();
    let output = run(
        None,
        r"\cite{a} \bibliography{refs}",
        tex.to_str().unwrap(),
        &json!({}),
        crossref::API,
    )
    .await
    .unwrap();
    assert!(whole_report(&output).contains("Reference 1 (a)"));
}

#[tokio::test]
async fn text_that_is_not_an_entry_never_reaches_a_search() {
    let queries = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = queries.clone();
    let api = fake_crossref(move |target| {
        seen.lock().unwrap().push(target.to_string());
        if target.contains("filter=updates") {
            (200, json!({"message": {"items": []}}))
        } else {
            (
                200,
                json!({"message": {"items": [record("10.1/real", TITLE, "Rivera", 2013, "journal-article")]}}),
            )
        }
    });
    let mut appendix = listed(
        "However, the unpublished estimator is consistent for the sample of 2019 under the stated conditions.",
        None,
    );
    appendix.index = 2;
    let output = report(
        vec![listed(CITED, None), appendix],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    let queries = queries.lock().unwrap();
    assert!(queries.iter().any(|query| query.contains("Rivera")));
    assert!(
        queries.iter().all(|query| !query.contains("unpublished")),
        "{queries:?}"
    );
    assert_eq!(output["summary"]["matched"], 1);
    assert_eq!(output["summary"]["not_checked"], 1);
    assert_eq!(
        output["references"][1]["reason"],
        super::super::lookups::NOT_ENTRY_SHAPED
    );
    let text = whole_report(&output);
    assert!(
        text.contains("1 of 2 references were not sent to Crossref"),
        "{text}"
    );
    assert!(!text.contains("lookups failed"), "{text}");
}

#[tokio::test]
async fn an_author_in_the_title_or_a_partial_title_cannot_confirm_a_retraction() {
    let full = "Taylor Rules and Monetary Policy in Emerging Markets";
    let short = "Taylor Rules and Monetary Policy";
    let cited = format!("Rivera, Ana. 2013. {full}. American Economic Review.");
    for (title, author, expected) in [
        (short, "Taylor", "metadata_mismatch"),
        (full, "Taylor", "metadata_mismatch"),
        (short, "Rivera", "ambiguous"),
    ] {
        let api = fake_crossref(move |target| {
            if target.contains("filter=updates") {
                (200, retraction_of("10.1/other"))
            } else {
                let other = record("10.1/other", title, author, 2013, "journal-article");
                (200, json!({"message": {"items": [other]}}))
            }
        });
        let output = report(
            vec![listed(&cited, None)],
            LocalChecks::default(),
            &options(10),
            &api,
        )
        .await
        .unwrap();
        assert_eq!(output["references"][0]["status"], expected);
        assert!(output["references"][0].get("notices").is_none());
        assert!(whole_report(&output).contains("could not be confirmed"));
        assert!(!whole_report(&output).contains("has been retracted"));
    }
}

#[tokio::test]
async fn name_particles_and_suffixes_still_confirm_a_retraction() {
    let cases = [
        ("Van Reenen, John", None, "Van Reenen"),
        ("J. Van Reenen", None, "Van Reenen"),
        ("Reenen, John", Some("Reenen"), "Van Reenen"),
        ("De Loecker, Jan", None, "De Loecker"),
        ("Loecker, Jan", Some("Loecker"), "De Loecker"),
        ("Lucas Jr., Robert E.", None, "Lucas"),
        ("de Chaisemartin, Clement", None, "de Chaisemartin"),
    ];
    for (author, parsed, family) in cases {
        for by_doi in [true, false] {
            let api = fake_crossref(move |target| {
                let work = record("10.1/real", TITLE, family, 2013, "journal-article");
                if target.contains("filter=updates") {
                    (200, retraction_of("10.1/real"))
                } else if by_doi {
                    (200, json!({"message": work}))
                } else {
                    (200, json!({"message": {"items": [work]}}))
                }
            });
            let text = format!("{author}. 2013. {TITLE}. American Economic Review.");
            let mut item = listed(&text, by_doi.then_some("10.1/real"));
            if let Some(parsed) = parsed {
                item.first_author = Some(parsed.into());
            }
            let output = report(vec![item], LocalChecks::default(), &options(10), &api)
                .await
                .unwrap();
            assert_eq!(
                output["references"][0]["status"], "retracted",
                "{author} against {family}, by DOI: {by_doi}"
            );
        }
    }

    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, json!({"message": {"items": []}}))
        } else {
            (
                200,
                json!({"message": record("10.1/real", TITLE, "Müller", 2013, "journal-article")}),
            )
        }
    });
    let text = format!("Miller, Ana. 2013. {TITLE}. American Economic Review.");
    let output = report(
        vec![listed(&text, Some("10.1/real"))],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    assert_eq!(output["references"][0]["status"], "metadata_mismatch");
}

#[tokio::test]
async fn a_doi_cut_at_a_line_break_is_joined_before_it_is_reported_missing() {
    let joined = "10.1016/j.jfineco.2019.03.012";
    let api = fake_crossref(move |target| {
        if target.contains("filter=updates") {
            (200, json!({"message": {"items": []}}))
        } else if target.ends_with("j.jfineco.2019.03.012") {
            (
                200,
                json!({"message": record(joined, TITLE, "Rivera", 2013, "journal-article")}),
            )
        } else if target.starts_with("/works?") {
            (200, json!({"message": {"items": []}}))
        } else {
            (404, json!({}))
        }
    });
    let text = format!(
        "Rivera, Ana. 2013. {TITLE}. Journal of Financial Economics. https://doi.org/10.1016/j.jfineco.2019. 03.012"
    );
    let item = listed(&text, bibliography::doi(&text).as_deref());
    assert_eq!(item.doi.as_deref(), Some("10.1016/j.jfineco.2019"));
    let output = report(vec![item], LocalChecks::default(), &options(10), &api)
        .await
        .unwrap();
    assert_eq!(output["references"][0]["status"], "matched");
    assert_eq!(output["references"][0]["doi"], joined);
}

#[tokio::test]
async fn an_unknown_doi_falls_back_to_a_search_by_the_entry_details() {
    let api = fake_crossref(|target| {
        if target.contains("filter=updates") {
            (200, json!({"message": {"items": []}}))
        } else if target.starts_with("/works?") {
            (
                200,
                json!({"message": {"items": [record("10.1/real", TITLE, "Rivera", 2013, "journal-article")]}}),
            )
        } else {
            (404, json!({}))
        }
    });
    let output = report(
        vec![listed(CITED, Some("10.1/wrong"))],
        LocalChecks::default(),
        &options(10),
        &api,
    )
    .await
    .unwrap();
    let reference = &output["references"][0];
    assert_eq!(reference["status"], "metadata_mismatch");
    let reason = reference["reason"].as_str().unwrap();
    assert!(reason.contains("not registered with Crossref"), "{reason}");
    assert!(reason.contains("10.1/real"), "{reason}");
}

/// One reference looked up against one record, which Crossref returns for
/// both its DOI and a search.
async fn one_lookup(
    item: Reference,
    found: (&'static str, &'static str, u16),
    retracted: bool,
) -> Value {
    let (title, author, year) = found;
    let api = fake_crossref(move |target| {
        let found = record("10.1/found", title, author, year, "journal-article");
        let body = if target.contains("filter=updates") {
            if retracted {
                retraction_of("10.1/found")
            } else {
                json!({"message": {"items": []}})
            }
        } else if target.starts_with("/works?") {
            json!({"message": {"items": [found]}})
        } else {
            json!({"message": found})
        };
        (200, body)
    });
    let output = report(vec![item], LocalChecks::default(), &options(10), &api)
        .await
        .unwrap();
    output["references"][0].clone()
}

const PROSPECT: &str = "Prospect Theory: An Analysis of Decision under Risk";
const FAST_FOOD: &str = "Minimum Wages and Employment: A Case Study of the Fast-Food Industry in New Jersey and Pennsylvania";

#[tokio::test]
async fn a_cited_doi_matches_a_title_without_its_subtitle() {
    let author_year = "Kahneman, Daniel, and Amos Tversky. 1979. Prospect Theory. Econometrica.";
    // The year comes last here, so the title cannot be told from the venue.
    let numeric = "D. Kahneman and A. Tversky, Prospect theory, Econometrica 47 (1979) 263-291.";
    for text in [author_year, numeric] {
        let item = listed(text, Some("10.1/found"));
        let found = one_lookup(item, (PROSPECT, "Kahneman", 1979), false).await;
        assert_eq!(found["status"], "matched", "{text}: {found}");
    }
    let question = "Bertrand, Marianne. 2004. Are Emily and Greg More Employable? AER.";
    let title = "Are Emily and Greg More Employable? A Field Experiment on Labor Market Discrimination in Two Large American Cities";
    let item = listed(question, Some("10.1/found"));
    let found = one_lookup(item, (title, "Bertrand", 2004), false).await;
    assert_eq!(found["status"], "matched", "{found}");
}

#[tokio::test]
async fn a_bibtex_title_without_its_subtitle_still_carries_a_retraction() {
    let mut item = listed(
        "Kahneman, Daniel. 1979. Prospect Theory. Econometrica",
        Some("10.1/found"),
    );
    item.origin = "bibtex";
    item.bibtex_title = Some("{Prospect Theory}".into());
    let found = one_lookup(item, (PROSPECT, "Kahneman", 1979), true).await;
    assert_eq!(found["status"], "retracted", "{found}");
}

#[tokio::test]
async fn a_bibtex_author_list_wrapped_at_and_matches_and_carries_a_retraction() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("refs.bib"),
        "@inproceedings{vaswani2017,\n  author    = {Ashish Vaswani and\n               Noam Shazeer and\n               Illia Polosukhin},\n  title     = {Attention is All you Need},\n  year      = {2017},\n  doi       = {10.1/found}\n}\n",
    )
    .unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "x").unwrap();
    let cited = || {
        let (mut references, _) = collect(
            None,
            r"\cite{vaswani2017} \bibliography{refs}",
            tex.to_str().unwrap(),
        );
        references.remove(0)
    };
    const TITLE: &str = "Attention is All you Need";
    let found = one_lookup(cited(), (TITLE, "Vaswani", 2017), false).await;
    assert_eq!(found["status"], "matched", "{found}");
    let found = one_lookup(cited(), (TITLE, "Vaswani", 2017), true).await;
    assert_eq!(found["status"], "retracted", "{found}");
    // A record by other authors is still a mismatch.
    let found = one_lookup(cited(), (TITLE, "Polosukhin", 2017), false).await;
    assert_eq!(found["status"], "metadata_mismatch", "{found}");
}

#[tokio::test]
async fn a_doi_for_another_work_is_still_a_mismatch() {
    for (text, title, author) in [
        // Another subtitle under the same main title.
        (
            "Kahneman, Daniel. 1979. Prospect Theory: Notes on a Seminar. Econometrica.",
            PROSPECT,
            "Kahneman",
        ),
        // The same main title by someone else.
        (
            "Kahneman, Daniel. 1979. Prospect Theory. Econometrica.",
            PROSPECT,
            "Autor",
        ),
        // One shared word is not a main title.
        (
            "Kahneman, Daniel. 1979. Risk and the Weighting of Outcomes. Econometrica.",
            "Risk: Collected Essays on Insurance Markets and Pricing",
            "Kahneman",
        ),
    ] {
        let item = listed(text, Some("10.1/found"));
        let found = one_lookup(item, (title, author, 1979), false).await;
        assert_eq!(found["status"], "metadata_mismatch", "{text}: {found}");
    }
}

#[tokio::test]
async fn a_search_matches_a_dropped_subtitle_only_with_its_author_and_year() {
    let cited = "Card, David, and Alan Krueger. 1994. Minimum Wages and Employment. AER.";
    for (author, year, expected) in [
        ("Card", 1994, "matched"),
        ("Neumark", 1994, "not_found"),
        ("Card", 2000, "not_found"),
    ] {
        let found = one_lookup(listed(cited, None), (FAST_FOOD, author, year), false).await;
        assert_eq!(found["status"], expected, "{author} {year}: {found}");
    }
    let found = one_lookup(listed(cited, None), (FAST_FOOD, "Card", 1994), true).await;
    assert_eq!(found["status"], "retracted", "{found}");
}
