/**
 * Preparing a review's launch plan, shared by the quiet estimate New review
 * shows in its summary bar and by Start review. Both bind the same immutable
 * profile snapshot through get_execution_plan, so a plan prepared for the
 * estimate can be started unchanged when the draft has not moved since.
 */
import {
  BatchReadinessError,
  prepareBatchDocuments,
} from "../../lib/batchReview";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import {
  appClient,
  type EnqueueRunRequest,
  type StartBatchRequest,
} from "../../lib/appClient";
import { settingsClient } from "../../lib/settingsClient";
import {
  needsReviewTeam,
  primaryReview,
  withoutCombiningOverride,
} from "../../lib/reviewTeam";
import {
  configForRunPreview,
  type ExecutionPlanEnvelope,
  type PendingRun,
  type PreparedLaunch,
  type RunProfileSnapshot,
} from "../../lib/appRunPreparation";
import {
  authorNoteLength,
  AUTHOR_NOTE_MAX_CHARS,
  normalizeAuthorNote,
} from "../../lib/authorNote";
import type { DepsReport } from "../../lib/settingsTypes";
import type { RunParallelOverrides } from "../../lib/reviewModelTypes";
import type { PrimaryInputSelection } from "../../lib/workflowTypes";

export { BatchReadinessError };

export type PlanResult =
  | { kind: "ready"; prepared: PreparedLaunch }
  | { kind: "blocked"; readiness: DepsReport };

const attachmentRequest = ({ attachments }: PendingRun) =>
  attachments?.length ? { attachments } : {};

/** Bind the plan for one draft. Throws when the backend refuses it. */
export async function prepareReviewPlan(
  snapshot: PendingRun,
  parallelOverrides: RunParallelOverrides | null,
  variables?: Record<string, string>,
  extraInputs?: Record<string, string>,
): Promise<PlanResult> {
  // Read the editable profile immediately before asking the backend to
  // bind the immutable execution snapshot. If the active profile changed,
  // the expected fingerprint below rejects the launch rather than showing
  // a preview for mixed configurations.
  // A fast preview can beat the inspector's initial settings read. Fetch
  // its default model alongside the editable profile when needed.
  const [config, defaults] = await Promise.all([
    workflowProfileClient.config(),
    needsReviewTeam(parallelOverrides) ? settingsClient.load() : null,
  ]);
  const modelOverrides = defaults
    ? primaryReview(defaults.settings, parallelOverrides)
    : withoutCombiningOverride(parallelOverrides);
  const request = {
    ...attachmentRequest(snapshot),
    authorNote: snapshot.authorNote ?? null,
    matchWriting: snapshot.matchWriting === true,
    variables: variables ?? null,
    extraInputs: extraInputs ?? null,
    expectedProfileConfigSnapshotId: snapshot.profileConfigSnapshotId,
    diff: false,
    ...(modelOverrides ? { runParallelOverrides: modelOverrides } : {}),
  };
  if (snapshot.inputSelection?.interpretation === "batch") {
    let paths = snapshot.inputSelection.paths;
    if (snapshot.inputSelection.selectionKind === "folder") {
      paths = await appClient.inputFiles(
        snapshot.inputSelection.paths[0],
        snapshot.attachments,
      );
    }
    if (paths.length === 0) {
      throw new Error(
        "No PDF, LaTeX, Word, or PowerPoint documents were found in the selected folder.",
      );
    }
    const batchDocuments = await prepareBatchDocuments(paths, (paperPath) =>
      appClient.executionPlan({
        ...request,
        paperPath,
        inputInterpretation: "document",
      }),
    );
    const plan = batchDocuments[0].plan;
    return {
      kind: "ready",
      prepared: {
        snapshot,
        variables,
        extraInputs,
        plan,
        config: configForRunPreview(
          config,
          plan.parallelAgents ?? [],
          modelOverrides,
          plan.mergeAgent,
          plan.sequentialAgent,
          plan.modelRoster,
        ),
        parallelOverrides: modelOverrides,
        batchDocuments,
      },
    };
  }
  const plan = await appClient.executionPlan({
    ...request,
    paperPath: snapshot.paperPath,
    inputInterpretation: snapshot.inputSelection?.interpretation ?? null,
  });
  // A launch probes only the selected providers. Keep the full setup
  // report for the model picker unless we need to explain a blocker.
  if (!plan.readiness.ready)
    return { kind: "blocked", readiness: plan.readiness };
  return {
    kind: "ready",
    prepared: {
      snapshot,
      variables,
      extraInputs,
      plan,
      config: configForRunPreview(
        config,
        plan.parallelAgents ?? [],
        modelOverrides,
        plan.mergeAgent,
        plan.sequentialAgent,
        plan.modelRoster,
      ),
      parallelOverrides: modelOverrides,
    },
  };
}

export interface ReviewDraft {
  runProfile: RunProfileSnapshot | null;
  runConfigLoading: boolean;
  runConfigError: unknown;
  inputMode: string;
  paperPath: string | null;
  inputSelection: PrimaryInputSelection | null;
  attachments: string[];
  parallelOverrides: RunParallelOverrides | null;
  authorNote: string;
  matchWriting: boolean;
  setupInputs: Record<string, string>;
}

interface DraftKey {
  profileConfigSnapshotId: string | null;
  inputMode: string;
  paperPath: string | null;
  inputSelection: PrimaryInputSelection | null;
  attachments?: string[];
  parallelOverrides: RunParallelOverrides | null;
  authorNote: string | null;
  matchWriting: boolean;
  inputs: Record<string, string>;
}

function signature(key: DraftKey): string {
  const none = key.inputMode === "none";
  return JSON.stringify({
    profile: key.profileConfigSnapshotId,
    path: none ? "" : key.paperPath,
    selection: none ? null : key.inputSelection,
    attachments: key.attachments ?? [],
    overrides: key.parallelOverrides,
    note: key.authorNote,
    match: key.matchWriting,
    inputs: key.inputs,
  });
}

/** Everything a prepared plan depends on, so a stale plan is never started. */
export function draftSignature(draft: ReviewDraft): string {
  return signature({
    profileConfigSnapshotId: draft.runProfile?.profileConfigSnapshotId ?? null,
    inputMode: draft.inputMode,
    paperPath: draft.paperPath,
    inputSelection: draft.inputSelection,
    attachments: draft.attachments,
    parallelOverrides: draft.parallelOverrides,
    authorNote: normalizeAuthorNote(draft.authorNote),
    matchWriting:
      draft.matchWriting && draft.runProfile?.matchWritingAvailable === true,
    inputs: draft.setupInputs,
  });
}

/** The same signature for the snapshot a launch binds, which holds the draft
 *  as it was captured even before the page has redrawn. */
export function snapshotSignature(
  snapshot: PendingRun,
  parallelOverrides: RunParallelOverrides | null,
  extraInputs?: Record<string, string>,
): string {
  return signature({
    profileConfigSnapshotId: snapshot.profileConfigSnapshotId,
    inputMode: snapshot.inputMode,
    paperPath: snapshot.paperPath,
    inputSelection: snapshot.inputSelection,
    attachments: snapshot.attachments,
    parallelOverrides,
    authorNote: snapshot.authorNote ?? null,
    matchWriting: snapshot.matchWriting === true,
    inputs: extraInputs ?? {},
  });
}

/** A draft New review can estimate without asking anything: one document (or
 *  none) chosen, no run options to collect, every required file chosen. A
 *  batch prepares one plan per document, so it is estimated on Start. */
export function estimableDraft(draft: ReviewDraft): boolean {
  const profile = draft.runProfile;
  if (!profile || draft.runConfigLoading || draft.runConfigError) return false;
  if (profile.variables.length > 0) return false;
  if (authorNoteLength(draft.authorNote) > AUTHOR_NOTE_MAX_CHARS) return false;
  if (
    profile.inputSlots.some(
      (slot) => slot.required && !draft.setupInputs[slot.key]?.trim(),
    )
  )
    return false;
  if (draft.inputMode === "none") return true;
  return (
    !!draft.paperPath &&
    !!draft.inputSelection &&
    draft.inputSelection.interpretation !== "batch"
  );
}

type LaunchTarget = Pick<
  PendingRun,
  "profileId" | "profileConfigSnapshotId" | "paperPath" | "inputSelection"
>;

/** Same workflow version, document and selection. The selection is compared as
 *  JSON text. */
export function sameLaunchTarget(a: LaunchTarget, b: LaunchTarget): boolean {
  return (
    a.profileId === b.profileId &&
    a.profileConfigSnapshotId === b.profileConfigSnapshotId &&
    a.paperPath === b.paperPath &&
    JSON.stringify(a.inputSelection) === JSON.stringify(b.inputSelection)
  );
}

/** The plan of each review a prepared launch starts. */
export function launchPlans(launch: PreparedLaunch): ExecutionPlanEnvelope[] {
  return (
    launch.batchDocuments?.map((document) => document.plan) ?? [launch.plan]
  );
}

interface RunOptions {
  values: Record<string, string>;
  inputs: Record<string, string>;
}
type Declared = Pick<RunProfileSnapshot, "variables" | "inputSlots">;

/** The submitted options that still fit the reloaded workflow. A key can be
 *  reused by a different control or lose its secret flag, so an old secret
 *  never goes into the new form, even if it is still masked. */
export function carriedOptions(
  submitted: RunOptions,
  old: Declared,
  latest: Declared,
): RunOptions {
  const declared = (values: Record<string, string>, keys: string[]) =>
    Object.fromEntries(
      Object.entries(values).filter(([key]) => keys.includes(key)),
    );
  return {
    values: declared(
      submitted.values,
      latest.variables
        .filter((next) => {
          const before = old.variables.find((v) => v.key === next.key);
          return (
            before &&
            !before.secret &&
            !next.secret &&
            (before.kind || "text") === (next.kind || "text") &&
            (next.kind !== "choice" ||
              next.choices?.includes(submitted.values[next.key]))
          );
        })
        .map((variable) => variable.key),
    ),
    inputs: declared(
      submitted.inputs,
      latest.inputSlots
        .filter((next) =>
          old.inputSlots.some(
            (before) =>
              before.key === next.key &&
              (before.mode || "document") === (next.mode || "document") &&
              before.sensitivity === next.sensitivity &&
              before.sensitivity !== "secret",
          ),
        )
        .map((slot) => slot.key),
    ),
  };
}

const parallelRequest = (launch: PreparedLaunch) =>
  launch.parallelOverrides
    ? { runParallelOverrides: launch.parallelOverrides }
    : {};

/** What starts every document of a prepared batch as its own review. */
export function batchRequest(launch: PreparedLaunch): StartBatchRequest {
  return {
    ...attachmentRequest(launch.snapshot),
    authorNote: launch.snapshot.authorNote ?? null,
    matchWriting: launch.snapshot.matchWriting === true,
    paths: (launch.batchDocuments ?? []).map((doc) => doc.path),
    expectedProfileSnapshotId: launch.plan.profileSnapshotId,
    variables: launch.variables ?? null,
    extraInputs: launch.extraInputs ?? null,
    expectedProfileConfigSnapshotId: launch.plan.profileConfigSnapshotId,
    reviewHandoffId: launch.snapshot.inputSelection?.reviewHandoffId,
    ...parallelRequest(launch),
  };
}

/** What starts a prepared launch of one review. */
export function runRequest(launch: PreparedLaunch): EnqueueRunRequest {
  return {
    ...attachmentRequest(launch.snapshot),
    authorNote: launch.snapshot.authorNote ?? null,
    matchWriting: launch.snapshot.matchWriting === true,
    paperPath: launch.snapshot.paperPath,
    inputInterpretation: launch.snapshot.inputSelection?.interpretation ?? null,
    diff: false,
    variables: launch.variables ?? null,
    extraInputs: launch.extraInputs ?? null,
    expectedProfileSnapshotId: launch.plan.profileSnapshotId,
    reviewHandoffId: launch.snapshot.inputSelection?.reviewHandoffId,
    ...parallelRequest(launch),
  };
}
