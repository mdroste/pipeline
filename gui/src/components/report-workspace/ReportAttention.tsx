import { useRef, useState } from "react";
import Button from "../../ui/Button";
import Popover from "../../ui/Popover";
import Tooltip from "../../ui/Tooltip";
import { Icon } from "../../ui/icons";

export interface ReportAttentionNotices {
  notes: string[];
  /** Limitations, rather than notes, change how the report should be read. */
  critical: boolean;
  onSources?: () => void;
}

const CHIP =
  "inline-flex h-6 min-w-0 shrink items-center gap-1.5 rounded-full border px-2.5 text-ui-meta font-medium";

/**
 * The header's one place for what needs a reader's attention: the status
 * notes ("2 quotes need checking") as its label, and the report's notices in
 * a popover. When quotes need checking it leads to those findings: directly
 * without notices, or from the popover with them. Otherwise, without notices,
 * it is plain text.
 */
export default function ReportAttention({
  attention,
  notices,
  onQuotes,
}: {
  attention: string[];
  notices: ReportAttentionNotices | null;
  /** Opens Findings at the findings whose quotes need checking. */
  onQuotes?: () => void;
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
  const focus = "transition-colors hover:brightness-110";

  if (!count)
    return onQuotes ? (
      <Tooltip label="Show the findings whose quotes need checking">
        <button
          type="button"
          onClick={onQuotes}
          className={`${CHIP} ${focus} ${tone}`}
        >
          <Icon name="warning" className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{label}</span>
          <Icon name="chevron-right" className="h-3.5 w-3.5 shrink-0" />
        </button>
      </Tooltip>
    ) : (
      <span className={`${CHIP} truncate ${tone}`}>
        <Icon name="warning" className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{label}</span>
      </span>
    );

  return (
    <>
      <Tooltip
        label={`${heading} · ${count} ${count === 1 ? "notice" : "notices"}`}
      >
        <button
          ref={anchor}
          type="button"
          aria-expanded={open}
          aria-haspopup="dialog"
          onClick={() => setOpen((value) => !value)}
          className={`${CHIP} ${focus} ${tone}`}
        >
          <Icon
            name={warning ? "warning" : "info"}
            className="h-3.5 w-3.5 shrink-0"
          />
          <span className="truncate">{label}</span>
          <Icon name="chevron-down" className="h-3.5 w-3.5 shrink-0" />
        </button>
      </Tooltip>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label={heading}
        width={380}
        className="p-4"
      >
        {onQuotes && (
          <Button
            size="sm"
            className="mb-3"
            onClick={() => {
              setOpen(false);
              onQuotes();
            }}
          >
            Show findings with quotes to check
          </Button>
        )}
        <p className="font-semibold text-ink">
          {heading} · {count} {count === 1 ? "notice" : "notices"}
        </p>
        <ul className="mt-2 max-h-64 list-disc space-y-2 overflow-auto whitespace-pre-wrap break-words pl-4 text-ui-meta text-ink">
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
        {notices?.onSources && (
          <Button
            size="sm"
            variant="link"
            className="mt-3"
            onClick={() => {
              setOpen(false);
              notices.onSources?.();
            }}
          >
            Open saved outputs
          </Button>
        )}
      </Popover>
    </>
  );
}
