import ReviewInputs from "./review-setup/ReviewInputs";
import { useEffect } from "react";
import type { ReviewUpdatesError } from "../lib/reviewRuntimeTypes";
import ReviewPdfOptions from "./ReviewPdfOptions";
import AuthorNoteField from "./AuthorNoteField";
import { authorNoteLength, AUTHOR_NOTE_MAX_CHARS } from "../lib/authorNote";
import PaperSelector from "./PaperSelector";
import WorkflowPanel from "./WorkflowPanel";
import RunModelChoice from "./RunModelChoice";
import ReviewWorkflowSteps from "./review-setup/ReviewWorkflowSteps";
import PageHeader from "../ui/PageHeader";
import { Icon } from "../ui/icons";
import type { DepsReport } from "../lib/settingsTypes";
import type {
  PipelineConfig,
  InputSlot,
  PrimaryInputSelection,
} from "../lib/workflowTypes";
import type { RunModelOverrides } from "../lib/reviewModelTypes";
import "./RunSetupPanel.css";

interface Props {
  authorNote: string;
  onAuthorNoteChange: (note: string) => void;
  authorNoteFocusKey?: number;
  /** Offered when the workflow's editors use style examples and About you
   *  has some to send. */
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
  onGenerate: () => void;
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
  onGenerate,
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
  const reason = preparingRun
    ? "Preparing preview…"
    : configLoading
      ? "Loading review design…"
      : configError
        ? typeof configError === "string"
          ? "Reload the review design to continue."
          : "Reload the window to reconnect."
        : missingInput
          ? "Choose a document to preview this review."
          : missingSlot
            ? `Choose ${missingSlot.label || missingSlot.key} to continue.`
            : noteTooLong
              ? "Shorten the author note to continue."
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
  useEffect(() => {
    if (focusSection) {
      document
        .getElementById(
          focusSection === "models" ? "review-models" : "review-input",
        )
        ?.focus();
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
  return (
    <div
      className="ui-page ui-layout-workspace review-setup"
      data-testid="run-setup-panel"
    >
      <PageHeader variant="workspace" title="New review" />
      <div className="review-setup-grid">
        <div className="review-setup-column">
          <section
            id="review-input"
            tabIndex={-1}
            className="review-setup-card"
            aria-label="Review document"
          >
            <h2>Document</h2>
            {inputMode === "none" ? (
              <p>This review design runs without a source document.</p>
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
          </section>
          <section
            id="review-workflow"
            className="review-setup-card"
            aria-label="Review design"
          >
            <WorkflowPanel
              disabled={configLoading || preparingRun}
              onConfigure={() => onConfigureWorkflow()}
              onProfileChange={onProfileChange}
              refreshKey={configVersion}
            />
            {optional.length > 0 && onExtraInput && (
              <details
                className="mt-4 text-ui-label"
                open={optional.some((s) => extraInputs[s.key]) || undefined}
              >
                <summary className="cursor-pointer mb-2">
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
          </section>
          <section
            id="review-note"
            className="review-setup-card review-setup-note"
            aria-label="Review focus"
          >
            <AuthorNoteField
              key={selectionKey}
              value={authorNote}
              onChange={onAuthorNoteChange}
              focusKey={authorNoteFocusKey}
              disabled={configLoading || preparingRun}
            />
            {matchWritingAvailable && onMatchWritingChange && (
              <label className="mt-3 flex items-start gap-2 text-sm">
                <input
                  type="checkbox"
                  className="mt-1"
                  checked={matchWriting}
                  disabled={configLoading || preparingRun}
                  aria-describedby="match-writing-help"
                  onChange={(event) =>
                    onMatchWritingChange(event.target.checked)
                  }
                />
                <span>
                  Match my writing
                  <span
                    id="match-writing-help"
                    className="block text-ui-meta text-ink-muted"
                  >
                    Use your style notes and writing samples from About you for
                    suggested edits.
                  </span>
                </span>
              </label>
            )}
          </section>
        </div>
        <div
          className="review-setup-column"
          role="region"
          aria-label="Review settings"
          tabIndex={-1}
          id="review-models"
        >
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
            workflowSteps={
              <ReviewWorkflowSteps
                refreshKey={configVersion}
                inputMode={inputMode}
                hasInput={!!paperPath}
                disabled={configLoading || preparingRun}
                onConfigure={onConfigureWorkflow}
              />
            }
          />
        </div>
      </div>
      {(configError || launchError || dependenciesError) && (
        <div role="alert" className="review-setup-errors">
          {configError && (
            <div>
              {typeof configError === "string" ? (
                <>
                  <p>Couldn't load the review design. {configError}</p>
                  <button onClick={onRetryConfig}>Retry review design</button>
                </>
              ) : (
                <>
                  <p>{configError.message}</p>
                  <details>
                    <summary>Error details</summary>
                    <p>{configError.details}</p>
                  </details>
                </>
              )}
            </div>
          )}
          {launchError && <p>Couldn't prepare the review. {launchError}</p>}
          {dependenciesError && (
            <div>
              <p>Couldn't check connections and tools. {dependenciesError}</p>
              <button onClick={onRetryDependencies}>Retry check</button>
            </div>
          )}
        </div>
      )}
      <footer className="review-setup-footer">
        <div className="min-w-0 flex-1 space-y-1">
          {reason ? (
            <p
              id="review-preview-reason"
              role="status"
              className="text-ui-meta text-ink-muted"
            >
              {target ? (
                <button
                  className="underline underline-offset-2"
                  onClick={focusTarget}
                >
                  {reason}
                </button>
              ) : (
                reason
              )}
            </p>
          ) : (
            <p className="text-ui-meta text-ink-muted" role="status">
              Preview shows what will be sent.
            </p>
          )}
          {runActivity && runActivity.running + runActivity.queued > 0 && (
            <p className="text-xs text-ink-muted">
              {runActivity.running} running · {runActivity.queued} queued.{" "}
              {runActivity.running + runActivity.queued >= runActivity.limit
                ? "This review will join the queue after you confirm."
                : "You can start another review."}
            </p>
          )}
        </div>
        <div className="review-preview-actions">
          <button onClick={onPrivacyDetails} className="review-privacy-link">
            Data and privacy
          </button>
          <button
            type="button"
            onClick={onGenerate}
            data-review-tour="preview"
            disabled={!!reason}
            aria-describedby={reason ? "review-preview-reason" : undefined}
            className="ui-button ui-button--primary review-preview-button"
          >
            {preparingRun ? "Preparing preview…" : "Preview"}
            <Icon name="arrow" className="h-4 w-4" />
          </button>
        </div>
      </footer>
    </div>
  );
}
