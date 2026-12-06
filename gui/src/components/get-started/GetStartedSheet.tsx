import { useEffect, useId, useRef } from "react";
import useModalDialog from "../../hooks/useModalDialog";
import type { DepsReport } from "../../lib/settingsTypes";
import { Button, IconButton } from "../../ui";
import { Icon } from "../../ui/icons";
import ConnectionsStep from "./ConnectionsStep";
import FinishStep from "./FinishStep";
import PdfStep from "./PdfStep";
import ToolsStep from "./ToolsStep";
import type { GuideStatus } from "./useGuideStatus";

export const GET_STARTED_STEPS = [
  "Models",
  "Reading PDFs",
  "Project tools",
  "Try it out",
] as const;

export interface GetStartedSheetProps {
  status: GuideStatus;
  step: number;
  onStepChange: (step: number) => void;
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
  onCheckDependencies: () => void;
  onClose: () => void;
  onOpenConnections: (target?: string) => void;
  onOpenPdfSettings: () => void;
  onOpenExampleReview: () => void;
  onOpenExampleProject: () => void;
  onNewReview: () => void;
  onNewProject: () => void;
}

/**
 * First-run guide: connect a model, decide how PDFs are read, find the tools
 * projects can run, then try an example. It reads status, installs the
 * optional PDF parser when asked, and links to Settings; it never saves
 * settings.
 */
export default function GetStartedSheet(props: GetStartedSheetProps) {
  const { status, onStepChange, onClose } = props;
  const last = GET_STARTED_STEPS.length - 1;
  const step = Math.min(Math.max(props.step, 0), last);
  const titleId = useId();
  const descriptionId = useId();
  const headingId = useId();
  const dialogRef = useModalDialog<HTMLDivElement>(onClose, true, true);
  const previousStep = useRef(step);
  useEffect(() => {
    if (previousStep.current === step) return;
    previousStep.current = step;
    document.getElementById(headingId)?.focus();
  }, [step, headingId]);

  return (
    <div
      data-testid="get-started"
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-2 sm:p-6"
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descriptionId}
        tabIndex={-1}
        className="ui-overlay-frame flex max-h-[calc(100vh-1rem)] w-full max-w-2xl flex-col overflow-hidden outline-none sm:max-h-[calc(100vh-3rem)]"
      >
        <header className="shrink-0 border-b border-line px-4 pb-3 pt-4 sm:px-5">
          <div className="flex items-start gap-3">
            <div className="min-w-0 flex-1">
              <h2 id={titleId} className="text-ui-title font-semibold">
                Get started with Pipeline
              </h2>
              <p
                id={descriptionId}
                className="mt-0.5 text-ui-label text-ink-muted"
              >
                Get this computer ready, then try an example.
              </p>
            </div>
            <IconButton label="Close setup guide" onClick={onClose}>
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
          </div>
          <ol aria-label="Setup steps" className="mt-3 flex flex-wrap gap-1.5">
            {GET_STARTED_STEPS.map((label, index) => (
              <li key={label}>
                <button
                  type="button"
                  aria-current={index === step ? "step" : undefined}
                  onClick={() => onStepChange(index)}
                  className={`rounded-ui-sm px-2.5 py-1 text-ui-label font-medium focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent ${
                    index === step
                      ? "bg-inverse text-on-inverse"
                      : "bg-sunken text-ink-muted hover:text-ink"
                  }`}
                >
                  {index + 1}. {label}
                </button>
              </li>
            ))}
          </ol>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4 sm:px-5">
          {step === 0 ? (
            <ConnectionsStep
              dependencies={props.dependencies}
              dependenciesLoading={props.dependenciesLoading}
              onCheckDependencies={props.onCheckDependencies}
              onOpenConnections={props.onOpenConnections}
              status={status}
              headingId={headingId}
            />
          ) : step === 1 ? (
            <PdfStep
              dependencies={props.dependencies}
              onCheckDependencies={props.onCheckDependencies}
              onOpenPdfSettings={props.onOpenPdfSettings}
              status={status}
              headingId={headingId}
            />
          ) : step === 2 ? (
            <ToolsStep status={status} headingId={headingId} />
          ) : (
            <FinishStep
              dependencies={props.dependencies}
              dependenciesLoading={props.dependenciesLoading}
              status={status}
              onStepChange={onStepChange}
              onOpenExampleReview={props.onOpenExampleReview}
              onOpenExampleProject={props.onOpenExampleProject}
              onNewReview={props.onNewReview}
              onNewProject={props.onNewProject}
              headingId={headingId}
            />
          )}
        </div>

        <footer className="ui-overlay-footer !mt-0 shrink-0 items-center border-t border-line px-4 py-3 sm:px-5">
          {step < last && (
            <Button variant="link" onClick={onClose}>
              Skip for now
            </Button>
          )}
          {step > 0 && (
            <Button onClick={() => onStepChange(step - 1)}>Back</Button>
          )}
          <span className="ml-auto" />
          <Button
            variant="primary"
            data-autofocus
            onClick={step === last ? onClose : () => onStepChange(step + 1)}
          >
            {step === last ? "Done" : `Next: ${GET_STARTED_STEPS[step + 1]}`}
          </Button>
        </footer>
      </div>
    </div>
  );
}
