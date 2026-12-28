// Source selection and previews live here so closing the sheet keeps the
// numbering and any pending selection. Only Import writes response records.
import { useState } from "react";
import { runFinished } from "../../lib/reportPresentation";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import {
  studioClient,
  type FindingPreview,
  type ReportComment,
} from "../../lib/studioClient";
import { researchClient } from "../../lib/workbench/researchClient";
import type { RunSummary } from "../../lib/reviewTypes";
import { fileName } from "../../lib/format";
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  Checkbox,
  Notice,
  SegmentedControl,
  Sheet,
  TextField,
} from "../../ui";
import {
  Field,
  Select,
  exportText,
  type StudioProps,
  useRevealOnError,
} from "./shared";
import ReportIssueLink from "../ReportIssueLink";
import { useStudioAction } from "./useStudioAction";

export default function ResponseImport({
  open,
  onClose,
  onImported,
  workspaceId,
  data,
  onRefresh,
}: Pick<StudioProps, "workspaceId" | "data" | "onRefresh"> & {
  open: boolean;
  onClose: () => void;
  onImported: () => Promise<void>;
}) {
  const [source, setSource] = useState<"report" | "findings">("report");
  const { busy, error, run, setError } = useStudioAction();
  const errorRef = useRevealOnError(error);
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

  const loadPreview = (p: FindingPreview) => {
    setFindingPreview(p);
    setFindingIds(p.package.findings.map((f) => f.id));
  };

  function resetSplit() {
    setComments([]);
    setCommentIds([]);
    setSplitNotice("");
  }
  function chooseReport(id: string) {
    setReport(id);
    resetSplit();
  }
  const numbers = commentIds.map((i) => comments[i].number.trim());
  const invalidNumbers =
    numbers.includes("") || new Set(numbers).size !== numbers.length;
  return (
    <Sheet
      open={open}
      onClose={() => {
        if (!busy) onClose();
      }}
      title="Import comments"
      width={500}
    >
      <div className="space-y-4 p-4">
        <SegmentedControl
          label="Import source"
          value={source}
          disabled={busy}
          onChange={(v) => {
            setSource(v);
            setError(null);
          }}
          options={[
            { value: "report", label: "Referee or editor report" },
            { value: "findings", label: "Review findings" },
          ]}
        />
        {error && (
          <Notice ref={errorRef} role="alert" tone="error">
            {error}
            <ReportIssueLink />
          </Notice>
        )}
        <fieldset disabled={busy} className="min-w-0 space-y-3">
          {source === "report" ? (
            <>
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    const path = await openFile({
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
                    chooseReport(p.revision!.id);
                    await onRefresh();
                  })
                }
              >
                Import local report
              </Button>
              <Select
                label="Report revision"
                value={report}
                onChange={chooseReport}
                options={data.papers.flatMap((p) =>
                  p.revision
                    ? [{ value: p.revision.id, label: p.paper.title }]
                    : [],
                )}
              />
              {!comments.length && (
                <Button
                  disabled={!report || busy}
                  onClick={() =>
                    void run(async () => {
                      resetSplit();
                      const preview = await studioClient.report(
                        workspaceId,
                        report,
                      );
                      setComments(preview.comments);
                      setCommentIds(preview.comments.map((_, i) => i));
                      setSplitNotice(
                        !preview.paragraphs
                          ? "No comments found."
                          : preview.paragraphs > preview.comments.length
                            ? `This report has ${preview.paragraphs} paragraphs. An import holds ${preview.comments.length}, so the rest are left out.`
                            : "",
                      );
                    })
                  }
                >
                  Preview paragraph split
                </Button>
              )}
              {splitNotice && (
                <Notice tone="warning" role="status">
                  {splitNotice}
                </Notice>
              )}
              {comments.length > 0 && (
                <p className="text-ui-meta text-ink-muted">
                  Check the numbering and choose which comments to keep.
                </p>
              )}
              <div className="divide-y divide-line">
                {comments.map((c, i) => (
                  <div
                    key={`${c.start}-${c.end}`}
                    className="flex items-start gap-3 py-2 text-ui-label"
                  >
                    <div className="flex shrink-0 items-center gap-2">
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
                        hideLabel
                        className="w-20"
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
                    <p className="min-w-0 whitespace-pre-wrap break-words">
                      {c.text}
                    </p>
                  </div>
                ))}
              </div>
              {invalidNumbers && (
                <p role="alert" className="text-ui-label text-warning">
                  Give each selected comment a unique number.
                </p>
              )}
              {comments.length > 0 && (
                <div className="sticky bottom-0 flex justify-end border-t border-line bg-surface py-2">
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={!commentIds.length || busy || invalidNumbers}
                    onClick={() =>
                      void run(async () => {
                        await studioClient.mutate(workspaceId, {
                          action: "importReport",
                          revisionId: report,
                          comments: comments.filter((_, i) =>
                            commentIds.includes(i),
                          ),
                        });
                        resetSplit();
                        await onImported();
                      })
                    }
                  >
                    Import selected comments ({commentIds.length})
                  </Button>
                </div>
              )}
            </>
          ) : (
            <>
              <p className="text-ui-label text-ink-muted">
                Imported findings keep existing decisions and link to the
                original reports. Editing a reply leaves the report unchanged.
              </p>
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () =>
                    setRuns(
                      (await reviewHistoryClient.list()).filter((r) =>
                        runFinished(r.status),
                      ),
                    ),
                  )
                }
              >
                Choose a completed review
              </Button>
              <Select
                label="Completed review"
                value={runId}
                onChange={(id) => {
                  setRunId(id);
                  setFindingPreview(null);
                }}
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
                  key={runId}
                  type="file"
                  accept=".json"
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    if (file)
                      void run(async () => {
                        setFindingPreview(null);
                        setRunId("");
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
                  <div className="divide-y divide-line">
                    {findingPreview.package.findings.map((f) => (
                      <div key={f.id} className="py-2">
                        <Checkbox
                          label={f.title}
                          description={f.body}
                          checked={findingIds.includes(f.id)}
                          onChange={() =>
                            setFindingIds((v) =>
                              v.includes(f.id)
                                ? v.filter((id) => id !== f.id)
                                : [...v, f.id],
                            )
                          }
                        />
                      </div>
                    ))}
                  </div>
                  <div className="sticky bottom-0 flex flex-wrap gap-2 border-t border-line bg-surface py-2">
                    <Button
                      variant="primary"
                      size="sm"
                      disabled={!findingIds.length || busy}
                      onClick={() =>
                        void run(async () => {
                          await studioClient.mutate(workspaceId, {
                            action: "importFindings",
                            package: findingPreview.package,
                            selected: findingIds,
                          });
                          setFindingPreview(null);
                          await onImported();
                        })
                      }
                    >
                      Import selected findings ({findingIds.length})
                    </Button>
                    <Button
                      size="sm"
                      variant="quiet"
                      disabled={!findingIds.length || busy}
                      onClick={() =>
                        void run(() =>
                          exportText(
                            JSON.stringify(
                              {
                                ...findingPreview.package,
                                findings:
                                  findingPreview.package.findings.filter((f) =>
                                    findingIds.includes(f.id),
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
                  </div>
                </>
              )}
            </>
          )}
        </fieldset>
      </div>
    </Sheet>
  );
}
