import { describe, expect, it } from "vitest";
import type { PipelineConfig, StepConfig } from "../../lib/workflowTypes";
import { prepareExtractionChange, withoutStepReferences } from "./editorState";

function reader(id: string, key: string): StepConfig {
  return {
    id,
    context: { include: [{ kind: "named_input", key }] },
  } as unknown as StepConfig;
}

function config(keys: string[], steps: StepConfig[]): PipelineConfig {
  return {
    steps,
    extraction: {
      method: "",
      extra_inputs: keys.map((key) => ({ key, mode: "document" })),
    },
  } as unknown as PipelineConfig;
}

const readKeys = (next: PipelineConfig) =>
  Object.fromEntries(
    next.steps.map((step) => [
      step.id,
      step.context.include.map((s) => (s.kind === "named_input" ? s.key : "")),
    ]),
  );

const slots = (keys: string[]) =>
  keys.map((key) => ({ key, mode: "document" }));

describe("renaming an extra input", () => {
  it("keeps optional document choices through input and step edits", () => {
    const step = reader("review", "guide");
    step.context.attachments = false;
    step.context.include.push({
      kind: "step",
      step: "check",
      parts: ["report"],
    });
    const { config: next } = prepareExtractionChange(
      config(["guide"], [step]),
      {
        extra_inputs: slots(["rubric"]),
      },
    );
    expect(withoutStepReferences(next.steps[0], "check").context).toEqual({
      include: [{ kind: "named_input", key: "rubric" }],
      attachments: false,
    });
  });

  it("moves the readers of the renamed input only", () => {
    const { config: next, removedSelectors } = prepareExtractionChange(
      config(
        ["letter", "rubric"],
        [reader("s1", "letter"), reader("s2", "rubric")],
      ),
      { extra_inputs: slots(["letter", "scores"]) },
    );
    expect(removedSelectors).toBe(0);
    expect(readKeys(next)).toEqual({ s1: ["letter"], s2: ["scores"] });
  });

  it("does not merge readers when the new key is another input's key", () => {
    const { config: next } = prepareExtractionChange(
      config(
        ["letter", "rubric"],
        [reader("s1", "letter"), reader("s2", "rubric")],
      ),
      { extra_inputs: slots(["letter", "letter"]) },
    );
    expect(readKeys(next).s1).toEqual(["letter"]);
    expect(readKeys(next).s2).toEqual([]);
  });

  it("leaves readers alone when two inputs shared the old key", () => {
    const { config: next } = prepareExtractionChange(
      config(["input2", "input2"], [reader("s1", "input2")]),
      { extra_inputs: slots(["input2", "rubric"]) },
    );
    expect(readKeys(next)).toEqual({ s1: ["input2"] });
  });
});
