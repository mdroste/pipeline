import { useState } from "react";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Field from "../../ui/Field";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";

export default function AgentProfileDialog({
  title,
  defaultName,
  workspaceId,
  workspaceName,
  busy,
  error,
  onSubmit,
  onCancel,
}: {
  title: string;
  defaultName: string;
  workspaceId: string | null;
  workspaceName: string;
  busy: boolean;
  error: string | null;
  onSubmit: (name: string, workspaceId: string | null) => void;
  onCancel: () => void;
}) {
  const [name, setName] = useState(defaultName);
  const [scope, setScope] = useState(workspaceId ?? "global");
  return (
    <Dialog
      open
      onClose={onCancel}
      dismissible={!busy}
      size="sm"
      title={title}
      onSubmit={(event) => {
        event.preventDefault();
        if (!busy && name.trim())
          onSubmit(name.trim(), scope === "global" ? null : scope);
      }}
      footer={
        <>
          <Button disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={busy || !name.trim()}
          >
            Create profile
          </Button>
        </>
      }
    >
      {error && (
        <Notice
          tone="error"
          role="alert"
          className="mb-4"
          title="Couldn’t create the profile."
        >
          {error}
        </Notice>
      )}
      <fieldset disabled={busy} className="space-y-4">
        <TextField
          label="Profile name"
          autoFocus
          data-autofocus
          value={name}
          onChange={(event) => setName(event.target.value)}
          maxLength={300}
        />
        <Field
          label="Available in"
          help="This conversation switches to the new profile."
        >
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              className="w-full"
              value={scope}
              disabled={busy}
              options={[
                ...(workspaceId
                  ? [{ value: workspaceId, label: workspaceName }]
                  : []),
                { value: "global", label: "All projects" },
              ]}
              onChange={setScope}
            />
          )}
        </Field>
      </fieldset>
    </Dialog>
  );
}
