import { describe, it, expect } from "vitest";
import { computeWaves } from "./workflowWaves";
import type { StepConfig } from "./workflowTypes";

function step(overrides: Partial<StepConfig> & { id: string }): StepConfig {
  return {
    label: overrides.id,
    prompt: "",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: [],
    context: { include: [] },
    ...overrides,
  } as StepConfig;
}

describe("computeWaves", () => {
  it("groups adjacent parallel steps and isolates sequential steps", () => {
    const waves = computeWaves([
      step({ id: "a" }),
      step({ id: "b" }),
      step({
        id: "c",
        phase: "sequential",
        context: {
          include: [
            { kind: "step", step: "a", parts: ["report"] },
            { kind: "step", step: "b", parts: ["report"] },
          ],
        },
      }),
      step({
        id: "d",
        after: ["c"],
      }),
    ]);
    expect(waves.map((w) => w.kind)).toEqual([
      "parallel",
      "sequential",
      "parallel",
    ]);
    expect(
      waves[0].kind === "parallel" && waves[0].steps.map((s) => s.id),
    ).toEqual(["a", "b"]);
  });

  it("skips disabled steps unless includeDisabled is set", () => {
    const steps = [step({ id: "a" }), step({ id: "b", enabled: false })];
    expect(computeWaves(steps)[0]).toMatchObject({ steps: [{ id: "a" }] });
    expect(computeWaves(steps, true)[0]).toMatchObject({
      steps: [{ id: "a" }, { id: "b" }],
    });
  });

  it("flags multi-agent waves", () => {
    const waves = computeWaves([
      step({ id: "a", agents: ["claude", "antigravity"] }),
    ]);
    expect(waves[0]).toMatchObject({ kind: "parallel", hasMultiAgent: true });
  });

  it("places artifact fan-out after its upstream producer", () => {
    const waves = computeWaves([
      step({ id: "source" }),
      step({
        id: "consumer",
        for_each: {
          glob: "",
          max: 20,
          artifact: { step: "source", pointer: "/findings" },
        },
      }),
    ]);

    expect(waves).toHaveLength(2);
    expect(waves[0]).toMatchObject({
      kind: "parallel",
      steps: [{ id: "source" }],
    });
    expect(waves[1]).toMatchObject({
      kind: "parallel",
      steps: [{ id: "consumer" }],
    });
  });
});
