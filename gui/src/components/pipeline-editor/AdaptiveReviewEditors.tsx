import type { AdaptiveAgentRange } from "../../lib/autoReview";
import Button from "../../ui/Button";
import Select from "../../ui/Select";

type AdaptiveSlotKind = "subject" | "method";

export function AdaptiveAgentsEditorPanel({
  count,
  range,
  coreStepLabels,
  onCountChange,
  onBrowse,
}: {
  count: number | null;
  range: AdaptiveAgentRange;
  coreStepLabels: string[];
  onCountChange: (count: number | null) => void;
  onBrowse: (kind: AdaptiveSlotKind) => void;
}) {
  const automaticRange = `${range.totalMin}–${range.totalMax}`;
  return (
    <div className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-xl space-y-6 p-5">
        <div>
          <h3 className="text-base font-semibold text-ink">Adaptive agents</h3>
          <p className="mt-1 text-ui-body text-ink-muted">
            Pipeline selects specialists after assessing the paper. Each reviews
            it independently.
          </p>
        </div>

        <div>
          <span
            id="adaptive-agent-count-label"
            className="block text-ui-label font-medium text-ink"
          >
            Number of agents
          </span>
          <Select
            id="adaptive-agent-count"
            labelledBy="adaptive-agent-count-label"
            className="mt-1.5 w-full max-w-xs"
            value={count === null ? "automatic" : String(count)}
            onChange={(value) =>
              onCountChange(value === "automatic" ? null : Number(value))
            }
            options={[
              { value: "automatic", label: `Automatic (${automaticRange})` },
              ...Array.from(
                { length: range.totalMax - range.totalMin + 1 },
                (_, index) => String(range.totalMin + index),
              ).map((value) => ({ value, label: value })),
            ]}
          />
          <p className="mt-1.5 text-ui-meta text-ink-muted">
            Automatic uses the fewest that cover the paper.
          </p>
        </div>

        <dl className="divide-y divide-line rounded-ui-md border border-line">
          <SpecialistRow
            label="Subject specialists"
            min={range.subjectMin}
            max={range.subjectMax}
            onBrowse={() => onBrowse("subject")}
            browseLabel="Browse subject catalog"
          />
          <SpecialistRow
            label="Method specialists"
            min={range.methodMin}
            max={range.methodMax}
            onBrowse={() => onBrowse("method")}
            browseLabel="Browse method catalog"
          />
        </dl>

        {coreStepLabels.length > 0 && (
          <p className="text-ui-meta text-ink-muted">
            Their reports are consolidated alongside {coreStepLabels.join(", ")}
            .
          </p>
        )}
      </div>
    </div>
  );
}

function SpecialistRow({
  label,
  min,
  max,
  onBrowse,
  browseLabel,
}: {
  label: string;
  min: number;
  max: number;
  onBrowse: () => void;
  browseLabel: string;
}) {
  return (
    <div className="flex items-center gap-3 px-4 py-3">
      <dt className="flex-1 text-ui-label text-ink">{label}</dt>
      <dd className="text-ui-label tabular-nums text-ink-muted">
        {min === max ? min : `${min}–${max}`} per paper
      </dd>
      <dd>
        <Button
          size="sm"
          variant="quiet"
          onClick={onBrowse}
          aria-label={browseLabel}
        >
          Browse
        </Button>
      </dd>
    </div>
  );
}

export type { AdaptiveSlotKind };
