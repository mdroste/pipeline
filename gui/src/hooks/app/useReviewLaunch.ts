import {
  BatchReadinessError,
  prepareBatchDocuments,
} from "../../lib/batchReview";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { useCallback, useRef, useState } from "react";
import {
  normalizeAuthorNote,
  authorNoteLength,
  AUTHOR_NOTE_MAX_CHARS,
} from "../../lib/authorNote";
import { router } from "../../lib/router";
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
} from "../../lib/appRunPreparation";
import type { PrimaryInputSelection } from "../../lib/workflowTypes";
import type { ReviewHandoff } from "../../lib/workbench/releaseTypes";
import type { ExecutionPlanStage } from "../../lib/pipelineHelpers";
import { notify } from "../../components/DialogService";
import type { usePipeline } from "../usePipeline";
import { confirmRerunRequirements } from "./rerunRequirements";
import type { ReviewSetup } from "./useReviewSetup";
import type { AppNavigation } from "./useAppNavigation";
import { workbenchErrorMessage } from "../../lib/workbenchError";

type ReviewQueue = Pick<
  ReturnType<typeof usePipeline>,
  "enqueue" | "enqueueBatch" | "enqueueRerun"
>;

/** A launch that failed after the workflow setup loaded. When run options
 *  were filled in, they are kept so the options can reopen with them. */
export interface LaunchFailure {
  message: string;
  submitted?: {
    snapshot: PendingRun;
    values: Record<string, string>;
    inputs: Record<string, string>;
  };
}

export function useReviewLaunch(
  setup: ReviewSetup,
  queue: ReviewQueue,
  navigation: Pick<AppNavigation, "clearHistorySourceSelection">,
) {
  const { enqueue, enqueueBatch, enqueueRerun } = queue;
  const { clearHistorySourceSelection } = navigation;
  const {
    authorNote,
    setAuthorNote,
    matchWriting,
    setAuthorNoteFocusKey,
    paperPath,
    setPaperPath,
    inputSelection,
    setInputSelection,
    inputMode,
    runConfigLoading,
    runProfileConfigSnapshotId,
    parallelOverrides,
    setParallelOverrides,
    setDepsReport,
    setShowDeps,
    setDepsScope,
    setRunConfigError,
    loadRunSetup,
    setupInputs,
    setSetupInputs,
    pendingRun,
    setPendingRun,
    setSelectionKey,
  } = setup;
  const [runPlans, setRunPlans] = useState<
    Record<string, ExecutionPlanStage[]>
  >({});
  const [preparingRun, setPreparingRun] = useState(false);
  const [runPreview, setRunPreview] = useState<PreparedLaunch | null>(null);
  // Separate from the setup error: a refused launch leaves the workflow
  // usable, so it neither blocks Start review nor discards entered values.
  const [launchError, setLaunchError] = useState<LaunchFailure | null>(null);
  const launchActive = useRef(false);
  const optionDraft = useRef<NonNullable<LaunchFailure["submitted"]> | null>(
    null,
  );
  const noteEditPreview = useRef<PreparedLaunch | null>(null);
  const openRun = useCallback(async (runKey: string) => {
    await router.navigate({ page: "main", runKey });
  }, []);

  const rejectLaunch = async (
    message: string,
    snapshot: PendingRun,
    variables?: Record<string, string>,
    extraInputs?: Record<string, string>,
  ) => {
    const submitted =
      variables || extraInputs
        ? { snapshot, values: variables ?? {}, inputs: extraInputs ?? {} }
        : undefined;
    setLaunchError({ message, submitted });
    // Reopen the run options with the submitted values, unless the user has
    // moved on from the new-review setup in the meantime.
    const inNewReview = () => {
      const current = router.route;
      return current.page === "main" && !current.runKey;
    };
    if (!submitted || !inNewReview()) return;
    // The refusal may mean the workflow changed after its setup loaded; the
    // same options would then be refused again. Reload the setup first.
    const latest = await loadRunSetup();
    if (!latest || !inNewReview()) return;
    if (
      latest.profileId === snapshot.profileId &&
      latest.profileConfigSnapshotId === snapshot.profileConfigSnapshotId
    ) {
      setPendingRun(snapshot);
      return;
    }
    optionDraft.current = null;
    const pending: PendingRun = {
      ...latest,
      paperPath: snapshot.paperPath,
      inputSelection: snapshot.inputSelection,
      authorNote: snapshot.authorNote,
      matchWriting: snapshot.matchWriting,
    };
    const reopen =
      latest.profileId === snapshot.profileId &&
      latest.inputMode === snapshot.inputMode &&
      (latest.variables.length > 0 || latest.inputSlots.length > 0);
    if (!reopen) {
      setLaunchError({
        message:
          "The review changed while you were entering run options. Start it again to use the updated version.",
      });
      return;
    }
    // A key can be reused by a different control or lose its secret flag.
    // Never put the old secret in the new form, even if it is still masked.
    const declared = (values: Record<string, string>, keys: string[]) =>
      Object.fromEntries(
        Object.entries(values).filter(([key]) => keys.includes(key)),
      );
    setLaunchError({
      message:
        "The review changed while you were entering run options. Check them against the updated version, then continue.",
      submitted: {
        snapshot: pending,
        values: declared(
          submitted.values,
          latest.variables
            .filter((next) => {
              const old = snapshot.variables.find((v) => v.key === next.key);
              return (
                old &&
                !old.secret &&
                !next.secret &&
                (old.kind || "text") === (next.kind || "text") &&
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
              snapshot.inputSlots.some(
                (old) =>
                  old.key === next.key &&
                  (old.mode || "document") === (next.mode || "document") &&
                  old.sensitivity === next.sensitivity &&
                  old.sensitivity !== "secret",
              ),
            )
            .map((slot) => slot.key),
        ),
      },
    });
    setPendingRun(pending);
  };

  const launch = async (
    snapshot: PendingRun,
    variables?: Record<string, string>,
    extraInputs?: Record<string, string>,
  ) => {
    if (launchActive.current) return;
    launchActive.current = true;
    if (extraInputs) setSetupInputs(extraInputs);
    if (variables || extraInputs)
      optionDraft.current = {
        snapshot,
        values: variables ?? {},
        inputs: extraInputs ?? {},
      };
    setLaunchError(null);
    setPreparingRun(true);
    try {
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
            authorNote: snapshot.authorNote ?? null,
            matchWriting: snapshot.matchWriting === true,
            variables: variables ?? null,
            extraInputs: extraInputs ?? null,
            expectedProfileConfigSnapshotId: snapshot.profileConfigSnapshotId,
            diff: false,
            paperPath,
            inputInterpretation: "document",
            ...(modelOverrides ? { runParallelOverrides: modelOverrides } : {}),
          }),
        );
        const plan = batchDocuments[0].plan;
        setRunPreview({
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
          ),
          parallelOverrides: modelOverrides,
          batchDocuments,
        });
        return;
      }
      const plan = await appClient.executionPlan({
        authorNote: snapshot.authorNote ?? null,
        matchWriting: snapshot.matchWriting === true,
        variables: variables ?? null,
        extraInputs: extraInputs ?? null,
        expectedProfileConfigSnapshotId: snapshot.profileConfigSnapshotId,
        diff: false,
        paperPath: snapshot.paperPath,
        inputInterpretation: snapshot.inputSelection?.interpretation ?? null,
        ...(modelOverrides ? { runParallelOverrides: modelOverrides } : {}),
      });
      // A launch probes only the selected providers. Keep the full setup
      // report for the model picker unless we need to explain a blocker.
      if (!plan.readiness.ready) {
        setDepsReport(plan.readiness);
        setDepsScope("review");
        setShowDeps(true);
        return;
      }
      setRunPreview({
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
        ),
        parallelOverrides: modelOverrides,
      });
    } catch (error) {
      if (error instanceof BatchReadinessError) {
        setDepsReport(error.readiness);
        setShowDeps(true);
        setDepsScope("review");
        setLaunchError({ message: error.message });
        return;
      }
      await rejectLaunch(
        `The review plan could not be prepared: ${workbenchErrorMessage(
          error,
        )}`,
        snapshot,
        variables,
        extraInputs,
      );
    } finally {
      launchActive.current = false;
      setPreparingRun(false);
    }
  };

  const startPreparedLaunch = async () => {
    const prepared = runPreview;
    if (!prepared || launchActive.current) return;
    launchActive.current = true;
    // Keep the preview visible in its queueing state until the run has a key.
    setPreparingRun(true);
    try {
      const overrides = prepared.parallelOverrides
        ? { runParallelOverrides: prepared.parallelOverrides }
        : {};
      // Every document becomes its own queued review; they start as slots
      // free up and each stays reachable from the sidebar.
      const queued = prepared.batchDocuments
        ? await enqueueBatch({
            authorNote: prepared.snapshot.authorNote ?? null,
            matchWriting: prepared.snapshot.matchWriting === true,
            paths: prepared.batchDocuments.map((doc) => doc.path),
            expectedProfileSnapshotId: prepared.plan.profileSnapshotId,
            variables: prepared.variables ?? null,
            extraInputs: prepared.extraInputs ?? null,
            expectedProfileConfigSnapshotId:
              prepared.plan.profileConfigSnapshotId,
            reviewHandoffId: prepared.snapshot.inputSelection?.reviewHandoffId,
            ...overrides,
          })
        : [
            await enqueue({
              authorNote: prepared.snapshot.authorNote ?? null,
              matchWriting: prepared.snapshot.matchWriting === true,
              paperPath: prepared.snapshot.paperPath,
              inputInterpretation:
                prepared.snapshot.inputSelection?.interpretation ?? null,
              diff: false,
              variables: prepared.variables ?? null,
              extraInputs: prepared.extraInputs ?? null,
              expectedProfileSnapshotId: prepared.plan.profileSnapshotId,
              reviewHandoffId:
                prepared.snapshot.inputSelection?.reviewHandoffId,
              ...overrides,
            }),
          ];
      noteEditPreview.current = null;
      optionDraft.current = null;
      setRunPlans((plans) => {
        const next = { ...plans };
        queued.forEach((run, index) => {
          next[run.key] = (
            prepared.batchDocuments?.[index]?.plan ?? prepared.plan
          ).stages;
        });
        return next;
      });
      setRunPreview(null);
      // Open the new review unless the user moved on while it was queued.
      const current = router.route;
      if (queued[0] && current.page === "main" && !current.runKey)
        router.apply({ page: "main", runKey: queued[0].key });
    } catch (error) {
      setRunPreview(null);
      await rejectLaunch(
        `The review could not be queued: ${workbenchErrorMessage(error)}`,
        prepared.snapshot,
        prepared.variables,
        prepared.extraInputs,
      );
    } finally {
      launchActive.current = false;
      setPreparingRun(false);
    }
  };

  const handleGenerate = async () => {
    if (preparingRun || runConfigLoading || !runProfileConfigSnapshotId) return;
    setLaunchError(null);
    if (authorNoteLength(authorNote) > AUTHOR_NOTE_MAX_CHARS) {
      setAuthorNoteFocusKey((key) => key + 1);
      return;
    }
    const capturedAuthorNote = normalizeAuthorNote(authorNote);
    setPreparingRun(true);
    try {
      const expectedProfileConfigSnapshotId = runProfileConfigSnapshotId;
      const selectedPath = inputMode === "none" ? "" : (paperPath ?? "");
      if (inputMode !== "none" && !selectedPath) {
        setRunConfigError(
          "This review requires an input. Select it again before running.",
        );
        return;
      }
      if (inputMode !== "none" && !inputSelection) {
        setRunConfigError(
          "Choose a file or folder, then choose how to review it.",
        );
        return;
      }
      const snapshot = await loadRunSetup();
      if (!snapshot) return;
      if (
        snapshot.profileConfigSnapshotId !== expectedProfileConfigSnapshotId
      ) {
        setRunConfigError(
          "The active review or settings changed while run inputs were being collected. Review the updated setup and try again.",
        );
        return;
      }
      const pending = {
        ...snapshot,
        paperPath: selectedPath,
        inputSelection,
        authorNote: capturedAuthorNote,
        matchWriting: matchWriting && snapshot.matchWritingAvailable === true,
      };
      const edited = noteEditPreview.current;
      if (
        edited &&
        edited.snapshot.profileId === pending.profileId &&
        edited.snapshot.profileConfigSnapshotId ===
          pending.profileConfigSnapshotId &&
        edited.snapshot.paperPath === pending.paperPath &&
        JSON.stringify(edited.snapshot.inputSelection) ===
          JSON.stringify(pending.inputSelection)
      ) {
        await launch(
          pending,
          edited.variables,
          snapshot.inputSlots.length ? setupInputs : edited.extraInputs,
        );
        return;
      }
      noteEditPreview.current = null;
      if (
        !snapshot.variables.length &&
        snapshot.inputSlots.length &&
        !snapshot.inputSlots.some(
          (slot) => slot.required && !setupInputs[slot.key]?.trim(),
        )
      ) {
        await launch(pending, {}, setupInputs);
        return;
      }
      if (snapshot.variables.length > 0 || snapshot.inputSlots.length > 0) {
        setPendingRun(pending);
        return;
      }
      await launch(pending);
    } finally {
      setPreparingRun(false);
    }
  };

  const handleWorkspaceReviewHandoff = async (handoff: ReviewHandoff) => {
    // A page that refuses to close (an unsaved editor) keeps its own setup.
    if (!(await router.navigate({ page: "main" }))) return;
    const selection: PrimaryInputSelection = {
      reviewHandoffId: handoff.id,
      paths: [handoff.stagedPath],
      interpretation: handoff.inputInterpretation,
      selectionKind:
        handoff.inputInterpretation === "document" ? "file" : "folder",
    };
    noteEditPreview.current = null;
    optionDraft.current = null;
    setSetupInputs({});
    setAuthorNote("");
    setAuthorNoteFocusKey(0);
    setSelectionKey((key) => key + 1);
    setPaperPath(handoff.stagedPath);
    setInputSelection(selection);
    setRunConfigError(null);
    setLaunchError(null);
    setPreparingRun(true);
    try {
      const reviewType = handoff.metadata.documentType;
      if (reviewType === "slides" || reviewType === "paper") {
        await workflowProfileClient.switch({
          id: reviewType === "slides" ? "slide-review" : "auto-paper-review",
        });
      }
      const setup = await loadRunSetup();
      if (!setup) return;
      const pending = {
        ...setup,
        authorNote: null,
        paperPath: handoff.stagedPath,
        inputSelection: selection,
      };
      if (setup.variables.length > 0 || setup.inputSlots.length > 0) {
        setPendingRun(pending);
      } else {
        await launch(pending);
      }
    } catch (error) {
      setRunConfigError(workbenchErrorMessage(error));
    } finally {
      setPreparingRun(false);
    }
  };

  const handleNewRun = async () => {
    if (!(await router.navigate({ page: "main" }))) return;
    noteEditPreview.current = null;
    optionDraft.current = null;
    setSetupInputs({});
    setAuthorNote("");
    setAuthorNoteFocusKey(0);
    setPaperPath(null);
    setInputSelection(null);
    setRunPreview(null);
    clearHistorySourceSelection();
    setPendingRun(null);
    setLaunchError(null);
    setParallelOverrides(null);
    setSelectionKey((key) => key + 1);
  };

  /** Queue a re-run of a past run and open it. */
  const rerunReview = async (runId: string, onlyFailed: boolean) => {
    try {
      const confirmed = await confirmRerunRequirements(runId, onlyFailed);
      if (confirmed === null) return;
      const run = await enqueueRerun(runId, { onlyFailed, ...confirmed });
      await openRun(run.key);
    } catch (error) {
      notify(`The re-run could not be queued: ${workbenchErrorMessage(error)}`);
    }
  };

  // The refused values and message for the run options now open, when they
  // reopened after that launch failed.
  const draft = optionDraft.current;
  const matchingDraft =
    pendingRun &&
    draft &&
    pendingRun.profileId === draft.snapshot.profileId &&
    pendingRun.profileConfigSnapshotId ===
      draft.snapshot.profileConfigSnapshotId &&
    pendingRun.paperPath === draft.snapshot.paperPath &&
    JSON.stringify(pendingRun.inputSelection) ===
      JSON.stringify(draft.snapshot.inputSelection)
      ? draft
      : null;
  const launchRetry =
    launchError?.submitted && launchError.submitted.snapshot === pendingRun
      ? { ...launchError.submitted, message: launchError.message }
      : matchingDraft
        ? { ...matchingDraft, message: undefined }
        : null;

  return {
    preparingRun,
    runPreview,
    backFromPreview: () => {
      noteEditPreview.current = null;
      // File-only designs collect their inputs directly on the setup page.
      if (runPreview?.snapshot.variables.length)
        setPendingRun(runPreview.snapshot);
      setRunPreview(null);
    },
    launchError: launchError?.message ?? null,
    launchRetry,
    clearLaunchError: () => setLaunchError(null),
    launch,
    startPreparedLaunch,
    editPreviewAuthorNote: () => {
      noteEditPreview.current = runPreview;
      setRunPreview(null);
      setAuthorNoteFocusKey((key) => key + 1);
    },
    handleGenerate,
    handleWorkspaceReviewHandoff,
    handleNewRun,
    rerunReview,
    openRun,
    runPlans,
  };
}
