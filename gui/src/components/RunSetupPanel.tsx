import ReviewInputs from "./review-setup/ReviewInputs";
import LatexBeside from "./review-setup/LatexBeside";
import { useEffect, useRef, useState } from "react";
import type { ReviewUpdatesError } from "../lib/reviewRuntimeTypes";
import ReviewPdfOptions from "./ReviewPdfOptions";
import AuthorNoteField from "./AuthorNoteField";
import { authorNoteLength, AUTHOR_NOTE_MAX_CHARS } from "../lib/authorNote";
import PaperSelector from "./PaperSelector";
import WorkflowPanel from "./WorkflowPanel";
import RunModelChoice from "./RunModelChoice";
import ReviewSummaryBar from "./review-setup/ReviewSummaryBar";
import ReviewDetailsSheet from "./review-setup/ReviewDetailsSheet";
import { useSetupReads } from "./reviewSetupReads";
import type { ReviewLaunchSummary } from "../hooks/app/useReviewLaunch";
import PageHeader from "../ui/PageHeader";
import Notice from "../ui/Notice";
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import type { DepsReport } from "../lib/settingsTypes";
import type {
  PipelineConfig,
  InputSlot,
  PrimaryInputSelection,
} from "../lib/workflowTypes";
import type { RunModelOverrides } from "../lib/reviewModelTypes";
import "./RunSetupPanel.css";

/** How long the draft must stay unchanged before New review estimates it. */
const ESTIMATE_DELAY = 600;

interface Props {
  authorNote: string;
  onAuthorNoteChange: (note: string) => void;
  authorNoteFocusKey?: number;
  /** Offered when the workflow's editors use style examples and About you
   *  has some to send. */
  /** The workflow edits prose, so LaTeX serves it better than a PDF. */
  prefersLatex?: boolean;
  matchWritingAvailable?: boolean;
  matchWriting?: boolean;
  onMatchWritingChange?: (value: boolean) => void;
  configVersion: number;
  configError: string | ReviewUpdatesError | null;
  configLoading: boolean;
  dependenciesError: string | null;
  /** What readiness last saw, for labeling providers. */
  dependencies?: DepsReport | null;
  inputSlots?: InputSlot[];
  extraInputs?: Record<string, string>;
  onExtraInput?: (key: string, value: string) => void;
  onFocusHandled?: () => void;
  inputMode: string;
  /** The primary input App holds; the selector shows it across remounts. */
  inputSelection: PrimaryInputSelection | null;
  /** Why the last launch failed. Start review stays available to retry. */
  launchError?: string | null;
  listenersReady: boolean;
  localLlmActive: boolean;
  paperPath: string | null;
  preparingRun: boolean;
  /** This review's model choices; null follows Settings and the workflow. */
  parallelOverrides: RunModelOverrides | null;
  /** The Settings default model last copied into parallelOverrides. */
  parallelOverridesSeed?: string | null;
  selectionKey: number;
  /** Reviews already queued or running, and how many may run at once. */
  runActivity?: { running: number; queued: number; limit: number };
  onConfigureWorkflow: (stageId?: string) => void;
  onLimits?: () => void;
  focusSection?: "models" | "document" | null;
  onConnectModel?: () => void;
  /** Start review: start the prepared plan, confirm it, or prepare it. */
  onStart: () => void;
  /** The estimate, Review details and the prepared start. The tutorial and
   *  tests may leave it out; Details then calls `onDetails`. */
  summary?: ReviewLaunchSummary;
  onDetails?: () => void;
  onPaperPathChange: (path: string | null) => void;
  onInputSelectionChange: (selection: PrimaryInputSelection | null) => void;
  onPrivacyDetails: () => void;
  onParallelOverridesChange: (overrides: RunModelOverrides | null) => void;
  onParallelOverridesSeed?: (seed: string | null) => void;
  onProfileChange: (config?: PipelineConfig) => void;
  onRetryConfig: () => void;
  onRetryDependencies: () => void;
}

export default function RunSetupPanel({
  authorNote,
  onAuthorNoteChange,
  authorNoteFocusKey,
  prefersLatex = false,
  matchWritingAvailable = false,
  matchWriting = false,
  onMatchWritingChange,
  configVersion,
  configError,
  configLoading,
  dependenciesError,
  dependencies,
  inputSlots = [],
  extraInputs = {},
  onExtraInput,
  onFocusHandled,
  inputMode,
  inputSelection,
  launchError,
  listenersReady,
  localLlmActive,
  paperPath,
  preparingRun,
  parallelOverrides,
  parallelOverridesSeed = null,
  selectionKey,
  runActivity,
  onConfigureWorkflow,
  onConnectModel,
  onLimits,
  focusSection,
  onStart,
  summary,
  onDetails,
  onPaperPathChange,
  onInputSelectionChange,
  onPrivacyDetails,
  onParallelOverridesChange,
  onParallelOverridesSeed,
  onProfileChange,
  onRetryConfig,
  onRetryDependencies,
}: Props) {
  const noteTooLong = authorNoteLength(authorNote) > AUTHOR_NOTE_MAX_CHARS;
  const missingInput = !paperPath && inputMode !== "none";
  const required = inputSlots.filter((slot) => slot.required);
  const optional = inputSlots.filter((slot) => !slot.required);
  const missingSlot = required.find((slot) => !extraInputs[slot.key]?.trim());
  const reason = configLoading
    ? "Loading workflow…"
    : configError
      ? typeof configError === "string"
        ? "Reload the workflow to continue."
        : "Reload the window to reconnect."
      : missingInput
        ? "Choose a document to start."
        : missingSlot
          ? `Choose ${missingSlot.label || missingSlot.key} to continue.`
          : noteTooLong
            ? "Shorten the additional instructions to continue."
            : !listenersReady
              ? "Connecting to the review service…"
              : null;
  const target = configError
    ? typeof configError === "string"
      ? "review-workflow"
      : undefined
    : missingInput
      ? "review-input"
      : missingSlot
        ? "review-required-inputs"
        : noteTooLong
          ? "review-note"
          : undefined;
  // The workflow's name and whether it asks for run options, for the summary.
  const reads = useSetupReads(configVersion);
  const [design, setDesign] = useState<{
    name: string | null;
    needsOptions: boolean;
  }>({ name: null, needsOptions: false });
  useEffect(() => {
    let live = true;
    reads
      .workflow()
      .then(([config, profiles, active]) => {
        if (live)
          setDesign({
            name:
              profiles.find((profile) => profile.id === active)?.name ?? null,
            needsOptions: (config.variables ?? []).length > 0,
          });
      })
      .catch(() => {
        if (live) setDesign({ name: null, needsOptions: false });
      });
    return () => {
      live = false;
    };
  }, [reads]);
  // Estimate the draft once it has stayed unchanged for a moment.
  const estimate = useRef(summary?.onEstimate);
  estimate.current = summary?.onEstimate;
  const estimateKey = reason ? null : (summary?.estimateKey ?? null);
  const estimated = !!summary?.prepared || !!summary?.estimate;
  useEffect(() => {
    if (!estimateKey || estimated) return;
    const timer = setTimeout(() => estimate.current?.(), ESTIMATE_DELAY);
    return () => clearTimeout(timer);
  }, [estimateKey, estimated]);
  // Models opens in place; its row takes focus once the choices load.
  const [modelsFocusKey, setModelsFocusKey] = useState(0);
  useEffect(() => {
    if (focusSection) {
      document
        .getElementById(
          focusSection === "models" ? "review-models" : "review-input",
        )
        ?.focus();
      if (focusSection === "models") setModelsFocusKey((key) => key + 1);
      onFocusHandled?.();
    }
  }, [focusSection, onFocusHandled]);
  const focusTarget = () => {
    const section = target && document.getElementById(target);
    if (section) {
      section.scrollIntoView?.({ block: "center" });
      if (target === "review-required-inputs")
        Array.from(section.querySelectorAll("input"))
          .find((input) => !input.value.trim())
          ?.focus();
      else
        section
          .querySelector<HTMLElement>("button, input, select, textarea")
          ?.focus();
    }
  };
  const batchCount =
    inputSelection?.interpretation === "batch"
      ? inputSelection.selectionKind === "folder"
        ? null
        : inputSelection.paths.length
      : 0;
  const busy = preparingRun;
  const slotsFull =
    !!runActivity &&
    runActivity.running + runActivity.queued >= runActivity.limit;
  return (
    <div className="review-setup-frame" data-testid="run-setup-panel">
      <div className="review-setup-scroll">
        <div className="ui-page ui-layout-workspace review-setup">
          <PageHeader
            variant="workspace"
            title="New review"
            description="Structured comments on a paper, slides, code, or a replication package."
          />
          <div className="review-setup-cards">
            <section
              id="review-input"
              tabIndex={-1}
              className="review-setup-card"
              aria-label="Review document"
            >
              <h2>Document</h2>
              {inputMode === "none" ? (
                <p>This workflow runs without a source document.</p>
              ) : (
                <PaperSelector
                  key={selectionKey}
                  inputMode={inputMode}
                  selection={inputSelection}
                  onPathChange={onPaperPathChange}
                  onSelectionChange={onInputSelectionChange}
                  disabled={configLoading || preparingRun}
                />
              )}
              {prefersLatex &&
                paperPath?.toLowerCase().endsWith(".pdf") &&
                inputSelection?.paths.length === 1 &&
                inputSelection.selectionKind === "file" && (
                  <LatexBeside
                    path={paperPath}
                    disabled={configLoading || preparingRun}
                    onUse={(selection) => {
                      onPaperPathChange(selection.paths[0]);
                      onInputSelectionChange(selection);
                    }}
                  />
                )}
              {paperPath?.toLowerCase().endsWith(".pdf") &&
                inputMode !== "none" && (
                  <ReviewPdfOptions
                    path={paperPath}
                    value={parallelOverrides}
                    onChange={onParallelOverridesChange}
                    disabled={configLoading || preparingRun}
                    refreshKey={configVersion}
                  />
                )}
              {required.length > 0 && onExtraInput && (
                <div className="mt-4" id="review-required-inputs">
                  <ReviewInputs
                    inputSlots={required}
                    inputs={extraInputs}
                    setInput={onExtraInput}
                    disabled={configLoading || preparingRun}
                  />
                </div>
              )}
              <div id="review-note" className="review-setup-note">
                <AuthorNoteField
                  key={selectionKey}
                  value={authorNote}
                  onChange={onAuthorNoteChange}
                  focusKey={authorNoteFocusKey}
                  disabled={configLoading || preparingRun}
                />
                {matchWritingAvailable && onMatchWritingChange && (
                  <Checkbox
                    className="mt-3"
                    label="Match my writing"
                    description="Use your style notes and writing samples from About you for suggested edits."
                    checked={matchWriting}
                    disabled={configLoading || preparingRun}
                    onChange={(checked) => onMatchWritingChange(checked)}
                  />
                )}
              </div>
            </section>
            <RunModelChoice
              onLimits={onLimits}
              value={parallelOverrides}
              disabled={configLoading || preparingRun}
              dependencies={dependencies}
              localLlmActive={localLlmActive}
              refreshKey={configVersion}
              onChange={onParallelOverridesChange}
              seed={parallelOverridesSeed}
              onSeed={onParallelOverridesSeed}
              onConnectModel={onConnectModel}
              focusModelsKey={modelsFocusKey}
              leading={
                <div id="review-workflow" className="review-design-section">
                  <WorkflowPanel
                    disabled={configLoading || preparingRun}
                    onConfigure={() => onConfigureWorkflow()}
                    onProfileChange={onProfileChange}
                    refreshKey={configVersion}
                  />
                  {optional.length > 0 && onExtraInput && (
                    <details
                      className="review-optional-inputs"
                      open={
                        optional.some((s) => extraInputs[s.key]) || undefined
                      }
                    >
                      <summary>
                        Optional files and folders ({optional.length})
                      </summary>
                      <ReviewInputs
                        inputSlots={optional}
                        inputs={extraInputs}
                        setInput={onExtraInput}
                        disabled={configLoading || preparingRun}
                      />
                    </details>
                  )}
                </div>
              }
            />
          </div>
          {(configError || launchError || dependenciesError) && (
            <div role="alert" className="review-setup-errors">
              {configError &&
                (typeof configError === "string" ? (
                  <Notice
                    tone="error"
                    action={
                      <Button size="sm" onClick={onRetryConfig}>
                        Retry
                      </Button>
                    }
                  >
                    Couldn't load the workflow. {configError}
                  </Notice>
                ) : (
                  <Notice tone="error">
                    {configError.message}
                    <details>
                      <summary>Error details</summary>
                      <p>{configError.details}</p>
                    </details>
                  </Notice>
                ))}
              {launchError && <Notice tone="error">{launchError}</Notice>}
              {dependenciesError && (
                <Notice
                  tone="error"
                  action={
                    <Button size="sm" onClick={onRetryDependencies}>
                      Retry
                    </Button>
                  }
                >
                  Couldn't check connections and tools. {dependenciesError}
                </Notice>
              )}
            </div>
          )}
        </div>
      </div>
      <ReviewSummaryBar
        designName={design.name}
        summary={summary}
        reason={reason}
        onReason={target ? focusTarget : undefined}
        batchCount={batchCount}
        needsOptions={design.needsOptions}
        runActivity={runActivity}
        busy={busy}
        onStart={onStart}
        onDetails={summary?.onDetails ?? onDetails ?? (() => undefined)}
        onPrivacy={onPrivacyDetails}
      />
      {summary && (
        <ReviewDetailsSheet
          summary={summary}
          designName={design.name}
          reason={reason}
          queued={slotsFull}
          busy={busy}
          refreshKey={configVersion}
          inputMode={inputMode}
          hasInput={!!paperPath}
          onConfigure={onConfigureWorkflow}
        />
      )}
    </div>
  );
}
