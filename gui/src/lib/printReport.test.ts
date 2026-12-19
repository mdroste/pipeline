import script from "../../src-tauri/src/commands/export/print_report.js?raw";

const heading = (n: number, title: string) =>
  `<div class="comment-header"><span class="comment-num">${n}</span><span class="comment-title">${title}</span></div>`;

function present(body: string, header = "") {
  document.body.innerHTML =
    header + '<main class="report-body">' + body + "</main>";
  window.eval(script);
  return document.querySelector("main")!;
}

afterEach(() => {
  document.body.replaceChildren();
});

it("keeps the review status and original limitations and moves usage to the end", () => {
  const report = present(
    `<blockquote><p><strong>Status:</strong> Completed. 6 quotes need checking. Coverage and limitations are reported below.</p></blockquote>
    <blockquote><p><strong>Incomplete report.</strong> One reviewer failed.</p></blockquote><hr>
    ${heading(1, "An estimate")}
    <p><strong>Problem.</strong> Body</p><p><strong>Recommended action.</strong> Compare <em>both</em> estimates.</p>
    <hr><h2>Quality and limitations</h2><p>Final status</p><h3>Recorded limitations</h3><ul><li>Original note</li></ul><hr>`,
    `<header class="report-masthead"><h1>Pipeline</h1><p><strong>Document:</strong> Sample paper</p>
    <p><strong>Review:</strong> Paper Review</p><p><strong>Token usage:</strong> 120</p>
    <p><strong>Models / providers:</strong> Local</p></header>`,
  );
  expect(document.querySelector("h1")?.textContent?.trim()).toBe(
    "Sample paper",
  );
  expect(document.querySelector(".review-kind")?.textContent?.trim()).toBe(
    "Paper Review",
  );
  expect(report.querySelector(".completed")?.textContent).toBe("Completed");
  expect(report.querySelector(".comment-count")?.textContent).toBe("1 comment");
  expect(report.textContent).toContain("6 quotes need checking.");
  expect(report.textContent).not.toContain("Coverage and limitations");
  expect(report.textContent).toContain("One reviewer failed.");
  expect(report.querySelector(".action em")?.textContent).toBe("both");
  expect(report.lastElementChild?.querySelector("li")?.textContent).toBe(
    "Original note",
  );
  expect(report.querySelector(".quality .run-details")?.textContent).toContain(
    "Token usage: 120",
  );
  expect(report.textContent?.match(/Quality and limitations/g)).toHaveLength(1);
});

it("keeps a qualified status visible without a completion indicator", () => {
  const report = present(
    "<blockquote><p><strong>Status:</strong> Completed with limitations. Some files were not read.</p></blockquote>" +
      heading(1, "One"),
  );
  expect(report.querySelector(".completed")).toBeNull();
  expect(report.querySelector(".review-status")?.textContent).toContain(
    "Completed with limitations. Some files were not read.",
  );
});

it("links the existing numbers in report order without reinterpreting titles as HTML", () => {
  const report = present(
    heading(2, "A &lt;button&gt; &amp; <em>text</em>") +
      "<p>Body</p>" +
      heading(12, "Other") +
      "<p>Another</p><h2>Revision Diff</h2><p>Separate paragraph</p>",
  );
  const entries = Array.from(report.querySelectorAll("nav a"));
  expect(report.querySelector(".comment-count")?.textContent).toBe(
    "2 comments",
  );
  expect(entries.map((a) => a.textContent)).toEqual([
    "02A <button> & text",
    "12Other",
  ]);
  expect(report.querySelector("button")).toBeNull();
  for (const entry of entries) {
    const finding = report.querySelector(entry.getAttribute("href")!);
    expect(finding?.querySelector(".comment-num")?.getAttribute("href")).toBe(
      "#contents",
    );
    expect(finding?.textContent).not.toContain("Separate paragraph");
  }
});

it("leaves custom reports and quotations without findings intact", () => {
  const report = present(
    "<blockquote><p>Coverage and limitations are reported below.</p></blockquote><h2>Results</h2><p>A result</p>",
  );
  expect(report.querySelector("nav")).toBeNull();
  expect(report.textContent).toContain(
    "Coverage and limitations are reported below.",
  );
  expect(report.textContent).toContain("A result");
});
