import { useEffect, useRef, useState } from "react";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { open } from "@tauri-apps/plugin-dialog";
import {
  studioClient,
  type FindingPreview,
  type ResponseRecord,
  type ResponseDecision,
  type ReportComment,
  type ResponseExport,
} from "../../lib/studioClient";
import type { ProjectRecord } from "../../lib/projectClient";
import { researchClient } from "../../lib/workbench/researchClient";
import ResponseLinks from "./ResponseLinks";
import type { RunSummary } from "../../lib/reviewTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import useReopenCount from "../../hooks/useReopenCount";
import useReveal from "../../hooks/useReveal";
import ReportIssueLink from "../ReportIssueLink";
import { plainLabel } from "../research-panel/format";
import { fileName } from "../../lib/format";
import { dateTimeLabel } from "../../lib/time";
import { Button, Checkbox, EmptyState, Notice, TextField } from "../../ui";
import {
  panel,
  Text,
  Select,
  Field,
  Inspect,
  exportText,
  useDraftGuard,
  useRevealOnError,
  type StudioProps,
} from "./shared";
import { useStudioAction } from "./useStudioAction";
const categories = [
  "observed_error",
  "unresolved_objection",
  "missing_robustness",
  "omitted_source",
  "unclear_exposition",
  "optional_extension",
];
export default function Responses({
  workspaceId,
  data,
  onRefresh,
  onDocument,
  onReviewHandoff,
  active,
  responseTargetId,
  responseTargetRequest = 0,
  onResponseOpen,
  onAsk,
  onRelatedTarget,
}: StudioProps) {
  const [records, setRecords] = useState<ProjectRecord<ResponseRecord>[]>([]);
  const [selected, setSelected] = useState("");
  const [decision, setDecision] = useState<ResponseDecision | null>(null);
  const decisionGuard = useDraftGuard(decision);
  const [checked, setChecked] = useState<string[]>([]);
  const [history, setHistory] = useState<unknown[]>([]);
  const [letter, setLetter] = useState<ResponseExport | null>(null);
  const [format, setFormat] = useState("markdown");
  const { error, busy, run, setError } = useStudioAction();
  const errorRef = useRevealOnError(error);
  const [bridge, setBridge] = useState(false);
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [runId, setRunId] = useState("");
  const [findingPreview, setFindingPreview] = useState<FindingPreview | null>(
    null,
  );
  const [findingIds, setFindingIds] = useState<string[]>([]);
  const [report, setReport] = useState("");
  const [comments, setComments] = useState<ReportComment[]>([]);
  const [splitNotice, setSplitNotice] = useState("");
  const [commentIds, setCommentIds] = useState<number[]>([]);
  const [changedAnchors, setChangedAnchors] = useState<string[]>([]);
  const [dependencies, setDependencies] = useState<string[]>([]);
  const refresh = async () =>
    setRecords(await studioClient.records(workspaceId, "response"));
  const reopened = useReopenCount(active);
  useEffect(() => {
    let disposed = false;
    void studioClient
      .records(workspaceId, "response")
      .then((v) => {
        if (!disposed) setRecords(v);
      })
      .catch((e) => {
        if (!disposed) setError(workbenchErrorMessage(e));
      });
    return () => {
      disposed = true;
    };
  }, [workspaceId, setError, reopened]);
  const current = records.find((r) => r.id === selected);
  const decisionForm = useReveal<HTMLDivElement>();
  const openResponse = (record: ProjectRecord<ResponseRecord>) =>
    decisionGuard.replace("response", () => {
      decisionGuard.markSaved(record.body.decision);
      setSelected(record.id);
      setDecision(record.body.decision);
      setHistory([]);
      decisionForm.reveal();
      onResponseOpen?.(record.id, `Response ${record.body.decision.number}`);
    });
  const handledTarget = useRef("");
  useEffect(() => {
    if (active === false || !responseTargetId) return;
    const request = JSON.stringify([
      workspaceId,
      responseTargetId,
      responseTargetRequest,
    ]);
    if (handledTarget.current === request) return;
    const target = records.find((record) => record.id === responseTargetId);
    if (target) {
      handledTarget.current = request;
      openResponse(target);
    }
  }, [active, workspaceId, responseTargetId, responseTargetRequest, records]);
  // A preview answers for this selection, format and these saved decisions only.
  const letterInputs = JSON.stringify([
    format,
    checked,
    records.filter((r) => checked.includes(r.id)).map((r) => r.revision),
  ]);
  const latestLetterInputs = useRef(letterInputs);
  latestLetterInputs.current = letterInputs;
  useEffect(() => setLetter(null), [letterInputs]);
  const set = (
    key: keyof ResponseDecision,
    value: ResponseDecision[keyof ResponseDecision],
  ) => setDecision((d) => (d ? { ...d, [key]: value } : null));
  const loadPreview = (p: FindingPreview) => {
    setFindingPreview(p);
    setFindingIds(p.package.findings.map((f) => f.id));
  };
  const toggle = (list: string[], id: string) =>
    list.includes(id) ? list.filter((i) => i !== id) : [...list, id];
  return (
    <div className="space-y-5">
      {error && (
        <Notice ref={errorRef} tone="error" role="alert">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      <div className="project-section-row grid gap-4 lg:grid-cols-2">
        <section className={panel}>
          <h2 className="font-semibold">Import referee or editor comments</h2>
          <Button
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const path = await open({
                  multiple: false,
                  directory: false,
                  filters: [
                    {
                      name: "Reports",
                      extensions: ["pdf", "docx", "md", "txt"],
                    },
                  ],
                });
                if (typeof path !== "string") return;
                const p = await researchClient.importPaper({
                  workspaceId,
                  paperId: null,
                  title: fileName(path),
                  role: "other",
                  path,
                  operationId: `report-${crypto.randomUUID()}`,
                });
                setReport(p.revision!.id);
                await onRefresh();
              })
            }
          >
            Import local report
          </Button>
          <Select
            label="Report revision"
            value={report}
            onChange={(v) => {
              setReport(v);
              setComments([]);
              setSplitNotice("");
            }}
            options={data.papers.flatMap((p) =>
              p.revision
                ? [{ value: p.revision.id, label: p.paper.title }]
                : [],
            )}
          />
          <Button
            disabled={!report || busy}
            onClick={() =>
              void run(async () => {
                const preview = await studioClient.report(workspaceId, report);
                setComments(preview.comments);
                setCommentIds(preview.comments.map((_, i) => i));
                setSplitNotice(
                  preview.paragraphs > preview.comments.length
                    ? `This report has ${preview.paragraphs} paragraphs. An import holds ${preview.comments.length}, so the rest are left out.`
                    : "",
                );
              })
            }
          >
            Preview paragraph split
          </Button>
          <p className="text-xs text-ink-muted">
            {splitNotice && `${splitNotice} `}Check the numbering and choose
            which comments to keep. Each comment keeps its original text and
            source location.
          </p>
          <div className="max-h-72 space-y-2 overflow-auto">
            {comments.map((c, i) => (
              <div
                key={`${c.start}-${c.end}`}
                className="rounded border p-2 text-xs"
              >
                <div className="flex items-end gap-2">
                  <Checkbox
                    label={`Import comment ${i + 1}`}
                    hideLabel
                    checked={commentIds.includes(i)}
                    onChange={() =>
                      setCommentIds((old) =>
                        old.includes(i)
                          ? old.filter((v) => v !== i)
                          : [...old, i],
                      )
                    }
                  />
                  <TextField
                    label="Comment number"
                    value={c.number}
                    onChange={(e) =>
                      setComments((old) =>
                        old.map((v, j) =>
                          i === j ? { ...v, number: e.target.value } : v,
                        ),
                      )
                    }
                  />
                </div>
                <p className="whitespace-pre-wrap">{c.text}</p>
              </div>
            ))}
          </div>
          {comments.length > 0 && (
            <Button
              disabled={!commentIds.length || busy}
              onClick={() =>
                void run(async () => {
                  await studioClient.mutate(workspaceId, {
                    action: "importReport",
                    revisionId: report,
                    comments: comments.filter((_, i) => commentIds.includes(i)),
                  });
                  await refresh();
                  setComments([]);
                })
              }
            >
              Import selected comments
            </Button>
          )}
        </section>
        <section className={panel}>
          <Checkbox
            label="Import findings from a review"
            checked={bridge}
            onChange={(checked) => {
              setBridge(checked);
              if (!checked) {
                setRuns([]);
                setFindingPreview(null);
              }
            }}
          />
          {bridge && (
            <>
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () =>
                    setRuns(await reviewHistoryClient.list()),
                  )
                }
              >
                Choose a completed review
              </Button>
              <Select
                label="Completed review"
                value={runId}
                onChange={setRunId}
                options={runs.map((r) => ({
                  value: r.run_id,
                  label: [r.title || r.input_name, dateTimeLabel(r.created)]
                    .filter(Boolean)
                    .join(" · "),
                }))}
              />
              <Button
                disabled={!runId || busy}
                onClick={() =>
                  void run(async () =>
                    loadPreview(await studioClient.workflowFindings(runId)),
                  )
                }
              >
                Preview findings
              </Button>
              <Field label="Or import a findings exchange JSON file">
                <input
                  type="file"
                  accept=".json"
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    if (file)
                      void run(async () => {
                        if (file.size > 4 * 1024 * 1024)
                          throw new Error(
                            "Couldn't import this file. It is larger than 4 MiB.",
                          );
                        loadPreview(
                          await studioClient.findingPackage(
                            JSON.parse(await file.text()),
                          ),
                        );
                      });
                  }}
                />
              </Field>
              {findingPreview && (
                <>
                  <p className="text-xs">{findingPreview.notice}</p>
                  <div className="max-h-64 overflow-auto">
                    {findingPreview.package.findings.map((f) => (
                      <div key={f.id} className="border-b border-line py-2">
                        <Checkbox
                          label={f.title}
                          description={f.body}
                          checked={findingIds.includes(f.id)}
                          onChange={() => setFindingIds((v) => toggle(v, f.id))}
                        />
                      </div>
                    ))}
                  </div>
                  <Button
                    disabled={!findingIds.length || busy}
                    onClick={() =>
                      void run(async () => {
                        await studioClient.mutate(workspaceId, {
                          action: "importFindings",
                          package: findingPreview.package,
                          selected: findingIds,
                        });
                        await refresh();
                      })
                    }
                  >
                    Import selected findings
                  </Button>
                  <Button
                    onClick={() =>
                      void run(() =>
                        exportText(
                          JSON.stringify(
                            {
                              ...findingPreview.package,
                              findings: findingPreview.package.findings.filter(
                                (f) => findingIds.includes(f.id),
                              ),
                            },
                            null,
                            2,
                          ),
                          "pipeline-findings-v1.json",
                        ),
                      )
                    }
                  >
                    Export selected exchange package
                  </Button>
                </>
              )}
            </>
          )}
          <p className="text-xs text-ink-muted">
            Imported findings keep your existing decisions and link to the
            original reports. Response edits do not change those reports.
          </p>
        </section>
      </div>
      <section className={panel}>
        <h2 className="font-semibold">Response matrix</h2>
        {current && decision && (
          <ResponseLinks
            workspaceId={workspaceId}
            data={data}
            record={current}
            decision={decision}
            onRefresh={onRefresh}
            onAsk={onAsk}
            onRelatedTarget={onRelatedTarget}
            onSaved={(saved) => {
              setRecords((records) =>
                records.map((record) =>
                  record.id === saved.id ? saved : record,
                ),
              );
              setDecision(saved.body.decision);
              decisionGuard.markSaved(saved.body.decision);
            }}
          />
        )}
        <div className="overflow-auto">
          <table className="w-full text-left text-xs">
            <thead>
              <tr>
                <th>Select</th>
                <th>Comment</th>
                <th>Category / severity</th>
                <th>Disposition</th>
                <th>Evidence</th>
              </tr>
            </thead>
            <tbody>
              {records.map((r) => (
                <tr key={r.id} className="border-t">
                  <td>
                    <Checkbox
                      label={`Select response ${r.body.decision.number}`}
                      hideLabel
                      checked={checked.includes(r.id)}
                      onChange={() => setChecked((v) => toggle(v, r.id))}
                    />
                  </td>
                  <td className="max-w-sm p-2">
                    <button
                      className="text-left underline"
                      onClick={() => openResponse(r)}
                    >
                      {r.body.decision.number}.{" "}
                      {r.body.source.finding?.title ??
                        r.body.source.comment?.text.slice(0, 150)}
                    </button>
                  </td>
                  <td>
                    {plainLabel(r.body.decision.category)} ·{" "}
                    {plainLabel(r.body.decision.severity)}
                  </td>
                  <td>{plainLabel(r.body.decision.disposition)}</td>
                  <td>
                    {r.body.flags.length === 1
                      ? "1 export flag"
                      : r.body.flags.length
                        ? `${r.body.flags.length} export flags`
                        : "Links recorded"}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {records.length === 0 && (
            <EmptyState
              compact
              title="No responses yet."
              description="Import referee comments or review findings above."
            />
          )}
        </div>
        {current && decision && (
          <div
            ref={decisionForm.ref}
            tabIndex={-1}
            className="grid gap-4 lg:grid-cols-2"
          >
            <div className={panel}>
              <Text
                label="Comment number"
                value={decision.number}
                onChange={(s) => set("number", s)}
              />
              <Select
                label="Category"
                value={decision.category}
                onChange={(s) => set("category", s)}
                options={categories.map((v) => ({
                  value: v,
                  label: plainLabel(v),
                }))}
              />
              <Select
                label="Severity"
                value={decision.severity}
                onChange={(s) => set("severity", s)}
                options={["unspecified", "high", "medium", "low"].map((v) => ({
                  value: v,
                  label: plainLabel(v),
                }))}
              />
              <Select
                label="Disposition"
                value={decision.disposition}
                onChange={(s) => set("disposition", s)}
                options={[
                  "open",
                  "investigating",
                  "deferred",
                  "rejected",
                  "addressed",
                ].map((v) => ({ value: v, label: plainLabel(v) }))}
              />
              <Text
                label="Intended response / interpretation"
                multiline
                value={decision.intendedResponse}
                onChange={(s) => set("intendedResponse", s)}
              />
              <Text
                label="Draft response"
                multiline
                value={decision.draft}
                onChange={(s) => set("draft", s)}
              />
              <Text
                label="Decision rationale"
                multiline
                value={decision.rationale}
                onChange={(s) => set("rationale", s)}
              />
              <Checkbox
                label="This response says an analysis was added"
                checked={decision.reportsAnalysisAdded}
                onChange={(checked) => set("reportsAnalysisAdded", checked)}
              />
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await studioClient.mutate(workspaceId, {
                      action: "saveResponse",
                      id: current.id,
                      expectedRevision: current.revision,
                      response: decision,
                    });
                    decisionGuard.markSaved(decision);
                    await refresh();
                  })
                }
              >
                Save response decision
              </Button>
            </div>
            <div className={panel}>
              <Select
                label="Revision task"
                value={decision.taskId ?? ""}
                onChange={(s) => set("taskId", s || null)}
                options={data.tasks.map((t) => ({
                  value: t.id,
                  label: t.body.objective,
                }))}
              />
              <Select
                label="Manuscript version"
                value={decision.manuscriptRevisionId ?? ""}
                onChange={(s) => set("manuscriptRevisionId", s || null)}
                options={data.papers.flatMap((p) =>
                  p.revision
                    ? [
                        {
                          value: p.revision.id,
                          label: `${p.paper.title} · ${dateTimeLabel(p.revision.capturedAt)}`,
                        },
                      ]
                    : [],
                )}
              />
              {decision.manuscriptRevisionId && (
                <Button
                  onClick={() => onDocument(decision.manuscriptRevisionId!)}
                >
                  Open linked manuscript
                </Button>
              )}
              <Select
                label="Accepted manuscript change"
                value={decision.applicationId ?? ""}
                onChange={(s) => set("applicationId", s || null)}
                options={data.applications
                  .filter((a) => a.body.state === "applied")
                  .map((a) => ({
                    value: a.id,
                    label: a.body.files.map((file) => file.path).join(", "),
                  }))}
              />
              <Select
                label="Completed computation / check"
                value={decision.executionId ?? ""}
                onChange={(s) => set("executionId", s || null)}
                options={data.executions
                  .filter((e) => e.outcome === "completed")
                  .map((e) => ({ value: e.id, label: e.command.join(" ") }))}
              />
              <fieldset className="space-y-1 text-ui-label text-ink-muted">
                <legend>Supporting or rejecting evidence</legend>
                <div className="max-h-40 overflow-auto">
                  {data.anchors.map((a) => (
                    <Checkbox
                      key={a.id}
                      label={
                        a.body.selection.quote.slice(0, 130) || a.body.body
                      }
                      checked={decision.evidenceAnchorIds.includes(a.id)}
                      onChange={() =>
                        set(
                          "evidenceAnchorIds",
                          toggle(decision.evidenceAnchorIds, a.id),
                        )
                      }
                    />
                  ))}
                  {data.anchors.length === 0 && (
                    <EmptyState
                      compact
                      title="No saved passages yet."
                      description="Select text in a document to save a passage."
                    />
                  )}
                </div>
              </fieldset>
              <Text
                label="Disputed premise"
                multiline
                value={decision.disputedPremise}
                onChange={(s) => set("disputedPremise", s)}
              />
              <Text
                label="Counterargument"
                multiline
                value={decision.counterargument}
                onChange={(s) => set("counterargument", s)}
              />
              <Text
                label="Possible resolving check"
                multiline
                value={decision.resolvingCheck}
                onChange={(s) => set("resolvingCheck", s)}
              />
              <Inspect value={current.body.source} label="Imported source" />
              <Button
                onClick={() =>
                  void run(async () =>
                    setHistory(
                      await studioClient.history(workspaceId, current.id),
                    ),
                  )
                }
              >
                Load decision history
              </Button>
              {history.length > 0 && (
                <Inspect
                  value={history}
                  label="Prior source versions and decisions"
                />
              )}
            </div>
          </div>
        )}
      </section>
      <section className={panel}>
        <h2 className="font-semibold">Response-letter export</h2>
        <Select
          label="Letter format"
          value={format}
          onChange={setFormat}
          options={[
            { value: "markdown", label: "Markdown" },
            { value: "latex", label: "LaTeX" },
          ]}
        />
        <Button
          disabled={!checked.length || busy}
          onClick={() =>
            void run(async () => {
              const previewed = await studioClient.exportResponses(
                workspaceId,
                checked,
                format,
              );
              if (latestLetterInputs.current === letterInputs)
                setLetter(previewed);
            })
          }
        >
          Preview selected responses and check links
        </Button>
        {letter && (
          <>
            {letter.warnings.map((w, i) => (
              <p key={i} role="status" className="text-xs text-warning">
                {w}
              </p>
            ))}
            <p className="text-xs">{letter.assessment}</p>
            <pre className="max-h-64 overflow-auto whitespace-pre-wrap text-xs">
              {letter.text}
            </pre>
            <Button
              onClick={() =>
                void run(() =>
                  exportText(
                    `${letter.draft ? (letter.format === "latex" ? "% DRAFT: unresolved export flags\n" : "DRAFT — issues to resolve before export\n\n") : ""}${letter.text}`,
                    `response-letter${letter.draft ? "-DRAFT" : ""}.${letter.format === "latex" ? "tex" : "md"}`,
                  ),
                )
              }
            >
              Export {letter.draft ? "flagged draft" : "letter"}
            </Button>
          </>
        )}
      </section>
      {onReviewHandoff && (
        <section className={panel}>
          <h2 className="font-semibold">Focused re-review</h2>
          <p className="text-xs">
            Choose the changed passages and supporting passages to review. Next,
            check the selection in the review preview before starting.
          </p>
          <div className="max-h-48 overflow-auto">
            {data.anchors.map((a) => (
              <div key={a.id} className="flex gap-3 py-1 text-xs">
                <Checkbox
                  label="Changed"
                  checked={changedAnchors.includes(a.id)}
                  onChange={() => setChangedAnchors((v) => toggle(v, a.id))}
                />
                <Checkbox
                  label="Dependency"
                  checked={dependencies.includes(a.id)}
                  onChange={() => setDependencies((v) => toggle(v, a.id))}
                />
                <span>
                  {a.body.selection.quote.slice(0, 180) || a.body.body}
                </span>
              </div>
            ))}
          </div>
          <Button
            disabled={!changedAnchors.length || busy}
            onClick={() =>
              void run(async () =>
                onReviewHandoff(
                  await studioClient.focusReview(
                    workspaceId,
                    changedAnchors,
                    dependencies,
                    checked,
                  ),
                ),
              )
            }
          >
            Preview review of selected passages
          </Button>
        </section>
      )}
    </div>
  );
}
