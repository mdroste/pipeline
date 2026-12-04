import { expect, it } from "vitest";
import { workStatus } from "./workStatus";
it.each([
  ["running", "Running", "running", "running"],
  ["paused", "Paused", "idle", "waiting"],
  ["attention", "Needs attention", "attention", "attention"],
  ["interrupted", "Interrupted", "attention", "attention"],
  ["failed", "Failed", "error", "attention"],
  ["done", "Finished", "ok", "finished"],
  ["degraded", "Finished", "ok", "finished"],
])("presents %s consistently", (state, label, tone, group) => {
  expect(workStatus(state)).toEqual({ label, tone, group });
});
