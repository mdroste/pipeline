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

  it("names a step repeated beside another, and its item only when it has several", () => {
    const ids = ["defensive", "staging"];
    const labels = ["Defensive writing", "Staged writing"];
    const divided = wave(ids, labels, {
      "defensive/item_001": "Pages 1–200",
      "defensive/item_002": "Pages 201–400",
      "staging/item_001": "Pages 1–400",
    });
    expect(divided.subitems.map((item) => item.label)).toEqual([
      "Defensive writing: Pages 1–200",
      "Defensive writing: Pages 201–400",
      "Staged writing",
    ]);
  });
});

describe("Deslopify's steps", () => {
  const step = (
    id: string,
    label: string,
    bookkeeping = false,
  ): ExecutionPlanStage => ({
    id: `wave-${id}`,
    kind: bookkeeping ? "synthesizing" : "dispatching",
    label: bookkeeping ? "Sequential agent wave" : "Parallel agent wave",
    stepIds: [id],
    stepLabels: [label],
    bookkeeping,
  });
  const read = step("declaude_find_read", "Read every paragraph");
  const match = step("declaude_verdicts", "Match the verdicts", true);
  const habits = step("declaude_find_habits", "Name the habits");
  const write = step("declaude_rewrite", "Write suggestions");
  const check = step("declaude_meaning", "Check the meaning");
  const schedule = [
    plan[0],
    step("declaude_parts", "Number the paragraphs", true),
    read,
    match,
    habits,
    step("declaude_marks", "Check the habits", true),
    write,
    step("declaude_versions", "Check numbers and references", true),
    check,
    step("declaude_list", "Write the report", true),
    plan[4],
  ];
  const ran = (
    stage: ExecutionPlanStage,
    status: RuntimeStage["status"],
    passes: [item: string, status: RuntimeStage["passes"][string]][] = [],
    times: Pick<RuntimeStage, "startedAt" | "endedAt"> = {},
  ): RuntimeStage => {
    const key = (index: number) => `${stage.stepIds[0]}/item_00${index + 1}`;
    return {
      ...stage,
      kind: stage.kind as RuntimeStage["kind"],
      status,
      passes: Object.fromEntries(
        passes.map(([, state], index) => [key(index), state]),
      ),
      items: Object.fromEntries(
        passes.map(([item], index) => [key(index), item]),
      ),
      ...times,
    };
  };
  const reading = (last: RuntimeStage["passes"][string]) =>
    ran(
      read,
      last === "running" ? "active" : "done",
      [
        ["Pages 1–14", "done"],
        ["Pages 15–28", last],
        ["Test passages", "done"],
      ],
      { startedAt: 1_000, endedAt: last === "running" ? undefined : 61_000 },
    );
  const naming = (status: "active" | "done") =>
    ran(
      habits,
      status,
      [["Pages 1–6, from paragraph 1", status === "done" ? "done" : "running"]],
      { startedAt: 62_000, endedAt: status === "done" ? 90_000 : undefined },
    );
  const show = (
    stageHistory: RuntimeStage[],
    state: Parameters<typeof buildProgressStages>[0]["state"] = {
      kind: "dispatching",
      passes: {},
    },
    planned = schedule,
  ) =>
    buildProgressStages({ state, plan: planned, stageHistory }).stages.filter(
      (stage) => stage.kind !== "extracting" && stage.kind !== "done",
    );
  const rows = (stages: ReturnType<typeof show>) =>
    stages.map(({ label, status }) => [label, status]);

  it("are four, each under its own name", () => {
    expect(rows(show([], { kind: "idle" }))).toEqual([
      ["Read every paragraph", "pending"],
      ["Name the habits", "pending"],
      ["Write suggestions", "pending"],
      ["Check the meaning", "pending"],
    ]);
    const [reads, names] = show([
      reading("done"),
      ran(match, "done"),
      naming("done"),
    ]);
    expect(reads).toMatchObject({
      label: "Read every paragraph",
      status: "done",
      startedAt: 1_000,
      endedAt: 61_000,
    });
    expect(reads.subitems.map((item) => item.label)).toEqual([
      "Pages 1–14",
      "Pages 15–28",
      "Test passages",
    ]);
    expect(names).toMatchObject({
      label: "Name the habits",
      status: "done",
      startedAt: 62_000,
      endedAt: 90_000,
    });
  });

  it("finish reading before the habits are named", () => {
    const status = (history: RuntimeStage[]) =>
      show(history)
        .slice(0, 2)
        .map((row) => row.status);
    expect(status([reading("running")])).toEqual(["active", "pending"]);
    // The model-free step between the two has no row of its own.
    expect(rows(show([reading("done"), ran(match, "active")]))).toEqual([
      ["Read every paragraph", "done"],
      ["Name the habits", "pending"],
      ["Write suggestions", "pending"],
      ["Check the meaning", "pending"],
    ]);
    // A part that failed doesn't stop the rest.
    expect(
      status([reading("error"), ran(match, "done"), naming("active")]),
    ).toEqual(["failed", "active"]);
  });

  it("show a failed step between the two in a row of its own", () => {
    const stages = show([reading("done"), ran(match, "failed")], {
      kind: "error",
      message: "The document changed",
      failedAt: "synthesizing",
    });
    expect(rows(stages)).toEqual([
      ["Read every paragraph", "done"],
      ["Match the verdicts", "failed"],
      ["Name the habits", "pending"],
      ["Write suggestions", "pending"],
      ["Check the meaning", "pending"],
    ]);
  });

  it("keep their names when there is nothing to write", () => {
    const nothing = (stage: ExecutionPlanStage): RuntimeStage => ({
      ...ran(stage, "done"),
      passes: { [stage.stepIds[0]]: "skipped" },
    });
    expect(
      rows(
        show([
          reading("done"),
          ran(match, "done"),
          nothing(habits),
          nothing(write),
          nothing(check),
        ]),
      ),
    ).toEqual([
      ["Read every paragraph", "done"],
      ["Name the habits", "skipped"],
      ["Write suggestions", "skipped"],
      ["Check the meaning", "skipped"],
    ]);
  });

  it("look as they did in a copy of the 1.8.4 workflow", () => {
    const find = step("declaude_find", "Find sentences");
    const stages = show(
      [ran(find, "active", [["Pages 1–14", "running"]])],
      undefined,
      [
        find,
        step("declaude_marks", "Check what was found", true),
        step("declaude_rewrite", "Write new versions"),
        check,
      ],
    );
    expect(rows(stages)).toEqual([
      ["Find sentences", "active"],
      ["Write new versions", "pending"],
      ["Check the meaning", "pending"],
    ]);
    expect(stages[0].subitems.map((item) => item.label)).toEqual([
      "Pages 1–14",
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
