import { useMemo } from "react";
import SegmentedControl from "../../ui/SegmentedControl";
import SourceDiff from "../file-workspace/SourceDiff";
import { lineDiff } from "../../lib/diff";
import { proseForDiff } from "../../lib/studioPresentation";

export type ChangesMode = "source" | "prose";

/** The unsaved draft against the file it came from: the exact source diff, or
 * a prose aid that hides markup. The parent keeps the chosen view, so it
 * survives switching back to the source. */
export default function ManuscriptChanges({
  before,
  after,
  path,
  mode,
  onMode,
}: {
  before: string;
  after: string;
  path: string;
  mode: ChangesMode;
  onMode: (mode: ChangesMode) => void;
}) {
  const prose = useMemo(
    () =>
      mode === "prose"
        ? lineDiff(proseForDiff(before), proseForDiff(after))
        : [],
    [before, after, mode],
  );
  return (
    <div className="manuscript-changes">
      <SegmentedControl
        label="Compare"
        value={mode}
        onChange={onMode}
        options={[
          { value: "source", label: "Source diff" },
          { value: "prose", label: "Prose aid" },
        ]}
      />
      {mode === "prose" && (
        <p className="text-xs text-ink-muted">
          Check equations, labels, and citations in the source view.
        </p>
      )}
      {mode === "source" ? (
        <SourceDiff before={before} after={after} path={path} />
      ) : (
        <pre className="whitespace-pre-wrap text-xs">
          {prose.map((line, i) => (
            <div key={i}>
              {line.type === "add" ? "+ " : line.type === "del" ? "− " : "  "}
              {line.text}
            </div>
          ))}
        </pre>
      )}
    </div>
  );
}
