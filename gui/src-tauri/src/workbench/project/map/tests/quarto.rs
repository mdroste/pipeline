//! Papers written in Quarto and R Markdown.

use super::*;

const QUARTO: &str = r#"---
title: "Minimum wages and teen employment"
author:
  - name: A. Rivera
  - name: J. Okafor
format: pdf
---

# Introduction {#sec-intro}

Teen employment falls by 2.47 percent (@tbl-main), and @fig-trend shows when.
See also @fig-gone. <!-- TODO: add the new survey -->

{{< include sections/_results.qmd >}}
"#;

const RESULTS: &str = r#"# Results {#sec-results}

```{r}
#| label: fig-trend
#| fig-cap: "Teen employment over time"
panel <- read.csv("data/panel.csv")
plot(panel$year, panel$employment)
```

![Where the minimum wage rose](output/map.png){#fig-map}

As @fig-map shows, the rises cluster in the west.

| Outcome    | Estimate |
|------------|----------|
| Employment | -2.47    |
|            | (0.81)   |

: Main estimates {#tbl-main}

```python
# A note on @fig-nowhere inside code is not a reference.
```
"#;

fn quarto_folder() -> Memory {
    memory(&[
        ("paper.qmd", QUARTO),
        ("sections/_results.qmd", RESULTS),
        ("paper.pdf", "%PDF"),
        ("paper.html", "<html></html>"),
        ("data/panel.csv", "year,employment\n2000,1\n"),
        ("code/map.R", "ggsave(\"output/map.png\")\n"),
        ("output/map.png", "png"),
    ])
}

#[test]
fn reads_a_quarto_paper_through_its_includes() {
    let (map, _) = read_with(&quarto_folder(), &Context::default());
    assert_eq!(map.state, "ready");
    let paper = map.paper.as_ref().expect("a paper");
    assert_eq!(paper.root, "paper.qmd");
    assert_eq!(paper.format, "quarto");
    assert_eq!(
        paper.title.as_deref(),
        Some("Minimum wages and teen employment")
    );
    assert_eq!(paper.authors.as_deref(), Some("A. Rivera, J. Okafor"));
    assert_eq!(paper.files, ["paper.qmd", "sections/_results.qmd"]);
    assert_eq!(paper.rendered.as_deref(), Some("paper.pdf"));
    // What a render wrote is the paper's output, not another paper.
    assert!(paper.others.is_empty(), "{:?}", paper.others);
    let titles: Vec<&str> = map.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Introduction", "Results"]);
    assert_eq!(map.sections[1].path, "sections/_results.qmd");
    assert_eq!(map.sections[1].line, 1);
}

#[test]
fn a_chunk_an_image_and_a_typed_table_are_exhibits() {
    let (map, grids) = read_with(&quarto_folder(), &Context::default());
    let trend = exhibit(&map, "fig-trend");
    assert_eq!(trend.kind, "figure");
    assert_eq!(trend.caption.as_deref(), Some("Teen employment over time"));
    assert_eq!(trend.path, "sections/_results.qmd");
    assert_eq!(trend.line, 3);
    let producer = &trend.files[0].producers[0];
    assert_eq!(producer.matched, "chunk");
    assert_eq!(producer.script, "sections/_results.qmd");
    assert_eq!(trend.discussed_in.as_deref(), Some("s1"));

    let picture = exhibit(&map, "fig-map");
    assert_eq!(picture.files[0].path, "output/map.png");
    assert_eq!(picture.files[0].producers[0].script, "code/map.R");

    let typed = exhibit(&map, "tbl-main");
    assert_eq!(typed.kind, "table");
    assert_eq!(typed.caption.as_deref(), Some("Main estimates"));
    assert!(typed.files.is_empty());
    assert_eq!(typed.state.state, "in_paper");
    assert_eq!(
        map.exhibits
            .iter()
            .map(|e| e.number.as_deref().unwrap_or(""))
            .collect::<Vec<_>>(),
        ["1", "2", "1"]
    );
    // Its cells are read, so the number in the text is tied to it.
    assert_eq!(grids.len(), 1);
    let note = map
        .numbers
        .iter()
        .find(|note| note.value == "2.47")
        .expect("the estimate is tied to the table");
    assert_eq!(note.exhibit, typed.id);
    assert_eq!(note.row, "Employment");
}

#[test]
fn a_quarto_reference_that_names_nothing_is_broken() {
    let (map, _) = read_with(&quarto_folder(), &Context::default());
    let labels: Vec<&str> = map.references.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["fig-gone"]);
    assert_eq!(map.references[0].path, "paper.qmd");
    // Lines count from the header's first `---`.
    assert_eq!(map.references[0].line, 12);
    let todo = map
        .markers
        .iter()
        .find(|marker| marker.kind == "TODO")
        .expect("the TODO in a comment");
    assert_eq!(todo.text, "add the new survey");
    assert_eq!(todo.section.as_deref(), Some("s1"));
}

#[test]
fn a_render_older_than_its_source_puts_chunks_behind() {
    let memory = quarto_folder();
    let context = times(&[
        ("data/panel.csv", 10),
        ("code/map.R", 10),
        ("output/map.png", 20),
        ("paper.pdf", 30),
        ("paper.qmd", 35),
        ("sections/_results.qmd", 40),
    ]);
    let (map, _) = read_with(&memory, &context);
    let trend = exhibit(&map, "fig-trend");
    assert_eq!(trend.state.state, "behind_script");
    assert_eq!(
        trend.state.because.as_deref(),
        Some("sections/_results.qmd")
    );
    assert_eq!(exhibit(&map, "fig-map").state.state, "current");

    // Rendered again since: the chunk is current, until its data changes.
    let context = times(&[
        ("data/panel.csv", 10),
        ("paper.qmd", 35),
        ("sections/_results.qmd", 40),
        ("paper.pdf", 50),
    ]);
    let (map, _) = read_with(&memory, &context);
    assert_eq!(exhibit(&map, "fig-trend").state.state, "current");
    let context = times(&[
        ("paper.qmd", 35),
        ("sections/_results.qmd", 40),
        ("paper.pdf", 50),
        ("data/panel.csv", 60),
    ]);
    let (map, _) = read_with(&memory, &context);
    let trend = exhibit(&map, "fig-trend");
    assert_eq!(trend.state.state, "behind_data");
    assert_eq!(trend.state.because.as_deref(), Some("data/panel.csv"));
}

const KNITR: &str = r#"---
title: "Bank credit and investment"
author: "M. Chen"
output:
  pdf_document:
    number_sections: true
---

# Data

```{r setup, include=FALSE}
library(knitr)
```

```{r loans, fig.cap="Loan growth by bank size", echo=FALSE}
loans <- readRDS("data/loans.rds")
plot(loans)
```

```{r, child="appendix.Rmd"}
```

Figure \@ref(fig:loans) and Table \@ref(tab:summary) describe the sample;
Figure \@ref(fig:absent) does not exist.

```{r summary}
kable(summary(loans), caption = "Summary statistics")
```

```{r}
knitr::include_graphics("figures/scatter.png")
```
"#;

const CHILD: &str = "# Appendix\n\nMore detail. TODO: trim\n";

#[test]
fn reads_r_markdown_with_knitr_chunk_headers() {
    let memory = memory(&[
        ("analysis/report.Rmd", KNITR),
        ("analysis/appendix.Rmd", CHILD),
        ("analysis/figures/scatter.png", "png"),
        ("analysis/data/loans.rds", "rds"),
        ("analysis/report.html", "<html></html>"),
    ]);
    let (map, _) = read_with(&memory, &Context::default());
    let paper = map.paper.as_ref().expect("a paper");
    assert_eq!(paper.format, "rmarkdown");
    assert_eq!(paper.authors.as_deref(), Some("M. Chen"));
    assert_eq!(paper.rendered.as_deref(), Some("analysis/report.html"));
    assert_eq!(
        paper.files,
        ["analysis/report.Rmd", "analysis/appendix.Rmd"]
    );
    let titles: Vec<(&str, &str)> = map
        .sections
        .iter()
        .map(|s| (s.number.as_str(), s.title.as_str()))
        .collect();
    assert_eq!(titles, [("1", "Data"), ("2", "Appendix")]);

    // A knitr chunk's label is the name in its header.
    let loans = exhibit(&map, "loans");
    assert_eq!(loans.caption.as_deref(), Some("Loan growth by bank size"));
    assert_eq!(loans.line, 15);
    assert_eq!(loans.files[0].producers[0].matched, "chunk");
    let summary = exhibit(&map, "summary");
    assert_eq!(summary.kind, "table");
    assert_eq!(summary.caption.as_deref(), Some("Summary statistics"));
    let scatter = map
        .exhibits
        .iter()
        .find(|e| {
            e.files
                .iter()
                .any(|f| f.path == "analysis/figures/scatter.png")
        })
        .expect("the included graphic");
    assert_eq!(scatter.kind, "figure");

    let broken: Vec<&str> = map.references.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(broken, ["fig:absent"]);
    assert!(map
        .markers
        .iter()
        .any(|m| m.kind == "TODO" && m.path == "analysis/appendix.Rmd"));
}

#[test]
fn a_reference_to_a_panel_is_a_reference_to_its_figure() {
    let paper = r#"---
title: "Panels"
---

# Results

@fig-plots-1 and @fig-plots-2 differ. @fig-one-1 and @fig-plots-b do not exist.

```{r}
#| label: fig-plots
#| fig-cap: "Trends"
#| fig-subcap:
#|   - "Men"
#|   - "Women"
plot(x)
```

```{r}
#| label: fig-one
#| fig-cap: "One"
plot(y)
```
"#;
    let map = map_of(&[("paper.qmd", paper)]);
    let broken: Vec<&str> = map
        .references
        .iter()
        .map(|reference| reference.label.as_str())
        .collect();
    assert_eq!(broken, ["fig-one-1", "fig-plots-b"]);
    let plots = exhibit(&map, "fig-plots");
    assert_eq!(plots.discussed_in.as_deref(), Some("s1"));
}
