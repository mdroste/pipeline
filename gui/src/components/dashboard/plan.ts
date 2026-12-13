/** Device-only planning metadata. Native action items retain ownership of
 * their text, revision, and completion status. No imported event is persisted. */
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
export interface Plan {
  blocks: Block[];
  due: Record<string, number>;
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
        )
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
      : "Could not read the local schedule. Repair or reset it before saving changes.",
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
    reset: stored ? undefined : () => update({ blocks: [], due: {} }, true),
  };
}
export type Planning = ReturnType<typeof usePlan>;
export function localTime(value: number) {
  const d = new Date(value);
  return new Date(value - d.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(0, 16);
}
