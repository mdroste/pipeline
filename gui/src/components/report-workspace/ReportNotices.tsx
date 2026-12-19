import { useState } from "react";
import Button from "../../ui/Button";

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
  return (
    <section
      aria-label="Report notices"
      className="shrink-0 border-b border-line bg-sunken px-6 py-3 text-ui-meta text-ink"
    >
      {notes.length > 0 && (
        <details
          open={expanded}
          onToggle={(event) => {
            const open = event.currentTarget.open;
            setExpanded(open);
            noticeExpansion.set(reportKey, open);
          }}
        >
          <summary className="cursor-pointer font-medium">
            {critical ? "Report limitations" : "Report notes"} · {notes.length}{" "}
            {notes.length === 1 ? "notice" : "notices"}
          </summary>
          <ul className="mt-2 max-h-48 list-disc space-y-2 overflow-auto whitespace-pre-wrap break-words pl-4">
            {notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
          {onSources && (
            <Button
              size="sm"
              variant="link"
              className="mt-2"
              onClick={onSources}
            >
              Open saved outputs
            </Button>
          )}
        </details>
      )}
    </section>
  );
}
