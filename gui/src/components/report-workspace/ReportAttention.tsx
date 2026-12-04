import { useRef, useState } from "react";
import Popover from "../../ui/Popover";
import { Icon } from "../../ui/icons";

export interface ReportAttentionNotices {
  notes: string[];
  /** Limitations, rather than notes, change how the report should be read. */
  critical: boolean;
  onSources?: () => void;
}

/**
 * The header's one place for what needs a reader's attention: the status
 * notes ("2 quotes need checking") as its label, and the report's notices in
 * a popover. Without notices it is plain text.
 */
export default function ReportAttention({
  attention,
  notices,
}: {
  attention: string[];
  notices: ReportAttentionNotices | null;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const notes = notices?.notes ?? [];
  if (!attention.length && !notes.length) return null;

  const heading = notices?.critical ? "Report limitations" : "Report notes";
  const count = notes.length;
  const label = attention.length
    ? attention.join(" · ")
    : notices?.critical
      ? `${count} ${count === 1 ? "limitation" : "limitations"}`
      : `${count} ${count === 1 ? "note" : "notes"}`;
  const warning = attention.length > 0 || !!notices?.critical;
  const tone = warning
    ? "border-warning bg-warning-soft text-warning"
    : "border-line bg-sunken text-ink-muted";

  if (!count)
    return (
      <span
        className={`inline-flex h-6 min-w-0 shrink items-center gap-1.5 truncate rounded-full border px-2.5 text-ui-meta font-medium ${tone}`}
      >
        <Icon name="warning" className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{label}</span>
      </span>
    );

  return (
    <>
      <button
        ref={anchor}
        type="button"
        aria-expanded={open}
        aria-haspopup="dialog"
        title={`${heading} · ${count} ${count === 1 ? "notice" : "notices"}`}
        onClick={() => setOpen((value) => !value)}
        className={`inline-flex h-6 min-w-0 shrink items-center gap-1.5 rounded-full border px-2.5 text-ui-meta font-medium transition-colors hover:brightness-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-gray-400 ${tone}`}
      >
        <Icon
          name={warning ? "warning" : "info"}
          className="h-3.5 w-3.5 shrink-0"
        />
        <span className="truncate">{label}</span>
        <Icon name="chevron-down" className="h-3 w-3 shrink-0" />
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label={heading}
        width={380}
        className="p-4"
      >
        <p className="font-semibold text-ink">
          {heading} · {count} {count === 1 ? "notice" : "notices"}
        </p>
        <ul className="mt-2 max-h-64 list-disc space-y-2 overflow-auto whitespace-pre-wrap break-words pl-4 text-ui-meta text-ink">
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
        {notices?.onSources && (
          <button
            type="button"
            className="mt-3 font-medium underline"
            onClick={() => {
              setOpen(false);
              notices.onSources?.();
            }}
          >
            Open saved outputs
          </button>
        )}
      </Popover>
    </>
  );
}
