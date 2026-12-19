import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, it, expect, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ReportViewer from "./ReportViewer";
import { selectValue } from "../test/selectHelpers";
import { plainHeadingText } from "../lib/reportNavigation";
import { stripInternalReportMarkers } from "../lib/reportPresentation";
import { stripPresentationalHtml } from "../lib/mathMarkdown";

describe("ReportViewer", () => {
  it("keeps jump targets clear of the sticky text-size toolbar", () => {
    const css = readFileSync(join(__dirname, "../App.css"), "utf8");
    expect(css).toMatch(
      /\.report-content \[id\] \{\s*scroll-margin-top: 3rem;/,
    );
    expect(css).toMatch(
      /\.reader-compact \.report-content \[id\] \{\s*scroll-margin-top: 5\.5rem;/,
    );
  });

  it("keeps dollar amounts as text in the report and its contents", () => {
    const { container } = render(
      <ReportViewer
        markdown={
          "# Costs of $5 and $10\n\nBetween $500 and $1,000 per subject, for $x$.\n\n## One\n\n## Two\n\n## Three\n"
        }
      />,
    );
    expect(container.textContent).toContain(
      "Between $500 and $1,000 per subject, for",
    );
    expect(container.querySelectorAll(".katex")).toHaveLength(1);
    expect(plainHeadingText("Costs of $5 and $10")).toBe("Costs of $5 and $10");
  });

  it("renders markdown headings and body text", () => {
    render(<ReportViewer markdown={"# Report\n\nSome finding."} />);
    expect(screen.getByRole("heading", { name: "Report" })).toBeInTheDocument();
    expect(screen.getByText("Some finding.")).toBeInTheDocument();
  });

  it("shows a table of contents only when there are more than three headings", () => {
    const few = "# One\n\n## Two\n\ntext";
    const { rerender } = render(<ReportViewer markdown={few} />);
    expect(screen.queryByText("Contents")).not.toBeInTheDocument();

    const many = "# One\n\n## Two\n\n## Three\n\n## Four\n\ntext";
    rerender(<ReportViewer markdown={many} />);
    expect(screen.getByText("Contents")).toBeInTheDocument();
    // TOC links target slugified heading ids.
    const link = screen.getByRole("link", { name: "Four" });
    expect(link).toHaveAttribute("href", expect.stringMatching(/-four$/));
  });

  it("derives the table of contents from Markdown headings, not fenced code", () => {
    const markdown = [
      "Real one",
      "========",
      "",
      "## Real two",
      "",
      "```markdown",
      "# Not a heading",
      "## Also not a heading",
      "```",
      "",
      "## Real three",
      "",
      "## Real four",
    ].join("\n");

    render(<ReportViewer markdown={markdown} />);
    const toc = screen.getByText("Contents").closest("nav");
    expect(toc).not.toBeNull();
    const tocQueries = within(toc!);

    expect(tocQueries.getByRole("link", { name: "Real one" })).toHaveAttribute(
      "href",
      expect.stringMatching(/-real-one$/),
    );
    expect(
      tocQueries.queryByRole("link", { name: "Not a heading" }),
    ).not.toBeInTheDocument();
    expect(
      tocQueries.queryByRole("link", { name: "Also not a heading" }),
    ).not.toBeInTheDocument();
  });

  it("lists section headings and numbered report issues in document order", () => {
    const markdown = [
      "# Referee Report $ ^{*} $",
      "",
      "## Errors & Inconsistencies",
      "",
      "**#1. Euler equation omits the continuation value**",
      "",
      "The displayed condition is $u'(c_t)=\\beta R_t u'(c_{t+1})$.",
      "",
      "## Threats to the Main Results",
      "",
      "**#2. Instrument exclusion is not supported**",
      "",
      "Evidence.",
    ].join("\n");

    render(<ReportViewer markdown={markdown} />);
    const toc = screen.getByText("Contents").closest("nav");
    expect(toc).not.toBeNull();
    const links = within(toc!).getAllByRole("link");

    expect(links.map((link) => link.textContent)).toEqual([
      "Referee Report",
      "Errors & Inconsistencies",
      "#1Euler equation omits the continuation value",
      "Threats to the Main Results",
      "#2Instrument exclusion is not supported",
    ]);
    expect(toc).not.toHaveTextContent(/beta|u'|continuation value\}\$/);
    expect(links[2]).toHaveAttribute(
      "href",
      expect.stringMatching(
        /-issue-1-euler-equation-omits-the-continuation-value$/,
      ),
    );
    expect(
      document.querySelector(links[2].getAttribute("href")!),
    ).not.toBeNull();
  });

  it("uses unique Unicode heading IDs shared by the TOC and rendered headings", () => {
    const markdown = [
      "# Résumé",
      "## Résumé",
      "## Résumé-2",
      "## 研究 結果",
      "## 研究 結果",
    ].join("\n\n");

    render(<ReportViewer markdown={markdown} />);
    const toc = screen.getByText("Contents").closest("nav");
    expect(toc).not.toBeNull();
    const links = within(toc!).getAllByRole("link");
    const expectedIds = [
      "résumé",
      "résumé-2",
      "résumé-2-2",
      "研究-結果",
      "研究-結果-2",
    ];

    expect(links.map((link) => link.getAttribute("href"))).toEqual(
      expectedIds.map((id) => expect.stringContaining(`-${id}`)),
    );
    expect(
      screen
        .getAllByRole("heading")
        .filter((heading) => heading.tagName !== "H4")
        .map((heading) => heading.dataset.sourceAnchor),
    ).toEqual(expectedIds);
    for (const link of links) {
      expect(document.querySelector(link.getAttribute("href")!)).not.toBeNull();
    }
  });

  it("keeps contents, body fragments and footnotes inside their owning reader", async () => {
    const user = userEvent.setup();
    const markdown =
      "# One\n\n## Two\n\n## Three\n\n## Four\n\n[Jump](#four) and a note[^a].\n\n[^a]: Evidence.";
    const { container } = render(
      <>
        <ReportViewer markdown={markdown} />
        <ReportViewer markdown={markdown} />
      </>,
    );
    const ids = Array.from(
      container.querySelectorAll("[id]"),
      (node) => node.id,
    );
    expect(new Set(ids).size).toBe(ids.length);
    const readers = container.querySelectorAll<HTMLElement>(".report-content");
    const leftTarget = within(readers[0]).getByRole("heading", {
      name: "Four",
    });
    const rightTarget = within(readers[1]).getByRole("heading", {
      name: "Four",
    });
    const leftScroll = vi.fn();
    const rightScroll = vi.fn();
    leftTarget.scrollIntoView = leftScroll;
    rightTarget.scrollIntoView = rightScroll;
    await user.click(screen.getAllByRole("link", { name: "Four" })[1]);
    expect(rightScroll).toHaveBeenCalledOnce();
    expect(leftScroll).not.toHaveBeenCalled();
    expect(rightTarget).toHaveFocus();
    await user.click(within(readers[1]).getByRole("link", { name: "Jump" }));
    expect(rightScroll).toHaveBeenCalledTimes(2);
    for (const reader of readers) {
      for (const link of reader.querySelectorAll<HTMLAnchorElement>(
        "a[href^='#']",
      )) {
        expect(
          Array.from(reader.querySelectorAll("[id]")).some(
            (node) => node.id === decodeURIComponent(link.hash.slice(1)),
          ),
        ).toBe(true);
      }
      for (const reference of reader.querySelectorAll("[aria-describedby]")) {
        expect(
          reader.querySelector(
            `[id="${reference.getAttribute("aria-describedby")}"]`,
          ),
        ).not.toBeNull();
      }
    }
  });

  it("presents formatted headings as clean plain-text TOC labels", () => {
    const markdown = [
      "# **Overview**",
      '## <span class="accent">Primary finding</span>',
      "## _Robustness checks_",
      "## [Appendix evidence](https://example.com)",
    ].join("\n\n");

    render(<ReportViewer markdown={markdown} />);
    const toc = screen.getByText("Contents").closest("nav");
    expect(toc).not.toBeNull();
    const tocQueries = within(toc!);

    expect(tocQueries.getByRole("link", { name: "Overview" })).toHaveAttribute(
      "href",
      expect.stringMatching(/-overview$/),
    );
    expect(
      tocQueries.getByRole("link", { name: "Primary finding" }),
    ).toHaveAttribute("href", expect.stringMatching(/-primary-finding$/));
    expect(
      tocQueries.getByRole("link", { name: "Robustness checks" }),
    ).toHaveAttribute("href", expect.stringMatching(/-robustness-checks$/));
    expect(
      tocQueries.getByRole("link", { name: "Appendix evidence" }),
    ).toHaveAttribute("href", expect.stringMatching(/-appendix-evidence$/));
    expect(toc).not.toHaveTextContent(/<span|\*\*|_/);
  });

  it("keeps the text between unspaced inequalities in Contents", () => {
    expect(plainHeadingText("Case N<T and T>0 holds")).toBe(
      "Case N<T and T>0 holds",
    );
    expect(plainHeadingText('<span class="x">Costs</span> <br/>a<b>')).toBe(
      "Costs a",
    );

    render(
      <ReportViewer
        markdown={[
          "## First",
          "## Case N<T and T>0 holds",
          "## Third",
          "## Fourth",
        ].join("\n\n")}
      />,
    );
    const toc = screen.getByText("Contents").closest("nav");
    expect(
      within(toc!).getByRole("link", { name: "Case N<T and T>0 holds" }),
    ).toHaveAttribute(
      "href",
      expect.stringMatching(/-case-n-t-and-t-0-holds$/),
    );
  });

  it("shows a caller's notice when the text was cut before it arrived", () => {
    render(
      <ReportViewer
        markdown={"# Report\n\nStart."}
        truncationNotice="Export it to read the rest."
      />,
    );
    expect(screen.getByText("Export it to read the rest.")).toBeVisible();
  });

  it("preserves literal formatting characters in heading labels", () => {
    expect(plainHeadingText("Use `**literal**` and \\*")).toBe(
      "Use **literal** and *",
    );
  });

  it("omits math-formatted author footnote markers from TOC labels", () => {
    const title = "Strategic Complementarities in Posted Wages $ ^{*} $";
    expect(plainHeadingText(title)).toBe(
      "Strategic Complementarities in Posted Wages",
    );

    render(
      <ReportViewer
        markdown={[
          `# ${title}`,
          "## Introduction",
          "## Model",
          "## Conclusion",
        ].join("\n\n")}
      />,
    );
    const toc = screen.getByText("Contents").closest("nav");
    expect(toc).not.toBeNull();
    expect(
      within(toc!).getByRole("link", {
        name: "Strategic Complementarities in Posted Wages",
      }),
    ).toHaveAttribute(
      "href",
      expect.stringMatching(/-strategic-complementarities-in-posted-wages$/),
    );
    expect(toc).not.toHaveTextContent(/\^\{|\$\s*\^/);
  });

  it("renders title math as readable TOC text instead of raw TeX", () => {
    const markdown = [
      "# Report",
      "",
      "## $x_t = \\beta x_{t-1}$",
      "",
      "## y_t = \\rho y_{t-1} + \\varepsilon_t",
      "",
      "## Identification under $\\gamma^w \\neq \\gamma$",
      "",
      "**#1. The restriction $x_t = \\beta x_{t-1}$ is unsupported**",
      "",
      "## Calibration",
      "",
      "**#2. The value $0.106$ is mislabeled**",
    ].join("\n");

    render(<ReportViewer markdown={markdown} />);
    const toc = screen.getByText("Contents").closest("nav");
    expect(toc).not.toBeNull();
    const tocQueries = within(toc!);

    expect(
      tocQueries.getByRole("link", {
        name: "Identification under γ^w ≠ γ",
      }),
    ).toBeInTheDocument();
    expect(
      tocQueries.getByRole("link", {
        name: "#1The restriction x_t = β x_(t-1) is unsupported",
      }),
    ).toBeInTheDocument();
    expect(
      tocQueries.getByRole("link", {
        name: "#2The value 0.106 is mislabeled",
      }),
    ).toBeInTheDocument();
    expect(
      tocQueries.queryByRole("link", { name: "x_t = β x_(t-1)" }),
    ).not.toBeInTheDocument();
    expect(toc).not.toHaveTextContent(/y_t|rho|varepsilon/);
    expect(toc).not.toHaveTextContent(/\$|\\(?:gamma|neq|beta)|[{}]/);
  });

  it("removes raw HTML wrappers from report content while preserving their text", () => {
    const markdown = [
      "# Finding",
      '<span id="finding-1" class="annotation">Visible finding</span>',
      "R<sup>2</sup> and x<sub>t</sub>",
    ].join("\n\n");
    const { container } = render(<ReportViewer markdown={markdown} />);

    expect(stripPresentationalHtml(markdown)).toContain("Visible finding");
    expect(screen.getByText("Visible finding")).toBeVisible();
    expect(
      [...container.querySelectorAll(".katex annotation")].map(
        (math) => math.textContent,
      ),
    ).toEqual(["^{2}", "_{t}"]);
    expect(container.textContent).not.toContain("<span");
    expect(container.textContent).not.toContain("</span>");
    expect(container.textContent).not.toContain("<sup>");
    expect(container.textContent).not.toContain("<sub>");
  });

  it("lets the table of contents collapse independently", async () => {
    const user = userEvent.setup();
    render(
      <ReportViewer markdown={"# One\n\n## Two\n\n## Three\n\n## Four"} />,
    );

    await user.click(screen.getByRole("button", { name: "Hide contents" }));
    expect(screen.queryByText("Contents")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show contents" }));
    expect(screen.getByText("Contents")).toBeVisible();
  });

  it("gives a numbered finding without an index the reader's neutral header", () => {
    const { container } = render(
      <ReportViewer markdown={"**#1. Identification strategy is unclear**"} />,
    );
    expect(container.querySelector(".comment-header")).toBeNull();
    expect(container.querySelector(".reader-position")?.textContent).toBe(
      "Finding 1",
    );
    expect(
      screen.getByRole("heading", {
        level: 3,
        name: "Identification strategy is unclear",
      }),
    ).toHaveClass("reader-title");
  });

  it("wraps wide Markdown tables in a horizontal scroll container", () => {
    render(
      <ReportViewer
        markdown={[
          "| First column | Second column |",
          "| --- | --- |",
          "| A very long value | Another very long value |",
        ].join("\n")}
      />,
    );

    const table = screen.getByRole("table");
    expect(table.parentElement).toHaveClass("max-w-full", "overflow-x-auto");
    const region = screen.getByRole("region", { name: "Report table" });
    expect(region).toContainElement(table);
    expect(region).toHaveAttribute("tabindex", "0");
  });

  it("renders math via KaTeX without showing the fallback notice", () => {
    const { container } = render(
      <ReportViewer markdown={"The estimate $\\beta = 0.5$ is implausible."} />,
    );
    expect(container.querySelector(".katex")).not.toBeNull();
    expect(screen.queryByText(/could not be rendered/)).not.toBeInTheDocument();
  });

  it("normalizes legacy slash-delimited math before rendering", () => {
    const { container } = render(
      <ReportViewer markdown={"Inline \\(x+1\\).\n\n\\[\ny=2\n\\]"} />,
    );
    expect(container.querySelectorAll(".katex")).toHaveLength(2);
  });

  it("renders standalone LaTeX display environments through KaTeX", () => {
    const { container } = render(
      <ReportViewer markdown={"\\begin{equation}\ny=x+1\n\\end{equation}"} />,
    );
    expect(container.querySelector(".katex-display")).not.toBeNull();
    expect(container.textContent).not.toContain("\\begin{equation}");
  });

  it("promotes high-confidence bare TeX without rewriting prose", () => {
    const { container } = render(
      <ReportViewer
        markdown={[
          String.raw`x_t = \rho x_{t-1} + \varepsilon_t`,
          "",
          String.raw`The coefficient \alpha_t changes, but this prose stays prose.`,
        ].join("\n")}
      />,
    );

    expect(container.querySelectorAll(".katex")).toHaveLength(2);
    expect(screen.getByText(/but this prose stays prose/)).toBeVisible();
    const prose = container.cloneNode(true) as HTMLElement;
    prose.querySelectorAll(".katex").forEach((node) => node.remove());
    expect(prose.textContent).not.toContain("\\rho");
    expect(prose.textContent).not.toContain("\\alpha");
  });

  it("uses compatibility macros for common model-authored LaTeX", () => {
    const { container } = render(
      <ReportViewer markdown={String.raw`Vector: $\bm{x}\in\mathbbm{R}^n$.`} />,
    );

    expect(container.querySelector(".katex")).not.toBeNull();
    expect(container.querySelector(".math-fallback")).toBeNull();
  });

  it("typesets undelimited Unicode equations in saved reports", () => {
    const { container } = render(
      <ReportViewer
        markdown={[
          "The conditions imply (r+δ)pK/(wL)=a/b here.",
          "",
          "β₁ ≈ −1.3",
          "",
          "| Parameter | Interpretation |",
          "| --- | --- |",
          "| χ^K | Share |",
        ].join("\n")}
      />,
    );
    expect(
      [...container.querySelectorAll(".katex annotation")].map(
        (node) => node.textContent,
      ),
    ).toEqual(["(r+δ)pK/(wL)=a/b", "β_{1} ≈ −1.3", "χ^{K}"]);
    expect(container.querySelectorAll(".katex-display")).toHaveLength(1);
    expect(container.querySelector(".math-fallback, .katex-error")).toBeNull();
    expect(screen.getByText(/The conditions imply/)).toHaveTextContent(
      /here\.$/,
    );
  });

  it("leaves code, links, currency and ordinary prose literal", () => {
    const { container } = render(
      <ReportViewer
        markdown={[
          "Prices are $5 to $8. See `β₁` or [χ^K](https://example.org/x_i).",
          "",
          "```text",
          "β₁ ≈ −1.3",
          "```",
        ].join("\n")}
      />,
    );
    expect(container.querySelector(".katex")).toBeNull();
    expect(container).toHaveTextContent("Prices are $5 to $8.");
    expect(screen.getByRole("link", { name: "χ^K" })).toBeInTheDocument();
  });

  it("shows an inspectable readable fallback for invalid LaTeX", () => {
    const { container } = render(
      <ReportViewer
        markdown={String.raw`Result: $\notARealCommand{\alpha_t}$.`}
      />,
    );
    const fallback = container.querySelector(".math-fallback");

    expect(fallback).not.toBeNull();
    expect(fallback).toHaveTextContent("notARealCommandα_t");
    expect(fallback).toHaveAttribute(
      "data-original-latex",
      String.raw`\notARealCommand{\alpha_t}`,
    );
    expect(fallback).toHaveAttribute(
      "title",
      expect.stringContaining("Original LaTeX"),
    );
  });

  it("does not normalize math-like delimiters inside code", () => {
    render(<ReportViewer markdown={"`\\(not math\\)`"} />);
    expect(screen.getByText("\\(not math\\)")).toBeInTheDocument();
  });

  it("finds matches and reports the position without touching hidden MathML", async () => {
    const user = userEvent.setup();
    const { container } = render(
      <ReportViewer
        markdown={"The gamma parameter $\\gamma$ drives gamma decay."}
      />,
    );
    // KaTeX keeps the raw LaTeX in a hidden MathML copy; make sure it exists
    // so the search below meaningfully proves it is skipped.
    expect(container.querySelector(".katex-mathml")).not.toBeNull();

    await user.keyboard("{Control>}f{/Control}");
    await user.type(
      screen.getByRole("textbox", { name: "Find in report" }),
      "gamma",
    );

    expect(container.querySelectorAll("mark.search-hit")).toHaveLength(2);
    expect(container.querySelector(".katex-mathml mark")).toBeNull();
    expect(screen.getByText("1/2")).toBeInTheDocument();
  });

  it("updates edited text in place and remounts only after find has marked it", async () => {
    const user = userEvent.setup();
    const { container, rerender } = render(
      <ReportViewer markdown={"Alpha beta.\n\nGamma."} />,
    );
    const mounted = container.querySelector(".report-content");
    const paragraph = screen.getByText("Gamma.");

    // Without find marks, an edit reuses the rendered tree.
    rerender(<ReportViewer markdown={"Alpha beta.\n\nGamma delta."} />);
    expect(container.querySelector(".report-content")).toBe(mounted);
    expect(screen.getByText("Gamma delta.")).toBe(paragraph);

    // Marks replace rendered text nodes, so the next edit must not diff
    // against them, even after the find bar has closed and cleared them.
    await user.keyboard("{Control>}f{/Control}");
    await user.type(
      screen.getByRole("textbox", { name: "Find in report" }),
      "beta",
    );
    expect(container.querySelectorAll("mark.search-hit")).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Close find" }));
    expect(container.querySelector("mark.search-hit")).toBeNull();
    rerender(<ReportViewer markdown={"Alpha beta gamma.\n\nGamma delta."} />);
    const remounted = container.querySelector(".report-content");
    expect(remounted).not.toBe(mounted);
    expect(remounted).toHaveTextContent("Alpha beta gamma.");

    // The fresh tree has no marks, so the edit after it updates in place.
    rerender(<ReportViewer markdown={"Alpha.\n\nGamma delta."} />);
    expect(container.querySelector(".report-content")).toBe(remounted);
    expect(remounted).toHaveTextContent("Alpha.");
    expect(remounted).not.toHaveTextContent("beta");
  });

  it("caps find highlights on huge match counts and shows an open-ended total", async () => {
    const user = userEvent.setup();
    const { container } = render(
      <ReportViewer markdown={"word ".repeat(1001).trim()} />,
    );

    await user.keyboard("{Control>}f{/Control}");
    await user.type(
      screen.getByRole("textbox", { name: "Find in report" }),
      "word",
    );

    expect(container.querySelectorAll("mark.search-hit")).toHaveLength(1000);
    expect(screen.getByText("1/1000+")).toBeInTheDocument();
  });

  it("never presents internal Pipeline run-detail boundary markers", () => {
    const markdown = [
      "# Report",
      "<!-- PIPELINE RUN DETAILS START -->",
      "**Model:** gpt-5.6-sol",
      "<!-- PIPELINE RUN DETAILS END -->",
      "Body.",
    ].join("\n");

    expect(stripInternalReportMarkers(markdown)).toBe(
      "# Report\n\n**Model:** gpt-5.6-sol\n\nBody.",
    );
    const { container } = render(<ReportViewer markdown={markdown} />);
    expect(container.textContent).not.toContain("PIPELINE RUN DETAILS");
    expect(screen.getByText("Model:")).toBeVisible();
    expect(screen.getByText("gpt-5.6-sol")).toBeVisible();
  });
});

it("collapses contents by the reader's own width and keeps a local outline available", async () => {
  const user = userEvent.setup();
  const geometry = vi
    .spyOn(HTMLElement.prototype, "getBoundingClientRect")
    .mockReturnValue({ width: 450, height: 600 } as DOMRect);
  try {
    render(
      <ReportViewer
        markdown={
          "# First\n\n## Second\n\n## Third\n\n## Fourth\n\nReading text."
        }
      />,
    );
    const toggle = screen.getByRole("button", { name: "Contents" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
    await user.click(toggle);
    expect(
      screen.getByRole("navigation", { name: "Table of contents" }).id,
    ).toBe(toggle.getAttribute("aria-controls"));
    expect(screen.getByRole("link", { name: "Fourth" })).toBeVisible();
    expect(screen.queryByRole("separator")).not.toBeInTheDocument();
    expect(screen.getByText("Reading text.")).toBeVisible();
  } finally {
    geometry.mockRestore();
  }
});

it("reads and searches beyond the old display limit without exporting", async () => {
  const user = userEvent.setup();
  const markdown =
    "# Start\n\n" +
    "A paragraph of evidence.\n\n".repeat(4000) +
    "## Last finding\n\nA unique late finding.";
  render(<ReportViewer markdown={markdown} />);
  expect(screen.queryByText("A unique late finding.")).not.toBeInTheDocument();
  // The reader's one find bar names the other parts that contain the text.
  await user.click(screen.getByRole("button", { name: "Find in report" }));
  await user.type(
    screen.getByRole("textbox", { name: "Find in report" }),
    "unique late",
  );
  await user.click(screen.getByRole("button", { name: /^Part \d+$/ }));
  expect(screen.getByText("unique late", { selector: "mark" })).toBeVisible();
  expect(screen.getByRole("textbox", { name: "Find in report" })).toHaveValue(
    "unique late",
  );
  expect(
    selectValue(screen.getByRole("combobox", { name: "Report part" })),
  ).not.toBe("0");
});
