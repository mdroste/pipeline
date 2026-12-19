import { describe, expect, it } from "vitest";
import { buildProgressStages, stepPosition } from "./progressStages";
import type { ExecutionPlanStage } from "./pipelineHelpers";
import type { RuntimeStage } from "./reviewRuntimeTypes";
import { syncWithQueue } from "./runViews";
import { queuedRun } from "../test/queuedRunFixture";

const plan: ExecutionPlanStage[] = [
  {
    id: "extracting",
    kind: "extracting",
    label: "Preparing document bundle",
    stepIds: [],
  },
  {
    id: "orienting",
    kind: "orienting",
    label: "Choosing reviewers",
    stepIds: [],
  },
  {
    id: "wave-1-parallel",
    kind: "dispatching",
    label: "Parallel agent wave",
    stepIds: ["claims", "contribution"],
    stepLabels: ["Claims & Consistency", "Contribution & Literature"],
  },
  {
    id: "wave-2-sequential",
    kind: "synthesizing",
    label: "Sequential agent wave",
    stepIds: ["auto_synthesis"],
    stepLabels: ["Synthesis"],
  },
  { id: "done", kind: "done", label: "Complete", stepIds: [] },
];

describe("buildProgressStages", () => {
  it("lists a resumed run's whole schedule when it starts at the reviewers", () => {
    // A resumed run reuses preparation and announces the reviewer wave first.
    const reviewers: RuntimeStage = {
      id: "wave-1-parallel",
      kind: "dispatching",
      label: "Parallel agent wave",
      stepIds: ["claims", "contribution"],
      stepLabels: ["Claims & Consistency", "Contribution & Literature"],
      passes: { claims: "done", contribution: "running" },
      status: "active",
    };
    const { stages } = buildProgressStages({
      state: {
        kind: "dispatching",
        passes: { claims: "done", contribution: "running" },
      },
      plan,
      stageHistory: [reviewers],
    });

    expect(
      stages.map(({ kind, status, number }) => ({ kind, status, number })),
    ).toEqual([
      { kind: "processing", status: "done", number: 1 },
      { kind: "dispatching", status: "active", number: 2 },
      { kind: "synthesizing", status: "pending", number: 3 },
      { kind: "done", status: "pending", number: null },
    ]);
    expect(stepPosition(stages, stages[1])).toEqual({ step: 2, of: 3 });
  });

  it("shows the same schedule and reviewer statuses after the window reloads", () => {
    // A reload loses the run's events; the queue entry keeps the rest.
    const view = syncWithQueue(
      undefined,
      queuedRun("rerun", "running", {
        kind: "rerun",
        stage: "dispatching",
        stageLabel: "Parallel agent wave",
        plan,
        stages: [
          {
            id: "wave-1-parallel",
            kind: "dispatching",
            label: "Parallel agent wave",
            stepIds: ["claims", "contribution", "public_finance"],
            stepLabels: [
              "Claims & Consistency",
              "Contribution & Literature",
              "Economics — Public Finance",
            ],
            passes: { claims: "done", contribution: "running" },
            status: "active",
          },
        ],
        passTimes: { claims: { start: 1, end: 2 }, contribution: { start: 1 } },
        reviewRouting: {
          primaryDomain: "Economics",
          subject: "Public finance",
          specialistIds: ["public_finance"],
          specialistLabels: ["Economics — Public Finance"],
        },
      }),
    );
    const { stages } = buildProgressStages({
      state: view.state,
      plan,
      stageHistory: view.stageHistory,
      reviewRouting: view.reviewRouting,
    });

    expect(stages.map(({ kind, status }) => ({ kind, status }))).toEqual([
      { kind: "processing", status: "done" },
      { kind: "dispatching", status: "active" },
      { kind: "synthesizing", status: "pending" },
      { kind: "done", status: "pending" },
    ]);
    expect(
      stages[1].subitems.map(({ label, status }) => [label, status]),
    ).toEqual([
      ["Claims & Consistency", "done"],
      ["Contribution & Literature", "running"],
      ["Economics — Public Finance", "pending"],
    ]);
  });
});
