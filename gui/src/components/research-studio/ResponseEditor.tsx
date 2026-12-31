// One mounted editor follows the active comment at every pane width.
// The exported reply and its analysis claim stay beside the original text.
import { useState } from "react";
import type { ProjectRecord } from "../../lib/projectClient";
import {
  studioClient,
  type ResponseRecord,
  type ResponseDecision,
} from "../../lib/studioClient";
import {
  RESPONSE_STATUSES,
  responseStatusLabel,
} from "../../lib/project-map/responses";
import { plainLabel } from "../research-panel/format";
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  Checkbox,
  EmptyState,
  Fact,
  Facts,
  Fold,
  TextField,
  Select as Choice,
  Notice,
} from "../../ui";
import {
  CopyDetails,
  HOW_TO_SAVE_PASSAGES,
  Select,
  type StudioProps,
} from "./shared";
import { useStudioAction } from "./useStudioAction";
import ResponseLinks from "./ResponseLinks";
const categories = [
  "observed_error",
  "unresolved_objection",
  "missing_robustness",
  "omitted_source",
  "unclear_exposition",
  "optional_extension",
];

type Saved = ProjectRecord<ResponseRecord>;
/** One saved version of a response, as the project's history returns it. */
interface Earlier {
  revision: number;
  updatedAt: string;
  body: ResponseRecord;
}
export default function ResponseEditor({
  workspaceId,
  data,
  onDocument,
  onRefresh,
  onAsk,
  onRelatedTarget,
  current,
  decision,
  dirty,
  onChange,
  onSaved,
  stale,
}: Pick<
  StudioProps,
  | "workspaceId"
  | "data"
  | "onDocument"
  | "onRefresh"
  | "onAsk"
  | "onRelatedTarget"
> & {
  current: Saved;
  decision: ResponseDecision;
  dirty: boolean;
  stale: boolean;
  onChange: (value: ResponseDecision) => void;
  onSaved: (value: Saved) => void;
}) {
  const { error, busy, run } = useStudioAction();
  const [history, setHistory] = useState<Earlier[] | null>(null);
  const [saved, setSaved] = useState(false);
  const set = <K extends keyof ResponseDecision>(
    key: K,
    value: ResponseDecision[K],
  ) => {
    setSaved(false);
    onChange({ ...decision, [key]: value });
  };
  const source = current.body.source;
  const text = source.comment?.text ?? source.finding?.body;
  const report = source.revisionId
    ? data.papers.find((p) => p.revision?.id === source.revisionId)
    : undefined;
  const flags = current.body.flags;
  const toggle = (ids: string[], id: string) =>
    ids.includes(id) ? ids.filter((v) => v !== id) : [...ids, id];
  return (
    <div className="response-detail">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="min-w-0 break-words text-ui-body font-semibold">
          {decision.number}{" "}
          <span className="font-normal text-ink-muted">
            · {plainLabel(decision.category)}
          </span>
        </h3>
        <Choice
          size="xs"
          label="Status"
          value={decision.disposition}
          onChange={(s) => set("disposition", s)}
          options={RESPONSE_STATUSES.map((v) => ({
            value: v,
            label: responseStatusLabel(v, decision.draft),
          }))}
        />
      </header>
      <div className="response-original">
        {source.finding?.title && (
          <p className="font-medium">{source.finding.title}</p>
        )}
        {text && text !== source.finding?.title && (
          <p className="whitespace-pre-wrap">{text}</p>
        )}
      </div>
      {flags.length > 0 && (
        <Notice
          tone="warning"
          variant="inline"
          role="note"
          aria-label="Export flags"
        >
          {flags.map((flag, i) => (
            <p key={i}>
              {dirty ? "Saved reply · " : ""}
              {flag}
            </p>
          ))}
        </Notice>
      )}
      <TextField
        multiline
        rows={5}
        label="Draft response"
        value={decision.draft}
        onChange={(e) => set("draft", e.target.value)}
      />
      <Checkbox
        label="This response says an analysis was added"
        checked={decision.reportsAnalysisAdded}
        onChange={(value) => set("reportsAnalysisAdded", value)}
      />
      {stale && (
        <Notice tone="warning">
          This comment changed elsewhere. Copy your edits before reopening the
          saved response.
        </Notice>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <span className="flex-1 text-ui-meta text-ink-muted" role="status">
          {dirty ? "Unsaved changes" : saved ? "Saved" : ""}
        </span>
        <Button
          size="sm"
          variant="primary"
          disabled={!dirty || busy || stale}
          onClick={() =>
            void run(async () => {
              const updated = await studioClient.mutate(workspaceId, {
                action: "saveResponse",
                id: current.id,
                expectedRevision: current.revision,
                response: decision,
              });
              onSaved(updated);
              setHistory(null);
              setSaved(true);
            })
          }
        >
          Save response
        </Button>
      </div>
      <div>
        <Fold title="Comment details and rationale">
          <div className="response-fields">
            <TextField
              label="Comment number"
              value={decision.number}
              onChange={(e) => set("number", e.target.value)}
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
          </div>
          <TextField
            label="Intended response / interpretation"
            multiline
            rows={3}
            value={decision.intendedResponse}
            onChange={(e) => set("intendedResponse", e.target.value)}
          />
          <TextField
            label="Decision rationale"
            multiline
            rows={3}
            value={decision.rationale}
            onChange={(e) => set("rationale", e.target.value)}
          />

          <TextField
            label="Disputed premise"
            multiline
            rows={3}
            value={decision.disputedPremise}
            onChange={(e) => set("disputedPremise", e.target.value)}
          />
          <TextField
            label="Counterargument"
            multiline
            rows={3}
            value={decision.counterargument}
            onChange={(e) => set("counterargument", e.target.value)}
          />
          <TextField
            label="Possible resolving check"
            multiline
            rows={3}
            value={decision.resolvingCheck}
            onChange={(e) => set("resolvingCheck", e.target.value)}
          />
        </Fold>
        <Fold title="Evidence and linked work">
          <ResponseLinks
            workspaceId={workspaceId}
            data={data}
            record={current}
            decision={decision}
            onRefresh={onRefresh}
            onAsk={onAsk}
            onRelatedTarget={onRelatedTarget}
            onSaved={onSaved}
          />
          <Select
            label="Action item"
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
            <Button onClick={() => onDocument(decision.manuscriptRevisionId!)}>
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
                  label={a.body.selection.quote.slice(0, 130) || a.body.body}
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
                  description={HOW_TO_SAVE_PASSAGES}
                />
              )}
            </div>
          </fieldset>
        </Fold>
        <Fold title="Source and decision history">
          <Facts>
            <Fact label="Imported from">
              {source.finding ? "Review" : (report?.paper.title ?? "Report")}
            </Fact>
            {source.comment && (
              <Fact label="Original number">{source.comment.number}</Fact>
            )}
            <Fact label="Last saved">{dateTimeLabel(current.updatedAt)}</Fact>
          </Facts>
          <CopyDetails value={source} />
          <Button
            onClick={() =>
              void run(async () =>
                setHistory(
                  (await studioClient.history(
                    workspaceId,
                    current.id,
                  )) as Earlier[],
                ),
              )
            }
          >
            Load decision history
          </Button>
          {history && history.length > 0 && (
            <>
              <table className="ui-table">
                <thead>
                  <tr>
                    <th scope="col">Saved</th>
                    <th scope="col">Status</th>
                    <th scope="col">Rationale</th>
                  </tr>
                </thead>
                <tbody>
                  {history.map(({ revision, updatedAt, body }) => (
                    <tr key={revision}>
                      <td>{dateTimeLabel(updatedAt)}</td>
                      <td>
                        {responseStatusLabel(
                          body.decision.disposition,
                          body.decision.draft,
                        )}
                      </td>
                      <td>{body.decision.rationale}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <CopyDetails value={history} />
            </>
          )}
          {history?.length === 0 && (
            <EmptyState compact title="No earlier decisions." />
          )}
        </Fold>
      </div>
    </div>
  );
}
