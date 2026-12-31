import type { AdaptiveAgentRange } from "../../lib/autoReview";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Field from "../../ui/Field";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";

type AdaptiveSlotKind = "subject" | "method";

export function AdaptiveAgentsEditorPanel({
  count,
  range,
  onCountChange,
  onBrowse,
}: {
  count: number | null;
  range: AdaptiveAgentRange;
  onCountChange: (count: number | null) => void;
  onBrowse: (kind: AdaptiveSlotKind) => void;
}) {
  const automaticRange = `${range.totalMin}–${range.totalMax}`;
  return (
    <div className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-xl space-y-6 p-5">
        <SectionHeading level={3}>Specialists</SectionHeading>

        <Field
          label="Number of specialists"
          id="adaptive-agent-count"
          help="Automatic uses the fewest that cover the paper."
        >
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              describedBy={field.describedBy}
              className="w-full max-w-xs"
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
          )}
        </Field>

        <Facts>
          <SpecialistFact
            label="Subjects"
            min={range.subjectMin}
            max={range.subjectMax}
            onBrowse={() => onBrowse("subject")}
            browseLabel="Browse subject catalog"
          />
          <SpecialistFact
            label="Methods"
            min={range.methodMin}
            max={range.methodMax}
            onBrowse={() => onBrowse("method")}
            browseLabel="Browse method catalog"
          />
        </Facts>
      </div>
    </div>
  );
}

function SpecialistFact({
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
    <Fact label={label}>
      <span className="flex items-center justify-between gap-3">
        <span className="tabular-nums">
          {min === max ? min : `${min}–${max}`} per paper
        </span>
        <Button size="sm" onClick={onBrowse} aria-label={browseLabel}>
          Browse
        </Button>
      </span>
    </Fact>
  );
}

export type { AdaptiveSlotKind };
