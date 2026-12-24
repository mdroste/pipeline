import { describe, expect, it } from "vitest";
import { pangramCheckOf, pangramLabels } from "./pangramLabels";
import type { PangramReport } from "./pangramReport";
import type { RunSummary } from "./reviewTypes";

const run = (
  run_id: string,
  profile_id: string,
  content_hash: string,
  created: string,
  status = "done",
) =>
  ({
    run_id,
    profile_id,
    created,
    status,
    input_identity: { selection_key: "", lineage_id: "", content_hash },
  }) as RunSummary;

describe("a Pangram Check beside a reading", () => {
  it("is the newest finished one of the same document", () => {
    const runs = [
      run("deslopify", "declaude", "paper", "2026-12-20"),
      run("old", "pangram-check", "paper", "2026-12-01"),
      run("new", "pangram-check", "paper", "2026-12-19", "degraded"),
      run("failed", "pangram-check", "paper", "2026-12-21", "failed"),
      run("other", "pangram-check", "another draft", "2026-12-22"),
    ];
    expect(pangramCheckOf(runs, "deslopify")).toBe("new");
    expect(pangramCheckOf(runs.slice(0, 1), "deslopify")).toBeUndefined();
    expect(pangramCheckOf(runs, "unknown")).toBeUndefined();
  });

  it("labels a paragraph by what most of it was labeled", () => {
    const segment = (label: PangramReport["segments"][number]["label"]) => ({
      label,
      words: 1,
    });
    const labels = pangramLabels(
      {
        segments: [segment("generated"), segment("assisted"), segment("human")],
        paragraphs: [
          {
            pieces: [
              { text: "Attendance rises  in small classes.", segment: 0 },
            ],
          },
          {
            pieces: [
              { text: "We link rosters. ", segment: 1 },
              { text: "Yes.", segment: 2 },
            ],
          },
          { pieces: [{ text: "Schools report twice.", segment: 2 }] },
        ],
      },
      [
        { number: 1, text: "Attendance rises in small classes." },
        { number: 2, text: "We link rosters. Yes." },
        { number: 3, text: "Schools report twice." },
        { number: 4, text: "Pangram never saw this one." },
      ],
    );
    expect([...labels]).toEqual([
      [1, "AI-generated"],
      [2, "AI-assisted"],
    ]);
  });
});
