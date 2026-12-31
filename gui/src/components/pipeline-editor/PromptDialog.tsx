import { useState, type ReactNode } from "react";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import TextField from "../../ui/TextField";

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
  const trimmed = value.trim();
  const error = trimmed && validate ? validate(trimmed) : null;
  const submit = () => {
    if (trimmed && !error) onSubmit(trimmed);
  };

  return (
    <Dialog
      open
      onClose={onCancel}
      size="sm"
      title={title}
      description={description}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      footer={
        <>
          <Button onClick={onCancel}>Cancel</Button>
          <Button
            type="submit"
            variant="primary"
            disabled={!trimmed || Boolean(error)}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      <TextField
        label={fieldLabel}
        data-autofocus
        value={value}
        onChange={(event) => setValue(event.target.value)}
        onFocus={(event) => event.currentTarget.select()}
        error={error && <span role="alert">{error}</span>}
        spellCheck={false}
      />
    </Dialog>
  );
}

export default PromptDialog;
