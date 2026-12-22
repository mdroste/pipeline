//! Print regression coverage.

use super::*;

#[test]
fn printing_keeps_parenthesized_currency_in_report_prose() {
    // A currency sign before the parenthesized amount used to close an
    // equation starting at $90.3M, swallowing the intervening sentences.
    let paragraph = "The $30.5M analyzed is about 34% of the $90.3M in FY2021–25 MRI/CC* computing dollars. The efficient benchmark can move money only among the 53 panel universities, which were selected for having archived cluster webpages. The introduction and §8.2 say the reallocated awards are those received by panel universities, but the size of what is excluded ($59.8M, about two-thirds of the dollars) appears only in a Table 9 note.";
    assert_eq!(
        render_print_markdown(paragraph),
        format!("<p>{paragraph}</p>\n")
    );
}

#[test]
fn printing_keeps_currency_ranges_and_real_numeric_math_separate() {
    let html = render_print_markdown(
        r"Awards of $5–$8 (or $10-$12) imply $2x + 1$ and $5$; escaped \$20 stays money. Code: `$5-$8`.",
    );
    assert!(html.contains("Awards of $5–$8 (or $10-$12)"), "{html}");
    assert!(html.contains(r"\(2x + 1\) and \(5\)"), "{html}");
    assert!(html.contains("escaped $20 stays money"), "{html}");
    assert!(html.contains("<code>$5-$8</code>"), "{html}");
}

#[test]
fn print_html_is_self_contained_and_waits_for_fonts() {
    let html = build_print_report_html(
            "**#12. Identification needs work**\n\nAn equation: $y=x$.\n\n![Remote figure](https://example.invalid/pixel.png)",
            Some("# Pipeline\n\n**Document:** A paper\n\n**Workflow:** Full review\n\n## Run provenance\n\nBOTTOM DETAILS MUST NOT PRINT"),
        )
        .unwrap();
    assert!(html.contains("data:font/woff2;base64,"));
    assert!(html.contains("document.fonts.ready"));
    assert!(html.contains("window.addEventListener(\"beforeprint\", fitEquations)"));
    assert!(html.contains(".pipeline-math { display: inline-block; max-width: 100%;"));
    assert!(html.contains("class=\"report-document\""));
    assert!(html.contains("class=\"report-masthead\""));
    assert!(html.contains("class=\"report-body\""));
    assert!(!html.contains("class=\"report-provenance\""));
    assert!(!html.contains("BOTTOM DETAILS MUST NOT PRINT"));
    assert!(html.contains("class=\"comment-header\""));
    assert!(html.contains("class=\"comment-num\">12</span>"));
    assert!(!html.contains("<p><strong>#12."));
    assert!(html.contains("-apple-system"));
    assert!(html.contains("Iowan Old Style"));
    assert!(html.contains("@page { margin: 0 0 0.28in; }"));
    assert!(html.contains("counter(page) \" / \" counter(pages)"));
    assert!(html.contains("padding: 0.72in 0.82in 0.7in"));
    assert!(html.contains("box-decoration-break: clone"));
    assert!(html.contains("<html lang=\"en\">"));
    assert!(html.contains(".report-body > p, .finding p {\n    text-align: justify;"));
    assert!(html.contains("hyphens: auto;"));
    assert!(html.contains("Remote figure"));
    assert!(!html.contains("https://example.invalid/pixel.png"));
    assert!(!html.contains("url(fonts/"));
    assert!(!html.contains("cdn.jsdelivr"));
    assert!(!html.contains("<script src="));
    assert!(!html.contains("<link rel=\"stylesheet\""));
}

#[test]
fn printing_keeps_text_that_parses_as_html_and_removes_real_html() {
    let html = render_print_markdown(
        "In the <treated> group, n<N> units, and if p<q and r>s or a<b>c.\n\nBold <b>word</b>.\n\n<script>alert(2)</script>\n\n<iframe src=\"https://evil.example\"></iframe>",
    );
    assert!(
        html.contains(
            "In the &lt;treated&gt; group, n&lt;N&gt; units, and if p&lt;q and r&gt;s or a&lt;b&gt;c."
        ),
        "{html}"
    );
    assert!(html.contains("<b>word</b>"));
    assert!(!html.contains("alert(2)"));
    assert!(!html.contains("iframe"));
}

#[test]
fn printing_removes_html_that_spans_lines_and_keeps_its_text() {
    let html = render_print_markdown(
        "<!-- first hidden line\nsecond hidden line -->\n\n<style>\nhidden-rule { color: red; }\n</style>\n\n<script>\nhiddenCall(1);\n</script>\n\n<div>\nif p<q and r>s holds\n</div>",
    );
    assert!(html.contains("if p&lt;q and r&gt;s holds"), "{html}");
    for removed in ["hidden line", "hidden-rule", "hiddenCall"] {
        assert!(!html.contains(removed), "{removed}: {html}");
    }
}

#[test]
fn print_html_preserves_latex_until_katex_rendering() {
    let html = build_print_report_html(
            "Inline $x_t^* = \\frac{a_b}{c^2}$ and display:\n\n$$\\sum_{i=1}^n \\beta_i x_i$$\n\nTariffs rose from $5 to $8 per unit.\n\n`$code_with_underscore$`",
            Some("# Referee report\n\n## Run provenance\n\n| Provider | Model | Input | Output | Cached input |\n| --- | --- | ---: | ---: | ---: |\n| Codex | gpt-5.6-sol | 100 | 20 | 80 |"),
        )
        .unwrap();

    // Protected math is restored with backslash delimiters so the client-side
    // KaTeX pass does not scan for `$`, leaving currency amounts as prose.
    assert!(html.contains("\\(x_t^* = \\frac{a_b}{c^2}\\)"));
    assert!(html.contains("\\[\\sum_{i=1}^n \\beta_i x_i\\]"));
    assert!(html.contains("$5 to $8 per unit"));
    assert!(!html.contains("{left:'$'"));
    assert!(!html.contains("{left:'$$'"));
    assert!(html.contains("<code>$code_with_underscore$</code>"));
    assert!(!html.contains("x<em>t"));
    assert!(!html.contains("PIPELINEMATHPLACEHOLDER"));
    assert!(!html.contains("Run provenance"));
    assert!(!html.contains("gpt-5.6-sol"));
    assert!(html.contains("'\\\\bm':'\\\\boldsymbol'"));
}

#[test]
fn issue_headers_stay_inside_one_wholly_bold_paragraph() {
    let html = render_print_markdown(
        "**#2. Title** — explanation that continues.\n\nLater paragraph ends in **bold**\n\n**#3. Own header**\n",
    );
    assert!(html.contains("<p><strong>#2. Title</strong> — explanation that continues.</p>"));
    assert!(html.contains("<p>Later paragraph ends in <strong>bold</strong></p>"));
    assert!(html.contains(
        "<div class=\"comment-header\"><span class=\"comment-num\">3</span><span class=\"comment-title\">Own header</span></div>"
    ));
    assert_eq!(html.matches("comment-header").count(), 1);
    // Two bold spans in one paragraph are not a header either.
    let html = render_print_markdown("**#4. A** and **B**\n");
    assert!(!html.contains("comment-header"));
}

#[test]
fn a_labelled_title_is_still_a_finding_in_the_pdf() {
    let html = render_print_markdown(
        "**#1. Aim 1 is a topic** (high · Aims & Significance)\n\nText.\n\n**#2. No date** (unrated · Budget (year 2))\n\nText.\n\n**#3. Plain** (low)\n\nText.\n\n**#4. Aside** (see Section 2)\n\nText.",
    );
    let header = |number: u32, title: &str, labels: &str| {
        format!("<div class=\"comment-header\"><span class=\"comment-num\">{number}</span><span class=\"comment-title\">{title}</span><span class=\"comment-labels\">{labels}</span></div>")
    };
    assert!(
        html.contains(&header(
            1,
            "Aim 1 is a topic",
            "High · Aims &amp; Significance"
        )),
        "{html}"
    );
    // An unrated finding is not given a severity.
    assert!(
        html.contains(&header(2, "No date", "Budget (year 2)")),
        "{html}"
    );
    assert!(html.contains(&header(3, "Plain", "Low")), "{html}");
    // Only the labels a report prints make a title.
    assert_eq!(html.matches("comment-header").count(), 3, "{html}");
}
