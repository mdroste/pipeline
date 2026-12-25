import { useEffect, useState } from "react";
import { taskClient, type DeliveredFile } from "../lib/taskClient";
import Button from "../ui/Button";
import Dialog from "../ui/Dialog";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
import { dateTimeLabel } from "../lib/time";
import { workbenchErrorMessage } from "../lib/workbenchError";

export default function DeliveredAutomationFiles({
  sessionId,
  onClose,
}: {
  sessionId: string;
  onClose: () => void;
}) {
  const [files, setFiles] = useState<DeliveredFile[]>([]);
  const [offset, setOffset] = useState(0);
  const [more, setMore] = useState(false);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let live = true;
    setLoading(true);
    taskClient
      .deliveredFiles(sessionId, offset)
      .then((page) => {
        if (live) {
          setFiles((prev) => (offset ? [...prev, ...page.files] : page.files));
          setMore(page.files.length === 50);
          if (page.warning) setError(page.warning);
        }
      })
      .catch((e) => {
        if (live) setError(workbenchErrorMessage(e));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [sessionId, offset]);
  async function save(file: DeliveredFile) {
    setSaving(true);
    try {
      await taskClient.saveDeliveredFile(sessionId, file);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setSaving(false);
    }
  }
  return (
    <Dialog
      open
      onClose={onClose}
      inertBackground
      title="Files from automations"
      bodyClassName="space-y-3"
    >
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {!files.length && !loading && !error && (
        <EmptyState
          compact
          title="No files have been delivered to this conversation yet."
        />
      )}
      {files.length > 0 && (
        <ul className="divide-y divide-line">
          {files.map((file) => (
            <li
              key={file.exchangeId + ":" + file.ordinal}
              className="flex items-center justify-between gap-3 py-2"
            >
              <span
                id={`delivered-${file.exchangeId}-${file.ordinal}`}
                className="min-w-0 truncate"
                title={file.filename}
              >
                {file.filename + " · "}
                <span className="text-ui-meta text-ink-muted">
                  {dateTimeLabel(file.createdAt)}
                </span>
              </span>
              <Button
                size="sm"
                className="shrink-0"
                aria-describedby={`delivered-${file.exchangeId}-${file.ordinal}`}
                disabled={saving}
                onClick={() => void save(file)}
              >
                Save as…
              </Button>
            </li>
          ))}
        </ul>
      )}
      {loading && <Spinner inline label="Loading files…" />}
      {more && !loading && (
        <Button size="sm" onClick={() => setOffset(files.length)}>
          Show more
        </Button>
      )}
    </Dialog>
  );
}
