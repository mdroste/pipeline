// Report annotations are written by the report, even after it unmounts.
// Keep the last immutable value until the native write is acknowledged.
// On quit or a failed write retain the baseline along with that value so
// the normal per-finding conflict check also protects a recovered draft.
export interface DecisionBase {
  text: string;
}
interface DecisionDraft {
  value: object;
  base: DecisionBase;
}

const pending = new Map<string, DecisionDraft>();
const key = (runId: string) => `pipeline.reportDraft.${runId}`;
const listeners = new Set<(runId: string) => void>();

export function observeDecisions(listener: (runId: string) => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function publishDecisions(
  runId: string,
  value: object,
  base: DecisionBase,
) {
  pending.set(runId, { value, base });
  for (const listener of listeners) listener(runId);
}

export function reportDraft(runId: string) {
  return pending.get(runId);
}

export function retainReportDraft(runId: string) {
  const draft = pending.get(runId);
  if (!draft) return true;
  try {
    localStorage.setItem(key(runId), JSON.stringify(draft));
    return true;
  } catch {
    return false;
  }
}

export function retainReportDrafts() {
  let retained = true;
  for (const runId of pending.keys()) {
    if (!retainReportDraft(runId)) retained = false;
  }
  return retained;
}

export function recoverReportDraft(runId: string): DecisionDraft | undefined {
  let copy: string | null;
  try {
    copy = localStorage.getItem(key(runId));
  } catch {
    return;
  }
  if (!copy) return;
  const draft = JSON.parse(copy) as DecisionDraft;
  if (
    !draft?.value ||
    typeof draft.value !== "object" ||
    Array.isArray(draft.value) ||
    typeof draft.base?.text !== "string"
  )
    throw new Error("The recovered notes are not in the expected format.");
  pending.set(runId, draft);
  return draft;
}

export function forgetReportDraft(runId: string, discarded = false) {
  pending.delete(runId);
  try {
    localStorage.removeItem(key(runId));
  } catch {
    // A remaining copy will still be checked against its original baseline.
  }
  if (discarded) for (const listener of listeners) listener(runId);
}
