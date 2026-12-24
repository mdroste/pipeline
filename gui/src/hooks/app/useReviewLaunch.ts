import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  normalizeAuthorNote,
  authorNoteLength,
  AUTHOR_NOTE_MAX_CHARS,
} from "../../lib/authorNote";
import { router } from "../../lib/router";
import type { PendingRun, PreparedLaunch } from "../../lib/appRunPreparation";
import type {
  InputInterpretation,
  PrimaryInputSelection,
} from "../../lib/workflowTypes";
import type { LeftReview } from "../../lib/reviewTypes";
import type { ReviewHandoff } from "../../lib/workbench/releaseTypes";
import type { DepsReport } from "../../lib/settingsTypes";
import { notify } from "../../components/DialogService";
import type { usePipeline } from "../usePipeline";
import { filledReview } from "../../lib/reviewDraft";
import { releaseClient } from "../../lib/workbench/releaseClient";
import { confirmRerunRequirements } from "./rerunRequirements";
import type { ReviewSetup } from "./useReviewSetup";
import type { AppNavigation } from "./useAppNavigation";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { rememberBatch } from "../../lib/reviewBatch";
import { confirmationReasons } from "../../components/review-setup/estimateSummary";
import {
  BatchReadinessError,
  draftSignature,
  estimableDraft,
  prepareReviewPlan,
  snapshotSignature,
} from "./reviewLaunchPlan";

type ReviewQueue = Pick<
  ReturnType<typeof usePipeline>,
  "enqueue" | "enqueueBatch" | "enqueueRerun"
>;

/** The quiet estimate behind New review's summary bar, for one draft. */
export type ReviewEstimate =
  | { status: "preparing"; key: string }
  | { status: "blocked"; key: string; readiness: DepsReport }
  | { status: "failed"; key: string; message: string };

/** What New review needs to show the estimate, Review details, and Start. */
export interface ReviewLaunchSummary {
  /** The plan prepared for the current draft, if any. */
  prepared: PreparedLaunch | null;
  /** The estimate in progress or what stopped it, for the current draft. */
  estimate: ReviewEstimate | null;
  /** Set while the current draft can be estimated without asking anything. */
  estimateKey: string | null;
  onEstimate: () => void;
  onShowReadiness: () => void;
  detailsOpen: boolean;
  /** Review details opened to confirm this start. */
  confirming: boolean;
  /** Why the prepared start needs confirming in Review details. */
  confirmReasons: string[];
  onDetails: () => void;
  onCloseDetails: () => void;
  onStartPrepared: () => void;
  onEditAuthorNote: () => void;
}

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
    runConfigError,
    runProfile,
    runProfileConfigSnapshotId,
    parallelOverrides,
    parallelOverridesSeed,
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
  const [preparingRun, setPreparingRun] = useState(false);
  // The plan prepared for a draft, with that draft's signature. The summary
  // bar shows it, Review details lists it, and Start review starts it while
  // the draft still matches.
  const [prepared, setPrepared] = useState<{
    launch: PreparedLaunch;
    key: string;
  } | null>(null);
  const runPreview = prepared?.launch ?? null;
  const [estimate, setEstimate] = useState<ReviewEstimate | null>(null);
  const [details, setDetails] = useState({ open: false, confirm: false });
  const estimateRequest = useRef(0);
  const reviewDraft = {
    runProfile,
    runConfigLoading,
    runConfigError,
    inputMode,
    paperPath,
    inputSelection,
    parallelOverrides,
    authorNote,
    matchWriting,
    setupInputs,
  };
  const signature = draftSignature(reviewDraft);
  // New review keeps its values after they start a review. Until something
  // changes, or New review is opened afresh, they are not unsaved work.
  const filled = filledReview({
    ...reviewDraft,
    parallelOverridesSeed,
    optionsOpen: pendingRun !== null,
  });
  const filledRef = useRef(filled);
  filledRef.current = filled;
  const startedRef = useRef<string | null>(null);
  const hasUnstartedReview = useCallback(
    () =>
      filledRef.current !== null && filledRef.current !== startedRef.current,
    [],
  );
  const estimateKey =
    estimableDraft(reviewDraft) && !preparingRun ? signature : null;
  const signatureRef = useRef(signature);
  signatureRef.current = signature;
  const estimateKeyRef = useRef(estimateKey);
  estimateKeyRef.current = estimateKey;
  // A reloaded setup (Settings, connections, the workflow) can change what the
  // last plan said, so neither it nor a stopped estimate stays current.
  useEffect(() => {
    estimateRequest.current += 1;
    setEstimate(null);
    setPrepared((current) => (details.open ? current : null));
    // Only a reload clears; opening details must not.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [runProfile]);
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
    // A quiet estimate still on its way must not replace this plan.
    estimateRequest.current += 1;
    const key = snapshotSignature(snapshot, parallelOverrides, extraInputs);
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
      const result = await prepareReviewPlan(
        snapshot,
        parallelOverrides,
        variables,
        extraInputs,
      );
      if (result.kind === "blocked") {
        setDepsReport(result.readiness);
        setDepsScope("review");
        setShowDeps(true);
        return;
      }
      // The researcher has not seen this estimate yet: Review details opens
      // with the start in its footer.
      setPrepared({ launch: result.prepared, key });
      setEstimate(null);
      setDetails({ open: true, confirm: true });
    } catch (error) {
      if (error instanceof BatchReadinessError) {
        setDepsReport(error.readiness);
        setShowDeps(true);
        setDepsScope("review");
        setLaunchError({
          message: `Couldn't prepare the reviews. ${error.message}`,
        });
        return;
      }
      await rejectLaunch(
        `Couldn't prepare the review. ${workbenchErrorMessage(error)}`,
        snapshot,
        variables,
        extraInputs,
      );
    } finally {
      launchActive.current = false;
      setPreparingRun(false);
    }
  };

  /** Prepare the current draft quietly for the summary bar's estimate. */
  const prepareEstimate = async () => {
    const key = estimateKeyRef.current;
    if (!key || !runProfile || launchActive.current) return;
    const request = ++estimateRequest.current;
    setEstimate({ status: "preparing", key });
    const slots = runProfile.inputSlots.length > 0;
    const snapshot: PendingRun = {
      ...runProfile,
      paperPath: inputMode === "none" ? "" : (paperPath ?? ""),
      inputSelection,
      authorNote: normalizeAuthorNote(authorNote),
      matchWriting: matchWriting && runProfile.matchWritingAvailable === true,
    };
    try {
      const result = await prepareReviewPlan(
        snapshot,
        parallelOverrides,
        slots ? {} : undefined,
        slots ? setupInputs : undefined,
      );
      if (request !== estimateRequest.current) return;
      if (result.kind === "blocked") {
        setEstimate({ status: "blocked", key, readiness: result.readiness });
        return;
      }
      setPrepared({ launch: result.prepared, key });
      setEstimate(null);
    } catch (error) {
      if (request !== estimateRequest.current) return;
      setEstimate({
        status: "failed",
        key,
        message: workbenchErrorMessage(error),
      });
    }
  };

  const startPreparedLaunch = async () => {
    const current = prepared;
    if (!current || launchActive.current) return;
    // The draft changed after this plan was prepared: prepare it again.
    if (current.key !== signatureRef.current) {
      setDetails({ open: false, confirm: false });
      await handleGenerate();
      return;
    }
    const preparedLaunch = current.launch;
    launchActive.current = true;
    // Keep the details visible in their starting state until the run has a key.
    setPreparingRun(true);
    try {
      const overrides = preparedLaunch.parallelOverrides
        ? { runParallelOverrides: preparedLaunch.parallelOverrides }
        : {};
      // Every document becomes its own queued review; they start as slots
      // free up and each stays reachable from the sidebar.
      const queued = preparedLaunch.batchDocuments
        ? await enqueueBatch({
            authorNote: preparedLaunch.snapshot.authorNote ?? null,
            matchWriting: preparedLaunch.snapshot.matchWriting === true,
            paths: preparedLaunch.batchDocuments.map((doc) => doc.path),
            expectedProfileSnapshotId: preparedLaunch.plan.profileSnapshotId,
            variables: preparedLaunch.variables ?? null,
            extraInputs: preparedLaunch.extraInputs ?? null,
            expectedProfileConfigSnapshotId:
              preparedLaunch.plan.profileConfigSnapshotId,
            reviewHandoffId:
              preparedLaunch.snapshot.inputSelection?.reviewHandoffId,
            ...overrides,
          })
        : [
            await enqueue({
              authorNote: preparedLaunch.snapshot.authorNote ?? null,
              matchWriting: preparedLaunch.snapshot.matchWriting === true,
              paperPath: preparedLaunch.snapshot.paperPath,
              inputInterpretation:
                preparedLaunch.snapshot.inputSelection?.interpretation ?? null,
              diff: false,
              variables: preparedLaunch.variables ?? null,
              extraInputs: preparedLaunch.extraInputs ?? null,
              expectedProfileSnapshotId: preparedLaunch.plan.profileSnapshotId,
              reviewHandoffId:
                preparedLaunch.snapshot.inputSelection?.reviewHandoffId,
              ...overrides,
            }),
          ];
      startedRef.current = filledRef.current;
      noteEditPreview.current = null;
      optionDraft.current = null;
      setPrepared(null);
      setDetails({ open: false, confirm: false });
      if (preparedLaunch.batchDocuments)
        rememberBatch({
          keys: queued.map((run) => run.key),
          startedAt: Date.now(),
        });
      // Open the new review, or the batch's progress, unless the user moved
      // on while it was queued.
      const route = router.route;
      if (queued[0] && route.page === "main" && !route.runKey)
        router.apply(
          preparedLaunch.batchDocuments
            ? { page: "batch" }
            : { page: "main", runKey: queued[0].key },
        );
    } catch (error) {
      setPrepared(null);
      setDetails({ open: false, confirm: false });
      await rejectLaunch(
        `Couldn't queue the review. ${workbenchErrorMessage(error)}`,
        preparedLaunch.snapshot,
        preparedLaunch.variables,
        preparedLaunch.extraInputs,
      );
    } finally {
      launchActive.current = false;
      setPreparingRun(false);
    }
  };

  /** Start review: start the plan the summary bar describes, confirm it in
   *  Review details when it needs a second look, or prepare it first. */
  const handleStart = async () => {
    const current = prepared?.key === signature ? prepared.launch : null;
    if (current && !launchActive.current) {
      const reasons = confirmationReasons(
        current.batchDocuments?.map((document) => document.plan) ?? [
          current.plan,
        ],
      );
      if (reasons.length > 0 && !(details.open && details.confirm)) {
        setDetails({ open: true, confirm: true });
        return;
      }
      await startPreparedLaunch();
      return;
    }
    await handleGenerate();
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
    startedRef.current = null;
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

  /** Opens an empty New review; false if the open page refused to close. */
  const handleNewRun = async () => {
    if (!(await router.navigate({ page: "main" }))) return false;
    startedRef.current = null;
    noteEditPreview.current = null;
    optionDraft.current = null;
    setSetupInputs({});
    setAuthorNote("");
    setAuthorNoteFocusKey(0);
    setPaperPath(null);
    setInputSelection(null);
    estimateRequest.current += 1;
    setPrepared(null);
    setEstimate(null);
    setDetails({ open: false, confirm: false });
    clearHistorySourceSelection();
    setPendingRun(null);
    setLaunchError(null);
    setParallelOverrides(null);
    setSelectionKey((key) => key + 1);
    return true;
  };

  /** Open New review with the workflow and documents of reviews that never
   *  started; several must share both the workflow and the project link. Their
   *  other choices were not kept, and nothing starts here. False, having said
   *  why, when that can't be done; New review then keeps what it holds. */
  const setUpAgain = async (reviews: LeftReview[]) => {
    const [first] = reviews;
    const refuse = (reason: string) => {
      const what = reviews.length === 1 ? first.title : "these reviews";
      notify(`Couldn't set up ${what} again. ${reason}`);
      return false;
    };
    const paths = [
      ...new Set(reviews.map((review) => review.inputPath).filter(Boolean)),
    ];
    const interpretation = (
      paths.length > 1 ? "batch" : (first.inputInterpretation ?? "document")
    ) as InputInterpretation;
    const selectionKind =
      interpretation === "document" || interpretation === "batch"
        ? "file"
        : "folder";
    const gone = `The workflow ${first.profileName} can't be opened. It may have been deleted.`;
    let mode: string;
    try {
      const config = await workflowProfileClient.profileConfig({
        id: first.profileId,
      });
      mode = config.extraction?.input_mode?.trim() || "document";
    } catch {
      return refuse(gone);
    }
    if (paths.length && mode === "none")
      return refuse(`${first.profileName} no longer takes a document.`);
    if (paths.length && mode === "folder" && selectionKind === "file")
      return refuse(`${first.profileName} now takes a folder.`);
    const handoff = first.reviewHandoffId;
    // A failed lookup keeps the link; starting the review checks it again.
    const linked =
      !!handoff &&
      (await releaseClient.reviewProject(handoff).then(
        (project) => project !== null,
        () => true,
      ));
    if (!(await handleNewRun())) return false;
    try {
      setup.handleProfileChange(
        await workflowProfileClient.switch({ id: first.profileId }),
      );
    } catch {
      return refuse(gone);
    }
    if (paths.length) {
      setPaperPath(paths[0]);
      setInputSelection({
        ...(linked ? { reviewHandoffId: handoff } : {}),
        paths,
        interpretation,
        selectionKind,
      });
    }
    if (handoff && !linked)
      notify(
        "The link to this review's project is gone, so its results won't appear in the project.",
        "info",
      );
    return true;
  };

  /** Queue a re-run of a past run and open it. */
  const rerunReview = async (runId: string, onlyFailed: boolean) => {
    try {
      const confirmed = await confirmRerunRequirements(runId, onlyFailed);
      if (confirmed === null) return;
      const run = await enqueueRerun(runId, { onlyFailed, ...confirmed });
      await openRun(run.key);
    } catch (error) {
      notify(`Couldn't queue the re-run. ${workbenchErrorMessage(error)}`);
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

  const current = prepared?.key === signature ? prepared.launch : null;
  const summary: ReviewLaunchSummary = {
    prepared: current,
    estimate: estimate?.key === signature ? estimate : null,
    estimateKey,
    onEstimate: () => void prepareEstimate(),
    onShowReadiness: () => {
      if (estimate?.status !== "blocked") return;
      setDepsReport(estimate.readiness);
      setDepsScope("review");
      setShowDeps(true);
    },
    detailsOpen: details.open,
    confirming: details.open && details.confirm,
    confirmReasons: current
      ? confirmationReasons(
          current.batchDocuments?.map((document) => document.plan) ?? [
            current.plan,
          ],
        )
      : [],
    onDetails: () => {
      setDetails({ open: true, confirm: false });
      if (
        estimateKey &&
        !current &&
        estimate?.key !== estimateKey &&
        !launchActive.current
      )
        void prepareEstimate();
    },
    onCloseDetails: () => {
      noteEditPreview.current = null;
      setDetails({ open: false, confirm: false });
    },
    onStartPrepared: () => void startPreparedLaunch(),
    onEditAuthorNote: () => {
      noteEditPreview.current = runPreview;
      setDetails({ open: false, confirm: false });
      setAuthorNoteFocusKey((key) => key + 1);
    },
  };

  return {
    preparingRun,
    summary,
    launchError: launchError?.message ?? null,
    launchRetry,
    clearLaunchError: () => setLaunchError(null),
    launch,
    handleStart,
    startPreparedLaunch,
    handleWorkspaceReviewHandoff,
    handleNewRun,
    setUpAgain,
    hasUnstartedReview,
    rerunReview,
    openRun,
  };
}
