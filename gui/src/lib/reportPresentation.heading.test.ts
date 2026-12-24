import { describe, expect, it } from "vitest";
import {
  readableStructuredReport,
  reportBodyForPdf,
  reportTitle,
  stripLeadingReportHeading,
} from "./reportPresentation";
import type { PipelineReport } from "./reviewTypes";

describe("stripLeadingReportHeading", () => {
  it("leaves out the title, the status line and the rule after them", () => {
    expect(
      stripLeadingReportHeading(
        "# Referee Report\n\n> **Status:** Completed. 2 quotes need checking.\n\n---\n\n## Review team\n\nText.",
      ),
    ).toBe("## Review team\n\nText.");
  });

  it("keeps a warning that follows the status line", () => {
    expect(
      stripLeadingReportHeading(
        "# Referee Report\n\n> **Status:** Partial.\n\n> **Incomplete report.** Technical failed.\n\n---\n\n## A",
      ),
    ).toBe("> **Incomplete report.** Technical failed.\n\n---\n\n## A");
  });

  it("changes nothing without a status line right after the title", () => {
    const legacy =
      "# Referee Report\n\n## Summary\n\n> **Status:** quoted later.";
    expect(stripLeadingReportHeading(legacy)).toBe(legacy);
    const untitled = "> **Status:** Completed.\n\n## A";
    expect(stripLeadingReportHeading(untitled)).toBe(untitled);
  });

  it("handles a report that is only its heading", () => {
    expect(
      stripLeadingReportHeading("# Referee Report\n\n> **Status:** Completed."),
    ).toBe("");
  });
});

describe("reportTitle", () => {
  it("takes a Deslopify report's title from its list of edits", () => {
    const report = {
      orientation: {},
      products: { edits: { brief: { title: "Class Size and Attendance" } } },
    } as unknown as PipelineReport;
    expect(reportTitle(report)).toBe("Class Size and Attendance");
  });
});

describe("reportBodyForPdf", () => {
  it("leaves out any workflow's title above the status line", () => {
    expect(
      reportBodyForPdf(
        "# Grant Proposal Review\n\n> **Status:** Completed.\n\n---\n\n## Aims",
      ),
    ).toBe("> **Status:** Completed.\n\n---\n\n## Aims");
    expect(reportBodyForPdf("# Referee Report\n\nText.")).toBe("Text.");
  });

  it("keeps a heading the report itself opens with", () => {
    expect(reportBodyForPdf("# Main result\n\nText.")).toBe(
      "# Main result\n\nText.",
    );
  });
});

describe("readableStructuredReport", () => {
  const raw = JSON.stringify(
    { criteria: [{ criterion: "Design", scopeNote: "Costs $1 & up" }] },
    null,
    2,
  );
  const report = (output: object) =>
    ({
      products: { primary_step_id: "score" },
      step_outputs: [{ step_id: "score/claude", raw_text: raw, ...output }],
    }) as unknown as PipelineReport;
  const saved = `# Review\n\n${raw}\n\n## Quality and limitations`;

  it("shows the fields of a report saved as JSON", () => {
    const text = readableStructuredReport(
      saved,
      report({ structured_json: true }),
    );
    expect(text).toContain("| Criterion | Scope note |");
    expect(text).toContain("| Design | Costs $1 & up |");
    expect(text).not.toContain('"criterion"');
    expect(text).toContain("## Quality and limitations");
  });

  it("leaves a written report as it is", () => {
    expect(readableStructuredReport(saved, report({}))).toBe(saved);
    expect(readableStructuredReport("Text.", null)).toBe("Text.");
  });
});
