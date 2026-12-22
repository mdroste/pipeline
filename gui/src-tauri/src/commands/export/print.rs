//! Self-contained report HTML, math restoration and embedded font rendering.
use crate::output;
use crate::output::formats::{protect_math, restore_tokens, ProtectedMath};

pub(in crate::commands) fn offline_katex_css() -> Result<String, String> {
    use base64::Engine as _;

    const KATEX_CSS: &str = include_str!("../../../../node_modules/katex/dist/katex.min.css");
    const FONTS: &[(&str, &[u8])] = &[
        (
            "KaTeX_AMS-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_AMS-Regular.woff2"),
        ),
        (
            "KaTeX_Caligraphic-Bold",
            include_bytes!(
                "../../../../node_modules/katex/dist/fonts/KaTeX_Caligraphic-Bold.woff2"
            ),
        ),
        (
            "KaTeX_Caligraphic-Regular",
            include_bytes!(
                "../../../../node_modules/katex/dist/fonts/KaTeX_Caligraphic-Regular.woff2"
            ),
        ),
        (
            "KaTeX_Fraktur-Bold",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Fraktur-Bold.woff2"),
        ),
        (
            "KaTeX_Fraktur-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Fraktur-Regular.woff2"),
        ),
        (
            "KaTeX_Main-Bold",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Main-Bold.woff2"),
        ),
        (
            "KaTeX_Main-BoldItalic",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Main-BoldItalic.woff2"),
        ),
        (
            "KaTeX_Main-Italic",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Main-Italic.woff2"),
        ),
        (
            "KaTeX_Main-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Main-Regular.woff2"),
        ),
        (
            "KaTeX_Math-BoldItalic",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Math-BoldItalic.woff2"),
        ),
        (
            "KaTeX_Math-Italic",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Math-Italic.woff2"),
        ),
        (
            "KaTeX_SansSerif-Bold",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_SansSerif-Bold.woff2"),
        ),
        (
            "KaTeX_SansSerif-Italic",
            include_bytes!(
                "../../../../node_modules/katex/dist/fonts/KaTeX_SansSerif-Italic.woff2"
            ),
        ),
        (
            "KaTeX_SansSerif-Regular",
            include_bytes!(
                "../../../../node_modules/katex/dist/fonts/KaTeX_SansSerif-Regular.woff2"
            ),
        ),
        (
            "KaTeX_Script-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Script-Regular.woff2"),
        ),
        (
            "KaTeX_Size1-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Size1-Regular.woff2"),
        ),
        (
            "KaTeX_Size2-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Size2-Regular.woff2"),
        ),
        (
            "KaTeX_Size3-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Size3-Regular.woff2"),
        ),
        (
            "KaTeX_Size4-Regular",
            include_bytes!("../../../../node_modules/katex/dist/fonts/KaTeX_Size4-Regular.woff2"),
        ),
        (
            "KaTeX_Typewriter-Regular",
            include_bytes!(
                "../../../../node_modules/katex/dist/fonts/KaTeX_Typewriter-Regular.woff2"
            ),
        ),
    ];

    let mut css = KATEX_CSS.to_string();
    for (name, bytes) in FONTS {
        let original = format!(
            "src:url(fonts/{name}.woff2) format(\"woff2\"),\
             url(fonts/{name}.woff) format(\"woff\"),\
             url(fonts/{name}.ttf) format(\"truetype\")"
        );
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        let embedded = format!("src:url(\"data:font/woff2;base64,{encoded}\") format(\"woff2\")");
        if !css.contains(&original) {
            return Err(format!(
                "Bundled KaTeX CSS does not match embedded font {name}"
            ));
        }
        css = css.replace(&original, &embedded);
    }
    if css.contains("url(fonts/") || css.contains("http://") || css.contains("https://") {
        return Err("Bundled KaTeX CSS still contains an external font reference".to_string());
    }
    Ok(css)
}

pub(in crate::commands) fn escape_html_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(in crate::commands) fn restore_print_math(html: String, protected: &[ProtectedMath]) -> String {
    if protected.is_empty() {
        return html;
    }
    restore_tokens(&html, protected, true, |item, paragraph| {
        // Restore with backslash delimiters: the client-side renderMathInElement
        // pass deliberately does not scan for `$`, so unprotected currency
        // amounts in prose ("tariffs rose from $5 to $8") stay literal text
        // instead of being typeset as an equation in the printed report.
        let expression = if item.display {
            format!("\\[{}\\]", escape_html_text(&item.latex))
        } else {
            format!("\\({}\\)", escape_html_text(&item.latex))
        };
        if paragraph {
            format!("<div class=\"pipeline-display-equation\">{expression}</div>")
        } else {
            expression
        }
    })
}

// Use the same Latin variable faces as the reader. System fallbacks handle
// other scripts without requesting additional resources in the print helper.
fn embed_report_fonts(html: &mut String) {
    use base64::Engine as _;
    for (family, style, weights, bytes) in [
        (
            "Inter",
            "normal",
            "100 900",
            include_bytes!("../../../../public/fonts/inter-normal-latin.woff2").as_slice(),
        ),
        (
            "Source Serif 4",
            "normal",
            "200 900",
            include_bytes!("../../../../public/fonts/source-serif-4-normal-latin.woff2").as_slice(),
        ),
        (
            "Source Serif 4",
            "italic",
            "200 900",
            include_bytes!("../../../../public/fonts/source-serif-4-italic-latin.woff2").as_slice(),
        ),
    ] {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        html.push_str(&format!(
            "@font-face{{font-family:'{family}';font-style:{style};font-weight:{weights};src:url(data:font/woff2;base64,{encoded}) format('woff2')}}\n"
        ));
    }
}

/// Match the numbered issue treatment used by ReportViewer. Pulldown-cmark
/// renders `**#N. Title**` as a plain strong paragraph, so the standalone
/// export needs this small structural pass before it can share the viewer's
/// visual hierarchy. Labels after the title, as `findings::printed_labels`
/// writes them, become a line of their own.
pub(in crate::commands) fn style_print_issue_headers(html: String) -> String {
    // One paragraph, wholly bold: pulldown-cmark ends every paragraph with a
    // newline, so the title may not cross one or contain another bold span.
    let issue_header = regex::Regex::new(
        r#"<p><strong>#([0-9]+)\.\s*([^\n]*?)</strong>(?: \((high|medium|low|unrated)(?: · ([^\n]*?))?\))?</p>"#,
    )
    .expect("print issue-header regex is valid");
    issue_header
        .replace_all(&html, |captures: &regex::Captures<'_>| {
            if captures[2].contains("<strong") || captures[2].contains("</strong>") {
                return captures[0].to_string();
            }
            let severity = match captures.get(3).map(|severity| severity.as_str()) {
                Some("high") => "High",
                Some("medium") => "Medium",
                Some("low") => "Low",
                _ => "",
            };
            let category = captures.get(4).map_or("", |category| category.as_str());
            let labels = [severity, category]
                .into_iter()
                .filter(|label| !label.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let labels = if labels.is_empty() {
                labels
            } else {
                format!("<span class=\"comment-labels\">{labels}</span>")
            };
            format!(
                "<div class=\"comment-header\"><span class=\"comment-num\">{}</span><span class=\"comment-title\">{}</span>{labels}</div>",
                &captures[1], &captures[2]
            )
        })
        .into_owned()
}

pub(in crate::commands) fn render_print_markdown(markdown: &str) -> String {
    use pulldown_cmark::{html, Options, Parser};

    let markdown = output::normalize_math_delimiters(&output::clean_export_markdown(markdown));
    let (markdown, protected_math) = protect_math(&markdown);
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    // Text that only parses as HTML, such as `n<N>`, must survive the sanitizer.
    let events = output::formats::escape_html_text(Parser::new_ext(&markdown, options));
    let mut html_body = String::new();
    html::push_html(&mut html_body, events.into_iter());

    // Sanitize HTML to strip <script>, event handlers, and other XSS vectors
    // that could be injected via LLM output (e.g. prompt injection in paper
    // text). Images keep their alt text but lose `src`, so opening the
    // temporary print document cannot fetch remote or local subresources.
    let html_body = ammonia::Builder::default()
        .rm_tag_attributes("img", &["src"])
        .clean(&html_body)
        .to_string();
    restore_print_math(style_print_issue_headers(html_body), &protected_math)
}

/// Keep only the compact opening metadata. Older callers may still send the
/// former detailed provenance section, so discard that suffix defensively.
pub(in crate::commands) fn print_provenance_masthead(html: String) -> String {
    const DETAILS_HEADING: &str = "<h2>Run provenance</h2>";
    match html.split_once(DETAILS_HEADING) {
        Some((masthead, _)) => masthead.to_string(),
        None => html,
    }
}

pub(in crate::commands) fn build_print_report_html(
    markdown: &str,
    provenance_markdown: Option<&str>,
) -> Result<String, String> {
    let html = build_report_html(markdown, provenance_markdown, false)?;
    Ok(html.replace(
        "</body></html>",
        "<script>window.pipelineReportReady.then(function(){window.print();});</script></body></html>",
    ))
}

/// Both export routes use the same document and readiness signal. Direct PDF
/// export waits for math and fonts without ever opening a print dialog.
pub(super) fn build_pdf_report_html(
    markdown: &str,
    provenance_markdown: Option<&str>,
) -> Result<String, String> {
    build_report_html(markdown, provenance_markdown, true)
}

fn build_report_html(
    markdown: &str,
    provenance_markdown: Option<&str>,
    native_pdf: bool,
) -> Result<String, String> {
    let report_html = render_print_markdown(markdown);
    let provenance_html = provenance_markdown
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(render_print_markdown)
        .map(print_provenance_masthead);

    // KaTeX code, CSS, and every WOFF2 face are compiled into this one HTML
    // document. The print path therefore performs no network or file fetches.
    const KATEX_JS: &str = include_str!("../../../../node_modules/katex/dist/katex.min.js");
    const AUTO_RENDER_JS: &str =
        include_str!("../../../../node_modules/katex/dist/contrib/auto-render.min.js");
    let katex_css = offline_katex_css()?;

    let mut html_doc = String::with_capacity(
        katex_css.len()
            + KATEX_JS.len()
            + AUTO_RENDER_JS.len()
            + report_html.len()
            + provenance_html.as_ref().map_or(0, String::len)
            + 12_288,
    );
    html_doc.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>Pipeline Report</title>\n<style>\n");
    html_doc.push_str(&katex_css);
    html_doc.push_str("\n</style>\n<script>\n");
    html_doc.push_str(KATEX_JS);
    html_doc.push_str("\n</script>\n<script>\n");
    html_doc.push_str(AUTO_RENDER_JS);
    html_doc.push_str("\n</script>\n<style>\n");
    embed_report_fonts(&mut html_doc);
    html_doc.push_str(include_str!("print.css"));
    html_doc.push_str("</style>\n</head><body>\n<article class=\"report-document\">\n");
    // Adjust only the owned template, before inserting the report. Replacing
    // these strings in the final document would also change quoted source code.
    if native_pdf {
        html_doc = html_doc.replace("@media print {", "@media screen, print {");
    }
    if let Some(provenance_html) = provenance_html.as_ref() {
        html_doc.push_str("<header class=\"report-masthead\">\n");
        html_doc.push_str(provenance_html);
        html_doc.push_str("</header>\n");
    }
    html_doc.push_str("<main class=\"report-body\">\n");
    html_doc.push_str(&report_html);
    html_doc.push_str("</main>\n");
    html_doc.push_str("</article>");
    // Rendering is synchronous, but embedded webfonts are not. Wait for the
    // font set before either caller captures the final layout.
    html_doc.push_str(concat!(
        "\n<script>",
        include_str!("print_report.js"),
        "</script><script>",
        // No `$`/`$$` delimiters here: all legitimate dollar-delimited math was
        // already tokenized server-side by protect_math and restored as
        // \( \) / \[ \]; a bare `$` reaching this pass is prose currency.
        "renderMathInElement(document.body,{delimiters:[",
        "{left:'\\\\(',right:'\\\\)',display:false},",
        "{left:'\\\\[',right:'\\\\]',display:true}",
        "],throwOnError:false,strict:'ignore',trust:false,macros:{",
        "'\\\\bm':'\\\\boldsymbol','\\\\mathbbm':'\\\\mathbb','\\\\mathds':'\\\\mathbb',",
        "'\\\\R':'\\\\mathbb{R}','\\\\N':'\\\\mathbb{N}','\\\\Z':'\\\\mathbb{Z}',",
        "'\\\\Q':'\\\\mathbb{Q}','\\\\E':'\\\\mathbb{E}',",
        "'\\\\Var':'\\\\operatorname{Var}','\\\\Cov':'\\\\operatorname{Cov}',",
        "'\\\\diag':'\\\\operatorname{diag}'}});",
        "</script><script>",
        include_str!("print_math.js"),
        "</script><script>",
        "var fontsReady=(document.fonts&&document.fonts.ready)?document.fonts.ready:Promise.resolve();",
        "window.pipelineReportReady=fontsReady.then(function(){window.pipelineFitEquations();return new Promise(function(resolve){",
    ));
    // A hidden native webview may never deliver an animation frame.
    html_doc.push_str(if native_pdf {
        "setTimeout(resolve,0);"
    } else {
        "requestAnimationFrame(resolve);"
    });
    html_doc.push_str("});});</script>\n</body></html>");
    Ok(html_doc)
}
