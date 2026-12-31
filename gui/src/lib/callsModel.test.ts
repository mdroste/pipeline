import { describe, expect, it } from "vitest";
import {
  acceptsAttachments,
  callsModel,
  makesOverview,
  readsAttachments,
} from "./callsModel";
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

describe("optional documents", () => {
  const primary = step({
    context: { include: [{ kind: "primary", parts: ["structure"] }] },
  });

  it("follows primary access unless a model step opts in or out", () => {
    expect(readsAttachments(primary)).toBe(true);
    expect(readsAttachments(step({}))).toBe(false);
    expect(
      readsAttachments(step({ context: { include: [{ kind: "survey" }] } })),
    ).toBe(false);
    expect(
      readsAttachments(
        step({ context: { ...primary.context, attachments: false } }),
      ),
    ).toBe(false);
    expect(
      readsAttachments(step({ context: { include: [], attachments: true } })),
    ).toBe(true);
  });

  it("requires at least one enabled model step that can read them", () => {
    const steps = [
      { ...check, context: primary.context },
      { ...primary, enabled: false },
      step({}),
    ];
    expect(acceptsAttachments({ steps })).toBe(false);
    expect(acceptsAttachments({ steps: [...steps, primary] })).toBe(true);
  });
});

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

describe("makesOverview", () => {
  const list = step({
    id: "list",
    kind: "analyzer",
    analyzer: { id: "prose_find", version: 1 },
  });
  const reader = step({
    id: "reader",
    for_each: {
      glob: "",
      max: 4,
      artifact: { step: "list", pointer: "/parts" },
    },
  });

  it("is false when no step could read the overview", () => {
    expect(makesOverview({ steps: [check] })).toBe(false);
    expect(makesOverview({ steps: [list, reader] })).toBe(false);
  });

  it("is true for a prompt, a schema, or a step that isn’t given its text", () => {
    const steps = [list, reader];
    expect(makesOverview({ steps, orientation_prompt: "Read it." })).toBe(true);
    expect(makesOverview({ steps, orientation_schema: {} })).toBe(true);
    // A blank prompt means the default overview for any other workflow.
    expect(makesOverview({ steps: [step({})] })).toBe(true);
    expect(makesOverview({ steps: [...steps, step({})] })).toBe(true);
    expect(
      makesOverview({
        steps: [
          list,
          { ...reader, context: { include: [{ kind: "survey" }] } },
        ],
      }),
    ).toBe(true);
  });
});
