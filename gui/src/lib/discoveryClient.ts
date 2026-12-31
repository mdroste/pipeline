import type { ClaimRecord } from "./claimRecord";
import { invoke } from "@tauri-apps/api/core";
import { allowAutomations, allowBefore } from "./chatgptNotes";
import {
  withPlainDetails,
  withPlainReason,
  withPlainReasons,
} from "./workbenchError";
import type { Json, TaskEvent } from "./taskTypes";

export type DiscoveryMode = "supervised" | "unsupervised";
export interface DiscoveryBudgetPreview {
  screenedAtLimit: number;
  firstAssessment: number | null;
  shortlistMin: number;
  portfolioMin: number;
  conditionalHigh: number;
  reachable: boolean;
}
/** Who chooses the ideas, on a discovery's progress line. */
export const discoveryChooser: Record<DiscoveryMode, string> = {
  supervised: "You choose",
  unsupervised: "Pipeline chooses",
};
/** A discovery's short name: the first line of its topic, up to 80
 * characters. Lists and the detail heading use it instead of the full topic. */
export function discoveryTitle(prompt: string) {
  const line = (prompt.trim().split(/\r?\n/)[0] ?? "")
    .replace(/\s+/g, " ")
    .trim();
  if (!line) return "Research discovery";
  return line.length > 80 ? line.slice(0, 79).trimEnd() + "…" : line;
}
/** A developed paper's stage. Run states use the shared workStatus. */
export const discoveryPaperState = (state: string) =>
  ({
    complete: "Complete draft",
    incomplete: "Incomplete draft",
    researching: "Researching",
    drafting: "Drafting",
    reviewing: "Under review",
    abandoned: "Investigation ended",
  })[state] ?? state;
/** How serious a reviewer's finding about a paper is. */
export const discoverySeverity = (severity: string) =>
  ({ fatal: "Fatal", major: "Major", minor: "Minor" })[severity] ?? severity;
export interface DiscoveryDefinition {
  schemaVersion: 1;
  mode: DiscoveryMode;
  prompt: string;
  candidateCount: number;
  ideaAgents?: number;
  shortlistCount: number;
  paperCount: number;
  proposalReviewers: number;
  proposalRevisionPasses: number;
  paperReviewers: number;
  revisionPasses: number;
  researchRounds: number;
  challengeResearch: boolean;
  maxReplacements: number;
  maxApiCostCents?: number;
  maxActions: number;
  activeSeconds: number;
  actionTimeoutSeconds: number;
  deadlineHours: number;
  allowComputation: boolean;
  acquireLiterature: boolean;
  inputPaths: string[];
  reviewProfileId: string | null;
  authorModel: string | null;
  reviewerModel: string | null;
  rankingPriorities: string;
}
export const newDiscovery = (
  mode: DiscoveryMode = "supervised",
): DiscoveryDefinition => ({
  schemaVersion: 1,
  mode,
  prompt: "",
  candidateCount: 75,
  ideaAgents: 0,
  shortlistCount: 10,
  paperCount: 5,
  proposalReviewers: 2,
  proposalRevisionPasses: 1,
  paperReviewers: 2,
  revisionPasses: 2,
  researchRounds: 8,
  challengeResearch: true,
  maxReplacements: 2,
  maxActions: 500,
  activeSeconds: 172800,
  actionTimeoutSeconds: 1800,
  deadlineHours: 168,
  allowComputation: true,
  inputPaths: [],
  acquireLiterature: true,
  reviewProfileId: null,
  authorModel: null,
  reviewerModel: null,
  rankingPriorities:
    "Soundness, substantive contribution, evidence, originality, completeness and clarity; prefer complementary projects.",
});
export interface DiscoverySummary {
  id: string;
  revision: number;
  mode: DiscoveryMode;
  prompt: string;
  state: string;
  reason: string;
  phase: { kind: string };
  updatedAt: number;
}
export interface Candidate {
  id: number;
  proposal: {
    title: string;
    question: string;
    contribution: string;
    method: string;
    firstTest: string;
    requiredEvidence: string[];
    relatedWork: string[];
    risks: string[];
  };
  previousVersions: {
    proposal: Candidate["proposal"];
    assessments: Candidate["assessments"];
  }[];
  assessments: {
    candidateId: number;
    eligible: boolean;
    contribution: number;
    feasibility: number;
    informationValue: number;
    cluster: string;
    duplicateOf: number | null;
    strongestObjection: string;
    resolution: string;
    uncertainty: string;
  }[];
}
export interface PaperAssessment {
  summary: string;
  sound: boolean;
  contribution: string;
  support: string;
  originality: string;
  completeness: string;
  remainingWork: string[];
}
export interface PaperSummary {
  draftDelivered?: boolean | null;
  claimRecord?: ClaimRecord | null;
  candidateId: number;
  title: string | null;
  state: string;
  reason: string;
  rounds: number;
  versions: number;
  reviewCount: number | null;
  hash: string | null;
  assessment: PaperAssessment | null;
}
export interface DiscoveryRun {
  completedIdeaAgents?: number;
  id: string;
  revision: number;
  definition: DiscoveryDefinition;
  state: string;
  reason: string;
  phase: { kind: string; paper?: number };
  phaseLabel: string;
  candidateCount: number;
  orientation: {
    fields: string[];
    subjectIds: string[];
    methodIds: string[];
    researchStandards: string[];
    assumptions: string[];
    constraints: string[];
  } | null;
  selection: {
    shortlist: number[];
    recommended: number[];
    rationale: string;
  } | null;
  selectionHash: string | null;
  selected: number[];
  ranking: {
    candidateId: number;
    rank: number;
    reason: string;
    uncertainty: string;
  }[];
  actionsReserved: number;
  activeSeconds: number;
  deadlineAt: number;
  activeChild: string | null;
  /** When the current action tries again, while it waits to. */
  retryAt?: number | null;
  workspaceId: string;
  sourceSessionId: string;
  papers: PaperSummary[];
}

export interface DiscoveryActivity {
  revision: number;
  observedAt: number;
  lastActivityAt: number | null;
  step: {
    id: string;
    label: string;
    state: string;
    startedAt: number | null;
    finishedAt: number | null;
  } | null;
  entries: { id: string; at: number; label: string; state: string }[];
  agents: { id: string; label: string; state: string; updatedAt: number }[];
}
export interface DiscoveryPaper {
  candidateId: number;
  state: string;
  reason: string;
  rounds: Json[];
  challenges: Json[];
  evidence: Record<string, Json>;
  assessment: PaperAssessment | null;
  versions: {
    version: number;
    hash: string;
    manuscript: {
      title: string;
      abstractText: string;
      markdown: string;
      latex: string;
      bibliography: string;
      evidenceIds: string[];
      limitations: string[];
      responseToReview: string[];
      files: string[];
    };
    artifacts: Record<string, Json>;
    reviews: {
      summary: string;
      findings: {
        claim: string;
        severity: string;
        evidence: string;
        resolution: string;
      }[];
      strengths: string[];
      limitations: string[];
    }[];
    externalReview: Json;
  }[];
}
export const discoveryClient = {
  budgetPreview: (definition: DiscoveryDefinition) =>
    invoke<DiscoveryBudgetPreview>("discovery_budget_preview", { definition }),
  start: (
    definition: DiscoveryDefinition,
    sessionId: string | null,
    operationId: string,
    projectRoot?: string | null,
  ) =>
    allowAutomations().then(() =>
      invoke<DiscoveryRun>("discovery_start", {
        request: {
          definition,
          sessionId,
          operationId,
          ...(projectRoot ? { projectRoot } : {}),
        },
      }),
    ),
  list: (offset = 0, workspaceId: string | null = null) =>
    invoke<DiscoverySummary[]>("discovery_list", { offset, workspaceId }).then(
      withPlainReasons,
    ),
  get: (id: string) =>
    invoke<DiscoveryRun>("discovery_get", { id }).then(withPlainReason),
  accept: (run: DiscoveryRun, candidateId: number, subjectVersion: string) =>
    invoke<DiscoveryRun>("discovery_accept_assessment", {
      id: run.id,
      revision: run.revision,
      candidateId,
      subjectVersion,
    }),
  activity: (id: string) =>
    invoke<DiscoveryActivity>("discovery_activity", { id }),
  candidates: (id: string, offset = 0) =>
    invoke<Candidate[]>("discovery_candidates", { id, offset }),
  paper: (id: string, candidateId: number) =>
    invoke<DiscoveryPaper>("discovery_paper", { id, candidateId }),
  select: (
    id: string,
    selectionHash: string,
    candidateIds: number[],
    operationId: string,
  ) =>
    invoke<DiscoveryRun>("discovery_select", {
      id,
      selectionHash,
      candidateIds,
      operationId,
    }),
  control: (
    run: DiscoveryRun,
    action: "pause" | "resume" | "stop" | "retry" | "tryNow",
  ) =>
    allowBefore(action).then(() =>
      invoke<DiscoveryRun>("discovery_control", {
        id: run.id,
        revision: run.revision,
        action,
      }),
    ),
  export: (id: string, format: "markdown" | "zip") =>
    invoke<string | null>("discovery_export", { id, format }),
  events: (id: string, after = 0) =>
    invoke<TaskEvent[]>("discovery_events", { id, after }).then(
      withPlainDetails,
    ),
};
/** The first thing wrong with a discovery's topic or counts, and its field. */
export function discoveryProblem(d: DiscoveryDefinition): {
  field: "prompt" | "candidateCount" | "shortlistCount" | "paperCount";
  message: string;
} | null {
  if (!d.prompt.trim())
    return {
      field: "prompt",
      message: "Describe the topics or questions to research.",
    };
  const fraction = (
    ["candidateCount", "shortlistCount", "paperCount"] as const
  ).find((key) => !Number.isInteger(d[key]));
  if (fraction)
    return {
      field: fraction,
      message: "Idea and paper counts must be whole numbers.",
    };
  if (d.candidateCount < 50 || d.candidateCount > 100)
    return {
      field: "candidateCount",
      message: "Explore between 50 and 100 ideas.",
    };
  if (d.shortlistCount < 1 || d.shortlistCount > 25)
    return {
      field: "shortlistCount",
      message: "Shortlist between 1 and 25 ideas.",
    };
  if (d.paperCount < 1 || d.paperCount > 9 || d.paperCount > d.shortlistCount)
    return {
      field: "paperCount",
      message: "Choose 1–9 papers, no more than the shortlist size.",
    };
  return null;
}
export const discoveryTerminal = (state: string) =>
  [
    "completed",
    "partial",
    "exhausted",
    "blocked",
    "failed",
    "cancelled",
  ].includes(state);
