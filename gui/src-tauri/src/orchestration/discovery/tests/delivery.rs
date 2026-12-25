//! Large portfolio exchanges and the archive paths needed to reconstruct evidence.
use super::Value;
use super::*;
use std::io::{Cursor, Read};

#[tokio::test]
async fn five_large_assessments_reach_the_conversation_without_enlarging_the_chain() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_workspace, mut p) = started(&c);
    p.run.definition.paper_count = 5;
    p.run.definition.shortlist_count = 10;
    for _ in 0..300 {
        if p.run.phase == Phase::Deliver {
            break;
        }
        adopt(&mut p).unwrap();
    }
    assert_eq!(p.run.phase, Phase::Deliver);
    assert_eq!(p.papers.len(), 5);
    for paper in &mut p.papers {
        let a = paper.assessment.as_mut().unwrap();
        a.summary = "a".repeat(5000);
        a.contribution = "b".repeat(5000);
        a.support = "c".repeat(5000);
        a.originality = "d".repeat(5000);
        a.completeness = "e".repeat(5000);
        a.remaining_work = (0..20)
            .map(|i| format!("{i}{}", "x".repeat(1498)))
            .collect();
        validate::assessment(a).unwrap();
    }
    let expected = export::delivery(&p);
    assert!(expected.to_string().len() > 256 * 1024);
    storage::save(&c.store, &mut p, "ready", None).unwrap();
    c.tick().await.unwrap();
    let parent = storage::get(&c.store, &p.run.id).unwrap();
    let child =
        crate::orchestration::tests::settled(&c, parent.active_child.as_ref().unwrap()).await;
    assert!(matches!(
        &child.chain.steps[0].action,
        Action::Deliver {
            input: Binding::Input { .. }
        }
    ));
    assert_eq!(child.progress.outputs["action"]["result"], expected);
    for _ in 0..4 {
        c.tick().await.unwrap();
    }
    let done = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(done.run.state, "completed", "{}", done.run.reason);
    assert!(done
        .papers
        .iter()
        .all(|paper| paper.versions.last().unwrap().draft_delivered == Some(true)));
}

#[test]
fn a_summary_over_the_exchange_limit_keeps_the_files_and_the_portfolio_keeps_the_assessments() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    p.run.definition.paper_count = 9;
    p.run.definition.shortlist_count = 10;
    for _ in 0..300 {
        if p.run.phase == Phase::Deliver {
            break;
        }
        adopt(&mut p).unwrap();
    }
    assert_eq!(p.papers.len(), 9);
    for paper in &mut p.papers {
        let a = paper.assessment.as_mut().unwrap();
        a.remaining_work = vec!["x".repeat(2000); 24];
        a.contribution = "a".repeat(6000);
        a.originality = "b".repeat(6000);
        validate::assessment(a).unwrap();
        let v = paper.versions.last_mut().unwrap();
        let artifact = adapters::snapshot(
            &s,
            &store::Scope::default(),
            json!(v.manuscript.markdown),
            "paper.md",
        )
        .unwrap();
        v.artifacts.insert("paper.md".into(), artifact);
    }
    let value = export::delivery(&p);
    assert_eq!(value["summaryOnly"], true);
    assert_eq!(
        value["papers"][0]["evidenceRequirementsMet"],
        p.papers[0].supported()
    );
    assert_eq!(adapters::delivery::files(&s, &value).unwrap().len(), 9);
    assert_eq!(
        p.papers[0]
            .assessment
            .as_ref()
            .unwrap()
            .remaining_work
            .len(),
        24
    );
}

#[test]
fn five_papers_share_two_large_archived_inputs_and_resolve_their_own_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    let capture = |text: String, filename: &str| {
        adapters::snapshot(&s, &store::Scope::default(), Value::String(text), filename).unwrap()
    };
    for (id, byte) in [("input-1-a", "a"), ("input-2-b", "b")] {
        p.run
            .input_artifacts
            .insert(id.into(), capture(byte.repeat(24 * 1024 * 1024), byte));
    }
    for id in 1..=5 {
        let mut paper = Paper::new(id);
        paper.evidence = p.run.input_artifacts.clone();
        paper.evidence.insert(
            "r1-file0".into(),
            capture(format!("project {id}"), "local.txt"),
        );
        p.papers.push(paper);
    }
    let bytes = export::bundle(&s, &p).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut digests = BTreeMap::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        if name.starts_with("inputs/") || name.contains("/evidence/") {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            digests.insert(name, crate::sha256::hex(&bytes));
        }
    }
    assert_eq!(digests.len(), 2 + 5);
    for paper in &p.papers {
        let path = format!("project-{}/research.json", paper.candidate_id);
        let record: Value = serde_json::from_reader(zip.by_name(&path).unwrap()).unwrap();
        for (id, artifact) in &paper.evidence {
            let path = record["evidencePaths"][id].as_str().unwrap();
            assert_eq!(artifact["hash"], digests[path]);
        }
    }
}
