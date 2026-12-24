// Gathers what the catch-up reads from the project's own records: runs,
// notes, proposed edits, captured versions and finished reviews. The folder's
// file list stands in for Git when the project has no repository.

import type { CatchUpInput } from "../project-map/catchup";
import type { HistorySince, ProjectMap } from "../project-map/types";
import { changedPaths } from "../projectSelection";
import type { ProjectHome } from "../projectTypes";
import { listedRunStatus, runFinished } from "../reportPresentation";
import { time } from "./presentation";
import type { ProjectSignals } from "./types";
import { diffFiles, snapshotFiles, type Visit } from "./visits";

export function catchUpInput({
  data,
  signals,
  visit,
  map,
  history,
  sessions,
  now,
}: {
  data: ProjectHome;
  signals: ProjectSignals;
  visit: Visit;
  map: ProjectMap | null;
  history: HistorySince | null;
  sessions: { id: string; title: string; updatedAt: string }[];
  now: number;
}): CatchUpInput | null {
  if (!visit.since || !Number.isFinite(Date.parse(visit.since))) return null;
  const current = snapshotFiles(data.inventory?.body.files);
  return {
    since: visit.since,
    now,
    map,
    history,
    folder:
      visit.baseline && current ? diffFiles(visit.baseline, current) : null,
    executions: data.executions,
    sessions,
    notes: data.notes,
    // Every Edit conversation has a copy; only one that changed a file counts.
    edits: data.changes
      .filter(
        ({ body }) =>
          body.state === "accepted" ||
          (body.state !== "isolated" && changedPaths(body).length > 0),
      )
      .map((change) => ({
        capturedAt: change.body.capturedAt,
        state: change.body.state,
      })),
    versions: data.papers.flatMap((item) =>
      !item.paper.archived && item.revision
        ? [
            {
              title: item.paper.title,
              capturedAt: item.revision.capturedAt,
              revisionId: item.revision.id,
            },
          ]
        : [],
    ),
    reviews: (signals.runs ?? [])
      .filter((run) => run.status !== "running")
      .map((run) => ({
        id: run.run_id,
        title: run.title || run.input_name,
        finishedAt: time(run.created) + run.duration_secs * 1000,
        status: listedRunStatus(run.status),
        attention: !runFinished(run.status),
      }))
      .sort((a, b) => b.finishedAt - a.finishedAt),
  };
}
