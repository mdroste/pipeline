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
import { appClient } from "../../lib/appClient";
import { settingsClient } from "../../lib/settingsClient";
import {
  needsReviewTeam,
  primaryReview,
  withoutCombiningOverride,
} from "../../lib/reviewTeam";
import {
  configForRunPreview,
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
      paths = await appClient.inputFiles(snapshot.inputSelection.paths[0]);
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
