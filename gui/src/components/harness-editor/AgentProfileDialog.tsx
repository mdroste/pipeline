import { useId, useState } from "react";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import ReportIssueLink from "../ReportIssueLink";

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
  const scopeLabelId = useId();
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
          title="Couldn't create the profile."
        >
          {error}
          <ReportIssueLink />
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
        <div>
          <p id={scopeLabelId} className="ui-field-label">
            Available in
          </p>
          <Select
            labelledBy={scopeLabelId}
            className="mt-1 w-full"
            value={scope}
            disabled={busy}
            options={[
              ...(workspaceId
                ? [{ value: workspaceId, label: workspaceName }]
                : []),
              { value: "global", label: "All conversations" },
            ]}
            onChange={setScope}
          />
        </div>
        <p className="ui-field-help">
          The new profile will be selected for this conversation. Edit its
          prompt and tools in the next screen.
        </p>
      </fieldset>
    </Dialog>
  );
}
