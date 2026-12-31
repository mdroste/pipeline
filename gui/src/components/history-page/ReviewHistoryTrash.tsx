// Reviews in Trash, above the list while Trash is open: the same ruled rows as
// Review history's table, each with Restore and Delete permanently.
import type { TrashedRun } from "../../lib/reviewTypes";
import { copyText } from "../../lib/clipboard";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import {
  Button,
  ContextMenu,
  EmptyState,
  MenuGroups,
  MenuItem,
  SectionHeading,
  Skeleton,
  Tooltip,
  useContextMenu,
} from "../../ui";

interface Props {
  runs: TrashedRun[];
  loading: boolean;
  restore: (run: TrashedRun) => Promise<void>;
  remove: (run: TrashedRun) => Promise<void>;
}

const trashedName = (run: TrashedRun) =>
  run.title || run.input_name || run.run_id;

export default function ReviewHistoryTrash({
  runs,
  loading,
  restore,
  remove,
}: Props) {
  const menu = useContextMenu<TrashedRun>();
  const target = menu.target;
  return (
    <section
      aria-labelledby="report-trash-title"
      className="mb-[var(--ui-section-gap)]"
    >
      <SectionHeading level={2} id="report-trash-title" className="mb-2">
        Trash
      </SectionHeading>
      {loading && runs.length === 0 ? (
        <Skeleton label="Loading Trash…" lines={2} />
      ) : runs.length === 0 ? (
        <EmptyState compact title="Trash is empty." />
      ) : (
        <div className="max-h-64 overflow-auto">
          <table
            aria-labelledby="report-trash-title"
            className="ui-table review-history-table"
          >
            <thead>
              <tr>
                <th scope="col">Review</th>
                <th scope="col">Moved to Trash</th>
                <th scope="col">
                  <span className="sr-only">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {runs.map((run) => (
                <tr key={run.run_id} onContextMenu={menu.onContextMenu(run)}>
                  <td className="review-history-name">{trashedName(run)}</td>
                  <td className="review-history-muted whitespace-nowrap">
                    <Tooltip label={dateTimeLabel(run.deleted_at)}>
                      <time dateTime={run.deleted_at}>
                        {relativeTime(run.deleted_at) || run.deleted_at}
                      </time>
                    </Tooltip>
                  </td>
                  <td className="review-history-actions-cell">
                    <div className="review-history-actions">
                      <Button size="sm" onClick={() => void restore(run)}>
                        Restore
                      </Button>
                      <Button
                        size="sm"
                        variant="danger"
                        onClick={() => void remove(run)}
                      >
                        Delete permanently…
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <ContextMenu
        menu={menu}
        label={`Actions for ${target ? trashedName(target) : "review"}`}
      >
        {target && (
          <MenuGroups
            groups={[
              [
                <MenuItem onSelect={() => void restore(target)}>
                  Restore
                </MenuItem>,
              ],
              [
                <MenuItem
                  onSelect={() => void copyText(target.run_id, "review ID")}
                >
                  Copy review ID
                </MenuItem>,
              ],
              [
                <MenuItem danger onSelect={() => void remove(target)}>
                  Delete permanently…
                </MenuItem>,
              ],
            ]}
          />
        )}
      </ContextMenu>
    </section>
  );
}
