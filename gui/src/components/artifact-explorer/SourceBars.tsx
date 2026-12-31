// What every source toolbar shares: the way back, the title of what is open,
// and, under the toolbar, the quoted passage the reader should look for.
import type { ReactNode } from "react";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import "../report-viewer/quoteHighlight.css";

export function BackButton({
  label,
  onClick,
}: {
  label: string;
  onClick: () => void;
}) {
  return (
    <Button variant="quiet" size="sm" className="max-w-full" onClick={onClick}>
      <Icon name="chevron-left" />
      <span className="min-w-0 truncate">{label}</span>
    </Button>
  );
}

/** Takes the room the buttons beside it leave, and shortens rather than wraps. */
export function SourceTitle({ children }: { children: ReactNode }) {
  return (
    <h2 className="min-w-24 flex-1 truncate text-ui-body font-semibold text-ink">
      {children}
    </h2>
  );
}

/** The cited quotation, for a view that cannot mark it in place. `found`
 *  is false when a text view looked for it and did not find it. */
export function QuoteBar({
  quote,
  found,
}: {
  quote: string;
  found?: boolean | null;
}) {
  return (
    <div className="source-quote-bar" role="note" aria-label="Quoted passage">
      <strong>Quoted passage:</strong>
      <q>{quote}</q>
      {found === false && <span>Not found in this text</span>}
    </div>
  );
}
