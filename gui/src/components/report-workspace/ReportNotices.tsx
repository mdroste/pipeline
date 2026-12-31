import { useState } from "react";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";

const noticeExpansion = new Map<string, boolean>();

export default function ReportNotices({
  reportKey = "current",
  critical = false,
  notes,
  onSources,
}: {
  reportKey?: string;
  critical?: boolean;
  notes: string[];
  onSources?: () => void;
}) {
  const [expanded, setExpanded] = useState(
    () => noticeExpansion.get(reportKey) ?? critical,
  );
  if (!notes.length) return null;
  const heading = critical ? "Limitations" : "Caveats";
  return (
    <section
      aria-label={heading}
      className="shrink-0 border-b border-line bg-sunken px-[var(--ui-page-gutter)] text-ui-meta text-ink"
    >
      <Fold
        variant="row"
        title={heading}
        open={expanded}
        onToggle={(open) => {
          setExpanded(open);
          noticeExpansion.set(reportKey, open);
        }}
      >
        <ul className="max-h-48 list-disc space-y-2 overflow-auto whitespace-pre-wrap break-words pl-4">
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
        {onSources && (
          <Button size="sm" variant="link" className="mt-2" onClick={onSources}>
            Open Sources
          </Button>
        )}
      </Fold>
    </section>
  );
}
