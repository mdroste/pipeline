import type { ReviewUpdatesError } from "../../lib/reviewRuntimeTypes";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { appClient } from "../../lib/appClient";
import { acceptsAttachments } from "../../lib/callsModel";
import { router } from "../../lib/router";
import {
  plannedInterpretation,
  type PendingRun,
  type RunProfileSnapshot,
} from "../../lib/appRunPreparation";
import type { DepsReport } from "../../lib/settingsTypes";
import { systemDependenciesReady } from "../../lib/dependencyReadiness";
import type {
  PipelineConfig,
  PrimaryInputSelection,
} from "../../lib/workflowTypes";
import type { RunParallelOverrides } from "../../lib/reviewModelTypes";
import type { AppPage } from "../../components/NavRail";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export function useReviewSetup() {
  const [attachments, setAttachments] = useState<string[]>([]);
  const [authorNote, setAuthorNote] = useState("");
  const [authorNoteFocusKey, setAuthorNoteFocusKey] = useState(0);
  // On whenever it applies; the researcher can turn it off for one review.
  const [matchWriting, setMatchWriting] = useState(true);
  const [matchWritingAvailable, setMatchWritingAvailable] = useState(false);
  const [paperPath, setPaperPath] = useState<string | null>(null);
  const [inputSelection, selectPrimary] =
    useState<PrimaryInputSelection | null>(null);
  const setInputSelection = useCallback(
    (selection: PrimaryInputSelection | null) => {
      selectPrimary(selection);
      // A reference promoted to the main document or a batch member no longer
      // belongs in the context shared by the reviews.
      if (selection)
        setAttachments((paths) =>
          paths.filter((path) => !selection.paths.includes(path)),
        );
    },
    [],
  );
  const [depsReport, setDepsReport] = useState<DepsReport | null>(null);
  const [depsLoading, setDepsLoading] = useState(true);
  const [depsError, setDepsError] = useState<string | null>(null);
  const [configVersion, setConfigVersion] = useState(0);
  const [selectionKey, setSelectionKey] = useState(0);
  const [profileChanges, setProfileChanges] = useState(0);
  // Active profile's input mode ("document" | "folder" | "none") — refetched
  // whenever the pipeline config may have changed. "none" workflows can run
  // without selecting an input.
  const [inputMode, setInputMode] = useState<string>("document");
  const [runProfileConfigSnapshotId, setRunProfileConfigSnapshotId] = useState<
    string | null
  >(null);
  // The whole setup last read, so New review can estimate the draft quietly.
  const [runProfile, setRunProfile] = useState<RunProfileSnapshot | null>(null);
  const [runConfigLoading, setRunConfigLoading] = useState(true);
  const [runConfigError, setRunConfigError] = useState<
    string | ReviewUpdatesError | null
  >(null);
  const [parallelOverrides, setParallelOverrides] =
    useState<RunParallelOverrides | null>(null);
  // The Settings default model that New review copied into parallelOverrides.
  // While the overrides still hold that copy, a new default replaces it.
  const [parallelOverridesSeed, setParallelOverridesSeed] = useState<
    string | null
  >(null);
  // Variables and extra input slots the active profile declares; both drive
  // the pre-run options modal.
  const [inputSlots, setInputSlots] = useState<
    RunProfileSnapshot["inputSlots"]
  >([]);
  const [setupInputs, setSetupInputs] = useState<Record<string, string>>({});
  const [pendingRun, setPendingRun] = useState<PendingRun | null>(null);
  const selectedInputRef = useRef({
    inputMode,
    paperPath,
    inputSelection,
    attachments,
  });
  selectedInputRef.current = {
    inputMode,
    paperPath,
    inputSelection,
    attachments,
  };
  const parallelOverridesRef = useRef(parallelOverrides);
  parallelOverridesRef.current = parallelOverrides;
  const [showDeps, setShowDeps] = useState(false);
  const [depsScope, setDepsScope] = useState<"system" | "review">("system");

  const runConfigRequest = useRef(0);
  const dependencyRequest = useRef(0);
  const applyRunProfile = useCallback(
    (setup: RunProfileSnapshot): RunProfileSnapshot => {
      const snapshot = {
        ...setup,
        inputMode: setup.inputMode || "document",
        variables: setup.variables ?? [],
        inputSlots: setup.inputSlots ?? [],
      };
      setInputMode(snapshot.inputMode);
      setInputSlots(snapshot.inputSlots);
      setSetupInputs((previous) =>
        Object.fromEntries(
          snapshot.inputSlots
            .filter((slot) => previous[slot.key])
            .map((slot) => [slot.key, previous[slot.key]]),
        ),
      );
      setRunProfileConfigSnapshotId(snapshot.profileConfigSnapshotId);
      setMatchWritingAvailable(snapshot.matchWritingAvailable === true);
      setRunProfile(snapshot);
      return snapshot;
    },
    [],
  );

  const loadRunSetup =
    useCallback(async (): Promise<RunProfileSnapshot | null> => {
      const request = ++runConfigRequest.current;
      setRunConfigLoading(true);
      setRunConfigError(null);
      try {
        const setup = await appClient.runSetup();
        if (request !== runConfigRequest.current) return null;
        return applyRunProfile(setup);
      } catch (error) {
        if (request !== runConfigRequest.current) return null;
        const message = workbenchErrorMessage(error);
        setRunConfigError(message);
        return null;
      } finally {
        if (request === runConfigRequest.current) {
          setRunConfigLoading(false);
        }
      }
    }, [applyRunProfile]);

  const runDependencyCheck = useCallback(
    async (includeInput: boolean): Promise<DepsReport | null> => {
      const request = ++dependencyRequest.current;
      const selected = selectedInputRef.current;
      setDepsLoading(true);
      setDepsError(null);
      try {
        const plan = await appClient.executionPlan({
          ...(includeInput && selected.attachments.length
            ? { attachments: selected.attachments }
            : {}),
          readinessOnly: true,
          variables: null,
          extraInputs: null,
          expectedProfileConfigSnapshotId: null,
          diff: false,
          paperPath:
            selected.inputMode === "none"
              ? ""
              : includeInput
                ? selected.paperPath
                : null,
          inputInterpretation: plannedInterpretation(selected.inputSelection),
          ...(parallelOverridesRef.current
            ? { runParallelOverrides: parallelOverridesRef.current }
            : {}),
        });
        if (request !== dependencyRequest.current) return null;
        setDepsReport(plan.readiness);
        return plan.readiness;
      } catch (error) {
        if (request !== dependencyRequest.current) return null;
        const message = workbenchErrorMessage(error);
        setDepsReport(null);
        setDepsError(message);
        return null;
      } finally {
        if (request === dependencyRequest.current) setDepsLoading(false);
      }
    },
    [],
  );
  const checkDependencies = useCallback(
    () => runDependencyCheck(true),
    [runDependencyCheck],
  );

  const handleProfileChange = useCallback(
    (config?: PipelineConfig) => {
      const nextInputMode = config?.extraction.input_mode?.trim() || "document";
      // A workflow mutation invalidates the config fingerprint. Retain the
      // selected primary input only when the authoritative schema still has the
      // same mode; otherwise a file can leak into a folder workflow (or vice
      // versa) and fail only after launch.
      if (!config || nextInputMode !== inputMode) {
        setInputMode(nextInputMode);
        setPaperPath(null);
        setInputSelection(null);
        setPendingRun(null);
        setSelectionKey((key) => key + 1);
      }
      if (
        !config?.steps ||
        nextInputMode !== inputMode ||
        !acceptsAttachments(config)
      )
        setAttachments([]);
      setSetupInputs({});
      setInputSlots([]);
      setRunProfileConfigSnapshotId(null);
      setRunProfile(null);
      setParallelOverrides(null);
      setParallelOverridesSeed(null);
      setDepsScope("system");
      dependencyRequest.current += 1;
      setDepsReport(null);
      setDepsLoading(true);
      setDepsError(null);
      setRunConfigLoading(true);
      setConfigVersion((version) => version + 1);
      setProfileChanges((changes) => changes + 1);
    },
    [inputMode, setInputSelection],
  );

  // Refreshes setup status without repeating the preflight of a selected input,
  // which the launch preview runs. The cleared report stands for "checking"
  // until then, not for a missing tool.
  useEffect(() => {
    if (profileChanges) void runDependencyCheck(false);
  }, [profileChanges, runDependencyCheck]);

  return {
    attachments,
    setAttachments,
    authorNote,
    setAuthorNote,
    matchWriting,
    setMatchWriting,
    matchWritingAvailable,
    authorNoteFocusKey,
    setAuthorNoteFocusKey,
    paperPath,
    setPaperPath,
    inputSelection,
    setInputSelection,
    depsReport,
    setDepsReport,
    depsLoading,
    depsError,
    configVersion,
    setConfigVersion,
    selectionKey,
    setSelectionKey,
    inputMode,
    runProfileConfigSnapshotId,
    runProfile,
    runConfigLoading,
    setRunConfigLoading,
    runConfigError,
    setRunConfigError,
    parallelOverrides,
    setParallelOverrides,
    parallelOverridesSeed,
    setParallelOverridesSeed,
    inputSlots,
    setupInputs,
    setSetupInputs,
    pendingRun,
    setPendingRun,
    loadRunSetup,
    checkDependencies,
    handleProfileChange,
    showDeps,
    setShowDeps,
    depsScope,
    setDepsScope,
    systemReady: depsReport ? systemDependenciesReady(depsReport) : null,
  };
}

export type ReviewSetup = ReturnType<typeof useReviewSetup>;

const STARTUP_DEPENDENCY_CHECK_DELAY = 2500;

// Kept at the shell's original lifecycle position relative to route commits.
export function useReviewSetupLifecycle(
  setup: ReviewSetup,
  runEventsError: ReviewUpdatesError | null,
) {
  const { configVersion, loadRunSetup, checkDependencies, setRunConfigError } =
    setup;
  useEffect(() => {
    void loadRunSetup();
  }, [configVersion, loadRunSetup]);

  const startupDependencyCheckStarted = useRef(false);
  useEffect(() => {
    if (startupDependencyCheckStarted.current) return;
    const start = () => {
      startupDependencyCheckStarted.current = true;
      void checkDependencies();
    };
    // Starting a review needs the result now. Elsewhere it only colors the
    // status dot, so it waits for the first page to finish loading.
    if (router.getSnapshot().route.page === "main") return start();
    const timer = setTimeout(start, STARTUP_DEPENDENCY_CHECK_DELAY);
    return () => clearTimeout(timer);
  }, [checkDependencies]);

  useEffect(() => {
    if (runEventsError) setRunConfigError(runEventsError);
  }, [runEventsError]);
}

export function useReviewDependencyWarning(setup: ReviewSetup, page: AppPage) {
  const { depsReport, depsScope, setShowDeps, setDepsScope } = setup;
  // Auto-show missing dependencies only in the new-review setup. `main` with a
  // run key shows a queued, running, or finished review, whose workflow this
  // report does not describe. If the user has already navigated (most
  // importantly, to Settings), do not let a late readiness response cover
  // that destination with this modal.
  const { route } = useSyncExternalStore(router.subscribe, router.getSnapshot);
  const setupView = page === "main" && route.page === "main" && !route.runKey;
  // Show each unresolved report once. A recheck with the same result (for
  // example after leaving Settings) does not reopen a dismissed warning.
  const shownReport = useRef<string | null>(null);
  useEffect(() => {
    if (!depsReport) return;
    if (systemDependenciesReady(depsReport)) {
      shownReport.current = null;
      return;
    }
    // A refused launch has already opened the review-specific explanation.
    if (!setupView || depsScope === "review") return;
    const signature = JSON.stringify(depsReport.deps);
    if (signature === shownReport.current) return;
    shownReport.current = signature;
    setDepsScope("system");
    setShowDeps(true);
  }, [depsReport, depsScope, setupView]);
}
