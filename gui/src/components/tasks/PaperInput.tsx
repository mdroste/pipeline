import { displayPath } from "../../lib/displayPath";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { taskClient } from "../../lib/taskClient";
import type { FileListing } from "../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function PaperInput({
  sessionId,
  value,
  onChange,
  onValidChange,
}: {
  sessionId: string;
  value: string;
  onChange: (path: string) => void;
  onValidChange: (valid: boolean) => void;
}) {
  const [browsing, setBrowsing] = useState(false);
  const [directory, setDirectory] = useState("");
  const [listing, setListing] = useState<FileListing | null>(null);
  const [file, setFile] = useState<{
    root: string;
    path: string;
    name: string;
  } | null>(null);
  const [error, setError] = useState("");
  const [listError, setListError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const session = useRef(sessionId);
  session.current = sessionId;
  const saved = useRef(onChange);
  saved.current = onChange;
  useEffect(() => {
    setDirectory("");
    setListing(null);
    setBrowsing(false);
  }, [sessionId]);
  useEffect(() => {
    let alive = true;
    setFile(null);
    setError("");
    onValidChange(!value);
    if (value && !sessionId) setError("Select a conversation first.");
    if (value && sessionId)
      void taskClient
        .validateInputFile(sessionId, value)
        .then((next) => {
          if (!alive) return;
          setFile(next);
          onValidChange(true);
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
  }, [sessionId, value, attempt, onValidChange]);
  useEffect(() => {
    let alive = true;
    setListing(null);
    setListError("");
    if (browsing && sessionId)
      void taskClient
        .inputFiles(sessionId, directory)
        .then((next) => {
          if (alive) setListing(next);
        })
        .catch((e) => {
          if (alive) setListError(workbenchErrorMessage(e));
        });
    return () => {
      alive = false;
    };
  }, [sessionId, directory, browsing, attempt]);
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
      <div className="task-actions">
        <button
          className="ui-button ui-button--sm"
          type="button"
          disabled={!sessionId}
          aria-expanded={browsing}
          onClick={() => setBrowsing(!browsing)}
        >
          Choose from project files
        </button>
        <button
          className="ui-button ui-button--sm"
          type="button"
          disabled={!sessionId}
          onClick={() => void browse()}
        >
          Browse…
        </button>
        {value && (
          <button
            className="ui-button ui-button--sm"
            type="button"
            onClick={() => onChange("")}
          >
            Clear file
          </button>
        )}
      </div>
      {!sessionId && (
        <p className="task-muted">
          Select a conversation to choose its input file.
        </p>
      )}
      {browsing && (
        <div className="task-file-picker" aria-label="Project files">
          <p>{directory || "Conversation folder"}</p>
          {directory && (
            <button
              className="ui-button ui-button--sm"
              type="button"
              onClick={() =>
                setDirectory(directory.split("/").slice(0, -1).join("/"))
              }
            >
              Up one folder
            </button>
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
                    <button
                      className="ui-button ui-button--sm"
                      type="button"
                      onClick={() => {
                        if (entry.kind === "folder") setDirectory(entry.path);
                        else {
                          onChange(entry.path);
                          setBrowsing(false);
                        }
                      }}
                    >
                      {entry.kind === "folder" ? `${entry.name}/` : entry.name}
                    </button>
                  </li>
                ))}
            </ul>
          )}
          {listing?.entries.length === 0 && <p>This folder is empty.</p>}
          {listing?.truncated && (
            <p>Some files are omitted. Use Browse to choose a file.</p>
          )}
          {listError && (
            <p role="alert">
              {listError}{" "}
              <button
                className="ui-button ui-button--sm"
                type="button"
                onClick={() => setAttempt((n) => n + 1)}
              >
                Retry files
              </button>
            </p>
          )}
        </div>
      )}
      {file && (
        <div role="status">
          <strong>{file.name}</strong>
          <p className="task-muted">
            {displayPath(file.root)} · {file.path}
          </p>
        </div>
      )}
      {value && !file && !error && <p role="status">Checking file…</p>}
      {error && (
        <Notice
          tone="error"
          role="alert"
          action={
            <button
              className="ui-button ui-button--sm"
              type="button"
              onClick={() => setAttempt((n) => n + 1)}
            >
              Retry
            </button>
          }
        >
          {error}
        </Notice>
      )}
      <details className="task-disclosure">
        <summary>Enter a path (advanced)</summary>
        <label className="task-field">
          File within the conversation’s folder
          <input
            className="ui-input"
            value={value}
            onChange={(e) => onChange(e.target.value)}
            placeholder="papers/draft.pdf"
          />
        </label>
      </details>
    </div>
  );
}
