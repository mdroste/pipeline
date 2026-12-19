// Bars above a source opened from a finding: the way back to the finding and
// the quoted passage the reader should look for.
import type { SourceReturn } from "../../lib/artifactTypes";
import { Icon } from "../../ui/icons";
import "../report-viewer/quoteHighlight.css";

export function ReturnToFinding({ returnTo }: { returnTo: SourceReturn }) {
  return (
    <button
      type="button"
      onClick={returnTo.onReturn}
      className="inline-flex items-center gap-1 font-medium text-ink"
    >
      <Icon name="chevron-left" className="h-3.5 w-3.5" />
      {returnTo.label}
    </button>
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
