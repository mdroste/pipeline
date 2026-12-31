/** A step automation's detail pane, in the order of RunParts: its name, status
 * and reason; its question or recovery; its controls; Results and progress;
 * each step's activity; then Steps and limits, Usage, Activity log and
 * Technical details. */
import useAction from "../../hooks/useAction";
import { RecordedUsage } from "./Budget";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import { useCallback, useEffect, useRef, useState } from "react";
import { plural } from "../../lib/format";
import { stateLabel, taskTime } from "../../lib/taskPresentation";
import { taskClient } from "../../lib/taskClient";
import { actionBudget, replyCorrections, runAgain } from "../../lib/taskRuns";
import { type TaskEvent, type TaskRun } from "../../lib/taskTypes";
import { confirmStop, DeleteButton, Outline, Status } from "./shared";
import Output from "./Output";
import KeepRunning from "./KeepRunning";
import { limitFacts } from "./limits";
import ScopePreview from "./ScopePreview";
import { START_LABEL } from "./BuilderShell";
import Recovery from "./Recovery";
import Results, { taskResults } from "./Results";
import { RunHeader, RunProgress } from "./RunParts";
import { TechnicalDetails } from "./TechnicalDetails";
import WaitingQuestions, {
  inputTiming,
  type QuestionControl,
} from "./WaitingQuestions";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The backend returns events after a sequence in pages of this size. */
const EVENT_PAGE = 100;
interface EventLog {
  runId: string;
  /** The newest sequence on screen. */
  last: number;
  /** Whether events past `last` were left for "Show more". */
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
  const { busy: acting, error, setError, run: act } = useAction();
  const [answering, setAnswering] = useState(false);
  const busy = acting || answering;
  const questions = useRef<QuestionControl>(null);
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
  }, [setError]);
  useEffect(() => {
    if (log.current.runId !== run.id) {
      log.current = newLog(run.id);
      setEvents([]);
      setMoreEvents(false);
    }
    // A new revision adds events at the end. Read them unless older pages are
    // still waiting behind "Show more", which reaches them in order.
    if (!log.current.more) void readEvents();
  }, [run.id, run.revision, readEvents]);
  async function control(action: string) {
    if (action === "stop" && !(await confirmStop(run.name))) return;
    await act(async () =>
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
      ),
    );
  }
  async function perform(action?: () => Promise<unknown>) {
    if (action) await act(action);
  }
  const receipts = Object.values(run.progress.receipts).sort(
    (a, b) =>
      (a.sequence ?? 0) - (b.sequence ?? 0) ||
      a.startedAt - b.startedAt ||
      a.address.localeCompare(b.address, undefined, { numeric: true }),
  );
  const pending = receipts.filter((r) => r.state === "input");
  const timing = inputTiming(run);
  // While waiting the scheduler may put a question verbatim in the reason.
  // Leave it in its own form, especially when a parallel question is active.
  const reason = run.reason || run.chain.description;
  const repeatsQuestion =
    timing.allowed && pending.some((r) => r.label === reason);
  // As the list says it, whatever the other branches do.
  const asking =
    ["waiting", "running", "queued"].includes(run.state) && pending.length > 0;
  const { used, limit } = actionBudget(run);
  return (
    <section className="task-detail" aria-label="Automation details">
      <RunHeader
        title={run.name}
        state={asking ? "awaitingInput" : run.state}
        onClose={onClose}
      />
      {reason && !repeatsQuestion && <p>{reason}</p>}
      {pending.length > 0 && (
        <WaitingQuestions
          key={run.id}
          ref={questions}
          run={run}
          pending={pending}
          timing={timing}
          busy={busy}
          onBusy={setAnswering}
          onUpdated={onUpdated}
        />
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
      {run.state === "draft" && (
        <>
          <ScopePreview run={run} />
          <KeepRunning background={background} onTurnOn={onBackgroundSetup} />
        </>
      )}
      <div className="ui-actions">
        {!run.missionId && (
          <>
            {run.state === "draft" && (
              <Button
                variant="primary"
                disabled={busy}
                onClick={() => void control("start")}
              >
                {START_LABEL}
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
        <p className="ui-muted">
          Managed by an investigation. Use its controls to pause, stop or
          recover this action.
        </p>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      <Results
        items={taskResults(run, setError, onConversation)}
        projectId={run.scope.workspaceId}
      />
      {run.state !== "draft" && (
        <RunProgress parts={[`${used} of ${plural(limit, "action")}`]} />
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
              <SectionHeading
                level={3}
                action={
                  <Status state={r.state === "timer" ? "waiting" : r.state} />
                }
              >
                {r.label}
              </SectionHeading>
              <small className="ui-muted">{taskTime(r.startedAt)}</small>
              {r.error &&
                (r.state === "retrying" ? (
                  <p className="ui-muted">{r.error}</p>
                ) : (
                  <Notice variant="inline" tone="error">
                    {r.error}
                  </Notice>
                ))}
              {r.state === "retrying" ? (
                <div className="ui-actions">
                  {r.wakeAt != null && (
                    <span className="ui-muted">
                      Next retry {taskTime(r.wakeAt)}
                    </span>
                  )}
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
                timing.allowed ? (
                  <Button
                    size="sm"
                    variant="link"
                    disabled={busy}
                    onClick={() => questions.current?.open(r.operation)}
                  >
                    Answer question
                  </Button>
                ) : (
                  <p className="ui-muted">
                    This question can’t be answered right now.
                  </p>
                )
              ) : r.state === "timer" ? (
                r.wakeAt != null && (
                  <p className="ui-muted">Resumes {taskTime(r.wakeAt)}</p>
                )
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
      <Fold title="Steps and limits">
        <Outline steps={run.chain.steps} />
        <Facts>
          {limitFacts({
            maxActions: run.chain.limits.maxActions,
            deadlineHours: run.chain.limits.deadlineHours,
            maxApiCostCents: run.chain.limits.maxApiCostCents,
          }).map(([label, value]) => (
            <Fact key={label} label={label}>
              {value}
            </Fact>
          ))}
        </Facts>
        <div className="ui-actions">
          <Button
            size="sm"
            onClick={() => {
              void taskClient
                .saveChain(run.chain)
                .then(() => setSaved(true))
                .catch((e) => setError(workbenchErrorMessage(e)));
            }}
          >
            Save as template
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
        {saved && (
          <p className="ui-muted" role="status">
            Saved “{run.chain.name}” as a template.
          </p>
        )}
      </Fold>
      <RecordedUsage id={run.id} revision={run.revision} />
      <Fold title="Activity log">
        <ol className="task-event-log">
          {events.map((e) => (
            <li key={e.sequence}>
              <time>{taskTime(e.at)}</time>
              <span>{e.detail}</span>
              {e.attempts?.map((receipt) => (
                <Fold
                  key={receipt.operation}
                  className="basis-full"
                  title={`Earlier attempt: ${receipt.label}`}
                  detail={stateLabel(receipt.state)}
                >
                  {receipt.error && (
                    <Notice variant="inline" tone="error">
                      {receipt.error}
                    </Notice>
                  )}
                  <Output receipt={receipt} runId={run.id} onError={setError} />
                </Fold>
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
            Show more
          </Button>
        )}
      </Fold>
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
