import { describe, expect, it } from "vitest";
import { canonicalReportProblem } from "./reportPresentation";
import type { PipelineReport } from "./reviewTypes";

const output = {
  step_id: "review",
  step_label: "Review",
  phase: "sequential",
  raw_text: "Report",
  skipped: false,
};
const legacy = { step_outputs: [output] } as unknown as PipelineReport;
const current = {
  step_outputs: [output],
  quality: { schema_version: 1 },
} as unknown as PipelineReport;

describe("apparent refusals", () => {
  it.each([
    "# Response\n\nI'm unable to provide the requested report.",
    "I'm sorry, but I can't help with that.",
    "**I cannot complete this review.**",
    "Unfortunately, I cannot complete the review of this paper.",
  ])("flags a historical report that opens with a refusal: %s", (text) => {
    expect(canonicalReportProblem(legacy, text)).toBe("apparent-refusal");
  });

  it.each([
    'The paper quotes a model that said "I cannot help with that request" in its first study.',
    "# Report\n\n> I cannot comply with this request.\n\nThe authors document this refusal pattern.",
    "I cannot complete the review of Appendix C because it was not supplied. The main text is sound.",
    "The references check out. However, I cannot complete the review of the supplement.",
  ])("keeps report content that quotes or narrows: %s", (text) => {
    expect(canonicalReportProblem(legacy, text)).toBeNull();
  });

  it("checks reports from runs with a quality ledger too", () => {
    expect(
      canonicalReportProblem(
        current,
        "I'm unable to provide the requested report.",
      ),
    ).toBe("apparent-refusal");
  });

  it("still checks text whose report could not be loaded", () => {
    expect(
      canonicalReportProblem(
        null,
        "I'm unable to provide the requested report.",
      ),
    ).toBe("apparent-refusal");
  });
});
