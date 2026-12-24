/** A step automation's detail pane, in the order every type shares: status,
 * name and reason; Results; Start, Pause, Resume, Stop, Open conversation and
 * Delete; Activity; Steps and limits; Technical details. */
import { RecordedUsage } from "./Budget";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import { useCallback, useEffect, useRef, useState } from "react";
import { stateLabel, taskTime } from "../../lib/taskPresentation";
import { taskClient } from "../../lib/taskClient";
import { replyCorrections, runAgain } from "../../lib/taskRuns";
import {
  type Receipt,
  type TaskEvent,
  type TaskRun,
} from "../../lib/taskTypes";
import { confirmStop, DeleteButton, Outline, Status } from "./shared";
import ReportIssueLink from "../ReportIssueLink";
import Output from "./Output";
import ScopePreview from "./ScopePreview";
import Recovery from "./Recovery";
import Results, { taskResults } from "./Results";
import { TechnicalDetails } from "./TechnicalDetails";
import { workbenchErrorMessage } from "../../lib/workbenchError";

const UNRESOLVED = ["unknown", "failed"];
/** The backend returns events after a sequence in pages of this size. */
const EVENT_PAGE = 100;
interface EventLog {
  runId: string;
  /** The newest sequence on screen. */
  last: number;
  /** Whether events past `last` were left for "Load more". */
  more: boolean;
  /** Reads run one at a time, so each starts after the one before it. */
  queue: Promise<void>;
}
const newLog = (runId: string): EventLog => ({
  runId,
  last: 0,
  more: false,
  queue: Promise.resolve(),
});
/** Past its deadline a wait still takes input, and that starts a new deadline. */
function lateInput(run: TaskRun) {
  return (
    run.state === "attention" &&
    run.deadlineAt <= Date.now() / 1000 &&
    !Object.values(run.progress.receipts).some((r) =>
      UNRESOLVED.includes(r.state),
    )
  );
}
function acceptsInput(run: TaskRun) {
  return (
    ["waiting", "paused", "running", "queued"].includes(run.state) ||
    lateInput(run)
  );
}
function InputForm({
  run,
  receipt,
  onUpdated,
  onError,
}: {
  run: TaskRun;
  receipt: Receipt;
  onUpdated: (run: TaskRun) => void;
  onError: (error: string) => void;
}) {
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const op = useRef(crypto.randomUUID());
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        setBusy(true);
        void taskClient
          .input(run.id, receipt.address, value, op.current)
          .then(onUpdated)
          .catch((e) => onError(workbenchErrorMessage(e)))
          .finally(() => setBusy(false));
      }}
    >
      <label className="task-field">
        {receipt.label}
        <textarea
          className="ui-input"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          rows={3}
        />
      </label>
      <Button type="submit" variant="primary" disabled={busy || !value.trim()}>
        Provide input
      </Button>
      {receipt.wakeAt && (
        <p className="task-muted">Timeout: {taskTime(receipt.wakeAt)}</p>
      )}
      {lateInput(run) && (
        <p className="task-muted">
          The deadline has passed. Providing input continues this automation
          with a new {run.chain.limits.deadlineHours}-hour deadline.
        </p>
      )}
    </form>
  );
}
export default function Detail({
  run,
  onUpdated,
  onClose,
  onConversation,
  onRunAgain,
  onDelete,
  background = null,
  onBackgroundSetup,
}: {
  run: TaskRun;
  onUpdated: (run: TaskRun) => void;
  /** Receives the new run: started for a schedule, else ready to start. */
  onRunAgain?: (run: TaskRun) => void;
  onClose: () => void;
  onConversation?: (id: string) => void | Promise<void>;
  onDelete?: () => Promise<void>;
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  const [events, setEvents] = useState<TaskEvent[]>([]);
  const [moreEvents, setMoreEvents] = useState(false);
  const [loadingEvents, setLoadingEvents] = useState(false);
  const log = useRef<EventLog>(newLog(run.id));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [correctedPapers, setCorrectedPapers] = useState<
    Record<string, string>
  >({});
  const corrections = replyCorrections(run);
  const [saved, setSaved] = useState(false);
  const terminal = ["finished", "cancelled", "failed"].includes(run.state);
  useEffect(() => {
    // History cleanup never removes a result nobody has opened.
    if (terminal) void taskClient.markSeen(run.id).catch(() => undefined);
  }, [run.id, terminal]);
  /** Appends the next page of the activity log. A log for another run, or a
   * page already on screen, is dropped. */
  const readEvents = useCallback(() => {
    const current = log.current;
    current.queue = current.queue
      .then(async () => {
        if (log.current !== current) return;
        const page = await taskClient.events(current.runId, current.last);
        if (log.current !== current) return;
        const fresh = page.filter((e) => e.sequence > current.last);
        if (fresh.length) current.last = fresh[fresh.length - 1].sequence;
        current.more = page.length >= EVENT_PAGE;
        setEvents((old) => [...old, ...fresh]);
        setMoreEvents(current.more);
      })
      .catch((e) => {
        if (log.current === current) setError(workbenchErrorMessage(e));
      });
    return current.queue;
  }, []);
  useEffect(() => {
    if (log.current.runId !== run.id) {
      log.current = newLog(run.id);
      setEvents([]);
      setMoreEvents(false);
    }
    // A new revision adds events at the end. Read them unless older pages are
    // still waiting behind "Load more", which reaches them in order.
    if (!log.current.more) void readEvents();
  }, [run.id, run.revision, readEvents]);
  async function control(action: string) {
    if (action === "stop" && !(await confirmStop(run.name))) return;
    setBusy(true);
    setError("");
    try {
      onUpdated(
        await taskClient.control(
          run,
          action,
          action === "retry" && corrections.length
            ? Object.fromEntries(
                corrections.map((r) => [
                  r.address,
                  correctedPapers[r.address] ?? "",
                ]),
              )
            : undefined,
        ),
      );
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function perform(action?: () => Promise<unknown>) {
    if (!action) return;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  const receipts = Object.values(run.progress.receipts).sort(
    (a, b) =>
      (a.sequence ?? 0) - (b.sequence ?? 0) ||
      a.startedAt - b.startedAt ||
      a.address.localeCompare(b.address, undefined, { numeric: true }),
  );
  // As the list says it, whatever the other branches do.
  const asking =
    ["waiting", "running", "queued"].includes(run.state) &&
    receipts.some((r) => r.state === "input");
  return (
    <section className="task-detail" aria-label="Automation details">
      <div className="task-section-heading">
        <div>
          <Status state={asking ? "awaitingInput" : run.state} />
          <h2>{run.name}</h2>
        </div>
        <IconButton label="Close automation details" onClick={onClose}>
          <Icon name="close" />
        </IconButton>
      </div>
      <p>{run.reason || run.chain.description}</p>
      <Results
        items={taskResults(run, setError, onConversation)}
        projectId={run.scope.workspaceId}
      />
      <RecordedUsage id={run.id} revision={run.revision} />
      {run.state === "draft" && (
        <ScopePreview
          run={run}
          background={background}
          onBackgroundSetup={onBackgroundSetup}
        />
      )}
      <div className="task-actions">
        {!run.missionId && (
          <>
            {run.state === "draft" && (
              <Button
                variant="primary"
                disabled={busy}
                onClick={() => void control("start")}
              >
                Start
              </Button>
            )}
            {["running", "queued", "waiting"].includes(run.state) && (
              <Button disabled={busy} onClick={() => void control("pause")}>
                Pause
              </Button>
            )}
            {run.state === "paused" && (
              <Button
                variant="primary"
                disabled={busy}
                onClick={() => void control("resume")}
              >
                Resume
              </Button>
            )}
            {!terminal && run.state !== "cancelling" && (
              <Button
                variant="quiet"
                disabled={busy}
                onClick={() => void control("stop")}
              >
                Stop
              </Button>
            )}
          </>
        )}
        {onRunAgain && !run.missionId && terminal && (
          <Button
            disabled={busy}
            onClick={() =>
              void perform(async () => onRunAgain(await runAgain(run)))
            }
          >
            Run again
          </Button>
        )}
        {run.scope.sessionId && onConversation && (
          <Button
            onClick={() => {
              void Promise.resolve(onConversation(run.scope.sessionId!)).catch(
                (e) => setError(workbenchErrorMessage(e)),
              );
            }}
          >
            Open conversation
          </Button>
        )}
        {onDelete && !run.missionId && terminal && (
          <DeleteButton
            disabled={busy}
            onDelete={() => void perform(onDelete)}
          />
        )}
      </div>
      {run.missionId && (
        <p className="task-muted">
          Managed by an investigation. Use its controls to pause, stop or
          recover this action.
        </p>
      )}
      {!run.missionId && run.state === "attention" && (
        <Recovery
          key={run.revision}
          run={run}
          busy={busy}
          correctedPapers={correctedPapers}
          onCorrectedPapers={setCorrectedPapers}
          onControl={control}
        />
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error} <ReportIssueLink />
        </Notice>
      )}
      {run.progress.limitReached && (
        <Notice tone="warning">
          The review limit was reached. The final file is the last version
          reviewed. Unresolved findings appear below.
        </Notice>
      )}
      {receipts.length ? (
        <ol className="task-activity" aria-label="Step activity">
          {receipts.map((r) => (
            <li key={r.operation}>
              <div className="task-section-heading">
                <div>
                  <h3>{r.label}</h3>
                  <small className="task-muted">{taskTime(r.startedAt)}</small>
                </div>
                <Status state={r.state === "timer" ? "waiting" : r.state} />
              </div>
              {r.error &&
                (r.state === "retrying" ? (
                  <p className="task-muted">{r.error}</p>
                ) : (
                  <Notice tone="error">
                    {r.error} <ReportIssueLink />
                  </Notice>
                ))}
              {r.state === "retrying" ? (
                <div className="task-actions">
                  <span className="task-muted">{taskTime(r.wakeAt)}</span>
                  {!run.missionId && run.state !== "paused" && !terminal && (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => void control("tryNow")}
                    >
                      Try now
                    </Button>
                  )}
                </div>
              ) : r.state === "input" ? (
                acceptsInput(run) ? (
                  <InputForm
                    run={run}
                    receipt={r}
                    onUpdated={onUpdated}
                    onError={setError}
                  />
                ) : (
                  <p className="task-muted">
                    This automation can&rsquo;t take input right now.
                  </p>
                )
              ) : r.state === "timer" ? (
                <p className="task-muted">Resumes {taskTime(r.wakeAt)}</p>
              ) : (
                r.output !== null && (
                  <Output receipt={r} runId={run.id} onError={setError} />
                )
              )}
            </li>
          ))}
        </ol>
      ) : (
        <Outline steps={run.chain.steps} />
      )}
      <details className="task-disclosure">
        <summary>Steps and limits</summary>
        <Outline steps={run.chain.steps} />
        <dl className="grid grid-cols-2 gap-2 text-ui-label">
          <dt>Maximum assistant steps</dt>
          <dd>{run.chain.limits.maxActions}</dd>
          <dt>Deadline</dt>
          <dd>{run.chain.limits.deadlineHours} hours</dd>
          <dt>API allowance</dt>
          <dd>
            {run.chain.limits.maxApiCostCents == null
              ? "No additional cap"
              : `$${(run.chain.limits.maxApiCostCents / 100).toFixed(2)}`}
          </dd>
        </dl>
        <div className="task-actions">
          <Button
            size="sm"
            onClick={() => {
              void taskClient
                .saveChain(run.chain)
                .then(() => setSaved(true))
                .catch((e) => setError(workbenchErrorMessage(e)));
            }}
          >
            {saved
              ? "Saved to your automation templates"
              : "Save as an automation template"}
          </Button>
          <Button
            size="sm"
            onClick={() => {
              void taskClient
                .exportChain(run.chain)
                .catch((e) => setError(workbenchErrorMessage(e)));
            }}
          >
            Export definition…
          </Button>
        </div>
      </details>
      <details className="task-disclosure">
        <summary>Activity log</summary>
        <ol className="task-event-log">
          {events.map((e) => (
            <li key={e.sequence}>
              <time>{taskTime(e.at)}</time>
              <span>{e.detail}</span>
              {e.attempts?.map((receipt) => (
                <details className="task-disclosure" key={receipt.operation}>
                  <summary>
                    Earlier attempt: {receipt.label} ·{" "}
                    {stateLabel(receipt.state)}
                  </summary>
                  {receipt.error && (
                    <Notice tone="error">{receipt.error}</Notice>
                  )}
                  <Output receipt={receipt} runId={run.id} onError={setError} />
                </details>
              ))}
            </li>
          ))}
        </ol>
        {moreEvents && (
          <Button
            size="sm"
            disabled={loadingEvents}
            onClick={() => {
              setLoadingEvents(true);
              void readEvents().finally(() => setLoadingEvents(false));
            }}
          >
            Load more events
          </Button>
        )}
      </details>
      <TechnicalDetails
        rows={[
          ["Automation ID", run.id],
          ["Conversation ID", run.scope.sessionId],
          ["Project ID", run.scope.workspaceId],
          ["Folder", run.scope.runtimeRoot],
        ]}
        record={run}
      />
    </section>
  );
}
