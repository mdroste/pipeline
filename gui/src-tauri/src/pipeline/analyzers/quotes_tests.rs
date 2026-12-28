use super::*;
use crate::document_bundle::{
    DocumentBundle, DocumentExtraction, DocumentNode, DocumentProvenance,
};
use crate::models::{Finding, FindingSet};

fn node(id: &str, order: u32, page: Option<u32>, text: &str) -> DocumentNode {
    DocumentNode {
        id: id.into(),
        kind: "paragraph".into(),
        order,
        page,
        parent_id: None,
        label: None,
        number: None,
        text: text.into(),
        asset_ids: vec![],
        representations: vec![],
        provenance: DocumentProvenance {
            origin_id: "origin-1".into(),
            method: "fixture".into(),
            confidence: None,
        },
    }
}

fn bundle(source_kind: &str, nodes: Vec<DocumentNode>) -> DocumentBundle {
    DocumentBundle {
        schema_version: "1".into(),
        bundle_id: "bundle-1".into(),
        source_kind: source_kind.into(),
        origins: vec![],
        pages: vec![],
        nodes,
        assets: vec![],
        links: vec![],
        extraction: DocumentExtraction {
            method: "fixture".into(),
            source_path: "paper.pdf".into(),
            paper_hash: "hash".into(),
        },
        quality: vec![],
    }
}

fn paper() -> DocumentBundle {
    bundle(
        "pdf",
        vec![
            node("n1", 1, Some(1), "We study the effect of minimum wages on\nteen employment in 1990\u{2013}2010."),
            node("n2", 2, Some(2), "Our estimates imply an elasticity of \u{2212}0.12 with a\nstandard error of 0.04."),
            node("n3", 3, Some(2), "The \u{fb01}rm-level evidence is consistent with mono-\npsony models of the labor market."),
            node("n4", 4, Some(3), "We conclude that the policy had small effects."),
        ],
    )
}

fn evidence(quote: &str) -> FindingEvidence {
    FindingEvidence {
        evidence_type: "document".into(),
        verification_status: "unverified".into(),
        quote: quote.into(),
        ..Default::default()
    }
}

fn no_source(_: &str) -> Option<String> {
    None
}

fn check(bundle: &DocumentBundle, evidence: &FindingEvidence) -> Outcome {
    let index = DocumentIndex::from_bundle(bundle);
    verify_evidence(&index, evidence, &mut no_source)
}

#[test]
fn exact_quote_at_cited_node_is_verified_with_its_byte_range() {
    let paper = paper();
    let mut item = evidence("an elasticity of \u{2212}0.12 with a standard error");
    item.node_id = "n2".into();
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, VERIFIED);
    assert_eq!(outcome.method, "exact");
    let matched = outcome.matched.unwrap();
    assert_eq!(matched.scope, "node");
    assert_eq!(matched.node_id, "n2");
    let text = &paper.nodes[1].text;
    assert_eq!(
        &text[matched.start..matched.end],
        "an elasticity of \u{2212}0.12 with a\nstandard error"
    );
}

#[test]
fn typographic_differences_verify_with_normalization() {
    let paper = paper();
    let mut item =
        evidence("\u{201c}the firm-level evidence is consistent with monopsony models\u{201d}");
    item.page = Some(2);
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, VERIFIED_NORMALIZED);
    assert_eq!(outcome.method, "normalized");
    assert_eq!(outcome.matched.unwrap().node_id, "n3");
}

#[test]
fn quote_crossing_a_node_boundary_records_both_nodes() {
    let paper = paper();
    let mut item = evidence("standard error of 0.04. The");
    item.node_id = "n2".into();
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, VERIFIED);
    let matched = outcome.matched.unwrap();
    assert_eq!(matched.node_id, "n2");
    assert_eq!(matched.end_node_id, "n3");
    assert_eq!(&paper.nodes[2].text[..matched.end], "The");
}

#[test]
fn quote_on_another_page_is_partially_verified() {
    let paper = paper();
    let mut item = evidence("We conclude that the policy had small effects.");
    item.page = Some(1);
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, PARTIAL);
    assert_eq!(outcome.reason, "locator_mismatch");
    assert_eq!(outcome.matched.unwrap().page, Some(3));
}

#[test]
fn every_supplied_locator_must_agree_with_the_passage() {
    let paper = paper();
    for (node, page, reason) in [
        ("", None, ""),
        ("", Some(3), ""),
        ("n4", Some(3), ""),
        ("", Some(1), "locator_mismatch"),
        ("", Some(99), "locator_unknown"),
        ("n4", Some(99), "locator_unknown"),
        ("n99", Some(3), "locator_unknown"),
        ("n2", None, "locator_mismatch"),
        ("n3", Some(3), "locator_mismatch"),
        ("n4", Some(2), "locator_mismatch"),
    ] {
        let mut item = evidence("We conclude that the policy had small effects.");
        item.page = page;
        item.node_id = node.into();
        let outcome = check(&paper, &item);
        let status = if reason.is_empty() { VERIFIED } else { PARTIAL };
        assert_eq!(
            (outcome.status, outcome.reason),
            (status, reason),
            "{item:?}"
        );
        let found = outcome.matched.unwrap();
        assert_eq!((found.node_id.as_str(), found.page), ("n4", Some(3)));
    }
    let mut item = evidence("Plain text without pages");
    item.page = Some(1);
    let index = DocumentIndex::from_text(&item.quote, false);
    let outcome = verify_evidence(&index, &item, &mut no_source);
    assert_eq!(
        (outcome.status, outcome.reason),
        (PARTIAL, "locator_unknown")
    );
}

#[test]
fn a_crossing_quote_can_cite_either_part_and_a_normalized_local_match_wins() {
    let paper = paper();
    for (node, page) in [("n3", 2), ("n3", 3), ("n4", 3)] {
        let mut item = evidence("of the labor market. We conclude");
        item.node_id = node.into();
        item.page = Some(page);
        let outcome = check(&paper, &item);
        assert_eq!(outcome.status, VERIFIED);
        assert_eq!(outcome.matched.unwrap().end_node_id, "n4");
    }
    let repeated = bundle(
        "pdf",
        vec![
            node("a", 1, Some(1), "The ﬁrm employs ten people."),
            node("b", 2, Some(2), "The firm employs ten people."),
        ],
    );
    let mut item = evidence("The firm employs ten people.");
    item.node_id = "a".into();
    let outcome = check(&repeated, &item);
    assert_eq!(outcome.status, VERIFIED_NORMALIZED);
    assert_eq!(outcome.matched.unwrap().node_id, "a");
}

#[test]
fn a_quote_that_crosses_a_page_break_is_found_on_either_page() {
    let mut note = node(
        "n2",
        2,
        Some(1),
        "1 The survey is described in the appendix.",
    );
    note.kind = "footnote".into();
    let mut footer = node("n3", 3, Some(1), "14");
    footer.kind = "page_footer".into();
    let first = node(
        "n1",
        1,
        Some(1),
        "The merged sample covers nearly all of the",
    );
    let second = node(
        "n4",
        4,
        Some(2),
        "public schools in the state. It is large.",
    );
    let far = node("n5", 5, Some(3), "We conclude.");
    let quote = "covers nearly all of the public schools in the state";
    for nodes in [
        vec![first.clone(), second.clone(), far.clone()],
        vec![first, note, footer, second, far],
    ] {
        let paper = bundle("pdf", nodes);
        for page in [1, 2] {
            let mut item = evidence(quote);
            item.page = Some(page);
            let outcome = check(&paper, &item);
            assert_eq!(outcome.status, VERIFIED, "page {page}");
            assert_eq!(outcome.matched.unwrap().page, Some(1));
        }
        let mut item = evidence(quote);
        item.page = Some(3);
        assert_ne!(check(&paper, &item).status, VERIFIED);
        // The neighboring page alone is still another place.
        let mut item = evidence("public schools in the state.");
        item.page = Some(1);
        assert_eq!(check(&paper, &item).reason, "locator_mismatch");
    }
}

#[test]
fn a_page_read_as_one_text_joins_the_next_without_its_page_number() {
    let whole = |id: &str, order, page, text: &str| {
        let mut whole = node(id, order, Some(page), text);
        whole.kind = "page_text".into();
        whole
    };
    let mut caption = node("n2", 2, Some(1), "Table 1: Sample");
    caption.kind = "table".into();
    let paper = bundle(
        "pdf",
        vec![
            whole(
                "n1",
                1,
                1,
                "Table 1: Sample\nThe merged sample covers\n\n   14\n",
            ),
            caption,
            whole("n3", 3, 2, "nearly all public schools."),
        ],
    );
    let mut item = evidence("sample covers nearly all public schools");
    item.page = Some(1);
    assert_eq!(check(&paper, &item).status, VERIFIED);
}

#[test]
fn unknown_node_is_reported_even_when_the_quote_exists() {
    let paper = paper();
    let mut item = evidence("We conclude that the policy had small effects.");
    item.node_id = "n99".into();
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, PARTIAL);
    assert_eq!(outcome.reason, "locator_unknown");
}

#[test]
fn ordered_ellipsis_segments_verify_with_normalization() {
    let paper = paper();
    let item = evidence("We study the effect of minimum wages ... in 1990\u{2013}2010");
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, VERIFIED_NORMALIZED);
    assert_eq!(outcome.method, "ellipsis");
    // Segments out of order are not an ellipsis match; at most a paraphrase.
    let reversed = evidence("teen employment in 1990 ... We study the effect of minimum");
    let outcome = check(&paper, &reversed);
    assert_ne!(outcome.method, "ellipsis");
    assert!(![VERIFIED, VERIFIED_NORMALIZED].contains(&outcome.status));
}

#[test]
fn leading_and_trailing_ellipses_verify_the_remaining_text() {
    let paper = paper();
    for quote in [
        "\u{2026}an elasticity of \u{2212}0.12 with a standard error",
        "an elasticity of \u{2212}0.12 with a standard error...",
        "\u{201c}[...] an elasticity of \u{2212}0.12 with a standard error [\u{2026}]\u{201d}",
        // Shorter than an interior ellipsis segment may be.
        "... had small",
    ] {
        let mut item = evidence(quote);
        item.page = if quote.contains("small") {
            Some(3)
        } else {
            Some(2)
        };
        let outcome = check(&paper, &item);
        assert_eq!(outcome.status, VERIFIED_NORMALIZED, "{quote}");
        assert_eq!(outcome.method, "ellipsis", "{quote}");
    }
    // The cited location still governs the status.
    let mut elsewhere = evidence("...We conclude that the policy had small effects.");
    elsewhere.page = Some(1);
    let outcome = check(&paper, &elsewhere);
    assert_eq!(outcome.status, PARTIAL);
    assert_eq!(outcome.reason, "locator_mismatch");
    // Removing an ellipsis never promotes text that is not in the paper.
    assert_eq!(check(&paper, &evidence("... had large")).status, NOT_FOUND);
    assert_eq!(check(&paper, &evidence(" \u{2026} ")).reason, "no_quote");
}

#[test]
fn close_paraphrase_is_flagged_not_verified() {
    let paper = paper();
    let item = evidence("We conclude that the reform had small effects.");
    let outcome = check(&paper, &item);
    assert_eq!(outcome.status, PARTIAL);
    assert_eq!(outcome.reason, "paraphrase_suspected");
}

#[test]
fn fabricated_quotes_are_never_promoted() {
    let paper = paper();
    for quote in [
        "The elasticity is large and statistically significant.",
        "We use administrative data from Denmark.",
        "minimum wages raise teen employment substantially",
        "0.21",
    ] {
        let status = check(&paper, &evidence(quote)).status;
        assert!(
            ![VERIFIED, VERIFIED_NORMALIZED].contains(&status),
            "{quote} -> {status}"
        );
    }
}

#[test]
fn quotes_from_named_outside_sources_are_not_checkable() {
    let paper = paper();
    let outside = |description: &str| {
        let mut item = evidence("An increase in debt level leads to lower output.");
        item.page = Some(1);
        item.description = description.into();
        item
    };
    for description in [
        "Mustafi, abstract: https://example.org/mustafi-jmp.pdf",
        "Mustafi, stable DOI: https://doi.org/10.2139/ssrn.4794463",
        "Mustafi (2024), DOI:10.2139/ssrn.4794463",
    ] {
        let outcome = check(&paper, &outside(description));
        assert_eq!(outcome.status, NOT_CHECKABLE, "{description}");
        assert_eq!(outcome.reason, "external_locator");
    }
    let mut linked = outside("Mustafi abstract");
    linked.url = "https://example.org/mustafi-jmp.pdf".into();
    assert_eq!(check(&paper, &linked).status, NOT_CHECKABLE);

    // Without a named source, a missing quote is still reported as missing.
    assert_eq!(check(&paper, &outside("Section 2")).status, NOT_FOUND);

    // A link does not excuse a quote that the document can confirm.
    let mut real = evidence("We conclude that the policy had small effects.");
    real.page = Some(3);
    real.description = "Conclusion, compare https://example.org".into();
    assert_eq!(check(&paper, &real).status, VERIFIED);
}

#[test]
fn quotes_without_document_locators_are_not_checkable() {
    let paper = paper();
    assert_eq!(check(&paper, &evidence("  ")).reason, "no_quote");
    let mut web = evidence("A quote from a website");
    web.url = "https://example.org".into();
    assert_eq!(check(&paper, &web).reason, "external_locator");
    let mut source = evidence("let x = 1;");
    source.source_path = "code/main.do".into();
    assert_eq!(check(&paper, &source).reason, "source_not_captured");
}

#[test]
fn latex_markup_is_removed_for_latex_sources() {
    let tex = bundle(
        "latex",
        vec![node(
            "s1",
            1,
            None,
            "We find \\emph{large} effects of the policy~\\citep{card1994}.",
        )],
    );
    let outcome = check(&tex, &evidence("We find large effects of the policy"));
    assert_eq!(outcome.status, VERIFIED_NORMALIZED);
    assert_eq!(outcome.method, "latex_markup");
}

#[test]
fn source_quotes_check_their_cited_lines() {
    let index = DocumentIndex::from_text("", false);
    let text = "* setup\nuse data, clear\nreg y x, robust\n\n\n\n\n\ndisplay 1\n";
    let mut read = |path: &str| (path == "evidence/main.do").then(|| text.to_string());
    let mut item = evidence("reg y x, robust");
    item.evidence_type = "source".into();
    item.source_path = "code/main.do".into();
    item.artifact_path = "evidence/main.do".into();
    item.line_start = Some(3);
    let outcome = verify_evidence(&index, &item, &mut read);
    assert_eq!(outcome.status, VERIFIED);
    assert_eq!(outcome.matched.unwrap().line, Some(3));
    item.line_start = Some(9);
    item.line_end = Some(9);
    item.quote = "use data, clear".into();
    let outcome = verify_evidence(&index, &item, &mut read);
    assert_eq!(outcome.status, PARTIAL);
    assert_eq!(outcome.reason, "locator_mismatch");
}

#[test]
fn verify_products_overwrites_model_claims_and_records_a_product() {
    let paper = paper();
    let mut claimed = evidence("This sentence does not appear anywhere in the paper at all.");
    claimed.verification_status = "verified".into();
    let mut real = evidence("We conclude that the policy had small effects.");
    real.page = Some(3);
    let mut products = RunProducts {
        findings: Some(FindingSet {
            source_step_id: "validate".into(),
            findings: vec![Finding {
                id: "small-effects".into(),
                title: "t".into(),
                body: "b".into(),
                evidence: vec![claimed, real],
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let index = DocumentIndex::from_bundle(&paper);
    verify_products(&mut products, &index, "bundle-1", &mut no_source);
    let evidence = &products.findings.as_ref().unwrap().findings[0].evidence;
    assert_eq!(evidence[0].verification_status, NOT_FOUND);
    assert_eq!(evidence[1].verification_status, VERIFIED);
    let product = products
        .named
        .iter()
        .find(|product| product.key == PRODUCT_KEY)
        .unwrap();
    assert_eq!(product.source_step_id, "validate");
    assert_eq!(product.content["counts"]["verified"], 1);
    assert_eq!(product.content["counts"]["not_found"], 1);
    assert_eq!(product.content["items"][1]["matched"]["page"], 3);
    // Re-verification replaces rather than duplicates the product.
    verify_products(&mut products, &index, "bundle-1", &mut no_source);
    assert_eq!(
        products
            .named
            .iter()
            .filter(|product| product.key == PRODUCT_KEY)
            .count(),
        1
    );
}

#[test]
fn text_fallback_without_a_bundle_still_verifies() {
    let text = "Plain extracted text with a memorable sentence inside it.";
    let index = DocumentIndex::from_text(text, false);
    let outcome = verify_evidence(&index, &evidence("a memorable sentence"), &mut no_source);
    assert_eq!(outcome.status, VERIFIED);
}

fn source_evidence(quote: &str, line: u32) -> FindingEvidence {
    let mut item = evidence(quote);
    item.evidence_type = "source".into();
    item.source_path = "code/main.do".into();
    item.artifact_path = "evidence/main.do".into();
    item.line_start = Some(line);
    item
}

#[test]
fn a_repeated_source_line_verifies_at_the_cited_occurrence() {
    let index = DocumentIndex::from_text("", false);
    let mut text = String::from("use data, clear\nreg y x, robust\n");
    for line in 3..=19 {
        text.push_str(&format!("display {line}\n"));
    }
    text.push_str("reg y x, robust\n");
    let mut read = |_: &str| Some(text.clone());
    let outcome = verify_evidence(&index, &source_evidence("reg y x, robust", 20), &mut read);
    assert_eq!(outcome.status, VERIFIED);
    assert_eq!(outcome.matched.unwrap().line, Some(20));
    let outcome = verify_evidence(&index, &source_evidence("reg y x, robust", 2), &mut read);
    assert_eq!(outcome.status, VERIFIED);
    assert_eq!(outcome.matched.unwrap().line, Some(2));
    // Cited where the line is not: the first occurrence is reported.
    let outcome = verify_evidence(&index, &source_evidence("reg y x, robust", 11), &mut read);
    assert_eq!(outcome.status, PARTIAL);
    assert_eq!(outcome.reason, "locator_mismatch");
    assert_eq!(outcome.matched.unwrap().line, Some(2));
}

#[test]
fn ellipsis_segments_far_apart_do_not_verify() {
    let filler = "Unrelated material fills this section of the paper. ".repeat(60);
    let text = format!(
        "The minimum wage rose sharply in the treated states. {filler}Employment among teenagers did not fall at all."
    );
    let index = DocumentIndex::from_text(&text, false);
    let quote = "The minimum wage rose sharply ... teenagers did not fall at all";
    let outcome = verify_evidence(&index, &evidence(quote), &mut no_source);
    assert_ne!(outcome.method, "ellipsis");
    assert!(![VERIFIED, VERIFIED_NORMALIZED].contains(&outcome.status));

    // A later, close pair of segments still verifies when an earlier
    // occurrence of the first segment is too far away.
    let text = format!(
        "The minimum wage rose sharply in 1990. {filler}The minimum wage rose sharply again, and teenagers did not fall at all."
    );
    let index = DocumentIndex::from_text(&text, false);
    let outcome = verify_evidence(&index, &evidence(quote), &mut no_source);
    assert_eq!(outcome.status, VERIFIED_NORMALIZED);
    assert_eq!(outcome.method, "ellipsis");
}

#[test]
fn captured_latin1_sources_verify_and_binary_ones_are_not_text() {
    let run = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(run.path().join("evidence")).unwrap();
    std::fs::write(
        run.path().join("evidence/refs.bib"),
        b"@article{m,\n  author = {M\xfcller, Anna},\n}\n",
    )
    .unwrap();
    std::fs::write(run.path().join("evidence/data.dta"), b"M\xfcller\0\0\x01").unwrap();
    let index = DocumentIndex::from_text("", false);
    let mut read = |relative: &str| read_captured(run.path(), relative);
    let mut item = source_evidence("M\u{fc}ller, Anna", 2);
    item.source_path = "refs.bib".into();
    item.artifact_path = "evidence/refs.bib".into();
    let outcome = verify_evidence(&index, &item, &mut read);
    assert_eq!(outcome.status, VERIFIED);
    item.artifact_path = "evidence/data.dta".into();
    let outcome = verify_evidence(&index, &item, &mut read);
    assert_eq!(outcome.status, NOT_CHECKABLE);
    assert_eq!(outcome.reason, "source_not_text");
    item.artifact_path = "evidence/missing.do".into();
    let outcome = verify_evidence(&index, &item, &mut read);
    assert_eq!(outcome.reason, "source_not_captured");
}

#[test]
fn each_cited_source_file_is_read_once_per_run() {
    let text = "use data, clear\nreg y x, robust\n".to_string();
    let reads = std::cell::Cell::new(0);
    let mut read = |_: &str| {
        reads.set(reads.get() + 1);
        Some(text.clone())
    };
    let mut products = RunProducts {
        findings: Some(FindingSet {
            source_step_id: "replication".into(),
            findings: vec![Finding {
                id: "code".into(),
                title: "t".into(),
                body: "b".into(),
                evidence: vec![
                    source_evidence("use data, clear", 1),
                    source_evidence("reg y x, robust", 2),
                    source_evidence("not in the file at all, this one", 2),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let index = DocumentIndex::from_text("", false);
    verify_products(&mut products, &index, "", &mut read);
    assert_eq!(reads.get(), 1);
    let evidence = &products.findings.as_ref().unwrap().findings[0].evidence;
    assert_eq!(evidence[0].verification_status, VERIFIED);
    assert_eq!(evidence[1].verification_status, VERIFIED);
    assert_eq!(evidence[2].verification_status, NOT_FOUND);
}

#[test]
fn extracted_ocr_words_and_isolated_greek_symbols_need_a_specific_location() {
    let doc = bundle(
        "pdf",
        vec![node(
            "n",
            1,
            Some(1),
            r"We choose $ \sigma $ to match the estimate. A missing observation repre-sents an unavailable measurement. The net value is 5-3 in dollars.",
        )],
    );
    for text in [
        "We choose σ to match the estimate.",
        "A missing observation represents an unavailable measurement.",
    ] {
        let mut item = evidence(text);
        item.page = Some(1);
        assert_eq!(check(&doc, &item).status, VERIFIED_NORMALIZED);
    }
    for text in [
        "We choose θ to match the estimate.",
        "The net value is 53 in dollars.",
    ] {
        let mut item = evidence(text);
        item.page = Some(1);
        assert_ne!(check(&doc, &item).status, VERIFIED_NORMALIZED);
    }
}
