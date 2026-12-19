import { Button, IconButton } from "../../ui";
import { Icon } from "../../ui/icons";
import { dateTimeLabel } from "../../lib/time";
import type { RunSummary } from "../../lib/reviewTypes";
import { runName } from "./presentation";

/** The bar above the list while two reports are chosen for comparison. It
 *  stays at the top as the list scrolls. */
export default function CompareBar({
  runs,
  compareIds,
  onRemove,
  onCancel,
  onCompare,
}: {
  runs: RunSummary[];
  compareIds: string[];
  onRemove: (runId: string) => void;
  onCancel: () => void;
  onCompare: () => void;
}) {
  return (
    <div className="sticky top-0 z-ui-sticky mb-4 flex flex-wrap items-center gap-3 rounded-ui-md border border-line bg-sunken px-3 py-2 text-ui-label">
      <span className="text-ink-muted">
        {compareIds.length === 0
          ? "Select two reports to compare."
          : `${compareIds.length} of 2 selected`}
      </span>
      {compareIds.map((id) => {
        const selected = runs.find((r) => r.run_id === id);
        const name = selected ? runName(selected) : id;
        return (
          <span
            key={id}
            className="flex min-w-0 items-center gap-1 rounded-ui-sm border border-line bg-surface py-0.5 pl-2 pr-0.5"
          >
            <span className="truncate">
              {name}
              {selected ? ` · ${dateTimeLabel(selected.created)}` : ""}
            </span>
            <IconButton
              size="sm"
              label={`Remove ${name} from comparison`}
              onClick={() => onRemove(id)}
            >
              <Icon name="close" />
            </IconButton>
          </span>
        );
      })}
      {compareIds.length === 2 && (
        <span id="comparison-full" className="text-ui-meta text-ink-muted">
          Remove a report to choose another.
        </span>
      )}
      <Button size="sm" onClick={onCancel}>
        Cancel comparison
      </Button>
      <Button
        size="sm"
        variant="primary"
        className="ml-auto"
        disabled={compareIds.length !== 2}
        onClick={onCompare}
      >
        Compare selected
      </Button>
    </div>
  );
}
