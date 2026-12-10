import { useEffect, useRef, useState } from "react";

/** Each saved model change writes the conversation, so a typed ID is saved
 * when the field loses focus, on Enter, or when the picker closes, not on
 * every keystroke. */
export default function ModelIdField({
  model,
  disabled,
  onCommit,
}: {
  model: string;
  disabled: boolean;
  onCommit: (model: string) => void;
}) {
  const [draft, setDraft] = useState(model);
  // A blur and the picker closing can both follow one edit before the saved
  // model comes back, so the value already sent is not sent again.
  const sent = useRef<string | null>(null);
  useEffect(() => {
    setDraft(model);
    sent.current = null;
  }, [model]);
  const pending = useRef({ draft, model, onCommit });
  pending.current = { draft, model, onCommit };
  const commit = () => {
    const { draft, model, onCommit } = pending.current;
    const next = draft.trim();
    if (next === model || next === sent.current) return;
    sent.current = next;
    onCommit(next);
  };
  // Closing the picker removes the field without a blur event.
  useEffect(() => commit, []);
  return (
    <label className="block px-3 py-2 text-ui-label">
      Model ID
      <input
        aria-label="Model ID"
        className="mt-1 w-full rounded border border-line bg-surface px-2 py-1"
        value={draft}
        disabled={disabled}
        placeholder="Automatic"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            event.currentTarget.blur();
          }
        }}
      />
    </label>
  );
}
