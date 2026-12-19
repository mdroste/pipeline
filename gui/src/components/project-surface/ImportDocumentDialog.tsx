import { useId, useRef, useState } from "react";
import { researchClient } from "../../lib/workbench/researchClient";
import {
  documentRole,
  documentTypes,
  type DocumentType,
} from "../../lib/documentTypes";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { folderName, op } from "./shared";

export default function ImportDocumentDialog({
  workspaceId,
  path,
  folder,
  onClose,
  onImported,
}: {
  workspaceId: string;
  path: string;
  folder: boolean;
  onClose: () => void;
  onImported: (document: PaperWithRevision) => Promise<void>;
}) {
  const [title, setTitle] = useState(() =>
    folder ? folderName(path) : folderName(path).replace(/\.[^.]+$/, ""),
  );
  const [type, setType] = useState<DocumentType>(
    !folder && /\.pptx$/i.test(path) ? "slides" : "paper",
  );
  const imported = useRef<PaperWithRevision | null>(null);
  const operationId = useRef(op());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const typeLabel = useId();
  const submit = async () => {
    if (busy || !title.trim()) return;
    setBusy(true);
    setError("");
    try {
      const document =
        imported.current ??
        (await researchClient.importPaper({
          workspaceId,
          paperId: null,
          title: title.trim(),
          role: documentRole(type),
          documentType: type,
          path,
          operationId: operationId.current,
        }));
      imported.current = document;
      await onImported(document);
      onClose();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  const locked = busy || Boolean(imported.current);
  return (
    <Dialog
      open
      size="sm"
      title="Add document"
      description={
        <span className="block truncate" title={path}>
          {folderName(path)}
        </span>
      }
      onClose={onClose}
      dismissible={!busy}
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
      bodyClassName="space-y-4"
      footer={
        <>
          <Button disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={busy || !title.trim()}
          >
            {busy ? "Adding…" : "Add document"}
          </Button>
        </>
      }
    >
      <TextField
        label="Name"
        data-autofocus
        value={title}
        maxLength={500}
        disabled={locked}
        onChange={(e) => setTitle(e.target.value)}
      />
      <div className="space-y-1">
        <span id={typeLabel} className="ui-field-label">
          Document type
        </span>
        <Select
          labelledBy={typeLabel}
          className="w-full"
          value={type}
          disabled={locked}
          onChange={setType}
          options={documentTypes.map((item) => ({
            value: item.id,
            label: item.label,
          }))}
        />
      </div>
      {error && (
        <Notice tone="error" role="alert" title="Couldn't add the document.">
          {error}
        </Notice>
      )}
    </Dialog>
  );
}
