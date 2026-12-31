import { describe, expect, it } from "vitest";
import {
  applyPass,
  applyStage,
  applyUsage,
  emptyRunView,
  syncWithQueue,
  limitRunLogs,
} from "./runViews";
import type { RuntimeStage } from "./reviewRuntimeTypes";
import { queuedRun } from "../test/queuedRunFixture";

it("bounds preview text across a batch, giving the open report and live calls priority", () => {
  const views = Object.fromEntries(
    Array.from({ length: 25 }, (_, i) => [
      String(i),
      {
        ...emptyRunView(),
        terminal: i !== 2,
        logs: [
          {
            line: "",
            t: i,
            level: "info",
            label: null,
            session: i,
            response: { text: "x".repeat(100), state: "complete" as const },
          },
        ],
      },
    ]),
  );
  const limited = limitRunLogs(views, "0", 600);
  expect(
    Object.keys(limited).filter((key) => limited[key].logs.length),
  ).toEqual(["0", "2", "24"]);
  expect(views["1"].logs.length).toBe(1);
  const entryLimited = limitRunLogs(views, "0", Infinity, 2);
  expect(
    Object.keys(entryLimited).filter((key) => entryLimited[key].logs.length),
  ).toEqual(["0", "2"]);
});

describe("syncWithQueue", () => {
  it("places a failure seen only through the queue at its last stage", () => {
    const view = syncWithQueue(
      undefined,
      queuedRun("draft", "failed", { stage: "dispatching", error: "boom" }),
    );
    expect(view.state).toEqual({
      kind: "error",
      message: "boom",
      failedAt: "dispatching",
    });
    expect(view.terminal).toBe(true);

    const unknown = syncWithQueue(undefined, queuedRun("x", "failed"));
    expect(unknown.state).toEqual({
      kind: "error",
      message: "The review failed.",
      failedAt: undefined,
    });
  });

  it("marks a stop as cancelled and a failure as not", () => {
    const stopped = syncWithQueue(
      undefined,
      queuedRun("draft", "cancelled", { stage: "synthesizing", startedAt: 1 }),
    );
    expect(stopped.state).toMatchObject({ kind: "error", cancelled: true });
    const failed = syncWithQueue(
      undefined,
      queuedRun("draft", "failed", {
        error: "Provider task was cancelled unexpectedly: join error",
      }),
    );
    expect(failed.state).not.toHaveProperty("cancelled");
  });

  it("starts the clock from the queue when a run begins without events", () => {
    const view = syncWithQueue(
      emptyRunView(),
      queuedRun("draft", "running", { startedAt: 42 }),
    );
    expect(view.state).toEqual({ kind: "extracting" });
    expect(view.runStartedAt).toBe(42);
  });

  it("restores a reloaded run’s stages and reviewers, then follows its events", () => {
    const reviewRouting = {
      primaryDomain: "Economics",
      subject: "Public finance",
      specialistIds: ["public_finance"],
      specialistLabels: ["Economics — Public Finance"],
    };
    const stages: RuntimeStage[] = [
      {
        id: "wave-1-parallel",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["claims", "challenge"],
        passes: { claims: "done", challenge: "running" },
        status: "active",
      },
    ];
    const passTimes = {
      claims: { start: 10, end: 20 },
      challenge: { start: 12 },
    };
    const restored = syncWithQueue(
      undefined,
      queuedRun("draft", "running", {
        stage: "dispatching",
        stageLabel: "Parallel agent wave",
        stages,
        passTimes,
        reviewRouting,
      }),
    );
    expect(restored.reviewRouting).toEqual(reviewRouting);
    expect(restored.stageHistory).toEqual(stages);
    expect(restored.passTimes).toEqual(passTimes);

    const finished = applyPass(
      restored,
      { name: "challenge", status: "done" },
      30,
    );
    expect(finished.passTimes.challenge).toEqual({ start: 12, end: 30 });
    const next = applyStage(finished, {
      stage: "synthesizing",
      id: "wave-2-sequential",
      label: "Sequential agent wave",
      stepIds: ["auto_synthesis"],
    });
    expect(
      next.stageHistory.map(({ id, status, passes }) => [id, status, passes]),
    ).toEqual([
      ["wave-1-parallel", "done", { claims: "done", challenge: "done" }],
      ["wave-2-sequential", "active", {}],
    ]);

    const failed = syncWithQueue(
      undefined,
      queuedRun("draft", "failed", {
        stage: "dispatching",
        stages,
        error: "boom",
      }),
    );
    expect(failed.stageHistory).toMatchObject([
      { id: "wave-1-parallel", status: "failed" },
    ]);
  });
});

describe("tokens used so far", () => {
  const used = (view: ReturnType<typeof emptyRunView>) => [
    view.usage.total.input,
    view.usage.total.output,
  ];
  const call = { session: 4, input_tokens: 500, output_tokens: 20 };
  const usage = { input_tokens: 12_000, output_tokens: 900 };

  it("go on from the queue's count after a window reload", () => {
    const restored = syncWithQueue(
      undefined,
      queuedRun("draft", "running", { stage: "dispatching", usage }),
    );
    expect(used(restored)).toEqual([12_000, 900]);
    expect(used(applyUsage(restored, call))).toEqual([12_500, 920]);
    // A run that stopped before the reload keeps its count too.
    const stopped = syncWithQueue(
      undefined,
      queuedRun("draft", "cancelled", { startedAt: 1, usage }),
    );
    expect(used(stopped)).toEqual([12_000, 900]);
  });

  it("are not counted twice in a window that was open throughout", () => {
    let view = applyUsage(emptyRunView(), { session: 1, ...usage });
    view = syncWithQueue(
      view,
      queuedRun("draft", "running", { stage: "dispatching", usage }),
    );
    expect(used(view)).toEqual([12_000, 900]);
    expect(view.usage.bySession[1].input).toBe(12_000);
  });
});

describe("applyPass", () => {
  it("keeps what each run of a repeated step works on", () => {
    const started = applyStage(
      emptyRunView(),
      {
        stage: "dispatching",
        id: "wave-1-parallel",
        label: "Parallel agent wave",
        stepIds: ["find"],
      },
      1,
    );
    const name = "find/item_001";
    const waiting = applyPass(
      started,
      { name, status: "pending", item: "Pages 1–6" },
      2,
    );
    const running = applyPass(waiting, { name, status: "running" }, 3);
    expect(running.stageHistory[0]).toMatchObject({
      passes: { [name]: "running" },
      items: { [name]: "Pages 1–6" },
    });
  });
});
