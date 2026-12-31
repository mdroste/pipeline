/** What an investigation's pane shows under its tabs: the agenda, what each
 * round found, the methods it proposed, and its history. They read the record
 * and call back; the pane owns the actions and the open evidence. */
import type { ReactNode } from "react";
import {
  missionAssessment,
  type Mission,
  type MissionRound,
} from "../../lib/missionClient";
import type { TaskEvent } from "../../lib/taskTypes";
import { taskTime } from "../../lib/taskPresentation";
import { relativeTime } from "../../lib/time";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import SectionHeading from "../../ui/SectionHeading";
import Tag from "../../ui/Tag";
import ClaimAssessment from "../tasks/ClaimAssessment";

/** The records an investigation cites, by the names the pane gives them. */
export interface EvidenceRecords {
  name: (id: string) => string;
  open: (id: string, opener: HTMLElement) => void;
}

function EvidenceLinks({
  ids,
  evidence,
}: {
  ids: string[];
  evidence: EvidenceRecords;
}) {
  return ids.map((id) => (
    <Button
      size="sm"
      variant="link"
      key={id}
      onClick={(event) => evidence.open(id, event.currentTarget)}
    >
      {evidence.name(id)}
    </Button>
  ));
}

function List({ items }: { items: string[] }) {
  return items.length === 1 ? (
    items[0]
  ) : (
    <ul>
      {items.map((item, i) => (
        <li key={i}>{item}</li>
      ))}
    </ul>
  );
}

export function Agenda({
  mission: m,
  assessed,
  evidence,
  busy,
  onAccept,
}: {
  mission: Mission;
  /** The last round the AI reviewer has assessed. */
  assessed: MissionRound | undefined;
  evidence: EvidenceRecords;
  busy: boolean;
  onAccept?: () => void;
}) {
  const latest = m.rounds.at(-1);
  return (
    <>
      <p>{m.definition.objective}</p>
      <ClaimAssessment
        record={assessed?.claimRecord}
        earlier={!!assessed}
        busy={busy}
        onAccept={onAccept}
        evidenceName={evidence.name}
        onEvidence={evidence.open}
      />
      <section className="mission-section">
        <SectionHeading level={3}>Completion criteria</SectionHeading>
        <ol className="mission-criteria">
          {m.definition.criteria.map((criterion, i) => {
            const assessment = assessed?.challenge?.criteria.find(
              (a) => a.criterion === i,
            );
            return (
              <li key={i}>
                <strong>{criterion}</strong>
                <p className="ui-muted">
                  {assessment
                    ? `${missionAssessment(assessment.status)}: ${assessment.explanation}`
                    : "Not assessed yet"}
                </p>
                {assessment && (
                  <EvidenceLinks
                    ids={assessment.evidenceIds}
                    evidence={evidence}
                  />
                )}
              </li>
            );
          })}
        </ol>
      </section>
      <section className="mission-section">
        <SectionHeading level={3}>Research agenda</SectionHeading>
        {m.goals.length ? (
          m.goals.map((goal) => (
            <article className="mission-entry" key={goal.id}>
              <SectionHeading
                level={4}
                action={<Tag>{missionAssessment(goal.state)}</Tag>}
              >
                {goal.question}
              </SectionHeading>
              <p>{goal.rationale}</p>
              <Facts>
                <Fact label="Resolving evidence">{goal.resolvingEvidence}</Fact>
                {goal.dependsOn.length > 0 && (
                  <Fact label="Depends on">
                    <List
                      items={goal.dependsOn.map(
                        (id) =>
                          m.goals.find((other) => other.id === id)?.question ??
                          "A goal no longer on the agenda",
                      )}
                    />
                  </Fact>
                )}
                {goal.assessment && (
                  <Fact label="Assessment">{goal.assessment}</Fact>
                )}
              </Facts>
            </article>
          ))
        ) : (
          <EmptyState
            compact
            title="No goals yet. The planner proposes them after you start."
          />
        )}
      </section>
      {latest?.selected && (
        <section className="mission-section">
          <SectionHeading level={3}>Round {latest.number}</SectionHeading>
          <p>{latest.selected.question}</p>
          <p className="ui-muted">{latest.plan.selectionReason}</p>
        </section>
      )}
    </>
  );
}

function Round({
  round: r,
  evidence,
  busy,
}: {
  round: MissionRound;
  evidence: EvidenceRecords;
  busy: boolean;
}) {
  const { finding, challenge } = r;
  const records = Object.keys(r.evidence);
  return (
    <article className="mission-entry">
      <SectionHeading level={3}>
        Round {r.number}: {r.selected?.question ?? "Agenda assessment"}
      </SectionHeading>
      <p>{r.plan.summary}</p>
      <p className="ui-muted">{r.plan.selectionReason}</p>
      {finding && (
        <section className="mission-section">
          <SectionHeading level={4}>Result</SectionHeading>
          <p>{finding.summary}</p>
          <Facts>
            <Fact label="Outcome">{finding.outcome}</Fact>
            <Fact label="Method">{finding.method}</Fact>
            <Fact label="Scope tested">{finding.testedDomain}</Fact>
            {finding.limitations.length > 0 && (
              <Fact label="Limitations">
                <List items={finding.limitations} />
              </Fact>
            )}
          </Facts>
        </section>
      )}
      {challenge && (
        <section className="mission-section">
          <SectionHeading
            level={4}
            action={<Tag>{missionAssessment(challenge.outcome)}</Tag>}
          >
            Independent challenge
          </SectionHeading>
          <ClaimAssessment
            record={r.claimRecord}
            earlier
            busy={busy}
            evidenceName={evidence.name}
            onEvidence={evidence.open}
          />
          <p>{challenge.summary}</p>
          <Facts>
            <Fact label="Scope tested">{challenge.testedDomain}</Fact>
            {challenge.unresolved.length > 0 && (
              <Fact label="Unresolved">
                <List items={challenge.unresolved} />
              </Fact>
            )}
          </Facts>
        </section>
      )}
      {records.length > 0 && (
        <div className="ui-actions">
          <EvidenceLinks ids={records} evidence={evidence} />
        </div>
      )}
      {r.plan.candidates.length > 0 && (
        <Fold
          title="Alternatives considered"
          detail={String(r.plan.candidates.length)}
        >
          {r.plan.candidates.map((c) => (
            <div key={c.id}>
              <SectionHeading level={4}>{c.question}</SectionHeading>
              <p>{c.rationale}</p>
              <Facts>
                <Fact label="Uncertainty">{c.uncertainty}</Fact>
                <Fact label="Possible outcomes">
                  <List items={c.possibleOutcomes} />
                </Fact>
                <Fact label="Expected cost">{c.expectedCost}</Fact>
              </Facts>
            </div>
          ))}
        </Fold>
      )}
    </article>
  );
}

export function Findings({
  rounds,
  evidence,
  busy,
}: {
  rounds: MissionRound[];
  evidence: EvidenceRecords;
  busy: boolean;
}) {
  if (!rounds.length) return <EmptyState compact title="No rounds yet." />;
  return (
    <>
      {[...rounds].reverse().map((round) => (
        <Round
          key={round.number}
          round={round}
          evidence={evidence}
          busy={busy}
        />
      ))}
      <p className="ui-muted">
        Review the AI’s conclusions yourself, and approve any proposed file
        changes separately.
      </p>
    </>
  );
}

export function Methods({
  mission: m,
  evidence,
  busy,
  onRetain,
}: {
  mission: Mission;
  evidence: EvidenceRecords;
  busy: boolean;
  onRetain: (methodId: string, retained: boolean) => void;
}) {
  if (!m.methods.length) return <EmptyState compact title="No methods yet." />;
  return m.methods.map((method) => (
    <article className="mission-entry" key={method.id}>
      <SectionHeading level={3}>{method.name}</SectionHeading>
      <p>{method.procedure}</p>
      <Facts>
        <Fact label="Use when">{method.whenToUse}</Fact>
        <Fact label="Limitations">{method.limitations}</Fact>
      </Facts>
      <div className="ui-actions">
        <EvidenceLinks ids={method.evidenceIds} evidence={evidence} />
        <Button
          size="sm"
          disabled={busy}
          onClick={() => onRetain(method.id, !method.retained)}
        >
          {method.retained ? "Remove from saved methods" : "Save for reuse"}
        </Button>
      </div>
    </article>
  ));
}

/** Everything the investigation did, oldest first. The scheduler records each
 * action it starts with one "dispatched" event, in the order of `childIds`,
 * so that line opens the action. */
export function History({
  mission: m,
  events,
  onAction,
  children,
}: {
  mission: Mission;
  events: TaskEvent[];
  onAction?: (id: string) => void;
  /** The button that loads more of it. */
  children: ReactNode;
}) {
  let started = 0;
  return (
    <section className="mission-section">
      <SectionHeading level={3}>History</SectionHeading>
      <ol className="mission-history">
        {events.map((e) => {
          const number = e.kind === "dispatched" ? ++started : 0;
          const action = number ? m.childIds[number - 1] : undefined;
          return (
            <li key={e.sequence}>
              <time title={taskTime(e.at)}>{relativeTime(e.at * 1000)}</time>
              <span>{e.detail}</span>
              {action && (
                <Button
                  size="sm"
                  variant="link"
                  disabled={!onAction}
                  onClick={() => onAction?.(action)}
                >
                  Action {number}
                  {action === m.activeChild && " · current"}
                </Button>
              )}
            </li>
          );
        })}
      </ol>
      {children}
    </section>
  );
}
