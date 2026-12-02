import { useEffect, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type { ArtifactEntry, ArtifactContent } from "../../lib/artifactTypes";
import ResponseBody from "./ResponseBody";

/** Manifest first, then only the selected response. Keyed by runId by the caller. */
export default function SavedResponses({
  runId,
  copyText,
}: {
  runId: string;
  copyText: (text: string) => Promise<boolean>;
}) {
  const [files, setFiles] = useState<ArtifactEntry[] | null>(null);
  const [path, setPath] = useState("");
  const [content, setContent] = useState<{
    path: string;
    data: ArtifactContent;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [source, setSource] = useState(false);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    let alive = true;
    setError(null);
    artifactClient
      .manifest(runId)
      .then((manifest) => {
        if (!alive) return;
        const outputs = manifest.artifacts.filter((file) =>
          /(^|\/)agent-responses\//.test(file.rel_path),
        );
        const available = outputs.length
          ? outputs
          : manifest.artifacts.filter(
              (file) =>
                /^(steps|merges|synthesis)\//.test(file.rel_path) &&
                ["markdown", "json", "text"].includes(file.kind),
            );
        setFiles(available);
        setPath((previous) =>
          available.some((file) => file.rel_path === previous)
            ? previous
            : (available[0]?.rel_path ?? ""),
        );
      })
      .catch(() => {
        if (alive) setError("Could not load saved responses.");
      });
    return () => {
      alive = false;
    };
  }, [runId, attempt]);
  useEffect(() => {
    if (!path) return;
    let alive = true;
    setContent(null);
    setError(null);
    setCopied(false);
    artifactClient
      .read(runId, path)
      .then((data) => {
        if (alive) setContent({ path, data });
      })
      .catch(() => {
        if (alive) setError("Could not read this saved response.");
      });
    return () => {
      alive = false;
    };
  }, [runId, path, attempt]);
  const data = content?.path === path ? content.data : null;
  return (
    <div className="console-output">
      <div className="console-output-toolbar">
        <select
          aria-label="Saved response"
          value={path}
          onChange={(e) => setPath(e.target.value)}
        >
          {files?.map((file) => (
            <option key={file.rel_path} value={file.rel_path}>
              {file.label}
            </option>
          ))}
        </select>
        <button
          aria-pressed={source}
          onClick={() => setSource((value) => !value)}
        >
          Source
        </button>
        <button
          disabled={!data?.text}
          onClick={async () => {
            if (data?.text && (await copyText(data.text))) setCopied(true);
          }}
        >
          {copied ? "Copied" : "Copy output"}
        </button>
      </div>
      {error ? (
        <div className="console-output-empty" role="alert">
          {error}{" "}
          <button onClick={() => setAttempt((n) => n + 1)}>Retry</button>
        </div>
      ) : !files ? (
        <p className="console-output-empty" role="status">
          Loading saved responses…
        </p>
      ) : files.length === 0 ? (
        <p className="console-output-empty">
          This review has no saved model responses. Older reviews may only
          contain their report and activity log in Review history.
        </p>
      ) : !data ? (
        <p className="console-output-empty" role="status">
          Loading response…
        </p>
      ) : (
        <div className="console-output-reader">
          {data.truncated && (
            <p role="status">
              This saved response preview is truncated. Open the artifact for
              the full file.
            </p>
          )}
          {data.truncated && (
            <button
              onClick={() =>
                void artifactClient
                  .open({ runId, relPath: path })
                  .catch(() => setError("Could not open this response."))
              }
            >
              Open full response
            </button>
          )}
          <ResponseBody
            key={path}
            text={data.text ?? "No text output was saved."}
            source={source}
            journal
          />
        </div>
      )}
    </div>
  );
}
