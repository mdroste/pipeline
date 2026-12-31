import useLoaded from "../../hooks/useLoaded";
import { displayPath } from "../../lib/displayPath";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { taskClient } from "../../lib/taskClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function PaperInput({
  sessionId,
  value,
  onChange,
  onValidChange,
  onTooLongChange,
}: {
  sessionId: string;
  value: string;
  onChange: (path: string) => void;
  onValidChange: (valid: boolean) => void;
  /** Whether the paper has more text than a revision's prompt can include. */
  onTooLongChange?: (tooLong: boolean) => void;
}) {
  const [browsing, setBrowsing] = useState(false);
  const [directory, setDirectory] = useState("");
  const [file, setFile] = useState<{
    root: string;
    path: string;
    name: string;
  } | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const session = useRef(sessionId);
  session.current = sessionId;
  const saved = useRef(onChange);
  saved.current = onChange;
  useEffect(() => {
    setDirectory("");
    setBrowsing(false);
  }, [sessionId]);
  useEffect(() => {
    let alive = true;
    setFile(null);
    setError("");
    onValidChange(!value);
    onTooLongChange?.(false);
    if (value && !sessionId) setError("Choose a project conversation first.");
    if (value && sessionId)
      void taskClient
        .validateInputFile(sessionId, value)
        .then((next) => {
          if (!alive) return;
          setFile(next);
          onValidChange(true);
          onTooLongChange?.(next.textTooLong ?? false);
          // Browse gives a full path. The automation keeps the one inside the
          // folder, which also names the file in a review copy.
          if (next.path !== value) saved.current(next.path);
        })
        .catch((e) => {
          if (alive) setError(workbenchErrorMessage(e));
        });
    return () => {
      alive = false;
    };
  }, [sessionId, value, attempt, onValidChange, onTooLongChange]);
  const { value: listing, error: listError } = useLoaded(
    browsing && sessionId
      ? JSON.stringify([sessionId, directory, attempt])
      : null,
    () => taskClient.inputFiles(sessionId, directory),
  );
  async function browse() {
    const selectedSession = sessionId;
    try {
      const chosen = await open({
        multiple: false,
        directory: false,
        defaultPath: file?.root,
        title: "Choose a paper in the conversation folder",
      });
      if (typeof chosen === "string" && session.current === selectedSession)
        onChange(chosen);
    } catch (e) {
      if (session.current === selectedSession)
        setError(workbenchErrorMessage(e));
    }
  }
  return (
    <div className="task-paper-input">
      <div className="ui-actions">
        <Button
          size="sm"
          disabled={!sessionId}
          aria-expanded={browsing}
          onClick={() => setBrowsing(!browsing)}
        >
          Choose from project files
        </Button>
        <Button size="sm" disabled={!sessionId} onClick={() => void browse()}>
          Browse…
        </Button>
        {value && (
          <Button size="sm" onClick={() => onChange("")}>
            Clear file
          </Button>
        )}
      </div>
      {!sessionId && (
        <p className="ui-muted">Choose a project conversation first.</p>
      )}
      {browsing && (
        <div
          className="task-file-picker"
          role="group"
          aria-label="Project files"
        >
          <p>{directory || "Conversation folder"}</p>
          {directory && (
            <Button
              size="sm"
              onClick={() =>
                setDirectory(directory.split("/").slice(0, -1).join("/"))
              }
            >
              Up one folder
            </Button>
          )}
          {!listing && !listError && <Spinner inline label="Loading files…" />}
          {listing && (
            <ul>
              {listing.entries
                .filter(
                  (entry) => entry.kind === "file" || entry.kind === "folder",
                )
                .map((entry) => (
                  <li key={entry.path}>
                    <Button
                      size="sm"
                      variant="quiet"
                      align="start"
                      block
                      onClick={() => {
                        if (entry.kind === "folder") setDirectory(entry.path);
                        else {
                          onChange(entry.path);
                          setBrowsing(false);
                        }
                      }}
                    >
                      {entry.kind === "folder" ? `${entry.name}/` : entry.name}
                    </Button>
                  </li>
                ))}
            </ul>
          )}
          {listing?.entries.length === 0 && (
            <EmptyState compact title="This folder is empty." />
          )}
          {listing?.truncated && (
            <p>Some files are omitted. Use Browse to choose a file.</p>
          )}
          {listError && (
            <Notice
              variant="inline"
              tone="error"
              role="alert"
              action={
                <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
                  Retry files
                </Button>
              }
            >
              {listError}
            </Notice>
          )}
        </div>
      )}
      {file && (
        <div role="status">
          <strong>{file.name}</strong>
          <p className="ui-muted">
            {displayPath(file.root)} · {file.path}
          </p>
        </div>
      )}
      {value && !file && !error && <Spinner inline label="Checking file…" />}
      {error && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      )}
      <Fold title="Enter a path (advanced)">
        <TextField
          label="File within the conversation’s folder"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder="papers/draft.pdf"
        />
      </Fold>
    </div>
  );
}
