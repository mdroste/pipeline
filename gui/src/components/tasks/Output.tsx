/** One step's output in Activity: its text, the file it saved, and the review
 * it ran. Identifiers and the raw record are in the pane's Technical
 * details; the final files are also listed under Results. */
import { useState } from "react";
import type { Json, Receipt } from "../../lib/taskTypes";
import { taskClient } from "../../lib/taskClient";
import { router } from "../../lib/router";
import Button from "../../ui/Button";
import Spinner from "../../ui/Spinner";
import { RecordView } from "./TechnicalDetails";
import { workbenchErrorMessage } from "../../lib/workbenchError";

const record = (v: Json | undefined) =>
  v && typeof v === "object" && !Array.isArray(v) ? v : null;

/** What a step's output holds, read the same way by Activity and Results. */
export function outputParts(v: Json) {
  const object = record(v);
  const result = record(object?.result) ?? object;
  const artifact = record(result?.reviewedArtifact) ?? result;
  return {
    result,
    filename: typeof artifact?.filename === "string" ? artifact.filename : null,
    text:
      typeof v === "string"
        ? v
        : typeof result?.answer === "string"
          ? result.answer
          : typeof result?.summary === "string"
            ? result.summary
            : typeof result?.text === "string"
              ? result.text
              : null,
    /** A file or folder the step saved, which Save as… can copy out. */
    saved: Boolean(
      result &&
      (result.kind === "artifact" ||
        result.kind === "artifactTree" ||
        result.reviewedArtifact),
    ),
    reviewRunId: typeof result?.runId === "string" ? result.runId : null,
  };
}

export default function Output({
  receipt,
  runId,
  onError,
}: {
  receipt: Receipt;
  runId: string;
  onError: (error: string) => void;
}) {
  const [full, setFull] = useState<{ value: Json } | null>(null);
  const [loading, setLoading] = useState(false);
  // The receipt holds a preview; Full output loads the whole value once.
  const { result, filename, text, saved, reviewRunId } = outputParts(
    receipt.output,
  );
  const whole = full ? outputParts(full.value) : null;
  async function load() {
    if (full || loading) return;
    setLoading(true);
    try {
      setFull({
        value: await taskClient.stepOutput(
          runId,
          receipt.address,
          receipt.operation,
        ),
      });
    } catch (e) {
      onError(workbenchErrorMessage(e));
    } finally {
      setLoading(false);
    }
  }
  return (
    <>
      {text && (
        <p className="task-output-summary">
          {text.length > 700 ? `${text.slice(0, 700)}…` : text}
        </p>
      )}
      {filename && (
        <p>
          <strong>{filename}</strong>
        </p>
      )}
      <div className="task-actions">
        {saved && (
          <Button
            size="sm"
            onClick={() =>
              void taskClient
                .artifact(runId, receipt.address, receipt.operation)
                .catch((e) => onError(workbenchErrorMessage(e)))
            }
          >
            Save paper…
          </Button>
        )}
        {reviewRunId && (
          <Button
            size="sm"
            onClick={() =>
              router.navigate({ page: "history", runId: reviewRunId })
            }
          >
            Open review · {receipt.label}
          </Button>
        )}
      </div>
      {result?.highPriorityCount !== undefined && (
        <p>
          {String(result.highPriorityCount)} high-priority findings ·{" "}
          {result.complete === true
            ? "Complete review"
            : "Review has limitations"}
        </p>
      )}
      <details
        className="task-disclosure"
        onToggle={(e) => {
          if (e.currentTarget.open) void load();
        }}
      >
        <summary>Full output</summary>
        {loading && <Spinner inline label="Loading output…" />}
        {full &&
          (whole?.text ? (
            <p className="task-output-summary">{whole.text}</p>
          ) : (
            <RecordView value={full.value} />
          ))}
      </details>
    </>
  );
}
