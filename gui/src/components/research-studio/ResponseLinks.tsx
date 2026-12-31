import { useEffect, useRef, useState } from "react";
import {
  projectClient,
  type Checkpoint,
  type ProjectRecord,
  type SnapshotPreview,
} from "../../lib/projectClient";
import { reference, type ContextItem } from "../../lib/deskClient";
import {
  studioClient,
  type ResponseRecord,
  type ResponseDecision,
} from "../../lib/studioClient";
import { researchDraftInstruction } from "../../lib/researchContext";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import SourceDiff from "../file-workspace/SourceDiff";
import { editStateLabel } from "../project-surface/shared";
import { plural } from "../../lib/format";
import { runOutcomeLabel } from "../../lib/workStatus";
import { Button, Fold, Notice, Select } from "../../ui";
import { useRevealOnError, type StudioProps } from "./shared";
import { useStudioAction } from "./useStudioAction";

function ChangeEvidence({
  workspaceId,
  change,
}: {
  workspaceId: string;
  change: ProjectRecord<Checkpoint>;
}) {
  const paths = [
    ...new Set([
      ...Object.keys(change.body.base),
      ...Object.keys(change.body.proposed),
    ]),
  ].filter(
    (path) => change.body.base[path]?.hash !== change.body.proposed[path]?.hash,
  );
  const [path, setPath] = useState(paths[0] ?? "");
  const [sides, setSides] = useState<(SnapshotPreview | null)[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setSides(null);
    setError("");
    void Promise.all(
      [change.body.base[path]?.hash, change.body.proposed[path]?.hash].map(
        (hash) =>
          hash
            ? projectClient.preview(workspaceId, hash)
            : Promise.resolve(null),
      ),
    )
      .then((value) => {
        if (live) setSides(value);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [workspaceId, change.id, change.revision, path]);
  return (
    <Fold title="Proposed change" detail={plural(paths.length, "file")}>
      <Select
        label="Change evidence file"
        size="sm"
        value={path}
        onChange={setPath}
        options={paths.map((path) => ({ value: path, label: path }))}
      />
      {error && (
        <Notice tone="error" role="alert" className="mt-2">
          Couldn’t show this change. {error}
        </Notice>
      )}
      {sides &&
        (sides.every((side) => !side || side.text != null) ? (
          <SourceDiff
            before={sides[0]?.text ?? ""}
            after={sides[1]?.text ?? ""}
          />
        ) : (
          <p>This file can’t be shown as text. Open it in Assistant edits.</p>
        ))}
    </Fold>
  );
}

export default function ResponseLinks({
  workspaceId,
  data,
  record,
  decision,
  onSaved,
  onRefresh,
  onAsk,
  onRelatedTarget,
}: Pick<
  StudioProps,
  "workspaceId" | "data" | "onRefresh" | "onAsk" | "onRelatedTarget"
> & {
  record: ProjectRecord<ResponseRecord>;
  decision: ResponseDecision;
  onSaved: (record: ProjectRecord<ResponseRecord>) => void;
}) {
  const { busy, error, run } = useStudioAction();
  const errorRef = useRevealOnError(error);
  // A task whose link was refused, as when the response changed elsewhere.
  // Pressing the button again links it instead of making a second one.
  const unlinked = useRef<{ response: string; task: string } | null>(null);
  const source = record.body.source;
  const clean =
    JSON.stringify(decision) === JSON.stringify(record.body.decision);
  const changes = decision.taskId
    ? data.changes.filter((change) => change.body.taskId === decision.taskId)
    : [];
  const applications = data.applications.filter((application) =>
    changes.some((change) => change.id === application.body.checkpointId),
  );
  const linked = data.applications.find(
    (application) => application.id === decision.applicationId,
  );
  const check = data.executions.find(
    (execution) => execution.id === decision.executionId,
  );
  const save = async (next: ResponseDecision) => {
    const saved = await studioClient.mutate(workspaceId, {
      action: "saveResponse",
      id: record.id,
      expectedRevision: record.revision,
      response: next,
    });
    onSaved(saved);
    await onRefresh();
  };
  const draftReply = async () => {
    const snapshot = await studioClient.mutate(workspaceId, {
      action: "responseContext",
      id: record.id,
      expectedRevision: record.revision,
    });
    const context: ContextItem[] = [
      { role: "supporting", object: reference(snapshot) },
    ];
    if (decision.manuscriptRevisionId) {
      const { revision } = await projectClient.read(
        workspaceId,
        decision.manuscriptRevisionId,
      );
      context.push({
        role: "main",
        object: {
          kind: "paper",
          id: revision.id,
          revision: revision.contentHash,
        },
      });
    }
    await onAsk?.(
      `Draft a reply to response ${decision.number} using its selected comment, decision, accepted change, and check receipts. Identify remaining work and unsupported claims. ${researchDraftInstruction}`,
      context,
    );
  };
  return (
    <section className="space-y-3" aria-label="Response evidence and work">
      {error && (
        <Notice ref={errorRef} tone="error" role="alert">
          {error}
        </Notice>
      )}
      <div className="flex flex-wrap gap-2">
        {decision.taskId ? (
          <Button onClick={() => onRelatedTarget?.("tasks", decision.taskId!)}>
            Open action item
          </Button>
        ) : (
          <Button
            disabled={busy || !clean}
            onClick={() =>
              void run(async () => {
                if (unlinked.current?.response !== record.id) {
                  const task = await projectClient.mutate(workspaceId, {
                    action: "createTask",
                    objective: `Respond to comment ${decision.number}: ${decision.intendedResponse || source.comment?.text || source.finding?.title || "Investigate the finding"}\nSource response: ${record.id}, revision ${record.revision}`,
                    anchorId: decision.evidenceAnchorIds[0] ?? null,
                    expectedOutputs: [
                      "Proposed manuscript change",
                      "Response draft",
                    ],
                    expectedChecks: decision.resolvingCheck
                      ? [decision.resolvingCheck]
                      : [],
                  });
                  unlinked.current = { response: record.id, task: task.id };
                }
                await save({ ...decision, taskId: unlinked.current.task });
                unlinked.current = null;
              })
            }
          >
            Create action item
          </Button>
        )}
        {onAsk && (
          <Button
            disabled={busy || !clean}
            onClick={() => void run(draftReply)}
          >
            Draft a reply
          </Button>
        )}
      </div>
      {!clean && (
        <p className="text-ui-meta text-ink-muted">Save this response first.</p>
      )}
      {changes.map((change) => (
        <div key={change.id} className="my-2">
          <div className="flex flex-wrap items-center gap-2">
            <Button onClick={() => onRelatedTarget?.("edits", change.id)}>
              Open in Assistant edits
            </Button>
            <span className="text-ui-meta text-ink-muted">
              {editStateLabel(change.body.state)}
            </span>
          </div>
          <ChangeEvidence workspaceId={workspaceId} change={change} />
        </div>
      ))}
      {applications
        .filter(
          (application) =>
            application.body.state === "applied" &&
            application.id !== decision.applicationId,
        )
        .map((application) => (
          <Button
            key={application.id}
            disabled={busy || !clean}
            onClick={() =>
              void run(() =>
                save({ ...decision, applicationId: application.id }),
              )
            }
          >
            Link accepted edit · {plural(application.body.files.length, "file")}
          </Button>
        ))}
      {linked && (
        <p className="text-ui-meta">
          Linked edit: {editStateLabel(linked.body.state)} ·{" "}
          {linked.body.files.map((file) => file.path).join(", ")}.{" "}
          {linked.body.checksValid
            ? "Checks match the accepted changes."
            : "Checks do not confirm the accepted changes. Inspect the results or rerun the checks."}
        </p>
      )}
      {check && (
        <Fold title="Check" detail={runOutcomeLabel(check.outcome)}>
          <p className="break-words font-mono text-ui-meta">
            {check.command.join(" ")}
          </p>
          <p className="text-ui-meta">
            The result covers this run’s inputs. It does not by itself answer
            the objection.
          </p>
        </Fold>
      )}
    </section>
  );
}
