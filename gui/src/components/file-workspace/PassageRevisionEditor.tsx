import { useState } from "react";
import {
  reviewClient,
  newCitations,
  revisionChecks,
  sourceLineEndings,
} from "../../lib/passageReview";
import { workbenchErrorMessage } from "../../lib/workbenchError";
export default function RevisionEditor({
  source,
  original,
  initialGuidance,
  initialReplacement,
  title = "Revise source passage",
  applyLabel,
  onApply,
  onRecover,
  onCancel,
}: {
  source: string;
  original: string;
  initialGuidance: string;
  initialReplacement?: string | null;
  title?: string;
  applyLabel: string;
  onApply: (s: string, guidance: string) => Promise<void>;
  onRecover?: (replacement: string, guidance: string) => void;
  onCancel: () => void;
}) {
  const [guidance, setGuidance] = useState(initialGuidance);
  const [replacement, setReplacement] = useState(
    initialReplacement ?? original,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [refused, setRefused] = useState(false);
  const [ack, setAck] = useState(false);
  const checks = revisionChecks(original, replacement);
  const unknown = newCitations(source, replacement);
  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const edit = (s: string) => {
    setAck(false);
    setReplacement(sourceLineEndings(source, s));
  };
  return (
    <div className="review-revision">
      <h3>{title}</h3>
      <pre>{original}</pre>
      <label>
        Guidance
        <textarea
          disabled={busy}
          value={guidance}
          maxLength={2000}
          onChange={(e) => setGuidance(e.target.value)}
          placeholder="For example, shorten the opening and preserve the caveat."
        />
      </label>
      <button
        className="file-action"
        disabled={busy}
        onClick={() =>
          void run(async () =>
            edit(await reviewClient.suggest(original, guidance)),
          )
        }
      >
        Suggest wording
      </button>
      <small>
        Suggest wording sends the passage and guidance to the configured model.
        You can edit the replacement yourself.
      </small>
      <label>
        Proposed replacement
        <textarea
          disabled={busy}
          rows={5}
          value={replacement}
          onChange={(e) => edit(e.target.value)}
        />
      </label>
      {unknown.length > 0 && (
        <p role="alert">
          Unrecognized citation {unknown.join(", ")}. Use a key already cited in
          this source, or insert the reference using the citation editor.
        </p>
      )}
      {checks.length > 0 && (
        <label className="review-check">
          <input
            type="checkbox"
            checked={ack}
            onChange={(e) => setAck(e.target.checked)}
          />
          I reviewed the changed {checks.join(", ")}.
        </label>
      )}
      {error && <p role="alert">{error}</p>}
      {refused && onRecover && (
        <button
          type="button"
          className="file-action"
          disabled={busy}
          onClick={() => {
            setAck(false);
            setError("");
            setRefused(false);
            onRecover(replacement, guidance);
          }}
        >
          Find source again
        </button>
      )}
      {busy && <p role="status">Working…</p>}
      <div className="review-actions">
        <button
          className="file-action primary"
          disabled={
            busy ||
            unknown.length > 0 ||
            replacement === original ||
            (!ack && !!checks.length)
          }
          onClick={() =>
            void run(() =>
              onApply(sourceLineEndings(source, replacement), guidance).catch(
                (cause) => {
                  setRefused(true);
                  throw cause;
                },
              ),
            )
          }
        >
          {applyLabel}
        </button>
        <button className="file-action" disabled={busy} onClick={onCancel}>
          Cancel
        </button>
      </div>
    </div>
  );
}
