import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { deskClient, type DeskRecord } from "../../lib/deskClient";
import type { ProjectHome, ProjectRecord } from "../../lib/projectClient";
import { studioClient } from "../../lib/studioClient";
import {
  projectIntegrations,
  type SubmissionSnapshot,
} from "../../lib/projectIntegrations";
import { Inspect } from "../research-studio/shared";
import { useStudioAction } from "../research-studio/useStudioAction";
import { plainLabel } from "../research-panel/format";
import { displayPath } from "../../lib/displayPath";
import { dateLabel } from "../../lib/time";
import { Button, Checkbox, TextField } from "../../ui";
import ActionError from "./ActionError";

const toggle = (values: string[], key: string) =>
  values.includes(key)
    ? values.filter((value) => value !== key)
    : [...values, key];
export default function ProjectSnapshots({
  workspaceId,
  data,
}: {
  workspaceId: string;
  data: ProjectHome;
}) {
  const [snapshots, setSnapshots] = useState<DeskRecord<SubmissionSnapshot>[]>(
    [],
  );
  const [title, setTitle] = useState("");
  const [files, setFiles] = useState<string[]>([]);
  const [revisions, setRevisions] = useState<string[]>([]);
  const [runs, setRuns] = useState<string[]>([]);
  const [evidence, setEvidence] = useState<ProjectRecord<unknown>[]>([]);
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
  const [failed, setFailed] = useState("Couldn't finish this.");
  const run = (lead: string, work: () => Promise<unknown>) => {
    setFailed(lead);
    return action.run(work);
  };
  const load = () =>
    void run("Couldn't load snapshots and evidence.", async () => {
      const [saved, builds, responses] = await Promise.all([
        deskClient.records<SubmissionSnapshot>(workspaceId, "submission"),
        studioClient.records(workspaceId, "build"),
        studioClient.records(workspaceId, "response"),
      ]);
      setSnapshots(saved);
      setEvidence([
        ...builds.filter(
          (build) =>
            (build.body as { recordType?: string }).recordType === "receipt",
        ),
        ...responses,
        ...data.applications,
      ]);
    });
  return (
    <section className="project-section space-y-3">
      <h3>Milestones and packages</h3>
      <p className="text-xs text-ink-muted">
        Save a fixed copy of what you share or submit.
      </p>
      <Button disabled={busy} onClick={load}>
        Load snapshots and evidence
      </Button>
      <ActionError lead={failed} error={error} />
      <details>
        <summary>New snapshot</summary>
        <div className="space-y-3 mt-3">
          <TextField
            label="Milestone name"
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            placeholder="Journal submission · November"
          />
          <fieldset>
            <legend>Saved document versions</legend>
            <p className="text-xs">
              Linked review references are included for selected versions.
              Select full review reports as files if needed.
            </p>
            {data.papers
              .filter((paper) => paper.revision)
              .map((paper) => (
                <Checkbox
                  key={paper.paper.id}
                  label={`${paper.paper.title} · ${paper.revision!.contentHash.slice(0, 12)}${
                    paper.revision!.inputKind === "source_tree"
                      ? " (reference only; select source files below)"
                      : ""
                  }`}
                  checked={revisions.includes(paper.revision!.id)}
                  onChange={() =>
                    setRevisions((ids) => toggle(ids, paper.revision!.id))
                  }
                />
              ))}
          </fieldset>
          <details>
            <summary>Select saved working files</summary>
            <p className="text-xs">
              Choose files to include. Save any drafts first.
            </p>
            <div className="max-h-64 overflow-auto">
              {data.inventory?.body.files
                .filter((file) => file.hash)
                .map((file) => (
                  <Checkbox
                    key={file.path}
                    label={`${file.path} · ${file.hash?.slice(0, 10)}`}
                    checked={files.includes(file.path)}
                    onChange={() =>
                      setFiles((paths) => toggle(paths, file.path))
                    }
                  />
                ))}
            </div>
          </details>
          <details>
            <summary>Select evidence and checks</summary>
            {evidence.map((record) => (
              <div key={record.id}>
                <Checkbox
                  label={`${plainLabel(record.kind)} · ${record.id} · version ${record.revision}`}
                  checked={selectedEvidence.includes(record.id)}
                  onChange={() =>
                    setSelectedEvidence((ids) => toggle(ids, record.id))
                  }
                />
                <Inspect
                  value={record.body}
                  label="Inspect included evidence"
                />
              </div>
            ))}
            {data.executions
              .filter(
                (execution) =>
                  !["running", "queued"].includes(execution.outcome),
              )
              .map((execution) => (
                <div key={execution.id}>
                  <Checkbox
                    label={`${execution.command.join(" ")} · ${plainLabel(execution.outcome)}`}
                    checked={runs.includes(execution.id)}
                    onChange={() => setRuns((ids) => toggle(ids, execution.id))}
                  />
                  <Inspect
                    value={{
                      inputs: execution.inputManifest,
                      outputs: execution.outputManifest,
                      validation: execution.validation,
                    }}
                    label="Inspect included check metadata"
                  />
                </div>
              ))}
          </details>
          <TextField
            multiline
            label="Handoff note"
            rows={10}
            value={handoff}
            onChange={(event) => setHandoff(event.target.value)}
          />
          <p className="text-xs">
            Includes {files.length} working files, {revisions.length} saved
            versions, {selectedEvidence.length} evidence records and{" "}
            {runs.length} checks, plus README.md, evidence.json, and a list of
            file hashes. Inspect selected metadata before sharing.
          </p>
          <Button
            disabled={busy || !title.trim()}
            onClick={() =>
              void run("Couldn't save the snapshot.", async () => {
                const chosen = Object.fromEntries(
                  files.map((path) => [
                    path,
                    data.inventory?.body.files.find(
                      (file) => file.path === path,
                    )?.hash ?? "",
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
                      .filter((record) => selectedEvidence.includes(record.id))
                      .map(({ id, kind, revision }) => ({
                        id,
                        kind,
                        revision,
                      })),
                    operationId: crypto.randomUUID(),
                  },
                );
                setSnapshots((old) => [snapshot, ...old]);
                setNotice(
                  `Saved ${snapshot.title}. Review its file list before exporting it.`,
                );
              })
            }
          >
            Save snapshot
          </Button>
        </div>
      </details>
      {snapshots.map((snapshot) => (
        <details key={snapshot.id}>
          <summary>
            {snapshot.title} · {dateLabel(snapshot.createdAt)}
          </summary>
          <p className="whitespace-pre-wrap text-sm">{snapshot.body.handoff}</p>
          <ul className="text-xs my-2">
            {snapshot.body.files.map((file) => (
              <li key={file.path}>
                {file.path} · {file.size} bytes · {file.hash.slice(0, 12)}
              </li>
            ))}
          </ul>
          <Button
            disabled={busy}
            onClick={() =>
              void run("Couldn't export the snapshot.", async () => {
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
        </details>
      ))}
      {notice && <p role="status">{notice}</p>}
    </section>
  );
}
