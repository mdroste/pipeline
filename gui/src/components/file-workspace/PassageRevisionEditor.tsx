import { useState } from "react";
import {
  reviewClient,
  newCitations,
  revisionChecks,
  sourceLineEndings,
} from "../../lib/passageReview";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button, Checkbox, Notice, Spinner, TextField } from "../../ui";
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
  /** What is in progress, in words for the status line. */
  const [pending, setPending] = useState("");
  const busy = Boolean(pending);
  const [error, setError] = useState("");
  const [refused, setRefused] = useState(false);
  const [ack, setAck] = useState(false);
  const checks = revisionChecks(original, replacement);
  const unknown = newCitations(source, replacement);
  const run = async (fn: () => Promise<void>, what: string, doing: string) => {
    setPending(doing);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(`Couldn't ${what}. ${workbenchErrorMessage(e)}`);
    } finally {
      setPending("");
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
      <TextField
        multiline
        label="Guidance"
        disabled={busy}
        value={guidance}
        maxLength={2000}
        onChange={(e) => setGuidance(e.target.value)}
        placeholder="For example, shorten the opening and preserve the caveat."
      />
      <Button
        size="sm"
        disabled={busy}
        onClick={() =>
          void run(
            async () => edit(await reviewClient.suggest(original, guidance)),
            "suggest wording",
            "Suggesting wording…",
          )
        }
      >
        Suggest wording
      </Button>
      <small>
        Suggest wording sends the passage and guidance to the configured model.
        You can edit the replacement yourself.
      </small>
      <TextField
        multiline
        label="Proposed replacement"
        disabled={busy}
        rows={5}
        value={replacement}
        onChange={(e) => edit(e.target.value)}
      />
      {unknown.length > 0 && (
        <Notice tone="warning" role="alert">
          Unrecognized citation {unknown.join(", ")}. Use a key already cited in
          this source, or insert the reference using the citation editor.
        </Notice>
      )}
      {checks.length > 0 && (
        <Checkbox
          label={`I reviewed the changed ${checks.join(", ")}.`}
          checked={ack}
          onChange={setAck}
        />
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {refused && onRecover && (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => {
            setAck(false);
            setError("");
            setRefused(false);
            onRecover(replacement, guidance);
          }}
        >
          Find source again
        </Button>
      )}
      {busy && <Spinner inline label={pending} />}
      <div className="review-actions">
        <Button
          size="sm"
          variant="primary"
          disabled={
            busy ||
            unknown.length > 0 ||
            replacement === original ||
            (!ack && !!checks.length)
          }
          onClick={() =>
            void run(
              () =>
                onApply(sourceLineEndings(source, replacement), guidance).catch(
                  (cause) => {
                    setRefused(true);
                    throw cause;
                  },
                ),
              "apply the revision",
              "Applying…",
            )
          }
        >
          {applyLabel}
        </Button>
        <Button size="sm" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
