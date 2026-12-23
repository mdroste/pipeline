/** The two weekly Automations Dashboard sections can set up: ranking new
 * arXiv papers for a project, and writing a review of the week. Both are
 * ordinary Automations in a conversation the researcher chooses, with a cap
 * on API spending and actions; they appear and can be changed or deleted in
 * Automations. A tile keeps only the schedule's ID. */
import { taskClient } from "../../lib/taskClient";
import type { Chain, Trigger } from "../../lib/taskTypes";

const limits = {
  maxApiCostCents: 25,
  maxActions: 8,
  deadlineHours: 24,
  actionTimeoutSecs: 1800,
};
const RANK = `These are new arXiv papers from the last week, as JSON:
{{output:search#/works}}

Rank the ones most useful for this project, at most ten. Reply with JSON only: an array of objects with "id" (the paper's id exactly as given) and "reason" (one short sentence on why it matters here). Leave out papers that do not fit.`;
const SUMMARY = `Here is what happened in my research projects over the last week, as JSON:
{{output:digest}}

Write a short weekly review in plain prose: what moved forward in each active project, what stalled, and two or three priorities for next week. Use at most 200 words. Mention only work that is listed.`;

export function rankChain(query: string): Chain {
  return {
    schemaVersion: 1,
    name: "Rank new papers: " + query.slice(0, 60),
    description:
      "Searches arXiv each week and ranks the new papers for this project.",
    steps: [
      {
        id: "search",
        label: "Search arXiv",
        kind: "paperSearch",
        query,
        days: 7,
      },
      {
        id: "rank",
        label: "Rank for this project",
        kind: "workspace",
        prompt: RANK,
      },
    ],
    limits,
  };
}
export function reviewChain(): Chain {
  return {
    schemaVersion: 1,
    name: "Weekly review",
    description:
      "Gathers the week's work across projects and writes a short review.",
    steps: [
      {
        id: "digest",
        label: "Gather the week's work",
        kind: "digest",
        days: 7,
      },
      {
        id: "summary",
        label: "Write the weekly review",
        kind: "workspace",
        prompt: SUMMARY,
      },
    ],
    limits,
  };
}
/** Weekdays count from Monday = 0. */
export const weekly = (weekday: number, hour: number): Trigger => ({
  kind: "calendar",
  timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
  hour,
  minute: 0,
  weekdays: [weekday],
});
/** Create the Automation and start its schedule; the schedule takes the
 * prepared run's ID. */
export async function setUp(chain: Chain, sessionId: string, trigger: Trigger) {
  const run = await taskClient.prepare(
    chain,
    sessionId,
    {},
    trigger,
    `dashboard-${crypto.randomUUID()}`,
    // Both only read and write a summary, so a bad week never stops the next.
    "continue",
  );
  const started = await taskClient.control(run, "start");
  return started.id;
}
/** The text a Workspace step answered with. */
export function answer(output: unknown): string {
  const value = output as { answer?: unknown; finalText?: unknown } | null;
  return typeof value?.answer === "string"
    ? value.answer
    : typeof value?.finalText === "string"
      ? value.finalText
      : "";
}
/** The ranking a reply holds: each paper's ID and reason, in order. */
export function ranking(output: unknown): { id: string; reason: string }[] {
  const text = answer(output);
  const start = text.indexOf("[");
  const end = text.lastIndexOf("]");
  if (start < 0 || end <= start) return [];
  try {
    const list: unknown = JSON.parse(text.slice(start, end + 1));
    return Array.isArray(list)
      ? list
          .filter((r) => typeof r?.id === "string")
          .map((r) => ({
            id: r.id,
            reason: typeof r.reason === "string" ? r.reason.slice(0, 300) : "",
          }))
          .slice(0, 20)
      : [];
  } catch {
    return [];
  }
}
