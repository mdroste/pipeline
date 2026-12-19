import { useId, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../../hooks/useModalDialog";

export interface PromptDialogRequest {
  title: string;
  /** What the name is for and what happens next, under the title. */
  description?: ReactNode;
  /** Visible label for the text field. Defaults to "Name". */
  fieldLabel?: string;
  defaultValue: string;
  /** The primary button's text. Defaults to "OK". */
  confirmLabel?: string;
  /** A reason the value can't be used, shown under the field, or null. */
  validate?: (value: string) => string | null;
  onSubmit: (value: string) => void;
}

/** A small modal that asks for one name. The suggested name starts selected,
 *  so typing replaces it and Enter accepts it. */
function PromptDialog({
  title,
  description,
  fieldLabel = "Name",
  defaultValue,
  confirmLabel = "OK",
  validate,
  onSubmit,
  onCancel,
}: Omit<PromptDialogRequest, "onSubmit"> & {
  onSubmit: (value: string) => void;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(defaultValue);
  const titleId = useId();
  const descriptionId = useId();
  const inputId = useId();
  const errorId = useId();
  const dialogRef = useModalDialog<HTMLDivElement>(onCancel);
  const trimmed = value.trim();
  const error = trimmed && validate ? validate(trimmed) : null;
  const submit = () => {
    if (trimmed && !error) onSubmit(trimmed);
  };

  return createPortal(
    <div className="fixed inset-0 z-ui-dialog flex items-center justify-center bg-scrim p-4">
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description ? descriptionId : undefined}
        tabIndex={-1}
        className="ui-overlay-frame w-full max-w-md p-5"
      >
        <h2 id={titleId} className="text-ui-title font-semibold">
          {title}
        </h2>
        {description && (
          <div
            id={descriptionId}
            className="mt-1.5 text-ui-label leading-relaxed text-ink-muted"
          >
            {description}
          </div>
        )}
        <form
          className="mt-4"
          onSubmit={(event) => {
            event.preventDefault();
            submit();
          }}
        >
          <label htmlFor={inputId} className="ui-field-label">
            {fieldLabel}
          </label>
          <input
            id={inputId}
            data-autofocus
            type="text"
            value={value}
            onChange={(event) => setValue(event.target.value)}
            onFocus={(event) => event.currentTarget.select()}
            onKeyDown={(event) => {
              if (event.key === "Escape") onCancel();
            }}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? errorId : undefined}
            autoFocus
            spellCheck={false}
            className="ui-input mt-1 w-full"
          />
          {error && (
            <p id={errorId} role="alert" className="ui-field-error">
              {error}
            </p>
          )}
          <div className="ui-overlay-footer">
            <button type="button" onClick={onCancel} className="ui-button">
              Cancel
            </button>
            <button
              type="submit"
              disabled={!trimmed || Boolean(error)}
              className="ui-button ui-button--primary"
            >
              {confirmLabel}
            </button>
          </div>
        </form>
      </div>
    </div>,
    document.body,
  );
}

export default PromptDialog;
