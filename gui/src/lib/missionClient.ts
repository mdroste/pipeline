import type { ClaimRecord } from "./claimRecord";
import { invoke } from "@tauri-apps/api/core";
import { allowAutomations, allowBefore } from "./chatgptNotes";
import {
  withPlainDetails,
  withPlainReason,
  withPlainReasons,
} from "./workbenchError";
import type { Json, Scope, TaskEvent } from "./taskTypes";
import type { OpenResearchObject } from "./deskClient";

export type MissionMode =
  | "theory"
  | "empirical"
  | "quantitative"
  | "literature"
  | "discovery"
  | "maintenance";
export interface MissionBudget {
  maxRounds: number;
  maxApiCostCents?: number;
  maxActions: number;
  activeSeconds: number;
  actionTimeoutSeconds: number;
  deadlineHours: number;
  maxStagnantRounds: number;
}
export interface MissionPolicy {
  allowEdits: boolean;
  commandNetwork: boolean;
  checkProfileIds: string[];
  experimentIds: string[];
  reviewProfileId: string | null;
}
export interface MissionDefinition {
  schemaVersion: 1;
  name: string;
  objective: string;
  background: string;
  mode: MissionMode;
  criteria: string[];
  budget: MissionBudget;
  policy: MissionPolicy;
  methodIds: string[];
}
export interface MissionSummary {
  id: string;
  name: string;
  state: string;
  reason: string;
  workspaceId: string;
  updatedAt: number;
  rounds: number;
  openQuestions: number;
}
export interface MissionGoal {
  id: string;
  question: string;
  rationale: string;
  resolvingEvidence: string;
  parentId: string | null;
  dependsOn: string[];
  state: string;
  assessment: string;
  resolvedRound: number | null;
}
export interface MissionQuestion {
  id: string;
  question: string;
  whyNeeded: string;
  goalIds: string[];
  answer: string | null;
}
export interface MissionCandidate {
  id: string;
  goalId: string;
  question: string;
  uncertainty: string;
  rationale: string;
  possibleOutcomes: string[];
  expectedCost: string;
  instruction: string;
  kind: "workspace" | "check" | "experiment";
  capabilityId: string | null;
}
export interface MissionPlan {
  summary: string;
  newGoals: Omit<MissionGoal, "state" | "assessment" | "resolvedRound">[];
  candidates: MissionCandidate[];
  selectedId: string | null;
  selectionReason: string;
  questions: Omit<MissionQuestion, "answer">[];
  disposition: string;
}
export interface MissionFinding {
  summary: string;
  outcome: string;
  method: string;
  testedDomain: string;
  limitations: string[];
  sources: OpenResearchObject[];
  files: string[];
}
export interface MissionCriterion {
  criterion: number;
  status: "met" | "unmet" | "unknown";
  explanation: string;
  evidenceIds: string[];
}
export interface MissionMethod {
  id: string;
  missionId: string;
  workspaceId: string;
  round: number;
  name: string;
  whenToUse: string;
  procedure: string;
  limitations: string;
  evidenceIds: string[];
  retained: boolean;
}
export interface MissionChallenge {
  summary: string;
  outcome: string;
  goalResolved: boolean;
  missionComplete: boolean;
  progressMade: boolean;
  testedDomain: string;
  limitations: string[];
  unresolved: string[];
  criteria: MissionCriterion[];
  questions: Omit<MissionQuestion, "answer">[];
  methods: Omit<
    MissionMethod,
    "id" | "missionId" | "workspaceId" | "round" | "retained"
  >[];
}
export interface MissionRound {
  claimRecord?: ClaimRecord;
  number: number;
  changeCursor: number;
  plan: MissionPlan;
  selected: MissionCandidate | null;
  finding: MissionFinding | null;
  evidence: Record<string, Json>;
  review: Json;
  challenge: MissionChallenge | null;
  childIds: string[];
  resultFingerprint: string | null;
}
export interface MissionCapability {
  id: string;
  kind: string;
  name: string;
  fingerprint: string;
  parameters: Json;
  execution: Json;
  timeoutSeconds: number;
  /** It changed or lost its approval, so the planner leaves it out. */
  unavailable?: boolean;
}
export interface Mission {
  id: string;
  revision: number;
  definition: MissionDefinition;
  state: string;
  reason: string;
  sourceSessionId: string;
  workspaceId: string;
  scope: Scope;
  plannerScope: Scope;
  challengerScope: Scope;
  capabilities: MissionCapability[];
  goals: MissionGoal[];
  rounds: MissionRound[];
  questions: MissionQuestion[];
  methods: MissionMethod[];
  selectedMethods: MissionMethod[];
  activeChild: string | null;
  /** When the current action tries again, while it waits to. */
  retryAt?: number | null;
  childIds: string[];
  phase: string;
  actionsReserved: number;
  activeSeconds: number;
  stagnantRounds: number;
  createdAt: number;
  updatedAt: number;
  deadlineAt: number | null;
  dueAt: number | null;
  brief: string;
  attentionCount: number;
  changes: Json[];
}
export interface MissionChoices {
  workspaceId: string;
  root: string;
  canEdit: boolean;
  commandNetwork: boolean;
  canHostCompute: boolean;
  checks: { id: string; name: string; testStatus: string }[];
  experiments: { id: string; title: string; kind: string }[];
}

export const missionClient = {
  prepare: (
    definition: MissionDefinition,
    sessionId: string,
    operationId: string,
  ) =>
    allowAutomations().then(() =>
      invoke<Mission>("mission_prepare", {
        request: { definition, sessionId, operationId },
      }),
    ),
  choices: (sessionId: string) =>
    invoke<MissionChoices>("mission_choices", { sessionId }),
  list: (offset = 0, workspaceId: string | null = null, lookahead = false) =>
    invoke<MissionSummary[]>("mission_list", {
      offset,
      workspaceId,
      ...(lookahead ? { lookahead } : {}),
    }).then(withPlainReasons),
  get: (id: string) =>
    invoke<Mission>("mission_get", { id }).then(withPlainReason),
  accept: (m: Mission, subjectVersion: string) =>
    invoke<Mission>("mission_accept_assessment", {
      id: m.id,
      revision: m.revision,
      subjectVersion,
    }),
  control: (m: Mission, action: string) =>
    allowBefore(action).then(() =>
      invoke<Mission>("mission_control", {
        id: m.id,
        revision: m.revision,
        action,
      }),
    ),
  answer: (
    id: string,
    questionId: string,
    answer: string,
    operationId: string,
  ) =>
    invoke<Mission>("mission_answer", { id, questionId, answer, operationId }),
  events: (id: string, after = 0) =>
    invoke<TaskEvent[]>("mission_events", { id, after }).then(withPlainDetails),
  methods: (workspaceId: string) =>
    invoke<MissionMethod[]>("mission_methods", { workspaceId }),
  retainMethod: (m: Mission, methodId: string, retained: boolean) =>
    invoke<Mission>("mission_retain_method", {
      id: m.id,
      revision: m.revision,
      methodId,
      retained,
    }),
  export: (id: string, format: "markdown" | "json") =>
    invoke<string | null>("mission_export", { id, format }),
  evidence: (id: string, evidenceId: string) =>
    invoke<Json>("mission_evidence", { id, evidenceId }),
};
/** What an investigation stores about a goal, a challenge or a criterion, as
 * the pane says it. */
const ASSESSMENTS: Record<string, string> = {
  open: "Open",
  supported: "Supported",
  refuted: "Refuted",
  inconclusive: "Inconclusive",
  infeasible: "Not feasible",
  met: "The AI reviewer marked this met",
  unmet: "The AI reviewer marked this not met",
  unknown: "The AI reviewer could not settle this",
};
export const missionAssessment = (value: string) => ASSESSMENTS[value] ?? value;
const MISSION_MODES: readonly MissionMode[] = [
  "theory",
  "empirical",
  "quantitative",
  "literature",
  "discovery",
  "maintenance",
];

/**
 * The text fields to use when a draft switches to `mode`. A field takes the
 * new mode's template only while it is blank or still holds a template, so
 * text the researcher typed is kept.
 */
export function switchMissionMode(
  draft: Pick<MissionDefinition, "name" | "objective" | "criteria">,
  mode: MissionMode,
): Pick<MissionDefinition, "mode" | "name" | "objective" | "criteria"> {
  const next = newMission(mode);
  const templates = MISSION_MODES.map((m) => newMission(m));
  const untouched = (
    value: string,
    template: (t: MissionDefinition) => string,
  ) => !value.trim() || templates.some((t) => template(t) === value);
  return {
    mode,
    name: untouched(draft.name, (t) => t.name) ? next.name : draft.name,
    objective: untouched(draft.objective, (t) => t.objective)
      ? next.objective
      : draft.objective,
    criteria: untouched(draft.criteria.join("\n"), (t) => t.criteria.join("\n"))
      ? next.criteria
      : draft.criteria,
  };
}

export function newMission(mode: MissionMode = "theory"): MissionDefinition {
  const examples: Record<
    MissionMode,
    { name: string; objective: string; criteria: string[] }
  > = {
    theory: {
      name: "Investigate a theoretical result",
      objective:
        "Investigate whether the selected theoretical result survives a change in its assumptions. Establish the baseline, choose the smallest useful extension, and look for a discriminating check or counterexample.",
      criteria: [
        "State the exact assumptions and reproduce the baseline argument.",
        "Resolve the proposed extension or explain precisely where the argument fails.",
        "Prepare a research memo linked to the evidence and remaining limitations.",
      ],
    },
    empirical: {
      name: "Investigate an empirical result",
      objective:
        "Reproduce the selected baseline and investigate its sensitivity to economically justified sample and specification choices. Preserve every attempted variant and distinguish exploratory findings from prespecified checks.",
      criteria: [
        "Verify the baseline estimand, sample, units and inference method.",
        "Explain substantive differences across the selected checks.",
        "Prepare a reproducible evidence-linked memo, including unsuccessful checks.",
      ],
    },
    quantitative: {
      name: "Investigate a quantitative model",
      objective:
        "Reproduce the baseline calibration, check equilibrium residuals, and investigate which assumptions drive the principal quantitative result.",
      criteria: [
        "Reproduce the baseline and document numerical accuracy.",
        "Identify a useful sensitivity or mechanism decomposition.",
        "Retain the results, domain examined and unresolved numerical limitations.",
      ],
    },
    literature: {
      name: "Investigate the literature",
      objective:
        "Investigate the selected research question using available primary sources. Compare mechanisms and assumptions, inspect supporting passages, and identify the most useful next research question.",
      criteria: [
        "Document the sources inspected and the limits of access and coverage.",
        "Compare the closest inspected work using exact source references.",
        "Propose a research direction and its first discriminating test.",
      ],
    },
    discovery: {
      name: "Develop a research direction",
      objective:
        "Develop a feasible research direction within the selected project. Compare candidate questions, identify the closest work actually inspected, and carry out a first discriminating investigation.",
      criteria: [
        "Explain the economic mechanism and inspected precedents.",
        "Carry out a first discriminating investigation or document its feasibility constraint.",
        "Prepare a research memo explaining whether and how to pursue the direction.",
      ],
    },
    maintenance: {
      name: "Maintain a research project",
      objective:
        "Inspect tracked changes in the selected project, identify the affected results and arguments, and perform the authorized checks needed to assess their implications. Wait for a tracked change when no useful independent work remains.",
      criteria: [
        "Identify changed inputs and the affected outputs or arguments.",
        "Run the applicable authorized checks and explain discrepancies.",
        "Prepare an evidence-linked update identifying any researcher decisions.",
      ],
    },
  };
  return {
    schemaVersion: 1,
    ...examples[mode],
    mode,
    background: "",
    budget: {
      maxRounds: 8,
      maxActions: 32,
      activeSeconds: 21600,
      actionTimeoutSeconds: 1800,
      deadlineHours: 24,
      maxStagnantRounds: 2,
    },
    policy: {
      allowEdits: false,
      commandNetwork: false,
      checkProfileIds: [],
      experimentIds: [],
      reviewProfileId: null,
    },
    methodIds: [],
  };
}
