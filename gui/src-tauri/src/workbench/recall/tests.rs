use super::*;

#[test]
fn a_review_belongs_by_its_link_or_by_a_file_in_any_folder_of_the_project() {
    let links = vec![
        ("handoff-1".to_owned(), None),
        ("handoff-2".to_owned(), Some("run-2".to_owned())),
    ];
    let folders = vec![PathBuf::from("/work/paper"), PathBuf::from("/work/code")];
    let is = |run, handoff, input| belongs(run, handoff, input, &links, &folders);
    assert!(is("run-1", Some("handoff-1"), "/store/handoffs/x.pdf"));
    assert!(is("run-2", None, ""));
    assert!(is("run-3", None, "/work/paper/main.tex"));
    assert!(is("run-4", None, "/work/code/README.md"));
    assert!(!is("run-5", None, "/work/paper-old/main.tex"));
    assert!(!is("run-6", Some("handoff-9"), "/elsewhere/main.tex"));
    assert!(!is("run-7", None, ""));
}

#[test]
fn a_finding_is_found_by_the_researchers_note_as_well_as_its_text() {
    let item = ReviewedFinding {
        finding: crate::models::Finding {
            title: "Pre-trends".into(),
            body: "Leads are jointly significant.".into(),
            ..Default::default()
        },
        decision: Some("rejected".into()),
        note: Some("The 2009 cohort is dropped in Table 3.".into()),
    };
    let text = searchable(&item);
    for query in ["pre-trends", "significant leads", "cohort dropped"] {
        assert!(Words::new(query).find(&text).is_some(), "{query}");
    }
    assert!(Words::new("instrument").find(&text).is_none());
}

#[test]
fn only_a_returned_id_can_be_read_and_an_empty_question_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    for id in [
        "",
        "message",
        "message:only-a-session",
        "report:x",
        "../etc",
    ] {
        assert!(read(&store, "p", "s", id).is_err(), "{id}");
    }
    assert!(search(&store, "p", "s", "what did we").is_err());
}
