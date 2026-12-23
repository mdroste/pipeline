import { describe, expect, it } from "vitest";
import { callsModel } from "./callsModel";
import type { StepConfig } from "./workflowTypes";

const step = (patch: Partial<StepConfig>): StepConfig => ({
  id: "step",
  label: "Step",
  prompt: "",
  enabled: true,
  phase: "sequential",
  tools: [],
  agents: [],
  context: { include: [] },
  ...patch,
});
const check = step({ id: "check", kind: "analyzer" });

describe("callsModel", () => {
  it("is false only when every enabled step is a Pipeline check", () => {
    expect(callsModel({ steps: [check] })).toBe(false);
    expect(callsModel({ steps: [check, step({ enabled: false })] })).toBe(
      false,
    );
    expect(callsModel({ steps: [check, step({})] })).toBe(true);
    expect(callsModel({ steps: [] })).toBe(true);
  });

  it("is true for a check that uses the document overview", () => {
    expect(
      callsModel({
        steps: [
          { ...check, run_if: { kind: "survey_path", pointer: "/paper" } },
        ],
      }),
    ).toBe(true);
    expect(
      callsModel({
        steps: [{ ...check, context: { include: [{ kind: "survey" }] } }],
      }),
    ).toBe(true);
  });
});
