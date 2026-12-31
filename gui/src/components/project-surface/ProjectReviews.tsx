// One project revision list, including the view beside the manuscript. The
// Reviews page supplies New review beside the filters. The Editor owns
// its own toolbar.
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { useId, useState, type ReactNode } from "react";
import type { RunSummary } from "../../lib/reviewTypes";
import { router } from "../../lib/router";
import { useOpenHistoryRun } from "../../hooks/app/historyRunOpener";
import { reviewDocumentId } from "../../lib/project-overview/projectPaths";
import useRevisionList from "../../hooks/useRevisionList";
import RevisionList, { RevisionNotice } from "./RevisionList";
import EmptyState from "../../ui/EmptyState";
import Spinner from "../../ui/Spinner";
import Select from "../../ui/Select";
import { muted } from "../../ui/classes";
import { listedRunStatus } from "../../lib/reportPresentation";
import { workStatus } from "../../lib/workStatus";
import { dateTimeLabel, relativeTime } from "../../lib/time";

/** A review's status as plain text. Only a review that needs a look, such as
 * a stopped or failed one, takes a color; a finished review stays quiet. */
function ReviewStatus({ status }: { status: string }) {
  const { label, tone } = workStatus(listedRunStatus(status));
  const color =
    tone === "error"
      ? "text-danger"
      : tone === "attention"
        ? "text-warning"
        : "text-ink-muted";
  return <span className={`text-ui-meta ${color}`}>{label}</span>;
}

import RunMenuItems from "../RunMenuItems";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";

/** What New review does: send a project document for review when there
 * is one, or open the Reviews page to choose what to review. */
export const reviewStarter = (
  documents: PaperWithRevision[],
  onSendForReview?: () => void,
) =>
  documents.some(({ paper, revision }) => revision && !paper.archived) &&
  onSendForReview
    ? onSendForReview
    : () => void router.navigate({ page: "main" });

export default function ProjectReviews({
  workspaceId,
  workspaceName,
  workspaceRoot,
  onChanged,
  onSelectingChange,
  startReview,
  active,
  documents = [],
}: {
  documents?: PaperWithRevision[];
  workspaceId?: string;
  /** Names the revision list shared by folder reviews. */
  workspaceName?: string;
  workspaceRoot: string | null;
  /** Findings are counted on the Overview too. */
  onChanged?: () => void;
  /** Give the batch action priority while choosing revisions. */
  onSelectingChange?: (selecting: boolean) => void;
  startReview?: ReactNode;
  /** False while kept hidden beside the Editor; reloads when shown again. */
  active?: boolean;
}) {
  const [documentFilter, setDocumentFilter] = useState("");
  const pastReviews = useId();
  const list = useRevisionList({
    workspaceId,
    projectName: workspaceName,
    root: workspaceRoot,
    onChanged,
    active,
  });
  const openRun = useOpenHistoryRun();
  const runMenu = useContextMenu<RunSummary>();
  if (!list.data)
    return (
      <div className="flex flex-wrap items-center justify-between gap-2">
        {list.error ? (
          <RevisionNotice list={list} />
        ) : (
          <Spinner label="Loading reviews…" />
        )}
        {startReview}
      </div>
    );
  const { runs, links } = list.data;
  const projectRuns = runs.filter(
    (run) => !documentFilter || reviewDocumentId(run, links) === documentFilter,
  );
  const hasFindings = list.items.some(
    (item) => !documentFilter || item.paperId === documentFilter,
  );
  const chooseDocument = documents.length > 1;
  return (
    <div className="mx-auto w-full max-w-4xl space-y-8">
      {chooseDocument && (
        <div className="flex flex-wrap items-center gap-2 text-ui-label">
          <span>Document</span>
          <Select
            label="Filter reviews by document"
            className="min-w-0 flex-[1_1_10rem]"
            value={documentFilter}
            onChange={setDocumentFilter}
            options={[
              { value: "", label: "All documents" },
              ...documents.map(({ paper }) => ({
                value: paper.id,
                label: paper.title,
              })),
            ]}
          />
          {startReview}
        </div>
      )}
      <RevisionNotice list={list} />
      {list.data.loading && !list.error && (
        <Spinner inline label="Loading findings…" />
      )}
      {hasFindings && (
        <RevisionList
          key={documentFilter}
          list={list}
          documentId={documentFilter}
          onSelectingChange={onSelectingChange}
          startReview={!chooseDocument && startReview}
        />
      )}
      <section aria-labelledby={pastReviews}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 id={pastReviews} className="text-ui-body font-semibold">
            Past reviews
          </h3>
          {!chooseDocument && !hasFindings && startReview}
        </div>
        {projectRuns.length === 0 ? (
          <EmptyState title="No reviews of this project’s documents yet." />
        ) : (
          <div className="mt-2">
            <ul className="project-review-rows">
              {projectRuns.map((run) => (
                <li key={run.run_id}>
                  <button
                    type="button"
                    onClick={() => openRun(run.run_id, null)}
                    onContextMenu={runMenu.onContextMenu(run)}
                    className="project-review-row"
                  >
                    <span className="truncate font-medium">
                      {run.title || run.input_name}
                    </span>
                    <span className={`${muted} truncate`}>
                      {run.profile_name}
                    </span>
                    <time
                      dateTime={run.created}
                      title={dateTimeLabel(run.created)}
                      className={muted}
                    >
                      {relativeTime(run.created)}
                    </time>
                    <ReviewStatus status={run.status} />
                  </button>
                </li>
              ))}
            </ul>
            <ContextMenu
              menu={runMenu}
              label={`Actions for ${runMenu.target?.title || runMenu.target?.input_name || "review"}`}
            >
              {runMenu.target && (
                <RunMenuItems
                  actions={{
                    open: () => openRun(runMenu.target!.run_id, null),
                    inputPath: runMenu.target.input_path || undefined,
                    runId: runMenu.target.run_id,
                  }}
                />
              )}
            </ContextMenu>
          </div>
        )}
      </section>
    </div>
  );
}
