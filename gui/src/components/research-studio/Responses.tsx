// A response is active for editing independently of its inclusion in the
// letter. Keep the draft's original revision until a save is acknowledged.
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import {
  studioClient,
  type ResponseDecision,
  type ResponseRecord,
} from "../../lib/studioClient";
import type { ProjectRecord } from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import useReopenCount from "../../hooks/useReopenCount";
import useReveal from "../../hooks/useReveal";
import { responseStatusLabel } from "../../lib/project-map/responses";
import { useUnsavedText } from "../../lib/unsavedText";
import { plural } from "../../lib/format";
import {
  Button,
  Checkbox,
  EmptyState,
  Notice,
  PaneToolbar,
  Spinner,
} from "../../ui";
import { type StudioProps, useDraftGuard } from "./shared";
import ResponseEditor from "./ResponseEditor";
import ResponseImport from "./ResponseImport";
import { FocusReview, ResponseLetter } from "./ResponsePreviews";
import "./responses.css";

type Saved = ProjectRecord<ResponseRecord>;
type Draft = { id: string; revision: number; decision: ResponseDecision };

export default function Responses(props: StudioProps) {
  const {
    workspaceId,
    data,
    onRefresh,
    active,
    responseTargetId,
    responseTargetRequest = 0,
    onResponseOpen,
  } = props;
  const [records, setRecords] = useState<Saved[] | null>(null);
  const [error, setError] = useState("");
  const [selected, setSelected] = useState(responseTargetId ?? "");
  const [checked, setChecked] = useState<string[]>([]);
  const [importing, setImporting] = useState(false);
  const [draft, setDraft] = useState<Draft | null>(null);
  const guard = useDraftGuard(draft);
  const form = useReveal<HTMLDivElement>();
  const currentRow = useRef<HTMLButtonElement>(null);
  const reopened = useReopenCount(active);
  const request = useRef(0);
  const refresh = useCallback(async () => {
    const seq = ++request.current;
    setError("");
    try {
      const next = await studioClient.records(workspaceId, "response");
      if (seq !== request.current) return;
      setRecords(next);
      const ids = new Set(next.map((r) => r.id));
      setChecked((old) => old.filter((id) => ids.has(id)));
    } catch (cause) {
      if (seq === request.current) setError(workbenchErrorMessage(cause));
    }
  }, [workspaceId]);
  useEffect(() => {
    void refresh();
    return () => {
      request.current++;
    };
  }, [refresh, reopened]);

  const current =
    records?.find((record) => record.id === selected) ?? records?.[0];
  const editing = draft?.id === current?.id ? draft : null;
  // Leaving the project closes this view, so it asks about the draft first.
  useUnsavedText("referee response", !!editing);
  const openResponse = (record: Saved) => {
    const activate = () => {
      setSelected(record.id);
      form.reveal();
      onResponseOpen?.(record.id, `Response ${record.body.decision.number}`);
    };
    if (
      record.id === selected &&
      (!editing || record.revision === editing.revision)
    ) {
      activate();
      return;
    }
    guard.replace("response", () => {
      setDraft(null);
      activate();
    });
  };
  // A deep link is a request, not a selection to restore on every refresh.
  const handledTarget = useRef("");
  useEffect(() => {
    if (active === false || !responseTargetId) return;
    const key = JSON.stringify([
      workspaceId,
      responseTargetId,
      responseTargetRequest,
    ]);
    if (handledTarget.current === key) return;
    const target = records?.find((r) => r.id === responseTargetId);
    if (target) {
      handledTarget.current = key;
      openResponse(target);
    }
  }, [active, workspaceId, responseTargetId, responseTargetRequest, records]);
  useEffect(() => {
    if (selected) currentRow.current?.scrollIntoView?.({ block: "nearest" });
  }, [selected]);
  const saved = (
    previous: Saved,
    decision: ResponseDecision,
    updated: Saved,
  ) => {
    // A late save may update its own row, never the next editor or later typing.
    setRecords(
      (list) =>
        list?.map((r) =>
          r.id === updated.id && r.revision <= updated.revision ? updated : r,
        ) ?? null,
    );
    setDraft((value) => {
      if (
        !value ||
        value.id !== previous.id ||
        value.revision !== previous.revision
      )
        return value;
      return value.decision === decision
        ? null
        : { ...value, revision: updated.revision };
    });
  };
  const addressed = records?.filter(
    (r) => r.body.decision.disposition === "addressed",
  ).length;
  // The bar above the comments is dense; the empty state is not.
  const size = records?.length ? "xs" : "sm";
  const importButton = (
    <Button size={size} onClick={() => setImporting(true)}>
      Import…
    </Button>
  );
  return (
    <section className="response-workspace" aria-label="Responses">
      {error && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => void refresh()}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      )}
      {!records ? (
        !error && <Spinner label="Loading comments…" />
      ) : !records.length ? (
        <EmptyState
          title="No comments yet."
          action={
            <div className="flex items-center gap-2">
              {importButton}
              {!!data.anchors.length && (
                <FocusReview {...props} records={records} />
              )}
            </div>
          }
        />
      ) : (
        <>
          <PaneToolbar className="response-tools">
            <h2 className="flex flex-wrap items-baseline gap-x-2 text-ui-label">
              <span className="font-semibold">
                {plural(records.length, "comment")}
              </span>
              <span className="text-ui-meta text-ink-muted">
                {addressed} addressed
              </span>
            </h2>
            <div className="ml-auto flex flex-wrap items-center justify-end gap-1">
              <FocusReview {...props} size={size} records={records} />
              {importButton}
              <ResponseLetter
                workspaceId={workspaceId}
                active={active}
                records={records}
                checked={checked}
                unsaved={
                  editing && checked.includes(editing.id)
                    ? current?.body.decision.number
                    : undefined
                }
              />
            </div>
          </PaneToolbar>
          <div className="response-matrix">
            <div className="response-comments">
              <div className="response-key">Include in letter</div>
              {records.map((r) => {
                const { decision, source, flags } = r.body;
                const isCurrent = r === current;
                const label =
                  source.finding?.title ||
                  source.comment?.text ||
                  "Imported comment";
                const draftDecision = editing?.decision ?? decision;
                return (
                  <Fragment key={r.id}>
                    <div
                      className="response-row ui-row"
                      data-selected={
                        isCurrent ? (selected ? "true" : "initial") : undefined
                      }
                    >
                      <Checkbox
                        label={`Include response ${decision.number} in letter`}
                        hideLabel
                        checked={checked.includes(r.id)}
                        onChange={(include) =>
                          setChecked((old) =>
                            include
                              ? [...old, r.id]
                              : old.filter((id) => id !== r.id),
                          )
                        }
                      />
                      <button
                        type="button"
                        ref={isCurrent ? currentRow : undefined}
                        aria-current={
                          isCurrent && !!selected ? true : undefined
                        }
                        onClick={() => openResponse(r)}
                      >
                        <span className="response-number">
                          {decision.number}.
                        </span>
                        <span className="min-w-0">
                          <span className="response-summary">{label}</span>
                          <span className="mt-0.5 flex flex-wrap items-baseline gap-x-2 text-ui-meta text-ink-muted">
                            <span>
                              {responseStatusLabel(
                                decision.disposition,
                                decision.draft,
                              )}
                            </span>
                            {flags.length > 0 && (
                              <span className="text-warning">
                                {plural(flags.length, "flag")}
                              </span>
                            )}
                          </span>
                        </span>
                      </button>
                    </div>
                    {isCurrent && (
                      <div
                        className="response-editor"
                        role="region"
                        aria-label={"Response " + decision.number}
                        ref={form.ref}
                        tabIndex={-1}
                        onFocusCapture={() => {
                          if (!selected) setSelected(r.id);
                        }}
                      >
                        <ResponseEditor
                          {...props}
                          current={r}
                          decision={draftDecision}
                          dirty={!!editing}
                          stale={!!editing && editing.revision !== r.revision}
                          onChange={(value) => {
                            setSelected(r.id);
                            setDraft(
                              JSON.stringify(value) === JSON.stringify(decision)
                                ? null
                                : {
                                    id: r.id,
                                    revision: editing?.revision ?? r.revision,
                                    decision: value,
                                  },
                            );
                          }}
                          onSaved={(updated) =>
                            saved(r, draftDecision, updated)
                          }
                        />
                      </div>
                    )}
                  </Fragment>
                );
              })}
            </div>
          </div>
        </>
      )}
      <ResponseImport
        workspaceId={workspaceId}
        data={data}
        onRefresh={onRefresh}
        open={importing && active !== false}
        onClose={() => setImporting(false)}
        onImported={async () => {
          setImporting(false);
          await refresh();
        }}
      />
    </section>
  );
}
