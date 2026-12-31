/** What the researcher can do with a run once it has ended or needs help. */
import { taskClient } from "./taskClient";
import type { Json, Receipt, Step, TaskRun } from "./taskTypes";
import { flattenSteps } from "../components/tasks/language";

/** A run of a schedule that still exists starts another run of it. Anything
 * else is prepared again from the conversation as it is now, to check and
 * start. */
export async function runAgain(run: TaskRun): Promise<TaskRun> {
  if (run.scheduleId) {
    const schedule = (await taskClient.schedules()).find(
      (item) => item.id === run.scheduleId,
    );
    if (schedule) return taskClient.runSchedule(schedule);
  }
  const inputs = Object.fromEntries(
    Object.entries(run.inputs).filter(([key]) => !key.startsWith("__")),
  ) as Record<string, Json>;
  return taskClient.prepare(
    run.chain,
    run.scope.sessionId,
    inputs,
    { kind: "now" },
    crypto.randomUUID(),
  );
}

/** A step that saves one of the paper's own files, which a retry reads again. */
const readsFile = (step?: Step) =>
  step?.kind === "snapshot" &&
  step.input.kind === "literal" &&
  !!step.input.value &&
  typeof step.input.value === "object" &&
  "path" in step.input.value;

/** Revisions that came back unchanged and need a corrected paper to go on. */
export function replyCorrections(run: TaskRun): Receipt[] {
  const steps = flattenSteps(run.chain.steps);
  return Object.values(run.progress.receipts).filter(
    (receipt) =>
      ["failed", "unknown"].includes(receipt.state) &&
      receipt.error?.startsWith("The revised artifact is unchanged.") &&
      !readsFile(steps.find((step) => step.id === receipt.stepId)),
  );
}

/** How many actions a run has used, and how many it may take, as the scheduler
 * counts them: steps that only wait are left out, and each retry past the limit
 * allows as many again. */
export function actionBudget(run: TaskRun) {
  const waits = new Set(
    flattenSteps(run.chain.steps)
      .filter((step) => ["delay", "until", "input"].includes(step.kind))
      .map((step) => step.id),
  );
  const { actions, extraActions = 0, receipts } = run.progress;
  const waited = Object.values(receipts).filter((r) => waits.has(r.stepId));
  return {
    used: Math.max(0, actions - waited.length),
    limit: run.chain.limits.maxActions + extraActions,
  };
}
