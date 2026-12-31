import { useEffect, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type { ArtifactEntry, ArtifactContent } from "../../lib/artifactTypes";
import ResponseBody from "./ResponseBody";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";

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
        if (alive) setError("Couldn’t load the saved outputs.");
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
        if (alive) setError("Couldn’t read this saved output.");
      });
    return () => {
      alive = false;
    };
  }, [runId, path, attempt]);
  const data = content?.path === path ? content.data : null;
  return (
    <div className="console-output">
      <div className="console-output-toolbar">
        <Select
          label="Saved output"
          size="sm"
          className="min-w-0 max-w-full"
          value={path}
          onChange={setPath}
          placeholder="No saved outputs"
          options={(files ?? []).map((file) => ({
            value: file.rel_path,
            label: file.label,
          }))}
        />
        <Button
          size="sm"
          variant="quiet"
          aria-pressed={source}
          onClick={() => setSource((value) => !value)}
        >
          Source
        </Button>
        <Button
          size="sm"
          disabled={!data?.text}
          onClick={async () => {
            if (data?.text && (await copyText(data.text))) setCopied(true);
          }}
        >
          {copied ? "Copied" : "Copy output"}
        </Button>
      </div>
      {error ? (
        <Notice
          tone="error"
          role="alert"
          className="m-3"
          action={
            <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      ) : !files ? (
        <Spinner label="Loading saved outputs…" />
      ) : files.length === 0 ? (
        <div className="p-3">
          <EmptyState
            compact
            title="This review has no saved model responses."
          />
        </div>
      ) : !data ? (
        <Spinner label="Loading the response…" />
      ) : (
        <div className="console-output-reader">
          {data.truncated && (
            <p role="status">
              This preview is shortened. Open the full response to read all of
              it.
            </p>
          )}
          {data.truncated && (
            <Button
              size="sm"
              onClick={() =>
                void artifactClient
                  .open({ runId, relPath: path })
                  .catch(() => setError("Couldn’t open this response."))
              }
            >
              Open full response
            </Button>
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
