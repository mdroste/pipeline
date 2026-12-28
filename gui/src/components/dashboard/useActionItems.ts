/** Share the first page of open action items and any older items with local
 * due dates. The native open filter excludes completed and rejected tasks.
 * Retain only matching rows from subsequent pages, even when a deleted task
 * requires reading through the last cursor. */
import { useMemo } from "react";
import { projectClient } from "../../lib/projectClient";
import { useRows, type Project } from "./data";
import type { Plan } from "./plan";

function dueIds(due: Plan["due"]) {
  const ids = new Map<string, string[]>();
  for (const key of Object.keys(due)) {
    try {
      const pair: unknown = JSON.parse(key);
      if (!Array.isArray(pair) || pair.length !== 2) continue;
      const [project, task] = pair;
      if (typeof project !== "string" || typeof task !== "string") continue;
      const list = ids.get(project) ?? [];
      list.push(task);
      ids.set(project, list);
    } catch {
      // Ignore a malformed local key without hiding other dates.
    }
  }
  return ids;
}

async function openItems(id: string, due: string[], query: string) {
  const first = await projectClient.taskPage(id, null, query, "open");
  if (!first.nextCursor || !due.length) return first;
  const missing = new Set(due);
  for (const task of first.records) missing.delete(task.id);
  const records = first.records.slice();
  let page = first;
  while (missing.size && page.nextCursor) {
    page = await projectClient.taskPage(id, page.nextCursor, query, "open");
    for (const task of page.records)
      if (missing.delete(task.id)) records.push(task);
  }
  return { ...first, records };
}

export function useActionItems(
  projects: Project[],
  due: Plan["due"],
  revision: number,
  { onlyDue = false, query = "" } = {},
) {
  const byProject = useMemo(() => dueIds(due), [due]);
  const scoped = projects.filter(
    (p) => byProject.has(p.id) || (!onlyDue && p.nextTask !== null),
  );
  const wanted = (id: string) => (query ? [] : (byProject.get(id) ?? []));
  return useRows(
    (id) =>
      !query && !wanted(id).length
        ? "actions"
        : JSON.stringify(["actions", query, wanted(id)]),
    scoped.map((p) => p.id),
    revision,
    (id) => openItems(id, wanted(id), query),
  );
}
