import { describe, it, expect } from "vitest";
import { inputSlotExtensions, placeholdersFor } from "./workflowPlaceholders";

describe("inputSlotExtensions", () => {
  it("uses the slot's own types, or every document type a run accepts", () => {
    expect(inputSlotExtensions({ key: "rubric", extensions: ["md"] })).toEqual([
      "md",
    ]);
    expect(inputSlotExtensions({ key: "rubric", extensions: [] })).toEqual([
      "pdf",
      "tex",
      "docx",
      "pptx",
      "md",
      "markdown",
      "txt",
    ]);
  });
});

describe("placeholdersFor", () => {
  it("offers {input_path} with {paper_path} kept as a legacy alias", () => {
    const seq = placeholdersFor({ kind: "sequential", otherStepIds: [] }).map(
      (p) => p.token,
    );
    expect(seq).toContain("{input_path}");
    expect(seq).toContain("{paper_path}");
    const tmpl = placeholdersFor({ kind: "parallel_template" }).map(
      (p) => p.token,
    );
    expect(tmpl).toContain("{input_path}");
    expect(tmpl).toContain("{paper_path}");
  });

  it("offers a parallel step everything the executor substitutes in it", () => {
    expect(placeholdersFor({ kind: "parallel" }).map((p) => p.token)).toEqual([
      "{orientation}",
      "{input_path}",
      "{document_bundle}",
      "{paper_type}",
      "{figure_hint}",
      "{output_format}",
      "{paper_path}",
      "{item}",
    ]);
  });

  it("offers runtime catalog placeholders for Auto Review orientation prompts", () => {
    const tokens = placeholdersFor({
      kind: "orientation",
      autoReview: true,
    }).map((p) => p.token);
    expect(tokens).toContain("{subject_catalog}");
    expect(tokens).toContain("{method_catalog}");
    expect(tokens).toContain("{genre_catalog}");
  });

  it("includes per-step references for sequential prompts", () => {
    const tokens = placeholdersFor({
      kind: "sequential",
      otherStepIds: ["empirical"],
    }).map((p) => p.token);
    expect(tokens).toContain("{prior_outputs}");
    expect(tokens).toContain("{step:empirical}");
  });
});
