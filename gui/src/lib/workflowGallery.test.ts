import { describe, expect, it } from "vitest";
import { cloneGalleryConfig, WORKFLOW_GALLERY } from "./workflowGallery";

describe("Paper and Code Check gallery entry", () => {
  const item = WORKFLOW_GALLERY.find(
    (entry) => entry.id === "paper-and-code-check",
  )!;
  const config = item.config;
  const step = (id: string) => config.steps.find((entry) => entry.id === id)!;

  it("lists the review with the paper and a code folder as inputs", () => {
    expect(item.name).toBe("Paper and Code Check");
    expect(item.category).toBe("Research");
    expect(item.inputs).toBe("Paper (PDF, Word, or LaTeX) and the code folder");
    expect(config.extraction.input_mode).toBe("document");
    expect(config.extraction.extra_inputs).toEqual([
      { key: "code", label: "Code folder", mode: "folder", required: true },
    ]);
    // The shared file is a workflow document; the entry keeps only settings.
    expect(config).not.toHaveProperty("type");
    expect(config).not.toHaveProperty("schema_version");
    expect(config).not.toHaveProperty("name");
  });

  it("maps, links, compares each table and figure, checks, and reports", () => {
    expect(config.steps.map((entry) => entry.id)).toEqual([
      "map",
      "orient",
      "plan",
      "compare",
      "combine",
      "check",
      "report",
    ]);
    expect(config.outputs).toEqual({
      primary_step: "report",
      findings_step: "check",
    });
    for (const [id, analyzer] of [
      ["map", "paper_code_map"],
      ["plan", "paper_code_plan"],
      ["report", "paper_code_report"],
    ]) {
      expect(step(id).kind).toBe("analyzer");
      expect(step(id).analyzer).toEqual({ id: analyzer, version: 1 });
      expect(step(id).prompt).toBe("");
    }
    expect(step("orient").run_if).toEqual({
      kind: "output_matches",
      step: "map",
      pattern: '"orientation_needed":\\s*true',
    });
    expect(step("compare").phase).toBe("parallel");
    expect(step("compare").for_each).toEqual({
      glob: "",
      max: 20,
      artifact: { step: "plan", pointer: "/items" },
    });
    expect(step("check").output_schema).toMatchObject({
      "x-pipeline-schema": "findings-v2-validation",
      "x-pipeline-preserve-findings-from": "combine",
    });
  });

  it("fills each model step's prompt from the shared prompt files", () => {
    expect(step("orient").prompt).toContain("{step:map#/orientation}");
    expect(step("compare").prompt).toContain("{item}");
    expect(step("combine").prompt).toContain("{step:compare}");
    expect(step("check").prompt).toContain("{step:combine}");
    expect(config.parallel_context_template).toContain("{step_prompt}");
    for (const id of ["orient", "compare", "combine", "check"]) {
      expect(step(id).kind ?? "model").toBe("model");
      expect(
        step(id).context.include.some(
          (selector) =>
            selector.kind === "named_input" && selector.key === "code",
        ),
      ).toBe(true);
    }
  });

  it("installs a copy, not the shared entry", () => {
    const copy = cloneGalleryConfig(item);
    copy.steps[0].label = "Changed";
    expect(step("map").label).toBe("Map Paper and Code");
  });
});
