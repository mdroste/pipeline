import { expect, it } from "vitest";
import { workStatus } from "./workStatus";
it.each([
  ["running", "Running", "running", "running"],
  ["paused", "Paused", "idle", "waiting"],
  ["attention", "Needs you", "attention", "attention"],
  ["retrying", "Trying again", "idle", "waiting"],
  ["interrupted", "Interrupted", "attention", "attention"],
  ["failed", "Failed", "error", "attention"],
  ["outcome_unknown", "Outcome unknown", "attention", "attention"],
  ["done", "Finished", "ok", "finished"],
  ["completed", "Finished", "ok", "finished"],
  ["degraded", "Finished", "ok", "finished"],
  ["partial", "Partial result", "attention", "attention"],
  ["exhausted", "Limit reached", "attention", "attention"],
  ["cancelled", "Stopped", "idle", "finished"],
  ["stopped", "Stopped", "idle", "finished"],
  ["removed", "Removed from queue", "idle", "finished"],
  ["cancelling", "Stopping", "running", "running"],
  ["queued", "Queued", "idle", "waiting"],
  ["draft", "Ready to start", "idle", "waiting"],
  ["skipped", "Skipped", "idle", "finished"],
  ["notStarted", "Not started", "idle", "waiting"],
])("presents %s consistently", (state, label, tone, group) => {
  expect(workStatus(state)).toEqual({ label, tone, group });
});

it("keeps one label for every kind and adds only a detail line", () => {
  for (const kind of [undefined, "task", "research", "discovery"]) {
    expect(workStatus("completed", kind).label).toBe("Finished");
    expect(workStatus("exhausted", kind).label).toBe("Limit reached");
    expect(workStatus("queued", kind).label).toBe("Queued");
  }
  expect(workStatus("completed", "research").detail).toBe(
    "Criteria assessed as met",
  );
  expect(workStatus("completed", "discovery").detail).toBeUndefined();
  expect(workStatus("awaitingSelection", "discovery")).toMatchObject({
    label: "Needs you",
    detail: "Choose which projects to continue",
  });
  expect(workStatus("awaitingInput")).toMatchObject({
    label: "Needs you",
    group: "attention",
    detail: "Waiting for your answer",
  });
  expect(workStatus("blocked", "discovery")).toMatchObject({
    label: "Stopped",
    detail: "Needs review",
  });
});

it("title-cases a state it does not know", () => {
  expect(workStatus("someNewState")).toEqual({
    label: "Some New State",
    tone: "idle",
    group: "waiting",
  });
});
