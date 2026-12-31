// Source selection and previews live here so closing the sheet keeps the
// numbering and any pending selection. Only Import writes response records.
import { useEffect, useRef, useState } from "react";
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
import { couldnt } from "../../lib/workbenchError";
import {
  Button,
  Checkbox,
  EmptyState,
  IconButton,
  Menu,
  MenuItem,
  Notice,
  SegmentedControl,
  Sheet,
  Spinner,
  TextField,
} from "../../ui";
import { Icon } from "../../ui/icons";
import {
  Select,
  exportText,
  type StudioProps,
  useRevealOnError,
} from "./shared";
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
  /** Finished reviews; null until they are read. */
  const [runs, setRuns] = useState<RunSummary[] | null>(null);
  const [runsError, setRunsError] = useState("");
  const [runsRequest, setRunsRequest] = useState(0);
  const [runId, setRunId] = useState("");
  const packageFile = useRef<HTMLInputElement>(null);
  const [menu, setMenu] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  const [findingPreview, setFindingPreview] = useState<FindingPreview | null>(
    null,
  );
  const [findingIds, setFindingIds] = useState<string[]>([]);
  const [report, setReport] = useState("");
  const [comments, setComments] = useState<ReportComment[]>([]);
  const [splitNotice, setSplitNotice] = useState("");
  const [commentIds, setCommentIds] = useState<number[]>([]);

  // Read when the researcher turns to review findings, not before.
  useEffect(() => {
    if (!open || source !== "findings") return;
    let live = true;
    setRunsError("");
    void reviewHistoryClient
      .list()
      .then((all) => {
        if (live) setRuns(all.filter((r) => runFinished(r.status)));
      })
      .catch((cause) => {
        if (live) setRunsError(couldnt("load your reviews", cause));
      });
    return () => {
      live = false;
    };
  }, [open, source, runsRequest]);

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
                Choose a report file…
              </Button>
              <Select
                label="Report"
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
                  Split into comments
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
                <Notice tone="warning" variant="inline" role="alert">
                  Give each selected comment a unique number.
                </Notice>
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
              {runsError && (
                <Notice
                  tone="error"
                  role="alert"
                  action={
                    <Button
                      size="sm"
                      onClick={() => setRunsRequest((n) => n + 1)}
                    >
                      Retry
                    </Button>
                  }
                >
                  {runsError}
                </Notice>
              )}
              {runs?.length ? (
                <Select
                  label="Review"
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
              ) : runs ? (
                <EmptyState compact title="No finished reviews yet." />
              ) : (
                !runsError && <Spinner inline label="Loading reviews…" />
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  disabled={!runId || busy}
                  onClick={() =>
                    void run(async () =>
                      loadPreview(await studioClient.workflowFindings(runId)),
                    )
                  }
                >
                  Show findings
                </Button>
                <Button
                  variant="quiet"
                  disabled={busy}
                  onClick={() => packageFile.current?.click()}
                >
                  Import from a file…
                </Button>
              </div>
              <input
                ref={packageFile}
                type="file"
                accept=".json"
                aria-label="Findings file"
                hidden
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  // The same file can be chosen again after a problem.
                  e.target.value = "";
                  if (file)
                    void run(async () => {
                      setFindingPreview(null);
                      setRunId("");
                      if (file.size > 4 * 1024 * 1024)
                        throw new Error(
                          "Couldn’t import this file. It is larger than 4 MiB.",
                        );
                      loadPreview(
                        await studioClient.findingPackage(
                          JSON.parse(await file.text()),
                        ),
                      );
                    });
                }}
              />
              {findingPreview && (
                <>
                  <p className="text-ui-meta">{findingPreview.notice}</p>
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
                    <IconButton
                      ref={menuButton}
                      size="sm"
                      label="More import actions"
                      aria-haspopup="menu"
                      aria-expanded={menu}
                      onClick={() => setMenu(!menu)}
                    >
                      <Icon name="more" />
                    </IconButton>
                    <Menu
                      open={menu}
                      onClose={() => setMenu(false)}
                      anchorRef={menuButton}
                      label="More import actions"
                    >
                      <MenuItem
                        disabled={!findingIds.length || busy}
                        onSelect={() =>
                          void run(() =>
                            exportText(
                              JSON.stringify(
                                {
                                  ...findingPreview.package,
                                  findings:
                                    findingPreview.package.findings.filter(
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
                        Export selected as a file…
                      </MenuItem>
                    </Menu>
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
