/** Device-only planning metadata. Native action items retain ownership of
 * their text, revision, and completion status. No imported event is persisted.
 * Deadlines are the researcher's own dates, such as a grant or a referee
 * report; a plan saved before deadlines existed simply has none. Every
 * update spreads the plan it read, so no field is dropped. */
import { useState } from "react";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface Block {
  id: string;
  projectId: string;
  title: string;
  start: number;
  end: number;
  taskId?: string;
}
export const deadlineKinds = {
  grant: "Grant",
  submission: "Submission",
  referee: "Referee report",
  teaching: "Teaching",
  other: "Other",
} as const;
export type DeadlineKind = keyof typeof deadlineKinds;
export interface Deadline {
  id: string;
  /** A project ID, or "all" for a date that belongs to no project. */
  projectId: string;
  title: string;
  at: number;
  kind: DeadlineKind;
}
export interface Plan {
  blocks: Block[];
  due: Record<string, number>;
  deadlines?: Deadline[];
}
export const taskKey = (projectId: string, id: string) =>
  JSON.stringify([projectId, id]);
export function usePlan(storageKey: string) {
  const key = storageKey + ".plan";
  const [stored, setPlan] = useState<Plan | null>(() => {
    try {
      const p: Plan = JSON.parse(
        localStorage.getItem(key) ?? '{"blocks":[],"due":{}}',
      );
      const validTime = (value: number) =>
        Number.isFinite(value) && Number.isFinite(new Date(value).getTime());
      if (
        !Array.isArray(p.blocks) ||
        !p.due ||
        typeof p.due !== "object" ||
        Array.isArray(p.due) ||
        !Object.values(p.due).every(validTime) ||
        p.blocks.some(
          (b) =>
            !validTime(b.start) ||
            !validTime(b.end) ||
            b.end <= b.start ||
            typeof b.id !== "string" ||
            typeof b.title !== "string" ||
            typeof b.projectId !== "string",
        ) ||
        (p.deadlines !== undefined &&
          (!Array.isArray(p.deadlines) ||
            p.deadlines.some(
              (d) =>
                !validTime(d.at) ||
                typeof d.id !== "string" ||
                typeof d.title !== "string" ||
                typeof d.projectId !== "string" ||
                !Object.prototype.hasOwnProperty.call(deadlineKinds, d.kind),
            )))
      )
        return null;
      return p;
    } catch {
      return null;
    }
  });
  const [error, setError] = useState(
    stored
      ? ""
      : "Couldn't read the local schedule. Repair or reset it before saving changes.",
  );
  const plan = stored ?? { blocks: [], due: {} };

  function update(next: Plan, reset = false) {
    if (!stored && !reset) return false;
    try {
      localStorage.setItem(key, JSON.stringify(next));
      setPlan(next);
      setError("");
      return true;
    } catch (e) {
      setError(workbenchErrorMessage(e));
      return false;
    }
  }
  return {
    plan,
    update,
    error,
    reset: stored
      ? undefined
      : () => update({ blocks: [], due: {}, deadlines: [] }, true),
  };
}
export type Planning = ReturnType<typeof usePlan>;
export function localTime(value: number) {
  const d = new Date(value);
  return new Date(value - d.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(0, 16);
}
