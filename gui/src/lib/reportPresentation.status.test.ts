import { describe, expect, it } from "vitest";
import {
  listedRunStatus,
  reportStatusDisplay,
  reportStatusSentence,
  runStatusLabel,
} from "./reportPresentation";
import type { ReportQuality } from "./reviewTypes";

const quality = (overrides: Partial<ReportQuality>) =>
  ({
    extraction_notes: [],
    partially_verified_evidence: 0,
    unverified_evidence: 0,
    manual_review_items: 0,
    ...overrides,
  }) as ReportQuality;

describe("reportStatusDisplay", () => {
  it("does not call a report limited because of one comment’s quotation", () => {
    expect(
      reportStatusDisplay(
        "degraded",
        quality({ partially_verified_evidence: 1, unverified_evidence: 1 }),
      ),
    ).toEqual({
      label: "Finished",
      heading: "Finished",
      tone: "good",
      notes: ["2 quotes need checking"],
    });
  });

  it("says nothing extra after a retry that succeeded", () => {
    const display = reportStatusDisplay("degraded", quality({}));
    expect(display.heading).toBe("Finished");
    expect(display.notes).toEqual([]);
  });

  it("ignores withheld image text, as the stored status does", () => {
    const display = reportStatusDisplay(
      "degraded",
      quality({
        extraction_notes: [
          "Image text withheld as unverified: 1 image region(s).",
        ],
        unverified_evidence: 1,
        manual_review_items: 1,
      }),
    );
    expect(display.heading).toBe("Finished");
    expect(display.notes).toEqual([
      "1 quote needs checking",
      "1 finding needs manual review",
    ]);
  });

  it("does not call a LaTeX review limited for naming its main file", () => {
    for (const note of [
      "Main TeX file: main.tex",
      "Main TeX file: paper.tex (also found: slides.tex)",
      "Blank pages with nothing to read: 2, 14.",
    ])
      expect(
        reportStatusDisplay("degraded", quality({ extraction_notes: [note] })),
      ).toEqual({
        label: "Finished",
        heading: "Finished",
        tone: "good",
        notes: [],
      });
  });

  it("announces a limitation when a step left files unread", () => {
    expect(
      reportStatusDisplay(
        "degraded",
        quality({
          coverage_notes: ["Step 'Review' ran on 20 of 35 matching files."],
        }),
      ),
    ).toEqual({
      label: "Finished with limitations",
      heading: "Finished with limitations",
      tone: "caution",
      notes: ["Some files or items were not read"],
    });
  });

  it("announces a limitation when the document may not have been read fully", () => {
    expect(
      reportStatusDisplay(
        "degraded",
        quality({
          extraction_notes: ["Page 45: recovered incomplete layout."],
          unverified_evidence: 1,
        }),
      ),
    ).toEqual({
      label: "Finished with limitations",
      heading: "Finished with limitations",
      tone: "caution",
      notes: [
        "Part of the document may be incomplete",
        "1 quote needs checking",
      ],
    });
  });

  it("assumes a limitation when the quality record is missing", () => {
    const display = reportStatusDisplay("degraded");
    expect(display.heading).toBe("Finished with limitations");
    expect(display.notes).toEqual([]);
  });

  it("keeps the other statuses", () => {
    expect(reportStatusDisplay("done").heading).toBe("Finished");
    expect(reportStatusDisplay("partial")).toMatchObject({
      heading: "Partial result",
      tone: "caution",
    });
    expect(reportStatusDisplay("cancelled").tone).toBe("stopped");
    expect(reportStatusDisplay("failed").tone).toBe("bad");
  });

  it("uses the word Review history shows for the same review", () => {
    for (const status of [
      "done",
      "partial",
      "interrupted",
      "failed",
      "cancelled",
    ])
      expect(reportStatusDisplay(status).heading).toBe(runStatusLabel(status));
    expect(reportStatusDisplay("interrupted")).toMatchObject({
      label: "Interrupted",
      heading: "Interrupted",
      tone: "bad",
    });
    expect(reportStatusDisplay("failed")).toMatchObject({
      label: "Failed",
      heading: "Failed",
    });
    expect(reportStatusDisplay("cancelled").heading).toBe("Stopped");
  });
});

describe("reportStatusSentence", () => {
  const sentence = (status: string, quality?: ReportQuality) =>
    reportStatusSentence(status, reportStatusDisplay(status, quality));

  it("states the status as a sentence", () => {
    expect(sentence("interrupted")).toBe(
      "The review was interrupted before it finished.",
    );
    expect(sentence("failed")).toBe("The review failed.");
    expect(sentence("partial")).toBe("This report is incomplete.");
    expect(sentence("cancelled")).toBe("The review was stopped.");
    expect(sentence("degraded")).toBe("The review finished with limitations.");
    expect(sentence("degraded", quality({}))).toBe("The review finished.");
  });

  it("still writes a sentence for a status it does not know", () => {
    expect(sentence("queued")).toBe("Queued report.");
  });
});

it("lists a degraded run as done", () => {
  expect(listedRunStatus("degraded")).toBe("done");
  expect(listedRunStatus("partial")).toBe("partial");
});
