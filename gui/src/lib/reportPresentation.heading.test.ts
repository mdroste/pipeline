import { describe, expect, it } from "vitest";
import { stripLeadingReportHeading } from "./reportPresentation";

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
