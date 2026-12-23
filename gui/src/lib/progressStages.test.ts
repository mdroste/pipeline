import { describe, expect, it } from "vitest";
import { buildProgressStages, numberedStages } from "./progressStages";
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

describe("a step repeated over parts of the work", () => {
  const wave = (
    stepIds: string[],
    stepLabels: string[],
    items: Record<string, string>,
  ) => {
    const stage: ExecutionPlanStage = {
      id: "wave-1-parallel",
      kind: "dispatching",
      label: "Parallel agent wave",
      stepIds,
      stepLabels,
    };
    const passes = Object.fromEntries(
      Object.keys(items).map((key) => [key, "running" as const]),
    );
    return buildProgressStages({
      state: { kind: "dispatching", passes },
      plan: [stage],
      stageHistory: [
        { ...stage, kind: "dispatching", passes, items, status: "active" },
      ],
    }).stages[0];
  };

  it("takes the step's name and lists what each run works on", () => {
    const stage = wave(["rewrite"], ["Write new versions"], {
      "rewrite/item_001": "Sentences 1–12",
      "rewrite/item_002": "Sentences 13–24",
    });
    expect(stage.label).toBe("Write new versions");
    expect(stage.subitems.map((item) => item.label)).toEqual([
      "Sentences 1–12",
      "Sentences 13–24",
    ]);
  });

  it("names Deslopify's searches, with pages only when there are several parts", () => {
    const ids = ["declaude_find_defensive", "declaude_find_staging"];
    const labels = ["Defensive writing", "Staged writing"];
    const whole = wave(ids, labels, {
      "declaude_find_defensive/item_001": "Pages 1–87",
      "declaude_find_staging/item_001": "Pages 1–87",
    });
    expect(whole.label).toBe("Find sentences");
    expect(whole.subitems.map((item) => item.label)).toEqual(labels);
    const divided = wave(ids, labels, {
      "declaude_find_defensive/item_001": "Pages 1–200",
      "declaude_find_defensive/item_002": "Pages 201–400",
    });
    expect(divided.subitems.map((item) => item.label)).toEqual([
      "Defensive writing: Pages 1–200",
      "Defensive writing: Pages 201–400",
      "Staged writing",
    ]);
  });
});

describe("bookkeeping steps", () => {
  const tidy: ExecutionPlanStage = {
    id: "wave-1-sequential",
    kind: "synthesizing",
    label: "Sequential agent wave",
    stepIds: ["marks"],
    stepLabels: ["Join the marks"],
    bookkeeping: true,
  };
  const labels = (status: RuntimeStage["status"]) =>
    buildProgressStages({
      state:
        status === "failed"
          ? { kind: "error", message: "No text", failedAt: "synthesizing" }
          : { kind: "synthesizing", passes: {} },
      plan: [plan[0], tidy, plan[3]],
      stageHistory: [{ ...tidy, kind: "synthesizing", passes: {}, status }],
    }).stages.map((stage) => stage.label);

  it("are left out unless they fail", () => {
    expect(labels("done")).not.toContain("Join the marks");
    expect(labels("active")).not.toContain("Join the marks");
    expect(labels("failed")).toContain("Join the marks");
  });
});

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

    expect(stages.map(({ kind, status }) => [kind, status])).toEqual([
      ["extracting", "done"],
      ["orienting", "done"],
      ["dispatching", "active"],
      ["synthesizing", "pending"],
      ["done", "pending"],
    ]);
    // Preview folds preparation into the first numbered step.
    expect(
      numberedStages(stages).map(({ kind, status, number }) => ({
        kind,
        status,
        number,
      })),
    ).toEqual([
      { kind: "processing", status: "done", number: 1 },
      { kind: "dispatching", status: "active", number: 2 },
      { kind: "synthesizing", status: "pending", number: 3 },
      { kind: "done", status: "pending", number: null },
    ]);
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
      { kind: "extracting", status: "done" },
      { kind: "orienting", status: "done" },
      { kind: "dispatching", status: "active" },
      { kind: "synthesizing", status: "pending" },
      { kind: "done", status: "pending" },
    ]);
    expect(
      stages[2].subitems.map(({ label, status }) => [label, status]),
    ).toEqual([
      ["Claims & Consistency", "done"],
      ["Contribution & Literature", "running"],
      ["Economics — Public Finance", "pending"],
    ]);
  });

  it("keeps the workflow's order and leaves out optional steps that were skipped", () => {
    const stage = (passes: RuntimeStage["passes"]): RuntimeStage => ({
      id: "wave-1-parallel",
      kind: "dispatching",
      label: "Parallel agent wave",
      stepIds: ["first", "second", "third"],
      stepLabels: ["First", "Second", "Third"],
      passes,
      status: "active",
    });
    const rows = (passes: RuntimeStage["passes"]) => {
      const { stages } = buildProgressStages({
        state: { kind: "dispatching", passes },
        stageHistory: [stage(passes)],
      });
      return [stages[0].label, stages[0].subitems.map((item) => item.label)];
    };
    expect(rows({ third: "running", second: "skipped" })).toEqual([
      "Independent reviewers",
      ["First", "Third"],
    ]);
    // One step left takes the stage's row, under its own name.
    expect(
      rows({ second: "skipped", third: "skipped", first: "running" }),
    ).toEqual(["First", ["First"]]);
  });
});
