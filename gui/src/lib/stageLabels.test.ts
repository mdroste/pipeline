import { describe, expect, it } from "vitest";
import { STAGE_LABELS, sharedPrefix, stageLabel } from "./stageLabels";

describe("stage labels", () => {
  it("names each stage once, whatever the executor called it", () => {
    expect(
      stageLabel("extracting", { executorLabel: "Preparing document bundle" }),
    ).toBe("Reading the document");
    expect(
      stageLabel("orienting", { executorLabel: "Choosing reviewers" }),
    ).toBe("Planning the review");
    expect(
      stageLabel("dispatching", { executorLabel: "Parallel agent wave" }),
    ).toBe("Independent reviewers");
    expect(
      stageLabel("merging", { executorLabel: "Merge parallel wave 1" }),
    ).toBe("Combining reviewers’ comments");
    expect(stageLabel("done", { executorLabel: "Complete" })).toBe(
      "Report ready",
    );
  });

  it("uses a single step's own name and a shared name for several steps", () => {
    expect(
      stageLabel("synthesizing", {
        stepLabels: ["Validate reviewer feedback"],
        executorLabel: "Sequential agent wave",
      }),
    ).toBe("Validate reviewer feedback");
    expect(
      stageLabel("synthesizing", {
        stepLabels: ["Check one", "Check two"],
        executorLabel: "Parallel comment checks",
      }),
    ).toBe(STAGE_LABELS.synthesizing);
    expect(stageLabel("synthesizing")).toBe("Checking and ranking findings");
  });

  it("names the prose editors' shared stage by what they do", () => {
    for (const steps of [
      ["declaude_edit_opening", "declaude_edit_body", "declaude_edit_back"],
      ["declaude_referee_1", "declaude_referee_2"],
    ])
      expect(
        stageLabel("dispatching", {
          stepIds: steps,
          stepLabels: ["Edit the body", "Edit exhibits and appendices"],
          executorLabel: "Parallel agent wave",
        }),
      ).toBe("Edit the prose");
  });

  it("shares a name among the steps that read for Deslopify", () => {
    const label = (id: string) =>
      stageLabel("dispatching", {
        stepIds: [id],
        stepLabels: ["Its own name"],
      });
    expect(label("declaude_find_read")).toBe("Read");
    expect(label("declaude_find_habits")).toBe("Read");
    // The one search of the 1.8.4 workflow.
    expect(label("declaude_find")).toBe("Its own name");
    expect(sharedPrefix("synthesizing", ["declaude_find_read"])).toBe(
      undefined,
    );
  });

  it("follows the input the extracting stage reads", () => {
    expect(
      stageLabel("extracting", {
        executorLabel: "Creating source-tree inventory",
      }),
    ).toBe("Reading the source files");
    expect(
      stageLabel("extracting", { executorLabel: "Preparing workflow context" }),
    ).toBe("Gathering the review inputs");
    expect(stageLabel(null)).toBe("Starting");
  });
});
