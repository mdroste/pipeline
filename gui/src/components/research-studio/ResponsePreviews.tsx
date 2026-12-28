// A letter preview belongs to a particular set of saved replies. The editor
// never supplies unsaved text to the export or to a focused review.
import { useEffect, useRef, useState } from "react";
import {
  studioClient,
  type ResponseExport,
  type ResponseRecord,
} from "../../lib/studioClient";
import type { ProjectRecord } from "../../lib/projectClient";
import {
  Button,
  Checkbox,
  EmptyState,
  Fold,
  Notice,
  Select,
  Sheet,
  Spinner,
} from "../../ui";
import { exportText, type StudioProps } from "./shared";
import { useStudioAction } from "./useStudioAction";
import ReportIssueLink from "../ReportIssueLink";

export function ResponseLetter({
  workspaceId,
  checked,
  records,
  unsaved,
  active,
}: Pick<StudioProps, "workspaceId" | "active"> & {
  checked: string[];
  records: ProjectRecord<ResponseRecord>[];
  unsaved?: string;
}) {
  const { busy, run, error } = useStudioAction();
  const [format, setFormat] = useState("markdown");
  const [show, setShow] = useState(false);
  const [letter, setLetter] = useState<ResponseExport | null>(null);
  const inputs = JSON.stringify([
    workspaceId,
    format,
    checked,
    records
      .filter((r) => checked.includes(r.id))
      .map((r) => [r.id, r.revision]),
  ]);
  const latest = useRef(inputs);
  latest.current = inputs;
  useEffect(() => {
    setLetter(null);
  }, [inputs]);
  const preview = () => {
    setShow(true);
    setLetter(null);
    void run(async () => {
      const result = await studioClient.exportResponses(
        workspaceId,
        checked,
        format,
      );
      if (latest.current === inputs) setLetter(result);
    });
  };
  return (
    <>
      <Button
        size="sm"
        variant={checked.length ? "primary" : "default"}
        disabled={!checked.length || busy}
        onClick={preview}
      >
        Preview letter ({checked.length})
      </Button>
      <Sheet
        open={show && active !== false}
        onClose={() => setShow(false)}
        width={560}
        title="Response letter"
      >
        <div className="space-y-4 p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-ui-label font-medium">
              {checked.length}{" "}
              {checked.length === 1 ? "saved reply" : "saved replies"}
            </span>
            <Select
              size="sm"
              label="Letter format"
              value={format}
              onChange={setFormat}
              options={[
                { value: "markdown", label: "Markdown" },
                { value: "latex", label: "LaTeX" },
              ]}
            />
          </div>
          {unsaved && (
            <Notice tone="warning">
              The preview uses the saved reply to {unsaved}. Your unsaved
              changes are excluded.
            </Notice>
          )}
          {error && (
            <Notice tone="error" role="alert">
              {error}
              <ReportIssueLink />
            </Notice>
          )}
          {letter ? (
            <>
              {letter.warnings.map((w, i) => (
                <p key={i} role="status" className="text-xs text-warning">
                  {w}
                </p>
              ))}
              <p className="text-xs">{letter.assessment}</p>
              <pre className="whitespace-pre-wrap break-words border-y border-line py-4 font-sans text-ui-body leading-relaxed">
                {letter.text}
              </pre>
              <Button
                variant="primary"
                disabled={busy}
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
          ) : busy ? (
            <Spinner label="Checking saved replies…" />
          ) : (
            <Button disabled={!checked.length} onClick={preview}>
              Update preview
            </Button>
          )}
        </div>
      </Sheet>
    </>
  );
}

export function FocusReview({
  workspaceId,
  data,
  records,
  onReviewHandoff,
  active,
}: Pick<StudioProps, "workspaceId" | "data" | "active" | "onReviewHandoff"> & {
  records: ProjectRecord<ResponseRecord>[];
}) {
  const [included, setIncluded] = useState<string[]>([]);
  const [changedAnchors, setChangedAnchors] = useState<string[]>([]);
  const [dependencies, setDependencies] = useState<string[]>([]);
  const [open, setOpen] = useState(false);
  const { error, busy, run } = useStudioAction();
  const toggle = (list: string[], id: string) =>
    list.includes(id) ? list.filter((i) => i !== id) : [...list, id];
  if (!onReviewHandoff) return null;
  return (
    <>
      <Button size="sm" variant="quiet" onClick={() => setOpen(true)}>
        Focused re-review
      </Button>
      <Sheet
        open={open && active !== false}
        title="Focused re-review"
        width={520}
        onClose={() => setOpen(false)}
      >
        <div className="space-y-4 p-4">
          {error && (
            <Notice tone="error" role="alert">
              {error}
              <ReportIssueLink />
            </Notice>
          )}
          {data.anchors.length === 0 ? (
            <EmptyState
              compact
              title="No saved passages."
              description="Select text in a document to save a passage."
            />
          ) : (
            <>
              <p className="text-ui-label text-ink-muted">
                Choose the changed passages and supporting passages to review.
                Next, check the selection in the review preview before starting.
              </p>
              <div className="divide-y divide-line">
                {data.anchors.map((a) => (
                  <div
                    key={a.id}
                    className="flex flex-wrap items-center gap-3 py-2 text-ui-label"
                  >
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
                    <span className="min-w-0 flex-[1_1_14rem]">
                      {a.body.selection.quote.slice(0, 180) || a.body.body}
                    </span>
                  </div>
                ))}
              </div>
              {records.length > 0 && (
                <Fold title="Include comments in this review">
                  {records.map(({ id, body }) => (
                    <Checkbox
                      key={id}
                      checked={included.includes(id)}
                      onChange={() => setIncluded((ids) => toggle(ids, id))}
                      label={body.decision.number}
                      description={
                        body.source.comment?.text ?? body.source.finding?.title
                      }
                    />
                  ))}
                </Fold>
              )}
              <Button
                disabled={!changedAnchors.length || busy}
                onClick={() =>
                  void run(async () => {
                    onReviewHandoff(
                      await studioClient.focusReview(
                        workspaceId,
                        changedAnchors,
                        dependencies,
                        included.filter((id) =>
                          records.some((r) => r.id === id),
                        ),
                      ),
                    );
                    setOpen(false);
                  })
                }
              >
                Preview review of selected passages
              </Button>
            </>
          )}
        </div>
      </Sheet>
    </>
  );
}
