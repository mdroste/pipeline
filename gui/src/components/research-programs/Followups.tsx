import { displayPath } from "../../lib/displayPath";
import { useEffect, useRef, useState } from "react";
import { deskClient, operation, type ContextItem } from "../../lib/deskClient";
import {
  programClient,
  type Followup,
  type FollowupContextReview,
} from "../../lib/programClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { copyText } from "../../lib/clipboard";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { button, input, muted, Field, Inspect } from "./shared";
interface Props {
  sessionId: string;
  active: boolean;
  model: string;
  effort: string;
  onError: (s: string) => void;
  onDispatch: (busy: boolean) => void;
  onRefresh: () => Promise<void>;
  onBranch: (id: string) => Promise<void>;
}
type Control = "up" | "down" | "cancel" | "dismiss";
const CONTROL_LABELS: Record<Control, string> = {
  up: "Move up",
  down: "Move down",
  cancel: "Cancel queued message",
  dismiss: "Dismiss",
};
const queued = (r: Followup) => r.state === "queued";
const checkable = (r: Followup) =>
  ["dispatching", "running", "attention"].includes(r.state);

/** A follow-up's buttons, on right-click, with a way to copy its text. */
function FollowupMenuItems({
  row,
  busy,
  active,
  onReview,
  onRunNext,
  onCheck,
  onControl,
  onCopyToDraft,
}: {
  row: Followup;
  busy: boolean;
  /** The conversation is answering, so nothing can be sent now. */
  active: boolean;
  onReview: (r: Followup) => void;
  onRunNext: (r: Followup) => void;
  onCheck: (r: Followup) => void;
  onControl: (r: Followup, control: Control) => void;
  onCopyToDraft: (r: Followup) => void;
}) {
  const control = (value: Control, danger = false) => (
    <MenuItem
      danger={danger}
      disabled={busy}
      onSelect={() => onControl(row, value)}
    >
      {CONTROL_LABELS[value]}
    </MenuItem>
  );
  return (
    <MenuGroups
      groups={[
        [
          queued(row) && (
            <MenuItem disabled={busy || active} onSelect={() => onReview(row)}>
              Review current context
            </MenuItem>
          ),
          queued(row) && (
            <MenuItem disabled={busy || active} onSelect={() => onRunNext(row)}>
              Run next
            </MenuItem>
          ),
          checkable(row) && (
            <MenuItem disabled={busy} onSelect={() => onCheck(row)}>
              Check message status
            </MenuItem>
          ),
          <MenuItem onSelect={() => onCopyToDraft(row)}>
            Copy to next draft
          </MenuItem>,
        ],
        [
          <MenuItem onSelect={() => void copyText(row.request.text, "message")}>
            Copy message
          </MenuItem>,
        ],
        [
          queued(row) && control("up"),
          queued(row) && control("down"),
          row.state === "attention" && control("dismiss"),
        ],
        [queued(row) && control("cancel", true)],
      ]}
    />
  );
}

export default function Followups({
  sessionId,
  active,
  model,
  effort,
  onError,
  onDispatch,
  onRefresh,
  onBranch,
}: Props) {
  const cache = `pipeline.nextFollowup.${sessionId}`;
  const [draft, setDraft] = useState(() => {
      try {
        return localStorage.getItem(cache) ?? "";
      } catch {
        return "";
      }
    }),
    [rows, setRows] = useState<Followup[]>([]),
    [busy, setBusy] = useState(false),
    [context, setContext] = useState<ContextItem[] | null>(null),
    [selected, setSelected] = useState<number[]>([]),
    [title, setTitle] = useState("New conversation");
  const guard = useRef(false);
  const [review, setReview] = useState<FollowupContextReview | null>(null);
  const [history, setHistory] = useState({ sessionId, offset: 0 });
  const historyOffset = history.sessionId === sessionId ? history.offset : 0;
  const listScope = useRef({ sessionId, historyOffset });
  listScope.current = { sessionId, historyOffset };
  const refresh = async () => {
    const next = await programClient.queue(sessionId, {
      action: "list",
      historyOffset,
    });
    if (
      listScope.current.sessionId === sessionId &&
      listScope.current.historyOffset === historyOffset
    )
      setRows(next);
  };
  useEffect(() => {
    setReview(null);
    void refresh().catch((e) => onError(workbenchErrorMessage(e)));
  }, [sessionId, active, historyOffset]);
  const run = async (fn: () => Promise<unknown>) => {
    if (guard.current) return;
    guard.current = true;
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      onError(workbenchErrorMessage(e));
    } finally {
      // A refused action can still change the queue (a follow-up that was
      // not sent goes back to it), so the list is read again either way.
      await refresh().catch((e) => onError(workbenchErrorMessage(e)));
      guard.current = false;
      setBusy(false);
    }
  };
  const edit = (v: string) => {
    setDraft(v);
    try {
      if (v) localStorage.setItem(cache, v);
      else localStorage.removeItem(cache);
    } catch {
      /* The explicit Queue action persists to the research store. */
    }
  };
  const reviewContext = (r: Followup) =>
    void run(async () => {
      const value = await programClient.queue(sessionId, {
        action: "reviewContext",
        id: r.id,
        revision: r.revision,
      });
      if (listScope.current.sessionId === sessionId) setReview(value);
    });
  const runNext = (r: Followup) =>
    void run(async () => {
      onDispatch(true);
      try {
        await programClient.queue(sessionId, {
          action: "run",
          id: r.id,
          fingerprint: r.fingerprint,
        });
        await onRefresh();
      } finally {
        onDispatch(false);
      }
    });
  const control = (r: Followup, value: Control) =>
    void run(() =>
      programClient.queue(sessionId, {
        action: "control",
        id: r.id,
        revision: r.revision,
        control: value,
      }),
    );
  const checkStatus = (r: Followup) =>
    void run(async () => {
      await programClient.queue(sessionId, {
        action: "reconcile",
        id: r.id,
      });
      await onRefresh();
    });
  const menu = useContextMenu<Followup>();
  return (
    <details className="space-y-2 border-t px-3 py-2 text-xs">
      <summary>
        Follow-up messages
        {rows.some(
          (r) => !["completed", "failed", "cancelled"].includes(r.state),
        )
          ? ` · ${rows.filter((r) => !["completed", "failed", "cancelled"].includes(r.state)).length} pending`
          : ""}
      </summary>
      <p className={muted}>
        Queue a draft while the assistant works. Run next sends it after
        checking for source changes.
      </p>
      <textarea
        className={input}
        aria-label="Next message draft"
        rows={3}
        value={draft}
        onChange={(e) => edit(e.target.value)}
        placeholder="The next research question…"
      />
      <button
        className={button}
        disabled={busy || !draft.trim()}
        onClick={() =>
          void run(async () => {
            await programClient.queue(sessionId, {
              action: "enqueue",
              text: draft,
              model: model || null,
              effort: effort || null,
              operationId: operation(),
            });
            edit("");
          })
        }
      >
        Queue next message
      </button>
      {rows.map((r) => (
        <div
          className="space-y-2 rounded border p-2"
          key={r.id}
          onContextMenu={menu.onContextMenu(r)}
          onKeyDown={(event) => menu.onMenuKey(r, event)}
        >
          <p className="whitespace-pre-wrap">{r.request.text}</p>
          <p className={muted}>{r.state} · budget: one turn</p>
          <div className="flex flex-wrap gap-1">
            {queued(r) && (
              <button
                className={button}
                disabled={busy || active}
                onClick={() => reviewContext(r)}
              >
                Review current context
              </button>
            )}
            {queued(r) && (
              <button
                className={button}
                disabled={busy || active}
                onClick={() => runNext(r)}
              >
                Run next
              </button>
            )}
            {queued(r) &&
              (["up", "down", "cancel"] as const).map((value) => (
                <button
                  className={button}
                  key={value}
                  disabled={busy}
                  onClick={() => control(r, value)}
                >
                  {CONTROL_LABELS[value]}
                </button>
              ))}
            {checkable(r) && (
              <button
                className={button}
                disabled={busy}
                onClick={() => checkStatus(r)}
              >
                Check message status
              </button>
            )}
            {r.state === "attention" && (
              <button
                className={button}
                disabled={busy}
                onClick={() => control(r, "dismiss")}
              >
                Dismiss
              </button>
            )}
            <button className={button} onClick={() => edit(r.request.text)}>
              Copy to next draft
            </button>
          </div>
          {r.state === "queued" &&
            review?.id === r.id &&
            review.revision === r.revision && (
              <section
                className="space-y-2 rounded border p-2"
                aria-label="Review follow-up context"
              >
                <p>
                  Conversation: {review.conversationTitle} · Project:{" "}
                  {review.workspaceName ?? "Unfiled"}
                </p>
                <p className="whitespace-pre-wrap">{review.request.text}</p>
                <p>
                  Model: {review.request.model ?? "Conversation default"} ·
                  Effort: {review.request.effort ?? "Default"}
                </p>
                {review.conversationChanged && (
                  <p>
                    The conversation has newer messages. Review them before
                    continuing this follow-up.
                  </p>
                )}
                {review.settingsChanged && (
                  <p>The research settings have changed.</p>
                )}
                {review.modelReset && (
                  <p>
                    The conversation now uses a different provider, so the saved
                    model {review.previousModel ?? ""} was cleared. The
                    conversation's model will be used.
                  </p>
                )}
                {review.previousRoot !== review.request.binding.runtimeRoot && (
                  <p>
                    Previous working folder: {displayPath(review.previousRoot)}
                  </p>
                )}
                <p>
                  Working folder:{" "}
                  {displayPath(review.request.binding.runtimeRoot)}
                </p>
                <p>
                  Research preset: {review.settings.preset} · Permissions:{" "}
                  {review.settings.permissions} · Internet access for commands:{" "}
                  {review.settings.commandNetwork ? "allowed" : "off"}
                </p>
                <Inspect
                  label="Current research settings"
                  value={review.settings}
                />
                <Inspect
                  label="Previously selected sources"
                  value={review.previousContext.items}
                />
                <Inspect
                  label="Current selected sources"
                  value={review.request.context.items}
                />
                <p>
                  Update the queued draft here, then choose Run next to send it.
                </p>
                <button
                  className={button}
                  disabled={busy || active}
                  onClick={() =>
                    void run(async () => {
                      await programClient.queue(sessionId, {
                        action: "refreshContext",
                        id: review.id,
                        revision: review.revision,
                        fingerprint: review.fingerprint,
                      });
                      setReview(null);
                    })
                  }
                >
                  Use reviewed context
                </button>
                <button className={button} onClick={() => setReview(null)}>
                  Close review
                </button>
              </section>
            )}
          <Inspect
            value={{ context: r.request.context, result: r.result }}
            label="Sources and result"
          />
        </div>
      ))}
      <ContextMenu menu={menu} label="Follow-up message actions">
        {menu.target && (
          <FollowupMenuItems
            row={menu.target}
            busy={busy}
            active={active}
            onReview={reviewContext}
            onRunNext={runNext}
            onCheck={checkStatus}
            onControl={control}
            onCopyToDraft={(r) => edit(r.request.text)}
          />
        )}
      </ContextMenu>
      <div className="flex gap-2">
        <button
          className={button}
          disabled={busy || historyOffset === 0}
          onClick={() =>
            setHistory({ sessionId, offset: Math.max(0, historyOffset - 100) })
          }
        >
          Newer history
        </button>
        <button
          className={button}
          disabled={
            busy ||
            rows.filter((r) =>
              ["completed", "failed", "cancelled"].includes(r.state),
            ).length < 100
          }
          onClick={() => setHistory({ sessionId, offset: historyOffset + 100 })}
        >
          Older history
        </button>
      </div>
      <details className="space-y-2">
        <summary>New conversation from selected context</summary>
        <p className={muted}>
          Start a new conversation with these sources. History and task
          permissions are not copied.
        </p>
        <button
          className={button}
          disabled={busy || active}
          onClick={() =>
            void run(async () => {
              const c = await deskClient.context(sessionId);
              setContext(c.items);
              setSelected(c.items.map((_, i) => i));
            })
          }
        >
          Preview selected context
        </button>
        {context && (
          <>
            <Field label="Conversation title">
              <input
                className={input}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
            </Field>
            {context.map((c, i) => (
              <label className="block" key={i}>
                <input
                  type="checkbox"
                  checked={selected.includes(i)}
                  onChange={(e) =>
                    setSelected((old) =>
                      e.target.checked
                        ? [...old, i]
                        : old.filter((n) => n !== i),
                    )
                  }
                />
                {c.role}: {c.object.kind} · {c.object.revision.slice(0, 10)}
              </label>
            ))}
            {!context.length && (
              <p className={muted}>
                First select the research items in the conversation’s Sources
                panel.
              </p>
            )}
            <button
              className={button}
              disabled={busy || active || !selected.length}
              onClick={() =>
                void run(async () => {
                  const result = await programClient.queue(sessionId, {
                    action: "branch",
                    title,
                    items: context.filter((_, i) => selected.includes(i)),
                    operationId: operation(),
                  });
                  await onBranch(result.session.id);
                })
              }
            >
              Start a new conversation with these sources
            </button>
          </>
        )}
      </details>
    </details>
  );
}
