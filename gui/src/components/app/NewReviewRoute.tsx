// New review as the app shell shows it: the setup panel, given the review being
// set up, the launch it prepares, and where its links lead.
import type { useAppController } from "../../hooks/useAppController";
import { router, type HelpSection } from "../../lib/router";
import { reviewSetup } from "../reviewPreload";

const RunSetupPanel = reviewSetup.Component;

type AppController = ReturnType<typeof useAppController>;

export default function NewReviewRoute({
  setup,
  reviewLaunch,
  listenersReady,
  runActivity,
  openReviewSettings,
  openHelp,
  returnSection,
  onReturnHandled,
}: Pick<AppController, "setup" | "reviewLaunch"> & {
  listenersReady: boolean;
  runActivity: { running: number; queued: number; limit: number };
  openReviewSettings: (
    section: "workflow" | "providers" | "extraction",
    targetId?: string,
  ) => Promise<void>;
  openHelp: (section?: HelpSection) => Promise<void>;
  /** The part of the setup a visit to Settings started from. */
  returnSection: "document" | "models" | null;
  onReturnHandled: () => void;
}) {
  const {
    depsReport,
    depsError,
    checkDependencies,
    configVersion,
    runConfigError,
    setRunConfigError,
    runConfigLoading,
    inputSlots,
    attachments,
    setAttachments,
    setupInputs,
    setSetupInputs,
    inputMode,
    inputSelection,
    paperPath,
    authorNote,
    setAuthorNote,
    authorNoteFocusKey,
    matchWriting,
    setMatchWriting,
    matchWritingAvailable,
    runProfile,
    parallelOverrides,
    parallelOverridesSeed,
    selectionKey,
    setPaperPath,
    setInputSelection,
    setParallelOverrides,
    setParallelOverridesSeed,
    handleProfileChange,
    loadRunSetup,
  } = setup;
  const {
    summary: reviewSummary,
    launchError,
    clearLaunchError,
    preparingRun,
    handleStart,
  } = reviewLaunch;
  return (
    <RunSetupPanel
      authorNote={authorNote}
      onAuthorNoteChange={setAuthorNote}
      authorNoteFocusKey={authorNoteFocusKey}
      prefersLatex={runProfile?.editsProse}
      matchWritingAvailable={matchWritingAvailable}
      matchWriting={matchWriting}
      onMatchWritingChange={setMatchWriting}
      configVersion={configVersion}
      configError={runConfigError}
      configLoading={runConfigLoading}
      dependenciesError={depsError}
      dependencies={depsReport}
      inputSlots={inputSlots}
      attachments={attachments}
      onAttachmentsChange={(paths) => {
        setAttachments(paths);
        clearLaunchError();
      }}
      extraInputs={setupInputs}
      onExtraInput={(key, value) =>
        setSetupInputs((old) => ({ ...old, [key]: value }))
      }
      inputMode={inputMode}
      inputSelection={inputSelection}
      launchError={launchError}
      listenersReady={listenersReady}
      localLlmActive={
        depsReport?.deps.some(
          (dependency) =>
            dependency.name === "Local LLM server" && dependency.found,
        ) ?? false
      }
      paperPath={paperPath}
      preparingRun={preparingRun}
      parallelOverrides={parallelOverrides}
      parallelOverridesSeed={parallelOverridesSeed}
      selectionKey={selectionKey}
      runActivity={runActivity}
      onConfigureWorkflow={(stageId) =>
        void router.navigate({
          page: "pipeline",
          stageId,
          fromSetup: true,
        })
      }
      onStart={() => void handleStart()}
      summary={reviewSummary}
      onConnectModel={() => void openReviewSettings("providers")}
      onLimits={() => void openReviewSettings("workflow", "workflow-execution")}
      focusSection={returnSection}
      onFocusHandled={onReturnHandled}
      onPaperPathChange={(path) => {
        setPaperPath(path);
        if (path) setRunConfigError(null);
      }}
      onInputSelectionChange={(selection) => {
        setInputSelection(selection);
        setPaperPath(selection?.paths[0] ?? null);
        clearLaunchError();
        if (selection) setRunConfigError(null);
      }}
      onPrivacyDetails={() => {
        void openHelp("privacy");
      }}
      onParallelOverridesChange={setParallelOverrides}
      onParallelOverridesSeed={setParallelOverridesSeed}
      onProfileChange={handleProfileChange}
      onRetryConfig={() => void loadRunSetup()}
      onRetryDependencies={() => void checkDependencies()}
    />
  );
}
