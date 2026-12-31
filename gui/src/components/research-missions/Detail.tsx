/** An investigation's detail pane, in the order every automation shares (see
 * tasks/RunParts): its status and reason, its questions or recovery, its
 * controls, Results and progress, its tabs, then the folds. The tabs' contents
 * are in MissionViews. */
import {
  lazy,
  Suspense,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type Ref,
} from "react";
import useAction from "../../hooks/useAction";
import { plural } from "../../lib/format";
import {
  missionClient,
  type Mission,
  type MissionQuestion,
} from "../../lib/missionClient";
import { scrollBehavior } from "../../lib/motion";
import { taskTime } from "../../lib/taskPresentation";
import { type Json } from "../../lib/taskTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import { MenuItem } from "../../ui/Menu";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Spinner from "../../ui/Spinner";
import Tabs from "../../ui/Tabs";
import TextField from "../../ui/TextField";
import Well from "../../ui/Well";
import { START_LABEL } from "../tasks/BuilderShell";
import { RecordedUsage } from "../tasks/Budget";
import KeepRunning from "../tasks/KeepRunning";
import { hours } from "../tasks/limits";
import Results, { EDITS_WAITING } from "../tasks/Results";
import { RecoveryNotice, RunHeader, RunProgress } from "../tasks/RunParts";
import { confirmStop, DeleteButton, OpenCommands } from "../tasks/shared";
import { RecordView, TechnicalDetails } from "../tasks/TechnicalDetails";
import { claimRows } from "../tasks/ClaimAssessment";
import MissionPlan from "./MissionPlan";
import {
  Agenda,
  Findings,
  History,
  Methods,
  type EvidenceRecords,
} from "./MissionViews";
import useMissionActivity from "./useMissionActivity";
const ReportViewer = lazy(() => import("../ReportViewer"));

/** A question from the investigation: a form while it can be answered, then
 * what was said. */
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
  if (question.answer !== null || terminal)
    return (
      <article className="mission-entry">
        <SectionHeading level={3}>{question.question}</SectionHeading>
        <p className="ui-muted">{question.whyNeeded}</p>
        {question.answer !== null ? (
          <Facts>
            <Fact label="Your answer">{question.answer}</Fact>
          </Facts>
        ) : (
          <p className="ui-muted">Unanswered when the automation ended.</p>
        )}
      </article>
    );
  return (
    <form
      className="mission-entry"
      onSubmit={(e) => {
        e.preventDefault();
        if (busy || !answer.trim()) return;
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
      <TextField
        multiline
        ref={inputRef}
        label={question.question}
        help={question.whyNeeded}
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
          {error}
        </Notice>
      )}
      <div className="ui-actions">
        <Button
          type="submit"
          variant="primary"
          size="sm"
          disabled={busy || !answer.trim()}
        >
          Send answer
        </Button>
      </div>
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
  background = null,
  onBackgroundSetup,
}: {
  mission: Mission;
  onUpdated: (m: Mission) => void;
  onClose: () => void;
  onConversation?: (id: string) => void | Promise<void>;
  onDelete?: () => Promise<void>;
  onTask?: (id: string) => void | Promise<void>;
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  const [tab, setTab] = useState<MissionTab>("agenda");
  const firstAnswer = useRef<HTMLTextAreaElement>(null);
  const [decisionJump, setDecisionJump] = useState(0);
  // The tabs mount only the active view. Wait for the field, and move
  // focus only on a requested jump, including a repeat on Questions.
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
    // It opens below the tab panel, so bring it into view and focus.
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
  const records: EvidenceRecords = {
    name: evidenceName,
    open: (id, opener) => void openEvidence(id, opener),
  };
  const assessedRound = [...m.rounds].reverse().find((r) => r.challenge);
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
  const { budget } = m.definition;
  const unapproved = m.capabilities.filter((c) => c.unavailable);
  return (
    <section className="task-detail" aria-label="Investigation details">
      <RunHeader
        title={m.definition.name}
        state={shown}
        kind="research"
        closeLabel="Close investigation details"
        onClose={onClose}
      />
      <p role="status">{m.reason}</p>
      {needsAnswer && (
        <div className="ui-actions">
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
            <span className="ui-muted">Deadline {taskTime(m.deadlineAt)}</span>
          )}
        </div>
      )}
      {!terminal && unapproved.length > 0 && (
        <Notice
          tone="warning"
          action={<OpenCommands projectId={m.workspaceId} />}
        >
          Waiting for your approval: {unapproved.map((c) => c.name).join(", ")}.
          Choose Run in Project settings → Commands, check the command, then
          choose Allow and run.
        </Notice>
      )}
      {m.state === "attention" &&
        (m.activeChild ? (
          <RecoveryNotice
            action="Check saved results"
            busy={busy}
            onAction={() => void control("reconcile")}
            more={
              <>
                <MenuItem
                  disabled={busy}
                  description="May repeat a file change or request, and counts toward the limits"
                  onSelect={() => void control("retry")}
                >
                  Retry interrupted action
                </MenuItem>
                <MenuItem
                  disabled={busy}
                  description="Leaves this action unfinished and plans again, which counts toward the limits"
                  onSelect={() => void control("reconsider")}
                >
                  Reconsider the agenda
                </MenuItem>
                {onTask && (
                  <MenuItem onSelect={() => navigate(onTask, m.activeChild!)}>
                    Open the interrupted action
                  </MenuItem>
                )}
              </>
            }
          >
            The last action did not finish, or its result was not recorded. Open
            it before you retry.
          </RecoveryNotice>
        ) : (
          <RecoveryNotice
            action="Reconsider the agenda"
            busy={busy}
            onAction={() => void control("reconsider")}
          >
            The investigation stopped before it finished. Reconsidering plans
            again, which counts toward the limits.
          </RecoveryNotice>
        ))}
      {m.state === "draft" && (
        <>
          <Well className="my-4">
            <SectionHeading level={3}>Plan and permissions</SectionHeading>
            <MissionPlan mission={m} />
          </Well>
          <KeepRunning background={background} onTurnOn={onBackgroundSetup} />
        </>
      )}
      <div className="ui-actions">
        {m.state === "draft" && (
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => void control("start")}
          >
            {START_LABEL}
          </Button>
        )}
        {retrying && (
          <>
            <span className="ui-muted">Next retry {taskTime(m.retryAt)}</span>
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
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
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
                  detail: EDITS_WAITING,
                  showIn: "edits" as const,
                },
              ]
            : []),
        ]}
      />
      {m.state !== "draft" && (
        <RunProgress
          parts={[
            `${m.rounds.length} of ${plural(budget.maxRounds, "round")}`,
            `${m.actionsReserved} of ${plural(budget.maxActions, "action")}`,
            `${hours(m.activeSeconds)} of ${hours(budget.activeSeconds)} hours running`,
            m.attentionCount > 0 && plural(m.attentionCount, "interruption"),
            m.deadlineAt != null &&
              !needsAnswer &&
              `Deadline ${taskTime(m.deadlineAt)}`,
          ]}
        />
      )}
      <Tabs
        label="Investigation details"
        className="mission-tabs"
        value={tab}
        onChange={setTab}
        tabs={[
          { value: "agenda", label: "Agenda" },
          { value: "findings", label: "Findings" },
          {
            value: "decisions",
            label: unanswered ? `Questions (${unanswered})` : "Questions",
          },
          { value: "methods", label: "Methods" },
          { value: "activity", label: "Activity" },
          { value: "brief", label: "Brief" },
        ]}
      >
        {tab === "agenda" && (
          <Agenda
            mission={m}
            assessed={assessedRound}
            evidence={records}
            busy={busy}
            onAccept={
              assessedRound === m.rounds.at(-1)
                ? () => void acceptAssessment()
                : undefined
            }
          />
        )}
        {tab === "findings" && (
          <Findings rounds={m.rounds} evidence={records} busy={busy} />
        )}
        {tab === "decisions" &&
          (m.questions.length ? (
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
            <EmptyState compact title="No questions." />
          ))}
        {tab === "methods" && (
          <Methods
            mission={m}
            evidence={records}
            busy={busy}
            onRetain={(id, retained) =>
              void run(async () =>
                onUpdated(await missionClient.retainMethod(m, id, retained)),
              )
            }
          />
        )}
        {tab === "activity" && (
          <>
            <section className="mission-section">
              <SectionHeading level={3}>Role conversations</SectionHeading>
              <div className="ui-actions">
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
                        onClick={() =>
                          navigate(onConversation, scope.sessionId!)
                        }
                      >
                        {label}
                      </Button>
                    ),
                )}
              </div>
            </section>
            <History
              mission={m}
              events={activity.events}
              onAction={onTask && ((id) => navigate(onTask, id))}
            >
              <div className="ui-actions">
                {activity.more && (
                  <Button
                    size="sm"
                    disabled={activity.loading}
                    onClick={activity.loadMore}
                  >
                    Show more
                  </Button>
                )}
                <Button size="sm" onClick={() => void exportBrief("json")}>
                  Export complete automation record…
                </Button>
              </div>
            </History>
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
          aria-label="Saved evidence"
        >
          <SectionHeading
            level={3}
            ref={evidenceHeading}
            tabIndex={-1}
            action={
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
                <Icon name="close" />
              </IconButton>
            }
          >
            {evidenceName(evidence.id)}
          </SectionHeading>
          <RecordView value={evidence.value} />
        </section>
      )}
      {m.state !== "draft" && (
        <Fold title="Plan">
          <MissionPlan mission={m} />
        </Fold>
      )}
      <RecordedUsage id={m.id} revision={m.revision} />
      <TechnicalDetails
        rows={[
          ["Investigation ID", m.id],
          ["Conversation ID", m.sourceSessionId],
          ["Project ID", m.workspaceId],
          ["Folder", m.scope.runtimeRoot],
          ...m.rounds.flatMap((r) =>
            claimRows(r.claimRecord, `Round ${r.number}`, evidenceName),
          ),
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
