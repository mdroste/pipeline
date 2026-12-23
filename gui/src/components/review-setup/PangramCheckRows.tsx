// Pangram Check's part of New review: which text to check, the price in the
// summary bar, and the text itself in Details.
import { useId, useState } from "react";
import { useOpenHistoryRun } from "../../hooks/app/historyRunOpener";
import {
  creditAmount,
  pangramClient,
  type PangramAmount,
} from "../../lib/pangramClient";
import { dateLabel } from "../../lib/time";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import type { PangramCheckSetup, PangramText } from "./usePangramCheck";

const words = (amount: PangramAmount, upTo: boolean) =>
  `${upTo ? "up to " : ""}${amount.words.toLocaleString()} words`;

/** The row under Workflow. */
export function PangramTextRow({
  check,
  disabled,
}: {
  check: PangramCheckSetup;
  disabled: boolean;
}) {
  const id = useId();
  const { quote } = check;
  const option = (
    value: PangramText,
    name: string,
    amount?: PangramAmount,
  ) => ({
    value,
    label: amount ? `${name} · ${words(amount, !!quote?.upTo)}` : name,
  });
  return (
    <div className="review-design-row review-pangram-row">
      <div className="review-design-copy">
        <label id={id}>Text to check</label>
      </div>
      <Select
        labelledBy={id}
        value={check.text}
        disabled={disabled || (!!quote && !quote.main)}
        className="review-design-select"
        options={
          quote && !quote.main
            ? [option("whole", "Whole document", quote.whole)]
            : [
                option("main", "Main text", quote?.main ?? undefined),
                option("whole", "Main text and appendices", quote?.whole),
              ]
        }
        onChange={(value) => check.setText(value as PangramText)}
      />
    </div>
  );
}

/** The bar's lines: the price, then where the text goes and what is left. */
export function pangramSummary(check: PangramCheckSetup) {
  const { amount, quote, account } = check;
  return {
    headline: amount
      ? `${quote?.upTo ? "up to" : "about"} ${creditAmount(amount.cost)} in Pangram credits`
      : null,
    details: amount
      ? [
          `Sends the ${check.text === "main" ? "main text" : quote?.main ? "main text and appendices" : "text"} to Pangram`,
          ...(account?.credits != null
            ? [`${creditAmount(account.credits)} left`]
            : []),
        ]
      : [],
  };
}

/** An earlier check of the same document, to open instead of paying again. */
export function PangramEarlier({ check }: { check: PangramCheckSetup }) {
  const openRun = useOpenHistoryRun();
  const { earlier } = check;
  if (!earlier) return null;
  return (
    <p className="review-summary-meta" role="status">
      {earlier.unfinished
        ? "A check of this document is waiting for its result."
        : `You checked this document on ${dateLabel(earlier.checkedAt)}.`}{" "}
      <button
        type="button"
        className="review-summary-reason"
        onClick={() => void openRun(earlier.runId, null)}
      >
        {earlier.unfinished ? "Open that review" : "Open the result"}
      </button>
    </p>
  );
}

/** In Details: exactly what would be sent. */
export function PangramSentText({
  path,
  appendices,
}: {
  path: string;
  appendices: boolean;
}) {
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  return (
    <details
      className="review-pangram-sent"
      onToggle={(event) => {
        if (!event.currentTarget.open || text !== null) return;
        setError(null);
        pangramClient
          .text(path, appendices)
          .then(setText, (caught) => setError(workbenchErrorMessage(caught)));
      }}
    >
      <summary>Text to send</summary>
      {error ? (
        <p role="alert" className="text-danger">
          {error}
        </p>
      ) : text === null ? (
        <Spinner inline label="Reading the document…" />
      ) : (
        <>
          {/\.pdf$/i.test(path) && (
            <p>
              Read from the PDF’s text layer. With the Full Parser, the wording
              can differ slightly.
            </p>
          )}
          <pre tabIndex={0}>{text}</pre>
        </>
      )}
    </details>
  );
}
