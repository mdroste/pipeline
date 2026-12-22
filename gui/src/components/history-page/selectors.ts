import { listedRunStatus } from "../../lib/reportPresentation";
import { workStatus } from "../../lib/workStatus";
import type { Project } from "../../lib/reviewCollectionTypes";
import type { RunSummary } from "../../lib/reviewTypes";

/** The status filters above the list. Each groups states with the shared
 *  workStatus vocabulary, so a partial or failed review needs attention. */
export type HistoryStatusTab =
  "all" | "running" | "attention" | "finished" | "stopped";

export const HISTORY_STATUS_TABS: { value: HistoryStatusTab; label: string }[] =
  [
    { value: "all", label: "All" },
    { value: "running", label: "Running" },
    { value: "attention", label: "Needs attention" },
    { value: "finished", label: "Finished" },
    { value: "stopped", label: "Stopped" },
  ];

/** The status filter that lists a run. */
export function historyStatusTab(
  status: string,
): Exclude<HistoryStatusTab, "all"> {
  const state = listedRunStatus(status);
  if (/^(cancel+ed|stopped)$/.test(state)) return "stopped";
  const { group } = workStatus(state);
  if (group === "attention") return "attention";
  if (group === "finished") return "finished";
  return "running";
}

/** The list's filters. "all" means no filter on that field. */
export interface HistoryFilters {
  query: string;
  status: HistoryStatusTab;
  provider: string;
  design: string;
  collection: string;
  date: string;
}

export const NO_HISTORY_FILTERS: HistoryFilters = {
  query: "",
  status: "all",
  provider: "all",
  design: "all",
  collection: "all",
  date: "all",
};

/** The workflow a run used, by name; an older run may have only its id. */
export const runDesign = (run: RunSummary) =>
  run.profile_name || run.profile_id;

export function selectHistoryRuns({
  runs,
  filters,
  projects,
  sortOrder,
}: {
  runs: RunSummary[];
  filters: HistoryFilters;
  projects: Project[];
  sortOrder: string;
}) {
  const needle = filters.query.trim().toLowerCase();
  const matching = runs.filter((run) => {
    if (
      filters.status !== "all" &&
      historyStatusTab(run.status) !== filters.status
    )
      return false;
    if (filters.provider !== "all" && run.provider !== filters.provider)
      return false;
    if (filters.design !== "all" && runDesign(run) !== filters.design)
      return false;
    if (filters.collection !== "all") {
      const project = projects.find(
        (candidate) => candidate.id === filters.collection,
      );
      if (!project?.run_ids.includes(run.run_id)) return false;
    }
    if (filters.date !== "all") {
      const age = Date.now() - Date.parse(run.created);
      if (
        !Number.isFinite(age) ||
        age > Number(filters.date) * 24 * 60 * 60 * 1000
      )
        return false;
    }
    return (
      !needle ||
      [run.title, run.input_name, run.profile_name, run.provider, ...run.tags]
        .join(" ")
        .toLowerCase()
        .includes(needle)
    );
  });
  return matching.sort((left, right) => {
    if (sortOrder === "oldest")
      return Date.parse(left.created) - Date.parse(right.created);
    if (sortOrder === "name")
      return (left.title || left.input_name).localeCompare(
        right.title || right.input_name,
      );
    return Date.parse(right.created) - Date.parse(left.created);
  });
}

/** How many runs each status filter would show with the other filters. */
export function historyStatusCounts(
  runs: RunSummary[],
): Record<HistoryStatusTab, number> {
  const counts: Record<HistoryStatusTab, number> = {
    all: runs.length,
    running: 0,
    attention: 0,
    finished: 0,
    stopped: 0,
  };
  for (const run of runs) counts[historyStatusTab(run.status)] += 1;
  return counts;
}
