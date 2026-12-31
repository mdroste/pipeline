import { useEffect, useId, useRef } from "react";
import { AUTHOR_NOTE_MAX_CHARS, authorNoteLength } from "../lib/authorNote";
import Button from "../ui/Button";
import TextField from "../ui/TextField";

interface Props {
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  focusKey?: number;
}

export default function AuthorNoteField({
  value,
  onChange,
  disabled = false,
  focusKey = 0,
}: Props) {
  const countId = useId();
  const textarea = useRef<HTMLTextAreaElement>(null);
  const length = authorNoteLength(value);
  const invalid = length > AUTHOR_NOTE_MAX_CHARS;
  // The count appears only as the note nears the limit.
  const counted = length > AUTHOR_NOTE_MAX_CHARS - 500;
  useEffect(() => {
    if (focusKey > 0) textarea.current?.focus();
  }, [focusKey]);
  return (
    <section aria-label="Additional instructions">
      <TextField
        ref={textarea}
        multiline
        label="Additional instructions"
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value)}
        aria-invalid={invalid}
        aria-describedby={counted ? countId : undefined}
        placeholder="What should reviewers focus on?"
        inputClassName="review-note-input"
        error={
          invalid && (
            <span role="alert">
              Keep your instructions within 4,000 characters.
            </span>
          )
        }
      />
      {(counted || value) && (
        <div className="flex items-center justify-between gap-2 text-ui-meta text-ink-muted">
          {counted ? (
            <span id={countId} className={invalid ? "text-danger" : ""}>
              {length.toLocaleString()} / 4,000
            </span>
          ) : (
            <span />
          )}
          {value && (
            <Button
              size="sm"
              variant="link"
              disabled={disabled}
              onClick={() => {
                onChange("");
                textarea.current?.focus();
              }}
            >
              Clear
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
