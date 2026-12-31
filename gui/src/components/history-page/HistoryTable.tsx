// Review history's quiet, dense table: one hairline row per review with its
// name and document, workflow, status, start, duration and, when asked for,
// usage. A row's actions live in its ⋯ menu and on right-click; only Resume
// stays on the row, as an ordinary small button.
import { Fragment, useState, type FormEvent, type MouseEvent } from "react";
import { Button, Checkbox, Tag, TextField, Tooltip } from "../../ui";
import WorkStatus from "../../ui/WorkStatus";
import { plural } from "../../lib/format";
import { listedRunStatus } from "../../lib/reportPresentation";
import { formatRunDuration } from "../../lib/runProvenance";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import type { RunSummary } from "../../lib/reviewTypes";
import WorkspaceMenu from "../WorkspaceMenu";
import RunMenuItems, { type RunMenuActions } from "../RunMenuItems";
import UsageDetails from "./UsageDetails";
import {
  isRunning,
  RUNNING_TITLE,
  runName,
  usageSummary,
} from "./presentation";
import { historyStatusTab } from "./selectors";

/** Resume for a row: what it runs and, when it can't run now, why. */
export interface RowResume {
  run: () => void;
  blocked?: string;
  description: string;
}

interface Props {
  runs: RunSummary[];
  compareMode: boolean;
  compareIds: string[];
  onToggleCompare: (runId: string) => void;
  showUsage: boolean;
  usageOpen: (runId: string) => boolean;
  onOpen: (runId: string) => void;
  actions: (run: RunSummary) => RunMenuActions;
  resume: (run: RunSummary) => RowResume | undefined;
  onContextMenu: (run: RunSummary) => (event: MouseEvent<HTMLElement>) => void;
  editing: string | null;
  onSaveEdit: (runId: string, title: string, tags: string[]) => void;
  onCancelEdit: () => void;
}

function EditRow({
  run,
  columns,
  onSave,
  onCancel,
}: {
  run: RunSummary;
  columns: number;
  onSave: (title: string, tags: string[]) => void;
  onCancel: () => void;
}) {
  const [title, setTitle] = useState(run.title);
  const [tags, setTags] = useState(run.tags.join(", "));
  const submit = (event: FormEvent) => {
    event.preventDefault();
    onSave(
      title,
      tags
        .split(",")
        .map((tag) => tag.trim())
        .filter(Boolean),
    );
  };
  return (
    <tr>
      <td colSpan={columns}>
        <form
          aria-label={`Details of ${runName(run)}`}
          onSubmit={submit}
          onKeyDown={(event) => {
            if (event.key === "Escape") onCancel();
          }}
          className="flex flex-wrap items-end gap-3"
        >
          <TextField
            label="Title"
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            placeholder={run.input_name}
            className="min-w-[14rem] flex-[2_1_14rem]"
            autoFocus
          />
          <TextField
            label="Tags"
            value={tags}
            onChange={(event) => setTags(event.target.value)}
            placeholder="Comma separated"
            className="min-w-[12rem] flex-[1_1_12rem]"
          />
          <div className="flex gap-2">
            <Button type="submit" variant="primary" size="sm">
              Save
            </Button>
            <Button size="sm" onClick={onCancel}>
              Cancel
            </Button>
          </div>
        </form>
      </td>
    </tr>
  );
}

export default function HistoryTable({
  runs,
  compareMode,
  compareIds,
  onToggleCompare,
  showUsage,
  usageOpen,
  onOpen,
  actions,
  resume,
  onContextMenu,
  editing,
  onSaveEdit,
  onCancelEdit,
}: Props) {
  const columns = 6 + (compareMode ? 1 : 0) + (showUsage ? 1 : 0);
  return (
    <table className="ui-table ui-table--rows review-history-table">
      <thead>
        <tr>
          {compareMode && (
            <th scope="col">
              <span className="sr-only">Compare</span>
            </th>
          )}
          <th scope="col">Review</th>
          <th scope="col" className="review-history-design">
            Workflow
          </th>
          <th scope="col">Status</th>
          <th scope="col">Started</th>
          <th scope="col" className="num review-history-duration">
            Duration
          </th>
          {showUsage && (
            <th scope="col" className="num">
              Usage
            </th>
          )}
          <th scope="col">
            <span className="sr-only">Actions</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {runs.map((r) => {
          const name = runName(r);
          if (editing === r.run_id)
            return (
              <EditRow
                key={r.run_id}
                run={r}
                columns={columns}
                onSave={(title, tags) => onSaveEdit(r.run_id, title, tags)}
                onCancel={onCancelEdit}
              />
            );
          const running = isRunning(r);
          const rowResume = running ? undefined : resume(r);
          const showDocument = Boolean(r.title) && r.title !== r.input_name;
          const failed = r.failed_steps.length;
          return (
            <Fragment key={r.run_id}>
              <tr onContextMenu={running ? undefined : onContextMenu(r)}>
                {compareMode && (
                  <td>
                    <Checkbox
                      hideLabel
                      label={`Select ${name} for comparison`}
                      description={running ? RUNNING_TITLE : undefined}
                      checked={compareIds.includes(r.run_id)}
                      disabled={
                        running ||
                        (compareIds.length === 2 &&
                          !compareIds.includes(r.run_id))
                      }
                      aria-describedby={
                        compareIds.length === 2 ? "comparison-full" : undefined
                      }
                      onChange={() => onToggleCompare(r.run_id)}
                    />
                  </td>
                )}
                <td className="review-history-name">
                  {running ? (
                    <span className="font-medium text-ink">{name}</span>
                  ) : (
                    <button
                      type="button"
                      className="review-history-open"
                      onClick={() => onOpen(r.run_id)}
                    >
                      {name}
                    </button>
                  )}
                  <span className="review-history-inline-design">
                    {r.profile_name || "Unknown workflow"}
                  </span>
                  {(showDocument || r.tags.length > 0) && (
                    <div className="review-history-meta">
                      {showDocument && <span>{r.input_name}</span>}
                      {r.tags.slice(0, 2).map((tag) => (
                        <Tag key={tag}>{tag}</Tag>
                      ))}
                      {r.tags.length > 2 && (
                        <Tag title={r.tags.slice(2).join(", ")}>
                          +{r.tags.length - 2} tags
                        </Tag>
                      )}
                    </div>
                  )}
                </td>
                <td className="review-history-design review-history-muted">
                  {r.profile_name || "Unknown workflow"}
                </td>
                <td>
                  <div className="review-history-status">
                    <WorkStatus state={listedRunStatus(r.status)} />
                    {failed > 0 &&
                      historyStatusTab(r.status) === "attention" && (
                        <span className="text-ui-meta text-ink-muted">
                          {plural(failed, "step")} failed
                        </span>
                      )}
                  </div>
                </td>
                <td className="review-history-muted whitespace-nowrap">
                  <Tooltip label={dateTimeLabel(r.created)}>
                    <time dateTime={r.created}>
                      {relativeTime(r.created) || r.created}
                    </time>
                  </Tooltip>
                </td>
                <td className="num review-history-duration review-history-muted">
                  {formatRunDuration(r.duration_secs)}
                </td>
                {showUsage && (
                  <td className="num review-history-muted">
                    {usageSummary(r)}
                  </td>
                )}
                <td className="review-history-actions-cell">
                  {!running && (
                    <div className="review-history-actions">
                      {rowResume &&
                        (rowResume.blocked ? (
                          // A disabled button reports no pointer, so its
                          // wrapper carries the reason.
                          <Tooltip label={rowResume.blocked}>
                            <span className="inline-flex">
                              <Button size="sm" disabled>
                                Resume
                              </Button>
                            </span>
                          </Tooltip>
                        ) : (
                          <Tooltip label={rowResume.description}>
                            <Button size="sm" onClick={rowResume.run}>
                              Resume
                            </Button>
                          </Tooltip>
                        ))}
                      <WorkspaceMenu label={`More actions for ${name}`}>
                        <RunMenuItems actions={actions(r)} />
                      </WorkspaceMenu>
                    </div>
                  )}
                </td>
              </tr>
              {usageOpen(r.run_id) && (
                <tr className="review-history-more">
                  <td colSpan={columns}>
                    <UsageDetails run={r} />
                  </td>
                </tr>
              )}
            </Fragment>
          );
        })}
      </tbody>
    </table>
  );
}
