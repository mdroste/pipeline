import type { TrashedRun } from "../../lib/reviewTypes";
import { copyText } from "../../lib/clipboard";
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  ContextMenu,
  MenuGroups,
  MenuItem,
  Skeleton,
  useContextMenu,
} from "../../ui";

interface Props {
  runs: TrashedRun[];
  loading: boolean;
  refresh: () => Promise<void>;
  restore: (run: TrashedRun) => Promise<void>;
  remove: (run: TrashedRun) => Promise<void>;
}

const trashedName = (run: TrashedRun) =>
  run.title || run.input_name || run.run_id;

export default function ReviewHistoryTrash({
  runs,
  loading,
  refresh,
  restore,
  remove,
}: Props) {
  const menu = useContextMenu<TrashedRun>();
  const target = menu.target;
  return (
    <section
      id="report-trash"
      aria-labelledby="report-trash-title"
      className="mb-[var(--ui-section-gap)] rounded-ui-md border border-line bg-sunken px-4 py-3"
    >
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <h2 id="report-trash-title" className="text-sm font-medium text-ink">
          Trash
        </h2>
        <span className="text-xs text-ink-muted">
          Restore reports or delete them permanently. Pipeline deletes them
          permanently after 30 days in Trash.
        </span>
        <Button
          size="sm"
          variant="quiet"
          className="ml-auto"
          onClick={() => void refresh()}
        >
          Refresh
        </Button>
      </div>
      {loading ? (
        <Skeleton label="Loading Trash…" lines={2} />
      ) : runs.length === 0 ? (
        <p className="text-xs text-ink-muted">Trash is empty.</p>
      ) : (
        <ul className="max-h-40 space-y-1 overflow-auto">
          {runs.map((run) => (
            <li
              key={run.run_id}
              onContextMenu={menu.onContextMenu(run)}
              className="flex items-center gap-3 rounded-ui-sm border border-line bg-surface px-3 py-2"
            >
              <div className="min-w-0 flex-1">
                <p
                  className="truncate text-sm text-ink"
                  title={trashedName(run)}
                >
                  {trashedName(run)}
                </p>
                <p className="text-xs text-ink-muted">
                  Moved {dateTimeLabel(run.deleted_at) || run.deleted_at}
                </p>
              </div>
              <Button size="sm" onClick={() => void restore(run)}>
                Restore
              </Button>
              <Button
                size="sm"
                variant="quiet"
                className="text-danger"
                onClick={() => void remove(run)}
              >
                Delete permanently…
              </Button>
            </li>
          ))}
        </ul>
      )}
      <ContextMenu
        menu={menu}
        label={`Actions for ${target ? trashedName(target) : "report"}`}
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
