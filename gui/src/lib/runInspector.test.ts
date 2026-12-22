import { describe, expect, it } from "vitest";
import {
  findSelection,
  latestLines,
  passProviders,
  selectionLines,
  showsRunWorkspace,
  stepActivity,
} from "./runInspector";
import { buildProgressStages } from "./progressStages";
import type {
  LlmRequestDetails,
  LogEntry,
  TokenTotals,
} from "./reviewRuntimeTypes";
import { EMPTY_USAGE } from "./runViews";
import { queuedRun } from "../test/queuedRunFixture";

const line = (text: string, extra: Partial<LogEntry> = {}): LogEntry => ({
  line: text,
  session: null,
  label: null,
  level: "info",
  t: 0,
  ...extra,
});

const request = {
  provider: "claude",
  provider_label: "Claude",
} as LlmRequestDetails;

const totals = (input: number, output: number): TokenTotals => ({
  input,
  output,
  cached: 0,
  cacheWrite: 0,
  modelRoundTrips: 1,
  toolCalls: { text_file: 0, image: 0, web: 0, shell_or_other: 0, unknown: 0 },
});

const logs: LogEntry[] = [
  line("Extracting the PDF", { stage: "extracting" }),
  line("LLM request · Claude", {
    session: 1,
    pass: "technical/claude",
    stage: "wave-1",
    request,
  }),
  // A helper task's line has the session but lost the pass.
  line("Reading section 2", { session: 1, stage: "wave-1" }),
  line("LLM request · Codex", {
    session: 2,
    pass: "technical/codex",
    stage: "wave-1",
    request: { ...request, provider: "codex", provider_label: "Codex" },
  }),
  line("Model output updated", {
    session: 1,
    pass: "technical/claude",
    response: { text: "1. A comment", state: "streaming" },
  }),
  line("Retrying after a timeout", {
    session: 3,
    pass: "technical/claude",
    stage: "wave-1",
  }),
];

describe("selectionLines", () => {
  it("files a session's lines under its pass even when they lack the key", () => {
    expect(
      selectionLines(logs, { kind: "pass", key: "technical/claude" }).map(
        (entry) => entry.line,
      ),
    ).toEqual([
      "LLM request · Claude",
      "Reading section 2",
      "Model output updated",
      "Retrying after a timeout",
    ]);
  });

  it("files lines without a pass under the stage that was running", () => {
    expect(
      selectionLines(logs, { kind: "stage", id: "extracting" }).map(
        (entry) => entry.line,
      ),
    ).toEqual(["Extracting the PDF"]);
  });

  it("shows everything for All activity and nothing for Now", () => {
    expect(selectionLines(logs, { kind: "activity" })).toBe(logs);
    expect(selectionLines(logs, { kind: "now" })).toEqual([]);
  });
});

describe("stepActivity", () => {
  it("lists the step's calls and adds up their tokens", () => {
    const activity = stepActivity(
      logs,
      {
        total: totals(30, 6),
        bySession: { 1: totals(10, 2), 2: totals(5, 1), 3: totals(15, 3) },
      },
      { kind: "pass", key: "technical/claude" },
    );
    expect(activity.calls.map((call) => call.id)).toEqual([1, 3]);
    expect(activity.calls[0].response?.text).toBe("1. A comment");
    expect(activity.calls[0].request?.provider_label).toBe("Claude");
    expect(activity.usage).toMatchObject({ input: 25, output: 5 });
  });

  it("reports no usage when the provider sent none", () => {
    expect(
      stepActivity(logs, EMPTY_USAGE, { kind: "pass", key: "technical/codex" })
        .usage,
    ).toBeUndefined();
  });
});

describe("latestLines", () => {
  it("skips request summaries when picking a step's latest line", () => {
    const latest = latestLines(logs);
    expect(latest.byPass.get("technical/claude")).toBe(
      "Retrying after a timeout",
    );
    expect(latest.byPass.has("technical/codex")).toBe(false);
    expect(latest.byStage.get("extracting")).toBe("Extracting the PDF");
  });

  it("shows a step that is only writing its response as writing", () => {
    const codex = { ...request, provider: "codex", provider_label: "Codex" };
    const latest = latestLines([
      line("LLM request · Codex", {
        session: 4,
        pass: "validate",
        stage: "validate",
        request: codex,
      }),
      // Snapshots can lack the pass; their session still names it.
      line("Writing response…", {
        session: 4,
        stage: "validate",
        response: { text: "Checking comment 1", state: "streaming" },
      }),
    ]);
    expect(latest.byPass.get("validate")).toBe("Writing response…");
    expect(latest.byStage.get("validate")).toBe("Writing response…");
  });
});

describe("passProviders", () => {
  it("names the provider each pass called", () => {
    expect(Object.fromEntries(passProviders(logs))).toEqual({
      "technical/claude": "Claude",
      "technical/codex": "Codex",
    });
  });
});

describe("findSelection", () => {
  const { stages } = buildProgressStages({
    state: { kind: "dispatching", passes: {} },
    stageHistory: [
      {
        id: "extracting",
        kind: "extracting",
        label: "Creating document bundle",
        stepIds: [],
        stepLabels: [],
        mergeStepIds: [],
        mergeStepLabels: [],
        passes: {},
        status: "done",
      },
      {
        id: "wave-1",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["technical"],
        stepLabels: ["Technical"],
        mergeStepIds: [],
        mergeStepLabels: [],
        passes: { "technical/claude": "running" },
        status: "active",
      },
    ],
  });

  it("finds a pass row and the stage it sits in", () => {
    const found = findSelection(stages, {
      kind: "pass",
      key: "technical/claude",
    });
    // The wave's only step names the stage; its provider names the pass.
    expect(found?.stage.label).toBe("Technical");
    expect(found?.item?.label).toBe("Technical (Claude)");
  });

  it("finds a preparation row by its runtime stage", () => {
    expect(
      findSelection(stages, { kind: "stage", id: "extracting" })?.stage.label,
    ).toBe("Reading the document");
  });

  it("finds nothing for a pass the schedule no longer has", () => {
    expect(findSelection(stages, { kind: "pass", key: "gone" })).toBeNull();
  });
});

describe("showsRunWorkspace", () => {
  it("covers running and stopped reviews, not queued or finished ones", () => {
    const running = { kind: "extracting" } as const;
    expect(showsRunWorkspace(queuedRun("a", "running"), running, [])).toBe(
      true,
    );
    expect(showsRunWorkspace(queuedRun("a", "queued"), running, [])).toBe(
      false,
    );
    expect(showsRunWorkspace(queuedRun("a", "done"), running, [])).toBe(false);
    expect(showsRunWorkspace(null, running, [])).toBe(false);
    expect(
      showsRunWorkspace(
        queuedRun("a", "failed"),
        { kind: "error", message: "boom", failedAt: "extracting" },
        [],
      ),
    ).toBe(true);
  });

  it("leaves a failure known only from the queue to the plain message", () => {
    expect(
      showsRunWorkspace(
        queuedRun("a", "failed"),
        { kind: "error", message: "boom" },
        [],
      ),
    ).toBe(false);
  });
});
