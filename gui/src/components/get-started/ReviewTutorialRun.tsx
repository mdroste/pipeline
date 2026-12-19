// The running Example Review, drawn by the production run view. The plan is
// the one Pipeline prepares before reading the paper; once preparation picks
// the specialists, the reviewer wave and the paper summary include them, as a
// real run's stage and routing events would.
import ReviewRunView from "../ReviewRunView";
import type { QueuedRun } from "../../lib/reviewTypes";
import type {
  PassStatus,
  ReviewRoutingSummary,
  RuntimeStage,
} from "../../lib/reviewRuntimeTypes";
import { SAMPLE_PATH, SAMPLE_PLAN } from "./reviewTutorialFixture";
import {
  EXAMPLE_ADAPTIVE_REVIEWERS,
  EXAMPLE_REVIEW_PLAN as plan,
} from "./exampleReviewData";

const label = (id: string) =>
  EXAMPLE_ADAPTIVE_REVIEWERS.find(([step]) => step === id)?.[1] ?? id;
const subjectIds = plan.subject_specialist_ids;
const methodIds = plan.method_specialist_ids;
/** What a run reports about the paper once preparation has chosen reviewers. */
const ROUTING: ReviewRoutingSummary = {
  primaryDomain: plan.primary_domain,
  subject: plan.subject,
  subjectIds,
  subjectLabels: subjectIds.map(label),
  methodIds,
  methodLabels: methodIds.map(label),
  specialistIds: [...subjectIds, ...methodIds],
  specialistLabels: [...subjectIds, ...methodIds].map(label),
};
const REVIEW_WAVE = 2;
/** The reviewer wave after preparation added the specialists. */
const STAGES = SAMPLE_PLAN.stages.map((stage, index) =>
  index === REVIEW_WAVE
    ? {
        ...stage,
        stepIds: [...stage.stepIds, ...ROUTING.specialistIds],
        stepLabels: [...(stage.stepLabels ?? []), ...ROUTING.specialistLabels],
      }
    : stage,
);

export default function ReviewTutorialRun({
  phase,
  onCancel,
}: {
  phase: "review" | "validate";
  onCancel: () => void;
}) {
  const run: QueuedRun = {
    key: "example-only",
    kind: "review",
    label: "port-harlan-brt.pdf",
    inputPath: SAMPLE_PATH,
    profileName: "Paper Review",
    status: "running",
    stage: phase === "review" ? "dispatching" : "synthesizing",
    stageLabel: null,
    waiting: null,
    queuedAt: 0,
    startedAt: null,
    finishedAt: null,
    runId: null,
    error: null,
    partial: false,
    resultAvailable: false,
  };
  const passes = Object.fromEntries(
    STAGES[REVIEW_WAVE].stepIds.map((id, index) => [
      id,
      (phase !== "review" || index < 2 ? "done" : "running") as PassStatus,
    ]),
  );
  const current = phase === "review" ? REVIEW_WAVE : STAGES.length - 2;
  const closingPasses = (index: number) =>
    Object.fromEntries(
      STAGES[index].stepIds.map((id) => [
        id,
        (index === current ? "running" : "done") as PassStatus,
      ]),
    );
  const history: RuntimeStage[] = STAGES.slice(0, current + 1).map(
    (stage, index) => ({
      ...stage,
      status: index === current ? "active" : "done",
      passes:
        index === REVIEW_WAVE
          ? passes
          : index > REVIEW_WAVE
            ? closingPasses(index)
            : {},
    }),
  );
  return (
    <ReviewRunView
      run={run}
      runs={[run]}
      limit={1}
      state={
        phase === "review"
          ? { kind: "dispatching", passes }
          : { kind: "synthesizing", passes: closingPasses(current) }
      }
      plan={SAMPLE_PLAN.stages}
      stageHistory={history}
      runStartedAt={null}
      passTimes={{}}
      reviewRouting={ROUTING}
      allowPassCancellation={false}
      onCancel={onCancel}
      onNewReview={onCancel}
      onOpenHistory={noop}
    />
  );
}

const noop = () => {};
