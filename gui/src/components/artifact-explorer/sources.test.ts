import { describe, expect, it } from "vitest";
import type { ArtifactEntry, RunManifest } from "../../lib/artifactTypes";
import {
  FILES,
  PAPER,
  fileSections,
  paperSelection,
  placeOf,
  resultCounts,
  reviewerFile,
  reviewerVersions,
  reviewersOf,
} from "./sources";

const entry = (
  rel_path: string,
  label: string,
  group: string,
  kind = "markdown",
): ArtifactEntry => ({ rel_path, label, group, kind, bytes: 10, sha256: "" });

const manifest = (artifacts: ArtifactEntry[]) =>
  ({
    run_id: "run",
    input_mode: "document",
    artifacts,
  }) as unknown as RunManifest;

const response = (producer: string, label: string, attempt = 1, ok = true) =>
  entry(
    `artifacts/agent-responses/${producer}--aa11--attempt-0${attempt}-terminal-${ok ? "accepted" : "rejected-schema"}.md`,
    `${label} · Attempt ${attempt} · Terminal · ${ok ? "Accepted" : "Rejected schema"}`,
    "agent_response",
  );

describe("reviewers", () => {
  const saved = manifest([
    response("technical-group-5", "Technical group 5", 1, false),
    response("technical-group-5", "Technical group 5", 2),
    response("contribution", "Contribution"),
    response("literature-search", "Literature search"),
    entry("artifacts/02_technical.json", "Technical", "step", "json"),
    entry("artifacts/01_contribution.md", "Contribution [Claude]", "step"),
    entry("artifacts/03_results.csv", "Results", "step", "csv"),
  ]);
  const reviewers = reviewersOf(saved);

  it("gives each reviewer one row, in step order", () => {
    expect(reviewers.map(({ label }) => label)).toEqual([
      "Contribution",
      "Technical",
      "Literature search",
    ]);
    // Without a result, the row opens the response itself.
    expect(reviewerFile(reviewers[1])).toBe("artifacts/02_technical.json");
    expect(reviewerFile(reviewers[2])).toContain("literature-search");
  });

  it("offers earlier attempts only where there were some", () => {
    expect(reviewerVersions(reviewers[0])).toHaveLength(1);
    expect(reviewerVersions(reviewers[1]).map(({ label }) => label)).toEqual([
      "Result",
      "Group 5, attempt 1 (rejected)",
      "Group 5, attempt 2",
    ]);
  });

  it("names every file, and drops none", () => {
    const sections = fileSections(
      manifest([
        ...saved.artifacts,
        entry("context/document_bundle.json", "Document bundle", "document"),
        entry("mystery.bin", "Mystery", "a new group"),
      ]),
      reviewers,
    );
    expect(sections.map(({ label }) => label)).toEqual([
      "Paper",
      "Reviewers",
      "Other",
    ]);
    const names = sections.flatMap(({ files }) => files.map((f) => f.name));
    expect(names).toHaveLength(9);
    expect(names).toContain("Extracted document");
    expect(names).toContain("Technical, group 5, attempt 1 (rejected)");
  });

  it("counts findings and edits by reviewer", () => {
    expect([
      ...resultCounts([
        { step_id: "auto_method", raw_text: '{"findings":[{},{}]}' },
        { step_id: "edit", raw_text: '{"edits":[{}]}' },
        { step_id: "prose", raw_text: "Plain words" },
        { step_id: "empty", raw_text: "null" },
      ]),
    ]).toEqual([
      ["auto-method", 2],
      ["edit", 1],
    ]);
  });
});

describe("the paper", () => {
  const pdf = entry("source-snapshot/paper.pdf", "paper.pdf", "source", "pdf");
  const text = entry("context/document.md", "Readable document", "document");
  const page = entry("artifacts/pages/page-2.png", "Page 2", "pages", "image");

  it("opens as its PDF, then its pages, then its text", () => {
    expect(paperSelection(manifest([text, page, pdf]))).toBe(PAPER);
    expect(paperSelection(manifest([text, page]))).toBe(page.rel_path);
    expect(paperSelection(manifest([text]))).toBe(text.rel_path);
    expect(paperSelection(manifest([]))).toBeNull();
    // A LaTeX project's PDF figures are not the paper.
    const plots = ["a", "b"].map((name) =>
      entry(`source-snapshot/tree/${name}.pdf`, name, "source", "pdf"),
    );
    expect(paperSelection(manifest([text, ...plots]))).toBe(text.rel_path);
  });

  it("places pages, text, and files that belong nowhere else", () => {
    const saved = manifest([pdf, text, page]);
    const place = (selection: string) => placeOf(selection, saved, [], []);
    expect(place("__page__:7")).toEqual({
      kind: "paper",
      mode: "original",
      page: 7,
    });
    expect(place(page.rel_path)).toMatchObject({ kind: "paper", page: 2 });
    expect(place(text.rel_path)).toEqual({ kind: "paper", mode: "text" });
    expect(place(FILES)).toEqual({ kind: "files" });
    expect(place("findings.json")).toEqual({ kind: "file" });
  });
});
