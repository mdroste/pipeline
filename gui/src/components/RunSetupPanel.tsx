import ReviewInputs from "./review-setup/ReviewInputs";
import OptionalDocuments from "./review-setup/OptionalDocuments";
import LatexBeside from "./review-setup/LatexBeside";
import { useEffect, useRef, useState } from "react";
import type { ReviewUpdatesError } from "../lib/reviewRuntimeTypes";
import ReviewPdfOptions from "./ReviewPdfOptions";
import AuthorNoteField from "./AuthorNoteField";
import { authorNoteLength, AUTHOR_NOTE_MAX_CHARS } from "../lib/authorNote";
import { acceptsAttachments, callsModel } from "../lib/callsModel";
import { PANGRAM_KEYS_URL } from "../lib/pangramClient";
import PangramConnectDialog from "./PangramConnectDialog";
import {
  PangramEarlier,
  PangramTextRow,
  pangramSummary,
} from "./review-setup/PangramCheckRows";
import { usePangramCheck } from "./review-setup/usePangramCheck";
import { openExternal } from "../lib/externalLinks";
import PaperSelector from "./PaperSelector";
import WorkflowPanel from "./WorkflowPanel";
import RunModelChoice from "./RunModelChoice";
import ReviewSummaryBar from "./review-setup/ReviewSummaryBar";
import type { ColumnAliases } from "./review-setup/modelColumns";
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

const NO_DESIGN = {
  name: null,
  needsOptions: false,
  readsNote: true,
  readsAttachments: null,
  pangram: false,
  localPdf: false,
};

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
  attachments?: string[];
  onAttachmentsChange?: (paths: string[]) => void;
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
  attachments = [],
  onAttachmentsChange,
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
  const primaryPaths =
    inputMode === "none"
      ? []
      : (inputSelection?.paths ?? (paperPath ? [paperPath] : []));
  const pdfPaths = [...primaryPaths, ...attachments].filter((path) =>
    path.toLowerCase().endsWith(".pdf"),
  );
  const required = inputSlots.filter((slot) => slot.required);
  const optional = inputSlots.filter((slot) => !slot.required);
  const missingSlot = required.find((slot) => !extraInputs[slot.key]?.trim());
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
  // The workflow's name, whether it asks for run options, and whether a model
  // reads the instructions.
  const reads = useSetupReads(configVersion);
  const [design, setDesign] = useState<{
    name: string | null;
    needsOptions: boolean;
    readsNote: boolean;
    readsAttachments: boolean | null;
    pangram: boolean;
    localPdf: boolean;
  }>(NO_DESIGN);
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
            readsNote: callsModel(config),
            readsAttachments: acceptsAttachments(config),
            pangram: config.steps.some(
              (step) => step.enabled && step.analyzer?.id === "pangram_check",
            ),
            localPdf: config.extraction?.method === "local",
          });
      })
      .catch(() => {
        if (live) setDesign(NO_DESIGN);
      });
    return () => {
      live = false;
    };
  }, [reads]);
  const pangram = usePangramCheck({
    active: design.pangram,
    path: paperPath,
    batch: inputSelection?.interpretation === "batch",
    value: parallelOverrides,
    onChange: onParallelOverridesChange,
  });
  const [connecting, setConnecting] = useState(false);
  const pangramFix = {
    connect: () => setConnecting(true),
    credits: () => void openExternal(PANGRAM_KEYS_URL),
    limits: onLimits,
    none: undefined,
  }[pangram.reason?.fix ?? "none"];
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
              : (pangram.reason?.text ?? null);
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
  const [columnAliases, setColumnAliases] = useState<ColumnAliases>(null);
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
          <PageHeader variant="compact" title="New review" />
          <div className="review-setup-cards">
            <div className="review-setup-card">
              <div id="review-workflow" className="review-design-section">
                <WorkflowPanel
                  disabled={configLoading || preparingRun}
                  onConfigure={() => onConfigureWorkflow()}
                  onProfileChange={onProfileChange}
                  refreshKey={configVersion}
                />
              </div>
              <section
                id="review-input"
                tabIndex={-1}
                className="review-input-section"
                aria-label="Review document"
              >
                <h2>{inputMode === "none" ? "Inputs" : "Document"}</h2>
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
                {pdfPaths.length > 0 && (
                  <ReviewPdfOptions
                    path={pdfPaths[0]}
                    multiple={pdfPaths.length > 1}
                    value={parallelOverrides}
                    onChange={onParallelOverridesChange}
                    disabled={configLoading || preparingRun}
                    refreshKey={configVersion}
                    localOnly={design.localPdf}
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
                {optional.length > 0 && onExtraInput && (
                  <details
                    className="review-optional-inputs"
                    open={optional.some((s) => extraInputs[s.key]) || undefined}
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
                {design.pangram && (
                  <PangramTextRow
                    check={pangram}
                    disabled={configLoading || preparingRun}
                  />
                )}
                {onAttachmentsChange &&
                  (design.readsAttachments || attachments.length > 0 ? (
                    <OptionalDocuments
                      key={`attachments-${selectionKey}`}
                      paths={attachments}
                      primary={primaryPaths}
                      batch={inputSelection?.interpretation === "batch"}
                      available={design.readsAttachments !== false}
                      disabled={configLoading || preparingRun}
                      onChange={onAttachmentsChange}
                    />
                  ) : design.readsNote && design.readsAttachments === false ? (
                    <p className="mt-3">
                      To share optional documents, enable them for a step in the{" "}
                      <Button
                        size="sm"
                        variant="link"
                        onClick={() => onConfigureWorkflow()}
                        disabled={configLoading || preparingRun}
                      >
                        Workflow designer
                      </Button>
                      .
                    </p>
                  ) : null)}
                {/* Text already typed stays in view, since the review saves it. */}
                {(design.readsNote || authorNote) && (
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
                )}
              </section>
            </div>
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
              onColumnAliases={setColumnAliases}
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
        columnAliases={columnAliases}
        designName={design.name}
        summary={summary}
        reason={reason}
        onReason={
          pangramFix && reason === pangram.reason?.text
            ? pangramFix
            : target
              ? focusTarget
              : undefined
        }
        service={design.pangram ? pangramSummary(pangram) : undefined}
        notice={design.pangram ? <PangramEarlier check={pangram} /> : undefined}
        batchCount={batchCount}
        needsOptions={design.needsOptions}
        runActivity={runActivity}
        busy={busy}
        onStart={onStart}
        onDetails={summary?.onDetails ?? onDetails ?? (() => undefined)}
        onPrivacy={onPrivacyDetails}
      />
      {connecting && (
        <PangramConnectDialog
          onClose={() => setConnecting(false)}
          onConnected={(account) => {
            pangram.onConnected(account);
            setConnecting(false);
          }}
        />
      )}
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
