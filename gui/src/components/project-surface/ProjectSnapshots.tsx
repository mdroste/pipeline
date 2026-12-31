import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { deskClient, type DeskRecord } from "../../lib/deskClient";
import type {
  Application,
  ProjectHome,
  ProjectRecord,
} from "../../lib/projectTypes";
import { studioClient } from "../../lib/studioClient";
import {
  projectIntegrations,
  type SubmissionSnapshot,
} from "../../lib/projectIntegrations";
import type {
  BuildReceipt,
  BuildRecord,
  ResponseRecord,
} from "../../lib/studioTypes";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import { CopyDetails, manifestPaths } from "../research-studio/shared";
import { useStudioAction } from "../research-studio/useStudioAction";
import { displayPath } from "../../lib/displayPath";
import { formatBytes, plural } from "../../lib/format";
import { dateLabel, dateTimeLabel } from "../../lib/time";
import { runOutcomeLabel } from "../../lib/workStatus";
import {
  Button,
  Checkbox,
  EmptyState,
  Fact,
  Facts,
  Fold,
  TextField,
} from "../../ui";
import ActionError from "./ActionError";
import { ownSave } from "./edits/labels";
import { Card } from "./shared";

const toggle = (values: string[], key: string) =>
  values.includes(key)
    ? values.filter((value) => value !== key)
    : [...values, key];

/** A record a snapshot can include, with what tells it apart from the others. */
type Evidence =
  | { kind: "build"; record: ProjectRecord<BuildReceipt> }
  | { kind: "response"; record: ProjectRecord<ResponseRecord> }
  | { kind: "edit"; record: ProjectRecord<Application> };

const shorten = (text: string) =>
  text.length > 80 ? `${text.slice(0, 80).trimEnd()}…` : text;

const responseTitle = ({ source, decision }: ResponseRecord) =>
  shorten(
    source.finding?.title ??
      source.comment?.text ??
      `Comment ${decision.number}`,
  );

function evidenceLabel({ kind, record }: Evidence): string {
  const when = dateTimeLabel(record.updatedAt);
  if (kind === "build")
    return `Manuscript build · ${runOutcomeLabel(record.body.outcome)} · ${when}`;
  if (kind === "response")
    return `Response · ${responseTitle(record.body)} · ${when}`;
  return `${ownSave(record.body) ? "Your save" : "Accepted edit"} · ${plural(record.body.files.length, "file")} · ${when}`;
}

function EvidenceFacts({ kind, record }: Evidence) {
  if (kind === "build")
    return (
      <Facts>
        <Fact label="Files read">
          {plural(manifestPaths(record.body.sourceManifest).length, "file")}
        </Fact>
        <Fact label="Errors and warnings">
          {record.body.diagnostics.length || "None"}
        </Fact>
        <Fact label="PDF">{record.body.pdf ? "Saved" : "None"}</Fact>
      </Facts>
    );
  if (kind === "response")
    return (
      <Facts>
        <Fact label="Imported from">
          {record.body.source.finding ? "Review" : "Report"}
        </Fact>
        <Fact label="Original number">{record.body.decision.number}</Fact>
        <Fact label="Draft">{record.body.decision.draft || "None"}</Fact>
      </Facts>
    );
  return (
    <Facts>
      <Fact label="Files">
        {record.body.files.map((file) => file.path).join(", ")}
      </Fact>
    </Facts>
  );
}

/** A run's files, by path; "None" when it named none. */
const runFiles = (manifest: unknown) =>
  manifestPaths(manifest).join(", ") || "None";

function RunFacts({ run }: { run: ResearchExecution }) {
  return (
    <Facts>
      <Fact label="Ended">{dateTimeLabel(run.endedAt) || "Not recorded"}</Fact>
      <Fact label="Input files">{runFiles(run.inputManifest)}</Fact>
      <Fact label="Output files">{runFiles(run.outputManifest)}</Fact>
    </Facts>
  );
}

/** Named versions of the project, saved with the files and records behind
 * them, for a submission or a handoff. */
export default function ProjectSnapshots({
  workspaceId,
  data,
}: {
  workspaceId: string;
  data: ProjectHome;
}) {
  // Null until the researcher asks for them.
  const [snapshots, setSnapshots] = useState<
    DeskRecord<SubmissionSnapshot>[] | null
  >(null);
  const [title, setTitle] = useState("");
  const [files, setFiles] = useState<string[]>([]);
  const [revisions, setRevisions] = useState<string[]>([]);
  const [runs, setRuns] = useState<string[]>([]);
  const [evidence, setEvidence] = useState<Evidence[]>([]);
  const [selectedEvidence, setSelectedEvidence] = useState<string[]>([]);
  const [handoff, setHandoff] = useState(
    () =>
      `## Question\n\n${data.notes
        .filter((note) => note.state === "accepted" && note.kind === "question")
        .map((note) => note.body)
        .join("\n\n")}\n\n## Accepted decisions\n\n${data.notes
        .filter((note) => note.state === "accepted" && note.kind === "decision")
        .map((note) => note.body)
        .join("\n\n")}\n\n## Remaining work\n\n${data.tasks
        .filter((task) => ["open", "investigating"].includes(task.body.status))
        .map((task) => `- ${task.body.objective}`)
        .join("\n")}\n\n## Reproduce outputs\n\n`,
  );
  const [notice, setNotice] = useState("");
  const action = useStudioAction();
  const { busy, error } = action;
  // What the last action was, so a failure can say what didn't happen.
  const [failed, setFailed] = useState("Couldn’t finish this.");
  const run = (lead: string, work: () => Promise<unknown>) => {
    setFailed(lead);
    return action.run(work);
  };
  const load = () =>
    void run("Couldn’t load the snapshots.", async () => {
      const [saved, builds, responses] = await Promise.all([
        deskClient.records<SubmissionSnapshot>(workspaceId, "submission"),
        studioClient.records(workspaceId, "build"),
        studioClient.records(workspaceId, "response"),
      ]);
      setSnapshots(saved);
      setEvidence([
        ...builds
          .filter(
            (build): build is ProjectRecord<BuildReceipt> =>
              (build.body as BuildRecord | BuildReceipt).recordType ===
              "receipt",
          )
          .map((record) => ({ kind: "build" as const, record })),
        ...responses.map((record) => ({ kind: "response" as const, record })),
        ...data.applications.map((record) => ({
          kind: "edit" as const,
          record,
        })),
      ]);
    });
  return (
    <Card
      title="Snapshots"
      action={
        <Button size="sm" disabled={busy} onClick={load}>
          {snapshots ? "Refresh" : "Show saved snapshots"}
        </Button>
      }
    >
      <ActionError lead={failed} error={error} />
      {snapshots?.length === 0 && (
        <EmptyState compact title="No snapshots yet." />
      )}
      {snapshots?.map((snapshot) => (
        <Fold
          key={snapshot.id}
          title={snapshot.title}
          detail={
            <span title={dateTimeLabel(snapshot.createdAt)}>
              {dateLabel(snapshot.createdAt)}
            </span>
          }
        >
          <p className="whitespace-pre-wrap text-ui-body">
            {snapshot.body.handoff}
          </p>
          <ul className="text-ui-meta">
            {snapshot.body.files.map((file) => (
              <li key={file.path}>
                <span title={file.hash}>
                  {file.path} · {formatBytes(file.size)}
                </span>
              </li>
            ))}
          </ul>
          <Button
            disabled={busy}
            onClick={() =>
              void run("Couldn’t export the snapshot.", async () => {
                const path = await save({
                  defaultPath: `${snapshot.title.replace(/[^a-zA-Z0-9_-]/g, "-")}.zip`,
                  filters: [{ name: "ZIP package", extensions: ["zip"] }],
                });
                if (!path) return;
                await projectIntegrations.exportSubmission(
                  workspaceId,
                  snapshot.id,
                  snapshot.contentHash,
                  path,
                );
                setNotice(`Exported to ${displayPath(path)}.`);
              })
            }
          >
            Export this snapshot
          </Button>
        </Fold>
      ))}
      <Fold
        title="New snapshot"
        onToggle={(open) => {
          // Its choices of evidence come with the saved snapshots.
          if (open && !snapshots && !busy) load();
        }}
      >
        <TextField
          label="Snapshot name"
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          placeholder="Journal submission · November"
        />
        <fieldset>
          <legend>Saved document versions</legend>
          <p className="text-ui-meta">
            Linked review references are included for selected versions. Select
            full review reports as files if needed.
          </p>
          {data.papers
            .filter((paper) => paper.revision)
            .map((paper) => (
              <Checkbox
                key={paper.paper.id}
                label={
                  <span title={paper.revision!.contentHash}>
                    {paper.paper.title} ·{" "}
                    {dateTimeLabel(paper.revision!.capturedAt)}
                    {paper.revision!.inputKind === "source_tree" &&
                      " (reference only, select its source files below)"}
                  </span>
                }
                checked={revisions.includes(paper.revision!.id)}
                onChange={() =>
                  setRevisions((ids) => toggle(ids, paper.revision!.id))
                }
              />
            ))}
        </fieldset>
        <Fold
          title="Select saved working files"
          detail={
            data.inventory &&
            `as of ${dateTimeLabel(data.inventory.body.capturedAt)}`
          }
        >
          <p className="text-ui-meta">
            Choose files to include. Save any drafts first.
          </p>
          <div className="max-h-64 overflow-auto">
            {data.inventory?.body.files
              .filter((file) => file.hash)
              .map((file) => (
                <Checkbox
                  key={file.path}
                  label={
                    <span title={file.hash ?? undefined}>
                      {file.path} · {formatBytes(file.size)}
                    </span>
                  }
                  checked={files.includes(file.path)}
                  onChange={() => setFiles((paths) => toggle(paths, file.path))}
                />
              ))}
          </div>
        </Fold>
        <Fold title="Select evidence and checks">
          {evidence.map((item) => (
            <div key={item.record.id}>
              <Checkbox
                label={
                  <span
                    title={`${item.record.id}, version ${item.record.revision}`}
                  >
                    {evidenceLabel(item)}
                  </span>
                }
                checked={selectedEvidence.includes(item.record.id)}
                onChange={() =>
                  setSelectedEvidence((ids) => toggle(ids, item.record.id))
                }
              />
              <Fold variant="quiet" title="Details" className="pl-5">
                <EvidenceFacts {...item} />
                <CopyDetails value={item.record.body} />
              </Fold>
            </div>
          ))}
          {data.executions
            .filter(
              (execution) => !["running", "queued"].includes(execution.outcome),
            )
            .map((execution) => (
              <div key={execution.id}>
                <Checkbox
                  label={`${execution.command.join(" ")} · ${runOutcomeLabel(execution.outcome)} · ${dateTimeLabel(execution.createdAt)}`}
                  checked={runs.includes(execution.id)}
                  onChange={() => setRuns((ids) => toggle(ids, execution.id))}
                />
                <Fold variant="quiet" title="Details" className="pl-5">
                  <RunFacts run={execution} />
                  <CopyDetails
                    value={{
                      inputs: execution.inputManifest,
                      outputs: execution.outputManifest,
                      validation: execution.validation,
                    }}
                  />
                </Fold>
              </div>
            ))}
        </Fold>
        <TextField
          multiline
          label="Handoff note"
          rows={10}
          value={handoff}
          onChange={(event) => setHandoff(event.target.value)}
        />
        <p className="text-ui-meta">
          Includes {plural(files.length, "working file")},{" "}
          {plural(revisions.length, "saved version")},{" "}
          {plural(selectedEvidence.length, "evidence record")}, and{" "}
          {plural(runs.length, "check")}, plus README.md, evidence.json, and a
          list of file hashes. Check the details of what you select before
          sharing.
        </p>
        <Button
          disabled={busy || !title.trim()}
          onClick={() =>
            void run("Couldn’t save the snapshot.", async () => {
              const chosen = Object.fromEntries(
                files.map((path) => [
                  path,
                  data.inventory?.body.files.find((file) => file.path === path)
                    ?.hash ?? "",
                ]),
              );
              const snapshot = await projectIntegrations.captureSubmission(
                workspaceId,
                {
                  title,
                  handoff,
                  files: chosen,
                  revisions,
                  executions: runs,
                  records: evidence
                    .map((item) => item.record)
                    .filter((record) => selectedEvidence.includes(record.id))
                    .map(({ id, kind, revision }) => ({
                      id,
                      kind,
                      revision,
                    })),
                  operationId: crypto.randomUUID(),
                },
              );
              setSnapshots((old) => old && [snapshot, ...old]);
              setNotice(
                `Saved ${snapshot.title}. Review its file list before exporting it.`,
              );
            })
          }
        >
          Save snapshot
        </Button>
      </Fold>
      {notice && <p role="status">{notice}</p>}
    </Card>
  );
}
