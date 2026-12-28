/** An investigation's detail pane, in the order every automation type
 * shares: status, name and reason; pending decisions; Results; Start, Pause, Resume, Stop, Open
 * conversation and Delete; the investigation's views; Technical details. */
import useAction from "../../hooks/useAction";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import Tabs from "../../ui/Tabs";
import {
  confirmStop,
  DeleteButton,
  Status,
  StatusDetail,
  OpenCommands,
} from "../tasks/shared";
import Results from "../tasks/Results";
import { RecordView, TechnicalDetails } from "../tasks/TechnicalDetails";
import MissionPlan from "./MissionPlan";
import ClaimAssessment from "../tasks/ClaimAssessment";
import { RecordedUsage } from "../tasks/Budget";
import {
  lazy,
  Suspense,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type Ref,
} from "react";
import {
  missionClient,
  type Mission,
  type MissionQuestion,
} from "../../lib/missionClient";
import { taskTime } from "../../lib/taskPresentation";
import { type Json } from "../../lib/taskTypes";
import useMissionActivity from "./useMissionActivity";
import ReportIssueLink from "../ReportIssueLink";
import { scrollBehavior } from "../../lib/motion";
import { workbenchErrorMessage } from "../../lib/workbenchError";
const ReportViewer = lazy(() => import("../ReportViewer"));

function Answer({
  missionId,
  question,
  terminal,
  onUpdated,
  inputRef,
}: {
  inputRef?: Ref<HTMLTextAreaElement>;
  terminal: boolean;
  missionId: string;
  question: MissionQuestion;
  onUpdated: (m: Mission) => void;
}) {
  const [answer, setAnswer] = useState("");
  const { busy, error, setError, run } = useAction();
  const op = useRef(crypto.randomUUID());
  return (
    <form
      className="mission-question"
      onSubmit={(e) => {
        e.preventDefault();
        if (busy || !answer.trim() || terminal || question.answer !== null)
          return;
        void run(async () =>
          onUpdated(
            await missionClient.answer(
              missionId,
              question.id,
              answer,
              op.current,
            ),
          ),
        );
      }}
    >
      <label className="task-field" htmlFor={`mission-answer-${question.id}`}>
        {question.question}
      </label>
      <p className="task-muted">{question.whyNeeded}</p>
      {question.answer !== null ? (
        <p>
          <strong>Your answer:</strong> {question.answer}
        </p>
      ) : terminal ? (
        <p className="task-muted">Unanswered when the automation ended.</p>
      ) : (
        <>
          <textarea
            ref={inputRef}
            className="ui-input"
            id={`mission-answer-${question.id}`}
            rows={3}
            disabled={busy}
            value={answer}
            onChange={(e) => {
              setError("");
              setAnswer(e.target.value);
              op.current = crypto.randomUUID();
            }}
          />
          {error && (
            <Notice tone="error" role="alert">
              {error} <ReportIssueLink />
            </Notice>
          )}
          <Button type="submit" size="sm" disabled={busy || !answer.trim()}>
            {busy ? "Saving…" : "Send research input"}
          </Button>
        </>
      )}
    </form>
  );
}
type MissionTab =
  "agenda" | "findings" | "decisions" | "methods" | "activity" | "brief";

export default function MissionDetail({
  mission: m,
  onUpdated,
  onClose,
  onConversation,
  onDelete,
  onTask,
}: {
  mission: Mission;
  onUpdated: (m: Mission) => void;
  onClose: () => void;
  onConversation?: (id: string) => void | Promise<void>;
  onDelete?: () => Promise<void>;
  onTask?: (id: string) => void | Promise<void>;
}) {
  const [tab, setTab] = useState<MissionTab>("agenda");
  const firstAnswer = useRef<HTMLTextAreaElement>(null);
  const [decisionJump, setDecisionJump] = useState(0);
  // The tabs mount only the active view. Wait for the field, and move
  // focus only on a requested jump, including a repeat on Decisions.
  useLayoutEffect(() => {
    if (!decisionJump) return;
    firstAnswer.current?.focus({ preventScroll: true });
    firstAnswer.current?.form?.scrollIntoView?.({
      block: "nearest",
      behavior: scrollBehavior(),
    });
  }, [decisionJump]);
  const { busy, error, setError, run } = useAction();
  const activity = useMissionActivity(
    m.id,
    m.revision,
    tab === "activity",
    setError,
  );
  const [evidence, setEvidence] = useState<{ id: string; value: Json } | null>(
    null,
  );
  const evidenceVersion = useRef(0);
  const evidenceSection = useRef<HTMLElement>(null);
  const evidenceHeading = useRef<HTMLHeadingElement>(null);
  const evidenceOpener = useRef<HTMLElement | null>(null);
  useEffect(
    () => () => {
      evidenceVersion.current++;
    },
    [],
  );
  useEffect(() => {
    // The viewer renders below the tab panel; bring it into view and focus.
    if (!evidence) return;
    evidenceSection.current?.scrollIntoView?.({
      block: "start",
      behavior: scrollBehavior(),
    });
    evidenceHeading.current?.focus({ preventScroll: true });
  }, [evidence]);
  async function control(action: string) {
    if (action === "stop" && !(await confirmStop(m.definition.name))) return;
    await run(async () => onUpdated(await missionClient.control(m, action)));
  }
  async function remove() {
    if (onDelete) await run(onDelete);
  }
  async function openEvidence(id: string, opener: HTMLElement) {
    evidenceOpener.current = opener;
    const version = ++evidenceVersion.current;
    setEvidence(null);
    try {
      const value = await missionClient.evidence(m.id, id);
      if (version === evidenceVersion.current) setEvidence({ id, value });
    } catch (e) {
      if (version === evidenceVersion.current)
        setError(workbenchErrorMessage(e));
    }
  }
  async function exportBrief(format: "markdown" | "json") {
    try {
      await missionClient.export(m.id, format);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    }
  }
  const terminal = ["completed", "exhausted", "stopped"].includes(m.state);
  const retrying = m.state === "running" && !!m.retryAt;
  const asking =
    m.state === "waiting" &&
    m.rounds[m.rounds.length - 1]?.plan.disposition !== "waitForChange";
  const shown = retrying ? "retrying" : asking ? "awaitingInput" : m.state;
  const pending = m.questions.filter((q) => q.answer === null);
  const unanswered = pending.length;
  const needsAnswer = asking && unanswered > 0;
  // Readable names for evidence, numbered in the order the record lists it.
  const evidenceNames = new Map<string, string>();
  const evidenceName = (id: string) => {
    if (!evidenceNames.has(id))
      evidenceNames.set(id, `Evidence ${evidenceNames.size + 1}`);
    return evidenceNames.get(id)!;
  };
  for (const r of m.rounds) Object.keys(r.evidence).forEach(evidenceName);
  const assessedRound = [...m.rounds].reverse().find((r) => r.challenge);
  const latest = assessedRound?.challenge;
  async function acceptAssessment() {
    const subject = assessedRound?.claimRecord?.subjectVersion;
    if (subject === undefined) return;
    await run(async () => onUpdated(await missionClient.accept(m, subject)));
  }
  const navigate = (
    callback: ((id: string) => void | Promise<void>) | undefined,
    id: string,
  ) => {
    if (callback)
      void Promise.resolve(callback(id)).catch((e) =>
        setError(workbenchErrorMessage(e)),
      );
  };
  return (
    <section
      className="task-detail mission-detail"
      aria-label="Investigation details"
    >
      <div className="task-section-heading">
        <div>
          <Status state={shown} />
          <StatusDetail state={shown} kind="research" />
          <h2 tabIndex={-1}>{m.definition.name}</h2>
        </div>
        <IconButton label="Close investigation details" onClick={onClose}>
          <Icon name="close" />
        </IconButton>
      </div>
      {!needsAnswer && <p>{m.definition.objective}</p>}
      <p className="mission-reason" role="status">
        {m.reason}
      </p>
      {needsAnswer && (
        <div className="task-actions">
          <Button
            size="sm"
            variant="primary"
            onClick={() => {
              setTab("decisions");
              setDecisionJump((n) => n + 1);
            }}
          >
            {unanswered === 1
              ? "Answer question"
              : `Answer ${unanswered} questions`}
          </Button>
          {m.deadlineAt != null && (
            <span className="task-muted">
              Deadline {taskTime(m.deadlineAt)}
            </span>
          )}
        </div>
      )}
      {needsAnswer && <p>{m.definition.objective}</p>}
      <Results
        projectId={m.workspaceId}
        items={[
          ...(m.brief
            ? [
                {
                  key: "brief",
                  name: "Research brief",
                  detail: "Evidence links, limitations, and open questions",
                  open: () => setTab("brief"),
                  save: () => void exportBrief("markdown"),
                },
              ]
            : []),
          ...(m.definition.policy.allowEdits && m.rounds.length
            ? [
                {
                  key: "edits",
                  name: "Edits in a review copy",
                  detail: "Accept or discard them in Assistant edits",
                  showIn: "edits" as const,
                },
              ]
            : []),
        ]}
      />
      <div className="mission-metrics" aria-label="Investigation resource use">
        <span>
          <strong>
            {m.rounds.length} / {m.definition.budget.maxRounds}
          </strong>{" "}
          rounds
        </span>
        <span>
          <strong>
            {m.actionsReserved} / {m.definition.budget.maxActions}
          </strong>{" "}
          actions
        </span>
        <span>
          <strong>
            {(m.activeSeconds / 3600).toFixed(1)} /{" "}
            {(m.definition.budget.activeSeconds / 3600).toFixed(1)}
          </strong>{" "}
          active hours
        </span>
      </div>
      {m.deadlineAt && (
        <p className="task-muted">
          {!needsAnswer && <>Deadline: {taskTime(m.deadlineAt)} · </>}
          {m.attentionCount} interruptions requiring attention
        </p>
      )}
      {m.state === "draft" && <MissionPlan mission={m} />}
      {!terminal && m.capabilities.some((c) => c.unavailable) && (
        <Notice tone="warning">
          Waiting for your approval:{" "}
          {m.capabilities
            .filter((c) => c.unavailable)
            .map((c) => c.name)
            .join(", ")}
          . Choose Run in Project settings → Commands, check the command, then
          choose Authorize this command and run.{" "}
          <OpenCommands projectId={m.workspaceId} />
        </Notice>
      )}
      <RecordedUsage id={m.id} revision={m.revision} />
      <div className="task-actions">
        {m.state === "draft" && (
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => void control("start")}
          >
            Start
          </Button>
        )}
        {retrying && (
          <>
            <span className="task-muted">
              Next retry {taskTime(m.retryAt!)}
            </span>
            <Button disabled={busy} onClick={() => void control("tryNow")}>
              Try now
            </Button>
          </>
        )}
        {["queued", "running", "waiting"].includes(m.state) && (
          <Button disabled={busy} onClick={() => void control("pause")}>
            Pause
          </Button>
        )}
        {m.state === "paused" && (
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => void control("resume")}
          >
            Resume
          </Button>
        )}
        {!terminal && m.state !== "stopping" && (
          <Button
            variant="quiet"
            disabled={busy}
            onClick={() => void control("stop")}
          >
            Stop
          </Button>
        )}
        {m.sourceSessionId && onConversation && (
          <Button onClick={() => navigate(onConversation, m.sourceSessionId)}>
            Open conversation
          </Button>
        )}
        {onDelete && terminal && (
          <DeleteButton disabled={busy} onDelete={() => void remove()} />
        )}
      </div>
      {m.state === "attention" && (
        <Notice
          tone="warning"
          action={
            <>
              {m.activeChild && (
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => void control("reconcile")}
                >
                  Check saved results and update status
                </Button>
              )}
              {m.activeChild && (
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => void control("retry")}
                >
                  Retry interrupted action
                </Button>
              )}
              <Button
                size="sm"
                disabled={busy}
                onClick={() => void control("reconsider")}
              >
                Reconsider the agenda
              </Button>
              {m.activeChild && onTask && (
                <Button
                  size="sm"
                  onClick={() => navigate(onTask, m.activeChild!)}
                >
                  Inspect action
                </Button>
              )}
            </>
          }
        >
          Inspect the recorded work before retrying. A retry can repeat effects
          whose outcome was not recorded, and uses the remaining automation
          budget.
        </Notice>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error} <ReportIssueLink />
        </Notice>
      )}
      <Tabs
        label="Investigation details"
        className="mission-tabs"
        panelClassName="mission-tabpanel"
        value={tab}
        onChange={setTab}
        tabs={[
          { value: "agenda", label: "Agenda" },
          { value: "findings", label: "Findings" },
          {
            value: "decisions",
            label: unanswered ? `Decisions (${unanswered})` : "Decisions",
          },
          { value: "methods", label: "Methods" },
          { value: "activity", label: "Activity" },
          { value: "brief", label: "Brief" },
        ]}
      >
        {tab === "agenda" && (
          <>
            {m.rounds.some((r) => r.finding) && (
              <p>Investigation brief retained.</p>
            )}
            <ClaimAssessment
              record={assessedRound?.claimRecord}
              earlier={!!latest}
              busy={busy}
              onAccept={
                assessedRound === m.rounds.at(-1)
                  ? () => void acceptAssessment()
                  : undefined
              }
            />
            <h3>Original completion criteria</h3>
            <ol className="mission-criteria">
              {m.definition.criteria.map((criterion, i) => {
                const assessment = latest?.criteria.find(
                  (a) => a.criterion === i,
                );
                return (
                  <li key={i}>
                    <strong>{criterion}</strong>
                    <span className="task-muted">
                      {assessment
                        ? `${assessment.status === "met" ? "AI reviewer marked this criterion met" : assessment.status}: ${assessment.explanation}`
                        : "Awaiting assessment"}
                    </span>
                    {assessment?.evidenceIds.map((id) => (
                      <button
                        className="ui-button ui-button--link ui-button--sm mission-evidence-link"
                        key={id}
                        onClick={(e) => void openEvidence(id, e.currentTarget)}
                      >
                        {evidenceName(id)}
                      </button>
                    ))}
                  </li>
                );
              })}
            </ol>
            <h3>Research agenda</h3>
            {m.goals.length ? (
              m.goals.map((goal) => (
                <article className="mission-goal" key={goal.id}>
                  <div className="task-section-heading">
                    <strong>{goal.question}</strong>
                    <span className="task-muted">{goal.state}</span>
                  </div>
                  <p>{goal.rationale}</p>
                  <p>
                    <strong>Resolving evidence:</strong>{" "}
                    {goal.resolvingEvidence}
                  </p>
                  {goal.dependsOn.length > 0 && (
                    <p className="task-muted">
                      Depends on {goal.dependsOn.join(", ")}
                    </p>
                  )}
                  {goal.assessment && <p>{goal.assessment}</p>}
                </article>
              ))
            ) : (
              <p className="task-muted">
                The planner will propose goals and compare the first useful
                investigations after you start.
              </p>
            )}
            {m.rounds[m.rounds.length - 1]?.selected && (
              <div className="mission-next">
                <h3>Selected investigation</h3>
                <p>{m.rounds[m.rounds.length - 1]!.selected!.question}</p>
                <p className="task-muted">
                  {m.rounds[m.rounds.length - 1]!.plan.selectionReason}
                </p>
              </div>
            )}
          </>
        )}
        {tab === "findings" && (
          <>
            {m.rounds.length ? (
              [...m.rounds].reverse().map((r) => (
                <article className="mission-round" key={r.number}>
                  <h3>
                    Round {r.number}:{" "}
                    {r.selected?.question ?? "Agenda assessment"}
                  </h3>
                  <p>{r.plan.summary}</p>
                  <p className="task-muted">{r.plan.selectionReason}</p>
                  {r.finding && (
                    <>
                      <h4>Investigation</h4>
                      <p>{r.finding.summary}</p>
                      <p>
                        <strong>Outcome:</strong> {r.finding.outcome}
                      </p>
                      <p>
                        <strong>Method and domain:</strong> {r.finding.method} ·{" "}
                        {r.finding.testedDomain}
                      </p>
                      {r.finding.limitations.length > 0 && (
                        <ul>
                          {r.finding.limitations.map((v, i) => (
                            <li key={i}>{v}</li>
                          ))}
                        </ul>
                      )}
                    </>
                  )}
                  {r.challenge && (
                    <>
                      <h4>Independent challenge · {r.challenge.outcome}</h4>
                      <ClaimAssessment
                        record={r.claimRecord}
                        earlier={true}
                        busy={busy}
                      />
                      <p>{r.challenge.summary}</p>
                      <p className="task-muted">{r.challenge.testedDomain}</p>
                      {r.challenge.unresolved.length > 0 && (
                        <ul>
                          {r.challenge.unresolved.map((v, i) => (
                            <li key={i}>{v}</li>
                          ))}
                        </ul>
                      )}
                    </>
                  )}
                  <div className="task-actions">
                    {Object.keys(r.evidence).map((id) => (
                      <Button
                        size="sm"
                        key={id}
                        onClick={(e) => void openEvidence(id, e.currentTarget)}
                      >
                        {evidenceName(id)}
                      </Button>
                    ))}
                  </div>
                  <details className="task-disclosure">
                    <summary>Alternatives considered</summary>
                    {r.plan.candidates.map((c) => (
                      <div key={c.id}>
                        <h4>{c.question}</h4>
                        <p>{c.rationale}</p>
                        <p>Uncertainty: {c.uncertainty}</p>
                        <ul>
                          {c.possibleOutcomes.map((outcome, i) => (
                            <li key={i}>{outcome}</li>
                          ))}
                        </ul>
                        <p className="task-muted">{c.expectedCost}</p>
                      </div>
                    ))}
                  </details>
                </article>
              ))
            ) : (
              <p className="task-muted">
                Investigations and their evidence will appear here, including
                unsuccessful attempts.
              </p>
            )}
            <p className="task-muted">
              Review the AI’s conclusions yourself, and approve any proposed
              file changes separately.
            </p>
          </>
        )}
        {tab === "decisions" && (
          <>
            {m.questions.length ? (
              m.questions.map((q) => (
                <Answer
                  key={q.id}
                  missionId={m.id}
                  question={q}
                  terminal={terminal || m.state === "stopping"}
                  onUpdated={onUpdated}
                  inputRef={q === pending[0] ? firstAnswer : undefined}
                />
              ))
            ) : (
              <p className="task-muted">No decisions need your input.</p>
            )}
          </>
        )}
        {tab === "methods" && (
          <>
            {m.methods.length
              ? m.methods.map((method) => (
                  <article className="mission-goal" key={method.id}>
                    <h3>{method.name}</h3>
                    <p>
                      <strong>Use when:</strong> {method.whenToUse}
                    </p>
                    <p>{method.procedure}</p>
                    <p>
                      <strong>Limitations:</strong> {method.limitations}
                    </p>
                    <div className="task-actions">
                      {method.evidenceIds.map((id) => (
                        <Button
                          size="sm"
                          key={id}
                          onClick={(e) =>
                            void openEvidence(id, e.currentTarget)
                          }
                        >
                          {evidenceName(id)}
                        </Button>
                      ))}
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() =>
                          void run(async () =>
                            onUpdated(
                              await missionClient.retainMethod(
                                m,
                                method.id,
                                !method.retained,
                              ),
                            ),
                          )
                        }
                      >
                        {method.retained
                          ? "Remove from retained methods"
                          : "Save for reuse"}
                      </Button>
                    </div>
                  </article>
                ))
              : null}
            <p className="task-muted">
              Save a proposed method to reuse it in this project. Its evidence
              and limitations stay attached; review them before reuse. Select a
              method for each automation.
            </p>
          </>
        )}
        {tab === "activity" && (
          <>
            <h3>Role conversations</h3>
            <div className="task-actions">
              {(
                [
                  ["Planner", m.plannerScope],
                  ["Investigator", m.scope],
                  ["Challenger", m.challengerScope],
                ] as const
              ).map(
                ([label, scope]) =>
                  scope.sessionId && (
                    <Button
                      size="sm"
                      key={label}
                      disabled={!onConversation}
                      onClick={() => navigate(onConversation, scope.sessionId!)}
                    >
                      {label}
                    </Button>
                  ),
              )}
            </div>
            <h3>Action history</h3>
            {m.childIds.map((id, i) => (
              <button
                className="ui-button ui-button--quiet ui-button--sm mission-child"
                key={id}
                disabled={!onTask}
                onClick={() => navigate(onTask, id)}
              >
                Action {i + 1} · {id === m.activeChild ? "current" : "recorded"}
              </button>
            ))}
            <h3>Automation history</h3>
            <ol className="task-event-log">
              {activity.events.map((e) => (
                <li key={e.sequence}>
                  <time>{taskTime(e.at)}</time>
                  <span>{e.detail}</span>
                </li>
              ))}
            </ol>
            {activity.more && (
              <Button
                size="sm"
                disabled={activity.loading}
                onClick={activity.loadMore}
              >
                {activity.loading ? "Loading activity…" : "Load more activity"}
              </Button>
            )}
            <Button size="sm" onClick={() => void exportBrief("json")}>
              Export complete automation record…
            </Button>
          </>
        )}
        {tab === "brief" && (
          <div className="mission-brief">
            <Suspense
              fallback={<Spinner label="Loading the research brief…" />}
            >
              <ReportViewer markdown={m.brief} initialContentsOpen={false} />
            </Suspense>
          </div>
        )}
      </Tabs>
      {evidence && (
        <section
          ref={evidenceSection}
          className="mission-evidence"
          aria-label="Retained investigation evidence"
        >
          <div className="task-section-heading">
            <h3 ref={evidenceHeading} tabIndex={-1}>
              {evidenceName(evidence.id)}
            </h3>
            <IconButton
              label="Close evidence"
              onClick={() => {
                evidenceVersion.current++;
                setEvidence(null);
                const opener = evidenceOpener.current;
                evidenceOpener.current = null;
                if (opener?.isConnected) opener.focus();
              }}
            >
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
          </div>
          <RecordView value={evidence.value} />
        </section>
      )}
      <TechnicalDetails
        rows={[
          ["Investigation ID", m.id],
          ["Conversation ID", m.sourceSessionId],
          ["Project ID", m.workspaceId],
          ["Folder", m.scope.runtimeRoot],
          ...(evidence
            ? [["Open evidence", evidence.id] as [string, string]]
            : []),
        ]}
        record={{
          definition: m.definition,
          capabilities: m.capabilities,
          children: m.childIds,
        }}
      />
    </section>
  );
}
