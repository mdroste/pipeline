import { useRef, useState } from "react";
import Button from "../../ui/Button";
import Popover from "../../ui/Popover";
import Tooltip from "../../ui/Tooltip";
import { Icon } from "../../ui/icons";
import { plural } from "../../lib/format";

export interface ReportAttentionNotices {
  notes: string[];
  /** Limitations, rather than caveats, change how the report should be read. */
  critical: boolean;
  onSources?: () => void;
}

const LINE =
  "inline-flex min-h-6 min-w-0 shrink items-center gap-1.5 rounded-ui-xs text-ui-meta font-medium";
const PRESS = "underline-offset-2 hover:underline";

/**
 * The header's one place for what needs a reader's attention: the status
 * notes ("2 quotes need checking") as its label, and the report's limitations
 * in a popover. When quotes need checking it leads to those findings: directly
 * without limitations, or from the popover with them. Otherwise, without
 * limitations, it is plain text.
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

  const heading = notices?.critical ? "Limitations" : "Caveats";
  const count = notes.length;
  const label = attention.length
    ? attention.join(" · ")
    : notices?.critical
      ? plural(count, "limitation")
      : plural(count, "caveat");
  const warning = attention.length > 0 || !!notices?.critical;
  const tone = warning ? "text-warning" : "text-ink-muted";

  if (!count)
    return onQuotes ? (
      <Tooltip label="Show the findings whose quotes need checking">
        <button
          type="button"
          onClick={onQuotes}
          className={`${LINE} ${PRESS} ${tone}`}
        >
          <Icon size="sm" name="warning" className="shrink-0" />
          <span className="truncate">{label}</span>
          <Icon size="sm" name="chevron-right" className="shrink-0" />
        </button>
      </Tooltip>
    ) : (
      <span className={`${LINE} ${tone}`}>
        <Icon size="sm" name="warning" className="shrink-0" />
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
        onClick={() => setOpen((value) => !value)}
        className={`${LINE} ${PRESS} ${tone}`}
      >
        <Icon
          size="sm"
          name={warning ? "warning" : "info"}
          className="shrink-0"
        />
        <span className="truncate">{label}</span>
        <Icon size="sm" name="chevron-down" className="shrink-0" />
      </button>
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
        <p className="font-semibold text-ink">{heading}</p>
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
            Open Sources
          </Button>
        )}
      </Popover>
    </>
  );
}
